// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Model masks (module `masks`; DESIGN.md §15): the masks the worker's `tonality-ml` makes for a photo, and the
//! models this server has. Relayed to the worker, which makes and caches them.

use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{App, AssetRecord, asset_for, pixels, pixels_for, relay};

/// `GET /api/models` — each model Tonalité can run and where this server stands with it (Settings → Models).
pub async fn models(State(app): State<Arc<App>>) -> Response {
    relay(app.http.get(app.worker("/v1/models")).send().await).await
}

/// `GET /api/activity` — what the models are running now, `{ model, task, first, ms }` or `null`: the photo's
/// processing note names the model and the step while a mask or depth request waits on it.
pub async fn activity(State(app): State<Arc<App>>) -> Response {
    relay(app.http.get(app.worker("/v1/activity")).send().await).await
}

/// `?refine=1` on the mask set: the subject's edge refined in the same go (Settings: both steps at once).
#[derive(serde::Deserialize)]
pub struct ListQuery {
    #[serde(default)]
    refine: u8,
}

/// `GET /api/assets/{key}/masks` — which masks this photo has, and its faces: `{ available, names, faces, airlight,
/// madeBy, refined, refinable }`, computed on first use. Not cached by the browser: "unavailable" must not outlive
/// installing the models.
pub async fn list(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<ListQuery>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    list_for(&app, &key, &rec, q.refine == 1).await
}

/// The mask set of a photo already found (a device's, `device_assets`, as well as the browser's).
pub(crate) async fn list_for(app: &App, key: &str, rec: &AssetRecord, refine: bool) -> Response {
    let _ = app.ingest(&rec.path).await;
    let refine = if refine { "?refine=1" } else { "" };
    relay(
        app.http
            .get(app.worker(&format!("/v1/assets/{key}/masks{refine}")))
            .send()
            .await,
    )
    .await
}

/// `POST /api/assets/{key}/masks/refine` — "Refine edges": the subject mask's edge refined by ViTMatte (the add-on
/// `matte-vitmatte`), in place of the first one; the mask set as it then is.
pub async fn refine(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    if asset_for(&app, &key).await.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    refine_for(&app, &key).await
}

/// "Refine edges" for a photo already found.
pub(crate) async fn refine_for(app: &App, key: &str) -> Response {
    relay(
        app.http
            .post(app.worker(&format!("/v1/assets/{key}/masks/refine")))
            .send()
            .await,
    )
    .await
}

/// `GET /api/assets/{key}/masks/{name}` — one mask as a greyscale PNG, in the proxy's frame. Keyed by content
/// like a proxy, so cached like one.
pub async fn one(
    State(app): State<Arc<App>>,
    Path((key, name)): Path<(String, String)>,
) -> Response {
    if !mask_name(&name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    pixels(&app, &key, format!("/v1/assets/{key}/masks/{name}")).await
}

/// One mask of a photo already found.
pub(crate) async fn one_for(app: &App, key: &str, rec: &AssetRecord, name: &str) -> Response {
    if !mask_name(name) {
        return StatusCode::NOT_FOUND.into_response();
    }
    pixels_for(app, rec, format!("/v1/assets/{key}/masks/{name}")).await
}

/// A mask's name as the worker spells them (`face-skin`, `person-2`): nothing else reaches its path.
fn mask_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
