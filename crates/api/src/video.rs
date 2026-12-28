// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Video (module `video`, docs/VIDEO.md): the footage this server reads, each clip's own edit, and its render. The
//! folders are `[video] folders` and the phone's videos folder (`[devices] videos`), read only: nothing here writes
//! beside a film but a take's develop, beside its mosaic in the videos folder (`takes`). A clip's edit is kept per person in the state directory; the worker makes its poster, its proxy
//! and its render, and the render waits in the worker's outbox to be played or downloaded, as an export does.

use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::Codec;
use tonality_video::library::Library;
use tonality_video::media::{self, Clip};

use crate::App;

/// A clip's sound for a timeline to draw (module `video-editor`).
#[cfg(feature = "video-editor")]
pub mod peaks;
#[cfg(feature = "video-steady")]
pub mod steady;
#[cfg(feature = "devices")]
pub mod takes;
#[cfg(feature = "video-editor")]
pub mod timelines;
#[cfg(feature = "video-editor")]
pub mod versions;

/// `[video]` in `tonality.toml`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    /// Folders of films to read (never written). The phone's videos folder, `[devices] videos`, is read as well.
    pub folders: Vec<PathBuf>,
}

/// Every folder footage is read from: `[video] folders`, then the phone's videos folder.
pub fn folders(config: &crate::config::Config) -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut out = config.video.folders.clone();
    #[cfg(feature = "devices")]
    if let Some(v) = &config.devices.videos
        && !out.contains(v)
    {
        out.push(v.clone());
    }
    out
}

/// The folder a clip's stills are kept in, a root of its own so the photo editor opens them and writes their
/// sidecars there: `video/stills` in the state directory.
pub fn stills_root(config: &crate::config::Config) -> crate::config::Root {
    crate::config::Root::new(STILLS, config.server.state_dir.join("video/stills"))
}

/// The stills' root's name, as the folders list it.
pub const STILLS: &str = "Video stills";

/// The library of footage, its probes kept in the state directory.
pub fn library(config: &crate::config::Config) -> anyhow::Result<Library> {
    // The folders Immich keeps a person's films in are held: a film there is read only when named (footage in Immich,
    // `immich_footage`), never listed, nor scanned.
    #[cfg(all(feature = "devices", feature = "immich"))]
    let held = crate::immich_footage::held_folders(config);
    #[cfg(not(all(feature = "devices", feature = "immich")))]
    let held = Vec::new();
    Library::with_held(folders(config), held, config.server.state_dir.join("video"))
}

/// Where a person's edits of clips are kept in the store, one record each.
const EDITS: &str = "clip-edits";

fn edit_id(key: &str) -> String {
    format!("{}_{key}", crate::person::id())
}

async fn edit_of(app: &App, clip: &Clip) -> ClipEdit {
    app.store
        .get::<ClipEdit>(EDITS, &edit_id(&clip.key))
        .await
        .unwrap_or_default()
        .clamped(clip.duration)
}

/// The clip behind `key`, if it is known: found by a folder opened, a film named (a phone's take), a scan, or kept
/// from before the server started. No key opens a film that was never looked at.
pub(crate) async fn clip_for(app: &Arc<App>, key: &str) -> Option<Clip> {
    if !media::is_key(key) {
        return None;
    }
    // Just after a start, the clips known from before are still being restored: one not known yet may be among
    // them, so it is waited for (a minute at most) rather than answered as gone.
    let started = std::time::Instant::now();
    let known = loop {
        if let Some(c) = app.video.get(key) {
            break Some(c);
        }
        if !app.video.restoring() || started.elapsed() > std::time::Duration::from_secs(60) {
            break None;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    };
    // A film kept in a person's Immich is theirs alone, and is read again where Immich has moved it.
    match known {
        Some(c) if !app.video.is_held(&c) => Some(c),
        #[cfg(all(feature = "devices", feature = "immich"))]
        known => crate::immich_footage::clip(app, key, known).await,
        #[cfg(not(all(feature = "devices", feature = "immich")))]
        _ => None,
    }
}

/// The clips of these films (in the folders), each looked at where it is new: the phone's take (module `devices`).
#[cfg(feature = "devices")]
pub(crate) async fn clips_of(app: &Arc<App>, paths: Vec<PathBuf>) -> Vec<(PathBuf, Clip)> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.video.clips_of(&paths))
        .await
        .unwrap_or_default()
}

/// Where the library's choice is kept in the store: the server's, not a person's.
const LIBRARY: (&str, &str) = ("video", "library");

/// The library's choice: whether the server reads every film of its folders in the background (a scan), so every
/// clip is known and can be filtered by its tags, or only the films of the folders opened, as photos are browsed.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct LibraryChoice {
    #[serde(default)]
    pub scan: bool,
}

async fn library_choice(app: &App) -> LibraryChoice {
    app.store
        .get(LIBRARY.0, LIBRARY.1)
        .await
        .unwrap_or_default()
}

/// A scan in the background, unless one is under way; the clips known join the list as it goes.
fn scan_in_background(app: &Arc<App>) {
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        if let Some(Err(e)) = app.video.scan_if_idle() {
            tracing::warn!("the videos' scan: {e:#}");
        }
    });
}

/// At start: the clips known from before, at once and without reading a film; then, where the library is scanned,
/// a scan.
pub(crate) fn start(app: &Arc<App>) {
    app.video.begin_restore();
    let app = app.clone();
    tokio::spawn(async move {
        let a = app.clone();
        match tokio::task::spawn_blocking(move || a.video.restore()).await {
            Ok(n) => tracing::info!("videos: {n} clips known from before"),
            Err(e) => tracing::warn!("the videos' index: {e}"),
        }
        if library_choice(&app).await.scan {
            scan_in_background(&app);
        }
    });
}

/// `GET /api/video/library`: the choice, how many clips are known, the scan under way, and the folders by name.
pub async fn library_get(State(app): State<Arc<App>>) -> Response {
    let choice = library_choice(&app).await;
    // Looked through again when the page asks, at most every `RESCAN`: films that arrived since join. A scan
    // reads only new or changed films, but walking thousands of them on every poll is no way to wait.
    if choice.scan && app.video.since_scan().is_none_or(|d| d >= RESCAN) {
        scan_in_background(&app);
    }
    Json(json!({
        "scan": choice.scan,
        "known": app.video.known(),
        "scanning": app.video.scanning(),
        "folders": folder_names(&app),
    }))
    .into_response()
}

/// How often the page asking starts a scan again (`library_get`).
const RESCAN: std::time::Duration = std::time::Duration::from_secs(600);

/// `PUT /api/video/library` `{ scan }`: the choice kept; turned on, a scan starts, and turned off, the scan under
/// way stops (what it found stays known).
pub async fn library_put(
    State(app): State<Arc<App>>,
    Json(choice): Json<LibraryChoice>,
) -> Response {
    if let Err(e) = app.store.put(LIBRARY.0, LIBRARY.1, &choice).await {
        return crate::internal(e);
    }
    if choice.scan {
        app.video.keep_scanning();
        scan_in_background(&app);
    } else {
        app.video.stop_scan();
    }
    library_get(State(app)).await
}

/// The folders of footage by name, as the page lists them: each folder's own name; the videos folder (`[devices]
/// videos`) as *Videos*, with `phones`: the phone's takes are filed there, beside whatever else is kept there (often a
/// whole library of videos), each take marked in its listing (`take`). Not "From the phone": the folder is rarely only
/// that. Two of one name are told apart by their number.
fn folder_names(app: &App) -> Vec<serde_json::Value> {
    #[cfg(feature = "devices")]
    let phone = app.config.devices.videos.clone();
    #[cfg(not(feature = "devices"))]
    let phone: Option<PathBuf> = None;
    let mut seen = std::collections::HashMap::<String, usize>::new();
    app.video
        .folders
        .iter()
        .enumerate()
        .map(|(index, f)| {
            let phones = phone.as_ref() == Some(f);
            let mut name = if phones {
                "Videos".to_string()
            } else {
                f.file_name().map_or_else(
                    || f.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            };
            let n = seen.entry(name.clone()).or_default();
            *n += 1;
            if *n > 1 {
                name = format!("{name} ({n})");
            }
            json!({ "index": index, "name": name, "phones": phones })
        })
        .collect()
}

#[derive(Deserialize)]
pub struct DirQuery {
    #[serde(default)]
    dir: String,
}

/// `GET /api/video/folders/{root}/list?dir=…`: one level of a folder of footage, its folders and its films, each
/// film's clip where it is known. Films not yet looked at are read in the background (`pending`), for the page to
/// ask again; nothing else is.
pub async fn folder_list(
    State(app): State<Arc<App>>,
    Path(root): Path<usize>,
    Query(q): Query<DirQuery>,
) -> Response {
    let a = app.clone();
    let dir = q.dir.clone();
    let Ok(Some(listing)) = tokio::task::spawn_blocking(move || a.video.list_dir(root, &dir)).await
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if listing.pending > 0 {
        let a = app.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(Err(e)) = a.video.look_at_dir(root, &q.dir) {
                tracing::warn!("the videos' folder {}: {e:#}", q.dir);
            }
        });
    }
    Json(listing).into_response()
}

/// The most clips one page of `GET /api/video/clips` holds.
const PAGE_MAX: usize = 500;

/// What the worker is sent for a clip: where it is, what it is, and its edit, turned as the stored picture is
/// (`ClipEdit::of_stored`: the worker reads a film without its rotation flag).
fn clip_body(app: &App, clip: &Clip, edit: &ClipEdit) -> serde_json::Value {
    json!({ "path": app.video.source_path(clip), "clip": clip, "edit": edit.of_stored(clip) })
}

/// The edit with its grade as it stands, settled (an identity grade none: `ClipEdit::settled`): its `grade`, or for
/// an edit from before grades were kept as settings, the edit of the still it names, read from its sidecar.
async fn resolved(app: &Arc<App>, edit: ClipEdit) -> ClipEdit {
    still_grade(app, edit).await.settled()
}

/// `resolved`'s read of an old edit's still: its sidecar's edit is the grade while `still` is set.
async fn still_grade(app: &Arc<App>, mut edit: ClipEdit) -> ClipEdit {
    let Some(key) = edit.still.clone() else {
        return edit;
    };
    let Some(rec) = crate::asset_for(app, &key).await else {
        return edit;
    };
    let read = tokio::task::spawn_blocking(move || {
        tonality_xmp::SidecarDoc::load(&rec.path).and_then(|d| d.edit_for(None))
    })
    .await;
    match read {
        Ok(Ok(grade)) => edit.grade = Some(grade),
        Ok(Err(e)) => tracing::warn!("the grade's still {key}: {e:#}"),
        Err(e) => tracing::warn!("the grade's still {key}: {e}"),
    }
    edit
}

/// `GET /api/video/clips?offset=&limit=&q=&<tag>=…`: a page of the clips known (every film of the folders where the
/// library is scanned, else those of the folders opened), the latest first, those with each tag asked for
/// (`make=Apple&orientation=portrait`); with `total`, and `facets`: each tag's values and how many clips have each.
pub async fn list(
    State(app): State<Arc<App>>,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    let number = |k: &str| q.get(k).and_then(|v| v.parse::<usize>().ok());
    let (offset, limit) = (
        number("offset").unwrap_or(0),
        number("limit").unwrap_or(120).min(PAGE_MAX),
    );
    let text = q.get("q").cloned().unwrap_or_default();
    let mut asked: Vec<(String, String)> = q
        .iter()
        .filter(|(n, v)| media::TAG_NAMES.contains(&n.as_str()) && !v.is_empty())
        .map(|(n, v)| (n.clone(), v.clone()))
        .collect();
    asked.sort();
    let a = app.clone();
    let page =
        tokio::task::spawn_blocking(move || a.video.query(&asked, &text, offset, limit)).await;
    match page {
        Ok(page) => Json(json!({
            "clips": page.clips, "total": page.total, "facets": page.facets,
            "known": app.video.known(), "scanning": app.video.scanning(),
        }))
        .into_response(),
        Err(e) => crate::internal(anyhow::anyhow!("{e}")),
    }
}

/// `GET /api/video/clips/{key}`: the clip and the person's edit of it.
pub async fn one(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let edit = edit_of(&app, &clip).await;
    let grade = resolved(&app, edit.clone()).await.grade;
    Json(json!({ "clip": clip, "edit": edit, "grade": grade })).into_response()
}

#[derive(Deserialize)]
pub struct StillBody {
    /// Seconds into the file.
    at: f64,
    /// The grade the editor starts from: a timeline piece's (`null`: none, as it came); left out, the clip's own.
    #[serde(default, deserialize_with = "given")]
    grade: Option<Option<tonality_color::EditParams>>,
    /// The timeline piece being graded (its id): its frame is a picture of its own, beside the clip's.
    #[serde(default)]
    piece: Option<String>,
}

/// A field that is there, `null` too, as `Some`: left out is `None` (`#[serde(default)]`).
fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// `POST /api/video/clips/{key}/still`: the frame at `at`, turned as the clip is and not graded, kept in the stills'
/// root as a picture to grade on and opened as a photo, its edit made to start at the grade being made: the clip's as
/// it stands (`resolved`: an old edit's still's), or the one `grade` gives (a timeline piece's). Answered with its
/// asset key, for the photo editor, and that grade (`null`: none). The clip's edit is left as it is: the frame is
/// thrown away, and its edit comes back as the clip's `grade` when the page that opened it saves it (docs/VIDEO.md,
/// "A clip's grade").
pub async fn still(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(body): Json<StillBody>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !renderable(&clip) {
        return unrenderable(&clip).into_response();
    }
    if !body.at.is_finite() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let at = body.at.clamp(0.0, clip.duration.max(0.0));
    let edit = edit_of(&app, &clip).await;
    let start = match body.grade {
        // A piece's grade sent with the frame, kept to its controls' ranges as a save keeps it: the still's edit starts
        // there (`seed`), and the answer's `grade` is what was kept.
        Some(grade) => grade
            .map(|mut g| {
                tonality_color::ranges::clamp(&mut g);
                g
            })
            .filter(|g| !tonality_video::edit::is_identity_grade(g)),
        None => resolved(&app, edit.clone()).await.grade,
    };
    let stem = clip
        .name
        .rsplit_once('.')
        .map_or(clip.name.as_str(), |(s, _)| s);
    let piece: String = body
        .piece
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(36)
        .collect();
    let dir = stills_root(&app.config).mount.join(&clip.key);
    let name = if piece.is_empty() {
        format!("{stem}-{:.0}ms.png", at * 1000.0)
    } else {
        format!("{stem}-{:.0}ms-{piece}.png", at * 1000.0)
    };
    let out = dir.join(&name);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return crate::internal(e.into());
    }
    let mut req = clip_body(&app, &clip, &edit);
    req["at"] = json!(at);
    req["out"] = json!(out);
    let made = app
        .http
        .post(app.worker("/v1/video/still"))
        .json(&req)
        .send()
        .await;
    match made {
        Ok(r) if r.status().is_success() => {}
        other => return crate::relay(other).await,
    }
    let asset = match crate::admit(&app, out, name).await {
        Ok(k) => k,
        Err(e) => return crate::internal(e),
    };
    if let Err(refused) = seed(&app, &asset, start.as_ref()).await {
        return *refused;
    }
    Json(json!({ "assetKey": asset, "grade": start })).into_response()
}

/// A still's edit made to start at `grade` (the photo editor's defaults for none), so its history begins at the
/// grade as it stood: a version of its own on top of what its sidecar holds (a frame graded before keeps its own
/// history under it), none where the sidecar is already there.
async fn seed(
    app: &Arc<App>,
    asset: &str,
    grade: Option<&tonality_color::EditParams>,
) -> Result<(), Box<Response>> {
    let Some(rec) = crate::asset_for(app, asset).await else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let want = grade.cloned().unwrap_or_default();
    let path = rec.path.clone();
    let now = match tokio::task::spawn_blocking(move || {
        tonality_xmp::SidecarDoc::load(&path).map(|d| d.edit())
    })
    .await
    {
        Ok(Ok(e)) => e,
        Ok(Err(e)) => return Err(Box::new(crate::internal(e))),
        Err(e) => return Err(Box::new(crate::internal(anyhow::anyhow!("{e}")))),
    };
    if starts_at(&now, &want) {
        return Ok(());
    }
    let key = asset.to_string();
    let written = crate::write_sidecar(app, asset, None, &rec, move |doc| {
        let base = doc.history().head;
        let c = tonality_xmp::Commit {
            edit: &want,
            base: &base,
            checkpoint: false,
            session: None,
            user: None,
            by: Some("web"),
            resolves: None,
        };
        doc.commit(&c, &key)
    })
    .await;
    if written.status().is_success() {
        Ok(())
    } else {
        Err(Box::new(written))
    }
}

/// Whether a still whose edit is `now` already starts at `want`: the same, or both as it came.
fn starts_at(now: &tonality_color::EditParams, want: &tonality_color::EditParams) -> bool {
    use tonality_video::edit::is_identity_grade;
    now == want || (is_identity_grade(now) && is_identity_grade(want))
}

/// `PUT /api/video/clips/{key}/edit` (and the device library's): the clip's edit, whole, made sane and kept (a field
/// left out is as it came; `saved_edit`; the grade's values kept to their controls' ranges, `tonality_color::ranges`);
/// answered with what was kept, and `clamped` naming the grade's fields that were outside (`grade.saturation`; DESIGN.md
/// §4, "Values kept to their range") where any was. Before the clip's grade changes, each piece
/// of the person's timelines that played it with no grade of its own keeps the one it played with
/// (`timelines::keep_looks`), so a grade made in the library never changes a timeline.
pub async fn put_edit(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(mut edit): Json<ClipEdit>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clamped: Vec<String> = edit
        .grade
        .as_mut()
        .map(tonality_color::ranges::clamp)
        .unwrap_or_default()
        .into_iter()
        .map(|f| format!("grade.{f}"))
        .collect();
    let before = edit_of(&app, &clip).await;
    let edit = saved_edit(&before, edit.clamped(clip.duration));
    #[cfg(feature = "video-editor")]
    {
        let old = resolved(&app, before).await.grade;
        let new = resolved(&app, edit.clone()).await.grade;
        if old != new
            && let Err(e) = timelines::keep_looks(&app, &clip.key, old.as_ref()).await
        {
            return crate::internal(e);
        }
    }
    let id = edit_id(&clip.key);
    let saved = if edit.is_identity() {
        app.store.delete(EDITS, &id).await;
        Ok(())
    } else {
        app.store.put(EDITS, &id, &edit).await
    };
    match saved {
        Ok(()) if clamped.is_empty() => Json(edit).into_response(),
        Ok(()) => {
            let mut answer = serde_json::to_value(&edit).unwrap_or_default();
            answer["clamped"] = clamped.into();
            Json(answer).into_response()
        }
        Err(e) => crate::internal(e),
    }
}

/// What a save of `sent` keeps over the edit kept, `before`: an identity grade as none, and `still` (an old edit's,
/// whose still's edit is its grade) only where `sent` names the same still and no grade, a change of something else
/// made by a page that knows it. Any grade saved clears it, as does a save that leaves it out (a device's: the phone
/// sends its grade, docs/PEER.md S-73); nothing sets one. The clip page's Most enlargement stays where a save leaves it
/// out (`ClipEdit::keeping_budget`).
fn saved_edit(before: &ClipEdit, mut sent: ClipEdit) -> ClipEdit {
    if sent.grade.is_some() || sent.still != before.still {
        sent.still = None;
    }
    sent.keeping_budget(before).settled()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosterQuery {
    /// Seconds into the file; the clip's in point when absent.
    at: Option<f64>,
    long_edge: Option<u32>,
    /// The edit's version, as the page names it: set, the poster is that edit's for good and may be kept.
    v: Option<String>,
    /// A grade of a timeline piece's own (an `EditParams` as JSON; an identity one as it came), in place of the
    /// clip's: the timeline's viewer and strip show the piece as it exports.
    grade: Option<String>,
}

/// Immich's own copy of a clip (module `immich`, `crate::immich_copies`), where it has one.
#[cfg(feature = "immich")]
async fn immich_copy(app: &App, clip: &Clip) -> Option<(PathBuf, crate::immich_copies::Asset)> {
    let folder = app.video.folders.get(clip.root)?;
    let path = app.video.source_path(clip);
    let a = crate::immich_copies::asset_of(app, &path, Some((folder, &clip.rel))).await?;
    Some((path, a))
}

/// Immich's encode of a clip, to play instead of a proxy of the server's own. A log clip's is flat, as the
/// server's own proxy of it is; its poster and renders are graded. An HDR clip's is Immich's SDR.
#[cfg(feature = "immich")]
async fn immich_encode(app: &App, clip: &Clip) -> Option<(PathBuf, crate::immich_copies::Asset)> {
    let (path, a) = immich_copy(app, clip).await?;
    crate::immich_copies::encoded(app, &path, &a, clip.size)
        .await
        .then_some((path, a))
}

/// `GET /api/video/clips/{key}/poster`: a frame of the clip through its edit, as a JPEG. A clip not edited, at
/// its first frame, is shown by Immich's own thumbnail where Immich has one.
pub async fn poster(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<PosterQuery>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut edit = resolved(&app, edit_of(&app, &clip).await).await;
    if let Some(given) = &q.grade {
        match serde_json::from_str::<tonality_color::EditParams>(given) {
            Ok(g) => {
                edit = ClipEdit {
                    grade: Some(g),
                    ..edit
                }
                .settled()
            }
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    format!("The grade can't be read: {e}"),
                )
                    .into_response();
            }
        }
    }
    #[cfg(feature = "immich")]
    if edit.is_identity()
        && q.at.is_none()
        && let Some((path, a)) = immich_copy(&app, &clip).await
        && let Some(r) =
            crate::immich_copies::thumbnail(&app, &path, &a, q.long_edge.unwrap_or(480)).await
    {
        return r;
    }
    let mut body = clip_body(&app, &clip, &edit);
    body["at"] = json!(q.at.filter(|t| t.is_finite() && *t >= 0.0));
    body["longEdge"] = json!(q.long_edge.unwrap_or(480).clamp(64, 2048));
    let mut resp = crate::relay(
        app.http
            .post(app.worker("/v1/video/poster"))
            .json(&body)
            .send()
            .await,
    )
    .await;
    if resp.status().is_success() && q.v.is_some() {
        // The URL names the edit's version, so the poster can be kept; without it, it is the edit of the moment.
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            "private, max-age=86400".parse().unwrap(),
        );
    }
    resp
}

/// Which preview of a clip is asked for (`…/proxy`, `…/proxy.mp4`).
#[derive(Deserialize, Default)]
pub struct ProxyQuery {
    /// The server's own preview, whatever Immich has: for a browser that shows no picture of Immich's encode (a
    /// codec it doesn't decode: it plays the sound alone, and says nothing).
    #[serde(default, deserialize_with = "flag")]
    own: bool,
}

/// A flag in an address: `1` or `true`.
fn flag<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let s = String::deserialize(d)?;
    Ok(matches!(s.as_str(), "1" | "true"))
}

/// `POST /api/video/clips/{key}/proxy`: where the clip's preview stands, starting it when there is none. Where
/// Immich has encoded the clip, that is its preview, ready at once and upright (`{ state: "ready", upright }`);
/// with `?own=1`, the server's own is, as where Immich has none.
pub async fn proxy(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<ProxyQuery>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    #[cfg(feature = "immich")]
    if !q.own && immich_encode(&app, &clip).await.is_some() {
        return Json(json!({ "state": "ready", "upright": true })).into_response();
    }
    #[cfg(not(feature = "immich"))]
    let _ = q;
    let body = clip_body(&app, &clip, &ClipEdit::default());
    crate::relay(
        app.http
            .post(app.worker("/v1/video/proxy"))
            .json(&body)
            .send()
            .await,
    )
    .await
}

/// `GET /api/video/clips/{key}/proxy.mp4`: the preview, with ranges; the server's own with `?own=1`.
pub async fn proxy_file(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<ProxyQuery>,
    headers: HeaderMap,
) -> Response {
    if !media::is_key(&key) {
        return StatusCode::NOT_FOUND.into_response();
    }
    #[cfg(feature = "immich")]
    if !q.own
        && let Some(clip) = clip_for(&app, &key).await
        && let Some((path, a)) = immich_encode(&app, &clip).await
        && let Some(r) = crate::immich_copies::playback(&app, &path, &a, &headers).await
    {
        return r;
    }
    #[cfg(not(feature = "immich"))]
    let _ = q;
    relay_ranged(&app, &format!("/v1/video/proxy/{key}"), &headers).await
}

/// What a graded preview is asked through (`…/graded`): nothing, the clip's own edit; or `grade`, the grade a
/// timeline gives the clip where it uses it with one of its own (an item's or a video overlay's; an identity one is
/// as it came), on the clip's edit otherwise.
#[derive(Default, Deserialize)]
pub struct GradedBody {
    #[serde(default)]
    grade: Option<tonality_color::EditParams>,
}

/// `POST /api/video/clips/{key}/graded`: where the clip's graded preview stands, starting it when there is none
/// (docs/VIDEO.md, "Graded previews"): the proxy's size, every frame graded, turned, steadied and cropped as the clip
/// renders, so a page plays it graded. `{ state, version }`, its film at `…/graded/{version}.mp4` once `ready`. A
/// clip whose edit grades and steadies nothing has none (`{ state: "none" }`): its preview is the one to play.
pub async fn graded(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let asked: GradedBody = if body.iter().all(u8::is_ascii_whitespace) {
        GradedBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(b) => b,
            Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        }
    };
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut edit = resolved(&app, edit_of(&app, &clip).await).await;
    if let Some(grade) = asked.grade {
        edit.grade = Some(grade);
    }
    // An identity grade is none: as it came, nothing to make (PEER S-73).
    let edit = edit.settled();
    if !edit.grades() && edit.steady.is_none() {
        return Json(json!({ "state": "none", "reason": "nothing to grade" })).into_response();
    }
    if !renderable(&clip) {
        return Json(json!({ "state": "none", "reason": unrenderable(&clip).1 })).into_response();
    }
    let body = clip_body(&app, &clip, &edit);
    crate::relay(
        app.http
            .post(app.worker("/v1/video/graded"))
            .json(&body)
            .send()
            .await,
    )
    .await
}

/// `GET /api/video/clips/{key}/graded/{version}.mp4`: a graded preview (`graded`), with ranges.
pub async fn graded_file(
    State(app): State<Arc<App>>,
    Path((key, file)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(version) = file.strip_suffix(".mp4") else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !media::is_key(&key) || version.is_empty() || !version.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut resp = relay_ranged(&app, &format!("/v1/video/graded/{key}/{version}"), &headers).await;
    if resp.status().is_success() {
        // Named by what makes it: the same name is the same film.
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            "private, max-age=86400".parse().unwrap(),
        );
    }
    resp
}

/// `GET /api/video/clips/{key}/source`: the film itself, with ranges, for a browser that can play it.
pub async fn source(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    req: Request,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    serve_film(app.video.source_path(&clip), req).await
}

/// A film on disk served with the request's range.
async fn serve_film(path: PathBuf, req: Request) -> Response {
    use tower::ServiceExt;
    let kind = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
    {
        Some(e) if e == "mov" => "video/quicktime",
        Some(e) if e == "mkv" => "video/x-matroska",
        Some(e) if e == "mts" || e == "m2ts" => "video/mp2t",
        _ => "video/mp4",
    };
    match tower_http::services::ServeFile::new_with_mime(path, &kind.parse().unwrap())
        .oneshot(req)
        .await
    {
        Ok(r) => r.into_response(),
        Err(never) => match never {},
    }
}

/// A file of the worker's relayed with the request's range, and the answer's: a film is played and sought by
/// ranges, and Safari plays nothing that isn't served so.
pub(crate) async fn relay_ranged(app: &App, path: &str, headers: &HeaderMap) -> Response {
    let mut req = app.http.get(app.worker(path));
    for name in [header::RANGE, header::IF_RANGE] {
        if let Some(v) = headers.get(&name) {
            req = req.header(name.as_str(), v.as_bytes());
        }
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("The worker didn't answer: {e}"),
            )
                .into_response();
        }
    };
    let mut out = Response::builder().status(resp.status().as_u16());
    for name in [
        "content-type",
        "content-length",
        "content-range",
        "accept-ranges",
        "last-modified",
        "etag",
    ] {
        if let Some(v) = resp.headers().get(name) {
            out = out.header(name, v.as_bytes());
        }
    }
    out.body(Body::from_stream(resp.bytes_stream())).unwrap()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Started {
    pub(crate) job_id: String,
    pub(crate) file: String,
}

/// What a film is asked to be encoded as: `{ "codec": "av1" | "hevc" }`, AV1 when the body says nothing.
#[derive(Default, Deserialize)]
pub(crate) struct Encoding {
    #[serde(default)]
    pub codec: Codec,
}

/// A body's `codec`, if it says one: an empty body is AV1.
pub(crate) fn encoding(body: &[u8]) -> Result<Codec, (StatusCode, String)> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Codec::Av1);
    }
    serde_json::from_slice::<Encoding>(body)
        .map(|e| e.codec)
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))
}

/// Whether this server renders `clip`: its colour, or ProRes RAW, which is developed into a film first (module
/// `video-formats` and the decoder's program; the worker's `as_developed`).
pub(crate) fn renderable(clip: &Clip) -> bool {
    clip.colour.renderable()
        || clip.colour == media::Colour::ProResRaw && tonality_video::ffmpeg::prores_raw()
}

/// Why `clip` can't be rendered: Apple Log without module `video-formats`, ProRes RAW without it or the decoder's
/// program, or a colour that can't be told.
pub(crate) fn unrenderable(clip: &Clip) -> (StatusCode, String) {
    let why = match clip.colour {
        media::Colour::AppleLog | media::Colour::AppleLog2 => {
            format!("{} footage needs module video-formats", clip.colour.label())
        }
        media::Colour::ProResRaw => {
            "ProRes RAW footage needs module video-formats and this server's ProRes RAW decoder"
                .into()
        }
        _ => format!("{} footage can't be rendered yet", clip.colour.label()),
    };
    (StatusCode::UNPROCESSABLE_ENTITY, why)
}

/// Why `codec` can't be encoded here: HEVC needs module `video-formats` and an encoder on the GPU.
pub(crate) fn unencodable(codec: Codec) -> Option<(StatusCode, String)> {
    (!codec.available()).then(|| {
        (
            StatusCode::CONFLICT,
            "This server can't encode HEVC (module video-formats, and NVENC or VA-API on its GPU)."
                .into(),
        )
    })
}

/// `POST /api/video/clips/{key}/render`: `{ codec }` (or nothing, AV1), the clip rendered through its edit into an
/// HLG movie. Answered with the job at once; its progress is an export's (`/api/exports/{id}/events`), and the movie
/// is `/api/video/renders/{id}/file`.
pub async fn render(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let codec = match encoding(&body) {
        Ok(c) => c,
        Err(refused) => return refused.into_response(),
    };
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let edit = resolved(&app, edit_of(&app, &clip).await).await;
    match start_render(&app, &clip, edit, codec, "/api/video/renders") {
        Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
        Err(refused) => refused.into_response(),
    }
}

/// A render of `clip` through `edit` started as a job; its movie is `<files>/{id}/file` once done.
fn start_render(
    app: &Arc<App>,
    clip: &Clip,
    edit: ClipEdit,
    codec: Codec,
    files: &str,
) -> Result<Started, (StatusCode, String)> {
    if !renderable(clip) {
        return Err(unrenderable(clip));
    }
    if let Some(refused) = unencodable(codec) {
        return Err(refused);
    }
    let edit = edit.clamped(clip.duration);
    let stem = clip
        .name
        .rsplit_once('.')
        .map_or(clip.name.as_str(), |(s, _)| s);
    let file = format!("{stem}-edit.{}", codec.extension());
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let mut body = clip_body(app, clip, &edit);
    body["jobId"] = json!(job.id);
    body["fileName"] = json!(file);
    body["codec"] = json!(codec);
    let download = format!("{files}/{}/file", job.id);
    let (app2, job2, file2) = (app.clone(), job.clone(), file.clone());
    crate::person::spawn(async move {
        let outcome = async {
            let resp = app2
                .http
                .post(app2.worker("/v1/video/render"))
                .json(&body)
                .send()
                .await?;
            if !resp.status().is_success() {
                anyhow::bail!("{}", resp.text().await.unwrap_or_default());
            }
            let done = crate::export::relay_progress(resp, &job2).await?;
            job2.push(
                "done",
                json!({
                    "file": file2, "bytes": done["bytes"], "width": done["width"], "height": done["height"],
                    "download": download,
                }),
            );
            anyhow::Ok(())
        }
        .await;
        if let Err(e) = outcome {
            tracing::error!("video render {}: {e:#}", job2.id);
            job2.push(
                "failed",
                json!({ "message": format!("{e:#}"), "retryable": true }),
            );
        }
    });
    Ok(Started {
        job_id: job.id.clone(),
        file,
    })
}

#[derive(Deserialize)]
pub struct FileQuery {
    /// Present (`?download=1`): offered as a download rather than played.
    download: Option<String>,
}

/// `GET /api/video/renders/{id}/file`: a rendered movie, with ranges.
pub async fn render_file(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Query(q): Query<FileQuery>,
    headers: HeaderMap,
) -> Response {
    movie(&app, &id, q.download.is_some(), &headers).await
}

/// A render's movie, with ranges, if whoever asks started it; `download`: offered as a file.
async fn movie(app: &Arc<App>, id: &str, download: bool, headers: &HeaderMap) -> Response {
    let Some(job) = crate::export::job_for(app, id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(done) = job.done() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(name) = done["file"].as_str().map(String::from) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // A take's develop is a clip in its folder, not a file in the worker's outbox.
    let mut resp = match done["key"].as_str() {
        Some(key) => {
            let Some(clip) = clip_for(app, key).await else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let mut req = Request::new(Body::empty());
            for name in [header::RANGE, header::IF_RANGE] {
                if let Some(v) = headers.get(&name) {
                    req.headers_mut().insert(name, v.clone());
                }
            }
            serve_film(app.video.source_path(&clip), req).await
        }
        None => relay_ranged(app, &format!("/v1/video/outbox/{id}/{name}"), headers).await,
    };
    if download {
        resp.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            crate::export::attachment(&name),
        );
    }
    resp
}

/// The phone's video routes (module `devices` with `video`, docs/VIDEO.md, "Running the phone's compute here"): under
/// `/api/device/video/`, behind the devices layer, run as the person who paired the phone. A job is answered with
/// its id at once; its progress is a `GET` the phone polls; its result a file it downloads with ranges.
#[cfg(feature = "devices")]
pub mod device {
    use super::*;

    /// Which clip: a film of a take the phone sent (`day`, `take`, `file`, as footage files it), or any clip's key.
    #[derive(Deserialize)]
    #[serde(untagged)]
    pub enum Which {
        Key {
            key: String,
        },
        Take {
            day: String,
            take: String,
            file: String,
        },
    }

    #[derive(Deserialize)]
    pub struct RenderBody {
        #[serde(flatten)]
        which: Which,
        /// The clip's edit as the phone keeps it, in this server's form (`ClipEdit`, camelCase): the phone translates
        /// its recipe into `EditParams` for `grade`, as it does for an export. Read as JSON first, so a part this
        /// server can't render yet is refused rather than left out.
        #[serde(default)]
        edit: serde_json::Value,
        /// `av1` (the default) or `hevc` (module `video-formats`, where the GPU encodes it).
        #[serde(default)]
        codec: Codec,
    }

    /// The parts of a phone's edit this server doesn't render, each with what would: a render without them would not
    /// be the clip the phone made.
    #[cfg(not(feature = "video-steady"))]
    const NOT_YET: &[(&str, &str)] = &[(
        "steady",
        "This server can't steady a clip (module video-steady).",
    )];
    #[cfg(feature = "video-steady")]
    const NOT_YET: &[(&str, &str)] = &[];

    /// The phone's edit as this server renders it, or why it can't be.
    pub(crate) fn edit_from(v: serde_json::Value) -> Result<ClipEdit, String> {
        if v.is_null() {
            return Ok(ClipEdit::default());
        }
        for (field, why) in NOT_YET {
            if v.get(field).is_some_and(|f| !f.is_null()) {
                return Err((*why).into());
            }
        }
        let edit: ClipEdit =
            serde_json::from_value(v).map_err(|e| format!("The clip's edit can't be read: {e}"))?;
        // A still is this server's, not the phone's: the phone sends its grade. An identity grade is none.
        Ok(ClipEdit {
            still: None,
            ..edit
        }
        .settled())
    }

    pub(crate) async fn find(app: &Arc<App>, which: &Which) -> Option<Clip> {
        match which {
            Which::Key { key } => clip_for(app, key).await,
            Which::Take { day, take, file } => {
                let path = crate::footage::filed(app, day, take, file)?;
                // A film of the take kept in the person's Immich, by the name it would have in the take.
                #[cfg(feature = "immich")]
                if !path.is_file() {
                    let take = crate::footage::take_path(app, day, take)?;
                    let f = crate::immich_footage::take_films(app, &take)
                        .await
                        .into_iter()
                        .find(|f| &f.file == file)?;
                    return clip_for(app, &f.key).await;
                }
                by_content(app, vec![path])
                    .await
                    .into_iter()
                    .next()
                    .map(|(_, c)| c)
            }
        }
    }

    /// The clips of these files, by their content: a film filed twice (a take also copied into a `[video]` folder)
    /// is one clip, kept under whichever path was scanned first, so a path alone may not find it.
    pub(crate) async fn by_content(app: &Arc<App>, paths: Vec<PathBuf>) -> Vec<(PathBuf, Clip)> {
        super::clips_of(app, paths).await
    }

    /// `GET /api/device/video/clips?day=…&take=…`: the films of a take filed here, as clips (their keys, lengths and
    /// colour), so the phone can name one. A take's packed mosaic is not a clip until it is developed.
    pub async fn take_clips(
        State(app): State<Arc<App>>,
        Query(q): Query<crate::footage::TakeQuery>,
    ) -> Response {
        let Some(dir) = crate::footage::filed(&app, &q.day, &q.take, "") else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let films = match tonality_video::library::films_in(&dir) {
            Ok(f) => f,
            Err(_) if !dir.exists() => Vec::new(),
            Err(e) => return crate::internal(e),
        };
        // Each with `file`, its name in the take, which a render names it by: the clip's own name is the copy's
        // that was scanned first.
        #[allow(unused_mut)]
        let mut clips: Vec<serde_json::Value> = by_content(&app, films)
            .await
            .into_iter()
            .map(|(path, clip)| {
                let mut v = json!(clip);
                v["file"] = json!(path.file_name().map(|n| n.to_string_lossy()));
                v
            })
            .collect();
        // Its films kept in the person's Immich, by the names they would have in the take.
        #[cfg(feature = "immich")]
        if let Some(take) = crate::footage::take_path(&app, &q.day, &q.take) {
            for f in crate::immich_footage::take_films(&app, &take).await {
                if clips.iter().any(|v| v["file"] == f.file.as_str()) {
                    continue;
                }
                if let Some(clip) = clip_for(&app, &f.key).await {
                    let mut v = json!(clip);
                    v["file"] = json!(f.file);
                    v["inImmich"] = json!(true);
                    clips.push(v);
                }
            }
        }
        Json(json!({ "day": q.day, "take": q.take, "clips": clips })).into_response()
    }

    /// `POST /api/device/video/clips/render`: `{ key } | { day, take, file }`, with `edit`: the clip rendered through
    /// it, as the editor's Render does. `202` with the job.
    pub async fn render(State(app): State<Arc<App>>, Json(body): Json<RenderBody>) -> Response {
        let edit = match edit_from(body.edit) {
            Ok(e) => e,
            Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
        };
        let Some(clip) = find(&app, &body.which).await else {
            return StatusCode::NOT_FOUND.into_response();
        };
        match start_render(&app, &clip, edit, body.codec, "/api/device/video/jobs") {
            Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
            Err(refused) => refused.into_response(),
        }
    }

    #[derive(Deserialize)]
    pub struct DevelopBody {
        day: String,
        take: String,
        #[serde(default)]
        size: super::takes::Size,
        #[serde(default)]
        force: bool,
        /// `av1` (the default, `developed.mp4`) or `hevc` (`developed.mov`, as the phone writes; module
        /// `video-formats`).
        #[serde(default)]
        codec: Codec,
    }

    /// `POST /api/device/video/takes/develop`: `{ day, take, size, force, codec }`, a take the phone sent, developed
    /// here beside its mosaic (`developed.mp4`, or `developed-half.mp4` at half size; `.mov` in HEVC). `202` with the
    /// job; done, the film is the job's file, and a clip (`key`) to render.
    pub async fn develop(State(app): State<Arc<App>>, Json(body): Json<DevelopBody>) -> Response {
        if app.config.devices.videos.is_none() {
            return super::takes::no_videos();
        }
        let Some(dir) = crate::footage::filed(&app, &body.day, &body.take, "") else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        super::takes::respond(super::takes::start(
            &app,
            dir,
            body.size,
            body.force,
            body.codec,
            "/api/device/video/jobs",
        ))
    }

    #[cfg(feature = "video-editor")]
    #[derive(Deserialize)]
    pub struct TimelineBody {
        /// The phone's project, as it keeps it (`Cut/Project.swift`), its items' grades already `EditParams`.
        project: tonality_video::timeline::Timeline,
        /// Each clip's own edit, by key, in this server's form, as a render's `edit`.
        #[serde(default)]
        edits: std::collections::BTreeMap<String, serde_json::Value>,
        /// `av1` (the default) or `hevc` (module `video-formats`, where the GPU encodes it).
        #[serde(default)]
        codec: Codec,
    }

    /// `POST /api/device/video/timelines/export`: `{ project, edits }`, the phone's timeline exported here, each clip
    /// with the edit the phone sends for it. `202` with the job, polled and fetched as a render's.
    #[cfg(feature = "video-editor")]
    pub async fn export_timeline(
        State(app): State<Arc<App>>,
        Json(body): Json<TimelineBody>,
    ) -> Response {
        let mut edits = std::collections::BTreeMap::new();
        for (key, v) in body.edits {
            match edit_from(v) {
                Ok(e) => {
                    edits.insert(key, e);
                }
                Err(why) => return (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
            }
        }
        let mut clips = std::collections::BTreeMap::new();
        // The storyline's clips (not its pictures), the separated sounds' (`audio`) and the video overlays'.
        for key in body.project.clip_keys() {
            // One this server hasn't is named, with any others, by the export's own check.
            if let Some(c) = clip_for(&app, &key).await {
                clips.insert(key, c);
            }
        }
        // Clips the phone says are films of its takes filed here: each developed here first, in the same job, as an
        // export by id does.
        let pictures = super::timelines::pictures_of(&app, &body.project).await;
        let missing = body.project.missing(|k| clips.contains_key(k));
        let pending = super::timelines::pending::find(&app, &body.project, &missing);
        if !pending.is_empty() {
            return super::timelines::respond(super::timelines::pending::start(
                &app,
                body.project,
                clips,
                edits,
                pictures,
                body.codec,
                "/api/device/video/jobs",
                pending,
            ));
        }
        super::timelines::respond(super::timelines::start(
            &app,
            &body.project,
            &clips,
            &edits,
            &pictures,
            body.codec,
            "/api/device/video/jobs",
        ))
    }

    /// `GET /api/device/video/jobs/{id}`: where a job stands, for polling: `state` (`queued`, `running`, `done`,
    /// `failed`), `stage` and `done` (0…1) while it runs, then `file` and `bytes`, or `error`.
    pub async fn job(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
        let Some(job) = crate::export::job_for(&app, &id) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Some((kind, data)) = job.last() else {
            return Json(json!({ "jobId": id, "state": "queued", "done": 0.0 })).into_response();
        };
        let out = match kind.as_str() {
            "progress" => {
                json!({ "jobId": id, "state": "running", "stage": data["stage"], "done": data["overall"] })
            }
            "done" => json!({
                "jobId": id, "state": "done", "done": 1.0, "file": data["file"], "bytes": data["bytes"],
                "width": data["width"], "height": data["height"], "download": data["download"],
                "key": data["key"], "steady": data["steady"],
            }),
            "failed" => json!({ "jobId": id, "state": "failed", "error": data["message"] }),
            _ => json!({ "jobId": id, "state": "queued", "done": 0.0 }),
        };
        Json(out).into_response()
    }

    /// `GET /api/device/video/jobs/{id}/file`: the result, with ranges, offered as a file.
    pub async fn job_file(
        State(app): State<Arc<App>>,
        Path(id): Path<String>,
        headers: HeaderMap,
    ) -> Response {
        movie(&app, &id, true, &headers).await
    }

    /// What `GET /api/device/capabilities` says of video: each piece of the phone's video work this server takes.
    /// `formats`: module `video-formats` (Apple Log and Apple Log 2 rendered); `codecs`: what a film can be
    /// encoded as here (`hevc` where the GPU encodes it); `transform`: a timeline's export places each picture by its
    /// item's `transform` and the timeline's `fill`, as the phone does; `overlays`: it lays the timeline's overlays
    /// over the storyline as the phone composes them (docs/VIDEO.md, "Overlays"); `speed` and `fades`: it plays each
    /// clip at its speed and fades clips, sounds and overlays as the phone does (docs/VIDEO.md, "Speed and fades");
    /// `lanesBelow`: it lays overlays on lanes under the storyline (a negative `lane`) beneath it; `storylinePictures`:
    /// it shows a picture in the storyline (an item's `"kind": "picture"`) for its stretch (docs/VIDEO.md, "Lanes
    /// under the storyline" and "Pictures in the storyline"); `laneSpeeds`: it plays a video overlay at its own
    /// `speed` and leaves its sound to the timeline's `audio` where it is `sound_apart` (docs/VIDEO.md, "Lane clips
    /// at their speed"); `laneGrades`: it grades a video overlay by its own `grade` where it has one, as a storyline
    /// item's, and by its clip's otherwise (docs/VIDEO.md, "A clip's grade"; PEER S-73).
    pub fn capabilities(app: &App) -> serde_json::Value {
        let _ = app;
        let codecs: Vec<Codec> = [Codec::Av1, Codec::Hevc]
            .into_iter()
            .filter(|c| c.available())
            .collect();
        json!({
            "render": true, "develop": true, "steady": cfg!(feature = "video-steady"),
            "timelines": cfg!(feature = "video-editor"), "formats": cfg!(feature = "video-formats"),
            "codecs": codecs, "transform": cfg!(feature = "video-editor"),
            "overlays": cfg!(feature = "video-editor"), "titles": cfg!(feature = "video-editor"),
            "speed": cfg!(feature = "video-editor"), "fades": cfg!(feature = "video-editor"),
            "lanesBelow": cfg!(feature = "video-editor"), "storylinePictures": cfg!(feature = "video-editor"),
            "laneSpeeds": cfg!(feature = "video-editor"), "laneGrades": cfg!(feature = "video-editor"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phones_videos_folder_is_read_once() {
        let mut config = crate::config::Config::default();
        config.video.folders = vec!["/films".into()];
        #[cfg(feature = "devices")]
        {
            config.devices.videos = Some("/videos".into());
            assert_eq!(
                folders(&config),
                [PathBuf::from("/films"), "/videos".into()]
            );
            config.video.folders.push("/videos".into());
        }
        let n = folders(&config).len();
        assert_eq!(n, config.video.folders.len());
    }

    /// The phone's edit is read as the server keeps one, and what it can't render yet is refused, not dropped.
    #[cfg(feature = "devices")]
    #[test]
    fn a_phones_edit_is_read_or_refused() {
        use device::edit_from;
        let e =
            edit_from(json!({ "inS": 1.0, "turns": 1, "volumeDb": -6.0, "still": "abc" })).unwrap();
        assert_eq!(
            (e.in_s, e.turns, e.volume_db, e.still),
            (1.0, 1, -6.0, None)
        );
        assert!(edit_from(json!(null)).unwrap().is_identity());
        assert!(edit_from(json!({ "steady": null })).is_ok());
        let steadied = edit_from(
            json!({ "steady": { "times": [0.0], "dx": [0.0], "dy": [0.0], "zoom": 1.0 } }),
        );
        // Without the module a steadying is refused, naming it; with it, read as the phone keeps it.
        if cfg!(feature = "video-steady") {
            assert_eq!(steadied.unwrap().steady.unwrap().zoom, 1.0);
        } else {
            assert!(steadied.unwrap_err().contains("video-steady"));
        }
        assert!(edit_from(json!({ "turns": "four" })).is_err());
    }

    /// Grade this frame on a clip graded already: the frame's edit starts at the clip's grade, a version of its own
    /// that the editor's history begins with over the frame as it came, made again only where it isn't there; a
    /// clip with none starts it as it came (PEER S-73).
    #[tokio::test]
    async fn a_frame_to_grade_starts_at_the_clips_grade() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        let app = App::new(config).unwrap();
        let dir = stills_root(&app.config).mount.join("k");
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("clip-1000ms.png");
        std::fs::write(&png, b"a frame").unwrap();
        let asset = "f".repeat(40);
        let rec = crate::AssetRecord {
            path: png.clone(),
            file_name: "clip-1000ms.png".into(),
        };
        app.store.put("assets", &asset, &rec).await.unwrap();
        let mut graded = tonality_color::EditParams::default();
        graded.exposure.ev = 0.6;

        assert!(seed(&app, &asset, Some(&graded)).await.is_ok());
        let doc = tonality_xmp::SidecarDoc::load(&png).unwrap();
        assert_eq!(doc.edit(), graded, "it opens at the clip's grade");
        let h = doc.history();
        assert_ne!(h.head, tonality_xmp::history::ORIGINAL);
        assert_eq!(h.edit_of(&h.head).unwrap(), graded);
        assert!(
            tonality_video::edit::is_identity_grade(
                &h.edit_of(tonality_xmp::history::ORIGINAL).unwrap()
            ),
            "under it, the frame as it came"
        );
        let head = h.head.clone();
        assert!(seed(&app, &asset, Some(&graded)).await.is_ok());
        assert_eq!(
            tonality_xmp::SidecarDoc::load(&png).unwrap().history().head,
            head,
            "already there: nothing added"
        );
        assert!(seed(&app, &asset, None).await.is_ok());
        let again = tonality_xmp::SidecarDoc::load(&png).unwrap();
        assert!(
            tonality_video::edit::is_identity_grade(&again.edit()),
            "none: as it came"
        );
        assert_ne!(again.history().head, head);
    }

    /// Saving a grade writes `grade` and clears an old edit's still, whoever saves it; a page's other change of
    /// such an edit keeps its still (its grade still read from it); nothing sets one; an identity grade is kept as
    /// none (PEER S-73).
    #[test]
    fn a_grade_saved_is_the_clips_and_its_still_goes() {
        let mut graded = tonality_color::EditParams::default();
        graded.exposure.ev = 0.6;
        let old = ClipEdit {
            still: Some("old".into()),
            ..ClipEdit::default()
        };
        let from_page = saved_edit(
            &old,
            ClipEdit {
                grade: Some(graded.clone()),
                still: Some("old".into()),
                ..ClipEdit::default()
            },
        );
        assert_eq!(
            (from_page.grade, from_page.still),
            (Some(graded.clone()), None)
        );
        let from_phone = saved_edit(
            &old,
            ClipEdit {
                grade: Some(graded.clone()),
                ..ClipEdit::default()
            },
        );
        assert_eq!((from_phone.grade, from_phone.still), (Some(graded), None));
        let muted = saved_edit(
            &old,
            ClipEdit {
                muted: true,
                still: Some("old".into()),
                ..ClipEdit::default()
            },
        );
        assert_eq!((muted.muted, muted.still.as_deref()), (true, Some("old")));
        let left_out = saved_edit(
            &old,
            ClipEdit {
                muted: true,
                ..ClipEdit::default()
            },
        );
        assert_eq!(left_out.still, None);
        let made_up = saved_edit(
            &ClipEdit::default(),
            ClipEdit {
                still: Some("new".into()),
                ..ClipEdit::default()
            },
        );
        assert_eq!(made_up.still, None, "a save never sets one");
        let identity = saved_edit(
            &old,
            ClipEdit {
                grade: Some(tonality_color::EditParams::default()),
                ..ClipEdit::default()
            },
        );
        assert!(identity.is_identity(), "as it came: {identity:?}");
    }

    /// A person's edits are their own: the record's id is theirs and the clip's.
    #[test]
    fn edits_are_kept_per_person() {
        let key = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(edit_id(key), format!("{}_{key}", crate::person::LOCAL));
    }

    /// The server's own preview is asked for with `own=1`; otherwise Immich's encode is played where there is one.
    #[test]
    fn the_servers_own_preview_is_asked_for_by_name() {
        let asked = |uri: &str| {
            Query::<ProxyQuery>::try_from_uri(&uri.parse().unwrap())
                .unwrap()
                .0
                .own
        };
        assert!(!asked("/api/video/clips/k/proxy.mp4"));
        assert!(asked("/api/video/clips/k/proxy.mp4?own=1"));
        assert!(asked("/api/video/clips/k/proxy?own=true"));
        assert!(!asked("/api/video/clips/k/proxy?own=0"));
    }
}
