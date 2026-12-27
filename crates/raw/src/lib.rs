// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Safe wrapper over LibRaw (through `tonality-libraw-sys`).

use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString, c_char};
use std::path::Path;
pub(crate) use tonality_color::camera::illuminant_temperature;
use tonality_color::camera::{CameraColor, LibrawColor};
use tonality_libraw_sys as sys;

pub mod af;
pub mod decoded;
pub mod dng_write;
pub mod formats;
pub mod gain_table_map;
pub mod gainmap;
pub mod intent;
pub mod lens;
pub mod lensfun;
/// Where a sensor channel saturates: in `tonality-color` so the GPU ingest can ask it too.
pub use tonality_color::levels;
pub mod linear_dng;
pub mod readings;
pub use af::AfPoint;
pub use decoded::SourceSpace;
pub use tonality_color::SourceKind;

#[derive(Debug, thiserror::Error)]
#[error("LibRaw: {0}")]
pub struct RawError(pub String);

fn check(code: i32) -> Result<(), RawError> {
    if code == 0 {
        Ok(())
    } else {
        Err(RawError(
            unsafe { CStr::from_ptr(sys::sc_strerror(code)) }
                .to_string_lossy()
                .into_owned(),
        ))
    }
}

fn text(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawInfo {
    pub make: String,
    pub model: String,
    pub lens: String,
    /// Visible sensor size after orientation.
    pub width: u32,
    pub height: u32,
    pub orientation_flip: i32,
    pub sensor: SensorKind,
    pub iso: f32,
    pub shutter_s: f32,
    pub aperture: f32,
    pub focal_length_mm: f32,
    pub captured_unix: i64,
    pub color: CameraColor,
    /// Set separately by `read_extras`, which needs the file path for ExifTool; `None` until then.
    #[serde(default)]
    pub af_point: Option<AfPoint>,
    /// The lens correction the file carries itself (DNG opcodes, the maker's tables), from `read_extras`.
    #[serde(default)]
    pub lens_profile: Option<tonality_color::lens::LensProfile>,
    /// What ExifTool identifies the lens as, from `read_extras`: the key into lensfun.
    #[serde(default)]
    pub lens_identity: Option<lens::LensIdentity>,
    /// Scene-referred sensor data or an already-developed picture: decides how the develop pass renders it
    /// (`tonality_color::SourceKind`) and which controls the editor offers. Distinct from `SensorKind`, which
    /// also says `Other` for real RAW files with no colour-filter mosaic.
    #[serde(default)]
    pub source_kind: SourceKind,
    /// The primaries a developed file's pixels are in, so decoding it again needs no second EXIF read.
    /// `None` for RAW, and in metadata cached before this field existed.
    #[serde(default)]
    pub source_space: Option<SourceSpace>,
    /// How much the camera brightened its own picture over the exposure it gave the sensor, in stops, where the
    /// file says (`intent`: Fujifilm's DR200 and DR400, 1 and 2). A photo never edited starts at this exposure.
    /// From `read_extras`; `None` otherwise, and in metadata cached before it existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure_intent: Option<f64>,
    /// Where the picture sits in the sensor's visible area: a DNG's `DefaultCrop`. `width` and `height` are
    /// already its size; this says where it is, for what the file states in the uncropped frame (a DNG's lens
    /// opcodes). `None` for every other file, and for a DNG whose crop is the whole area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// The file carries its own local tone map (`ProfileGainTableMap`: Apple's ProRAW), which an edit turns on or
    /// off (`EditParams::camera_tone_map`). False, and left out, for every other file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub camera_tone_map: bool,
    /// The crop the file asks an editor to start with: a DNG's `DefaultUserCrop`, which a merged panorama's file
    /// says where its picture is whole (the phone's merge keeps the parts no frame saw around it). A photo never
    /// edited opens cropped to it, and the crop tool's Reset shows the rest (the owner, 2026-12-23: a crop that
    /// can be undone). Read from the linear DNGs this reads itself; `None`, and left out, for every other file
    /// and where the file asks for all of its picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_crop: Option<UserCrop>,
}

/// A crop a file asks for, as shares of the upright picture's width and height: what an edit's crop holds
/// (`tonality_color::geometry::Crop`) where nothing else of its geometry is set.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UserCrop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl UserCrop {
    /// From DNG's `DefaultUserCrop` (top, left, bottom, right as shares of the picture as stored), turned as
    /// TIFF's `orientation` (1 to 8) turns the picture. `None` unless it is four shares in order within the
    /// picture and less than all of it.
    pub fn from_stored(v: &[f64], orientation: i64) -> Option<Self> {
        let &[t, l, b, r] = v else { return None };
        let inside =
            v.iter().all(|x| x.is_finite()) && t >= 0.0 && l >= 0.0 && b <= 1.0 && r <= 1.0;
        if !inside || !(t < b && l < r) || (t == 0.0 && l == 0.0 && b == 1.0 && r == 1.0) {
            return None;
        }
        let (left, top, right, bottom) = match orientation {
            2 => (1.0 - r, t, 1.0 - l, b),
            3 => (1.0 - r, 1.0 - b, 1.0 - l, 1.0 - t),
            4 => (l, 1.0 - b, r, 1.0 - t),
            5 => (t, l, b, r),
            6 => (1.0 - b, l, 1.0 - t, r),
            7 => (1.0 - b, 1.0 - r, 1.0 - t, 1.0 - l),
            8 => (t, 1.0 - r, b, 1.0 - l),
            _ => (l, t, r, b),
        };
        Some(Self {
            left,
            top,
            right,
            bottom,
        })
    }
}

/// A DNG's `DefaultCrop`: the rectangle of the visible sensor area that is the picture, before orientation. The
/// margin around it is there for the demosaic, which needs neighbours at the edge (the specification's own
/// reason), so the crop is applied to the demosaiced image, never to the mosaic.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// The visible area it is taken from (the DNG's active area), before orientation.
    pub within: [u32; 2],
}

impl Crop {
    /// From the shim's `x, y, width, height` (width 0 for none) inside a visible area of `within`.
    fn from_shim(c: [i32; 4], within: [u32; 2]) -> Option<Crop> {
        let [x, y, w, h] = c.map(|v| v.max(0) as u32);
        (w > 0 && h > 0 && x + w <= within[0] && y + h <= within[1]).then_some(Crop {
            x,
            y,
            width: w,
            height: h,
            within,
        })
    }

    /// `[x, y, width, height]`, as `tonality_engine::MosaicInput::crop` takes it.
    pub fn rect(&self) -> [u32; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

impl RawInfo {
    /// Width and height before orientation: the frame the sensor data, and every lens radius, is in.
    pub fn sensor_size(&self) -> [u32; 2] {
        if self.orientation_flip & 4 != 0 {
            [self.height, self.width]
        } else {
            [self.width, self.height]
        }
    }

    /// The decoded frame, and where it sits in the image a DNG's opcodes describe (`lens::from_tags`).
    pub fn frame(&self) -> lens::Frame {
        let size = self.sensor_size();
        match self.crop {
            Some(c) => lens::Frame {
                size,
                origin: [c.x, c.y],
                within: c.within,
            },
            None => size.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SensorKind {
    Bayer,
    XTrans,
    Other,
}

/// The colour data LibRaw read, in the shape `tonality_color` maps to a `CameraColor` — the same mapping the
/// browser's LibRaw build goes through, by way of the colour wasm.
fn camera_color(i: &sys::sc_info) -> CameraColor {
    LibrawColor {
        cam_mul: i.cam_mul,
        pre_mul: i.pre_mul,
        cam_xyz: i.cam_xyz,
        dng_illuminant: i.dng_illuminant,
        dng_colormatrix: i.dng_colormatrix,
        dng_analogbalance: i.dng_analogbalance,
        dng_calibration: i.dng_calibration,
    }
    .camera_color()
}

/// Linear camera RGB, 16-bit, sensor saturation at 65535, orientation applied.
pub struct LinearImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u16>,
}

impl LinearImage {
    /// Linear RGBA f32, alpha 1 where any channel reached sensor saturation — the shape every proxy has,
    /// ready for `RgbaF32::downsampled`, whose area filter turns the flags into clip coverage.
    pub fn rgba(&self) -> Vec<f32> {
        let saturated = saturation_threshold(&self.rgb);
        let mut out = Vec::with_capacity(self.rgb.len() / 3 * 4);
        for p in self.rgb.as_chunks::<3>().0 {
            let clip = p.iter().any(|&v| v >= saturated);
            out.extend(p.iter().map(|&v| v as f32 / 65535.0));
            out.push(clip as u8 as f32);
        }
        out
    }

    /// The `[x, y, width, height]` rectangle of the image, clamped to it.
    pub fn cropped(self, [x, y, w, h]: [u32; 4]) -> LinearImage {
        let x = x.min(self.width);
        let y = y.min(self.height);
        let (w, h) = (w.min(self.width - x), h.min(self.height - y));
        if (x, y, w, h) == (0, 0, self.width, self.height) {
            return self;
        }
        let stride = self.width as usize * 3;
        let rgb = (y..y + h)
            .flat_map(|row| {
                let at = row as usize * stride + x as usize * 3;
                self.rgb[at..at + w as usize * 3].iter().copied()
            })
            .collect();
        LinearImage {
            width: w,
            height: h,
            rgb,
        }
    }
}

/// Where the rectangle `[x, y, width, height]` of an image of `size` (before orientation) lands once the image is
/// oriented by LibRaw's `flip` — 4 transposes, 2 mirrors top to bottom, 1 left to right, as
/// `tonality_engine::RgbaF32::oriented` applies them.
pub fn oriented_rect([x, y, w, h]: [u32; 4], size: [u32; 2], flip: i32) -> [u32; 4] {
    let x = if flip & 1 != 0 {
        size[0].saturating_sub(x + w)
    } else {
        x
    };
    let y = if flip & 2 != 0 {
        size[1].saturating_sub(y + h)
    } else {
        y
    };
    if flip & 4 != 0 {
        [y, x, h, w]
    } else {
        [x, y, w, h]
    }
}

/// Saturation threshold. LibRaw scales the declared white level to 65535, but some cameras saturate below
/// it; when the brightest sample is well up the range, treat anything within 2 % of it as clipped too.
fn saturation_threshold(rgb: &[u16]) -> u16 {
    let max = rgb.iter().copied().max().unwrap_or(0);
    let declared = (65535u32 * 99 / 100) as u16;
    if max >= 32768 {
        declared.min((max as u32 * 98 / 100) as u16)
    } else {
        declared
    }
}

/// The visible sensor mosaic, before orientation. `color_at(y, x)` is 0 R, 1 G, 2 B, 3 G2.
pub struct Mosaic {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u16>,
    pub black: [f32; 4],
    pub white: f32,
    pub pattern: [[u8; 6]; 6],
    pub period: u32,
    pub flip: i32,
    /// The picture within the mosaic (`[x, y, width, height]`, a DNG's `DefaultCrop`): the demosaic runs on all
    /// of it and keeps this. `None` keeps everything.
    pub crop: Option<[u32; 4]>,
    /// Whether `data` differs from LibRaw's own samples: a black level that varies within a colour (a DNG's
    /// per-row or per-column deltas, a black pattern that doesn't follow the CFA) was taken out of them, so that
    /// `black` holds one level per colour. False where they are LibRaw's as it unpacked them, as for every camera's
    /// own format.
    pub adjusted: bool,
}

impl Mosaic {
    pub fn color_at(&self, y: u32, x: u32) -> u8 {
        self.pattern[(y % self.period) as usize][(x % self.period) as usize]
    }
    pub fn is_xtrans(&self) -> bool {
        self.period == 6
    }
}

pub struct RawFile {
    ptr: *mut std::ffi::c_void,
    info: sys::sc_info,
    /// The gain a mosaic DNG of Tonalité's phone app states (`linear_dng::stated_by_tonalite`).
    stated_baseline: Option<f64>,
}

// A LibRaw instance may move between threads, but must not be shared.
unsafe impl Send for RawFile {}

/// Everything read from ExifTool rather than LibRaw — the AF point, the lens correction the file carries and
/// what the lens is — in one run of it. Leaves `info` as it was if ExifTool is missing or fails.
pub fn read_extras(path: &Path, info: &mut RawInfo) {
    let out = std::process::Command::new("exiftool")
        .arg("-j")
        .args(lens::TAGS)
        .args(af::TAGS)
        .args(intent::TAGS)
        .arg(path)
        .output();
    let Some(tags) = out
        .ok()
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
        .and_then(|v| v.get(0).cloned())
    else {
        return;
    };
    info.af_point = af::from_tags(&lens::ungrouped(&tags), info.orientation_flip);
    info.exposure_intent = intent::from_tags(&lens::ungrouped(&tags));
    // A DNG carries the camera profile it was made with ("Adobe Standard" from Adobe's converter); LibRaw reads its
    // matrices but not its tables.
    if info.color.profile.is_none()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("dng"))
    {
        info.color.profile = linear_dng::profile_in(path).map(Box::new);
    }
    info.lens_profile = lens::from_tags(&tags, info.frame());
    info.lens_identity = Some(lens::identity(&tags));
}

impl RawFile {
    /// Open and unpack the sensor data, ready for `mosaic` or `develop_linear`.
    pub fn open(path: &Path) -> Result<Self, RawError> {
        Self::open_with(path, true)
    }

    /// What `open(path)?.info()` returns, without unpacking the sensor data: LibRaw has parsed everything
    /// `info` reads by the end of `open_file`, and unpacking is the part of an open that costs — the whole
    /// file read and decompressed, for a metadata request.
    pub fn metadata(path: &Path) -> Result<RawInfo, RawError> {
        Ok(Self::open_with(path, false)?.info())
    }

    fn open_with(path: &Path, unpack: bool) -> Result<Self, RawError> {
        let c = CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|_| RawError("path contains NUL".into()))?;
        let ptr = unsafe { sys::sc_new() };
        let mut raw = RawFile {
            ptr,
            info: unsafe { std::mem::zeroed() },
            stated_baseline: None,
        };
        check(unsafe { sys::sc_open(ptr, c.as_ptr()) })?;
        if unpack {
            check(unsafe { sys::sc_unpack(ptr) })?;
        }
        unsafe { sys::sc_get_info(ptr, &mut raw.info) };
        // A mosaic only: a linear DNG is read by `linear_dng`, which takes every file's stated gain.
        if raw.info.filters != 0 {
            raw.stated_baseline = linear_dng::stated_by_tonalite(path);
        }
        Ok(raw)
    }

    pub fn info(&self) -> RawInfo {
        let i = &self.info;
        let rotated = i.flip & 4 != 0;
        let crop = Crop::from_shim(i.crop, [i.width as u32, i.height as u32]);
        let (w, h) = crop.map_or((i.width as u32, i.height as u32), |c| (c.width, c.height));
        RawInfo {
            make: text(&i.make),
            model: text(&i.model),
            lens: text(&i.lens),
            width: if rotated { h } else { w },
            height: if rotated { w } else { h },
            orientation_flip: i.flip,
            sensor: match i.filters {
                9 => SensorKind::XTrans,
                0 => SensorKind::Other,
                _ => SensorKind::Bayer,
            },
            iso: i.iso,
            shutter_s: i.shutter,
            aperture: i.aperture,
            focal_length_mm: i.focal_len,
            captured_unix: i.timestamp,
            color: CameraColor {
                baseline_exposure: self.stated_baseline,
                ..camera_color(i)
            },
            af_point: None,
            lens_profile: None,
            lens_identity: None,
            exposure_intent: None,
            source_kind: SourceKind::Raw,
            source_space: None,
            crop,
            camera_tone_map: false,
            user_crop: None,
        }
    }

    /// Demosaic to linear camera RGB. `half_size` bins 2×2 without interpolation (fast; used for proxies).
    pub fn develop_linear(&mut self, half_size: bool) -> Result<LinearImage, RawError> {
        let mut img = sys::sc_image {
            width: 0,
            height: 0,
            data: std::ptr::null_mut(),
            handle: std::ptr::null_mut(),
        };
        check(unsafe { sys::sc_develop_linear(self.ptr, half_size as i32, 11, &mut img) })?;
        let n = (img.width * img.height * 3) as usize;
        let rgb = unsafe { std::slice::from_raw_parts(img.data, n) }.to_vec();
        unsafe { sys::sc_image_free(&mut img) };
        let image = LinearImage {
            width: img.width as u32,
            height: img.height as u32,
            rgb,
        };
        // A DNG's `DefaultCrop`, after LibRaw's demosaic as after the GPU's: the image is already oriented, and
        // half the size for a proxy, so the rectangle is scaled and turned with it.
        let i = &self.info;
        let Some(c) = Crop::from_shim(i.crop, [i.width as u32, i.height as u32]) else {
            return Ok(image);
        };
        let flip = i.flip & 7;
        let size = if flip & 4 != 0 {
            [image.height, image.width]
        } else {
            [image.width, image.height]
        };
        let scale = |v: u32, n: usize| {
            (v as u64 * size[n] as u64 + c.within[n] as u64 / 2) / c.within[n] as u64
        };
        let (x0, y0) = (scale(c.x, 0) as u32, scale(c.y, 1) as u32);
        let (x1, y1) = (
            scale(c.x + c.width, 0) as u32,
            scale(c.y + c.height, 1) as u32,
        );
        Ok(image.cropped(oriented_rect(
            [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)],
            size,
            flip,
        )))
    }

    /// The raw mosaic for GPU processing, or an error for files without a single-channel CFA.
    ///
    /// The levels are checked here because nothing downstream can: `normalize.wgsl` divides by
    /// `white - black[c]`, so a zero or bogus maximum yields a black frame and no error at all (the October
    /// 2026 pipeline review, D4; ProRAW's black in #34 was the same failure on the linear-DNG path). An `Err`
    /// is the useful answer: both callers already fall back to LibRaw's own demosaic on one.
    pub fn mosaic(&self) -> Result<Mosaic, RawError> {
        let mut m: sys::sc_mosaic = unsafe { std::mem::zeroed() };
        check(unsafe { sys::sc_get_mosaic(self.ptr, &mut m) })?;
        let n = (m.width as usize) * (m.height as usize);
        if let Err(e) = usable_mosaic(n, m.data.is_null(), m.white, &m.black, &m.pattern, m.period)
        {
            unsafe { sys::sc_mosaic_free(&mut m) };
            return Err(e);
        }
        let data = unsafe { std::slice::from_raw_parts(m.data, n) }.to_vec();
        unsafe { sys::sc_mosaic_free(&mut m) };
        Ok(Mosaic {
            width: m.width as u32,
            height: m.height as u32,
            data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period as u32,
            flip: self.info.flip,
            crop: Crop::from_shim(m.crop, [m.width as u32, m.height as u32]).map(|c| c.rect()),
            adjusted: m.adjusted != 0,
        })
    }
}

/// Is this mosaic usable at all? Separate from `mosaic()` so it can be tested without a camera file.
///
/// `normalize.wgsl` reads `(sample - black[c]) / (white - black[c])`, so a maximum at or below black divides by
/// zero or flips the sign and the whole frame comes out black with no error anywhere (D4). Only the colours the
/// pattern actually names are checked: a Bayer file leaves `black[3]` (G2) at whatever LibRaw left there, and an
/// X-Trans one never names colour 3.
fn usable_mosaic(
    n: usize,
    data_is_null: bool,
    white: f32,
    black: &[f32; 4],
    pattern: &[[u8; 6]; 6],
    period: i32,
) -> Result<(), RawError> {
    if n == 0 || data_is_null {
        return Err(RawError(format!(
            "mosaic is empty ({n} samples{})",
            if data_is_null { ", no data" } else { "" }
        )));
    }
    if !white.is_finite() {
        return Err(RawError(format!("maximum is not a number ({white})")));
    }
    let period = (period as usize).clamp(1, 6);
    let mut used = [false; 4];
    for row in pattern.iter().take(period) {
        for &c in row.iter().take(period) {
            if let Some(u) = used.get_mut(c as usize) {
                *u = true;
            }
        }
    }
    for (c, _) in used.iter().enumerate().filter(|(_, u)| **u) {
        // One step of headroom: a white equal to black divides by zero, and a gap under one unit cannot carry a
        // 16-bit sample anyway.
        if !black[c].is_finite() || white - black[c] < 1.0 {
            return Err(RawError(format!(
                "levels make no sense: maximum {white} is not above black {} for colour {c}",
                black[c]
            )));
        }
    }
    Ok(())
}

impl Drop for RawFile {
    fn drop(&mut self) {
        unsafe { sys::sc_free(self.ptr) }
    }
}

#[cfg(test)]
impl LinearImage {
    fn clone_for_test(&self) -> LinearImage {
        LinearImage {
            width: self.width,
            height: self.height,
            rgb: self.rgb.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Bayer pattern (RGGB) and an X-Trans one, for the level checks below.
    fn bayer() -> [[u8; 6]; 6] {
        let mut p = [[0u8; 6]; 6];
        for (y, row) in p.iter_mut().enumerate() {
            for (x, c) in row.iter_mut().enumerate() {
                *c = match (y % 2, x % 2) {
                    (0, 0) => 0,
                    (0, 1) | (1, 0) => 1,
                    _ => 2,
                };
            }
        }
        p
    }

    /// D4: a maximum that is not above black makes `normalize.wgsl` divide by zero or by a negative, and the
    /// frame comes out black with nothing reported. `mosaic()` refuses instead, and both callers fall back to
    /// LibRaw's own demosaic.
    #[test]
    fn levels_that_cannot_normalize_are_refused() {
        let p = bayer();
        let ok = [512.0, 512.0, 512.0, 512.0];
        assert!(usable_mosaic(24, false, 16383.0, &ok, &p, 2).is_ok());

        // No samples, or no buffer to read them from.
        assert!(usable_mosaic(0, false, 16383.0, &ok, &p, 2).is_err());
        assert!(usable_mosaic(24, true, 16383.0, &ok, &p, 2).is_err());

        // A maximum of zero: the shape of the failure this guard exists for.
        assert!(usable_mosaic(24, false, 0.0, &ok, &p, 2).is_err());
        // Maximum equal to black, and below it.
        assert!(usable_mosaic(24, false, 512.0, &ok, &p, 2).is_err());
        assert!(usable_mosaic(24, false, 300.0, &ok, &p, 2).is_err());
        // Not numbers.
        assert!(usable_mosaic(24, false, f32::NAN, &ok, &p, 2).is_err());
        assert!(usable_mosaic(24, false, 16383.0, &[f32::NAN; 4], &p, 2).is_err());
    }

    /// Only the colours the pattern names: a nonsense `black[3]` is no reason to refuse a Bayer file, where
    /// colour 3 never appears, but it is for a four-colour pattern that uses it.
    #[test]
    fn unused_colours_do_not_condemn_a_file() {
        let mut four = bayer();
        four[1][1] = 3;
        four[3][3] = 3;
        four[5][5] = 3;
        let black = [512.0, 512.0, 512.0, 1.0e9];
        assert!(usable_mosaic(24, false, 16383.0, &black, &bayer(), 2).is_ok());
        assert!(usable_mosaic(24, false, 16383.0, &black, &four, 6).is_err());
    }

    #[test]
    fn saturated_samples_are_flagged_in_alpha() {
        let img = LinearImage {
            width: 2,
            height: 1,
            rgb: vec![65535, 0, 0, 32768, 32768, 32768],
        };
        let rgba = img.rgba();
        assert_eq!(rgba.len(), 8);
        assert_eq!((rgba[0], rgba[3], rgba[7]), (1.0, 1.0, 0.0));
        assert!((rgba[4] - 0.5).abs() < 1e-4);
    }

    /// `metadata` skips the unpack; it has to agree with an unpacked open on every field, for every maker in
    /// the test set. Files are copies under testdata/cache; the test passes vacuously without them.
    #[test]
    fn metadata_without_unpacking_matches_a_full_open() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let mut checked = 0;
        for path in entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| crate::formats::is_raw(p))
        {
            // Something LibRaw can't open at all is not what this compares.
            let Ok(full) = RawFile::open(&path) else {
                continue;
            };
            let full = serde_json::to_value(full.info()).unwrap();
            let quick = serde_json::to_value(RawFile::metadata(&path).unwrap()).unwrap();
            assert_eq!(full, quick, "{}", path.display());
            checked += 1;
        }
        eprintln!("compared {checked} RAW files");
    }

    /// An X-Trans sensor never names colour 3, but the clip level's scan takes the lowest of the four levels: the
    /// unused one keeps the sensor's level (a Fujifilm's is LibRaw's one-position pattern, with nothing in its
    /// scalar), as it did before the shim took levels per colour. The fixture is a copy under testdata/cache; the
    /// test passes vacuously without it.
    #[test]
    fn an_unused_colour_keeps_the_sensor_level() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache/DSCF5152.RAF");
        let Ok(raw) = RawFile::open(&path) else {
            return;
        };
        let m = raw.mosaic().unwrap();
        assert!(m.is_xtrans());
        assert!(
            !m.adjusted,
            "a one-position pattern is one level for every colour"
        );
        assert!(m.black[0] > 0.0);
        assert_eq!(m.black, [m.black[0]; 4]);
    }

    /// A small uncompressed CFA DNG (RGGB, 16-bit, one strip), written from the specification for the tests
    /// below: `sample(x, y)` for each pixel, and `extra` fields (tag, TIFF type, count, little-endian value bytes)
    /// added to IFD0, which holds the mosaic.
    fn cfa_dng(
        path: &Path,
        [w, h]: [u32; 2],
        sample: impl Fn(u32, u32) -> u16,
        extra: Vec<(u16, u16, u32, Vec<u8>)>,
    ) {
        let le16 = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let le32 = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let text = |s: &str| {
            let mut b = s.as_bytes().to_vec();
            b.push(0);
            b
        };
        let srational = |v: &[f64]| -> Vec<u8> {
            v.iter()
                .flat_map(|x| {
                    let mut b = ((x * 10000.0).round() as i32).to_le_bytes().to_vec();
                    b.extend(10000i32.to_le_bytes());
                    b
                })
                .collect()
        };
        let mut fields: Vec<(u16, u16, u32, Vec<u8>)> = vec![
            (254, 4, 1, le32(&[0])),
            (256, 4, 1, le32(&[w])),
            (257, 4, 1, le32(&[h])),
            (258, 3, 1, le16(&[16])),
            (259, 3, 1, le16(&[1])),
            (262, 3, 1, le16(&[32803])),
            (271, 2, 9, text("Tonalite")),
            (272, 2, 5, text("Test")),
            (273, 4, 1, le32(&[0])), // patched below
            (274, 3, 1, le16(&[1])),
            (277, 3, 1, le16(&[1])),
            (278, 4, 1, le32(&[h])),
            (279, 4, 1, le32(&[w * h * 2])),
            (284, 3, 1, le16(&[1])),
            (33421, 3, 2, le16(&[2, 2])),
            (33422, 1, 4, vec![0, 1, 1, 2]),
            (50706, 1, 4, vec![1, 4, 0, 0]),
            (50708, 2, 14, text("Tonalite Test")),
            (50717, 4, 1, le32(&[4095])),
            (
                50721,
                10,
                9,
                srational(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            ),
            (50728, 10, 3, srational(&[0.5, 1.0, 0.6])),
            (50778, 3, 1, le16(&[21])),
        ];
        fields.extend(extra);
        fields.sort_by_key(|f| f.0);
        let dir = 8usize;
        let mut values_at = dir + 2 + fields.len() * 12 + 4;
        let values_len: usize = fields
            .iter()
            .map(|f| {
                if f.3.len() > 4 {
                    f.3.len().next_multiple_of(2)
                } else {
                    0
                }
            })
            .sum();
        let strip = (values_at + values_len).next_multiple_of(2) as u32;
        for f in fields.iter_mut().filter(|f| f.0 == 273) {
            f.3 = le32(&[strip]);
        }
        let mut out = b"II*\0".to_vec();
        out.extend(8u32.to_le_bytes());
        out.extend((fields.len() as u16).to_le_bytes());
        let mut values = Vec::new();
        for (tag, kind, count, bytes) in &fields {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(count.to_le_bytes());
            if bytes.len() <= 4 {
                let mut v = bytes.clone();
                v.resize(4, 0);
                out.extend(v);
            } else {
                out.extend((values_at as u32).to_le_bytes());
                values.extend(bytes);
                if bytes.len() % 2 == 1 {
                    values.push(0);
                }
                values_at += bytes.len().next_multiple_of(2);
            }
        }
        out.extend(0u32.to_le_bytes());
        out.extend(values);
        out.resize(strip as usize, 0);
        for y in 0..h {
            for x in 0..w {
                out.extend(sample(x, y).to_le_bytes());
            }
        }
        std::fs::write(path, out).unwrap();
    }

    /// A mosaic DNG of Tonalité's phone opens at the gain it states, in the place of the stand-in (PEER P-74);
    /// the same DNG with another maker's `Software`, or none, or a gain past ±8, keeps the stand-in.
    #[test]
    fn the_phones_mosaic_opens_at_the_gain_it_states() {
        let srational = |x: f64| {
            let mut b = ((x * 10000.0).round() as i32).to_le_bytes().to_vec();
            b.extend(10000i32.to_le_bytes());
            b
        };
        let text = |s: &str| {
            let mut b = s.as_bytes().to_vec();
            b.push(0);
            b
        };
        let cases: [(&str, Option<&str>, f64, Option<f64>); 5] = [
            ("ours", Some("Tonalité 1.0 (12)"), 0.8, Some(0.8)),
            ("ours-negative", Some("Tonalite"), -1.25, Some(-1.25)),
            ("theirs", Some("Some Camera 2.1"), 0.8, None),
            ("unsigned", None, 0.8, None),
            ("past-eight", Some("Tonalité"), 9.0, None),
        ];
        for (name, software, stated, want) in cases {
            let path = scratch(&format!("stated-{name}"));
            let mut extra = vec![(50730, 10, 1, srational(stated))];
            if let Some(sw) = software {
                let b = text(sw);
                extra.push((305, 2, b.len() as u32, b));
            }
            cfa_dng(&path, [64, 48], |_, _| 1000, extra);
            let got = RawFile::metadata(&path).map(|i| i.color.baseline_exposure);
            std::fs::remove_file(&path).ok();
            let got = got.unwrap();
            match (got, want) {
                (Some(g), Some(w)) => assert!((g - w).abs() < 1e-6, "{name}: {g} for {w}"),
                (g, w) => assert_eq!(g, w, "{name}"),
            }
        }
    }

    /// The browser reads a mosaic DNG's own tags from parts of it (`tonality_color::dng::stated`, which its colour
    /// wasm runs) as the server reads them from the file: the camera profile is `linear_dng::profile_in`'s, and the
    /// gain the one `RawFile` opens the mosaic at, the phone's where it made the file and the stand-in (none) for
    /// another maker's, an unsigned file or a gain past ±8. Given the head of the file, the reader answers, or asks
    /// for the few bytes past it that it reads: where Adobe's converter puts the original RAW it embeds before the
    /// profile, and where a long field puts the phone's signature and gain past the head.
    #[test]
    fn the_browser_reads_a_dngs_own_tags_as_the_server_does() {
        use tonality_color::dng::{self, Reading, Stated};
        let le16 = |v: &[u16]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let le32 = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let floats = |n: u32, from: f32| {
            (0..n)
                .flat_map(|i| (from + i as f32 * 1e-3).to_le_bytes())
                .collect::<Vec<u8>>()
        };
        let srational = |v: &[f64]| -> Vec<u8> {
            v.iter()
                .flat_map(|x| {
                    let mut b = ((x * 10000.0).round() as i32).to_le_bytes().to_vec();
                    b.extend(10000i32.to_le_bytes());
                    b
                })
                .collect()
        };
        let text = |s: &str| {
            let mut b = s.as_bytes().to_vec();
            b.push(0);
            b
        };
        // A profile with every tag one is read from: a name, two forward matrices and two hue/saturation maps (at
        // standard light A and D65, `cfa_dng`'s illuminant 1), a look table, both tables' value encoding sRGB's.
        let name = text("Tonalite Test Standard");
        let forward = |k: f64| srational(&[0.6, 0.2, 0.15, 0.25, 0.7, 0.05, 0.02, 0.1, k]);
        let profile = vec![
            (50779, 3, 1, le16(&[17])),
            (50936, 2, name.len() as u32, name),
            (50937, 4, 3, le32(&[6, 3, 2])),
            (50938, 11, 6 * 3 * 2 * 3, floats(6 * 3 * 2 * 3, 0.5)),
            (50939, 11, 6 * 3 * 2 * 3, floats(6 * 3 * 2 * 3, 0.25)),
            (50964, 10, 9, forward(0.7)),
            (50965, 10, 9, forward(0.65)),
            (50981, 4, 3, le32(&[4, 2, 2])),
            (50982, 11, 4 * 2 * 2 * 3, floats(4 * 2 * 2 * 3, 1.0)),
            (51107, 4, 1, le32(&[1])),
            (51108, 4, 1, le32(&[1])),
        ];
        // `OriginalRawFileData` and `ImageDescription`, long enough to put what follows them past the head.
        let long = |tag: u16| (tag, 7, 3 << 20, vec![7u8; 3 << 20]);
        let cases = [
            ("ours", Some("Tonalité 1.0 (12)"), 0.8, None, Some(0.8)),
            ("theirs", Some("Some Camera 2.1"), 0.8, None, None),
            ("unsigned", None, 0.8, None, None),
            ("past-eight", Some("Tonalité"), -8.5, None, None),
            (
                "embedded-original",
                Some("Tonalité"),
                1.5,
                Some(50828),
                Some(1.5),
            ),
            (
                "long-description",
                Some("Tonalité"),
                -1.25,
                Some(270),
                Some(-1.25),
            ),
        ];
        for (name, software, stated, before, want) in cases {
            let path = scratch(&format!("tags-{name}"));
            let mut extra = profile.clone();
            extra.push((50730, 10, 1, srational(&[stated])));
            if let Some(sw) = software {
                let b = text(sw);
                extra.push((305, 2, b.len() as u32, b));
            }
            extra.extend(before.map(long));
            cfa_dng(&path, [64, 48], |_, _| 1000, extra);
            let file = std::fs::read(&path).unwrap();
            let server = Stated {
                profile: linear_dng::profile_in(&path),
                baseline_exposure: RawFile::metadata(&path).unwrap().color.baseline_exposure,
            };
            std::fs::remove_file(&path).ok();
            let p = server.profile.as_ref().expect("the server reads a profile");
            assert_eq!(p.name, "Tonalite Test Standard");
            assert_eq!(
                p.forward.iter().map(|f| f.0).collect::<Vec<_>>(),
                [6504.0, 2856.0]
            );
            assert_eq!(
                p.hue_sat
                    .iter()
                    .map(|t| (t.0, t.1.dims, t.1.srgb))
                    .collect::<Vec<_>>(),
                [(6504.0, [6, 3, 2], true), (2856.0, [6, 3, 2], true)]
            );
            assert_eq!(
                p.look.as_ref().map(|t| (t.dims, t.srgb)),
                Some(([4, 2, 2], true))
            );
            match (server.baseline_exposure, want) {
                (Some(g), Some(w)) => assert!((g - w).abs() < 1e-6, "{name}: {g} for {w}"),
                (g, w) => assert_eq!(g, w, "{name}"),
            }
            // As the page asks: the head, then what it says it needs beside it.
            let mut ranges = vec![[0, file.len().min(dng::HEAD)]];
            let page = loop {
                let parts: Vec<(usize, &[u8])> = ranges
                    .iter()
                    .map(|&[at, n]| (at, &file[at..at + n]))
                    .collect();
                match dng::stated(&parts, file.len()) {
                    Reading::Read(s) => break s,
                    Reading::Needs(more) => {
                        assert_eq!(ranges.len(), 1, "{name}: asked twice");
                        assert!(more.iter().all(|&[at, n]| at >= dng::HEAD && n < 4096));
                        ranges.extend(more);
                    }
                }
            };
            assert_eq!(page, server, "{name}");
            assert_eq!(ranges.len() > 1, before.is_some(), "{name}: {ranges:?}");
            assert_eq!(
                dng::stated(&[(0, &file)], file.len()),
                Reading::Read(server),
                "{name}: all of the file"
            );
        }
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("tonality-raw-{}-{name}.dng", std::process::id()))
    }

    /// A DNG's black level as the specification composes it: a fractional level per CFA position, plus a delta per
    /// column and per row. Each sample is a known signal on top of exactly that level, so once the shim has taken
    /// its levels out the signal is all that is left, to within the half unit its rounding allows. LibRaw alone
    /// keeps whole units, averages the pattern and folds each delta array into its mean.
    #[test]
    fn a_dng_black_level_is_taken_out_as_the_file_states_it() {
        const SIGNAL: f64 = 1000.0;
        let (w, h) = (64u32, 48u32);
        let pattern = [64.25, 65.5, 63.75, 66.0]; // R, G, G2, B: row-major over the 2 × 2 repeat
        let dh = |x: u32| 3.0 * x as f64 / (w - 1) as f64;
        let dv = |y: u32| if y.is_multiple_of(2) { 0.5 } else { -0.25 } + y as f64 * 0.01;
        let black = |x: u32, y: u32| pattern[((y % 2) * 2 + x % 2) as usize] + dh(x) + dv(y);
        let rational = |v: &[f64]| -> Vec<u8> {
            v.iter()
                .flat_map(|x| {
                    let mut b = ((x * 10000.0).round() as u32).to_le_bytes().to_vec();
                    b.extend(10000u32.to_le_bytes());
                    b
                })
                .collect()
        };
        let srational = |v: Vec<f64>| -> Vec<u8> {
            v.iter()
                .flat_map(|x| {
                    let mut b = ((x * 10000.0).round() as i32).to_le_bytes().to_vec();
                    b.extend(10000i32.to_le_bytes());
                    b
                })
                .collect()
        };
        let path = scratch("black");
        cfa_dng(
            &path,
            [w, h],
            // The signal on top of the stated level, to the nearest unit as a sensor records it.
            |x, y| (SIGNAL + black(x, y)).round() as u16,
            vec![
                (50713, 3, 2, vec![2, 0, 2, 0]),
                (50714, 5, 4, rational(&pattern)),
                (50715, 10, w, srational((0..w).map(dh).collect())),
                (50716, 10, h, srational((0..h).map(dv).collect())),
            ],
        );
        let raw = RawFile::open(&path).unwrap();
        let m = raw.mosaic().unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!((m.width, m.height), (w, h));
        assert!(m.adjusted, "the deltas were taken out of LibRaw's samples");
        assert_eq!(m.pattern[0][..2], [0, 1]);
        assert_eq!(m.pattern[1][..2], [3, 2]);
        let mut worst = 0f64;
        for y in 0..h {
            for x in 0..w {
                let c = m.color_at(y, x) as usize;
                let got = m.data[(y * w + x) as usize] as f64 - m.black[c] as f64;
                // The sample's own rounding (half a unit) and the shim's (half a unit).
                worst = worst.max((got - SIGNAL).abs());
            }
        }
        assert!(
            worst <= 1.0 + 1e-3,
            "a sample is {worst:.3} units off its signal"
        );
        // Each colour's level is its position's, plus the deltas' means (which the samples' excess is measured from).
        let mean_h = (0..w).map(dh).sum::<f64>() / w as f64;
        let mean_v = (0..h).map(dv).sum::<f64>() / h as f64;
        for (c, at) in [(0, 0), (1, 1), (3, 2), (2, 3)] {
            let expected = pattern[at] + mean_h + mean_v;
            assert!(
                (m.black[c] as f64 - expected).abs() < 1e-3,
                "colour {c}: {} for {expected:.4}",
                m.black[c]
            );
        }
    }

    /// A DNG's `DefaultCrop` is the picture: the metadata reports its size and where it sits, the mosaic stays whole
    /// for the demosaic and says what to keep.
    #[test]
    fn a_dng_default_crop_is_the_frame() {
        let path = scratch("crop");
        let le32 = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        cfa_dng(
            &path,
            [64, 48],
            |x, y| (100 + x + y) as u16,
            vec![(50719, 4, 2, le32(&[4, 6])), (50720, 4, 2, le32(&[56, 40]))],
        );
        let raw = RawFile::open(&path).unwrap();
        let info = raw.info();
        let quick = RawFile::metadata(&path).unwrap();
        let m = raw.mosaic().unwrap();
        std::fs::remove_file(&path).ok();
        let crop = Crop {
            x: 4,
            y: 6,
            width: 56,
            height: 40,
            within: [64, 48],
        };
        assert_eq!((info.width, info.height, info.crop), (56, 40, Some(crop)));
        assert_eq!(quick.crop, Some(crop));
        assert_eq!(
            info.frame(),
            lens::Frame {
                size: [56, 40],
                origin: [4, 6],
                within: [64, 48]
            }
        );
        assert_eq!((m.width, m.height, m.crop), (64, 48, Some([4, 6, 56, 40])));
    }

    /// Cropping before orienting and after, through `oriented_rect`, keep the same pixels, for all eight of
    /// LibRaw's orientations (oriented as `tonality_engine::RgbaF32::oriented` orients).
    #[test]
    fn a_crop_turns_with_the_image() {
        let (w, h) = (7u32, 5u32);
        let image = LinearImage {
            width: w,
            height: h,
            rgb: (0..w * h).flat_map(|i| [i as u16; 3]).collect(),
        };
        let orient = |img: &LinearImage, flip: i32| -> LinearImage {
            let (w, h) = (img.width as usize, img.height as usize);
            let transpose = flip & 4 != 0;
            let (nw, nh) = if transpose { (h, w) } else { (w, h) };
            let mut rgb = Vec::new();
            for ny in 0..nh {
                for nx in 0..nw {
                    let (mut x, mut y) = if transpose { (ny, nx) } else { (nx, ny) };
                    if flip & 2 != 0 {
                        y = h - 1 - y;
                    }
                    if flip & 1 != 0 {
                        x = w - 1 - x;
                    }
                    rgb.extend_from_slice(&img.rgb[(y * w + x) * 3..(y * w + x) * 3 + 3]);
                }
            }
            LinearImage {
                width: nw as u32,
                height: nh as u32,
                rgb,
            }
        };
        let rect = [1, 2, 4, 2];
        for flip in 0..8 {
            let before = orient(&image.clone_for_test().cropped(rect), flip);
            let after = orient(&image, flip).cropped(oriented_rect(rect, [w, h], flip));
            assert_eq!(
                (before.width, before.height, &before.rgb),
                (after.width, after.height, &after.rgb),
                "flip {flip}"
            );
        }
    }
}
