// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Video (module `video`, docs/VIDEO.md): the footage this server reads, each clip's own edit, and its render. The
//! folders are `[video] folders` and the phone's videos folder (`[devices] videos`), read only: nothing here writes
//! beside a film. A clip's edit is kept per person in the state directory; the worker makes its poster, its proxy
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
use tonality_video::library::Library;
use tonality_video::media::{self, Clip};

use crate::App;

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
    Library::new(folders(config), config.server.state_dir.join("video"))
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

/// The clip behind `key`, scanning once more if it isn't known yet (a film that has just arrived).
async fn clip_for(app: &Arc<App>, key: &str) -> Option<Clip> {
    if !media::is_key(key) {
        return None;
    }
    if let Some(c) = app.video.get(key) {
        return Some(c);
    }
    scan(app).await.ok()?;
    app.video.get(key)
}

async fn scan(app: &Arc<App>) -> anyhow::Result<usize> {
    let app = app.clone();
    tokio::task::spawn_blocking(move || app.video.scan()).await?
}

/// What the worker is sent for a clip: where it is, what it is, and its edit.
fn clip_body(app: &App, clip: &Clip, edit: &ClipEdit) -> serde_json::Value {
    json!({ "path": app.video.source_path(clip), "clip": clip, "edit": edit })
}

/// The edit with its grade as it stands: a still's edit, read from its sidecar, when the grade is made on one.
async fn resolved(app: &Arc<App>, mut edit: ClipEdit) -> ClipEdit {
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

/// `GET /api/video/clips`: every clip, the latest first.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    if let Err(e) = scan(&app).await {
        return crate::internal(e);
    }
    Json(json!({
        "clips": app.video.list(),
        "folders": app.video.folders.len(),
    }))
    .into_response()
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
}

/// `POST /api/video/clips/{key}/still`: the frame at `at` kept as the grade's still, in the stills' root, and opened
/// as a photo: answered with its asset key, for the photo editor. The clip's grade is that photo's edit from now on.
pub async fn still(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(body): Json<StillBody>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !clip.colour.renderable() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("{} footage can't be graded yet", clip.colour.label()),
        )
            .into_response();
    }
    if !body.at.is_finite() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let at = body.at.clamp(0.0, clip.duration.max(0.0));
    let mut edit = edit_of(&app, &clip).await;
    let stem = clip
        .name
        .rsplit_once('.')
        .map_or(clip.name.as_str(), |(s, _)| s);
    let dir = stills_root(&app.config).mount.join(&clip.key);
    let name = format!("{stem}-{:.0}ms.png", at * 1000.0);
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
    edit.still = Some(asset.clone());
    edit.grade_from = Some(at);
    if let Err(e) = app.store.put(EDITS, &edit_id(&clip.key), &edit).await {
        return crate::internal(e);
    }
    Json(json!({ "assetKey": asset, "edit": edit })).into_response()
}

/// `PUT /api/video/clips/{key}/edit`: the clip's edit, made sane and kept; answered with what was kept.
pub async fn put_edit(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(edit): Json<ClipEdit>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let edit = edit.clamped(clip.duration);
    let id = edit_id(&clip.key);
    let saved = if edit.is_identity() {
        app.store.delete(EDITS, &id).await;
        Ok(())
    } else {
        app.store.put(EDITS, &id, &edit).await
    };
    match saved {
        Ok(()) => Json(edit).into_response(),
        Err(e) => crate::internal(e),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosterQuery {
    /// Seconds into the file; the clip's in point when absent.
    at: Option<f64>,
    long_edge: Option<u32>,
    /// The edit's version, as the page names it: set, the poster is that edit's for good and may be kept.
    v: Option<String>,
}

/// `GET /api/video/clips/{key}/poster`: a frame of the clip through its edit, as a JPEG.
pub async fn poster(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<PosterQuery>,
) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let edit = resolved(&app, edit_of(&app, &clip).await).await;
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

/// `POST /api/video/clips/{key}/proxy`: where the clip's preview stands, starting it when there is none.
pub async fn proxy(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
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

/// `GET /api/video/clips/{key}/proxy.mp4`: the preview, with ranges.
pub async fn proxy_file(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !media::is_key(&key) {
        return StatusCode::NOT_FOUND.into_response();
    }
    relay_ranged(&app, &format!("/v1/video/proxy/{key}"), &headers).await
}

/// `GET /api/video/clips/{key}/source`: the film itself, with ranges, for a browser that can play it.
pub async fn source(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    req: Request,
) -> Response {
    use tower::ServiceExt;
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = app.video.source_path(&clip);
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
async fn relay_ranged(app: &App, path: &str, headers: &HeaderMap) -> Response {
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
struct Started {
    job_id: String,
    file: String,
}

/// `POST /api/video/clips/{key}/render`: the clip rendered through its edit into an HLG movie. Answered with the
/// job at once; its progress is an export's (`/api/exports/{id}/events`), and the movie is
/// `/api/video/renders/{id}/file`.
pub async fn render(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !clip.colour.renderable() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("{} footage can't be rendered yet", clip.colour.label()),
        )
            .into_response();
    }
    let edit = resolved(&app, edit_of(&app, &clip).await).await;
    let stem = clip
        .name
        .rsplit_once('.')
        .map_or(clip.name.as_str(), |(s, _)| s);
    let file = format!("{stem}-edit.mp4");
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let mut body = clip_body(&app, &clip, &edit);
    body["jobId"] = json!(job.id);
    body["fileName"] = json!(file);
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
                    "download": format!("/api/video/renders/{}/file", job2.id),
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
    (
        StatusCode::ACCEPTED,
        Json(Started {
            job_id: job.id.clone(),
            file,
        }),
    )
        .into_response()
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
    let Some(job) = crate::export::job_for(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(name) = job
        .done()
        .and_then(|d| d["file"].as_str().map(String::from))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut resp = relay_ranged(&app, &format!("/v1/video/outbox/{id}/{name}"), &headers).await;
    if q.download.is_some() {
        resp.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            crate::export::attachment(&name),
        );
    }
    resp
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

    /// A person's edits are their own: the record's id is theirs and the clip's.
    #[test]
    fn edits_are_kept_per_person() {
        let key = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(edit_id(key), format!("{}_{key}", crate::person::LOCAL));
    }
}
