// SPDX-License-Identifier: Apache-2.0
//! Photos that aren't opened from a folder or a link (module `immich`; DESIGN.md §3): one imported from the
//! device being edited on, into Immich or into the editing folder; the editing folder itself, which is bounded on
//! purpose; and the pick page's routes, for a share that several photos match or none does.
//!
//! An import is filed the way Immich files its own: by the capture date, through the root's storage template
//! (`tonality-template`). Either way it is then admitted as any photo is — by its file, under its SHA-1 — and
//! nothing downstream knows how it arrived.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tonality_raw::formats::is_editable;
use tonality_xmp::SidecarDoc;

use crate::config::Root;
use crate::immich_source::{self, Candidate};
use crate::store::random_hex;
use crate::{App, Desk, internal};

/// The largest photo `POST /api/intake` will take. A 100-megapixel 16-bit TIFF is around 600 MB; this leaves
/// room for one and refuses a video sent by mistake before it is read into memory.
pub const INTAKE_LIMIT: usize = 1 << 30;

/// How long to wait for Immich to put an uploaded photo where its storage template says it goes. Upload returns
/// as soon as the bytes land, and metadata extraction — which reads the capture date the template is keyed on —
/// runs after. Until it has, the asset's `originalPath` points somewhere Tonalité can't see, or would open only to
/// have the file move out from under it.
const INTAKE_SETTLE: Duration = Duration::from_secs(20);

/// Where a photo lands while its capture date is being read: inside the root, so the move into place is a rename
/// on the same filesystem, and hidden so a folder listing doesn't show half-imports.
const STAGING: &str = ".incoming";

/// Where `POST /api/intake` puts the photo.
#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum IntakeTo {
    /// Immich's library, for the signed-in person.
    #[default]
    Immich,
    /// The editing folder: a configured root Immich knows nothing about.
    Folder,
}

#[derive(Deserialize)]
pub struct IntakeQuery {
    #[serde(default)]
    to: IntakeTo,
    /// The file's name on the device.
    name: String,
}

/// `POST /api/intake?to=…&name=…` (the file as the body) — a photo chosen on the device being edited on. The
/// edit belongs in an XMP beside an original, so the original has to become a file in a root first: `immich`
/// uploads it to the library and opens what Immich filed, `folder` writes it into the editing folder and Immich
/// never sees it.
pub async fn intake(
    State(app): State<Arc<App>>,
    Query(q): Query<IntakeQuery>,
    bytes: Bytes,
) -> Response {
    let folder = app.config.intake_root();
    let signed = signed_in(&app);
    if q.to == IntakeTo::Immich && signed.is_none() {
        let detail = if folder.is_some() {
            "This Tonalité has no Immich library. Import the photo into the editing folder instead."
        } else {
            "This Tonalité has no Immich library to put a photo into, so it can only open photos already in its folders."
        };
        return (StatusCode::NOT_IMPLEMENTED, detail).into_response();
    }
    if q.to == IntakeTo::Folder && folder.is_none() {
        return (
            StatusCode::NOT_IMPLEMENTED,
            "This Tonalité has no editing folder configured.",
        )
            .into_response();
    }
    // A name only, never a path: it becomes a file's name in a root.
    let file_name = q.name.rsplit(['/', '\\']).next().unwrap_or_default();
    if file_name.is_empty() || file_name.starts_with('.') || bytes.is_empty() {
        return (StatusCode::BAD_REQUEST, "No photo in the request.").into_response();
    }
    // Before anything is uploaded: a file Tonalité can't edit shouldn't be put into someone's library by an
    // editor that then refuses to open it.
    if !is_editable(Path::new(file_name)) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::cant_open(file_name),
        )
            .into_response();
    }
    let opened = |key: String| Json(json!({ "assetKey": key })).into_response();
    let unprocessable =
        |e: anyhow::Error| (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response();

    if q.to == IntakeTo::Folder {
        let root = folder.expect("checked above");
        return match into_folder(&app, root, file_name, &bytes).await {
            Ok(key) => opened(key),
            Err(e) => unprocessable(e),
        };
    }

    let (s, p) = signed.expect("checked above");
    let id = match s
        .immich
        .upload(
            &p.api_key,
            file_name,
            bytes.to_vec(),
            &tonality_xmp::utc_now(),
        )
        .await
    {
        Ok(id) => id,
        Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
    };
    // Poll rather than sleep once: a duplicate is already filed and resolves on the first try, while a large RAW
    // on a busy server can take several seconds to be moved into place.
    let deadline = Instant::now() + INTAKE_SETTLE;
    let mut last_path;
    loop {
        match s.immich.asset(&p.api_key, &id).await {
            Ok(asset) => {
                last_path = asset.original_path.clone();
                if let Some(c) = immich_source::from_asset(&app, &asset) {
                    return match immich_source::admit(&app, c).await {
                        Ok(key) => opened(key),
                        Err(e) => unprocessable(e),
                    };
                }
            }
            Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
        }
        if Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // Uploaded and safe, just not openable from here — say which, since the two causes need different fixes.
    let detail = if last_path.is_empty() {
        "Immich hasn't finished filing it yet.".to_string()
    } else {
        format!(
            "Immich put it at {last_path}, which isn't inside a folder Tonalité is configured for."
        )
    };
    (
        StatusCode::BAD_GATEWAY,
        format!(
            "{file_name} is in your library, but Tonalité can't open it yet. {detail} Try opening it from Immich in a moment."
        ),
    )
        .into_response()
}

fn signed_in(app: &App) -> Option<(&crate::signin::SignIn, crate::person::Person)> {
    Some((app.signin.as_ref()?, crate::person::current()?))
}

/// One photo in the editing folder, for the home page's list and the room check an import makes. `exported` is
/// what decides the order things are removed in: a render of it exists somewhere else, so the folder is no
/// longer the only copy of that work.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderItem {
    asset_key: String,
    file_name: String,
    /// Relative to the root.
    at: String,
    bytes: u64,
    modified_unix: i64,
    exported: bool,
    edited: bool,
}

/// What the editing folder holds, newest first: every original under the root, the staging folder aside.
///
/// Each file is hashed for its asset key, which is what the editor opens it by. That is affordable only because
/// the folder is small by construction: `intake_limit` is why this is a plain walk with no index behind it.
async fn folder_items(root: &Root) -> Result<Vec<FolderItem>> {
    let staging = root.mount.join(STAGING);
    let mut found = Vec::new();
    let mut stack = vec![root.mount.clone()];
    while let Some(at) = stack.pop() {
        let Ok(mut entries) = tokio::fs::read_dir(&at).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if path == staging {
                continue;
            }
            match entry.file_type().await {
                Ok(t) if t.is_dir() => stack.push(path),
                Ok(t) if t.is_file() && is_editable(&path) => found.push(path),
                _ => {}
            }
        }
    }
    let mut items = Vec::new();
    for path in found {
        let Some(file_name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let meta = tokio::fs::metadata(&path).await?;
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let (exported, edited) = match SidecarDoc::load(&path) {
            Ok(doc) => (!doc.exports().is_empty(), doc.source_sha1().is_some()),
            Err(_) => (false, false),
        };
        let hashed = path.clone();
        let Some(asset_key) =
            tokio::task::spawn_blocking(move || tonality_xmp::sha1_file(&hashed).ok()).await?
        else {
            continue;
        };
        items.push(FolderItem {
            asset_key,
            file_name,
            at: path
                .strip_prefix(&root.mount)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned(),
            bytes: meta.len(),
            modified_unix,
            exported,
            edited,
        });
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.modified_unix));
    Ok(items)
}

/// Which photo goes when the folder is full: the oldest one that has been exported. A photo never rendered
/// anywhere else is never chosen — the folder is the only copy of that work. When nothing has been exported the
/// import is refused instead, and the person decides what to let go of.
fn evictable(items: &[FolderItem]) -> Option<&FolderItem> {
    items
        .iter()
        .filter(|i| i.exported)
        .min_by_key(|i| i.modified_unix)
}

/// `GET /api/intake/folder` — where an import can go here, and what the editing folder holds.
pub async fn folder(State(app): State<Arc<App>>) -> Response {
    let library = signed_in(&app).is_some();
    let Some(root) = app.config.intake_root() else {
        return Json(json!({ "configured": false, "library": library })).into_response();
    };
    match folder_items(root).await {
        Ok(items) => Json(json!({
            "configured": true,
            "library": library,
            "name": root.name,
            "limit": root.intake_limit,
            "full": items.len() >= root.intake_limit,
            "nextOut": evictable(&items).map(|i| i.file_name.clone()),
            "items": items,
        }))
        .into_response(),
        Err(e) => internal(e),
    }
}

/// `DELETE /api/intake/folder/{key}` — take one photo out of the editing folder: the original, its sidecar, and
/// the record that it was opened. The one place Tonalité deletes a photo, so it is confined to the editing folder
/// by `remove_original`, and the key has to match a file actually in it: a key is not a path, so nothing outside
/// the folder is nameable here.
pub async fn forget(State(app): State<Arc<App>>, UrlPath(key): UrlPath<String>) -> Response {
    let Some(root) = app.config.intake_root() else {
        return (
            StatusCode::NOT_IMPLEMENTED,
            "This Tonalité has no editing folder.",
        )
            .into_response();
    };
    let items = match folder_items(root).await {
        Ok(i) => i,
        Err(e) => return internal(e),
    };
    let Some(item) = items.iter().find(|i| i.asset_key == key) else {
        return (
            StatusCode::NOT_FOUND,
            "That photo isn't in the editing folder.",
        )
            .into_response();
    };
    if let Err(e) = remove_original(root, &root.mount.join(&item.at)).await {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response();
    }
    forgotten(&app, &key).await;
    Json(json!({ "removed": item.file_name })).into_response()
}

/// The records of a photo that is no longer in the editing folder.
async fn forgotten(app: &App, key: &str) {
    app.store.delete("assets", key).await;
    let _ = app
        .store
        .update("desk", &crate::person::id(), |found: Option<Desk>| {
            let mut d = found.unwrap_or_default();
            d.recent.retain(|r| r.asset_key != key);
            d
        })
        .await;
}

/// Delete an original and its sidecar, having first proved the file really is inside the editing folder. Both
/// sidecar spellings go: `DSC_1234.NEF.xmp` and `DSC_1234.xmp`.
async fn remove_original(root: &Root, path: &Path) -> Result<()> {
    if !root.intake {
        bail!("{} is not the editing folder", root.name);
    }
    let mount = root.mount.canonicalize()?;
    let real = path.canonicalize()?;
    if !real.starts_with(&mount) || !is_editable(&real) {
        bail!(
            "{} is not a photo inside the editing folder",
            real.display()
        );
    }
    for sidecar in [
        PathBuf::from(format!("{}.xmp", real.display())),
        real.with_extension("xmp"),
    ] {
        if sidecar.is_file() {
            tokio::fs::remove_file(&sidecar).await.ok();
        }
    }
    tokio::fs::remove_file(&real)
        .await
        .with_context(|| format!("removing {}", real.display()))?;
    // The folders the template made that now hold nothing; the root itself stays.
    let mut at = real.parent().map(Path::to_path_buf);
    while let Some(dir) = at {
        if dir == mount || !dir.starts_with(&mount) {
            break;
        }
        // `remove_dir` refuses a folder with anything in it, which is the test.
        if tokio::fs::remove_dir(&dir).await.is_err() {
            break;
        }
        at = dir.parent().map(Path::to_path_buf);
    }
    Ok(())
}

/// A photo written into the editing folder and opened from there: no upload, no Immich. Its path is settled the
/// way a library would settle it, by the capture date through the root's storage template. That date is in the
/// file, which only the worker reads, so the bytes go to a staging name first, are ingested to learn the date,
/// and are then renamed into place.
async fn into_folder(app: &Arc<App>, root: &Root, file_name: &str, bytes: &[u8]) -> Result<String> {
    let staging = root.mount.join(STAGING);
    tokio::fs::create_dir_all(&staging)
        .await
        .with_context(|| format!("making {}", staging.display()))?;
    let temp = staging.join(format!("{}-{file_name}", random_hex(8)));
    tokio::fs::write(&temp, bytes)
        .await
        .with_context(|| format!("writing {}", temp.display()))?;
    let placed = place(app, root, &temp, file_name, bytes).await;
    if placed.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    immich_source::admit(
        app,
        Candidate {
            path: placed?,
            file_name: file_name.to_string(),
            immich_asset_id: None,
            taken: None,
        },
    )
    .await
}

/// The staged file's home: the root's template rendered for the date in the file, and a name nothing else in
/// that folder has. Returns where it now is.
async fn place(
    app: &Arc<App>,
    root: &Root,
    temp: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf> {
    let resp = app.ingest(temp).await?;
    if !resp.status().is_success() {
        bail!("{}", resp.text().await.unwrap_or_default());
    }
    let meta: serde_json::Value = resp.json().await?;
    // 0 is "no DateTimeOriginal": a photo with no date is filed under the day it was imported, as a library with
    // nothing else to go on would file it.
    let captured = meta["info"]["capturedUnix"].as_i64().unwrap_or_default();
    let date = tonality_template::Date::from_unix(if captured > 0 {
        captured
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    });
    let dir = root.mount.join(tonality_template::render_dir(
        &root.template,
        date,
        &root.month_locale,
    ));
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("making {}", dir.display()))?;
    let dest = free_name(&dir, file_name, bytes).await?;
    // `free_name` only hands back a path that exists when the file there holds exactly these bytes: the same
    // photo imported twice is one file, as in a library, and the staged copy goes away. Nothing is added, so the
    // folder's limit doesn't come into it.
    if dest.exists() {
        tokio::fs::remove_file(temp).await.ok();
        return Ok(dest);
    }
    make_room(app, root).await?;
    tokio::fs::rename(temp, &dest)
        .await
        .with_context(|| format!("moving the import into {}", dir.display()))?;
    Ok(dest)
}

/// Make room for one more photo in the editing folder: the oldest exported one goes if the folder is at its
/// limit, and the import is refused when everything in it is the only copy of itself. The home page asks the
/// same question before it opens the file picker; a client that skipped the question still meets the rule here.
async fn make_room(app: &App, root: &Root) -> Result<()> {
    let items = folder_items(root).await?;
    if items.len() < root.intake_limit {
        return Ok(());
    }
    let Some(out) = evictable(&items) else {
        bail!(
            "The editing folder is full ({} of {}), and nothing in it has been exported yet. Export what you \
             want to keep, or remove a photo from the folder, and then import this one.",
            items.len(),
            root.intake_limit
        );
    };
    remove_original(root, &root.mount.join(&out.at)).await?;
    forgotten(app, &out.asset_key).await;
    tracing::info!(
        "the editing folder was full: removed {}, which had been exported",
        out.file_name
    );
    Ok(())
}

/// `dir/file_name`, or the same name with `-1`, `-2` … before the extension if something is already there. A
/// file of that name holding exactly these bytes is the same photo: its path comes back as it stands.
async fn free_name(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf> {
    let stem = tonality_template::stem_of(file_name);
    let ext = Path::new(file_name)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 0..1000 {
        let candidate = dir.join(if n == 0 {
            file_name.to_string()
        } else {
            format!("{stem}-{n}{ext}")
        });
        match tokio::fs::read(&candidate).await {
            Err(_) => return Ok(candidate),
            Ok(there) if there == bytes => return Ok(candidate),
            Ok(_) => continue,
        }
    }
    bail!(
        "a thousand files in {} are already called {file_name}",
        dir.display()
    )
}

/// What the pick page is choosing among, kept until it is answered.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PickRecord {
    person: String,
    query: String,
    candidates: Vec<Candidate>,
    /// The checksum `/open` was asked for. A photo shared from a phone carries it, and the share target kept the
    /// file under it: with this the pick page can offer to import that file when nothing matched.
    #[serde(default)]
    sha1: Option<String>,
}

pub(crate) async fn new_pick(
    app: &App,
    query: String,
    candidates: Vec<Candidate>,
    sha1: Option<String>,
) -> Result<String> {
    // An unanswered pick is a closed tab: a day is long enough for any that will be answered.
    app.store
        .sweep("picks", Duration::from_secs(24 * 3600))
        .await;
    let token = random_hex(16);
    let rec = PickRecord {
        person: crate::person::id(),
        query,
        candidates,
        sha1,
    };
    app.store.put("picks", &token, &rec).await?;
    Ok(token)
}

async fn pick_of(app: &App, token: &str) -> Option<PickRecord> {
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    app.store
        .get::<PickRecord>("picks", token)
        .await
        .filter(|r| r.person == crate::person::id())
}

#[derive(Deserialize)]
pub struct PickQuery {
    q: Option<String>,
}

/// `GET /api/picks/{token}[?q=…]` — the photos a share could be; with `q`, a search by name instead.
pub async fn get_pick(
    State(app): State<Arc<App>>,
    UrlPath(token): UrlPath<String>,
    Query(pq): Query<PickQuery>,
) -> Response {
    let Some(mut rec) = pick_of(&app, &token).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(q) = pq.q.filter(|q| !q.trim().is_empty()) {
        let signed = signed_in(&app);
        let who = signed.as_ref().map(|(s, p)| (&s.immich, p));
        match immich_source::search_by_name(&app, who, &q).await {
            Ok(list) => {
                rec.query = q;
                rec.candidates = list;
                if let Err(e) = app.store.put("picks", &token, &rec).await {
                    return internal(e);
                }
            }
            Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
        }
    }
    // The page is given names and Immich ids, never the server's paths.
    let candidates: Vec<_> = rec
        .candidates
        .iter()
        .map(|c| json!({ "fileName": c.file_name, "immichAssetId": c.immich_asset_id, "taken": c.taken }))
        .collect();
    Json(json!({ "query": rec.query, "candidates": candidates, "sha1": rec.sha1 })).into_response()
}

#[derive(Deserialize)]
pub struct PickChoice {
    index: usize,
}

/// `POST /api/picks/{token} { index }` — the one chosen, opened.
pub async fn choose_pick(
    State(app): State<Arc<App>>,
    UrlPath(token): UrlPath<String>,
    Json(choice): Json<PickChoice>,
) -> Response {
    let Some(rec) = pick_of(&app, &token).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(c) = rec.candidates.get(choice.index).cloned() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match immich_source::admit(&app, c).await {
        Ok(key) => {
            app.store.delete("picks", &token).await;
            Json(json!({ "assetKey": key })).into_response()
        }
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response(),
    }
}

/// `GET /manifest.webmanifest` — the web app's manifest with a share target added, so a phone can share a photo
/// to Tonalité. The static manifest is the core's, which opens nothing from a share.
pub async fn manifest() -> Response {
    let accept: Vec<String> = ["image/*", "application/octet-stream"]
        .iter()
        .map(|s| s.to_string())
        .chain(
            tonality_raw::formats::RAW_EXTENSIONS
                .iter()
                .map(|e| format!(".{e}")),
        )
        .collect();
    let manifest = json!({
        "name": "Tonalité",
        "short_name": "Tonalité",
        "description": "A RAW photo editor",
        "start_url": "/",
        "display": "standalone",
        "background_color": "#161616",
        "theme_color": "#161616",
        "icons": [{ "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any" }],
        "share_target": {
            "action": "/share",
            "method": "POST",
            "enctype": "multipart/form-data",
            "params": { "files": [{ "name": "media", "accept": accept }] },
        },
    });
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/manifest+json",
        )],
        manifest.to_string(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, modified_unix: i64, exported: bool) -> FolderItem {
        FolderItem {
            asset_key: String::new(),
            file_name: name.into(),
            at: name.into(),
            bytes: 0,
            modified_unix,
            exported,
            edited: true,
        }
    }

    /// The oldest exported photo is the one that goes; one never exported is never chosen.
    #[test]
    fn only_an_exported_photo_makes_room() {
        let items = [
            item("old-unexported.NEF", 1, false),
            item("exported.NEF", 2, true),
            item("newer-exported.NEF", 3, true),
        ];
        assert_eq!(evictable(&items).unwrap().file_name, "exported.NEF");
        assert!(evictable(&items[..1]).is_none());
    }

    /// Only a photo inside the editing folder can be removed, with both spellings of its sidecar; the folders
    /// the template made go when they are empty, and the root stays.
    #[tokio::test]
    async fn removal_is_confined_to_the_editing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("editing");
        let day = folder.join("2026/2026-11-14");
        std::fs::create_dir_all(&day).unwrap();
        for f in ["a.NEF", "a.NEF.xmp", "a.xmp"] {
            std::fs::write(day.join(f), b"x").unwrap();
        }
        std::fs::write(tmp.path().join("outside.NEF"), b"x").unwrap();
        let root = Root {
            intake: true,
            ..Root::new("Editing", &folder)
        };
        assert!(
            remove_original(&root, &tmp.path().join("outside.NEF"))
                .await
                .is_err()
        );
        assert!(
            remove_original(&root, &day.join("../../../outside.NEF"))
                .await
                .is_err()
        );
        assert!(remove_original(&root, &day.join("a.xmp")).await.is_err());
        let library = Root::new("Library", &folder);
        assert!(remove_original(&library, &day.join("a.NEF")).await.is_err());
        remove_original(&root, &day.join("a.NEF")).await.unwrap();
        assert!(tmp.path().join("outside.NEF").exists());
        assert!(folder.exists() && !folder.join("2026").exists());
    }

    /// The same photo imported twice is one file; a different photo of the same name gets a name of its own.
    #[tokio::test]
    async fn a_name_is_shared_only_by_the_same_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.NEF"), b"one").unwrap();
        let same = free_name(tmp.path(), "a.NEF", b"one").await.unwrap();
        assert_eq!(same, tmp.path().join("a.NEF"));
        let other = free_name(tmp.path(), "a.NEF", b"two").await.unwrap();
        assert_eq!(other, tmp.path().join("a-1.NEF"));
    }

    #[tokio::test]
    async fn the_share_target_accepts_every_raw_extension() {
        let body = axum::body::to_bytes(manifest().await.into_body(), 1 << 20)
            .await
            .unwrap();
        let m: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let accept = &m["share_target"]["params"]["files"][0]["accept"];
        for e in tonality_raw::formats::RAW_EXTENSIONS {
            assert!(accept.as_array().unwrap().contains(&json!(format!(".{e}"))));
        }
    }
}
