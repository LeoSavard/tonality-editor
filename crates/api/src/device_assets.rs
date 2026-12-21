// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A device's photos in helper mode (module `devices`; docs/DEVICES.md, "Helper mode's routes"). The phone keeps its
//! photos; the server works on one only after the phone has shown it holds the file, by uploading it or by answering
//! a claim on a copy the server already has. Knowing a key is not enough: a key can turn up in a log or a link. Each
//! photo a device has proved is kept in its record ([`Held`]); every route here answers `404` for any other key.
//!
//! An upload is streamed into the cache, `<cache>/devices/<key>.<ext>`, while its SHA-1 is computed, and kept only if
//! that is its key. It is recorded apart from the browser's assets (kind [`UPLOADS`]): no folder, not in Recent, and
//! no sidecar, as no browser route finds it. It goes `[devices] keep_days` after its last use, when the device that
//! sent it forgets it, past the device's allowance, or with the device: [`sweep`].

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::devices::{self, Device, Held, now_secs};
use crate::{App, AssetRecord, store::random_hex, valid_key};

/// The state store's kind for uploads: where each one's file is, by its key.
pub(crate) const UPLOADS: &str = "device-uploads";
/// How long a claim's challenge waits for its answer.
const CHALLENGE_LIFE: Duration = Duration::from_secs(10 * 60);
/// A photo's last use is written at most this often.
const USE_RESOLUTION: u64 = 3600;
/// An upload's partial file left by a server stopped mid-way goes after this long.
const PART_LIFE: Duration = Duration::from_secs(24 * 3600);

/// The folder uploads wait in, in the worker's cache.
fn folder(app: &App) -> PathBuf {
    app.config.server.cache_dir.join("devices")
}

fn keep_secs(app: &App) -> u64 {
    app.config.devices.keep_days * 24 * 3600
}

fn expired(app: &App, h: &Held, now: u64) -> bool {
    h.used.saturating_add(keep_secs(app)) < now
}

/// A photo held, as the phone is answered: `{ key, uploaded, size, expiresIn }`, `expiresIn` in seconds.
fn answered(app: &App, h: &Held) -> serde_json::Value {
    json!({
        "key": h.key,
        "uploaded": h.uploaded,
        "size": h.size,
        "expiresIn": h.used.saturating_add(keep_secs(app)).saturating_sub(now_secs()),
    })
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (status, message.to_string()).into_response()
}

/// The server's copy of photo `key`: an upload's, or the browser's asset (a photo of one of its folders, or of
/// Immich), whoever opened it.
async fn copy_of(app: &App, key: &str) -> Option<AssetRecord> {
    if let Some(rec) = app.store.get::<AssetRecord>(UPLOADS, key).await
        && rec.path.is_file()
    {
        return Some(rec);
    }
    crate::asset_record(app, key).await
}

/// The server's copy of `key`, when `device` has proved it holds the photo and that proof hasn't expired: its use is
/// recorded. `None`, which every route answers as `404`, otherwise.
async fn proved(app: &App, device: &Device, key: &str) -> Option<AssetRecord> {
    if !valid_key(key) {
        return None;
    }
    let now = now_secs();
    let current: Device = app.store.get(devices::DEVICES, &device.id).await?;
    let held = current
        .held
        .iter()
        .find(|h| h.key == key && !expired(app, h, now))?;
    let rec = copy_of(app, key).await?;
    if now.saturating_sub(held.used) >= USE_RESOLUTION {
        devices::change(app, &current, |d| {
            if let Some(h) = d.held.iter_mut().find(|h| h.key == key) {
                h.used = now;
            }
        })
        .await;
    }
    Some(rec)
}

/// `key` added to the device's photos, or its use renewed; an upload is kept as one even when claimed again. The
/// device's uploads then kept within `[devices] device_limit`, the oldest going first. The photo as held.
async fn hold(app: &App, device: &Device, key: &str, upload: Option<u64>) -> Option<Held> {
    let limit = app.config.devices.device_limit << 20;
    let now = now_secs();
    let d = devices::change(app, device, |d| {
        let held = match d.held.iter_mut().find(|h| h.key == key) {
            Some(h) => h,
            None => {
                d.held.push(Held {
                    key: key.to_string(),
                    uploaded: false,
                    size: 0,
                    used: now,
                });
                d.held.last_mut().expect("just pushed")
            }
        };
        held.used = now;
        if let Some(size) = upload {
            held.uploaded = true;
            held.size = size;
        }
        loop {
            let total: u64 = d.held.iter().filter(|h| h.uploaded).map(|h| h.size).sum();
            if total <= limit {
                break;
            }
            let Some(oldest) = d
                .held
                .iter()
                .enumerate()
                .filter(|(_, h)| h.uploaded && h.key != key)
                .min_by_key(|(_, h)| h.used)
                .map(|(i, _)| i)
            else {
                break;
            };
            let gone = d.held.remove(oldest);
            tracing::info!(
                "devices: {}'s uploads past its allowance; {} goes",
                d.id,
                gone.key
            );
        }
    })
    .await?;
    d.held.into_iter().find(|h| h.key == key)
}

/// What no device holds any more goes: each device's photos past `keep_days` since their last use, then the uploads
/// no device holds (and their records), and partial files a stopped server left. Hourly, and after each upload and
/// each device removed.
pub(crate) async fn sweep(app: &App) {
    let _filing = app.devices.uploads.lock().await;
    let now = now_secs();
    let mut wanted = HashSet::new();
    for d in devices::all(app) {
        if d.held.iter().any(|h| expired(app, h, now)) {
            devices::change(app, &d, |d| d.held.retain(|h| !expired(app, h, now))).await;
        }
        wanted.extend(
            d.held
                .iter()
                .filter(|h| h.uploaded && !expired(app, h, now))
                .map(|h| h.key.clone()),
        );
    }
    let mut removed = 0;
    if let Ok(entries) = std::fs::read_dir(folder(app)) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let key = name.split('.').next().unwrap_or_default();
            let goes = if name.ends_with(".part") {
                entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > PART_LIFE)
            } else {
                !wanted.contains(key)
            };
            if goes && std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(app.store.dir.join(UPLOADS)) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(key) = name.strip_suffix(".json")
                && !wanted.contains(key)
            {
                app.store.delete(UPLOADS, key).await;
            }
        }
    }
    if removed > 0 {
        tracing::info!("devices: {removed} uploads no device holds any more removed");
    }
}

/// `POST /api/device/assets/{key}/claim` — "I have this photo": a challenge to answer from the file, `{ nonce,
/// expiresIn, proved }` (`proved`: this device holds the photo already, and needn't answer), or `404` when the server
/// has no copy of it (then upload it).
pub async fn claim(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
) -> Response {
    if !valid_key(&key) || copy_of(&app, &key).await.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let nonce = random_hex(32);
    {
        let mut claims = app.devices.claims.lock().unwrap();
        claims.retain(|_, (_, made)| made.elapsed() < CHALLENGE_LIFE);
        claims.insert(
            format!("{}:{key}", device.id),
            (nonce.clone(), std::time::Instant::now()),
        );
    }
    let proved = proved(&app, &device, &key).await.is_some();
    Json(json!({
        "nonce": nonce,
        "expiresIn": CHALLENGE_LIFE.as_secs(),
        "proved": proved,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct Answer {
    /// The challenge's nonce, as the claim gave it.
    nonce: String,
    /// SHA-256 over the nonce's 64 hexadecimal characters (as UTF-8), then the file's bytes: lowercase hex.
    answer: String,
}

/// SHA-256 of `nonce`'s text, then the file at `path`, in hex.
fn answer_for(nonce: &str, path: &std::path::Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut hash = Sha256::new();
    hash.update(nonce.as_bytes());
    let mut file = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

/// `POST /api/device/assets/{key}/claim/answer { nonce, answer }` — the claim's challenge answered: SHA-256(nonce ‖
/// file). Computed again over the server's copy: a match adds the photo to the device's, answered `{ key, uploaded,
/// size, expiresIn }`; a wrong answer is `403` and proves nothing. Either way the challenge is spent; one that is not
/// open (never made, spent, older than ten minutes, or another's) is `409`.
pub async fn answer(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
    Json(body): Json<Answer>,
) -> Response {
    if !valid_key(&key) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let open = app
        .devices
        .claims
        .lock()
        .unwrap()
        .remove(&format!("{}:{key}", device.id))
        .filter(|(nonce, made)| *nonce == body.nonce && made.elapsed() < CHALLENGE_LIFE);
    let Some((nonce, _)) = open else {
        return refuse(
            StatusCode::CONFLICT,
            "No challenge for this photo is waiting for that answer. Claim it again.",
        );
    };
    let Some(rec) = copy_of(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = rec.path.clone();
    let ours = match tokio::task::spawn_blocking(move || answer_for(&nonce, &path)).await {
        Ok(Ok(h)) => h,
        Ok(Err(e)) => {
            return crate::internal(anyhow::anyhow!("reading {}: {e}", rec.path.display()));
        }
        Err(e) => return crate::internal(e.into()),
    };
    if !ours.eq_ignore_ascii_case(body.answer.trim()) {
        tracing::info!("devices: {} answered a claim on {key} wrongly", device.id);
        return refuse(
            StatusCode::FORBIDDEN,
            "That answer doesn't match this server's copy of the photo.",
        );
    }
    match hold(&app, &device, &key, None).await {
        Some(h) => Json(answered(&app, &h)).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub struct UploadQuery {
    /// The original's file name (`IMG_0001.DNG`): its extension says how it is read.
    name: String,
}

/// `PUT /api/device/assets/{key}?name=<file name>` — the original uploaded, the request's body the whole file. Streamed
/// into the cache while its SHA-1 is computed; kept only if that is `key` (`422` otherwise, and nothing stays). `201`
/// with `{ key, uploaded, size, expiresIn }`. Refused before it is read: a file the editor can't open (`415`), one
/// larger than `[devices] upload_limit` (`413`, also when it turns out larger as it arrives).
pub async fn upload(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if !valid_key(&key) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let key = key.to_ascii_lowercase();
    let name = q.name.trim();
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let Some(ext) = ext.filter(|_| {
        !name.contains(['/', '\\'])
            && tonality_raw::formats::is_editable(std::path::Path::new(name))
    }) else {
        return refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, &crate::cant_open(name));
    };
    let limit = app.config.devices.upload_limit << 20;
    let too_large = || {
        refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!(
                "The photo is larger than this server takes from a device ({} MB).",
                app.config.devices.upload_limit
            ),
        )
    };
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > limit) {
        return too_large();
    }
    let dir = folder(&app);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return crate::internal(anyhow::anyhow!("making {}: {e}", dir.display()));
    }
    let part = dir.join(format!("{key}.{}.part", random_hex(8)));
    let mut file = match tokio::fs::File::create(&part).await {
        Ok(f) => f,
        Err(e) => return crate::internal(anyhow::anyhow!("making {}: {e}", part.display())),
    };
    let discard = |why: Response| {
        let part = part.clone();
        async move {
            let _ = tokio::fs::remove_file(&part).await;
            why
        }
    };
    let mut sha1 = <sha1::Sha1 as sha1::Digest>::new();
    let mut size = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            return discard(refuse(
                StatusCode::BAD_REQUEST,
                "The upload was cut short; send it again.",
            ))
            .await;
        };
        size += bytes.len() as u64;
        if size > limit {
            drop(file);
            return discard(too_large()).await;
        }
        sha1::Digest::update(&mut sha1, &bytes);
        if let Err(e) = file.write_all(&bytes).await {
            tracing::warn!("devices: writing {}: {e}", part.display());
            drop(file);
            return discard(refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                "The server's cache could not take the photo.",
            ))
            .await;
        }
    }
    if let Err(e) = file.flush().await {
        drop(file);
        return discard(crate::internal(anyhow::anyhow!(
            "writing {}: {e}",
            part.display()
        )))
        .await;
    }
    drop(file);
    if hex::encode(sha1::Digest::finalize(sha1)) != key {
        tracing::info!("devices: {}'s upload isn't {key}; not kept", device.id);
        return discard(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The file's SHA-1 isn't the key it was sent under: nothing was kept.",
        ))
        .await;
    }
    let held = {
        let _filing = app.devices.uploads.lock().await;
        // Another device's upload of the same file is this one: it stays, under its own name.
        let kept = match app.store.get::<AssetRecord>(UPLOADS, &key).await {
            Some(rec) if rec.path.is_file() => {
                let _ = tokio::fs::remove_file(&part).await;
                Ok(())
            }
            _ => {
                let dest = dir.join(format!("{key}.{ext}"));
                let rec = AssetRecord {
                    path: dest.clone(),
                    file_name: name.to_string(),
                };
                match tokio::fs::rename(&part, &dest).await {
                    Ok(()) => app.store.put(UPLOADS, &key, &rec).await,
                    Err(e) => Err(e.into()),
                }
            }
        };
        if let Err(e) = kept {
            return discard(crate::internal(e)).await;
        }
        hold(&app, &device, &key, Some(size)).await
    };
    sweep(&app).await;
    tracing::info!("devices: {} uploaded {key} ({} MB)", device.id, size >> 20);
    match held {
        Some(h) => (StatusCode::CREATED, Json(answered(&app, &h))).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `DELETE /api/device/assets/{key}` — the photo forgotten by the device now, without waiting for it to expire: its
/// upload goes unless another device holds it too. `204`.
pub async fn forget(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
) -> Response {
    if proved(&app, &device, &key).await.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    devices::change(&app, &device, |d| d.held.retain(|h| h.key != key)).await;
    sweep(&app).await;
    StatusCode::NO_CONTENT.into_response()
}

#[cfg(feature = "masks")]
#[derive(Deserialize)]
pub struct MasksQuery {
    #[serde(default)]
    refine: u8,
}

/// `GET /api/device/assets/{key}/masks[?refine=1]` — the photo's model masks, as `/api/assets/{key}/masks` gives them
/// (module `masks`): `{ available, names, faces, airlight, madeBy, refined, refinable }`, made on first use.
#[cfg(feature = "masks")]
pub async fn masks(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
    Query(q): Query<MasksQuery>,
) -> Response {
    let Some(rec) = proved(&app, &device, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    crate::masks::list_for(&app, &key, &rec, q.refine == 1).await
}

/// `GET /api/device/assets/{key}/masks/{name}` — one mask, a greyscale PNG in the proxy's frame (the whole upright
/// picture, before any crop), at its model's own size.
#[cfg(feature = "masks")]
pub async fn mask(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path((key, name)): Path<(String, String)>,
) -> Response {
    let Some(rec) = proved(&app, &device, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    crate::masks::one_for(&app, &key, &rec, &name).await
}

/// `POST /api/device/assets/{key}/masks/refine` — "Refine edges" (the add-on `matte-vitmatte`), the mask set as it
/// then is.
#[cfg(feature = "masks")]
pub async fn refine(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(key): Path<String>,
) -> Response {
    let Some(rec) = proved(&app, &device, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = app.ingest(&rec.path).await;
    crate::masks::refine_for(&app, &key).await
}

#[cfg(all(test, feature = "masks"))]
mod tests {
    use super::*;
    use crate::devices::tests::{code, json, paired, request};
    use axum::{Router, extract::Request, routing::get};
    use sha2::{Digest, Sha256};
    use tower::ServiceExt;

    /// The mask set the stand-in worker answers: the server's example of it (`contract/server/device-masks.json`,
    /// written by the worker's test from its own types).
    const MASKS: &str = include_str!("../../../contract/server/device-masks.json");

    /// A worker that knows any file by its SHA-1 and answers every photo's masks with [`MASKS`].
    async fn worker() -> String {
        #[derive(Deserialize)]
        struct Ingest {
            path: PathBuf,
        }
        let r = Router::new()
            .route(
                "/v1/ingest",
                axum::routing::post(|Json(b): Json<Ingest>| async move {
                    Json(json!({ "assetKey": tonality_xmp::sha1_file(&b.path).unwrap() }))
                }),
            )
            .route(
                "/v1/assets/{key}/masks",
                get(|| async { ([(header::CONTENT_TYPE, "application/json")], MASKS) }),
            )
            .route(
                "/v1/assets/{key}/masks/refine",
                axum::routing::post(|| async {
                    ([(header::CONTENT_TYPE, "application/json")], MASKS)
                }),
            )
            .route(
                "/v1/assets/{key}/masks/{name}",
                get(|| async { ([(header::CONTENT_TYPE, "image/png")], &b"\x89PNG"[..]) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, r).await });
        url
    }

    async fn app(dir: &std::path::Path, limits: Option<(u64, u64)>) -> Arc<App> {
        let mut config = crate::config::Config::default();
        config.server.state_dir = dir.join("state");
        config.server.cache_dir = dir.join("cache");
        config.server.worker_url = worker().await;
        if let Some((upload, device)) = limits {
            config.devices.upload_limit = upload;
            config.devices.device_limit = device;
        }
        App::new(config).unwrap()
    }

    /// Pairing, removing, and helper mode's photos, behind the layer, as `router` mounts them.
    fn routes(app: &Arc<App>) -> Router {
        use axum::routing::{delete, post, put};
        Router::new()
            .route("/api/devices/pairings", post(devices::make_pairing))
            .route("/api/devices/{id}", delete(devices::revoke))
            .route(devices::PAIR, post(devices::pair))
            .route("/api/device/capabilities", get(devices::capabilities))
            .route("/api/device/assets/{key}", put(upload).delete(forget))
            .route("/api/device/assets/{key}/claim", post(claim))
            .route("/api/device/assets/{key}/claim/answer", post(answer))
            .route("/api/device/assets/{key}/masks", get(masks))
            .route("/api/device/assets/{key}/masks/refine", post(refine))
            .route("/api/device/assets/{key}/masks/{name}", get(mask))
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                devices::layer,
            ))
            .with_state(app.clone())
    }

    /// A paired device's token and id.
    async fn device(routes: &Router) -> (String, String) {
        let code = code(routes).await;
        let v = json(paired(routes, &code).await).await;
        (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        )
    }

    async fn send(routes: &Router, r: Request) -> Response {
        routes.clone().oneshot(r).await.unwrap()
    }

    fn put_file(key: &str, name: &str, token: &str, bytes: &[u8]) -> Request {
        Request::builder()
            .method("PUT")
            .uri(format!("/api/device/assets/{key}?name={name}"))
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", "203.0.113.7")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_LENGTH, bytes.len().to_string())
            .body(Body::from(bytes.to_vec()))
            .unwrap()
    }

    fn sha1_hex(bytes: &[u8]) -> String {
        hex::encode(<sha1::Sha1 as sha1::Digest>::digest(bytes))
    }

    /// Each route about a photo, as the device asks them: every one is `404` for a key it hasn't proved.
    fn asks(key: &str) -> Vec<(&'static str, String)> {
        vec![
            ("GET", format!("/api/device/assets/{key}/masks")),
            ("GET", format!("/api/device/assets/{key}/masks/sky")),
            ("POST", format!("/api/device/assets/{key}/masks/refine")),
            ("DELETE", format!("/api/device/assets/{key}")),
        ]
    }

    async fn statuses(routes: &Router, key: &str, token: &str) -> Vec<StatusCode> {
        let mut out = Vec::new();
        for (method, uri) in asks(key) {
            out.push(
                send(routes, request(method, &uri, Some(token), None))
                    .await
                    .status(),
            );
        }
        out
    }

    /// The challenge to a claim, answered from `bytes` with `nonce`.
    fn answer_with(nonce: &str, bytes: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(nonce.as_bytes());
        h.update(bytes);
        hex::encode(h.finalize())
    }

    /// The phone checks for the routes in its capabilities.
    #[tokio::test]
    async fn the_capabilities_name_the_masks_for_a_device_s_photos() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path(), None).await;
        let routes = routes(&app);
        let (token, _) = device(&routes).await;
        let caps = json(
            send(
                &routes,
                request("GET", "/api/device/capabilities", Some(&token), None),
            )
            .await,
        )
        .await;
        assert_eq!(caps["masks"], json!({ "assets": true }));
    }

    /// A photo the server already has is claimed without an upload: a wrong answer proves nothing and spends the
    /// challenge, the right one opens the photo's masks to that device alone, until it forgets it.
    #[tokio::test]
    async fn a_photo_the_server_has_is_claimed_by_answering_its_challenge() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path(), None).await;
        let routes = routes(&app);
        let (token, _) = device(&routes).await;
        let (other, _) = device(&routes).await;
        let bytes = b"a library photo's bytes".repeat(1000);
        let photo = tmp.path().join("IMG_0001.CR2");
        std::fs::write(&photo, &bytes).unwrap();
        let key = sha1_hex(&bytes);
        let absent = "f".repeat(40);
        let claim_of = |k: &str, t: &str| {
            request(
                "POST",
                &format!("/api/device/assets/{k}/claim"),
                Some(t),
                None,
            )
        };
        // Not a photo the server has: nothing to claim.
        assert_eq!(
            send(&routes, claim_of(&absent, &token)).await.status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            send(&routes, claim_of(&key, &token)).await.status(),
            StatusCode::NOT_FOUND
        );
        app.store
            .put(
                "assets",
                &key,
                &AssetRecord {
                    path: photo.clone(),
                    file_name: "IMG_0001.CR2".into(),
                },
            )
            .await
            .unwrap();
        // Known to the server, but not proved: every route is 404, as for a key that doesn't exist.
        assert!(
            statuses(&routes, &key, &token)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );

        let answer_req = |nonce: &str, answer: &str, t: &str| {
            request(
                "POST",
                &format!("/api/device/assets/{key}/claim/answer"),
                Some(t),
                Some(json!({ "nonce": nonce, "answer": answer })),
            )
        };
        let c = json(send(&routes, claim_of(&key, &token)).await).await;
        assert_eq!(c["proved"], false);
        assert_eq!(c["expiresIn"], 600);
        let nonce = c["nonce"].as_str().unwrap().to_string();
        assert_eq!(nonce.len(), 64);
        // A wrong answer: another file's.
        let wrong = answer_with(&nonce, b"another file");
        assert_eq!(
            send(&routes, answer_req(&nonce, &wrong, &token))
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        assert!(
            statuses(&routes, &key, &token)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );
        // The challenge is spent: the right answer now is too late.
        let right = answer_with(&nonce, &bytes);
        assert_eq!(
            send(&routes, answer_req(&nonce, &right, &token))
                .await
                .status(),
            StatusCode::CONFLICT
        );
        // Another device can't answer this one's challenge.
        let c = json(send(&routes, claim_of(&key, &token)).await).await;
        let nonce = c["nonce"].as_str().unwrap().to_string();
        let right = answer_with(&nonce, &bytes);
        assert_eq!(
            send(&routes, answer_req(&nonce, &right, &other))
                .await
                .status(),
            StatusCode::CONFLICT
        );
        // Nor a nonce of its own making.
        let made_up = "0".repeat(64);
        assert_eq!(
            send(
                &routes,
                answer_req(&made_up, &answer_with(&made_up, &bytes), &token)
            )
            .await
            .status(),
            StatusCode::CONFLICT
        );
        let c = json(send(&routes, claim_of(&key, &token)).await).await;
        let nonce = c["nonce"].as_str().unwrap().to_string();
        let resp = send(
            &routes,
            answer_req(&nonce, &answer_with(&nonce, &bytes).to_uppercase(), &token),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let held = json(resp).await;
        assert_eq!(held["key"], key);
        assert_eq!(held["uploaded"], false);
        assert_eq!(held["expiresIn"], 7 * 24 * 3600);

        // Proved: the masks, as the worker gives them, and one of them.
        let resp = send(
            &routes,
            request(
                "GET",
                &format!("/api/device/assets/{key}/masks"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let set = json(resp).await;
        assert_eq!(
            set,
            serde_json::from_str::<serde_json::Value>(MASKS).unwrap()
        );
        let resp = send(
            &routes,
            request(
                "GET",
                &format!("/api/device/assets/{key}/masks/sky"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/png");
        // A person's own mask (the add-on `segment-sam21`), its name with a digit, relayed as any other.
        let person = set["names"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n.as_str())
            .find(|n| n.starts_with("person-"))
            .expect("the example has people")
            .to_string();
        let resp = send(
            &routes,
            request(
                "GET",
                &format!("/api/device/assets/{key}/masks/{person}"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/png");
        let resp = send(
            &routes,
            request(
                "POST",
                &format!("/api/device/assets/{key}/masks/refine"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        // A mask's name is the worker's spelling, nothing else.
        let resp = send(
            &routes,
            request(
                "GET",
                &format!("/api/device/assets/{key}/masks/Sky.png"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        // Claimed again: proved already.
        assert_eq!(
            json(send(&routes, claim_of(&key, &token)).await).await["proved"],
            true
        );
        // The other device still hasn't.
        assert!(
            statuses(&routes, &key, &other)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );
        // Forgotten: the device must prove it again, and the library's photo stays.
        let resp = send(
            &routes,
            request(
                "DELETE",
                &format!("/api/device/assets/{key}"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        assert!(
            statuses(&routes, &key, &token)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );
        assert!(photo.is_file());
    }

    /// An upload is kept only under its own SHA-1, and only a file the editor opens; one refused leaves nothing.
    #[tokio::test]
    async fn an_upload_whose_sha1_differs_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path(), None).await;
        let routes = routes(&app);
        let (token, _) = device(&routes).await;
        let bytes = b"a raw file".repeat(5000);
        let wrong = sha1_hex(b"something else");
        let resp = send(&routes, put_file(&wrong, "IMG_0002.CR2", &token, &bytes)).await;
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let resp = send(
            &routes,
            put_file(&sha1_hex(&bytes), "notes.txt", &token, &bytes),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let resp = send(
            &routes,
            put_file(&sha1_hex(&bytes), "..%2Fx.CR2", &token, &bytes),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let left: Vec<_> = std::fs::read_dir(tmp.path().join("cache/devices"))
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        assert!(left.is_empty(), "nothing kept: {left:?}");
        assert!(
            app.store
                .get::<AssetRecord>(UPLOADS, &wrong)
                .await
                .is_none()
        );
        for key in [wrong, sha1_hex(&bytes)] {
            assert!(
                statuses(&routes, &key, &token)
                    .await
                    .iter()
                    .all(|s| *s == StatusCode::NOT_FOUND)
            );
        }
    }

    /// An upload proves its key and is the server's copy from then on (another device claims it); it goes when it
    /// expires, and with the device that sent it.
    #[tokio::test]
    async fn an_upload_is_kept_until_it_expires_or_its_device_goes() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path(), None).await;
        let routes = routes(&app);
        let (token, id) = device(&routes).await;
        let (other, _) = device(&routes).await;
        let bytes = b"an uploaded raw".repeat(3000);
        let key = sha1_hex(&bytes);
        let resp = send(
            &routes,
            put_file(&key.to_uppercase(), "IMG_0003.CR2", &token, &bytes),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::CREATED);
        let held = json(resp).await;
        assert_eq!(held["uploaded"], true);
        assert_eq!(held["size"], bytes.len());
        let file = tmp.path().join(format!("cache/devices/{key}.cr2"));
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        // Not the browser's: no route outside the device's finds it.
        assert!(crate::asset_record(&app, &key).await.is_none());
        let resp = send(
            &routes,
            request(
                "GET",
                &format!("/api/device/assets/{key}/masks"),
                Some(&token),
                None,
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        // The server has it now: another device claims it.
        let c = json(
            send(
                &routes,
                request(
                    "POST",
                    &format!("/api/device/assets/{key}/claim"),
                    Some(&other),
                    None,
                ),
            )
            .await,
        )
        .await;
        let nonce = c["nonce"].as_str().unwrap();
        let resp = send(
            &routes,
            request(
                "POST",
                &format!("/api/device/assets/{key}/claim/answer"),
                Some(&other),
                Some(json!({ "nonce": nonce, "answer": answer_with(nonce, &bytes) })),
            ),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);

        // Last used eight days ago, by the first device: its upload goes in the sweep, though claimed by the other,
        // which is then refused too (its proof stood on that copy).
        let mut first: Device = app.store.get(devices::DEVICES, &id).await.unwrap();
        first.held[0].used -= 8 * 24 * 3600;
        app.store.put(devices::DEVICES, &id, &first).await.unwrap();
        sweep(&app).await;
        assert!(!file.exists());
        assert!(app.store.get::<AssetRecord>(UPLOADS, &key).await.is_none());
        let after: Device = app.store.get(devices::DEVICES, &id).await.unwrap();
        assert!(after.held.is_empty());
        assert!(
            statuses(&routes, &key, &token)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );
        assert!(
            statuses(&routes, &key, &other)
                .await
                .iter()
                .all(|s| *s == StatusCode::NOT_FOUND)
        );

        // Sent again, then its device removed: the upload goes with it.
        let resp = send(&routes, put_file(&key, "IMG_0003.CR2", &token, &bytes)).await;
        assert_eq!(resp.status(), StatusCode::CREATED);
        assert!(file.is_file());
        let resp = send(
            &routes,
            request("DELETE", &format!("/api/devices/{id}"), None, None),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::NO_CONTENT);
        assert!(!file.exists());
    }

    /// An upload larger than `upload_limit` is refused and leaves nothing; past `device_limit`, the device's oldest
    /// upload goes.
    #[tokio::test]
    async fn uploads_stay_within_the_limits() {
        let tmp = tempfile::tempdir().unwrap();
        // 1 MB an upload, 2 MB a device.
        let app = app(tmp.path(), Some((1, 2))).await;
        let routes = routes(&app);
        let (token, _) = device(&routes).await;
        let big = vec![7u8; (1 << 20) + 1];
        let resp = send(&routes, put_file(&sha1_hex(&big), "big.CR2", &token, &big)).await;
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
        // Larger than it said.
        let mut r = put_file(&sha1_hex(&big), "big.CR2", &token, &big);
        r.headers_mut().remove(header::CONTENT_LENGTH);
        assert_eq!(
            send(&routes, r).await.status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let dir = tmp.path().join("cache/devices");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

        let files: Vec<Vec<u8>> = (0..3u8).map(|i| vec![i; 800 << 10]).collect();
        for (i, f) in files.iter().enumerate() {
            let resp = send(
                &routes,
                put_file(&sha1_hex(f), &format!("IMG_{i}.CR2"), &token, f),
            )
            .await;
            assert_eq!(resp.status(), StatusCode::CREATED);
        }
        let ok = |f: &Vec<u8>| {
            let (routes, token, key) = (routes.clone(), token.clone(), sha1_hex(f));
            async move {
                send(
                    &routes,
                    request(
                        "GET",
                        &format!("/api/device/assets/{key}/masks"),
                        Some(&token),
                        None,
                    ),
                )
                .await
                .status()
                    == StatusCode::OK
            }
        };
        assert!(!ok(&files[0]).await, "the oldest went");
        assert!(ok(&files[1]).await && ok(&files[2]).await);
        assert!(!dir.join(format!("{}.cr2", sha1_hex(&files[0]))).exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }
}
