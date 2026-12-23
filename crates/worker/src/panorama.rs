// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A panorama's package merged into one DNG (docs/VIDEO.md, "Send footage"; docs/DEVICES.md, "Panoramas"): the api
//! asks once a package sent by the phone is whole, and follows the merge here.
//!
//! `POST   /v1/panorama/merge { dir, out }` → `{ state, id }`: `dir` the package's folder (its `panorama.json` and
//!          every file it names), `out` the DNG to write, absolute, in a folder that exists, not there yet.
//! `GET    /v1/panorama/merge/{id}`        → `{ id, state, stage, progress, error }`, `state` one of `queued`,
//!          `merging`, `merged`, `failed`, `cancelled`.
//! `DELETE /v1/panorama/merge/{id}`        → `204`: given up; the merge stops at its next progress report.
//!
//! One merge at a time, in the GPU's slot that exports take (`Worker::export_slot`), on a blocking thread.
//! The merge itself is `merge_package`, which the stitch fills in (crates/merge/src/stitch/).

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

use crate::Worker;
use crate::export::Kit;

/// Whether `merge_package` merges: what `/v1/capabilities` says as `panoramaMerge`, and the phone is told
/// (`panoramas.merge` in `/api/device/capabilities`). True once the stitch is in.
pub const BUILT: bool = true;

/// Merge the package in `package_dir` into one DNG at `out_dng`. `progress(stage, share)` (`Sync`: the stitch calls it from its threads) is told how far it is,
/// `share` from 0 to 1, and answers `false` when the merge has been given up: it then stops and returns an error.
pub fn merge_package(
    kit: &Kit,
    package_dir: &FsPath,
    out_dng: &FsPath,
    progress: &(dyn Fn(&str, f64) -> bool + Sync),
) -> Result<(), String> {
    // The phone's own method, written again in Rust (`tonality_merge::stitch`, PEER S-44), with its defaults: a
    // package the phone merged (its `merge.json`) is drawn as the phone decided; one it hasn't, by the same method.
    tonality_merge::stitch::editor::merge_package(
        &kit.gpu,
        &kit.ingest,
        package_dir,
        out_dng,
        "Tonalité",
        &Default::default(),
        progress,
    )
    .map(|_| ())
}

/// A merge as `Merges` runs it: `merge_package` with the GPU's kit, or a stand-in in the tests.
pub type MergeFn = Arc<
    dyn Fn(&FsPath, &FsPath, &(dyn Fn(&str, f64) -> bool + Sync)) -> Result<(), String>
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
                merge(&r.dir, &r.out, &progress)
            })
            .await;
            let cancelled = job.cancel.load(Ordering::SeqCst);
            let ok = matches!(done, Ok(Ok(()))) && !cancelled && out.is_file();
            if !ok {
                let _ = std::fs::remove_file(&out);
            }
            job.set(|s| {
                if cancelled {
                    s.state = State::Cancelled;
                } else if ok {
                    s.state = State::Merged;
                    s.progress = 1.0;
                } else {
                    s.state = State::Failed;
                    s.error = Some(match done {
                        Ok(Err(e)) => e,
                        Ok(Ok(())) => "The merge wrote no DNG.".into(),
                        Err(e) => format!("The merge crashed: {e}"),
                    });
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

/// `POST /v1/panorama/merge { dir, out }`.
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
        Arc::new(move |dir, out, progress| merge_package(&kit, dir, out, progress));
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
        }
    }

    async fn until_over(m: &Merges, id: &str) -> Standing {
        for _ in 0..500 {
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
        let writes: MergeFn = Arc::new(|_, out, progress| {
            progress("stitching", 0.5);
            std::fs::write(out, b"DNG").map_err(|e| e.to_string())
        });
        let id = m
            .start(slot.clone(), own, writes, package(&tmp.path().join("a")))
            .unwrap();
        let s = until_over(&m, &id).await;
        assert_eq!((s.state, s.progress), (State::Merged, 1.0));
        assert_eq!(s.stage.as_deref(), Some("stitching"));
        assert!(tmp.path().join("a/out.dng").is_file());

        let fails: MergeFn = Arc::new(|_, out, _| {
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

        let waits: MergeFn = Arc::new(|_, out, progress| {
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
                Arc::new(|_, _, _| panic!("never run")),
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
        };
        assert!(refused(&r).unwrap().contains("panorama.json"));
    }
}
