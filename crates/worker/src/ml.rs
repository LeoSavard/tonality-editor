// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The worker's side of `tonality-ml` (crates/ml): the program is started when a task needs it, talks over one
//! end of a Unix socket pair handed to it as stdin, and exits on its own after a few idle minutes, which is
//! how its GPU memory comes back. The next request starts it again.
//!
//! Present only in the `-ml` image: without the program or its weights, `Ml::discover` returns `None` and
//! every mask request answers "not available", so the plain image behaves as it always has.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// Where the `-ml` image puts the weights (Dockerfile, `ml` target).
const DEFAULT_MODELS: &str = "/usr/share/tonality/models";
const WEIGHTS: [&str; 3] = ["yunet.bpk", "birefnet.bpk", "multiclass.bpk"];
/// Seconds `tonality-ml` stays without a request before it exits (the owner, 2026-12-04).
const IDLE_SECONDS: u64 = 120;
/// Seconds without a request before it gives back the GPU memory a mask set held beyond the weights.
const REST_AFTER_SECONDS: u64 = 3;
/// The share of what the GPU has free that the models may take, unless `TONALITY_ML_GPU_SHARE` says otherwise.
const GPU_SHARE: f64 = 0.8;

/// An 8-bit sRGB picture, RGB interleaved: what the models read.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

/// Per-pixel values at the picture's aspect ratio, `channels` interleaved, 0–255.
pub struct Planes {
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub data: Vec<u8>,
    /// The models that made them, by id, as `tonality-ml` says in its reply (`madeBy`; crates/ml/src/main.rs):
    /// which ones answer a task depends on the room the GPU had when it was asked. `None` from a program that
    /// doesn't say.
    pub made_by: Option<String>,
}

/// One face; positions are fractions of the picture (mirrors `tonality_ml::Face`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Face {
    pub score: f32,
    /// x, y, width, height.
    pub bounds: [f32; 4],
    /// The subject's right eye, left eye, nose tip, right and left mouth corners.
    pub landmarks: [[f32; 2]; 5],
    /// The mask of the person this face is (`person-1`…), where the add-on `segment-sam21` made one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
}

/// The channels `parts` returns, in order (mirrors `tonality_ml::PARTS`).
pub const PARTS: [&str; 6] = [
    "background",
    "hair",
    "body-skin",
    "face-skin",
    "clothes",
    "other",
];

pub struct Ml {
    program: PathBuf,
    models: PathBuf,
    cache: PathBuf,
    running: Mutex<Option<Running>>,
    /// The add-ons in `program` (`models::add_on_program`): they name the models at work.
    add_ons: Vec<String>,
    /// `tonality-ml --gpu-share`.
    gpu_share: f64,
    /// What the models are doing now, for the photo's processing note (`/v1/activity`).
    stage: Mutex<Option<Stage>>,
}

struct Running {
    child: Child,
    socket: UnixStream,
    /// The tasks this process has run: a task's first run reads its weights and compiles its kernels.
    done: std::collections::HashSet<String>,
}

/// One request to the models while it runs: which model, doing what, since when.
#[derive(Clone, Debug)]
pub struct Stage {
    pub model: String,
    pub task: String,
    /// The model's first run in this `tonality-ml`: its weights are read and its kernels compiled first.
    pub first: bool,
    pub since: std::time::Instant,
}

impl Stage {
    /// As the editor shows it: `{ model, task, first, ms }`, `ms` the time since this step began.
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "model": self.model,
            "task": self.task,
            "first": self.first,
            "ms": self.since.elapsed().as_millis() as u64,
        })
    }
}

/// The model a task runs and what it is doing, in the editor's words.
fn describe(task: &str, add_ons: &[String]) -> (String, String) {
    let has = |id: &str| add_ons.iter().any(|a| a == id);
    let (model, words) = match task {
        // BiRefNet HR or lite, which the program chooses by the room the GPU has: both BiRefNet.
        "subject" => ("BiRefNet", "finding the subject"),
        "refine" => ("BiRefNet lite + ViTMatte", "refining the subject's edges"),
        "parts" => ("MediaPipe multi-class", "finding skin, hair and clothes"),
        "depth" if has("depth-da3") => ("Depth Anything 3", "estimating the distance"),
        "depth" => ("Depth Anything V2", "estimating the distance"),
        "faces" => ("YuNet", "finding faces"),
        "segment" => ("SAM 2.1", "separating the people"),
        "warm" => ("every model", "warming up"),
        other => (other, "working"),
    };
    (model.to_string(), words.to_string())
}

/// A model, or the two that made a mask together, in the editor's words: from the id `tonality-ml` gives in a
/// reply's `madeBy`. One this list doesn't know yet is credited by its id, not by a guess.
pub(crate) fn credit(made_by: &str) -> String {
    match made_by {
        // By the publisher's names; why a model ran is the panel's ⓘ (the owner, 2026-12-04).
        "subject-hr" => "BiRefNet HR-matting",
        "birefnet+matte-vitmatte" => "BiRefNet lite, edges by ViTMatte",
        "birefnet" => "BiRefNet lite",
        "subject-small" => "BiRefNet lite at 768 × 768",
        "depth-da3" => "Depth Anything 3 Metric-Large",
        "depth" => "Depth Anything V2 Small",
        "multiclass" => "MediaPipe multi-class segmentation",
        "segment-sam21" => "SAM 2.1, prompted by each face",
        other => other,
    }
    .to_string()
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn on_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}

/// Whether `child` ended other than by exiting cleanly: a signal (a segfault, an abort) or a failure code (a
/// panic). An idle `tonality-ml` exits cleanly on its own, and a request can meet it just as it does; that is not
/// a crash. One still running after its socket failed is ended here, and counts as one.
fn ended_abnormally(child: &mut Child) -> bool {
    for _ in 0..20 {
        match child.try_wait() {
            Ok(Some(status)) => return !status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(_) => return true,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    true
}

impl Ml {
    /// The program from `TONALITY_ML` or the `PATH`, the weights from `TONALITY_ML_MODELS` or the image's
    /// default. `None` when either is missing. `cache` is where it keeps tuned kernels and compiled shaders.
    pub fn discover(cache: &Path) -> Option<Self> {
        let program = std::env::var_os("TONALITY_ML")
            .map(PathBuf::from)
            .or_else(|| on_path("tonality-ml"))?;
        let models = std::env::var_os("TONALITY_ML_MODELS")
            .map_or_else(|| PathBuf::from(DEFAULT_MODELS), PathBuf::from);
        if !program.is_file() || !WEIGHTS.iter().all(|w| models.join(w).is_file()) {
            tracing::info!(
                "no machine-learning models here: masks are unavailable (the -ml image has them)"
            );
            return None;
        }
        // A built add-on is a whole `tonality-ml` with a stronger model in it: it runs in the stock one's place,
        // with the same shipped weights (`models::AddOn`). One built for another version is left alone.
        let (program, add_ons) = match crate::models::add_on_program(&crate::models::add_ons_dir())
        {
            Some((p, ids)) => {
                tracing::info!("the add-ons [{}] run the models", ids.join(", "));
                (p, ids)
            }
            None => (program, Vec::new()),
        };
        tracing::info!(
            "masks from {} with the models in {}",
            program.display(),
            models.display()
        );
        // The share of what the GPU has free that the models may take (`tonality-ml --gpu-share`): 0.8 leaves the
        // renderer room for its next export (the owner, 2026-12-04).
        let gpu_share = std::env::var("TONALITY_ML_GPU_SHARE")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| (0.05..=1.0).contains(v))
            .unwrap_or(GPU_SHARE);
        Some(Self {
            program,
            models,
            gpu_share,
            cache: cache.to_path_buf(),
            running: Mutex::new(None),
            add_ons,
            stage: Mutex::new(None),
        })
    }

    /// One with these add-ons that runs nothing: what its credits say, in tests.
    #[cfg(test)]
    pub(crate) fn with_add_ons(add_ons: &[&str]) -> Self {
        Self {
            program: PathBuf::new(),
            models: PathBuf::new(),
            cache: PathBuf::new(),
            running: Mutex::new(None),
            add_ons: add_ons.iter().map(|a| a.to_string()).collect(),
            gpu_share: GPU_SHARE,
            stage: Mutex::new(None),
        }
    }

    /// The add-ons running the models, by id.
    pub fn add_ons(&self) -> &[String] {
        &self.add_ons
    }

    /// The models behind each mask, in the editor's words: what its panel credits them with. By the add-ons
    /// installed, which is the best to be said of a `tonality-ml` that doesn't name the models in its replies;
    /// for one that does, [`Ml::credits`].
    pub fn made_by(&self) -> std::collections::BTreeMap<String, String> {
        let has = |id: &str| self.add_ons.iter().any(|a| a == id);
        let depth = if has("depth-da3") {
            "Depth Anything 3 Metric-Large"
        } else {
            "Depth Anything V2 Small"
        };
        // ViTMatte refines only when asked ("Refine edges"), so a first subject mask is BiRefNet's alone.
        let subject = credit("birefnet");
        let parts = "MediaPipe multi-class segmentation".to_string();
        [
            ("subject", subject),
            ("skin", parts.clone()),
            ("face-skin", parts.clone()),
            ("body-skin", parts.clone()),
            ("hair", parts.clone()),
            ("clothes", parts),
            ("depth", depth.to_string()),
            (
                "sky",
                format!("{depth}'s farthest plane, its edges from the photo"),
            ),
            ("faces", "YuNet".to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    /// The models behind each mask of one photo, in the editor's words, by what `tonality-ml` said made its
    /// subject, its parts and its depth (`Planes::made_by`). With add-ons, which model answers a task depends on
    /// the room the GPU had when it was asked (`tonality_ml::memory`), so the add-ons installed don't say: the
    /// same server credits BiRefNet HR for one photo and BiRefNet for the next. What a program that doesn't name
    /// its models made is credited as before ([`Ml::made_by`]).
    pub fn credits(
        &self,
        subject: &Planes,
        parts: &Planes,
        depth: &Planes,
    ) -> std::collections::BTreeMap<String, String> {
        let mut credits = self.made_by();
        if let Some(by) = &subject.made_by {
            credits.insert("subject".to_string(), credit(by));
        }
        if let Some(by) = &parts.made_by {
            for name in ["skin", "face-skin", "body-skin", "hair", "clothes"] {
                credits.insert(name.to_string(), credit(by));
            }
        }
        if let Some(by) = &depth.made_by {
            let model = credit(by);
            credits.insert(
                "sky".to_string(),
                format!("{model}'s farthest plane, its edges from the photo"),
            );
            credits.insert("depth".to_string(), model);
        }
        credits
    }

    /// The request the models are running now, if any.
    pub fn stage(&self) -> Option<Stage> {
        self.stage.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The folder the shipped weights were found in.
    pub fn models_dir(&self) -> &Path {
        &self.models
    }

    /// Written when `tonality-ml` crashed in the middle of a request: from then on it runs on the CPU, at every
    /// start, until the file is deleted. A crash there is most likely the GPU (a driver fault, or the operating
    /// system's watchdog resetting a GPU that one dispatch held too long, which also costs every other program on
    /// it its work), and trying again would do the same to the next photo.
    fn gpu_failed_marker(&self) -> PathBuf {
        self.cache.join("gpu-failed")
    }

    fn start(&self) -> Result<Running> {
        let (ours, theirs) = UnixStream::pair()?;
        let mut command = Command::new(&self.program);
        command
            .arg("serve")
            .arg("--models")
            .arg(&self.models)
            .arg("--cache")
            .arg(&self.cache)
            // Exits after 2 minutes idle; gives back what a mask set held beyond the weights after 3 s (the owner,
            // 2026-12-04: a cold set costs 3.5 s more than a warm one on an RTX A4000).
            .arg("--idle")
            .arg(IDLE_SECONDS.to_string())
            .arg("--rest-after")
            .arg(REST_AFTER_SECONDS.to_string())
            .arg("--gpu-share")
            .arg(self.gpu_share.to_string());
        // Otherwise `tonality-ml` chooses (`TONALITY_ML_DEVICE`, else a discrete GPU or the CPU).
        if self.gpu_failed_marker().is_file() {
            command.arg("--device").arg("cpu");
        }
        let child = command
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .spawn()
            .with_context(|| format!("starting {}", self.program.display()))?;
        Ok(Running {
            child,
            socket: ours,
            done: Default::default(),
        })
    }

    /// One request and its reply. A process that exited while idle, or died, is started again and the request
    /// sent once more: the first write or read to a gone process fails, so nothing is lost but the attempt.
    fn call(
        &self,
        header: serde_json::Value,
        pixels: &[u8],
    ) -> Result<(serde_json::Value, Vec<u8>)> {
        let mut running = self.running.lock().unwrap_or_else(|p| p.into_inner());
        let task = header["task"].as_str().unwrap_or("").to_string();
        let (model, words) = describe(&task, &self.add_ons);
        // Cleared however the request ends.
        struct Clear<'a>(&'a Mutex<Option<Stage>>);
        impl Drop for Clear<'_> {
            fn drop(&mut self) {
                *self.0.lock().unwrap_or_else(|p| p.into_inner()) = None;
            }
        }
        let _clear = Clear(&self.stage);
        let since = std::time::Instant::now();
        for attempt in 0..2 {
            let alive = running
                .as_mut()
                .is_some_and(|r| matches!(r.child.try_wait(), Ok(None)));
            if !alive {
                *running = Some(self.start()?);
            }
            let r = running.as_mut().expect("just started");
            *self.stage.lock().unwrap_or_else(|p| p.into_inner()) = Some(Stage {
                model: model.clone(),
                task: words.clone(),
                first: !r.done.contains(&task),
                since,
            });
            match exchange(&mut r.socket, &header, pixels) {
                Ok(reply) => {
                    // A warm-up ran every model.
                    if task == "warm" {
                        r.done.extend(
                            ["faces", "parts", "subject", "depth", "segment"].map(String::from),
                        );
                    }
                    r.done.insert(task);
                    return Ok(reply);
                }
                Err(e) if attempt == 0 => {
                    let crashed = ended_abnormally(&mut r.child);
                    if crashed && !self.gpu_failed_marker().is_file() {
                        tracing::warn!(
                            "tonality-ml crashed during {task} ({e:#}); the models run on the CPU from now on (delete {} to try the GPU again)",
                            self.gpu_failed_marker().display()
                        );
                        if let Err(e) = std::fs::create_dir_all(&self.cache).and_then(|()| {
                            std::fs::write(self.gpu_failed_marker(), format!("{e:#}\n"))
                        }) {
                            tracing::warn!("couldn't remember it: {e}");
                        }
                    } else {
                        tracing::info!("tonality-ml went away ({e:#}); starting it again");
                    }
                    *running = None;
                }
                Err(e) => {
                    *running = None;
                    return Err(e);
                }
            }
        }
        unreachable!()
    }

    fn planes(&self, task: &str, picture: &Picture, long_edge: u32) -> Result<Planes> {
        let header = serde_json::json!({ "task": task, "width": picture.width, "height": picture.height, "longEdge": long_edge });
        let (reply, data) = self.call(header, &picture.rgb)?;
        let dim = |k: &str| {
            reply[k]
                .as_u64()
                .map(|v| v as u32)
                .with_context(|| format!("tonality-ml sent no {k}"))
        };
        Ok(Planes {
            width: dim("width")?,
            height: dim("height")?,
            channels: dim("channels")?,
            data,
            made_by: reply["madeBy"].as_str().map(str::to_string),
        })
    }

    /// The main subject, a soft mask at `long_edge` at most.
    pub fn subject(&self, picture: &Picture, long_edge: u32) -> Result<Planes> {
        self.planes("subject", picture, long_edge)
    }

    /// The subject's edge refined by ViTMatte (the add-on `matte-vitmatte`): "Refine edges".
    pub fn refine(&self, picture: &Picture, long_edge: u32) -> Result<Planes> {
        self.planes("refine", picture, long_edge)
    }

    /// Whether this server can refine a subject's edge: the add-on `matte-vitmatte` is installed.
    pub fn can_refine(&self) -> bool {
        self.add_ons.iter().any(|a| a == "matte-vitmatte")
    }

    /// Whether this server can give each person a mask: the add-on `segment-sam21` is installed.
    pub fn can_segment(&self) -> bool {
        self.add_ons.iter().any(|a| a == "segment-sam21")
    }

    /// SAM 2.1's mask for each prompt (`tonality_ml::Prompt`, as JSON), a channel each at `long_edge` at most, and
    /// each one's score. The picture is encoded once for all of them, and kept for a next call on the same picture.
    pub fn segment(
        &self,
        picture: &Picture,
        prompts: &[serde_json::Value],
        long_edge: u32,
    ) -> Result<(Planes, Vec<f32>)> {
        let header = serde_json::json!({ "task": "segment", "width": picture.width, "height": picture.height,
                                         "longEdge": long_edge, "prompts": prompts });
        let (reply, data) = self.call(header, &picture.rgb)?;
        let dim = |k: &str| {
            reply[k]
                .as_u64()
                .map(|v| v as u32)
                .with_context(|| format!("tonality-ml sent no {k}"))
        };
        let scores: Vec<f32> = serde_json::from_value(reply["scores"].clone())
            .context("tonality-ml sent no scores")?;
        let planes = Planes {
            width: dim("width")?,
            height: dim("height")?,
            channels: dim("channels")?,
            data,
            made_by: reply["madeBy"].as_str().map(str::to_string),
        };
        ensure!(
            planes.channels as usize == prompts.len() && scores.len() == prompts.len(),
            "tonality-ml answered {} masks and {} scores for {} prompts",
            planes.channels,
            scores.len(),
            prompts.len()
        );
        Ok((planes, scores))
    }

    /// Whether BiRefNet HR may make the subject: then the models are sent the picture at 2048, the size it reads.
    pub fn has_subject_hr(&self) -> bool {
        self.add_ons.iter().any(|a| a == "subject-hr")
    }

    /// One channel per `PARTS` entry, summing to 255, at `long_edge` at most.
    pub fn parts(&self, picture: &Picture, long_edge: u32) -> Result<Planes> {
        self.planes("parts", picture, long_edge)
    }

    /// What has to be warmed again when it changes: the program and the weights (an add-on's sit beside its program),
    /// by name, size and modification time.
    fn warm_key(&self) -> String {
        let stat = |p: &Path| {
            std::fs::metadata(p).map_or_else(
                |_| format!("{} missing", p.display()),
                |m| {
                    let t = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                    format!(
                        "{} {} {}",
                        p.display(),
                        m.len(),
                        t.map_or(0, |d| d.as_secs())
                    )
                },
            )
        };
        let mut files: Vec<PathBuf> = [
            &self.models,
            self.program.parent().unwrap_or(Path::new("/")),
        ]
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "bpk"))
        .collect();
        files.sort();
        files.dedup();
        std::iter::once(stat(&self.program))
            .chain(files.iter().map(|f| stat(f)))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn warm_marker(&self) -> PathBuf {
        self.cache.join("warmed.txt")
    }

    /// Whether the program or the weights changed since the last warm-up recorded in the cache.
    fn needs_warming(&self) -> bool {
        std::fs::read_to_string(self.warm_marker()).map_or(true, |k| k != self.warm_key())
    }

    /// The warm-up (the owner, 2026-12-01). A model's first run on a GPU compiles and tunes its kernels — minutes for
    /// all of them, more with add-ons — and `tonality-ml` keeps what it learns in its cache. So when the program or
    /// the weights changed since the last warm-up, the worker asks for one in the background as it starts; the
    /// process then exits after its idle time as always, and the GPU memory comes back. Later starts only load
    /// weights. A marker in the cache (`warmed.txt`) names what was warmed.
    pub fn warm_in_background(self: &std::sync::Arc<Self>) {
        let (marker, key) = (self.warm_marker(), self.warm_key());
        if !self.needs_warming() {
            return;
        }
        let ml = self.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            tracing::info!("warming the models: their first run on this GPU, in the background");
            match ml.call(serde_json::json!({ "task": "warm" }), &[]) {
                Ok(_) => {
                    tracing::info!("models warm in {:.0} s", t.elapsed().as_secs_f64());
                    if let Err(e) = std::fs::create_dir_all(&ml.cache)
                        .and_then(|()| std::fs::write(&marker, key))
                    {
                        tracing::warn!(
                            "couldn't record the warm-up ({e}); it will run again next start"
                        );
                    }
                }
                Err(e) => tracing::warn!(
                    "warming the models failed ({e:#}); the first photo will pay for it"
                ),
            }
        });
    }

    /// How near each point is, one channel, 255 the nearest, at `long_edge` at most.
    pub fn depth(&self, picture: &Picture, long_edge: u32) -> Result<Planes> {
        self.planes("depth", picture, long_edge)
    }

    pub fn faces(&self, picture: &Picture) -> Result<Vec<Face>> {
        let header = serde_json::json!({ "task": "faces", "width": picture.width, "height": picture.height });
        let (reply, _) = self.call(header, &picture.rgb)?;
        Ok(serde_json::from_value(reply["faces"].clone())?)
    }
}

/// Write one framed request, read one framed reply (the format is in crates/ml/src/main.rs).
fn exchange(
    socket: &mut UnixStream,
    header: &serde_json::Value,
    pixels: &[u8],
) -> Result<(serde_json::Value, Vec<u8>)> {
    let header = serde_json::to_vec(header)?;
    socket.write_all(&(header.len() as u32).to_le_bytes())?;
    socket.write_all(&header)?;
    socket.write_all(pixels)?;
    let mut len = [0u8; 4];
    socket.read_exact(&mut len)?;
    let mut reply = vec![0u8; u32::from_le_bytes(len) as usize];
    socket.read_exact(&mut reply)?;
    let reply: serde_json::Value = serde_json::from_slice(&reply)?;
    if reply["ok"] != true {
        bail!(
            "tonality-ml: {}",
            reply["error"].as_str().unwrap_or("failed")
        );
    }
    let size: u64 = ["width", "height", "channels"]
        .iter()
        .map(|k| reply[*k].as_u64().unwrap_or(0))
        .product();
    ensure!(
        size <= 64 << 20,
        "tonality-ml sent an implausible {size}-byte reply"
    );
    let mut payload = vec![0u8; size as usize];
    socket.read_exact(&mut payload)?;
    Ok((reply, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a crash moves the models to the CPU; the clean exit an idle `tonality-ml` makes on its own doesn't.
    #[test]
    fn a_crash_is_told_from_an_idle_exit() {
        let run = |script: &str| {
            let mut child = Command::new("sh").arg("-c").arg(script).spawn().unwrap();
            ended_abnormally(&mut child)
        };
        assert!(!run("exit 0"), "an idle exit");
        assert!(run("exit 101"), "a panic");
        assert!(run("kill -SEGV $$"), "a segfault");
        assert!(
            run("sleep 30"),
            "still running after its socket failed: ended, and counted"
        );
    }

    /// Warmed once per program and weights: again when either changes, an add-on's weights beside its program too.
    #[test]
    fn warms_again_only_when_the_program_or_the_weights_change() {
        let tmp = tempfile::tempdir().unwrap();
        let (bin, models, cache) = (
            tmp.path().join("bin"),
            tmp.path().join("models"),
            tmp.path().join("cache"),
        );
        for d in [&bin, &models, &cache] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(bin.join("tonality-ml"), b"program").unwrap();
        std::fs::write(models.join("birefnet.bpk"), b"weights").unwrap();
        let ml = Ml {
            program: bin.join("tonality-ml"),
            models: models.clone(),
            cache: cache.clone(),
            running: Mutex::new(None),
            add_ons: Vec::new(),
            gpu_share: GPU_SHARE,
            stage: Mutex::new(None),
        };
        assert!(ml.needs_warming(), "never warmed");
        std::fs::write(ml.warm_marker(), ml.warm_key()).unwrap();
        assert!(!ml.needs_warming(), "warmed, nothing changed");
        std::fs::write(models.join("birefnet.bpk"), b"new weights").unwrap();
        assert!(ml.needs_warming(), "the weights changed");
        std::fs::write(ml.warm_marker(), ml.warm_key()).unwrap();
        std::fs::write(bin.join("depth-da3.bpk"), b"an add-on's").unwrap();
        assert!(
            ml.needs_warming(),
            "an add-on's weights appeared beside the program"
        );
    }

    /// A mask is credited to the model the program says made it, whatever the add-ons installed would have run;
    /// one from a program that doesn't say, as before.
    #[test]
    fn credits_the_models_that_answered() {
        let ml = Ml {
            program: PathBuf::new(),
            models: PathBuf::new(),
            cache: PathBuf::new(),
            running: Mutex::new(None),
            add_ons: vec!["depth-da3".to_string(), "matte-vitmatte".to_string()],
            gpu_share: GPU_SHARE,
            stage: Mutex::new(None),
        };
        let by = |made_by: Option<&str>| Planes {
            width: 1,
            height: 1,
            channels: 1,
            data: vec![0],
            made_by: made_by.map(str::to_string),
        };
        // No room for the add-ons' models when this photo was asked for: the built-in ones answered.
        let credits = ml.credits(
            &by(Some("birefnet")),
            &by(Some("multiclass")),
            &by(Some("depth")),
        );
        assert_eq!(credits["subject"], "BiRefNet lite");
        assert_eq!(credits["depth"], "Depth Anything V2 Small");
        assert_eq!(
            credits["sky"],
            "Depth Anything V2 Small's farthest plane, its edges from the photo"
        );
        for part in ["skin", "face-skin", "body-skin", "hair", "clothes"] {
            assert_eq!(credits[part], "MediaPipe multi-class segmentation");
        }
        assert_eq!(credits["faces"], "YuNet");
        // Room for them, and for a model no add-on listed here installs.
        let credits = ml.credits(&by(Some("subject-hr")), &by(None), &by(Some("depth-da3")));
        assert_eq!(credits["subject"], "BiRefNet HR-matting");
        assert_eq!(credits["depth"], "Depth Anything 3 Metric-Large");
        // Refined ("Refine edges").
        let credits = ml.credits(&by(Some("birefnet+matte-vitmatte")), &by(None), &by(None));
        assert_eq!(credits["subject"], "BiRefNet lite, edges by ViTMatte");
        // A model this worker has no words for yet: its id.
        let credits = ml.credits(&by(Some("subject-next")), &by(None), &by(None));
        assert_eq!(credits["subject"], "subject-next");
        // A program that doesn't say: by the add-ons, with the same names as ever.
        let credits = ml.credits(&by(None), &by(None), &by(None));
        assert_eq!(credits, ml.made_by());
        assert_eq!(credits["subject"], "BiRefNet lite");
        assert_eq!(credits.len(), 9);
    }
}
