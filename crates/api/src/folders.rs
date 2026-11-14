// SPDX-License-Identifier: Apache-2.0
//! Browsing folders: a file browser over the configured roots, which is how a photo is opened. A browser, not
//! a catalogue: each request lists one folder as it is on disk, nothing is indexed or kept, and looking never
//! writes anything.

use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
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

/// `rel` under the root's folder, or `None` if it would leave it: only plain names, and the
/// result, links resolved, still inside.
fn inside(root: &Root, rel: &str) -> Option<PathBuf> {
    let base = root.mount.canonicalize().ok()?;
    let rel = FsPath::new(rel.trim_matches('/'));
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let real = base.join(rel).canonicalize().ok()?;
    real.starts_with(&base).then_some(real)
}

/// `GET /api/folders` — the configured roots.
pub async fn roots(State(app): State<Arc<App>>) -> Response {
    let out: Vec<FolderRoot> = app
        .config
        .roots
        .iter()
        .enumerate()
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
    let Some(root) = app.config.roots.get(index) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(dir) = inside(root, &q.dir).filter(|d| d.is_dir()) else {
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
            } else if ft.is_file() && sidecar_raw::formats::is_editable(&entry.path()) {
                let md = entry.metadata()?;
                files.push(FileEntry {
                    edited: sidecar_xmp::sidecar_path_for(&entry.path()).exists(),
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
    let Some(root) = app.config.roots.get(index) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(path) = inside(root, &body.path).filter(|p| p.is_file()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match admit_file(&app, path).await {
        Ok(key) => Json(serde_json::json!({ "key": key })).into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

/// The asset key of a photo inside a root, or why it can't be opened.
async fn admit_file(app: &Arc<App>, path: PathBuf) -> Result<String, (StatusCode, String)> {
    let file_name = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !sidecar_raw::formats::is_editable(&path) {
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
    let Some(path) = q.path.canonicalize().ok().filter(|p| {
        p.is_file()
            && app
                .config
                .roots
                .iter()
                .any(|r| r.mount.canonicalize().is_ok_and(|m| p.starts_with(m)))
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
        let root = Root {
            name: "Lib".into(),
            mount: lib.clone(),
            #[cfg(feature = "immich")]
            immich_prefix: None,
        };
        assert!(inside(&root, "").is_some());
        assert!(inside(&root, "2019/Holidays").is_some());
        assert!(
            inside(&root, "/2019/").is_some(),
            "slashes around a path are trimmed"
        );
        assert!(inside(&root, "../secret.NEF").is_none());
        assert!(inside(&root, "2019/../../secret.NEF").is_none());
        assert!(
            inside(&root, "out/secret.NEF").is_none(),
            "a link out of the root"
        );
        assert!(inside(&root, "missing").is_none());
    }
}
