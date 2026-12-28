// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A clip's own edit (docs/VIDEO.md, "The modules"): its length, its angle, its sound and its grade. Wherever the clip
//! is used, it is used with this. Tonalité for iPhone keeps the same (`Cut/ClipEdit.swift`); its length is a
//! storyline item's there, and its angle the take's.

use serde::{Deserialize, Serialize};
use tonality_color::EditParams;

/// The sound's level, in dB: as the phone's slider.
pub const VOLUME_DB: (f64, f64) = (-40.0, 12.0);

/// The most a steadying may enlarge the picture, a share of its size, unless asked otherwise (module `video-steady`):
/// the clip page's slider, Most enlargement, starts here and runs over `BUDGETS`.
pub const BUDGET: f32 = 0.1;
pub const BUDGETS: (f32, f32) = (0.02, 0.2);

/// A budget made sane: within `BUDGETS`, `BUDGET` where none or not a number.
pub fn budget(asked: Option<f32>) -> f32 {
    asked
        .filter(|b| b.is_finite())
        .map_or(BUDGET, |b| b.clamp(BUDGETS.0, BUDGETS.1))
}

/// Whether a grade does nothing: the photo editor's defaults, `EditParams::default()`, whatever process version it
/// names. Such a grade counts as none, the footage as it came (agreed with the phone, docs/PEER.md S-73): no graded
/// preview is made for it and nothing is developed for it. `{}` reads as one. Every place a grade is decided asks
/// this (`ClipEdit::settled`, `timeline::Item::edit`, `overlay::Overlay::edit`).
pub fn is_identity_grade(grade: &EditParams) -> bool {
    *grade
        == EditParams {
            process_version: grade.process_version,
            ..EditParams::default()
        }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipEdit {
    /// Where the clip starts, in seconds of the file.
    pub in_s: f64,
    /// Where it ends; `None` at the file's end.
    pub out_s: Option<f64>,
    /// Quarter turns clockwise, 0…3, on top of those that stand the clip upright (`Clip::upright`, from its
    /// rotation flag), before anything else: the grade's crop and straighten are of the turned picture. The worker
    /// is given the whole turn of the stored picture (`ClipEdit::of_stored`).
    pub turns: u8,
    /// The sound's level, `VOLUME_DB`.
    pub volume_db: f64,
    pub muted: bool,
    /// The grade: a photo's edit, every effect a photo has but the ML module's (docs/VIDEO.md). `None`, or an
    /// identity grade (`is_identity_grade`): as it came. It is the clip's grade and nothing else: the frame it was
    /// made on is a picture to grade on, thrown away (docs/VIDEO.md, "A clip's grade").
    pub grade: Option<EditParams>,
    /// Where in the file the frame the grade was last made on is, in seconds.
    pub grade_from: Option<f64>,
    /// An edit from before grades were kept as settings: the still the grade was made on, a photo's asset key in the
    /// server's stills, whose edit is the grade while this is set (`grade` then unset). Never set again: the first
    /// grade saved clears it (docs/VIDEO.md, "A clip's grade").
    pub still: Option<String>,
    /// The steadying measured on the clip (module `video-steady`); `None`: the clip as it was shot.
    pub steady: Option<Steadying>,
    /// The clip page's Most enlargement (module `video-steady`): the most a steadying may enlarge the picture, a share
    /// of its size within `BUDGETS`, kept with the clip's other settings whether or not it is steadied yet, so
    /// the slider opens where it was left. `None`: where the steadying was fitted (`Steadying::budget`), else
    /// `BUDGET`. The server's: the phone has none, and a save that leaves it out keeps the one kept
    /// (`keeping_budget`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steady_budget: Option<f32>,
}

/// A clip steadied, as the phone keeps it (`Cut/ClipEdit.swift`): each frame shifted against the shaking along a
/// smoothed path of where the camera looked, and enlarged a little so the shift never shows the frame's edge.
/// Shifts are shares of the frame's width and height in the clip's stored picture (before its turn), x right and y
/// down. A steadying by the phone's motion turns each frame instead, by a homography per analysed frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Steadying {
    /// The analysed frames' times, seconds into the file, rising.
    pub times: Vec<f64>,
    pub dx: Vec<f32>,
    pub dy: Vec<f32>,
    /// The enlargement, at least 1.
    pub zoom: f32,
    /// By the phone's motion: each analysed frame's homography, nine numbers row-major, from a pixel of the steadied
    /// picture to the frame's (y down), in the pixels of a film of `size`. `None` for shifts measured on the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homographies: Option<Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    /// The server's: the most the picture may be enlarged, a share of its size (the clip page's slider), which the
    /// steadying was fitted to. The phone has none (its own reaches `2 × MARGIN`), and ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<f32>,
    /// The server's, by the picture: what was measured, each analysed frame's movement from the one before (x, y,
    /// shares of the frame, in turn), so a new budget is fitted without reading the film again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<Vec<f32>>,
}

impl Steadying {
    /// The most a frame is shifted, a share of its side each way: the frame enlarged by up to a fifth.
    pub const MARGIN: f32 = 0.1;

    /// How the shaking was measured.
    pub fn by_motion(&self) -> bool {
        self.homographies.is_some()
    }

    /// Whether it can be applied: a shift for each time, or nine numbers and a size for each.
    pub fn is_whole(&self) -> bool {
        let n = self.times.len();
        let shifts = self.dx.len() == n && self.dy.len() == n;
        let turns = match &self.homographies {
            Some(h) => h.len() == n * 9 && self.size.is_some_and(|s| s[0] > 0 && s[1] > 0),
            None => true,
        };
        let moved = self.moved.as_ref().is_none_or(|m| m.len() == 2 * n);
        n > 0 && shifts && turns && moved && self.zoom.is_finite() && self.zoom >= 1.0
    }

    /// The shift at `time`: the nearest analysed frames', between them in proportion.
    pub fn shift(&self, time: f64) -> (f32, f32) {
        let Some(last) = self.times.len().checked_sub(1) else {
            return (0.0, 0.0);
        };
        if time <= self.times[0] {
            return (self.dx[0], self.dy[0]);
        }
        if time >= self.times[last] {
            return (self.dx[last], self.dy[last]);
        }
        let hi = self.times.partition_point(|t| *t <= time).min(last);
        let lo = hi - 1;
        let f = ((time - self.times[lo]) / (self.times[hi] - self.times[lo]).max(1e-9)) as f32;
        (
            self.dx[lo] + (self.dx[hi] - self.dx[lo]) * f,
            self.dy[lo] + (self.dy[hi] - self.dy[lo]) * f,
        )
    }

    /// The homography at `time` (the nearest analysed frame's), or `None` for a steadying by shifts.
    pub fn homography(&self, time: f64) -> Option<[f32; 9]> {
        let hs = self.homographies.as_ref()?;
        let n = self.times.len();
        if n == 0 || hs.len() != n * 9 {
            return None;
        }
        let hi = self.times.partition_point(|t| *t <= time).min(n - 1);
        let lo = hi.saturating_sub(1);
        let k = if (self.times[lo] - time).abs() <= (self.times[hi] - time).abs() {
            lo
        } else {
            hi
        };
        hs[k * 9..k * 9 + 9].try_into().ok()
    }
}

impl ClipEdit {
    /// The edit made sane: in and out inside the file and in order, a turn of 0…3, the level within its range.
    pub fn clamped(mut self, duration: f64) -> Self {
        let end = if duration > 0.0 { duration } else { f64::MAX };
        self.in_s = self.in_s.clamp(0.0, end);
        self.out_s = self
            .out_s
            .map(|o| o.clamp(self.in_s, end))
            .filter(|o| *o < end);
        self.turns %= 4;
        self.steady = self.steady.filter(Steadying::is_whole);
        self.steady_budget = self
            .steady_budget
            .filter(|b| b.is_finite())
            .map(|b| budget(Some(b)));
        self.volume_db = if self.volume_db.is_finite() {
            self.volume_db.clamp(VOLUME_DB.0, VOLUME_DB.1)
        } else {
            0.0
        };
        self
    }

    /// How long the clip runs, in seconds.
    pub fn length(&self, duration: f64) -> f64 {
        (self.out_s.unwrap_or(duration) - self.in_s).max(0.0)
    }

    /// The edit as it applies to the clip's stored picture, which the worker reads without its rotation flag: its
    /// turns on top of those that stand the clip upright.
    pub fn of_stored(&self, clip: &crate::media::Clip) -> Self {
        Self {
            turns: (clip.upright + self.turns) % 4,
            ..self.clone()
        }
    }

    /// The edit sent, with the Most enlargement kept in `before` where it leaves one out: a device's save (the phone
    /// keeps none) leaves the clip page's where it was.
    pub fn keeping_budget(mut self, before: &ClipEdit) -> Self {
        self.steady_budget = self.steady_budget.or(before.steady_budget);
        self
    }

    /// The most a steadying of the clip may enlarge its picture, as the clip page's slider stands: its own, else what
    /// the steadying was fitted to, else the default.
    pub fn budget(&self) -> f32 {
        budget(
            self.steady_budget
                .or_else(|| self.steady.as_ref().and_then(|s| s.budget)),
        )
    }

    /// Whether the edit does anything.
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    /// The edit as it renders: an identity grade (`is_identity_grade`) taken as none, the footage as it came.
    pub fn settled(mut self) -> Self {
        self.grade = self.grade.filter(|g| !is_identity_grade(g));
        self
    }

    /// Whether it grades the frames: a grade that does something.
    pub fn grades(&self) -> bool {
        self.grade.as_ref().is_some_and(|g| !is_identity_grade(g))
    }

    /// The picture's size once turned.
    pub fn turned(&self, size: [u32; 2]) -> [u32; 2] {
        if self.turns % 2 == 1 {
            [size[1], size[0]]
        } else {
            size
        }
    }

    /// The ffmpeg filters that turn the picture (`transpose`, exact for a quarter turn), or `None`.
    pub fn turn_filter(&self) -> Option<&'static str> {
        match self.turns % 4 {
            1 => Some("transpose=clock"),
            2 => Some("hflip,vflip"),
            3 => Some("transpose=cclock"),
            _ => None,
        }
    }

    /// The ffmpeg audio filter for the level, or `None` at 0 dB (muted is no sound at all, not a filter).
    pub fn volume_filter(&self) -> Option<String> {
        (self.volume_db != 0.0).then(|| format!("volume={:.2}dB", self.volume_db))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worker reads the stored picture: it is given the clip's upright turns and the edit's together.
    #[test]
    fn an_edit_of_the_stored_picture_adds_the_upright_turns() {
        let mut clip: crate::media::Clip = serde_json::from_value(serde_json::json!({
            "key": "k", "rel": "a.mov", "root": 0, "name": "a.mov", "size": 1, "duration": 1.0,
            "width": 3840, "height": 2160, "fpsNum": 30, "fpsDen": 1, "codec": "hevc", "codecTag": "hvc1",
            "bits": 10, "fullRange": false, "colour": "hlg", "rotation": -90, "hasAudio": false,
            "timecode": null, "created": null, "camera": null,
        }))
        .unwrap();
        assert_eq!(
            clip.upright, 0,
            "a probe kept from before has none: the library sets it"
        );
        clip.upright = clip.flag_turns();
        let edit = ClipEdit::default();
        assert_eq!(edit.of_stored(&clip).turns, 1);
        assert_eq!(edit.of_stored(&clip).turned([3840, 2160]), [2160, 3840]);
        let turned = ClipEdit {
            turns: 3,
            in_s: 2.0,
            ..ClipEdit::default()
        };
        let stored = turned.of_stored(&clip);
        assert_eq!((stored.turns, stored.in_s), (0, 2.0));
    }

    #[test]
    fn an_edit_is_kept_inside_the_file() {
        let e = ClipEdit {
            in_s: -2.0,
            out_s: Some(30.0),
            turns: 5,
            volume_db: 40.0,
            ..Default::default()
        }
        .clamped(12.0);
        assert_eq!(
            (e.in_s, e.out_s, e.turns, e.volume_db),
            (0.0, None, 1, 12.0)
        );
        assert_eq!(e.length(12.0), 12.0);
        let e = ClipEdit {
            in_s: 5.0,
            out_s: Some(3.0),
            ..Default::default()
        }
        .clamped(12.0);
        assert_eq!((e.in_s, e.out_s, e.length(12.0)), (5.0, Some(5.0), 0.0));
        assert_eq!(e.turned([1920, 1080]), [1920, 1080]);
        assert_eq!(
            ClipEdit {
                turns: 3,
                ..Default::default()
            }
            .turned([1920, 1080]),
            [1080, 1920]
        );
    }

    /// A grade at the photo editor's defaults is none, whatever process version it names and however little of it
    /// is written; any setting moved is a grade (PEER S-73).
    #[test]
    fn an_identity_grade_is_none() {
        let older = EditParams {
            process_version: 11,
            ..EditParams::default()
        };
        assert!(is_identity_grade(&EditParams::default()));
        assert!(is_identity_grade(&older), "another process version");
        let empty: EditParams = serde_json::from_str("{}").unwrap();
        assert!(is_identity_grade(&empty), "`{{}}`");
        let written: EditParams =
            serde_json::from_value(serde_json::to_value(EditParams::default()).unwrap()).unwrap();
        assert!(is_identity_grade(&written), "the defaults as written");

        let mut lifted = EditParams::default();
        lifted.exposure.ev = 0.3;
        let mut desaturated = older.clone();
        desaturated.saturation = -20.0;
        let cropped = EditParams {
            geometry: Some(Default::default()),
            ..EditParams::default()
        };
        for (g, what) in [
            (&lifted, "exposure"),
            (&desaturated, "saturation"),
            (&cropped, "a crop tool's defaults set"),
        ] {
            assert!(!is_identity_grade(g), "{what} is a grade");
        }

        let edit = ClipEdit {
            grade: Some(older),
            muted: true,
            ..Default::default()
        };
        assert!(!edit.grades());
        let settled = edit.settled();
        assert_eq!((settled.grade, settled.muted), (None, true));
        let graded = ClipEdit {
            grade: Some(lifted.clone()),
            ..Default::default()
        };
        assert!(graded.grades());
        assert_eq!(graded.settled().grade, Some(lifted));
    }

    /// The clip page's Most enlargement is kept with the clip's other settings, steadied or not (it reset on reload when
    /// it was kept only in the steadying), within its range; a device's save, which has none, leaves it as it was.
    #[test]
    fn the_most_enlargement_is_kept_with_the_clip() {
        let e: ClipEdit = serde_json::from_str(r#"{"steadyBudget": 0.05}"#).unwrap();
        assert_eq!(e.clone().clamped(10.0).steady_budget, Some(0.05));
        assert!(!e.is_identity());
        assert_eq!(e.budget(), 0.05);
        assert_eq!(serde_json::to_value(&e).unwrap()["steadyBudget"], 0.05f32);
        let wild = ClipEdit {
            steady_budget: Some(3.0),
            ..Default::default()
        }
        .clamped(10.0);
        assert_eq!(wild.steady_budget, Some(BUDGETS.1));
        // The phone's save leaves it out: the clip page's stays.
        let phone: ClipEdit = serde_json::from_str(r#"{"muted": true}"#).unwrap();
        let kept = phone.keeping_budget(&e);
        assert_eq!((kept.steady_budget, kept.muted), (Some(0.05), true));
        // None: where the steadying was fitted, else the default; left out of the JSON.
        assert_eq!(ClipEdit::default().budget(), BUDGET);
        assert!(
            serde_json::to_value(ClipEdit::default())
                .unwrap()
                .get("steadyBudget")
                .is_none()
        );
    }

    /// The edit's JSON is the server's own (camelCase), every field optional.
    #[test]
    fn its_json() {
        let e: ClipEdit =
            serde_json::from_str(r#"{"inS": 1.5, "volumeDb": -6, "muted": true}"#).unwrap();
        assert_eq!(
            (e.in_s, e.volume_db, e.muted, e.grade.is_none()),
            (1.5, -6.0, true, true)
        );
        assert_eq!(e.volume_filter().as_deref(), Some("volume=-6.00dB"));
        assert!(ClipEdit::default().is_identity());
    }
}
