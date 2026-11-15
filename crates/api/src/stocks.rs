// SPDX-License-Identifier: Apache-2.0
//! Film stocks as data (DESIGN.md §7, "Stocks"; docs/STOCKS.md). A stock is a file read from its maker's datasheet
//! and imported into the install: the api keeps it in `<state>/stocks/<id>.json` exactly as it came, so it can be
//! handed back as it was, and the renderer derives what it needs from it (`sidecar_color::stock`). One set for
//! the install. The worker renders exports through them, so each is handed to it on import and again whenever the
//! api starts. Sidecar ships no stock.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use sidecar_color::stock::{StockFile, StockModel, valid_id};

use crate::App;

pub use sidecar_color::stock::FILE_LIMIT;

/// What the list shows of a stock.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StockInfo {
    pub id: String,
    pub name: String,
    pub maker: String,
    /// `black-and-white` or `colour`.
    pub kind: &'static str,
    pub sheet: sidecar_color::stock::Sheet,
}

/// `GET /api/stocks/{id}`: what the browser renders with, beside what the list shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stock {
    #[serde(flatten)]
    info: StockInfo,
    /// Black and white's model; `None` for a colour stock.
    model: Option<StockModel>,
    /// A colour stock as the packer takes it; `None` for black and white, and for a colour stock this install
    /// can't render: its profile is measured through two standards only the operator can supply, which the
    /// worker reads (`sidecar_worker::stocks`).
    slide: Option<sidecar_color::slide::SlideModel>,
}

fn dir(app: &App) -> PathBuf {
    app.config.server.state_dir.join("stocks")
}

fn info(f: &StockFile) -> StockInfo {
    StockInfo {
        id: f.id.clone(),
        name: f.name.clone(),
        maker: f.maker.clone(),
        kind: if f.colour.is_some() {
            "colour"
        } else {
            "black-and-white"
        },
        sheet: f.sheet.clone(),
    }
}

fn read(app: &App, id: &str) -> Option<(Vec<u8>, StockFile)> {
    if !valid_id(id) {
        return None;
    }
    let bytes = std::fs::read(dir(app).join(format!("{id}.json"))).ok()?;
    let file = StockFile::parse(&bytes).ok()?;
    Some((bytes, file))
}

/// `GET /api/stocks`: every stock the install has, by name.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    let mut out: Vec<StockInfo> = std::fs::read_dir(dir(&app))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| StockFile::parse(&std::fs::read(e.path()).ok()?).ok())
        .map(|f| info(&f))
        .collect();
    out.sort_by_key(|s| (s.maker.to_lowercase(), s.name.to_lowercase()));
    Json(out).into_response()
}

/// `POST /api/stocks`, the stock file as the body: checked (a file that doesn't cover what the model needs is
/// refused, saying which quantity and range), stored as it came, handed to the worker. A file with the id of one
/// already there replaces it: a corrected reading of the same sheet.
pub async fn import(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let file = match StockFile::parse(&body) {
        Ok(f) => f,
        Err(e) => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("Not a usable stock file. {e}"),
            )
                .into_response();
        }
    };
    let stored = (|| -> Result<()> {
        let d = dir(&app);
        std::fs::create_dir_all(&d)?;
        let tmp = d.join(format!(".{}.json.tmp", file.id));
        std::fs::write(&tmp, &body)?;
        std::fs::rename(&tmp, d.join(format!("{}.json", file.id)))?;
        Ok(())
    })();
    if let Err(e) = stored {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Couldn't store the stock: {e:#}"),
        )
            .into_response();
    }
    if let Err(e) = push(&app, &file.id, body.to_vec()).await {
        return (
            StatusCode::BAD_GATEWAY,
            format!("Stored, but the worker didn't take it, so exports can't use it yet: {e:#}"),
        )
            .into_response();
    }
    Json(info(&file)).into_response()
}

/// `GET /api/stocks/{id}`: the list's entry and the model the browser renders with.
pub async fn get(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some((_, file)) = read(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The worker holds the standards a colour stock is profiled through; the first request for one measures it.
    let slide = match file.colour {
        Some(_) => match app
            .http
            .get(app.worker(&format!("/v1/stocks/{id}/slide")))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r.json().await.ok(),
            _ => None,
        },
        None => None,
    };
    // The fit runs here, once per request; the browser caches the answer.
    let built = tokio::task::spawn_blocking(move || Stock {
        info: info(&file),
        model: file.model(),
        slide,
    })
    .await;
    match built {
        Ok(s) => Json(s).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// `GET /api/stocks/{id}/profile`: a colour stock's profile (`sidecar_color::slide::SlideProfile::to_bytes`),
/// relayed from the worker: the response table the browser's develop pass reads. It holds the slide's colours,
/// not the standards they were measured through.
pub async fn profile(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    if read(&app, &id).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let resp = app
        .http
        .get(app.worker(&format!("/v1/stocks/{id}/profile")))
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => match r.bytes().await {
            Ok(bytes) => (
                [
                    (header::CONTENT_TYPE, "application/octet-stream"),
                    (header::CACHE_CONTROL, "private, no-cache"),
                ],
                bytes,
            )
                .into_response(),
            Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        },
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

/// `GET /api/stocks/{id}/file`: the file exactly as it was imported, to keep or to share.
pub async fn file(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some((bytes, _)) = read(&app, &id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{id}.json\""),
            ),
        ],
        bytes,
    )
        .into_response()
}

/// `DELETE /api/stocks/{id}`. Edits that name it keep its name, and render without it until it is imported again.
pub async fn remove(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    if !valid_id(&id) || std::fs::remove_file(dir(&app).join(format!("{id}.json"))).is_err() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let _ = app
        .http
        .delete(app.worker(&format!("/v1/stocks/{id}")))
        .send()
        .await;
    StatusCode::NO_CONTENT.into_response()
}

async fn push(app: &App, id: &str, bytes: Vec<u8>) -> Result<()> {
    let resp = app
        .http
        .put(app.worker(&format!("/v1/stocks/{id}")))
        .body(bytes)
        .send()
        .await
        .context("the worker didn't answer")?;
    let status = resp.status();
    anyhow::ensure!(
        status.is_success(),
        "{status}: {}",
        resp.text().await.unwrap_or_default()
    );
    Ok(())
}

impl App {
    /// At start: hand the worker every stored stock, which it may have lost with its cache.
    pub(crate) fn start_stock_sync(self: &Arc<Self>) {
        let app = self.clone();
        tokio::spawn(async move {
            let files: Vec<PathBuf> = std::fs::read_dir(dir(&app))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "json"))
                .collect();
            for _attempt in 0..30 {
                let mut failed = 0;
                for p in &files {
                    let (Some(id), Ok(bytes)) =
                        (p.file_stem().and_then(|s| s.to_str()), std::fs::read(p))
                    else {
                        continue;
                    };
                    if push(&app, id, bytes).await.is_err() {
                        failed += 1;
                    }
                }
                if failed == 0 {
                    if !files.is_empty() {
                        tracing::info!("stocks: handed the worker {} stored stocks", files.len());
                    }
                    return;
                }
                // The worker may still be starting.
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            }
            tracing::warn!(
                "stocks: the worker wouldn't take the stored stocks; exports through them will fail"
            );
        });
    }
}
