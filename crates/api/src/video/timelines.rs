// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): a person's timelines, kept in the state directory,
//! and their export. A timeline is Tonalité NLE's project, as the phone keeps it (`tonality_video::timeline`); each
//! item is its clip with the clip's own edit, cut by the item. The worker exports it (`/v1/video/timeline`) as a job
//! answered at once, its progress an export's, its film in the worker's outbox as a render's.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::Codec;
use tonality_video::media::Clip;
use tonality_video::timeline::{Timeline, is_id};

use super::Started;
use crate::App;

/// The store's kind: each person's timelines, one record for each person (the store has no listing), by id.
const TIMELINES: &str = "video-timelines";

type Kept = BTreeMap<String, Timeline>;

async fn kept(app: &App) -> Kept {
    app.store
        .get::<Kept>(TIMELINES, &crate::person::id())
        .await
        .unwrap_or_default()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What the list says of a timeline: enough to show it, not its storyline.
fn summary(t: &Timeline) -> serde_json::Value {
    json!({
        "id": t.id, "name": t.name, "width": t.width, "height": t.height,
        "fps": t.fps(), "items": t.items.len(), "duration": t.duration(), "updated": t.updated,
        "first": t.items.first().map(|i| &i.key),
    })
}

/// `GET /api/video/timelines`: the person's timelines, the last saved first.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    let mut all: Vec<Timeline> = kept(&app).await.into_values().collect();
    all.sort_by_key(|t| std::cmp::Reverse(t.updated));
    Json(json!({ "timelines": all.iter().map(summary).collect::<Vec<_>>() })).into_response()
}

#[derive(Deserialize)]
pub struct CreateBody {
    #[serde(default)]
    name: String,
}

/// `POST /api/video/timelines`: `{ name }`, a new, empty timeline (4K, 60 frames a second, as the phone's).
pub async fn create(State(app): State<Arc<App>>, Json(body): Json<CreateBody>) -> Response {
    let mut t = Timeline::create(&body.name, now_ms());
    let made = app
        .store
        .update::<Kept>(TIMELINES, &crate::person::id(), |k| {
            let mut k = k.unwrap_or_default();
            // Two made in one millisecond: the second's id is made apart.
            while k.contains_key(&t.id) {
                t.id = format!("{}-{}", t.id, k.len());
            }
            k.insert(t.id.clone(), t.clone());
            k
        })
        .await;
    match made {
        Ok(_) => (StatusCode::CREATED, Json(t)).into_response(),
        Err(e) => crate::internal(e),
    }
}

/// The clips a timeline names, by key, each once.
async fn clips_of(app: &Arc<App>, t: &Timeline) -> BTreeMap<String, Clip> {
    let mut out = BTreeMap::new();
    for item in &t.items {
        if !out.contains_key(&item.key)
            && let Some(c) = super::clip_for(app, &item.key).await
        {
            out.insert(item.key.clone(), c);
        }
    }
    out
}

/// `GET /api/video/timelines/{id}`: the timeline, and the clips it names (their names, lengths, sizes), by key.
pub async fn one(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clips = clips_of(&app, &t).await;
    Json(json!({ "timeline": t, "clips": clips })).into_response()
}

/// `PUT /api/video/timelines/{id}`: the timeline, checked as the prototype checks it against the clips here, and
/// kept; answered with what was kept (stamped now).
pub async fn put(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Json(mut t): Json<Timeline>,
) -> Response {
    if t.id != id || !is_id(&id) {
        return (
            StatusCode::BAD_REQUEST,
            "The timeline's id is not the address's.",
        )
            .into_response();
    }
    let clips = clips_of(&app, &t).await;
    if let Err(e) = t.validate(|k| clips.get(k).map(|c| c.duration)) {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response();
    }
    t.name = t.name.trim().chars().take(80).collect();
    if t.name.is_empty() {
        t.name = "Untitled".into();
    }
    t.updated = now_ms();
    let kept = t.clone();
    let saved = app
        .store
        .update::<Kept>(TIMELINES, &crate::person::id(), move |k| {
            let mut k = k.unwrap_or_default();
            k.insert(kept.id.clone(), kept);
            k
        })
        .await;
    match saved {
        Ok(_) => Json(t).into_response(),
        Err(e) => crate::internal(e),
    }
}

/// `DELETE /api/video/timelines/{id}`.
pub async fn delete(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let mut found = false;
    let done = app
        .store
        .update::<Kept>(TIMELINES, &crate::person::id(), |k| {
            let mut k = k.unwrap_or_default();
            found = k.remove(&id).is_some();
            k
        })
        .await;
    match done {
        Ok(_) if found => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => crate::internal(e),
    }
}

/// `POST /api/video/timelines/{id}/export`: `{ codec }` (or nothing, AV1), the timeline exported, each clip with the
/// person's edit of it. `202` with the job, as a clip's render; the film is `/api/video/renders/{id}/file`.
pub async fn export(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let codec = match super::encoding(&body) {
        Ok(c) => c,
        Err(refused) => return refused.into_response(),
    };
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clips = clips_of(&app, &t).await;
    let mut edits = BTreeMap::new();
    for (key, clip) in &clips {
        let edit = super::resolved(&app, super::edit_of(&app, clip).await).await;
        edits.insert(key.clone(), edit);
    }
    respond(start(&app, &t, &clips, &edits, codec, "/api/video/renders"))
}

pub(crate) fn respond(started: Result<Started, (StatusCode, String)>) -> Response {
    match started {
        Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
        Err(refused) => refused.into_response(),
    }
}

/// The film's name: the timeline's, kept to what a file name can hold anywhere, and the codec's extension.
fn file_name(t: &Timeline, codec: Codec) -> String {
    let stem: String = t
        .name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim().trim_start_matches(['-', '.']);
    let stem = if stem.is_empty() { "timeline" } else { stem };
    format!("{stem}.{}", codec.extension())
}

/// A timeline's export started as a job, each item's clip with `edits`' edit of it; its film is `<files>/{id}/file`.
pub(crate) fn start(
    app: &Arc<App>,
    t: &Timeline,
    clips: &BTreeMap<String, Clip>,
    edits: &BTreeMap<String, ClipEdit>,
    codec: Codec,
    files: &str,
) -> Result<Started, (StatusCode, String)> {
    if let Some(refused) = super::unencodable(codec) {
        return Err(refused);
    }
    if t.items.is_empty() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "The timeline has no clips.".into(),
        ));
    }
    if let Err(e) = t.validate(|k| clips.get(k).map(|c| c.duration)) {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
    }
    let mut sent = Vec::new();
    for item in &t.items {
        let clip = &clips[&item.key];
        if !clip.colour.renderable() {
            let (status, why) = super::unrenderable(clip);
            return Err((status, format!("{}: {why}", clip.name)));
        }
        let edit = item.edit(&edits.get(&item.key).cloned().unwrap_or_default());
        sent.push(json!({ "path": app.video.source_path(clip), "clip": clip, "edit": edit.of_stored(clip) }));
    }
    let file = file_name(t, codec);
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let body = json!({
        "jobId": job.id, "fileName": file, "codec": codec, "timeline": t, "clips": sent,
    });
    let download = format!("{files}/{}/file", job.id);
    let (app2, job2, file2) = (app.clone(), job.clone(), file.clone());
    crate::person::spawn(async move {
        let outcome = async {
            let resp = app2
                .http
                .post(app2.worker("/v1/video/timeline"))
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
            tracing::error!("timeline export {}: {e:#}", job2.id);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_films_name_is_the_timelines() {
        let mut t = Timeline::create("A walk / by the river.", 1);
        assert_eq!(file_name(&t, Codec::Av1), "A walk - by the river-.mp4");
        t.name = "../..".into();
        assert_eq!(file_name(&t, Codec::Av1), "timeline.mp4");
        t.name = "Été".into();
        assert_eq!(file_name(&t, Codec::Hevc), "Été.mov");
    }
}
