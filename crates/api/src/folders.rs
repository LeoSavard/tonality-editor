// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Browsing folders: a file browser over the configured roots, which is how a photo is opened. A browser, not
//! a catalogue: each request lists one folder as it is on disk, nothing is indexed or kept, and looking never
//! writes anything.

use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};

use crate::config::Root;
use crate::{App, admit};

/// The most entries one listing returns; a folder with more says it was cut short.
const MAX_ENTRIES: usize = 5_000;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRoot {
    index: usize,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    name: String,
    size: u64,
    /// Unix seconds.
    modified: u64,
    /// A sidecar sits beside it: it has been edited, here or elsewhere.
    edited: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    root: String,
    /// The folder listed, relative to the root, `/`-separated; empty for the root itself.
    dir: String,
    folders: Vec<String>,
    files: Vec<FileEntry>,
    truncated: bool,
}

/// `rel` under `folder` (the part of a root whoever is asking may browse: `person::folder`), or `None` if it
/// would leave it: only plain names, and the result, links resolved, still inside.
fn inside(folder: &FsPath, rel: &str) -> Option<PathBuf> {
    let base = folder.canonicalize().ok()?;
    let rel = FsPath::new(rel.trim_matches('/'));
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let real = base.join(rel).canonicalize().ok()?;
    real.starts_with(&base).then_some(real)
}

/// `GET /api/folders` — the configured roots whoever is asking may browse (all of them without sign-in).
pub async fn roots(State(app): State<Arc<App>>) -> Response {
    let out: Vec<FolderRoot> = app
        .config
        .roots
        .iter()
        .enumerate()
        .filter(|(_, r)| crate::person::folder(r).is_some())
        .map(|(index, r)| FolderRoot {
            index,
            name: r.name.clone(),
        })
        .collect();
    Json(out).into_response()
}

#[derive(Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    dir: String,
}

/// `GET /api/folders/{root}/list?dir=…` — one folder: its subfolders, and the photos in it.
pub async fn list(
    State(app): State<Arc<App>>,
    Path(index): Path<usize>,
    Query(q): Query<ListQuery>,
) -> Response {
    let Some((root, folder)) = browsable(&app, index) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(dir) = inside(&folder, &q.dir).filter(|d| d.is_dir()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = root.name.clone();
    let rel = q.dir.trim_matches('/').to_string();
    let listed = tokio::task::spawn_blocking(move || -> std::io::Result<Listing> {
        let (mut folders, mut files, mut truncated) = (Vec::new(), Vec::new(), false);
        for entry in std::fs::read_dir(&dir)?.flatten() {
            if folders.len() + files.len() >= MAX_ENTRIES {
                truncated = true;
                break;
            }
            let Some(fname) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if fname.starts_with('.') {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                folders.push(fname);
            } else if ft.is_file() && tonality_raw::formats::is_editable(&entry.path()) {
                let md = entry.metadata()?;
                files.push(FileEntry {
                    edited: tonality_xmp::sidecar_path_for(&entry.path()).exists(),
                    name: fname,
                    size: md.len(),
                    modified: md
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs()),
                });
            }
        }
        // Dated folders (2026, 2026-11-06) newest first, as a photo library is read; named ones alphabetically.
        let dated = |f: &str| f.starts_with(|c: char| c.is_ascii_digit());
        folders.sort_by(|a, b| match (dated(a), dated(b)) {
            (true, true) => b.cmp(a),
            (false, false) => a.to_lowercase().cmp(&b.to_lowercase()),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        });
        files.sort_by_key(|f| f.name.to_lowercase());
        Ok(Listing {
            root: name,
            dir: rel,
            folders,
            files,
            truncated,
        })
    })
    .await;
    match listed {
        Ok(Ok(l)) => Json(l).into_response(),
        Ok(Err(e)) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e}")).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e}")).into_response(),
    }
}

#[derive(Deserialize)]
pub struct OpenBody {
    path: String,
}

/// `POST /api/folders/{root}/open { path }` — open a photo found by browsing; answered with its key.
pub async fn open(
    State(app): State<Arc<App>>,
    Path(index): Path<usize>,
    Json(body): Json<OpenBody>,
) -> Response {
    let Some((_, folder)) = browsable(&app, index) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = inside(&folder, &body.path).filter(|p| p.is_file()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match admit_file(&app, path).await {
        Ok(key) => Json(serde_json::json!({ "key": key })).into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThumbQuery {
    path: String,
    /// At most `TILE_EDGE`.
    long_edge: Option<u32>,
}

/// The largest tile `thumb` makes: the worker builds its proxy alone at this size (`tonality_worker::TILE_EDGE`).
const TILE_EDGE: u32 = 256;

/// `GET /api/folders/{root}/thumb?path=…&longEdge=` — a photo found by browsing, as a tile: as its edit renders it,
/// or Immich's own thumbnail where it isn't edited and Immich has it. It isn't opened (not in Recent), and its
/// editor's proxy isn't built ahead; a small one is, once, and then each tile is a develop pass over it. Answered
/// with an ETag of the photo and its edit, so a tile asked again unchanged is a 304.
pub async fn thumb(
    State(app): State<Arc<App>>,
    Path(index): Path<usize>,
    Query(q): Query<ThumbQuery>,
    headers: HeaderMap,
) -> Response {
    let Some((_, folder)) = browsable(&app, index) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = inside(&folder, &q.path).filter(|p| p.is_file()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !tonality_raw::formats::is_editable(&path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let edge = q.long_edge.unwrap_or(TILE_EDGE).clamp(64, TILE_EDGE);
    let p = path.clone();
    let Ok(edit) = tokio::task::spawn_blocking(move || {
        tonality_xmp::SidecarDoc::load(&p)
            .and_then(|d| d.edit_for(None))
            .unwrap_or_default()
    })
    .await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let edit_tag = tonality_xmp::etag_of(&edit);
    let unedited =
        edit_tag == tonality_xmp::etag_of(&tonality_color::params::EditParams::default());
    // Not edited: Immich's own thumbnail, where Immich has the photo. Asked again each time as the render is (its
    // ETag the file's time), so the tile of a photo edited since isn't Immich's from a cache. Not for a file that
    // asks for a crop to start with (a merged panorama's): Immich would show all of it (`crate::render_thumb`).
    #[cfg(feature = "immich")]
    if unedited && !crate::asks_for_a_crop(&path).await {
        let modified = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let tag = format!("\"immich.{modified}.{edge}\"");
        let unchanged = headers
            .get(header::IF_NONE_MATCH)
            .is_some_and(|v| v.as_bytes() == tag.as_bytes());
        if let Some(a) = crate::immich_copies::asset_of(&app, &path, None).await {
            if unchanged {
                return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
            }
            if let Some(mut r) = crate::immich_copies::thumbnail(&app, &path, &a, edge).await {
                let h = r.headers_mut();
                h.insert(
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, no-cache"),
                );
                if let Ok(v) = HeaderValue::from_str(&tag) {
                    h.insert(header::ETAG, v);
                }
                return r;
            }
        }
    }
    let file_name = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let key = match crate::admit_for(&app, path.clone(), file_name, false).await {
        Ok(key) => key,
        Err(e) => return (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response(),
    };
    let tag = format!("\"{key}.{edit_tag}.{edge}\"");
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v.as_bytes() == tag.as_bytes())
    {
        return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
    }
    let mut out = crate::render_thumb(&app, &key, &path, &edit, unedited, edge).await;
    if out.status().is_success() {
        let h = out.headers_mut();
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-cache"),
        );
        if let Ok(v) = HeaderValue::from_str(&tag) {
            h.insert(header::ETAG, v);
        }
    }
    out
}

/// Root `index` and the part of it whoever is asking may browse, if they may.
fn browsable(app: &App, index: usize) -> Option<(&Root, PathBuf)> {
    let root = app.config.roots.get(index)?;
    Some((root, crate::person::folder(root)?))
}

/// The asset key of a photo inside a root, or why it can't be opened.
async fn admit_file(app: &Arc<App>, path: PathBuf) -> Result<String, (StatusCode, String)> {
    let file_name = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !tonality_raw::formats::is_editable(&path) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::cant_open(&file_name),
        ));
    }
    admit(app, path, file_name)
        .await
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")))
}

#[derive(Deserialize)]
pub struct OpenQuery {
    path: PathBuf,
}

/// `GET /open?path=…` — the editor on a photo named by its path on this machine: what a file manager's
/// "Open with", a script or a bookmark uses. The path must lie inside one of the roots, like any other.
pub async fn open_path(State(app): State<Arc<App>>, Query(q): Query<OpenQuery>) -> Response {
    if !crate::person::may_open_paths(&app) {
        return (
            StatusCode::FORBIDDEN,
            "Opening a photo by its path is turned off on this server: open it from Immich or from its folder.",
        )
            .into_response();
    }
    let Some(path) = q.path.canonicalize().ok().filter(|p| {
        p.is_file()
            && app.config.roots.iter().any(|r| {
                crate::person::folder(r)
                    .and_then(|f| f.canonicalize().ok())
                    .is_some_and(|m| p.starts_with(m))
            })
    }) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match admit_file(&app, path).await {
        Ok(key) => axum::response::Redirect::to(&format!("/edit/{key}")).into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only plain names below the root, links resolved: `..`, an absolute path and a link out of the root are
    /// all refused, so browsing can't reach a file the root doesn't hold.
    #[test]
    fn paths_stay_inside_the_root() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().join("lib");
        std::fs::create_dir_all(lib.join("2019/Holidays")).unwrap();
        std::fs::write(tmp.path().join("secret.NEF"), b"raw").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(tmp.path(), lib.join("out")).unwrap();
        let root = Root::new("Lib", lib.clone());
        assert!(inside(&root.mount, "").is_some());
        assert!(inside(&root.mount, "2019/Holidays").is_some());
        assert!(
            inside(&root.mount, "/2019/").is_some(),
            "slashes around a path are trimmed"
        );
        assert!(inside(&root.mount, "../secret.NEF").is_none());
        assert!(inside(&root.mount, "2019/../../secret.NEF").is_none());
        assert!(
            inside(&root.mount, "out/secret.NEF").is_none(),
            "a link out of the root"
        );
        assert!(inside(&root.mount, "missing").is_none());
    }

    /// The tile of a photo never edited tells the worker so, which draws it as the editor opens it where its file
    /// asks for a crop (`crate::render_thumb`); once the photo has an edit, the tile is that edit's and nothing
    /// more.
    #[tokio::test]
    async fn a_tile_of_a_photo_never_edited_says_so() {
        use axum::routing::post;
        use std::sync::Mutex;
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path().canonicalize().unwrap().join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let photo = lib.join("a.dng");
        std::fs::write(&photo, b"raw").unwrap();
        // A worker that knows any file by one key and keeps what each tile asked of it.
        let asked: Arc<Mutex<Vec<serde_json::Value>>> = Default::default();
        let keep = asked.clone();
        let r = axum::Router::new()
            .route(
                "/v1/ingest",
                post(|| async { Json(serde_json::json!({ "assetKey": "a".repeat(40) })) }),
            )
            .route(
                "/v1/preview",
                post(move |Json(b): Json<serde_json::Value>| {
                    keep.lock().unwrap().push(b);
                    async { "a tile" }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut config = crate::config::Config::default();
        config.server.worker_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, r).await });
        config.server.state_dir = tmp.path().join("state");
        config.roots = vec![Root::new("Lib", lib.clone())];
        let app = App::new(config).unwrap();
        let tile = || {
            thumb(
                State(app.clone()),
                Path(0),
                Query(ThumbQuery {
                    path: "a.dng".into(),
                    long_edge: None,
                }),
                HeaderMap::new(),
            )
        };
        assert_eq!(tile().await.status(), StatusCode::OK);
        let mut edit = tonality_color::params::EditParams::default();
        edit.exposure.ev = 0.7;
        tonality_xmp::update(&photo, std::slice::from_ref(&lib), |d| {
            d.set_edit(&edit, "aaaa")
        })
        .unwrap();
        assert_eq!(tile().await.status(), StatusCode::OK);
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0]["unedited"], true, "{}", asked[0]);
        assert_eq!(asked[0]["longEdge"], TILE_EDGE);
        assert_eq!(asked[1]["unedited"], false, "{}", asked[1]);
        assert_eq!(asked[1]["edit"]["exposure"]["ev"], 0.7);
    }

    /// With sign-in (module `immich`): a folder Immich holds is not browsable, a per-person one is narrowed to the
    /// person's own subfolder, and a path is opened only where the configuration allows it. Without sign-in all
    /// of it is the one person's.
    #[cfg(feature = "immich")]
    #[tokio::test]
    async fn a_signed_in_person_browses_only_their_folders() {
        use crate::person::{Person, run_as};
        let tmp = tempfile::tempdir().unwrap();
        let (plain, immich, people) = (
            tmp.path().join("plain"),
            tmp.path().join("immich"),
            tmp.path().join("people"),
        );
        for d in [
            plain.join("2026"),
            immich.join("2026"),
            people.join("ann/2026"),
            people.join("bob/2026"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(people.join("bob/2026/b.NEF"), b"raw").unwrap();
        let mut held = Root::new("Immich", immich.clone());
        held.immich_prefix = Some("/data/library".into());
        let mut per = Root::new("People", people.clone());
        per.per_user = true;
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.roots = vec![Root::new("Plain", plain.clone()), held, per];
        let app = App::new(config).unwrap();
        let ann = Person {
            id: "u-ann".into(),
            name: "Ann".into(),
            email: String::new(),
            api_key: "k".into(),
            storage_label: Some("ann".into()),
            admin: false,
        };
        async fn body(r: Response) -> (StatusCode, String) {
            let status = r.status();
            let b = axum::body::to_bytes(r.into_body(), usize::MAX)
                .await
                .unwrap();
            (status, String::from_utf8_lossy(&b).into_owned())
        }
        let list = |i: usize, dir: &str| {
            list(
                State(app.clone()),
                Path(i),
                Query(ListQuery { dir: dir.into() }),
            )
        };

        // Without sign-in: every root, every folder.
        let (_, all) = body(roots(State(app.clone())).await).await;
        assert!(
            all.contains("Plain") && all.contains("Immich") && all.contains("People"),
            "{all}"
        );
        assert_eq!(body(list(2, "bob").await).await.0, StatusCode::OK);

        // Signed in as Ann.
        let (_, hers) = run_as(ann.clone(), async {
            body(roots(State(app.clone())).await).await
        })
        .await;
        assert!(
            hers.contains("Plain") && hers.contains("People") && !hers.contains("Immich"),
            "{hers}"
        );
        let (status, _) = run_as(ann.clone(), async { body(list(1, "").await).await }).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "a folder Immich holds");
        let (status, listed) = run_as(ann.clone(), async { body(list(2, "").await).await }).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            listed.contains("2026") && !listed.contains("bob"),
            "her own subfolder: {listed}"
        );
        let (status, _) = run_as(ann.clone(), async { body(list(2, "../bob").await).await }).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let opened = |p: PathBuf| open_path(State(app.clone()), Query(OpenQuery { path: p }));
        let (status, said) = run_as(ann.clone(), async {
            body(opened(people.join("bob/2026/b.NEF")).await).await
        })
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{said}");
        assert!(said.contains("turned off"), "{said}");
    }
}
