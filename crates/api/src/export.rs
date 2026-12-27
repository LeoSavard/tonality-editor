// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Export jobs. `POST /api/exports` creates a job (or returns an identical earlier version); the render runs in
//! the worker whether or not anyone is watching; `GET /api/exports/{id}/events` streams progress as SSE with
//! replay from `Last-Event-ID`. The finished file waits in the worker's outbox for the browser to download it.

use crate::{App, AssetRecord, store::random_hex};
use anyhow::{Context, Result, bail};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tonality_color::{DisplaySpace, EditParams};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    pub asset_key: String,
    pub edit_etag: String,
    #[serde(default = "jpeg")]
    pub format: String,
    #[serde(default)]
    pub color_space: DisplaySpace,
    #[serde(default = "quality")]
    pub quality: u8,
    #[serde(default)]
    pub long_edge: Option<u32>,
    /// Where the render goes (module `immich`): into the library, to this device, or both.
    #[cfg(feature = "immich")]
    #[serde(default)]
    pub destination: crate::immich_source::Destination,
}

fn jpeg() -> String {
    "jpeg".into()
}
fn quality() -> u8 {
    92
}

#[derive(Clone, Debug, Serialize)]
struct JobEvent {
    id: u64,
    kind: String,
    data: Value,
}

pub(crate) struct Job {
    pub id: String,
    /// Who started it (`person::id()`): the only one it answers.
    person: String,
    created: std::time::Instant,
    events: Mutex<Vec<JobEvent>>,
    notify: tokio::sync::Notify,
    /// Cancelled by the person (a timeline's export, `DELETE …/exports/{job}`, module `video-editor`): whatever runs
    /// it stops.
    #[cfg_attr(not(feature = "video-editor"), allow(dead_code))]
    cancelled: std::sync::atomic::AtomicBool,
    #[cfg_attr(not(feature = "video-editor"), allow(dead_code))]
    stop: tokio::sync::Notify,
}

impl Job {
    /// Cancel the job, if it hasn't finished: answers whether it was still running.
    #[cfg_attr(not(feature = "video-editor"), allow(dead_code))]
    pub(crate) fn cancel(&self) -> bool {
        if self.finished() {
            return false;
        }
        self.cancelled
            .store(true, std::sync::atomic::Ordering::SeqCst);
        // `notify_one` keeps its permit when no one waits yet, so a cancel is never missed.
        self.stop.notify_one();
        true
    }

    /// Whether the job was cancelled.
    #[cfg_attr(not(feature = "video-editor"), allow(dead_code))]
    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Resolves once the job is cancelled: raced against the work, which is dropped then.
    #[cfg_attr(not(feature = "video-editor"), allow(dead_code))]
    pub(crate) async fn stopped(&self) {
        if !self.is_cancelled() {
            self.stop.notified().await;
        }
    }

    pub(crate) fn push(&self, kind: &str, data: Value) {
        let mut ev = self.events.lock().unwrap();
        let id = ev.len() as u64 + 1;
        ev.push(JobEvent {
            id,
            kind: kind.into(),
            data,
        });
        drop(ev);
        self.notify.notify_waiters();
    }

    /// The job's latest event: its kind and what it said (the phone's video jobs, polled).
    #[cfg(all(feature = "devices", feature = "video"))]
    pub(crate) fn last(&self) -> Option<(String, Value)> {
        self.events
            .lock()
            .unwrap()
            .last()
            .map(|e| (e.kind.clone(), e.data.clone()))
    }

    /// The job's events after the first `after`: each kind and what it said (a job followed by another, as a
    /// timeline's export follows a take's develop).
    #[cfg(all(feature = "devices", feature = "video-editor"))]
    pub(crate) fn since(&self, after: usize) -> Vec<(String, Value)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .skip(after)
            .map(|e| (e.kind.clone(), e.data.clone()))
            .collect()
    }

    /// The job's latest event, its kind and what it said: where a timeline's export stands.
    #[cfg(feature = "video-editor")]
    pub(crate) fn last_event(&self) -> Option<(String, Value)> {
        self.events
            .lock()
            .unwrap()
            .last()
            .map(|e| (e.kind.clone(), e.data.clone()))
    }

    /// What the job's `done` event said, once it has.
    pub(crate) fn done(&self) -> Option<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .find(|e| e.kind == "done")
            .map(|e| e.data.clone())
    }

    fn finished(&self) -> bool {
        self.events
            .lock()
            .unwrap()
            .last()
            .is_some_and(|e| e.kind == "done" || e.kind == "failed")
    }
}

#[derive(Default)]
pub struct Jobs {
    by_id: Mutex<HashMap<String, Arc<Job>>>,
    by_idempotency: Mutex<HashMap<String, String>>,
    /// Asset keys with an export being numbered, so two taps can't claim the same version.
    numbering: Mutex<HashSet<String>>,
}

/// How long a finished job stays answerable — the worker's outbox keeps its file this long too, so the
/// download link and the job that names it expire together.
const JOB_TTL: Duration = Duration::from_secs(24 * 3600);

impl Jobs {
    /// A job for whoever is asking, kept as an export's: `/api/exports/{id}` and its events answer it, and the
    /// sweep drops it a day after it ends. Other modules' jobs (`video`) are started here.
    pub(crate) fn start(&self) -> Arc<Job> {
        let job = Arc::new(Job {
            id: random_hex(16),
            person: crate::person::id(),
            created: std::time::Instant::now(),
            events: Mutex::new(Vec::new()),
            notify: tokio::sync::Notify::new(),
            cancelled: std::sync::atomic::AtomicBool::new(false),
            stop: tokio::sync::Notify::new(),
        });
        self.by_id
            .lock()
            .unwrap()
            .insert(job.id.clone(), job.clone());
        job
    }

    /// Forget finished jobs older than `JOB_TTL`. Nothing else ever removed one, so every export since the
    /// api started stayed in memory with its whole event log.
    pub fn sweep(&self) -> usize {
        let mut by_id = self.by_id.lock().unwrap();
        let before = by_id.len();
        by_id.retain(|_, j| !(j.finished() && j.created.elapsed() > JOB_TTL));
        self.by_idempotency
            .lock()
            .unwrap()
            .retain(|_, id| by_id.contains_key(id));
        before - by_id.len()
    }
}

fn file_stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// The render a request asks for, in the shape `sc:Exports` records it, so one definition of "the same
/// render" (`tonality_xmp::same_render`) serves both looking an export up and recording it.
fn render_of(req: &ExportRequest) -> Value {
    json!({
        "editEtag": req.edit_etag, "format": req.format, "colorSpace": req.color_space,
        "quality": req.quality, "longEdge": req.long_edge,
    })
}

/// The version number an edit's exports share. A version is the **edit**, not the file: the same edit
/// exported again — another format, another size — keeps its number, and only an edit
/// that has never been exported takes the next one.
fn version_for(exports: &[Value], edit_etag: &str) -> u64 {
    exports
        .iter()
        .find(|e| e["editEtag"] == edit_etag)
        .and_then(|e| e["version"].as_u64())
        .unwrap_or_else(|| {
            exports
                .iter()
                .filter_map(|e| e["version"].as_u64())
                .max()
                .unwrap_or(0)
                + 1
        })
}

/// The extension of a file in `format`, one `create` takes.
fn extension(format: &str) -> &'static str {
    match format {
        "tiff" => "tif",
        "png" => "png",
        _ => "jpg",
    }
}

/// What a file name says beyond its version. The plain name is the full-size sRGB JPEG at the default
/// quality; anything else names how it differs, so one version's files sit side by side in a
/// folder instead of two renders claiming the same name.
fn settings_suffix(req: &ExportRequest) -> String {
    let mut s = String::new();
    if let Some(edge) = req.long_edge {
        s += &format!("-{edge}px");
    }
    match req.color_space {
        DisplaySpace::DisplayP3 => s += "-p3",
        DisplaySpace::Rec2020 => s += "-rec2020",
        DisplaySpace::Srgb => {}
    }
    if req.format == "jpeg" && req.quality != quality() {
        s += &format!("-q{}", req.quality);
    }
    s
}

/// A virtual copy's name as part of a file name: `-` and its letters and digits, lower-case, `-` between words.
fn copy_suffix(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        String::new()
    } else {
        format!("-{}", words.join("-"))
    }
}

pub async fn create(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Json(mut req): Json<ExportRequest>,
) -> Response {
    // A virtual copy exports its own edit, under its own name; everything else is the photo's.
    let Some((key, copy)) =
        crate::split_key(&req.asset_key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    req.asset_key = key;
    let Some(rec) = crate::asset_for(&app, &req.asset_key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !matches!(req.format.as_str(), "jpeg" | "png" | "tiff") {
        return (StatusCode::BAD_REQUEST, "format must be jpeg, png or tiff").into_response();
    }
    // A PNG and a 16-bit TIFF have no quality, but the sheet keeps whatever the last JPEG used and sends it anyway.
    // Left alone it would make two identical TIFFs two different renders under one file name.
    if req.format != "jpeg" {
        req.quality = quality();
    }
    let idem = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        // Per person: two people's keys never name one job.
        .map(|k| format!("{}:{k}", crate::person::id()));
    if let Some(k) = &idem
        && let Some(id) = app.jobs.by_idempotency.lock().unwrap().get(k).cloned()
    {
        return (StatusCode::ACCEPTED, Json(json!({ "jobId": id }))).into_response();
    }

    let path = rec.path.clone();
    let doc = match tokio::task::spawn_blocking(move || tonality_xmp::SidecarDoc::load(&path)).await
    {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => return crate::internal(e),
        Err(e) => return crate::internal(e.into()),
    };
    let edit = match doc.edit_for(copy.as_deref()) {
        Ok(e) => e,
        Err(e) => return (StatusCode::NOT_FOUND, format!("{e}")).into_response(),
    };
    let etag = tonality_xmp::etag_of(&edit);
    // Never edited: the default edit, and not a virtual copy's (`run`).
    let unedited = copy.is_none() && etag == tonality_xmp::etag_of(&EditParams::default());
    let copy_name = copy
        .as_deref()
        .and_then(|id| doc.history().copy(id).map(|c| c.name.clone()));
    if etag != req.edit_etag {
        return (
            StatusCode::CONFLICT,
            "Save your edit before exporting; the sidecar has changed.",
        )
            .into_response();
    }
    // An identical export already in `sc:Exports` is rendered again — the file is not kept here once it has
    // been downloaded — and keeps its version number and its name.
    let exports = doc.exports();
    let render = render_of(&req);
    let already = exports
        .iter()
        .find(|e| tonality_xmp::same_render(e, &render))
        .cloned();
    if !app
        .jobs
        .numbering
        .lock()
        .unwrap()
        .insert(req.asset_key.clone())
    {
        return (
            StatusCode::CONFLICT,
            "An export of this photo is being prepared; try again in a moment.",
        )
            .into_response();
    }
    let version = version_for(&exports, &req.edit_etag);
    let ext = extension(&req.format);
    // A render that was recorded before keeps the name it was recorded under, whatever the naming rule was then.
    let file_name = already
        .as_ref()
        .and_then(|e| e["file"].as_str().map(String::from))
        .unwrap_or_else(|| {
            format!(
                "{}{}-v{version}{}.{ext}",
                file_stem(&rec.file_name),
                copy_name.as_deref().map(copy_suffix).unwrap_or_default(),
                settings_suffix(&req)
            )
        });

    let job = app.jobs.start();
    if let Some(k) = idem {
        app.jobs
            .by_idempotency
            .lock()
            .unwrap()
            .insert(k, job.id.clone());
    }
    job.push("queued", json!({ "version": version, "file": file_name }));
    let (app2, job2, name2) = (app.clone(), job.clone(), file_name.clone());
    // As whoever started it: a module may act for them once it is rendered (module `immich`: their library).
    crate::person::spawn(async move {
        let outcome = run(
            &app2, &job2, &rec, &req, edit, unedited, version, &name2, already,
        )
        .await;
        app2.jobs.numbering.lock().unwrap().remove(&req.asset_key);
        if let Err(e) = outcome {
            tracing::error!("export {}: {e:#}", job2.id);
            job2.push(
                "failed",
                json!({ "message": format!("{e:#}"), "retryable": true }),
            );
        }
    });
    (
        StatusCode::ACCEPTED,
        Json(json!({ "jobId": job.id, "version": version, "file": file_name })),
    )
        .into_response()
}

#[allow(clippy::too_many_arguments)]
async fn run(
    app: &Arc<App>,
    job: &Job,
    rec: &AssetRecord,
    req: &ExportRequest,
    edit: EditParams,
    unedited: bool,
    version: u64,
    file_name: &str,
    recorded: Option<Value>,
) -> Result<()> {
    let sidecar = json!({
        "processVersion": tonality_color::params::PROCESS_VERSION,
        "sourceSha1": req.asset_key,
        "version": version,
        "editEtag": req.edit_etag,
        "edit": edit,
    });
    // `unedited`: a photo never edited is exported as the editor opens it where its file asks for a crop, which
    // the worker, having the file, sees to (`tonality_worker::export::Rendering::starting`).
    let body = json!({
        "jobId": job.id, "path": rec.path, "fileName": file_name, "edit": edit, "format": req.format,
        "colorSpace": req.color_space, "quality": req.quality, "longEdge": req.long_edge, "sidecar": sidecar,
        "key": req.asset_key, "unedited": unedited,
    });
    let resp = app
        .http
        .post(app.worker("/v1/render"))
        .json(&body)
        .send()
        .await
        .context("reaching the worker")?;
    if !resp.status().is_success() {
        bail!("{}", resp.text().await.unwrap_or_default());
    }
    let done = relay_progress(resp, job).await?;
    let delivered = crate::hooks::deliver(app, job, rec, req, file_name, recorded.as_ref()).await?;

    // Nothing to record when the entry already says everything this export did; a delivery that has just given
    // an earlier render its place elsewhere (module `immich`) fills that entry in.
    if recorded.is_none() || delivered.immich_asset_id.is_some() {
        let mut entry = json!({
            "version": version, "editEtag": req.edit_etag, "file": file_name, "format": req.format,
            "colorSpace": req.color_space, "quality": req.quality, "longEdge": req.long_edge,
            "fileSha1": done["sha1"],
            "exported": recorded.as_ref().map_or_else(|| Value::from(tonality_xmp::utc_now()), |e| e["exported"].clone()),
        });
        if let Some(id) = &delivered.immich_asset_id {
            entry["immichAssetId"] = json!(id);
        }
        let roots = app.config.canonical_mounts();
        let path = rec.path.clone();
        // The render is not lost when the sidecar can't be written, so this one failure is reported and stepped
        // over rather than failing the job: the photo's version history misses an entry, and the file the
        // person asked for still arrives.
        let saved = tokio::task::spawn_blocking(move || {
            tonality_xmp::update(&path, &roots, |d| {
                d.record_export(entry.clone());
                Ok(())
            })
        })
        .await?;
        if let Err(e) = saved {
            tracing::error!(
                "recording export v{version} of {}: {e:#}",
                rec.path.display()
            );
            job.push("warning", json!({ "message": format!("{e}") }));
        }
    }

    // The outbox copy is what `GET /api/exports/{id}/file` serves; the worker sweeps it a day later. Where nothing
    // wants it (delivered elsewhere, this device not asking), it goes now.
    let download = delivered
        .to_device
        .then(|| format!("/api/exports/{}/file", job.id));
    if download.is_none() {
        let _ = app
            .http
            .delete(app.worker(&format!("/v1/outbox/{}", job.id)))
            .send()
            .await;
    }
    let mut finished = json!({ "version": version, "file": file_name, "bytes": done["bytes"], "width": done["width"], "height": done["height"], "download": download });
    if let Some(id) = &delivered.immich_asset_id {
        finished["immichAssetId"] = json!(id);
    }
    job.push("done", finished);
    Ok(())
}

/// The worker's progress (ndjson: `stage`, `done`, `failed`) relayed into `job`, until its `done`, which is returned.
pub(crate) async fn relay_progress(resp: reqwest::Response, job: &Job) -> Result<Value> {
    relay_progress_within(resp, job, 0.0, 1.0).await
}

/// `relay_progress`, for a job of which the worker's part is one step: its `overall` is placed in the job's from
/// `from`, over `share` of it.
pub(crate) async fn relay_progress_within(
    resp: reqwest::Response,
    job: &Job,
    from: f64,
    share: f64,
) -> Result<Value> {
    let mut stream = resp.bytes_stream();
    let mut buf = Vec::new();
    let mut done: Option<Value> = None;
    while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk?);
        while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=nl).collect();
            let v: Value = serde_json::from_slice(&line)?;
            match v["event"].as_str() {
                Some("stage") => {
                    let overall = v["overall"]
                        .as_f64()
                        .map_or(v["overall"].clone(), |o| json!(from + share * o));
                    job.push(
                        "progress",
                        json!({ "stage": v["stage"], "overall": overall }),
                    )
                }
                Some("done") => done = Some(v),
                Some("failed") => bail!("{}", v["message"].as_str().unwrap_or("render failed")),
                _ => {}
            }
        }
    }
    done.context("the worker stopped before finishing")
}

/// Job `id`, if whoever is asking started it.
pub(crate) fn job_for(app: &App, id: &str) -> Option<Arc<Job>> {
    let job = app.jobs.by_id.lock().unwrap().get(id).cloned()?;
    (job.person == crate::person::id()).then_some(job)
}

pub async fn status(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(job) = job_for(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let events = job.events.lock().unwrap().clone();
    Json(json!({ "jobId": id, "last": events.last(), "finished": job.finished() })).into_response()
}

pub async fn events(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(job) = job_for(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let after = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let stream =
        futures_util::stream::unfold((job, after, false), |(job, mut sent, ended)| async move {
            if ended {
                return None;
            }
            loop {
                let waiter = job.clone();
                let notified = waiter.notify.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                let next = job
                    .events
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|e| e.id > sent)
                    .cloned();
                if let Some(e) = next {
                    sent = e.id;
                    let terminal = e.kind == "done" || e.kind == "failed";
                    let event = Event::default()
                        .id(e.id.to_string())
                        .event(e.kind)
                        .json_data(e.data)
                        .unwrap();
                    return Some((
                        Ok::<_, std::convert::Infallible>(event),
                        (job, sent, terminal),
                    ));
                }
                notified.await;
            }
        });
    Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response()
}

/// Download a finished export.
pub async fn file(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(job) = job_for(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let done = job.done();
    let Some(name) = done
        .as_ref()
        .and_then(|d| d["file"].as_str())
        .map(String::from)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut resp = crate::relay(
        app.http
            .get(app.worker(&format!("/v1/outbox/{id}/{name}")))
            .send()
            .await,
    )
    .await;
    let ct = match name.rsplit_once('.') {
        Some((_, "tif")) => "image/tiff",
        Some((_, "png")) => "image/png",
        _ => "image/jpeg",
    };
    resp.headers_mut()
        .insert("content-type", ct.parse().unwrap());
    resp.headers_mut()
        .insert("content-disposition", attachment(&name));
    resp
}

/// `Content-Disposition` for a download named after the original. The quoted `filename` alone mangled any
/// non-ASCII name (browsers read it as Latin-1) and broke on a `"`; RFC 6266 has browsers prefer the UTF-8
/// `filename*`, and the plain one stays as an ASCII fallback.
pub(crate) fn attachment(name: &str) -> axum::http::HeaderValue {
    let fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    axum::http::HeaderValue::from_str(&format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}"
    ))
    .expect("ASCII only")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_jobs_expire_and_running_ones_stay() {
        let jobs = Jobs::default();
        let job = |id: &str, age: Duration, kind: &str| {
            let j = Arc::new(Job {
                id: id.into(),
                person: crate::person::LOCAL.into(),
                created: std::time::Instant::now() - age,
                events: Mutex::default(),
                notify: Default::default(),
                cancelled: Default::default(),
                stop: Default::default(),
            });
            j.push(kind, json!({}));
            jobs.by_id.lock().unwrap().insert(id.into(), j);
            jobs.by_idempotency
                .lock()
                .unwrap()
                .insert(format!("u:{id}"), id.into());
        };
        let day = Duration::from_secs(25 * 3600);
        job("old-done", day, "done");
        job("old-running", day, "progress");
        job("new-done", Duration::ZERO, "done");
        assert_eq!(jobs.sweep(), 1);
        assert!(!jobs.by_id.lock().unwrap().contains_key("old-done"));
        assert_eq!(jobs.by_idempotency.lock().unwrap().len(), 2);
    }

    #[test]
    fn download_names_survive_accents_and_quotes() {
        assert_eq!(
            attachment("IMG_1-v2.jpg").to_str().unwrap(),
            "attachment; filename=\"IMG_1-v2.jpg\"; filename*=UTF-8''IMG_1-v2.jpg"
        );
        assert_eq!(
            attachment("Été \"1\".jpg").to_str().unwrap(),
            "attachment; filename=\"_t_ _1_.jpg\"; filename*=UTF-8''%C3%89t%C3%A9%20%221%22.jpg"
        );
    }

    fn request(json: &str) -> ExportRequest {
        serde_json::from_str(json).unwrap()
    }

    /// A version is the edit. Exporting the same edit again — another size, another format, another place —
    /// reuses its number; only an edit that has never been exported takes the next one.
    #[test]
    fn a_version_numbers_the_edit_not_the_export() {
        let exports = vec![
            json!({ "version": 1, "editEtag": "aaa", "format": "jpeg" }),
            json!({ "version": 1, "editEtag": "aaa", "format": "tiff" }),
            json!({ "version": 2, "editEtag": "bbb", "format": "jpeg" }),
        ];
        assert_eq!(version_for(&exports, "aaa"), 1);
        assert_eq!(
            version_for(&exports, "bbb"),
            2,
            "an edit gone back to keeps the number it had"
        );
        assert_eq!(version_for(&exports, "ccc"), 3);
        assert_eq!(version_for(&[], "aaa"), 1);
    }

    /// Two renders of one version must not claim one name: everything that changes the bytes and isn't the
    /// version or the extension says so in the file name.
    #[test]
    fn settings_that_change_the_file_change_its_name() {
        let name = |json: &str| {
            let req = request(json);
            format!(
                "DSC_1234-v1{}.{}",
                settings_suffix(&req),
                extension(&req.format)
            )
        };
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b"}"#),
            "DSC_1234-v1.jpg"
        );
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","format":"tiff"}"#),
            "DSC_1234-v1.tif"
        );
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","format":"png","longEdge":1024,"quality":80}"#),
            "DSC_1234-v1-1024px.png"
        );
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","longEdge":2048}"#),
            "DSC_1234-v1-2048px.jpg"
        );
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","colorSpace":"display-p3"}"#),
            "DSC_1234-v1-p3.jpg"
        );
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","quality":80}"#),
            "DSC_1234-v1-q80.jpg"
        );
        assert_eq!(
            name(
                r#"{"assetKey":"a","editEtag":"b","longEdge":1024,"colorSpace":"display-p3","quality":100}"#
            ),
            "DSC_1234-v1-1024px-p3-q100.jpg"
        );
        // A 16-bit TIFF has no quality to put in its name; `create` drops the one the sheet sends with it.
        assert_eq!(
            name(r#"{"assetKey":"a","editEtag":"b","format":"tiff","quality":80}"#),
            "DSC_1234-v1.tif"
        );
    }

    /// A job answers only the person who started it.
    #[tokio::test]
    async fn a_job_answers_only_who_started_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = crate::App::new(config).unwrap();
        let job = Arc::new(Job {
            id: "j1".into(),
            person: "u1".into(),
            created: std::time::Instant::now(),
            events: Mutex::default(),
            notify: Default::default(),
            cancelled: Default::default(),
            stop: Default::default(),
        });
        app.jobs.by_id.lock().unwrap().insert("j1".into(), job);
        let as_ = |id: &str| crate::person::Person {
            id: id.into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: None,
            admin: false,
        };
        let app2 = app.clone();
        assert!(
            crate::person::run_as(as_("u1"), async move { job_for(&app2, "j1") })
                .await
                .is_some()
        );
        let app2 = app.clone();
        assert!(
            crate::person::run_as(as_("u2"), async move { job_for(&app2, "j1") })
                .await
                .is_none()
        );
        assert!(job_for(&app, "j1").is_none(), "nor the core's one person");
    }
}
