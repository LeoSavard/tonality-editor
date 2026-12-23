// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The phone's panoramas (modules `devices` and `video`, with `intake` to file the merge; docs/VIDEO.md, "Send
//! footage", and docs/DEVICES.md, "Panoramas"): a package — a folder `pano-…/` holding `panorama.json`
//! (`tonality_merge::package`), `motion.csv`, a mosaic DNG per direction and maybe each burst's kept frames — sent
//! whole by Send footage (`push`) into this server's own storage, `<state_dir>/panoramas/<package>/`, which no
//! library's scan reads. Once every file its record names is here the package is `ready`, and merged by the worker
//! (`/v1/panorama/merge`) as soon as it is (`merge: arrival`, the default) or when asked (`later`). The merge, one
//! DNG, is filed in the photo folder as a photo sent here is, on the package's day, as `merged_<package>.dng`: the
//! master the phone edits in library mode, by the key kept for it.
//!
//! Where a package stands is kept beside its files, in `<package>/.tonality.json`: whose it is, the choice, the state
//! (`receiving`, `ready`, `queued`, `merging`, `merged`, `failed`, `cancelled`), the files still to come, the merge's
//! progress, why it failed, and where its DNG went. A package is its sender's (`push::owner`), and the person's who
//! sent it, from the browser or their phone alike.

use std::collections::HashSet;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;
use crate::devices::Device;
use crate::footage::{self, refuse};

/// The folder of this server's storage (`[server] state_dir`) the packages are kept in.
pub const DIR: &str = "panoramas";
/// Where a package stands, in its own folder: hidden, never one of its files.
pub const STATE: &str = ".tonality.json";
/// Where a package's file waits while it arrives (`push::Upload::part`), in `DIR`: on the same disk, so filing it is
/// a rename.
pub(crate) const INCOMING: &str = ".incoming";
/// The merge as the worker writes it, in the package's folder, before it is filed.
const OUT: &str = ".merged.dng";

/// How often a merge under way is asked after.
#[cfg(not(test))]
const POLL: Duration = Duration::from_secs(1);
#[cfg(test)]
const POLL: Duration = Duration::from_millis(20);

/// When a package is merged: as soon as it is whole, or when asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Merge {
    #[default]
    Arrival,
    Later,
}

/// Where a package stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// Files of it are still to come (`missing`).
    Receiving,
    /// Whole, not merged.
    Ready,
    /// Merging, waiting for the GPU.
    Queued,
    Merging,
    /// Merged and filed (`result`).
    Merged,
    /// The merge failed, or the record doesn't read (`error`). It can be started again.
    Failed,
    /// The merge was given up. It can be started again.
    Cancelled,
}

/// The merge filed: where in the photo folder, and the photo's key (`/api/device/library/assets/{key}/original`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filed {
    pub path: String,
    pub key: Option<String>,
}

/// `.tonality.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    /// Who sent it (`push::owner`): `device:<id>` or `web:<person>`.
    owner: String,
    /// The person it is for (`person::id`).
    person: String,
    merge: Merge,
    state: Standing,
    /// The day it is filed under, `yyyy-mm-dd`: the plan's for its files (`push::Planned::day`).
    day: String,
    /// The files its record names that aren't here yet; `panorama.json` until it is.
    #[serde(default)]
    missing: Vec<String>,
    /// How far the merge is, 0 to 1, and what it is doing.
    #[serde(default)]
    progress: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Filed>,
    /// The worker's id for the merge under way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    job: Option<String>,
}

/// Who sent a package's file, as `arrived` is told.
pub(crate) struct Sender {
    pub owner: String,
    pub person: String,
    pub merge: Merge,
    pub day: String,
}

/// One change to a package's record at a time.
static LOCK: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(Default::default);
/// The packages being merged by this process: one kept as `queued` or `merging` that isn't stopped with it.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// A name this server keeps a package or its file by: letters, digits, `.`, `_`, `-`, not starting with a dot.
pub(crate) fn plain(name: &str) -> bool {
    footage::segment(name)
}

/// `<state_dir>/panoramas`.
pub(crate) fn root(app: &App) -> PathBuf {
    app.config.server.state_dir.join(DIR)
}

/// The package's folder, for a plain name.
fn dir_of(app: &App, package: &str) -> Option<PathBuf> {
    plain(package).then(|| root(app).join(package))
}

/// Where file `name` of `package`, in its folder `within` (empty for its own), is kept: never outside the package.
pub(crate) fn place(app: &App, package: &str, within: &str, name: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = within.split('/').filter(|w| !w.is_empty()).collect();
    if !plain(name) || parts.len() > 4 || !parts.iter().all(|p| plain(p)) {
        return None;
    }
    let mut at = dir_of(app, package)?;
    for p in parts {
        at.push(p);
    }
    Some(at.join(name))
}

fn load(dir: &FsPath) -> Option<Record> {
    let mut r: Record = serde_json::from_slice(&std::fs::read(dir.join(STATE)).ok()?).ok()?;
    let name = dir.file_name()?.to_string_lossy().into_owned();
    if matches!(r.state, Standing::Queued | Standing::Merging)
        && !RUNNING.lock().unwrap().contains(&name)
    {
        r.state = Standing::Failed;
        r.error = Some("The merge stopped when this server did: start it again.".into());
        r.job = None;
    }
    Some(r)
}

fn save(dir: &FsPath, r: &Record) {
    let tmp = dir.join(format!("{STATE}.tmp"));
    let done = std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::write(&tmp, serde_json::to_vec_pretty(r).unwrap_or_default()))
        .and_then(|_| std::fs::rename(&tmp, dir.join(STATE)));
    if let Err(e) = done {
        tracing::warn!("panoramas: keeping {}: {e}", dir.display());
    }
}

/// The record's files not in `dir` yet, or why the record doesn't read; `panorama.json` until it is here.
fn missing(dir: &FsPath) -> Result<Vec<String>, String> {
    if !dir.join(tonality_merge::package::FILE).is_file() {
        return Ok(vec![tonality_merge::package::FILE.to_string()]);
    }
    let package = tonality_merge::package::Package::read(dir)?;
    let mut out: Vec<String> = package
        .files()
        .into_iter()
        .filter(|f| !dir.join(f).is_file())
        .collect();
    out.dedup();
    Ok(out)
}

/// `r` brought up to what has arrived, while it is still arriving.
fn refresh(dir: &FsPath, r: &mut Record) {
    if !matches!(r.state, Standing::Receiving | Standing::Ready) {
        return;
    }
    match missing(dir) {
        Ok(m) => {
            r.state = if m.is_empty() {
                Standing::Ready
            } else {
                Standing::Receiving
            };
            r.missing = m;
            r.error = None;
        }
        Err(e) => {
            r.state = Standing::Failed;
            r.error = Some(format!("Its record doesn't read: {e}"));
        }
    }
}

/// Whether `package` may take files from `owner`, `person`: it is new, or theirs.
pub(crate) async fn belongs(app: &App, package: &str, owner: &str, person: &str) -> bool {
    match dir_of(app, package).and_then(|d| load(&d)) {
        None => true,
        Some(r) => r.owner == owner || r.person == person,
    }
}

/// Whether whoever asks may see the package: its sender, or its person.
fn visible(r: &Record, device: &Option<Extension<Device>>) -> bool {
    r.owner == crate::push::owner(device) || r.person == crate::person::id()
}

/// A package as the routes answer it: `{ id, owner, merge, state, day, missing, files, progress, stage?, error?,
/// result? }`.
fn view(dir: &FsPath, r: &Record) -> Value {
    let id = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files: Vec<Value> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let m = e.metadata().ok()?;
            (m.is_file() && plain(&name)).then(|| json!({ "name": name, "size": m.len() }))
        })
        .collect();
    files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    let mut v = json!({
        "id": id,
        "owner": r.owner,
        "merge": r.merge,
        "state": r.state,
        "day": r.day,
        "missing": r.missing,
        "files": files,
        "progress": r.progress,
    });
    for (k, x) in [
        ("stage", json!(r.stage)),
        ("error", json!(r.error)),
        ("result", json!(r.result)),
    ] {
        if !x.is_null() {
            v[k] = x;
        }
    }
    v
}

/// A file of `package` filed (`push::file_it`): its record made or brought up to date, and the merge started where
/// the package is whole and to be merged on arrival. Where it stands, as the routes answer it.
pub(crate) async fn arrived(app: &Arc<App>, package: &str, from: &Sender) -> Option<Value> {
    let dir = dir_of(app, package)?;
    let start = {
        let _g = LOCK.lock().await;
        let mut r = load(&dir).unwrap_or_else(|| Record {
            owner: from.owner.clone(),
            person: from.person.clone(),
            merge: from.merge,
            state: Standing::Receiving,
            day: from.day.clone(),
            missing: vec![],
            progress: 0.0,
            stage: None,
            error: None,
            result: None,
            job: None,
        });
        refresh(&dir, &mut r);
        save(&dir, &r);
        r.state == Standing::Ready && r.merge == Merge::Arrival
    };
    if start && let Err((_, why)) = begin(app, package).await {
        tracing::info!("panoramas: {package} not merged on arrival: {why}");
    }
    let _g = LOCK.lock().await;
    load(&dir).map(|r| view(&dir, &r))
}

/// Start merging `package`: it is whole, and not merging nor merged.
async fn begin(app: &Arc<App>, package: &str) -> Result<(), (StatusCode, String)> {
    let dir = dir_of(app, package).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    let _g = LOCK.lock().await;
    let mut r = load(&dir).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    match r.state {
        Standing::Ready | Standing::Failed | Standing::Cancelled => {}
        Standing::Receiving => {
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "It isn't all here yet: {} of its files are still to come.",
                    r.missing.len()
                ),
            ));
        }
        Standing::Queued | Standing::Merging => {
            return Err((StatusCode::CONFLICT, "It is being merged already.".into()));
        }
        Standing::Merged => {
            return Err((StatusCode::CONFLICT, "It is merged already.".into()));
        }
    }
    match missing(&dir) {
        Ok(m) if m.is_empty() => {}
        Ok(m) => {
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "It isn't all here yet: {} of its files are still to come.",
                    m.len()
                ),
            ));
        }
        Err(e) => {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("Its record doesn't read: {e}"),
            ));
        }
    }
    r.state = Standing::Queued;
    r.missing = vec![];
    r.progress = 0.0;
    r.stage = None;
    r.error = None;
    r.job = None;
    RUNNING.lock().unwrap().insert(package.to_string());
    save(&dir, &r);
    let (app, package) = (app.clone(), package.to_string());
    crate::person::spawn(async move {
        run(&app, &package, &dir).await;
        RUNNING.lock().unwrap().remove(&package);
    });
    Ok(())
}

/// How a merge by the worker ended.
enum Ended {
    Merged,
    Failed(String),
    Cancelled,
}

/// `f` applied to the package's record while its merge is under way (not given up meanwhile); whether it was.
async fn while_merging(dir: &FsPath, f: impl FnOnce(&mut Record)) -> bool {
    let _g = LOCK.lock().await;
    let Some(mut r) = load(dir) else {
        return false;
    };
    if !matches!(r.state, Standing::Queued | Standing::Merging) {
        return false;
    }
    f(&mut r);
    save(dir, &r);
    true
}

/// The merge asked of the worker, followed to its end.
async fn by_worker(app: &App, dir: &FsPath, out: &FsPath) -> Ended {
    let resp = app
        .http
        .post(app.worker("/v1/panorama/merge"))
        .json(&json!({ "dir": dir, "out": out }))
        .send()
        .await;
    let resp = match resp {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            let text = r.text().await.unwrap_or_default();
            return Ended::Failed(if text.is_empty() {
                "The worker didn't take the merge.".into()
            } else {
                text
            });
        }
        Err(e) => return Ended::Failed(format!("The worker didn't take the merge: {e}")),
    };
    let Some(id) = resp
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v["id"].as_str().map(str::to_string))
    else {
        return Ended::Failed("The worker gave the merge no id.".into());
    };
    if !while_merging(dir, |r| r.job = Some(id.clone())).await {
        let _ = app
            .http
            .delete(app.worker(&format!("/v1/panorama/merge/{id}")))
            .send()
            .await;
        return Ended::Cancelled;
    }
    let mut unanswered = 0;
    loop {
        tokio::time::sleep(POLL).await;
        let got = app
            .http
            .get(app.worker(&format!("/v1/panorama/merge/{id}")))
            .send()
            .await;
        let v: Value = match got {
            Ok(r) if r.status() == StatusCode::NOT_FOUND => {
                return Ended::Failed(
                    "The worker lost the merge (it restarted): start it again.".into(),
                );
            }
            Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
            _ => Value::Null,
        };
        if v.is_null() {
            unanswered += 1;
            if unanswered > 60 {
                return Ended::Failed("The worker stopped answering about the merge.".into());
            }
            continue;
        }
        unanswered = 0;
        match v["state"].as_str() {
            Some("merged") => return Ended::Merged,
            Some("failed") => {
                return Ended::Failed(
                    v["error"]
                        .as_str()
                        .unwrap_or("The merge failed.")
                        .to_string(),
                );
            }
            Some("cancelled") => return Ended::Cancelled,
            state => {
                let merging = state == Some("merging");
                let going = while_merging(dir, |r| {
                    if merging {
                        r.state = Standing::Merging;
                    }
                    r.progress = v["progress"].as_f64().unwrap_or(r.progress);
                    r.stage = v["stage"].as_str().map(str::to_string).or(r.stage.take());
                })
                .await;
                if !going {
                    // Given up here (`stop`), which told the worker.
                    return Ended::Cancelled;
                }
            }
        }
    }
}

/// Merge the package in `dir`, file the DNG, and keep how it ended.
async fn run(app: &Arc<App>, package: &str, dir: &FsPath) {
    let out = dir.join(OUT);
    let _ = std::fs::remove_file(&out);
    let ended = by_worker(app, dir, &out).await;
    let day = {
        let _g = LOCK.lock().await;
        load_running(dir).map(|r| r.day).unwrap_or_default()
    };
    // Given up meanwhile: nothing is filed.
    let wanted = {
        let _g = LOCK.lock().await;
        load_running(dir).is_some_and(|r| matches!(r.state, Standing::Queued | Standing::Merging))
    };
    let filed = match ended {
        Ended::Merged if !wanted => None,
        Ended::Merged if out.is_file() => Some(file_merge(app, package, &out, &day).await),
        Ended::Merged => Some(Err("The worker wrote no DNG.".to_string())),
        _ => None,
    };
    let _ = std::fs::remove_file(&out);
    let _g = LOCK.lock().await;
    let Some(mut r) = load_running(dir) else {
        return;
    };
    match (ended, filed) {
        (_, Some(Ok((f, note)))) => {
            r.state = Standing::Merged;
            r.progress = 1.0;
            r.error = note;
            r.result = Some(f);
        }
        (_, Some(Err(why))) | (Ended::Failed(why), None) => {
            r.state = Standing::Failed;
            r.error = Some(why);
        }
        _ => r.state = Standing::Cancelled,
    }
    r.stage = None;
    r.job = None;
    tracing::info!("panoramas: {package} {:?}", r.state);
    save(dir, &r);
}

/// The record as `load` reads it, while this process still runs its merge (not made `failed` for it).
fn load_running(dir: &FsPath) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(dir.join(STATE)).ok()?).ok()
}

/// The merge at `out` filed in the photo folder on `day`, as a photo sent here is (`push::photo_dir`,
/// `push::free_place`), as `merged_<package>.dng`, and known by its key; a note where it was filed but not read.
async fn file_merge(
    app: &Arc<App>,
    package: &str,
    out: &FsPath,
    day: &str,
) -> Result<(Filed, Option<String>), String> {
    #[cfg(feature = "intake")]
    {
        let (dir, root) = crate::push::photo_dir(app, day)?;
        let name = format!("merged_{package}.dng");
        let size = std::fs::metadata(out).map_err(|e| e.to_string())?.len();
        // Copied first beside the photo folder (its staging folder, under a name no library's scan reads), then
        // moved into place in one step: the photo folder may be on another disk than this server's storage.
        let staging = root.join(crate::intake::STAGING);
        let part = staging.join(format!(
            "{}-{name}{}",
            crate::store::random_hex(8),
            crate::push::PART
        ));
        let (from, to) = (out.to_path_buf(), part.clone());
        let copied = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(to.parent().unwrap_or(&to))?;
            std::fs::copy(&from, &to)
        })
        .await;
        if !matches!(copied, Ok(Ok(_))) {
            let _ = std::fs::remove_file(&part);
            return Err("The merge could not be copied into the photo folder.".into());
        }
        let mut at = None;
        for _ in 0..8 {
            let (place, here) = crate::push::free_place(&dir, &name, size);
            if here {
                let _ = std::fs::remove_file(&part);
                at = Some(place);
                break;
            }
            match footage::move_new(&part, &place) {
                Ok(()) => {
                    at = Some(place);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    tracing::warn!("panoramas: filing {}: {e}", place.display());
                    break;
                }
            }
        }
        let Some(at) = at else {
            let _ = std::fs::remove_file(&part);
            return Err("The merge could not be filed in the photo folder.".into());
        };
        let path = crate::push::relative(&at, &root);
        tracing::info!("panoramas: {package} merged, filed at {path}");
        let file_name = at
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(name);
        match crate::admit_for(app, at.clone(), file_name, false).await {
            Ok(key) => Ok((
                Filed {
                    path,
                    key: Some(key),
                },
                None,
            )),
            Err(e) => Ok((
                Filed { path, key: None },
                Some(format!("Filed, but this server couldn't read it: {e:#}")),
            )),
        }
    }
    #[cfg(not(feature = "intake"))]
    {
        let _ = (app, package, out, day);
        Err(
            "This server has no folder for photos (module intake): the merge can't be filed."
                .into(),
        )
    }
}

/// Give up the merge of `package` under way.
async fn stop(app: &App, package: &str) -> Result<(), (StatusCode, String)> {
    let dir = dir_of(app, package).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    let job = {
        let _g = LOCK.lock().await;
        let mut r = load(&dir).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
        if !matches!(r.state, Standing::Queued | Standing::Merging) {
            return Err((StatusCode::CONFLICT, "It isn't being merged.".into()));
        }
        r.state = Standing::Cancelled;
        r.stage = None;
        save(&dir, &r);
        r.job.take()
    };
    if let Some(id) = job {
        let _ = app
            .http
            .delete(app.worker(&format!("/v1/panorama/merge/{id}")))
            .send()
            .await;
    }
    Ok(())
}

/// What `/api/device/capabilities` says of panoramas: `{ receive, merge }`, `merge` whether this server's worker
/// merges them (`/v1/capabilities`' `panoramaMerge`).
pub async fn capabilities(app: &App) -> Value {
    let merge = app
        .http
        .get(app.worker("/v1/capabilities"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .ok()
        .filter(|r| r.status().is_success());
    let merge = match merge {
        Some(r) => r
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v["panoramaMerge"].as_bool())
            .unwrap_or(false),
        None => false,
    };
    json!({ "receive": true, "merge": merge })
}

// ---------- the routes

/// The package `id`'s folder and record, for whoever asks, or the answer that it isn't theirs to see.
fn theirs(
    app: &App,
    device: &Option<Extension<Device>>,
    id: &str,
) -> Result<(PathBuf, Record), Box<Response>> {
    let none = || Box::new(refuse(StatusCode::NOT_FOUND, "No such panorama."));
    let dir = dir_of(app, id).ok_or_else(none)?;
    let r = load(&dir).ok_or_else(none)?;
    if !visible(&r, device) {
        return Err(none());
    }
    Ok((dir, r))
}

async fn answer(app: &App, device: &Option<Extension<Device>>, id: &str) -> Response {
    let _g = LOCK.lock().await;
    match theirs(app, device, id) {
        Ok((dir, r)) => Json(view(&dir, &r)).into_response(),
        Err(r) => *r,
    }
}

/// `GET /api/panoramas` — the packages of whoever asks, newest name first: `{ panoramas: [package] }`.
pub async fn list(State(app): State<Arc<App>>, device: Option<Extension<Device>>) -> Response {
    let _g = LOCK.lock().await;
    let mut out: Vec<(String, Value)> = std::fs::read_dir(root(&app))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !plain(&name) {
                return None;
            }
            let r = load(&e.path())?;
            visible(&r, &device).then(|| (name, view(&e.path(), &r)))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    Json(json!({ "panoramas": out.into_iter().map(|(_, v)| v).collect::<Vec<_>>() }))
        .into_response()
}

/// `GET /api/panoramas/{id}` — one package.
pub async fn one(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
) -> Response {
    answer(&app, &device, &id).await
}

#[derive(Deserialize)]
pub struct Choice {
    pub merge: Merge,
}

/// `PUT /api/panoramas/{id} { merge: "arrival" | "later" }` — when it is merged, changed: to `arrival` while it is
/// `ready`, it is merged now. The package.
pub async fn set(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
    Json(c): Json<Choice>,
) -> Response {
    let start = {
        let _g = LOCK.lock().await;
        let (dir, mut r) = match theirs(&app, &device, &id) {
            Ok(x) => x,
            Err(r) => return *r,
        };
        r.merge = c.merge;
        save(&dir, &r);
        r.state == Standing::Ready && r.merge == Merge::Arrival
    };
    if start && let Err((_, why)) = begin(&app, &id).await {
        tracing::info!("panoramas: {id} not merged: {why}");
    }
    answer(&app, &device, &id).await
}

/// `POST /api/panoramas/{id}/merge` — merge it now: `202` and the package (`queued`); `409` while files of it are
/// still to come, or it is merging or merged.
pub async fn start(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
) -> Response {
    {
        let _g = LOCK.lock().await;
        if let Err(r) = theirs(&app, &device, &id) {
            return *r;
        }
    }
    if let Err((status, why)) = begin(&app, &id).await {
        return refuse(status, &why);
    }
    let mut r = answer(&app, &device, &id).await;
    *r.status_mut() = StatusCode::ACCEPTED;
    r
}

/// `DELETE /api/panoramas/{id}/merge` — give the merge up: the package (`cancelled`); `409` when none is under way.
pub async fn cancel(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
) -> Response {
    {
        let _g = LOCK.lock().await;
        if let Err(r) = theirs(&app, &device, &id) {
            return *r;
        }
    }
    if let Err((status, why)) = stop(&app, &id).await {
        return refuse(status, &why);
    }
    answer(&app, &device, &id).await
}

/// `GET /api/panoramas/{id}/files/{name}` — a file of the package as it arrived, with one range where asked for.
pub async fn file(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path((id, name)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    {
        let _g = LOCK.lock().await;
        if let Err(r) = theirs(&app, &device, &id) {
            return *r;
        }
    }
    let (within, name) = name.rsplit_once('/').unwrap_or(("", &name));
    let Some(at) = place(&app, &id, within, name) else {
        return refuse(StatusCode::NOT_FOUND, "No such file in the panorama.");
    };
    let Ok(m) = std::fs::metadata(&at) else {
        return refuse(StatusCode::NOT_FOUND, "No such file in the panorama.");
    };
    if !m.is_file() {
        return refuse(StatusCode::NOT_FOUND, "No such file in the panorama.");
    }
    let modified = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let etag = format!("\"{}-{modified}\"", m.len());
    if crate::originals::not_modified(&headers, &etag) {
        return crate::originals::unchanged(&etag);
    }
    crate::originals::ranged_file(&at, name, &etag, &headers).await
}

#[cfg(all(test, feature = "intake"))]
mod tests {
    use super::*;
    use crate::push::{Kind, Listed, Standing as Push, classify};
    use axum::{
        Router,
        body::Body,
        http::Request,
        routing::{get, post},
    };
    use tower::ServiceExt;

    fn listed(path: &str, size: u64, day: &str) -> Listed {
        Listed {
            path: path.into(),
            size,
            modified: 1_766_000_000_000,
            day: Some(day.into()),
        }
    }

    /// A package from the phone's library drive beside a take and loose photos: its every file a panorama's, by its
    /// folder's name, on the day its name says; the take's and the photos' as before.
    #[test]
    fn a_package_is_told_apart() {
        let day = "2026-12-22";
        let pano = "Tonalité/Shots/pano-20261220-101010";
        let take = "Tonalité/Takes/run-20261212-114726-camera/take-01";
        let list = [
            listed(&format!("{pano}/panorama.json"), 10, day),
            listed(&format!("{pano}/motion.csv"), 10, day),
            listed(&format!("{pano}/001-main.dng"), 10, day),
            listed(&format!("{pano}/001-main-b01.dng"), 10, day),
            listed(&format!("{pano}/extra/notes.txt"), 10, day),
            listed(&format!("{take}/mosaic.json"), 1, day),
            listed(&format!("{take}/20261212-114726.mosaic"), 1, day),
            listed("Tonalité/Shots/hdr-20261215-101010/merged.dng", 20, day),
            listed("CARD/DSC_0001.NEF", 30, day),
        ];
        let plan = classify(&list);
        let at = |p: &str| plan.iter().find(|x| x.path == p).unwrap();
        for f in [
            "panorama.json",
            "motion.csv",
            "001-main.dng",
            "001-main-b01.dng",
        ] {
            let p = at(&format!("{pano}/{f}"));
            assert_eq!((p.kind, p.state), (Kind::Panorama, Push::Send), "{f}");
            assert_eq!(p.package.as_deref(), Some("pano-20261220-101010"));
            assert_eq!(p.within, "");
            assert_eq!(p.day, "2026-12-20", "the day its name says");
        }
        assert_eq!(at(&format!("{pano}/extra/notes.txt")).within, "extra");
        assert_eq!(at(&format!("{pano}/extra/notes.txt")).kind, Kind::Panorama);
        assert_eq!(at(&format!("{take}/mosaic.json")).kind, Kind::Take);
        assert_eq!(
            at("Tonalité/Shots/hdr-20261215-101010/merged.dng").kind,
            Kind::Photo
        );
        assert_eq!(at("CARD/DSC_0001.NEF").kind, Kind::Photo);
    }

    /// A package chosen as the folder itself, a package's folder or file with a name this server can't keep, and a
    /// path leaving the package: refused, each with a sentence.
    #[test]
    fn bad_names_are_refused() {
        let day = "2026-12-22";
        let refused = |path: &str| {
            let plan = classify(&[
                listed(path, 1, day),
                listed(
                    &format!("{}/panorama.json", path.rsplit_once('/').unwrap().0),
                    1,
                    day,
                ),
            ]);
            let p = plan.iter().find(|x| x.path == path).unwrap().clone();
            assert_eq!(p.state, Push::Refused, "{path}");
            p.why.unwrap()
        };
        assert!(refused("pano-1/001.dng").contains("choose the folder that holds it"));
        assert!(refused("Shots/pano 1/001.dng").contains("folder name"));
        assert!(refused("Shots/pano-1/0 1.dng").contains("can't keep in a panorama"));
        let plan = classify(&[
            listed("Shots/pano-1/panorama.json", 1, day),
            listed("Shots/pano-1/../../etc/x.dng", 1, day),
        ]);
        assert_eq!(plan[1].state, Push::Refused);
    }

    /// Where a file is kept never leaves its package.
    #[test]
    fn a_file_never_leaves_its_package() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = App::new(config).unwrap();
        let ok = place(&app, "pano-1", "", "001.dng").unwrap();
        assert_eq!(ok, tmp.path().join("panoramas/pano-1/001.dng"));
        for (pkg, within, name) in [
            ("pano-1", "", ".."),
            ("pano-1", "..", "x.dng"),
            ("..", "", "x.dng"),
            ("pano-1", "", STATE),
            ("pano-1", "a/../..", "x.dng"),
            ("pano-1", "", "a/b.dng"),
        ] {
            assert!(
                place(&app, pkg, within, name).is_none(),
                "{pkg} {within} {name}"
            );
        }
    }

    // ---------- the flow, with a stand-in worker

    /// What the stand-in worker does with a merge asked of it.
    #[derive(Clone, Copy, PartialEq)]
    enum Does {
        /// Writes a small file where the DNG goes.
        Writes,
        /// Fails, saying why.
        Fails,
        /// Merges until it is given up.
        Holds,
    }

    /// A worker that merges as `does` says, and knows any file by its SHA-1.
    async fn worker(does: Arc<Mutex<Does>>) -> String {
        type Jobs = Arc<Mutex<std::collections::HashMap<String, Value>>>;
        let jobs: Jobs = Default::default();
        let (j1, j2, j3) = (jobs.clone(), jobs.clone(), jobs.clone());
        let r = Router::new()
            .route(
                "/v1/ingest",
                post(|Json(b): Json<Value>| async move {
                    let path = PathBuf::from(b["path"].as_str().unwrap());
                    Json(json!({ "assetKey": tonality_xmp::sha1_file(&path).unwrap() }))
                }),
            )
            .route(
                "/v1/panorama/merge",
                post(move |Json(b): Json<Value>| {
                    let (jobs, does) = (j1.clone(), *does.lock().unwrap());
                    async move {
                        let dir = PathBuf::from(b["dir"].as_str().unwrap());
                        assert!(dir.join("panorama.json").is_file());
                        let out = PathBuf::from(b["out"].as_str().unwrap());
                        let id = crate::store::random_hex(8);
                        let state = match does {
                            Does::Writes => {
                                std::fs::write(&out, b"merged DNG").unwrap();
                                json!({ "id": id, "state": "merged", "progress": 1.0 })
                            }
                            Does::Fails => json!({
                                "id": id, "state": "failed", "progress": 0.2,
                                "error": "No two frames overlap.",
                            }),
                            Does::Holds => json!({
                                "id": id, "state": "merging", "progress": 0.3, "stage": "stitching",
                            }),
                        };
                        jobs.lock().unwrap().insert(id.clone(), state);
                        (
                            StatusCode::ACCEPTED,
                            Json(json!({ "id": id, "state": "queued" })),
                        )
                    }
                }),
            )
            .route(
                "/v1/panorama/merge/{id}",
                get(move |Path(id): Path<String>| {
                    let jobs = j2.clone();
                    async move {
                        match jobs.lock().unwrap().get(&id) {
                            Some(v) => Json(v.clone()).into_response(),
                            None => StatusCode::NOT_FOUND.into_response(),
                        }
                    }
                })
                .delete(move |Path(id): Path<String>| {
                    let jobs = j3.clone();
                    async move {
                        if let Some(v) = jobs.lock().unwrap().get_mut(&id) {
                            v["state"] = json!("cancelled");
                        }
                        StatusCode::NO_CONTENT
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, r).await });
        url
    }

    struct Server {
        tmp: tempfile::TempDir,
        photos: PathBuf,
        does: Arc<Mutex<Does>>,
        routes: Router,
    }

    async fn server() -> Server {
        let tmp = tempfile::tempdir().unwrap();
        let photos = tmp.path().join("photos");
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&photos).unwrap();
        std::fs::create_dir_all(&videos).unwrap();
        let does = Arc::new(Mutex::new(Does::Writes));
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.server.cache_dir = tmp.path().join("cache");
        config.server.worker_url = worker(does.clone()).await;
        config.devices.videos = Some(videos);
        config.devices.videos_reserve = 0;
        config.roots.push(crate::config::Root {
            intake: true,
            template: "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into(),
            intake_limit: 0,
            ..crate::config::Root::new("Editing", &photos)
        });
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/push/plan", post(crate::push::plan))
            .route("/api/push/uploads", post(crate::push::start))
            .route(
                "/api/push/uploads/{id}",
                axum::routing::patch(crate::push::append),
            )
            .route("/api/panoramas", get(list))
            .route("/api/panoramas/{id}", get(one).put(set))
            .route("/api/panoramas/{id}/merge", post(start).delete(cancel))
            .route("/api/panoramas/{id}/files/{*name}", get(file))
            .with_state(app);
        Server {
            tmp,
            photos,
            does,
            routes,
        }
    }

    impl Server {
        async fn call(
            &self,
            method: &str,
            uri: &str,
            body: Body,
            headers: &[(&str, String)],
        ) -> (StatusCode, Value, Vec<u8>) {
            let mut b = Request::builder().method(method).uri(uri);
            for (k, v) in headers {
                b = b.header(*k, v);
            }
            let resp = self
                .routes
                .clone()
                .oneshot(b.body(body).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec();
            let v = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, v, bytes)
        }

        async fn json(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
            let (s, v, _) = self
                .call(
                    method,
                    uri,
                    Body::from(body.to_string()),
                    &[("content-type", "application/json".into())],
                )
                .await;
            (s, v)
        }

        async fn plan(&self, files: &[(String, Vec<u8>)], merge: &str) -> Value {
            let files: Vec<Value> = files
                .iter()
                .map(|(p, b)| json!({ "path": p, "size": b.len(), "modified": 1_766_000_000_000i64, "day": "2026-12-22" }))
                .collect();
            let (st, v) = self
                .json(
                    "POST",
                    "/api/push/plan",
                    json!({ "files": files, "panoramaMerge": merge }),
                )
                .await;
            assert_eq!(st, StatusCode::OK, "{v}");
            v
        }

        /// One file of `plan` sent whole: the last answer.
        async fn send(&self, plan: &Value, path: &str, bytes: &[u8]) -> Value {
            let (st, up) = self
                .json(
                    "POST",
                    "/api/push/uploads",
                    json!({ "plan": plan["plan"], "path": path }),
                )
                .await;
            assert!(st.is_success(), "{path}: {st} {up}");
            if up["done"] == true {
                return up;
            }
            let id = up["id"].as_str().unwrap();
            let (st, v, _) = self
                .call(
                    "PATCH",
                    &format!("/api/push/uploads/{id}"),
                    Body::from(bytes.to_vec()),
                    &[(footage::OFFSET, "0".into())],
                )
                .await;
            assert_eq!(st, StatusCode::OK, "{path}: {v}");
            v
        }

        /// The package once it is no longer `queued` nor `merging`.
        async fn settled(&self, id: &str) -> Value {
            for _ in 0..400 {
                let (st, v) = self
                    .json("GET", &format!("/api/panoramas/{id}"), Value::Null)
                    .await;
                assert_eq!(st, StatusCode::OK, "{v}");
                if !matches!(v["state"].as_str(), Some("queued" | "merging")) {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{id} never settled");
        }

        fn merged(&self, pano: &str) -> PathBuf {
            self.photos
                .join(format!("2026/12.December/2026-12-20/merged_{pano}.dng"))
        }
    }

    /// A package's files as the phone writes them: its record (two directions, the first with a kept frame of its
    /// burst), the motion, the DNGs.
    fn package(pano: &str) -> Vec<(String, Vec<u8>)> {
        let rotation = json!({ "m": [1, 0, 0, 0, 1, 0, 0, 0, 1] });
        let record = json!({
            "version": 2, "taken": "2026-12-20T10:10:10Z", "lens": "main", "exposureHeld": true, "notes": [],
            "motion": { "file": "motion.csv", "clock": "frames", "reference": "first" },
            "frames": [
                { "file": "001-main.dng", "width": 64, "height": 48, "time": 1, "rotation": rotation, "yaw": 0,
                  "pitch": 0, "burst": [ { "file": "001-main-b01.dng", "time": 1, "rotation": rotation } ] },
                { "file": "002-main.dng", "width": 64, "height": 48, "time": 2, "rotation": rotation, "yaw": 0.5,
                  "pitch": 0 }
            ]
        });
        let at = |f: &str| format!("Tonalité/Shots/{pano}/{f}");
        vec![
            (at("001-main.dng"), b"one".to_vec()),
            (at("panorama.json"), record.to_string().into_bytes()),
            (at("motion.csv"), b"t,qw\n".to_vec()),
            (at("001-main-b01.dng"), b"burst".to_vec()),
            (at("002-main.dng"), b"two".to_vec()),
        ]
    }

    /// Merge on arrival: the package arrives file by file into this server's storage (`receiving`, with what is still
    /// to come), the last one starts the merge, and the merge is filed in the photo folder on the package's day as
    /// `merged_<package>.dng`, known by its key; sent again, every file is here, and one of another size is refused.
    #[tokio::test]
    async fn a_package_is_merged_on_arrival() {
        let pano = "pano-20261220-101010";
        let s = server().await;
        let files = package(pano);
        let plan = s.plan(&files, "arrival").await;
        assert_eq!(plan["counts"]["panoramas"], 1, "{plan}");
        let e = plan["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == "panorama.json")
            .unwrap();
        assert_eq!(
            (e["kind"].as_str(), e["to"].as_str(), e["merge"].as_str()),
            (Some("panorama"), Some("panoramas"), Some("arrival"))
        );
        assert_eq!(e["dest"], format!("{pano}/panorama.json"));
        let first = s.send(&plan, &files[0].0, &files[0].1).await;
        assert_eq!(first["panorama"]["state"], "receiving", "{first}");
        assert_eq!(first["panorama"]["missing"], json!(["panorama.json"]));
        let second = s.send(&plan, &files[1].0, &files[1].1).await;
        assert_eq!(
            second["panorama"]["missing"],
            json!(["motion.csv", "001-main-b01.dng", "002-main.dng"])
        );
        for (p, b) in &files[2..] {
            s.send(&plan, p, b).await;
        }
        let state = s.tmp.path().join("state/panoramas").join(pano);
        for (p, b) in &files {
            let name = p.rsplit('/').next().unwrap();
            assert_eq!(&std::fs::read(state.join(name)).unwrap(), b);
        }
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "merged", "{v}");
        assert_eq!(std::fs::read(s.merged(pano)).unwrap(), b"merged DNG");
        assert_eq!(
            v["result"]["path"],
            format!("2026/12.December/2026-12-20/merged_{pano}.dng")
        );
        assert_eq!(
            v["result"]["key"],
            tonality_xmp::sha1_file(&s.merged(pano)).unwrap()
        );
        assert!(!state.join(OUT).exists(), "nothing left of the merge here");
        // Nothing of it in the photo folder's staging.
        assert_eq!(
            std::fs::read_dir(s.photos.join(crate::intake::STAGING))
                .unwrap()
                .count(),
            0
        );
        let (_, all) = s.json("GET", "/api/panoramas", Value::Null).await;
        assert_eq!(all["panoramas"][0]["id"], pano);
        // A file of it back, and a range of one.
        let (st, _, body) = s
            .call(
                "GET",
                &format!("/api/panoramas/{pano}/files/motion.csv"),
                Body::empty(),
                &[("range", "bytes=1-2".into())],
            )
            .await;
        assert_eq!(
            (st, body.as_slice()),
            (StatusCode::PARTIAL_CONTENT, &b",q"[..])
        );
        let (st, _, _) = s
            .call(
                "GET",
                &format!("/api/panoramas/{pano}/files/.tonality.json"),
                Body::empty(),
                &[],
            )
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        // Merged already: not again.
        let (st, _) = s
            .json("POST", &format!("/api/panoramas/{pano}/merge"), Value::Null)
            .await;
        assert_eq!(st, StatusCode::CONFLICT);
        // Sent again: here; another file of a name it has: refused, never replaced.
        let again = s.plan(&files, "arrival").await;
        assert_eq!(again["counts"]["here"], files.len(), "{again}");
        let mut other = files.clone();
        other[0].1 = b"another".to_vec();
        let again = s.plan(&other, "arrival").await;
        let e = &again["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == other[0].0)
            .unwrap();
        assert_eq!(e["state"], "refused");
        assert!(e["why"].as_str().unwrap().contains("never replaced"), "{e}");
    }

    /// Merge later: the whole package waits `ready`; changing the choice to `arrival` merges it then. A merge that
    /// fails says why, and started again it is merged.
    #[tokio::test]
    async fn later_waits_and_a_failure_can_be_tried_again() {
        let pano = "pano-20261220-111111";
        let s = server().await;
        let files = package(pano);
        let plan = s.plan(&files, "later").await;
        for (p, b) in &files {
            s.send(&plan, p, b).await;
        }
        let (_, v) = s
            .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
            .await;
        assert_eq!(
            (v["state"].as_str(), v["merge"].as_str()),
            (Some("ready"), Some("later")),
            "{v}"
        );
        assert_eq!(v["missing"], json!([]));
        assert_eq!(v["files"].as_array().unwrap().len(), files.len());
        assert!(!s.merged(pano).exists());

        *s.does.lock().unwrap() = Does::Fails;
        let (st, v) = s
            .json(
                "PUT",
                &format!("/api/panoramas/{pano}"),
                json!({ "merge": "arrival" }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(v["merge"], "arrival");
        let v = s.settled(pano).await;
        assert_eq!(
            (v["state"].as_str(), v["error"].as_str()),
            (Some("failed"), Some("No two frames overlap.")),
            "{v}"
        );
        assert!(!s.merged(pano).exists());

        *s.does.lock().unwrap() = Does::Writes;
        let (st, v) = s
            .json("POST", &format!("/api/panoramas/{pano}/merge"), Value::Null)
            .await;
        assert_eq!(st, StatusCode::ACCEPTED, "{v}");
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "merged", "{v}");
        assert!(v.get("error").is_none(), "{v}");
        assert!(s.merged(pano).is_file());
    }

    /// A merge given up is cancelled, nothing filed; one not under way can't be; a package not all here can't be
    /// merged.
    #[tokio::test]
    async fn a_merge_can_be_given_up() {
        let pano = "pano-20261220-121212";
        let s = server().await;
        let files = package(pano);
        let plan = s.plan(&files, "later").await;
        for (p, b) in &files[..2] {
            s.send(&plan, p, b).await;
        }
        let (st, _) = s
            .json("POST", &format!("/api/panoramas/{pano}/merge"), Value::Null)
            .await;
        assert_eq!(st, StatusCode::CONFLICT, "files still to come");
        for (p, b) in &files[2..] {
            s.send(&plan, p, b).await;
        }
        let (st, _) = s
            .json(
                "DELETE",
                &format!("/api/panoramas/{pano}/merge"),
                Value::Null,
            )
            .await;
        assert_eq!(st, StatusCode::CONFLICT, "nothing to give up");
        *s.does.lock().unwrap() = Does::Holds;
        let (st, _) = s
            .json("POST", &format!("/api/panoramas/{pano}/merge"), Value::Null)
            .await;
        assert_eq!(st, StatusCode::ACCEPTED);
        for _ in 0..400 {
            let (_, v) = s
                .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
                .await;
            if v["state"] == "merging" {
                assert_eq!(v["stage"], "stitching");
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let (st, v) = s
            .json(
                "DELETE",
                &format!("/api/panoramas/{pano}/merge"),
                Value::Null,
            )
            .await;
        assert_eq!(
            (st, v["state"].as_str()),
            (StatusCode::OK, Some("cancelled")),
            "{v}"
        );
        tokio::time::sleep(POLL * 5).await;
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "cancelled", "{v}");
        assert!(!s.merged(pano).exists());
        let (st, _) = s
            .json("GET", "/api/panoramas/pano-nothing", Value::Null)
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }
}
