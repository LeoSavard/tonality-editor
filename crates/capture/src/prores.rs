// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A ProRes RAW movie developed into an HLG film, as a take is (`movie`): its frames from the decoder program, each
//! developed at full size through Tonalité's ingest (`develop::SensorDeveloper`), then encoded with the movie's sound.
//!
//! The decoder isn't in this repository (docs/VIDEO.md, "ProRes RAW"). It is a program of its own,
//! `tonality-prores-raw`, run as ffmpeg is: `probe <movie>` writes one JSON object, and `decode <movie>` (every
//! `--step`th frame from `--from` on, for several to share a movie) writes each
//! frame as `PRRF`, a 32-bit little-endian length, a JSON object (`index`, `width`, `height`, `damaged`, `header`;
//! or `index` and `error` with a size of 0), then `width × height` 16-bit little-endian sensels, as stored. Where no
//! such program is found, there is nothing to develop with.

use crate::develop::{Pending, SensorDeveloper, Size};
use crate::ffmpeg::{Encoder, Output, Tools};
use crate::movie::{Options, Report, default_mbit};
use crate::take::MosaicFrame;
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::collections::VecDeque;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use tonality_engine::Gpu;

/// The decoder program.
#[derive(Clone, Debug)]
pub struct Program {
    pub path: PathBuf,
}

impl Program {
    /// `TONALITY_PRORES_RAW`, else `tonality-prores-raw` on the `PATH`; `None` where there is neither.
    pub fn find() -> Option<Self> {
        if let Some(p) = std::env::var_os("TONALITY_PRORES_RAW").map(PathBuf::from) {
            return p.is_file().then_some(Self { path: p });
        }
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|d| d.join("tonality-prores-raw"))
            .find(|p| p.is_file())
            .map(|path| Self { path })
    }

    /// The movie's ProRes RAW tracks.
    pub fn probe(&self, movie: &Path) -> Result<Probe> {
        let out = Command::new(&self.path)
            .arg("probe")
            .arg(movie)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("running {}", self.path.display()))?;
        if !out.status.success() {
            bail!(
                "{} could not read {}: {}",
                self.path.display(),
                movie.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        serde_json::from_slice(&out.stdout).context("the decoder's probe")
    }

    /// The frames of track `track`, as they are decoded.
    pub fn frames(&self, movie: &Path, track: u32) -> Result<Frames> {
        self.frames_from(movie, track, 0, 1)
    }

    /// Every `step`th frame of track `track` from frame `from` on, as they are decoded.
    pub fn frames_from(&self, movie: &Path, track: u32, from: u64, step: u64) -> Result<Frames> {
        let mut child = Command::new(&self.path)
            .arg("decode")
            .arg(movie)
            .args(["--track", &track.to_string()])
            .args(["--from", &from.to_string()])
            .args(["--step", &step.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", self.path.display()))?;
        let out = BufReader::with_capacity(8 << 20, child.stdout.take().expect("piped"));
        Ok(Frames { child, out })
    }
}

/// What `probe` says of a movie.
#[derive(Clone, Debug, Deserialize)]
pub struct Probe {
    pub tracks: Vec<Track>,
}

/// One ProRes RAW video track.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub time_scale: u32,
    pub frames: u64,
    /// The first frame's, in `time_scale`.
    pub frame_duration: u32,
    /// The first frame's header.
    pub first: Option<Header>,
}

impl Track {
    /// The rate, as a fraction in lowest terms: `time_scale / frame_duration`.
    pub fn rate(&self) -> (u32, u32) {
        fn gcd(a: u32, b: u32) -> u32 {
            if b == 0 { a } else { gcd(b, a % b) }
        }
        let (n, d) = (self.time_scale.max(1), self.frame_duration.max(1));
        let g = gcd(n, d).max(1);
        (n / g, d / g)
    }
}

/// A frame's header, as the decoder gives it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Header {
    pub width: u32,
    pub height: u32,
    /// `RGGB`, `GRBG`, `GBRG` or `BGGR`, in stored orientation.
    pub pattern: String,
    pub black: f32,
    pub white: f32,
    #[serde(default)]
    pub wb_red: Option<f32>,
    #[serde(default)]
    pub wb_blue: Option<f32>,
    /// Camera RGB → XYZ (D65), row by row.
    pub matrix: [[Option<f32>; 3]; 3],
    #[serde(default)]
    pub gain: Option<f32>,
}

impl Header {
    /// Where red is in each 2 × 2 cell: column, row.
    pub fn red_at(&self) -> Result<[u32; 2]> {
        Ok(match self.pattern.as_str() {
            "RGGB" => [0, 0],
            "GRBG" => [1, 0],
            "GBRG" => [0, 1],
            "BGGR" => [1, 1],
            p => bail!("a Bayer pattern of {p:?}"),
        })
    }

    /// The frame's colour as the develop takes it: camera RGB, white-balanced, → XYZ, and the gain after it. A camera
    /// that writes white-balance factors other than 1 has them folded into the matrix (`XYZ = gain × M × diag(wb_red,
    /// 1, wb_blue) × cam`).
    pub fn frame(&self, t: f64) -> MosaicFrame {
        let wb = [self.wb_red.unwrap_or(1.0), 1.0, self.wb_blue.unwrap_or(1.0)];
        let identity = |r: usize, c: usize| if r == c { 1.0 } else { 0.0 };
        let matrix = std::array::from_fn(|i| {
            let (r, c) = (i / 3, i % 3);
            self.matrix[r][c].unwrap_or(identity(r, c)) * wb[c]
        });
        MosaicFrame {
            t,
            gain: self
                .gain
                .filter(|g| g.is_finite() && *g > 0.0)
                .unwrap_or(1.0),
            matrix,
        }
    }
}

/// A decoded frame's description.
#[derive(Clone, Debug, Deserialize)]
pub struct FrameInfo {
    pub index: u64,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub damaged: u32,
    #[serde(default)]
    pub header: Option<Header>,
    #[serde(default)]
    pub error: Option<String>,
}

/// The frames a `decode` writes, read one after another.
pub struct Frames {
    child: Child,
    out: BufReader<ChildStdout>,
}

impl Frames {
    /// The next frame: its description, its sensels in `sensels`; `None` at the end.
    pub fn next(&mut self, sensels: &mut Vec<u16>) -> Result<Option<FrameInfo>> {
        let mut magic = [0u8; 4];
        match self.out.read_exact(&mut magic) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        if &magic != b"PRRF" {
            bail!("the decoder wrote {magic:?} where a frame starts");
        }
        let mut len = [0u8; 4];
        self.out.read_exact(&mut len)?;
        let len = u32::from_le_bytes(len) as usize;
        if len > 1 << 20 {
            bail!("a frame's description of {len} bytes");
        }
        let mut json = vec![0u8; len];
        self.out.read_exact(&mut json)?;
        let info: FrameInfo = serde_json::from_slice(&json).context("a frame's description")?;
        // Read where they will lie: a 4224 × 2240 frame is 19 MB, and a copy of it for each frame is time the
        // decoder waits at its pipe.
        sensels.resize(info.width as usize * info.height as usize, 0);
        self.out.read_exact(bytemuck::cast_slice_mut(sensels))?;
        for s in sensels.iter_mut() {
            *s = u16::from_le(*s);
        }
        Ok(Some(info))
    }

    /// Waits for the program; `early`: stopped before its end, which is no failure.
    pub fn close(mut self, early: bool) -> Result<()> {
        if early {
            let _ = self.child.kill();
            let _ = self.child.wait();
            return Ok(());
        }
        let mut err = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut err);
        }
        let status = self.child.wait()?;
        if !status.success() {
            bail!("the ProRes RAW decoder failed: {}", err.trim());
        }
        Ok(())
    }
}

/// The frames kept on the GPU at once: while one is read back and the next uploaded, the GPU has another to work
/// on. Their order is kept, and each is developed as it would be alone.
const IN_FLIGHT: usize = 3;

/// The decoder programs run at once, each on its share of the frames (`--from`, `--step`). One program gives a
/// 4224 × 2240 movie's frames at about 16 a second, most of it the frames' way back from its GPU and through its
/// pipe, on one thread; the develop takes more.
const DECODERS: u64 = 3;

/// Develops ProRes RAW `movie` (its first ProRes RAW track) into `out`, at full size (the only size it has), with its
/// sound. `options.size`, `skip` and `out` are not read; `frames` limits how many are developed. Written under another
/// name until whole; an `out` already there is kept unless `options.force`.
pub fn develop_movie(
    gpu: &Gpu,
    tools: &Tools,
    program: &Program,
    movie: &Path,
    out: &Path,
    options: &Options,
) -> Result<Report> {
    let probe = program.probe(movie)?;
    let Some(track) = probe.tracks.first().cloned() else {
        bail!("{} has no ProRes RAW track", movie.display());
    };
    let first = track
        .first
        .clone()
        .with_context(|| format!("{}'s first frame has no header", movie.display()))?;
    let (fps, fps_den) = track.rate();
    let mut developer = SensorDeveloper::new(
        gpu,
        [first.width, first.height],
        first.red_at()?,
        options.chroma,
    )?;
    developer.exposure = options.exposure;
    let developer = developer;
    let shown_fps = (f64::from(fps) / f64::from(fps_den)).round().max(1.0) as u32;
    let mut report = Report {
        movie: out.display().to_string(),
        size: Size::Full.name().to_string(),
        width: developer.output[0],
        height: developer.output[1],
        pix_fmt: options.chroma.pix_fmt().to_string(),
        fps: shown_fps,
        recorded_fps: shown_fps,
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
    let total = options.frames.map_or(track.frames, |n| n.min(track.frames));
    let whole = options.frames.is_none();
    let output = Output {
        size: developer.output,
        chroma: options.chroma,
        fps,
        fps_den,
        // The picture as the sensor has it: the clip's own turns stand it up, as they do its proxy.
        rotation: 0,
        codec: options.codec.clone(),
        mbit: options
            .mbit
            .unwrap_or_else(|| default_mbit(developer.output, shown_fps)),
        crf: options.crf,
        preset: options.preset.clone(),
        sound: (options.sound && whole && tools.has_sound(movie)).then(|| movie.to_path_buf()),
        hlg: true,
    };
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = out.with_extension(format!(
        "partial.{}",
        out.extension().and_then(|e| e.to_str()).unwrap_or("mov")
    ));
    // Decoder `k` of `n` reads frames k, k + n, k + 2n…
    let decoders = DECODERS.min(total.max(1));
    let mut frames_in = (0..decoders)
        .map(|k| program.frames_from(movie, track.id, k, decoders))
        .collect::<Result<Vec<Frames>>>()?;
    let mut encoder = Encoder::open(tools, &output, &partial)?;
    let started = Instant::now();
    let (mut gpu_time, mut decoder_wait, mut encoder_wait) =
        (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let (mut frames, mut filled) = (0u64, 0u64);
    let seconds_per_frame = f64::from(fps_den) / f64::from(fps.max(1));

    let result: Result<()> = std::thread::scope(|scope| {
        let (picture_tx, picture_rx) = sync_channel::<(Vec<u8>, u64)>(2);
        let (used_tx, used_rx) = sync_channel::<Vec<u8>>(3);
        let encoder = &mut encoder;
        // Each decoder's frames, and the frames' buffers given back to it.
        let mut decoded = Vec::new();
        let mut spare = Vec::new();
        for frames_in in &mut frames_in {
            let (decoded_tx, decoded_rx) = sync_channel::<Result<(FrameInfo, Vec<u16>)>>(1);
            let (spare_tx, spare_rx) = sync_channel::<Vec<u16>>(2);
            decoded.push(decoded_rx);
            spare.push(spare_tx);
            scope.spawn(move || {
                loop {
                    let mut sensels = spare_rx.try_recv().unwrap_or_default();
                    let message = match frames_in.next(&mut sensels) {
                        Ok(Some(info)) => Ok((info, sensels)),
                        Ok(None) => break,
                        Err(e) => Err(e),
                    };
                    let failed = message.is_err();
                    if decoded_tx.send(message).is_err() || failed {
                        break;
                    }
                }
            });
        }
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
        let mut told = Instant::now();
        // A frame the decoder couldn't read takes the place of the next good one's picture, so the film keeps its
        // length and its sound stays in step.
        let mut owed = 0u64;
        // The frames on the GPU, each with the unread frames before it, oldest first; and how many frames of the
        // film they and the ones finished make.
        let mut in_flight: VecDeque<(Pending, u64)> = VecDeque::new();
        let mut begun = 0u64;
        let mut ended = false;
        // The decoder the next frame comes from: each in turn, which is the movie's order.
        let mut turn = 0usize;
        let outcome: Result<()> = (|| {
            loop {
                let more = !ended && begun < total;
                if in_flight.len() >= IN_FLIGHT || !more {
                    let Some((pending, fill)) = in_flight.pop_front() else {
                        break;
                    };
                    let on_gpu = Instant::now();
                    let mut picture = used_rx.try_recv().unwrap_or_default();
                    developer.finish(pending, &mut picture)?;
                    gpu_time += on_gpu.elapsed();
                    // Frames the decoder couldn't read are the frame before them again (the writer's fill), or,
                    // before the first good one, this one.
                    let waiting = Instant::now();
                    let sent = if frames == 0 {
                        (0..fill).all(|_| picture_tx.send((picture.clone(), 0)).is_ok())
                            && picture_tx.send((picture, 0)).is_ok()
                    } else {
                        picture_tx.send((picture, fill)).is_ok()
                    };
                    if !sent {
                        break;
                    }
                    encoder_wait += waiting.elapsed();
                    frames += 1;
                    filled += fill;
                    if let Some(progress) = &options.progress
                        && told.elapsed() > Duration::from_millis(500)
                    {
                        (progress.0)(frames + filled, total);
                        told = Instant::now();
                    }
                    continue;
                }
                let waiting = Instant::now();
                let from = turn;
                turn = (turn + 1) % decoded.len();
                let Ok(message) = decoded[from].recv() else {
                    ended = true;
                    continue;
                };
                decoder_wait += waiting.elapsed();
                let (info, sensels) = message?;
                let Some(header) = info.header.as_ref().filter(|_| info.error.is_none()) else {
                    tracing_note(&format!(
                        "{}: frame {}: {}",
                        movie.display(),
                        info.index,
                        info.error.as_deref().unwrap_or("no header")
                    ));
                    owed += 1;
                    continue;
                };
                if [header.width, header.height] != developer.sensor
                    || header.red_at()? != developer.red_at
                {
                    bail!(
                        "frame {} is {} × {} {}, where the first is {} × {} {}",
                        info.index,
                        header.width,
                        header.height,
                        header.pattern,
                        first.width,
                        first.height,
                        first.pattern
                    );
                }
                let on_gpu = Instant::now();
                let t = info.index as f64 * seconds_per_frame;
                let pending =
                    developer.begin(&sensels, header.black, header.white, &header.frame(t))?;
                gpu_time += on_gpu.elapsed();
                let _ = spare[from].try_send(sensels);
                let fill = std::mem::take(&mut owed);
                in_flight.push_back((pending, fill));
                begun += 1 + fill;
            }
            Ok(())
        })();
        drop(picture_tx);
        drop(decoded);
        let written = writer.join().expect("the encoder's thread");
        written.and(outcome)
    });

    // Stopped on purpose (a failure here, or `frames` reached): the programs are stopped, which is no failure of
    // theirs. Otherwise each is waited for, and one that failed fails the develop, as a film short of the movie does.
    let early = result.is_err() || !whole;
    let decoded = frames_in
        .into_iter()
        .map(|f| f.close(early))
        .fold(Ok(()), Result::and);
    let short = if whole && frames + filled < track.frames {
        Err(anyhow::anyhow!(
            "the ProRes RAW decoder gave {} of {}'s {} frames",
            frames + filled,
            movie.display(),
            track.frames
        ))
    } else {
        Ok(())
    };
    if let Err(e) = result.and(decoded).and(short) {
        encoder.abandon();
        let _ = std::fs::remove_file(&partial);
        return Err(e);
    }
    if frames == 0 {
        encoder.abandon();
        let _ = std::fs::remove_file(&partial);
        bail!("{} has no frame the decoder could read", movie.display());
    }
    encoder.finish()?;
    std::fs::rename(&partial, out).with_context(|| out.display().to_string())?;
    let seconds = started.elapsed().as_secs_f64();
    report.frames = frames;
    report.filled = filled;
    report.seconds = seconds;
    report.frames_per_second = frames as f64 / seconds.max(1e-9);
    report.gpu_ms = gpu_time.as_secs_f64() * 1000.0 / frames as f64;
    report.waited_for_decoder = decoder_wait.as_secs_f64();
    report.waited_for_encoder = encoder_wait.as_secs_f64();
    report.bytes = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    report.mbit_per_second =
        report.bytes as f64 * 8.0 / ((frames + filled) as f64 * seconds_per_frame * 1e6);
    Ok(report)
}

/// Said on standard error, as the command-line tool's other notes are: a frame left out.
fn tracing_note(s: &str) {
    eprintln!("tonality-capture: {s}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_reads_as_the_develop_takes_it() {
        let h: Header = serde_json::from_str(
            r#"{"version":1,"vendor":"appl","width":4224,"height":3024,"pattern":"BGGR","black":256,"white":65520,
                "crop":{"left":0,"right":0,"top":0,"bottom":0},"wbRed":2.0,"wbBlue":0.5,
                "matrix":[[0.5,0.3,0.1],[0.2,0.7,0.1],[0.0,0.1,0.9]],"gain":9.28,"colourTemperature":6652}"#,
        )
        .unwrap();
        assert_eq!(h.red_at().unwrap(), [1, 1]);
        let f = h.frame(0.5);
        assert_eq!(f.gain, 9.28);
        // White balance folded into the matrix's columns: red's doubled, blue's halved.
        assert_eq!(f.matrix, [1.0, 0.3, 0.05, 0.4, 0.7, 0.05, 0.0, 0.1, 0.45]);
        let t = Track {
            id: 1,
            width: 4224,
            height: 3024,
            time_scale: 120000,
            frames: 10,
            frame_duration: 1001,
            first: Some(h),
        };
        assert_eq!(t.rate(), (120000, 1001));
        let t = Track {
            time_scale: 600,
            frame_duration: 10,
            ..t
        };
        assert_eq!(t.rate(), (60, 1));
    }
}
