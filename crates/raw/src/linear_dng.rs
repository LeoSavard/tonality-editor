// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! DNGs LibRaw can't open: linear (already demosaiced) images stored as JPEG XL tiles (DNG 1.7, compression
//! 52546). Lightroom writes its panorama merges this way since 2023 — six of the library's merges — and LibRaw
//! 0.22 reports them as unsupported. Decoded here with `jxl-oxide` (MIT OR Apache-2.0).
//!
//! The pixels are camera-native linear RGB, the same thing the RAW path hands the develop pass after its
//! demosaic, so they join the pipeline at that point and develop as a RAW does: white balance from
//! `AsShotNeutral`, colour from `ColorMatrix1/2`. Only what that needs is read from the TIFF structure; the
//! rest of the EXIF comes from ExifTool, as for any file LibRaw doesn't handle. A tone map the camera made for
//! the shot (`ProfileGainTableMap`, Apple's ProRAW: `gain_table_map`) is applied as the tiles are decoded.
//!
//! The same module reads what Tonalité writes itself (`dng_write`): linear RGB as 16- or 32-bit IEEE floats in
//! Deflate tiles with the floating-point predictor, the DNG specification's float layout. There white is 1.0
//! and a value above it is light, not clipping.
//!
//! A merge can be far larger than any GPU texture (a 23,474 × 13,049 panorama is 306 MP), so decoding takes a
//! size bound and averages tiles down into it as they are decoded: the whole image is never held at full size.
//! Its own pixels are read a rectangle at a time (`Reader::region`), only the tiles the rectangle touches read
//! from the file and decoded: what the editor's loupe and export draw a picture larger than a texture from.

use std::path::Path;

use tonality_color::camera::{Calibration, CameraColor, dng_xyz_to_camera};

use crate::{RawInfo, SensorKind, SourceKind};

#[derive(Debug, thiserror::Error)]
pub enum LinearDngError {
    #[error("not a JPEG XL linear DNG")]
    NotThisKind,
    #[error("DNG: {0}")]
    Malformed(String),
    #[error("JPEG XL tile: {0}")]
    Tile(String),
}

fn bad(s: impl Into<String>) -> LinearDngError {
    LinearDngError::Malformed(s.into())
}

/// A TIFF value, widened: integers and rationals both read as f64 lists (text is not needed here).
#[derive(Clone, Debug)]
struct Field {
    values: Vec<f64>,
    /// An ASCII field's text (`ProfileName`); empty for numbers.
    text: String,
    /// An UNDEFINED field's bytes, as stored (`ProfileGainTableMap`); its `values` are empty.
    bytes: Vec<u8>,
}

struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
    /// A field's values lay past the end of `d` and were left out: `d` is not the whole file, and what it holds
    /// is not all the directory says.
    missed: std::cell::Cell<bool>,
}

impl<'a> Tiff<'a> {
    fn u16(&self, o: usize) -> Option<u16> {
        let b: [u8; 2] = self.d.get(o..o + 2)?.try_into().ok()?;
        Some(if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    fn u32(&self, o: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(o..o + 4)?.try_into().ok()?;
        Some(if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    /// One IFD's tags, and the offset of the next IFD.
    fn ifd(&self, off: usize) -> Option<(std::collections::HashMap<u16, Field>, usize)> {
        let n = self.u16(off)? as usize;
        let mut tags = std::collections::HashMap::new();
        for i in 0..n.min(4096) {
            let e = off + 2 + 12 * i;
            let (tag, typ, count) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)? as usize);
            let size = match typ {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => continue,
            };
            let total = size * count;
            let at = if total <= 4 {
                e + 8
            } else {
                self.u32(e + 8)? as usize
            };
            if self.d.len() < at + total || count > 1 << 24 {
                self.missed.set(true);
                continue;
            }
            let value = |k: usize| -> f64 {
                let o = at + k * size;
                match typ {
                    1 | 7 => self.d[o] as f64,
                    6 => self.d[o] as i8 as f64,
                    3 => self.u16(o).unwrap_or(0) as f64,
                    8 => self.u16(o).unwrap_or(0) as i16 as f64,
                    4 | 13 => self.u32(o).unwrap_or(0) as f64,
                    9 => self.u32(o).unwrap_or(0) as i32 as f64,
                    5 => {
                        self.u32(o).unwrap_or(0) as f64 / self.u32(o + 4).unwrap_or(1).max(1) as f64
                    }
                    10 => {
                        self.u32(o).unwrap_or(0) as i32 as f64
                            / (self.u32(o + 4).unwrap_or(1) as i32).max(1) as f64
                    }
                    11 => f32::from_bits(self.u32(o).unwrap_or(0)) as f64,
                    _ => 0.0,
                }
            };
            let (values, text, bytes) = match typ {
                2 => {
                    let bytes = &self.d[at..at + total];
                    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                    (
                        Vec::new(),
                        String::from_utf8_lossy(&bytes[..end]).into_owned(),
                        Vec::new(),
                    )
                }
                7 => (Vec::new(), String::new(), self.d[at..at + total].to_vec()),
                _ => ((0..count).map(value).collect(), String::new(), Vec::new()),
            };
            tags.insert(
                tag,
                Field {
                    values,
                    text,
                    bytes,
                },
            );
        }
        Some((tags, self.u32(off + 2 + 12 * n)? as usize))
    }
}

type Tags = std::collections::HashMap<u16, Field>;

/// The DNG's first IFD (colour, orientation) and the IFD holding the full-resolution image.
struct Layout {
    ifd0: Tags,
    main: Tags,
    /// The file's byte order.
    le: bool,
    /// Every field's values were in the bytes read: nothing of the two directories is missing.
    whole: bool,
}

fn layout(d: &[u8]) -> Option<Layout> {
    let le = match d.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let t = Tiff {
        d,
        le,
        missed: Default::default(),
    };
    if t.u16(2)? != 42 {
        return None;
    }
    let (ifd0, _) = t.ifd(t.u32(4)? as usize)?;
    // Full resolution: NewSubfileType 0, in IFD0 itself or one of its SubIFDs (tag 330).
    let full = |tags: &Tags| {
        tags.get(&254)
            .and_then(|f| f.values.first())
            .copied()
            .unwrap_or(0.0)
            == 0.0
    };
    if full(&ifd0) && ifd0.contains_key(&324) {
        return Some(Layout {
            main: ifd0.clone(),
            ifd0,
            le,
            whole: !t.missed.get(),
        });
    }
    let subs: Vec<usize> = ifd0.get(&330)?.values.iter().map(|&v| v as usize).collect();
    let main = subs
        .into_iter()
        .filter_map(|o| t.ifd(o).map(|x| x.0))
        .find(full)?;
    Some(Layout {
        ifd0,
        main,
        le,
        whole: !t.missed.get(),
    })
}

/// The directories of the DNG at `path`, for reading its pixels: from the start of the file where they are
/// whole there (every DNG seen: the tiles are what is large), from the whole file otherwise, as a file is free
/// to keep a long table after its pixels.
fn layout_of(path: &Path) -> Result<Layout, LinearDngError> {
    const HEAD: usize = 1 << 20;
    let head = read_head(path, HEAD).map_err(|e| bad(e.to_string()))?;
    if head.len() < HEAD {
        return layout(&head).ok_or(LinearDngError::NotThisKind);
    }
    match layout(&head) {
        Some(l) if l.whole => Ok(l),
        _ => {
            let data = std::fs::read(path).map_err(|e| bad(e.to_string()))?;
            layout(&data).ok_or(LinearDngError::NotThisKind)
        }
    }
}

/// A stored code through the DNG's `LinearizationTable`, interpolated between entries and held at the ends.
/// An empty table is the identity: most linear DNGs store linear values and have none.
fn linearize(curve: &[f64], code: f64) -> f64 {
    if curve.len() < 2 {
        return code;
    }
    let x = code.clamp(0.0, (curve.len() - 1) as f64);
    let (i, f) = (x.floor() as usize, x.fract());
    let a = curve[i];
    a + (curve.get(i + 1).copied().unwrap_or(a) - a) * f
}

fn first(tags: &Tags, tag: u16) -> Option<f64> {
    tags.get(&tag)?.values.first().copied()
}

/// Linear RGB this module decodes: JPEG XL tiles (Lightroom's merges, Apple's ProRAW), or float samples in
/// Deflate tiles (Tonalité's own).
fn decodable(main: &Tags) -> bool {
    first(main, 262) == Some(34892.0)
        && match first(main, 259) {
            Some(52546.0) => true,
            Some(8.0) | Some(32946.0) => first(main, 339) == Some(3.0),
            _ => false,
        }
}

/// True for a DNG whose full-resolution image is linear RGB this module decodes (`decodable`).
pub fn is_supported(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        return false;
    }
    // The IFDs sit near the start in every DNG seen; the tile data is what's large.
    let Ok(head) = read_head(path, 1 << 20) else {
        return false;
    };
    layout(&head).is_some_and(|l| decodable(&l.main))
}

/// The crop a DNG's picture directory asks an editor to start with (`RawInfo::user_crop`), upright.
fn user_crop(l: &Layout) -> Option<crate::UserCrop> {
    // In the picture's own directory, as DNG says and both of Tonalité's writers do.
    l.main
        .get(&crate::dng_write::DEFAULT_USER_CROP)
        .and_then(|f| {
            crate::UserCrop::from_stored(&f.values, first(&l.ifd0, 274).unwrap_or(1.0) as i64)
        })
}

/// Whether the DNG at `path` is one this module decodes that asks an editor to start cropped
/// (`RawInfo::user_crop`: a merged panorama saying where its picture is whole). Read from the start of the file,
/// as `is_supported` reads it: for a route that has the file alone and must not open the photo to know (a
/// library's tile, which is someone else's thumbnail where the photo was never edited).
pub fn asks_for_a_crop(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        return false;
    }
    let Ok(head) = read_head(path, 1 << 20) else {
        return false;
    };
    layout(&head).is_some_and(|l| decodable(&l.main) && user_crop(&l).is_some())
}

fn read_head(path: &Path, n: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::with_capacity(n);
    std::fs::File::open(path)?
        .take(n as u64)
        .read_to_end(&mut buf)?;
    Ok(buf)
}

fn matrix(tags: &Tags, tag: u16) -> Option<[[f64; 3]; 3]> {
    let v = &tags.get(&tag)?.values;
    (v.len() >= 9).then(|| [[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]])
}

/// The camera profile a DNG (or a DCP file's) first IFD carries (`tonality_color::dcp`): its name, forward
/// matrices and hue/saturation tables, each with its calibration's temperature. `None` without any of them.
fn dcp_profile(ifd0: &Tags) -> Option<Box<tonality_color::dcp::Profile>> {
    use tonality_color::dcp::{HsvTable, Profile};
    let temperature = |tag: u16| {
        first(ifd0, tag)
            .and_then(|code| crate::illuminant_temperature(code as u16))
            .unwrap_or(6504.0)
    };
    let mut forward = vec![];
    for (m, i) in [(50964, 50778), (50965, 50779)] {
        if let Some(m) = matrix(ifd0, m) {
            forward.push((temperature(i), m));
        }
    }
    let table = |dims: u16, data: u16, encoding: u16| -> Option<HsvTable> {
        let d = &ifd0.get(&dims)?.values;
        let dims = match d.as_slice() {
            [h, s] => [*h as u32, *s as u32, 1],
            [h, s, v, ..] => [*h as u32, *s as u32, *v as u32],
            _ => return None,
        };
        let t = HsvTable {
            dims,
            data: ifd0.get(&data)?.values.iter().map(|&v| v as f32).collect(),
            srgb: first(ifd0, encoding) == Some(1.0),
        };
        t.is_valid().then_some(t)
    };
    let mut hue_sat = vec![];
    for (data, i) in [(50938, 50778), (50939, 50779)] {
        if let Some(t) = table(50937, data, 51107) {
            hue_sat.push((temperature(i), t));
        }
    }
    let look = table(50981, 50982, 51108);
    if forward.is_empty() && hue_sat.is_empty() && look.is_none() {
        return None;
    }
    Some(Box::new(Profile {
        name: ifd0
            .get(&50936)
            .map(|f| f.text.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Embedded profile".into()),
        forward,
        hue_sat,
        look,
    }))
}

/// The `BaselineExposure` (50730) a mosaic DNG made by Tonalité's phone app states, in stops: its IFD 0's
/// `Software` (305) begins `Tonalit` and the value is finite and within ±8. A photo of the phone's own camera then
/// opens at the gain it states, as the phone shows it, in the place of the stand-in `BASELINE_EV` (the owner,
/// 2026-12-25; PEER P-74). `None` for any other file: other makers' mosaics keep the stand-in.
pub fn stated_by_tonalite(path: &Path) -> Option<f64> {
    use std::io::Read;
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        return None;
    }
    // IFD 0 and its values sit at the head of the phone's files; the whole file is read only if they do not.
    let mut head = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(1 << 20)
        .read_to_end(&mut head)
        .ok()?;
    let read = |d: &[u8]| -> Option<(Option<f64>, bool)> {
        let le = match d.get(0..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let t = Tiff {
            d,
            le,
            missed: Default::default(),
        };
        if t.u16(2)? != 42 {
            return None;
        }
        let (ifd0, _) = t.ifd(t.u32(4)? as usize)?;
        let ours = ifd0
            .get(&305)
            .is_some_and(|f| f.text.starts_with("Tonalit"));
        let stated = first(&ifd0, 50730).filter(|v| v.is_finite() && v.abs() <= 8.0);
        Some((stated.filter(|_| ours), t.missed.get()))
    };
    match read(&head)? {
        (None, true) => read(&std::fs::read(path).ok()?)?.0,
        (stated, _) => stated,
    }
}

/// The camera profile in a DNG or a DCP file, read whole (a profile's tables can sit anywhere in it).
pub fn profile_in(path: &Path) -> Option<tonality_color::dcp::Profile> {
    let d = std::fs::read(path).ok()?;
    let le = match d.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let t = Tiff {
        d: &d,
        le,
        missed: Default::default(),
    };
    // 42 for a DNG; a DCP file is the same structure with "RC" (0x4352) in its place.
    if !matches!(t.u16(2)?, 42 | 0x4352) {
        return None;
    }
    let (ifd0, _) = t.ifd(t.u32(4)? as usize)?;
    dcp_profile(&ifd0).map(|b| *b)
}

/// The colour model a linear DNG declares: its calibrations and as-shot white. Each calibration is
/// `AnalogBalance · CameraCalibration · ColorMatrix` (`dng_xyz_to_camera`), which is what makes Apple's ProRAW
/// read right: it keeps its white balance in `AnalogBalance` and says 1 1 1 in `AsShotNeutral`.
fn color(ifd0: &Tags) -> CameraColor {
    let analog_balance = ifd0
        .get(&50727)
        .filter(|f| f.values.len() == 3)
        .map(|f| [f.values[0], f.values[1], f.values[2]]);
    let compose = |m: &[[f64; 3]; 3], cc: u16| {
        dng_xyz_to_camera(m, matrix(ifd0, cc).as_ref(), analog_balance)
    };
    let mut calibrations = Vec::new();
    for (m, cc, i) in [(50721, 50723, 50778), (50722, 50724, 50779)] {
        if let (Some(m), Some(t)) = (
            matrix(ifd0, m),
            first(ifd0, i).and_then(|code| crate::illuminant_temperature(code as u16)),
        ) {
            calibrations.push(Calibration {
                temperature_k: t,
                xyz_to_camera: compose(&m, cc),
            });
        }
    }
    if calibrations.is_empty()
        && let Some(m) = matrix(ifd0, 50721)
    {
        calibrations.push(Calibration {
            temperature_k: 6504.0,
            xyz_to_camera: compose(&m, 50723),
        });
    }
    let neutral = ifd0
        .get(&50728)
        .map(|f| f.values.clone())
        .filter(|v| v.len() == 3 && v.iter().all(|&x| x > 0.0));
    let as_shot_mul = neutral.map_or([1.0, 1.0, 1.0], |n| [n[1] / n[0], 1.0, n[1] / n[2]]);
    // `BaselineExposure` (50730), in stops: what the maker says a correct exposure sits at under the
    // rendering's middle grey. Where a file states it, it is data rather than the measured stand-in
    // `BASELINE_EV` holds for files that do not — Apple's ProRAW says 4.13, three stops more, and a photo
    // rendered without it is three stops dark.
    let baseline_exposure = first(ifd0, 50730).filter(|v| v.is_finite() && v.abs() <= 8.0);
    CameraColor {
        as_shot_mul,
        calibrations,
        baseline_exposure,
        profile: dcp_profile(ifd0),
    }
}

/// Metadata for the develop pass and the editor, shaped like the RAW path's. `exif` supplies what a TIFF walk
/// here doesn't: camera, exposure, capture time.
pub fn info(path: &Path, exif: &crate::decoded::Exif) -> Result<RawInfo, LinearDngError> {
    let head = read_head(path, 1 << 20).map_err(|e| bad(e.to_string()))?;
    let l = layout(&head).ok_or(LinearDngError::NotThisKind)?;
    let (w, h) = (
        first(&l.main, 256).unwrap_or(0.0) as u32,
        first(&l.main, 257).unwrap_or(0.0) as u32,
    );
    let flip = crate::decoded::flip_from_orientation(first(&l.ifd0, 274).unwrap_or(1.0) as i64);
    let rotated = flip & 4 != 0;
    Ok(RawInfo {
        make: exif.make.clone(),
        model: exif.model.clone(),
        lens: exif.lens.clone(),
        width: if rotated { h } else { w },
        height: if rotated { w } else { h },
        orientation_flip: flip,
        sensor: SensorKind::Other,
        iso: exif.iso,
        shutter_s: exif.shutter_s,
        aperture: exif.aperture,
        focal_length_mm: exif.focal_length_mm,
        captured_unix: exif.captured_unix,
        color: color(&l.ifd0),
        af_point: None,
        lens_profile: None,
        lens_identity: None,
        exposure_intent: None,
        source_kind: SourceKind::Raw,
        source_space: None,
        crop: None,
        camera_tone_map: camera_tone_map(&l, w as usize, h as usize).is_some(),
        user_crop: user_crop(&l),
    })
}

/// One Deflate tile of IEEE floats, `tw × th` pixels of `spp` samples at `bps` bits, undone through
/// `predictor` (1 none, 3 or 34894 floating point — TIFF Technical Note 3, which DNG adopts).
fn float_tile(
    bytes: &[u8],
    tw: usize,
    th: usize,
    spp: usize,
    bps: usize,
    predictor: f64,
) -> Result<Vec<f32>, LinearDngError> {
    use std::io::Read;
    let per = bps / 8;
    if !(per == 2 || per == 4) || spp == 0 {
        return Err(bad(format!("{bps}-bit float samples")));
    }
    let row_len = tw * spp * per;
    let mut raw = Vec::with_capacity(row_len * th);
    flate2::read::ZlibDecoder::new(bytes)
        .read_to_end(&mut raw)
        .map_err(|e| LinearDngError::Tile(e.to_string()))?;
    if raw.len() < row_len * th {
        return Err(LinearDngError::Tile("a short tile".into()));
    }
    let mut out = Vec::with_capacity(tw * th * spp);
    for row in raw.chunks_mut(row_len).take(th) {
        match predictor {
            1.0 => {}
            3.0 | 34894.0 => crate::dng_write::decode_float_row(row, tw * spp, per, spp),
            p => return Err(bad(format!("predictor {p}"))),
        }
        for s in row.chunks(per) {
            out.push(if per == 2 {
                half::f16::from_bits(u16::from_le_bytes([s[0], s[1]])).to_f32()
            } else {
                f32::from_le_bytes([s[0], s[1], s[2], s[3]])
            });
        }
    }
    Ok(out)
}

/// Linear camera RGB, alpha = 1 where a channel reached the white level. Unoriented.
pub struct Linear {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<f32>,
    /// The camera's own tone map (`ProfileGainTableMap`, Apple's ProRAW) was applied.
    pub camera_tone_map: bool,
}

/// The camera's own local tone map (`gain_table_map`), ready for this `w × h` image: from the raw IFD, where the
/// specification puts it, or IFD 0. Its input is read under the shot's white, after BaselineExposure (and
/// BaselineExposureOffset, which the specification adds to it); its positions over the ActiveArea.
fn camera_tone_map(l: &Layout, w: usize, h: usize) -> Option<crate::gain_table_map::Applier> {
    use crate::gain_table_map::{Applier, GainTableMap};
    let field = l.main.get(&52525).or_else(|| l.ifd0.get(&52525))?;
    let map = GainTableMap::parse(&field.bytes, l.le)?;
    let colour = color(&l.ifd0);
    let to_xyz = colour.camera_to_xyz_d50(colour.as_shot_xy());
    let ev = colour.baseline_exposure.unwrap_or(0.0)
        + first(&l.ifd0, 51109)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0);
    let area = match l.main.get(&50829).map(|f| f.values.as_slice()) {
        Some(&[top, left, bottom, right]) if bottom > top && right > left => {
            [left, top, right - left, bottom - top]
        }
        _ => [0.0, 0.0, w as f64, h as f64],
    };
    Some(Applier::new(map, &to_xyz, ev, area))
}

/// Decode the full-resolution image, averaged down by a whole factor so its long edge is at most
/// `max_edge`, with the camera's own tone map where the file carries one.
pub fn decode(path: &Path, max_edge: u32) -> Result<Linear, LinearDngError> {
    decode_with(path, max_edge, true)
}

/// `decode`, choosing whether a tone map the file carries is applied (`tonality-dev linear-dng`'s A/B).
pub fn decode_with(
    path: &Path,
    max_edge: u32,
    camera_tone_map: bool,
) -> Result<Linear, LinearDngError> {
    Reader::open(path, camera_tone_map)?.averaged(max_edge)
}

/// A linear DNG open to be read a part at a time: its directories read once, its tiles found in the file and
/// decoded as they are asked for. The whole picture averaged down (`averaged`, what `decode` gives), or a
/// rectangle of it at its own size (`region`): how the editor shows and exports the true pixels of a picture
/// larger than a graphics card's texture, which is never held whole at full size.
pub struct Reader {
    path: std::path::PathBuf,
    /// The picture's width and height, and a tile's.
    size: [usize; 2],
    tile: [usize; 2],
    /// Tiles across and down.
    across: usize,
    down: usize,
    /// Where each tile's bytes are in the file, and how many.
    offsets: Vec<u64>,
    counts: Vec<u64>,
    float: bool,
    /// Where a float file says its response stopped being linear (`LinearResponseLimit`).
    limit: Option<f64>,
    black: f64,
    range: f64,
    bps: usize,
    predictor: f64,
    spp: usize,
    /// `LinearizationTable`, empty where the stored codes are linear already.
    curve: Vec<f64>,
    tone_map: Option<crate::gain_table_map::Applier>,
}

impl Reader {
    /// The DNG at `path`, with the camera's own tone map where the file carries one and `camera_tone_map` asks.
    pub fn open(path: &Path, camera_tone_map: bool) -> Result<Self, LinearDngError> {
        let l = layout_of(path)?;
        let m = &l.main;
        if !decodable(m) {
            return Err(LinearDngError::NotThisKind);
        }
        let float = first(m, 339) == Some(3.0);
        // Where a float file says its response stopped being linear (`LinearResponseLimit`, in IFD 0), samples
        // at that level are clipped, as an integer file's are at its top; without it every float value is light.
        let limit = first(&l.ifd0, 50734).or_else(|| first(m, 50734));
        let (w, h) = (
            first(m, 256).ok_or_else(|| bad("no width"))? as usize,
            first(m, 257).ok_or_else(|| bad("no height"))? as usize,
        );
        let (tw, th) = (
            first(m, 322).ok_or_else(|| bad("not tiled"))? as usize,
            first(m, 323).ok_or_else(|| bad("not tiled"))? as usize,
        );
        if w == 0 || h == 0 || tw == 0 || th == 0 {
            return Err(bad("an image without pixels"));
        }
        let offsets = &m.get(&324).ok_or_else(|| bad("no tile offsets"))?.values;
        let counts = &m.get(&325).ok_or_else(|| bad("no tile sizes"))?.values;
        let (across, down) = (w.div_ceil(tw), h.div_ceil(th));
        if offsets.len() < across * down || counts.len() < across * down {
            return Err(bad("tile table shorter than the image"));
        }
        let black = first(m, 50714).unwrap_or(0.0);
        // The specification's defaults: 1.0 for floating-point samples, the full integer range otherwise.
        let white = first(m, 50717).unwrap_or(if float { 1.0 } else { 65535.0 });
        let range = if float {
            (white - black).max(1e-9)
        } else {
            (white - black).max(1.0)
        };
        // `LinearizationTable` (DNG 50712): where it is present the stored codes are *indices* into it rather
        // than linear values, and black, white and the table's own output all speak the same units. Apple's
        // ProRAW companded 10-bit codes through a 1,024-entry table reaching 65535; read as linear they are both
        // six stops dark and the wrong shape, the curve's midpoint being 8,600 rather than 32,768.
        let curve = m.get(&50712).map(|f| f.values.clone()).unwrap_or_default();
        let tone_map = camera_tone_map
            .then(|| self::camera_tone_map(&l, w, h))
            .flatten();
        Ok(Self {
            path: path.to_path_buf(),
            size: [w, h],
            tile: [tw, th],
            across,
            down,
            offsets: offsets.iter().map(|&v| v as u64).collect(),
            counts: counts.iter().map(|&v| v as u64).collect(),
            float,
            limit,
            black,
            range,
            bps: first(m, 258).unwrap_or(16.0) as usize,
            predictor: first(m, 317).unwrap_or(1.0),
            spp: first(m, 277).unwrap_or(3.0) as usize,
            curve,
            tone_map,
        })
    }

    /// The picture's width and height, unoriented.
    pub fn size(&self) -> [u32; 2] {
        [self.size[0] as u32, self.size[1] as u32]
    }

    /// The camera's own tone map is applied to what is read.
    pub fn camera_tone_map(&self) -> bool {
        self.tone_map.is_some()
    }

    fn file(&self) -> Result<std::fs::File, LinearDngError> {
        std::fs::File::open(&self.path).map_err(|e| bad(e.to_string()))
    }

    /// Tile `i`'s bytes as the file stores them.
    fn stored(&self, file: &mut std::fs::File, i: usize) -> Result<Vec<u8>, LinearDngError> {
        use std::io::{Read, Seek, SeekFrom};
        let mut bytes = vec![0u8; self.counts[i] as usize];
        file.seek(SeekFrom::Start(self.offsets[i]))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(|_| bad("tile past the end of the file"))?;
        Ok(bytes)
    }

    /// One tile decoded: its rendered width, height, channel count, samples, and the full-scale value its samples
    /// are normalized against — the *stream's* bit depth, which is not always the DNG's `BitsPerSample`.
    fn samples(
        &self,
        bytes: &[u8],
    ) -> Result<(usize, usize, usize, Vec<f32>, f64), LinearDngError> {
        let [tw, th] = self.tile;
        if self.float {
            return float_tile(bytes, tw, th, self.spp, self.bps, self.predictor)
                .map(|buf| (tw, th, self.spp, buf, 1.0));
        }
        let mut img = jxl_oxide::JxlImage::builder()
            .read(std::io::Cursor::new(bytes))
            .map_err(|e| LinearDngError::Tile(e.to_string()))?;
        // Lightroom tags each tile as BT.2100 primaries with the sRGB transfer curve so JPEG XL's perceptual
        // coding spends its bits sensibly; the samples themselves are the DNG's linear values. Rendering in that
        // same encoding with a linear transfer hands them back unchanged in colour — the default render
        // returned them gamma-encoded, which developed as a flat, magenta picture.
        if let jxl_oxide::color::ColourEncoding::Enum(e) =
            &img.image_header().metadata.colour_encoding
        {
            let mut linear = e.clone();
            linear.tf = jxl_oxide::color::TransferFunction::Linear;
            img.request_color_encoding(linear);
        }
        let render = img
            .render_frame(0)
            .map_err(|e| LinearDngError::Tile(e.to_string()))?;
        let fb = render.image_all_channels();
        if fb.channels() < 3 {
            return Err(LinearDngError::Tile(format!("{} channels", fb.channels())));
        }
        // jxl-oxide hands samples back as 0…1 over the stream's own range. Apple's ProRAW stores 10-bit
        // codes in a 16-bit JPEG XL stream, so `BitsPerSample` (10) is the range the *codes* occupy and the
        // stream's (16) is what they were divided by; using the DNG's would read every sample 64× too small.
        // Lightroom's panoramas are 16-bit both ways, which is why this only showed up on a phone.
        let scale = match img.image_header().metadata.bit_depth {
            jxl_oxide::image::BitDepth::IntegerSample { bits_per_sample } => {
                ((1u64 << bits_per_sample.min(32)) - 1) as f64
            }
            _ => 1.0,
        };
        Ok((
            fb.width(),
            fb.height(),
            fb.channels(),
            fb.buf().to_vec(),
            scale,
        ))
    }

    /// Tile `i` made linear from its stored `bytes`: each of its pixels inside the image as camera RGB (white = 1,
    /// the camera's tone map applied where there is one, at the pixel's own place in the picture) and its clip
    /// flag, `cols × rows` of them, a row per task: Apple's tiles are 1,728 pixels square, four to a row of the
    /// image, and a row of tiles alone kept four of twelve cores busy.
    fn pixels(
        &self,
        i: usize,
        bytes: &[u8],
    ) -> Result<(usize, usize, Vec<[f32; 4]>), LinearDngError> {
        use rayon::prelude::*;
        let ([w, h], [tw, th]) = (self.size, self.tile);
        let (fw, fh, ch, buf, scale) = self.samples(bytes)?;
        let (x0, y0) = ((i % self.across) * tw, (i / self.across) * th);
        let (cols, rows) = (fw.min(tw).min(w - x0), fh.min(th).min(h - y0));
        let (curve, black, range) = (self.curve.as_slice(), self.black, self.range);
        let mut out = vec![[0f32; 4]; cols * rows];
        out.par_chunks_mut(cols.max(1))
            .enumerate()
            .for_each(|(y, row)| {
                for (x, px) in row.iter_mut().enumerate() {
                    let s = &buf[(y * fw + x) * ch..(y * fw + x) * ch + 3];
                    let mut v = [s[0], s[1], s[2]]
                        .map(|v| ((linearize(curve, v as f64 * scale) - black) / range) as f32);
                    // An integer file's top is clipping; a float file's is wherever it says its response
                    // stopped being linear, and nowhere if it says nothing. Read before the tone map, which
                    // moves the values but not what the sensor recorded.
                    let clip = match (self.float, self.limit) {
                        (false, _) => v.iter().any(|&c| c >= 0.99),
                        (true, Some(l)) => v.iter().any(|&c| c as f64 >= 0.99 * l),
                        (true, None) => false,
                    } as u8 as f32;
                    v = v.map(|c| c.max(0.0));
                    if let Some(t) = &self.tone_map {
                        t.apply(x0 + x, y0 + y, &mut v);
                    }
                    *px = [v[0], v[1], v[2], clip];
                }
            });
        Ok((cols, rows, out))
    }

    /// The tiles `tiles` names, each made linear (`pixels`): their bytes read one after the other, decoded
    /// together.
    #[allow(clippy::type_complexity)]
    fn decoded(
        &self,
        file: &mut std::fs::File,
        tiles: &[usize],
    ) -> Result<Vec<(usize, usize, Vec<[f32; 4]>)>, LinearDngError> {
        use rayon::prelude::*;
        let stored: Vec<Vec<u8>> = tiles
            .iter()
            .map(|&i| self.stored(file, i))
            .collect::<Result<_, _>>()?;
        tiles
            .par_iter()
            .zip(&stored)
            .map(|(&i, bytes)| self.pixels(i, bytes))
            .collect()
    }

    /// The whole picture, averaged down by a whole factor so its long edge is at most `max_edge`. A row of tiles
    /// at a time is read and decoded, then folded into the smaller image in order; the tone map is applied to
    /// each pixel at full resolution, before that averaging, as the specification places it. Memory stays at one
    /// row of full-resolution tiles: neither the file nor the picture is held whole at full size.
    pub fn averaged(&self, max_edge: u32) -> Result<Linear, LinearDngError> {
        let ([w, h], [tw, th]) = (self.size, self.tile);
        let factor = w.max(h).div_ceil(max_edge.max(1) as usize).max(1);
        let (ow, oh) = (w.div_ceil(factor), h.div_ceil(factor));
        let mut sum = vec![0f32; ow * oh * 4];
        let mut n = vec![0u32; ow * oh];
        let mut file = self.file()?;
        for ty in 0..self.down {
            let tiles: Vec<usize> = (0..self.across).map(|tx| ty * self.across + tx).collect();
            let row = self.decoded(&mut file, &tiles)?;
            for (tx, (cols, rows, px)) in row.into_iter().enumerate() {
                for y in 0..rows {
                    let gy = ty * th + y;
                    for x in 0..cols {
                        let gx = tx * tw + x;
                        let d = (gy / factor) * ow + gx / factor;
                        for (k, c) in px[y * cols + x].iter().enumerate() {
                            sum[d * 4 + k] += c;
                        }
                        n[d] += 1;
                    }
                }
            }
        }
        for (p, &k) in sum.chunks_mut(4).zip(&n) {
            if k > 0 {
                p.iter_mut().for_each(|v| *v /= k as f32);
            }
        }
        Ok(Linear {
            width: ow as u32,
            height: oh as u32,
            rgba: sum,
            camera_tone_map: self.tone_map.is_some(),
        })
    }

    /// The `w × h` pixels from `(x, y)` at the picture's own size, unoriented: RGBA as `averaged` gives them
    /// (alpha the clip flag), row by row. Only the tiles the rectangle touches are read from the file and decoded.
    /// An error for a rectangle that is empty or not inside the picture.
    pub fn region(&self, x: u32, y: u32, w: u32, h: u32) -> Result<Vec<f32>, LinearDngError> {
        let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
        let ([iw, ih], [tw, th]) = (self.size, self.tile);
        if w == 0 || h == 0 || x + w > iw || y + h > ih {
            return Err(bad(format!(
                "a region of {w} × {h} at {x}, {y} is not inside a picture of {iw} × {ih}"
            )));
        }
        let (tx0, tx1) = (x / tw, (x + w - 1) / tw);
        let (ty0, ty1) = (y / th, (y + h - 1) / th);
        let mut out = vec![0f32; w * h * 4];
        let mut file = self.file()?;
        // A row of tiles at a time, as `averaged` reads them.
        for ty in ty0..=ty1 {
            let tiles: Vec<usize> = (tx0..=tx1).map(|tx| ty * self.across + tx).collect();
            for (k, (cols, rows, px)) in self.decoded(&mut file, &tiles)?.into_iter().enumerate() {
                let (ox, oy) = ((tx0 + k) * tw, ty * th);
                // The part of this tile inside the rectangle, in the picture's pixels.
                let (ax, bx) = (ox.max(x), (ox + cols).min(x + w));
                let (ay, by) = (oy.max(y), (oy + rows).min(y + h));
                if ax >= bx {
                    continue;
                }
                for gy in ay..by {
                    let from = &px[(gy - oy) * cols + (ax - ox)..(gy - oy) * cols + (bx - ox)];
                    let to = ((gy - y) * w + (ax - x)) * 4;
                    out[to..to + (bx - ax) * 4].copy_from_slice(from.as_flattened());
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Most linear DNGs store linear values and carry no table; those must pass through untouched, which is
    /// what keeps Lightroom's panoramas rendering exactly as they did.
    #[test]
    fn without_a_table_a_code_is_already_linear() {
        for code in [0.0, 1.0, 611.4, 65535.0] {
            assert_eq!(linearize(&[], code), code);
            assert_eq!(
                linearize(&[7.0], code),
                code,
                "a one-entry table is no table"
            );
        }
    }

    /// Apple's ProRAW shape: 10-bit codes companded through a table that reaches 65535, whose midpoint is far
    /// below half scale. Reading such a code as linear is both six stops dark and the wrong curve.
    #[test]
    fn a_companded_table_maps_codes_to_linear_values() {
        // A square law over 1,024 entries, as Apple's roughly is: table[512] = 16,383, not 32,768.
        let curve: Vec<f64> = (0..1024)
            .map(|i| (i as f64 / 1023.0).powi(2) * 65535.0)
            .collect();
        assert_eq!(linearize(&curve, 0.0), 0.0);
        assert!((linearize(&curve, 1023.0) - 65535.0).abs() < 1e-6);
        let mid = linearize(&curve, 512.0);
        assert!((mid - 16_415.0).abs() < 2.0, "midpoint {mid}");
        // Between entries, and held at the ends rather than running off them.
        let half = linearize(&curve, 511.5);
        assert!(
            half > linearize(&curve, 511.0) && half < mid,
            "interpolates: {half}"
        );
        assert_eq!(linearize(&curve, 5000.0), 65535.0, "clamped at the top");
        assert_eq!(linearize(&curve, -3.0), 0.0, "clamped at the bottom");
    }

    /// A picture Tonalité wrote, 601 × 333: three tiles across and two down, the last of each partial.
    fn written(dir: &Path) -> (std::path::PathBuf, u32, u32) {
        let path = dir.join("picture.dng");
        let (w, h) = (601u32, 333u32);
        let rgb: Vec<f32> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let v = 0.002 * 1.04f32.powi(((x * 7 + y * 13) % 180) as i32);
                [v, 0.4 * v + 0.001 * y as f32, 1.5 * v]
            })
            .collect();
        let color = tonality_color::camera::SourceSpace::Srgb.camera_color();
        crate::dng_write::write(
            &path,
            w,
            h,
            &rgb,
            &crate::dng_write::DngMeta {
                make: "Test",
                model: "Reader",
                software: "test",
                color: &color,
                orientation: 1,
                noise: None,
                linear_response_limit: Some(1.0),
            },
        )
        .unwrap();
        (path, w, h)
    }

    /// A rectangle read at the picture's own size is that part of the whole decode, value for value: inside one
    /// tile, across tiles, to the picture's last row and column, and the whole. One outside the picture is an
    /// error, not a guess.
    #[test]
    fn a_region_is_that_part_of_the_whole_picture() {
        let dir = tempfile::tempdir().unwrap();
        let (path, w, h) = written(dir.path());
        let whole = decode(&path, u32::MAX).unwrap();
        assert_eq!((whole.width, whole.height), (w, h));
        assert!(
            whole.rgba.chunks(4).any(|p| p[3] > 0.0),
            "some of it clipped"
        );
        let reader = Reader::open(&path, true).unwrap();
        assert_eq!(reader.size(), [w, h]);
        assert!(!reader.camera_tone_map());
        for (x, y, rw, rh) in [
            (10, 20, 100, 50),
            (200, 200, 150, 100),
            (255, 255, 2, 2),
            (500, 300, 101, 33),
            (0, 0, w, h),
            (600, 332, 1, 1),
        ] {
            let part = reader.region(x, y, rw, rh).unwrap();
            assert_eq!(part.len(), (rw * rh * 4) as usize);
            for row in 0..rh {
                let at = (((y + row) * w + x) * 4) as usize;
                assert_eq!(
                    part[(row * rw * 4) as usize..((row + 1) * rw * 4) as usize],
                    whole.rgba[at..at + (rw * 4) as usize],
                    "row {row} of {rw} × {rh} at {x}, {y}"
                );
            }
        }
        for (x, y, rw, rh) in [
            (0, 0, 0, 10),
            (590, 0, 12, 10),
            (0, 330, 10, 4),
            (601, 0, 1, 1),
        ] {
            assert!(
                reader.region(x, y, rw, rh).is_err(),
                "{rw} × {rh} at {x}, {y}"
            );
        }
    }

    /// Averaged down, the picture is each block's mean, the last blocks those of what is left: as it was when
    /// the file was read whole.
    #[test]
    fn the_whole_averaged_down_is_each_blocks_mean() {
        let dir = tempfile::tempdir().unwrap();
        let (path, w, h) = written(dir.path());
        let whole = decode(&path, u32::MAX).unwrap();
        let small = Reader::open(&path, true).unwrap().averaged(200).unwrap();
        // 601 over 200 is a factor of 4: 151 × 84.
        assert_eq!((small.width, small.height), (151, 84));
        for (bx, by) in [(0u32, 0u32), (77, 40), (150, 83)] {
            let mut sum = [0f64; 4];
            let mut n = 0.0;
            for y in by * 4..(by * 4 + 4).min(h) {
                for x in bx * 4..(bx * 4 + 4).min(w) {
                    let at = ((y * w + x) * 4) as usize;
                    for k in 0..4 {
                        sum[k] += whole.rgba[at + k] as f64;
                    }
                    n += 1.0;
                }
            }
            let at = ((by * small.width + bx) * 4) as usize;
            for k in 0..4 {
                let (got, want) = (small.rgba[at + k] as f64, sum[k] / n);
                assert!(
                    (got - want).abs() <= 1e-5 * want.abs().max(1.0),
                    "{got} for {want}"
                );
            }
        }
    }

    /// Read from its first bytes alone, a directory whose table lies further on says so (`Layout::whole`), and
    /// the file is then read whole for it (`layout_of`): a table left out silently would be a picture not read.
    #[test]
    fn a_directory_cut_short_is_known_to_be() {
        let dir = tempfile::tempdir().unwrap();
        let (path, _, _) = written(dir.path());
        let data = std::fs::read(&path).unwrap();
        assert!(layout(&data).unwrap().whole);
        // The first directory's fields, then their longer values: cut among those, the directory reads (once the
        // tiles' table is in) and says that it is not whole.
        let fields = u16::from_le_bytes([data[8], data[9]]) as usize;
        let values = 8 + 2 + fields * 12 + 4;
        let mut short = 0;
        for cut in (values..data.len()).step_by(2) {
            match layout(&data[..cut]) {
                Some(l) if l.whole => break,
                Some(_) => short += 1,
                None => {}
            }
        }
        assert!(
            short > 0,
            "values past the end were left out, and it was known"
        );
        assert!(layout_of(&path).unwrap().whole);
    }

    /// A little-endian DNG skeleton: IFD0 with colour tags and one SubIFD with a JPEG XL linear image.
    #[test]
    fn finds_the_full_resolution_image_and_its_colour() {
        let mut d = Vec::new();
        d.extend(b"II");
        d.extend(42u16.to_le_bytes());
        d.extend(8u32.to_le_bytes());
        // IFD0 at 8: NewSubfileType 1, Orientation 6, SubIFDs → 200, AsShotNeutral → 300, CalibrationIlluminant1 21, ColorMatrix1 → 330.
        let entries: Vec<(u16, u16, u32, u32)> = vec![
            (254, 4, 1, 1),
            (274, 3, 1, 6),
            (330, 4, 1, 200),
            (50721, 10, 9, 330),
            (50728, 5, 3, 300),
            (50778, 3, 1, 21),
        ];
        d.extend((entries.len() as u16).to_le_bytes());
        for (tag, typ, count, value) in &entries {
            d.extend(tag.to_le_bytes());
            d.extend(typ.to_le_bytes());
            d.extend(count.to_le_bytes());
            d.extend(value.to_le_bytes());
        }
        d.extend(0u32.to_le_bytes());
        d.resize(200, 0);
        // SubIFD at 200: NewSubfileType 0, 1000 × 500, compression 52546, photometric 34892.
        let sub: Vec<(u16, u16, u32, u32)> = vec![
            (254, 4, 1, 0),
            (256, 4, 1, 1000),
            (257, 4, 1, 500),
            (259, 4, 1, 52546),
            (262, 4, 1, 34892),
        ];
        d.extend((sub.len() as u16).to_le_bytes());
        for (tag, typ, count, value) in &sub {
            d.extend(tag.to_le_bytes());
            d.extend(typ.to_le_bytes());
            d.extend(count.to_le_bytes());
            d.extend(value.to_le_bytes());
        }
        d.extend(0u32.to_le_bytes());
        d.resize(300, 0);
        for (num, den) in [(532225u32, 1000000u32), (1, 1), (778116, 1000000)] {
            d.extend(num.to_le_bytes());
            d.extend(den.to_le_bytes());
        }
        d.resize(330, 0);
        for v in [9336i32, -3405, 14, -7321, 14779, 2764, -914, 1171, 8248] {
            d.extend(v.to_le_bytes());
            d.extend(10000i32.to_le_bytes());
        }
        let l = layout(&d).expect("layout");
        assert_eq!(first(&l.main, 256), Some(1000.0));
        assert_eq!(first(&l.main, 259), Some(52546.0));
        let c = color(&l.ifd0);
        assert!(
            (c.as_shot_mul[0] - 1.0 / 0.532225).abs() < 1e-6
                && (c.as_shot_mul[2] - 1.0 / 0.778116).abs() < 1e-6,
            "{:?} from {:?}",
            c.as_shot_mul,
            l.ifd0.get(&50728)
        );
        assert_eq!(c.calibrations.len(), 1);
        assert_eq!(c.calibrations[0].temperature_k, 6504.0);
        assert!((c.calibrations[0].xyz_to_camera[1][1] - 1.4779).abs() < 1e-9);
        assert_eq!(
            crate::decoded::flip_from_orientation(first(&l.ifd0, 274).unwrap() as i64),
            6
        );
    }
}
