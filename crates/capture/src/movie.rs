// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A take's mosaic developed into a movie: what `MosaicDevelop.run` does on the phone, with ffmpeg at both ends. The
//! decoder, the GPU and the encoder each work on their own thread, a few frames apart, so the slowest of the three
//! sets the pace and the others wait for it.

use crate::develop::{Chroma, Developer, Size};
use crate::ffmpeg::{Codec, Decoder, Encoder, Output, Tools};
use crate::take::Take;
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use tonality_engine::Gpu;

/// How a take is developed.
#[derive(Clone, Debug)]
pub struct Options {
    pub size: Size,
    pub chroma: Chroma,
    pub codec: Codec,
    /// The mean rate in Mbit/s; `None` takes `default_mbit` of the picture.
    pub mbit: Option<f64>,
    pub crf: Option<f64>,
    pub preset: Option<String>,
    /// Stops of exposure on top of the camera's gain.
    pub exposure: f32,
    /// Frames left out at the start, and how many are developed at most.
    pub skip: u64,
    pub frames: Option<u64>,
    /// Whether the take's sound is copied beside the picture (never with `skip` or `frames`: it would not line up).
    pub sound: bool,
    /// Where the movie goes; `None` puts `developed-full.mov` or `developed-half.mov` in the take's folder.
    pub out: Option<PathBuf>,
    /// Whether a movie already there is written again.
    pub force: bool,
    /// Told the frames done and the take's total (0 if unknown) about twice a second.
    pub progress: Option<Progress>,
}

/// Told the frames done and the take's total: the command line's line, or the worker's job.
#[derive(Clone)]
pub struct Progress(pub std::sync::Arc<dyn Fn(u64, u64) + Send + Sync>);

impl Progress {
    pub fn new(f: impl Fn(u64, u64) + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(f))
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Progress")
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::Full,
            chroma: Chroma::C420,
            codec: Codec::X265,
            mbit: None,
            crf: None,
            preset: None,
            exposure: 0.0,
            skip: 0,
            frames: None,
            sound: true,
            out: None,
            force: false,
            progress: None,
        }
    }
}

/// A rate for a picture of that size when none is asked: 0.12 bit a pixel and frame at 30 frames a second (45 Mbit/s
/// for the full open gate, 11.5 for its half), growing as the square root of the frame rate since frames closer in
/// time share more.
pub fn default_mbit(size: [u32; 2], fps: u32) -> f64 {
    let pixels = f64::from(size[0]) * f64::from(size[1]);
    (pixels * 0.12 * 30.0 * (f64::from(fps.max(1)) / 30.0).sqrt() / 1e6).max(1.0)
}

/// What a develop did, written beside the movie as `develop-linux.json`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub movie: String,
    pub size: String,
    pub width: u32,
    pub height: u32,
    pub pix_fmt: String,
    /// The rate the movie plays at, and the one its frames were recorded at (the same unless undercranked or
    /// overcranked).
    pub fps: u32,
    pub recorded_fps: u32,
    /// Frames developed, and frames written again to fill the place of frames the take lacks.
    pub frames: u64,
    pub filled: u64,
    pub seconds: f64,
    pub frames_per_second: f64,
    /// Each frame's mean time on the GPU, upload and read-back included, in milliseconds.
    pub gpu_ms: f64,
    /// The time the GPU's thread waited for the decoder and for the encoder, in seconds.
    pub waited_for_decoder: f64,
    pub waited_for_encoder: f64,
    pub bytes: u64,
    pub mbit_per_second: f64,
    pub gpu: String,
    pub skipped: bool,
}

/// Where a take's developed movie goes when no path is given.
pub fn default_output(take: &Path, size: Size) -> PathBuf {
    take.join(match size {
        Size::Full => "developed-full.mov",
        Size::Half { .. } => "developed-half.mov",
        Size::Grey { colour: false, .. } => "developed-grey.mov",
        Size::Grey { colour: true, .. } => "developed-combined.mov",
    })
}

/// Develops the take in `folder`.
pub fn develop_take(gpu: &Gpu, tools: &Tools, folder: &Path, options: &Options) -> Result<Report> {
    let mut take = Take::open(folder)?;
    let layout = take.layout.clone();
    let mut developer = Developer::new(gpu, &layout, options.size, options.chroma)?;
    developer.exposure = options.exposure;
    if let Size::Grey { .. } = options.size {
        // Each colour's correction: the take's own, estimated from its first seconds when it has none.
        developer.gains = crate::grey::Corrections::of(gpu, tools, folder)?.gains;
    }
    let developer = developer;
    let out = options
        .out
        .clone()
        .unwrap_or_else(|| default_output(folder, options.size));
    let mut report = Report {
        movie: out.display().to_string(),
        size: options.size.name().to_string(),
        width: developer.output[0],
        height: developer.output[1],
        pix_fmt: options.chroma.pix_fmt().to_string(),
        fps: layout.plays_at(),
        recorded_fps: layout.fps,
        frames: 0,
        filled: 0,
        seconds: 0.0,
        frames_per_second: 0.0,
        gpu_ms: 0.0,
        waited_for_decoder: 0.0,
        waited_for_encoder: 0.0,
        bytes: 0,
        mbit_per_second: 0.0,
        gpu: gpu.adapter_info.name.clone(),
        skipped: false,
    };
    if out.exists() && !options.force {
        report.skipped = true;
        return Ok(report);
    }

    // Each frame's time, to pair it with its line of `mosaic-frames.jsonl` and to find the frames the take lacks.
    let times = tools.frame_times(&take.movie()).unwrap_or_default();
    let total = (times.len() as u64).saturating_sub(options.skip);
    let total = options.frames.map_or(total, |n| n.min(total));
    let whole = options.skip == 0 && options.frames.is_none();
    // Played at another rate than it was recorded at, the sound would not match: it stays in the mosaic.
    let sound =
        options.sound && whole && layout.plays_at() == layout.fps && tools.has_sound(&take.movie());
    let output = Output {
        size: developer.output,
        chroma: options.chroma,
        fps: layout.plays_at(),
        fps_den: 1,
        rotation: layout.rotation,
        codec: options.codec.clone(),
        mbit: options
            .mbit
            .unwrap_or_else(|| default_mbit(developer.output, layout.plays_at())),
        crf: options.crf,
        preset: options.preset.clone(),
        sound: sound.then(|| take.movie()),
        hlg: true,
    };
    // Written under another name until it is whole, as the phone does.
    let partial = out.with_extension(format!(
        "partial.{}",
        out.extension().and_then(|e| e.to_str()).unwrap_or("mov")
    ));
    let mut decoder = Decoder::open(tools, &take.movie(), &layout)?;
    let mut encoder = Encoder::open(tools, &output, &partial)?;

    let started = Instant::now();
    let (mut gpu_time, mut decoder_wait, mut encoder_wait) =
        (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let (mut frames, mut filled) = (0u64, 0u64);
    let fps = f64::from(layout.fps.max(1));
    let (skip, limit) = (options.skip, options.frames);

    let result: Result<()> = std::thread::scope(|scope| {
        // Decoded frames come one way and their buffers go back the other, so no frame is allocated twice.
        let (decoded_tx, decoded_rx) = sync_channel::<Result<Vec<u8>>>(2);
        let (spare_tx, spare_rx) = sync_channel::<Vec<u8>>(4);
        let (picture_tx, picture_rx) = sync_channel::<(Vec<u8>, u64)>(2);
        let (used_tx, used_rx) = sync_channel::<Vec<u8>>(4);
        let decoder = &mut decoder;
        let encoder = &mut encoder;

        scope.spawn(move || {
            let mut n = 0u64;
            let mut skipped = Vec::new();
            loop {
                // A frame left out is read into the same buffer as the one before it.
                let mut buffer = if n < skip {
                    std::mem::take(&mut skipped)
                } else {
                    spare_rx.try_recv().unwrap_or_default()
                };
                let got = decoder.read(&mut buffer);
                n += 1;
                let message = match got {
                    Ok(true) if n <= skip => {
                        skipped = buffer;
                        continue;
                    }
                    Ok(true) => Ok(buffer),
                    Ok(false) => break,
                    Err(e) => Err(e),
                };
                let failed = message.is_err();
                if decoded_tx.send(message).is_err() || failed {
                    break;
                }
            }
        });
        let writer = scope.spawn(move || -> Result<()> {
            let mut last: Vec<u8> = Vec::new();
            for (picture, fill) in picture_rx {
                for _ in 0..fill {
                    encoder.write(&last)?;
                }
                encoder.write(&picture)?;
                let _ = used_tx.try_send(std::mem::replace(&mut last, picture));
            }
            Ok(())
        });

        let mut next_slot = 0u64;
        let mut told = Instant::now();
        let outcome: Result<()> = (|| {
            loop {
                if limit.is_some_and(|n| frames >= n) {
                    break;
                }
                let waiting = Instant::now();
                let Ok(decoded) = decoded_rx.recv() else {
                    break;
                };
                decoder_wait += waiting.elapsed();
                let decoded = decoded?;
                let index = (skip + frames) as usize;
                // The frame's time from the take's first frame, and its place among frames evenly spaced.
                let t = match (times.get(index), times.first()) {
                    (Some(t), Some(first)) => t - first,
                    _ => index as f64 / fps,
                };
                let slot = if whole {
                    (t * fps).round().max(0.0) as u64
                } else {
                    frames
                };
                let fill = if frames == 0 {
                    0
                } else {
                    slot.saturating_sub(next_slot)
                };
                next_slot = next_slot.max(slot) + 1;

                let on_gpu = Instant::now();
                let mut picture = used_rx.try_recv().unwrap_or_default();
                developer.develop(&decoded, &take.nearest(t), &mut picture)?;
                gpu_time += on_gpu.elapsed();
                let _ = spare_tx.try_send(decoded);

                let waiting = Instant::now();
                if picture_tx.send((picture, fill)).is_err() {
                    break;
                }
                encoder_wait += waiting.elapsed();
                frames += 1;
                filled += fill;
                if let Some(progress) = &options.progress
                    && told.elapsed() > Duration::from_millis(500)
                {
                    (progress.0)(frames, total);
                    told = Instant::now();
                }
            }
            Ok(())
        })();
        drop(picture_tx);
        drop(decoded_rx);
        let written = writer.join().expect("the encoder's thread");
        // The encoder's own failure says more than the closed channel it leaves behind.
        written.and(outcome)
    });

    let early = result.is_err() || limit.is_some_and(|n| frames >= n);
    let decoded = decoder.close(early);
    if let Err(e) = result.and(decoded) {
        encoder.abandon();
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    if frames == 0 {
        encoder.abandon();
        let _ = std::fs::remove_file(&partial);
        bail!("{} has no frame to develop", take.movie().display());
    }
    encoder.finish()?;
    std::fs::rename(&partial, &out).with_context(|| out.display().to_string())?;

    let seconds = started.elapsed().as_secs_f64();
    report.frames = frames;
    report.filled = filled;
    report.seconds = seconds;
    report.frames_per_second = frames as f64 / seconds.max(1e-9);
    report.gpu_ms = gpu_time.as_secs_f64() * 1000.0 / frames as f64;
    report.waited_for_decoder = decoder_wait.as_secs_f64();
    report.waited_for_encoder = encoder_wait.as_secs_f64();
    report.bytes = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    report.mbit_per_second = report.bytes as f64 * 8.0 * f64::from(layout.plays_at().max(1))
        / ((frames + filled) as f64 * 1e6);
    if options.out.is_none() {
        let _ = std::fs::write(
            folder.join("develop-linux.json"),
            serde_json::to_vec_pretty(&report)?,
        );
    }
    Ok(report)
}
