// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! LibRaw's own numbers for a file — levels, white balance, colour matrix, CFA pattern and the sensor's
//! geometry — exactly as it holds them, for checking another reader against it as a black box
//! (`tonality-dev raw-readings`).

use crate::{RawError, RawFile, check, text};
use serde::Serialize;
use std::ffi::CStr;
use std::path::Path;
use tonality_libraw_sys as sys;

/// A rectangle LibRaw reports within the raw readout: left, top, width, height. One it has not set reads as
/// 65535, 65535, 0, 0.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InsetCrop {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// What LibRaw holds for a file at one moment. Sizes are before orientation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Readings {
    pub make: String,
    pub model: String,
    pub normalized_make: String,
    pub normalized_model: String,
    pub is_dng: bool,
    pub colors: i32,
    pub flip: i32,
    pub raw_width: u32,
    pub raw_height: u32,
    pub width: u32,
    pub height: u32,
    pub left_margin: u32,
    pub top_margin: u32,
    pub raw_inset_crops: [InsetCrop; 2],
    pub filters: u32,
    /// The 6 × 6 X-Trans pattern (all zeros on other sensors).
    pub xtrans: [[i8; 6]; 6],
    pub black: u32,
    pub maximum: u32,
    /// LibRaw's whole `cblack` array with its trailing zeros dropped (never shorter than its six fixed places:
    /// per channel 0..3, then the pattern's height and width at 4 and 5, then the pattern).
    pub cblack: Vec<u32>,
    pub cam_mul: [f32; 4],
    pub pre_mul: [f32; 4],
    pub rgb_cam: [[f32; 4]; 3],
}

/// The LibRaw release compiled in, such as "0.22.2-Release".
pub fn libraw_version() -> String {
    unsafe { CStr::from_ptr(sys::sc_libraw_version()) }
        .to_string_lossy()
        .into_owned()
}

impl RawFile {
    /// Open a file and parse its metadata without unpacking the sensor data: `readings` then gives what LibRaw
    /// knows before decoding, and `unpack` goes on to decode.
    pub fn parse(path: &Path) -> Result<Self, RawError> {
        Self::open_with(path, false)
    }

    /// Unpack the sensor data of a file opened with `parse`. Some levels are only settled here (black read from
    /// masked pixels, for one), so `readings` can change.
    pub fn unpack(&mut self) -> Result<(), RawError> {
        check(unsafe { sys::sc_unpack(self.ptr) })?;
        unsafe { sys::sc_get_info(self.ptr, &mut self.info) };
        Ok(())
    }

    /// LibRaw's numbers as it holds them now.
    pub fn readings(&self) -> Readings {
        let mut r: Box<sys::sc_readings> = Box::new(unsafe { std::mem::zeroed() });
        unsafe { sys::sc_get_readings(self.ptr, &mut *r) };
        let size = |v: i32| v.max(0) as u32;
        let crop = |c: [i32; 4]| InsetCrop {
            left: size(c[0]),
            top: size(c[1]),
            width: size(c[2]),
            height: size(c[3]),
        };
        let used = r.cblack.iter().rposition(|&v| v != 0).map_or(0, |i| i + 1);
        Readings {
            make: text(&r.make),
            model: text(&r.model),
            normalized_make: text(&r.normalized_make),
            normalized_model: text(&r.normalized_model),
            is_dng: r.is_dng != 0,
            colors: r.colors,
            flip: r.flip,
            raw_width: size(r.raw_width),
            raw_height: size(r.raw_height),
            width: size(r.width),
            height: size(r.height),
            left_margin: size(r.left_margin),
            top_margin: size(r.top_margin),
            raw_inset_crops: [crop(r.inset_crops[0]), crop(r.inset_crops[1])],
            filters: r.filters,
            xtrans: r.xtrans,
            black: r.black,
            maximum: r.maximum,
            cblack: r.cblack[..used.max(6)].to_vec(),
            cam_mul: r.cam_mul,
            pre_mul: r.pre_mul,
            rgb_cam: r.rgb_cam,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/cache")
            .join(name)
    }

    /// An X-Trans file: LibRaw marks the sensor with `filters` 9 and a 6 × 6 pattern of all three colours, the
    /// visible area lies within the readout, and its numbers settle by the unpack. The fixture is a copy under
    /// testdata/cache; the test passes vacuously without it.
    #[test]
    fn an_xtrans_file_reads_as_libraw_holds_it() {
        let Ok(mut raw) = RawFile::parse(&fixture("DSCF5152.RAF")) else {
            return;
        };
        let before = raw.readings();
        raw.unpack().unwrap();
        let r = raw.readings();
        assert_eq!(r.make, "Fujifilm");
        assert_eq!(r.filters, 9);
        let mut seen = [false; 3];
        for row in r.xtrans {
            for c in row {
                seen[c as usize] = true;
            }
        }
        assert_eq!(seen, [true; 3]);
        assert!(r.left_margin + r.width <= r.raw_width);
        assert!(r.top_margin + r.height <= r.raw_height);
        assert!(r.maximum > r.black && r.cblack.len() >= 6);
        assert!(r.cam_mul[1] > 0.0 && r.rgb_cam[0][0] > 0.0);
        assert_eq!((before.raw_width, before.width), (r.raw_width, r.width));
        // The JSON a client reads: the field names stay as LibRaw's.
        let json = serde_json::to_value(&r).unwrap();
        for key in [
            "cblack",
            "rgb_cam",
            "raw_inset_crops",
            "left_margin",
            "xtrans",
        ] {
            assert!(json.get(key).is_some(), "{key}");
        }
    }

    /// A Bayer file has no X-Trans pattern and a 2 × 2 `filters` code; the fixture is a copy under testdata/cache.
    #[test]
    fn a_bayer_file_has_no_xtrans_pattern() {
        let Ok(raw) = RawFile::open(&fixture("_D5N3075.NEF")) else {
            return;
        };
        let r = raw.readings();
        assert_eq!(r.xtrans, [[0; 6]; 6]);
        assert!(r.filters > 9);
        assert!(!libraw_version().is_empty());
    }
}
