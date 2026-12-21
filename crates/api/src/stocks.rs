// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Film stocks as data (DESIGN.md §7, "Stocks"; docs/STOCKS.md). A stock is a file read from its maker's datasheet
//! and imported into the install: the api keeps it in `<state>/stocks/<id>.json` exactly as it came, so it can be
//! handed back as it was, and the renderer derives what it needs from it (`tonality_color::stock`). One set for
//! the install. The worker renders exports through them, so each is handed to it on import and again whenever the
//! api starts. Tonalité ships no stock.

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
use tonality_color::stock::{StockFile, StockModel, valid_id};

use crate::App;

pub use tonality_color::stock::FILE_LIMIT;

/// What the list shows of a stock.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StockInfo {
    pub id: String,
    pub name: String,
    pub maker: String,
    /// `black-and-white` or `colour`.
    pub kind: &'static str,
    pub sheet: tonality_color::stock::Sheet,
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
    /// worker reads (`tonality_worker::stocks`).
    slide: Option<tonality_color::slide::SlideModel>,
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
    // Checked when it was imported; read, not checked again (`list`).
    let file: StockFile = serde_json::from_slice(&bytes).ok()?;
    Some((bytes, file))
}

/// `GET /api/stocks`: every stock the install has, by name. The files were checked when they were imported, so
/// they are only read here, not checked again (the check fits each curve: about 0.3 s a stock), and off the async
/// runtime, which a slow disk would otherwise hold up for every request.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    let d = dir(&app);
    let listed = tokio::task::spawn_blocking(move || {
        let mut out: Vec<StockInfo> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                serde_json::from_slice::<StockFile>(&std::fs::read(e.path()).ok()?).ok()
            })
            .map(|f| info(&f))
            .collect();
        out.sort_by_key(|s| (s.maker.to_lowercase(), s.name.to_lowercase()));
        out
    })
    .await;
    match listed {
        Ok(out) => Json(out).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Why a stock file was not stored.
#[derive(Debug)]
pub enum NotStored {
    /// The file doesn't cover what the model needs, or is no stock file: the sentence says which quantity and
    /// range, as `POST /api/stocks` and `tonality stock import` both answer it.
    Refused(String),
    /// The state directory couldn't be written.
    Io(String),
}

impl std::fmt::Display for NotStored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NotStored::Refused(s) | NotStored::Io(s) => f.write_str(s),
        }
    }
}

/// Check a stock file and keep it in `<state_dir>/stocks/<id>.json` exactly as it came. A file with the id of
/// one already there replaces it: a corrected reading of the same sheet. The worker is not told; `import` and
/// the api's start do that.
pub fn store(
    state_dir: &std::path::Path,
    bytes: &[u8],
) -> Result<(StockFile, StockInfo), NotStored> {
    let file = StockFile::parse(bytes)
        .map_err(|e| NotStored::Refused(format!("Not a usable stock file. {e}")))?;
    let d = state_dir.join("stocks");
    (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&d)?;
        let tmp = d.join(format!(".{}.json.tmp", file.id));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, d.join(format!("{}.json", file.id)))
    })()
    .map_err(|e| NotStored::Io(format!("Couldn't store the stock: {e}")))?;
    let info = info(&file);
    Ok((file, info))
}

/// `tonality stock import FILE…`: each file, or each `.json` in each folder, stored as `POST /api/stocks` stores
/// it, with the server stopped or running (a running one hands the worker its stocks when it next starts). One
/// line per file; `true` when every file was taken.
pub fn import_files(
    state_dir: &std::path::Path,
    paths: &[PathBuf],
    out: &mut impl std::io::Write,
) -> std::io::Result<bool> {
    let mut files = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(p)?
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.extension().is_some_and(|x| x == "json") && f.is_file())
                .collect();
            inside.sort();
            if inside.is_empty() {
                writeln!(out, "{}: no .json files in this folder", p.display())?;
            }
            files.extend(inside);
        } else {
            files.push(p.clone());
        }
    }
    let mut all = true;
    for f in files {
        let result = std::fs::read(&f)
            .map_err(|e| NotStored::Io(format!("Couldn't read it: {e}")))
            .and_then(|bytes| store(state_dir, &bytes));
        match result {
            Ok((_, i)) => writeln!(
                out,
                "{}: imported {} ({} {})",
                f.display(),
                i.id,
                i.maker,
                i.name
            )?,
            Err(e) => {
                all = false;
                writeln!(out, "{}: refused. {e}", f.display())?;
            }
        }
    }
    Ok(all)
}

/// `POST /api/stocks`, the stock file as the body: checked (a file that doesn't cover what the model needs is
/// refused, saying which quantity and range), stored as it came (`store`), handed to the worker.
pub async fn import(State(app): State<Arc<App>>, body: Bytes) -> Response {
    let file = match store(&app.config.server.state_dir, &body) {
        Ok((file, _)) => file,
        Err(NotStored::Refused(e)) => return (StatusCode::UNPROCESSABLE_ENTITY, e).into_response(),
        Err(NotStored::Io(e)) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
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

/// `GET /api/stocks/{id}/profile`: a colour stock's profile (`tonality_color::slide::SlideProfile::to_bytes`),
/// relayed from the worker: the response table the browser's develop pass reads. It holds the slide's colours,
/// not the standards they were measured through.
pub async fn profile(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Response {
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
            Ok(bytes) => {
                // A validator, so a device keeps the profile (4 MB and more) and asks again only whether it changed
                // (tonalite-ios PEER.md P-21): its content's hash.
                let tag = profile_etag(&bytes);
                if headers
                    .get(header::IF_NONE_MATCH)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.split(',').any(|t| t.trim() == tag))
                {
                    return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
                }
                (
                    [
                        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                        (header::CACHE_CONTROL, "private, no-cache".to_string()),
                        (header::ETAG, tag),
                    ],
                    bytes,
                )
                    .into_response()
            }
            Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        },
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    }
}

/// A profile's ETag: a hash of its bytes and its length (the same bytes, the same tag, while this build runs).
fn profile_etag(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("\"{:016x}-{}\"", h.finish(), bytes.len())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profiles_tag_follows_its_bytes() {
        let a = profile_etag(b"one profile");
        assert_eq!(
            a,
            profile_etag(b"one profile"),
            "the same bytes, the same tag"
        );
        assert_ne!(a, profile_etag(b"one profilf"), "other bytes, another tag");
        assert!(
            a.starts_with('"') && a.ends_with("-11\""),
            "a quoted tag with the length: {a}"
        );
    }

    const SYNTHETIC: &str = include_str!("../../color/testdata/synthetic-stock.json");

    /// The command imports what the api would, and refuses a file whose sheet stops short with the api's own
    /// sentence; the other files still go in.
    #[test]
    fn the_command_imports_a_stock_and_refuses_a_short_one_as_the_api_does() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let src = dir.path().join("stocks");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a-synthetic.json"), SYNTHETIC).unwrap();
        let mut short: serde_json::Value = serde_json::from_str(SYNTHETIC).unwrap();
        short["id"] = "short-one".into();
        short["blackAndWhite"]["sensitivity"]["covers"] = serde_json::json!([400, 700]);
        let short = serde_json::to_vec(&short).unwrap();
        std::fs::write(src.join("b-short.json"), &short).unwrap();
        std::fs::write(src.join("notes.txt"), "not a stock").unwrap();

        let mut out = Vec::new();
        let all = import_files(&state, std::slice::from_ref(&src), &mut out).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!all, "{out}");

        let id = StockFile::parse(SYNTHETIC.as_bytes()).unwrap().id;
        let stored = std::fs::read(state.join("stocks").join(format!("{id}.json"))).unwrap();
        assert_eq!(stored, SYNTHETIC.as_bytes(), "stored exactly as it came");
        assert!(
            out.contains(&format!("a-synthetic.json: imported {id}")),
            "{out}"
        );

        // The sentence `POST /api/stocks` answers with 422.
        let api = match store(&dir.path().join("elsewhere"), &short) {
            Err(NotStored::Refused(e)) => e,
            other => panic!("{other:?}"),
        };
        assert!(
            api.starts_with("Not a usable stock file. ") && api.contains("400–700 nm"),
            "{api}"
        );
        assert!(
            out.contains(&format!("b-short.json: refused. {api}")),
            "{out}"
        );
        assert!(!state.join("stocks/short-one.json").exists());
        assert_eq!(out.lines().count(), 2, "the .txt is not read: {out}");
    }
}
