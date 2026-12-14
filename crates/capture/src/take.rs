// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A take folder as the phone writes it (tonality-nle's docs/CAPTURE.md, "A take folder"): the mosaic's movie, its
//! layout in `mosaic.json` and each frame's gain and colour matrix in `mosaic-frames.jsonl`. The movie is named in
//! the layout (`movie`, `yyyyMMdd-HHmmss.mosaic` since 2026-12-12), else `mosaic.mov`. The names and fields are
//! `MosaicCodec.swift`'s (`MosaicLayout`, `MosaicFrame`, tonalite-ios's Capture); a change there is a change here.

use crate::develop::Chroma;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tonality_capture_shaders::MosaicParams;

pub const LAYOUT_NAME: &str = "mosaic.json";
/// The movie's name in a take written before the layout named it (`MosaicLayout::movie`).
pub const MOVIE_NAME: &str = "mosaic.mov";
pub const FRAMES_NAME: &str = "mosaic-frames.jsonl";

fn full_scale() -> f32 {
    4095.0
}
fn luma_range() -> [f32; 2] {
    [64.0, 940.0]
}
fn chroma_range() -> [f32; 2] {
    [64.0, 960.0]
}
fn develop_scale() -> f32 {
    16.0
}
fn version() -> u32 {
    1
}

/// How a take's mosaic is packed into its movie: `mosaic.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MosaicLayout {
    #[serde(default = "version")]
    pub version: u32,
    /// The sensor's frame: 4224 × 3024 for the main camera.
    pub sensor_width: u32,
    pub sensor_height: u32,
    /// `ProResRAW_BayerPattern`: 3, BGGR.
    pub pattern: u32,
    /// The camera's levels, as its frames give them.
    pub black: f32,
    pub white: f32,
    #[serde(default = "full_scale")]
    pub full_scale: f32,
    /// Where the square root starts, in sensels; absent (0) in a version 1 take.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve_zero: Option<f32>,
    #[serde(default = "luma_range")]
    pub luma_range: [f32; 2],
    #[serde(default = "chroma_range")]
    pub chroma_range: [f32; 2],
    /// `values` or `differences`; absent (`values`) before version 3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chroma: Option<String>,
    /// `picture` (version 4): every sensel where the sensor has it, on a luma plane the sensor's size, with a neutral
    /// 4:2:0 chroma plane, a grey picture any player shows; absent: the four Bayer planes in 4:2:2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difference_knee: Option<f32>,
    /// What the develop multiplies the sensels by: 16 puts the camera's 16 and 4095 at 256 and 65520.
    #[serde(default = "develop_scale")]
    pub develop_scale: f32,
    pub fps: u32,
    /// The rate the developed movie plays at, when not `fps`: a take recorded slower than it plays (undercranked:
    /// what moves goes faster) or faster (overcranked: slower). The mosaic keeps the frames' own times and the sound;
    /// the developed movie has no sound then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playback_fps: Option<u32>,
    /// Degrees clockwise a player turns the picture upright.
    #[serde(default)]
    pub rotation: i32,
    /// The movie: twice a Bayer plane wide, one plane tall.
    pub movie_width: u32,
    pub movie_height: u32,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bits_per_second: u64,
    #[serde(default)]
    pub packing: String,
    /// The mosaic movie's name in the take (`20261213-101530.mosaic`): `.mosaic`, so that no player or library
    /// takes it for a movie to show. Absent in a take written before then: `mosaic.mov`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movie: Option<String>,
}

impl MosaicLayout {
    /// The mosaic movie's name in the take: the layout's, if it is a plain file name, else `mosaic.mov`.
    pub fn movie_name(&self) -> Result<&str> {
        match self.movie.as_deref() {
            None => Ok(MOVIE_NAME),
            Some(name)
                if !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\']) =>
            {
                Ok(name)
            }
            Some(name) => bail!("the layout names its movie {name:?}, not a file of the take"),
        }
    }

    /// The rate the developed movie plays at.
    pub fn plays_at(&self) -> u32 {
        self.playback_fps.filter(|&r| r > 0).unwrap_or(self.fps)
    }

    /// A layout as the phone writes it for a sensor of that size, with the present curve (version 3).
    pub fn new(sensor: [u32; 2], black: f32, white: f32, fps: u32, differences: bool) -> Self {
        Self {
            version: 3,
            sensor_width: sensor[0],
            sensor_height: sensor[1],
            pattern: 3,
            black,
            white,
            full_scale: full_scale(),
            curve_zero: Some((black - 6.0).max(0.0)),
            luma_range: luma_range(),
            chroma_range: if differences {
                [4.0, 1020.0]
            } else {
                chroma_range()
            },
            chroma: Some(if differences { "differences" } else { "values" }.to_string()),
            arrangement: None,
            difference_knee: differences.then_some(384.0),
            develop_scale: develop_scale(),
            fps,
            playback_fps: None,
            rotation: 0,
            movie_width: sensor[0],
            movie_height: sensor[1] / 2,
            codec: "hevc422".to_string(),
            bits_per_second: 0,
            packing: String::new(),
            movie: None,
        }
    }

    /// The mosaic as a picture (`arrangement`), as the phone records it with Settings, The mosaic: as a picture.
    pub fn picture_of(sensor: [u32; 2], black: f32, white: f32, fps: u32) -> Self {
        let mut l = Self::new(sensor, black, white, fps, false);
        (l.version, l.arrangement, l.chroma) = (4, Some("picture".to_string()), None);
        (l.movie_height, l.codec) = (sensor[1], "hevc".to_string());
        l
    }

    pub fn read(take: &Path) -> Result<Self> {
        let path = take.join(LAYOUT_NAME);
        let layout: Self = serde_json::from_slice(
            &std::fs::read(&path).with_context(|| path.display().to_string())?,
        )
        .with_context(|| path.display().to_string())?;
        layout.check()?;
        Ok(layout)
    }

    /// What this developer can read: the phone's BGGR, packed two planes wide and one tall.
    pub fn check(&self) -> Result<()> {
        if self.pattern != 3 {
            bail!(
                "Bayer pattern {} has not been checked; only 3 (BGGR) has",
                self.pattern
            );
        }
        if self.version > 4 {
            bail!(
                "a version {} mosaic is newer than this developer (4)",
                self.version
            );
        }
        if let Some(a) = &self.arrangement
            && a != "planes"
            && a != "picture"
        {
            bail!("the mosaic is arranged as {a:?}, which this developer does not know");
        }
        if !self.sensor_width.is_multiple_of(4) || !self.sensor_height.is_multiple_of(4) {
            bail!(
                "a {} × {} sensor does not give Bayer planes of even size",
                self.sensor_width,
                self.sensor_height
            );
        }
        let rows = if self.picture() {
            self.sensor_height
        } else {
            self.sensor_height / 2
        };
        if self.movie_width != self.sensor_width || self.movie_height != rows {
            bail!(
                "a {} × {} movie is not the mosaic of a {} × {} sensor",
                self.movie_width,
                self.movie_height,
                self.sensor_width,
                self.sensor_height
            );
        }
        if let Some(c) = &self.chroma
            && c != "values"
            && c != "differences"
        {
            bail!("the chroma plane holds {c:?}, which this developer does not know");
        }
        Ok(())
    }

    pub fn differences(&self) -> bool {
        !self.picture() && self.chroma.as_deref() == Some("differences")
    }

    /// The mosaic as a picture, every sensel where the sensor has it.
    pub fn picture(&self) -> bool {
        self.arrangement.as_deref() == Some("picture")
    }

    /// The movie's chroma: 4:2:2 for the four planes, 4:2:0 for the picture.
    pub fn movie_chroma(&self) -> Chroma {
        if self.picture() {
            Chroma::C420
        } else {
            Chroma::C422
        }
    }

    /// The bytes of a decoded frame of the movie, as the kernels read it: the luma plane, then the chroma plane's
    /// pairs.
    pub fn movie_frame_bytes(&self) -> usize {
        self.movie_chroma()
            .frame_bytes([self.movie_width, self.movie_height])
    }

    /// Each Bayer plane: half the sensor.
    pub fn plane_size(&self) -> [u32; 2] {
        [self.sensor_width / 2, self.sensor_height / 2]
    }

    /// Where Tonalité's ingest starts reading: the first red sensel (it expects the RGGB phase).
    pub const ORIGIN: [u32; 2] = [1, 1];

    /// The developed frame: the sensor's from `ORIGIN`, even in both directions.
    pub fn developed_size(&self) -> [u32; 2] {
        [
            (self.sensor_width - Self::ORIGIN[0]) / 2 * 2,
            (self.sensor_height - Self::ORIGIN[1]) / 2 * 2,
        ]
    }

    /// The levels of the sensels the develop reads: the camera's times `develop_scale`.
    pub fn levels(&self) -> (f32, f32) {
        (
            self.black * self.develop_scale,
            self.white * self.develop_scale,
        )
    }

    /// `MosaicParams` (`shaders/uniforms/mosaic_params.wgsl`): for packing as they are; for unpacking, the sensel
    /// written first and the size written.
    pub fn params(&self, origin: [u32; 2], out_size: [u32; 2]) -> MosaicParams {
        MosaicParams {
            plane_size: self.plane_size(),
            origin,
            out_size,
            full_scale: self.full_scale,
            out_scale: self.develop_scale,
            luma_range: self.luma_range,
            chroma_range: self.chroma_range,
            curve_zero: self.curve_zero.unwrap_or(0.0),
            differences: u32::from(self.differences()),
            difference_knee: self.difference_knee.unwrap_or(0.0),
            picture: u32::from(self.picture()),
        }
    }
}

/// What the develop needs of each frame that its picture does not keep: a line of `mosaic-frames.jsonl`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MosaicFrame {
    /// The frame's time in the movie, seconds from its first frame.
    pub t: f64,
    /// `ProResRAW_GainFactor`: what the camera multiplies the sensor's values by for a normal exposure.
    pub gain: f32,
    /// `ProResRAW_ColorMatrix`: white-balanced camera RGB → XYZ (D65), row-major.
    pub matrix: [f32; 9],
}

impl MosaicFrame {
    /// A frame with nothing said about it: no gain, camera RGB taken as XYZ.
    pub fn plain(t: f64) -> Self {
        Self {
            t,
            gain: 1.0,
            matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// A take: its folder, its layout and its frames' lines (none if the file is missing).
#[derive(Clone, Debug)]
pub struct Take {
    pub folder: PathBuf,
    pub layout: MosaicLayout,
    pub frames: Vec<MosaicFrame>,
    cursor: usize,
}

impl Take {
    pub fn open(folder: &Path) -> Result<Self> {
        let layout = MosaicLayout::read(folder)?;
        let name = layout.movie_name()?;
        if !folder.join(name).is_file() {
            bail!("{} has no {name}", folder.display());
        }
        let frames = match std::fs::read_to_string(folder.join(FRAMES_NAME)) {
            Ok(text) => text
                .lines()
                .filter_map(|l| serde_json::from_str(l).ok())
                .collect(),
            Err(_) => Vec::new(),
        };
        Ok(Self {
            folder: folder.to_path_buf(),
            layout,
            frames,
            cursor: 0,
        })
    }

    pub fn movie(&self) -> PathBuf {
        self.folder
            .join(self.layout.movie_name().unwrap_or(MOVIE_NAME))
    }

    /// The frame's line whose time is nearest `t`, as the phone's develop chooses it; the frames come in order,
    /// so the search moves forward.
    pub fn nearest(&mut self, t: f64) -> MosaicFrame {
        if self.frames.is_empty() {
            return MosaicFrame::plain(t);
        }
        let f = &self.frames;
        self.cursor = self.cursor.min(f.len() - 1);
        while self.cursor > 0 && f[self.cursor].t > t {
            self.cursor -= 1;
        }
        while self.cursor + 1 < f.len()
            && (f[self.cursor + 1].t - t).abs() <= (f[self.cursor].t - t).abs()
        {
            self.cursor += 1;
        }
        f[self.cursor].clone()
    }

    /// The folders under `root`, three deep at most, that hold a take, in order of their paths.
    pub fn find(root: &Path) -> Vec<PathBuf> {
        fn scan(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
            if depth > 3 {
                return;
            }
            let movie = MosaicLayout::read(dir)
                .ok()
                .and_then(|l| l.movie_name().ok().map(|n| dir.join(n)));
            if movie.is_some_and(|m| m.is_file()) {
                out.push(dir.to_path_buf());
            }
            let Ok(items) = std::fs::read_dir(dir) else {
                return;
            };
            for item in items.flatten() {
                if item.path().is_dir() {
                    scan(&item.path(), depth + 1, out);
                }
            }
        }
        let mut out = Vec::new();
        scan(root, 0, &mut out);
        out.sort();
        out
    }
}

/// A 'btp2' frame's sensels, as the phone's `ref/frameNNNNN.bin` keeps them: two sensels in three bytes, the
/// first's high eight bits, the second's, then both low nibbles, the first's in the low half
/// (tonality-nle's docs/research/OPEN-GATE.md, "The frames: format").
pub fn btp2_unpack(
    bytes: &[u8],
    width: usize,
    height: usize,
    bytes_per_row: usize,
) -> Result<Vec<u16>> {
    if bytes_per_row * 2 < width * 3 || bytes.len() < bytes_per_row * height {
        bail!(
            "{} bytes in rows of {bytes_per_row} do not hold {width} × {height} sensels",
            bytes.len()
        );
    }
    let mut out = vec![0u16; width * height];
    for y in 0..height {
        let row = &bytes[y * bytes_per_row..][..width * 3 / 2];
        for (k, c) in row.as_chunks::<3>().0.iter().enumerate() {
            out[y * width + 2 * k] = (u16::from(c[0]) << 4) | u16::from(c[2] & 15);
            out[y * width + 2 * k + 1] = (u16::from(c[1]) << 4) | u16::from(c[2] >> 4);
        }
    }
    Ok(out)
}

/// Sensels of 12 bits, packed as the camera packs a 'btp2' frame: rows of `width * 3 / 2` bytes.
pub fn btp2_pack(sensels: &[u16], width: usize) -> Vec<u8> {
    assert!(width.is_multiple_of(8) && sensels.len().is_multiple_of(width));
    let mut out = Vec::with_capacity(sensels.len() * 3 / 2);
    for pair in sensels.as_chunks::<2>().0 {
        let (a, b) = (pair[0].min(4095), pair[1].min(4095));
        out.push((a >> 4) as u8);
        out.push((b >> 4) as u8);
        out.push(((a & 15) | ((b & 15) << 4)) as u8);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn btp2_packs_and_unpacks() {
        let sensels: Vec<u16> = (0..16 * 4).map(|i| (i * 67 % 4096) as u16).collect();
        let bytes = btp2_pack(&sensels, 16);
        assert_eq!(bytes.len(), 16 * 4 * 3 / 2);
        // The first two sensels, 0 and 67: their high bytes, then both low nibbles, the first's in the low half.
        assert_eq!(bytes[..3], [0, 67 >> 4, (67 & 15) << 4]);
        assert_eq!(btp2_unpack(&bytes, 16, 4, 24).unwrap(), sensels);
        assert!(btp2_unpack(&bytes, 16, 5, 24).is_err());
    }

    #[test]
    fn a_layout_is_read_as_the_phone_writes_it() {
        // `MosaicLayout.write` in MosaicCodec.swift: sorted keys, the optional ones present since version 3.
        let phone = r#"{"bitsPerSecond":400000000,"black":16,"chroma":"differences","chromaRange":[4,1020],
            "codec":"hevc422","curveZero":10,"developScale":16,"differenceKnee":384,"fps":30,"fullScale":4095,
            "lumaRange":[64,940],"movieHeight":1512,"movieWidth":4224,"packing":"…","pattern":3,"rotation":90,
            "sensorHeight":3024,"sensorWidth":4224,"version":3,"white":4095}"#;
        let l: MosaicLayout = serde_json::from_str(phone).unwrap();
        assert_eq!(l.movie_name().unwrap(), MOVIE_NAME);
        l.check().unwrap();
        assert!(l.differences());
        assert_eq!(l.plane_size(), [2112, 1512]);
        assert_eq!(l.developed_size(), [4222, 3022]);
        assert_eq!(l.levels(), (256.0, 65520.0));
        let mut same = MosaicLayout::new([4224, 3024], 16.0, 4095.0, 30, true);
        (same.rotation, same.bits_per_second) = (90, 400_000_000);
        same.packing = "…".to_string();
        assert_eq!(l, same);

        // A version 1 take: no zero for the curve, no word on the chroma plane.
        let old = r#"{"black":16,"white":4095,"codec":"hevc422","fps":30,"movieHeight":1512,"movieWidth":4224,
            "pattern":3,"rotation":0,"sensorHeight":3024,"sensorWidth":4224,"version":1}"#;
        let l: MosaicLayout = serde_json::from_str(old).unwrap();
        l.check().unwrap();
        assert!(!l.differences());
        assert_eq!(l.params([0; 2], [0; 2]).curve_zero, 0.0);

        let mut other = same.clone();
        other.pattern = 0;
        assert!(other.check().is_err());
        assert_eq!(same.plays_at(), 30);

        // Undercranked: recorded at 6 frames a second, played at 24.
        let fast = phone.replace(r#""fps":30,"#, r#""fps":6,"playbackFps":24,"#);
        let l: MosaicLayout = serde_json::from_str(&fast).unwrap();
        assert_eq!((l.fps, l.playback_fps, l.plays_at()), (6, Some(24), 24));
    }

    #[test]
    fn the_nearest_line_is_found_in_either_direction() {
        let mut take = Take {
            folder: PathBuf::new(),
            layout: MosaicLayout::new([64, 64], 16.0, 4095.0, 30, false),
            frames: (0..5)
                .map(|i| MosaicFrame {
                    gain: i as f32,
                    ..MosaicFrame::plain(f64::from(i) / 30.0)
                })
                .collect(),
            cursor: 0,
        };
        assert_eq!(take.nearest(0.0).gain, 0.0);
        assert_eq!(take.nearest(0.07).gain, 2.0);
        assert_eq!(take.nearest(9.0).gain, 4.0);
        assert_eq!(take.nearest(0.03).gain, 1.0);
        take.frames.clear();
        assert_eq!(take.nearest(1.0).gain, 1.0);
    }

    /// A take since 2026-12-12 names its movie (`.mosaic`); one before has `mosaic.mov`; a name that leaves the take
    /// is refused.
    #[test]
    fn the_movie_is_the_one_the_layout_names() {
        let dir =
            std::env::temp_dir().join(format!("tonality-capture-take-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut layout = MosaicLayout::new([64, 64], 16.0, 4095.0, 30, false);
        layout.movie = Some("20261213-101530.mosaic".into());
        std::fs::write(dir.join(LAYOUT_NAME), serde_json::to_vec(&layout).unwrap()).unwrap();
        assert!(Take::open(&dir).is_err(), "its movie isn't there yet");
        std::fs::write(dir.join("20261213-101530.mosaic"), b"x").unwrap();
        let take = Take::open(&dir).unwrap();
        assert_eq!(take.movie(), dir.join("20261213-101530.mosaic"));
        assert_eq!(Take::find(&dir), std::slice::from_ref(&dir));
        for bad in ["../x.mosaic", ".hidden", "a/b.mosaic", ""] {
            layout.movie = Some(bad.into());
            assert!(layout.movie_name().is_err(), "{bad:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
