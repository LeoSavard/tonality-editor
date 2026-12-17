// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video-editor` (docs/VIDEO.md, "Timelines"): a timeline's export. The api sends the timeline with each
//! item's clip (where it is, what it is, and its edit as the item cuts it); each item's frames go through the clip's
//! grade as a clip's render does (`video::render`), fitted into the timeline's frame with black around (or filling
//! it, or placed by the item's transform: `tonality_video::transform`), at the timeline's rate, one item after
//! another into one 10-bit HLG AV1 picture. The sound follows its picture: each
//! item's, at its clip's level, or silence, exactly as long as its frames, joined and encoded once (AAC). The film
//! waits in the outbox, as a render's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, bail};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender as Sender;
use tonality_color::DisplaySpace;
use tonality_video::ffmpeg::{Codec, FrameReader, FrameWriter};
use tonality_video::timeline::{self, Laid, Sound, Timeline};
use tonality_video::transfer;
use tonality_video::transform::{self, Transform};

use crate::Worker;
use crate::export::{Kit, Progress};
use crate::video::{ClipRequest, Developer, crop_even, params_for};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRequest {
    pub job_id: String,
    pub file_name: String,
    /// AV1 unless asked for HEVC (module `video-formats`).
    #[serde(default)]
    pub codec: Codec,
    pub timeline: Timeline,
    /// Each item's clip, in the storyline's order, its edit as the item cuts it (`timeline::Item::edit`).
    pub clips: Vec<ClipRequest>,
    /// Each separated sound's clip (`Timeline::audio`, in its order), with the clip's own edit: its level and mute.
    #[serde(default)]
    pub audio: Vec<ClipRequest>,
}

/// The size to read an item's frames at so that, once developed (the grade's crop and straighten change the size),
/// the picture fills as much of `frame` as its shape allows.
fn read_size(kit: &Kit, clip: &ClipRequest, frame: [u32; 2]) -> Result<[u32; 2]> {
    let c = &clip.clip;
    let turned = clip.edit.turned([c.width, c.height]);
    let first = timeline::fit_inside(turned, frame);
    let dev = Developer::new(
        kit,
        &clip.edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        first,
    )?;
    let out = dev.output_size(first);
    if out == first || out[0] == 0 || out[1] == 0 {
        return Ok(first);
    }
    let scale =
        (f64::from(frame[0]) / f64::from(out[0])).min(f64::from(frame[1]) / f64::from(out[1]));
    Ok(first.map(|v| (((f64::from(v) * scale).round() as u32) & !1).clamp(2, 16384)))
}

/// The size to read an item's frames at when its picture is placed (moved, scaled, turned or cropped by its
/// transform, or filling the frame): once developed, about as large as it shows in the frame, so that it is read
/// back pixel for pixel, but no larger than the footage holds (unless that is smaller than the fitted picture, as
/// `read_size` reads it) nor than the GPU's textures.
fn place_size(
    kit: &Kit,
    clip: &ClipRequest,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<[u32; 2]> {
    let c = &clip.clip;
    let turned = clip.edit.turned([c.width, c.height]);
    let first = timeline::fit_inside(turned, frame);
    let dev = Developer::new(
        kit,
        &clip.edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        first,
    )?;
    let out = match dev.output_size(first) {
        [0, _] | [_, 0] => first,
        out => out,
    };
    // Frame pixels to one of the developed picture's, as it is placed.
    let shown = Transform::fit(out.map(f64::from), frame.map(f64::from), fill) * placed.scale.abs();
    let footage = (f64::from(turned[0]) / f64::from(first[0])).max(1.0);
    let texture = f64::from(kit.gpu.device.limits().max_texture_dimension_2d)
        / f64::from(first[0].max(first[1]));
    let scale = shown.min(footage).min(texture);
    Ok(first.map(|v| (((f64::from(v) * scale).round() as u32) & !1).max(2)))
}

/// A developed frame placed in the timeline's `frame` by the item's transform (and the timeline's `fill`), black
/// around it, on the GPU: HLG R'G'B' at 16 bits, `rgba64le`, as `timeline::letterbox` gives a fitted one.
fn place(
    kit: &Kit,
    developed: &wgpu::Texture,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<Vec<u8>> {
    let source = [developed.width(), developed.height()].map(f64::from);
    let frame_f = frame.map(f64::from);
    // A picture scaled to nothing is nowhere: black.
    let Some(back) = placed.matrix(source, frame_f, fill).inverted() else {
        return Ok(vec![0; frame[0] as usize * frame[1] as usize * 8]);
    };
    let [x, y, w, h] = placed.kept(source);
    let params = tonality_engine::video::PlaceParams::new(
        &back.rows(),
        [x, y, x + w, y + h],
        Transform::fit(source, frame_f, fill) * placed.scale.abs(),
        frame,
    );
    let framed = kit.video.place(&kit.gpu, developed, &params);
    kit.video.to_hlg(&kit.gpu, &framed)
}

/// A timeline exported into the outbox.
pub fn export(
    kit: &Kit,
    req: &TimelineRequest,
    outbox: &Path,
    tx: &Sender<Progress>,
) -> Result<Progress> {
    let t = &req.timeline;
    if t.items.is_empty() {
        bail!("the timeline has no clips");
    }
    if t.items.len() != req.clips.len() {
        bail!("each item of the timeline needs its clip");
    }
    // The storyline's clips and the separated sounds' (a sound's clip need not be in the storyline).
    t.validate(|key| {
        req.clips
            .iter()
            .chain(&req.audio)
            .find(|c| c.clip.key == key)
            .map(|c| c.clip.duration)
    })?;
    let stage = |name: &str, overall: f64| {
        let _ = tx.send(Progress::Stage {
            stage: name.into(),
            overall: overall as f32,
        });
    };
    let frame = [t.width, t.height];
    let fps = (t.fps_num, t.fps_den);
    let dir = outbox.join(&req.job_id);
    std::fs::create_dir_all(&dir)?;
    let picture = dir.join(format!(".picture.{}", req.codec.extension()));
    let sound = dir.join(".sound.m4a");
    let out = dir.join(&req.file_name);
    let total = t.frames().max(1) as f64;
    let fill = transform::fills(t);
    stage("frames", 0.01);
    let mut writer = FrameWriter::create_with(&picture, frame, fps, None, req.codec)?;
    for (item, clip) in t.items.iter().zip(&req.clips) {
        let c = &clip.clip;
        let params = params_for(c)?;
        let placed = Transform::of(item);
        // Fitted in the middle, as most items are: letterboxed after the read back.
        let fitted = placed.is_identity() && !fill;
        let size = if fitted {
            read_size(kit, clip, frame)?
        } else {
            place_size(kit, clip, frame, &placed, fill)?
        };
        let developer = Developer::new(
            kit,
            &clip.edit,
            DisplaySpace::Rec2020,
            transfer::HLG_HEADROOM,
            size,
        )?;
        let developed_size = developer.output_size(size);
        let shown = [0, 1].map(|i| (developed_size[i] & !1).clamp(2, frame[i]));
        let wanted = t.frames_of(item);
        let mut reader = FrameReader::open_at(&clip.path, c, &clip.edit, size, fps)?;
        let mut written = 0;
        let mut last: Option<Vec<u8>> = None;
        while written < wanted {
            let Some(raw) = reader.read_frame()? else {
                break;
            };
            let linear = kit.video.to_linear(&kit.gpu, raw, size, &params)?;
            let at = clip.edit.in_s + written as f64 * f64::from(fps.1) / f64::from(fps.0);
            let linear = crate::video::steadied(kit, c, &clip.edit, size, at, linear);
            let developed = developer.develop(linear)?;
            let boxed = if fitted {
                let mut hlg = kit.video.to_hlg(&kit.gpu, &developed)?;
                let got = [developed.width(), developed.height()];
                if got != shown {
                    hlg = crop_even(&hlg, got, shown);
                }
                timeline::letterbox(&hlg, shown, frame)
            } else {
                place(kit, &developed, frame, &placed, fill)?
            };
            writer.write(&boxed)?;
            last = Some(boxed);
            written += 1;
            if writer.frames % 12 == 0 {
                stage(
                    "frames",
                    (0.01 + 0.9 * writer.frames as f64 / total).min(0.91),
                );
            }
        }
        reader.stop();
        // A clip a frame or two short of its cut at this rate: its last frame held, so the sound stays with it.
        let Some(last) = last else {
            bail!("{}: no frames between its in and its out", c.name);
        };
        for _ in written..wanted {
            writer.write(&last)?;
        }
    }
    stage("encode", 0.92);
    writer.finish()?;
    stage("sound", 0.95);
    let sounds: Vec<Sound> = t
        .items
        .iter()
        .zip(&req.clips)
        .map(|(item, clip)| Sound {
            path: &clip.path,
            clip: &clip.clip,
            edit: &clip.edit,
            seconds: t.frames_of(item) as f64 / t.fps(),
            silent: item.sound_apart,
        })
        .collect();
    let laid: Vec<Laid> = t
        .audio
        .iter()
        .zip(&req.audio)
        .map(|(s, clip)| Laid {
            path: &clip.path,
            clip: &clip.clip,
            edit: &clip.edit,
            sound: s,
        })
        .collect();
    timeline::run(&timeline::sound_args(&sounds, &laid, &sound))?;
    stage("join", 0.98);
    let tmp = dir.join(format!(".{}.tmp", req.file_name));
    timeline::run(&timeline::mux_args(&picture, &sound, &tmp, req.codec))?;
    std::fs::rename(&tmp, &out)?;
    let _ = std::fs::remove_file(&picture);
    let _ = std::fs::remove_file(&sound);
    Ok(Progress::Done {
        file: req.file_name.clone(),
        sha1: tonality_xmp::sha1_file(&out)?,
        bytes: std::fs::metadata(&out)?.len(),
        width: frame[0],
        height: frame[1],
    })
}

/// `POST /v1/video/timeline`: a timeline exported, its progress streamed as an export's, the film in the outbox.
pub async fn export_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<TimelineRequest>,
) -> Response {
    for clip in &req.clips {
        if let Some(refused) = crate::video::refuse(&clip.edit) {
            return refused;
        }
    }
    if let Some(refused) = crate::video::refuse_codec(req.codec) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return crate::video::no_gpu();
    };
    let mut req = req;
    for clip in &mut req.clips {
        if let Err(e) = crate::video::as_developed(&w, &mut clip.path, &mut clip.clip) {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{}: {e:#}", clip.clip.name),
            )
                .into_response();
        }
    }
    if crate::outbox_dir(&w, &req.job_id).is_none()
        || req.file_name.contains('/')
        || req.file_name.starts_with('.')
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Progress>();
    let w2 = w.clone();
    tokio::spawn(async move {
        // The GPU is shared with photos: one export at a time.
        let _slot = w2.export_slot.acquire().await;
        let outbox: PathBuf = w2.cache.join("outbox");
        let tx2 = tx.clone();
        let result = tokio::task::spawn_blocking(move || export(&kit, &req, &outbox, &tx2)).await;
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => Progress::Failed {
                message: format!("export crashed: {e}"),
            },
        };
        if let Progress::Failed { message } = &last {
            tracing::error!("timeline export failed: {message}");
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
