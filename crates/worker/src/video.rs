// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video` (docs/VIDEO.md): a clip's frames through the photo editor's develop. The api knows the clips and
//! their edits (`tonality_video`); it sends each request here with the clip's path and probe, as it does a photo's.
//!
//! - **A poster**: one frame at the clip's grade, SDR, a JPEG (`/v1/video/poster`).
//! - **A proxy**: what the browser plays, made in the background, one at a time (`/v1/video/proxy`).
//! - **A graded preview**: the proxy's size and encoding, every frame of the file through the clip's grade as a
//!   render develops it (turned, steadied, cropped), so the browser plays the clip graded; made in the background,
//!   one at a time, named by the edit that makes it (`/v1/video/graded`).
//! - **A render**: every frame from the clip's in to its out, turned, through the develop for an HLG screen's
//!   headroom, the grade's crop and straighten, back to HLG, into a 10-bit AV1 film with its sound
//!   (`/v1/video/render`); progress as an export's, the film in the outbox, served with ranges.
//! - **A take's develop**: the phone's mosaic developed as the phone develops it (`tonality-capture`, its own WGSL),
//!   into a 10-bit HLG AV1 film filed beside the mosaic (`/v1/video/develop`); progress as an export's.
//!
//! A grade is a photo's edit with every effect a photo has except the ML module's: one needing a model's mask or
//! depth is refused, naming what it needs, whatever this build has (docs/VIDEO.md, "Not in a video grade").

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};
use axum::Json;
use axum::extract::{Path as UrlPath, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender as Sender;
use tonality_color::needs::Need;
use tonality_color::{DisplaySpace, EditParams};
use tonality_engine::video::VideoParams;
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::{Codec, FrameReader, FrameWriter};
use tonality_video::media::{self, Clip};
use tonality_video::transfer;

use crate::Worker;
use crate::export::{Kit, Progress, Rendering};

/// The modules whose effects a video grade can't have: they come from models (docs/VIDEO.md).
pub const NOT_IN_A_GRADE: &[&str] = &["masks", "depth"];

/// A clip, as the api sends it: where it is, what it is, and its edit.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipRequest {
    pub path: PathBuf,
    pub clip: Clip,
    #[serde(default)]
    pub edit: ClipEdit,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PosterRequest {
    #[serde(flatten)]
    pub clip: ClipRequest,
    /// Seconds into the file; the clip's in point when absent.
    pub at: Option<f64>,
    #[serde(default = "poster_edge")]
    pub long_edge: u32,
}

fn poster_edge() -> u32 {
    480
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderRequest {
    pub job_id: String,
    pub file_name: String,
    /// AV1 unless asked for HEVC (module `video-formats`).
    #[serde(default)]
    pub codec: Codec,
    #[serde(flatten)]
    pub clip: ClipRequest,
}

/// A frame kept for the clip's grade (`/v1/video/still`): `out`, a PNG the api names, in a folder it makes a root.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StillRequest {
    #[serde(flatten)]
    pub clip: ClipRequest,
    /// Seconds into the file.
    pub at: f64,
    pub out: PathBuf,
}

/// Where a clip's proxy stands.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Proxy {
    Queued,
    Making {
        progress: f64,
    },
    Ready,
    Failed {
        error: String,
    },
    /// What can't have one yet (ProRes RAW, a colour not known).
    None {
        reason: String,
    },
}

/// The proxies being made, by clip key; one at a time.
#[derive(Default)]
pub struct Proxies {
    states: Mutex<HashMap<String, Proxy>>,
    turn: tokio::sync::Mutex<()>,
}

/// The colour of a linear Rec. 2020 picture, as a developed photo's: what a frame is once `VideoPass::to_linear` has
/// read it.
fn rec2020() -> tonality_color::camera::CameraColor {
    tonality_color::camera::CameraColor {
        as_shot_mul: [1.0, 1.0, 1.0],
        calibrations: vec![tonality_color::camera::Calibration {
            temperature_k: 6504.0,
            xyz_to_camera: tonality_color::mat::XYZ_TO_REC2020,
        }],
        baseline_exposure: None,
        profile: None,
    }
}

/// The input pass's uniform for a clip, or why it can't be read yet.
pub(crate) fn params_for(c: &Clip) -> Result<VideoParams> {
    let Some(code) = transfer::code(c.colour) else {
        bail!("{} footage isn't developed yet", c.colour.label());
    };
    Ok(VideoParams::new(code, &transfer::to_work(c.colour)))
}

/// What a grade needs that a video can't have, or this build lacks; empty when it renders.
pub fn missing(grade: &EditParams) -> Vec<Need> {
    let mut out: Vec<Need> = grade
        .needs()
        .into_iter()
        .filter(|n| matches!(n, Need::Module { name } if NOT_IN_A_GRADE.contains(&name.as_str())))
        .collect();
    for n in crate::needs::missing(grade) {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// A film this server can't encode: HEVC without module `video-formats` or a GPU encoder.
pub(crate) fn refuse_codec(codec: Codec) -> Option<Response> {
    (!codec.available()).then(|| {
        (
            StatusCode::CONFLICT,
            "This server can't encode HEVC (module video-formats, and NVENC or VA-API on its GPU), so it isn't \
             rendered.",
        )
            .into_response()
    })
}

pub(crate) fn refuse(edit: &ClipEdit) -> Option<Response> {
    if edit.steady.is_some() && !cfg!(feature = "video-steady") {
        return Some(
            (
                StatusCode::CONFLICT,
                "This server can't steady a clip (module video-steady), so it isn't rendered.",
            )
                .into_response(),
        );
    }
    let missing = missing(edit.grade.as_ref()?);
    (!missing.is_empty()).then(|| {
        (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "message": "This grade needs what a film can't have here (a model's mask or depth, or a module this \
                            install lacks), so it isn't rendered.",
                "missing": missing,
            })),
        )
            .into_response()
    })
}

/// A size of `size`'s shape whose long edge is at most `edge`, even both ways (what YUV 4:2:0 asks).
fn fit(size: [u32; 2], edge: u32) -> [u32; 2] {
    let long = size[0].max(size[1]).max(1);
    let scale = (f64::from(edge) / f64::from(long)).min(1.0);
    size.map(|v| (((f64::from(v) * scale).round() as u32) & !1).max(2))
}

/// One frame through the develop: linear in, `edit`'s grade (for `headroom`; 0 for SDR) in `display`, its crop and
/// straighten. Without a grade, the frame as it came.
pub(crate) struct Developer<'a> {
    kit: &'a Kit,
    rendering: Rendering,
    grade: Option<EditParams>,
    packed: Option<tonality_color::params::Packed>,
    look: Option<crate::luts::Loaded>,
    slide: Option<crate::stocks::Ready>,
    masks: Vec<Option<wgpu::Texture>>,
}

impl<'a> Developer<'a> {
    pub(crate) fn new(
        kit: &'a Kit,
        edit: &ClipEdit,
        display: DisplaySpace,
        headroom: f64,
        size: [u32; 2],
    ) -> Result<Self> {
        let rendering = Rendering::developed(rec2020());
        let grade = edit.grade.clone();
        let packed = grade
            .as_ref()
            .map(|g| rendering.pack_for(g, display, headroom));
        let look = match &grade {
            Some(g) => crate::luts::for_edit(g, display)?,
            None => None,
        };
        let slide = grade.as_ref().and_then(crate::stocks::slide_for_edit);
        let masks = match &grade {
            Some(g) => rendering.mask_textures(kit, g, &[], 0, size),
            None => Vec::new(),
        };
        Ok(Self {
            kit,
            rendering,
            grade,
            packed,
            look,
            slide,
            masks,
        })
    }

    pub(crate) fn develop(&self, mut source: wgpu::Texture) -> Result<wgpu::Texture> {
        let (Some(grade), Some(packed)) = (&self.grade, &self.packed) else {
            return Ok(source);
        };
        let kit = self.kit;
        if let Some(retouched) = crate::export::retouch(kit, &self.rendering, grade, &source, 0) {
            source = retouched;
        }
        let settings = crate::export::detail_settings(grade);
        if !settings.is_noop() {
            let noise = kit.detail.noise(&kit.gpu, &source)?;
            let frame = [0.0, 0.0, source.width() as f32, source.height() as f32];
            let layer_masks = tonality_engine::detail::DetailMasks {
                textures: self.masks.iter().map(Option::as_ref).collect(),
                frame,
            };
            source = kit
                .detail
                .apply(&kit.gpu, source, &noise, &settings, Some(&layer_masks));
        }
        let developed = kit.develop.render(
            &kit.gpu,
            &source,
            &packed.uniform,
            &packed.lut,
            &crate::export::masks_for(
                packed,
                &self.masks,
                [0.0; 4],
                self.look.as_ref(),
                self.slide.as_ref(),
            ),
        )?;
        Ok(match self.rendering.warp(kit, grade, &developed, 0) {
            Some(warped) => warped,
            None => developed,
        })
    }

    /// `texture` cropped and straightened as the grade crops and straightens what it develops (as it is without
    /// a grade, or where the grade moves nothing): a picture's alpha, kept beside it, follows its picture.
    pub(crate) fn warped(&self, texture: wgpu::Texture) -> wgpu::Texture {
        match &self.grade {
            Some(grade) => self
                .rendering
                .warp(self.kit, grade, &texture, 0)
                .unwrap_or(texture),
            None => texture,
        }
    }

    /// The picture's size once developed: the grade's crop and straighten change it.
    pub(crate) fn output_size(&self, size: [u32; 2]) -> [u32; 2] {
        match self
            .grade
            .as_ref()
            .and_then(|g| g.geometry.as_ref())
            .filter(|g| !g.is_identity())
        {
            Some(g) => tonality_color::geometry::output_size(g, size),
            None => size,
        }
    }
}

/// A poster: the frame at `at` (the clip's in point when absent), graded, SDR in sRGB, as a JPEG.
pub fn poster(kit: &Kit, req: &PosterRequest) -> Result<Vec<u8>> {
    let c = &req.clip.clip;
    let edit = &req.clip.edit;
    let params = params_for(c)?;
    let size = fit(
        edit.turned([c.width, c.height]),
        req.long_edge.clamp(64, 4096),
    );
    let at = req.at.unwrap_or(edit.in_s);
    let frame = FrameReader::frame_at(&req.clip.path, c, edit, at, size)?;
    let linear = kit.video.to_linear(&kit.gpu, &frame, size, &params)?;
    let linear = steadied(kit, c, edit, size, at, linear);
    // A clip as it came is developed at the defaults, which shows a developed picture as it is, for sRGB.
    let graded = ClipEdit {
        grade: Some(edit.grade.clone().unwrap_or_default()),
        ..edit.clone()
    };
    let out = Developer::new(kit, &graded, DisplaySpace::Srgb, 0.0, size)?.develop(linear)?;
    let img = tonality_engine::read_rgba16(&kit.gpu, &out)?;
    crate::export::jpeg_bytes(&img, 85, DisplaySpace::Srgb)
}

/// The frame at `at`, turned as the clip is and not graded, as the light a render develops (`VideoPass::to_linear`),
/// kept as a 16-bit PNG in PQ with its `cICP` (BT.2020, PQ): `SourceSpace::Rec2100Pq`, which the photo editor opens as
/// any developed photo. Answers the still's size.
pub fn still(kit: &Kit, req: &StillRequest) -> Result<[u32; 2]> {
    let c = &req.clip.clip;
    let turned = ClipEdit {
        turns: req.clip.edit.turns,
        ..ClipEdit::default()
    };
    let params = params_for(c)?;
    let size = fit(turned.turned([c.width, c.height]), 8192);
    let frame = FrameReader::frame_at(&req.clip.path, c, &turned, req.at, size)?;
    let linear = kit.video.to_linear(&kit.gpu, &frame, size, &params)?;
    let img = tonality_engine::read_rgba16(&kit.gpu, &linear)?;
    let tmp = req.out.with_extension("png.part");
    write_pq_png(&img, &tmp)?;
    std::fs::rename(&tmp, &req.out)?;
    Ok(size)
}

/// Linear Rec. 2020 light (1 the reference white) as a 16-bit RGB PNG in PQ, tagged by its `cICP` chunk.
pub fn write_pq_png(img: &tonality_engine::RgbaF32, path: &Path) -> Result<()> {
    let mut data = Vec::with_capacity(img.width as usize * img.height as usize * 6);
    for px in img.data.as_chunks::<4>().0 {
        for &v in &px[..3] {
            let e = transfer::linear_to_pq(f64::from(v));
            data.extend_from_slice(&((e * 65535.0).round() as u16).to_be_bytes());
        }
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, img.width, img.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Sixteen);
    enc.set_compression(png::Compression::Fast);
    let mut w = enc.write_header()?;
    // cICP (PNG 3rd edition): BT.2020 primaries, PQ, RGB (no matrix), full range.
    w.write_chunk(png::chunk::ChunkType(*b"cICP"), &[9, 16, 0, 1])?;
    w.write_image_data(&data)?;
    w.finish()?;
    Ok(())
}

/// A clip rendered: every frame from its in to its out, through its grade for an HLG screen, into the outbox.
pub fn render(
    kit: &Kit,
    req: &RenderRequest,
    outbox: &Path,
    tx: &Sender<Progress>,
) -> Result<Progress> {
    let c = &req.clip.clip;
    let edit = &req.clip.edit;
    let params = params_for(c)?;
    let stage = |name: &str, overall: f32| {
        let _ = tx.send(Progress::Stage {
            stage: name.into(),
            overall,
        });
    };
    stage("decode", 0.01);
    let size = fit(edit.turned([c.width, c.height]), 8192);
    let developer = Developer::new(
        kit,
        edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        size,
    )?;
    let out_size = developer.output_size(size).map(|v| (v & !1).max(2));
    let dir = outbox.join(&req.job_id);
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(&req.file_name);
    let tmp = dir.join(format!(".{}.tmp", req.file_name));
    let mut reader = FrameReader::open(&req.clip.path, c, edit, size)?;
    let mut writer = FrameWriter::create(&tmp, out_size, c, &req.clip.path, edit, req.codec)?;
    let (num, den) = tonality_video::ffmpeg::rate(c);
    let total = (edit.length(c.duration) * f64::from(num) / f64::from(den)).max(1.0);
    while let Some(frame) = reader.read_frame()? {
        let linear = kit.video.to_linear(&kit.gpu, frame, size, &params)?;
        let at = edit.in_s + writer.frames as f64 * f64::from(den) / f64::from(num);
        let linear = steadied(kit, c, edit, size, at, linear);
        let developed = developer.develop(linear)?;
        let mut hlg = kit.video.to_hlg(&kit.gpu, &developed)?;
        if [developed.width(), developed.height()] != out_size {
            hlg = crop_even(&hlg, [developed.width(), developed.height()], out_size);
        }
        writer.write(&hlg)?;
        if writer.frames % 12 == 0 {
            stage(
                "frames",
                (0.02 + 0.95 * writer.frames as f64 / total).min(0.97) as f32,
            );
        }
    }
    reader.finish()?;
    let frames = writer.frames;
    stage("encode", 0.98);
    writer.finish()?;
    if frames == 0 {
        bail!("the clip has no frames between its in and its out");
    }
    std::fs::rename(&tmp, &out)?;
    Ok(Progress::Done {
        file: req.file_name.clone(),
        sha1: tonality_xmp::sha1_file(&out)?,
        bytes: std::fs::metadata(&out)?.len(),
        width: out_size[0],
        height: out_size[1],
    })
}

/// What a graded preview is made of: the edit without what the page applies itself as it plays (its in and out, its
/// level and mute), so that changing those makes no new one; an identity grade as none (`ClipEdit::settled`).
fn graded_edit(edit: &ClipEdit) -> ClipEdit {
    ClipEdit {
        in_s: 0.0,
        out_s: None,
        volume_db: 0.0,
        muted: false,
        grade_from: None,
        still: None,
        ..edit.clone()
    }
    .settled()
}

/// The name of a graded preview of `key` through `edit` (`graded_edit`): it changes with the grade, the turn and the
/// steadying, so a preview of an edit since changed is never played as this one's.
pub fn graded_version(key: &str, edit: &ClipEdit) -> String {
    use sha1::Digest;
    let mut h = sha1::Sha1::new();
    h.update(key.as_bytes());
    h.update(serde_json::to_vec(&graded_edit(edit)).unwrap_or_default());
    hex::encode(&h.finalize()[..10])
}

/// A graded preview's size: the proxy's lines (`media::proxy_size`), the clip turned as its edit turns it.
fn graded_size(c: &Clip, edit: &ClipEdit) -> [u32; 2] {
    let (w, h) = media::proxy_size(c);
    fit(edit.turned([c.width, c.height]), w.max(h))
}

/// A graded preview made: every frame of the file, from its first, through the clip's grade for an HLG screen as
/// `render` develops them (its turn, steadying, crop and straighten), at the proxy's size, into an AV1 film with the
/// file's sound as recorded. Told how far it is, 0 to 1. `gpu` is taken for each frame's develop and let go between
/// them, so a photo's work or a poster asked meanwhile waits a frame, not the whole film.
pub fn graded(
    kit: &Kit,
    req: &ClipRequest,
    out: &Path,
    gpu: &tokio::sync::Semaphore,
    progress: impl Fn(f64),
) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    let turn = || runtime.block_on(gpu.acquire()).ok();
    let c = &req.clip;
    let edit = graded_edit(&req.edit);
    let params = params_for(c)?;
    let size = graded_size(c, &edit);
    let first = turn();
    let developer = Developer::new(
        kit,
        &edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        size,
    )?;
    drop(first);
    let out_size = developer.output_size(size).map(|v| (v & !1).max(2));
    let mut reader = FrameReader::open(&req.path, c, &edit, size)?;
    let mut writer = FrameWriter::create_preview(out, out_size, c, &req.path)?;
    let (num, den) = tonality_video::ffmpeg::rate(c);
    let total = (c.duration * f64::from(num) / f64::from(den)).max(1.0);
    while let Some(frame) = reader.read_frame()? {
        let held = turn();
        let linear = kit.video.to_linear(&kit.gpu, frame, size, &params)?;
        let at = writer.frames as f64 * f64::from(den) / f64::from(num);
        let linear = steadied(kit, c, &edit, size, at, linear);
        let developed = developer.develop(linear)?;
        let mut hlg = kit.video.to_hlg(&kit.gpu, &developed)?;
        drop(held);
        if [developed.width(), developed.height()] != out_size {
            hlg = crop_even(&hlg, [developed.width(), developed.height()], out_size);
        }
        writer.write(&hlg)?;
        if writer.frames % 12 == 0 {
            progress((writer.frames as f64 / total).min(0.99));
        }
    }
    reader.finish()?;
    let frames = writer.frames;
    writer.finish()?;
    if frames == 0 {
        bail!("the clip has no frames");
    }
    Ok(())
}

/// A decoded frame (`size`, turned by `edit`) steadied at `at` seconds of the file, where the edit has a steadying
/// (module `video-steady`; without it, a steadied edit is refused before any frame is read).
pub(crate) fn steadied(
    kit: &Kit,
    c: &Clip,
    edit: &ClipEdit,
    size: [u32; 2],
    at: f64,
    frame: wgpu::Texture,
) -> wgpu::Texture {
    #[cfg(feature = "video-steady")]
    return crate::steady::frame(kit, c, edit, size, at, frame);
    #[cfg(not(feature = "video-steady"))]
    {
        let _ = (kit, c, edit, size, at);
        frame
    }
}

/// The top left `to` of a `from`-sized rgba64le frame: an odd crop made even for YUV 4:2:0.
pub(crate) fn crop_even(frame: &[u8], from: [u32; 2], to: [u32; 2]) -> Vec<u8> {
    let row = from[0] as usize * 8;
    (0..to[1] as usize)
        .flat_map(|y| frame[y * row..y * row + to[0] as usize * 8].iter().copied())
        .collect()
}

fn cache_dir(w: &Worker, kind: &str) -> PathBuf {
    w.cache.join("video").join(kind)
}

/// Where a clip's proxy is kept, named by its lines: one made at another size isn't found, and is made again.
fn proxy_path(w: &Worker, key: &str) -> PathBuf {
    cache_dir(w, "proxies").join(format!("{key}.{}.mp4", media::PROXY_LINES))
}

/// Where a clip's graded preview through the edit named `version` (`graded_version`) is kept, with its lines.
fn graded_path(w: &Worker, key: &str, version: &str) -> PathBuf {
    cache_dir(w, "graded").join(format!("{key}.{version}.{}.mp4", media::PROXY_LINES))
}

/// How many graded previews of one clip are kept: its own grade's, and a timeline's own grades of it. Older ones go
/// as new ones are made.
const GRADED_KEPT: usize = 3;

/// The clip's graded previews but the newest `GRADED_KEPT`, removed.
fn prune_graded(w: &Worker, key: &str) {
    let Ok(dir) = std::fs::read_dir(cache_dir(w, "graded")) else {
        return;
    };
    let prefix = format!("{key}.");
    let mut made: Vec<(std::time::SystemTime, PathBuf)> = dir
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(&prefix) && name.ends_with(".mp4")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    made.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, old) in made.into_iter().skip(GRADED_KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// Where a clip's proxy was kept before proxies were named by their lines; removed when the clip's is asked for.
fn old_proxy_path(w: &Worker, key: &str) -> PathBuf {
    cache_dir(w, "proxies").join(format!("{key}.mp4"))
}

/// Where a ProRes RAW clip's film is developed (docs/VIDEO.md, "ProRes RAW"): HEVC (`.mov`) where this worker
/// encodes it, else AV1 (`.mp4`).
fn raw_films(w: &Worker, key: &str) -> [PathBuf; 2] {
    let dir = cache_dir(w, "prores-raw");
    [
        dir.join(format!("{key}.mov")),
        dir.join(format!("{key}.mp4")),
    ]
}

/// A ProRes RAW clip's developed film, where there is one.
pub(crate) fn raw_film(w: &Worker, key: &str) -> Option<PathBuf> {
    raw_films(w, key).into_iter().find(|p| p.is_file())
}

/// Each developed film's own clip, probed once.
static RAW_FILMS: std::sync::LazyLock<Mutex<HashMap<PathBuf, Clip>>> =
    std::sync::LazyLock::new(Default::default);

/// A ProRes RAW clip read as the film developed of it: `path` and `clip` become that film's, an HLG film any part of
/// the video module reads, keeping the clip's key, place, names and turns. Anything else is left as it is. An error
/// where the clip has no developed film yet: its preview develops it.
pub(crate) fn as_developed(w: &Worker, path: &mut PathBuf, clip: &mut Clip) -> Result<()> {
    if clip.colour != media::Colour::ProResRaw {
        return Ok(());
    }
    let Some(film) = raw_film(w, &clip.key) else {
        bail!(
            "this ProRes RAW clip isn't developed yet: open its page, and making its preview develops it"
        );
    };
    let found = RAW_FILMS.lock().unwrap().get(&film).cloned();
    let mut developed = match found {
        Some(c) => c,
        None => {
            let c = media::probe(&film, clip.root, &clip.rel, clip.key.clone())?;
            RAW_FILMS.lock().unwrap().insert(film.clone(), c.clone());
            c
        }
    };
    developed.key.clone_from(&clip.key);
    developed.rel.clone_from(&clip.rel);
    developed.root = clip.root;
    developed.name.clone_from(&clip.name);
    developed.created.clone_from(&clip.created);
    developed.camera.clone_from(&clip.camera);
    developed.make.clone_from(&clip.make);
    // Developed as the sensor has it: the clip's own turns stand it up.
    developed.upright = clip.upright;
    *clip = developed;
    *path = film;
    Ok(())
}

/// The ProRes RAW clip at `movie` developed into its film (`tonality_capture::prores`), told how far it is from 0 to
/// 1; the film's path.
fn develop_raw(
    kit: &Kit,
    w: &Worker,
    key: &str,
    movie: &Path,
    progress: impl Fn(f64) + Send + Sync + 'static,
) -> Result<PathBuf> {
    use tonality_capture::{develop::Chroma, ffmpeg, movie as take_movie, prores};
    let Some(program) = prores::Program::find() else {
        bail!("this server has no ProRes RAW decoder (tonality-prores-raw)");
    };
    let [mov, mp4] = raw_films(w, key);
    let (codec, out, crf) = match tonality_video::ffmpeg::hevc() {
        Some(tonality_video::ffmpeg::Hevc::Nvenc) => (ffmpeg::Codec::Nvenc, mov, 18.0),
        Some(tonality_video::ffmpeg::Hevc::Vaapi) => (
            ffmpeg::Codec::Vaapi {
                device: tonality_video::ffmpeg::VAAPI_DEVICE.into(),
            },
            mov,
            18.0,
        ),
        // SVT-AV1 at a quality kept for grading, above the renders'.
        None => (ffmpeg::Codec::SvtAv1, mp4, 20.0),
    };
    let tools = ffmpeg::Tools::find(None)?;
    let options = take_movie::Options {
        chroma: Chroma::C420,
        codec,
        crf: Some(crf),
        progress: Some(take_movie::Progress::new(move |done, total| {
            progress(if total > 0 {
                done as f64 / total as f64
            } else {
                0.5
            })
        })),
        ..take_movie::Options::default()
    };
    prores::develop_movie(&kit.gpu, &tools, &program, movie, &out, &options)?;
    Ok(out)
}

pub(crate) fn no_gpu() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "This worker has no GPU; video needs one.",
    )
        .into_response()
}

fn failed(e: anyhow::Error) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response()
}

/// `POST /v1/video/poster`: a frame at the clip's grade, a JPEG, cached by everything that makes it.
pub async fn poster_handler(
    State(w): State<Arc<Worker>>,
    Json(mut req): Json<PosterRequest>,
) -> Response {
    if let Some(refused) = refuse(&req.clip.edit) {
        return refused;
    }
    if let Err(e) = as_developed(&w, &mut req.clip.path, &mut req.clip.clip) {
        return failed(e);
    }
    let Some(kit) = w.gpu.clone() else {
        return no_gpu();
    };
    let id = {
        use sha1::Digest;
        let mut h = sha1::Sha1::new();
        h.update(req.clip.clip.key.as_bytes());
        h.update(serde_json::to_vec(&req.clip.edit).unwrap_or_default());
        h.update(format!("{:?}{}", req.at, req.long_edge));
        hex::encode(h.finalize())
    };
    let cached = cache_dir(&w, "posters").join(format!("{id}.jpg"));
    if let Ok(bytes) = tokio::fs::read(&cached).await {
        return ([("content-type", "image/jpeg")], bytes).into_response();
    }
    let _slot = w.export_slot.acquire().await;
    match tokio::task::spawn_blocking(move || poster(&kit, &req)).await {
        Ok(Ok(bytes)) => {
            if let Some(dir) = cached.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&cached, &bytes);
            ([("content-type", "image/jpeg")], bytes).into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e.into()),
    }
}

/// `POST /v1/video/proxy`: where the clip's proxy stands, starting it when there is none. A ProRes RAW clip is first
/// developed into its film (`develop_raw`), as part of making its preview, which is then made from that film.
pub async fn proxy_handler(
    State(w): State<Arc<Worker>>,
    Json(mut req): Json<ClipRequest>,
) -> Response {
    let key = req.clip.key.clone();
    if !media::is_key(&key) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let raw = req.clip.colour == media::Colour::ProResRaw;
    if raw && !tonality_video::ffmpeg::prores_raw() {
        return Json(Proxy::None {
            reason: "ProRes RAW needs this server's decoder, which it doesn't have".into(),
        })
        .into_response();
    }
    if raw && raw_film(&w, &key).is_some() {
        if let Err(e) = as_developed(&w, &mut req.path, &mut req.clip) {
            return failed(e);
        }
    } else if !raw && !req.clip.colour.proxyable() {
        return Json(Proxy::None {
            reason: format!("{} footage has no preview yet", req.clip.colour.label()),
        })
        .into_response();
    }
    let _ = std::fs::remove_file(old_proxy_path(&w, &key));
    if proxy_path(&w, &key).exists() {
        return Json(Proxy::Ready).into_response();
    }
    {
        let mut states = w.proxies.states.lock().unwrap();
        match states.get(&key) {
            Some(p @ (Proxy::Queued | Proxy::Making { .. })) => {
                return Json(p.clone()).into_response();
            }
            _ => {
                states.insert(key.clone(), Proxy::Queued);
            }
        }
    }
    let w2 = w.clone();
    let needs_develop = req.clip.colour == media::Colour::ProResRaw;
    tokio::spawn(async move {
        let mut req = req;
        let _turn = w2.proxies.turn.lock().await;
        let out = proxy_path(&w2, &key);
        let tmp = out.with_extension("mp4.part");
        let set = |p: Proxy| {
            w2.proxies.states.lock().unwrap().insert(key.clone(), p);
        };
        set(Proxy::Making { progress: 0.0 });
        // A ProRes RAW clip's develop is most of the work: four fifths of the way, then the preview.
        let share = if needs_develop { 0.8 } else { 0.0 };
        let made = async {
            if needs_develop {
                let Some(kit) = w2.gpu.clone() else {
                    anyhow::bail!("this worker has no GPU; ProRes RAW needs one");
                };
                // The GPU is shared with photos: one develop at a time, as an export.
                let _slot = w2.export_slot.acquire().await;
                let (w3, key3, movie) = (w2.clone(), key.clone(), req.path.clone());
                let states = w2.clone();
                let key4 = key.clone();
                tokio::task::spawn_blocking(move || {
                    develop_raw(&kit, &w3, &key3, &movie, move |p| {
                        states.proxies.states.lock().unwrap().insert(
                            key4.clone(),
                            Proxy::Making {
                                progress: share * p,
                            },
                        );
                    })
                })
                .await??;
                as_developed(&w2, &mut req.path, &mut req.clip)?;
            }
            tokio::fs::create_dir_all(cache_dir(&w2, "proxies")).await?;
            let args = media::proxy_args(&req.clip, &req.path, &tmp);
            tonality_video::ffmpeg::run(args, req.clip.duration, |p| {
                set(Proxy::Making {
                    progress: share + (1.0 - share) * p,
                })
            })
            .await?;
            tokio::fs::rename(&tmp, &out).await?;
            anyhow::Ok(())
        }
        .await;
        match made {
            Ok(()) => set(Proxy::Ready),
            Err(e) => {
                tracing::warn!("proxy {}: {e:#}", req.clip.rel);
                let _ = tokio::fs::remove_file(&tmp).await;
                set(Proxy::Failed {
                    error: format!("{e:#}"),
                });
            }
        }
    });
    Json(Proxy::Queued).into_response()
}

/// Where a clip's graded preview stands, and its name (`graded_version`): `…/graded/{key}/{version}` once ready.
#[derive(Serialize)]
pub struct Graded {
    #[serde(flatten)]
    pub state: Proxy,
    pub version: String,
}

/// `POST /v1/video/graded`: where the clip's graded preview through its edit stands, starting it when there is none:
/// a proxy graded as the clip renders (`graded`). Made one at a time, the GPU taken as an export takes it. A ProRes
/// RAW clip is made from its developed film, which its proxy develops first.
pub async fn graded_handler(
    State(w): State<Arc<Worker>>,
    Json(mut req): Json<ClipRequest>,
) -> Response {
    let key = req.clip.key.clone();
    if !media::is_key(&key) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Some(refused) = refuse(&req.edit) {
        return refused;
    }
    let version = graded_version(&key, &req.edit);
    let answer = |state: Proxy| {
        Json(Graded {
            state,
            version: version.clone(),
        })
        .into_response()
    };
    if req.clip.colour == media::Colour::ProResRaw && raw_film(&w, &key).is_none() {
        return answer(Proxy::None {
            reason: "this ProRes RAW clip isn't developed yet: its preview develops it".into(),
        });
    }
    if let Err(e) = as_developed(&w, &mut req.path, &mut req.clip) {
        return failed(e);
    }
    if transfer::code(req.clip.colour).is_none() {
        return answer(Proxy::None {
            reason: format!("{} footage isn't graded yet", req.clip.colour.label()),
        });
    }
    let out = graded_path(&w, &key, &version);
    if out.exists() {
        return answer(Proxy::Ready);
    }
    let Some(kit) = w.gpu.clone() else {
        return no_gpu();
    };
    let id = format!("{key}.{version}");
    {
        let mut states = w.graded.states.lock().unwrap();
        match states.get(&id) {
            Some(p @ (Proxy::Queued | Proxy::Making { .. })) => return answer(p.clone()),
            _ => {
                states.insert(id.clone(), Proxy::Queued);
            }
        }
    }
    let w2 = w.clone();
    tokio::spawn(async move {
        let _turn = w2.graded.turn.lock().await;
        let set = {
            let (w3, id) = (w2.clone(), id.clone());
            move |p: Proxy| {
                w3.graded.states.lock().unwrap().insert(id.clone(), p);
            }
        };
        set(Proxy::Making { progress: 0.0 });
        let tmp = out.with_extension("mp4.part");
        let made = async {
            tokio::fs::create_dir_all(cache_dir(&w2, "graded")).await?;
            // The GPU is shared with photos: one develop at a time, as an export's, taken frame by frame.
            let (tmp2, set2, w3) = (tmp.clone(), set.clone(), w2.clone());
            tokio::task::spawn_blocking(move || {
                graded(&kit, &req, &tmp2, &w3.export_slot, |p| {
                    set2(Proxy::Making { progress: p })
                })
            })
            .await??;
            tokio::fs::rename(&tmp, &out).await?;
            anyhow::Ok(())
        }
        .await;
        match made {
            Ok(()) => {
                prune_graded(&w2, &key);
                set(Proxy::Ready);
            }
            Err(e) => {
                tracing::warn!("graded preview {key}: {e:#}");
                let _ = tokio::fs::remove_file(&tmp).await;
                set(Proxy::Failed {
                    error: format!("{e:#}"),
                });
            }
        }
    });
    answer(Proxy::Queued)
}

/// `GET /v1/video/graded/{key}/{version}`: a graded preview, with ranges.
pub async fn graded_file(
    State(w): State<Arc<Worker>>,
    UrlPath((key, version)): UrlPath<(String, String)>,
    req: Request,
) -> Response {
    if !media::is_key(&key) || version.is_empty() || !version.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve(graded_path(&w, &key, &version), "video/mp4", req).await
}

/// A file, with ranges, as a film needs to be played and sought.
async fn serve(path: PathBuf, content_type: &'static str, req: Request) -> Response {
    use tower::ServiceExt;
    let Some(tag) = std::fs::metadata(&path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| file_tag(m.len(), m.modified().ok()))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tower_http::services::ServeFile::new_with_mime(path, &content_type.parse().unwrap())
        .oneshot(req)
        .await
    {
        Ok(r) => {
            let mut r = r.into_response();
            if let Ok(v) = tag.parse() {
                r.headers_mut().insert(axum::http::header::ETAG, v);
            }
            r
        }
        Err(never) => match never {},
    }
}

/// A served file's `ETag`, from its size and when it was written: a page that keeps a film (the timeline's clip
/// store) tells by it that the film was made again.
fn file_tag(len: u64, modified: Option<std::time::SystemTime>) -> String {
    let at = modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("\"{len:x}-{at:x}\"")
}

/// `GET /v1/video/proxy/{key}`: the proxy, with ranges.
pub async fn proxy_file(
    State(w): State<Arc<Worker>>,
    UrlPath(key): UrlPath<String>,
    req: Request,
) -> Response {
    if !media::is_key(&key) {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve(proxy_path(&w, &key), "video/mp4", req).await
}

/// `GET /v1/video/outbox/{job}/{file}`: a rendered film, with ranges.
pub async fn outbox_file(
    State(w): State<Arc<Worker>>,
    UrlPath((job, file)): UrlPath<(String, String)>,
    req: Request,
) -> Response {
    let Some(dir) = crate::outbox_dir(&w, &job) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if file.contains('/') || file.starts_with('.') {
        return StatusCode::NOT_FOUND.into_response();
    }
    let kind = if file.ends_with(".json") {
        "application/json"
    } else {
        "video/mp4"
    };
    serve(dir.join(file), kind, req).await
}

/// `POST /v1/video/still`: the frame kept for the clip's grade, as `still` writes it; answers its size.
pub async fn still_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<StillRequest>,
) -> Response {
    let Some(kit) = w.gpu.clone() else {
        return no_gpu();
    };
    if req.out.extension().and_then(|e| e.to_str()) != Some("png") || !req.at.is_finite() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let mut req = req;
    // An identity grade develops nothing: the footage as it came (PEER S-73).
    req.clip.edit = req.clip.edit.settled();
    if let Err(e) = as_developed(&w, &mut req.clip.path, &mut req.clip.clip) {
        return failed(e);
    }
    let _slot = w.export_slot.acquire().await;
    match tokio::task::spawn_blocking(move || still(&kit, &req)).await {
        Ok(Ok([width, height])) => {
            Json(serde_json::json!({ "width": width, "height": height })).into_response()
        }
        Ok(Err(e)) => failed(e),
        Err(e) => failed(e.into()),
    }
}

/// `POST /v1/video/render`: the clip rendered into the outbox, its progress streamed as an export's.
pub async fn render_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<RenderRequest>,
) -> Response {
    if let Some(refused) = refuse(&req.clip.edit).or_else(|| refuse_codec(req.codec)) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return no_gpu();
    };
    let mut req = req;
    // An identity grade develops nothing: the footage as it came (PEER S-73).
    req.clip.edit = req.clip.edit.settled();
    if let Err(e) = as_developed(&w, &mut req.clip.path, &mut req.clip.clip) {
        return failed(e);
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
        // The GPU is shared with photos: one render at a time, as an export.
        let _slot = w2.export_slot.acquire().await;
        let outbox = w2.cache.join("outbox");
        let tx2 = tx.clone();
        let result = tokio::task::spawn_blocking(move || render(&kit, &req, &outbox, &tx2)).await;
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => Progress::Failed {
                message: format!("render crashed: {e}"),
            },
        };
        if let Progress::Failed { message } = &last {
            tracing::error!("video render failed: {message}");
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

/// A take to develop, as the api sends it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevelopRequest {
    /// The take's folder: its `mosaic.json` and its mosaic movie.
    pub take: PathBuf,
    /// `full` (every sensel a pixel, demosaiced) or `half` (a pixel for each 2 × 2 block, the highlights
    /// reconstructed), as the phone's Develop offers them.
    pub size: String,
    /// The film's name in the take's folder: `developed.mp4` (AV1), or `developed.mov` (HEVC, as the phone writes,
    /// module `video-formats`).
    pub file_name: String,
    /// Develop again over a film already there.
    #[serde(default)]
    pub force: bool,
    /// Where the film goes instead, absolute (its name still `file_name`'s kind): a film the server sends on to Immich
    /// is written outside the take, where Immich's scan of the folder won't take it too.
    #[serde(default)]
    pub out: Option<PathBuf>,
}

fn develop_size(name: &str) -> Option<tonality_capture::develop::Size> {
    use tonality_capture::develop::Size;
    match name {
        "full" => Some(Size::Full),
        "half" => Some(Size::Half {
            highlights: true,
            aligned: true,
        }),
        _ => None,
    }
}

/// What a take's film is encoded as, by its name: `.mov` is HEVC, `.mp4` AV1.
fn develop_codec(file_name: &str) -> Option<Codec> {
    match file_name.rsplit_once('.')?.1 {
        "mp4" => Some(Codec::Av1),
        "mov" => Some(Codec::Hevc),
        _ => None,
    }
}

/// The take developed into `file_name` in its folder: 10-bit HLG, AV1 (SVT-AV1 at the renders' quality) or HEVC
/// (on the GPU, as the phone's own develop writes), with the take's sound, written under another name until it is
/// whole.
pub fn develop(kit: &Kit, req: &DevelopRequest, tx: &Sender<Progress>) -> Result<Progress> {
    use tonality_capture::{develop::Chroma, ffmpeg, movie};
    let Some(size) = develop_size(&req.size) else {
        bail!("a take develops at full or half size, not {:?}", req.size);
    };
    let codec = match develop_codec(&req.file_name) {
        Some(Codec::Av1) => ffmpeg::Codec::SvtAv1,
        Some(Codec::Hevc) => match tonality_video::ffmpeg::hevc() {
            Some(tonality_video::ffmpeg::Hevc::Nvenc) => ffmpeg::Codec::Nvenc,
            Some(tonality_video::ffmpeg::Hevc::Vaapi) => ffmpeg::Codec::Vaapi {
                device: tonality_video::ffmpeg::VAAPI_DEVICE.into(),
            },
            None => bail!(
                "this server can't encode HEVC (module video-formats, and NVENC or VA-API on its GPU)"
            ),
        },
        None => bail!(
            "a take develops into an .mp4 or a .mov, not {:?}",
            req.file_name
        ),
    };
    let tools = ffmpeg::Tools::find(None)?;
    let out = req
        .out
        .clone()
        .unwrap_or_else(|| req.take.join(&req.file_name));
    let tx2 = tx.clone();
    let options = movie::Options {
        size,
        chroma: Chroma::C420,
        // The renders' quality: SVT-AV1's CRF 24; for HEVC, a constant QP of 20.
        crf: Some(if codec == ffmpeg::Codec::SvtAv1 {
            24.0
        } else {
            20.0
        }),
        codec,
        out: Some(out.clone()),
        force: req.force,
        progress: Some(movie::Progress::new(move |done, total| {
            let overall = if total > 0 {
                0.98 * done as f32 / total as f32
            } else {
                0.5
            };
            let _ = tx2.send(Progress::Stage {
                stage: "develop".into(),
                overall,
            });
        })),
        ..movie::Options::default()
    };
    let _ = tx.send(Progress::Stage {
        stage: "develop".into(),
        overall: 0.0,
    });
    let report = movie::develop_take(&kit.gpu, &tools, &req.take, &options)?;
    if report.skipped {
        // Developed before, and not asked again: the film there is the answer.
        let key = tonality_video::media::key(&out)?;
        let film = tonality_video::media::probe(&out, 0, &req.file_name, key)?;
        return Ok(Progress::Done {
            file: req.file_name.clone(),
            sha1: String::new(),
            bytes: film.size,
            width: film.width,
            height: film.height,
        });
    }
    Ok(Progress::Done {
        file: req.file_name.clone(),
        sha1: String::new(),
        bytes: std::fs::metadata(&out)
            .map(|m| m.len())
            .unwrap_or(report.bytes),
        width: report.width,
        height: report.height,
    })
}

/// `POST /v1/video/develop`: a take developed beside its mosaic, its progress streamed as an export's.
pub async fn develop_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<DevelopRequest>,
) -> Response {
    let Some(kit) = w.gpu.clone() else {
        return no_gpu();
    };
    let name_ok = !req.file_name.contains('/')
        && !req.file_name.starts_with('.')
        && develop_codec(&req.file_name).is_some();
    if let Some(refused) = develop_codec(&req.file_name).and_then(refuse_codec) {
        return refused;
    }
    let out_ok = req.out.as_ref().is_none_or(|o| {
        o.is_absolute() && o.extension() == std::path::Path::new(&req.file_name).extension()
    });
    if !name_ok || !out_ok || develop_size(&req.size).is_none() || !req.take.is_absolute() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Progress>();
    let w2 = w.clone();
    tokio::spawn(async move {
        // The GPU is shared with photos: one develop at a time, as an export.
        let _slot = w2.export_slot.acquire().await;
        let tx2 = tx.clone();
        let result = tokio::task::spawn_blocking(move || develop(&kit, &req, &tx2)).await;
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => Progress::Failed {
                message: format!("the develop crashed: {e}"),
            },
        };
        if let Progress::Failed { message } = &last {
            tracing::error!("take develop failed: {message}");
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

/// What this worker can do with video, for `/v1/capabilities`.
pub fn capabilities() -> serde_json::Value {
    static FFMPEG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ffmpeg = *FFMPEG.get_or_init(tonality_video::ffmpeg::available);
    // `hevc`: the GPU encoder that makes HEVC here (`nvenc`, `vaapi`), or `null` (module `video-formats`).
    serde_json::json!({ "ffmpeg": ffmpeg, "hevc": tonality_video::ffmpeg::hevc() })
}
