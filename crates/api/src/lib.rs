// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The HTTP surface the editor talks to: folders, photos, edits, exports. One person, no sign-in — bind it to
//! loopback, or put it behind something that authenticates (docs/INSTALL.md). The worker does the decoding
//! and rendering and is reached over HTTP on the same host.

pub mod client_log;
pub mod config;
// The contract with the phone (docs/PEER.md): its examples read, this server's written (contract/).
#[cfg(all(
    test,
    feature = "devices",
    feature = "video-editor",
    feature = "intake",
    feature = "masks"
))]
mod contract;
#[cfg(feature = "copies")]
mod copies;
pub mod credits;
#[cfg(feature = "devices")]
pub(crate) mod device_assets;
#[cfg(feature = "devices")]
pub mod devices;
#[cfg(feature = "devices")]
pub mod edit_info;
pub mod events;
pub mod export;
mod folders;
#[cfg(feature = "devices")]
pub mod footage;
pub(crate) mod hooks;
#[cfg(feature = "immich")]
pub mod immich;
#[cfg(feature = "immich")]
pub(crate) mod immich_copies;
#[cfg(all(feature = "devices", feature = "immich", feature = "video"))]
pub mod immich_footage;
#[cfg(feature = "immich")]
pub(crate) mod immich_source;
#[cfg(feature = "intake")]
pub(crate) mod intake;
mod lensfun;
#[cfg(feature = "luts")]
pub mod luts;
#[cfg(feature = "masks")]
mod masks;
#[cfg(feature = "devices")]
pub mod originals;
#[cfg(all(feature = "devices", feature = "video"))]
pub mod panoramas;
pub mod person;
#[cfg(feature = "immich")]
mod picks;
pub mod presets;
#[cfg(feature = "proof")]
pub mod proof;
#[cfg(all(feature = "devices", feature = "video"))]
pub mod push;
// The Send footage command-line tool, handed out by this server (docs/SEND.md).
#[cfg(all(feature = "devices", feature = "video"))]
pub mod send_tool;
#[cfg(feature = "immich")]
pub mod signin;
#[cfg(feature = "film")]
pub mod stocks;
// Where what is sent here is filed, set in Settings → Storage (modules `intake` and `devices`).
#[cfg(any(feature = "intake", feature = "devices"))]
pub mod storage;
pub mod store;
#[cfg(feature = "video")]
pub mod video;

use anyhow::Result;
use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use config::Config;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use store::Store;
use tonality_color::EditParams;
use tonality_xmp::{Commit, SidecarDoc};
use tower_http::compression::Predicate;
use tower_http::{
    compression::CompressionLayer,
    services::{ServeDir, ServeFile},
};

pub struct App {
    pub config: Config,
    pub http: reqwest::Client,
    pub store: Store,
    pub jobs: export::Jobs,
    /// Sign-in with Immich (module `immich`), where `[immich] url` is set.
    #[cfg(feature = "immich")]
    pub signin: Option<signin::SignIn>,
    /// Paired phones (module `devices`): failed attempts and last uses, in memory.
    #[cfg(feature = "devices")]
    pub devices: devices::Devices,
    /// The footage this server reads (module `video`).
    #[cfg(feature = "video")]
    pub video: tonality_video::library::Library,
    /// Where each kind of what is sent here is filed, as Settings → Storage saved it (`storage`).
    #[cfg(any(feature = "intake", feature = "devices"))]
    pub storage: storage::Storage,
    /// What changed of each person's things (photo edits; timelines with module `video-editor`), held for the event
    /// stream.
    pub events: events::Events,
}

impl App {
    /// Whether the server has a photo folder of the person's: one of footage alone has none (the stills a clip's
    /// grade is made on are a root of the server's own, not one).
    pub fn has_photo_folders(&self) -> bool {
        #[cfg(feature = "video")]
        let stills = Some(video::stills_root(&self.config).mount);
        #[cfg(not(feature = "video"))]
        let stills: Option<std::path::PathBuf> = None;
        self.config
            .roots
            .iter()
            .any(|r| Some(&r.mount) != stills.as_ref())
    }

    pub fn new(#[allow(unused_mut)] mut config: Config) -> Result<Arc<Self>> {
        // The stills a clip's grade is made on (module `video`): a root of the server's own.
        #[cfg(feature = "video")]
        {
            let root = video::stills_root(&config);
            std::fs::create_dir_all(&root.mount)?;
            config.roots.push(root);
        }
        let store = Store::new(config.server.state_dir.clone())?;
        #[cfg(feature = "immich")]
        let signin = signin::SignIn::new(&config.immich, &config.server.state_dir)?;
        #[cfg(feature = "devices")]
        let devices = devices::Devices::new(&config.server.state_dir)?;
        #[cfg(feature = "video")]
        let video = video::library(&config)?;
        #[cfg(any(feature = "intake", feature = "devices"))]
        let storage = storage::Storage::load(&config.server.state_dir);
        Ok(Arc::new(Self {
            config,
            http: reqwest::Client::new(),
            store,
            jobs: export::Jobs::default(),
            #[cfg(feature = "immich")]
            signin,
            #[cfg(feature = "devices")]
            devices,
            #[cfg(feature = "video")]
            video,
            #[cfg(any(feature = "intake", feature = "devices"))]
            storage,
            events: events::Events::default(),
        }))
    }

    pub(crate) fn worker(&self, path: &str) -> String {
        format!(
            "{}{}",
            self.config.server.worker_url.trim_end_matches('/'),
            path
        )
    }

    /// Hand the worker a photo's path; it answers with the photo's metadata. It forgets paths when it
    /// restarts, so anything that asks it about a photo may need to do this again first. Cheap after the
    /// first time: the worker only hashes a file it hasn't seen.
    pub(crate) async fn ingest(
        &self,
        path: &std::path::Path,
    ) -> reqwest::Result<reqwest::Response> {
        self.ingest_for(path, true).await
    }

    /// `ingest`; `warm` false for a photo only shown as a tile, whose editor's proxy isn't built ahead.
    pub(crate) async fn ingest_for(
        &self,
        path: &std::path::Path,
        warm: bool,
    ) -> reqwest::Result<reqwest::Response> {
        self.http
            .post(self.worker("/v1/ingest"))
            .json(&serde_json::json!({ "path": path, "warm": warm }))
            .send()
            .await
    }

    /// Hourly: drop finished export jobs. Nothing else ever removed one.
    fn start_housekeeping(self: &Arc<Self>) {
        let app = self.clone();
        tokio::spawn(async move {
            loop {
                let jobs = app.jobs.sweep();
                if jobs > 0 {
                    tracing::info!("housekeeping: dropped {jobs} finished jobs");
                }
                // A device's uploads past `[devices] keep_days` since their last use (docs/DEVICES.md, "Uploads").
                #[cfg(feature = "devices")]
                device_assets::sweep(&app).await;
                // The mosaics made for the phone, past `[devices] keep_days` since they were last read.
                #[cfg(feature = "devices")]
                originals::sweep(&app).await;
                tokio::time::sleep(Duration::from_secs(3600)).await;
            }
        });
    }
}

/// Where the photo behind an asset key is. Written when the photo is opened; the key is its SHA-1.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRecord {
    pub path: std::path::PathBuf,
    pub file_name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Desk {
    recent: Vec<RecentItem>,
    #[serde(default)]
    settings: Settings,
}

/// What the viewport renders in, so that what you judge on screen is what the file will hold. The export
/// sheet starts from the same choice and can still be overridden for one export.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub output_space: tonality_color::DisplaySpace,
    pub clip_highlights: bool,
    pub clip_shadows: bool,
    /// The hand that holds the phone: its tool sheet keeps a strip on that side where a touch always scrolls.
    pub handedness: Handedness,
}

/// Which side of a phone's controls the scroll strip is on: the thumb's.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Handedness {
    #[default]
    Right,
    Left,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            output_space: tonality_color::DisplaySpace::Srgb,
            clip_highlights: false,
            clip_shadows: false,
            handedness: Handedness::Right,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecentItem {
    asset_key: String,
    file_name: String,
    opened_at: String,
}

/// A Recent entry as answered: the photo as kept, and the last edit its sidecar holds (`last_edit`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecentEntry {
    #[serde(flatten)]
    item: RecentItem,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_edit: Option<LastEdit>,
}

/// The version a photo (or virtual copy) is at: when it was saved, and from where (docs/DEVICES.md, "Recent").
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct LastEdit {
    at: String,
    /// Unknown for a version saved before saves recorded it.
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<EditedBy>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct EditedBy {
    /// `device` or `web`.
    kind: &'static str,
    /// The device's name as it is now; left out for the web, and for a device since removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The device asking is the one that saved it. Only ever `true`; left out otherwise.
    #[serde(rename = "self", skip_serializing_if = "std::ops::Not::not")]
    is_self: bool,
}

/// Who is asking, as far as an edit's history cares: a paired device (put on the request by `devices::layer`, its
/// id here) or the browser (`None`).
pub(crate) struct Asker(Option<String>);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for Asker {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _: &S,
    ) -> Result<Self, Self::Rejection> {
        #[cfg(feature = "devices")]
        if let Some(d) = parts.extensions.get::<devices::Device>() {
            return Ok(Asker(Some(d.id.clone())));
        }
        let _ = parts;
        Ok(Asker(None))
    }
}

impl Asker {
    /// What a save it makes records as its history nodes' `by`.
    fn by(&self) -> String {
        match &self.0 {
            Some(id) => format!("device:{id}"),
            None => "web".into(),
        }
    }
}

pub(crate) fn cant_open(file_name: &str) -> String {
    format!("Tonalité can't open {file_name} — it edits RAW files, JPEG, HEIC, PNG and TIFF.")
}

pub(crate) fn internal(e: anyhow::Error) -> Response {
    tracing::error!("{e:#}");
    if disk_full(&e) {
        return (StatusCode::INSUFFICIENT_STORAGE, DISK_FULL).into_response();
    }
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response()
}

/// What a request that could not be kept because the server's disk is full is answered, with `507`.
pub(crate) const DISK_FULL: &str =
    "The server's disk is full, so this could not be kept: free some space on it, then try again.";

/// Whether `e` came of a full disk (or a quota reached): a save, a timeline or a pairing code on a full disk was
/// answered 500 with "No space left on device (os error 28)" (the stress test's disk that fills), where the person can
/// do something about it.
pub(crate) fn disk_full(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<std::io::Error>().is_some_and(|io| {
            io.kind() == std::io::ErrorKind::StorageFull
                || matches!(io.raw_os_error(), Some(28 | 122))
        })
    })
}

/// Ingest an original found by browsing, remember where its key points, add it to Recent.
pub(crate) async fn admit(
    app: &Arc<App>,
    path: std::path::PathBuf,
    file_name: String,
) -> Result<String> {
    let key = admit_for(app, path, file_name.clone(), true).await?;
    let item = RecentItem {
        asset_key: key.clone(),
        file_name,
        opened_at: tonality_xmp::utc_now(),
    };
    app.store
        .update("desk", &crate::person::id(), |found: Option<Desk>| {
            let mut d = found.unwrap_or_default();
            d.recent.retain(|r| r.asset_key != key);
            d.recent.insert(0, item);
            d.recent.truncate(RECENT_KEPT);
            d
        })
        .await?;
    Ok(key)
}

/// A photo known by its key, for the person asking, without being opened: not in Recent. `warm`: its editor's
/// proxy built ahead, as a photo opened wants.
pub(crate) async fn admit_for(
    app: &Arc<App>,
    path: std::path::PathBuf,
    file_name: String,
    warm: bool,
) -> Result<String> {
    let resp = app.ingest_for(&path, warm).await?;
    if !resp.status().is_success() {
        anyhow::bail!("{}", resp.text().await.unwrap_or_default());
    }
    let meta: serde_json::Value = resp.json().await?;
    let key = meta["assetKey"].as_str().unwrap_or_default().to_string();
    anyhow::ensure!(!key.is_empty(), "the worker gave no key");
    let rec = AssetRecord { path, file_name };
    app.store.put("assets", &key, &rec).await?;
    crate::person::admitted(app, &key).await;
    Ok(key)
}

/// How many photographs stay in Recent. It is a way back to what you were working on, not a library view:
/// past this the list is scrolling rather than remembering, and every row costs a thumbnail to render.
pub(crate) const RECENT_KEPT: usize = 40;

async fn get_settings(State(app): State<Arc<App>>) -> Response {
    let d: Desk = app
        .store
        .get("desk", &crate::person::id())
        .await
        .unwrap_or_default();
    Json(d.settings).into_response()
}

async fn put_settings(State(app): State<Arc<App>>, Json(settings): Json<Settings>) -> Response {
    let saved = app
        .store
        .update("desk", &crate::person::id(), |found: Option<Desk>| Desk {
            settings: settings.clone(),
            ..found.unwrap_or_default()
        })
        .await;
    match saved {
        Ok(_) => Json(settings).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct Forget {
    keys: Vec<String>,
}

/// `POST /api/recent/remove` `{ keys }`: those photos taken off the person's Recent (the owner, 2026-12-19). The
/// files, their edits and their sidecars stay; a photo opened again comes back. Answers Recent as it then is.
async fn recent_remove(
    State(app): State<Arc<App>>,
    asker: Asker,
    Json(f): Json<Forget>,
) -> Response {
    let saved = app
        .store
        .update("desk", &crate::person::id(), |found: Option<Desk>| {
            let mut d = found.unwrap_or_default();
            d.recent.retain(|r| !f.keys.contains(&r.asset_key));
            d
        })
        .await;
    match saved {
        Ok(_) => recent(State(app), asker).await,
        Err(e) => internal(e),
    }
}

/// `GET /api/recent` (and a device's `GET /api/device/library/recent`): the photos the person opened last, the
/// latest first, each with its last edit when it has one (`lastEdit`, docs/DEVICES.md, "Recent").
async fn recent(State(app): State<Arc<App>>, asker: Asker) -> Response {
    let d: Desk = app
        .store
        .get("desk", &crate::person::id())
        .await
        .unwrap_or_default();
    // A virtual copy's entry, from a build with the `copies` module, is kept but not offered by one without it.
    let openable: Vec<_> = d
        .recent
        .into_iter()
        .filter(|r| split_key(&r.asset_key).is_some())
        .collect();
    let mut wanted = Vec::with_capacity(openable.len());
    for r in &openable {
        let (key, copy) = split_key(&r.asset_key).expect("filtered");
        // Where it was when opened; one moved since is found again when it is opened, not here.
        let path = app
            .store
            .get::<AssetRecord>("assets", key)
            .await
            .map(|a| a.path);
        wanted.push((path, copy.map(String::from)));
    }
    // Every sidecar read in one go off the runtime; one unreadable or missing just has no last edit.
    let heads = tokio::task::spawn_blocking(move || {
        wanted
            .into_iter()
            .map(|(path, copy)| {
                let path = path.filter(|p| p.is_file())?;
                if !tonality_xmp::sidecar_path_for(&path).is_file() {
                    return None;
                }
                SidecarDoc::load(&path).ok()?.last_edit(copy.as_deref())
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let mut names = std::collections::HashMap::new();
    let mut entries = Vec::with_capacity(openable.len());
    for (item, head) in openable
        .into_iter()
        .zip(heads.into_iter().chain(std::iter::repeat(None)))
    {
        let last_edit = match head {
            Some(n) => Some(LastEdit {
                at: n.created,
                by: match n.by {
                    Some(by) => edited_by(&app, &asker, &by, &mut names).await,
                    None => None,
                },
            }),
            None => None,
        };
        entries.push(RecentEntry { item, last_edit });
    }
    Json(entries).into_response()
}

/// A history node's `by` as Recent says it: the device's current name, looked up once per answer (`names`), and
/// whether it is the one asking. `None` for a value this build doesn't know.
async fn edited_by(
    app: &App,
    asker: &Asker,
    by: &str,
    names: &mut std::collections::HashMap<String, Option<String>>,
) -> Option<EditedBy> {
    if by == "web" {
        return Some(EditedBy {
            kind: "web",
            name: None,
            is_self: false,
        });
    }
    let id = by.strip_prefix("device:")?;
    if !names.contains_key(id) {
        #[cfg(feature = "devices")]
        let name = app
            .store
            .get::<devices::Device>(devices::DEVICES, id)
            .await
            .map(|d| d.name);
        #[cfg(not(feature = "devices"))]
        let name = {
            let _ = app;
            None
        };
        names.insert(id.to_string(), name);
    }
    Some(EditedBy {
        kind: "device",
        name: names[id].clone(),
        is_self: asker.0.as_deref() == Some(id),
    })
}

pub(crate) fn valid_key(key: &str) -> bool {
    key.len() == 40 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A key as the editor holds it: the photo's own, or — with the `copies` module — a virtual copy's,
/// `<key>~<copy id>` (DESIGN.md §15, "Virtual copies"). The photo's part is what everything about the file is
/// keyed on; the copy only says which edit. `None` for anything else, which every route answers as not found.
pub(crate) fn split_key(key: &str) -> Option<(&str, Option<&str>)> {
    match key.split_once('~') {
        None => Some((key, None)),
        #[cfg(feature = "copies")]
        Some((k, c))
            if c.len() == 7
                && c.starts_with('c')
                && c[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Some((k, Some(c)))
        }
        _ => None,
    }
}

/// The key a client's route names for the photo's own edit or its virtual copy's: `split_key` the other way.
pub(crate) fn full_key(key: &str, copy: Option<&str>) -> String {
    match copy {
        Some(c) => format!("{key}~{c}"),
        None => key.to_string(),
    }
}

/// The asset record, if the photo has been opened and is still where it was. A photo that moved is opened
/// again from its folder: its key is its content, so its sidecar and cached proxies are found again.
pub(crate) async fn asset_for(app: &App, key: &str) -> Option<AssetRecord> {
    if !crate::person::may_open(app, key).await {
        return None;
    }
    asset_record(app, key).await
}

/// The asset record, whoever is asking: `asset_for` without asking whether they may open it. For a device that has
/// proved it holds the file (`device_assets`), which is its own warrant.
pub(crate) async fn asset_record(app: &App, key: &str) -> Option<AssetRecord> {
    if !valid_key(key) {
        return None;
    }
    let rec: AssetRecord = app.store.get("assets", key).await?;
    if rec.path.is_file() {
        return Some(rec);
    }
    // Moved: a module may know where (Immich's storage template moves originals).
    let found = crate::hooks::relocate(app, key, &rec).await?;
    let _ = app.store.put("assets", key, &found).await;
    Some(found)
}

pub(crate) async fn relay(resp: reqwest::Result<reqwest::Response>) -> Response {
    let resp = match resp {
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
        "etag",
        "x-width",
        "x-height",
        "x-process-version",
        "x-histogram",
    ] {
        if let Some(v) = resp.headers().get(name) {
            out = out.header(name, v.as_bytes());
        }
    }
    out.body(Body::from_stream(resp.bytes_stream())).unwrap()
}

async fn meta(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = app.ingest(&rec.path).await;
    relay(
        app.http
            .get(app.worker(&format!("/v1/assets/{key}/meta")))
            .send()
            .await,
    )
    .await
}

#[derive(Deserialize)]
struct ProxyQuery {
    long_edge: Option<u32>,
    /// `false`: without the tone map the photo's file carries (`EditParams::camera_tone_map`).
    camera_tone_map: Option<bool>,
}

/// The query a proxy or focus mask without the file's tone map adds, passed on to the worker.
fn tone_map_query(camera_tone_map: Option<bool>) -> &'static str {
    if camera_tone_map == Some(false) {
        "&camera_tone_map=false"
    } else {
        ""
    }
}

/// A proxy or focus mask from the worker, for a photo this user has opened.
///
/// The worker forgets which path an asset key came from when it restarts, and answers "unknown asset; ingest
/// it first" until something re-ingests it — which an open editor would see as a broken photo. So a failure
/// is retried once after re-ingesting. `meta` re-ingests up front instead; both are cheap once the worker has
/// hashed the file, and cost one hash after a restart.
///
/// Both are keyed by content hash. What the worker gives a validator for (a proxy, a focus mask, a camera's JPEG: an
/// `ETag` naming the generation of the code that made it) is kept by the client and asked again each time
/// (`no-cache`): the worker answers 304 at once while it is the same, so a generation moved shows at the next look.
/// Anything else is cached for a day. A failure is not cached: the browser would go on showing a broken photo long
/// after the worker recovered.
#[cfg(feature = "masks")]
pub(crate) async fn pixels(app: &Arc<App>, key: &str, worker_path: String) -> Response {
    pixels_asked(app, key, worker_path, &HeaderMap::new()).await
}

/// `pixels` with the client's request headers: its `If-None-Match` goes to the worker.
pub(crate) async fn pixels_asked(
    app: &Arc<App>,
    key: &str,
    worker_path: String,
    asked: &HeaderMap,
) -> Response {
    let Some(rec) = asset_for(app, key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    pixels_for_asked(app, &rec, worker_path, asked).await
}

/// `pixels` for a photo already found: its record says where the worker can read it again.
#[cfg(feature = "masks")]
pub(crate) async fn pixels_for(app: &App, rec: &AssetRecord, worker_path: String) -> Response {
    pixels_for_asked(app, rec, worker_path, &HeaderMap::new()).await
}

async fn pixels_for_asked(
    app: &App,
    rec: &AssetRecord,
    worker_path: String,
    asked: &HeaderMap,
) -> Response {
    let fetch = || async {
        let mut req = app.http.get(app.worker(&worker_path));
        if let Some(v) = asked.get(header::IF_NONE_MATCH) {
            req = req.header(header::IF_NONE_MATCH, v.as_bytes());
        }
        relay(req.send().await).await
    };
    let mut resp = fetch().await;
    // The client's copy is still the picture: nothing to send, nothing to re-ingest.
    if resp.status() == StatusCode::NOT_MODIFIED {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-cache"),
        );
        return resp;
    }
    if !resp.status().is_success() {
        let ingested = app.ingest(&rec.path).await;
        if ingested.is_ok_and(|r| r.status().is_success()) {
            tracing::info!(
                "re-ingested {} after the worker forgot it",
                rec.path.display()
            );
            resp = fetch().await;
        }
    }
    if resp.status().is_success() {
        let kept = if resp.headers().contains_key(header::ETAG) {
            "private, no-cache"
        } else {
            "private, max-age=86400"
        };
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static(kept),
        );
    }
    resp
}

async fn proxy(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<ProxyQuery>,
    asked: HeaderMap,
) -> Response {
    let edge = q.long_edge.unwrap_or(2560);
    let plain = tone_map_query(q.camera_tone_map);
    pixels_asked(
        &app,
        &key,
        format!("/v1/assets/{key}/proxy?long_edge={edge}{plain}"),
        &asked,
    )
    .await
}

/// How wide a thumbnail is rendered. Twice the grid's cell, so it still looks right on a dense screen.
const THUMB_EDGE: u32 = 480;

/// `GET /api/assets/{key}/thumb` — the photo as the edit currently renders it, small, as JPEG.
///
/// It costs a develop pass over the cached proxy at this size, not a decode, so the
/// expensive part (reading the RAW) is paid once by whatever opened the photo first. Cached for an hour by
/// the browser, keyed on the edit's etag so a re-edit shows through.
async fn thumb(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = rec.path.clone();
    let for_copy = copy.is_some();
    let Ok(edit) = tokio::task::spawn_blocking(move || {
        SidecarDoc::load(&path)
            .and_then(|d| d.edit_for(copy.as_deref()))
            .unwrap_or_default()
    })
    .await
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let unedited =
        !for_copy && tonality_xmp::etag_of(&edit) == tonality_xmp::etag_of(&EditParams::default());
    // A photo not edited is shown by Immich's own thumbnail where Immich has one (`immich_copies`), but for a
    // file that asks for a crop to start with: Immich would show all of it (`unedited_tile`).
    #[cfg(feature = "immich")]
    if unedited
        && !asks_for_a_crop(&rec.path).await
        && let Some(a) = crate::immich_copies::asset_of(&app, &rec.path, None).await
        && let Some(r) = crate::immich_copies::thumbnail(&app, &rec.path, &a, THUMB_EDGE).await
    {
        return r;
    }
    let mut out = render_thumb(&app, &key, &rec.path, &edit, unedited, THUMB_EDGE).await;
    if out.status().is_success() {
        out.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, max-age=3600"),
        );
    }
    out
}

/// A photo the worker knows rendered through `edit` at `edge`, as JPEG; the grey tile for an edit this install
/// can't render completely.
/// Whether the file at `path` asks an editor to start cropped (a merged panorama's DNG, saying where its picture
/// is whole): its tile is then this server's own, cropped so, and not another program's thumbnail of all of it.
/// The start of the file is read, off the routes' threads.
#[cfg(feature = "immich")]
pub(crate) async fn asks_for_a_crop(path: &std::path::Path) -> bool {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || tonality_raw::linear_dng::asks_for_a_crop(&path))
        .await
        .unwrap_or(false)
}

/// A photo's tile, `edit` developed by the worker. `unedited`: the photo was never edited (`edit` is the default
/// one, not a virtual copy's), and the worker draws it as the editor opens it where its file asks for a crop
/// (the owner, 2026-12-23: a merged panorama's tile without its black rim).
pub(crate) async fn render_thumb(
    app: &App,
    key: &str,
    path: &std::path::Path,
    edit: &EditParams,
    unedited: bool,
    edge: u32,
) -> Response {
    let req = serde_json::json!({
        "key": key,
        "path": path,
        "edit": edit,
        "longEdge": edge,
        "unedited": unedited,
    });
    let out = relay(
        app.http
            .post(app.worker("/v1/preview"))
            .json(&req)
            .send()
            .await,
    )
    .await;
    if out.status() == StatusCode::CONFLICT {
        // The edit needs what this install lacks, so it isn't rendered: a grey tile says so instead of the photo
        // shown as something it isn't (DESIGN.md §4, "What an edit needs").
        return (
            [
                (header::CONTENT_TYPE, "image/svg+xml"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            INCOMPLETE_THUMB,
        )
            .into_response();
    }
    out
}

/// The thumbnail of an edit this install can't render completely.
const INCOMPLETE_THUMB: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 200"><rect width="300" height="200" fill="#3a3a3a"/><text x="150" y="96" fill="#d0d0d0" font-family="sans-serif" font-size="15" text-anchor="middle">Incomplete edit</text><text x="150" y="118" fill="#a0a0a0" font-family="sans-serif" font-size="11" text-anchor="middle">Open it to see what is missing</text></svg>"##;

#[derive(Deserialize)]
struct FocusQuery {
    edge: Option<u32>,
    camera_tone_map: Option<bool>,
}

/// Focus-peaking mask: PNG bytes at the same edge as a proxy, so the client can pair them up.
async fn focus(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Query(q): Query<FocusQuery>,
    asked: HeaderMap,
) -> Response {
    let edge = q.edge.unwrap_or(2560);
    let plain = tone_map_query(q.camera_tone_map);
    pixels_asked(
        &app,
        &key,
        format!("/v1/assets/{key}/focus?edge={edge}{plain}"),
        &asked,
    )
    .await
}

/// The modules compiled into this build, by cargo feature name (docs/MODULES.md). A module adds its name here
/// behind its feature — `#[cfg(feature = "luts")] "luts",` — and the editor shows its controls only when the
/// name is present. The core build has none.
pub const MODULES: &[&str] = &[
    #[cfg(feature = "luts")]
    "luts",
    #[cfg(feature = "proof")]
    "proof",
    #[cfg(feature = "copies")]
    "copies",
    #[cfg(feature = "film")]
    "film",
    #[cfg(feature = "intake")]
    "intake",
    #[cfg(feature = "immich")]
    "immich",
    #[cfg(feature = "masks")]
    "masks",
    #[cfg(feature = "depth")]
    "depth",
    #[cfg(feature = "devices")]
    "devices",
    #[cfg(feature = "video")]
    "video",
    #[cfg(feature = "video-editor")]
    "video-editor",
    #[cfg(feature = "video-steady")]
    "video-steady",
    #[cfg(feature = "video-formats")]
    "video-formats",
];

/// `GET /api/capabilities` — what the worker can do (`gpu`), relayed, so the editor hides what won't work, with
/// the build's `modules` added.
/// Which build this is: its version (the image's, else the crate's) and the commit it was built from (`unknown` where
/// it wasn't built by `./install`), for Settings to show (the owner, 2026-12-19); and the edit format it writes
/// (`processVersion`, `tonality_color::params::PROCESS_VERSION`), so a device knows which develop to match.
pub(crate) fn build() -> serde_json::Value {
    let given = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty() && v != "dev" && v != "unknown")
    };
    serde_json::json!({
        "version": given("TONALITY_VERSION").unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string()),
        "revision": given("TONALITY_REVISION").unwrap_or_else(|| "unknown".into()),
        "processVersion": tonality_color::params::PROCESS_VERSION,
    })
}

async fn capabilities(State(app): State<Arc<App>>) -> Response {
    let resp = match app.http.get(app.worker("/v1/capabilities")).send().await {
        Ok(r) if r.status().is_success() => r,
        other => return relay(other).await,
    };
    match resp.json::<serde_json::Value>().await {
        Ok(worker) => {
            let mut out = with_modules(worker, MODULES);
            out["photos"] = serde_json::json!(app.has_photo_folders());
            out["build"] = build();
            // The event stream (`/api/events`) and the kinds it sends, so the editor listens where there is one.
            out["events"] = events::capabilities(events::WEB_PATH);
            // Whether a browser may import films and pictures here (`/api/video/imports`): a videos folder to file
            // them in.
            #[cfg(all(feature = "devices", feature = "video-editor"))]
            {
                out["videoImports"] = serde_json::json!(app.config.devices.videos.is_some());
            }
            // Whether a folder can be sent here from a computer (`/api/push`, the Send footage page).
            #[cfg(all(feature = "devices", feature = "video"))]
            {
                out["push"] = serde_json::json!(push::offered(&app));
            }
            Json(out).into_response()
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            format!("The worker's capabilities didn't parse: {e}"),
        )
            .into_response(),
    }
}

/// The worker's capabilities with `modules` set to this build's.
fn with_modules(mut worker: serde_json::Value, modules: &[&str]) -> serde_json::Value {
    if let Some(o) = worker.as_object_mut() {
        o.insert("modules".into(), serde_json::json!(modules));
    }
    worker
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityUpload {
    adapter: String,
    user_agent: String,
    /// Each case's render, RGBA16F as the page reads it back, base64.
    images: std::collections::BTreeMap<String, String>,
}

/// `POST /api/debug/parity` — a browser's parity renders (`/debug/parity?post`), kept as a run under
/// `<state>/parity/` for `tonality-dev parity compare <fixtures> <native> <run>`: how a phone's WebGPU checks against
/// the server's when no automation can drive its browser. Only where `parity_uploads` is on.
async fn parity_upload(State(app): State<Arc<App>>, Json(up): Json<ParityUpload>) -> Response {
    use base64::Engine;
    if !app.config.server.parity_uploads {
        return StatusCode::NOT_FOUND.into_response();
    }
    let run = format!(
        "{}-{}",
        tonality_xmp::utc_now().replace([':', '.'], "-"),
        up.user_agent
            .split_whitespace()
            .find(|w| w.contains("iPhone")
                || w.contains("iPad")
                || w.contains("Mac")
                || w.contains("Android"))
            .unwrap_or("browser")
            .replace(|c: char| !c.is_ascii_alphanumeric(), "")
    );
    let dir = app.config.server.state_dir.join("parity").join(&run);
    let saved = (|| -> Result<usize> {
        std::fs::create_dir_all(&dir)?;
        for (name, b64) in &up.images {
            anyhow::ensure!(
                !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
                "not a case name: {name}"
            );
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64)?;
            std::fs::write(dir.join(format!("{name}.browser.f16")), bytes)?;
        }
        std::fs::write(
            dir.join("run.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({ "adapter": up.adapter, "userAgent": up.user_agent, "cases": up.images.len() }),
            )?,
        )?;
        Ok(up.images.len())
    })();
    match saved {
        Ok(n) => Json(serde_json::json!({ "run": run, "dir": dir, "cases": n })).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
    }
}

/// `GET /api/assets/{key}/camera` — the JPEG the camera embedded in the RAW, upright: its own rendering.
async fn camera(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    asked: HeaderMap,
) -> Response {
    pixels_asked(&app, &key, format!("/v1/assets/{key}/camera"), &asked).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EditState {
    edit: EditParams,
    etag: String,
    /// The history node `edit` is: what the next save names as its base.
    head: String,
    read_only: bool,
    /// False when the photo's folder can't take a sidecar, so the editor can say so before the edit is made
    /// rather than at the first save. Advisory — see `tonality_xmp::writable_beside`. Kept for clients that
    /// predate `write`.
    writable: bool,
    /// Why a sidecar can't be written, when it can't: `read-only` (the file system is mounted read-only, which
    /// no permission change helps) or `denied`; `ok` otherwise.
    write: tonality_xmp::WriteAccess,
    exports: Vec<serde_json::Value>,
    /// This save branched: another device had saved since the version it was made from. Both are kept.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    forked: bool,
    /// This save was made from an older version and put together with what was saved since: `edit` is the two
    /// together, and is what the editor should now show.
    #[serde(skip_serializing_if = "Option::is_none")]
    merged: Option<tonality_xmp::Merged>,
    /// This save was made from an older version and changed a setting the newer one changed too: it is kept
    /// as its own branch (`forked`), and these are the settings to choose between.
    #[serde(skip_serializing_if = "Option::is_none")]
    conflict: Option<tonality_xmp::Conflict>,
    /// The SHA-1 this sidecar was saved for, when it isn't this photo's: the file beside it was renamed into
    /// place or rewritten since (DESIGN.md §4, `sc:SourceSHA1`). The edit is still shown — a DNG rewritten by
    /// another program is the same picture — and the next save ties the sidecar to this file.
    #[serde(skip_serializing_if = "Option::is_none")]
    saved_for: Option<String>,
    /// The virtual copy this is, when it is one (module `copies`).
    #[serde(skip_serializing_if = "Option::is_none")]
    copy: Option<tonality_xmp::VirtualCopy>,
    /// The fields of the edit sent that were outside the range their control offers, by their paths in the edit
    /// (`saturation`, `geometry.rotate`, `masks[1].exposure`), kept to it before it was saved (`tonality_color::ranges`;
    /// DESIGN.md §4, "Values kept to their range"): `edit` holds what was kept. Left out when none was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    clamped: Vec<String>,
    /// The photo's virtual copies, so the editor can list them and move between them. A build without the
    /// module still reads them from the sidecar, and keeps them there.
    copies: Vec<tonality_xmp::VirtualCopy>,
}

impl EditState {
    /// The edit state of the photo, or of its virtual copy `copy`. `key` is the photo's own.
    fn of(
        doc: &SidecarDoc,
        key: &str,
        copy: Option<&str>,
        write: tonality_xmp::WriteAccess,
        forked: bool,
    ) -> anyhow::Result<Self> {
        let saved_for = doc
            .source_sha1()
            .filter(|s| !s.eq_ignore_ascii_case(key))
            .map(String::from);
        let history = doc.history();
        let this = copy
            .map(|id| {
                history
                    .copy(id)
                    .cloned()
                    .ok_or_else(|| tonality_xmp::SidecarError::UnknownCopy { id: id.into() })
            })
            .transpose()?;
        let edit = doc.edit_for(copy)?;
        Ok(Self {
            etag: tonality_xmp::etag_of(&edit),
            edit,
            head: this
                .as_ref()
                .map_or(history.head.clone(), |c| c.head.clone()),
            read_only: doc.is_read_only(),
            writable: write == tonality_xmp::WriteAccess::Ok,
            write,
            exports: doc.exports(),
            forked,
            merged: None,
            conflict: None,
            saved_for,
            copy: this,
            copies: history.copies,
            clamped: Vec::new(),
        })
    }

    fn into_response(self) -> Response {
        ([(header::ETAG, format!("\"{}\"", self.etag))], Json(self)).into_response()
    }
}

async fn get_edit(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let loaded = tokio::task::spawn_blocking(move || {
        let write = tonality_xmp::write_access_beside(&rec.path);
        SidecarDoc::load(&rec.path)
            .and_then(|d| EditState::of(&d, &key, copy.as_deref(), write, false))
    })
    .await;
    match loaded {
        Ok(Ok(state)) => state.into_response(),
        Ok(Err(e))
            if matches!(
                e.downcast_ref(),
                Some(tonality_xmp::SidecarError::UnknownCopy { .. })
            ) =>
        {
            (StatusCode::NOT_FOUND, format!("{e}")).into_response()
        }
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

/// A client that predates history sent an edit whose `If-Match` is no longer current.
#[derive(Debug, thiserror::Error)]
#[error("the edit changed since it was loaded")]
struct Stale;

/// What a change to a sidecar did to its history, beyond the edit it leaves: a save forked, merged, or clashed, and
/// the fields of the edit sent that were kept to their range before it was saved.
#[derive(Default)]
struct Outcome {
    forked: bool,
    merged: Option<tonality_xmp::Merged>,
    conflict: Option<tonality_xmp::Conflict>,
    clamped: Vec<String>,
}

impl From<bool> for Outcome {
    fn from(forked: bool) -> Self {
        Outcome {
            forked,
            ..Outcome::default()
        }
    }
}

impl From<tonality_xmp::Committed> for Outcome {
    fn from(c: tonality_xmp::Committed) -> Self {
        Outcome {
            forked: c.forked,
            merged: c.merged,
            conflict: c.conflict,
            clamped: Vec::new(),
        }
    }
}

/// Change a photo's sidecar through the guarded writer, off the async runtime, and answer with the edit state
/// it leaves, told on the event stream too (`events::edit`). `change` says what it did to the history (`Outcome`;
/// a bare `bool` is whether it forked). The failures a person can act on carry their own message and status;
/// anything else is a bug here and goes to the log as one.
async fn write_sidecar<O: Into<Outcome>>(
    app: &Arc<App>,
    key: &str,
    copy: Option<String>,
    rec: &AssetRecord,
    mut change: impl FnMut(&mut SidecarDoc) -> anyhow::Result<O> + Send + 'static,
) -> Response {
    let roots = app.config.canonical_mounts();
    let path = rec.path.clone();
    // What the stream names: the entry written, as the client's route has it.
    let heard_as = full_key(key, copy.as_deref());
    let key = key.to_string();
    let existed = tonality_xmp::sidecar_path_for(&path).exists();
    let result = tokio::task::spawn_blocking(move || {
        let write = tonality_xmp::write_access_beside(&path);
        let mut state = None;
        let saved = tonality_xmp::update(&path, &roots, |doc| {
            let done: Outcome = change(doc)?.into();
            let mut s = EditState::of(doc, &key, copy.as_deref(), write, done.forked)?;
            (s.merged, s.conflict, s.clamped) = (done.merged, done.conflict, done.clamped);
            state = Some(s);
            Ok(())
        });
        let stale = || {
            SidecarDoc::load(&path)
                .and_then(|d| EditState::of(&d, &key, copy.as_deref(), write, false))
        };
        match saved {
            Ok(_) => Ok(state.expect("set by a successful change")),
            Err(e) if e.is::<Stale>() => Err(Box::new(stale().map_or_else(internal, |s| {
                (
                    StatusCode::PRECONDITION_FAILED,
                    [(header::ETAG, format!("\"{}\"", s.etag))],
                    Json(s),
                )
                    .into_response()
            }))),
            Err(e) => Err(Box::new(
                match e.downcast_ref::<tonality_xmp::SidecarError>() {
                    Some(tonality_xmp::SidecarError::NewerProcessVersion { .. }) => {
                        (StatusCode::CONFLICT, format!("{e}")).into_response()
                    }
                    Some(
                        tonality_xmp::SidecarError::UnknownVersion { .. }
                        | tonality_xmp::SidecarError::UnknownCopy { .. },
                    ) => (StatusCode::NOT_FOUND, format!("{e}")).into_response(),
                    Some(tonality_xmp::SidecarError::NotWritable { .. }) => {
                        tracing::error!("{e:#}");
                        (StatusCode::FORBIDDEN, format!("{e}")).into_response()
                    }
                    _ => internal(e),
                },
            )),
        }
    })
    .await;
    match result {
        Ok(Ok(state)) => {
            if !existed {
                crate::hooks::sidecar_created(app, &rec.path);
            }
            // Every write to the history is heard on the event stream, so another device showing this photo can
            // read the edit again.
            events::edit(app, &heard_as, &state.head, &state.etag);
            state.into_response()
        }
        Ok(Err(resp)) => *resp,
        Err(e) => internal(e.into()),
    }
}

/// `PUT /api/assets/{key}/edit`. The editor sends the history node it edited from as `base`: a save from a
/// node that is no longer the head is merged with what was saved since (`merged`), or, when both changed a
/// setting differently, kept as a branch with the clashes listed (`conflict`) — never refused. A `checkpoint`
/// (sent after a pause) folds into the checkpoint before it. A bare edit, from a client that predates history, still needs `If-Match`.
#[derive(Deserialize)]
#[serde(untagged)]
enum SaveBody {
    Versioned(Save),
    Bare(EditParams),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Save {
    edit: EditParams,
    base: String,
    #[serde(default)]
    checkpoint: bool,
    #[serde(default)]
    session: Option<String>,
    /// The conflicting save this one settles (a conflict's `yours`), sent with `base` set to its `theirs`.
    #[serde(default)]
    resolves: Option<String>,
}

async fn put_edit(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    asker: Asker,
    headers: HeaderMap,
    Json(body): Json<SaveBody>,
) -> Response {
    // Recorded on every node the save makes, so Recent can say where the photo was last edited.
    let by = asker.by();
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let if_match = headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim_matches('"').to_string());
    let save = match body {
        SaveBody::Versioned(save) => save,
        // Virtual copies came long after history: their editor always sends a base.
        SaveBody::Bare(_) if copy.is_some() => {
            return (
                StatusCode::BAD_REQUEST,
                "Save a virtual copy with the version it was edited from.",
            )
                .into_response();
        }
        SaveBody::Bare(mut edit) => {
            let clamped = tonality_color::ranges::clamp(&mut edit);
            let Some(if_match) = if_match else {
                return (
                    StatusCode::PRECONDITION_REQUIRED,
                    "Send If-Match with the ETag you edited from.",
                )
                    .into_response();
            };
            // Without a base the save can only go on top of the head, and only if the client saw the head.
            return write_sidecar(&app, &key.clone(), None, &rec, move |doc| {
                if doc.etag() != if_match {
                    anyhow::bail!(Stale);
                }
                let base = doc.history().head;
                doc.commit(
                    &Commit {
                        edit: &edit,
                        base: &base,
                        checkpoint: false,
                        session: None,
                        user: None,
                        by: Some(&by),
                        resolves: None,
                    },
                    &key,
                )
                .map(|c| Outcome {
                    clamped: clamped.clone(),
                    ..Outcome::from(c)
                })
            })
            .await;
        }
    };
    let mut save = save;
    // Each value kept to the range its control offers (DESIGN.md §4, "Values kept to their range"), and named.
    let clamped = tonality_color::ranges::clamp(&mut save.edit);
    let into = copy.clone();
    write_sidecar(&app, &key.clone(), copy, &rec, move |doc| {
        let c = Commit {
            edit: &save.edit,
            base: &save.base,
            checkpoint: save.checkpoint,
            session: save.session.as_deref(),
            user: None,
            by: Some(&by),
            resolves: save.resolves.as_deref(),
        };
        doc.commit_to(into.as_deref(), &c, &key).map(|c| Outcome {
            clamped: clamped.clone(),
            ..Outcome::from(c)
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryNode {
    #[serde(flatten)]
    node: tonality_xmp::Node,
    /// The full edit this node stands for, so the client can compare and render any two without a round trip.
    edit: EditParams,
    /// `sc:Exports` entries made from this node's edit.
    exports: Vec<serde_json::Value>,
}

/// `GET /api/assets/{key}/history` — every version of this photo's edit, oldest first.
async fn get_history(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let built = tokio::task::spawn_blocking(move || -> anyhow::Result<serde_json::Value> {
        let doc = SidecarDoc::load(&rec.path)?;
        let (history, exports) = (doc.history(), doc.exports());
        // A virtual copy's history is the same tree, current where the copy is.
        let head = match &copy {
            Some(id) => history
                .copy(id)
                .ok_or_else(|| tonality_xmp::SidecarError::UnknownCopy { id: id.clone() })?
                .head
                .clone(),
            None => history.head.clone(),
        };
        let nodes = history
            .nodes
            .iter()
            .map(|n| {
                let edit = history.version_of(&n.id)?;
                let exports = exports
                    .iter()
                    .filter(|e| e["editEtag"] == n.etag)
                    .cloned()
                    .collect();
                Ok(HistoryNode {
                    node: n.clone(),
                    edit,
                    exports,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        // `photoHead`: the photo's own current version, which a virtual copy's `head` is not.
        Ok(
            serde_json::json!({ "head": head, "photoHead": history.head, "nodes": nodes, "copies": history.copies }),
        )
    })
    .await;
    match built {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
struct Checkout {
    node: String,
}

/// `POST /api/assets/{key}/history/checkout { node }` — make that version (or `original`) the current edit.
async fn checkout(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(body): Json<Checkout>,
) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let into = copy.clone();
    write_sidecar(&app, &key.clone(), copy, &rec, move |doc| {
        doc.checkout_to(into.as_deref(), &body.node, &key)
            .map(|()| false)
    })
    .await
}

/// `DELETE /api/assets/{key}/history/{node}/after` — delete every version after that one, on every branch,
/// with the virtual copies and snapshots among them, and make it current. On `original`, the reset. Final.
async fn delete_after(
    State(app): State<Arc<App>>,
    Path((key, node)): Path<(String, String)>,
) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let into = copy.clone();
    write_sidecar(&app, &key.clone(), copy, &rec, move |doc| {
        let gone = doc.delete_after_to(into.as_deref(), &node, &key)?;
        tracing::info!(
            "{key}: deleted {} versions after {node} ({} copies, {} snapshots)",
            gone.nodes,
            gone.copies.len(),
            gone.labels.len()
        );
        Ok(false)
    })
    .await
}

#[derive(Deserialize)]
struct Label {
    label: Option<String>,
}

/// `PUT /api/assets/{key}/history/{node}/label { label }` — name a version, or clear its name with null.
async fn label(
    State(app): State<Arc<App>>,
    Path((key, node)): Path<(String, String)>,
    Json(body): Json<Label>,
) -> Response {
    let Some((key, copy)) = split_key(&key).map(|(k, c)| (k.to_string(), c.map(String::from)))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    write_sidecar(&app, &key, copy, &rec, move |doc| {
        doc.label(&node, body.label.clone()).map(|()| false)
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoupeBody {
    center: [f32; 2],
    size: [u32; 2],
    edit: EditParams,
    #[serde(default)]
    color_space: tonality_color::DisplaySpace,
}

/// `POST /api/assets/{key}/loupe` — a 1:1 tile with denoise and sharpening applied, as PNG.
async fn loupe(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(body): Json<LoupeBody>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let req = serde_json::json!({ "key": key, "path": rec.path, "center": body.center, "size": body.size, "edit": body.edit, "colorSpace": body.color_space });
    relay(
        app.http
            .post(app.worker("/v1/loupe"))
            .json(&req)
            .send()
            .await,
    )
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewBody {
    edit: EditParams,
    #[serde(default)]
    color_space: tonality_color::DisplaySpace,
    long_edge: Option<u32>,
    /// Overlays the worker paints in, as the view would draw them (`tonality_worker::overlays`).
    #[serde(default)]
    overlays: u32,
    /// Only this part of the picture (left, top, right, bottom, fractions of the output): a zoomed-in view.
    #[serde(default)]
    region: Option<[f32; 4]>,
    /// The layer whose mask the overlay `SHOW_MASK` shows over the picture.
    #[serde(default)]
    mask: Option<usize>,
    /// A soft proof over the picture (module `proof`): the browser's `ProofOptions`.
    #[serde(default)]
    proof: Option<serde_json::Value>,
}

/// The soft proof an editor without WebGPU asked for, as the worker applies it (`proof::for_worker`); `null` without
/// the module, or without a proof.
async fn proof_for_worker(
    app: &App,
    asked: Option<&serde_json::Value>,
    display: tonality_color::DisplaySpace,
) -> serde_json::Value {
    #[cfg(feature = "proof")]
    if let Some(asked) = asked {
        return proof::for_worker(app, asked, display)
            .await
            .unwrap_or(serde_json::Value::Null);
    }
    let _ = (app, asked, display);
    serde_json::Value::Null
}

/// `POST /api/assets/{key}/preview` — the whole photo developed on the server, as JPEG, for browsers that
/// can't run the develop pass themselves.
async fn preview(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(body): Json<PreviewBody>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let req = serde_json::json!({ "key": key, "path": rec.path, "edit": body.edit, "colorSpace": body.color_space, "longEdge": body.long_edge, "overlays": body.overlays, "region": body.region, "mask": body.mask, "proof": proof_for_worker(&app, body.proof.as_ref(), body.color_space).await });
    relay(
        app.http
            .post(app.worker("/v1/preview"))
            .json(&req)
            .send()
            .await,
    )
    .await
}

/// `POST /api/assets/{key}/sample` — the mean colour of a small square of the photo, read on the server for an editor
/// without WebGPU: its eyedroppers and Measure probe (`tonality_worker::sample`). The body is the worker's
/// `SampleRequest` without the key and path.
async fn sample(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(mut body): Json<serde_json::Value>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(fields) = body.as_object_mut() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    fields.insert("key".into(), key.into());
    fields.insert("path".into(), serde_json::json!(rec.path));
    let display = fields
        .get("colorSpace")
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .unwrap_or_default();
    let proof = proof_for_worker(&app, fields.get("proof"), display).await;
    fields.insert("proof".into(), proof);
    relay(
        app.http
            .post(app.worker("/v1/sample"))
            .json(&body)
            .send()
            .await,
    )
    .await
}

/// `POST /api/assets/{key}/upright` — Upright for an editor without WebGPU: the proxy WebGPU would have on this screen
/// developed with the edit, its lines found and the geometry stood up as the browser does it
/// (`tonality_worker::UprightRequest`, without the key and path; `proof` as for the preview). `{ geometry }`, null
/// when the photo hasn't the lines the mode needs.
async fn upright(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(mut body): Json<serde_json::Value>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(fields) = body.as_object_mut() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    fields.insert("key".into(), key.into());
    fields.insert("path".into(), serde_json::json!(rec.path));
    let display = fields
        .get("colorSpace")
        .and_then(|d| serde_json::from_value(d.clone()).ok())
        .unwrap_or_default();
    let proof = proof_for_worker(&app, fields.get("proof"), display).await;
    fields.insert("proof".into(), proof);
    relay(
        app.http
            .post(app.worker("/v1/upright"))
            .json(&body)
            .send()
            .await,
    )
    .await
}

/// `GET /api/assets/{key}/sessions` — what the worker holds of a photo and how often it decoded it whole since it
/// started: `{ held: [{ toneMap, megabytes }], opening, decodes: { sessions, proxies } }` (`tonality_worker::Decodes`).
/// For a test, or a person looking into the server's memory.
async fn sessions(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    if asset_for(&app, &key).await.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    relay(
        app.http
            .get(app.worker(&format!("/v1/assets/{key}/sessions")))
            .send()
            .await,
    )
    .await
}

/// `POST /api/assets/{key}/spot-source` — where a new heal or clone takes its patch from, chosen on the server for an
/// editor without WebGPU as the browser chooses it (`tonality_worker::SpotSourceRequest`, without the key and path).
async fn spot_source(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    Json(mut body): Json<serde_json::Value>,
) -> Response {
    let Some(rec) = asset_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(fields) = body.as_object_mut() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    fields.insert("key".into(), key.into());
    fields.insert("path".into(), serde_json::json!(rec.path));
    relay(
        app.http
            .post(app.worker("/v1/spot-source"))
            .json(&body)
            .send()
            .await,
    )
    .await
}

/// The web app from a folder: a built `web/` (`--web`, or the image's `/usr/share/tonality/web`), every path
/// it does not hold answered with its `index.html`, as a single-page app wants — except under `/_app/`, the
/// build's own files: one that isn't there is a 404. A page from an earlier build asks for files by names this
/// build doesn't have; answered with the page, it failed as "Unexpected response MIME type" (2026-12-01).
pub fn web_dir(web: &std::path::Path) -> Router<()> {
    Router::new()
        .route_service("/_app/{*file}", ServeDir::new(web))
        .fallback_service(ServeDir::new(web).fallback(ServeFile::new(web.join("index.html"))))
}

/// The routes of the modules compiled in (docs/MODULES.md), and what they start.
fn module_routes(app: &Arc<App>, api: Router<Arc<App>>) -> Router<Arc<App>> {
    let _ = app;
    #[cfg(feature = "luts")]
    let api = {
        app.start_lut_sync();
        api.route(
            "/api/luts",
            get(luts::list)
                .post(luts::upload)
                .layer(axum::extract::DefaultBodyLimit::max(luts::LUT_LIMIT)),
        )
        .route("/api/luts/{id}", get(luts::table).delete(luts::remove))
        .route("/api/luts/{id}/file", get(luts::file))
    };
    #[cfg(feature = "proof")]
    let api = api
        .route(
            "/api/proofs",
            get(proof::list)
                .post(proof::upload)
                .layer(axum::extract::DefaultBodyLimit::max(proof::PROFILE_LIMIT)),
        )
        .route("/api/proofs/{id}", axum::routing::delete(proof::remove))
        .route("/api/proofs/{id}/table", get(proof::table));
    #[cfg(feature = "immich")]
    let api = api
        .route(
            "/api/session",
            get(signin::session)
                .post(signin::sign_in)
                .delete(signin::sign_out),
        )
        .route(
            "/api/immich/assets/{id}/thumbnail",
            get(immich_source::thumbnail),
        )
        .route(
            "/api/picks/{token}",
            get(picks::get_pick).post(picks::choose_pick),
        )
        .route("/manifest.webmanifest", get(picks::manifest));
    #[cfg(feature = "intake")]
    let api = api
        .route(
            "/api/intake",
            axum::routing::post(intake::intake)
                .layer(axum::extract::DefaultBodyLimit::max(intake::INTAKE_LIMIT)),
        )
        .route("/api/intake/folder", get(intake::folder))
        .route(
            "/api/intake/folder/{key}",
            axum::routing::delete(intake::forget),
        );
    // Where what is sent here is filed (Settings → Storage): read by anyone who can use the editor, set by the
    // server's administrator; the example a scheme gives, as it is written.
    #[cfg(any(feature = "intake", feature = "devices"))]
    let api = api
        .route("/api/settings/storage", get(storage::get).put(storage::put))
        .route(
            "/api/settings/storage/example",
            axum::routing::post(storage::example),
        );
    #[cfg(feature = "masks")]
    let api = api
        .route("/api/models", get(masks::models))
        .route("/api/activity", get(masks::activity))
        .route("/api/assets/{key}/masks", get(masks::list))
        .route(
            "/api/assets/{key}/masks/refine",
            axum::routing::post(masks::refine),
        )
        .route("/api/assets/{key}/masks/{name}", get(masks::one));
    #[cfg(feature = "film")]
    let api = {
        app.start_stock_sync();
        api.route(
            "/api/stocks",
            get(stocks::list)
                .post(stocks::import)
                .layer(axum::extract::DefaultBodyLimit::max(stocks::FILE_LIMIT)),
        )
        .route("/api/stocks/{id}", get(stocks::get).delete(stocks::remove))
        .route("/api/stocks/{id}/file", get(stocks::file))
        .route("/api/stocks/{id}/profile", get(stocks::profile))
    };
    #[cfg(feature = "copies")]
    let api = api
        .route(
            "/api/assets/{key}/copies",
            axum::routing::post(copies::create),
        )
        .route(
            "/api/assets/{key}/copies/{id}",
            axum::routing::put(copies::rename).delete(copies::remove),
        );
    // Devices: pairing and the list from the editor, behind whatever guards it; the device's own routes under
    // `devices::PREFIX`, guarded by `devices::layer` (in `router`).
    #[cfg(feature = "devices")]
    let api = api
        .route(
            "/api/devices/pairings",
            axum::routing::post(devices::make_pairing),
        )
        .route("/api/devices", get(devices::list))
        .route(
            "/api/devices/footage",
            get(footage::footage_space).put(footage::set_allowance),
        )
        .route("/api/devices/{id}", axum::routing::delete(devices::revoke))
        .route(
            "/api/devices/{id}/grants",
            axum::routing::put(devices::set_grants),
        )
        .route(devices::PAIR, axum::routing::post(devices::pair))
        .route("/api/device/capabilities", get(devices::capabilities))
        // Where each kind goes on this server, for the phone to show before it sends; read only.
        .route("/api/device/storage", get(storage::device))
        .route("/api/device/credits", get(credits::list))
        .route(
            "/api/device/client-log",
            axum::routing::post(client_log::post),
        )
        .route("/api/device/self", axum::routing::delete(devices::forget))
        // Footage into the videos folder: pieces of any size, streamed to disk.
        .route(
            "/api/device/footage/uploads",
            axum::routing::post(footage::start),
        )
        .route(
            "/api/device/footage/uploads/{id}",
            get(footage::status)
                .patch(footage::append)
                .delete(footage::cancel)
                .layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route("/api/device/footage/take", get(footage::take))
        // Helper mode's photos (docs/DEVICES.md, "Proving it has the photo"): a claim and its answer, an upload streamed
        // into the cache, and the photo forgotten. A key the device hasn't proved is `404` on each.
        .route(
            "/api/device/assets/{key}",
            axum::routing::put(device_assets::upload)
                .delete(device_assets::forget)
                .layer(axum::extract::DefaultBodyLimit::disable()),
        )
        .route(
            "/api/device/assets/{key}/claim",
            axum::routing::post(device_assets::claim),
        )
        .route(
            "/api/device/assets/{key}/claim/answer",
            axum::routing::post(device_assets::answer),
        );
    // The Send footage command-line tool and its installer, this server's address in each (docs/SEND.md): under the
    // prefix without a token (`devices::layer`), as a computer has none before it pairs.
    #[cfg(all(feature = "devices", feature = "video"))]
    let api = api
        .route(send_tool::SCRIPT_PATH, get(send_tool::script))
        .route(send_tool::INSTALL_PATH, get(send_tool::install));
    // A proved photo's model masks, made by the server's models for the phone in place of its own (module `masks`):
    // as `/api/assets/{key}/masks` gives them.
    #[cfg(all(feature = "devices", feature = "masks"))]
    let api = api
        .route("/api/device/assets/{key}/masks", get(device_assets::masks))
        .route(
            "/api/device/assets/{key}/masks/refine",
            axum::routing::post(device_assets::refine),
        )
        .route(
            "/api/device/assets/{key}/masks/{name}",
            get(device_assets::mask),
        );
    // Footage into the person's Immich rather than the videos folder, where the administrator turns it on.
    #[cfg(all(feature = "devices", feature = "immich", feature = "video"))]
    let api = api
        .route(
            "/api/devices/footage/immich",
            get(immich_footage::get_setting).put(immich_footage::put_setting),
        )
        .route(
            "/api/device/footage/immich/check",
            axum::routing::post(immich_footage::check),
        );
    // Video: the footage, each clip's edit, its poster, preview and render.
    #[cfg(feature = "video")]
    let api = api
        .route("/api/video/clips", get(video::list))
        .route(
            "/api/video/library",
            get(video::library_get).put(video::library_put),
        )
        .route("/api/video/folders/{root}/list", get(video::folder_list))
        .route("/api/video/clips/{key}", get(video::one))
        .route(
            "/api/video/clips/{key}/edit",
            axum::routing::put(video::put_edit),
        )
        .route("/api/video/clips/{key}/poster", get(video::poster))
        .route(
            "/api/video/clips/{key}/still",
            axum::routing::post(video::still),
        )
        .route(
            "/api/video/clips/{key}/proxy",
            axum::routing::post(video::proxy),
        )
        .route("/api/video/clips/{key}/proxy.mp4", get(video::proxy_file))
        .route(
            "/api/video/clips/{key}/graded",
            axum::routing::post(video::graded),
        )
        .route(
            "/api/video/clips/{key}/graded/{file}",
            get(video::graded_file),
        )
        .route("/api/video/clips/{key}/source", get(video::source))
        .route(
            "/api/video/clips/{key}/render",
            axum::routing::post(video::render),
        )
        .route("/api/video/renders/{id}/file", get(video::render_file));
    // Timelines (module `video-editor`).
    #[cfg(feature = "video-editor")]
    let api = api
        .route("/api/video/clips/{key}/peaks", get(video::peaks::peaks))
        .route(
            "/api/video/timelines",
            get(video::timelines::list).post(video::timelines::create),
        )
        .route(
            "/api/video/timelines/{id}",
            get(video::timelines::one)
                .put(video::timelines::put)
                .delete(video::timelines::delete),
        )
        .route(
            "/api/video/timelines/{id}/export",
            axum::routing::post(video::timelines::export),
        )
        .route(
            "/api/video/pictures/{key}/preview",
            get(video::timelines::picture_preview),
        )
        .route(
            "/api/video/timelines/{id}/history",
            get(video::timelines::history),
        )
        .route(
            "/api/video/timelines/{id}/exports",
            get(video::timelines::exports),
        )
        .route(
            "/api/video/timelines/{id}/exports/{job}",
            axum::routing::delete(video::timelines::cancel_export),
        )
        .route(
            "/api/video/timelines/{id}/exports/{job}/file",
            get(video::timelines::export_file),
        )
        .route(
            "/api/video/timelines/{id}/history/checkout",
            axum::routing::post(video::timelines::checkout),
        )
        .route(
            "/api/video/timelines/{id}/history/{node}",
            get(video::timelines::version),
        )
        .route(
            "/api/video/timelines/{id}/history/{node}/label",
            axum::routing::put(video::timelines::label),
        )
        .route(
            "/api/video/timelines/{id}/history/{node}/after",
            axum::routing::delete(video::timelines::delete_after),
        );
    // A film or a picture imported from a browser (the timeline page's Import from Files), filed as the phone's imports
    // are: in the videos folder (module `devices`), streamed to disk.
    #[cfg(all(feature = "devices", feature = "video-editor"))]
    let api = api.route(
        "/api/video/imports",
        axum::routing::post(footage::import).layer(axum::extract::DefaultBodyLimit::disable()),
    );
    // Send footage (modules `devices` and `video`): a folder from a computer into the folders this server reads, by a
    // plan, then each file in pieces streamed to disk.
    #[cfg(all(feature = "devices", feature = "video"))]
    let api = api
        .route(
            "/api/push/plan",
            axum::routing::post(push::plan).layer(axum::extract::DefaultBodyLimit::max(32 << 20)),
        )
        .route("/api/push/uploads", axum::routing::post(push::start))
        .route(
            "/api/push/uploads/{id}",
            get(push::status)
                .patch(push::append)
                .delete(push::cancel)
                .layer(axum::extract::DefaultBodyLimit::disable()),
        )
        // The phone's panoramas sent here, each a package kept whole and merged into one DNG (`panoramas`).
        .route("/api/panoramas", get(panoramas::list))
        .route(
            "/api/panoramas/{id}",
            get(panoramas::one).put(panoramas::set),
        )
        .route(
            "/api/panoramas/{id}/merge",
            axum::routing::post(panoramas::start).delete(panoramas::cancel),
        )
        .route("/api/panoramas/{id}/files/{*name}", get(panoramas::file));
    // Steadying (module `video-steady`).
    #[cfg(feature = "video-steady")]
    let api = api.route(
        "/api/video/clips/{key}/steady",
        axum::routing::post(video::steady::steady),
    );
    #[cfg(all(feature = "devices", feature = "video-steady"))]
    let api = api.route(
        "/api/device/video/clips/steady",
        axum::routing::post(video::steady::device),
    );
    // The phone's takes, developed here (modules `video` and `devices`).
    #[cfg(all(feature = "devices", feature = "video"))]
    let api = api
        .route("/api/video/takes", get(video::takes::list))
        .route(
            "/api/video/takes/develop",
            axum::routing::post(video::takes::develop),
        );
    // The phone's video work (modules `devices` and `video`), under the devices prefix and its layer.
    #[cfg(all(feature = "devices", feature = "video"))]
    let api = api
        .route("/api/device/video/clips", get(video::device::take_clips))
        .route(
            "/api/device/video/clips/render",
            axum::routing::post(video::device::render),
        )
        .route(
            "/api/device/video/takes/develop",
            axum::routing::post(video::device::develop),
        )
        .route("/api/device/video/jobs/{id}", get(video::device::job))
        .route(
            "/api/device/video/jobs/{id}/file",
            get(video::device::job_file),
        );
    #[cfg(all(feature = "devices", feature = "video-editor"))]
    let api = api.route(
        "/api/device/video/timelines/export",
        axum::routing::post(video::device::export_timeline),
    );
    // The event stream: the signed-in person's photo edits (and timelines, module `video-editor`) changed elsewhere.
    api.route("/api/events", get(events::web))
}

/// The api, with `web` — the web app, from `web_dir` or compiled into the binary — answering every other path.
pub fn router(app: Arc<App>, web: Router<()>) -> Router {
    app.start_housekeeping();
    app.start_lensfun_sync();
    #[cfg(feature = "video")]
    video::start(&app);
    let api = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/capabilities", get(capabilities))
        .route("/api/credits", get(credits::list))
        .route(credits::NOTICE_PATH, get(credits::notice))
        .route(credits::THIRD_PARTY_PATH, get(credits::third_party))
        .route(credits::LICENCE_PATH, get(credits::licence))
        .route("/api/settings", get(get_settings).put(put_settings))
        .route("/api/recent", get(recent))
        .route("/api/recent/remove", axum::routing::post(recent_remove))
        .route("/api/folders", get(folders::roots))
        .route("/api/folders/{root}/list", get(folders::list))
        .route(
            "/api/folders/{root}/open",
            axum::routing::post(folders::open),
        )
        .route("/api/folders/{root}/thumb", get(folders::thumb))
        .route("/open", get(folders::open_path))
        .route("/api/presets", get(presets::list).post(presets::create))
        .route("/api/presets/{id}", axum::routing::delete(presets::remove))
        .route("/api/assets/{key}/meta", get(meta))
        .route("/api/assets/{key}/proxy", get(proxy))
        .route("/api/assets/{key}/thumb", get(thumb))
        .route("/api/assets/{key}/focus", get(focus))
        .route("/api/assets/{key}/camera", get(camera))
        .route("/api/assets/{key}/edit", get(get_edit).put(put_edit))
        .route("/api/assets/{key}/history", get(get_history))
        .route(
            "/api/assets/{key}/history/checkout",
            axum::routing::post(checkout),
        )
        .route(
            "/api/assets/{key}/history/{node}/label",
            axum::routing::put(label),
        )
        .route(
            "/api/assets/{key}/history/{node}/after",
            axum::routing::delete(delete_after),
        )
        .route("/api/assets/{key}/loupe", axum::routing::post(loupe))
        .route("/api/assets/{key}/preview", axum::routing::post(preview))
        .route("/api/assets/{key}/sample", axum::routing::post(sample))
        .route(
            "/api/assets/{key}/spot-source",
            axum::routing::post(spot_source),
        )
        .route("/api/assets/{key}/upright", axum::routing::post(upright))
        .route("/api/assets/{key}/sessions", get(sessions))
        .route("/api/exports", axum::routing::post(export::create))
        .route("/api/exports/{id}", get(export::status))
        .route("/api/exports/{id}/events", get(export::events))
        .route("/api/exports/{id}/file", get(export::file))
        .route(
            "/api/client-log",
            axum::routing::post(client_log::post).get(client_log::get),
        )
        .route(
            "/api/debug/parity",
            axum::routing::post(parity_upload)
                .layer(axum::extract::DefaultBodyLimit::max(256 << 20)),
        );
    // An api path this build doesn't have is a 404, never the web app's page: a page tells a module left out by it.
    let api = api.route(
        "/api/{*rest}",
        axum::routing::any(|| async { (StatusCode::NOT_FOUND, "No such api in this server.") }),
    );
    #[cfg(feature = "devices")]
    let api = api.merge(device_library());
    let routes = module_routes(&app, api).fallback_service(web);
    // The diagnostic log: inside the sign-in and the devices' check, so a request is written with its person.
    let routes = routes.layer(axum::middleware::from_fn_with_state(
        app.clone(),
        client_log::layer,
    ));
    // Immich (module `immich`): a photo opened from Immich, then — around everything, so it runs first — every
    // request signed in, and run as its person.
    #[cfg(feature = "immich")]
    let routes = routes
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            immich_source::open_layer,
        ))
        .layer(axum::middleware::from_fn_with_state(
            app.clone(),
            signin::layer,
        ));
    // Devices: outermost, so a request under `/api/device/` is checked for its token before anything else runs.
    #[cfg(feature = "devices")]
    let routes = routes.layer(axum::middleware::from_fn_with_state(
        app.clone(),
        devices::layer,
    ));
    routes
        // Proxies compress with brotli for Safari and zstd for Chromium.
        .layer(
            CompressionLayer::new()
                .br(true)
                .zstd(true)
                .gzip(true)
                .compress_when(
                    tower_http::compression::predicate::SizeAbove::new(1024).and(
                        tower_http::compression::predicate::NotForContentType::new(
                            "text/event-stream",
                        )
                        // A film is compressed already, and sought by ranges a compressed body can't answer.
                        .and(tower_http::compression::predicate::NotForContentType::new(
                            "video/",
                        ))
                        // So is a photo's file (`originals::original`, any picture but a drawing) and a
                        // mosaic's samples, deflated already.
                        .and(
                            |_: StatusCode,
                             _: axum::http::Version,
                             h: &axum::http::HeaderMap,
                             _: &axum::http::Extensions| {
                                let kind = h
                                    .get(header::CONTENT_TYPE)
                                    .and_then(|v| v.to_str().ok())
                                    .unwrap_or("");
                                !(kind.starts_with("image/") && !kind.starts_with("image/svg")
                                    || kind.starts_with("application/zlib"))
                            },
                        ),
                    ),
                ),
        )
        .with_state(app)
}

/// Library mode (docs/DEVICES.md): the browser's own routes for the photos and films of this server, under
/// `/api/device/library/`, for a device whose person allowed it (`devices::LIBRARY`). Each runs as in the browser,
/// as the device's person: the same folders, the same edits and histories, Recent kept as theirs.
#[cfg(feature = "devices")]
fn device_library() -> Router<Arc<App>> {
    use axum::routing::post;
    const AT: &str = "/api/device/library";
    let r = Router::new()
        .route(&format!("{AT}/folders"), get(folders::roots))
        .route(&format!("{AT}/folders/{{root}}/list"), get(folders::list))
        .route(&format!("{AT}/folders/{{root}}/open"), post(folders::open))
        .route(&format!("{AT}/folders/{{root}}/thumb"), get(folders::thumb))
        .route(&format!("{AT}/recent"), get(recent))
        .route(
            &format!("{AT}/recent/remove"),
            axum::routing::post(recent_remove),
        )
        // The meta names `render`: what the edit takes to render beyond the proxy (`edit_info`).
        .route(&format!("{AT}/assets/{{key}}/meta"), get(edit_info::meta))
        .route(
            &format!("{AT}/assets/{{key}}/render"),
            get(edit_info::render),
        )
        .route(
            &format!("{AT}/assets/{{key}}/camera-profile"),
            get(edit_info::camera_profile),
        )
        // The photo's own file, and what LibRaw unpacked of it, for the phone's own ingest (`originals`; tonalite-ios
        // PEER.md P-28).
        .route(
            &format!("{AT}/assets/{{key}}/original"),
            get(originals::original),
        )
        .route(
            &format!("{AT}/assets/{{key}}/mosaic"),
            get(originals::mosaic),
        )
        .route(
            &format!("{AT}/assets/{{key}}/mosaic/data"),
            get(originals::mosaic_data),
        )
        .route(&format!("{AT}/assets/{{key}}/proxy"), get(proxy))
        .route(&format!("{AT}/assets/{{key}}/thumb"), get(thumb))
        .route(
            &format!("{AT}/assets/{{key}}/edit"),
            get(get_edit).put(put_edit),
        )
        .route(&format!("{AT}/assets/{{key}}/history"), get(get_history))
        // A version opened, named, or the later ones deleted, from a device as from the browser (tonalite-ios PEER.md
        // P-16): a version opened on the phone is the server's current edit, so its next save is from the head.
        .route(
            &format!("{AT}/assets/{{key}}/history/checkout"),
            axum::routing::post(checkout),
        )
        .route(
            &format!("{AT}/assets/{{key}}/history/{{node}}/label"),
            axum::routing::put(label),
        )
        .route(
            &format!("{AT}/assets/{{key}}/history/{{node}}/after"),
            axum::routing::delete(delete_after),
        );
    // Send footage from a paired device (the phone sends its panoramas' packages through it), with the same handlers as
    // the browser's `/api/push`: in library mode only, as it files photos into the library (the owner, 2026-12-22).
    #[cfg(feature = "video")]
    let r = r
        .route(
            "/api/device/push/plan",
            post(push::plan).layer(axum::extract::DefaultBodyLimit::max(32 << 20)),
        )
        .route("/api/device/push/uploads", post(push::start))
        .route(
            "/api/device/push/uploads/{id}",
            get(push::status)
                .patch(push::append)
                .delete(push::cancel)
                .layer(axum::extract::DefaultBodyLimit::disable()),
        );
    // The install's LUTs (module `luts`), and each one's `.cube` as it was uploaded, which an edit's `lut` names.
    #[cfg(feature = "luts")]
    let r = r
        .route(&format!("{AT}/luts"), get(luts::list))
        .route(&format!("{AT}/luts/{{id}}/file"), get(luts::file));
    // The install's stocks (module `film`): the list, a stock as the browser renders it, its file as it was imported
    // and a colour stock's profile, which an edit's `film.stock` or `monochrome.film` names.
    #[cfg(feature = "film")]
    let r = r
        .route(&format!("{AT}/stocks"), get(stocks::list))
        .route(&format!("{AT}/stocks/{{id}}"), get(stocks::get))
        .route(&format!("{AT}/stocks/{{id}}/file"), get(stocks::file))
        .route(&format!("{AT}/stocks/{{id}}/profile"), get(stocks::profile));
    // The films (module `video`): browsed and listed as on the Videos page; a clip, its edit, poster and preview.
    #[cfg(feature = "video")]
    let r = r
        .route(&format!("{AT}/video/library"), get(video::library_get))
        .route(
            &format!("{AT}/video/folders/{{root}}/list"),
            get(video::folder_list),
        )
        .route(&format!("{AT}/video/clips"), get(video::list))
        .route(&format!("{AT}/video/clips/{{key}}"), get(video::one))
        .route(
            &format!("{AT}/video/clips/{{key}}/edit"),
            axum::routing::put(video::put_edit),
        )
        .route(
            &format!("{AT}/video/clips/{{key}}/poster"),
            get(video::poster),
        )
        .route(
            &format!("{AT}/video/clips/{{key}}/proxy"),
            post(video::proxy),
        )
        .route(
            &format!("{AT}/video/clips/{{key}}/proxy.mp4"),
            get(video::proxy_file),
        );
    // The phone's panoramas sent here (modules `devices` and `video`, `panoramas`): as `/api/panoramas` gives them.
    #[cfg(feature = "video")]
    let r = r
        .route(&format!("{AT}/panoramas"), get(panoramas::list))
        .route(
            &format!("{AT}/panoramas/{{id}}"),
            get(panoramas::one).put(panoramas::set),
        )
        .route(
            &format!("{AT}/panoramas/{{id}}/merge"),
            post(panoramas::start).delete(panoramas::cancel),
        )
        .route(
            &format!("{AT}/panoramas/{{id}}/files/{{*name}}"),
            get(panoramas::file),
        );
    // A photo's model masks (module `masks`), made by the server's models for the phone in place of its own:
    // `masks::list` (`{ available, names, faces, airlight, madeBy, refined, refinable }`), each mask a greyscale PNG
    // in the proxy's frame, the subject's edge refined, and the models this server has.
    #[cfg(feature = "masks")]
    let r = r
        .route(&format!("{AT}/assets/{{key}}/masks"), get(masks::list))
        .route(
            &format!("{AT}/assets/{{key}}/masks/refine"),
            post(masks::refine),
        )
        .route(
            &format!("{AT}/assets/{{key}}/masks/{{name}}"),
            get(masks::one),
        )
        .route(&format!("{AT}/models"), get(masks::models));
    // The person's timelines (module `video-editor`), with their versions: a cut started on the phone is finished in
    // a browser, and the other way, each save merged as the web's are (docs/VIDEO.md, "A timeline's history").
    #[cfg(feature = "video-editor")]
    let r = r
        .route(
            &format!("{AT}/video/timelines"),
            get(video::timelines::list).post(video::timelines::create),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}"),
            get(video::timelines::one)
                .put(video::timelines::put)
                .delete(video::timelines::delete),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/history"),
            get(video::timelines::history),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/history/checkout"),
            post(video::timelines::checkout),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/history/{{node}}"),
            get(video::timelines::version),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/history/{{node}}/label"),
            axum::routing::put(video::timelines::label),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/history/{{node}}/after"),
            axum::routing::delete(video::timelines::delete_after),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/export"),
            post(video::timelines::export_for_device),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/exports"),
            get(video::timelines::exports),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/exports/{{job}}"),
            axum::routing::delete(video::timelines::cancel_export),
        )
        .route(
            &format!("{AT}/video/timelines/{{id}}/exports/{{job}}/file"),
            get(video::timelines::export_file),
        );
    // The event stream: the person's photo edits (and timelines) changed elsewhere, as Server-Sent Events
    // (docs/DEVICES.md, "The event stream").
    let r = r.route(&format!("{AT}/events"), get(events::device));
    r.route_layer(axum::middleware::from_fn(devices::library_gate))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Photos taken off Recent go from it, the others stay in their order, and keys it hasn't change nothing.
    #[tokio::test]
    async fn photos_are_taken_off_recent() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = App::new(config).unwrap();
        let key = |c: char| c.to_string().repeat(40);
        app.store
            .update("desk", &crate::person::id(), |_: Option<Desk>| Desk {
                recent: ['a', 'b', 'c']
                    .into_iter()
                    .map(|c| RecentItem {
                        asset_key: key(c),
                        file_name: format!("{c}.dng"),
                        opened_at: String::new(),
                    })
                    .collect(),
                settings: Settings::default(),
            })
            .await
            .unwrap();
        let r = recent_remove(
            State(app.clone()),
            Asker(None),
            Json(Forget {
                keys: vec![key('b'), key('f')],
            }),
        )
        .await;
        assert_eq!(r.status(), StatusCode::OK);
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let left: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        let names: Vec<_> = left
            .iter()
            .map(|x| x["fileName"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["a.dng", "c.dng"]);
    }

    /// A write that failed for a full disk is answered 507 with a sentence saying so, not 500 with the system's words;
    /// any other failure is still a 500.
    #[tokio::test]
    async fn a_full_disk_is_said_plainly() {
        let full = anyhow::Error::from(std::io::Error::from_raw_os_error(28))
            .context("writing state/timelines/one.json");
        let r = internal(full);
        assert_eq!(r.status(), StatusCode::INSUFFICIENT_STORAGE);
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(std::str::from_utf8(&body).unwrap(), DISK_FULL);
        let other = internal(anyhow::anyhow!("something else"));
        assert_eq!(other.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// The app's routes get its page, the build's files themselves, and a build file that isn't there a 404,
    /// never the page: a tab from an earlier build asking for its old names must fail plainly.
    #[tokio::test]
    async fn a_missing_build_file_is_not_found() {
        let web = tempfile::tempdir().unwrap();
        std::fs::write(web.path().join("index.html"), "<!doctype html>").unwrap();
        std::fs::create_dir_all(web.path().join("_app/immutable/assets")).unwrap();
        std::fs::write(
            web.path().join("_app/immutable/assets/x.AbC.wasm"),
            b"\0asm",
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(axum::serve(listener, web_dir(web.path())).into_future());
        let get = |path: &str| {
            let url = format!("http://{at}{path}");
            async move {
                let r = reqwest::get(url).await.unwrap();
                let kind = r
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                (r.status().as_u16(), kind)
            }
        };
        assert_eq!(
            get("/_app/immutable/assets/x.AbC.wasm").await,
            (200, "application/wasm".into())
        );
        assert_eq!(get("/_app/immutable/assets/x.Old.wasm").await.0, 404);
        assert_eq!(get("/_app/version.json").await.0, 404);
        let (status, kind) = get("/edit/some-photo").await;
        assert_eq!(status, 200);
        assert!(kind.starts_with("text/html"), "{kind}");
    }

    /// An api path this build hasn't is a 404 with a sentence, never the web app's page: the Videos page broke on a
    /// build without `video-editor`, its timelines' path answered with the page (2bd68f9; docs/REGRESSIONS.md).
    #[tokio::test]
    async fn an_api_path_this_build_hasnt_is_not_found() {
        use tower::ServiceExt;
        let tmp = tempfile::tempdir().unwrap();
        let web = tempfile::tempdir().unwrap();
        std::fs::write(web.path().join("index.html"), "<!doctype html>").unwrap();
        let mut config = config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = router(App::new(config).unwrap(), web_dir(web.path()));
        for path in ["/api/no-such-thing", "/api/video/timelines/no-such/history"] {
            let resp = app
                .clone()
                .oneshot(
                    axum::http::Request::get(path)
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            if path.starts_with("/api/video") && cfg!(feature = "video-editor") {
                continue;
            }
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "{path}");
            let kind = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            assert!(!kind.starts_with("text/html"), "{path}: {kind}");
        }
    }

    /// A virtual copy's key is the photo's and `~c` with six hex digits; anything else after a `~` is no key.
    /// Without the `copies` module no `~` key is one.
    #[test]
    fn copy_keys_split() {
        let k = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(split_key(k), Some((k, None)));
        let copy =
            split_key(&format!("{k}~c1a2b3c")).map(|(a, b)| (a.to_string(), b.map(String::from)));
        if cfg!(feature = "copies") {
            assert_eq!(copy, Some((k.to_string(), Some("c1a2b3c".to_string()))));
        } else {
            assert_eq!(copy, None);
        }
        assert_eq!(split_key(&format!("{k}~x1a2b3c")), None);
        assert_eq!(split_key(&format!("{k}~c1a2b3")), None);
        assert_eq!(split_key(&format!("{k}~c1a2b3g")), None);
    }

    /// The core build has no modules, and the worker's own answer is kept beside the list.
    #[test]
    fn capabilities_name_the_modules_compiled_in() {
        // Each module's feature joins this `any(…)` as it lands.
        #[cfg(not(any(
            feature = "luts",
            feature = "proof",
            feature = "copies",
            feature = "film",
            feature = "intake",
            feature = "immich",
            feature = "masks",
            feature = "depth",
            feature = "devices",
            feature = "video"
        )))]
        assert!(MODULES.is_empty(), "the core build answers an empty list");
        let out = with_modules(serde_json::json!({ "gpu": true, "adapter": null }), MODULES);
        assert_eq!(out["gpu"], true);
        assert_eq!(out["modules"], serde_json::json!(MODULES));
        let out = with_modules(serde_json::json!({ "gpu": false }), &["luts"]);
        assert_eq!(out["modules"], serde_json::json!(["luts"]));
    }

    /// Every field of an edit has a default, so a versioned save would also parse as a (default) bare edit if
    /// the two were tried the other way round — and quietly save nothing.
    #[test]
    fn a_versioned_save_is_never_read_as_a_bare_edit() {
        let mut edit = EditParams::default();
        edit.exposure.ev = 0.7;
        let versioned = serde_json::json!({ "edit": edit, "base": "original", "checkpoint": true, "session": "tab" });
        let SaveBody::Versioned(s) = serde_json::from_value(versioned).unwrap() else {
            panic!("read as bare")
        };
        assert_eq!(
            (
                s.edit.exposure.ev,
                s.base.as_str(),
                s.checkpoint,
                s.session.as_deref()
            ),
            (0.7, "original", true, Some("tab"))
        );

        let SaveBody::Bare(e) =
            serde_json::from_value(serde_json::to_value(&edit).unwrap()).unwrap()
        else {
            panic!("read as versioned")
        };
        assert_eq!(e, edit, "a client from before history still saves");
    }

    /// A photo's virtual copies outlive a build without the `copies` module: the photo's own saves keep them,
    /// and its edit state still lists them.
    #[test]
    fn a_photos_copies_are_kept_by_its_own_saves() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let original = dir.join("DSC_1.NEF");
        std::fs::write(&original, b"raw").unwrap();
        let roots = std::slice::from_ref(&dir);
        tonality_xmp::update(&original, roots, |d| {
            d.set_edit(&EditParams::default(), "aaaa")?;
            d.add_copy("Mono", None).map(|_| ())
        })
        .unwrap();
        let mut edit = EditParams::default();
        edit.exposure.ev = 0.7;
        tonality_xmp::update(&original, roots, |d| {
            let base = d.history().head;
            let c = Commit {
                edit: &edit,
                base: &base,
                checkpoint: false,
                session: None,
                user: None,
                by: None,
                resolves: None,
            };
            d.commit_to(None, &c, "aaaa").map(|_| ())
        })
        .unwrap();
        let doc = SidecarDoc::load(&original).unwrap();
        let state =
            EditState::of(&doc, "aaaa", None, tonality_xmp::WriteAccess::Ok, false).unwrap();
        assert_eq!(state.edit.exposure.ev, 0.7);
        assert_eq!(state.copies.len(), 1);
        assert_eq!(state.copies[0].name, "Mono");
    }

    /// A sidecar saved for other bytes says so, whatever the hex's case; the file's own doesn't, and neither
    /// does a photo with no sidecar yet.
    #[test]
    fn a_sidecar_saved_for_another_file_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let original = dir.join("DSC_1.NEF");
        std::fs::write(&original, b"raw").unwrap();
        tonality_xmp::update(&original, std::slice::from_ref(&dir), |d| {
            d.set_edit(&EditParams::default(), "aaaa")
        })
        .unwrap();
        let doc = SidecarDoc::load(&original).unwrap();
        assert_eq!(
            EditState::of(&doc, "bbbb", None, tonality_xmp::WriteAccess::Ok, false)
                .unwrap()
                .saved_for
                .as_deref(),
            Some("aaaa")
        );
        assert_eq!(
            EditState::of(&doc, "AAAA", None, tonality_xmp::WriteAccess::Ok, false)
                .unwrap()
                .saved_for,
            None
        );
        let other = dir.join("DSC_2.NEF");
        std::fs::write(&other, b"raw2").unwrap();
        assert_eq!(
            EditState::of(
                &SidecarDoc::load(&other).unwrap(),
                "bbbb",
                None,
                tonality_xmp::WriteAccess::Ok,
                false
            )
            .unwrap()
            .saved_for,
            None
        );
    }
}
