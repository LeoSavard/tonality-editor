// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! With `--records`, each photo measured also leaves its permanent record (`crate::record`): the scene, the
//! lens's effect, the camera's rendering and every tag, on one grid — what is needed once the RAW is gone.
//!
//! Each photo, measured: Tonalité's render of the RAW at the editor's defaults — lens correction included, at 100 %
//! with the file's own profile or lensfun's, as a photo never edited opens (`edit-session.svelte.ts`) — beside the
//! JPEG the camera embedded in it, both in Display P3, paired pixel for pixel. What is kept per photo is the camera's settings, how well
//! the two lined up, and up to `MAX_SAMPLES` colour pairs (Tonalité's colour → the camera's) away from edges and
//! clipping — enough to fit tables by any grouping of the settings later, without rendering again.
//!
//! The work is a pipeline. One reader takes the RAWs off the disk whole, one after another in path order: on a
//! hard drive (the scratch disk is one), ten workers each reading their own file in pieces made it seek without
//! end — 9 MB/s at 100 % busy, 0.8 photos a second, found on the first full run. The reader's bytes go to a staged
//! copy on fast local storage (`--stage`), where the CPU workers (as many as asked) read the settings and the
//! embedded JPEG through their own ExifTool and decode the RAW's mosaic; one GPU thread renders with the engine,
//! on this machine's GPU, and compares. Every photo's outcome is a line in `images.jsonl` or `failed.jsonl`, written as it happens, so a run
//! stopped at any point resumes where it was; one photo's failure is recorded and the run goes on.

use crate::colour;
use crate::exiftool::{self, ExifTool};
use crate::record;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tonality_color::camera::SourceSpace;

/// Long edge of the render, and of the grid the two are compared on.
pub const RENDER_EDGE: u32 = 512;
pub const GRID_EDGE: u32 = 192;
/// Colour pairs kept per photo.
pub const MAX_SAMPLES: usize = 6000;
/// The least correlation of the two pictures' luminance for a photo to count: below it they show different
/// things (another crop, a multiple exposure, a preview of something else).
pub const MIN_CORRELATION: f32 = 0.9;

/// One photo's measurement, a line of `images.jsonl`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub rel: String,
    pub make: String,
    pub model: String,
    /// The settings that were read, by tag name (the maker's own where both exist).
    pub settings: BTreeMap<String, String>,
    /// The JPEG's space: `srgb` or `adobe-rgb`.
    pub space: String,
    pub preview: [u32; 2],
    pub grid: [u32; 2],
    /// Quarter turns applied to the JPEG to stand it as the render stands.
    pub turns: u8,
    pub shift: [i32; 2],
    pub correlation: f32,
    /// The rank correlation of the same, at the same placement: blind to any tone curve the camera applied. Asked
    /// only when `correlation` falls short (else 0).
    #[serde(default)]
    pub rank_correlation: f32,
    pub samples: u32,
    /// Share of the grid usable (not an edge, not clipped, not black).
    pub usable: f32,
    /// Share of the grid clipped in the camera's JPEG.
    pub clipped: f32,
    /// Mean OKLab ΔE ×100 between Tonalité's defaults and the camera, over the samples.
    pub delta_e: f32,
    pub ms: u32,
    /// The lens correction the render had: the profile's id, or empty for none.
    #[serde(default)]
    pub lens: String,
    /// The distortion correction the comparison used, 0 or 100 %: 100 when the camera's JPEG is corrected (the
    /// file's own profile, or a lensfun profile whose correction matched better), 0 when it is as shot.
    #[serde(default)]
    pub distortion: f32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Failure {
    pub id: String,
    pub rel: String,
    pub stage: String,
    pub error: String,
}

/// A stable id for a photo: FNV-1a of its path under the copied tree.
pub fn id_of(rel: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in rel.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn samples_path(out: &Path, id: &str) -> PathBuf {
    out.join("samples").join(&id[..2]).join(format!("{id}.bin"))
}

/// A photo's colour pairs: `[tonalité r, g, b, camera r, g, b]`, P3-encoded.
pub fn read_samples(out: &Path, id: &str) -> Result<Vec<[f32; 6]>> {
    let bytes = std::fs::read(samples_path(out, id))?;
    if bytes.len() < 8 || &bytes[..4] != b"CMF1" {
        bail!("not a samples file");
    }
    let n = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let body = &bytes[8..];
    if body.len() != n * 24 {
        bail!("samples file is {} bytes for {n} pairs", body.len());
    }
    Ok(body
        .as_chunks::<24>()
        .0
        .iter()
        .map(|c| {
            std::array::from_fn(|i| f32::from_le_bytes(c[i * 4..i * 4 + 4].try_into().unwrap()))
        })
        .collect())
}

fn write_samples(out: &Path, id: &str, s: &[[f32; 6]]) -> Result<()> {
    let p = samples_path(out, id);
    std::fs::create_dir_all(p.parent().unwrap())?;
    let mut bytes = Vec::with_capacity(8 + s.len() * 24);
    bytes.extend_from_slice(b"CMF1");
    bytes.extend_from_slice(&(s.len() as u32).to_le_bytes());
    for pair in s {
        for v in pair {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

/// A linear RGB image, row-major.
#[derive(Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[f32; 3]>,
}

impl Image {
    /// Area-averaged to `w × h`.
    pub fn resized(&self, w: u32, h: u32) -> Image {
        let (sx, sy) = (self.w as f64 / w as f64, self.h as f64 / h as f64);
        let mut px = vec![[0f32; 3]; (w * h) as usize];
        for y in 0..h {
            let (y0, y1) = (
                (y as f64 * sy) as u32,
                (((y + 1) as f64 * sy).ceil() as u32)
                    .min(self.h)
                    .max((y as f64 * sy) as u32 + 1),
            );
            for x in 0..w {
                let (x0, x1) = (
                    (x as f64 * sx) as u32,
                    (((x + 1) as f64 * sx).ceil() as u32)
                        .min(self.w)
                        .max((x as f64 * sx) as u32 + 1),
                );
                let mut acc = [0f32; 3];
                let mut n = 0f32;
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        let p = self.px[(yy * self.w + xx) as usize];
                        acc[0] += p[0];
                        acc[1] += p[1];
                        acc[2] += p[2];
                        n += 1.0;
                    }
                }
                px[(y * w + x) as usize] = acc.map(|v| v / n);
            }
        }
        Image { w, h, px }
    }

    /// Turned a quarter turn clockwise `turns` times.
    pub fn turned(&self, turns: u8) -> Image {
        let mut img = self.clone();
        for _ in 0..turns % 4 {
            let (w, h) = (img.w, img.h);
            let mut px = vec![[0f32; 3]; img.px.len()];
            for y in 0..h {
                for x in 0..w {
                    // (x, y) → (h − 1 − y, x) in a picture h wide.
                    px[(x * h + (h - 1 - y)) as usize] = img.px[(y * w + x) as usize];
                }
            }
            img = Image { w: h, h: w, px };
        }
        img
    }
}

/// Grid size for an aspect: `GRID_EDGE` on the long side.
pub fn grid_for(w: u32, h: u32) -> (u32, u32) {
    if w >= h {
        (
            GRID_EDGE,
            ((GRID_EDGE as f64 * h as f64 / w as f64).round() as u32).max(8),
        )
    } else {
        (
            ((GRID_EDGE as f64 * w as f64 / h as f64).round() as u32).max(8),
            GRID_EDGE,
        )
    }
}

fn luma(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

/// Whether a linear luminance carries detail in both pictures: not crushed to black, not clipped to white. Where a
/// camera's JPEG crushes shadows or clips highlights, thousands of its pixels tie at one value while the RAW keeps
/// detail there, and both correlations fall though the two line up exactly — found on runs of consecutive frames
/// (one scene) failing together, 2026-11-28. Alignment is judged where both pictures have something to say.
fn informative(l: f32) -> bool {
    (0.003..0.9).contains(&l)
}

/// Pearson correlation of log luminance between `a` and `b` shifted by `(dx, dy)`, over the overlap less a border,
/// where both are `informative`.
fn correlation(a: &Image, b: &Image, dx: i32, dy: i32) -> f32 {
    correlation_over(a, b, dx, dy, true)
}

/// The same over every pixel, crushed and clipped ones included: where both pictures clip the same sky or crush the
/// same shadow, the shapes of those areas agreeing is evidence too, and a dark scene may have little else. 314
/// photos that line up (ordinary dE, next to no clipping) passed this and not the `informative` one (2026-11-28).
fn correlation_whole(a: &Image, b: &Image, dx: i32, dy: i32) -> f32 {
    correlation_over(a, b, dx, dy, false)
}

fn correlation_over(a: &Image, b: &Image, dx: i32, dy: i32, only_informative: bool) -> f32 {
    let (w, h) = (a.w as i32, a.h as i32);
    let border = 4;
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut n) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for y in border..h - border {
        for x in border..w - border {
            let (bx, by) = (x + dx, y + dy);
            if bx < 0 || by < 0 || bx >= w || by >= h {
                continue;
            }
            let (la, lb) = (
                luma(a.px[(y * w + x) as usize]),
                luma(b.px[(by * w + bx) as usize]),
            );
            if only_informative && (!informative(la) || !informative(lb)) {
                continue;
            }
            let (va, vb) = ((la.max(1e-4) as f64).ln(), (lb.max(1e-4) as f64).ln());
            sa += va;
            sb += vb;
            saa += va * va;
            sbb += vb * vb;
            sab += va * vb;
            n += 1.0;
        }
    }
    if n < 16.0 {
        return 0.0;
    }
    let cov = sab / n - (sa / n) * (sb / n);
    let (va, vb) = (saa / n - (sa / n).powi(2), sbb / n - (sb / n).powi(2));
    if va <= 0.0 || vb <= 0.0 {
        return 0.0;
    }
    (cov / (va * vb).sqrt()) as f32
}

/// Spearman's rank correlation of log luminance between `a` and `b` shifted by `(dx, dy)`, over the overlap less a
/// border. A camera's strong tone curve (Active D-Lighting, an S-curve in a picture style) bends the relation between
/// the two pictures' brightness, which lowers Pearson's correlation though they line up; ranks don't see the curve.
pub fn rank_correlation(a: &Image, b: &Image, dx: i32, dy: i32) -> f32 {
    let (w, h) = (a.w as i32, a.h as i32);
    let border = 4;
    let (mut va, mut vb) = (Vec::new(), Vec::new());
    for y in border..h - border {
        for x in border..w - border {
            let (bx, by) = (x + dx, y + dy);
            if bx < 0 || by < 0 || bx >= w || by >= h {
                continue;
            }
            let (la, lb) = (
                luma(a.px[(y * w + x) as usize]),
                luma(b.px[(by * w + bx) as usize]),
            );
            if informative(la) && informative(lb) {
                va.push(la);
                vb.push(lb);
            }
        }
    }
    if va.len() < 16 {
        return 0.0;
    }
    // Ranks, ties sharing their mean rank.
    fn ranks(v: &[f32]) -> Vec<f64> {
        let mut idx: Vec<usize> = (0..v.len()).collect();
        idx.sort_by(|&i, &j| v[i].total_cmp(&v[j]));
        let mut r = vec![0f64; v.len()];
        let mut k = 0;
        while k < idx.len() {
            let mut e = k;
            while e + 1 < idx.len() && v[idx[e + 1]] == v[idx[k]] {
                e += 1;
            }
            let mean = (k + e) as f64 / 2.0;
            for &i in &idx[k..=e] {
                r[i] = mean;
            }
            k = e + 1;
        }
        r
    }
    let (ra, rb) = (ranks(&va), ranks(&vb));
    let n = ra.len() as f64;
    let (ma, mb) = (ra.iter().sum::<f64>() / n, rb.iter().sum::<f64>() / n);
    let (mut cov, mut sa, mut sb) = (0f64, 0f64, 0f64);
    for (x, y) in ra.iter().zip(&rb) {
        cov += (x - ma) * (y - mb);
        sa += (x - ma).powi(2);
        sb += (y - mb).powi(2);
    }
    if sa <= 0.0 || sb <= 0.0 {
        return 0.0;
    }
    (cov / (sa * sb).sqrt()) as f32
}

/// Quarter turns, shift, correlation and the JPEG turned and resized onto the grid.
pub type Aligned = (u8, [i32; 2], f32, Image);

/// The camera JPEG `jpeg`, turned and placed to match `render` on the grid: (turns, shift, correlation, image).
pub fn align(render: &Image, jpeg: &Image) -> Option<Aligned> {
    let aspect = render.w as f32 / render.h as f32;
    let mut best: Option<Aligned> = None;
    for turns in 0..4u8 {
        let t = jpeg.turned(turns);
        let a = t.w as f32 / t.h as f32;
        if (a / aspect - 1.0).abs() > 0.03 {
            continue;
        }
        let r = t.resized(render.w, render.h);
        for dy in -3..=3 {
            for dx in -3..=3 {
                let c = correlation(render, &r, dx, dy);
                if best.as_ref().is_none_or(|b| c > b.2) {
                    best = Some((turns, [dx, dy], c, r.clone()));
                }
            }
        }
    }
    best
}

/// The colour pairs of an aligned render and JPEG (both linear P3, on the grid): P3-encoded, edges, clipping
/// and black left out. Returns (pairs, usable share, clipped share).
pub fn pairs(render: &Image, jpeg: &Image, shift: [i32; 2]) -> (Vec<[f32; 6]>, f32, f32) {
    let (w, h) = (render.w as i32, render.h as i32);
    let enc = |p: [f32; 3]| p.map(colour::encode);
    let target_luma = |x: i32, y: i32| luma(enc(jpeg.px[(y * w + x) as usize]));
    let (mut out, mut total, mut clipped) = (Vec::new(), 0usize, 0usize);
    let border = 4;
    for y in border..h - border {
        for x in border..w - border {
            let (bx, by) = (x + shift[0], y + shift[1]);
            if bx < 1 || by < 1 || bx >= w - 1 || by >= h - 1 {
                continue;
            }
            total += 1;
            let i = enc(render.px[(y * w + x) as usize]);
            let t = enc(jpeg.px[(by * w + bx) as usize]);
            if t.iter().any(|v| *v >= 0.985) {
                clipped += 1;
                continue;
            }
            if i.iter().any(|v| *v >= 0.985) || luma(t) < 0.01 || luma(i) < 0.01 {
                continue;
            }
            // An edge: a pixel of misregistration there would read as a colour change.
            let c = target_luma(bx, by);
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .map(|(ox, oy)| (target_luma(bx + ox, by + oy) - c).abs())
                .fold(0f32, f32::max);
            if edge > 0.06 {
                continue;
            }
            out.push([i[0], i[1], i[2], t[0], t[1], t[2]]);
        }
    }
    let usable = out.len() as f32 / total.max(1) as f32;
    if out.len() > MAX_SAMPLES {
        let step = out.len() as f64 / MAX_SAMPLES as f64;
        out = (0..MAX_SAMPLES)
            .map(|k| out[(k as f64 * step) as usize])
            .collect();
    }
    (out, usable, clipped as f32 / total.max(1) as f32)
}

/// The camera's JPEG, decoded and taken to linear Display P3 from `space`, at most `edge` on its long side.
pub fn decode_jpeg(bytes: &[u8], space: SourceSpace, edge: u32) -> Result<Image> {
    let mut d = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    d.set_options(
        zune_jpeg::zune_core::options::DecoderOptions::default()
            .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGB),
    );
    let raw = d.decode().map_err(|e| anyhow::anyhow!("JPEG: {e}"))?;
    let info = d.info().context("JPEG has no header")?;
    let (w, h) = (info.width as u32, info.height as u32);
    if raw.len() < (w * h * 3) as usize {
        bail!("JPEG decoded short");
    }
    let lut: Vec<f32> = (0..256).map(|v| space.decode(v as f32 / 255.0)).collect();
    let m = colour::to_p3(space);
    let px = raw
        .as_chunks::<3>()
        .0
        .iter()
        .take((w * h) as usize)
        .map(|c| {
            colour::apply(
                &m,
                [lut[c[0] as usize], lut[c[1] as usize], lut[c[2] as usize]],
            )
        })
        .collect();
    let img = Image { w, h, px };
    let s = edge as f64 / w.max(h) as f64;
    Ok(if s < 1.0 {
        img.resized(
            ((w as f64 * s).round() as u32).max(1),
            ((h as f64 * s).round() as u32).max(1),
        )
    } else {
        img
    })
}

/// What a CPU worker hands the GPU thread.
struct Prepared {
    id: String,
    rel: String,
    tags: serde_json::Map<String, serde_json::Value>,
    space: SourceSpace,
    jpeg: Image,
    preview: [u32; 2],
    mosaic: tonality_raw::Mosaic,
    /// The correction the editor would start this photo with, and the sensor's size for it.
    lens: Option<tonality_color::lens::LensProfile>,
    sensor: [u32; 2],
    color: tonality_color::camera::CameraColor,
    kind: tonality_color::SourceKind,
    started: Instant,
    /// Every tag, when a record is to be written.
    everything: Option<serde_json::Value>,
}

enum Job {
    Done(Box<Prepared>),
    Failed(Failure),
}

pub struct Options {
    pub raw: PathBuf,
    pub out: PathBuf,
    pub jobs: usize,
    pub limit: Option<usize>,
    pub retry: bool,
    /// Where each RAW is staged for ExifTool and LibRaw to read: fast local storage, not the disk read from.
    pub stage: PathBuf,
    /// The lensfun database (its XML files), for lenses whose files carry no correction; none leaves those
    /// uncorrected, as an install without the database does.
    pub lensfun: Option<PathBuf>,
    /// Write each measured photo's permanent record under `out/records`.
    pub records: bool,
}

/// The ids already measured or already failed under `out`.
fn done_ids(out: &Path, retry: bool) -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut read = |name: &str| {
        if let Ok(text) = std::fs::read_to_string(out.join(name)) {
            for l in text.lines() {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(l)
                    && let Some(id) = v.get("id").and_then(|i| i.as_str())
                {
                    ids.insert(id.to_string());
                }
            }
        }
    };
    read("images.jsonl");
    if !retry {
        read("failed.jsonl");
    }
    ids
}

fn settings_of(tags: &serde_json::Map<String, serde_json::Value>) -> BTreeMap<String, String> {
    let mut s = BTreeMap::new();
    for name in exiftool::SETTING_TAGS {
        let name = name.trim_end_matches('#');
        if matches!(
            name,
            "Make" | "Model" | "ColorSpace" | "InteropIndex" | "ProfileDescription"
        ) {
            continue;
        }
        if let Some(v) = exiftool::setting(tags, name) {
            let v = v.trim().to_string();
            if !v.is_empty() && v != "n/a" {
                s.insert(name.to_string(), v);
            }
        }
    }
    s
}

/// One photo, CPU side.
fn prepare(
    et: &mut ExifTool,
    path: &Path,
    rel: &str,
    tmp: &Path,
    lensfun: &tonality_raw::lensfun::Database,
    records: bool,
) -> Result<Prepared, Failure> {
    let id = id_of(rel);
    let fail = |stage: &str, e: anyhow::Error| Failure {
        id: id.clone(),
        rel: rel.to_string(),
        stage: stage.into(),
        error: format!("{e:#}"),
    };
    let started = Instant::now();
    let path = path.to_path_buf();
    let tags = et.settings(&path).map_err(|e| fail("settings", e))?;
    let space = et.space(&path).map_err(|e| fail("settings", e))?;
    let bytes = et
        .largest_preview(&path, tmp)
        .map_err(|e| fail("preview", e))?
        .ok_or_else(|| fail("preview", anyhow::anyhow!("no embedded JPEG")))?;
    let jpeg = decode_jpeg(&bytes, space, RENDER_EDGE * 2).map_err(|e| fail("jpeg", e))?;
    let preview = {
        let mut d = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&bytes[..]));
        d.decode_headers().ok();
        d.info()
            .map(|i| [i.width as u32, i.height as u32])
            .unwrap_or([0, 0])
    };
    let raw = tonality_raw::RawFile::open(&path).map_err(|e| fail("raw", e.into()))?;
    let info = raw.info().clone();
    let mosaic = raw.mosaic().map_err(|e| fail("raw", e.into()))?;
    // The correction a photo never edited starts with (`Lensfun::profile_for` in the worker): the file's own,
    // else lensfun's — and lensfun's only for sensor data.
    let lens_tags = et.lens_tags(&path).map_err(|e| fail("settings", e))?;
    let sensor = info.sensor_size();
    let lens = tonality_raw::lens::from_tags(&lens_tags, info.frame()).or_else(|| {
        if !matches!(
            info.sensor,
            tonality_raw::SensorKind::Bayer | tonality_raw::SensorKind::XTrans
        ) {
            return None;
        }
        lensfun.profile(&info, &tonality_raw::lens::identity(&lens_tags))
    });
    let everything = if records {
        Some(et.everything(&path).map_err(|e| fail("settings", e))?)
    } else {
        None
    };
    Ok(Prepared {
        id: id.clone(),
        rel: rel.to_string(),
        tags,
        space,
        jpeg,
        preview,
        mosaic,
        lens,
        sensor,
        color: info.color.clone(),
        kind: info.source_kind,
        started,
        everything,
    })
}

pub fn run(opt: &Options) -> Result<()> {
    std::fs::create_dir_all(&opt.out)?;
    let mut files: Vec<String> = Vec::new();
    collect(&opt.raw, &opt.raw, &mut files)?;
    files.sort();
    let done = done_ids(&opt.out, opt.retry);
    let mut todo: Vec<String> = files
        .into_iter()
        .filter(|r| !done.contains(&id_of(r)))
        .collect();
    if let Some(n) = opt.limit {
        todo.truncate(n);
    }
    let total = todo.len();
    println!(
        "analyse: {total} photos to measure ({} already done), {} CPU workers, one GPU thread",
        done.len(),
        opt.jobs
    );
    if total == 0 {
        return Ok(());
    }
    let (tx, rx) = mpsc::sync_channel::<Job>(3);
    // The reader: each RAW whole, in path order (the order the copy wrote them), handed on as bytes.
    let (ftx, frx) = mpsc::sync_channel::<(String, Vec<u8>)>(opt.jobs + 2);
    let reader = {
        let (root, tx) = (opt.raw.clone(), tx.clone());
        std::thread::spawn(move || {
            for rel in todo {
                match std::fs::read(root.join(&rel)) {
                    Ok(bytes) => {
                        if ftx.send((rel, bytes)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let f = Failure {
                            id: id_of(&rel),
                            rel,
                            stage: "read".into(),
                            error: e.to_string(),
                        };
                        if tx.send(Job::Failed(f)).is_err() {
                            break;
                        }
                    }
                }
            }
        })
    };
    let queue = Arc::new(Mutex::new(frx));
    let lensfun = Arc::new(
        opt.lensfun
            .as_deref()
            .map(tonality_raw::lensfun::Database::load)
            .unwrap_or_default(),
    );
    println!(
        "analyse: lensfun {} lenses, {} cameras",
        lensfun.lenses.len(),
        lensfun.cameras.len()
    );
    let mut workers = Vec::new();
    for w in 0..opt.jobs {
        let lensfun = lensfun.clone();
        let records = opt.records;
        let (queue, tx, stage, tmp) = (
            queue.clone(),
            tx.clone(),
            opt.stage.join(format!("w{w}")),
            opt.out.join("tmp").join(format!("w{w}")),
        );
        workers.push(std::thread::spawn(move || {
            let mut et = match ExifTool::start() {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("worker {w}: {e:#}");
                    return;
                }
            };
            let _ = std::fs::create_dir_all(&stage);
            loop {
                let Ok((rel, bytes)) = queue.lock().unwrap().recv() else {
                    break;
                };
                // Staged under its own name, so ExifTool and LibRaw know the format by its extension.
                let staged = stage.join(Path::new(&rel).file_name().unwrap_or_default());
                if let Err(e) = std::fs::write(&staged, &bytes) {
                    let f = Failure {
                        id: id_of(&rel),
                        rel: rel.clone(),
                        stage: "stage".into(),
                        error: e.to_string(),
                    };
                    if tx.send(Job::Failed(f)).is_err() {
                        break;
                    }
                    continue;
                }
                drop(bytes);
                let job = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    prepare(&mut et, &staged, &rel, &tmp, &lensfun, records)
                })) {
                    Ok(Ok(p)) => Job::Done(Box::new(p)),
                    Ok(Err(f)) => {
                        // ExifTool's own stages: it may be gone or mid-reply, so a fresh one for the next photo.
                        if matches!(f.stage.as_str(), "settings" | "preview")
                            && let Ok(e) = ExifTool::start()
                        {
                            et = e;
                        }
                        Job::Failed(f)
                    }
                    Err(_) => {
                        // A panic may leave ExifTool mid-reply: start a fresh one.
                        if let Ok(e) = ExifTool::start() {
                            et = e;
                        }
                        Job::Failed(Failure {
                            id: id_of(&rel),
                            rel: rel.clone(),
                            stage: "panic".into(),
                            error: "the CPU stage panicked".into(),
                        })
                    }
                };
                // The mosaic and the preview are in memory now: the staged copy can go.
                let _ = std::fs::remove_file(&staged);
                if tx.send(job).is_err() {
                    break;
                }
            }
        }));
    }
    drop(tx);

    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let develop = tonality_engine::DevelopPass::new(&gpu)?;
    let edit = tonality_color::EditParams::default();
    let open = |name: &str| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(opt.out.join(name))
    };
    let (mut images, mut failed) = (open("images.jsonl")?, open("failed.jsonl")?);
    let (start, mut last) = (Instant::now(), Instant::now());
    let (mut ok, mut bad, mut gpu_errors_in_a_row) = (0usize, 0usize, 0usize);
    let mut stages: BTreeMap<String, usize> = BTreeMap::new();
    for job in rx {
        let outcome = match job {
            Job::Failed(f) => Err(f),
            Job::Done(p) => {
                let (id, rel) = (p.id.clone(), p.rel.clone());
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    measure(&gpu, &ingest, &develop, &edit, &p, &opt.out, opt.records)
                })) {
                    Ok(Ok(r)) => {
                        gpu_errors_in_a_row = 0;
                        Ok(r)
                    }
                    Ok(Err(f)) => {
                        if f.stage == "gpu" {
                            gpu_errors_in_a_row += 1;
                        }
                        Err(f)
                    }
                    Err(_) => {
                        gpu_errors_in_a_row += 1;
                        Err(Failure {
                            id,
                            rel,
                            stage: "gpu".into(),
                            error: "the GPU stage panicked".into(),
                        })
                    }
                }
            }
        };
        match outcome {
            Ok(r) => {
                writeln!(images, "{}", serde_json::to_string(&r)?)?;
                images.flush()?;
                ok += 1;
            }
            Err(f) => {
                writeln!(failed, "{}", serde_json::to_string(&f)?)?;
                failed.flush()?;
                *stages.entry(f.stage.clone()).or_default() += 1;
                bad += 1;
            }
        }
        if gpu_errors_in_a_row >= 25 {
            bail!(
                "25 GPU failures in a row: the device is likely lost; stopping so the run can be resumed"
            );
        }
        if last.elapsed() > Duration::from_secs(60) || ok + bad == total {
            last = Instant::now();
            let s = start.elapsed().as_secs_f64();
            let rate = (ok + bad) as f64 / s.max(1e-3);
            let eta = (total - ok - bad) as f64 / rate.max(1e-6);
            println!(
                "analyse: {}/{total} · {ok} measured, {bad} failed {:?} · {:.2} photos/s · {:.1} h to go",
                ok + bad,
                stages,
                rate,
                eta / 3600.0
            );
        }
    }
    let _ = reader.join();
    for w in workers {
        let _ = w.join();
    }
    let _ = std::fs::remove_dir_all(&opt.stage);
    let _ = std::fs::remove_dir_all(opt.out.join("tmp"));
    println!("analyse: done, {ok} measured, {bad} failed");
    Ok(())
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect(root, &path, out)?;
        } else if crate::library::is_raw(&path)
            && !path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        {
            out.push(path.strip_prefix(root)?.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

/// A photo rendered at the editor's defaults (lens correction at 100 %), `edge` on its long side, linear Display P3:
/// for comparisons made on whole pictures (`crate::abspace`).
pub(crate) fn render_default(
    path: &Path,
    rel: &str,
    edge: u32,
    lensfun: &tonality_raw::lensfun::Database,
) -> Result<Image> {
    render_edit(
        path,
        rel,
        edge,
        lensfun,
        &tonality_color::EditParams::default(),
        tonality_color::DisplaySpace::DisplayP3,
    )
}

/// A photo rendered with `edit` (lens correction at 100 % added), `edge` on its long side, linear in `display`'s
/// primaries.
pub(crate) fn render_edit(
    path: &Path,
    rel: &str,
    edge: u32,
    lensfun: &tonality_raw::lensfun::Database,
    edit: &tonality_color::EditParams,
    display: tonality_color::DisplaySpace,
) -> Result<Image> {
    let tmp = std::env::temp_dir().join(format!("camfit-render-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let mut et = ExifTool::start()?;
    let p = prepare(&mut et, path, rel, &tmp, lensfun, false)
        .map_err(|f| anyhow::anyhow!("{}: {}", f.stage, f.error))?;
    let _ = std::fs::remove_dir_all(&tmp);
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let develop = tonality_engine::DevelopPass::new(&gpu)?;
    let m = &p.mosaic;
    let mul = p.color.as_shot_mul;
    let input = tonality_engine::MosaicInput {
        width: m.width,
        height: m.height,
        data: &m.data,
        black: m.black,
        white: m.white,
        pattern: m.pattern,
        period: m.period,
        crop: m.crop,
    };
    let mut proxy = ingest
        .proxy(&gpu, &input, [mul[0] as f32, 1.0, mul[2] as f32], edge)?
        .oriented(m.flip);
    if let Some(profile) = &p.lens {
        let lens = tonality_color::params::Lens {
            profile: profile.id.clone(),
            distortion: 100.0,
            lateral_ca: 100.0,
            vignetting: 100.0,
        };
        let e = tonality_color::lens::effective(
            profile,
            &lens,
            p.sensor[0] as f64 / p.sensor[1] as f64,
        );
        let params = tonality_color::lens::pack(
            &e,
            profile.center,
            [proxy.width, proxy.height],
            m.flip,
            [0.0; 2],
            [0.0; 2],
        );
        let pass = tonality_engine::lens::LensPass::new(&gpu)?;
        let src = tonality_engine::upload_rgba16(&gpu, &proxy);
        proxy = tonality_engine::read_rgba16(
            &gpu,
            &pass.apply(&gpu, &src, &params, [proxy.width, proxy.height]),
        )?;
    }
    let packed = tonality_color::params::pack_with(
        edit,
        &p.color,
        p.kind,
        display,
        &tonality_color::params::Provided::default(),
    );
    let rendered = develop.render(
        &gpu,
        &tonality_engine::upload_rgba16(&gpu, &proxy),
        &packed.uniform,
        &packed.lut,
        &tonality_engine::Masks {
            mono: &packed.mono_lut,
            ..tonality_engine::Masks::none()
        },
    )?;
    let img = tonality_engine::read_rgba16(&gpu, &rendered)?;
    Ok(Image {
        w: img.width,
        h: img.height,
        px: img
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
    })
}

/// One photo, GPU side: Tonalité's render at the editor's defaults, then the comparison.
fn measure(
    gpu: &tonality_engine::Gpu,
    ingest: &tonality_engine::Ingest,
    develop: &tonality_engine::DevelopPass,
    edit: &tonality_color::EditParams,
    p: &Prepared,
    out: &Path,
    records: bool,
) -> Result<Record, Failure> {
    let fail = |stage: &str, e: anyhow::Error| Failure {
        id: p.id.clone(),
        rel: p.rel.clone(),
        stage: stage.into(),
        error: format!("{e:#}"),
    };
    let m = &p.mosaic;
    let mul = p.color.as_shot_mul;
    let input = tonality_engine::MosaicInput {
        width: m.width,
        height: m.height,
        data: &m.data,
        black: m.black,
        white: m.white,
        pattern: m.pattern,
        period: m.period,
        crop: m.crop,
    };
    let proxy = ingest
        .proxy(
            gpu,
            &input,
            [mul[0] as f32, 1.0, mul[2] as f32],
            RENDER_EDGE,
        )
        .map_err(|e| fail("gpu", e))?
        .oriented(m.flip);
    // The lens profile over the oriented proxy, at the given strengths (distortion always full), as `tonality-dev
    // ingest` applies it.
    let pass = match &p.lens {
        Some(_) => Some(tonality_engine::lens::LensPass::new(gpu).map_err(|e| fail("gpu", e))?),
        None => None,
    };
    let corrected = |img: &tonality_engine::RgbaF32,
                     distortion: f64,
                     lateral_ca: f64,
                     vignetting: f64|
     -> Result<tonality_engine::RgbaF32, Failure> {
        let (Some(profile), Some(pass)) = (&p.lens, &pass) else {
            return Ok(img.clone());
        };
        let lens = tonality_color::params::Lens {
            profile: profile.id.clone(),
            distortion,
            lateral_ca,
            vignetting,
        };
        let e = tonality_color::lens::effective(
            profile,
            &lens,
            p.sensor[0] as f64 / p.sensor[1] as f64,
        );
        let params = tonality_color::lens::pack(
            &e,
            profile.center,
            [img.width, img.height],
            m.flip,
            [0.0; 2],
            [0.0; 2],
        );
        let src = tonality_engine::upload_rgba16(gpu, img);
        tonality_engine::read_rgba16(
            gpu,
            &pass.apply(gpu, &src, &params, [img.width, img.height]),
        )
        .map_err(|e| fail("gpu", e))
    };
    // The editor's starting correction, at 100 % — except perhaps distortion. A file's own profile (Sony's,
    // Fujifilm's, a DNG's opcodes) is what the camera applied to its JPEG. lensfun's describes the bare lens, and a
    // camera's JPEG keeps the distortion unless the camera corrected it (Nikon's Auto Distortion Control is off by
    // default): correcting the render then warps it away from the JPEG — 1,037 of the 1,683 photos that failed to
    // line up did line up without it (2026-11-28). With a lensfun profile both are tried, and the better kept.
    // Lateral CA stays corrected: cameras correct it in their JPEGs.
    let oriented = proxy;
    let candidates: &[f64] = match &p.lens {
        Some(l) if l.id.starts_with("lensfun:") => &[100.0, 0.0],
        _ => &[100.0],
    };
    let packed = tonality_color::params::pack_with(
        edit,
        &p.color,
        p.kind,
        tonality_color::DisplaySpace::DisplayP3,
        &tonality_color::params::Provided::default(),
    );
    let render_with = |distortion: f64, vignetting: f64| -> Result<Image, Failure> {
        let proxy = corrected(&oriented, distortion, 100.0, vignetting)?;
        let rendered = develop
            .render(
                gpu,
                &tonality_engine::upload_rgba16(gpu, &proxy),
                &packed.uniform,
                &packed.lut,
                &tonality_engine::Masks {
                    mono: &packed.mono_lut,
                    ..tonality_engine::Masks::none()
                },
            )
            .map_err(|e| fail("gpu", e))?;
        let img = tonality_engine::read_rgba16(gpu, &rendered).map_err(|e| fail("gpu", e))?;
        let render = Image {
            w: img.width,
            h: img.height,
            px: img
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
        };
        let (gw, gh) = grid_for(render.w, render.h);
        Ok(render.resized(gw, gh))
    };
    let mut best: Option<(f64, Image, Aligned)> = None;
    let mut shape = (0, 0);
    for &distortion in candidates {
        // Placement is judged without the vignetting correction: it changes brightness across the frame, not
        // position, and a camera that corrects its falloff only in part (Nikon's Vignette Control) would otherwise
        // score lower for it.
        let render = render_with(distortion, 0.0)?;
        shape = (render.w, render.h);
        if let Some(a) = align(&render, &p.jpeg)
            && best.as_ref().is_none_or(|b| a.2 > b.2.2)
        {
            best = Some((distortion, render, a));
        }
    }
    let (distortion, render, (turns, shift, corr, jpeg)) = best.ok_or_else(|| {
        fail(
            "align",
            anyhow::anyhow!(
                "the camera's JPEG has another shape ({}×{} against {}×{})",
                p.jpeg.w,
                p.jpeg.h,
                shape.0,
                shape.1
            ),
        )
    })?;
    let (gw, gh) = (render.w, render.h);
    // Pearson's correlation first; where it falls short, the rank correlation at the same placement, which a
    // camera's tone curve can't lower (found on the D7000 with Active D-Lighting, 2026-11-28).
    // Then the whole frame's, crushed and clipped pixels included (`correlation_whole`). Any of the three passes.
    let (rank, whole) = if corr < MIN_CORRELATION {
        (
            rank_correlation(&render, &jpeg, shift[0], shift[1]),
            correlation_whole(&render, &jpeg, shift[0], shift[1]),
        )
    } else {
        (0.0, 0.0)
    };
    if corr < MIN_CORRELATION && rank < MIN_CORRELATION && whole < MIN_CORRELATION {
        return Err(fail(
            "align",
            anyhow::anyhow!(
                "the two don't line up (correlation {corr:.3}, by rank {rank:.3}, whole frame {whole:.3})"
            ),
        ));
    }
    // The comparison itself is with the editor's defaults: vignetting corrected, at the placement found.
    let render = if p.lens.is_some() {
        render_with(distortion, 100.0)?
    } else {
        render
    };
    let (samples, usable, clipped) = pairs(&render, &jpeg, shift);
    if samples.len() < 200 {
        return Err(fail(
            "pairs",
            anyhow::anyhow!("only {} usable pixels", samples.len()),
        ));
    }
    let delta_e = samples
        .iter()
        .map(|s| colour::delta_e([s[0], s[1], s[2]], [s[3], s[4], s[5]]))
        .sum::<f32>()
        / samples.len() as f32;
    write_samples(out, &p.id, &samples).map_err(|e| fail("write", e))?;
    let space = match p.space {
        SourceSpace::AdobeRgb => "adobe-rgb",
        SourceSpace::DisplayP3 => "display-p3",
        SourceSpace::Srgb => "srgb",
        SourceSpace::Rec2100Pq => "rec2100-pq",
    };
    if records {
        // The scene with the lens's falloff left in, and the falloff on its own: the gain a profile applies, read
        // off a flat field through the same pass (so at exactly the editor's coordinates).
        let scene = corrected(&oriented, distortion, 100.0, 0.0)?;
        let flat = tonality_engine::RgbaF32 {
            width: oriented.width,
            height: oriented.height,
            data: vec![1.0; oriented.data.len()],
        };
        let gain = corrected(&flat, distortion, 0.0, 100.0)?;
        let rgb = |img: &tonality_engine::RgbaF32, k: [usize; 3]| Image {
            w: img.width,
            h: img.height,
            px: img
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| [c[k[0]], c[k[1]], c[k[2]]])
                .collect(),
        };
        let on_grid = |img: Image| img.resized(gw, gh);
        let scene_g = on_grid(rgb(&scene, [0, 1, 2]));
        let clip_g = on_grid(rgb(&scene, [3, 3, 3]));
        let gain_g = on_grid(rgb(&gain, [0, 0, 0]));
        let (w, h) = (gw as i32, gh as i32);
        let mut camera = Vec::with_capacity((gw * gh * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let (bx, by) = (x + shift[0], y + shift[1]);
                if bx < 0 || by < 0 || bx >= w || by >= h {
                    camera.extend_from_slice(&[f32::NAN; 3]);
                } else {
                    camera.extend_from_slice(&jpeg.px[(by * w + bx) as usize]);
                }
            }
        }
        let flat3 = |img: &Image| img.px.iter().flatten().copied().collect::<Vec<f32>>();
        let flat1 = |img: &Image| img.px.iter().map(|p| p[0]).collect::<Vec<f32>>();
        let plane = |name: &str, channels: u32| record::Plane {
            name: name.into(),
            channels,
        };
        let header = record::Header {
            version: 1,
            id: p.id.clone(),
            rel: p.rel.clone(),
            w: gw,
            h: gh,
            planes: vec![
                plane("scene", 3),
                plane("clip", 1),
                plane("vignetting", 1),
                plane("camera", 3),
                plane("render", 3),
            ],
            flip: m.flip,
            turns,
            shift,
            correlation: corr,
            distortion: if p.lens.is_some() {
                distortion as f32
            } else {
                0.0
            },
            preview: p.preview,
            space: space.into(),
            sensor: p.sensor,
            camera: serde_json::to_value(&p.color).unwrap_or_default(),
            lens: serde_json::to_value(&p.lens).unwrap_or_default(),
            tags: p.everything.clone().unwrap_or_default(),
        };
        record::write(
            out,
            &header,
            &[
                &flat3(&scene_g),
                &flat1(&clip_g),
                &flat1(&gain_g),
                &camera,
                &flat3(&render),
            ],
        )
        .map_err(|e| fail("write", e))?;
    }
    let text = |k: &str| exiftool::setting(&p.tags, k).unwrap_or_default();
    Ok(Record {
        id: p.id.clone(),
        rel: p.rel.clone(),
        make: text("Make"),
        model: text("Model"),
        settings: settings_of(&p.tags),
        space: space.into(),
        preview: p.preview,
        grid: [gw, gh],
        turns,
        shift,
        correlation: corr,
        rank_correlation: rank,
        samples: samples.len() as u32,
        usable,
        clipped,
        delta_e,
        ms: p.started.elapsed().as_millis() as u32,
        lens: p.lens.as_ref().map(|l| l.id.clone()).unwrap_or_default(),
        distortion: if p.lens.is_some() {
            distortion as f32
        } else {
            0.0
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_image(w: u32, h: u32) -> Image {
        let px = (0..w * h)
            .map(|i| {
                let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
                [
                    0.05 + 0.5 * x,
                    0.05 + 0.4 * y * y,
                    0.05 + 0.3 * (x * 7.0 + y * 3.0).sin().abs(),
                ]
            })
            .collect();
        Image { w, h, px }
    }

    #[test]
    fn four_turns_are_none_and_a_turn_swaps_the_sides() {
        let a = test_image(12, 8);
        let t = a.turned(1);
        assert_eq!((t.w, t.h), (8, 12));
        let back = t.turned(3);
        assert_eq!(back.px, a.px);
    }

    #[test]
    fn a_turned_and_shifted_copy_is_found() {
        let render = test_image(192, 128).resized(96, 64);
        // The "JPEG": the same picture stood on its side, as a sensor-oriented preview of a portrait would be.
        let jpeg = test_image(192, 128).turned(3);
        let (turns, shift, corr, _) = align(&render, &jpeg).expect("aligned");
        assert_eq!(turns, 1);
        assert_eq!(shift, [0, 0]);
        assert!(corr > 0.99, "{corr}");
    }

    #[test]
    fn ranks_see_through_a_tone_curve() {
        let a = test_image(96, 64);
        // A steep curve on luminance (each pixel scaled to luminance⁴): the same picture, brightness bent.
        let b = Image {
            w: a.w,
            h: a.h,
            px: a
                .px
                .iter()
                .map(|p| {
                    let s = luma(*p).powi(3) * 50.0;
                    p.map(|v| v * s)
                })
                .collect(),
        };
        assert!(rank_correlation(&a, &b, 0, 0) > 0.999);
        assert!(rank_correlation(&a, &a.turned(2), 0, 0) < 0.9);
    }

    #[test]
    fn ids_are_stable_and_samples_round_trip() {
        assert_eq!(id_of("2021/a.NEF"), id_of("2021/a.NEF"));
        assert_ne!(id_of("2021/a.NEF"), id_of("2021/b.NEF"));
        let dir = std::env::temp_dir().join(format!("camfit-test-{}", std::process::id()));
        let s = vec![
            [0.1, 0.2, 0.3, 0.4, 0.5, 0.6],
            [0.7, 0.8, 0.9, 0.1, 0.2, 0.3],
        ];
        write_samples(&dir, "abcdef0123456789", &s).unwrap();
        assert_eq!(read_samples(&dir, "abcdef0123456789").unwrap(), s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
