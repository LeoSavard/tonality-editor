// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A panorama as Tonalité for iPhone packages it (docs/research/multi-frame-and-denoise.md, "A phone's panorama";
//! tonalite-ios, docs/PANORAMA.md, "The package"): a folder with a mosaic DNG for each direction (a burst of the
//! sensor's frames merged on the mosaic, or one frame), the burst's own frames when they were kept, the phone's
//! motion over the capture (`motion.csv`), and `panorama.json`, which says where each frame looked, with which
//! lens, how it was exposed and focused, what the survey planned and what the guide asked for. Everything a merge
//! needs is in the folder, so it can be carried on here from the sensor's frames.
//!
//! `contract/phone/panorama.json` and `panorama-motion.csv` are the phone's own examples, read by the tests below.
//!
//! Directions are the phone's: the world has z up, against gravity, x and y level wherever the motion started; a
//! camera has x along the sensor's rows, y down its columns, z out of the lens, the frame as the sensor reads it. A
//! rotation takes a world direction to the camera's, as `pano`'s do.

use crate::linalg::{self, M3};
use serde::Deserialize;
use std::path::Path;

/// The record's name in a panorama's folder.
pub const FILE: &str = "panorama.json";

/// A rotation as the phone writes one: nine numbers, row-major.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Rotation {
    pub m: [f64; 9],
}

impl Rotation {
    pub fn matrix(&self) -> M3 {
        std::array::from_fn(|i| std::array::from_fn(|j| self.m[i * 3 + j]))
    }
}

/// One of the sensor's frames in a direction's burst.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BurstFrame {
    /// Its DNG in the folder, when the burst's frames were kept.
    pub file: Option<String>,
    pub time: f64,
    pub exposure_seconds: Option<f64>,
    pub iso: Option<f64>,
    /// Where the camera looked at the middle of its exposure, by the phone's motion.
    pub rotation: Option<Rotation>,
    /// The fastest the phone turned over its exposure, radians a second.
    pub angular_speed: Option<f64>,
}

/// How a direction's burst was merged on the phone.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Merged {
    pub frames: usize,
    pub reference: usize,
    /// The frames' worth of light held, on average over the picture.
    pub effective: f64,
    /// The sensor's noise as the burst measured it: a sensel's variance is a · x + b, in the sensor's levels.
    pub noise: Option<[f64; 2]>,
}

/// One direction of the panorama.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub file: String,
    pub width: usize,
    pub height: usize,
    /// On the phone's clock, seconds: the motion's clock.
    pub time: f64,
    pub exposure_seconds: Option<f64>,
    pub iso: Option<f64>,
    pub focal_length35: Option<f64>,
    /// The camera's intrinsic matrix for this frame, row-major 3 × 3, in pixels of the frame.
    pub intrinsics: Option<[f64; 9]>,
    /// Across the frame's width, degrees.
    pub field_of_view: Option<f64>,
    /// World to camera, from the phone's motion at the middle of the exposure.
    pub rotation: Rotation,
    /// The same in degrees, for reading.
    #[serde(default)]
    pub yaw: f64,
    #[serde(default)]
    pub pitch: f64,
    /// Where the lens was focused: 0 nearest to 1 farthest.
    pub lens_position: Option<f64>,
    pub angular_speed: Option<f64>,
    /// The blur the phone's turning gave the frame, pixels.
    pub blur_pixels: Option<f64>,
    /// The guide's point it was taken for.
    pub target: Option<usize>,
    pub burst: Option<Vec<BurstFrame>>,
    pub merged: Option<Merged>,
}

impl Frame {
    /// The lens's focal length in pixels of the frame: the intrinsics', else from the field of view.
    pub fn focal_pixels(&self) -> Option<f64> {
        self.intrinsics
            .map(|k| k[0])
            .or_else(|| {
                let half = self.field_of_view?.to_radians() / 2.0;
                Some(self.width as f64 / 2.0 / half.tan())
            })
            .filter(|f| f.is_finite() && *f > 0.0)
    }

    /// The same in half-diagonals of the frame, as `pano::Lens` counts it.
    pub fn focal(&self) -> Option<f64> {
        Some(self.focal_pixels()? / (0.5 * (self.width as f64).hypot(self.height as f64)))
    }

    /// The optical centre, 0…1 of the frame's width and height, when the intrinsics say.
    pub fn center(&self) -> Option<[f64; 2]> {
        let k = self.intrinsics?;
        Some([k[2] / self.width as f64, k[5] / self.height as f64])
    }

    /// The burst's own frames, when all of them were kept: what the direction can be merged from again.
    pub fn kept(&self) -> Vec<&str> {
        let files: Vec<&str> = self
            .burst
            .iter()
            .flatten()
            .filter_map(|b| b.file.as_deref())
            .collect();
        if files.len() >= 2 && files.len() == self.burst.as_ref().map_or(0, Vec::len) {
            files
        } else {
            vec![]
        }
    }
}

/// What the camera held for every frame, and from what (`survey`, `first`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    pub exposure_seconds: Option<f64>,
    pub iso: Option<f64>,
    pub lens_position: Option<f64>,
    pub white_balance_gains: Option<Vec<f64>>,
    pub from: String,
}

/// The phone's motion over the capture: its file in the folder.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct MotionFile {
    pub file: String,
    /// The clock its times and the frames' are on.
    pub clock: String,
    /// Core Motion's reference frame.
    pub reference: String,
    pub samples: Option<usize>,
    /// Samples a second, as they came.
    pub rate: Option<f64>,
}

/// The guide the frames were taken by: the sphere's points and what spaced them. Degrees.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Guide {
    pub across: f64,
    pub up: f64,
    pub overlap: f64,
    pub yaw: Option<f64>,
    pub half_across: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    /// Each point's yaw and pitch.
    pub targets: Vec<Vec<f64>>,
}

/// The part of the sphere a survey looked at. Radians.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Extent {
    pub yaw: f64,
    pub half_across: f64,
    pub low: f64,
    pub high: f64,
}

/// What the survey before the capture asked of it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub exposure_seconds: f64,
    pub iso: f64,
    pub lens_position: Option<f64>,
    /// Frames of that exposure in each direction.
    pub burst: usize,
    pub overlap: f64,
    pub extent: Option<Extent>,
    pub scene_stops: f64,
    pub blur_pixels: f64,
    pub parallax_pixels: Option<f64>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// `panorama.json`. Version 2 added the survey, what was held, the guide, the bursts and the motion's file; a
/// version 1 record has none of them.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub version: u32,
    /// When, ISO 8601.
    pub taken: String,
    /// `main`, `ultraWide` or `telephoto`.
    pub lens: String,
    pub exposure_held: bool,
    pub frames: Vec<Frame>,
    #[serde(default)]
    pub notes: Vec<String>,
    pub device: Option<String>,
    pub held: Option<Held>,
    pub motion: Option<MotionFile>,
    pub guide: Option<Guide>,
    pub survey: Option<Plan>,
}

/// The name the phone writes its own merge of the package in `folder` under, beside the frames.
pub fn finished_name(folder: &Path) -> Option<String> {
    Some(format!("merged_{}.dng", folder.file_name()?.to_str()?))
}

/// The phone's own merge of the package in `folder`, where it is there: the picture it made, whole.
pub fn finished(folder: &Path) -> Option<std::path::PathBuf> {
    Some(folder.join(finished_name(folder)?)).filter(|f| f.is_file())
}

/// A name the record gives a file: one of the folder's own, never a path out of it.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

impl Package {
    /// The record's text. A file it names that is not a plain name of the folder's is refused: the record comes
    /// from a device, and its files are read from wherever it says.
    pub fn parse(text: &str) -> Result<Self, String> {
        let p: Package =
            serde_json::from_str(text).map_err(|e| format!("{FILE} does not read: {e}"))?;
        if p.version == 0 || p.version > 2 {
            return Err(format!(
                "{FILE} is version {}: this server reads 1 and 2",
                p.version
            ));
        }
        if let Some(bad) = p.files().into_iter().find(|f| !plain(f)) {
            return Err(format!(
                "{FILE} names {bad:?}, which is not a file of its folder"
            ));
        }
        for f in &p.frames {
            if f.width < 2 || f.height < 2 {
                return Err(format!(
                    "{}: {} × {} is no frame",
                    f.file, f.width, f.height
                ));
            }
            let m = f.rotation.matrix();
            let d = linalg::mul(&m, &linalg::transpose(&m));
            let off = (0..3)
                .flat_map(|i| (0..3).map(move |j| (i, j)))
                .map(|(i, j)| (d[i][j] - linalg::I3[i][j]).abs())
                .fold(0.0, f64::max);
            if off.is_nan() || off >= 1e-3 {
                return Err(format!("{}: its rotation is not one", f.file));
            }
        }
        Ok(p)
    }

    pub fn read(folder: &Path) -> Result<Self, String> {
        let path = folder.join(FILE);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text)
    }

    /// Every file the record names, in the folder: itself, the motion, each direction's DNG and its kept frames.
    pub fn files(&self) -> Vec<String> {
        let mut out = vec![FILE.to_string()];
        out.extend(self.motion.iter().map(|m| m.file.clone()));
        for f in &self.frames {
            out.push(f.file.clone());
            out.extend(f.burst.iter().flatten().filter_map(|b| b.file.clone()));
        }
        out
    }

    /// The files a merge needs: those, but for the bursts' kept frames, which each direction's DNG was merged from
    /// already and the server's own merge takes where they are all there.
    pub fn needed(&self) -> Vec<String> {
        let mut out = vec![FILE.to_string()];
        out.extend(self.motion.iter().map(|m| m.file.clone()));
        out.extend(self.frames.iter().map(|f| f.file.clone()));
        out
    }

    /// The phone's motion, from the folder; `None` when the record names none or the file has no sample.
    pub fn motion(&self, folder: &Path) -> Option<Motion> {
        let text = std::fs::read_to_string(folder.join(&self.motion.as_ref()?.file)).ok()?;
        Some(Motion::parse(&text)).filter(|m| !m.samples.is_empty())
    }
}

/// One reading of the phone's motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// On the frames' clock, seconds.
    pub time: f64,
    /// Where the back camera looked: world to camera.
    pub rotation: M3,
    /// How fast the phone turned, radians a second.
    pub speed: f64,
}

/// The phone's motion over a capture: `motion.csv`, Core Motion's device motion as it came (a hundred a second).
#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub samples: Vec<Sample>,
}

/// The phone's axes (x right and y up holding it upright, z towards whoever holds it) to the back camera's sensor:
/// the sensor's rows run down the phone, its columns from right to left, and it looks away.
const PHONE_TO_BACK_CAMERA: M3 = [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];

impl Motion {
    /// The file's text: comment lines (`#`), the columns' names, then a row a sample. A row that does not read is
    /// skipped; a file without the columns needed gives no samples.
    pub fn parse(text: &str) -> Self {
        const NEEDED: [&str; 11] = [
            "t", "qw", "qx", "qy", "qz", "rot_x", "rot_y", "rot_z", "grav_x", "grav_y", "grav_z",
        ];
        let mut samples: Vec<Sample> = vec![];
        let mut at: Option<Vec<usize>> = None;
        for line in text
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        {
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let Some(at) = &at else {
                let found: Vec<usize> = NEEDED
                    .iter()
                    .filter_map(|n| cells.iter().position(|c| c == n))
                    .collect();
                if found.len() != NEEDED.len() {
                    return Self::default();
                }
                at = Some(found);
                continue;
            };
            let v: Vec<f64> = at
                .iter()
                .filter_map(|&i| cells.get(i)?.parse().ok())
                .filter(|v: &f64| v.is_finite())
                .collect();
            if v.len() != NEEDED.len() {
                continue;
            }
            // In order: a row older than the last is dropped (a file may repeat one).
            if samples.last().is_some_and(|l| v[0] <= l.time) {
                continue;
            }
            // Core Motion's attitude, read whichever way round takes the world's down to where the phone measures
            // gravity (its documentation does not say which, and a check costs nothing).
            let r = linalg::from_quaternion([v[1], v[2], v[3], v[4]]);
            let fit = |r: &M3| linalg::dot(linalg::mulv(r, [0.0, 0.0, -1.0]), [v[8], v[9], v[10]]);
            let rt = linalg::transpose(&r);
            let phone = if fit(&r) >= fit(&rt) { r } else { rt };
            samples.push(Sample {
                time: v[0],
                rotation: linalg::mul(&PHONE_TO_BACK_CAMERA, &phone),
                speed: (v[5] * v[5] + v[6] * v[6] + v[7] * v[7]).sqrt(),
            });
        }
        Self { samples }
    }

    /// Where the back camera looked at `time`: between the two samples around it, along the shortest turn; the
    /// nearest sample's within a tenth of a second beyond either end; else `None`.
    pub fn rotation_at(&self, time: f64) -> Option<M3> {
        const REACH: f64 = 0.1;
        let (first, last) = (self.samples.first()?, self.samples.last()?);
        if time <= first.time {
            return (first.time - time <= REACH).then_some(first.rotation);
        }
        if time >= last.time {
            return (time - last.time <= REACH).then_some(last.rotation);
        }
        let i = self.samples.partition_point(|s| s.time < time);
        let (a, b) = (&self.samples[i - 1], &self.samples[i]);
        // A gap in the samples (the app in the background) is not bridged.
        if b.time - a.time > REACH {
            return Some(if (time - a.time).abs() < (time - b.time).abs() {
                a.rotation
            } else {
                b.rotation
            });
        }
        let share = (time - a.time) / (b.time - a.time).max(1e-9);
        let turn =
            linalg::rotation_vector(&linalg::mul(&b.rotation, &linalg::transpose(&a.rotation)));
        Some(linalg::mul(
            &linalg::rodrigues(turn.map(|c| c * share)),
            &a.rotation,
        ))
    }

    /// How far the camera turned from `start` to `end`, radians: what a frame exposed over that span is blurred by.
    pub fn turned(&self, start: f64, end: f64) -> Option<f64> {
        let (a, b) = (self.rotation_at(start)?, self.rotation_at(end)?);
        Some(linalg::norm(linalg::rotation_vector(&linalg::mul(
            &b,
            &linalg::transpose(&a),
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contract(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/phone")
            .join(name);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn apart(a: &M3, b: &M3) -> f64 {
        linalg::norm(linalg::rotation_vector(&linalg::mul(
            a,
            &linalg::transpose(b),
        )))
    }

    /// The phone's example with every field it writes (`contract/phone/panorama.json`, made by its `StillTests`).
    #[test]
    fn the_phones_package_is_read_whole() {
        let p = Package::parse(&contract("panorama.json")).unwrap();
        assert_eq!(
            (p.version, p.lens.as_str(), p.exposure_held),
            (2, "main", true)
        );
        assert_eq!(p.device.as_deref(), Some("iPhone18,1"));
        assert_eq!(
            p.files(),
            [
                "panorama.json",
                "motion.csv",
                "001-main.dng",
                "001-main-b01.dng",
                "001-main-b02.dng",
                "001-main-b03.dng",
                "002-main.dng"
            ]
        );
        let held = p.held.as_ref().unwrap();
        assert_eq!(
            (held.from.as_str(), held.exposure_seconds, held.iso),
            ("survey", Some(0.004), Some(50.0))
        );
        assert_eq!(
            held.white_balance_gains.as_deref(),
            Some(&[2.25, 1.0, 1.5][..])
        );
        let plan = p.survey.as_ref().unwrap();
        assert_eq!((plan.burst, plan.overlap, plan.scene_stops), (3, 0.35, 9.5));
        assert_eq!(plan.extent.as_ref().unwrap().half_across, 1.25);
        assert_eq!(plan.parallax_pixels, Some(12.0));
        let guide = p.guide.as_ref().unwrap();
        assert_eq!(
            (guide.across, guide.targets.len(), guide.half_across),
            (50.125, 5, Some(71.5))
        );
        let motion = p.motion.as_ref().unwrap();
        assert_eq!(
            (motion.file.as_str(), motion.clock.as_str(), motion.rate),
            ("motion.csv", "host", Some(100.0))
        );
        assert_eq!(motion.reference, "xArbitraryZVertical");

        let one = &p.frames[0];
        assert_eq!(
            (one.width, one.height, one.time, one.target),
            (4224, 3024, 1000.5, Some(0))
        );
        assert_eq!(
            (one.focal_length35, one.lens_position, one.blur_pixels),
            (Some(24.0), Some(0.7), Some(0.15))
        );
        assert_eq!(one.focal_pixels(), Some(3050.0));
        assert!((one.focal().unwrap() - 3050.0 / (0.5 * 4224f64.hypot(3024.0))).abs() < 1e-12);
        assert_eq!(one.center(), Some([0.5, 0.5]));
        let merged = one.merged.as_ref().unwrap();
        assert_eq!(
            (
                merged.frames,
                merged.reference,
                merged.effective,
                merged.noise
            ),
            (3, 1, 2.75, Some([0.5, 9.0]))
        );
        assert_eq!(
            one.kept(),
            ["001-main-b01.dng", "001-main-b02.dng", "001-main-b03.dng"]
        );
        let burst = one.burst.as_ref().unwrap();
        assert_eq!(
            (burst[1].time, burst[1].angular_speed),
            (1000.5, Some(0.0125))
        );
        assert_eq!(burst[1].rotation, Some(one.rotation));
        // The camera looks along the world's x, the sensor's rows running down; the second, a quarter to the left.
        let look =
            |f: &Frame| linalg::mulv(&linalg::transpose(&f.rotation.matrix()), [0.0, 0.0, 1.0]);
        assert_eq!(look(one), [1.0, 0.0, 0.0]);
        let two = &p.frames[1];
        assert_eq!(look(two), [0.0, 1.0, 0.0]);
        assert_eq!(
            (two.yaw, two.merged.is_none(), two.kept().is_empty()),
            (90.0, true, true)
        );
        // With no intrinsics, the field of view says the focal length.
        let mut wide = one.clone();
        wide.intrinsics = None;
        assert!(
            (wide.focal_pixels().unwrap() - 2112.0 / (69.5f64.to_radians() / 2.0).tan()).abs()
                < 1e-9
        );
    }

    /// The motion's file as the phone writes it (`contract/phone/panorama-motion.csv`): the phone upright and
    /// still, its camera looking where the record's first frame says.
    #[test]
    fn the_phones_motion_says_where_the_camera_looked() {
        let p = Package::parse(&contract("panorama.json")).unwrap();
        let m = Motion::parse(&contract("panorama-motion.csv"));
        assert_eq!(m.samples.len(), 5);
        assert_eq!(
            (m.samples[0].time, m.samples[4].time, m.samples[0].speed),
            (1000.0, 1001.0, 0.0)
        );
        let at = m.rotation_at(p.frames[0].time).unwrap();
        assert!(apart(&at, &p.frames[0].rotation.matrix()) < 1e-9);
        assert!(
            m.rotation_at(999.95).is_some()
                && m.rotation_at(999.8).is_none()
                && m.rotation_at(1001.2).is_none()
        );
        assert_eq!(m.turned(1000.1, 1000.9), Some(0.0));
    }

    /// A phone turning a tenth of a radian a second about the vertical: the camera between two samples is part of
    /// the way, and gravity says which way round the attitude reads.
    #[test]
    fn a_turning_phone_is_followed_between_samples() {
        let mut text = String::from(
            "# a comment\nt,qw,qx,qy,qz,roll,pitch,yaw,rot_x,rot_y,rot_z,grav_x,grav_y,grav_z\n",
        );
        // The phone flat on its back, turning about the world's z: its attitude a turn about z, gravity along its −z.
        for k in 0..=10 {
            let (t, a) = (5.0 + k as f64 * 0.01, k as f64 * 0.001);
            text += &format!(
                "{t:.6},{},0,0,{},0,0,0,0,0,0.1,0,0,-1\n",
                (a / 2.0).cos(),
                (a / 2.0).sin()
            );
        }
        text += "not,a,row\n";
        let m = Motion::parse(&text);
        assert_eq!(m.samples.len(), 11);
        assert!((m.samples[3].speed - 0.1).abs() < 1e-12);
        // Flat on its back the back camera looks straight down.
        let down = linalg::mulv(&linalg::transpose(&m.samples[0].rotation), [0.0, 0.0, 1.0]);
        assert!(
            apart(&m.samples[0].rotation, &m.samples[10].rotation) > 0.0099
                && (down[2] + 1.0).abs() < 1e-12
        );
        assert!((m.turned(5.0, 5.1).unwrap() - 0.01).abs() < 1e-9);
        let half = m.rotation_at(5.045).unwrap();
        assert!((apart(&half, &m.samples[4].rotation) - 0.0005).abs() < 1e-9);
        assert!((apart(&half, &m.samples[5].rotation) - 0.0005).abs() < 1e-9);
        // A file of something else has no sample.
        assert!(Motion::parse("a,b,c\n1,2,3\n").samples.is_empty());
    }

    #[test]
    fn an_older_record_reads_and_a_bad_one_is_refused() {
        let old = r#"{"version":1,"taken":"2026-12-13T12:00:00Z","lens":"main","exposureHeld":false,"notes":[],"frames":[{"file":"001-main.dng","width":64,"height":48,"time":1,"rotation":{"m":[1,0,0,0,1,0,0,0,1]},"yaw":0,"pitch":0}]}"#;
        let p = Package::parse(old).unwrap();
        assert!(p.version == 1 && p.frames.len() == 1 && p.held.is_none() && p.motion.is_none());
        assert!(p.frames[0].focal().is_none() && p.frames[0].kept().is_empty());
        // A file out of the folder, a rotation that is none, a version not known.
        for (from, to) in [
            ("001-main.dng", "../001-main.dng"),
            ("001-main.dng", "sub/001-main.dng"),
            ("[1,0,0,0,1,0,0,0,1]", "[2,0,0,0,1,0,0,0,1]"),
            ("\"version\":1", "\"version\":3"),
        ] {
            assert!(Package::parse(&old.replace(from, to)).is_err(), "{to}");
        }
    }
}
