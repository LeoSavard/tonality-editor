// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): a person's timelines, kept in the state directory,
//! and their export. A timeline is Tonalité NLE's project, as the phone keeps it (`tonality_video::timeline`); each
//! item is its clip with the clip's own edit, cut by the item. The worker exports it (`/v1/video/timeline`) as a job
//! answered at once, its progress an export's, its film in the worker's outbox as a render's. Each timeline has its
//! versions (`super::versions`), kept beside it: a save names the version it was made from (`If-Match`, the
//! version's id as `GET` gives it in `ETag` and `head`), and one made from a version since moved past is merged.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::Codec;
use tonality_video::media::Clip;
use tonality_video::overlay;
use tonality_video::timeline::{Timeline, is_id};

use super::Started;
use super::versions::{Export, Versions};
use crate::App;

#[cfg(feature = "devices")]
pub(crate) mod pending;

/// The store's kind: each person's timelines, one record for each person (the store has no listing), by id.
const TIMELINES: &str = "video-timelines";

type Kept = BTreeMap<String, Timeline>;

/// Held while a timeline's versions and the timeline itself are written: the two are separate records, and two
/// saves at once must not leave the timeline kept out of step with its head.
static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The store's kind for a timeline's versions: one record for each person's timeline, `<person>_<timeline>`.
const VERSIONS: &str = "video-timeline-versions";

fn versions_id(id: &str) -> String {
    format!("{}_{id}", crate::person::id())
}

/// What is versioned of a timeline: all of it but when it was saved.
fn content(t: &Timeline) -> serde_json::Value {
    let mut v = serde_json::to_value(t).unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        o.remove("updated");
    }
    v
}

/// A timeline's versions, begun from it as it stands where it has none yet.
async fn versions_of(app: &App, t: &Timeline) -> Versions {
    app.store
        .get::<Versions>(VERSIONS, &versions_id(&t.id))
        .await
        .unwrap_or_else(|| Versions::begin(&content(t), t.updated))
}

/// A timeline as answered: the timeline itself, with the version it is (`head`), and what a save did; its `ETag`
/// the version.
fn answer(t: &Timeline, saved: &super::versions::Saved, clamped: &[String]) -> Response {
    let mut v = serde_json::to_value(t).unwrap_or_default();
    v["head"] = json!(saved.head);
    if !clamped.is_empty() {
        v["clamped"] = json!(clamped);
    }
    if saved.forked {
        v["forked"] = json!(true);
    }
    if let Some(m) = &saved.merged {
        v["merged"] = json!(m);
    }
    if let Some(c) = &saved.conflict {
        v["conflict"] = json!(c);
    }
    ([(header::ETAG, format!("\"{}\"", saved.head))], Json(v)).into_response()
}

/// Each piece's own grade kept to its controls' ranges, as a photo's save keeps an edit (DESIGN.md §4, "Values kept to
/// their range"; `tonality_color::ranges`): a storyline item's, and a video's over the storyline, kept among its own
/// fields as written (only the numbers outside change). The fields that were outside, by where they are
/// (`items[2].grade.saturation`, `overlays[0].grade.exposure.ev`).
fn clamp_grades(t: &mut Timeline) -> Vec<String> {
    let mut out = Vec::new();
    for (i, item) in t.items.iter_mut().enumerate() {
        if let Some(g) = item.grade.as_mut() {
            let kept = tonality_color::ranges::clamp(g);
            out.extend(kept.into_iter().map(|f| format!("items[{i}].grade.{f}")));
        }
    }
    if let Some(list) = t
        .other
        .get_mut("overlays")
        .and_then(serde_json::Value::as_array_mut)
    {
        for (i, o) in list.iter_mut().enumerate() {
            if let Some(g) = o.get_mut("grade").filter(|g| g.is_object()) {
                let kept = tonality_color::ranges::clamp_value(g);
                out.extend(kept.into_iter().map(|f| format!("overlays[{i}].grade.{f}")));
            }
        }
    }
    out
}

/// The version a save names (`If-Match`), its quotes taken off.
fn base_of(headers: &HeaderMap) -> Option<String> {
    let v = headers.get(header::IF_MATCH)?.to_str().ok()?.trim();
    let v = v.strip_prefix("W/").unwrap_or(v).trim_matches('"');
    (!v.is_empty() && v != "*").then(|| v.to_string())
}

/// The editing session a save comes from (`X-Tonality-Session`): its saves within minutes are one version.
fn session_of(headers: &HeaderMap) -> Option<String> {
    let v = headers.get("x-tonality-session")?.to_str().ok()?.trim();
    (!v.is_empty() && v.len() <= 64).then(|| v.to_string())
}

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

/// What the list says of a timeline: enough to show it, not its storyline. Its `duration` from its first frame to
/// its last (`Timeline::length`); `first`, its first clip's key (not a picture's), for a poster.
fn summary(t: &Timeline) -> serde_json::Value {
    json!({
        "id": t.id, "name": t.name, "width": t.width, "height": t.height,
        "fps": t.fps(), "items": t.items.len(), "duration": t.length(), "updated": t.updated,
        "first": t.items.iter().find(|i| !i.is_picture()).map(|i| &i.key),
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
    if made.is_ok() {
        crate::events::timeline(&app, &t.id, super::versions::ORIGINAL, t.updated, false);
    }
    match made {
        Ok(_) => (StatusCode::CREATED, Json(t)).into_response(),
        Err(e) => crate::internal(e),
    }
}

/// The clips a timeline names (its storyline's clips, its sounds' and its video overlays'), by key, each once. A
/// picture of the storyline isn't a clip: never looked up as one (`pictures_of`).
async fn clips_of(app: &Arc<App>, t: &Timeline) -> BTreeMap<String, Clip> {
    let mut out = BTreeMap::new();
    for key in t.clip_keys() {
        if let Some(c) = super::clip_for(app, &key).await {
            out.insert(key, c);
        }
    }
    out
}

/// The timeline's pictures this server has, in its storyline and over it (filed here, or in the person's Immich):
/// where each is, by key.
pub(crate) async fn pictures_of(app: &Arc<App>, t: &Timeline) -> BTreeMap<String, PathBuf> {
    #[allow(unused_mut)]
    let mut out = BTreeMap::new();
    #[cfg(feature = "devices")]
    for key in t.picture_keys() {
        if let Some(path) = crate::footage::picture(app, &key).await {
            out.insert(key, path);
        }
    }
    let _ = (app, t);
    out
}

#[derive(Deserialize)]
pub struct PreviewQuery {
    /// How wide, in pixels (1280 where left out; 64 to 4096, and never wider than the picture).
    width: Option<u32>,
}

/// `GET /api/video/pictures/{key}/preview`: a picture of a timeline (in its storyline or over it), for the web's
/// viewer to show: a JPEG `width` wide, the still the export lays, as a clip's poster shows its frames (a PNG where
/// the picture has its own transparency). `404` for a picture this server hasn't. Its key names its content, so the
/// browser may keep it.
pub async fn picture_preview(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<PreviewQuery>,
) -> Response {
    #[cfg(feature = "devices")]
    let path = crate::footage::picture(&app, &key).await;
    #[cfg(not(feature = "devices"))]
    let path: Option<PathBuf> = None;
    let Some(path) = path else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let body =
        json!({ "key": key, "path": path, "width": q.width.unwrap_or(1280).clamp(64, 4096) });
    let mut resp = crate::relay(
        app.http
            .post(app.worker("/v1/video/picture"))
            .json(&body)
            .send()
            .await,
    )
    .await;
    if resp.status().is_success() {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            "private, max-age=86400".parse().unwrap(),
        );
    }
    resp
}

/// `GET /api/video/timelines/{id}`: the timeline, the version it is (`head`, also its `ETag`), and the clips it names
/// (their names, lengths, sizes), by key.
pub async fn one(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let head = versions_of(&app, &t).await.head;
    let clips = clips_of(&app, &t).await;
    // The clips it names that this server doesn't hold (another device's, shared): their items keep `from`. Those
    // the device says are films of its takes filed here are `pending`, developed here as an export begins.
    let pictures = pictures_of(&app, &t).await;
    let mut missing = t.missing(|k| clips.contains_key(k) || pictures.contains_key(k));
    #[cfg(feature = "devices")]
    let pending: Vec<String> = pending::find(&app, &t, &missing)
        .into_iter()
        .map(|p| p.key)
        .collect();
    #[cfg(not(feature = "devices"))]
    let pending: Vec<String> = Vec::new();
    missing.retain(|k| !pending.contains(k));
    (
        [(header::ETAG, format!("\"{head}\""))],
        Json(
            json!({ "timeline": t, "head": head, "clips": clips, "missing": missing, "pending": pending }),
        ),
    )
        .into_response()
}

/// Keep `t` as the person's timeline of its id.
async fn keep(app: &App, t: &Timeline) -> anyhow::Result<()> {
    let kept = t.clone();
    app.store
        .update::<Kept>(TIMELINES, &crate::person::id(), move |k| {
            let mut k = k.unwrap_or_default();
            k.insert(kept.id.clone(), kept);
            k
        })
        .await
        .map(|_| ())
}

/// Before clip `key`'s grade in the library changes from `old` (`None`: as it came): each piece of the person's
/// timelines that plays the clip with no grade of its own is given `old` (an identity grade for none), so no
/// timeline's look changes under the person (docs/VIDEO.md, "A clip's grade"; the phone's P-85, 4; PEER S-73). The
/// server does it wherever a library grade is saved (`video::put_edit`, for the browser and the devices), so a
/// client that forgets can't change a timeline; one that does it first finds nothing left to do. Each timeline
/// changed is a version of its own, made from its head, and heard on the event stream. How many were changed.
pub(crate) async fn keep_looks(
    app: &App,
    key: &str,
    old: Option<&tonality_color::EditParams>,
) -> anyhow::Result<usize> {
    let grade = old.cloned().unwrap_or_default();
    let _writing = WRITES.lock().await;
    let mut changed = 0;
    for (id, before) in kept(app).await {
        let mut t = before.clone();
        if !t.keep_grade(key, &grade) {
            continue;
        }
        let now = now_ms();
        let begun = Versions::begin(&content(&before), before.updated);
        let sent = content(&t);
        let mut outcome = None;
        app.store
            .update::<Versions>(VERSIONS, &versions_id(&id), |v| {
                let mut v = v.unwrap_or(begun);
                outcome = v
                    .save(&sent, None, None, now)
                    .map(|s| (s, v.content_of(&v.head)));
                v
            })
            .await?;
        let Some((saved, Some(now_is))) = outcome else {
            anyhow::bail!("timeline {id}: its head isn't among its versions");
        };
        let mut t: Timeline = serde_json::from_value(now_is)?;
        t.updated = now;
        keep(app, &t).await?;
        crate::events::timeline(app, &id, &saved.head, t.updated, false);
        changed += 1;
    }
    Ok(changed)
}

/// `PUT /api/video/timelines/{id}`: the timeline, checked as the prototype checks it against the clips here, its
/// pieces' grades kept to their controls' ranges (`clamp_grades`), and kept as a version; answered with what was kept
/// (stamped now), with `head`, `clamped` naming the grades' fields that were outside where any was, and `merged` or
/// `conflict` and `forked` where it was made from a version since moved past (`If-Match`). A save from a version not
/// here (deleted) is `412`, with the timeline as it stands.
pub async fn put(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    headers: HeaderMap,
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
    if let Err(e) = t.validate_held(|k| clips.get(k).map(|c| c.duration)) {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response();
    }
    t.name = t.name.trim().chars().take(80).collect();
    if t.name.is_empty() {
        t.name = "Untitled".into();
    }
    let clamped = clamp_grades(&mut t);
    t.updated = now_ms();
    let _writing = WRITES.lock().await;
    let Some(before) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let begun = Versions::begin(&content(&before), before.updated);
    let (base, session, now, sent) = (
        base_of(&headers),
        session_of(&headers),
        t.updated,
        content(&t),
    );
    let mut outcome = None;
    let recorded = app
        .store
        .update::<Versions>(VERSIONS, &versions_id(&id), |v| {
            let mut v = v.unwrap_or(begun);
            outcome = v
                .save(&sent, base.as_deref(), session.as_deref(), now)
                .map(|s| (s, v.content_of(&v.head)));
            v
        })
        .await;
    if let Err(e) = recorded {
        return crate::internal(e);
    }
    let Some((saved, Some(now_is))) = outcome else {
        let head = versions_of(&app, &before).await.head;
        return (
            StatusCode::PRECONDITION_FAILED,
            [(header::ETAG, format!("\"{head}\""))],
            Json(json!({ "timeline": before, "head": head })),
        )
            .into_response();
    };
    // Where it was merged, the timeline is the two together.
    let mut t = match serde_json::from_value::<Timeline>(now_is) {
        Ok(t) => t,
        Err(e) => return crate::internal(e.into()),
    };
    t.updated = now;
    let kept = keep(&app, &t).await;
    if kept.is_ok() {
        crate::events::timeline(&app, &id, &saved.head, t.updated, false);
    }
    match kept {
        Ok(()) => answer(&t, &saved, &clamped),
        Err(e) => crate::internal(e),
    }
}

/// `GET /api/video/timelines/{id}/history`: its versions, oldest first, each with what it is in brief (`name`,
/// `width`, `height`, `fps`, `items`, `duration`), what changed from its parent in the phone's words (`summary`,
/// `tonality_video::timeline::summary`; `null` for the first, or where its parent isn't here), the editing session
/// it came from (`session`), and the one current (`head`).
pub async fn history(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let v = versions_of(&app, &t).await;
    let timelines: BTreeMap<&str, Timeline> = v
        .nodes
        .iter()
        .filter_map(|n| {
            let t = serde_json::from_value::<Timeline>(v.content_of(&n.id)?).ok()?;
            Some((n.id.as_str(), t))
        })
        .collect();
    let nodes: Vec<serde_json::Value> = v
        .nodes
        .iter()
        .map(|n| {
            let mut out = json!({
                "id": n.id, "parent": n.parent, "merged": n.merged, "created": n.created, "label": n.label,
                "session": n.session, "summary": null,
            });
            if let Some(t) = timelines.get(n.id.as_str()) {
                out["name"] = json!(t.name);
                out["width"] = json!(t.width);
                out["height"] = json!(t.height);
                out["fps"] = json!(t.fps());
                out["items"] = json!(t.items.len());
                out["duration"] = json!(t.length());
                if let Some(before) = n.parent.as_deref().and_then(|p| timelines.get(p)) {
                    out["summary"] = json!(tonality_video::timeline::summary(before, t));
                }
            }
            out
        })
        .collect();
    Json(json!({ "head": v.head, "nodes": nodes })).into_response()
}

/// `GET /api/video/timelines/{id}/history/{node}`: what that version holds (`timeline`, stamped with when the version
/// was made), without making it current: what the page's Undo steps back to along the current version's parents once
/// it has none of its own changes left to undo (after a reload).
pub async fn version(
    State(app): State<Arc<App>>,
    Path((id, node)): Path<(String, String)>,
) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let v = versions_of(&app, &t).await;
    let found = v.nodes.iter().find(|n| n.id == node).map(|n| n.created);
    let (Some(created), Some(held)) = (found, v.content_of(&node)) else {
        return (StatusCode::NOT_FOUND, "No such version.").into_response();
    };
    match serde_json::from_value::<Timeline>(held) {
        Ok(mut t) => {
            t.updated = created;
            Json(json!({ "timeline": t })).into_response()
        }
        Err(e) => crate::internal(e.into()),
    }
}

#[derive(Deserialize)]
pub struct CheckoutBody {
    node: String,
}

/// `POST /api/video/timelines/{id}/history/checkout { node }`: that version made current again; nothing is removed.
/// Answered as a save.
pub async fn checkout(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Json(body): Json<CheckoutBody>,
) -> Response {
    let _writing = WRITES.lock().await;
    let Some(before) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let begun = Versions::begin(&content(&before), before.updated);
    let mut found = None;
    let recorded = app
        .store
        .update::<Versions>(VERSIONS, &versions_id(&id), |v| {
            let mut v = v.unwrap_or(begun);
            found = v.checkout(&body.node);
            v
        })
        .await;
    if let Err(e) = recorded {
        return crate::internal(e);
    }
    let Some(Ok(mut t)) = found.map(serde_json::from_value::<Timeline>) else {
        return (StatusCode::NOT_FOUND, "No such version.").into_response();
    };
    t.updated = now_ms();
    let kept = keep(&app, &t).await;
    if kept.is_ok() {
        crate::events::timeline(&app, &id, &body.node, t.updated, false);
    }
    match kept {
        Ok(()) => answer(
            &t,
            &super::versions::Saved {
                head: body.node,
                ..Default::default()
            },
            &[],
        ),
        Err(e) => crate::internal(e),
    }
}

#[derive(Deserialize)]
pub struct LabelBody {
    label: Option<String>,
}

/// `PUT /api/video/timelines/{id}/history/{node}/label { label }`: a version named (`null` or empty: unnamed). A named
/// version is never folded into or squashed.
pub async fn label(
    State(app): State<Arc<App>>,
    Path((id, node)): Path<(String, String)>,
    Json(body): Json<LabelBody>,
) -> Response {
    let _writing = WRITES.lock().await;
    let Some(before) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let begun = Versions::begin(&content(&before), before.updated);
    let mut found = false;
    let recorded = app
        .store
        .update::<Versions>(VERSIONS, &versions_id(&id), |v| {
            let mut v = v.unwrap_or(begun);
            found = v.set_label(&node, body.label.clone());
            v
        })
        .await;
    match recorded {
        Ok(_) if found => StatusCode::NO_CONTENT.into_response(),
        Ok(_) => (StatusCode::NOT_FOUND, "No such version.").into_response(),
        Err(e) => crate::internal(e),
    }
}

/// `DELETE /api/video/timelines/{id}/history/{node}/after`: every version after that one deleted, on every branch,
/// named ones too, and it made current (`Versions::delete_after`). Final. Answered as `checkout` is.
pub async fn delete_after(
    State(app): State<Arc<App>>,
    Path((id, node)): Path<(String, String)>,
) -> Response {
    let _writing = WRITES.lock().await;
    let Some(before) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let begun = Versions::begin(&content(&before), before.updated);
    let mut found = None;
    let recorded = app
        .store
        .update::<Versions>(VERSIONS, &versions_id(&id), |v| {
            let mut v = v.unwrap_or(begun);
            found = v.delete_after(&node);
            v
        })
        .await;
    if let Err(e) = recorded {
        return crate::internal(e);
    }
    let Some(Ok(mut t)) = found.map(serde_json::from_value::<Timeline>) else {
        return (StatusCode::NOT_FOUND, "No such version.").into_response();
    };
    t.updated = now_ms();
    let kept = keep(&app, &t).await;
    if kept.is_ok() {
        crate::events::timeline(&app, &id, &node, t.updated, false);
    }
    match kept {
        Ok(()) => answer(
            &t,
            &super::versions::Saved {
                head: node,
                ..Default::default()
            },
            &[],
        ),
        Err(e) => crate::internal(e),
    }
}

/// `DELETE /api/video/timelines/{id}`.
pub async fn delete(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let _writing = WRITES.lock().await;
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
        Ok(_) if found => {
            let last = app.store.get::<Versions>(VERSIONS, &versions_id(&id)).await;
            app.store.delete(VERSIONS, &versions_id(&id)).await;
            let head = last.map_or_else(|| super::versions::ORIGINAL.into(), |v| v.head);
            crate::events::timeline(&app, &id, &head, now_ms(), true);
            StatusCode::NO_CONTENT.into_response()
        }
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
    export_to(app, id, body, "/api/video/renders").await
}

/// `POST /api/device/library/video/timelines/{id}/export`: `export`, for a device in library mode, its job polled
/// as the device's other video jobs are (`/api/device/video/jobs/{id}`, the film at `…/file`): the saved timeline
/// exported without the device sending it again.
#[cfg(feature = "devices")]
pub async fn export_for_device(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    export_to(app, id, body, "/api/device/video/jobs").await
}

async fn export_to(app: Arc<App>, id: String, body: axum::body::Bytes, files: &str) -> Response {
    let codec = match super::encoding(&body) {
        Ok(c) => c,
        Err(refused) => return refused.into_response(),
    };
    // A device's own edits of clips, which it keeps itself: each used in place of the edit kept here.
    let mut edits = match given_edits(&body) {
        Ok(e) => e,
        Err(refused) => return refused.into_response(),
    };
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let clips = clips_of(&app, &t).await;
    for (key, clip) in &clips {
        if edits.contains_key(key) {
            continue;
        }
        let edit = super::resolved(&app, super::edit_of(&app, clip).await).await;
        edits.insert(key.clone(), edit);
    }
    let pictures = pictures_of(&app, &t).await;
    // The version it is made from, which the export is kept on.
    let head = versions_of(&app, &t).await.head;
    let (frame, length) = ((t.width, t.height, t.fps()), t.length());
    // Clips the device says are films of its takes filed here: each developed here first, in the same job.
    #[cfg(feature = "devices")]
    let started = {
        let pending = pending::find(&app, &t, &t.missing(|k| clips.contains_key(k)));
        if pending.is_empty() {
            start(&app, &t, &clips, &edits, &pictures, codec, files)
        } else {
            pending::start(&app, t, clips, edits, pictures, codec, files, pending)
        }
    };
    #[cfg(not(feature = "devices"))]
    let started = start(&app, &t, &clips, &edits, &pictures, codec, files);
    if let Ok(s) = &started {
        let e = Export {
            id: s.job_id.clone(),
            node: head,
            created: now_ms(),
            codec: serde_json::to_value(codec)
                .ok()
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default(),
            width: frame.0,
            height: frame.1,
            fps: frame.2,
            duration: length,
            file: s.file.clone(),
        };
        if let Err(e) = keep_export(&app, &id, e).await {
            tracing::warn!("timeline {id}: keeping its export: {e:#}");
        }
    }
    respond(started)
}

/// An export kept with the timeline's versions.
async fn keep_export(app: &App, id: &str, e: Export) -> anyhow::Result<()> {
    let _writing = WRITES.lock().await;
    let Some(t) = kept(app).await.remove(id) else {
        return Ok(());
    };
    let begun = Versions::begin(&content(&t), t.updated);
    app.store
        .update::<Versions>(VERSIONS, &versions_id(id), |v| {
            let mut v = v.unwrap_or(begun);
            v.add_export(e);
            v
        })
        .await
        .map(|_| ())
}

/// Where an export's film stands: still being made (`exporting`, with how far), made and in the worker's outbox
/// (`ready`), failed (`failed`, why), or gone from the outbox, which keeps a film a day (`gone`).
async fn export_state(app: &App, e: &Export) -> serde_json::Value {
    if let Some(job) = crate::export::job_for(app, &e.id) {
        match job.last_event() {
            Some((kind, data)) if kind == "failed" && data["cancelled"] == true => {
                return json!({ "state": "cancelled" });
            }
            Some((kind, data)) if kind == "failed" => {
                return json!({ "state": "failed", "message": data["message"] });
            }
            Some((kind, data)) if kind == "done" => {
                let mut out = json!({ "state": "ready", "bytes": data["bytes"] });
                if !in_outbox(app, e).await {
                    out = json!({ "state": "gone" });
                }
                return out;
            }
            Some((_, data)) => {
                return json!({ "state": "exporting", "progress": data["overall"].as_f64().unwrap_or(0.0) });
            }
            None => return json!({ "state": "exporting", "progress": 0.0 }),
        }
    }
    if in_outbox(app, e).await {
        json!({ "state": "ready" })
    } else if now_ms().saturating_sub(e.created) < OUTBOX_KEPT_MS {
        // Its job unknown (this server started since) and its film never in the outbox, which keeps one a day: it was
        // still being made when the server stopped. It read as gone, as if it had expired (the stress test).
        json!({ "state": "failed", "message": INTERRUPTED })
    } else {
        json!({ "state": "gone" })
    }
}

/// How long the worker's outbox keeps a film (`OUTBOX_TTL` there).
const OUTBOX_KEPT_MS: u64 = 24 * 3600 * 1000;

/// An export that was being made when the server stopped.
const INTERRUPTED: &str = "The server stopped while this was being exported, before its film was finished: export it again.";

/// Whether an export's film is still in the worker's outbox: its first byte asked for.
async fn in_outbox(app: &App, e: &Export) -> bool {
    let at = app.worker(&outbox_path(e));
    match app.http.get(at).header("range", "bytes=0-0").send().await {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    }
}

fn outbox_path(e: &Export) -> String {
    format!("/v1/video/outbox/{}/{}", e.id, e.file)
}

/// `GET /api/video/timelines/{id}/exports`: the timeline's exports, the newest first, as every device sees them:
/// `{ exports: [{ id, node, created, codec, width, height, fps, duration, file, state, download?, bytes?, progress?,
/// message? }] }`. `node` is the version it was made from; `state` is `exporting` (with `progress`, 0 to 1), `ready`
/// (with `download`, the film by ranges, and `bytes` while the server remembers them), `failed` (with `message`),
/// `cancelled` (`DELETE …/exports/{job}`) or `gone` (the worker's outbox no longer has it). `download` is under the path asked, so a device in library mode is
/// given its own.
pub async fn exports(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    uri: axum::extract::OriginalUri,
) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let v = versions_of(&app, &t).await;
    let base = uri.path().trim_end_matches('/').to_string();
    let mut out = Vec::new();
    for e in v.exports.iter().rev() {
        let mut x = serde_json::to_value(e).unwrap_or_default();
        let state = export_state(&app, e).await;
        if state["state"] == "ready" {
            x["download"] = json!(format!("{base}/{}/file", e.id));
        }
        if let (Some(o), Some(s)) = (x.as_object_mut(), state.as_object()) {
            o.extend(
                s.iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
        out.push(x);
    }
    Json(json!({ "exports": out })).into_response()
}

/// `DELETE /api/video/timelines/{id}/exports/{job}`: an export cancelled while it is being made (or waiting its turn):
/// the worker stops and its half-made film goes; the export stays in the list as `cancelled`. `204`; `409` once it
/// has finished (made, failed or cancelled before); `404` for an export this timeline hasn't, or one this server
/// no longer runs (made before a restart).
pub async fn cancel_export(
    State(app): State<Arc<App>>,
    Path((id, job)): Path<(String, String)>,
) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !versions_of(&app, &t)
        .await
        .exports
        .iter()
        .any(|e| e.id == job)
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(running) = crate::export::job_for(&app, &job) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if running.cancel() {
        StatusCode::NO_CONTENT.into_response()
    } else {
        (StatusCode::CONFLICT, "This export has already finished.").into_response()
    }
}

#[derive(Deserialize)]
pub struct FileQuery {
    download: Option<String>,
}

/// `GET /api/video/timelines/{id}/exports/{job}/file`: an export's film, by ranges, from the worker's outbox, as long
/// as it keeps it (`?download` offers it as a file). Answered from the kept export, so a film made before a restart
/// is still found.
pub async fn export_file(
    State(app): State<Arc<App>>,
    Path((id, job)): Path<(String, String)>,
    axum::extract::Query(q): axum::extract::Query<FileQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(t) = kept(&app).await.remove(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let v = versions_of(&app, &t).await;
    let Some(e) = v.exports.iter().find(|e| e.id == job) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut resp = super::relay_ranged(&app, &outbox_path(e), &headers).await;
    if resp.status() == StatusCode::NOT_FOUND {
        return (
            StatusCode::NOT_FOUND,
            "This export's film is gone from the server (it keeps one a day): export the version again.",
        )
            .into_response();
    }
    if q.download.is_some() {
        resp.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            crate::export::attachment(&e.file),
        );
    }
    resp
}

/// An export's `edits` (`{ key: ClipEdit }`, a device's own edits of its clips, in the form its body export sends), if
/// it gives any: refused where one can't be rendered, as the body export refuses it.
fn given_edits(body: &[u8]) -> Result<BTreeMap<String, ClipEdit>, (StatusCode, String)> {
    #[derive(serde::Deserialize, Default)]
    struct Given {
        #[serde(default)]
        edits: BTreeMap<String, serde_json::Value>,
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(BTreeMap::new());
    }
    let given: Given =
        serde_json::from_slice(body).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    let mut out = BTreeMap::new();
    for (key, v) in given.edits {
        #[cfg(feature = "devices")]
        let edit =
            super::device::edit_from(v).map_err(|why| (StatusCode::UNPROCESSABLE_ENTITY, why))?;
        #[cfg(not(feature = "devices"))]
        let edit: ClipEdit = serde_json::from_value(v).map_err(|e| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("The clip's edit can't be read: {e}"),
            )
        })?;
        out.insert(key, edit);
    }
    Ok(out)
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

/// A timeline's export started as a job, each item's clip with `edits`' edit of it, each picture overlay's file where
/// `pictures` says; its film is `<files>/{id}/file`.
pub(crate) fn start(
    app: &Arc<App>,
    t: &Timeline,
    clips: &BTreeMap<String, Clip>,
    edits: &BTreeMap<String, ClipEdit>,
    pictures: &BTreeMap<String, PathBuf>,
    codec: Codec,
    files: &str,
) -> Result<Started, (StatusCode, String)> {
    let body = prepare(app, t, clips, edits, pictures, codec)?;
    let file = file_name(t, codec);
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let download = format!("{files}/{}/file", job.id);
    let (app2, job2) = (app.clone(), job.clone());
    crate::person::spawn(async move {
        // Raced against a cancel: dropping the export closes its connection to the worker, which stops it there.
        let outcome = tokio::select! {
            r = export_in(&app2, &job2, body, &download, 0.0) => r,
            _ = job2.stopped() => return cancelled(&job2),
        };
        if let Err(e) = outcome {
            fail(&job2, &format!("{e:#}"), true);
        }
    });
    Ok(Started {
        job_id: job.id.clone(),
        file,
    })
}

/// Why an export can't be made of a timeline naming clips this server hasn't.
fn not_here(missing: &[String]) -> (StatusCode, String) {
    (
        StatusCode::NOT_FOUND,
        format!(
            "This server hasn't the clips {}: send them from the device that holds them.",
            missing.join(", ")
        ),
    )
}

/// What the worker is sent to export `t` (all but the job's id), each item's clip with `edits`' edit of it, each
/// picture overlay's file where `pictures` says (`pictures_of`); or why it can't be exported.
pub(crate) fn prepare(
    app: &Arc<App>,
    t: &Timeline,
    clips: &BTreeMap<String, Clip>,
    edits: &BTreeMap<String, ClipEdit>,
    pictures: &BTreeMap<String, PathBuf>,
    codec: Codec,
) -> Result<serde_json::Value, (StatusCode, String)> {
    if let Some(refused) = super::unencodable(codec) {
        return Err(refused);
    }
    if is_empty(t) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "The timeline has no clips.".into(),
        ));
    }
    // A shared timeline may name clips another device holds: kept in a save, not exportable until they are here.
    let missing = t.missing(|k| clips.contains_key(k) || pictures.contains_key(k));
    if !missing.is_empty() {
        return Err(not_here(&missing));
    }
    if let Err(e) = t.validate(|k| clips.get(k).map(|c| c.duration)) {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
    }
    let mut sent = Vec::new();
    // Each picture of the storyline, once: its file (brought in from the phone, as a picture overlay's), no clip.
    let mut stills: Vec<serde_json::Value> = Vec::new();
    for item in &t.items {
        if item.is_picture() {
            let Some(path) = pictures.get(&item.key) else {
                return Err(not_here(std::slice::from_ref(&item.key)));
            };
            if !stills.iter().any(|s| s["key"] == item.key.as_str()) {
                stills.push(json!({ "key": item.key, "path": path }));
            }
            continue;
        }
        let clip = &clips[&item.key];
        if !super::renderable(clip) {
            let (status, why) = super::unrenderable(clip);
            return Err((status, format!("{}: {why}", clip.name)));
        }
        let edit = item.edit(&edits.get(&item.key).cloned().unwrap_or_default());
        sent.push(json!({ "path": app.video.source_path(clip), "clip": clip, "edit": edit.of_stored(clip) }));
    }
    // Each separated sound's clip, with the clip's own edit: its level and mute (the sound is cut where it is laid).
    let audio: Vec<serde_json::Value> = t
        .audio
        .iter()
        .map(|s| {
            let clip = &clips[&s.key];
            let edit = edits.get(&s.key).cloned().unwrap_or_default();
            json!({ "path": app.video.source_path(clip), "clip": clip, "edit": edit.of_stored(clip) })
        })
        .collect();
    // Each overlay (left out where there are none): where and how it lies, with a video's clip and the clip's own
    // edit (its turn, steadying, level and mute) with the overlay's own grade where it has one, else the clip's
    // (`Overlay::edit`, as an item's), which the worker cuts by the overlay's in and out; or a picture's file (brought
    // in from the phone: `footage::picture`); or a title's words and look, which the worker draws. A picture has no
    // edit yet: the worker takes one (`edit`, its grade) where one comes.
    let mut overlays = Vec::new();
    for (i, o) in overlay::of(t).iter().enumerate() {
        // A title: its words and look (the phone's defaults where a field is missing), no file, no clip.
        if let Some(title) = o.title() {
            if let Err(e) = o.check(i, None) {
                return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
            }
            overlays.push(with_fades(
                json!({
                    "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s, "lane": o.lane,
                    "opacity": o.opacity(), "transform": o.transform(), "title": title,
                }),
                o,
            ));
            continue;
        }
        if o.kind == overlay::Kind::Picture {
            let Some(path) = pictures.get(&o.key) else {
                return Err(not_here(std::slice::from_ref(&o.key)));
            };
            if let Err(e) = o.check(i, None) {
                return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
            }
            overlays.push(with_fades(
                json!({
                    "path": path, "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
                    "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(),
                }),
                o,
            ));
            continue;
        }
        let Some(clip) = clips.get(&o.key) else {
            return Err(not_here(std::slice::from_ref(&o.key)));
        };
        if !super::renderable(clip) {
            let (status, why) = super::unrenderable(clip);
            return Err((status, format!("{}: {why}", clip.name)));
        }
        if let Err(e) = o.check(i, Some(clip.duration)) {
            return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
        }
        let edit = o.edit(&edits.get(&o.key).cloned().unwrap_or_default());
        overlays.push(with_fades(
            json!({
                "path": app.video.source_path(clip), "clip": clip, "edit": edit.of_stored(clip),
                "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s, "lane": o.lane,
                "opacity": o.opacity(), "transform": o.transform(),
            }),
            o,
        ));
    }
    let mut body = json!({
        "fileName": file_name(t, codec), "codec": codec, "timeline": t, "clips": sent, "audio": audio,
    });
    if !overlays.is_empty() {
        body["overlays"] = json!(overlays);
    }
    if !stills.is_empty() {
        body["pictures"] = json!(stills);
    }
    Ok(body)
}

/// Nothing to export: no clip or picture in the storyline, no separated sound, no overlay. (A timeline of lanes
/// alone runs from its first overlay's start to its last's end, black where nothing lies.)
pub(crate) fn is_empty(t: &Timeline) -> bool {
    t.items.is_empty() && t.audio.is_empty() && overlay::of(t).is_empty()
}

/// What the worker is sent of an overlay, with its fades (`fade_in`, `fade_out`, as the phone read them: none below
/// 0) where it has some, and a video's own speed (`speed`, kept to 0.1…16), sound apart (`sound_apart`) and own level
/// (`gain_db`, `muted`: `timeline::Gain`) where it has them (docs/VIDEO.md, "Lane clips at their speed"); as it was where it has none. A storyline item's speed,
/// fades and sound apart and a separated sound's go with the timeline itself, sent whole.
fn with_fades(mut sent: serde_json::Value, o: &overlay::Overlay) -> serde_json::Value {
    let f = o.fades();
    if f.fade_in > 0.0 {
        sent["fade_in"] = json!(f.fade_in);
    }
    if f.fade_out > 0.0 {
        sent["fade_out"] = json!(f.fade_out);
    }
    if o.speed() != 1.0 {
        sent["speed"] = json!(o.speed());
    }
    if o.sound_apart() {
        sent["sound_apart"] = json!(true);
    }
    // Its own level on top of its clip's, as read (`gain_db` kept to its range).
    let g = o.gain();
    if g.db != 0.0 {
        sent["gain_db"] = json!(g.db);
    }
    if g.muted {
        sent["muted"] = json!(true);
    }
    sent
}

/// The worker's export of `body` (as `prepare` makes it) in `job`, its progress from `from` of the job's on, then
/// the film's `done`, fetched at `download`.
async fn export_in(
    app: &App,
    job: &crate::export::Job,
    mut body: serde_json::Value,
    download: &str,
    from: f64,
) -> anyhow::Result<()> {
    body["jobId"] = json!(job.id);
    let resp = app
        .http
        .post(app.worker("/v1/video/timeline"))
        .json(&body)
        .send()
        .await?;
    if !resp.status().is_success() {
        anyhow::bail!("{}", resp.text().await.unwrap_or_default());
    }
    let done = crate::export::relay_progress_within(resp, job, from, 1.0 - from).await?;
    job.push(
        "done",
        json!({
            "file": body["fileName"], "bytes": done["bytes"], "width": done["width"], "height": done["height"],
            "download": download,
        }),
    );
    Ok(())
}

/// What a cancelled export says.
pub(crate) const CANCELLED: &str = "Cancelled.";

/// `job` cancelled by the person: its last event, `failed` marked `cancelled`.
pub(crate) fn cancelled(job: &crate::export::Job) {
    tracing::info!("timeline export {}: cancelled", job.id);
    job.push(
        "failed",
        json!({ "message": CANCELLED, "cancelled": true, "retryable": true }),
    );
}

/// `job` failed, saying why; `retryable` where asking again may answer otherwise.
fn fail(job: &crate::export::Job, why: &str, retryable: bool) {
    tracing::error!("timeline export {}: {why}", job.id);
    job.push("failed", json!({ "message": why, "retryable": retryable }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clip of four seconds in the first folder of footage, and an app whose first folder that is.
    fn graded_app(tmp: &std::path::Path) -> (Arc<App>, Clip) {
        let films = tmp.join("films");
        std::fs::create_dir_all(&films).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.join("state");
        config.video.folders = vec![films];
        let clip: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "red.mp4", "root": 0, "name": "red.mp4", "size": 1, "duration": 4.0,
            "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": false, "timecode": null,
            "created": null, "camera": null,
        }))
        .unwrap();
        (App::new(config).unwrap(), clip)
    }

    /// What the export sends the worker of each piece's grade (PEER S-73): a storyline clip's own and a video
    /// overlay's own over their clip's, an identity one as none (nothing is developed for it), the clip's where a
    /// piece has none.
    #[tokio::test]
    async fn each_pieces_grade_goes_to_the_worker() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, clip) = graded_app(tmp.path());
        let k = clip.key.clone();
        let mut t = Timeline::create("Grades", 1);
        t.items = serde_json::from_value(json!([
            { "id": "a", "key": k, "in_s": 0.0, "out_s": 1.0 },
            { "id": "b", "key": k, "in_s": 1.0, "out_s": 2.0, "grade": { "exposure": { "ev": -1.0 } } },
            { "id": "c", "key": k, "in_s": 2.0, "out_s": 3.0, "grade": { "processVersion": 12 } }
        ]))
        .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([
                { "id": "o1", "key": k, "out_s": 1, "lane": 0, "grade": { "saturation": -50 } },
                { "id": "o2", "key": k, "out_s": 1, "at_s": 1.5, "lane": 0 },
                { "id": "o3", "key": k, "out_s": 1, "lane": 1, "grade": {} }
            ]),
        );
        let mut library = tonality_color::EditParams::default();
        library.exposure.ev = 0.6;
        let edits = BTreeMap::from([(
            k.clone(),
            ClipEdit {
                grade: Some(library),
                ..ClipEdit::default()
            },
        )]);
        let clips = BTreeMap::from([(k, clip)]);
        let body = prepare(&app, &t, &clips, &edits, &BTreeMap::new(), Codec::Av1).unwrap();
        let ev = |e: &serde_json::Value| e["edit"]["grade"]["exposure"]["ev"].as_f64();
        let (items, lanes) = (&body["clips"], &body["overlays"]);
        assert_eq!(ev(&items[0]), Some(0.6), "the clip's: {}", items[0]);
        assert_eq!(ev(&items[1]), Some(-1.0), "its own");
        assert!(
            items[2]["edit"]["grade"].is_null(),
            "its own identity: none"
        );
        assert_eq!(
            lanes[0]["edit"]["grade"]["saturation"], -50.0,
            "a lane's own"
        );
        assert_eq!(ev(&lanes[1]), Some(0.6), "a lane's clip's");
        assert!(
            lanes[2]["edit"]["grade"].is_null(),
            "a lane's identity: none"
        );

        // A lane grade that can't be read is refused, not left out.
        let mut bad = t.clone();
        bad.other["overlays"][0]["grade"] = json!({ "exposure": "bright" });
        let (status, why) =
            prepare(&app, &bad, &clips, &edits, &BTreeMap::new(), Codec::Av1).unwrap_err();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(why.contains("grade"), "{why}");
    }

    /// A piece's own grade is kept to its controls' ranges when the timeline is saved, as a photo's edit is, and
    /// each field kept is named by where it is; a video's over the storyline keeps the form it was written in, only
    /// its numbers outside changed (DESIGN.md §4, "Values kept to their range").
    #[test]
    fn a_pieces_grade_is_kept_to_its_ranges() {
        let k = "a".repeat(40);
        let mut t = Timeline::create("Ranges", 1);
        t.items = serde_json::from_value(json!([
            { "id": "a", "key": k, "in_s": 0.0, "out_s": 1.0 },
            { "id": "b", "key": k, "in_s": 1.0, "out_s": 2.0, "grade": { "saturation": 1e308, "vibrance": 12.5 } }
        ]))
        .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([
                { "id": "o1", "key": k, "out_s": 1, "lane": 0, "grade": { "exposure": { "ev": 9 }, "tone": { "contrast": 0 } } },
                { "id": "o2", "key": k, "out_s": 1, "lane": 1, "grade": { "exposure": { "ev": -0.5 } } }
            ]),
        );
        assert_eq!(
            clamp_grades(&mut t),
            [
                "items[1].grade.saturation",
                "overlays[0].grade.exposure.ev",
                "overlays[0].grade.tone.contrast"
            ]
        );
        let g = t.items[1].grade.as_ref().unwrap();
        assert_eq!((g.saturation, g.vibrance), (100.0, 12.5));
        assert_eq!(
            t.other["overlays"][0]["grade"],
            json!({ "exposure": { "ev": 5 }, "tone": { "contrast": 0.3 } })
        );
        assert_eq!(
            t.other["overlays"][1]["grade"],
            json!({ "exposure": { "ev": -0.5 } })
        );
        assert!(clamp_grades(&mut t).is_empty());
    }

    /// Before a clip's library grade changes, every piece of the person's timelines that played it with none of
    /// its own keeps the one it played with (an identity grade for none), a version of its own; a timeline without
    /// the clip, or whose pieces have their own, is left alone (PEER S-73).
    #[tokio::test]
    async fn a_library_grade_change_keeps_each_timelines_look() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, clip) = graded_app(tmp.path());
        let k = clip.key.clone();
        let mut uses = Timeline::create("Uses it", 1);
        uses.items = serde_json::from_value(json!([
            { "id": "a", "key": k, "in_s": 0.0, "out_s": 1.0 },
            { "id": "b", "key": k, "in_s": 1.0, "out_s": 2.0, "grade": { "saturation": 30 } }
        ]))
        .unwrap();
        uses.other.insert(
            "overlays".into(),
            json!([{ "id": "o", "key": k, "out_s": 1, "lane": 0 }]),
        );
        let mut other = Timeline::create("Another clip", 2);
        other.items = serde_json::from_value(
            json!([{ "id": "x", "key": "b".repeat(40), "in_s": 0.0, "out_s": 1.0 }]),
        )
        .unwrap();
        for t in [&uses, &other] {
            keep(&app, t).await.unwrap();
        }
        let head = versions_of(&app, &uses).await.head;

        let mut old = tonality_color::EditParams::default();
        old.exposure.ev = 0.6;
        assert_eq!(keep_looks(&app, &k, Some(&old)).await.unwrap(), 1);
        let now = kept(&app).await;
        let t = &now[&uses.id];
        assert_eq!(t.items[0].grade.as_ref().map(|g| g.exposure.ev), Some(0.6));
        assert_eq!(t.items[1].grade.as_ref().map(|g| g.saturation), Some(30.0));
        assert_eq!(
            overlay::of(t)[0].grade().unwrap().map(|g| g.exposure.ev),
            Some(0.6)
        );
        assert_eq!(
            now[&other.id], other,
            "a timeline without the clip is left alone"
        );
        let versions = versions_of(&app, t).await;
        assert_ne!(versions.head, head, "kept as a version of its own");

        // Every piece has its own now: nothing more to keep. A clip with none gives an identity grade.
        assert_eq!(keep_looks(&app, &k, None).await.unwrap(), 0);
        let mut fresh = Timeline::create("Fresh", 3);
        fresh.items =
            serde_json::from_value(json!([{ "id": "f", "key": k, "in_s": 0.0, "out_s": 1.0 }]))
                .unwrap();
        keep(&app, &fresh).await.unwrap();
        assert_eq!(keep_looks(&app, &k, None).await.unwrap(), 1);
        let g = kept(&app).await[&fresh.id].items[0].grade.clone().unwrap();
        assert!(tonality_video::edit::is_identity_grade(&g));
    }

    /// The phone writes the old grade onto its pieces before it saves the clip's new one (P-85, 4): the server's
    /// write-through then finds each piece with a grade of its own, the old one in the phone's form or an identity
    /// one as `{}`, and writes nothing, no version either (PEER S-73).
    #[tokio::test]
    async fn a_piece_the_phone_kept_is_left_as_it_is() {
        let tmp = tempfile::tempdir().unwrap();
        let (app, clip) = graded_app(tmp.path());
        let k = clip.key.clone();
        let mut old = tonality_color::EditParams::default();
        old.exposure.ev = 0.6;
        let mut phone = serde_json::to_value(&old).unwrap();
        phone["vibrance"] = json!(0.0);
        phone["masks"] = json!([]);
        let mut t = Timeline::create("Kept by the phone", 1);
        t.items = serde_json::from_value(
            json!([{ "id": "a", "key": k, "in_s": 0.0, "out_s": 1.0, "grade": phone }]),
        )
        .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([{ "id": "o", "key": k, "out_s": 1, "lane": 0, "grade": phone },
                   { "id": "i", "key": k, "out_s": 1, "lane": 1, "grade": {} }]),
        );
        keep(&app, &t).await.unwrap();
        let head = versions_of(&app, &t).await.head;
        assert_eq!(keep_looks(&app, &k, Some(&old)).await.unwrap(), 0);
        assert_eq!(keep_looks(&app, &k, None).await.unwrap(), 0);
        let now = &kept(&app).await[&t.id];
        assert_eq!(now, &t, "as the phone wrote it");
        assert_eq!(
            versions_of(&app, now).await.head,
            head,
            "no version of its own"
        );
    }

    #[test]
    fn a_films_name_is_the_timelines() {
        let mut t = Timeline::create("A walk / by the river.", 1);
        assert_eq!(file_name(&t, Codec::Av1), "A walk - by the river-.mp4");
        t.name = "../..".into();
        assert_eq!(file_name(&t, Codec::Av1), "timeline.mp4");
        t.name = "Été".into();
        assert_eq!(file_name(&t, Codec::Hevc), "Été.mov");
    }

    /// A picture overlay brought in from the phone (filed in the videos folder's `imported` folder) is no longer
    /// missing: the export sends the worker its file, with no clip; one this server hasn't is refused by its key.
    #[cfg(feature = "devices")]
    #[tokio::test]
    async fn a_picture_brought_in_is_sent_to_the_worker_with_its_file() {
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        let filed = videos.join("2026/2026-12-16/imported/picture-1.jpg");
        std::fs::create_dir_all(filed.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = (0..50_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&filed, &bytes).unwrap();
        let key = tonality_video::media::key(&filed).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config).unwrap();
        crate::footage::know_picture(&app, &filed).await;

        let clip: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "red.mp4", "root": 0, "name": "red.mp4", "size": 1, "duration": 4.0,
            "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": false, "timecode": null,
            "created": null, "camera": null,
        }))
        .unwrap();
        let mut t = Timeline::create("Over", 1);
        t.items = serde_json::from_value(json!([{ "key": clip.key, "in_s": 0.0, "out_s": 4.0 }]))
            .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([{ "id": "p", "kind": "picture", "key": key, "in_s": 0, "out_s": 2, "at_s": 1, "lane": 0,
                     "transform": { "scale": 0.5 }, "opacity": 0.75, "from": { "device": "iPhone" } }]),
        );
        let clips = BTreeMap::from([(clip.key.clone(), clip)]);
        let edits = BTreeMap::new();

        let pictures = pictures_of(&app, &t).await;
        assert_eq!(pictures.get(&key), Some(&filed));
        let body = prepare(&app, &t, &clips, &edits, &pictures, Codec::Av1).unwrap();
        let sent = &body["overlays"][0];
        assert_eq!(sent["path"], json!(filed), "{sent}");
        assert_eq!(
            (
                &sent["kind"],
                &sent["key"],
                &sent["out_s"],
                &sent["at_s"],
                &sent["opacity"]
            ),
            (
                &json!("picture"),
                &json!(key),
                &json!(2.0),
                &json!(1.0),
                &json!(0.75)
            )
        );
        assert_eq!(sent["transform"]["scale"], 0.5);
        assert!(sent.get("clip").is_none(), "a picture has no clip: {sent}");

        // Not brought in: refused as a missing clip, by its key.
        let (status, why) =
            prepare(&app, &t, &clips, &edits, &BTreeMap::new(), Codec::Av1).unwrap_err();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            why,
            format!(
                "This server hasn't the clips {key}: send them from the device that holds them."
            )
        );
    }

    /// A picture's preview: the worker is asked for the file this server filed under the key, at the width asked
    /// (kept within 64 to 4096), and its answer goes back with leave to keep it; a key this server hasn't is `404`.
    #[cfg(feature = "devices")]
    #[tokio::test]
    async fn a_pictures_preview_is_asked_of_the_worker_by_its_file() {
        use axum::Router;
        use axum::routing::{get, post};
        use tower::ServiceExt;
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        let filed = videos.join("2026/2026-12-17/imported/picture-1.jpg");
        std::fs::create_dir_all(filed.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = (0..50_000u32).map(|i| (i * 11 % 251) as u8).collect();
        std::fs::write(&filed, &bytes).unwrap();
        let key = tonality_video::media::key(&filed).unwrap();

        // A worker that says what it was asked.
        let worker = Router::new().route(
            "/v1/video/picture",
            post(|Json(body): Json<serde_json::Value>| async move {
                ([("content-type", "image/jpeg")], body.to_string())
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, worker).await.unwrap() });

        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.server.worker_url = format!("http://{at}");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config).unwrap();
        crate::footage::know_picture(&app, &filed).await;
        let r = Router::new()
            .route("/p/{key}/preview", get(picture_preview))
            .with_state(app);
        let ask = |uri: String| {
            let r = r.clone();
            async move {
                let req = axum::http::Request::builder()
                    .uri(uri)
                    .body(axum::body::Body::empty())
                    .unwrap();
                let resp = r.oneshot(req).await.unwrap();
                let (status, headers) = (resp.status(), resp.headers().clone());
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (status, headers, bytes)
            }
        };

        let (status, headers, bytes) = ask(format!("/p/{key}/preview?width=640")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(headers[header::CACHE_CONTROL], "private, max-age=86400");
        let asked: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            asked,
            json!({ "key": key, "path": filed, "width": 640 }),
            "{asked}"
        );
        // No width is 1280; one out of range is brought into it.
        let (_, _, bytes) = ask(format!("/p/{key}/preview")).await;
        let asked: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(asked["width"], 1280);
        let (_, _, bytes) = ask(format!("/p/{key}/preview?width=99999")).await;
        let asked: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(asked["width"], 4096);
        // A picture this server hasn't, and what is no key at all.
        let (status, _, _) = ask(format!("/p/{}/preview", "b".repeat(40))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = ask("/p/nonsense/preview".to_string()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// A picture in the storyline (the owner, 2026-12-17: an item's `"kind": "picture"`) is no clip: it is never
    /// looked up as one nor pending (even where its `from` names a take filed here), it is missing until it is brought
    /// in, and then the export sends the worker its file (`pictures`), the storyline's clips alone in `clips`, and the
    /// timeline whole; an overlay on a lane under the storyline is sent with its lane.
    #[cfg(feature = "devices")]
    #[tokio::test]
    async fn a_picture_in_the_storyline_is_sent_with_its_file_and_is_no_clip() {
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        let filed = videos.join("2026/2026-12-17/imported/picture-1.jpg");
        std::fs::create_dir_all(filed.parent().unwrap()).unwrap();
        let bytes: Vec<u8> = (0..50_000u32).map(|i| (i * 11 % 251) as u8).collect();
        std::fs::write(&filed, &bytes).unwrap();
        let key = tonality_video::media::key(&filed).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config).unwrap();
        let (day, take) = ("2026-12-17", "run-1/take-01");
        let dir = crate::footage::filed(&app, day, take, "").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mosaic.json"), "{}").unwrap();

        let clip: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "red.mp4", "root": 0, "name": "red.mp4", "size": 1, "duration": 4.0,
            "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": false, "timecode": null,
            "created": null, "camera": null,
        }))
        .unwrap();
        let mut t = Timeline::create("Pictured", 1);
        t.items = serde_json::from_value(json!([
            { "key": clip.key, "in_s": 0.0, "out_s": 4.0 },
            { "kind": "picture", "key": key, "in_s": 0, "out_s": 2, "fade_out": 0.5,
              "from": { "device": "iPhone", "take": { "day": day, "take": take } } },
            { "kind": "picture", "key": key, "in_s": 0, "out_s": 1 }
        ]))
        .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([{ "id": "u", "key": clip.key, "in_s": 0, "out_s": 2, "at_s": 6.5, "lane": -1 }]),
        );
        assert_eq!(
            t.clip_keys(),
            std::slice::from_ref(&clip.key),
            "never looked up as a clip"
        );
        assert_eq!(
            t.length(),
            8.5,
            "to the lane's end, past the storyline's 7 s"
        );
        let missing = t.missing(|k| k == clip.key);
        assert_eq!(missing, std::slice::from_ref(&key));
        assert!(
            pending::find(&app, &t, &missing).is_empty(),
            "a picture is never pending"
        );
        let clips = BTreeMap::from([(clip.key.clone(), clip)]);
        let edits = BTreeMap::new();
        // Not brought in yet: refused by its key.
        let (status, why) =
            prepare(&app, &t, &clips, &edits, &BTreeMap::new(), Codec::Av1).unwrap_err();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(why.contains(&key), "{why}");

        crate::footage::know_picture(&app, &filed).await;
        let pictures = pictures_of(&app, &t).await;
        assert_eq!(pictures.get(&key), Some(&filed));
        let body = prepare(&app, &t, &clips, &edits, &pictures, Codec::Av1).unwrap();
        assert_eq!(body["pictures"], json!([{ "key": key, "path": filed }]));
        assert_eq!(body["clips"].as_array().unwrap().len(), 1, "{body}");
        assert_eq!(body["timeline"]["items"][1]["kind"], "picture");
        assert_eq!(body["timeline"]["items"][1]["fade_out"], 0.5);
        assert_eq!(body["overlays"][0]["lane"], -1);
    }

    /// A title is sent to the worker to draw, not refused: its words and look (a field missing taking the phone's
    /// default), where and how long it lies, its lane, opacity and transform; no file, no clip. The server says it
    /// draws titles (`video.titles`).
    #[tokio::test]
    async fn a_title_is_sent_to_the_worker_and_not_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.video.folders = vec![tmp.path().join("films")];
        let app = App::new(config).unwrap();
        let clip: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "red.mp4", "root": 0, "name": "red.mp4", "size": 1, "duration": 4.0,
            "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": false, "timecode": null,
            "created": null, "camera": null,
        }))
        .unwrap();
        let mut t = Timeline::create("Titled", 1);
        t.items = serde_json::from_value(json!([{ "key": clip.key, "in_s": 0.0, "out_s": 4.0 }]))
            .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([{ "id": "t", "kind": "title", "key": "title", "in_s": 0, "out_s": 3, "at_s": 0.5, "lane": 1,
                     "transform": { "x": -0.22, "y": 0.3 }, "opacity": 0.9, "fade_in": 0.5,
                     "gain_db": -55, "muted": true,
                     "title": { "text": "Name\nWhat they do", "style": "lower-third", "size": 0.045, "box": true,
                                "bold": true, "align": "leading" } }]),
        );
        t.items[0].other.insert("speed".into(), json!(2));
        t.items[0].other.insert("fade_out".into(), json!(0.25));
        let clips = BTreeMap::from([(clip.key.clone(), clip)]);
        let body = prepare(
            &app,
            &t,
            &clips,
            &BTreeMap::new(),
            &BTreeMap::new(),
            Codec::Av1,
        )
        .unwrap();
        let sent = &body["overlays"][0];
        // Its fades go with it; the item's speed and fades with the timeline, as it is kept.
        assert_eq!(
            (&sent["fade_in"], sent.get("fade_out")),
            (&json!(0.5), None)
        );
        // Its own level too, kept to its range as read (an overlay's sound is mixed from what is sent).
        assert_eq!(
            (&sent["gain_db"], &sent["muted"]),
            (&json!(-40.0), &json!(true))
        );
        assert_eq!(
            (
                &body["timeline"]["items"][0]["speed"],
                &body["timeline"]["items"][0]["fade_out"]
            ),
            (&json!(2), &json!(0.25))
        );
        assert_eq!(
            (
                &sent["kind"],
                &sent["key"],
                &sent["in_s"],
                &sent["out_s"],
                &sent["at_s"],
                &sent["lane"]
            ),
            (
                &json!("title"),
                &json!("title"),
                &json!(0.0),
                &json!(3.0),
                &json!(0.5),
                &json!(1)
            ),
            "{sent}"
        );
        assert_eq!(sent["opacity"], 0.9);
        assert_eq!(
            (&sent["transform"]["x"], &sent["transform"]["y"]),
            (&json!(-0.22), &json!(0.3))
        );
        assert_eq!(
            sent["title"],
            json!({ "text": "Name\nWhat they do", "style": "lower-third", "size": 0.045, "colour": "#ffffff",
                    "box": true, "bold": true, "align": "leading" })
        );
        assert!(
            sent.get("path").is_none() && sent.get("clip").is_none(),
            "{sent}"
        );
        // A title as another reader may write it: its look the phone's defaults.
        t.other.insert(
            "overlays".into(),
            json!([{ "kind": "title", "key": "title", "out_s": 2, "title": { "text": "Hi" } }]),
        );
        let body = prepare(
            &app,
            &t,
            &clips,
            &BTreeMap::new(),
            &BTreeMap::new(),
            Codec::Av1,
        )
        .unwrap();
        assert_eq!(
            body["overlays"][0]["title"],
            json!({ "text": "Hi", "style": "plain", "size": 0.06, "colour": "#ffffff", "box": false,
                    "bold": false, "align": "centre" })
        );
        #[cfg(feature = "devices")]
        {
            let said = crate::video::device::capabilities(&app);
            assert_eq!(
                (&said["titles"], &said["speed"], &said["fades"]),
                (&json!(true), &json!(true), &json!(true))
            );
            assert_eq!(
                (&said["lanesBelow"], &said["storylinePictures"]),
                (&json!(true), &json!(true))
            );
        }
    }

    /// A lane clip's own speed and sound apart (the owner, 2026-12-17: a clip keeps both when it moves onto a
    /// lane) go to the worker with it; its cut is checked in its clip's own seconds, its length on the timeline at
    /// its speed; one without them is sent as before. The server says it does this (`video.laneSpeeds`).
    #[tokio::test]
    async fn a_lane_clip_is_sent_with_its_speed_and_its_sound_apart() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.video.folders = vec![tmp.path().join("films")];
        let app = App::new(config).unwrap();
        let clip: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "red.mp4", "root": 0, "name": "red.mp4", "size": 1, "duration": 4.0,
            "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": true, "timecode": null,
            "created": null, "camera": null,
        }))
        .unwrap();
        let mut t = Timeline::create("Sped", 1);
        t.items = serde_json::from_value(json!([{ "key": clip.key, "in_s": 0.0, "out_s": 1.0 }]))
            .unwrap();
        t.audio = serde_json::from_value(
            json!([{ "key": clip.key, "in_s": 0, "out_s": 4, "at_s": 0.5, "speed": 2 }]),
        )
        .unwrap();
        t.other.insert(
            "overlays".into(),
            json!([
                { "id": "s", "key": clip.key, "in_s": 0, "out_s": 4, "at_s": 0.5, "lane": 0, "speed": 2,
                  "sound_apart": true },
                { "id": "p", "key": clip.key, "in_s": 1, "out_s": 2, "at_s": 0, "lane": 1 }
            ]),
        );
        assert_eq!(t.length(), 2.5, "to the sped clip's end: 4 s of it at 2×");
        let clips = BTreeMap::from([(clip.key.clone(), clip)]);
        let body = prepare(
            &app,
            &t,
            &clips,
            &BTreeMap::new(),
            &BTreeMap::new(),
            Codec::Av1,
        )
        .unwrap();
        let (sped, plain) = (&body["overlays"][0], &body["overlays"][1]);
        assert_eq!(
            (
                &sped["speed"],
                &sped["sound_apart"],
                &sped["in_s"],
                &sped["out_s"]
            ),
            (&json!(2.0), &json!(true), &json!(0.0), &json!(4.0)),
            "{sped}"
        );
        assert!(
            plain.get("speed").is_none() && plain.get("sound_apart").is_none(),
            "{plain}"
        );
        assert_eq!(body["timeline"]["audio"][0]["speed"], 2);
        // Its cut stays in its clip's seconds: past the clip's 4 s, refused whatever its speed.
        t.other.insert(
            "overlays".into(),
            json!([{ "key": t.items[0].key, "in_s": 0, "out_s": 6, "at_s": 0, "speed": 2 }]),
        );
        let (status, why) = prepare(
            &app,
            &t,
            &clips,
            &BTreeMap::new(),
            &BTreeMap::new(),
            Codec::Av1,
        )
        .unwrap_err();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
        #[cfg(feature = "devices")]
        assert_eq!(
            crate::video::device::capabilities(&app)["laneSpeeds"],
            json!(true)
        );
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::Request;
    use axum::routing::{get, post};
    use tower::ServiceExt;

    async fn call(
        r: &Router,
        method: &str,
        uri: &str,
        if_match: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, Option<String>, serde_json::Value) {
        call_as(r, "test", method, uri, if_match, body).await
    }

    /// `call`, from editing session `session` (a tab of its own).
    async fn call_as(
        r: &Router,
        session: &str,
        method: &str,
        uri: &str,
        if_match: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, Option<String>, serde_json::Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("x-tonality-session", session);
        if let Some(m) = if_match {
            req = req.header(header::IF_MATCH, format!("\"{m}\""));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let resp = r.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let etag = resp
            .headers()
            .get(header::ETAG)
            .map(|v| v.to_str().unwrap().trim_matches('"').to_string());
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            etag,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    /// Saves are versions; one from a version since moved past is merged, or kept apart with its clash; one from a
    /// version not here is refused with the timeline as it stands; a version is named and opened again.
    #[tokio::test]
    async fn a_timeline_keeps_its_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = App::new(config).unwrap();
        let r = Router::new()
            .route("/t", post(create))
            .route("/t/{id}", get(one).put(put).delete(delete))
            .route("/t/{id}/history", get(history))
            .route("/t/{id}/history/checkout", post(checkout))
            .route("/t/{id}/history/{node}", get(version))
            .route("/t/{id}/history/{node}/label", axum::routing::put(label))
            .route(
                "/t/{id}/history/{node}/after",
                axum::routing::delete(delete_after),
            )
            .route("/t/{id}/export", post(export))
            .with_state(app);
        let (s, _, t) = call(&r, "POST", "/t", None, Some(json!({ "name": "Trip" }))).await;
        assert_eq!(s, StatusCode::CREATED);
        let id = t["id"].as_str().unwrap().to_string();
        let at = format!("/t/{id}");
        let (_, etag, got) = call(&r, "GET", &at, None, None).await;
        let first = got["head"].as_str().unwrap().to_string();
        assert_eq!(etag.as_deref(), Some(first.as_str()));

        // One tab renames it; another, from the same version, makes it 1080p: both.
        let mut renamed = got["timeline"].clone();
        renamed["name"] = json!("Summer");
        let (s, _, one_tab) = call_as(&r, "tab-1", "PUT", &at, Some(&first), Some(renamed)).await;
        assert_eq!(s, StatusCode::OK);
        let mut smaller = got["timeline"].clone();
        (smaller["width"], smaller["height"]) = (json!(1920), json!(1080));
        let (_, etag, two_tab) =
            call_as(&r, "tab-2", "PUT", &at, Some(&first), Some(smaller.clone())).await;
        assert_eq!(
            (&two_tab["name"], &two_tab["width"]),
            (&json!("Summer"), &json!(1920)),
            "{two_tab}"
        );
        // The rename, before any clip, went into the first version; the other tab's save, made from it as it was
        // made, takes it out into a version of its own and is put together with it.
        assert_eq!(one_tab["head"], first);
        assert_ne!(two_tab["merged"]["from"][0], json!(first));
        assert_eq!(etag.as_deref(), two_tab["head"].as_str());

        // A third, from the first version, renames it otherwise: kept apart, the clash said.
        let mut other = got["timeline"].clone();
        other["name"] = json!("Winter");
        let (_, _, three) = call_as(&r, "tab-3", "PUT", &at, Some(&first), Some(other)).await;
        assert_eq!(three["forked"], true);
        assert_eq!(three["conflict"]["settings"][0]["path"], "name");
        assert_eq!(three["conflict"]["settings"][0]["theirs"], "Summer");
        assert_eq!(three["name"], "Winter");

        // From a version not here: refused, with the timeline as it stands.
        let (s, _, stale) = call(&r, "PUT", &at, Some("gone"), Some(smaller)).await;
        assert_eq!(s, StatusCode::PRECONDITION_FAILED);
        assert_eq!(stale["timeline"]["name"], "Winter");

        // Named, and opened again.
        let merged = two_tab["head"].as_str().unwrap().to_string();
        let (s, _, _) = call(
            &r,
            "PUT",
            &format!("{at}/history/{merged}/label"),
            None,
            Some(json!({ "label": "Cut 1" })),
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        let (_, _, h) = call(&r, "GET", &format!("{at}/history"), None, None).await;
        let nodes = h["nodes"].as_array().unwrap();
        let named = nodes.iter().find(|n| n["id"] == merged).unwrap();
        assert_eq!(
            (&named["label"], &named["name"]),
            (&json!("Cut 1"), &json!("Summer"))
        );
        // A version read without opening it: what it holds, the current one left as it is.
        let (s, _, held) = call(&r, "GET", &format!("{at}/history/{merged}"), None, None).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(
            (&held["timeline"]["name"], &held["timeline"]["width"]),
            (&json!("Summer"), &json!(1920))
        );
        let (_, _, still) = call(&r, "GET", &at, None, None).await;
        assert_eq!(still["timeline"]["name"], "Winter");
        let (s, _, _) = call(&r, "GET", &format!("{at}/history/gone"), None, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (_, etag, back) = call(
            &r,
            "POST",
            &format!("{at}/history/checkout"),
            None,
            Some(json!({ "node": merged })),
        )
        .await;
        assert_eq!(
            (&back["name"], &back["width"]),
            (&json!("Summer"), &json!(1920))
        );
        assert_eq!(etag.as_deref(), Some(merged.as_str()));
        let (_, _, now) = call(&r, "GET", &at, None, None).await;
        assert_eq!(now["timeline"]["name"], "Summer");

        // Shared from another device: a clip this server hasn't is kept in a save, named as missing, and the
        // export refuses it by name.
        let mut shared = now["timeline"].clone();
        shared["items"] = json!([{ "key": "f".repeat(40), "in_s": 0.0, "out_s": 2.0, "from": { "device": "iPhone" } }]);
        let (_, head, _) = call(&r, "GET", &at, None, None).await;
        let (s, _, kept) = call(&r, "PUT", &at, head.as_deref(), Some(shared)).await;
        assert_eq!(s, StatusCode::OK, "{kept}");
        assert_eq!(kept["items"][0]["from"]["device"], "iPhone");
        let (_, _, got) = call(&r, "GET", &at, None, None).await;
        assert_eq!(got["missing"], json!(["f".repeat(40)]));
        let (s, _, _) = call(&r, "POST", &format!("{at}/export"), None, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // Trimmed on the phone: a version named as the phone names it, with the session it came from.
        let mut trim = kept.clone();
        for k in ["head", "merged", "forked", "conflict", "updated"] {
            trim.as_object_mut().unwrap().remove(k);
        }
        trim["items"][0]["out_s"] = json!(1.5);
        let trimmed = save_as(&r, &at, kept["head"].as_str().unwrap(), "phone", trim).await;
        let (_, _, h) = call(&r, "GET", &format!("{at}/history"), None, None).await;
        let nodes = h["nodes"].as_array().unwrap();
        let node = |id: &serde_json::Value| nodes.iter().find(|n| n["id"] == *id).unwrap().clone();
        let step = node(&trimmed["head"]);
        assert_eq!(
            (&step["summary"], &step["session"]),
            (&json!("Clip 1 trimmed"), &json!("phone"))
        );
        assert_eq!(node(&kept["head"])["summary"], "Clip added");
        assert_eq!(
            (&nodes[0]["summary"], &nodes[0]["session"]),
            (&serde_json::Value::Null, &serde_json::Value::Null),
            "the first version: nothing before it"
        );
        assert_eq!(node(&json!(merged))["summary"], "Frame 1920 × 1080");
        let n = nodes.len();

        // Everything after the named version deleted: it is current, and the branch beside it stays.
        let (s, etag, back) = call(
            &r,
            "DELETE",
            &format!("{at}/history/{merged}/after"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{back}");
        assert_eq!(
            (&back["name"], &back["items"], &back["head"]),
            (&json!("Summer"), &json!([]), &json!(merged))
        );
        assert_eq!(etag.as_deref(), Some(merged.as_str()));
        let (_, _, h) = call(&r, "GET", &format!("{at}/history"), None, None).await;
        let left: Vec<&serde_json::Value> = h["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| &n["id"])
            .collect();
        assert_eq!(h["head"], merged.as_str());
        assert_eq!(left.len(), n - 2, "the shared save and the trim");
        assert!(!left.contains(&&trimmed["head"]) && !left.contains(&&kept["head"]));
        assert!(left.contains(&&three["head"]));
        let (_, _, now) = call(&r, "GET", &at, None, None).await;
        assert_eq!(now["timeline"]["items"], json!([]));
        // Nothing after it now: nothing changes. Not a version, or not a timeline: not found.
        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("{at}/history/{merged}/after"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        let (_, _, h) = call(&r, "GET", &format!("{at}/history"), None, None).await;
        assert_eq!(h["nodes"].as_array().unwrap().len(), n - 2);
        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("{at}/history/nowhere/after"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("/t/p0/history/{merged}/after"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);

        // Deleted: its versions go with it.
        let (s, _, _) = call(&r, "DELETE", &at, None, None).await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        let (s, _, _) = call(&r, "GET", &format!("{at}/history"), None, None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    /// A save from one editing session (`call`'s are all one).
    async fn save_as(
        r: &Router,
        at: &str,
        base: &str,
        session: &str,
        body: serde_json::Value,
    ) -> serde_json::Value {
        let req = Request::builder()
            .method("PUT")
            .uri(at)
            .header("x-tonality-session", session)
            .header(header::IF_MATCH, format!("\"{base}\""))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = r.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// Each item gets an id when saved; two devices trimming different clips from one version are put together,
    /// and the same cut of one clip changed on both is a clash named by the item's id.
    #[tokio::test]
    async fn items_are_put_together_by_id() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let r = Router::new()
            .route("/t", post(create))
            .route("/t/{id}", get(one).put(put))
            .with_state(App::new(config).unwrap());
        let (_, _, t) = call(&r, "POST", "/t", None, Some(json!({ "name": "Trip" }))).await;
        let at = format!("/t/{}", t["id"].as_str().unwrap());
        let (_, head, got) = call(&r, "GET", &at, None, None).await;
        // Clips another device holds, so the save keeps them unchecked; sent without ids.
        let mut two = got["timeline"].clone();
        two["items"] = json!([
            { "key": "a".repeat(40), "in_s": 0.0, "out_s": 2.0 },
            { "key": "b".repeat(40), "in_s": 0.0, "out_s": 2.0 }
        ]);
        let (s, head, saved) = call(&r, "PUT", &at, head.as_deref(), Some(two)).await;
        assert_eq!(s, StatusCode::OK, "{saved}");
        let ids: Vec<String> = (0..2)
            .map(|i| saved["items"][i]["id"].as_str().unwrap().to_string())
            .collect();
        assert_ne!(ids[0], ids[1]);
        let mut from = saved.clone();
        for k in ["head", "merged", "forked", "conflict", "updated"] {
            from.as_object_mut().unwrap().remove(k);
        }
        let mut phone = from.clone();
        phone["items"][0]["in_s"] = json!(0.5);
        let head = head.unwrap();
        save_as(&r, &at, &head, "phone", phone).await;
        let mut tab = from.clone();
        tab["items"][1]["out_s"] = json!(1.5);
        let both = save_as(&r, &at, &head, "tab", tab).await;
        assert!(both["conflict"].is_null(), "{both}");
        assert_eq!(
            (&both["items"][0]["in_s"], &both["items"][1]["out_s"]),
            (&json!(0.5), &json!(1.5))
        );
        assert_eq!(both["items"][0]["id"], ids[0].as_str());
        // The same in point, set otherwise: a clash, by the item's id.
        let mut late = from;
        late["items"][0]["in_s"] = json!(0.25);
        let clash = save_as(&r, &at, &head, "laptop", late).await;
        assert_eq!(clash["forked"], true);
        assert_eq!(
            clash["conflict"]["settings"][0]["path"],
            format!("items/{}/in_s", ids[0])
        );
        assert_eq!(clash["conflict"]["settings"][0]["theirs"], 0.5);
        assert_eq!(clash["conflict"]["settings"][0]["yours"], 0.25);
    }

    /// An export being made is cancelled by its timeline's route: the job stops, the export stays in the list as
    /// cancelled, a second cancel is refused as finished, and an export this timeline hasn't is not found.
    #[tokio::test]
    async fn an_export_is_cancelled_while_it_is_made() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        // No worker answers: an export being made reads its state from its job alone.
        config.server.worker_url = "http://127.0.0.1:9".into();
        let app = App::new(config).unwrap();
        let r = Router::new()
            .route("/t", post(create))
            .route("/t/{id}/exports", get(exports))
            .route(
                "/t/{id}/exports/{job}",
                axum::routing::delete(cancel_export),
            )
            .with_state(app.clone());
        let (_, _, t) = call(&r, "POST", "/t", None, Some(json!({ "name": "Trip" }))).await;
        let id = t["id"].as_str().unwrap().to_string();
        let head = versions_of(&app, &kept(&app).await.remove(&id).unwrap())
            .await
            .head;
        // A job as `start` runs it: the work raced against a cancel.
        let job = app.jobs.start();
        job.push("progress", json!({ "overall": 0.3 }));
        let running = job.clone();
        let work = tokio::spawn(async move {
            tokio::select! {
                _ = std::future::pending::<()>() => {}
                _ = running.stopped() => cancelled(&running),
            }
        });
        keep_export(
            &app,
            &id,
            Export {
                id: job.id.clone(),
                node: head,
                created: now_ms(),
                codec: "av1".into(),
                width: 1920,
                height: 1080,
                fps: 30.0,
                duration: 4.0,
                file: "Trip.mp4".into(),
            },
        )
        .await
        .unwrap();
        let (_, _, list) = call(&r, "GET", &format!("/t/{id}/exports"), None, None).await;
        assert_eq!(list["exports"][0]["state"], "exporting");

        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("/t/{id}/exports/{}", job.id),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NO_CONTENT);
        tokio::time::timeout(std::time::Duration::from_secs(5), work)
            .await
            .unwrap()
            .unwrap();
        let (_, _, list) = call(&r, "GET", &format!("/t/{id}/exports"), None, None).await;
        assert_eq!(list["exports"][0]["state"], "cancelled");
        assert!(list["exports"][0].get("download").is_none());

        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("/t/{id}/exports/{}", job.id),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT, "already finished");
        let (s, _, _) = call(
            &r,
            "DELETE",
            &format!("/t/{id}/exports/{}", "f".repeat(32)),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    /// A timeline's exports are kept with its versions: listed newest first, on the version each was made from, by
    /// every device and after a restart; one whose film the worker's outbox still has is ready, with its film served
    /// by ranges, and one whose film is gone is listed as gone, without a film to play.
    #[tokio::test]
    async fn a_timelines_exports_are_kept_with_its_history() {
        // The worker's outbox, as a stand-in: one film there, every other gone.
        let here = "a".repeat(32);
        let gone = "b".repeat(32);
        let outbox = Router::new().route(
            "/v1/video/outbox/{job}/{file}",
            get({
                let here = here.clone();
                move |Path((job, _)): Path<(String, String)>| async move {
                    if job == here {
                        (
                            StatusCode::PARTIAL_CONTENT,
                            [("content-range", "bytes 0-0/4")],
                            "f",
                        )
                            .into_response()
                    } else {
                        StatusCode::NOT_FOUND.into_response()
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let worker = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(axum::serve(listener, outbox).into_future());

        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        config.server.worker_url = worker;
        let routes = |app: Arc<App>| {
            Router::new()
                .route("/t", post(create))
                .route("/t/{id}", get(one).put(put))
                .route("/t/{id}/exports", get(exports))
                .route("/t/{id}/exports/{job}/file", get(export_file))
                .with_state(app)
        };
        let app = App::new(config.clone()).unwrap();
        let r = routes(app.clone());
        let (_, _, t) = call(&r, "POST", "/t", None, Some(json!({ "name": "Trip" }))).await;
        let id = t["id"].as_str().unwrap().to_string();
        let (_, _, got) = call(&r, "GET", &format!("/t/{id}"), None, None).await;
        let first = got["head"].as_str().unwrap().to_string();
        let mut renamed = got["timeline"].clone();
        renamed["name"] = json!("Trip, cut");
        let (_, _, saved) = call(&r, "PUT", &format!("/t/{id}"), Some(&first), Some(renamed)).await;
        let second = saved["head"].as_str().unwrap().to_string();
        let made = |job: &str, node: &str, created: u64| Export {
            id: job.into(),
            node: node.into(),
            created,
            codec: "hevc".into(),
            width: 1920,
            height: 1080,
            fps: 30.0,
            duration: 26.4,
            file: "Trip.mov".into(),
        };
        keep_export(&app, &id, made(&gone, &first, 1))
            .await
            .unwrap();
        keep_export(&app, &id, made(&here, &second, 2))
            .await
            .unwrap();

        // Read again by a server started afresh: the record is the store's, not the jobs in memory.
        let r = routes(App::new(config).unwrap());
        let (s, _, list) = call(&r, "GET", &format!("/t/{id}/exports"), None, None).await;
        assert_eq!(s, StatusCode::OK);
        let list = list["exports"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            (&list[0]["id"], &list[0]["node"]),
            (&json!(here), &json!(second)),
            "newest first"
        );
        assert_eq!(list[0]["state"], "ready");
        assert_eq!(list[0]["codec"], "hevc");
        assert_eq!(list[0]["duration"], 26.4);
        assert_eq!(list[0]["download"], format!("/t/{id}/exports/{here}/file"));
        assert_eq!(list[1]["state"], "gone");
        assert!(
            list[1].get("download").is_none(),
            "a film gone isn't offered"
        );

        // One made today whose film never reached the outbox: the server stopped while it was made. Failed, saying so.
        let cut = "c".repeat(32);
        keep_export(&app, &id, made(&cut, &second, now_ms()))
            .await
            .unwrap();
        let (_, _, list) = call(&r, "GET", &format!("/t/{id}/exports"), None, None).await;
        let interrupted = list["exports"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == json!(cut))
            .unwrap();
        assert_eq!(
            (&interrupted["state"], &interrupted["message"]),
            (&json!("failed"), &json!(INTERRUPTED))
        );
        assert!(interrupted.get("download").is_none());

        let resp = r
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/t/{id}/exports/{here}/file?download"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
        assert!(
            resp.headers()[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .contains("Trip.mov")
        );
        let (s, _, _) = call(
            &r,
            "GET",
            &format!("/t/{id}/exports/{gone}/file"),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _, _) = call(
            &r,
            "GET",
            &format!("/t/{id}/exports/{}/file", "c".repeat(32)),
            None,
            None,
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "not one of its exports");
    }
}
