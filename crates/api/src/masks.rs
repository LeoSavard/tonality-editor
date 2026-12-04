// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Model masks (module `masks`; DESIGN.md §15): the masks the worker's `tonality-ml` makes for a photo, and the
//! models this server has. Relayed to the worker, which makes and caches them.

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};

use crate::{App, asset_for, pixels, relay};

/// `GET /api/models` — each model Tonalité can run and where this server stands with it (Settings → Models).
pub async fn models(State(app): State<Arc<App>>) -> Response {
    relay(app.http.get(app.worker("/v1/models")).send().await).await
}

/// `GET /api/activity` — what the models are running now, `{ model, task, first, ms }` or `null`: the photo's
/// processing note names the model and the step while a mask or depth request waits on it.
pub async fn activity(State(app): State<Arc<App>>) -> Response {
    relay(app.http.get(app.worker("/v1/activity")).send().await).await
}

/// `GET /api/assets/{key}/masks` — which masks this photo has, and its faces: `{ available, names, faces }`,
/// computed on first use. Not cached by the browser: "unavailable" must not outlive installing the models.
pub async fn list(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = app.ingest(&rec.path).await;
    relay(
        app.http
            .get(app.worker(&format!("/v1/assets/{key}/masks")))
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
    if !name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
        return StatusCode::NOT_FOUND.into_response();
    }
    pixels(&app, &key, format!("/v1/assets/{key}/masks/{name}")).await
}
