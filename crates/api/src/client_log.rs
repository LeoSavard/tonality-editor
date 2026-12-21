// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The diagnostic log (docs/ARCHITECTURE.md, "The diagnostic log"): what a page did, as the page tells it, beside
//! what this server did for it, for a fault that shows only on a device that can't be looked into (a phone).
//!
//! A page that records (`web/src/lib/debuglog.ts`, turned on by its person) sends its entries in batches to `POST
//! /api/client-log`, and names its session in the `X-Tonality-Log` header of every request it makes. Each entry,
//! and each such request as the server answered it (`layer`), is one line of
//! `<state>/logs/client/<yyyy-mm-dd>.ndjson`, with the session and the person. Nothing is written for a request
//! without the header. A body is 256 kB at most, a day's file 50 MB, and files older than 14 days are deleted.
//! `GET /api/client-log?session=…` gives a session's lines back in the order they happened.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::{Body, Bytes, HttpBody},
    extract::{Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::App;

/// The header a recording page names its session in.
pub const HEADER: &str = "x-tonality-log";
/// The most a batch's body may be, bytes.
pub const BODY_CAP: usize = 256 * 1024;
/// The most a day's file may grow to, bytes: past it, lines are dropped until the next day.
const DAY_CAP: u64 = 50 * 1024 * 1024;
/// How many days a file is kept.
const KEEP_DAYS: i64 = 14;
/// An answer this small is read for its job id or its error, bytes.
const READ: u64 = 4096;

/// One writer at a time: lines are whole.
static WRITING: Mutex<()> = Mutex::new(());

fn dir(app: &App) -> PathBuf {
    app.config.server.state_dir.join("logs").join("client")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// The day of a time, `yyyy-mm-dd` (UTC): a file's name.
fn day(ms: u64) -> String {
    tonality_xmp::rfc3339((ms / 1000) as i64)[..10].to_string()
}

/// A session's name as a page may give it: letters, digits, `-` and `_`, 64 at most.
fn session_ok(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `lines` appended to the day's file of `now`, while it has room (`cap`); how many were written. The files of
/// more than `KEEP_DAYS` days before are deleted.
fn append(dir: &Path, now: u64, lines: &[String], cap: u64) -> std::io::Result<usize> {
    use std::io::Write;
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dir)?;
    let oldest = format!(
        "{}.ndjson",
        day(now.saturating_sub(KEEP_DAYS as u64 * 86_400_000))
    );
    for f in std::fs::read_dir(dir)?.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ndjson") && name.len() == oldest.len() && name < oldest {
            let _ = std::fs::remove_file(f.path());
        }
    }
    let path = dir.join(format!("{}.ndjson", day(now)));
    let mut size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    let mut written = 0;
    for line in lines {
        let more = line.len() as u64 + 1;
        if size + more > cap {
            break;
        }
        file.write_all(line.as_bytes())?;
        file.write_all(b"\n")?;
        size += more;
        written += 1;
    }
    Ok(written)
}

async fn write(app: &App, lines: Vec<String>) -> usize {
    let dir = dir(app);
    tokio::task::spawn_blocking(move || append(&dir, now_ms(), &lines, DAY_CAP))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(0)
}

/// A page's batch: its session, its browser, its clock as it sent this (`sent`, ms), and its entries, each an
/// object with its own clock (`wall`, ms) among what it says.
#[derive(Deserialize)]
struct Batch {
    session: String,
    #[serde(default)]
    ua: String,
    #[serde(default)]
    sent: f64,
    #[serde(default)]
    entries: Vec<Value>,
}

/// `POST /api/client-log` (and `/api/device/client-log`): a page's entries written, each a line with its session,
/// its person, and `at`: when it happened by this server's clock (the page's clock set against this one's as the
/// batch arrived), so a session's lines from both sides sort into one order.
pub async fn post(State(app): State<Arc<App>>, body: Bytes) -> Response {
    if body.len() > BODY_CAP {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "A batch of the log is 256 kB at most.",
        )
            .into_response();
    }
    let Ok(batch) = serde_json::from_slice::<Batch>(&body) else {
        return (StatusCode::BAD_REQUEST, "Not a batch of the log.").into_response();
    };
    if !session_ok(&batch.session) {
        return (StatusCode::BAD_REQUEST, "Not a session's name.").into_response();
    }
    let now = now_ms();
    let person = crate::person::id();
    let line = |at: u64, mut fields: Map<String, Value>| {
        fields.insert("at".into(), json!(at));
        fields.insert("side".into(), json!("client"));
        fields.insert("session".into(), json!(batch.session));
        fields.insert("person".into(), json!(person));
        Value::Object(fields).to_string()
    };
    let mut lines = Vec::with_capacity(batch.entries.len() + 1);
    let ua: String = batch.ua.chars().take(300).collect();
    lines.push(line(
        now,
        Map::from_iter([
            ("kind".to_string(), json!("batch")),
            ("ua".to_string(), json!(ua)),
            ("entries".to_string(), json!(batch.entries.len())),
        ]),
    ));
    for entry in &batch.entries {
        let Value::Object(fields) = entry else {
            continue;
        };
        // How long before the batch was sent it happened, by the page's own clock; an hour at most.
        let before = fields
            .get("wall")
            .and_then(Value::as_f64)
            .map(|wall| batch.sent - wall)
            .filter(|d| (0.0..3_600_000.0).contains(d))
            .unwrap_or(0.0);
        lines.push(line(now.saturating_sub(before as u64), fields.clone()));
    }
    let asked = lines.len();
    let written = write(&app, lines).await;
    Json(json!({ "written": written, "dropped": asked - written })).into_response()
}

/// Around every route: a request that names its session (`HEADER`) is written as the server answered it: its
/// method, its path, the names of its query's parts (not their values), its status, how long it took, the job it
/// started (`jobId` in a small JSON answer) and, where it failed, what the answer said.
pub async fn layer(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let session = req
        .headers()
        .get(HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|s| session_ok(s))
        .map(str::to_string);
    let Some(session) = session else {
        return next.run(req).await;
    };
    let path = req.uri().path().to_string();
    // The log's own batches would only be noise.
    if path.ends_with("/client-log") {
        return next.run(req).await;
    }
    let method = req.method().to_string();
    let query: Vec<String> = req
        .uri()
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| p.split('=').next().unwrap_or("").to_string())
        .collect();
    let range = req.headers().contains_key(header::RANGE);
    let person = crate::person::id();
    let began = Instant::now();
    let at = now_ms();
    let resp = next.run(req).await;
    let status = resp.status();
    let mut line = json!({
        "at": at, "side": "server", "session": session, "person": person, "kind": "request",
        "method": method, "path": path, "status": status.as_u16(), "ms": began.elapsed().as_millis() as u64,
    });
    if !query.is_empty() {
        line["query"] = json!(query);
    }
    if range {
        line["range"] = json!(true);
    }
    // A small answer is read: a job's id from it, or what went wrong.
    let small = resp.body().size_hint().exact().is_some_and(|n| n <= READ);
    let kind = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let reads = small
        && (kind.starts_with("application/json")
            || (!status.is_success() && kind.starts_with("text/")));
    let resp = if reads {
        let (parts, body) = resp.into_parts();
        let bytes = axum::body::to_bytes(body, READ as usize)
            .await
            .unwrap_or_default();
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes)
            && let Some(job) = v.get("jobId").and_then(Value::as_str)
        {
            line["job"] = json!(job);
        }
        if status.is_client_error() || status.is_server_error() {
            let said: String = String::from_utf8_lossy(&bytes).chars().take(300).collect();
            line["error"] = json!(said);
        }
        Response::from_parts(parts, Body::from(bytes))
    } else {
        resp
    };
    write(&app, vec![line.to_string()]).await;
    resp
}

#[derive(Deserialize)]
pub struct Asked {
    session: Option<String>,
    /// One day's file (`yyyy-mm-dd`); every day kept where not given.
    day: Option<String>,
}

/// `GET /api/client-log`: for who administers this server. With `session`, that session's lines, both sides, in the
/// order they happened (NDJSON); without, the sessions there are, each with its lines' count, its first and last
/// time and its browser.
pub async fn get(State(app): State<Arc<App>>, Query(q): Query<Asked>, _: HeaderMap) -> Response {
    if !crate::person::administers(&app) {
        return (
            StatusCode::FORBIDDEN,
            "The diagnostic log is read by who administers this server.",
        )
            .into_response();
    }
    if q.session.as_deref().is_some_and(|s| !session_ok(s)) {
        return (StatusCode::BAD_REQUEST, "Not a session's name.").into_response();
    }
    let dir = dir(&app);
    let read = tokio::task::spawn_blocking(move || read(&dir, q.day.as_deref())).await;
    let lines = read.unwrap_or_default();
    match q.session {
        Some(session) => {
            let mut mine: Vec<(u64, String)> = lines
                .into_iter()
                .filter_map(|l| {
                    let v: Value = serde_json::from_str(&l).ok()?;
                    (v["session"] == json!(session)).then(|| (v["at"].as_u64().unwrap_or(0), l))
                })
                .collect();
            mine.sort_by_key(|(at, _)| *at);
            let mut out = String::new();
            for (_, l) in mine {
                out.push_str(&l);
                out.push('\n');
            }
            ([(header::CONTENT_TYPE, "application/x-ndjson")], out).into_response()
        }
        None => {
            let mut sessions: Vec<Value> = Vec::new();
            for l in lines {
                let Ok(v) = serde_json::from_str::<Value>(&l) else {
                    continue;
                };
                let at = v["at"].as_u64().unwrap_or(0);
                let found = sessions.iter_mut().find(|s| s["session"] == v["session"]);
                let s = match found {
                    Some(s) => s,
                    None => {
                        sessions.push(json!({ "session": v["session"], "person": v["person"], "lines": 0, "first": at, "last": at }));
                        sessions.last_mut().unwrap()
                    }
                };
                s["lines"] = json!(s["lines"].as_u64().unwrap_or(0) + 1);
                s["first"] = json!(s["first"].as_u64().unwrap_or(at).min(at));
                s["last"] = json!(s["last"].as_u64().unwrap_or(at).max(at));
                if let Some(ua) = v.get("ua") {
                    s["ua"] = ua.clone();
                }
            }
            Json(json!({ "sessions": sessions })).into_response()
        }
    }
}

/// Every line of the day's file, or of every file, the oldest first.
fn read(dir: &Path, day: Option<&str>) -> Vec<String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|f| f.path()).collect())
        .unwrap_or_default();
    files.retain(|p| {
        p.extension().is_some_and(|e| e == "ndjson")
            && day.is_none_or(|d| p.file_stem().is_some_and(|s| s == d))
    });
    files.sort();
    files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::get as route_get};
    use tower::ServiceExt;

    fn app(dir: &Path) -> Arc<App> {
        let mut config = crate::config::Config::default();
        config.server.state_dir = dir.to_path_buf();
        App::new(config).unwrap()
    }

    async fn text(r: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(r.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    #[test]
    fn a_day_s_file_takes_lines_while_it_has_room_and_old_files_go() {
        let tmp = tempfile::tempdir().unwrap();
        let now = 1_800_000_000_000u64;
        let old = tmp
            .path()
            .join(format!("{}.ndjson", day(now - 15 * 86_400_000)));
        let kept = tmp
            .path()
            .join(format!("{}.ndjson", day(now - 13 * 86_400_000)));
        std::fs::write(&old, "{}\n").unwrap();
        std::fs::write(&kept, "{}\n").unwrap();
        std::fs::write(tmp.path().join("notes.txt"), "kept").unwrap();
        let lines: Vec<String> = (0..5).map(|i| format!("{{\"n\":{i}}}")).collect();
        // Room for three lines of eight bytes and their line ends.
        assert_eq!(append(tmp.path(), now, &lines, 27).unwrap(), 3);
        assert_eq!(
            append(tmp.path(), now, &lines, 27).unwrap(),
            0,
            "the day is full"
        );
        let today = tmp.path().join(format!("{}.ndjson", day(now)));
        assert_eq!(
            std::fs::read_to_string(today).unwrap(),
            "{\"n\":0}\n{\"n\":1}\n{\"n\":2}\n"
        );
        assert!(!old.exists(), "a file of fifteen days ago is deleted");
        assert!(kept.exists() && tmp.path().join("notes.txt").exists());
        // The next day has its own file.
        assert_eq!(append(tmp.path(), now + 86_400_000, &lines, 27).unwrap(), 3);
    }

    #[tokio::test]
    async fn a_session_s_entries_and_its_requests_are_written_and_read_back_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = Router::new()
            .route(
                "/api/thing",
                route_get(|| async { Json(json!({ "jobId": "j1" })) }),
            )
            .route(
                "/api/broken",
                route_get(|| async { (StatusCode::UNPROCESSABLE_ENTITY, "A cut past its clip") }),
            )
            .route("/api/client-log", axum::routing::post(post).get(get))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let ask = |uri: &str, session: Option<&str>| {
            let mut r = Request::builder().uri(uri);
            if let Some(s) = session {
                r = r.header(HEADER, s);
            }
            routes.clone().oneshot(r.body(Body::empty()).unwrap())
        };
        // A request without the header leaves nothing.
        assert_eq!(
            ask("/api/thing?x=1", None).await.unwrap().status(),
            StatusCode::OK
        );
        assert!(!dir(&app).exists());
        let r = ask("/api/thing?secret=abc&t=2", Some("s-1")).await.unwrap();
        assert_eq!(
            text(r).await,
            "{\"jobId\":\"j1\"}",
            "the answer is passed on whole"
        );
        let r = ask("/api/broken", Some("s-1")).await.unwrap();
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text(r).await, "A cut past its clip");
        ask("/api/thing", Some("other")).await.unwrap();
        // The page's batch, sent now: one entry from two seconds ago, one from now.
        let sent = now_ms() as f64;
        let batch = json!({ "session": "s-1", "ua": "Probe/1", "sent": sent, "entries": [
            { "wall": sent - 2000.0, "t": 10.5, "kind": "touch", "what": "down button Play" },
            { "wall": sent, "t": 2010.5, "kind": "action", "what": "toggle" },
            "not an entry"
        ] });
        let r = post(State(app.clone()), Bytes::from(batch.to_string())).await;
        assert_eq!(text(r).await, "{\"dropped\":0,\"written\":3}");

        let r = ask("/api/client-log?session=s-1", None).await.unwrap();
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/x-ndjson");
        let lines: Vec<Value> = text(r)
            .await
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let what: Vec<String> = lines
            .iter()
            .map(|l| {
                format!(
                    "{} {}",
                    l["side"].as_str().unwrap(),
                    l["kind"].as_str().unwrap()
                )
            })
            .collect();
        // The touch of two seconds ago comes before the requests, though it was written after them.
        assert_eq!(
            what,
            [
                "client touch",
                "server request",
                "server request",
                "client batch",
                "client action"
            ]
        );
        assert!(
            lines
                .iter()
                .all(|l| l["session"] == "s-1" && l["person"] == crate::person::LOCAL)
        );
        let first = &lines[1];
        assert_eq!(
            (
                &first["method"],
                &first["path"],
                &first["status"],
                &first["job"]
            ),
            (
                &json!("GET"),
                &json!("/api/thing"),
                &json!(200),
                &json!("j1")
            )
        );
        assert_eq!(
            first["query"],
            json!(["secret", "t"]),
            "a query's names, not its values"
        );
        assert!(!first.to_string().contains("abc"));
        assert_eq!(
            (&lines[2]["status"], &lines[2]["error"]),
            (&json!(422), &json!("A cut past its clip"))
        );
        assert_eq!(lines[3]["ua"], "Probe/1");

        // The sessions there are.
        let all: Value =
            serde_json::from_str(&text(ask("/api/client-log", None).await.unwrap()).await).unwrap();
        let sessions = all["sessions"].as_array().unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(
            (
                &sessions[0]["session"],
                &sessions[0]["lines"],
                &sessions[0]["ua"]
            ),
            (&json!("s-1"), &json!(5), &json!("Probe/1"))
        );
        assert_eq!(
            text(
                ask("/api/client-log?session=s-1&day=1999-01-01", None)
                    .await
                    .unwrap()
            )
            .await,
            ""
        );
    }

    #[tokio::test]
    async fn a_batch_too_large_or_not_one_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let big =
            json!({ "session": "s", "entries": [{ "what": "x".repeat(BODY_CAP) }] }).to_string();
        let r = post(State(app.clone()), Bytes::from(big)).await;
        assert_eq!(r.status(), StatusCode::PAYLOAD_TOO_LARGE);
        let r = post(State(app.clone()), Bytes::from("nonsense")).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let named = json!({ "session": "../../etc", "entries": [] }).to_string();
        let r = post(State(app.clone()), Bytes::from(named)).await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        assert!(!dir(&app).exists(), "nothing was written");
    }
}
