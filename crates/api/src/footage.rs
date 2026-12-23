// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Footage from a paired device (module `devices`, docs/DEVICES.md, "Footage"): the takes a phone records (Tonalité
//! NLE's camera), sent into the videos folder, `[devices] videos`, filed by day and take:
//! `<videos>/<the day's folders>/<take>/<file>`. The day's folders are `[devices] videos_template`, a storage template
//! as a root's (`{{y}}/{{y}}-{{MM}}-{{dd}}` unless set; `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}` files takes beside a
//! library's own videos). With module `video`, the folder is read as footage, and a take's mosaic is developed there
//! (docs/VIDEO.md, "A take's develop").
//!
//! A take can be tens of gigabytes, sent over a phone's connection that comes and goes, so each file is uploaded in
//! pieces that pick up where the last one stopped: `POST` says what is coming (its take, name, size, SHA-256 and
//! day) and answers how much of it is already here; each `PATCH` appends at that offset; the last piece checks the
//! whole file's SHA-256 and moves it into place. A file whose hash does not match is thrown away, never filed. Until
//! then it waits in `<videos>/.incoming/`, on the same filesystem as its place, so filing it is a rename.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::App;
use crate::devices::{Device, DevicesConfig};

/// The state store's kind: uploads under way, by id.
pub const FOOTAGE: &str = "device-footage";
/// Where a file waits while it arrives, inside the videos folder.
pub(crate) const INCOMING: &str = ".incoming";
/// The header saying where a piece starts, and where the file stands.
pub const OFFSET: &str = "upload-offset";
/// The piece size the phone is told to send: small enough to lose little when the connection drops.
pub(crate) const PIECE: u64 = 64 << 20;

/// The store's kind for the take folders footage was filed in (one record, `all`): what the allowance counts.
const TAKES: &str = "device-takes";
/// The allowance as set in Settings → Devices (kind and id): over `[devices] videos_quota` while there is one.
const ALLOWANCE: (&str, &str) = ("device-settings", "footage");

/// The phone footage's allowance set here, in gigabytes.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Allowance {
    quota_gb: u64,
}

/// The allowance in force, in gigabytes (0: none but the disk's), and whether it was set here rather than in the
/// configuration.
async fn allowance(app: &App) -> (u64, bool) {
    match app.store.get::<Allowance>(ALLOWANCE.0, ALLOWANCE.1).await {
        Some(a) => (a.quota_gb, true),
        None => (app.config.devices.videos_quota, false),
    }
}

/// How long the bytes the takes hold are taken as known before they are counted again.
const RECOUNT: Duration = Duration::from_secs(60);

/// The take folders footage was filed in, within the videos folder.
#[derive(Default, Serialize, Deserialize)]
struct Takes {
    dirs: Vec<String>,
}

/// The uploads under way and their sizes, by id: what they will still take counts toward the allowance before it is
/// written, so two started together can't both fit in room there is for one.
pub(crate) static OPEN: LazyLock<Mutex<std::collections::HashMap<String, (PathBuf, u64)>>> =
    LazyLock::new(Default::default);

/// Held while an upload is checked against the allowance and counted among the open ones.
pub(crate) static ADMITTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What the uploads under way other than `except` will still write.
pub(crate) fn still_to_come(except: &str) -> u64 {
    OPEN.lock()
        .unwrap()
        .iter()
        .filter(|(id, _)| id.as_str() != except)
        // Its part gone (swept, unfinished past `keep_days`): no longer under way.
        .filter_map(|(_, (part, size))| {
            Some(size.saturating_sub(std::fs::metadata(part).ok()?.len()))
        })
        .sum()
}

/// Held while a file that arrived is given its place and moved there (`move_new`, Send footage's filing).
#[cfg(feature = "video")]
pub(crate) static FILING: Mutex<()> = Mutex::new(());

/// `part` moved to `place` (its folder made), never over a file there: `AlreadyExists` where one is. The check and
/// the move are two steps, so two imports of one name finishing together both found the place free, and the later
/// rename replaced the earlier film while both were answered as filed (the stress test: 2 rounds in 10). They are
/// one step here, under `FILING`.
#[cfg(feature = "video")]
pub(crate) fn move_new(part: &FsPath, place: &FsPath) -> std::io::Result<()> {
    if let Some(dir) = place.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _filing = FILING.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::symlink_metadata(place).is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(part, place)
}

/// An upload no longer under way: filed, thrown away or given up.
pub(crate) fn closed(id: &str) {
    OPEN.lock().unwrap().remove(id);
}

/// The bytes the phone's footage holds, when last counted, by videos folder.
pub(crate) static USED: LazyLock<
    Mutex<std::collections::HashMap<PathBuf, (std::time::Instant, u64)>>,
> = LazyLock::new(Default::default);

/// Uploads being written to now, by id: a second piece for the same file waits its turn by being refused.
static WRITING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// An upload under way, as kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Upload {
    id: String,
    device: String,
    day: String,
    take: String,
    name: String,
    size: u64,
    sha256: String,
    /// Sent on to Immich rather than filed (`immich_footage`): where that stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    immich: Option<Sent>,
}

/// A file sent on to the person's Immich: being sent, sent (its asset and its clip's key), or failed (why; asked
/// about again, it is tried again).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed: Option<String>,
}

impl Sent {
    fn standing(&self) -> serde_json::Value {
        let state = if self.asset.is_some() {
            "sent"
        } else if self.failed.is_some() {
            "failed"
        } else {
            "sending"
        };
        json!({ "state": state, "asset": self.asset, "key": self.key, "message": self.failed })
    }
}

impl Upload {
    fn part(&self, videos: &FsPath) -> PathBuf {
        videos.join(INCOMING).join(format!("{}.part", self.id))
    }

    /// The whole file, checked, while it is sent on to Immich.
    #[cfg(all(feature = "immich", feature = "video"))]
    fn staged(&self, videos: &FsPath) -> PathBuf {
        videos.join(INCOMING).join(format!("{}.send", self.id))
    }

    /// A video brought in from the phone's Photos or Files rather than recorded as a take (take `imported/…`).
    #[cfg(all(feature = "immich", feature = "video"))]
    fn imported(&self) -> bool {
        self.take == "imported" || self.take.starts_with("imported/")
    }

    /// Whether it goes to Immich where footage does: a video brought in, or a film developed from a take (the
    /// phone's `developed.mov`), never a take's mosaic or its sidecars, and never a sound brought in (a recorder's
    /// file: Immich keeps films and pictures; it is filed in the videos folder, as a browser's import of one is; the
    /// owner, 2026-12-23).
    #[cfg(all(feature = "immich", feature = "video"))]
    fn for_immich(&self) -> bool {
        (self.imported() && !tonality_video::library::is_sound(&self.name))
            || (self.name.starts_with("developed") && tonality_video::library::is_film(&self.name))
    }

    fn place(&self, c: &DevicesConfig, videos: &FsPath) -> Option<PathBuf> {
        place(c, videos, &self.day, &self.take).map(|p| p.join(&self.name))
    }

    /// Where it is filed, within the videos folder.
    fn relative(&self, c: &DevicesConfig) -> String {
        self.place(c, FsPath::new(""))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// The folder a take is filed in: the day's folders, as `[devices] videos_template` writes them, then the take's own.
/// `None` for a day that is not a date, or a template whose folders would leave the videos folder.
pub(crate) fn place(c: &DevicesConfig, videos: &FsPath, day: &str, take: &str) -> Option<PathBuf> {
    day_dir(c, videos, day).map(|d| d.join(take))
}

/// The day's folders in the videos folder, as `[devices] videos_template` writes them: where a camera's clips sent
/// from a browser go (`push`), and the folder a take's own is made in. `None` as `place`.
pub(crate) fn day_dir(c: &DevicesConfig, videos: &FsPath, day: &str) -> Option<PathBuf> {
    let date = tonality_template::parse_capture_date(day)?;
    let dir = tonality_template::render_dir(&c.videos_template, date, &c.videos_month_locale);
    let dir = FsPath::new(&dir);
    dir.components()
        .all(|p| matches!(p, std::path::Component::Normal(_)))
        .then(|| videos.join(dir))
}

fn bad_template() -> Response {
    tracing::warn!("footage: [devices] videos_template leaves the videos folder");
    refuse(
        StatusCode::INTERNAL_SERVER_ERROR,
        "The videos folder's template ([devices] videos_template) leads outside it.",
    )
}

/// `POST /api/device/footage/uploads`: a file about to be sent.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewUpload {
    /// The take's folder, as the phone names it: up to four segments (`run-20261212-114726-camera/take-01`).
    pub take: String,
    /// The file's name in the take (`mosaic.mov`).
    pub name: String,
    pub size: u64,
    /// The whole file's SHA-256, in hex.
    pub sha256: String,
    /// The day it was recorded, where it was recorded: `yyyy-mm-dd`.
    pub day: String,
}

/// A name a folder or file may have here: letters, digits, `.`, `_`, `-`, not starting with a dot.
pub(crate) fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(crate) fn take_ok(take: &str) -> bool {
    let parts: Vec<&str> = take.split('/').collect();
    parts.len() <= 4 && parts.iter().all(|p| segment(p))
}

/// `yyyy-mm-dd`, and a day of the calendar.
pub(crate) fn day_ok(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && tonality_template::parse_capture_date(day).is_some()
}

pub(crate) fn hex_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn refuse(status: StatusCode, why: &str) -> Response {
    (status, why.to_string()).into_response()
}

/// Where a take's file is filed here (`file` empty: the take's folder), if the names are sound and there is a videos
/// folder (module `video`'s routes for the phone).
#[cfg(feature = "video")]
pub(crate) fn filed(app: &App, day: &str, take: &str, file: &str) -> Option<PathBuf> {
    let videos = videos(app)?;
    if !take_ok(take) || !day_ok(day) || !(file.is_empty() || segment(file)) {
        return None;
    }
    let dir = place(&app.config.devices, videos, day, take)?;
    Some(if file.is_empty() { dir } else { dir.join(file) })
}

/// A take's path in the videos folder, as the films of it kept in Immich are recorded by.
#[cfg(all(feature = "immich", feature = "video"))]
pub(crate) fn take_path(app: &App, day: &str, take: &str) -> Option<String> {
    let dir = filed(app, day, take, "")?;
    Some(
        dir.strip_prefix(videos(app)?)
            .ok()?
            .to_string_lossy()
            .into_owned(),
    )
}

pub(crate) fn videos(app: &App) -> Option<&FsPath> {
    app.config.devices.videos.as_deref()
}

fn no_videos() -> Response {
    refuse(
        StatusCode::NOT_FOUND,
        "This server has no videos folder ([devices] videos).",
    )
}

/// The take folders the phone's footage is in. Before the first is recorded, those already here are found once by
/// their `mosaic.json`, so footage sent before the allowance existed counts too.
async fn take_dirs(app: &App, videos: &FsPath) -> Vec<String> {
    if let Some(t) = app.store.get::<Takes>(TAKES, "all").await {
        return t.dirs;
    }
    let v = videos.to_path_buf();
    let dirs = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        find_takes(&v, &v, 0, &mut out);
        out.sort();
        out
    })
    .await
    .unwrap_or_default();
    if let Err(e) = app
        .store
        .put(TAKES, "all", &Takes { dirs: dirs.clone() })
        .await
    {
        tracing::warn!("footage: recording the takes: {e:#}");
    }
    dirs
}

/// The folders under `dir` holding a take's `mosaic.json`, hidden folders left out; a take's own aren't looked in.
fn find_takes(videos: &FsPath, dir: &FsPath, depth: usize, out: &mut Vec<String>) {
    if dir.join("mosaic.json").is_file() {
        if let Ok(rel) = dir.strip_prefix(videos) {
            out.push(rel.to_string_lossy().into_owned());
        }
        return;
    }
    if depth >= 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let hidden = e.file_name().to_string_lossy().starts_with('.');
        if !hidden && e.file_type().is_ok_and(|t| t.is_dir()) {
            find_takes(videos, &e.path(), depth + 1, out);
        }
    }
}

/// Everything under `dir`, in bytes.
fn bytes_under(dir: &FsPath) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => bytes_under(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// The bytes the phone's footage takes in the videos folder: its takes' folders, and what is arriving.
async fn used_bytes(app: &App, videos: &FsPath) -> u64 {
    if let Some((at, n)) = USED.lock().unwrap().get(videos).copied()
        && at.elapsed() < RECOUNT
    {
        return n;
    }
    let dirs = take_dirs(app, videos).await;
    let v = videos.to_path_buf();
    let n = tokio::task::spawn_blocking(move || {
        dirs.iter().map(|d| bytes_under(&v.join(d))).sum::<u64>() + bytes_under(&v.join(INCOMING))
    })
    .await
    .unwrap_or(0);
    USED.lock()
        .unwrap()
        .insert(videos.to_path_buf(), (std::time::Instant::now(), n));
    n
}

/// Where the videos folder stands: its disk's room (less what is kept free), the phone's allowance and how much of it
/// is used, and what is left to send — the lesser of the two.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    /// Bytes the disk has for footage, what `[devices] videos_reserve` keeps free taken off.
    pub free: u64,
    /// The allowance in bytes, 0 for none.
    pub quota: u64,
    /// Bytes the phone's footage takes.
    pub used: u64,
    /// Bytes that can still be sent.
    pub left: u64,
}

/// `Space` of the videos folder, if there is one.
pub async fn space(app: &App) -> Option<Space> {
    let videos = videos(app)?;
    let c = &app.config.devices;
    let free = free_bytes(videos)
        .unwrap_or(0)
        .saturating_sub(c.videos_reserve << 30);
    let quota = allowance(app).await.0 << 30;
    let used = used_bytes(app, videos).await;
    let left = if quota > 0 {
        free.min(quota.saturating_sub(used))
    } else {
        free
    };
    Some(Space {
        free,
        quota,
        used,
        left,
    })
}

/// A size as a person reads it, in GB, or in MB under a tenth of a GB: a disk nearly full said "it needs 0.0 GB, and
/// 0.0 GB is left" (the stress test's disk that fills).
pub(crate) fn gb(n: u64) -> String {
    let g = n as f64 / (1u64 << 30) as f64;
    if g < 0.1 {
        let m = n as f64 / (1u64 << 20) as f64;
        if m < 10.0 {
            format!("{m:.1} MB")
        } else {
            format!("{m:.0} MB")
        }
    } else if g < 10.0 {
        format!("{g:.1} GB")
    } else {
        format!("{g:.0} GB")
    }
}

/// `GET /api/devices/footage` — where the videos folder stands (`Space`), for the pages that show it, with the
/// allowance as set (`quotaGb`), whether it was set here rather than in the configuration (`setHere`, and the
/// configuration's, `configGb`), and whether whoever is asking may change it (`mayChange`): `{ videos: false }`
/// without a videos folder.
pub async fn footage_space(State(app): State<Arc<App>>) -> Response {
    let Some(s) = space(&app).await else {
        return Json(json!({ "videos": false })).into_response();
    };
    let (quota_gb, set_here) = allowance(&app).await;
    let mut v = serde_json::to_value(s).unwrap_or_default();
    v["videos"] = json!(true);
    v["quotaGb"] = json!(quota_gb);
    v["setHere"] = json!(set_here);
    v["configGb"] = json!(app.config.devices.videos_quota);
    v["mayChange"] = json!(crate::person::administers(&app));
    Json(v).into_response()
}

/// `PUT /api/devices/footage { quotaGb }`: the phone footage's allowance, in gigabytes (0: none but the disk's), set
/// over the configuration's; `null` goes back to the configuration's. This server's administrator's alone (an
/// Immich administrator; anyone without sign-in). Answered as `GET`.
pub async fn set_allowance(
    State(app): State<Arc<App>>,
    Json(body): Json<AllowanceBody>,
) -> Response {
    if !crate::person::administers(&app) {
        return refuse(
            StatusCode::FORBIDDEN,
            "Only this server's administrator sets how much room phone footage may take.",
        );
    }
    let done = match body.quota_gb {
        Some(quota_gb) => {
            app.store
                .put(ALLOWANCE.0, ALLOWANCE.1, &Allowance { quota_gb })
                .await
        }
        None => {
            app.store.delete(ALLOWANCE.0, ALLOWANCE.1).await;
            Ok(())
        }
    };
    if let Err(e) = done {
        return crate::internal(e);
    }
    footage_space(State(app)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowanceBody {
    quota_gb: Option<u64>,
}

/// Bytes free for this process on the videos folder's filesystem.
pub(crate) fn free_bytes(dir: &FsPath) -> Option<u64> {
    let s = rustix::fs::statvfs(dir).ok()?;
    Some(s.f_bavail.saturating_mul(s.f_frsize))
}

pub(crate) fn sha256_file(path: &FsPath) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Partial files no upload names any more, or older than `keep_days`, removed with their records.
async fn sweep(app: &App, videos: &FsPath) {
    let keep = Duration::from_secs(app.config.devices.keep_days * 86_400);
    app.store.sweep(FOOTAGE, keep).await;
    let Ok(entries) = std::fs::read_dir(videos.join(INCOMING)) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // A browser's import left by a server stopped while it arrived (an import under way is open).
        #[cfg(feature = "video-editor")]
        if let Some(id) = name.strip_suffix(".import") {
            let stale = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(3600));
            if stale && !OPEN.lock().unwrap().contains_key(id) {
                let _ = std::fs::remove_file(e.path());
            }
            continue;
        }
        // Send footage's own (`push::PART`), which it sweeps itself.
        #[cfg(feature = "video")]
        if name.ends_with(crate::push::PART) {
            continue;
        }
        let Some(id) = name
            .strip_suffix(".part")
            .or_else(|| name.strip_suffix(".send"))
        else {
            continue;
        };
        if app.store.get::<Upload>(FOOTAGE, id).await.is_none() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// What a device may see of an upload: its own only.
async fn upload_of(app: &App, device: &Device, id: &str) -> Option<Upload> {
    if !segment(id) {
        return None;
    }
    app.store
        .get::<Upload>(FOOTAGE, id)
        .await
        .filter(|u| u.device == device.id)
}

fn standing(offset: u64, size: u64, extra: serde_json::Value) -> serde_json::Value {
    let mut v = json!({ "offset": offset, "size": size, "done": offset == size && size > 0 });
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    v
}

/// `POST /api/device/footage/uploads` — a file about to be sent. Answers its upload's id and how much of it is here
/// already: 0 for a new one, more for one that was interrupted, all of it for one already filed (with the same size:
/// `done`, nothing to send).
pub async fn start(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Json(n): Json<NewUpload>,
) -> Response {
    let videos = match videos(&app) {
        Some(v) => v,
        None => return no_videos(),
    };
    if !take_ok(&n.take) || !segment(&n.name) || !day_ok(&n.day) || !hex_ok(&n.sha256) {
        return refuse(StatusCode::BAD_REQUEST, "Bad take, name, day or SHA-256.");
    }
    let limit = app.config.devices.footage_limit << 30;
    if n.size == 0 || n.size > limit {
        return refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!(
                "A file sent here is at most {} GB ([devices] footage_limit).",
                app.config.devices.footage_limit
            ),
        );
    }
    let sha256 = n.sha256.to_ascii_lowercase();
    let id = hex::encode(
        &Sha256::digest(format!(
            "{}\n{}\n{}\n{}\n{}",
            device.id, n.day, n.take, n.name, sha256
        ))[..16],
    );
    let upload = Upload {
        id: id.clone(),
        device: device.id.clone(),
        day: n.day,
        take: n.take,
        name: n.name,
        size: n.size,
        sha256,
        immich: None,
    };
    let Some(place) = upload.place(&app.config.devices, videos) else {
        return bad_template();
    };
    // Sent on to Immich already, or being sent: nothing to send again.
    if let Some(sent) = app
        .store
        .get::<Upload>(FOOTAGE, &id)
        .await
        .and_then(|u| u.immich)
    {
        return Json(standing(
            upload.size,
            upload.size,
            json!({ "id": id, "immich": sent.standing() }),
        ))
        .into_response();
    }
    // Filed already: the same size is taken as the same file (its hash was checked when it was filed).
    if let Ok(m) = std::fs::metadata(&place) {
        return if m.len() == upload.size {
            Json(standing(
                upload.size,
                upload.size,
                json!({ "id": id, "path": upload.relative(&app.config.devices) }),
            ))
            .into_response()
        } else {
            refuse(
                StatusCode::CONFLICT,
                "A different file is already filed under that take and name.",
            )
        };
    }
    sweep(&app, videos).await;
    let part = upload.part(videos);
    let offset = match app.store.get::<Upload>(FOOTAGE, &id).await {
        Some(_) => std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0),
        None => 0,
    };
    let quota = allowance(&app).await.0 << 30;
    let needed = upload.size - offset;
    let _admitting = ADMITTING.lock().await;
    if quota > 0 {
        let used = used_bytes(&app, videos).await + still_to_come(&id);
        if used.saturating_add(needed) > quota {
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                &format!(
                    "The phone's footage has used {} of the {} it may take here, and this file needs {}: free some, \
                     or raise the allowance (Settings → Devices).",
                    gb(used),
                    gb(quota),
                    gb(needed)
                ),
            );
        }
    }
    let reserve = app.config.devices.videos_reserve << 30;
    match free_bytes(videos) {
        Some(free) if free < (upload.size - offset).saturating_add(reserve) => {
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                &format!(
                    "Not enough room in the videos folder: {} GB free, {} GB needed and {} GB kept free.",
                    free >> 30,
                    (upload.size - offset) >> 30,
                    app.config.devices.videos_reserve
                ),
            );
        }
        _ => {}
    }
    if let Err(e) = std::fs::create_dir_all(videos.join(INCOMING)) {
        tracing::warn!("footage: making {}: {e}", videos.join(INCOMING).display());
        return refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The videos folder cannot be written to.",
        );
    }
    if offset == 0
        && let Err(e) = std::fs::File::create(&part)
    {
        tracing::warn!("footage: making {}: {e}", part.display());
        return refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The videos folder cannot be written to.",
        );
    }
    if let Err(e) = app.store.put(FOOTAGE, &id, &upload).await {
        tracing::warn!("footage: recording upload {id}: {e:#}");
        return refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The upload could not be recorded.",
        );
    }
    OPEN.lock()
        .unwrap()
        .insert(id.clone(), (part.clone(), upload.size));
    let status = if offset == 0 {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    (
        status,
        Json(standing(
            offset,
            upload.size,
            json!({ "id": id, "piece": PIECE }),
        )),
    )
        .into_response()
}

/// `GET /api/device/footage/uploads/{id}` — how much of an upload is here.
pub async fn status(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(id): Path<String>,
) -> Response {
    let videos = match videos(&app) {
        Some(v) => v,
        None => return no_videos(),
    };
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    if let Some(sent) = &u.immich {
        // Failed, or cut off by a restart: tried again now.
        #[cfg(all(feature = "immich", feature = "video"))]
        if sent.asset.is_none()
            && u.staged(videos).is_file()
            && !SENDING.lock().unwrap().contains(&u.id)
        {
            send_on(&app, u.clone(), videos.to_path_buf()).await;
        }
        let sent = upload_of(&app, &device, &id)
            .await
            .and_then(|u| u.immich)
            .unwrap_or_else(|| sent.clone());
        return Json(standing(
            u.size,
            u.size,
            json!({ "id": u.id, "immich": sent.standing() }),
        ))
        .into_response();
    }
    let offset = std::fs::metadata(u.part(videos))
        .map(|m| m.len())
        .unwrap_or(0);
    Json(standing(offset, u.size, json!({ "id": u.id }))).into_response()
}

/// Files being sent on to Immich now, by upload id.
#[cfg(all(feature = "immich", feature = "video"))]
static SENDING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Send upload `u`'s file, whole and checked (`Upload::staged`), on to the person's Immich in the background: a
/// video brought in under its own name, a take's film under its take's (`immich_footage::name_for_take`), recorded
/// with the take so its motion is found. Answers where it stands at once; the upload's record says how it ended, and
/// once sent the staged file is gone and the film is read where Immich keeps it.
#[cfg(all(feature = "immich", feature = "video"))]
async fn send_on(app: &Arc<App>, mut u: Upload, videos: PathBuf) -> Sent {
    let sending = Sent::default();
    u.immich = Some(sending.clone());
    if let Err(e) = app.store.put(FOOTAGE, &u.id, &u).await {
        tracing::warn!("footage: recording upload {}: {e:#}", u.id);
    }
    if !SENDING.lock().unwrap().insert(u.id.clone()) {
        return sending;
    }
    let app = app.clone();
    crate::person::spawn(async move {
        let staged = u.staged(&videos);
        let c = &app.config.devices;
        let take = u
            .place(c, FsPath::new(""))
            .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let (name, from_take) = if u.imported() {
            (u.name.clone(), None)
        } else {
            (
                crate::immich_footage::name_for_take(&take, &u.name),
                Some((take.as_str(), u.name.as_str())),
            )
        };
        // Immich reads when a video was made from the film itself; the day it was recorded stands in where it can't.
        let captured = format!("{}T12:00:00.000Z", u.day);
        let outcome = match crate::immich_footage::target(&app).await {
            Some((immich, p)) => {
                crate::immich_footage::send(&app, &immich, &p, &staged, &name, &captured, from_take)
                    .await
            }
            None => Err(anyhow::anyhow!(
                "footage no longer goes to Immich here (Settings → Devices)"
            )),
        };
        let sent = match &outcome {
            Ok((key, asset, duplicate)) => {
                tracing::info!(
                    "footage: {name} sent to Immich as {asset}{}",
                    if *duplicate {
                        ", which had it already"
                    } else {
                        ""
                    }
                );
                Sent {
                    asset: Some(asset.clone()),
                    key: Some(key.clone()),
                    failed: None,
                }
            }
            Err(e) => {
                tracing::warn!("footage: sending {name} to Immich: {e:#}");
                Sent {
                    failed: Some(format!("{e:#}")),
                    ..Sent::default()
                }
            }
        };
        u.immich = Some(sent);
        if let Err(e) = app.store.put(FOOTAGE, &u.id, &u).await {
            tracing::warn!("footage: recording upload {}: {e:#}", u.id);
        }
        if let Ok((key, _, _)) = outcome {
            let _ = std::fs::remove_file(&staged);
            SENDING.lock().unwrap().remove(&u.id);
            // Read where Immich files it, once it has: a device asking for it by its key finds it. A picture isn't a
            // clip: its key finds it through Immich when it is asked for (`picture`).
            if !is_picture(&staged.with_file_name(&u.name)) {
                crate::immich_footage::settle(&app, &key, Duration::from_secs(600)).await;
            }
        } else {
            SENDING.lock().unwrap().remove(&u.id);
        }
    });
    sending
}

/// The store's kind for pictures brought in and filed here, by their key (`tonality_video::media::key`): where each
/// is in the videos folder. A picture sent on to Immich is the person's there (`immich_footage::FILMS`).
#[cfg(feature = "video")]
const PICTURES: &str = "device-pictures";

/// A picture brought in, filed here, where it is in the videos folder.
#[cfg(feature = "video")]
#[derive(Serialize, Deserialize)]
struct Picture {
    path: String,
}

/// Whether a file is a still picture, by its name: what a phone's overlay shows (`tonality_video::overlay`). A RAW
/// the photos open (a DNG, an iPhone's ProRAW among them, or a camera's: `tonality_raw::formats::RAW_EXTENSIONS`) is
/// one too: the worker develops it as the photo editor shows it unedited.
#[cfg(feature = "video")]
pub(crate) fn is_picture(path: &FsPath) -> bool {
    tonality_raw::formats::is_raw(path)
        || path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .is_some_and(|e| {
                ["jpg", "jpeg", "heic", "heif", "png", "tif", "tiff", "webp"].contains(&e.as_str())
            })
}

/// Record a picture filed in the videos folder by its key.
#[cfg(feature = "video")]
pub(crate) async fn know_picture(app: &App, filed: &FsPath) {
    let Some(rel) = videos(app)
        .and_then(|v| filed.strip_prefix(v).ok())
        .map(|p| p.to_string_lossy().into_owned())
    else {
        return;
    };
    let at = filed.to_path_buf();
    let Ok(Ok(key)) = tokio::task::spawn_blocking(move || tonality_video::media::key(&at)).await
    else {
        return;
    };
    if let Err(e) = app.store.put(PICTURES, &key, &Picture { path: rel }).await {
        tracing::warn!("footage: recording the picture {key}: {e:#}");
    }
}

/// Where the picture `key` is, if this server has it: filed in the videos folder, or, with footage in Immich, in the
/// asking person's Immich (read where Immich keeps it).
#[cfg(feature = "video-editor")]
pub(crate) async fn picture(app: &Arc<App>, key: &str) -> Option<PathBuf> {
    if !tonality_video::media::is_key(key) {
        return None;
    }
    if let Some(p) = app.store.get::<Picture>(PICTURES, key).await
        && let Some(path) = videos(app).map(|v| v.join(&p.path))
        && path.is_file()
    {
        return Some(path);
    }
    #[cfg(feature = "immich")]
    if let Some(path) = crate::immich_footage::path_of(app, key).await {
        return Some(path);
    }
    None
}

/// A file filed at `place`: its take's folder counts toward the allowance from now on.
pub(crate) async fn counted(app: &App, videos: &FsPath, place: &FsPath) {
    if let Some(dir) = place
        .parent()
        .and_then(|d| d.strip_prefix(videos).ok())
        .map(|d| d.to_string_lossy().into_owned())
    {
        take_dirs(app, videos).await;
        let kept = app
            .store
            .update(TAKES, "all", |t: Option<Takes>| {
                let mut t = t.unwrap_or_default();
                if !t.dirs.contains(&dir) {
                    t.dirs.push(dir);
                    t.dirs.sort();
                }
                t
            })
            .await;
        if let Err(e) = kept {
            tracing::warn!("footage: recording the take: {e:#}");
        }
    }
    USED.lock().unwrap().remove(videos);
}

/// Ends writing `id` however the handler leaves.
struct Writing(String);

impl Drop for Writing {
    fn drop(&mut self) {
        WRITING.lock().unwrap().remove(&self.0);
    }
}

/// `PATCH /api/device/footage/uploads/{id}` — a piece of the file, appended at `Upload-Offset`, which must be where
/// the file stands (else `409` with where it does). A piece cut short keeps what arrived. The last piece checks the
/// whole file against its SHA-256 and files it; a mismatch throws it away (`422`), and the phone starts again.
pub async fn append(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let videos = match videos(&app) {
        Some(v) => v.to_path_buf(),
        None => return no_videos(),
    };
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    let c = &app.config.devices;
    let Some(place) = u.place(c, &videos) else {
        return bad_template();
    };
    if !WRITING.lock().unwrap().insert(id.clone()) {
        return refuse(
            StatusCode::CONFLICT,
            "A piece of this file is arriving already.",
        );
    }
    let _writing = Writing(id.clone());
    let part = u.part(&videos);
    let here = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let at = headers
        .get(OFFSET)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if at != Some(here) {
        return (
            StatusCode::CONFLICT,
            [(OFFSET, here.to_string())],
            Json(standing(here, u.size, json!({ "id": u.id }))),
        )
            .into_response();
    }
    let mut file = match tokio::fs::OpenOptions::new().append(true).open(&part).await {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("footage: opening {}: {e}", part.display());
            return refuse(
                StatusCode::NOT_FOUND,
                "The upload's file is gone; start it again.",
            );
        }
    };
    let mut written = here;
    let mut stream = body.into_data_stream();
    let mut cut_short = false;
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            cut_short = true;
            break;
        };
        if written + bytes.len() as u64 > u.size {
            drop(file);
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .open(&part)
                .and_then(|f| f.set_len(here));
            return refuse(
                StatusCode::PAYLOAD_TOO_LARGE,
                "More than the file's size was sent.",
            );
        }
        if let Err(e) = file.write_all(&bytes).await {
            tracing::warn!("footage: writing {}: {e}", part.display());
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                "The videos folder could not take the piece.",
            );
        }
        written += bytes.len() as u64;
    }
    if let Err(e) = file.flush().await {
        tracing::warn!("footage: writing {}: {e}", part.display());
    }
    drop(file);
    if cut_short || written < u.size {
        return (
            StatusCode::OK,
            [(OFFSET, written.to_string())],
            Json(standing(written, u.size, json!({ "id": u.id }))),
        )
            .into_response();
    }
    // The whole file: checked, then filed.
    let p = part.clone();
    let hash = tokio::task::spawn_blocking(move || sha256_file(&p)).await;
    let matches = matches!(&hash, Ok(Ok(h)) if *h == u.sha256);
    if !matches {
        let _ = std::fs::remove_file(&part);
        app.store.delete(FOOTAGE, &u.id).await;
        closed(&u.id);
        tracing::warn!(
            "footage: {} from {} did not match its SHA-256; thrown away",
            u.relative(c),
            device.name
        );
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "The file did not match its SHA-256 and was thrown away: send it again.",
        );
    }
    #[cfg(all(feature = "immich", feature = "video"))]
    if u.for_immich() && crate::immich_footage::target(&app).await.is_some() {
        if let Err(e) = std::fs::rename(&part, u.staged(&videos)) {
            tracing::warn!("footage: staging {}: {e}", part.display());
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The file arrived but could not be kept to send on to Immich.",
            );
        }
        closed(&u.id);
        let sent = send_on(&app, u.clone(), videos.clone()).await;
        tracing::info!(
            "footage: {} from {} arrived, for Immich ({} bytes)",
            u.relative(c),
            device.name,
            u.size
        );
        return (
            StatusCode::OK,
            [(OFFSET, u.size.to_string())],
            Json(standing(
                u.size,
                u.size,
                json!({ "id": u.id, "immich": sent.standing() }),
            )),
        )
            .into_response();
    }
    let filed = place
        .parent()
        .map(std::fs::create_dir_all)
        .unwrap_or(Ok(()))
        .and_then(|_| std::fs::rename(&part, &place));
    if let Err(e) = filed {
        tracing::warn!("footage: filing {}: {e}", place.display());
        return refuse(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The file arrived but could not be filed.",
        );
    }
    app.store.delete(FOOTAGE, &u.id).await;
    closed(&u.id);
    counted(&app, &videos, &place).await;
    // A film among them (not a take's packed mosaic or its sidecars) joins the video library at once, as a folder
    // opened reads its films, so a device asking for it by its key finds it.
    #[cfg(feature = "video")]
    if let Some(dir) = place.parent() {
        let (app2, dir, filed) = (app.clone(), dir.to_path_buf(), place.clone());
        tokio::spawn(async move {
            let films =
                tokio::task::spawn_blocking(move || tonality_video::library::films_in(&dir))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
            if films.contains(&filed) {
                crate::video::clips_of(&app2, vec![filed]).await;
            } else if is_picture(&filed) {
                // A picture brought in (an overlay's): known by its key at once, as a film is.
                know_picture(&app2, &filed).await;
            }
        });
    }
    tracing::info!(
        "footage: {} from {} filed ({} bytes)",
        u.relative(c),
        device.name,
        u.size
    );
    (
        StatusCode::OK,
        [(OFFSET, u.size.to_string())],
        Json(standing(
            u.size,
            u.size,
            json!({ "id": u.id, "path": u.relative(c) }),
        )),
    )
        .into_response()
}

/// `DELETE /api/device/footage/uploads/{id}` — an upload given up: what arrived of it is removed.
pub async fn cancel(
    State(app): State<Arc<App>>,
    Extension(device): Extension<Device>,
    Path(id): Path<String>,
) -> Response {
    let videos = match videos(&app) {
        Some(v) => v,
        None => return no_videos(),
    };
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    let _ = std::fs::remove_file(u.part(videos));
    app.store.delete(FOOTAGE, &u.id).await;
    closed(&u.id);
    StatusCode::NO_CONTENT.into_response()
}

#[derive(Deserialize)]
pub struct TakeQuery {
    pub day: String,
    pub take: String,
}

/// `GET /api/device/footage/take?day=…&take=…` — the files of a take filed here, with their sizes, so the phone
/// knows what it need not send again.
pub async fn take(
    State(app): State<Arc<App>>,
    Extension(_device): Extension<Device>,
    Query(q): Query<TakeQuery>,
) -> Response {
    let videos = match videos(&app) {
        Some(v) => v,
        None => return no_videos(),
    };
    if !take_ok(&q.take) || !day_ok(&q.day) {
        return refuse(StatusCode::BAD_REQUEST, "Bad take or day.");
    }
    let Some(dir) = place(&app.config.devices, videos, &q.day, &q.take) else {
        return bad_template();
    };
    let mut files: Vec<serde_json::Value> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    let name = e.file_name().to_string_lossy().into_owned();
                    (m.is_file() && segment(&name))
                        .then(|| json!({ "name": name, "size": m.len() }))
                })
                .collect()
        })
        .unwrap_or_default();
    // Its films kept in the person's Immich: here too, as far as the phone need know.
    #[cfg(all(feature = "immich", feature = "video"))]
    if let Some(take) = take_path(&app, &q.day, &q.take) {
        for f in crate::immich_footage::take_films(&app, &take).await {
            if !files.iter().any(|v| v["name"] == f.file.as_str()) {
                files.push(
                    json!({ "name": f.file, "size": f.size, "immich": f.asset, "key": f.key }),
                );
            }
        }
    }
    files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Json(json!({ "day": q.day, "take": q.take, "files": files })).into_response()
}

/// What `GET /api/device/capabilities` says of footage: whether there is a videos folder, the largest file, the piece
/// size to send, and the folder's `Space`, so the phone can say how much room is left before it sends.
pub async fn capabilities(app: &App) -> serde_json::Value {
    let c = &app.config.devices;
    match space(app).await {
        Some(space) => {
            // Whether a video brought in, and a take's developed film, go to the person's Immich.
            #[cfg(all(feature = "immich", feature = "video"))]
            let in_immich = crate::immich_footage::target(app).await.is_some();
            #[cfg(not(all(feature = "immich", feature = "video")))]
            let in_immich = false;
            json!({
                "videos": true, "limit": c.footage_limit << 30, "piece": PIECE, "space": space,
                "inImmich": in_immich,
            })
        }
        None => json!({ "videos": false }),
    }
}

// ---------- a film or a picture imported from a browser (module `video-editor`, the timeline page's Import from Files)

/// `POST /api/video/imports?name=…&day=…`: what a browser imports.
#[cfg(feature = "video-editor")]
#[derive(Deserialize)]
pub struct ImportQuery {
    /// The file's own name, as the browser has it; made one this server keeps (`kept_name`).
    pub name: String,
    /// The day it was taken, `yyyy-mm-dd` (the browser reads the file's date); today where absent.
    #[serde(default)]
    pub day: Option<String>,
}

/// A browser's file name as a name a file may have here (`segment`): what isn't a letter, a digit, `.`, `_` or `-`
/// made a `-`, runs of them one, none before its extension, no dot or dash in front, at most 100 bytes, its extension
/// kept.
#[cfg(feature = "video")]
pub(crate) fn kept_name(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut out = String::new();
    for c in base.chars() {
        let c = if c.is_ascii_alphanumeric() || "._-".contains(c) {
            c
        } else {
            '-'
        };
        if c == '-' && out.ends_with('-') {
            continue;
        }
        out.push(c);
    }
    let mut out = out.trim_start_matches(['.', '-']).replace("-.", ".");
    if out.len() > 100 {
        let ext = out
            .rsplit_once('.')
            .map(|(_, e)| format!(".{e}"))
            .filter(|e| e.len() <= 10)
            .unwrap_or_default();
        out = format!("{}{ext}", &out[..100 - ext.len()]);
    }
    segment(&out).then_some(out)
}

/// An import arriving: its part file, counted among the uploads under way until it is filed or thrown away.
#[cfg(feature = "video-editor")]
struct Arriving {
    id: String,
    part: PathBuf,
}

#[cfg(feature = "video-editor")]
impl Drop for Arriving {
    fn drop(&mut self) {
        closed(&self.id);
        let _ = std::fs::remove_file(&self.part);
    }
}

/// `POST /api/video/imports?name=&day=`, the file as the body (its size in `Content-Length`): a film or a picture
/// from the browser, filed as the phone's imports are (take `imported`, under the day it was taken, by its own name),
/// or sent to the person's Immich where footage goes there. Streamed to disk as it arrives, never held whole. Refused
/// with a sentence: a file this server can't read (`415`), one past `[devices] footage_limit` (`413`), one there is no
/// room for, the allowance and `[devices] videos_reserve` counted (`507`), a name already filed that day (`409`).
/// Answers `201` with `{ key, kind: "video" | "picture", name, day, path }` (`path` where it was filed here; `immich`
/// the asset where it was sent there, a film found by its key once Immich has read it).
#[cfg(feature = "video-editor")]
pub async fn import(
    State(app): State<Arc<App>>,
    Query(q): Query<ImportQuery>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let Some(videos) = videos(&app).map(FsPath::to_path_buf) else {
        return no_videos();
    };
    let Some(name) = kept_name(&q.name) else {
        return refuse(
            StatusCode::BAD_REQUEST,
            "The file has no name this server can keep: rename it and import it again.",
        );
    };
    // A sound alone (a recorder's file) is filed and read as a film is: a clip, of sound only.
    let sound = tonality_video::library::is_sound(&name);
    let film = sound || tonality_video::library::is_film(&name);
    if !film && !is_picture(FsPath::new(&name)) {
        return refuse(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            &format!(
                "{name} is not a film, a sound or a picture this server reads: import a film (.mov, .mp4, .m4v, \
                 .mts, .m2ts, .mkv), a sound (.wav, .bwf, .flac, .aif, .m4a, .mp3) or a picture (JPEG, HEIC, PNG, \
                 TIFF, WebP or a RAW)."
            ),
        );
    }
    let day = match q.day {
        Some(d) if day_ok(&d) => d,
        Some(_) => {
            return refuse(
                StatusCode::BAD_REQUEST,
                "The day isn't a date (yyyy-mm-dd).",
            );
        }
        None => tonality_xmp::utc_now()[..10].to_string(),
    };
    let Some(size) = headers
        .get(axum::http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok())
    else {
        return refuse(
            StatusCode::LENGTH_REQUIRED,
            "The file's size wasn't said (Content-Length): import it again.",
        );
    };
    let limit = app.config.devices.footage_limit << 30;
    if size == 0 || size > limit {
        return refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!(
                "A file imported here is at most {} GB ([devices] footage_limit).",
                app.config.devices.footage_limit
            ),
        );
    }
    let Some(place) = place(&app.config.devices, &videos, &day, "imported").map(|d| d.join(&name))
    else {
        return bad_template();
    };
    // A sound is kept here, in the videos folder, whatever Immich takes: Immich keeps films and pictures.
    #[cfg(feature = "immich")]
    let immich = if sound {
        None
    } else {
        crate::immich_footage::target(&app).await
    };
    #[cfg(not(feature = "immich"))]
    let immich: Option<()> = None;
    if immich.is_none() && place.exists() {
        return refuse(
            StatusCode::CONFLICT,
            &format!(
                "A file named {name} was imported on {day} already: rename this one and import it again, or use the \
                 one there."
            ),
        );
    }
    sweep(&app, &videos).await;
    let id = format!("import-{}", crate::store::random_hex(8));
    let part = videos.join(INCOMING).join(format!("{id}.import"));
    {
        let _admitting = ADMITTING.lock().await;
        let left = space(&app)
            .await
            .map_or(0, |s| s.left)
            .saturating_sub(still_to_come(&id));
        if size > left {
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                &format!(
                    "There isn't room for {name} here: it needs {}, and {} is left for footage. Free some, or raise \
                     the allowance (Settings → Devices).",
                    gb(size),
                    gb(left)
                ),
            );
        }
        if let Err(e) = std::fs::create_dir_all(videos.join(INCOMING))
            .and_then(|_| std::fs::File::create(&part).map(drop))
        {
            tracing::warn!("footage: making {}: {e}", part.display());
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The videos folder cannot be written to.",
            );
        }
        OPEN.lock()
            .unwrap()
            .insert(id.clone(), (part.clone(), size));
    }
    let arriving = Arriving {
        id: id.clone(),
        part: part.clone(),
    };
    // Streamed to the part file as it arrives.
    let mut file = match tokio::fs::OpenOptions::new().append(true).open(&part).await {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("footage: opening {}: {e}", part.display());
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The videos folder cannot be written to.",
            );
        }
    };
    let mut written = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            return refuse(
                StatusCode::BAD_REQUEST,
                "The file was cut short on its way: import it again.",
            );
        };
        written += bytes.len() as u64;
        if written > size {
            return refuse(
                StatusCode::PAYLOAD_TOO_LARGE,
                "More than the file's size was sent.",
            );
        }
        if let Err(e) = file.write_all(&bytes).await {
            tracing::warn!("footage: writing {}: {e}", part.display());
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                "The videos folder could not take the file.",
            );
        }
    }
    if let Err(e) = file.flush().await {
        tracing::warn!("footage: writing {}: {e}", part.display());
    }
    drop(file);
    if written < size {
        return refuse(
            StatusCode::BAD_REQUEST,
            "The file was cut short on its way: import it again.",
        );
    }
    let kind = if film { "video" } else { "picture" };
    // Footage in Immich: sent there under its own name, as the phone's imports are; a film is read where Immich files
    // it once it has (its key finds it then).
    #[cfg(feature = "immich")]
    if let Some((immich, person)) = immich {
        let captured = format!("{day}T12:00:00.000Z");
        return match crate::immich_footage::send(
            &app, &immich, &person, &part, &name, &captured, None,
        )
        .await
        {
            Ok((key, asset, _)) => {
                drop(arriving);
                if film {
                    let (app2, key2) = (app.clone(), key.clone());
                    crate::person::spawn(async move {
                        crate::immich_footage::settle(&app2, &key2, Duration::from_secs(600)).await;
                    });
                }
                tracing::info!(
                    "footage: {name} imported from a browser, sent to Immich as {asset}"
                );
                (
                    StatusCode::CREATED,
                    Json(json!({ "key": key, "kind": kind, "name": name, "day": day, "immich": asset })),
                )
                    .into_response()
            }
            Err(e) => {
                tracing::warn!("footage: sending {name} to Immich: {e:#}");
                refuse(
                    StatusCode::BAD_GATEWAY,
                    &format!("{name} arrived but Immich didn't take it: {e:#}"),
                )
            }
        };
    }
    // Filed here: the name checked again, another import of it having come meanwhile.
    let filed = move_new(&part, &place);
    match filed {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return refuse(
                StatusCode::CONFLICT,
                &format!(
                    "A file named {name} was imported on {day} already: rename this one and import it again."
                ),
            );
        }
        Err(e) => {
            tracing::warn!("footage: filing {}: {e}", place.display());
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The file arrived but could not be filed.",
            );
        }
        Ok(()) => {}
    }
    drop(arriving);
    counted(&app, &videos, &place).await;
    let key = if film {
        crate::video::clips_of(&app, vec![place.clone()])
            .await
            .into_iter()
            .next()
            .map(|(_, c)| c.key)
    } else {
        know_picture(&app, &place).await;
        let at = place.clone();
        tokio::task::spawn_blocking(move || tonality_video::media::key(&at))
            .await
            .ok()
            .and_then(Result::ok)
    };
    let Some(key) = key else {
        let _ = std::fs::remove_file(&place);
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!(
                "{name} arrived but couldn't be read as a {}: it wasn't kept.",
                if sound {
                    "sound"
                } else if film {
                    "film"
                } else {
                    "picture"
                }
            ),
        );
    };
    let path = place
        .strip_prefix(&videos)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    tracing::info!("footage: {path} imported from a browser ({size} bytes)");
    (
        StatusCode::CREATED,
        Json(json!({ "key": key, "kind": kind, "name": name, "day": day, "path": path })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_a_person_reads_them() {
        assert_eq!(gb(8 << 20), "8.0 MB");
        assert_eq!(gb(50 << 20), "50 MB");
        assert_eq!(gb(3 << 29), "1.5 GB");
        assert_eq!(gb(12 << 30), "12 GB");
    }

    #[test]
    fn names() {
        assert!(segment("mosaic.mov"));
        assert!(segment("take-01"));
        assert!(!segment(".incoming"));
        assert!(!segment(".."));
        assert!(!segment("a b"));
        assert!(!segment("a/b"));
        assert!(!segment(""));
        assert!(take_ok("run-20261212-114726-camera-60-mosaic-400/take-01"));
        assert!(!take_ok("run/../etc"));
        assert!(!take_ok("/abs"));
        assert!(!take_ok("a/b/c/d/e"));
        assert!(day_ok("2026-12-12"));
        assert!(!day_ok("2026-12-1x"));
        assert!(!day_ok("20261212"));
        assert!(!day_ok("2026-13-01"));
        assert!(!day_ok("2026-02-30"));
        assert!(hex_ok(&"a".repeat(64)));
        assert!(!hex_ok(&"g".repeat(64)));
    }

    /// The day's folders follow `videos_template`: by default a year, then the day; with a library's template, beside
    /// its own videos. A template that would leave the folder files nothing.
    #[test]
    fn a_take_is_filed_by_the_template() {
        let mut c = DevicesConfig::default();
        let at =
            |c: &DevicesConfig| place(c, FsPath::new("/videos"), "2026-12-12", "run-1/take-01");
        assert_eq!(
            at(&c),
            Some(PathBuf::from("/videos/2026/2026-12-12/run-1/take-01"))
        );
        c.videos_template = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into();
        assert_eq!(
            at(&c),
            Some(PathBuf::from(
                "/videos/2026/12.December/2026-12-12/run-1/take-01"
            ))
        );
        c.videos_month_locale = "fr".into();
        assert_eq!(
            at(&c),
            Some(PathBuf::from(
                "/videos/2026/12.décembre/2026-12-12/run-1/take-01"
            ))
        );
        c.videos_template = "{{filename}}".into();
        assert_eq!(at(&c), Some(PathBuf::from("/videos/run-1/take-01")));
        for leaving in [
            "../{{y}}/{{filename}}",
            "/{{y}}/{{filename}}",
            "{{y}}/../../{{filename}}",
        ] {
            c.videos_template = leaving.into();
            assert_eq!(at(&c), None, "{leaving}");
        }
        let u = Upload {
            id: "x".into(),
            device: "d".into(),
            day: "2026-12-12".into(),
            take: "run-1/take-01".into(),
            name: "mosaic.mov".into(),
            size: 1,
            sha256: "a".repeat(64),
            immich: None,
        };
        c.videos_template = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into();
        c.videos_month_locale = "en".into();
        assert_eq!(
            u.relative(&c),
            "2026/12.December/2026-12-12/run-1/take-01/mosaic.mov"
        );
    }

    /// A browser's file names, kept as names a file may have here.
    #[cfg(feature = "video-editor")]
    #[test]
    fn a_browsers_name_is_kept_plainly() {
        assert_eq!(
            kept_name("My film (1).mp4").as_deref(),
            Some("My-film-1.mp4")
        );
        assert_eq!(
            kept_name("Été à Paris.HEIC").as_deref(),
            Some("t-Paris.HEIC")
        );
        assert_eq!(
            kept_name("../../.hidden.jpg").as_deref(),
            Some("hidden.jpg")
        );
        assert_eq!(
            kept_name("C:\\pics\\IMG_3129.DNG").as_deref(),
            Some("IMG_3129.DNG")
        );
        assert_eq!(kept_name("..."), None);
        let long = format!("{}.mov", "a".repeat(300));
        let kept = kept_name(&long).unwrap();
        assert!(kept.len() == 100 && kept.ends_with(".mov"));
    }

    /// Files of one name filed at the same moment (`move_new`): one is moved into the place, every other is told the
    /// place is taken, and the file there is the one that was moved, never replaced by another.
    #[cfg(feature = "video")]
    #[test]
    fn files_of_one_name_filed_at_once_never_replace_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        let threads = 8;
        for round in 0..40 {
            let place = tmp.path().join(format!("day-{round}/walk.mp4"));
            let barrier = std::sync::Barrier::new(threads);
            let won: Vec<Option<usize>> = std::thread::scope(|s| {
                let handles: Vec<_> = (0..threads)
                    .map(|i| {
                        let (place, barrier) = (&place, &barrier);
                        let part = tmp.path().join(format!("{round}-{i}.import"));
                        std::fs::write(&part, format!("file {i}")).unwrap();
                        s.spawn(move || {
                            barrier.wait();
                            match move_new(&part, place) {
                                Ok(()) => Some(i),
                                Err(e) => {
                                    assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
                                    None
                                }
                            }
                        })
                    })
                    .collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            let won: Vec<usize> = won.into_iter().flatten().collect();
            assert_eq!(won.len(), 1, "round {round}: {won:?} were all filed");
            assert_eq!(
                std::fs::read_to_string(&place).unwrap(),
                format!("file {}", won[0])
            );
        }
    }

    /// A browser's imports (`import`): a film filed as the phone's imports are and known by its key at once; a
    /// picture known by its key; a type this server can't read, a file there is no room for and a name already filed
    /// that day refused, each with a sentence, nothing left behind.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_browser_imports_a_film_or_a_picture() {
        use axum::{Router, http::Request, routing::post};
        use tower::ServiceExt;
        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let app = App::new(config.clone()).unwrap();
        let r = Router::new()
            .route("/i", post(import))
            .with_state(app.clone());
        async fn send(r: &Router, query: &str, bytes: Vec<u8>) -> (StatusCode, String) {
            let req = Request::builder()
                .method("POST")
                .uri(format!("/i?{query}"))
                .header("content-length", bytes.len())
                .body(Body::from(bytes))
                .unwrap();
            let resp = r.clone().oneshot(req).await.unwrap();
            let status = resp.status();
            let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            (status, String::from_utf8_lossy(&body).into_owned())
        }
        let incoming_empty = || {
            std::fs::read_dir(videos.join(INCOMING))
                .map(|d| d.count() == 0)
                .unwrap_or(true)
        };
        let day = videos.join("2026/2026-12-16/imported");

        // A picture: filed under the day it was taken, by its own name, and known by its key.
        let picture: Vec<u8> = (0..40_000u32).map(|i| (i * 13 % 251) as u8).collect();
        let (s, body) = send(
            &r,
            "name=Trees%20by%20the%20road.jpg&day=2026-12-16",
            picture.clone(),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            (v["kind"].as_str(), v["name"].as_str()),
            (Some("picture"), Some("Trees-by-the-road.jpg"))
        );
        assert_eq!(v["path"], "2026/2026-12-16/imported/Trees-by-the-road.jpg");
        assert_eq!(
            std::fs::read(day.join("Trees-by-the-road.jpg")).unwrap(),
            picture
        );
        let key = v["key"].as_str().unwrap();
        assert_eq!(
            key,
            tonality_video::media::key(&day.join("Trees-by-the-road.jpg")).unwrap()
        );
        assert_eq!(
            picture_of(&app, key).await,
            Some(day.join("Trees-by-the-road.jpg"))
        );
        assert!(incoming_empty(), "nothing left waiting");

        // The same name that day again: refused, the first kept as it was.
        let (s, body) = send(
            &r,
            "name=Trees%20by%20the%20road.jpg&day=2026-12-16",
            vec![1; 1000],
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT, "{body}");
        assert!(body.contains("imported on 2026-12-16 already"), "{body}");
        assert_eq!(
            std::fs::read(day.join("Trees-by-the-road.jpg")).unwrap(),
            picture
        );

        // A type this server can't read.
        let (s, body) = send(&r, "name=notes.txt&day=2026-12-16", vec![1; 10]).await;
        assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{body}");
        assert!(body.contains("not a film, a sound or a picture"), "{body}");
        assert!(!day.join("notes.txt").exists());

        // A recorder's file: a second of 16-bit sound at 8 kHz, as a WAV. Filed as a film is, and a clip of sound
        // alone from then on (where this machine has ffprobe to read it).
        let mut wav = Vec::new();
        let samples = 8000u32;
        wav.extend(b"RIFF");
        wav.extend((36 + samples * 2).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend([8000u32, 16000].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend(b"data");
        wav.extend((samples * 2).to_le_bytes());
        wav.extend((0..samples).flat_map(|i| (((i % 80) as i16 - 40) * 500).to_le_bytes()));
        let (s, body) = send(&r, "name=ZOOM0001.WAV&day=2026-12-16", wav).await;
        let probes = std::process::Command::new(tonality_video::ffmpeg::probe_program())
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success());
        if probes {
            assert_eq!(s, StatusCode::CREATED, "{body}");
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(v["kind"], "video");
            let clip = crate::video::clip_for(&app, v["key"].as_str().unwrap())
                .await
                .unwrap();
            assert!(clip.sound_only && (clip.duration - 1.0).abs() < 0.01);
            assert_eq!(clip.tags.colour, "Sound");
            assert!(day.join("ZOOM0001.WAV").is_file());
        } else {
            assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert!(body.contains("couldn't be read as a sound"), "{body}");
        }
        assert!(incoming_empty(), "nothing left waiting");

        // No room: the videos folder's reserve is more than the disk has.
        let mut full = config.clone();
        full.devices.videos_reserve = 1 << 30;
        let crowded = Router::new()
            .route("/i", post(import))
            .with_state(App::new(full).unwrap());
        let (s, body) = send(&crowded, "name=road.jpg&day=2026-12-16", vec![1; 1000]).await;
        assert_eq!(s, StatusCode::INSUFFICIENT_STORAGE, "{body}");
        assert!(body.contains("There isn't room for road.jpg"), "{body}");
        assert!(!day.join("road.jpg").exists() && incoming_empty());

        // A film: filed, and a clip of the library at once.
        let film = tmp.path().join("made.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=160x90:rate=10:duration=1"])
            .args(["-c:v", "libsvtav1", "-preset", "12"])
            .arg(&film)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return eprintln!("skipping the film: no ffmpeg with SVT-AV1");
        }
        let bytes = std::fs::read(&film).unwrap();
        let (s, body) = send(&r, "name=walk.mp4&day=2026-12-16", bytes.clone()).await;
        assert_eq!(s, StatusCode::CREATED, "{body}");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["kind"], "video");
        assert_eq!(
            v["key"].as_str().unwrap(),
            tonality_video::media::key(&film).unwrap()
        );
        assert_eq!(std::fs::read(day.join("walk.mp4")).unwrap(), bytes);
        assert!(
            crate::video::clip_for(&app, v["key"].as_str().unwrap())
                .await
                .is_some(),
            "known at once"
        );
        // Counted among the phone's footage: its day's folder is a take of the allowance.
        let takes = app.store.get::<Takes>(TAKES, "all").await.unwrap();
        assert!(takes.dirs.contains(&"2026/2026-12-16/imported".to_string()));
    }

    #[cfg(feature = "video-editor")]
    async fn picture_of(app: &Arc<App>, key: &str) -> Option<PathBuf> {
        picture(app, key).await
    }
}
