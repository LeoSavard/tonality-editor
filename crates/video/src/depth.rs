// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The depth maps a phone records beside a take (tonalite-ios, `Capture/Depth.swift`: the LiDAR scanner's maps, as
//! the camera gives them while the take records), read here once the take is sent (docs/DEVICES.md, "Footage";
//! docs/VIDEO.md, "What the phone does, and the server"). Three files in the take's folder, as the phone writes them:
//!
//! - `depth.json`: what the maps are: their size, and the lens they were seen through (a pinhole's focal lengths and
//!   centre in pixels, its distortion tables, where it sits beside the phone's other cameras), from the first map;
//! - `depth.jsonl`: one line a map: its number, its time on the capture clock (`frames.csv`'s `t`; less
//!   `stats.json`'s `sidecars.movieStart`, the movie's time), where its bytes are in `depth.bin` and how they are
//!   packed, and what the camera said of its quality;
//! - `depth.bin`: the maps one after another: metres, 16-bit floats, little-endian, rows from the top, as the sensor
//!   reads them (never turned, like the frames); each packed with DEFLATE (RFC 1951, no header) where the index says
//!   `deflate`, else as it is.
//!
//! Module `depth` takes nearness (`tonality_engine::depth`: 255 at the nearest, 0 at the farthest, as a model's
//! relative inverse depth comes out); `nearness` makes one of a map's metres. A map is the LiDAR camera's, not the
//! recording camera's, and smaller: `About::calibration` says where that camera sits and how it sees, for the step
//! that brings a map onto a frame (`client/depth_refine.wgsl` refines a map against the picture it is for).

use std::cmp::Ordering;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub const ABOUT: &str = "depth.json";
pub const INDEX: &str = "depth.jsonl";
pub const BIN: &str = "depth.bin";

/// The LiDAR camera's calibration, as AVCameraCalibrationData gives it and the phone writes it: a pinhole in pixels
/// of `reference_dimensions`; the camera's rotation (three columns) and its translation in millimetres against the
/// phone's reference camera; the lens's radial distortion and its inverse as lookup tables over the distance from
/// `lens_distortion_center`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Calibration {
    pub fx: f64,
    pub fy: f64,
    pub cx: f64,
    pub cy: f64,
    pub reference_dimensions: [f64; 2],
    pub extrinsic_columns: Vec<[f64; 3]>,
    pub pixel_size_millimetres: f64,
    pub lens_distortion_center: [f64; 2],
    pub lens_distortion_lookup_table: Vec<f32>,
    pub inverse_lens_distortion_lookup_table: Vec<f32>,
}

/// `depth.json`: the maps' size, and the camera's calibration when the phone had it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct About {
    pub width: usize,
    pub height: usize,
    pub calibration: Option<Calibration>,
}

/// One line of `depth.jsonl`: one map.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub n: usize,
    /// Seconds on the capture clock.
    pub t: f64,
    /// Where its bytes start in `depth.bin`, and how many.
    pub offset: u64,
    pub bytes: u64,
    /// `deflate` or `none`.
    #[serde(default)]
    pub packing: String,
    pub width: usize,
    pub height: usize,
    /// `high` or `low`, and `absolute` or `relative`, as the camera said; whether the system smoothed the map.
    #[serde(default)]
    pub quality: String,
    #[serde(default)]
    pub accuracy: String,
    #[serde(default)]
    pub filtered: bool,
}

/// A take's depth log, opened for reading.
pub struct DepthLog {
    bin: PathBuf,
    pub about: About,
    /// In the order recorded.
    pub maps: Vec<Entry>,
}

impl DepthLog {
    /// The log in a take's folder; `None` for a take recorded without depth (no `depth.json`).
    pub fn open(take: &Path) -> Result<Option<Self>> {
        let about_path = take.join(ABOUT);
        if !about_path.is_file() {
            return Ok(None);
        }
        let about: About = serde_json::from_slice(
            &std::fs::read(&about_path)
                .with_context(|| format!("reading {}", about_path.display()))?,
        )
        .with_context(|| format!("{ABOUT} in {}", take.display()))?;
        let index_path = take.join(INDEX);
        let index = std::fs::read_to_string(&index_path)
            .with_context(|| format!("reading {}", index_path.display()))?;
        let mut maps = Vec::new();
        for (i, line) in index.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let e: Entry =
                serde_json::from_str(line).with_context(|| format!("{INDEX}, line {}", i + 1))?;
            maps.push(e);
        }
        Ok(Some(DepthLog {
            bin: take.join(BIN),
            about,
            maps,
        }))
    }

    /// The map nearest `t` seconds on the capture clock; `None` when the log holds none.
    pub fn nearest(&self, t: f64) -> Option<&Entry> {
        self.maps.iter().min_by(|a, b| {
            (a.t - t)
                .abs()
                .partial_cmp(&(b.t - t).abs())
                .unwrap_or(Ordering::Equal)
        })
    }

    /// One map's metres, row-major, `e.width × e.height`. A reading the sensor lacks is whatever the camera wrote
    /// there (not finite, or zero): `nearness` takes it as the farthest.
    pub fn metres(&self, e: &Entry) -> Result<Vec<f32>> {
        let mut f =
            File::open(&self.bin).with_context(|| format!("opening {}", self.bin.display()))?;
        f.seek(SeekFrom::Start(e.offset))?;
        let mut stored = vec![0u8; e.bytes as usize];
        f.read_exact(&mut stored).with_context(|| {
            format!(
                "map {}: {} bytes at {} of {}",
                e.n,
                e.bytes,
                e.offset,
                self.bin.display()
            )
        })?;
        let expected = 2 * e.width * e.height;
        let raw = match e.packing.as_str() {
            "deflate" => {
                let mut out = Vec::with_capacity(expected);
                flate2::read::DeflateDecoder::new(&stored[..])
                    .read_to_end(&mut out)
                    .with_context(|| format!("map {}: unpacking", e.n))?;
                out
            }
            "none" | "" => stored,
            other => bail!(
                "map {}: packed as {other:?}, which this server does not read",
                e.n
            ),
        };
        if raw.len() != expected {
            bail!(
                "map {}: {} bytes for {} × {} readings",
                e.n,
                raw.len(),
                e.width,
                e.height
            );
        }
        Ok(raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| half::f16::from_le_bytes(*b).to_f32())
            .collect())
    }
}

/// Nearness, as module `depth` reads a map (255 at the nearest, 0 at the farthest), from a map's metres: inverse
/// depth, placed as a model places its own relative map, over `range` — the metres to put at 255 and at 0 — or
/// else over the map's own nearest and farthest readings. A reading the sensor lacks (not finite, or not above
/// zero) is the farthest, as the sky is to a model.
pub fn nearness(metres: &[f32], range: Option<(f32, f32)>) -> Vec<u8> {
    let valid = |d: f32| d.is_finite() && d > 0.0;
    let (near, far) = range.unwrap_or_else(|| {
        metres
            .iter()
            .copied()
            .filter(|&d| valid(d))
            .fold((f32::INFINITY, 0f32), |(n, f), d| (n.min(d), f.max(d)))
    });
    if !(valid(near) && valid(far) && near < far) {
        return vec![0; metres.len()];
    }
    let (inv_near, inv_far) = (1.0 / near, 1.0 / far);
    metres
        .iter()
        .map(|&d| {
            if !valid(d) {
                return 0;
            }
            let n = ((1.0 / d - inv_far) / (inv_near - inv_far)).clamp(0.0, 1.0);
            (n * 255.0).round() as u8
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A take's log as the phone writes it: `depth.json` from the first map, a line a map, the maps packed where
    /// that is smaller.
    fn write_log(dir: &Path, maps: &[(f64, Vec<f32>, bool)], width: usize, height: usize) {
        let about = serde_json::json!({
            "what": "depth maps recorded beside the take",
            "width": width, "height": height, "bin": BIN, "index": INDEX,
            "calibration": {
                "fx": 213.5, "fy": 213.5, "cx": 160.0, "cy": 120.0, "referenceDimensions": [320.0, 240.0],
                "extrinsicColumns": [[1, 0, 0], [0, 1, 0], [0, 0, 1], [12.5, -3.0, 0.0]],
                "pixelSizeMillimetres": 0.0046, "lensDistortionCenter": [160.2, 119.8],
                "lensDistortionLookupTable": [0.0, 0.001, 0.004], "inverseLensDistortionLookupTable": [0.0, -0.001, -0.004],
            },
        });
        std::fs::write(dir.join(ABOUT), serde_json::to_vec(&about).unwrap()).unwrap();
        let mut bin = File::create(dir.join(BIN)).unwrap();
        let mut index = File::create(dir.join(INDEX)).unwrap();
        let mut offset = 0u64;
        for (n, (t, metres, pack)) in maps.iter().enumerate() {
            let raw: Vec<u8> = metres
                .iter()
                .flat_map(|&m| half::f16::from_f32(m).to_le_bytes())
                .collect();
            let (stored, packing) = if *pack {
                let mut e =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(5));
                e.write_all(&raw).unwrap();
                (e.finish().unwrap(), "deflate")
            } else {
                (raw, "none")
            };
            bin.write_all(&stored).unwrap();
            let line = serde_json::json!({
                "n": n, "t": t, "offset": offset, "bytes": stored.len(), "packing": packing,
                "width": width, "height": height, "quality": "high", "accuracy": "absolute", "filtered": false,
            });
            writeln!(index, "{line}").unwrap();
            offset += stored.len() as u64;
        }
    }

    #[test]
    fn a_log_reads_back_as_the_phone_wrote_it() {
        let dir = tempfile::tempdir().unwrap();
        let (w, h) = (4, 3);
        let first: Vec<f32> = (0..w * h).map(|i| 0.5 + i as f32 * 0.25).collect();
        let second: Vec<f32> = (0..w * h).map(|i| 3.0 - i as f32 * 0.125).collect();
        write_log(
            dir.path(),
            &[(10.0, first.clone(), true), (10.5, second.clone(), false)],
            w,
            h,
        );

        let log = DepthLog::open(dir.path()).unwrap().expect("a log");
        assert_eq!((log.about.width, log.about.height), (w, h));
        let cal = log.about.calibration.as_ref().expect("the calibration");
        assert_eq!(
            (cal.fx, cal.cx, cal.reference_dimensions),
            (213.5, 160.0, [320.0, 240.0])
        );
        assert_eq!(cal.extrinsic_columns[3], [12.5, -3.0, 0.0]);
        assert_eq!(cal.lens_distortion_lookup_table.len(), 3);
        assert_eq!(log.maps.len(), 2);
        assert_eq!(
            (log.maps[0].packing.as_str(), log.maps[1].packing.as_str()),
            ("deflate", "none")
        );
        assert_eq!(log.maps[1].offset, log.maps[0].bytes);

        // Half floats hold these exactly.
        assert_eq!(log.metres(&log.maps[0]).unwrap(), first);
        assert_eq!(log.metres(&log.maps[1]).unwrap(), second);
        assert_eq!(log.nearest(10.2).unwrap().n, 0);
        assert_eq!(log.nearest(10.3).unwrap().n, 1);
        assert_eq!(log.nearest(99.0).unwrap().n, 1);
    }

    #[test]
    fn a_take_without_depth_is_none_and_a_short_map_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(DepthLog::open(dir.path()).unwrap().is_none());
        write_log(dir.path(), &[(1.0, vec![1.0; 6], false)], 3, 2);
        let mut log = DepthLog::open(dir.path()).unwrap().unwrap();
        log.maps[0].width = 4; // the index says more readings than the bytes hold
        assert!(log.metres(&log.maps[0]).is_err());
        log.maps[0].width = 3;
        log.maps[0].packing = "lz4".into();
        assert!(log.metres(&log.maps[0]).is_err());
    }

    #[test]
    fn nearness_puts_the_nearest_at_255_the_farthest_at_0_and_no_reading_farthest() {
        let metres = [1.0, 2.0, 4.0, f32::NAN, 0.0, f32::INFINITY];
        let n = nearness(&metres, None);
        // Inverse depth over the map's own 1…4 m: 1/2 m sits a third of the way from far to near.
        assert_eq!(n, [255, 85, 0, 0, 0, 0]);
        // A range of the caller's: 1 m is past the near end, 4 m past the far one.
        assert_eq!(nearness(&metres, Some((2.0, 3.0))), [255, 255, 0, 0, 0, 0]);
        // Nothing to place: a flat map, or none, is all far.
        assert_eq!(nearness(&[2.0, 2.0], None), [0, 0]);
        assert_eq!(nearness(&[], None), Vec::<u8>::new());
        assert_eq!(nearness(&[f32::NAN], None), [0]);
    }
}
