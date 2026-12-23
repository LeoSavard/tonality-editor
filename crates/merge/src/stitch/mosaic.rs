// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A frame of a panorama's package as the merge reads it, and its develop: the sensor's mosaic from the DNG
//! Tonalité for iPhone writes (`MosaicDNG.read` in its `LinearDNG.swift`, Packages/TonaliteKit/Sources/Still), and
//! the develop of its `Picture.swift` (Sources/Stitch), written again. The phone reads these files with a few
//! lines of its own and not through a general RAW reader, and the merge takes exactly what those lines take: the
//! first SubIFD's uncompressed 16-bit mosaic, its black and white levels and its pattern; IFD0's ColorMatrix1,
//! AsShotNeutral, BaselineExposure and Orientation. So the same is read here, by the same rules, from TIFF 6.0 and
//! the DNG specification.
//!
//! The develop itself is the editor's ingest, handed in by whoever calls (the GPU's, in `tonality-engine`): this
//! crate has no GPU.

use super::picture::{Picture, code};
use rayon::prelude::*;
use std::path::Path;

/// The sensor's mosaic and what the frame's file says of it.
#[derive(Clone, Debug)]
pub struct Mosaic {
    pub width: usize,
    pub height: usize,
    /// The sensels, row-major from the top left.
    pub sensels: Vec<u16>,
    /// The colour of the 2 × 2 block's four sensels in reading order: 0 red, 1 green, 2 blue.
    pub pattern: Vec<u8>,
    pub black: f32,
    pub white: f32,
    /// White-balanced camera RGB → CIE XYZ (D65), row-major: the frame's own matrix.
    pub camera_to_xyz: [f32; 9],
    /// The camera's neutral in the file's RGB; (1, 1, 1) when the frame came white-balanced.
    pub as_shot_neutral: [f32; 3],
    /// Stops the camera would brighten a normal exposure by.
    pub baseline_exposure: f32,
    /// TIFF orientation, 1 for none.
    pub orientation: u16,
}

/// Rec. 2020 (D65) → CIE XYZ, as the phone has it, digit for digit.
#[allow(clippy::excessive_precision)]
pub const REC2020_TO_XYZ: [f32; 9] = [
    0.6369580, 0.1446169, 0.1688810, 0.2627002, 0.6779981, 0.0593017, 0.0000000, 0.0280727,
    1.0609851,
];

pub fn multiply(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            let mut v = 0.0f32;
            for k in 0..3 {
                v += a[r * 3 + k] * b[k * 3 + c];
            }
            out[r * 3 + c] = v;
        }
    }
    out
}

/// The inverse of a 3 × 3 matrix; the identity for one that has none.
pub fn inverse(m: &[f32; 9]) -> [f32; 9] {
    let [a, b, c, d, e, f, g, h, i] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    if !(det.abs() > 1e-12) {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }
    [
        e * i - f * h,
        c * h - b * i,
        b * f - c * e,
        f * g - d * i,
        a * i - c * g,
        c * d - a * f,
        d * h - e * g,
        b * g - a * h,
        a * e - b * d,
    ]
    .map(|v| v / det)
}

/// A little-endian TIFF's directories and their values.
struct Reader<'a> {
    data: &'a [u8],
}

/// A tag's type, count and the offset of its values.
#[derive(Clone, Copy)]
struct Entry {
    kind: usize,
    count: usize,
    at: usize,
}

impl Reader<'_> {
    fn u16(&self, at: usize) -> Result<usize, String> {
        match self.data.get(at..at + 2) {
            Some(b) => Ok(u16::from_le_bytes([b[0], b[1]]) as usize),
            None => Err("a value beyond the file".into()),
        }
    }

    fn u32(&self, at: usize) -> Result<usize, String> {
        Ok(self.u16(at)? | self.u16(at + 2)? << 16)
    }

    /// A directory's tags.
    fn directory(&self, at: usize) -> Result<Vec<(u16, Entry)>, String> {
        let n = self
            .u16(at)
            .map_err(|_| "a directory beyond the file".to_string())?;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let e = at + 2 + 12 * i;
            let (kind, count) = (self.u16(e + 2)?, self.u32(e + 4)?);
            let width = match kind {
                3 => 2,
                4 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            let at = if width * count <= 4 {
                e + 8
            } else {
                self.u32(e + 8)?
            };
            out.push((self.u16(e)? as u16, Entry { kind, count, at }));
        }
        Ok(out)
    }

    /// A tag's values as numbers (shorts, longs, bytes, rationals); none for a tag that is not there.
    fn numbers(&self, directory: &[(u16, Entry)], tag: u16) -> Result<Vec<f64>, String> {
        // The last of a tag written twice, as a dictionary filled in order keeps it.
        let Some((_, e)) = directory.iter().rev().find(|(t, _)| *t == tag) else {
            return Ok(vec![]);
        };
        if e.count > self.data.len() {
            return Err(format!("tag {tag} counts more values than the file holds"));
        }
        (0..e.count)
            .map(|i| {
                Ok(match e.kind {
                    1 | 7 => *self.data.get(e.at + i).ok_or("a value beyond the file")? as f64,
                    3 => self.u16(e.at + 2 * i)? as f64,
                    4 => self.u32(e.at + 4 * i)? as f64,
                    5 => self.u32(e.at + 8 * i)? as f64 / self.u32(e.at + 8 * i + 4)?.max(1) as f64,
                    10 => {
                        self.u32(e.at + 8 * i)? as u32 as i32 as f64
                            / (self.u32(e.at + 8 * i + 4)?.max(1) as u32 as i32) as f64
                    }
                    _ => 0.0,
                })
            })
            .collect()
    }
}

impl Mosaic {
    /// A mosaic DNG as the phone writes it: IFD0's colour tags and orientation, the first SubIFD's mosaic.
    pub fn read(path: &Path) -> Result<Mosaic, String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        Self::parse(&data)
    }

    pub fn parse(data: &[u8]) -> Result<Mosaic, String> {
        if !(data.len() >= 8 && data[0] == 0x49 && data[1] == 0x49) {
            return Err("not a little-endian TIFF".into());
        }
        let r = Reader { data };
        let ifd0 = r.directory(r.u32(4)?)?;
        let first = |d: &[(u16, Entry)], tag: u16| -> Result<Option<f64>, String> {
            Ok(r.numbers(d, tag)?.first().copied())
        };
        let Some(sub) = first(&ifd0, 330)? else {
            return Err("no SubIFD: not one of the phone's DNGs".into());
        };
        let m = r.directory(sub as usize)?;
        let (w, h) = (
            first(&m, 256)?.unwrap_or(0.0) as usize,
            first(&m, 257)?.unwrap_or(0.0) as usize,
        );
        let at = first(&m, 273)?.map(|v| v as usize);
        let plain = first(&m, 262)? == Some(32803.0)
            && first(&m, 258)? == Some(16.0)
            && first(&m, 259)? == Some(1.0);
        let bytes = w.checked_mul(h).and_then(|n| n.checked_mul(2));
        let (Some(at), Some(bytes), true) = (at, bytes, plain) else {
            return Err("not an uncompressed 16-bit mosaic".into());
        };
        let Some(raw) = at.checked_add(bytes).and_then(|end| data.get(at..end)) else {
            return Err("not an uncompressed 16-bit mosaic".into());
        };
        let sensels: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        let pattern: Vec<u8> = r.numbers(&m, 33422)?.iter().map(|v| *v as u8).collect();
        let colour: Vec<f32> = r.numbers(&ifd0, 50721)?.iter().map(|v| *v as f32).collect();
        let neutral: Vec<f32> = r.numbers(&ifd0, 50728)?.iter().map(|v| *v as f32).collect();
        Ok(Mosaic {
            width: w,
            height: h,
            sensels,
            pattern,
            black: first(&m, 50714)?.unwrap_or(0.0) as f32,
            white: first(&m, 50717)?.unwrap_or(65535.0) as f32,
            camera_to_xyz: match <[f32; 9]>::try_from(colour) {
                Ok(colour) => inverse(&colour),
                Err(_) => [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            },
            as_shot_neutral: <[f32; 3]>::try_from(neutral).unwrap_or([1.0, 1.0, 1.0]),
            baseline_exposure: first(&ifd0, 50730)?.unwrap_or(0.0) as f32,
            orientation: first(&ifd0, 274)?.unwrap_or(1.0) as u16,
        })
    }

    /// Where the mosaic's RGGB blocks begin, and the size of the whole blocks from there: what the ingest
    /// develops (its `phase`). `None` for a pattern that is no Bayer layout it knows.
    pub fn phase(&self) -> Option<(usize, usize, usize, usize)> {
        if self.pattern.len() != 4 {
            return None;
        }
        let colour = |y: usize, x: usize| -> u8 {
            let c = self.pattern[(y % 2) * 2 + x % 2];
            if c == 3 { 1 } else { c }
        };
        [(0, 0), (0, 1), (1, 0), (1, 1)]
            .into_iter()
            .find(|&(oy, ox)| {
                colour(oy, ox) == 0
                    && colour(oy, ox + 1) == 1
                    && colour(oy + 1, ox) == 1
                    && colour(oy + 1, ox + 1) == 2
            })
            .map(|(oy, ox)| {
                (
                    ox,
                    oy,
                    (self.width - ox) / 2 * 2,
                    (self.height - oy) / 2 * 2,
                )
            })
    }
}

/// The ingest's picture of a mosaic: camera-native linear RGB, 1 at the sensor's white, four values a pixel (the
/// fourth its clip coverage, unused here), as the ingest's half floats hold them. It begins at the mosaic's phase.
pub struct Linear {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<f32>,
}

/// A mosaic's ingest: `wb` the white balance multipliers (red, green, blue; green 1), `clip` the level of the
/// sensor's range above black its sensels count as clipped from. The editor's own (`tonality-engine`'s `Ingest`,
/// at that clip level), handed in by whoever has a GPU.
pub type Develop<'a> = dyn Fn(&Mosaic, [f32; 3], f32) -> Result<Linear, String> + Sync + 'a;

/// The level a panorama's frames are clipped from: the sensor's declared white less the ingest's margin, the same
/// for every frame (frames that each measured their own would rebuild different highlights, and no longer match).
pub const CLIP: f32 = 0.985;

/// The develop of a mosaic for merging: the ingest, then the frame's own matrix to XYZ and Rec. 2020; `scale`
/// multiplies it (the frame's exposure against the reference's). A mosaic the ingest has no phase for is developed
/// bilinearly, as the phone does; an ingest that fails is an error here (the phone falls back to the bilinear
/// develop there too: a server that cannot develop should say so, not hand back a softer picture).
pub fn develop(dng: &Mosaic, scale: f32, develop: &Develop) -> Result<Picture, String> {
    let (w, h) = (dng.width, dng.height);
    if dng.sensels.len() != w * h || w < 2 || h < 2 {
        return Err(format!(
            "{w} × {h} with {} sensels is no mosaic",
            dng.sensels.len()
        ));
    }
    let Some((ox, oy, pw, ph)) = dng.phase().filter(|p| p.2 > 0 && p.3 > 0) else {
        return Ok(bilinear(dng, scale));
    };
    // The camera's neutral as the ingest's multipliers, green 1 (a frame of the phone's comes balanced: 1, 1, 1).
    let neutral = dng.as_shot_neutral.map(|v| v.max(1e-6));
    let wb = [neutral[1] / neutral[0], 1.0, neutral[1] / neutral[2]];
    let linear = develop(dng, wb, CLIP)?;
    if !(linear.width == pw && linear.height == ph && linear.rgba.len() == pw * ph * 4) {
        return Err("the ingest's picture is not the mosaic's".into());
    }
    let m = multiply(&inverse(&REC2020_TO_XYZ), &dng.camera_to_xyz);
    let k = [scale / neutral[0], scale / neutral[1], scale / neutral[2]];
    let s = &linear.rgba[..];
    let mut out = vec![0u16; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, o)| {
        // The ingest's picture begins at the mosaic's phase (a sensel in for the main camera's BGGR): the sensels
        // outside it take the nearest pixel's colour.
        let sy = y.saturating_sub(oy).min(ph - 1);
        for x in 0..w {
            let i = (sy * pw + x.saturating_sub(ox).min(pw - 1)) * 4;
            let cam = [s[i] * k[0], s[i + 1] * k[1], s[i + 2] * k[2]];
            o[x * 3] = code(m[0] * cam[0] + m[1] * cam[1] + m[2] * cam[2]);
            o[x * 3 + 1] = code(m[3] * cam[0] + m[4] * cam[1] + m[5] * cam[2]);
            o[x * 3 + 2] = code(m[6] * cam[0] + m[7] * cam[1] + m[8] * cam[2]);
        }
    });
    Ok(Picture::new(w, h, out))
}

/// The bilinear develop of a mosaic: each sensel's two missing colours the mean of its neighbours of those
/// colours. Softer than the editor's develop; for a mosaic the ingest has no phase for.
fn bilinear(dng: &Mosaic, scale: f32) -> Picture {
    let (w, h) = (dng.width, dng.height);
    let m = multiply(&inverse(&REC2020_TO_XYZ), &dng.camera_to_xyz);
    let neutral = dng.as_shot_neutral;
    let k = scale / (dng.white - dng.black).max(1.0);
    let black = dng.black;
    let pattern: Vec<usize> = (0..4)
        .map(|i| dng.pattern.get(i).copied().unwrap_or(1).min(2) as usize)
        .collect();
    // For each of the four phases and each colour: the neighbours (dx, dy) of that colour in the 3 × 3 around.
    let mut near: Vec<Vec<Vec<(i64, i64)>>> = vec![vec![vec![]; 3]; 4];
    for (phase, near) in near.iter_mut().enumerate() {
        let (px, py) = ((phase % 2) as i64, (phase / 2) as i64);
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                let colour = pattern[(((py + dy + 2) % 2) * 2 + (px + dx + 2) % 2) as usize];
                near[colour].push((dx, dy));
            }
        }
        for own in near.iter_mut() {
            if own.contains(&(0, 0)) {
                *own = vec![(0, 0)];
            }
        }
    }
    let s = &dng.sensels[..];
    let mut out = vec![0u16; w * h * 3];
    out.par_chunks_mut(w * 3).enumerate().for_each(|(y, o)| {
        for x in 0..w {
            let phase = (y % 2) * 2 + x % 2;
            let mut cam = [0.0f32; 3];
            for (c, cam) in cam.iter_mut().enumerate() {
                let (mut sum, mut n) = (0.0f32, 0.0f32);
                for &(dx, dy) in &near[phase][c] {
                    let (xx, yy) = (x as i64 + dx, y as i64 + dy);
                    if !(xx >= 0 && yy >= 0 && xx < w as i64 && yy < h as i64) {
                        continue;
                    }
                    sum += s[yy as usize * w + xx as usize] as f32 - black;
                    n += 1.0;
                }
                *cam = if n > 0.0 {
                    sum / n * k / neutral[c].max(1e-6)
                } else {
                    0.0
                };
            }
            o[x * 3] = code(m[0] * cam[0] + m[1] * cam[1] + m[2] * cam[2]);
            o[x * 3 + 1] = code(m[3] * cam[0] + m[4] * cam[1] + m[5] * cam[2]);
            o[x * 3 + 2] = code(m[6] * cam[0] + m[7] * cam[1] + m[8] * cam[2]);
        }
    });
    Picture::new(w, h, out)
}
