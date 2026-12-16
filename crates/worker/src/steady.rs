// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video-steady` (docs/VIDEO.md, "Steadying"): a clip's shaking measured (`/v1/video/steady`), and each
//! frame warped against it where a clip is rendered, postered or put in a timeline (`frame`). The measuring is
//! `tonality_video::steady`'s: by the phone's motion where the take's files are beside the film, else by the
//! picture, fitted to the budget asked (the most the picture may be enlarged); a steadying by the picture already
//! measured is fitted again from what it kept, without reading the film. The steadying is written to the outbox as
//! `steady.json`, which the api reads and keeps in the clip's edit.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender as Sender;
use tonality_video::edit::{ClipEdit, Steadying};
use tonality_video::ffmpeg::FrameReader;
use tonality_video::media::Clip;
use tonality_video::steady::{self, Correlator, TakeMotion};

use crate::Worker;
use crate::export::{Kit, Progress};

/// The result's name in the job's outbox.
pub const FILE: &str = "steady.json";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteadyRequest {
    pub job_id: String,
    pub path: std::path::PathBuf,
    pub clip: Clip,
    /// The most the picture may be enlarged (`steady::budget`); the default where none.
    #[serde(default)]
    pub budget: Option<f32>,
    /// The clip's steadying as it stands: one by the picture keeps what it measured, and is fitted to the budget
    /// again without reading the film.
    #[serde(default)]
    pub previous: Option<Steadying>,
    /// The take's folder, where its motion is, when the film is kept elsewhere (in Immich); else beside the film.
    #[serde(default)]
    pub motion: Option<std::path::PathBuf>,
}

/// `frame`, a texture of `size` (the clip decoded, turned by `edit`), steadied at `time` seconds of the file.
pub fn frame(
    kit: &Kit,
    c: &Clip,
    edit: &ClipEdit,
    size: [u32; 2],
    time: f64,
    frame: wgpu::Texture,
) -> wgpu::Texture {
    let Some(s) = &edit.steady else {
        return frame;
    };
    let m = steady::frame_map(s, time, [c.width, c.height], edit.turns, size);
    let params = tonality_color::geometry::WarpParams {
        m: steady::columns(&m),
        out_size: size,
        _pad: [0; 2],
    };
    kit.warp.apply(&kit.gpu, &frame, &params)
}

/// The take's motion in `dir`, if its files are there and read.
fn motion_in(dir: &Path, c: &Clip) -> Option<Result<TakeMotion>> {
    if !steady::MOTION_FILES.iter().all(|f| dir.join(f).is_file()) {
        return None;
    }
    Some((|| {
        let motion = std::fs::read_to_string(dir.join("motion.csv"))?;
        let frames = std::fs::read_to_string(dir.join("frames.csv"))?;
        let sensor = TakeMotion::sensor_beside(dir, (c.width, c.height));
        TakeMotion::parse(&motion, &frames, sensor)
    })())
}

/// The clip's steadying: by the take's motion where it has it, else by the picture, every frame of the file.
pub fn measure(req: &SteadyRequest, tx: &Sender<Progress>) -> Result<Steadying> {
    let c = &req.clip;
    let stage = |name: &str, overall: f64| {
        let _ = tx.send(Progress::Stage {
            stage: name.into(),
            overall: overall as f32,
        });
    };
    let budget = steady::budget(req.budget);
    let dir = req.motion.as_deref().or_else(|| req.path.parent());
    match dir.and_then(|d| motion_in(d, c)) {
        Some(Ok(take)) => {
            stage("motion", 0.5);
            return Ok(steady::from_motion(
                &take,
                &take.movie_times,
                c.width,
                c.height,
                steady::SECONDS,
                0.0,
                budget,
            ));
        }
        Some(Err(e)) => tracing::warn!("{}: by the picture, as {e:#}", c.rel),
        None => {}
    }
    if let Some(previous) = &req.previous
        && let Some(motion) = steady::measured(previous)
    {
        stage("fit", 0.5);
        return Ok(steady::fit(&previous.times, &motion, budget));
    }
    stage("measure", 0.0);
    let (num, den) = tonality_video::ffmpeg::rate(c);
    let step = f64::from(den) / f64::from(num);
    let total = (c.duration / step).max(1.0);
    let mut reader = FrameReader::grey(&req.path, c, steady::MEASURE_WIDTH)?;
    let correlator = Correlator::new(reader.size[0], reader.size[1])?;
    let (mut times, mut motion) = (Vec::new(), Vec::new());
    let mut previous = None;
    while let Some(grey) = reader.read_frame()? {
        let spectrum = correlator.spectrum(grey);
        motion.push(match &previous {
            Some(p) => correlator.moved_share(p, &spectrum),
            None => (0.0, 0.0),
        });
        times.push(times.len() as f64 * step);
        previous = Some(spectrum);
        if times.len() % 15 == 0 {
            stage("measure", (0.97 * times.len() as f64 / total).min(0.97));
        }
    }
    reader.finish()?;
    anyhow::ensure!(times.len() > 1, "the clip has too few frames to steady");
    Ok(steady::fit(&times, &motion, budget))
}

/// Measured and written to the job's outbox.
fn run(req: &SteadyRequest, outbox: &Path, tx: &Sender<Progress>) -> Result<Progress> {
    let s = measure(req, tx)?;
    let dir = outbox.join(&req.job_id);
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(FILE);
    let bytes = serde_json::to_vec(&s)?;
    std::fs::write(&out, &bytes).context("writing the steadying")?;
    Ok(Progress::Done {
        file: FILE.into(),
        sha1: String::new(),
        bytes: bytes.len() as u64,
        width: req.clip.width,
        height: req.clip.height,
    })
}

/// `POST /v1/video/steady`: the clip's shaking measured, its progress streamed as an export's, the steadying in the
/// outbox as `steady.json`. On the CPU (and ffmpeg's decoding): no GPU needed, but one at a time with the GPU's work,
/// as it reads every frame.
pub async fn handler(State(w): State<Arc<Worker>>, Json(mut req): Json<SteadyRequest>) -> Response {
    if crate::outbox_dir(&w, &req.job_id).is_none() || !req.path.is_absolute() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Err(e) = crate::video::as_developed(&w, &mut req.path, &mut req.clip) {
        return (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response();
    }
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Progress>();
    let w2 = w.clone();
    tokio::spawn(async move {
        let _slot = w2.export_slot.acquire().await;
        let outbox = w2.cache.join("outbox");
        let tx2 = tx.clone();
        let result = tokio::task::spawn_blocking(move || run(&req, &outbox, &tx2)).await;
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => Progress::Failed {
                message: format!("steadying crashed: {e}"),
            },
        };
        if let Progress::Failed { message } = &last {
            tracing::error!("steadying failed: {message}");
        }
        let _ = tx.send(last);
    });
    use futures_util::StreamExt;
    let lines = tokio_stream::wrappers::UnboundedReceiverStream::new(rx)
        .map(|p| Ok::<_, std::convert::Infallible>(serde_json::to_string(&p).unwrap() + "\n"));
    (
        [("content-type", "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
        .into_response()
}
