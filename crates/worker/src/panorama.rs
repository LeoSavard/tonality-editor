// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A panorama's package merged into one DNG (docs/VIDEO.md, "Send footage"; docs/DEVICES.md, "Panoramas"): the api
//! asks once a package sent by the phone is whole, and follows the merge here.
//!
//! `POST   /v1/panorama/merge { dir, out, way? }` → `{ state, id }`: `dir` the package's folder (its `panorama.json`
//!          and every file it names), `out` the DNG to write, absolute, in a folder that exists, not there yet,
//!          `way` one of `phone` (the default), `larger`, `server` (`tonality_merge::ways::Way`).
//! `GET    /v1/panorama/merge/{id}`        → `{ id, state, stage, progress, error, made }`, `state` one of `queued`,
//!          `merging`, `merged`, `failed`, `cancelled`; `made` once merged: `{ way, width, height, method,
//!          asDecided, times? }`.
//! `DELETE /v1/panorama/merge/{id}`        → `204`: given up; the merge stops at its next progress report.
//! `POST   /v1/panorama/ways { dir }`      → `{ free, ways: [{ way, width?, height?, times?, needs, fits }] }`:
//!          what each way would make of the package and the memory it needs (bytes), beside what is free here now,
//!          nothing merged.
//!
//! One merge at a time, in the GPU's slot that exports take (`Worker::export_slot`), on a blocking thread.
//! The merge itself is `merge_package`, which the stitch fills in (crates/merge/src/stitch/, crates/merge/src/ways.rs).

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::{
    Json,
    extract::{self, Path},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tonality_merge::ways::{self, Limits, Made, Way};

use crate::Worker;
use crate::export::Kit;

/// Whether `merge_package` merges: what `/v1/capabilities` says as `panoramaMerge`, and the phone is told
/// (`panoramas.merge` in `/api/device/capabilities`). True once the stitch is in.
pub const BUILT: bool = true;

/// What a merged picture is held to here: what its file holds and a JPEG export's longest side
/// (`Limits::EDITOR`). The editor shows and exports a DNG of any size at its own pixels, one larger than a texture
/// in tiles (`crate::regions`).
pub const LIMITS: Limits = Limits::EDITOR;

/// The ways this worker merges a package, as `/v1/capabilities` says them (`panoramaWays`).
pub fn way_names() -> Vec<&'static str> {
    Way::ALL.into_iter().map(Way::name).collect()
}

/// Merge the package in `package_dir` one `way` into one DNG at `out_dng`. `progress(stage, share)` (`Sync`: the
/// stitch calls it from its threads) is told how far it is, `share` from 0 to 1, and answers `false` when the merge
/// has been given up: it then stops and returns an error.
pub fn merge_package(
    kit: &Kit,
    package_dir: &FsPath,
    out_dng: &FsPath,
    way: Way,
    progress: &(dyn Fn(&str, f64) -> bool + Sync),
) -> Result<Made, String> {
    // `Way::Phone`: the phone's own method, written again in Rust (`tonality_merge::stitch`, PEER S-44): a package the
    // phone merged (its `merge.json`) is drawn as the phone decided; one it hasn't, by the same method, as large as
    // `LIMITS` allow. `Way::Larger`: what the phone decided, drawn at the frames' own scale. `Way::Server`: this
    // server's own solve (PEER S-45), flat wherever the phone's picture is. `Way::Cylinder`: that solve on a
    // cylinder where it is drawn flat (PEER S-53). One that needs more memory than is free now is refused with a
    // sentence before a frame is developed.
    ways::merge_package(
        &kit.gpu,
        &kit.ingest,
        package_dir,
        out_dng,
        "Tonalité",
        way,
        &LIMITS,
        ways::free_memory(),
        &|line| tracing::debug!("panorama merge: {line}"),
        progress,
    )
}

/// A merge as `Merges` runs it: `merge_package` with the GPU's kit, or a stand-in in the tests.
pub type MergeFn = Arc<
    dyn Fn(&FsPath, &FsPath, Way, &(dyn Fn(&str, f64) -> bool + Sync)) -> Result<Made, String>
        + Send
        + Sync,
>;

/// Where a merge stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Merging,
    Merged,
    Failed,
    Cancelled,
}

impl State {
    fn over(self) -> bool {
        matches!(self, State::Merged | State::Failed | State::Cancelled)
    }
}

#[derive(Clone, Debug, Serialize)]
struct Standing {
    id: String,
    state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<String>,
    progress: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The picture, once merged.
    #[serde(skip_serializing_if = "Option::is_none")]
    made: Option<Picture>,
}

/// A merged picture as the status says it (`ways::Made` without its notes).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Picture {
    way: Way,
    width: usize,
    height: usize,
    method: &'static str,
    /// The phone's way: drawn as the phone decided, not decided here.
    as_decided: bool,
    /// The larger way: how many times larger than the phone's.
    #[serde(skip_serializing_if = "Option::is_none")]
    times: Option<f64>,
}

struct Job {
    standing: Mutex<Standing>,
    cancel: AtomicBool,
}

impl Job {
    fn set(&self, f: impl FnOnce(&mut Standing)) {
        f(&mut self.standing.lock().unwrap());
    }
}

/// The merges asked for, by id: the last `KEPT` that are over, and every one under way.
#[derive(Default)]
pub struct Merges {
    jobs: Mutex<HashMap<String, (std::time::Instant, Arc<Job>)>>,
}

const KEPT: usize = 32;

#[derive(Deserialize)]
pub struct MergeRequest {
    pub dir: PathBuf,
    pub out: PathBuf,
    /// Which way; the phone's where none is said.
    #[serde(default)]
    pub way: Way,
}

/// Why `r` can't be merged, if it can't: a folder without its record, a DNG out that isn't a new file.
fn refused(r: &MergeRequest) -> Option<String> {
    if !r.dir.is_absolute() || !r.out.is_absolute() {
        return Some("The package's folder and the DNG out are absolute paths.".into());
    }
    if !r.dir.join(tonality_merge::package::FILE).is_file() {
        return Some(format!(
            "{} has no {}.",
            r.dir.display(),
            tonality_merge::package::FILE
        ));
    }
    if !r
        .out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        return Some("The merge is written as a .dng.".into());
    }
    if !r.out.parent().is_some_and(FsPath::is_dir) {
        return Some("The DNG out goes in a folder that exists.".into());
    }
    if std::fs::symlink_metadata(&r.out).is_ok() {
        return Some("The DNG out is there already: it is never replaced.".into());
    }
    None
}

impl Merges {
    /// Start merging `r` with `merge`, once `slot` is free; its id.
    pub fn start<H: Send + Sync + 'static>(
        self: &Arc<Self>,
        holder: Arc<H>,
        slot: fn(&H) -> &Semaphore,
        merge: MergeFn,
        r: MergeRequest,
    ) -> Result<String, String> {
        if let Some(why) = refused(&r) {
            return Err(why);
        }
        let id = random_id();
        let job = Arc::new(Job {
            standing: Mutex::new(Standing {
                id: id.clone(),
                state: State::Queued,
                stage: None,
                progress: 0.0,
                error: None,
                made: None,
            }),
            cancel: AtomicBool::new(false),
        });
        {
            let mut jobs = self.jobs.lock().unwrap();
            // The oldest that are over go first.
            let mut over: Vec<(std::time::Instant, String)> = jobs
                .iter()
                .filter(|(_, (_, j))| j.standing.lock().unwrap().state.over())
                .map(|(k, (t, _))| (*t, k.clone()))
                .collect();
            over.sort();
            for (_, k) in over.iter().take(over.len().saturating_sub(KEPT)) {
                jobs.remove(k);
            }
            jobs.insert(id.clone(), (std::time::Instant::now(), job.clone()));
        }
        tokio::spawn(async move {
            let _slot = slot(&holder).acquire().await;
            if job.cancel.load(Ordering::SeqCst) {
                return;
            }
            job.set(|s| s.state = State::Merging);
            let j2 = job.clone();
            let out = r.out.clone();
            let done = tokio::task::spawn_blocking(move || {
                let progress = |stage: &str, share: f64| {
                    j2.set(|s| {
                        s.stage = Some(stage.to_string());
                        s.progress = share.clamp(0.0, 1.0);
                    });
                    !j2.cancel.load(Ordering::SeqCst)
                };
                merge(&r.dir, &r.out, r.way, &progress)
            })
            .await;
            let cancelled = job.cancel.load(Ordering::SeqCst);
            let ok = matches!(done, Ok(Ok(_))) && !cancelled && out.is_file();
            if !ok {
                let _ = std::fs::remove_file(&out);
            }
            job.set(|s| {
                if cancelled {
                    s.state = State::Cancelled;
                    return;
                }
                match done {
                    Ok(Ok(made)) if ok => {
                        s.state = State::Merged;
                        s.progress = 1.0;
                        s.made = Some(Picture {
                            way: made.way,
                            width: made.width,
                            height: made.height,
                            method: made.method,
                            as_decided: made.as_decided,
                            times: made.times,
                        });
                    }
                    done => {
                        s.state = State::Failed;
                        s.error = Some(match done {
                            Ok(Err(e)) => e,
                            Ok(Ok(_)) => "The merge wrote no DNG.".into(),
                            Err(e) => format!("The merge crashed: {e}"),
                        });
                    }
                }
            });
            let s = job.standing.lock().unwrap().clone();
            match s.state {
                State::Failed => tracing::warn!("panorama merge {} failed: {:?}", s.id, s.error),
                state => tracing::info!("panorama merge {}: {state:?}", s.id),
            }
        });
        Ok(id)
    }

    fn job(&self, id: &str) -> Option<Arc<Job>> {
        self.jobs.lock().unwrap().get(id).map(|(_, j)| j.clone())
    }

    fn standing(&self, id: &str) -> Option<Standing> {
        self.job(id).map(|j| j.standing.lock().unwrap().clone())
    }

    /// Give merge `id` up: `false` when there is none.
    fn cancel(&self, id: &str) -> bool {
        let Some(job) = self.job(id) else {
            return false;
        };
        job.cancel.store(true, Ordering::SeqCst);
        job.set(|s| {
            if s.state == State::Queued {
                s.state = State::Cancelled;
            }
        });
        true
    }
}

fn random_id() -> String {
    let mut b = [0u8; 12];
    getrandom(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Bytes enough apart for an id: the time and a counter, hashed by the standard library's random state.
fn getrandom(out: &mut [u8]) {
    use std::hash::{BuildHasher, Hasher};
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for chunk in out.chunks_mut(8) {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(COUNT.fetch_add(1, Ordering::SeqCst));
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        let v = h.finish().to_le_bytes();
        chunk.copy_from_slice(&v[..chunk.len()]);
    }
}

fn slot_of(w: &Worker) -> &Semaphore {
    &w.export_slot
}

/// `POST /v1/panorama/merge { dir, out, way? }`.
pub async fn start_handler(
    extract::State(w): extract::State<Arc<Worker>>,
    Json(r): Json<MergeRequest>,
) -> Response {
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; a panorama's merge needs one.",
        )
            .into_response();
    };
    let merge: MergeFn =
        Arc::new(move |dir, out, way, progress| merge_package(&kit, dir, out, way, progress));
    match w.panoramas.start(w.clone(), slot_of, merge, r) {
        Ok(id) => (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "state": State::Queued, "id": id })),
        )
            .into_response(),
        Err(why) => (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
    }
}

/// `GET /v1/panorama/merge/{id}`.
pub async fn status_handler(
    extract::State(w): extract::State<Arc<Worker>>,
    Path(id): Path<String>,
) -> Response {
    match w.panoramas.standing(&id) {
        Some(s) => Json(s).into_response(),
        None => (StatusCode::NOT_FOUND, "No such merge.").into_response(),
    }
}

/// `DELETE /v1/panorama/merge/{id}`.
pub async fn cancel_handler(
    extract::State(w): extract::State<Arc<Worker>>,
    Path(id): Path<String>,
) -> Response {
    if w.panoramas.cancel(&id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        (StatusCode::NOT_FOUND, "No such merge.").into_response()
    }
}

#[derive(Deserialize)]
pub struct WaysRequest {
    pub dir: PathBuf,
}

/// What each way would make of the package in `dir` within `limits`, with `free` bytes of memory to give: `{ free,
/// ways: [offer + fits] }`. The larger and the server's own are offered as large as the memory free now allows;
/// `fits` whether what a way needs is free (unknown counts as free: the merge itself asks again).
fn offered(dir: &FsPath, limits: &Limits, free: Option<u64>) -> Result<serde_json::Value, String> {
    let ways: Vec<serde_json::Value> = ways::offers(dir, limits, free)?
        .into_iter()
        .map(|o| {
            let mut v = serde_json::to_value(&o).unwrap_or_default();
            v["fits"] = serde_json::json!(free.is_none_or(|f| o.needs <= f));
            v
        })
        .collect();
    Ok(serde_json::json!({ "free": free, "ways": ways }))
}

/// `POST /v1/panorama/ways { dir }`.
pub async fn ways_handler(Json(r): Json<WaysRequest>) -> Response {
    if !r.dir.is_absolute() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            "The package's folder is an absolute path.",
        )
            .into_response();
    }
    let done =
        tokio::task::spawn_blocking(move || offered(&r.dir, &LIMITS, ways::free_memory())).await;
    match done {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err(why)) => (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn package(dir: &FsPath) -> MergeRequest {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(tonality_merge::package::FILE), "{}").unwrap();
        MergeRequest {
            dir: dir.to_path_buf(),
            out: dir.join("out.dng"),
            way: Way::Phone,
        }
    }

    fn made(way: Way) -> Made {
        Made {
            way,
            width: 640,
            height: 480,
            method: tonality_merge::stitch::METHOD,
            as_decided: way == Way::Phone,
            times: (way == Way::Larger).then_some(1.5),
            notes: vec![],
        }
    }

    async fn until_over(m: &Merges, id: &str) -> Standing {
        // A minute: a loaded CI machine has taken more than the five seconds this once allowed.
        for _ in 0..6000 {
            let s = m.standing(id).unwrap();
            if s.state.over() {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("merge {id} never ended");
    }

    fn own(s: &Semaphore) -> &Semaphore {
        s
    }

    /// A merge that writes its DNG is merged, its progress followed; one that fails says why and leaves nothing;
    /// one given up midway is cancelled and leaves nothing; a second waits for the slot.
    #[tokio::test]
    async fn a_merge_is_followed_to_its_end() {
        let tmp = tempfile::tempdir().unwrap();
        let m = Arc::new(Merges::default());
        let slot = Arc::new(Semaphore::new(1));
        let writes: MergeFn = Arc::new(|_, out, way, progress| {
            progress("stitching", 0.5);
            std::fs::write(out, b"DNG").map_err(|e| e.to_string())?;
            Ok(made(way))
        });
        let id = m
            .start(
                slot.clone(),
                own,
                writes.clone(),
                package(&tmp.path().join("a")),
            )
            .unwrap();
        let s = until_over(&m, &id).await;
        assert_eq!((s.state, s.progress), (State::Merged, 1.0));
        assert_eq!(s.stage.as_deref(), Some("stitching"));
        assert!(tmp.path().join("a/out.dng").is_file());
        // The picture is said as it was made: the phone's way where none was asked.
        let said = serde_json::to_value(&s).unwrap();
        assert_eq!(
            said["made"],
            serde_json::json!({
                "way": "phone", "width": 640, "height": 480, "method": tonality_merge::stitch::METHOD,
                "asDecided": true,
            })
        );
        // Another way asked: the merge is told which, and says it back.
        let r: MergeRequest = serde_json::from_value(serde_json::json!({
            "dir": tmp.path().join("a"), "out": tmp.path().join("a/larger.dng"), "way": "larger",
        }))
        .unwrap();
        let id = m.start(slot.clone(), own, writes, r).unwrap();
        let s = until_over(&m, &id).await;
        let picture = s.made.unwrap();
        assert_eq!((picture.way, picture.times), (Way::Larger, Some(1.5)));
        let none: MergeRequest =
            serde_json::from_value(serde_json::json!({ "dir": "/a", "out": "/a/b.dng" })).unwrap();
        assert_eq!(none.way, Way::Phone);
        assert!(
            serde_json::from_value::<MergeRequest>(
                serde_json::json!({ "dir": "/a", "out": "/a/b.dng", "way": "best" })
            )
            .is_err()
        );

        let fails: MergeFn = Arc::new(|_, out, _, _| {
            std::fs::write(out, b"half").unwrap();
            Err("No two frames overlap.".into())
        });
        let id = m
            .start(slot.clone(), own, fails, package(&tmp.path().join("b")))
            .unwrap();
        let s = until_over(&m, &id).await;
        assert_eq!(s.state, State::Failed);
        assert_eq!(s.error.as_deref(), Some("No two frames overlap."));
        assert!(!tmp.path().join("b/out.dng").exists());

        let waits: MergeFn = Arc::new(|_, out, _, progress| {
            std::fs::write(out, b"half").unwrap();
            while progress("stitching", 0.1) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err("given up".into())
        });
        let id = m
            .start(slot.clone(), own, waits, package(&tmp.path().join("c")))
            .unwrap();
        // A second, queued behind it, given up before it starts.
        let queued = m
            .start(
                slot.clone(),
                own,
                Arc::new(|_, _, _, _| panic!("never run")),
                package(&tmp.path().join("d")),
            )
            .unwrap();
        while m.standing(&id).unwrap().state != State::Merging {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(m.standing(&queued).unwrap().state, State::Queued);
        assert!(m.cancel(&queued));
        assert!(m.cancel(&id));
        assert_eq!(until_over(&m, &id).await.state, State::Cancelled);
        assert_eq!(until_over(&m, &queued).await.state, State::Cancelled);
        assert!(!tmp.path().join("c/out.dng").exists());
        assert!(!m.cancel("nothing"));
    }

    /// What each way would make of a package (the contract's, two frames the phone has not merged) is said with
    /// what it needs and whether that is free here: all of them when the machine doesn't say what is free. The
    /// server's own is offered as large as what is free allows, and does not fit only where there is not room for
    /// what it holds before its first pixel.
    #[test]
    fn the_ways_are_offered_with_whether_their_memory_is_free() {
        let tmp = tempfile::tempdir().unwrap();
        let record =
            FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/phone/panorama.json");
        std::fs::copy(record, tmp.path().join(tonality_merge::package::FILE)).unwrap();
        let v = offered(tmp.path(), &LIMITS, Some(2_000_000_000)).unwrap();
        assert_eq!(v["free"], 2_000_000_000u64);
        let ways = v["ways"].as_array().unwrap();
        assert_eq!(
            ways.iter().map(|w| &w["way"]).collect::<Vec<_>>(),
            ["phone", "server"]
        );
        assert_eq!(
            (ways[0]["fits"].as_bool(), ways[1]["fits"].as_bool()),
            (Some(true), Some(true)),
            "{v}"
        );
        let needs = ways[1]["needs"].as_u64().unwrap();
        assert!((1_900_000_000..=2_000_000_000).contains(&needs), "{v}");
        let short = offered(tmp.path(), &LIMITS, Some(1_000_000_000)).unwrap();
        let ways = short["ways"].as_array().unwrap();
        assert_eq!(
            (ways[0]["fits"].as_bool(), ways[1]["fits"].as_bool()),
            (Some(true), Some(false)),
            "{short}"
        );
        assert!(ways[1]["needs"].as_u64().unwrap() > 1_000_000_000);
        let unknown = offered(tmp.path(), &LIMITS, None).unwrap();
        assert!(unknown["free"].is_null());
        assert!(
            unknown["ways"]
                .as_array()
                .unwrap()
                .iter()
                .all(|w| w["fits"] == true)
        );
        assert!(offered(&tmp.path().join("nothing"), &LIMITS, None).is_err());
        assert_eq!(way_names(), ["phone", "larger", "server", "cylinder"]);
    }

    /// A folder with no record, a DNG out that is there already or not a `.dng`, a relative path: refused.
    #[test]
    fn a_bad_request_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut r = package(&tmp.path().join("p"));
        assert!(refused(&r).is_none());
        std::fs::write(&r.out, b"x").unwrap();
        assert!(refused(&r).unwrap().contains("never replaced"));
        r.out = tmp.path().join("p/out.tif");
        assert!(refused(&r).is_some());
        r.out = PathBuf::from("out.dng");
        assert!(refused(&r).is_some());
        let r = MergeRequest {
            dir: tmp.path().to_path_buf(),
            out: tmp.path().join("x.dng"),
            way: Way::Phone,
        };
        assert!(refused(&r).unwrap().contains("panorama.json"));
    }
}
