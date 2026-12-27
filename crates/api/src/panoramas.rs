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
//! That first merge is the phone's way (`tonality_merge::ways::Way::Phone`): the picture the phone made, or would
//! make. Once it is filed, two more can be asked for (the owner, 2026-12-23: "Offer a choice to the user after they
//! received their render from the server to either have the same, but higher resolution, or the server's better
//! render, at the cost of compute that not everyone can afford"): `larger`, the same picture at the frames' own
//! scale, and `server`, this server's own merge. Each is a photo of its own, filed beside the first as
//! `merged_<package>_larger.dng` and `merged_<package>_server.dng` with its own key; the first is never replaced.
//! A single package's answer says what each would be and what memory it needs, as the worker says it
//! (`/v1/panorama/ways`). The server's own merge keeps straight lines straight wherever the phone's does (the
//! owner, 2026-12-23: "I did choose flat as the default"), and where the worker offers it, `cylinder` is the same
//! merge on a cylinder, for less memory and a smaller file (`merged_<package>_cylinder.dng`; the owner: "I would
//! once again give the option to the user").
//!
//! A phone that merged the package sends its own picture instead of the frames (the owner, 2026-12-24: "I would send
//! the finished panorama and its seam map instead of the original files"): `merged_<package>.dng`, with `merge.json`
//! and `panorama.json`. That picture is the first merge, filed as it is; nothing is merged here. The further ways need
//! the frames, which can be sent after (`unsent` names those not here). A burst's kept frames are never waited for
//! unless the plan announced them.
//!
//! Where a package stands is kept beside its files, in `<package>/.tonality.json`: whose it is, the choice, the state
//! (`receiving`, `ready`, `queued`, `merging`, `merged`, `failed`, `cancelled`), the files still to come, the merge's
//! progress, why it failed, and where its DNG went; then the same for each further way asked for (`renders`). A
//! package is its sender's (`push::owner`), and the person's who sent it, from the browser or their phone alike.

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
use tonality_merge::package::{self, Package};
use tonality_merge::ways::Way;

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
/// The merge as the worker writes it one way, in the package's folder, before it is filed: `.merged.dng` for the
/// first, `.merged_larger.dng`, `.merged_server.dng`.
fn out_name(way: Way) -> String {
    format!(".merged{}.dng", way.suffix())
}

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

/// A merged picture as the worker said it (`/v1/panorama/merge/{id}`'s `made`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// The method that made it.
    #[serde(default)]
    pub method: String,
    /// The larger way: how many times larger than the phone's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<f64>,
}

/// One merge of a package, where it stands: the first (the phone's way), whose fields the record keeps at its top
/// as it did before there were ways, or a further one (`Render`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Going {
    state: Standing,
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
    /// The picture, as the worker said it once merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    made: Option<Picture>,
}

impl Going {
    fn new(state: Standing) -> Self {
        Going {
            state,
            progress: 0.0,
            stage: None,
            error: None,
            result: None,
            job: None,
            made: None,
        }
    }

    fn under_way(&self) -> bool {
        matches!(self.state, Standing::Queued | Standing::Merging)
    }
}

/// A further way the package was asked to be merged, after its first.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Render {
    way: Way,
    #[serde(flatten)]
    going: Going,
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
    /// The day it is filed under, `yyyy-mm-dd`: the plan's for its files (`push::Planned::day`).
    day: String,
    /// The files its record names that aren't here yet; `panorama.json` until it is.
    #[serde(default)]
    missing: Vec<String>,
    /// The phone's own merge came with it: its first merge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    finished: bool,
    /// Of a package whole without them, the files a merge here would need: the phone sent its own merge instead.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unsent: Vec<String>,
    /// Where the package stands, and its first merge: `state`, `progress`, `stage`, `error`, `result`, `job`, `made`.
    #[serde(flatten)]
    first: Going,
    /// The further ways asked for, each where it stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    renders: Vec<Render>,
}

impl Record {
    /// The merge one way: the first, or the further one if it was asked for.
    fn going(&self, way: Way) -> Option<&Going> {
        match way {
            Way::Phone => Some(&self.first),
            _ => self.renders.iter().find(|x| x.way == way).map(|x| &x.going),
        }
    }

    fn going_mut(&mut self, way: Way) -> Option<&mut Going> {
        match way {
            Way::Phone => Some(&mut self.first),
            _ => self
                .renders
                .iter_mut()
                .find(|x| x.way == way)
                .map(|x| &mut x.going),
        }
    }

    /// Whether a further way can be asked for at all: once the first is filed; this server's own also where the
    /// first failed, its matching being another.
    fn further(&self, way: Way) -> bool {
        self.first.state == Standing::Merged
            || (way == Way::Server && self.first.state == Standing::Failed)
    }

    /// Why merging it `way` can't start now, if it can't.
    fn held(&self, way: Way) -> Option<String> {
        if self.first.state == Standing::Receiving {
            return Some(format!(
                "It isn't all here yet: {} of its files are still to come.",
                self.missing.len()
            ));
        }
        if way == Way::Phone {
            return match self.first.state {
                Standing::Queued | Standing::Merging => Some("It is being merged already.".into()),
                Standing::Merged => Some("It is merged already.".into()),
                _ => None,
            };
        }
        if !self.further(way) {
            return Some(
                "It is merged as the phone would first: another way is offered once that is done."
                    .into(),
            );
        }
        match self.going(way).map(|g| g.state) {
            Some(Standing::Queued | Standing::Merging) => {
                Some("It is being merged that way already.".into())
            }
            Some(Standing::Merged) => Some("It is merged that way already.".into()),
            _ if !self.unsent.is_empty() => Some(
                "The phone sent the picture it made, not its frames: send them from the phone first."
                    .into(),
            ),
            _ => None,
        }
    }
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
/// The merges under way in this process, by the package's folder and the way: one kept as `queued` or `merging`
/// that isn't here stopped with it. (By folder, not name: the tests run several servers in one process.)
static RUNNING: LazyLock<Mutex<HashSet<(PathBuf, Way)>>> = LazyLock::new(Default::default);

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
    let running = RUNNING.lock().unwrap();
    for way in Way::ALL {
        if let Some(g) = r.going_mut(way)
            && g.under_way()
            && !running.contains(&(dir.to_path_buf(), way))
        {
            g.state = Standing::Failed;
            g.error = Some("The merge stopped when this server did: start it again.".into());
            g.job = None;
        }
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

/// The files the package's first merge waits for, not in `dir` yet, or why the record doesn't read: `panorama.json`
/// until it is here; then the phone's own merge, where a plan announced it, and no frame; else the record's files, a
/// burst's kept frames only where a plan announced them.
fn missing(dir: &FsPath) -> Result<Vec<String>, String> {
    if !dir.join(package::FILE).is_file() {
        return Ok(vec![package::FILE.to_string()]);
    }
    let record = Package::read(dir)?;
    if package::finished(dir).is_some() {
        return Ok(vec![]);
    }
    let coming = announced(dir).unwrap_or_default();
    if let Some(name) = package::finished_name(dir).filter(|n| coming.contains(n)) {
        return Ok(vec![name]);
    }
    let needed = record.needed();
    let mut out: Vec<String> = record
        .files()
        .into_iter()
        .filter(|f| !dir.join(f).is_file() && (needed.contains(f) || coming.contains(f)))
        .collect();
    out.dedup();
    Ok(out)
}

/// The files a merge here needs that aren't in `dir`.
fn unsent(dir: &FsPath) -> Vec<String> {
    let needed = Package::read(dir).map(|p| p.needed()).unwrap_or_default();
    needed
        .into_iter()
        .filter(|f| !dir.join(f).is_file())
        .collect()
}

/// `r` brought up to what has arrived, while it is still arriving.
fn refresh(dir: &FsPath, r: &mut Record) {
    settle(dir, r);
    // Once it is whole: the frames may still come after the phone's own merge is filed.
    r.finished = package::finished(dir).is_some();
    r.unsent = match r.first.state {
        Standing::Receiving => vec![],
        _ => unsent(dir),
    };
}

fn settle(dir: &FsPath, r: &mut Record) {
    if !matches!(r.first.state, Standing::Receiving | Standing::Ready) {
        return;
    }
    match missing(dir) {
        Ok(m) => {
            r.first.state = if m.is_empty() {
                Standing::Ready
            } else {
                Standing::Receiving
            };
            r.missing = m;
            r.first.error = None;
        }
        Err(e) => {
            r.first.state = Standing::Failed;
            r.first.error = Some(format!("Its record doesn't read: {e}"));
        }
    }
}

/// Whether `package` may take files from `owner`, `person`: it is new, or theirs.
/// What a plan said each package is about to receive (`push::plan`): kept as `.announced` in its folder, every file
/// of it the plan has to send or found here, `merge.json` among them when the phone merged it. Merge on arrival waits
/// for all of them, so a package's first merge is drawn as the phone decided rather than decided here because
/// `panorama.json` came before `merge.json`. A merge asked for by hand needs only what `panorama.json` names.
const ANNOUNCED: &str = ".announced";

pub(crate) async fn announce(app: &App, plan: &[crate::push::Planned]) {
    use std::collections::BTreeMap;
    let mut by: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for p in plan.iter().filter(|p| {
        p.kind == crate::push::Kind::Panorama
            && matches!(
                p.state,
                crate::push::Standing::Send | crate::push::Standing::Here
            )
    }) {
        if let Some(pkg) = p.package.as_deref() {
            let rel = if p.within.is_empty() {
                p.name.clone()
            } else {
                format!("{}/{}", p.within, p.name)
            };
            by.entry(pkg).or_default().push(rel);
        }
    }
    let _g = LOCK.lock().await;
    for (pkg, files) in by {
        let Some(dir) = dir_of(app, pkg) else {
            continue;
        };
        if std::fs::create_dir_all(&dir).is_ok()
            && let Ok(text) = serde_json::to_vec(&files)
        {
            let _ = std::fs::write(dir.join(ANNOUNCED), text);
        }
    }
}

/// The files the last plan announced for the package in `dir`; `None` where no plan said.
fn announced(dir: &FsPath) -> Option<Vec<String>> {
    serde_json::from_slice(&std::fs::read(dir.join(ANNOUNCED)).ok()?).ok()
}

/// Whether every file the last plan announced for the package in `dir` is here (true where no plan said).
fn announced_here(dir: &FsPath) -> bool {
    announced(dir).is_none_or(|files| {
        files
            .iter()
            .all(|f| f.split('/').all(plain) && dir.join(f).is_file())
    })
}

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

/// A package's ways as the routes answer them, `[{ way, state, … }]`: each merge asked for where it stands
/// (`progress` and `stage` under way, `error`, `result`, the picture's `width` and `height` once made), the first
/// `offered` while it waits to be asked; and, with what the worker `offers` (`/v1/panorama/ways`, asked for a single
/// package's answer), each way that can be asked for now as `offered`, with the `width`, `height` and `times` it
/// would have where they are known, the memory it `needs` and whether that `fits` what is free. None while files
/// are still to come.
fn ways_view(r: &Record, offers: Option<&Value>) -> Vec<Value> {
    let mut out = vec![];
    if r.first.state == Standing::Receiving {
        return out;
    }
    for way in Way::ALL {
        let offer = offers
            .and_then(|o| o["ways"].as_array())
            .and_then(|l| l.iter().find(|w| w["way"] == way.name()));
        let going = r.going(way).filter(|g| g.state != Standing::Ready);
        // What can be asked for now is said with what it would be.
        let open = r.held(way).is_none();
        let mut e = match going {
            Some(g) => {
                let mut e = json!({ "way": way, "state": g.state });
                if g.under_way() {
                    e["progress"] = json!(g.progress);
                }
                for (k, x) in [
                    ("stage", json!(g.stage)),
                    ("error", json!(g.error)),
                    ("result", json!(g.result)),
                ] {
                    if !x.is_null() {
                        e[k] = x;
                    }
                }
                if let Some(p) = g.made.as_ref().filter(|_| g.state == Standing::Merged) {
                    e["width"] = json!(p.width);
                    e["height"] = json!(p.height);
                    if let Some(t) = p.times {
                        e["times"] = json!(t);
                    }
                }
                e
            }
            None if open && (way == Way::Phone || offer.is_some()) => {
                json!({ "way": way, "state": "offered" })
            }
            None => continue,
        };
        // The phone's own merge is filed, not made: it needs nothing.
        if let Some(o) = offer.filter(|_| open && !(way == Way::Phone && r.finished)) {
            for k in ["width", "height", "times", "needs", "fits"] {
                if !o[k].is_null() {
                    e[k] = o[k].clone();
                }
            }
        }
        out.push(e);
    }
    out
}

/// Whether the worker's offers would add anything to the package's answer: some way can be asked for now.
fn wants_offers(r: &Record) -> bool {
    Way::ALL.into_iter().any(|way| r.held(way).is_none())
}

/// What each way would make of the package in `dir`, asked of the worker: `{ free, ways: [{ way, width?, height?,
/// times?, needs, fits }] }`; `None` when it doesn't answer.
async fn offers(app: &App, dir: &FsPath) -> Option<Value> {
    let r = app
        .http
        .post(app.worker("/v1/panorama/ways"))
        .timeout(Duration::from_secs(5))
        .json(&json!({ "dir": dir }))
        .send()
        .await
        .ok()
        .filter(|r| r.status().is_success())?;
    r.json::<Value>().await.ok()
}

/// A package as the routes answer it: `{ id, owner, merge, state, day, missing, files, progress, stage?, error?,
/// result?, made?, finished?, unsent?, ways }`: `state` to `result` the package's and its first merge's, `made` that
/// picture's size, `finished` and `unsent` the phone's own merge sent in place of its frames, `ways` every merge of it
/// asked for (`ways_view`; a single package's answer adds the ways on offer, and `memoryFree`).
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
        "state": r.first.state,
        "day": r.day,
        "missing": r.missing,
        "files": files,
        "progress": r.first.progress,
        "ways": ways_view(r, None),
    });
    if r.finished {
        v["finished"] = json!(true);
    }
    if !r.unsent.is_empty() {
        v["unsent"] = json!(r.unsent);
    }
    for (k, x) in [
        ("stage", json!(r.first.stage)),
        ("error", json!(r.first.error)),
        ("result", json!(r.first.result)),
        ("made", json!(r.first.made)),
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
            day: from.day.clone(),
            missing: vec![],
            finished: false,
            unsent: vec![],
            first: Going::new(Standing::Receiving),
            renders: vec![],
        });
        refresh(&dir, &mut r);
        save(&dir, &r);
        r.first.state == Standing::Ready && r.merge == Merge::Arrival && announced_here(&dir)
    };
    if start && let Err((_, why)) = begin(app, package, Way::Phone).await {
        tracing::info!("panoramas: {package} not merged on arrival: {why}");
    }
    let _g = LOCK.lock().await;
    load(&dir).map(|r| view(&dir, &r))
}

/// Start merging `package` one `way`: it is whole; the first (`Way::Phone`) not merging nor merged; a further one
/// once the first is filed, and not merging nor merged that way itself (`Record::held`).
async fn begin(app: &Arc<App>, package: &str, way: Way) -> Result<(), (StatusCode, String)> {
    let dir = dir_of(app, package).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    let _g = LOCK.lock().await;
    let mut r = load(&dir).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    if let Some(why) = r.held(way) {
        return Err((StatusCode::CONFLICT, why));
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
    match way {
        Way::Phone => {
            r.missing = vec![];
            r.first = Going::new(Standing::Queued);
        }
        _ => {
            r.renders.retain(|x| x.way != way);
            r.renders.push(Render {
                way,
                going: Going::new(Standing::Queued),
            });
            r.renders.sort_by_key(|x| x.way);
        }
    }
    RUNNING.lock().unwrap().insert((dir.clone(), way));
    save(&dir, &r);
    let (app, package) = (app.clone(), package.to_string());
    crate::person::spawn(async move {
        run(&app, &package, &dir, way).await;
        RUNNING.lock().unwrap().remove(&(dir, way));
    });
    Ok(())
}

/// How a merge by the worker ended.
enum Ended {
    /// With the picture as the worker said it.
    Merged(Option<Picture>),
    Failed(String),
    Cancelled,
}

/// `f` applied to the package's merge `way`, in its record, while it is under way (not given up meanwhile); whether
/// it was.
async fn while_merging(dir: &FsPath, way: Way, f: impl FnOnce(&mut Going)) -> bool {
    let _g = LOCK.lock().await;
    let Some(mut r) = load(dir) else {
        return false;
    };
    let Some(g) = r.going_mut(way).filter(|g| g.under_way()) else {
        return false;
    };
    f(g);
    save(dir, &r);
    true
}

/// The merge asked of the worker, followed to its end.
async fn by_worker(app: &App, dir: &FsPath, out: &FsPath, way: Way) -> Ended {
    let resp = app
        .http
        .post(app.worker("/v1/panorama/merge"))
        .json(&json!({ "dir": dir, "out": out, "way": way }))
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
    if !while_merging(dir, way, |g| g.job = Some(id.clone())).await {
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
            Some("merged") => {
                return Ended::Merged(serde_json::from_value(v["made"].clone()).ok());
            }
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
                let going = while_merging(dir, way, |g| {
                    if merging {
                        g.state = Standing::Merging;
                    }
                    g.progress = v["progress"].as_f64().unwrap_or(g.progress);
                    g.stage = v["stage"].as_str().map(str::to_string).or(g.stage.take());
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

/// The phone's own merge as `merge.json` beside it says it, where that came with it and reads.
fn phones_picture(dir: &FsPath) -> Option<Picture> {
    let d = tonality_merge::stitch::Decided::read(dir)?;
    Some(Picture {
        width: d.solution.width,
        height: d.solution.height,
        method: d.method,
        times: None,
    })
}

/// Merge the package in `dir` one `way`, file the DNG, and keep how it ended. The phone's way of a package whose
/// merge the phone sent is that file, which stays with the package.
async fn run(app: &Arc<App>, package: &str, dir: &FsPath, way: Way) {
    let own = (way == Way::Phone)
        .then(|| package::finished(dir))
        .flatten();
    let written = dir.join(out_name(way));
    let _ = std::fs::remove_file(&written);
    let (out, ended) = match own {
        Some(f) => (f, Ended::Merged(phones_picture(dir))),
        None => (written.clone(), by_worker(app, dir, &written, way).await),
    };
    // Given up meanwhile: nothing is filed.
    let (day, wanted) = {
        let _g = LOCK.lock().await;
        let r = load_running(dir);
        (
            r.as_ref().map(|r| r.day.clone()).unwrap_or_default(),
            r.is_some_and(|r| r.going(way).is_some_and(Going::under_way)),
        )
    };
    let filed = match ended {
        Ended::Merged(_) if !wanted => None,
        Ended::Merged(_) if out.is_file() => Some(file_merge(app, package, &out, &day, way).await),
        Ended::Merged(_) => Some(Err("The worker wrote no DNG.".to_string())),
        _ => None,
    };
    let _ = std::fs::remove_file(&written);
    let _g = LOCK.lock().await;
    let Some(mut r) = load_running(dir) else {
        return;
    };
    let Some(g) = r.going_mut(way) else {
        return;
    };
    match (ended, filed) {
        (Ended::Merged(made), Some(Ok((f, note)))) => {
            g.state = Standing::Merged;
            g.progress = 1.0;
            g.error = note;
            g.result = Some(f);
            g.made = made;
        }
        (_, Some(Err(why))) | (Ended::Failed(why), None) => {
            g.state = Standing::Failed;
            g.error = Some(why);
        }
        _ => g.state = Standing::Cancelled,
    }
    g.stage = None;
    g.job = None;
    tracing::info!("panoramas: {package} {}: {:?}", way.name(), g.state);
    save(dir, &r);
}

/// The record as `load` reads it, while this process still runs its merge (not made `failed` for it).
fn load_running(dir: &FsPath) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(dir.join(STATE)).ok()?).ok()
}

/// The merge at `out` filed in the photos' folder on `day`, as a photo sent here now is (`push::photo_dir`,
/// `push::free_place`), as `merged_<package>.dng` (the first) or `merged_<package>_larger.dng`,
/// `merged_<package>_server.dng` beside it, and known by its key; a note where it was filed but not read.
async fn file_merge(
    app: &Arc<App>,
    package: &str,
    out: &FsPath,
    day: &str,
    way: Way,
) -> Result<(Filed, Option<String>), String> {
    #[cfg(feature = "intake")]
    {
        // The photos' folder and scheme now (`storage`, Settings → Storage), as a photo sent now goes.
        let (dir, root, _) = crate::push::photo_dir(app, None, day)?;
        let name = format!("merged_{package}{}.dng", way.suffix());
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
        tracing::info!(
            "panoramas: {package} merged ({}), filed at {path}",
            way.name()
        );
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
        let _ = (app, package, out, day, way);
        Err(
            "This server has no folder for photos (module intake): the merge can't be filed."
                .into(),
        )
    }
}

/// Give up the merge of `package` under way: `way`'s, or every one where none is said.
async fn stop(app: &App, package: &str, way: Option<Way>) -> Result<(), (StatusCode, String)> {
    let dir = dir_of(app, package).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
    let jobs = {
        let _g = LOCK.lock().await;
        let mut r = load(&dir).ok_or((StatusCode::NOT_FOUND, "No such panorama.".into()))?;
        let mut any = false;
        let mut jobs = vec![];
        for w in Way::ALL {
            if way.is_some_and(|only| only != w) {
                continue;
            }
            if let Some(g) = r.going_mut(w).filter(|g| g.under_way()) {
                g.state = Standing::Cancelled;
                g.stage = None;
                jobs.extend(g.job.clone());
                any = true;
            }
        }
        if !any {
            return Err((StatusCode::CONFLICT, "It isn't being merged.".into()));
        }
        save(&dir, &r);
        jobs
    };
    for id in jobs {
        let _ = app
            .http
            .delete(app.worker(&format!("/v1/panorama/merge/{id}")))
            .send()
            .await;
    }
    Ok(())
}

/// What `/api/device/capabilities` says of panoramas: `{ receive, finished, merge, ways }`, `finished` whether the
/// phone's own merge of a package is taken in place of its frames, and a burst's kept frames not waited for; `merge`
/// whether this server's worker merges them (`/v1/capabilities`' `panoramaMerge`), `ways` the ways it can
/// (`panoramaWays`: `phone`, the first, then `larger` and `server`, asked for once the first is filed); none where it
/// merges none.
pub async fn capabilities(app: &App) -> Value {
    let said = app
        .http
        .get(app.worker("/v1/capabilities"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .ok()
        .filter(|r| r.status().is_success());
    let said = match said {
        Some(r) => r.json::<Value>().await.unwrap_or(Value::Null),
        None => Value::Null,
    };
    let merge = said["panoramaMerge"].as_bool().unwrap_or(false);
    // A worker that merges and names no way (an older one) merges the phone's way.
    let ways = match (&said["panoramaWays"], merge) {
        (Value::Array(w), true) => json!(w),
        (_, true) => json!([Way::Phone]),
        _ => json!([]),
    };
    json!({ "receive": true, "finished": cfg!(feature = "intake"), "merge": merge, "ways": ways })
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

/// One package, with the ways on offer as the worker says them (`ways_view`) and the memory free there
/// (`memoryFree`, bytes, where it says).
async fn answer(app: &App, device: &Option<Extension<Device>>, id: &str) -> Response {
    let (dir, wants) = {
        let _g = LOCK.lock().await;
        match theirs(app, device, id) {
            Ok((dir, r)) => (dir, wants_offers(&r)),
            Err(r) => return *r,
        }
    };
    // Asked without the lock: the worker reads the package's record and what the phone decided.
    let offered = if wants { offers(app, &dir).await } else { None };
    let _g = LOCK.lock().await;
    match theirs(app, device, id) {
        Ok((dir, r)) => {
            let mut v = view(&dir, &r);
            if let Some(o) = &offered {
                v["ways"] = json!(ways_view(&r, Some(o)));
                if !o["free"].is_null() {
                    v["memoryFree"] = o["free"].clone();
                }
            }
            Json(v).into_response()
        }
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
        r.first.state == Standing::Ready && r.merge == Merge::Arrival && announced_here(&dir)
    };
    if start && let Err((_, why)) = begin(&app, &id, Way::Phone).await {
        tracing::info!("panoramas: {id} not merged: {why}");
    }
    answer(&app, &device, &id).await
}

/// What `POST …/merge` may say: which way, the phone's where nothing is said.
#[derive(Default, Deserialize)]
pub struct Asked {
    #[serde(default)]
    pub way: Way,
}

#[derive(Default, Deserialize)]
pub struct Which {
    #[serde(default)]
    pub way: Option<Way>,
}

/// `POST /api/panoramas/{id}/merge { way? }` — merge it now, the phone's `way` where none is said (no body, or
/// `{}`): `202` and the package (`queued`); `409` while files of it are still to come, or it is merging or merged.
/// `way: "larger"` or `"server"`, once the first is filed: another picture beside it (`ways` in the package says
/// which are on offer, and what each needs); `409` before that, while it is merging or merged that way, or when
/// there is nothing larger to make; `422` for a way this server doesn't know.
pub async fn start(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let way = if body.iter().all(u8::is_ascii_whitespace) {
        Way::Phone
    } else {
        match serde_json::from_slice::<Option<Asked>>(&body) {
            Ok(asked) => asked.unwrap_or_default().way,
            Err(_) => {
                return refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "The way to merge it is one of phone, larger, server, cylinder.",
                );
            }
        }
    };
    let dir = {
        let _g = LOCK.lock().await;
        match theirs(&app, &device, &id) {
            Ok((dir, r)) => {
                if let Some(why) = r.held(way) {
                    return refuse(StatusCode::CONFLICT, &why);
                }
                dir
            }
            Err(r) => return *r,
        }
    };
    // A further way is one the worker offers of this package: the larger only where there is a larger to make.
    if way != Way::Phone {
        let Some(offered) = offers(&app, &dir).await else {
            return refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "This server's worker isn't answering: it can't be merged now.",
            );
        };
        let there = offered["ways"]
            .as_array()
            .is_some_and(|l| l.iter().any(|w| w["way"] == way.name()));
        if !there {
            return refuse(
                StatusCode::CONFLICT,
                match way {
                    Way::Larger => {
                        "There is no larger picture to make of it: the phone's is as large as its frames, or as \
                         this server's memory allows now, or the phone decided nothing of it."
                    }
                    Way::Cylinder => {
                        "There is no cylinder to make of it: this server's own merge of it is flat without being \
                         asked, or is on a cylinder already, or the phone decided nothing of it."
                    }
                    _ => "This server doesn't merge it that way.",
                },
            );
        }
    }
    if let Err((status, why)) = begin(&app, &id, way).await {
        return refuse(status, &why);
    }
    let mut r = answer(&app, &device, &id).await;
    *r.status_mut() = StatusCode::ACCEPTED;
    r
}

/// `DELETE /api/panoramas/{id}/merge[?way=…]` — give the merge up, `way`'s or every one under way: the package
/// (`cancelled`); `409` when none is under way.
pub async fn cancel(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
    axum::extract::Query(which): axum::extract::Query<Which>,
) -> Response {
    {
        let _g = LOCK.lock().await;
        if let Err(r) = theirs(&app, &device, &id) {
            return *r;
        }
    }
    if let Err((status, why)) = stop(&app, &id, which.way).await {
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
pub(crate) mod tests {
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
    pub(crate) enum Does {
        /// Writes a small file where the DNG goes.
        Writes,
        /// Fails, saying why.
        Fails,
        /// Merges until it is given up.
        Holds,
    }

    /// What the stand-in worker offers of any package: the phone's way, the same half as large again, its own, for
    /// which it hasn't the memory, and its own on a cylinder, for which it has.
    pub(crate) fn offered() -> Value {
        json!({
            "free": 8_000_000_000u64,
            "ways": [
                { "way": "phone", "width": 4000, "height": 2000, "needs": 1_000_000_000u64, "fits": true },
                { "way": "larger", "width": 6000, "height": 3000, "times": 1.5, "needs": 2_000_000_000u64,
                  "fits": true },
                { "way": "server", "needs": 12_000_000_000u64, "fits": false },
                { "way": "cylinder", "needs": 7_000_000_000u64, "fits": true },
            ],
        })
    }

    /// A worker that merges as `does` says, each way a picture of its own, offers what `offers` holds, and knows
    /// any file by its SHA-1.
    pub(crate) async fn worker(does: Arc<Mutex<Does>>, offers: Arc<Mutex<Value>>) -> String {
        type Jobs = Arc<Mutex<std::collections::HashMap<String, Value>>>;
        let jobs: Jobs = Default::default();
        let (j1, j2, j3) = (jobs.clone(), jobs.clone(), jobs.clone());
        let r = Router::new()
            .route(
                "/v1/capabilities",
                get(|| async {
                    Json(json!({
                        "gpu": true, "panoramaMerge": true,
                        "panoramaWays": ["phone", "larger", "server", "cylinder"],
                    }))
                }),
            )
            .route(
                "/v1/panorama/ways",
                post(move |Json(b): Json<Value>| {
                    let offers = offers.lock().unwrap().clone();
                    async move {
                        assert!(
                            PathBuf::from(b["dir"].as_str().unwrap())
                                .join("panorama.json")
                                .is_file()
                        );
                        Json(offers)
                    }
                }),
            )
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
                        // The way as the api asks it, always said.
                        let way = b["way"].as_str().unwrap().to_string();
                        let id = crate::store::random_hex(8);
                        let state = match does {
                            Does::Writes => {
                                let (text, width) = match way.as_str() {
                                    "phone" => ("merged DNG".to_string(), 4000),
                                    way => (format!("merged DNG, {way}"), 6000),
                                };
                                std::fs::write(&out, text).unwrap();
                                json!({
                                    "id": id, "state": "merged", "progress": 1.0,
                                    "made": { "way": way, "width": width, "height": width / 2,
                                              "method": "Tonalité stitch 1", "asDecided": way == "phone" },
                                })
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
        offers: Arc<Mutex<Value>>,
        routes: Router,
    }

    async fn server() -> Server {
        let tmp = tempfile::tempdir().unwrap();
        let photos = tmp.path().join("photos");
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&photos).unwrap();
        std::fs::create_dir_all(&videos).unwrap();
        let does = Arc::new(Mutex::new(Does::Writes));
        let offers = Arc::new(Mutex::new(offered()));
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.server.cache_dir = tmp.path().join("cache");
        config.server.worker_url = worker(does.clone(), offers.clone()).await;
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
            offers,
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

        /// The package once it is no longer `queued` nor `merging`, any way.
        async fn settled(&self, id: &str) -> Value {
            let going = |v: &Value| matches!(v["state"].as_str(), Some("queued" | "merging"));
            for _ in 0..400 {
                let (st, v) = self
                    .json("GET", &format!("/api/panoramas/{id}"), Value::Null)
                    .await;
                assert_eq!(st, StatusCode::OK, "{id}: {v}");
                if !going(&v) && !v["ways"].as_array().is_some_and(|w| w.iter().any(going)) {
                    return v;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("{id} never settled");
        }

        fn merged(&self, pano: &str) -> PathBuf {
            self.merged_as(pano, "")
        }

        /// Where a further way's picture is filed: beside the first, by its suffix.
        fn merged_as(&self, pano: &str, suffix: &str) -> PathBuf {
            self.photos.join(format!(
                "2026/12.December/2026-12-20/merged_{pano}{suffix}.dng"
            ))
        }

        /// The package sent whole, to be merged on arrival or later.
        async fn sent(&self, pano: &str, merge: &str) {
            let files = package(pano);
            let plan = self.plan(&files, merge).await;
            for (p, b) in &files {
                self.send(&plan, p, b).await;
            }
        }

        async fn ask(&self, pano: &str, way: Value) -> (StatusCode, Value) {
            self.json("POST", &format!("/api/panoramas/{pano}/merge"), way)
                .await
        }

        /// A way asked for and refused: the status, and the sentence.
        async fn refused(&self, pano: &str, way: &str) -> (StatusCode, String) {
            let (st, _, body) = self
                .call(
                    "POST",
                    &format!("/api/panoramas/{pano}/merge"),
                    Body::from(json!({ "way": way }).to_string()),
                    &[("content-type", "application/json".into())],
                )
                .await;
            (st, String::from_utf8_lossy(&body).into_owned())
        }
    }

    /// The package's way `name`, as its answer has it.
    fn way<'a>(v: &'a Value, name: &str) -> &'a Value {
        v["ways"]
            .as_array()
            .and_then(|w| w.iter().find(|w| w["way"] == name))
            .unwrap_or(&Value::Null)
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

    /// What the phone sends of a package it merged: its own picture, what its merge decided, and the record.
    fn finished(pano: &str) -> Vec<(String, Vec<u8>)> {
        let case: Value =
            serde_json::from_str(include_str!("../../../contract/phone/panorama-merge.json"))
                .unwrap();
        let decided = json!({ "version": 1, "method": "Tonalité stitch 7", "notes": [],
                              "solution": case["cases"][0]["solution"] });
        let record = package(pano).remove(1);
        let at = |f: &str| format!("Tonalité/Shots/{pano}/{f}");
        vec![
            (
                at(&format!("merged_{pano}.dng")),
                b"the phone's picture".to_vec(),
            ),
            (at("merge.json"), decided.to_string().into_bytes()),
            record,
        ]
    }

    /// The phone's own merge sent in place of its frames: filed as it is, the worker asked for nothing; the further
    /// ways wait for the frames, which are sent after without the first merge being touched.
    #[tokio::test]
    async fn the_phones_own_merge_is_filed_as_it_is() {
        let pano = "pano-20261220-101011";
        let s = server().await;
        *s.does.lock().unwrap() = Does::Fails;
        let files = finished(pano);
        let plan = s.plan(&files, "arrival").await;
        // Whatever comes first, the picture and what was decided are waited for, and no frame.
        let first = s.send(&plan, &files[2].0, &files[2].1).await;
        assert_eq!(first["panorama"]["state"], "receiving", "{first}");
        assert_eq!(
            first["panorama"]["missing"],
            json!([format!("merged_{pano}.dng")])
        );
        assert!(first["panorama"]["unsent"].is_null(), "{first}");
        s.send(&plan, &files[0].0, &files[0].1).await;
        s.send(&plan, &files[1].0, &files[1].1).await;
        let v = s.settled(pano).await;
        assert_eq!(
            (&v["state"], &v["finished"]),
            (&json!("merged"), &json!(true)),
            "{v}"
        );
        assert_eq!(
            std::fs::read(s.merged(pano)).unwrap(),
            b"the phone's picture"
        );
        assert_eq!(
            v["result"]["key"],
            tonality_xmp::sha1_file(&s.merged(pano)).unwrap()
        );
        assert_eq!(v["made"]["method"], "Tonalité stitch 7", "{v}");
        assert!(v["made"]["width"].as_u64().unwrap() > 0);
        let kept = s.tmp.path().join("state/panoramas").join(pano);
        assert!(kept.join(format!("merged_{pano}.dng")).is_file());

        // Its frames are on the phone: no other way of it yet, and why.
        assert_eq!(
            v["unsent"],
            json!(["motion.csv", "001-main.dng", "002-main.dng"])
        );
        assert_eq!(v["ways"].as_array().unwrap().len(), 1, "{v}");
        let (st, why) = s.refused(pano, "larger").await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert!(why.contains("not its frames"), "{why}");

        // Sent after, but for the burst's kept frame.
        *s.does.lock().unwrap() = Does::Writes;
        let frames: Vec<_> = package(pano)
            .into_iter()
            .filter(|(p, _)| !p.ends_with("-b01.dng"))
            .collect();
        let plan = s.plan(&frames, "arrival").await;
        for (p, b) in &frames {
            s.send(&plan, p, b).await;
        }
        let v = s.settled(pano).await;
        assert!(v["unsent"].is_null(), "{v}");
        assert_eq!(v["state"], "merged");
        assert_eq!(way(&v, "larger")["state"], "offered", "{v}");
        let (st, _) = s.ask(pano, json!({ "way": "larger" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        let v = s.settled(pano).await;
        assert_eq!(way(&v, "larger")["state"], "merged", "{v}");
        assert_eq!(
            std::fs::read(s.merged(pano)).unwrap(),
            b"the phone's picture"
        );
    }

    /// The phone's own merge, to be merged later: it waits, and needs nothing of the worker to be filed.
    #[tokio::test]
    async fn the_phones_own_merge_waits_when_asked_to() {
        let pano = "pano-20261220-101012";
        let s = server().await;
        *s.does.lock().unwrap() = Does::Fails;
        let files = finished(pano);
        let plan = s.plan(&files, "later").await;
        for (p, b) in &files {
            s.send(&plan, p, b).await;
        }
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "ready", "{v}");
        assert_eq!(
            way(&v, "phone"),
            &json!({ "way": "phone", "state": "offered" })
        );
        let (st, _) = s.ask(pano, json!({})).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        assert_eq!(s.settled(pano).await["state"], "merged");
        assert_eq!(
            std::fs::read(s.merged(pano)).unwrap(),
            b"the phone's picture"
        );
    }

    /// A burst's kept frames the plan didn't announce stay on the phone: the package is whole without them.
    #[tokio::test]
    async fn a_bursts_kept_frames_are_not_waited_for() {
        let pano = "pano-20261220-101013";
        let s = server().await;
        let mut files = package(pano);
        files.retain(|(p, _)| !p.ends_with("-b01.dng"));
        let record = files.remove(1);
        files.push(record);
        let plan = s.plan(&files, "arrival").await;
        for (p, b) in &files {
            s.send(&plan, p, b).await;
        }
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "merged", "{v}");
        assert_eq!(std::fs::read(s.merged(pano)).unwrap(), b"merged DNG");
        assert!(v["finished"].is_null() && v["unsent"].is_null(), "{v}");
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
        assert!(
            !state.join(out_name(Way::Phone)).exists(),
            "nothing left of the merge here"
        );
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

    /// Merge on arrival waits for every file the plan announced: with the phone's `merge.json` in the plan, the
    /// package is `ready` once `panorama.json`'s files are here but isn't merged until `merge.json` has come too, so
    /// its first merge is drawn as the phone decided whatever order the files arrive in.
    #[tokio::test]
    async fn arrival_waits_for_the_phones_decisions() {
        let pano = "pano-20261221-111111";
        let s = server().await;
        let mut files = package(pano);
        files.push((format!("Tonalité/Shots/{pano}/merge.json"), b"{}".to_vec()));
        let plan = s.plan(&files, "arrival").await;
        let mut last = Value::Null;
        for (p, b) in &files[..files.len() - 1] {
            last = s.send(&plan, p, b).await;
        }
        assert_eq!(last["panorama"]["state"], "ready", "{last}");
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let (_, v) = s
            .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
            .await;
        assert_eq!(v["state"], "ready", "not merged before merge.json: {v}");
        let (p, b) = files.last().unwrap();
        s.send(&plan, p, b).await;
        let v = s.settled(pano).await;
        assert_eq!(v["state"], "merged", "{v}");
        // The announcement is the server's own: never served, never listed.
        let (st, _, _) = s
            .call(
                "GET",
                &format!("/api/panoramas/{pano}/files/.announced"),
                Body::empty(),
                &[],
            )
            .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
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

    /// Once the first merge is filed, the package's answer offers the two further ways with what each would be and
    /// need; each asked for is a picture of its own beside the first, with its own key, the first left as it was;
    /// one that fails says why and can be asked again; none is made twice.
    #[tokio::test]
    async fn further_ways_are_offered_once_it_is_merged() {
        let pano = "pano-20261220-131313";
        let s = server().await;
        s.sent(pano, "later").await;
        // Whole, not merged: the first is on offer, with what it needs; the others not yet.
        let (_, v) = s
            .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
            .await;
        assert_eq!(v["state"], "ready");
        assert_eq!(
            v["ways"],
            json!([{ "way": "phone", "state": "offered", "width": 4000, "height": 2000,
                     "needs": 1_000_000_000u64, "fits": true }]),
            "{v}"
        );
        assert_eq!(v["memoryFree"], 8_000_000_000u64);
        for further in ["larger", "server"] {
            let (st, why) = s.refused(pano, further).await;
            assert_eq!(st, StatusCode::CONFLICT, "{why}");
            assert!(why.contains("once that is done"), "{why}");
        }
        let (st, why) = s.refused(pano, "best").await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
        assert!(why.contains("phone, larger, server"), "{why}");
        // The phone's way, said or not, is the first merge.
        let (st, _) = s.ask(pano, json!({ "way": "phone" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        let mut v = s.settled(pano).await;
        assert_eq!(v["state"], "merged", "{v}");
        // The offers are asked of the worker on each answer, and an answer whose ask failed has none: ask again until
        // they are there (on a loaded machine one ask can miss).
        for _ in 0..2000 {
            if !way(&v, "larger").is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            v = s
                .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
                .await
                .1;
        }
        assert_eq!(v["made"]["width"], 4000);
        let first = v["result"].clone();
        assert_eq!(
            way(&v, "phone"),
            &json!({ "way": "phone", "state": "merged", "width": 4000, "height": 2000, "result": first })
        );
        assert_eq!(
            way(&v, "larger"),
            &json!({ "way": "larger", "state": "offered", "width": 6000, "height": 3000, "times": 1.5,
                     "needs": 2_000_000_000u64, "fits": true })
        );
        assert_eq!(
            way(&v, "server"),
            &json!({ "way": "server", "state": "offered", "needs": 12_000_000_000u64, "fits": false })
        );
        // What the phone is told this server does with panoramas.
        let app = App::new({
            let mut config = crate::config::Config::default();
            config.server.state_dir = s.tmp.path().join("state2");
            config.server.worker_url = worker(s.does.clone(), s.offers.clone()).await;
            config
        })
        .unwrap();
        assert_eq!(
            capabilities(&app).await,
            json!({ "receive": true, "finished": true, "merge": true,
                    "ways": ["phone", "larger", "server", "cylinder"] })
        );
        // The list says what was made, and asks the worker nothing.
        let (_, all) = s.json("GET", "/api/panoramas", Value::Null).await;
        assert_eq!(all["panoramas"][0]["ways"].as_array().unwrap().len(), 1);

        // The same, larger: a photo of its own beside the first.
        let (st, v) = s.ask(pano, json!({ "way": "larger" })).await;
        assert_eq!(st, StatusCode::ACCEPTED, "{v}");
        assert_eq!(v["state"], "merged", "the package stays merged: {v}");
        let v = s.settled(pano).await;
        let larger = way(&v, "larger");
        assert_eq!(
            (larger["state"].as_str(), larger["width"].as_u64()),
            (Some("merged"), Some(6000)),
            "{v}"
        );
        assert!(larger.get("needs").is_none(), "made: no longer on offer");
        assert_eq!(
            std::fs::read(s.merged_as(pano, "_larger")).unwrap(),
            b"merged DNG, larger"
        );
        assert_eq!(
            larger["result"]["path"],
            format!("2026/12.December/2026-12-20/merged_{pano}_larger.dng")
        );
        assert_eq!(
            larger["result"]["key"],
            tonality_xmp::sha1_file(&s.merged_as(pano, "_larger")).unwrap()
        );
        assert_ne!(larger["result"]["key"], first["key"]);
        assert_eq!(v["result"], first, "the first is as it was");
        assert_eq!(std::fs::read(s.merged(pano)).unwrap(), b"merged DNG");
        let (st, why) = s.refused(pano, "larger").await;
        assert_eq!(st, StatusCode::CONFLICT, "{why}");
        assert!(why.contains("that way already"), "{why}");

        // This server's own: it fails (its memory), says why, the package still merged; asked again, it is made.
        *s.does.lock().unwrap() = Does::Fails;
        let (st, _) = s.ask(pano, json!({ "way": "server" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        let v = s.settled(pano).await;
        let own = way(&v, "server");
        assert_eq!(
            (
                v["state"].as_str(),
                own["state"].as_str(),
                own["error"].as_str()
            ),
            (
                Some("merged"),
                Some("failed"),
                Some("No two frames overlap.")
            ),
            "{v}"
        );
        assert_eq!(own["needs"], 12_000_000_000u64, "on offer again: {v}");
        assert!(!s.merged_as(pano, "_server").exists());
        *s.does.lock().unwrap() = Does::Writes;
        let (st, _) = s.ask(pano, json!({ "way": "server" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        let v = s.settled(pano).await;
        assert_eq!(way(&v, "server")["state"], "merged", "{v}");
        assert!(way(&v, "server").get("error").is_none(), "{v}");
        assert_eq!(
            std::fs::read(s.merged_as(pano, "_server")).unwrap(),
            b"merged DNG, server"
        );
        let state = s.tmp.path().join("state/panoramas").join(pano);
        for w in Way::ALL {
            assert!(!state.join(out_name(w)).exists());
        }
        // Three photos, three keys.
        let keys: HashSet<&str> = ["phone", "larger", "server"]
            .iter()
            .map(|w| way(&v, w)["result"]["key"].as_str().unwrap())
            .collect();
        assert_eq!(keys.len(), 3);
    }

    /// A way the worker doesn't offer of a package (nothing larger to make) is refused with a sentence, nothing
    /// queued; a further way under way is given up by its name, the first left merged; where the first failed,
    /// this server's own can still be asked for. And a second package whose files are named, sized and dated as
    /// the first's is its own.
    #[tokio::test]
    async fn a_further_way_is_refused_or_given_up_alone() {
        let pano = "pano-20261220-141414";
        let s = server().await;
        s.sent(pano, "arrival").await;
        assert_eq!(s.settled(pano).await["state"], "merged");
        *s.offers.lock().unwrap() = json!({
            "free": null,
            "ways": [
                { "way": "phone", "needs": 1, "fits": true },
                { "way": "server", "needs": 2, "fits": true },
            ],
        });
        let (st, why) = s.refused(pano, "larger").await;
        assert_eq!(st, StatusCode::CONFLICT, "{why}");
        assert!(why.contains("no larger picture"), "{why}");
        let (_, v) = s
            .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
            .await;
        assert!(way(&v, "larger").is_null(), "{v}");
        assert!(v.get("memoryFree").is_none(), "{v}");

        *s.does.lock().unwrap() = Does::Holds;
        let (st, _) = s.ask(pano, json!({ "way": "server" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        for _ in 0..400 {
            let (_, v) = s
                .json("GET", &format!("/api/panoramas/{pano}"), Value::Null)
                .await;
            if way(&v, "server")["state"] == "merging" {
                assert_eq!(way(&v, "server")["stage"], "stitching");
                assert_eq!(way(&v, "server")["progress"], 0.3);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let (st, _) = s
            .json(
                "DELETE",
                &format!("/api/panoramas/{pano}/merge?way=larger"),
                Value::Null,
            )
            .await;
        assert_eq!(st, StatusCode::CONFLICT, "the larger isn't under way");
        let (st, v) = s
            .json(
                "DELETE",
                &format!("/api/panoramas/{pano}/merge?way=server"),
                Value::Null,
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(
            (v["state"].as_str(), way(&v, "server")["state"].as_str()),
            (Some("merged"), Some("cancelled")),
            "{v}"
        );
        tokio::time::sleep(POLL * 5).await;
        let v = s.settled(pano).await;
        assert_eq!(way(&v, "server")["state"], "cancelled", "{v}");
        assert!(!s.merged_as(pano, "_server").exists());
        assert!(s.merged(pano).is_file());

        // A first merge that failed: this server's own, another matching, can be asked for; the larger can't.
        let other = "pano-20261220-151515";
        *s.does.lock().unwrap() = Does::Fails;
        // Its files have the first package's names, sizes and times: they are its own all the same, sent and kept
        // in its own folder.
        let again = s.plan(&package(other), "arrival").await;
        assert_eq!(
            (
                again["counts"]["panoramas"].as_u64(),
                again["counts"]["here"].as_u64()
            ),
            (Some(1), Some(0)),
            "{again}"
        );
        s.sent(other, "arrival").await;
        assert!(
            s.tmp
                .path()
                .join("state/panoramas")
                .join(other)
                .join("002-main.dng")
                .is_file()
        );
        let mut v = s.settled(other).await;
        assert_eq!(v["state"], "failed", "{v}");
        // The offers come with an answer once the worker has been asked (on a loaded machine one ask can miss):
        // ask again until the server's way is there, as `further_ways_are_offered_once_it_is_merged` does.
        for _ in 0..2000 {
            if !way(&v, "server").is_null() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            v = s
                .json("GET", &format!("/api/panoramas/{other}"), Value::Null)
                .await
                .1;
        }
        assert_eq!(way(&v, "server")["state"], "offered", "{v}");
        let (st, _) = s.ask(other, json!({ "way": "larger" })).await;
        assert_eq!(st, StatusCode::CONFLICT);
        *s.does.lock().unwrap() = Does::Writes;
        let (st, _) = s.ask(other, json!({ "way": "server" })).await;
        assert_eq!(st, StatusCode::ACCEPTED);
        let v = s.settled(other).await;
        assert_eq!(
            (v["state"].as_str(), way(&v, "server")["state"].as_str()),
            (Some("failed"), Some("merged")),
            "{v}"
        );
        assert!(s.merged_as(other, "_server").is_file());
        assert!(!s.merged(other).exists());
    }

    /// A record kept before there were ways reads as it did, and is written with its first merge's fields where
    /// they were.
    #[test]
    fn a_record_from_before_the_ways_reads() {
        let old = json!({
            "owner": "device:1", "person": "p", "merge": "arrival", "state": "merged", "day": "2026-12-20",
            "missing": [], "progress": 1.0, "result": { "path": "a/merged_x.dng", "key": "k" },
        });
        let r: Record = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(r.first.state, Standing::Merged);
        assert_eq!(r.first.result.as_ref().unwrap().key.as_deref(), Some("k"));
        assert!(r.renders.is_empty() && r.first.made.is_none());
        assert_eq!(serde_json::to_value(&r).unwrap(), old);
        assert_eq!(r.held(Way::Phone).as_deref(), Some("It is merged already."));
        assert!(r.held(Way::Larger).is_none() && r.held(Way::Server).is_none());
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
