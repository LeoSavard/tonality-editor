// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A clip's own edit (docs/VIDEO.md, "The modules"): its length, its angle, its sound and its grade. Wherever the clip
//! is used, it is used with this. Tonalité for iPhone keeps the same (`Cut/ClipEdit.swift`); its length is a
//! storyline item's there, and its angle the take's.

use serde::{Deserialize, Serialize};
use tonality_color::EditParams;

/// The sound's level, in dB: as the phone's slider.
pub const VOLUME_DB: (f64, f64) = (-40.0, 12.0);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipEdit {
    /// Where the clip starts, in seconds of the file.
    pub in_s: f64,
    /// Where it ends; `None` at the file's end.
    pub out_s: Option<f64>,
    /// Quarter turns clockwise, 0…3, before anything else: the grade's crop and straighten are of the turned picture.
    pub turns: u8,
    /// The sound's level, `VOLUME_DB`.
    pub volume_db: f64,
    pub muted: bool,
    /// The grade: a photo's edit, every effect a photo has but the ML module's (docs/VIDEO.md). `None`: as it came.
    pub grade: Option<EditParams>,
    /// Where in the file the still the grade was made on is, in seconds.
    pub grade_from: Option<f64>,
    /// The still the grade is made on (the server's `video` module): a photo's asset key there, opened in the photo
    /// editor; while it is set, its edit is the grade.
    pub still: Option<String>,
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

    /// Whether the edit does anything.
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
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
