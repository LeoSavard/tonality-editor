// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Devices (module `devices`, docs/DEVICES.md): the phone app, paired with this server, asking it for the work a
//! phone does poorly. Someone who can already use the editor makes a pairing code (Settings → Devices); the phone
//! trades it for a token of its own, and sends that token from then on. Every route a device calls is under one
//! prefix, [`PREFIX`], which a login proxy can let through: [`layer`] checks the token there before anything else
//! runs, and runs the request as the person who paired the device. Only the token's SHA-256 is kept, so a copy of
//! the state directory holds no working token.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    Extension, Json,
    extract::{ConnectInfo, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{App, person, store::random_hex};

/// Every route a device calls is under this prefix, and no other route is.
pub const PREFIX: &str = "/api/device/";
/// The one device route that takes no token: a pairing code for one.
pub const PAIR: &str = "/api/device/pair";
/// How long a pairing code works.
const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
/// Failed attempts from one address before it waits, the time they are counted over, and the wait.
const FAILURES: usize = 10;
const FAILURE_WINDOW: Duration = Duration::from_secs(10 * 60);
const BLOCKED_FOR: Duration = Duration::from_secs(60 * 60);
/// A device's `lastUsed` is written at most this often.
const USE_RESOLUTION: Duration = Duration::from_secs(60);

/// The state store's kinds: devices by id, tokens by their hash, pairing codes by theirs.
pub(crate) const DEVICES: &str = "devices";
const TOKENS: &str = "device-tokens";
const PAIRINGS: &str = "device-pairings";

/// `[devices]` in the configuration.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct DevicesConfig {
    /// The address a phone reaches this server at, as a pairing code carries it (`https://photos.example.com`).
    /// Unset: the address the editor's page was loaded from.
    pub public_url: Option<String>,
    /// The largest upload, in megabytes.
    pub upload_limit: u64,
    /// What one device's uploads may take together, in megabytes. Past it, the oldest go.
    pub device_limit: u64,
    /// Days an upload is kept after its last use, and a footage upload left unfinished.
    pub keep_days: u64,
    /// The videos folder (docs/DEVICES.md, "Footage"): takes a phone records arrive here, filed by day and take, for
    /// Tonalité NLE's server to read. Unset: no footage is taken.
    pub videos: Option<std::path::PathBuf>,
    /// Where in the videos folder a day's takes go: a storage template, as a root's `template` is written, of which
    /// the folders before `{{filename}}` are used (the take's own folder goes there). `{{y}}/{{MM}}.{{MMMM}}/…` files
    /// takes beside a library's own videos.
    pub videos_template: String,
    /// The language `{{MMMM}}` and `{{MMM}}` are written in (`en`, `fr`), as a root's `month_locale`.
    pub videos_month_locale: String,
    /// The largest file of footage, in gigabytes: a 20-minute take of the open gate's mosaic is about 60.
    pub footage_limit: u64,
    /// Gigabytes the videos folder's disk keeps free: a file that would leave less is refused before it is sent.
    pub videos_reserve: u64,
    /// Gigabytes the phone's footage may take in the videos folder, its takes' folders counted whole (with what is
    /// developed there); 0 for no allowance but the disk's. Needed where the folder is a Docker volume of its own,
    /// which has no size of its own to stop at.
    pub videos_quota: u64,
    /// Footage in Immich (module `immich`; docs/DEVICES.md, "Footage in Immich"): a video a phone brought in from its
    /// Photos or Files, and the films developed here from its takes, go into the person's Immich library rather than
    /// the videos folder; a take's mosaic and sidecars stay in its folder. Off unless set, here or in Settings →
    /// Devices.
    pub videos_in_immich: bool,
}

impl Default for DevicesConfig {
    fn default() -> Self {
        Self {
            public_url: None,
            upload_limit: 512,
            device_limit: 8 << 10,
            keep_days: 7,
            videos: None,
            videos_template: "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into(),
            videos_month_locale: "en".into(),
            footage_limit: 256,
            videos_reserve: 20,
            videos_quota: 0,
            videos_in_immich: false,
        }
    }
}

/// The module's state in memory: failed attempts by address, and when each device was last recorded as used.
#[derive(Default)]
pub struct Devices {
    failures: Mutex<HashMap<String, Vec<Instant>>>,
    blocked: Mutex<HashMap<String, Instant>>,
    used: Mutex<HashMap<String, Instant>>,
    /// Held while a pairing code is traded, so a code is used once even when two requests carry it.
    pairing: tokio::sync::Mutex<()>,
    /// The challenges a device's claims are waiting to answer (`device_assets`), by device and key: the nonce, and
    /// when it was made.
    pub(crate) claims: Mutex<HashMap<String, (String, Instant)>>,
    /// Held while an upload is filed in the cache and recorded, and while the sweep decides what goes, so it never
    /// takes a file whose record is still to come.
    pub(crate) uploads: tokio::sync::Mutex<()>,
}

impl Devices {
    /// Makes the module's folders in the state directory.
    pub fn new(state_dir: &std::path::Path) -> anyhow::Result<Self> {
        for kind in [DEVICES, TOKENS, PAIRINGS, crate::footage::FOOTAGE] {
            std::fs::create_dir_all(state_dir.join(kind))?;
        }
        Ok(Self::default())
    }

    fn is_blocked(&self, addr: &str) -> bool {
        let mut blocked = self.blocked.lock().unwrap();
        match blocked.get(addr) {
            Some(since) if since.elapsed() < BLOCKED_FOR => true,
            Some(_) => {
                blocked.remove(addr);
                false
            }
            None => false,
        }
    }

    /// A bad token or pairing code from `addr`. Logged without what was sent.
    fn failed(&self, addr: &str) {
        let mut failures = self.failures.lock().unwrap();
        let list = failures.entry(addr.to_string()).or_default();
        list.retain(|t| t.elapsed() < FAILURE_WINDOW);
        list.push(Instant::now());
        if list.len() >= FAILURES {
            failures.remove(addr);
            self.blocked
                .lock()
                .unwrap()
                .insert(addr.to_string(), Instant::now());
            tracing::warn!("devices: {addr} failed {FAILURES} times; refused for an hour");
        } else {
            tracing::info!("devices: a bad token or pairing code from {addr}");
        }
    }

    /// Whether `id`'s last use is due to be written.
    fn due(&self, id: &str) -> bool {
        let mut used = self.used.lock().unwrap();
        match used.get(id) {
            Some(t) if t.elapsed() < USE_RESOLUTION => false,
            _ => {
                used.insert(id.to_string(), Instant::now());
                true
            }
        }
    }
}

/// Whose a device is: the person who made its pairing code, as much of them as running a request as them needs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Owner {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    email: String,
    /// Their Immich API key, sealed as a session keeps it (module `immich`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_key_sealed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    storage_label: Option<String>,
}

impl Owner {
    /// Whoever is asking.
    fn current(app: &App) -> Self {
        #[cfg(feature = "immich")]
        if let (Some(p), Some(s)) = (person::current(), app.signin.as_ref()) {
            return Self {
                api_key_sealed: Some(s.seal_key(&p.api_key)),
                id: p.id,
                name: p.name,
                email: p.email,
                storage_label: p.storage_label,
            };
        }
        let _ = app;
        Self {
            id: person::LOCAL.into(),
            ..Self::default()
        }
    }

    /// The person a device's requests run as: `Ok(None)` for the core's one person, an error when the owner can't
    /// be restored (sign-in turned on or off since the device was paired).
    fn person(&self, app: &App) -> Result<Option<person::Person>, ()> {
        #[cfg(feature = "immich")]
        if let Some(s) = app.signin.as_ref() {
            let sealed = self.api_key_sealed.as_ref().ok_or(())?;
            return Ok(Some(person::Person {
                id: self.id.clone(),
                name: self.name.clone(),
                email: self.email.clone(),
                api_key: s.open_key(sealed).ok_or(())?,
                storage_label: self.storage_label.clone(),
                // A device changes no server setting.
                admin: false,
            }));
        }
        let _ = app;
        if self.id == person::LOCAL {
            Ok(None)
        } else {
            Err(())
        }
    }
}

/// A paired device, as kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub paired_at: String,
    #[serde(default)]
    pub last_used: Option<String>,
    /// What it may do: `helper` (docs/DEVICES.md, "Two modes"), and `library` where its person allowed it to open
    /// this server's photos and films (`LIBRARY`).
    pub grants: Vec<String>,
    owner: Owner,
    /// Its token's SHA-256, so revoking it finds the token's record.
    token_hash: String,
    /// The photos it has shown it holds, by uploading them or answering a claim (`device_assets`): the only keys its
    /// helper routes answer for.
    #[serde(default)]
    pub held: Vec<Held>,
}

/// A photo a device has proved it holds (docs/DEVICES.md, "Proving it has the photo").
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// The original's SHA-1, the asset key.
    pub key: String,
    /// Uploaded by this device, its copy kept in the cache; else claimed, the server's own copy answering for it.
    pub uploaded: bool,
    /// The upload's size in bytes, what counts against `[devices] device_limit`; 0 for a claim.
    pub size: u64,
    /// When it was last used, in seconds since 1970: it goes `[devices] keep_days` after.
    pub used: u64,
}

/// Change a device's record, unless it was removed meanwhile: then the record written back is deleted again, as
/// [`layer`] does. The device as it then is.
pub(crate) async fn change(
    app: &App,
    device: &Device,
    f: impl FnOnce(&mut Device),
) -> Option<Device> {
    let mut gone = false;
    let r = app
        .store
        .update(DEVICES, &device.id, |found: Option<Device>| match found {
            Some(mut d) => {
                f(&mut d);
                d
            }
            None => {
                gone = true;
                device.clone()
            }
        })
        .await;
    if gone {
        app.store.delete(DEVICES, &device.id).await;
        return None;
    }
    r.inspect_err(|e| tracing::warn!("devices: keeping {}: {e:#}", device.id))
        .ok()
}

/// A device as Settings → Devices shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listed<'a> {
    id: &'a str,
    name: &'a str,
    paired_at: &'a str,
    last_used: Option<&'a str>,
    grants: &'a [String],
}

#[derive(Serialize, Deserialize)]
struct TokenRecord {
    device: String,
}

#[derive(Serialize, Deserialize)]
struct Pairing {
    /// Seconds since 1970.
    made: u64,
    owner: Owner,
    /// The device paired with it may open the library at once (`LIBRARY`): a code made on the Send footage page for
    /// a computer to send from, which sending needs.
    #[serde(default)]
    library: bool,
}

/// Who is asking, for counting failures, put on the request by [`layer`].
#[derive(Clone)]
pub struct Client(String);

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn peer(req: &Request) -> Option<SocketAddr> {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0)
}

/// Whether a connection from `ip` is a proxy in front of this server, whose forwarding headers count: one on this
/// machine or its private network. A connection from anywhere else came straight from the internet.
fn from_proxy(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local(),
    }
}

/// The connection's address, when it came straight from the internet; `None` when a proxy (or a test) sent it.
fn direct(req: &Request) -> Option<IpAddr> {
    peer(req)
        .map(|a| a.ip().to_canonical())
        .filter(|ip| !from_proxy(*ip))
}

/// The address failures are counted against: the connection's, unless it came through a proxy in front, and then
/// the one that proxy saw (the last `X-Forwarded-For` entry, the one it added).
fn client(req: &Request) -> String {
    if let Some(ip) = direct(req) {
        return ip.to_string();
    }
    req.headers()
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty())
        .or_else(|| peer(req).map(|a| a.ip().to_canonical().to_string()))
        .unwrap_or_else(|| "unknown".into())
}

/// Whether the request came over HTTPS, as the proxy in front reports it. This server speaks plain HTTP itself, so
/// a connection straight from the internet never did; with no proxy saying so, only one from this machine passes.
fn over_https(req: &Request) -> bool {
    if direct(req).is_some() {
        return false;
    }
    let headers = req.headers();
    if let Some(proto) = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
    {
        return proto.split(',').next().map(str::trim) == Some("https");
    }
    if let Some(forwarded) = headers.get(header::FORWARDED).and_then(|v| v.to_str().ok()) {
        return forwarded
            .split([';', ','])
            .any(|part| part.trim().eq_ignore_ascii_case("proto=https"));
    }
    peer(req).is_some_and(|a| a.ip().to_canonical().is_loopback())
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// The Send footage tool's files (`send_tool`), served under the prefix without a token.
#[cfg(feature = "video")]
fn tool_file(path: &str) -> bool {
    crate::send_tool::open(path)
}

#[cfg(not(feature = "video"))]
fn tool_file(_path: &str) -> bool {
    false
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        "This device isn't paired with this server, or was removed. Pair it again from Settings → Devices.",
    )
        .into_response()
}

/// The device a token belongs to.
async fn device_for(app: &App, token: &str) -> Option<Device> {
    let hash = sha256_hex(token);
    let rec: TokenRecord = app.store.get(TOKENS, &hash).await?;
    let device: Device = app.store.get(DEVICES, &rec.device).await?;
    (device.token_hash == hash).then_some(device)
}

/// Every request under [`PREFIX`]: refused unless it came over HTTPS and from an address that hasn't failed too
/// often; then, except for pairing itself, refused without a paired device's token, before any handler runs. A
/// request with a token runs as the person who paired its device. Nothing else admits a request here: not a
/// session cookie (the sign-in layer leaves the prefix alone) and not being on loopback.
pub async fn layer(State(app): State<Arc<App>>, mut req: Request, next: Next) -> Response {
    if !req.uri().path().starts_with(PREFIX) {
        return next.run(req).await;
    }
    let addr = client(&req);
    if app.devices.is_blocked(&addr) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "Too many failed attempts from this address. Try again in an hour.",
        )
            .into_response();
    }
    if !over_https(&req) {
        return (
            StatusCode::FORBIDDEN,
            "Devices connect over HTTPS only. Put this server behind HTTPS (INSTALL.md, \"Using it from other devices\").",
        )
            .into_response();
    }
    req.extensions_mut().insert(Client(addr.clone()));
    if req.uri().path() == PAIR || tool_file(req.uri().path()) {
        return next.run(req).await;
    }
    let found = match bearer(req.headers()) {
        Some(token) => device_for(&app, token).await,
        None => None,
    };
    let Some(device) = found else {
        app.devices.failed(&addr);
        return unauthorized();
    };
    let Ok(person) = device.owner.person(&app) else {
        return unauthorized();
    };
    if app.devices.due(&device.id) {
        // Removed meanwhile: the record written back is deleted again.
        let mut removed = false;
        let r = app
            .store
            .update(DEVICES, &device.id, |found: Option<Device>| {
                let mut d = found.unwrap_or_else(|| {
                    removed = true;
                    device.clone()
                });
                d.last_used = Some(tonality_xmp::utc_now());
                d
            })
            .await;
        if removed {
            app.store.delete(DEVICES, &device.id).await;
            return unauthorized();
        }
        if let Err(e) = r {
            tracing::warn!("devices: recording {}'s use: {e:#}", device.id);
        }
    }
    req.extensions_mut().insert(device);
    match person {
        Some(p) => person::run_as(p, next.run(req)).await,
        None => next.run(req).await,
    }
}

// ---------------------------------------------------------------------------------------------- the editor's side

/// A pairing code, and how the phone reaches this server with it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingCode {
    code: String,
    /// The address the phone will use.
    server: String,
    /// What the QR code holds: opens the phone app at its pairing screen.
    link: String,
    /// The QR code, as an SVG.
    qr: String,
    expires_in: u64,
    /// For a computer: the line its Terminal runs to install the Send footage tool and pair with this code
    /// (`send_tool`); absent without module `video`.
    #[serde(skip_serializing_if = "Option::is_none")]
    install: Option<String>,
}

/// The address a phone reaches this server at: `[devices] public_url`, else the one this request came to.
pub(crate) fn server_url(app: &App, headers: &HeaderMap) -> String {
    if let Some(url) = &app.config.devices.public_url {
        return url.trim_end_matches('/').to_string();
    }
    let get = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
    let proto = get("x-forwarded-proto")
        .and_then(|p| p.split(',').next())
        .map_or("http", str::trim);
    let host = get("x-forwarded-host")
        .or_else(|| get(header::HOST.as_str()))
        .unwrap_or("localhost");
    format!("{proto}://{host}")
}

/// RFC 3986's unreserved characters kept, everything else percent-encoded.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// `text` as a QR code, an SVG of black modules on white with the standard four-module margin.
fn qr_svg(text: &str) -> String {
    use qrcodegen::{QrCode, QrCodeEcc};
    let Ok(qr) = QrCode::encode_text(text, QrCodeEcc::Medium) else {
        return String::new();
    };
    let border = 4;
    let size = qr.size() + 2 * border;
    let mut path = String::new();
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                path += &format!("M{},{}h1v1h-1z", x + border, y + border);
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    )
}

/// What a pairing code is asked for: `{ library? }`, or no body for a phone's.
#[derive(Default, Deserialize)]
struct PairingAsk {
    /// The device paired with it may open the library at once: a computer set up on the Send footage page.
    #[serde(default)]
    library: bool,
}

/// `POST /api/devices/pairings [{ library? }]` — a code to pair a phone or a computer with, for whoever is asking. It
/// works once, for ten minutes. With `library`, the device it pairs may open the library (and so send footage) at
/// once, as if its person had allowed it in Settings → Devices.
pub async fn make_pairing(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let ask: PairingAsk = if body.iter().all(u8::is_ascii_whitespace) {
        PairingAsk::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(a) => a,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    format!("That isn't a pairing request: {e}"),
                )
                    .into_response();
            }
        }
    };
    app.store.sweep(PAIRINGS, CODE_LIFE).await;
    let code = random_hex(16);
    let pairing = Pairing {
        made: now_secs(),
        owner: Owner::current(&app),
        library: ask.library,
    };
    if let Err(e) = app.store.put(PAIRINGS, &sha256_hex(&code), &pairing).await {
        if crate::disk_full(&e) {
            return crate::internal(e);
        }
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Couldn't keep the pairing code: {e:#}"),
        )
            .into_response();
    }
    let server = server_url(&app, &headers);
    let link = format!("tonalite://pair?server={}&code={code}", encode(&server));
    #[cfg(feature = "video")]
    let install = Some(crate::send_tool::install_line(&server, &code));
    #[cfg(not(feature = "video"))]
    let install = None;
    Json(PairingCode {
        qr: qr_svg(&link),
        code,
        server,
        link,
        expires_in: CODE_LIFE.as_secs(),
        install,
    })
    .into_response()
}

/// Every paired device, of every person.
pub(crate) fn all(app: &App) -> Vec<Device> {
    std::fs::read_dir(app.store.dir.join(DEVICES))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect()
}

/// `GET /api/devices` — the devices whoever is asking has paired, the latest first.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    let me = person::id();
    let mut mine: Vec<Device> = all(&app).into_iter().filter(|d| d.owner.id == me).collect();
    mine.sort_by(|a, b| b.paired_at.cmp(&a.paired_at));
    let listed: Vec<Listed> = mine
        .iter()
        .map(|d| Listed {
            id: &d.id,
            name: &d.name,
            paired_at: &d.paired_at,
            last_used: d.last_used.as_deref(),
            grants: &d.grants,
        })
        .collect();
    Json(listed).into_response()
}

/// The grant that lets a device browse and edit this server's photos and films, as its person does in the browser
/// (docs/DEVICES.md, "Library mode"): `/api/device/library/…`. Off until its person allows it in Settings → Devices.
pub const LIBRARY: &str = "library";

#[derive(Deserialize)]
pub struct GrantsBody {
    library: bool,
}

/// `PUT /api/devices/{id}/grants { library }` — whether a device of whoever is asking may open this server's
/// library. Answered with the device as listed.
pub async fn set_grants(
    State(app): State<Arc<App>>,
    Path(id): Path<String>,
    Json(body): Json<GrantsBody>,
) -> Response {
    let me = person::id();
    let device = match app.store.get::<Device>(DEVICES, &id).await {
        Some(d) if d.owner.id == me => d,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    // Removed meanwhile: the record written back is deleted again, as `layer` does.
    let mut gone = false;
    let updated = app
        .store
        .update(DEVICES, &id, |found: Option<Device>| {
            let mut d = found.unwrap_or_else(|| {
                gone = true;
                device.clone()
            });
            d.grants.retain(|g| g != LIBRARY);
            if body.library {
                d.grants.push(LIBRARY.into());
            }
            d
        })
        .await;
    if gone {
        app.store.delete(DEVICES, &id).await;
        return StatusCode::NOT_FOUND.into_response();
    }
    match updated {
        Ok(d) => {
            tracing::info!(
                "devices: {} ({}) may {}open the library",
                d.name,
                d.id,
                if body.library { "" } else { "no longer " }
            );
            Json(Listed {
                id: &d.id,
                name: &d.name,
                paired_at: &d.paired_at,
                last_used: d.last_used.as_deref(),
                grants: &d.grants,
            })
            .into_response()
        }
        Err(e) => crate::internal(e),
    }
}

/// Every route under `/api/device/library/`: refused (`403`) unless the device holds `LIBRARY`. Runs inside
/// [`layer`], which has checked the token and runs the request as the device's person.
pub async fn library_gate(req: Request, next: Next) -> Response {
    let allowed = req
        .extensions()
        .get::<Device>()
        .is_some_and(|d| d.grants.iter().any(|g| g == LIBRARY));
    if !allowed {
        return (
            StatusCode::FORBIDDEN,
            "This device may not open the server's library. Allow it in the server's Settings → Devices.",
        )
            .into_response();
    }
    next.run(req).await
}

/// Whether device `id` is still paired and may open the library: asked again while a long answer (the event stream)
/// stays open, so a device removed or closed out stops hearing.
pub(crate) async fn library_open(app: &App, id: &str) -> bool {
    app.store
        .get::<Device>(DEVICES, id)
        .await
        .is_some_and(|d| d.grants.iter().any(|g| g == LIBRARY))
}

/// `DELETE /api/devices/{id}` — a device of whoever is asking removed: its token stops working at once.
pub async fn revoke(State(app): State<Arc<App>>, Path(id): Path<String>) -> Response {
    let Some(device) = app.store.get::<Device>(DEVICES, &id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if device.owner.id != person::id() {
        return StatusCode::NOT_FOUND.into_response();
    }
    remove(&app, &device).await;
    StatusCode::NO_CONTENT.into_response()
}

/// A device removed: its token, its record, and its uploads no other device holds.
async fn remove(app: &App, device: &Device) {
    app.store.delete(TOKENS, &device.token_hash).await;
    app.store.delete(DEVICES, &device.id).await;
    app.devices.used.lock().unwrap().remove(&device.id);
    crate::device_assets::sweep(app).await;
    tracing::info!("devices: removed {} ({})", device.name, device.id);
}

// ---------------------------------------------------------------------------------------------- the device's side

#[derive(Deserialize)]
pub struct PairBody {
    code: String,
    /// What the phone calls itself ("Léo's iPhone"), shown in Settings → Devices.
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paired {
    device_id: String,
    /// Shown once: only its hash is kept.
    token: String,
}

/// A device's name as shown: one line, at most 64 characters.
fn device_name(name: &str) -> String {
    let one_line: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    match one_line.trim() {
        "" => "A device".into(),
        n => n.into(),
    }
}

/// `POST /api/device/pair` — a pairing code traded for a token. The code goes whether or not it worked.
pub async fn pair(
    State(app): State<Arc<App>>,
    Extension(Client(addr)): Extension<Client>,
    Json(body): Json<PairBody>,
) -> Response {
    let hash = sha256_hex(body.code.trim());
    let pairing = {
        let _held = app.devices.pairing.lock().await;
        let found: Option<Pairing> = app.store.get(PAIRINGS, &hash).await;
        app.store.delete(PAIRINGS, &hash).await;
        found
    };
    let Some(pairing) =
        pairing.filter(|p| now_secs().saturating_sub(p.made) <= CODE_LIFE.as_secs())
    else {
        app.devices.failed(&addr);
        return (
            StatusCode::UNAUTHORIZED,
            "That pairing code doesn't work: it was used, or it is more than ten minutes old. Make a new one in Settings → Devices.",
        )
            .into_response();
    };
    let token = random_hex(32);
    let device = Device {
        id: random_hex(8),
        name: device_name(&body.name),
        paired_at: tonality_xmp::utc_now(),
        last_used: None,
        grants: if pairing.library {
            vec!["helper".into(), LIBRARY.into()]
        } else {
            vec!["helper".into()]
        },
        owner: pairing.owner,
        token_hash: sha256_hex(&token),
        held: Vec::new(),
    };
    let saved = async {
        app.store.put(DEVICES, &device.id, &device).await?;
        app.store
            .put(
                TOKENS,
                &device.token_hash,
                &TokenRecord {
                    device: device.id.clone(),
                },
            )
            .await
    };
    if let Err(e) = saved.await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Couldn't keep the device: {e:#}"),
        )
            .into_response();
    }
    tracing::info!("devices: paired {} ({})", device.name, device.id);
    Json(Paired {
        device_id: device.id,
        token,
    })
    .into_response()
}

/// `DELETE /api/device/self` — the device asking, unpaired on the phone: its token stops working here too.
pub async fn forget(State(app): State<Arc<App>>, Extension(device): Extension<Device>) -> Response {
    remove(&app, &device).await;
    StatusCode::NO_CONTENT.into_response()
}

/// `GET /api/device/capabilities` — what this server offers the device asking: its modules, its limits, and what
/// the device may do, so the app offers only what will work.
pub async fn capabilities(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
) -> Response {
    let c = &app.config.devices;
    Json(serde_json::json!({
        "server": "tonality",
        "version": env!("CARGO_PKG_VERSION"),
        "build": crate::build(),
        "modules": crate::MODULES,
        "device": { "id": device.id, "name": device.name, "grants": device.grants },
        "limits": {
            "upload": c.upload_limit << 20,
            "device": c.device_limit << 20,
            "keepDays": c.keep_days,
        },
        "footage": crate::footage::capabilities(&app).await,
        // Where each kind goes on this server (`GET /api/device/storage`), and the settings' revision.
        "storage": crate::storage::capabilities(&app),
        // The phone's video work this server takes (module `video`); absent without it.
        "video": video_capabilities(&app),
        // The event stream, in library mode: where it is and the kinds this build sends (`timeline` needs module
        // `video-editor`).
        "events": crate::events::capabilities(crate::events::DEVICE_PATH),
        // A photo's model masks for the phone (module `masks`): `assets` the claims, uploads and masks under
        // `/api/device/assets/{key}`; absent without it.
        "masks": masks_capabilities(),
        // Library mode's routes beyond the browser's (`originals`), under the `library` grant: a photo's own file
        // (`…/assets/{key}/original`) and what LibRaw unpacked of it (`…/assets/{key}/mosaic`, docs/DEVICES.md).
        "library": { "originals": true, "mosaic": true },
        // The phone's panoramas (modules `video` with this one, `panoramas`): `receive` a package sent through
        // `/api/device/push`, `merge` whether this server merges it; absent without them.
        "panoramas": panoramas_capabilities(&app).await,
    }))
    .into_response()
}

#[cfg(feature = "video")]
fn video_capabilities(app: &App) -> serde_json::Value {
    crate::video::device::capabilities(app)
}

#[cfg(not(feature = "video"))]
fn video_capabilities(_app: &App) -> serde_json::Value {
    serde_json::Value::Null
}

#[cfg(feature = "video")]
async fn panoramas_capabilities(app: &App) -> serde_json::Value {
    crate::panoramas::capabilities(app).await
}

#[cfg(not(feature = "video"))]
async fn panoramas_capabilities(_app: &App) -> serde_json::Value {
    serde_json::Value::Null
}

#[cfg(feature = "masks")]
fn masks_capabilities() -> serde_json::Value {
    serde_json::json!({ "assets": true })
}

#[cfg(not(feature = "masks"))]
fn masks_capabilities() -> serde_json::Value {
    serde_json::Value::Null
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use axum::{Router, body::Body, routing::get};
    use tower::ServiceExt;

    fn app(dir: &std::path::Path) -> Arc<App> {
        let mut config = crate::config::Config::default();
        config.server.state_dir = dir.to_path_buf();
        App::new(config).unwrap()
    }

    /// The module's routes and its layer, as `router` mounts them, with a route outside the prefix.
    fn routes(app: &Arc<App>) -> Router {
        Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route("/api/devices", get(list))
            .route("/api/devices/{id}", axum::routing::delete(revoke))
            .route(PAIR, axum::routing::post(pair))
            .route("/api/device/capabilities", get(capabilities))
            .route("/api/device/self", axum::routing::delete(forget))
            .route("/api/devices/{id}/grants", axum::routing::put(set_grants))
            .merge(crate::device_library())
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone())
    }

    /// A film the phone sends joins the video library as soon as it is filed: its key answers at once, before its
    /// folder is opened or a scan reaches it.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn a_film_sent_is_known_at_once() {
        use crate::footage;
        let tmp = tempfile::tempdir().unwrap();
        let film = tmp.path().join("made.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x90:rate=10:duration=1",
            ])
            .args(["-c:v", "libsvtav1", "-preset", "12"])
            .arg(&film)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let bytes = std::fs::read(&film).unwrap();
        let key = tonality_video::media::key(&film).unwrap();
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route(PAIR, axum::routing::post(pair))
            .route(
                "/api/device/footage/uploads",
                axum::routing::post(footage::start),
            )
            .route(
                "/api/device/footage/uploads/{id}",
                axum::routing::patch(footage::append),
            )
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let code = code(&routes).await;
        let token = json(paired(&routes, &code).await).await["token"]
            .as_str()
            .unwrap()
            .to_string();
        let new = serde_json::json!({
            "take": "imported", "name": "made.mp4", "size": bytes.len(),
            "sha256": hex::encode(Sha256::digest(&bytes)), "day": "2026-12-16",
        });
        let v = json(
            routes
                .clone()
                .oneshot(request(
                    "POST",
                    "/api/device/footage/uploads",
                    Some(&token),
                    Some(new),
                ))
                .await
                .unwrap(),
        )
        .await;
        let id = v["id"].as_str().unwrap().to_string();
        let resp = routes
            .clone()
            .oneshot(piece(&id, &token, 0, &bytes))
            .await
            .unwrap();
        assert_eq!(json(resp).await["done"], true);
        let mut known = None;
        for _ in 0..100 {
            known = app.video.get(&key);
            if known.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let clip = known.expect("known by its key once filed");
        assert_eq!(clip.name, "made.mp4");
    }

    /// A picture brought in from the phone (an overlay's) is filed as the imported videos are, in the day's
    /// `imported` folder, and found by its key at once.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_picture_brought_in_is_filed_as_imports_are_and_found_by_its_key() {
        picture_brought_in_is_found_by_its_key("picture-1.jpg").await;
    }

    /// A RAW brought in as a picture (an iPhone's ProRAW DNG, or a camera's RAW the photos open) is recorded by its
    /// key as a JPEG is, so an overlay naming it finds it.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_raw_brought_in_is_recorded_by_its_key() {
        for name in ["IMG_0001.DNG", "DSC_0001.nef", "IMG_0002.CR3"] {
            picture_brought_in_is_found_by_its_key(name).await;
        }
    }

    /// A picture called `name`, sent by a phone paired here as an import, filed in the day's `imported` folder and
    /// found by its key once filed; a key never sent finds nothing.
    #[cfg(feature = "video-editor")]
    async fn picture_brought_in_is_found_by_its_key(name: &str) {
        use crate::footage;
        let tmp = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..50_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let key = {
            let p = tmp.path().join("p.bin");
            std::fs::write(&p, &bytes).unwrap();
            tonality_video::media::key(&p).unwrap()
        };
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        config.devices.videos_template = "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into();
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route(PAIR, axum::routing::post(pair))
            .route(
                "/api/device/footage/uploads",
                axum::routing::post(footage::start),
            )
            .route(
                "/api/device/footage/uploads/{id}",
                axum::routing::patch(footage::append),
            )
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let code = code(&routes).await;
        let token = json(paired(&routes, &code).await).await["token"]
            .as_str()
            .unwrap()
            .to_string();
        let new = serde_json::json!({
            "take": "imported", "name": name, "size": bytes.len(),
            "sha256": hex::encode(Sha256::digest(&bytes)), "day": "2026-12-16",
        });
        let v = json(
            routes
                .clone()
                .oneshot(request(
                    "POST",
                    "/api/device/footage/uploads",
                    Some(&token),
                    Some(new),
                ))
                .await
                .unwrap(),
        )
        .await;
        let id = v["id"].as_str().unwrap().to_string();
        let v = json(
            routes
                .clone()
                .oneshot(piece(&id, &token, 0, &bytes))
                .await
                .unwrap(),
        )
        .await;
        let filed = format!("2026/2026-12-16/imported/{name}");
        assert_eq!(v["path"], filed.as_str());
        let mut found = None;
        for _ in 0..100 {
            found = footage::picture(&app, &key).await;
            if found.is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(found, Some(videos.join(&filed)), "{name}");
        assert!(footage::picture(&app, &"0".repeat(40)).await.is_none());
    }

    /// Send footage from a device (the phone's panoramas) files into the library: only with the library open to it.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn pushing_is_the_librarys() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        );
        let asks = [
            ("POST", "/api/device/push/plan"),
            ("POST", "/api/device/push/uploads"),
            ("GET", "/api/device/push/uploads/nothing"),
            ("PATCH", "/api/device/push/uploads/nothing"),
            ("DELETE", "/api/device/push/uploads/nothing"),
        ];
        // Without a token, or with one no device holds: refused before anything else (from another address, which
        // these failures send waiting for an hour).
        for (method, uri) in &asks {
            for t in [None, Some("0".repeat(64))] {
                let mut r = request(method, uri, t.as_deref(), Some(serde_json::json!({})));
                r.headers_mut()
                    .insert("x-forwarded-for", "198.51.100.9".parse().unwrap());
                let resp = routes.clone().oneshot(r).await.unwrap();
                assert_eq!(
                    resp.status(),
                    StatusCode::UNAUTHORIZED,
                    "{method} {uri} with token {t:?}"
                );
            }
        }
        for (method, uri) in &asks {
            let resp = routes
                .clone()
                .oneshot(request(
                    method,
                    uri,
                    Some(&token),
                    Some(serde_json::json!({})),
                ))
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::FORBIDDEN,
                "{method} {uri} before the library is open"
            );
        }
        let open = request(
            "PUT",
            &format!("/api/devices/{id}/grants"),
            None,
            Some(serde_json::json!({ "library": true })),
        );
        routes.clone().oneshot(open).await.unwrap();
        for (method, uri) in &asks {
            let resp = routes
                .clone()
                .oneshot(request(
                    method,
                    uri,
                    Some(&token),
                    Some(serde_json::json!({})),
                ))
                .await
                .unwrap();
            assert_ne!(
                resp.status(),
                StatusCode::FORBIDDEN,
                "{method} {uri} once the library is open"
            );
        }
    }

    /// A computer set up on the Send footage page (a code made with `library`) may send footage as soon as it is
    /// paired; a phone's code still pairs a device that may not, until its person allows it.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn a_computer_set_up_to_send_may_send_at_once() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let resp = routes
            .clone()
            .oneshot(request(
                "POST",
                "/api/devices/pairings",
                None,
                Some(serde_json::json!({ "library": true })),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let made = json(resp).await;
        let computer = made["code"].as_str().unwrap();
        assert_eq!(
            made["install"],
            serde_json::json!(format!(
                "curl -fsSL https://localhost{} | sh -s -- {computer}",
                crate::send_tool::INSTALL_PATH
            ))
        );
        let v = json(paired(&routes, computer).await).await;
        let token = v["token"].as_str().unwrap().to_string();
        let caps = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    "/api/device/capabilities",
                    Some(&token),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            caps["device"]["grants"],
            serde_json::json!(["helper", LIBRARY])
        );
        let resp = routes
            .clone()
            .oneshot(request(
                "POST",
                "/api/device/push/plan",
                Some(&token),
                Some(serde_json::json!({ "files": [] })),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        // A phone's code: helper alone.
        let phone = code(&routes).await;
        let v = json(paired(&routes, &phone).await).await;
        let caps = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    "/api/device/capabilities",
                    v["token"].as_str(),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(caps["device"]["grants"], serde_json::json!(["helper"]));
        // Anything else is a bad request, and makes no code.
        let resp = routes
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/devices/pairings")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{ library"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    /// The Send footage tool and its installer are served under the prefix without a token, this server's address in
    /// each, and over HTTPS only, as everything there is; nothing else beside them is open.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn the_tools_files_need_no_token() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = Router::new()
            .route(crate::send_tool::SCRIPT_PATH, get(crate::send_tool::script))
            .route(
                crate::send_tool::INSTALL_PATH,
                get(crate::send_tool::install),
            )
            .route("/api/device/capabilities", get(capabilities))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        for path in [
            crate::send_tool::SCRIPT_PATH,
            crate::send_tool::INSTALL_PATH,
        ] {
            let resp = routes
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header("x-forwarded-proto", "https")
                        .header("x-forwarded-for", "203.0.113.7")
                        .header("x-forwarded-host", "photos.example.com")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{path}");
            assert!(
                resp.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .starts_with("text/x-shellscript")
            );
            let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            let text = String::from_utf8(body.to_vec()).unwrap();
            assert!(
                text.contains("\nbaked_server='https://photos.example.com'\n"),
                "{path}"
            );
            // Straight from the internet over plain HTTP: refused, as every device route is.
            let mut plain = Request::builder().uri(path).body(Body::empty()).unwrap();
            plain
                .extensions_mut()
                .insert(ConnectInfo(SocketAddr::from(([203, 0, 113, 7], 40000))));
            let resp = routes.clone().oneshot(plain).await.unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN, "{path}");
        }
        let resp = routes
            .clone()
            .oneshot(request("GET", "/api/device/send/other", None, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let resp = routes
            .clone()
            .oneshot(request("GET", "/api/device/capabilities", None, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    /// A photo's model masks are open to the phone only with the library, as the rest of it is.
    #[cfg(feature = "masks")]
    #[tokio::test]
    async fn masks_are_the_librarys() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        );
        let key = "0".repeat(40);
        let asks = [
            ("GET", format!("/api/device/library/assets/{key}/masks")),
            (
                "GET",
                format!("/api/device/library/assets/{key}/masks/subject"),
            ),
            (
                "POST",
                format!("/api/device/library/assets/{key}/masks/refine"),
            ),
            ("GET", "/api/device/library/models".to_string()),
        ];
        for (method, uri) in &asks {
            let resp = routes
                .clone()
                .oneshot(request(method, uri, Some(&token), None))
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::FORBIDDEN,
                "{method} {uri} before the library is open"
            );
        }
        let open = request(
            "PUT",
            &format!("/api/devices/{id}/grants"),
            None,
            Some(serde_json::json!({ "library": true })),
        );
        routes.clone().oneshot(open).await.unwrap();
        for (method, uri) in &asks[..3] {
            let resp = routes
                .clone()
                .oneshot(request(method, uri, Some(&token), None))
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "{method} {uri}: a photo this server doesn't know"
            );
        }
    }

    /// What an edit needs to render (`edit_info`), and the LUTs' and stocks' files it names, are open to the phone only
    /// with the library; a photo it hasn't opened is unknown to it, and a LUT or stock is named by its id alone.
    #[tokio::test]
    async fn what_an_edit_needs_is_the_librarys() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        );
        let key = "0".repeat(40);
        let mut asks = vec![
            format!("/api/device/library/assets/{key}/render"),
            format!("/api/device/library/assets/{key}/camera-profile"),
            format!("/api/device/library/assets/{key}/meta"),
        ];
        if cfg!(feature = "luts") {
            asks.push("/api/device/library/luts/0123456789abcdef/file".into());
            asks.push("/api/device/library/luts/..%2F..%2Fconfig/file".into());
        }
        if cfg!(feature = "film") {
            asks.push("/api/device/library/stocks/contract-pan-400/file".into());
            asks.push("/api/device/library/stocks/..%2Fluts/file".into());
        }
        let status = |uri: String| {
            let routes = routes.clone();
            let token = token.clone();
            async move {
                routes
                    .oneshot(request("GET", &uri, Some(&token), None))
                    .await
                    .unwrap()
                    .status()
            }
        };
        for uri in &asks {
            assert_eq!(
                status(uri.clone()).await,
                StatusCode::FORBIDDEN,
                "{uri} before the library is open"
            );
        }
        let open = request(
            "PUT",
            &format!("/api/devices/{id}/grants"),
            None,
            Some(serde_json::json!({ "library": true })),
        );
        routes.clone().oneshot(open).await.unwrap();
        for uri in &asks {
            assert_eq!(
                status(uri.clone()).await,
                StatusCode::NOT_FOUND,
                "{uri}: nothing this server has"
            );
        }
    }

    /// With the library open, the phone keeps its person's timelines on the server: one it makes is the browser's
    /// too, with its version, and a save from an older version is merged as the browser's are.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_phone_with_the_library_keeps_its_timelines_here() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        );
        let at = "/api/device/library/video/timelines";
        let made = request(
            "POST",
            at,
            Some(&token),
            Some(serde_json::json!({ "name": "Cut" })),
        );
        assert_eq!(
            routes.clone().oneshot(made).await.unwrap().status(),
            StatusCode::FORBIDDEN,
            "not before the library is open"
        );
        let open = request(
            "PUT",
            &format!("/api/devices/{id}/grants"),
            None,
            Some(serde_json::json!({ "library": true })),
        );
        routes.clone().oneshot(open).await.unwrap();
        let made = request(
            "POST",
            at,
            Some(&token),
            Some(serde_json::json!({ "name": "Cut" })),
        );
        let resp = routes.clone().oneshot(made).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let t = json(resp).await;
        let one = format!("{at}/{}", t["id"].as_str().unwrap());
        let got = json(
            routes
                .clone()
                .oneshot(request("GET", &one, Some(&token), None))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(got["timeline"]["name"], "Cut");
        assert!(got["head"].is_string());
        // The browser's list has it: the same person's timelines.
        let web = Router::new()
            .route("/api/video/timelines", get(crate::video::timelines::list))
            .with_state(app.clone());
        let listed = json(
            web.oneshot(request("GET", "/api/video/timelines", None, None))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(listed["timelines"][0]["name"], "Cut");
    }

    /// Every save records where it came from (`by`: `web` from the browser, `device:<id>` from a paired phone), and
    /// Recent says each photo's last edit from the asker's side: the device by its current name, `self` for the one
    /// asking, no name once it is removed; nothing for a photo never edited, no `by` for a save from before it was
    /// recorded.
    #[tokio::test]
    async fn recent_says_where_each_photo_was_last_edited() {
        let tmp = tempfile::tempdir().unwrap();
        let photos = tmp.path().join("photos");
        std::fs::create_dir_all(&photos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config
            .roots
            .push(crate::config::Root::new("Photos", &photos));
        let app = App::new(config).unwrap();
        let routes = routes(&app).merge(
            Router::new()
                .route(
                    "/api/assets/{key}/edit",
                    axum::routing::put(crate::put_edit),
                )
                .route("/api/recent", get(crate::recent))
                .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
                .with_state(app.clone()),
        );
        let mut phones = Vec::new();
        for name in ["Phone A", "Phone B"] {
            let c = code(&routes).await;
            let v = json(
                routes
                    .clone()
                    .oneshot(request(
                        "POST",
                        PAIR,
                        None,
                        Some(serde_json::json!({ "code": c, "name": name })),
                    ))
                    .await
                    .unwrap(),
            )
            .await;
            let (token, id) = (
                v["token"].as_str().unwrap().to_string(),
                v["deviceId"].as_str().unwrap().to_string(),
            );
            let open = request(
                "PUT",
                &format!("/api/devices/{id}/grants"),
                None,
                Some(serde_json::json!({ "library": true })),
            );
            assert_eq!(
                routes.clone().oneshot(open).await.unwrap().status(),
                StatusCode::OK
            );
            phones.push((token, id));
        }
        // Five photos: saved by phone A, by the browser, by phone B (removed later), before `by`, and never.
        let names = ["a.dng", "web.dng", "b.dng", "old.dng", "never.dng"];
        let keys: Vec<String> = (0..names.len())
            .map(|i| char::from(b'a' + i as u8).to_string().repeat(40))
            .collect();
        for (key, name) in keys.iter().zip(names) {
            let path = photos.join(name);
            std::fs::write(&path, b"raw").unwrap();
            app.store
                .put(
                    "assets",
                    key,
                    &crate::AssetRecord {
                        path,
                        file_name: name.into(),
                    },
                )
                .await
                .unwrap();
        }
        app.store
            .update("desk", &person::id(), |_: Option<crate::Desk>| {
                crate::Desk {
                    recent: keys
                        .iter()
                        .zip(names)
                        .map(|(k, n)| crate::RecentItem {
                            asset_key: k.clone(),
                            file_name: n.into(),
                            opened_at: "2026-12-24T10:00:00Z".into(),
                        })
                        .collect(),
                    settings: crate::Settings::default(),
                }
            })
            .await
            .unwrap();
        let mut edit = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
        edit["exposure"]["ev"] = serde_json::json!(0.5);
        let save = |key: &str, device: bool, token: Option<&str>| {
            let at = if device {
                format!("/api/device/library/assets/{key}/edit")
            } else {
                format!("/api/assets/{key}/edit")
            };
            request(
                "PUT",
                &at,
                token,
                Some(serde_json::json!({ "edit": edit, "base": "original", "session": "tab" })),
            )
        };
        for req in [
            save(&keys[0], true, Some(&phones[0].0)),
            save(&keys[1], false, None),
            save(&keys[2], true, Some(&phones[1].0)),
        ] {
            let resp = routes.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }
        let by = |i: usize| {
            tonality_xmp::SidecarDoc::load(&photos.join(names[i]))
                .unwrap()
                .last_edit(None)
                .unwrap()
                .by
        };
        assert_eq!(by(0), Some(format!("device:{}", phones[0].1)));
        assert_eq!(by(1).as_deref(), Some("web"));
        assert_eq!(by(2), Some(format!("device:{}", phones[1].1)));
        // A save from before `by` was kept.
        let roots = [photos.canonicalize().unwrap()];
        tonality_xmp::update(&photos.join(names[3]), &roots, |d| {
            let mut e = tonality_color::EditParams::default();
            e.exposure.ev = 0.25;
            d.commit(
                &tonality_xmp::Commit {
                    edit: &e,
                    base: "original",
                    checkpoint: false,
                    session: None,
                    user: None,
                    by: None,
                    resolves: None,
                },
                &keys[3],
            )
            .map(|_| ())
        })
        .unwrap();

        let recent = |token: Option<String>| {
            let routes = routes.clone();
            async move {
                let at = if token.is_some() {
                    "/api/device/library/recent"
                } else {
                    "/api/recent"
                };
                let resp = routes
                    .oneshot(request("GET", at, token.as_deref(), None))
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                json(resp).await
            }
        };
        let who = |v: &serde_json::Value| -> Vec<serde_json::Value> {
            v.as_array()
                .unwrap()
                .iter()
                .map(|e| {
                    e["lastEdit"]
                        .get("by")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null)
                })
                .collect()
        };
        let a = serde_json::json!({ "kind": "device", "name": "Phone A" });
        let a_self = serde_json::json!({ "kind": "device", "name": "Phone A", "self": true });
        let b = serde_json::json!({ "kind": "device", "name": "Phone B" });
        let b_self = serde_json::json!({ "kind": "device", "name": "Phone B", "self": true });
        let web = serde_json::json!({ "kind": "web" });
        let null = serde_json::Value::Null;

        let from_a = recent(Some(phones[0].0.clone())).await;
        assert_eq!(
            who(&from_a),
            [a_self, web.clone(), b.clone(), null.clone(), null.clone()]
        );
        let entries = from_a.as_array().unwrap();
        for e in &entries[..4] {
            assert!(e["lastEdit"]["at"].as_str().unwrap().ends_with('Z'), "{e}");
        }
        assert!(
            entries[3]["lastEdit"].is_object(),
            "edited, from before `by`"
        );
        assert!(entries[3]["lastEdit"].get("by").is_none());
        assert!(entries[4].get("lastEdit").is_none(), "never edited");
        assert_eq!(entries[4]["fileName"], "never.dng");
        assert_eq!(entries[0]["openedAt"], "2026-12-24T10:00:00Z");
        assert_eq!(
            who(&recent(Some(phones[1].0.clone())).await),
            [a.clone(), web.clone(), b_self, null.clone(), null.clone()]
        );
        assert_eq!(
            who(&recent(None).await),
            [a.clone(), web.clone(), b, null.clone(), null.clone()]
        );

        // Phone B removed: its save is still a device's, without a name.
        let gone = request(
            "DELETE",
            &format!("/api/devices/{}", phones[1].1),
            None,
            None,
        );
        assert_eq!(
            routes.clone().oneshot(gone).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            who(&recent(None).await),
            [
                a,
                web,
                serde_json::json!({ "kind": "device" }),
                null.clone(),
                null
            ]
        );
    }

    /// The library is closed to a device until its person opens it, and only its person can; closed again, it is
    /// refused at once.
    #[tokio::test]
    async fn the_library_is_open_to_a_device_only_when_its_person_allows_it() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap().to_string(),
            v["deviceId"].as_str().unwrap().to_string(),
        );
        let recent = || request("GET", "/api/device/library/recent", Some(&token), None);
        assert_eq!(
            routes.clone().oneshot(recent()).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        let grants = |on: bool| {
            request(
                "PUT",
                &format!("/api/devices/{id}/grants"),
                None,
                Some(serde_json::json!({ "library": on })),
            )
        };
        // Someone else can't open it.
        let someone = person::Person {
            id: "u2".into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: None,
            admin: false,
        };
        let (r2, g) = (routes.clone(), grants(true));
        let resp = person::run_as(someone, async move { r2.oneshot(g).await.unwrap() }).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            routes.clone().oneshot(recent()).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );

        let listed = json(routes.clone().oneshot(grants(true)).await.unwrap()).await;
        assert_eq!(listed["grants"], serde_json::json!(["helper", LIBRARY]));
        let resp = routes.clone().oneshot(recent()).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(json(resp).await, serde_json::json!([]));
        let caps = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    "/api/device/capabilities",
                    Some(&token),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(
            caps["device"]["grants"],
            serde_json::json!(["helper", LIBRARY])
        );
        // Twice on is still one grant; off closes it at once.
        let listed = json(routes.clone().oneshot(grants(true)).await.unwrap()).await;
        assert_eq!(listed["grants"], serde_json::json!(["helper", LIBRARY]));
        json(routes.clone().oneshot(grants(false)).await.unwrap()).await;
        assert_eq!(
            routes.clone().oneshot(recent()).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        // Still behind the token.
        let anon = request("GET", "/api/device/library/recent", None, None);
        assert_eq!(
            routes.clone().oneshot(anon).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    /// Footage into Immich: a video the phone brought in goes to its person's Immich (a stub here) rather than the
    /// videos folder, is known by its key where Immich keeps it, to that person only, and is never listed with the
    /// library's own films. A SHA-1 Immich holds is answered with its asset.
    #[cfg(all(feature = "video", feature = "immich"))]
    #[tokio::test]
    async fn an_imported_video_goes_to_its_persons_immich() {
        use crate::{footage, immich_footage};
        use std::sync::Mutex as StdMutex;
        let tmp = tempfile::tempdir().unwrap();
        let film = tmp.path().join("made.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=160x90:rate=10:duration=1")
            .args(["-c:v", "libsvtav1", "-preset", "12"])
            .arg(&film)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let bytes = std::fs::read(&film).unwrap();
        let key = tonality_video::media::key(&film).unwrap();

        // The stub: an upload is filed in its library under the person's folder; the asset says where.
        let library = tmp.path().join("immich-library");
        let uploads: Arc<StdMutex<Vec<(String, String)>>> = Arc::default();
        let stub = {
            let (library, uploads, want) = (library.clone(), uploads.clone(), bytes.clone());
            Router::new()
                .route(
                    "/api/assets",
                    axum::routing::post(
                        move |headers: axum::http::HeaderMap, body: axum::body::Bytes| {
                            let (library, uploads, want) =
                                (library.clone(), uploads.clone(), want.clone());
                            async move {
                                let key = headers["x-api-key"].to_str().unwrap().to_string();
                                assert!(body.windows(want.len()).any(|w| w == want), "the whole film");
                                let text = String::from_utf8_lossy(&body);
                                assert!(text.contains("2026-12-16T12:00:00.000Z"));
                                let mut u = uploads.lock().unwrap();
                                let status = if u.is_empty() { "created" } else { "duplicate" };
                                u.push((key, status.into()));
                                let dir = library.join("ann/2026");
                                std::fs::create_dir_all(&dir).unwrap();
                                std::fs::write(dir.join("made.mp4"), &want).unwrap();
                                Json(serde_json::json!({ "id": "asset-1", "status": status }))
                            }
                        },
                    ),
                )
                .route(
                    "/api/assets/{id}",
                    get(|axum::extract::Path(id): axum::extract::Path<String>| async move {
                        Json(serde_json::json!({
                            "id": id, "originalPath": "/data/library/ann/2026/made.mp4",
                            "originalFileName": "made.mp4",
                        }))
                    }),
                )
                .route(
                    "/api/assets/bulk-upload-check",
                    axum::routing::post(|Json(v): Json<serde_json::Value>| async move {
                        let results: Vec<_> = v["assets"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|a| {
                                if a["checksum"] == "a".repeat(40) {
                                    serde_json::json!({ "id": a["id"], "action": "reject", "reason": "duplicate", "assetId": "asset-1" })
                                } else {
                                    serde_json::json!({ "id": a["id"], "action": "accept" })
                                }
                            })
                            .collect();
                        Json(serde_json::json!({ "results": results }))
                    }),
                )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, stub).await.unwrap() });

        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        config.devices.videos_in_immich = true;
        config.immich.url = url;
        let mut internal = crate::config::Root::new("internal", &library);
        internal.immich_prefix = Some("/data/library".into());
        config.roots.push(internal);
        let app = App::new(config).unwrap();
        let s = app.signin.as_ref().unwrap();
        let rec = serde_json::json!({
            "userId": "ann", "name": "ann", "email": "", "isAdmin": false,
            "apiKeySealed": s.seal_key("key-ann"), "createdAt": "",
        });
        app.store.put("sessions", "sa", &rec).await.unwrap();
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route(PAIR, axum::routing::post(pair))
            .route(
                "/api/device/footage/uploads",
                axum::routing::post(footage::start),
            )
            .route(
                "/api/device/footage/uploads/{id}",
                get(footage::status).patch(footage::append),
            )
            .route(
                "/api/device/footage/immich/check",
                axum::routing::post(immich_footage::check),
            )
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                crate::signin::layer,
            ))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let mut pairing = request("POST", "/api/devices/pairings", None, None);
        pairing
            .headers_mut()
            .insert(header::COOKIE, "tonality_session=sa".parse().unwrap());
        let v = json(routes.clone().oneshot(pairing).await.unwrap()).await;
        let code = v["code"].as_str().unwrap().to_string();
        let token = json(paired(&routes, &code).await).await["token"]
            .as_str()
            .unwrap()
            .to_string();

        // Already in Immich, by its SHA-1: needn't be sent.
        let v = json(
            routes
                .clone()
                .oneshot(request(
                    "POST",
                    "/api/device/footage/immich/check",
                    Some(&token),
                    Some(serde_json::json!({ "sha1": ["a".repeat(40), "b".repeat(40)] })),
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(v["results"][0]["asset"], "asset-1");
        assert!(v["results"][1]["asset"].is_null());

        let new = serde_json::json!({
            "take": "imported", "name": "made.mp4", "size": bytes.len(),
            "sha256": hex::encode(Sha256::digest(&bytes)), "day": "2026-12-16",
        });
        let start = || {
            request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(new.clone()),
            )
        };
        let v = json(routes.clone().oneshot(start()).await.unwrap()).await;
        let id = v["id"].as_str().unwrap().to_string();
        let v = json(
            routes
                .clone()
                .oneshot(piece(&id, &token, 0, &bytes))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(v["done"], true);
        assert!(v["immich"]["state"] == "sending" || v["immich"]["state"] == "sent");
        let mut sent = serde_json::Value::Null;
        for _ in 0..200 {
            sent = json(
                routes
                    .clone()
                    .oneshot(request(
                        "GET",
                        &format!("/api/device/footage/uploads/{id}"),
                        Some(&token),
                        None,
                    ))
                    .await
                    .unwrap(),
            )
            .await;
            if sent["immich"]["state"] != "sending" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(sent["immich"]["state"], "sent", "{sent}");
        assert_eq!(sent["immich"]["asset"], "asset-1");
        assert_eq!(sent["immich"]["key"], key.as_str());
        assert_eq!(
            uploads.lock().unwrap().as_slice(),
            &[("key-ann".to_string(), "created".to_string())],
            "sent once, with its person's key"
        );
        // Nothing of it is left in the videos folder.
        let left: Vec<_> = walk(&videos).into_iter().filter(|p| p.is_file()).collect();
        assert!(left.is_empty(), "{left:?}");
        // Asked to send it again: nothing to send.
        let v = json(routes.clone().oneshot(start()).await.unwrap()).await;
        assert_eq!(v["done"], true);
        assert_eq!(v["immich"]["state"], "sent");

        // Its person finds it by its key, where Immich keeps it; another person doesn't; no listing shows it.
        let ann = crate::person::Person {
            id: "ann".into(),
            name: "ann".into(),
            email: String::new(),
            api_key: "key-ann".into(),
            storage_label: None,
            admin: false,
        };
        let bob = crate::person::Person {
            id: "bob".into(),
            api_key: "key-bob".into(),
            ..ann.clone()
        };
        let found = crate::person::run_as(
            ann,
            immich_footage::settle(&app, &key, std::time::Duration::from_secs(5)),
        )
        .await
        .expect("ann's film, read where Immich keeps it");
        assert_eq!(
            app.video.source_path(&found),
            library.join("ann/2026/made.mp4")
        );
        assert!(app.video.is_held(&found));
        assert!(
            crate::person::run_as(bob, immich_footage::clip(&app, &key, app.video.get(&key)))
                .await
                .is_none(),
            "another person's film is not theirs to open"
        );
        assert!(app.video.list().is_empty());
        assert_eq!(app.video.query(&[], "", 0, 10).total, 0);
    }

    pub(crate) fn request(
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> Request {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", "203.0.113.7");
        if let Some(t) = token {
            r = r.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        match body {
            Some(b) => r
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => r.body(Body::empty()).unwrap(),
        }
    }

    pub(crate) async fn json(resp: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    pub(crate) async fn code(routes: &Router) -> String {
        let resp = routes
            .clone()
            .oneshot(request("POST", "/api/devices/pairings", None, None))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v = json(resp).await;
        assert!(
            v["link"]
                .as_str()
                .unwrap()
                .starts_with("tonalite://pair?server=")
        );
        assert!(v["qr"].as_str().unwrap().starts_with("<svg"));
        v["code"].as_str().unwrap().to_string()
    }

    pub(crate) async fn paired(routes: &Router, code: &str) -> Response {
        routes
            .clone()
            .oneshot(request(
                "POST",
                PAIR,
                None,
                Some(serde_json::json!({ "code": code, "name": "Test phone" })),
            ))
            .await
            .unwrap()
    }

    /// A piece of footage: `PATCH` at `offset`.
    fn piece(id: &str, token: &str, offset: u64, bytes: &[u8]) -> Request {
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/device/footage/uploads/{id}"))
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", "203.0.113.7")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(crate::footage::OFFSET, offset.to_string())
            .body(Body::from(bytes.to_vec()))
            .unwrap()
    }

    /// With an allowance, the phone's footage already here counts (its takes found by their `mosaic.json`), the
    /// phone is told what is left, and a file that would go past it is refused before it is sent.
    #[tokio::test]
    async fn footage_past_its_allowance_is_refused() {
        use crate::footage;
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        let earlier = videos.join("2026/2026-12-01/run-20261201-090000/take-01");
        std::fs::create_dir_all(&earlier).unwrap();
        std::fs::write(earlier.join("mosaic.json"), "{}").unwrap();
        // Two gigabytes, sparse: counted as the phone's, taking no room.
        std::fs::File::create(earlier.join("mosaic.mosaic"))
            .unwrap()
            .set_len(2 << 30)
            .unwrap();
        // A film of the library's own, not a take: not counted.
        std::fs::write(videos.join("2026/clip.mov"), vec![0u8; 1000]).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        config.devices.videos_quota = 3;
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route(PAIR, axum::routing::post(pair))
            .route("/api/device/capabilities", get(capabilities))
            .route(
                "/api/device/footage/uploads",
                axum::routing::post(footage::start),
            )
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let code = code(&routes).await;
        let token = json(paired(&routes, &code).await).await["token"]
            .as_str()
            .unwrap()
            .to_string();
        let caps = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    "/api/device/capabilities",
                    Some(&token),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        let space = &caps["footage"]["space"];
        assert_eq!(space["quota"], 3u64 << 30);
        assert_eq!(
            space["used"],
            (2u64 << 30) + 2,
            "the take whole, and nothing else"
        );
        assert_eq!(space["left"], (1u64 << 30) - 2);

        let upload = |size: u64| {
            request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(serde_json::json!({
                    "take": "run-20261215-100000/take-01", "name": "mosaic.mosaic", "size": size,
                    "sha256": "0".repeat(64), "day": "2026-12-15",
                })),
            )
        };
        let resp = routes.clone().oneshot(upload(2 << 30)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::INSUFFICIENT_STORAGE);
        let why = String::from_utf8(
            axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(why.contains("Settings → Devices"), "{why}");
        let resp = routes.clone().oneshot(upload(1000)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED, "what fits is taken");
        // Two started together count together: the first is still to come when the second asks.
        let another = |name: &str| {
            request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(serde_json::json!({
                    "take": "run-20261215-110000/take-01", "name": name, "size": 600u64 << 20,
                    "sha256": "1".repeat(64), "day": "2026-12-15",
                })),
            )
        };
        let resp = routes.clone().oneshot(another("a.mosaic")).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let resp = routes.clone().oneshot(another("b.mosaic")).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::INSUFFICIENT_STORAGE,
            "the first one's 600 MB still to come"
        );

        // Raised in Settings → Devices: over the configuration's, and the larger file fits; taken back, the
        // configuration's again.
        let settings = Router::new()
            .route(
                "/api/devices/footage",
                get(footage::footage_space).put(footage::set_allowance),
            )
            .with_state(app.clone());
        let set = |gb: serde_json::Value| {
            request(
                "PUT",
                "/api/devices/footage",
                None,
                Some(serde_json::json!({ "quotaGb": gb })),
            )
        };
        let v = json(settings.clone().oneshot(set(10.into())).await.unwrap()).await;
        assert_eq!(
            (
                &v["quotaGb"],
                &v["setHere"],
                &v["configGb"],
                &v["mayChange"]
            ),
            (&10.into(), &true.into(), &3.into(), &true.into())
        );
        assert_eq!(v["quota"], 10u64 << 30);
        let resp = routes.clone().oneshot(upload(2 << 30)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let v = json(
            settings
                .clone()
                .oneshot(set(serde_json::Value::Null))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!((&v["quotaGb"], &v["setHere"]), (&3.into(), &false.into()));
    }

    /// With sign-in, only an Immich administrator changes the allowance; anyone signed in sees it.
    #[cfg(feature = "immich")]
    #[tokio::test]
    async fn only_the_administrator_sets_the_footage_allowance() {
        use crate::footage;
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.immich.url = "http://127.0.0.1:9".into();
        config.devices.videos = Some(videos);
        let app = App::new(config).unwrap();
        let settings = Router::new()
            .route(
                "/api/devices/footage",
                get(footage::footage_space).put(footage::set_allowance),
            )
            .with_state(app.clone());
        let person = |admin: bool| person::Person {
            id: "u1".into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: None,
            admin,
        };
        let put = || {
            request(
                "PUT",
                "/api/devices/footage",
                None,
                Some(serde_json::json!({ "quotaGb": 50 })),
            )
        };
        let r = settings.clone();
        let resp = person::run_as(
            person(false),
            async move { r.oneshot(put()).await.unwrap() },
        )
        .await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let r = settings.clone();
        let v = person::run_as(person(false), async move {
            json(
                r.oneshot(request("GET", "/api/devices/footage", None, None))
                    .await
                    .unwrap(),
            )
            .await
        })
        .await;
        assert_eq!((&v["mayChange"], &v["quotaGb"]), (&false.into(), &0.into()));
        let r = settings.clone();
        let resp =
            person::run_as(person(true), async move { r.oneshot(put()).await.unwrap() }).await;
        assert_eq!(json(resp).await["quotaGb"], 50);
    }

    #[tokio::test]
    async fn footage_arrives_in_pieces_resumes_and_is_filed_by_day_and_take() {
        use crate::footage;
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route(PAIR, axum::routing::post(pair))
            .route("/api/device/capabilities", get(capabilities))
            .route(
                "/api/device/footage/uploads",
                axum::routing::post(footage::start),
            )
            .route(
                "/api/device/footage/uploads/{id}",
                get(footage::status)
                    .patch(footage::append)
                    .delete(footage::cancel),
            )
            .route("/api/device/footage/take", get(footage::take))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let code = code(&routes).await;
        let token = json(paired(&routes, &code).await).await["token"]
            .as_str()
            .unwrap()
            .to_string();
        let caps = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    "/api/device/capabilities",
                    Some(&token),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(caps["footage"]["videos"], true);
        assert_eq!(
            caps["footage"]["space"]["quota"], 0,
            "no allowance but the disk's"
        );
        assert!(caps["footage"]["space"]["left"].as_u64().unwrap() > 0);

        let file: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sha = hex::encode(Sha256::digest(&file));
        let take = "run-20261212-114726-camera-60-mosaic-400/take-01";
        let new = serde_json::json!({ "take": take, "name": "mosaic.mov", "size": file.len(), "sha256": sha, "day": "2026-12-12" });
        let resp = routes
            .clone()
            .oneshot(request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(new.clone()),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
        let v = json(resp).await;
        let id = v["id"].as_str().unwrap().to_string();
        assert_eq!(v["offset"], 0);

        // A first piece, then one at the wrong offset (refused, with where the file stands).
        let resp = routes
            .clone()
            .oneshot(piece(&id, &token, 0, &file[..40_000]))
            .await
            .unwrap();
        assert_eq!(json(resp).await["offset"], 40_000);
        let resp = routes
            .clone()
            .oneshot(piece(&id, &token, 10, &file[10..20]))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CONFLICT);
        assert_eq!(json(resp).await["offset"], 40_000);

        // Asked again (the phone was closed): the same upload, where it stopped.
        let resp = routes
            .clone()
            .oneshot(request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(new.clone()),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v = json(resp).await;
        assert_eq!(
            (v["id"].as_str().unwrap(), v["offset"].as_u64().unwrap()),
            (id.as_str(), 40_000)
        );

        // The rest: checked and filed.
        let resp = routes
            .clone()
            .oneshot(piece(&id, &token, 40_000, &file[40_000..]))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let v = json(resp).await;
        assert_eq!(v["done"], true);
        assert_eq!(v["path"], format!("2026/2026-12-12/{take}/mosaic.mov"));
        let filed = videos.join("2026/2026-12-12").join(take).join("mosaic.mov");
        assert_eq!(std::fs::read(&filed).unwrap(), file);
        assert_eq!(
            std::fs::read_dir(videos.join(".incoming")).unwrap().count(),
            0
        );

        // Filed: nothing more to send, and the take lists it.
        let v = json(
            routes
                .clone()
                .oneshot(request(
                    "POST",
                    "/api/device/footage/uploads",
                    Some(&token),
                    Some(new),
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(v["done"], true);
        let v = json(
            routes
                .clone()
                .oneshot(request(
                    "GET",
                    &format!("/api/device/footage/take?day=2026-12-12&take={take}"),
                    Some(&token),
                    None,
                ))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(v["files"][0]["name"], "mosaic.mov");
        assert_eq!(v["files"][0]["size"], file.len());

        // A file that does not match its hash is thrown away, never filed.
        let bad = serde_json::json!({ "take": take, "name": "frames.csv", "size": 10, "sha256": "0".repeat(64), "day": "2026-12-12" });
        let id = json(
            routes
                .clone()
                .oneshot(request(
                    "POST",
                    "/api/device/footage/uploads",
                    Some(&token),
                    Some(bad),
                ))
                .await
                .unwrap(),
        )
        .await["id"]
            .as_str()
            .unwrap()
            .to_string();
        let resp = routes
            .clone()
            .oneshot(piece(&id, &token, 0, b"0123456789"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            !videos
                .join("2026/2026-12-12")
                .join(take)
                .join("frames.csv")
                .exists()
        );
        assert_eq!(
            std::fs::read_dir(videos.join(".incoming")).unwrap().count(),
            0
        );

        // Names that would leave the folder are refused; so is a request without a token.
        let escape = serde_json::json!({ "take": "../etc", "name": "x", "size": 1, "sha256": "0".repeat(64), "day": "2026-12-12" });
        let resp = routes
            .clone()
            .oneshot(request(
                "POST",
                "/api/device/footage/uploads",
                Some(&token),
                Some(escape),
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let resp = routes
            .clone()
            .oneshot(piece(&id, "nope", 0, b"x"))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_code_pairs_once_and_only_the_token_s_hash_is_kept() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let resp = paired(&routes, &code).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let token = json(resp).await["token"].as_str().unwrap().to_string();
        assert_eq!(token.len(), 64);
        // Used once.
        assert_eq!(
            paired(&routes, &code).await.status(),
            StatusCode::UNAUTHORIZED
        );
        // Neither the token nor the code is anywhere in the state directory.
        for entry in walk(tmp.path()) {
            let text = std::fs::read_to_string(&entry).unwrap_or_default();
            assert!(
                !text.contains(&token),
                "the token is in {}",
                entry.display()
            );
            assert!(!text.contains(&code), "the code is in {}", entry.display());
        }
        // The token works.
        let resp = routes
            .clone()
            .oneshot(request(
                "GET",
                "/api/device/capabilities",
                Some(&token),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(json(resp).await["device"]["name"], "Test phone");
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = vec![];
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(walk(&e.path()));
            } else {
                out.push(e.path());
            }
        }
        out
    }

    #[tokio::test]
    async fn a_device_unpaired_on_the_phone_is_removed_here() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap(),
            v["deviceId"].as_str().unwrap(),
        );
        let forget = |t: Option<&str>| request("DELETE", "/api/device/self", t, None);
        assert_eq!(
            routes.clone().oneshot(forget(None)).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            routes
                .clone()
                .oneshot(forget(Some(token)))
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        assert!(app.store.get::<Device>(DEVICES, id).await.is_none());
        assert_eq!(
            routes
                .clone()
                .oneshot(forget(Some(token)))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn an_old_code_does_not_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let hash = sha256_hex(&code);
        let mut p: Pairing = app.store.get(PAIRINGS, &hash).await.unwrap();
        p.made -= CODE_LIFE.as_secs() + 1;
        app.store.put(PAIRINGS, &hash, &p).await.unwrap();
        assert_eq!(
            paired(&routes, &code).await.status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn the_prefix_wants_a_paired_device_s_token() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let caps = |token: Option<&str>| request("GET", "/api/device/capabilities", token, None);
        // No token, a token nobody was given.
        assert_eq!(
            routes.clone().oneshot(caps(None)).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let wrong = random_hex(32);
        assert_eq!(
            routes
                .clone()
                .oneshot(caps(Some(&wrong)))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        // A session cookie is not a token.
        let mut with_cookie = caps(None);
        with_cookie
            .headers_mut()
            .insert(header::COOKIE, "tonality_session=abc".parse().unwrap());
        assert_eq!(
            routes.clone().oneshot(with_cookie).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        // A removed device's token stops working.
        let code = code(&routes).await;
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap(),
            v["deviceId"].as_str().unwrap(),
        );
        assert_eq!(
            routes
                .clone()
                .oneshot(caps(Some(token)))
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );
        let listed = json(
            routes
                .clone()
                .oneshot(request("GET", "/api/devices", None, None))
                .await
                .unwrap(),
        )
        .await;
        assert_eq!(listed[0]["id"], id);
        assert!(listed[0].get("tokenHash").is_none() && listed[0].get("owner").is_none());
        let gone = routes
            .clone()
            .oneshot(request("DELETE", &format!("/api/devices/{id}"), None, None))
            .await
            .unwrap();
        assert_eq!(gone.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            routes
                .clone()
                .oneshot(caps(Some(token)))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn a_device_runs_as_its_person_and_another_person_cannot_remove_it() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let code = code(&routes).await;
        let id = json(paired(&routes, &code).await).await["deviceId"]
            .as_str()
            .unwrap()
            .to_string();
        let someone = person::Person {
            id: "u2".into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: None,
            admin: false,
        };
        let routes2 = routes.clone();
        let path = format!("/api/devices/{id}");
        let resp = person::run_as(someone, async move {
            routes2
                .oneshot(request("DELETE", &path, None, None))
                .await
                .unwrap()
        })
        .await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert!(app.store.get::<Device>(DEVICES, &id).await.is_some());
    }

    #[tokio::test]
    async fn plain_http_is_refused_and_failures_are_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let routes = routes(&app);
        let mut plain = request("GET", "/api/device/capabilities", None, None);
        plain
            .headers_mut()
            .insert("x-forwarded-proto", "http".parse().unwrap());
        assert_eq!(
            routes.clone().oneshot(plain).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        for _ in 0..FAILURES {
            let r = request("GET", "/api/device/capabilities", Some("nope"), None);
            assert_eq!(
                routes.clone().oneshot(r).await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        // Blocked now, even with a code that would work.
        let code = code(&routes).await;
        assert_eq!(
            paired(&routes, &code).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn outside_the_prefix_the_layer_does_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path());
        let resp = routes(&app)
            .oneshot(
                Request::builder()
                    .uri("/api/devices")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }

    /// With Immich sign-in: a device runs as the person who paired it, whoever's cookie comes along; a cookie alone
    /// never gets in under the prefix; and another person neither sees nor removes it.
    #[cfg(feature = "immich")]
    #[tokio::test]
    async fn with_sign_in_a_device_is_its_person_s_and_a_cookie_is_not_a_token() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        config.immich.url = "http://127.0.0.1:9".into();
        let app = App::new(config).unwrap();
        let s = app.signin.as_ref().unwrap();
        for (sid, user) in [("sa", "ann"), ("sb", "bob")] {
            let rec = serde_json::json!({
                "userId": user, "name": user, "email": "", "isAdmin": false,
                "apiKeySealed": s.seal_key(&format!("key-{user}")), "createdAt": "",
            });
            app.store.put("sessions", sid, &rec).await.unwrap();
        }
        let whoami = || async {
            format!(
                "{}:{}",
                person::id(),
                person::current().map(|p| p.api_key).unwrap_or_default()
            )
        };
        let routes = Router::new()
            .route("/api/devices/pairings", axum::routing::post(make_pairing))
            .route("/api/devices", get(list))
            .route("/api/devices/{id}", axum::routing::delete(revoke))
            .route(PAIR, axum::routing::post(pair))
            .route("/api/device/whoami", get(whoami))
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                crate::signin::layer,
            ))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let as_ = |sid: &str, mut r: Request| {
            r.headers_mut().insert(
                header::COOKIE,
                format!("tonality_session={sid}").parse().unwrap(),
            );
            r
        };
        let made = routes
            .clone()
            .oneshot(as_(
                "sa",
                request("POST", "/api/devices/pairings", None, None),
            ))
            .await
            .unwrap();
        let code = json(made).await["code"].as_str().unwrap().to_string();
        let v = json(paired(&routes, &code).await).await;
        let (token, id) = (
            v["token"].as_str().unwrap(),
            v["deviceId"].as_str().unwrap(),
        );
        let body = |r: Response| async move {
            let b = axum::body::to_bytes(r.into_body(), 1 << 16).await.unwrap();
            String::from_utf8(b.to_vec()).unwrap()
        };
        // Ann's, with Ann's key, even with Bob's cookie along.
        let r = routes
            .clone()
            .oneshot(as_(
                "sb",
                request("GET", "/api/device/whoami", Some(token), None),
            ))
            .await
            .unwrap();
        assert_eq!(body(r).await, "ann:key-ann");
        // Ann's cookie without the token.
        let r = routes
            .clone()
            .oneshot(as_("sa", request("GET", "/api/device/whoami", None, None)))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
        // Bob sees none and removes none; Ann sees hers.
        let r = routes
            .clone()
            .oneshot(as_("sb", request("GET", "/api/devices", None, None)))
            .await
            .unwrap();
        assert_eq!(json(r).await, serde_json::json!([]));
        let path = format!("/api/devices/{id}");
        let r = routes
            .clone()
            .oneshot(as_("sb", request("DELETE", &path, None, None)))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        let r = routes
            .clone()
            .oneshot(as_("sa", request("GET", "/api/devices", None, None)))
            .await
            .unwrap();
        assert_eq!(json(r).await[0]["id"], id);
        // Without a session, the editor's side asks to sign in.
        let r = routes
            .clone()
            .oneshot(request("POST", "/api/devices/pairings", None, None))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[test]
    fn a_device_s_name_is_one_short_line() {
        assert_eq!(device_name("Léo's\niPhone"), "Léo'siPhone");
        assert_eq!(device_name("   "), "A device");
        assert_eq!(device_name(&"x".repeat(100)).len(), 64);
    }
}
