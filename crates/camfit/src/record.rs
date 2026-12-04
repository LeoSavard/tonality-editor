// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! One photo's permanent record: what a model of the camera's rendering needs, kept so the RAW can go.
//!
//! `records/<id[..2]>/<id>.cmr`: `CMR1`, a little-endian u32 length, a JSON header (`Header`), then the planes the
//! header lists, each `w × h × channels` half floats, row-major, channels interleaved. All planes are on one grid
//! (`GRID_EDGE` on the long side), oriented as the photo stands, and aligned to each other:
//!
//! - `scene` (3): the sensor's own linear RGB, **before** white balance (the ingest balances for its demosaic and
//!   divides the balance out again; `Header::camera` has the as-shot multipliers and the calibration to apply it,
//!   as the develop shader does), demosaicked by Tonalité's GPU ingest, distortion and lateral CA corrected by the lens
//!   profile the editor would start with — vignetting **not** corrected: a lens's falloff stays the lens's.
//! - `clip` (1): the share of each cell's sensor pixels at the clip level.
//! - `vignetting` (1): the gain the profile would apply to `scene` (1 everywhere when there is no profile), so a
//!   body's model can be fitted with or without it, and a lens's own effect measured against it.
//! - `camera` (3): the camera's embedded JPEG, linear Display P3 (negative where Adobe RGB leaves P3), turned and
//!   shifted onto the grid; NaN where the shift leaves no pixel.
//! - `render` (3): Tonalité's render at the editor's defaults (lens fully corrected), linear Display P3 — what the
//!   first study compared, kept so it can be recomputed without the RAW.
//!
//! Sharpening and noise reduction need full resolution, and are not kept.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Plane {
    pub name: String,
    pub channels: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Header {
    pub version: u32,
    pub id: String,
    pub rel: String,
    pub w: u32,
    pub h: u32,
    pub planes: Vec<Plane>,
    /// The orientation the sensor's data was turned by (EXIF-style flip, LibRaw's), the quarter turns and the
    /// shift that placed the camera's JPEG, and how well they agreed (log-luminance correlation).
    pub flip: i32,
    pub turns: u8,
    pub shift: [i32; 2],
    pub correlation: f32,
    /// The distortion correction `scene` and `vignetting` were made with, 0 or 100 % (`analyse::Record::distortion`).
    #[serde(default)]
    pub distortion: f32,
    /// The JPEG's own size and the space it was written in.
    pub preview: [u32; 2],
    pub space: String,
    pub sensor: [u32; 2],
    /// The camera's colour data as Tonalité reads it (`tonality_color::camera::CameraColor`).
    pub camera: serde_json::Value,
    /// The lens profile the editor would start with (`tonality_color::lens::LensProfile`), or null.
    pub lens: serde_json::Value,
    /// Every tag ExifTool reads (`-G1 -a -u`), binary ones base64 (`base64:…`); a value past `MAX_TAG` is
    /// replaced by its length.
    pub tags: serde_json::Value,
}

/// The longest tag value kept whole: rendering tables are a few kilobytes, embedded images megabytes.
pub const MAX_TAG: usize = 256 * 1024;

pub fn path(out: &Path, id: &str) -> PathBuf {
    out.join("records").join(&id[..2]).join(format!("{id}.cmr"))
}

/// Drop whatever is too long to be a rendering tag (embedded images, original files), keeping its length.
pub fn trim_tags(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) if s.len() > MAX_TAG => {
            *v = serde_json::Value::String(format!("(dropped: {} bytes)", s.len()));
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(trim_tags),
        serde_json::Value::Object(o) => o.values_mut().for_each(trim_tags),
        _ => {}
    }
}

pub fn write(out: &Path, header: &Header, planes: &[&[f32]]) -> Result<()> {
    if planes.len() != header.planes.len() {
        bail!("{} planes for {} named", planes.len(), header.planes.len());
    }
    let n = (header.w * header.h) as usize;
    let json = serde_json::to_vec(header)?;
    let mut bytes =
        Vec::with_capacity(8 + json.len() + planes.iter().map(|p| p.len() * 2).sum::<usize>());
    bytes.extend_from_slice(b"CMR1");
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&json);
    for (p, spec) in planes.iter().zip(&header.planes) {
        if p.len() != n * spec.channels as usize {
            bail!(
                "plane {} has {} values for {}×{}×{}",
                spec.name,
                p.len(),
                header.w,
                header.h,
                spec.channels
            );
        }
        for v in p.iter() {
            bytes.extend_from_slice(&half::f16::from_f32(*v).to_bits().to_le_bytes());
        }
    }
    let p = path(out, &header.id);
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, &p)?;
    Ok(())
}

/// A record read back: its header and each plane as `f32`, in the header's order.
pub fn read(file: &Path) -> Result<(Header, Vec<Vec<f32>>)> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    if bytes.len() < 8 || &bytes[..4] != b"CMR1" {
        bail!("{} is not a record", file.display());
    }
    let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let header: Header =
        serde_json::from_slice(bytes.get(8..8 + len).context("header cut short")?)?;
    let n = (header.w * header.h) as usize;
    let mut at = 8 + len;
    let mut planes = Vec::new();
    for spec in &header.planes {
        let k = n * spec.channels as usize;
        let body = bytes
            .get(at..at + k * 2)
            .with_context(|| format!("plane {} cut short", spec.name))?;
        planes.push(
            body.as_chunks::<2>()
                .0
                .iter()
                .map(|c| half::f16::from_bits(u16::from_le_bytes(*c)).to_f32())
                .collect(),
        );
        at += k * 2;
    }
    if at != bytes.len() {
        bail!(
            "{} has {} bytes past its planes",
            file.display(),
            bytes.len() - at
        );
    }
    Ok((header, planes))
}

/// Every measured photo under `out` has a record that reads back whole, on the grid its measurement used, with a
/// scene and a camera rendering that are numbers. Prints what it found; fails if any record is missing or bad.
pub fn verify(out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(out.join("images.jsonl")).context("no images.jsonl")?;
    let (mut ok, mut bytes, mut with_lens) = (0usize, 0u64, 0usize);
    let mut bad: Vec<String> = Vec::new();
    for line in text.lines() {
        let Ok(r) = serde_json::from_str::<crate::analyse::Record>(line) else {
            continue;
        };
        let file = path(out, &r.id);
        let check = || -> Result<u64> {
            let (h, planes) = read(&file)?;
            if h.id != r.id || [h.w, h.h] != r.grid {
                bail!(
                    "header says {} {}×{}, the measurement {} {:?}",
                    h.id,
                    h.w,
                    h.h,
                    r.id,
                    r.grid
                );
            }
            let finite = |k: usize| {
                planes[k].iter().filter(|v| v.is_finite()).count() as f64
                    / planes[k].len().max(1) as f64
            };
            if finite(0) < 0.999 {
                bail!("scene is {:.1} % numbers", finite(0) * 100.0);
            }
            if finite(3) < 0.8 {
                bail!("camera plane is {:.1} % numbers", finite(3) * 100.0);
            }
            Ok(std::fs::metadata(&file)?.len())
        };
        match check() {
            Ok(n) => {
                ok += 1;
                bytes += n;
                with_lens += usize::from(!r.lens.is_empty());
            }
            Err(e) => bad.push(format!("{} {}: {e:#}", r.id, r.rel)),
        }
    }
    println!(
        "verify: {ok} records good ({with_lens} with a lens profile), {:.1} GB, {:.2} MB each; {} bad",
        bytes as f64 / 1e9,
        bytes as f64 / 1e6 / ok.max(1) as f64,
        bad.len()
    );
    for b in bad.iter().take(20) {
        println!("  {b}");
    }
    if !bad.is_empty() {
        bail!("{} records missing or bad", bad.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_round_trips_and_long_tags_are_dropped() {
        let dir = std::env::temp_dir().join(format!("camfit-record-{}", std::process::id()));
        let mut tags = serde_json::json!({"Nikon:ContrastCurve": "base64:AAEC", "Nikon:PreviewImage": "x".repeat(MAX_TAG + 1)});
        trim_tags(&mut tags);
        assert_eq!(tags["Nikon:ContrastCurve"], "base64:AAEC");
        assert!(
            tags["Nikon:PreviewImage"]
                .as_str()
                .unwrap()
                .starts_with("(dropped")
        );
        let header = Header {
            version: 1,
            id: "abcdef0123456789".into(),
            rel: "2021/a.NEF".into(),
            w: 3,
            h: 2,
            planes: vec![
                Plane {
                    name: "scene".into(),
                    channels: 3,
                },
                Plane {
                    name: "clip".into(),
                    channels: 1,
                },
            ],
            flip: 0,
            turns: 0,
            shift: [0, 0],
            correlation: 1.0,
            distortion: 0.0,
            preview: [6, 4],
            space: "srgb".into(),
            sensor: [6, 4],
            camera: serde_json::Value::Null,
            lens: serde_json::Value::Null,
            tags,
        };
        let scene: Vec<f32> = (0..18).map(|i| i as f32 * 0.125 - 0.5).collect();
        let clip = vec![0.0, 0.25, 0.5, 0.75, 1.0, f32::NAN];
        write(&dir, &header, &[&scene, &clip]).unwrap();
        let (h, planes) = read(&path(&dir, &header.id)).unwrap();
        assert_eq!((h.w, h.h, h.planes.clone()), (3, 2, header.planes.clone()));
        assert_eq!(planes[0], scene);
        assert_eq!(planes[1][..5], clip[..5]);
        assert!(planes[1][5].is_nan());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
