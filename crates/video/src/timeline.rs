// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A timeline (module `video-editor`, docs/VIDEO.md, "Timelines"): Tonalité NLE's project, as its prototype kept it
//! (tonality-nle's `crates/nle/src/project.rs`, whose history is the prototype's one commit, already in this
//! repository's) and as Tonalité for iPhone reads and writes it (`Cut/Project.swift`): one JSON object, its frame, its
//! rate and the storyline, clips in order, each cut by its in and out points in seconds of the clip. The keys are
//! the prototype's, snake case, so a project moves between the phone and the server as it is.
//!
//! Each clip of the storyline is used with its own edit (`ClipEdit`: its angle, its sound, its grade), cut by the
//! item's in and out; an item's own `grade`, where the phone gave one, is the grade there. The export renders each
//! item fitted into the frame at the timeline's rate, one after another; the sound follows its picture, and a clip
//! without sound (or muted) is silence. An item may be a picture (`Item::is_picture`): a still shown for its stretch,
//! silent. The timeline runs from its first frame to its last, whatever holds it (`Timeline::length_frames`): the
//! storyline, or an overlay or a separated sound past its end.

use std::path::Path;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tonality_color::EditParams;

use crate::edit::ClipEdit;
use crate::media::Clip;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub id: String,
    pub name: String,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    /// The timeline's rate; 60 by default, as the phone's camera leads.
    #[serde(default = "default_fps_num")]
    pub fps_num: u32,
    #[serde(default = "default_fps_den")]
    pub fps_den: u32,
    /// The storyline: clips in order, each cut by its in and out points.
    #[serde(default)]
    pub items: Vec<Item>,
    /// Sounds separated from their clips, the timeline's second track, just for sound.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio: Vec<SeparatedSound>,
    /// Milliseconds since 1970, when last saved.
    #[serde(default)]
    pub updated: u64,
    /// Fields this server doesn't know (a device's own: the phone's `from`), kept and written back as they came.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

fn default_width() -> u32 {
    3840
}
fn default_height() -> u32 {
    2160
}
fn default_fps_num() -> u32 {
    60
}
fn default_fps_den() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// The item's own id (a device makes a UUID), the same through its edits; a save gives one to an item without
    /// (docs/VIDEO.md, "A timeline's history"). Two saves are put together item by item by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The clip's key; a picture's (`is_picture`), as a picture overlay's.
    pub key: String,
    /// Seconds of the clip; a picture's 0 and how long it shows.
    pub in_s: f64,
    pub out_s: f64,
    /// The grade here, where the phone gave the item one; otherwise the clip's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<EditParams>,
    /// The item's sound was separated (into the timeline's `audio`): its picture plays silent. Written only when true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound_apart: bool,
    /// Fields this server doesn't know (a device's own: the phone's `from`), kept and written back as they came.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

/// A clip's sound laid on the timeline on its own (the phone's separated audio): cut by `in_s` and `out_s` in seconds
/// of the clip, starting `at_s` seconds into the timeline, at its clip's own level and mute (`ClipEdit::volume_db`,
/// `muted`) with its own on top (`gain`). Sounds may overlap; the lanes the phone stacks them in aren't kept. A sound
/// past the storyline's end plays on there: the timeline lasts until it ends (`Timeline::length_frames`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeparatedSound {
    /// The sound's own id, as an item's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The clip's key: any clip's, not only one the storyline holds.
    pub key: String,
    pub in_s: f64,
    pub out_s: f64,
    /// Where it starts, in seconds of the timeline.
    pub at_s: f64,
    /// Fields this server doesn't know (a device's own: the phone's `from`), kept and written back as they came.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl SeparatedSound {
    /// How much of its clip it plays, in seconds of the clip.
    pub fn cut(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }

    /// Its length on the timeline: its cut at its speed.
    pub fn duration(&self) -> f64 {
        self.cut() / self.speed()
    }

    /// The speed of the clip it came from (`speed`, as an item's).
    pub fn speed(&self) -> f64 {
        speed_of(&self.other)
    }

    /// The fades it came with from its clip (`fade_in`, `fade_out`, as an item's).
    pub fn fades(&self) -> Fades {
        Fades::of(&self.other)
    }

    /// Its own level on top of its clip's (`gain_db`, `muted`): its clip's item's when it was separated, its own
    /// from then on.
    pub fn gain(&self) -> Gain {
        Gain::of(&self.other)
    }
}

impl Item {
    /// How much of its clip it plays, in seconds of the clip.
    pub fn cut(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }

    /// Its length on the timeline: its cut at its speed (the phone's `Item.duration`).
    pub fn duration(&self) -> f64 {
        self.cut() / self.speed()
    }

    /// How fast its clip plays (the phone's `speed`, kept among its own fields): 2 twice as fast, half as long on the
    /// timeline; 1 where left out. Kept to 0.1…16 as the phone reads it; 1 where it isn't a number. A picture's is
    /// always 1: it shows for its length.
    pub fn speed(&self) -> f64 {
        if self.is_picture() {
            return 1.0;
        }
        speed_of(&self.other)
    }

    /// A picture in the storyline (the phone's `"kind": "picture"`, kept among its own fields; the owner,
    /// 2026-12-17): a still, its `key` the picture's content key as a picture overlay's, shown from its start for
    /// `out_s` − `in_s` seconds, with no film and no sound. Anything else (`kind` left out, or a title's, which the
    /// phone reads as a clip) is a clip.
    pub fn is_picture(&self) -> bool {
        self.other.get("kind").and_then(serde_json::Value::as_str) == Some("picture")
    }

    /// Seconds of the timeline over which its picture comes from black and its sound from silence, and goes to them
    /// at its end (`fade_in`, `fade_out`; none where left out).
    pub fn fades(&self) -> Fades {
        Fades::of(&self.other)
    }

    /// This use of the clip's own level on top of the clip's (`gain_db`, `muted`; none where left out).
    pub fn gain(&self) -> Gain {
        Gain::of(&self.other)
    }

    /// The clip's own edit, cut as this item cuts it, with this item's grade where it has one.
    pub fn edit(&self, clip: &ClipEdit) -> ClipEdit {
        ClipEdit {
            in_s: self.in_s,
            out_s: Some(self.out_s),
            grade: self.grade.clone().or_else(|| clip.grade.clone()),
            ..clip.clone()
        }
    }
}

/// The speeds a clip may play at (the phone's `Project.speeds`): a tenth to sixteen times.
pub const SPEEDS: std::ops::RangeInclusive<f64> = 0.1..=16.0;

/// A speed as the phone reads it from an item's, a sound's or a video overlay's fields: kept to `SPEEDS`, 1 where it is left out or
/// isn't a number.
pub(crate) fn speed_of(other: &serde_json::Map<String, serde_json::Value>) -> f64 {
    match other.get("speed").and_then(serde_json::Value::as_f64) {
        Some(s) if s.is_finite() => s.clamp(*SPEEDS.start(), *SPEEDS.end()),
        _ => 1.0,
    }
}

/// An item's, a sound's or an overlay's fades (the owner, 2026-12-17; the phone's `fadeIn` and `fadeOut`): seconds of
/// the timeline over which it comes from nothing at its start and goes to nothing at its end. A storyline clip fades
/// from and to black, an overlay or a title in its opacity, a sound in its level. Kept among the entry's own fields
/// as `fade_in` and `fade_out`, left out at 0, so a timeline without them is written back as it came.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fades {
    pub fade_in: f64,
    pub fade_out: f64,
}

impl Fades {
    /// As the phone reads them: none below 0, and 0 where left out or not a number.
    pub fn of(other: &serde_json::Map<String, serde_json::Value>) -> Self {
        let at = |k: &str| match other.get(k).and_then(serde_json::Value::as_f64) {
            Some(v) if v.is_finite() => v.max(0.0),
            _ => 0.0,
        };
        Fades {
            fade_in: at("fade_in"),
            fade_out: at("fade_out"),
        }
    }

    pub fn is_none(&self) -> bool {
        self.fade_in <= 0.0 && self.fade_out <= 0.0
    }

    /// Kept within a stretch `length` long (the phone's `keepFades`): each at most all of it, and both together
    /// scaled down alike where they add up to more.
    pub fn within(self, length: f64) -> Self {
        let length = length.max(0.0);
        let (mut i, mut o) = (self.fade_in.min(length), self.fade_out.min(length));
        if i + o > length {
            let k = length / (i + o);
            (i, o) = (i * k, o * k);
        }
        Fades {
            fade_in: i,
            fade_out: o,
        }
    }

    /// How much shows `t` seconds into a stretch `length` long that fades over these (the phone's `faded`), 0 to 1:
    /// min(1, t / fade in, (length − t) / fade out), linear in the timeline's time. The fades are taken as they are:
    /// keep them `within` the length first.
    pub fn at(&self, t: f64, length: f64) -> f64 {
        let mut k: f64 = 1.0;
        if self.fade_in > 0.0 {
            k = k.min(t / self.fade_in);
        }
        if self.fade_out > 0.0 {
            k = k.min((length - t) / self.fade_out);
        }
        k.clamp(0.0, 1.0)
    }

    /// `ffmpeg`'s filters that ramp a sound `length` seconds long (its time from 0) up from silence over the fade in
    /// and down to it over the fade out, linearly (`afade`'s `tri`), each followed by a comma; none where it has no
    /// fades.
    pub fn sound_filters(&self, length: f64) -> String {
        let f = self.within(length);
        let mut out = String::new();
        if f.fade_in > 0.0 {
            out.push_str(&format!("afade=t=in:st=0:d={:.6}:curve=tri,", f.fade_in));
        }
        if f.fade_out > 0.0 {
            out.push_str(&format!(
                "afade=t=out:st={:.6}:d={:.6}:curve=tri,",
                (length - f.fade_out).max(0.0),
                f.fade_out
            ));
        }
        out
    }
}

/// A piece's own level (the owner, 2026-12-21: "make the level per piece"): what a storyline item, a separated sound
/// or a video overlay adds to its clip's own level (`ClipEdit::volume_db`, which the clip's page sets, wherever the
/// clip is used), in dB, and whether this piece alone is muted. Kept among the entry's own fields as `gain_db` and
/// `muted`, left out at 0 and `false`, so a timeline without them is written back as it came and plays as before.
/// A split keeps it on both halves, and a separated sound starts with its clip's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gain {
    pub db: f64,
    pub muted: bool,
}

impl Gain {
    /// As a piece's fields hold it: `gain_db` kept to `edit::VOLUME_DB` as the clip's own level is (0 where left out
    /// or not a number), `muted` only where it is `true`.
    pub fn of(other: &serde_json::Map<String, serde_json::Value>) -> Self {
        let (lo, hi) = crate::edit::VOLUME_DB;
        let db = match other.get("gain_db").and_then(serde_json::Value::as_f64) {
            Some(v) if v.is_finite() => v.clamp(lo, hi),
            _ => 0.0,
        };
        Gain {
            db,
            muted: other.get("muted").and_then(serde_json::Value::as_bool) == Some(true),
        }
    }

    /// The level this piece is heard at, in dB, on top of its clip's `edit`: the two added; `None` where either is
    /// muted (no sound at all).
    pub fn heard(&self, edit: &ClipEdit) -> Option<f64> {
        (!self.muted && !edit.muted).then_some(edit.volume_db + self.db)
    }

    /// The `ffmpeg` filter that plays a sound at `db`, followed by a comma; none at 0 dB (as
    /// `ClipEdit::volume_filter`).
    fn filter(db: f64) -> String {
        if db == 0.0 {
            String::new()
        } else {
            format!("volume={db:.2}dB,")
        }
    }
}

/// `ffmpeg`'s filters that play a sound at `speed` keeping its pitch, each followed by a comma; none at 1. `atempo`
/// (WSOLA, in every build of ffmpeg: the image's has no `rubberband`, which is GPL) is chained, each step between
/// 0.5 and 2, where it changes it more (16 is 2, 2, 2, 2; 0.1 is 0.5, 0.5, 0.5, 0.8).
pub fn tempo_filters(speed: f64) -> String {
    if speed == 1.0 || !speed.is_finite() || speed <= 0.0 {
        return String::new();
    }
    let mut steps = Vec::new();
    let mut s = speed;
    while s > 2.0 {
        steps.push(2.0);
        s /= 2.0;
    }
    while s < 0.5 {
        steps.push(0.5);
        s /= 0.5;
    }
    steps.push(s);
    steps.iter().map(|f| format!("atempo={f:.6},")).collect()
}

/// The prototype's rule for an id: 1 to 40 of a–z, 0–9 and `-`.
pub fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The frames a timeline offers: 4K and HD, either way up.
pub const FRAMES: &[[u32; 2]] = &[[3840, 2160], [1920, 1080], [2160, 3840], [1080, 1920]];

/// How far under a half frame a length still rounds down, in frames (`Timeline::frames_of`): far more than the
/// arithmetic's error, far less than anything seen.
pub const FRAME_HAIR: f64 = 1e-6;

impl Timeline {
    /// A new timeline, named as the prototype names one: trimmed, at most 80 characters, "Untitled" if empty; its id
    /// from the time, `p` and the milliseconds, as the phone makes one.
    pub fn create(name: &str, now_ms: u64) -> Self {
        let name = name.trim();
        let name: String = if name.is_empty() {
            "Untitled".into()
        } else {
            name.chars().take(80).collect()
        };
        Self {
            id: format!("p{now_ms}"),
            name,
            width: default_width(),
            height: default_height(),
            fps_num: default_fps_num(),
            fps_den: default_fps_den(),
            audio: Vec::new(),
            items: Vec::new(),
            updated: now_ms,
            other: Default::default(),
        }
    }

    pub fn fps(&self) -> f64 {
        f64::from(self.fps_num) / f64::from(self.fps_den.max(1))
    }

    /// The frames an item takes on the storyline: its length at the timeline's rate, to the nearest frame, one at
    /// least. A length that ends half way through a frame takes the frame before (`FRAME_HAIR`): rounded up, a
    /// clip of such a length cut in two lost a frame, its second half falling a hair under the half by the
    /// arithmetic, and all that followed moved (the phone's timeline fuzz, 2026-12-23). The web's `framesOf` and
    /// the phone's `Project.frames(of:)` are this, digit for digit: the tracks, the viewers and the export lay the
    /// storyline on the same frames.
    pub fn frames_of(&self, item: &Item) -> u64 {
        ((item.duration() * self.fps() - FRAME_HAIR).round() as u64).max(1)
    }

    /// The storyline's length, in frames.
    pub fn frames(&self) -> u64 {
        self.items.iter().map(|i| self.frames_of(i)).sum()
    }

    /// The storyline's length, in seconds, frame for frame as an export has it.
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.fps()
    }

    /// The timeline's length, in frames: from its first frame to its last, whatever holds it (the owner, 2026-12-17;
    /// the phone's `length`): the storyline, or an overlay or a separated sound that goes on past it, to the last
    /// frame whose time is within it. Nothing is cut at the storyline's end: past it, the picture is black but for
    /// the overlays lying there, and the sound silence but for what is heard there.
    pub fn length_frames(&self) -> u64 {
        let fps = self.fps();
        self.audio
            .iter()
            .map(|s| s.at_s + s.duration())
            .chain(crate::overlay::of(self).iter().map(|o| o.end_s()))
            .filter(|end| end.is_finite())
            // The frames whose time is before its end (a hair's leeway for a time written in decimals).
            .map(|end| (end * fps - 1e-6).ceil().max(0.0) as u64)
            .fold(self.frames(), u64::max)
    }

    /// The timeline's length, in seconds, frame for frame as an export has it (`length_frames`).
    pub fn length(&self) -> f64 {
        self.length_frames() as f64 / self.fps()
    }

    /// Where each item starts on the storyline, in seconds, frame for frame as an export has it (the phone's
    /// `starts`): each item takes its length at its speed.
    pub fn starts(&self) -> Vec<f64> {
        let mut at = 0;
        self.items
            .iter()
            .map(|i| {
                let start = at as f64 / self.fps();
                at += self.frames_of(i);
                start
            })
            .collect()
    }

    /// The prototype's checks before an export, against each clip's length (`None`: no such clip, refused).
    pub fn validate(&self, duration_of: impl Fn(&str) -> Option<f64>) -> Result<()> {
        self.check(duration_of, false)
    }

    /// The checks before a save, where a timeline is shared between devices: a clip this server doesn't hold
    /// (`None`) is kept as it is, its cut checked only where the clip is here (`missing` names them).
    pub fn validate_held(&self, duration_of: impl Fn(&str) -> Option<f64>) -> Result<()> {
        self.check(duration_of, true)
    }

    /// The clips the timeline names to be read as clips: its storyline's (not its pictures), its sounds' and its
    /// video overlays', each once, in that order.
    pub fn clip_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for key in self
            .items
            .iter()
            .filter(|i| !i.is_picture())
            .map(|i| &i.key)
            .chain(self.audio.iter().map(|s| &s.key))
            .chain(&crate::overlay::clips(self))
        {
            if !out.contains(key) {
                out.push(key.clone());
            }
        }
        out
    }

    /// The pictures the timeline names: its storyline's and its picture overlays', each once, in that order.
    pub fn picture_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let overlays = crate::overlay::of(self);
        for key in self
            .items
            .iter()
            .filter(|i| i.is_picture())
            .map(|i| &i.key)
            .chain(
                overlays
                    .iter()
                    .filter(|o| o.kind == crate::overlay::Kind::Picture)
                    .map(|o| &o.key),
            )
        {
            if !out.contains(key) {
                out.push(key.clone());
            }
        }
        out
    }

    /// The clips the timeline names (its items': a clip, or a picture's key; its sounds'; and its overlays': a
    /// video's clip, a picture's key), each once, that `held` says aren't here.
    pub fn missing(&self, held: impl Fn(&str) -> bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let overlays = crate::overlay::of(self);
        for key in self
            .items
            .iter()
            .map(|i| &i.key)
            .chain(self.audio.iter().map(|s| &s.key))
            // A title is words, no clip of anyone's.
            .chain(
                overlays
                    .iter()
                    .filter(|o| o.kind != crate::overlay::Kind::Title)
                    .map(|o| &o.key),
            )
        {
            if !held(key) && !out.contains(key) {
                out.push(key.clone());
            }
        }
        out
    }

    fn check(&self, duration_of: impl Fn(&str) -> Option<f64>, allow_missing: bool) -> Result<()> {
        ensure!(is_id(&self.id), "id");
        ensure!(
            self.width.is_multiple_of(2) && (16..=8192).contains(&self.width),
            "width"
        );
        ensure!(
            self.height.is_multiple_of(2) && (16..=8192).contains(&self.height),
            "height"
        );
        ensure!(
            self.fps_num > 0 && self.fps_den > 0 && self.fps_num / self.fps_den <= 240,
            "frame rate"
        );
        for (i, it) in self.items.iter().enumerate() {
            // A picture shows for its length: no clip to lie in (`missing` names one this server hasn't).
            if it.is_picture() {
                ensure!(
                    it.in_s >= 0.0 && it.out_s > it.in_s,
                    "item {i}: how long the picture shows"
                );
                continue;
            }
            let Some(d) = duration_of(&it.key) else {
                ensure!(allow_missing, "item {i}: no such clip");
                ensure!(it.in_s >= 0.0 && it.out_s > it.in_s, "item {i}: in and out");
                continue;
            };
            ensure!(
                it.in_s >= 0.0 && it.out_s > it.in_s && it.out_s <= d + 0.05,
                "item {i}: in and out must lie in the clip ({d:.3} s)"
            );
        }
        for (i, s) in self.audio.iter().enumerate() {
            // Before the timeline's start too (the owner, 2026-12-23): what lies there is kept, and not heard.
            ensure!(s.at_s.is_finite(), "sound {i}: where it starts");
            let Some(d) = duration_of(&s.key) else {
                ensure!(allow_missing, "sound {i}: no such clip");
                ensure!(s.in_s >= 0.0 && s.out_s > s.in_s, "sound {i}: in and out");
                continue;
            };
            ensure!(
                s.in_s >= 0.0 && s.out_s > s.in_s && s.out_s <= d + 0.05,
                "sound {i}: in and out must lie in the clip ({d:.3} s)"
            );
            // Before the timeline's start too (the owner, 2026-12-23): what lies there is kept, and not heard.
            ensure!(s.at_s.is_finite(), "sound {i}: where it starts");
        }
        Ok(())
    }
}

/// What changed from `a` to `b`, as a version's name in the timeline's history (docs/VIDEO.md, "A timeline's
/// history"): the first two things, in the words Tonalité for iPhone uses (`TimelineStep.summary` in
/// `TimelineHistory.swift`), so a version reads the same on the phone and in a browser: "Clip 2 trimmed",
/// "Clip added", "Clips moved", "Clip 1 cut in two", "Renamed “Walk”". "Changed" where none of those says it.
pub fn summary(a: &Timeline, b: &Timeline) -> String {
    let mut parts: Vec<String> = Vec::new();
    let (oa, ob) = (crate::overlay::of(a), crate::overlay::of(b));
    let (n, m) = (a.items.len(), b.items.len());
    if !a
        .items
        .iter()
        .map(|i| &i.key)
        .eq(b.items.iter().map(|i| &i.key))
    {
        if m == n + 1
            && let Some(i) = cut_in_two(a, b)
        {
            parts.push(format!("Clip {} cut in two", i + 1));
        } else if m > n {
            parts.push(if m - n == 1 {
                "Clip added".into()
            } else {
                format!("{} clips added", m - n)
            });
        } else if m < n {
            parts.push(if n - m == 1 {
                "Clip removed".into()
            } else {
                format!("{} clips removed", n - m)
            });
        } else {
            parts.push("Clips moved".into());
        }
    } else {
        let pairs = || a.items.iter().zip(&b.items).enumerate();
        let trimmed: Vec<usize> = pairs()
            .filter(|(_, (x, y))| x.in_s != y.in_s || x.out_s != y.out_s)
            .map(|(i, _)| i)
            .collect();
        match trimmed.as_slice() {
            [] => {}
            [i] => parts.push(format!("Clip {} trimmed", i + 1)),
            _ => parts.push("Clips trimmed".into()),
        }
        // Each clip played at another speed, written as the phone writes it: a whole number without decimals.
        for (i, (x, y)) in pairs() {
            if x.speed() != y.speed() {
                parts.push(format!("Clip {} at {}×", i + 1, speed_words(y.speed())));
            }
        }
        // Any clip's, sound's or overlay's fades, by their places.
        if pairs().any(|(_, (x, y))| x.fades() != y.fades())
            || a.audio
                .iter()
                .zip(&b.audio)
                .any(|(x, y)| x.fades() != y.fades())
            || oa.iter().zip(&ob).any(|(x, y)| x.fades() != y.fades())
        {
            parts.push("Fades".into());
        }
        // Any clip's, sound's or overlay's own level (`Gain`), by their places.
        if pairs().any(|(_, (x, y))| x.gain() != y.gain())
            || a.audio
                .iter()
                .zip(&b.audio)
                .any(|(x, y)| x.gain() != y.gain())
            || oa.iter().zip(&ob).any(|(x, y)| x.gain() != y.gain())
        {
            parts.push("Level".into());
        }
        // Where a clip sits in the frame (the item's `transform`, the phone's), none being the identity.
        let framed: Vec<usize> = pairs()
            .filter(|(_, (x, y))| placement(x) != placement(y))
            .map(|(i, _)| i)
            .collect();
        match framed.as_slice() {
            [] => {}
            [i] => {
                let (x, y) = (placement(&a.items[*i]), placement(&b.items[*i]));
                let what = if y == IDENTITY {
                    "reset in the frame"
                } else if x[..4] == y[..4] {
                    "cropped"
                } else {
                    "placed"
                };
                parts.push(format!("Clip {} {what}", i + 1));
            }
            _ => parts.push("Clips placed".into()),
        }
        for (i, (x, y)) in pairs() {
            if x.sound_apart != y.sound_apart {
                parts.push(if y.sound_apart {
                    format!("Clip {}'s sound separated", i + 1)
                } else {
                    format!("Clip {}'s sound brought back", i + 1)
                });
            }
        }
    }
    // A sound's length, as the phone's `duration`: its cut at its speed, unclamped.
    let length = |s: &SeparatedSound| (s.out_s - s.in_s) / s.speed();
    if a.audio.len() > b.audio.len() {
        if !parts.iter().any(|p| p.contains("sound")) {
            parts.push("Sound removed".into());
        }
    } else if a.audio.len() == b.audio.len() {
        let mut pairs = a.audio.iter().zip(&b.audio);
        if pairs
            .clone()
            .any(|(x, y)| x.at_s != y.at_s && length(x) == length(y))
        {
            parts.push("Sound moved".into());
        }
        if pairs.any(|(x, y)| x.in_s != y.in_s || x.out_s != y.out_s) {
            parts.push("Sound trimmed".into());
        }
    }
    // The overlays (`crate::overlay`), as the phone says them.
    let (no, mo) = (oa.len(), ob.len());
    if mo > no {
        parts.push(if mo - no == 1 {
            "Overlay added".into()
        } else {
            format!("{} overlays added", mo - no)
        });
    } else if mo < no {
        parts.push(if no - mo == 1 {
            "Overlay removed".into()
        } else {
            format!("{} overlays removed", no - mo)
        });
    } else if oa.iter().map(|o| &o.id).eq(ob.iter().map(|o| &o.id)) {
        let pairs = || oa.iter().zip(&ob);
        // An overlay's length, as the phone's `duration`: its cut at its speed, unclamped.
        let length = |o: &crate::overlay::Overlay| (o.out_s - o.in_s) / o.speed();
        if pairs().any(|(x, y)| (x.at_s != y.at_s && length(x) == length(y)) || x.lane != y.lane) {
            parts.push("Overlay moved".into());
        }
        if pairs().any(|(x, y)| x.in_s != y.in_s || x.out_s != y.out_s) {
            parts.push("Overlay trimmed".into());
        }
        if pairs().any(|(x, y)| x.transform() != y.transform()) {
            parts.push("Overlay placed".into());
        }
        if pairs().any(|(x, y)| x.opacity() != y.opacity()) {
            parts.push("Overlay’s opacity".into());
        }
        if pairs().any(|(x, y)| x.title() != y.title()) {
            parts.push("Title changed".into());
        }
        // The first overlay played at another speed (a lane clip's own: the owner, 2026-12-17).
        if let Some((_, y)) = pairs().find(|(x, y)| x.speed() != y.speed()) {
            parts.push(format!("Overlay at {}×", speed_words(y.speed())));
        }
    }
    if a.name != b.name {
        parts.push(format!("Renamed “{}”", b.name));
    }
    if a.width != b.width || a.height != b.height {
        parts.push(format!("Frame {} × {}", b.width, b.height));
    }
    if a.fps_num != b.fps_num || a.fps_den != b.fps_den {
        parts.push(format!("Frame rate {}", formatted(b.fps())));
    }
    // The phone's export settings, top-level fields of its timeline.
    const ENCODING: [&str; 7] = [
        "colour_space",
        "video_codec",
        "video_mbps",
        "audio_codec",
        "audio_sample_rate",
        "audio_kbps",
        "fill",
    ];
    if ENCODING.iter().any(|k| a.other.get(*k) != b.other.get(*k)) {
        parts.push("Export settings".into());
    }
    if parts.is_empty() {
        "Changed".into()
    } else {
        parts.truncate(2);
        parts.join(" · ")
    }
}

/// A speed as the phone writes it in a version's name: a whole number as one ("2"), else as Swift writes a `Double`
/// (the shortest that reads back the same: "0.5", "1.25"), which Rust's `Display` writes alike.
/// A speed's words: the slow ones as fractions, ¼, ½ and ¾ (the owner, 2026-12-17), a whole number without decimals,
/// any other as it is ("1.5").
fn speed_words(speed: f64) -> String {
    for (v, w) in [(0.25, "¼"), (0.5, "½"), (0.75, "¾")] {
        if (speed - v).abs() < 1e-9 {
            return w.to_string();
        }
    }
    if speed == speed.round() {
        format!("{}", speed as i64)
    } else {
        format!("{speed}")
    }
}

/// No move, scale, turn or crop: `placement`'s identity.
const IDENTITY: [f64; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// Where an item's picture sits in the frame, as its `transform` says (the phone's: `x`, `y`, `scale`, `rotation`,
/// then `crop`'s `left`, `top`, `right`, `bottom`), a missing key its default: compared, not drawn.
fn placement(item: &Item) -> [f64; 8] {
    let t = item.other.get("transform");
    let at = |v: Option<&serde_json::Value>, k: &str, d: f64| {
        v.and_then(|v| v.get(k))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(d)
    };
    let crop = t.and_then(|t| t.get("crop"));
    [
        at(t, "x", 0.0),
        at(t, "y", 0.0),
        at(t, "scale", 1.0),
        at(t, "rotation", 0.0),
        at(crop, "left", 0.0),
        at(crop, "top", 0.0),
        at(crop, "right", 0.0),
        at(crop, "bottom", 0.0),
    ]
}

/// The clip of `a` that `b` has in two, back to back, if one is (the phone's `cutInTwo`). Items are compared but for
/// their ids: the first half keeps the clip's, the second takes a new one.
fn cut_in_two(a: &Timeline, b: &Timeline) -> Option<usize> {
    let same = |x: &Item, y: &Item| {
        x.key == y.key
            && x.in_s == y.in_s
            && x.out_s == y.out_s
            && x.grade == y.grade
            && x.sound_apart == y.sound_apart
            && x.other == y.other
    };
    let mut i = 0;
    while i < a.items.len() && b.items.get(i).is_some_and(|y| same(&a.items[i], y)) {
        i += 1;
    }
    let (whole, first, second) = (a.items.get(i)?, b.items.get(i)?, b.items.get(i + 1)?);
    let joined = first.key == whole.key
        && second.key == whole.key
        && first.in_s == whole.in_s
        && second.out_s == whole.out_s;
    (joined && (first.out_s - second.in_s).abs() < 1e-6).then_some(i)
}

/// A number as the phone's `formatted()` writes it in English: at most six decimals, none trailing, thousands
/// grouped by commas (30 → "30", 29.97 → "29.97", 30000/1001 → "29.97003").
fn formatted(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let (whole, fraction) = s.split_once('.').map_or((s, None), |(w, f)| (w, Some(f)));
    let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    match fraction {
        Some(f) => format!("{sign}{grouped}.{f}"),
        None => format!("{sign}{grouped}"),
    }
}

/// `size` scaled to fit inside `frame`, its shape kept, even both ways (what YUV 4:2:0 asks).
pub fn fit_inside(size: [u32; 2], frame: [u32; 2]) -> [u32; 2] {
    let scale = (f64::from(frame[0]) / f64::from(size[0].max(1)))
        .min(f64::from(frame[1]) / f64::from(size[1].max(1)));
    [0, 1].map(|i| {
        let v = ((f64::from(size[i]) * scale).round() as u32) & !1;
        v.clamp(2, frame[i])
    })
}

/// An `rgba64le` picture of `size` placed in the middle of a `frame`, black around it (R'G'B' 0, black in HLG).
pub fn letterbox(picture: &[u8], size: [u32; 2], frame: [u32; 2]) -> Vec<u8> {
    if size == frame {
        return picture.to_vec();
    }
    let (fw, fh) = (frame[0] as usize, frame[1] as usize);
    let (w, h) = (
        size[0].min(frame[0]) as usize,
        size[1].min(frame[1]) as usize,
    );
    let mut out = vec![0u8; fw * fh * 8];
    let (x0, y0) = ((fw - w) / 2, (fh - h) / 2);
    let row = size[0] as usize * 8;
    for y in 0..h {
        let src = &picture[y * row..y * row + w * 8];
        let at = ((y0 + y) * fw + x0) * 8;
        out[at..at + w * 8].copy_from_slice(src);
    }
    out
}

/// One stretch of a timeline's sound: the clip's file, what it is, its edit as the item cuts it, and how long the
/// item's frames last. `silent`: its sound was separated (`Item::sound_apart`), and it is silence here; a stretch
/// with no clip (`clip` none: a picture in the storyline) is silence too. `speed` and `fades`, the item's
/// (`Item::speed`, `Item::fades`). `gain`, the item's own level on top of its clip's (`Item::gain`).
pub struct Sound<'a> {
    pub path: &'a Path,
    pub clip: Option<&'a Clip>,
    pub edit: &'a ClipEdit,
    pub seconds: f64,
    pub silent: bool,
    pub speed: f64,
    pub fades: Fades,
    pub gain: Gain,
}

/// A separated sound as it is mixed in (`SeparatedSound`): its clip's file, what it is, the clip's own edit (its
/// level and mute), and where it is cut and laid, with its own level on top (`SeparatedSound::gain`).
pub struct Laid<'a> {
    pub path: &'a Path,
    pub clip: &'a Clip,
    pub edit: &'a ClipEdit,
    pub sound: &'a SeparatedSound,
}

/// The `ffmpeg` arguments that make a timeline's sound: each item's, cut to its in and out at its clip's level with
/// its own added (`Gain`), or silence (no sound, muted, separated, or a picture), each exactly as long as its frames,
/// one after another, then silence to the timeline's end where something lies past the storyline's (`length`, the
/// timeline's length in seconds: `Timeline::length_frames`); then each separated sound mixed in where it is laid, at
/// its clip's level with its own added, the whole `length` long. 48 kHz stereo AAC into `out`. A sound at another speed is its clip's seconds for its
/// length at that speed, stretched or squeezed keeping its pitch (`tempo_filters`); one with fades ramps from
/// silence and back to it over them (`Fades::sound_filters`), a separated sound's over what is heard of it (to the
/// timeline's end, as the phone plays it). A timeline whose sounds end within its storyline, without speeds or
/// fades, has the arguments it had before.
pub fn sound_args(items: &[Sound], laid: &[Laid], length: f64, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-nostdin", "-y"]
        .map(String::from)
        .into();
    let mut chains = Vec::new();
    let mut input = 0;
    for (i, it) in items.iter().enumerate() {
        let d = format!("{:.6}", it.seconds);
        let heard = it.gain.heard(it.edit);
        if let Some(db) = heard.filter(|_| it.clip.is_some_and(|c| c.has_audio) && !it.silent) {
            // The clip's seconds that fill its frames at its speed.
            let read = if it.speed == 1.0 {
                d.clone()
            } else {
                format!("{:.6}", it.seconds * it.speed)
            };
            a.extend([
                "-ss".into(),
                format!("{:.6}", it.edit.in_s),
                "-t".into(),
                read,
            ]);
            a.extend(["-i".into(), it.path.display().to_string()]);
            let level = Gain::filter(db);
            let tempo = tempo_filters(it.speed);
            let fades = it.fades.sound_filters(it.seconds);
            let fades = fades
                .strip_suffix(',')
                .map(|f| format!(",{f}"))
                .unwrap_or_default();
            chains.push(format!(
                "[{input}:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,{level}{tempo}apad,\
                 atrim=duration={d},asetpts=PTS-STARTPTS{fades}[a{i}]"
            ));
            input += 1;
        } else {
            chains.push(format!(
                "anullsrc=r=48000:cl=stereo,atrim=duration={d},asetpts=PTS-STARTPTS[a{i}]"
            ));
        }
    }
    // The storyline's end; past it, silence to the timeline's end, where something lies there.
    let end: f64 = items.iter().map(|i| i.seconds).sum();
    let tail = length - end;
    let tailed = tail >= 0.5e-6;
    if tailed {
        chains.push(format!(
            "anullsrc=r=48000:cl=stereo,atrim=duration={tail:.6},asetpts=PTS-STARTPTS[a{}]",
            items.len()
        ));
    }
    let pieces = items.len() + usize::from(tailed);
    let joined: String = (0..pieces).map(|i| format!("[a{i}]")).collect();
    // Where what is heard ends: the timeline's end.
    let until = if tailed { length } else { end };
    let mut mixed = Vec::new();
    for (j, l) in laid.iter().enumerate() {
        let Some(db) = l.sound.gain().heard(l.edit) else {
            continue;
        };
        // None, or all of it before the timeline's start.
        if !l.clip.has_audio
            || l.sound.duration() <= 0.0
            || l.sound.at_s + l.sound.duration() <= 0.0
        {
            continue;
        }
        let speed = l.sound.speed();
        let d = format!("{:.6}", l.sound.duration());
        a.extend([
            "-ss".into(),
            format!("{:.6}", l.sound.in_s),
            "-t".into(),
            format!("{:.6}", l.sound.cut()),
        ]);
        a.extend(["-i".into(), l.path.display().to_string()]);
        let level = Gain::filter(db);
        let delay = (l.sound.at_s.max(0.0) * 1000.0).round() as u64;
        let tempo = tempo_filters(speed);
        // Its fades over what is heard of it, to the timeline's end.
        let heard = l.sound.duration().min(until - l.sound.at_s).max(0.0);
        let fades = l.sound.fades().sound_filters(heard);
        // A sound laid from before the timeline's start (the owner, 2026-12-23: a piece moved past 0:00 is kept
        // whole, and what lies before it isn't exported): made whole, its fades where they are, then what lies
        // before 0:00 left out.
        let before = (-l.sound.at_s).max(0.0);
        let head = if before > 0.0 {
            format!("atrim=start={before:.6},asetpts=PTS-STARTPTS,")
        } else {
            String::new()
        };
        chains.push(format!(
            "[{input}:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,{level}{tempo}\
             atrim=duration={d},asetpts=PTS-STARTPTS,{fades}{head}adelay=delays={delay}:all=1[l{j}]"
        ));
        mixed.push(format!("[l{j}]"));
        input += 1;
    }
    if mixed.is_empty() {
        chains.push(format!("{joined}concat=n={pieces}:v=0:a=1[sound]"));
    } else {
        // The storyline's sound, with the silence after it, sets the length (`duration=first`): the timeline's.
        chains.push(format!("{joined}concat=n={pieces}:v=0:a=1[story]"));
        chains.push(format!(
            "[story]{}amix=inputs={}:duration=first:normalize=0[sound]",
            mixed.concat(),
            mixed.len() + 1
        ));
    }
    a.extend(["-filter_complex".into(), chains.join(";")]);
    a.extend(
        [
            "-map", "[sound]", "-c:a", "aac", "-b:a", "256k", "-f", "mp4",
        ]
        .map(String::from),
    );
    a.push(out.display().to_string());
    a
}

/// The `ffmpeg` arguments that put a timeline's picture and sound into one film, neither encoded again.
pub fn mux_args(
    picture: &Path,
    sound: &Path,
    out: &Path,
    codec: crate::ffmpeg::Codec,
) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-nostdin", "-y", "-i"]
        .map(String::from)
        .into();
    a.push(picture.display().to_string());
    a.push("-i".into());
    a.push(sound.display().to_string());
    a.extend(
        [
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
            "-f",
            codec.muxer(),
        ]
        .map(String::from),
    );
    a.push(out.display().to_string());
    a
}

/// Runs ffmpeg with `args`, failing with what it said.
pub fn run(args: &[String]) -> Result<()> {
    let out = std::process::Command::new(crate::ffmpeg::program())
        .args(args)
        .output()?;
    anyhow::ensure!(
        out.status.success(),
        "ffmpeg failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's project reads here, as it is, and writes back with the same keys.
    #[test]
    fn the_phones_project_reads_as_it_is() {
        let phone = r#"{"id":"p1765700000000","name":"Walk","width":1920,"height":1080,"fps_num":30,"fps_den":1,
            "items":[{"key":"k1","in_s":0.5,"out_s":2.0,"grade_from":"shared:abc"},{"key":"k2","in_s":0,"out_s":1}],
            "updated":1765700000000}"#;
        let t: Timeline = serde_json::from_str(phone).unwrap();
        assert_eq!(
            (t.width, t.height, t.fps_num, t.items.len()),
            (1920, 1080, 30, 2)
        );
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["items"][0]["in_s"], 0.5);
        assert!(back["items"][0].get("grade").is_none());
        let bare: Timeline = serde_json::from_str(r#"{"id":"a","name":"b"}"#).unwrap();
        assert_eq!(
            (bare.width, bare.height, bare.fps_num, bare.fps_den),
            (3840, 2160, 60, 1)
        );
    }

    #[test]
    fn a_timeline_is_checked_as_the_prototype_checks_it() {
        let mut t = Timeline::create("  A walk ", 1);
        assert_eq!((t.name.as_str(), t.id.as_str()), ("A walk", "p1"));
        t.items = vec![Item {
            id: None,
            key: "k".into(),
            in_s: 0.5,
            out_s: 2.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        }];
        let lengths = |k: &str| (k == "k").then_some(2.0);
        t.validate(lengths).unwrap();
        t.items[0].out_s = 2.2;
        assert!(t.validate(lengths).is_err());
        t.items[0] = Item {
            id: None,
            key: "gone".into(),
            in_s: 0.0,
            out_s: 1.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        };
        assert!(t.validate(lengths).is_err());
        t.items.clear();
        t.width = 15;
        assert!(t.validate(lengths).is_err());
        assert_eq!(Timeline::create("", 2).name, "Untitled");
    }

    /// An item's frames are its length at the timeline's rate, so the sound, cut to the same, stays with them.
    #[test]
    fn items_take_whole_frames() {
        let mut t = Timeline::create("x", 1);
        t.fps_num = 30;
        let it = |in_s, out_s| Item {
            id: None,
            key: "k".into(),
            in_s,
            out_s,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        };
        t.items = vec![it(0.0, 1.0), it(0.0, 0.51), it(0.0, 0.001)];
        assert_eq!(
            t.items.iter().map(|i| t.frames_of(i)).collect::<Vec<_>>(),
            [30, 15, 1]
        );
        assert_eq!(t.frames(), 46);
    }

    /// The timeline runs from its first frame to its last, whatever holds it (the owner, 2026-12-17; the phone's
    /// `length`): the storyline, or an overlay (a picture's too) or a separated sound past its end, to the last frame
    /// whose time is within it. The phone's `aPictureAfterTheStorylinesEndIsPartOfTheTimeline`: a storyline of 2 s
    /// and a picture from 2.5 s for a second is 3.5 s long.
    #[test]
    fn the_timeline_runs_to_its_last_frame_whatever_holds_it() {
        let mut t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "fps_num": 30, "items": [{ "key": "grey", "in_s": 0, "out_s": 2 }],
        }))
        .unwrap();
        assert_eq!((t.length_frames(), t.length()), (60, 2.0), "the storyline");
        t.other.insert(
            "overlays".into(),
            serde_json::json!([{ "kind": "picture", "key": "white", "in_s": 0, "out_s": 1, "at_s": 2.5, "lane": 0 }]),
        );
        assert_eq!((t.length_frames(), t.length()), (105, 3.5));
        assert_eq!(t.duration(), 2.0, "the storyline's own length is as it was");
        // A sound past them both, at its speed; one ending a frame and a bit later takes that frame too.
        t.audio = serde_json::from_value(serde_json::json!([
            { "key": "s", "in_s": 0, "out_s": 2, "at_s": 2.0, "speed": 0.5 }
        ]))
        .unwrap();
        assert_eq!(t.length_frames(), 180);
        t.audio[0].at_s = 2.0 + 0.4 / 30.0;
        assert_eq!(t.length_frames(), 181);
        // Within the storyline, nothing changes.
        t.audio[0].at_s = 0.0;
        t.audio[0].other.clear();
        t.other.clear();
        assert_eq!(t.length_frames(), t.frames());
    }

    /// A picture in the storyline (the owner, 2026-12-17; the phone's `"kind": "picture"`): it takes a stretch of
    /// the storyline as long as it shows, at no speed but 1; it isn't a clip, so it isn't checked against one, nor
    /// read as one (`clip_keys`), and `missing` names it where the server hasn't the picture, as a picture
    /// overlay's.
    #[test]
    fn a_picture_in_the_storyline_takes_its_stretch_and_is_no_clip() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "fps_num": 30, "items": [
                { "key": "grey", "in_s": 0, "out_s": 2 },
                { "kind": "picture", "key": "white", "in_s": 0, "out_s": 1, "speed": 4, "fade_in": 0.25 },
                { "kind": "title", "key": "grey", "in_s": 1, "out_s": 2 }
            ],
            "audio": [{ "key": "s", "in_s": 0, "out_s": 1, "at_s": 0 }],
            "overlays": [
                { "kind": "picture", "key": "p", "out_s": 1 },
                { "key": "v", "out_s": 1, "lane": -1 },
                { "kind": "picture", "key": "white", "out_s": 1, "lane": 1 }
            ]
        }))
        .unwrap();
        let picture = &t.items[1];
        assert!(picture.is_picture() && !t.items[0].is_picture() && !t.items[2].is_picture());
        assert_eq!((picture.speed(), picture.duration()), (1.0, 1.0));
        assert_eq!(picture.fades().fade_in, 0.25);
        assert_eq!(t.starts(), [0.0, 2.0, 3.0]);
        assert_eq!(t.frames(), 60 + 30 + 30);
        assert_eq!(t.clip_keys(), ["grey", "s", "v"]);
        assert_eq!(t.picture_keys(), ["white", "p"]);
        assert_eq!(t.missing(|k| k != "white"), ["white"]);
        assert_eq!(t.missing(|k| k == "grey" || k == "s"), ["white", "p", "v"]);
        // Checked as a picture: no clip's length, only that it shows for a while.
        let clips = |k: &str| (k == "grey" || k == "s").then_some(4.0);
        assert!(t.validate(clips).is_ok());
        let mut nothing = t.clone();
        nothing.items[1].out_s = 0.0;
        assert!(nothing.validate(clips).is_err());
        // Kept as it came: `kind` among the item's own fields.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["items"][1]["kind"], "picture");
        assert_eq!(back["items"][1]["speed"], 4);
        assert!(back["items"][0].get("kind").is_none());
    }

    #[test]
    fn an_items_edit_is_its_clips_cut_by_it() {
        let clip = ClipEdit {
            in_s: 3.0,
            turns: 1,
            volume_db: -6.0,
            grade: Some(EditParams::default()),
            ..ClipEdit::default()
        };
        let mut item = Item {
            id: None,
            key: "k".into(),
            in_s: 1.0,
            out_s: 2.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        };
        let e = item.edit(&clip);
        assert_eq!(
            (e.in_s, e.out_s, e.turns, e.volume_db),
            (1.0, Some(2.0), 1, -6.0)
        );
        assert!(e.grade.is_some());
        let own = EditParams {
            saturation: 20.0,
            ..EditParams::default()
        };
        item.grade = Some(own.clone());
        assert_eq!(item.edit(&clip).grade, Some(own));
    }

    #[test]
    fn pictures_fit_the_frame_with_black_around() {
        assert_eq!(fit_inside([1920, 1080], [3840, 2160]), [3840, 2160]);
        assert_eq!(fit_inside([1080, 1920], [1920, 1080]), [608, 1080]);
        assert_eq!(fit_inside([4000, 3000], [1920, 1080]), [1440, 1080]);
        let picture = vec![0xffu8; 2 * 2 * 8];
        let out = letterbox(&picture, [2, 2], [4, 2]);
        let px = |x: usize| out[x * 8];
        assert_eq!([px(0), px(1), px(2), px(3)], [0, 0xff, 0xff, 0]);
    }

    /// The phone's separated sound: an item whose sound was separated is silence, a sound laid half a second in is
    /// heard from there, and on past the storyline's end to its own, where the timeline ends (the owner,
    /// 2026-12-17: nothing is cut at the storyline's end).
    #[test]
    fn separated_sound_is_mixed_where_it_is_laid() {
        use crate::media::{self, Colour};
        let dir = tempfile::tempdir().unwrap();
        let Some(src) = crate::ffmpeg::tests::make_clip(dir.path(), "tone.mp4", Colour::Sdr, 3)
        else {
            return;
        };
        let clip = media::probe(&src, 0, "tone.mp4", "k".into()).unwrap();
        assert!(clip.has_audio);
        let plain = ClipEdit::default();
        let items = [Sound {
            path: &src,
            clip: Some(&clip),
            edit: &plain,
            seconds: 1.0,
            silent: true,
            speed: 1.0,
            fades: Fades::default(),
            gain: Gain::default(),
        }];
        let laid_at = SeparatedSound {
            id: None,
            key: "k".into(),
            in_s: 0.0,
            out_s: 2.5,
            at_s: 0.5,
            other: Default::default(),
        };
        let laid = [Laid {
            path: &src,
            clip: &clip,
            edit: &plain,
            sound: &laid_at,
        }];
        let out = dir.path().join("sound.mp4");
        run(&sound_args(&items, &laid, 3.0, &out)).unwrap();
        let length: f64 = String::from_utf8_lossy(
            &std::process::Command::new(crate::ffmpeg::probe_program())
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&out)
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .parse()
        .unwrap();
        assert!(
            (length - 3.0).abs() < 0.06,
            "as long as the timeline, to the sound's end: {length} s"
        );
        // The mean level of a stretch, in dB.
        let level = |from: f64, to: f64| -> f64 {
            let o = std::process::Command::new(crate::ffmpeg::program())
                .args([
                    "-hide_banner",
                    "-nostdin",
                    "-ss",
                    &from.to_string(),
                    "-t",
                    &(to - from).to_string(),
                    "-i",
                ])
                .arg(&out)
                .args(["-af", "volumedetect", "-f", "null", "-"])
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&o.stderr);
            err.lines()
                .find_map(|l| l.split("mean_volume:").nth(1))
                .and_then(|v| v.trim().trim_end_matches(" dB").parse().ok())
                .unwrap_or(-200.0)
        };
        assert!(
            level(0.05, 0.4) < -80.0,
            "silence before it is laid: {} dB",
            level(0.05, 0.4)
        );
        assert!(
            level(0.6, 0.95) > -50.0,
            "heard once laid: {} dB",
            level(0.6, 0.95)
        );
        assert!(
            level(1.2, 2.9) > -50.0,
            "heard past the storyline's end: {} dB",
            level(1.2, 2.9)
        );
        // Without it, the item's own sound (not separated) is heard from the start.
        let items = [Sound {
            silent: false,
            ..items.into_iter().next().unwrap()
        }];
        run(&sound_args(&items, &[], 1.0, &out)).unwrap();
        assert!(level(0.05, 0.4) > -50.0);
    }

    /// The phone's separated sound is kept as the phone writes it: `sound_apart` only where true, `audio` only where
    /// there is some, and a sound's clip must be one the server has, cut within it.
    #[test]
    fn separated_sound_round_trips_and_is_checked() {
        let json = serde_json::json!({
            "id": "p1", "name": "Cut", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1,
            "items": [
                { "id": "6f1c2a9e-3b7d-4e0a-9c55-0d8e4b1a7f20", "key": "a", "in_s": 0.0, "out_s": 2.0, "sound_apart": true, "from": { "device": "iPhone", "name": "IMG_1.MOV" } },
                { "key": "b", "in_s": 0.0, "out_s": 1.0 }
            ],
            "audio": [{ "id": "b2d4e6f8-1a3c-4e5f-8a9b-c0d1e2f3a4b5", "key": "a", "in_s": 0.5, "out_s": 1.5, "at_s": 2.25, "lane": 1 }],
            "updated": 0,
            "made_on": "phone"
        });
        let t: Timeline = serde_json::from_value(json.clone()).unwrap();
        assert!(t.items[0].sound_apart && !t.items[1].sound_apart);
        assert_eq!(
            (t.items[0].id.as_deref(), t.items[1].id.as_deref()),
            (Some("6f1c2a9e-3b7d-4e0a-9c55-0d8e4b1a7f20"), None),
            "an item's id kept, and none written where it had none"
        );
        assert_eq!(
            serde_json::to_value(&t).unwrap(),
            json,
            "written back as it came, the fields this server doesn't know too"
        );
        assert_eq!(t.items[0].other["from"]["device"], "iPhone");
        let lengths = |k: &str| match k {
            "a" => Some(3.0),
            "b" => Some(1.0),
            _ => None,
        };
        assert!(t.validate(lengths).is_ok());
        let mut far = t.clone();
        far.audio[0].out_s = 4.0;
        assert!(far.validate(lengths).is_err(), "past its clip's end");
        let mut gone = t.clone();
        gone.audio[0].key = "c".into();
        assert!(
            gone.validate(lengths).is_err(),
            "a clip the server hasn't, at export"
        );
        assert!(gone.validate_held(lengths).is_ok(), "kept in a save");
        assert_eq!(gone.missing(|k| lengths(k).is_some()), ["c"]);
        assert!(t.missing(|k| lengths(k).is_some()).is_empty());
    }

    /// A timeline of clips, each `(key, length)`, cut whole, each item with its own id; at 30 frames a second.
    fn walk(clips: &[(&str, f64)]) -> Timeline {
        let mut t = Timeline::create("Walk", 1);
        t.fps_num = 30;
        for (k, d) in clips {
            add(&mut t, k, *d);
        }
        t
    }

    /// A clip added at the end, whole (the phone's `Project.add`).
    fn add(t: &mut Timeline, key: &str, duration: f64) {
        let id = format!("id-{key}-{}", t.items.len());
        t.items.push(Item {
            id: Some(id),
            key: key.into(),
            in_s: 0.0,
            out_s: duration,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        });
    }

    /// The storyline cut at `at` seconds of the timeline (the phone's `Project.split`): the item there in two, the
    /// first half keeping its id, the second with a new one.
    fn split(t: &mut Timeline, at: f64) {
        let mut start = 0.0;
        for i in 0..t.items.len() {
            let d = t.items[i].duration();
            if at > start && at < start + d {
                let mut second = t.items[i].clone();
                second.id = Some("id-second-half".into());
                // The clip's seconds go `speed` to a second of the timeline.
                second.in_s = t.items[i].in_s + (at - start) * t.items[i].speed();
                t.items[i].out_s = second.in_s;
                t.items.insert(i + 1, second);
                return;
            }
            start += d;
        }
    }

    /// An item's sound laid on its own at the timeline's second track (the phone's `Project.separateSound`), with
    /// its speed and fades.
    fn separate(t: &mut Timeline, i: usize) {
        let at_s: f64 = t.items[..i].iter().map(Item::duration).sum();
        let it = &mut t.items[i];
        it.sound_apart = true;
        let other = it
            .other
            .iter()
            .filter(|(k, _)| {
                ["speed", "fade_in", "fade_out", "gain_db", "muted"].contains(&k.as_str())
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        t.audio.push(SeparatedSound {
            id: Some(format!("sound-{i}")),
            key: it.key.clone(),
            in_s: it.in_s,
            out_s: it.out_s,
            at_s,
            other,
        });
    }

    /// The phone's test (`aTimelinesTrimsFoldAndItsStepsAreNamed`): each step named as the phone names it.
    #[test]
    fn a_timelines_steps_are_named_as_the_phone_names_them() {
        let p0 = walk(&[("a", 10.0), ("b", 6.0)]);
        // Trimming clip 1 three times, then clip 2: two steps.
        let mut p1 = p0.clone();
        for out in [9.0, 8.0, 7.0] {
            p1.items[0].out_s = out;
        }
        let mut p = p1.clone();
        p.items[1].in_s = 1.0;
        assert_eq!(
            [summary(&p0, &p1), summary(&p1, &p)],
            ["Clip 1 trimmed", "Clip 2 trimmed"]
        );

        let mut q = p.clone();
        add(&mut q, "c", 3.0);
        assert_eq!(summary(&p, &q), "Clip added");
        let mut r = q.clone();
        let moved = r.items.remove(2);
        r.items.insert(0, moved);
        assert_eq!(summary(&q, &r), "Clips moved");
        let mut t = q.clone();
        split(&mut t, 2.0);
        assert_eq!(summary(&q, &t), "Clip 1 cut in two");
        let mut u = q.clone();
        separate(&mut u, 1);
        assert_eq!(summary(&q, &u), "Clip 2's sound separated");
        u.name = "Walk, cut".into();
        assert_eq!(
            summary(&q, &u),
            "Clip 2's sound separated · Renamed “Walk, cut”"
        );
    }

    /// The storyline's words: clips added, removed, moved, cut in two, trimmed, their sound apart or back.
    #[test]
    fn the_storylines_changes_have_their_words() {
        let a = walk(&[("a", 4.0), ("b", 4.0), ("c", 4.0)]);
        let mut more = a.clone();
        add(&mut more, "d", 1.0);
        add(&mut more, "e", 1.0);
        assert_eq!(summary(&a, &more), "2 clips added");
        assert_eq!(summary(&more, &a), "2 clips removed");
        let mut less = a.clone();
        less.items.remove(1);
        assert_eq!(summary(&a, &less), "Clip removed");
        // The same clips, another order, though one of them was trimmed too.
        let mut moved = a.clone();
        moved.items.swap(0, 2);
        moved.items[1].out_s = 3.0;
        assert_eq!(summary(&a, &moved), "Clips moved");
        // One clip twice over is a clip added, not moved.
        let mut twice = a.clone();
        let again = twice.items[1].clone();
        twice.items.insert(2, again);
        assert_eq!(summary(&a, &twice), "Clip added");

        // Cut in two: back to back, each half of the whole; ids aside.
        let mut cut = a.clone();
        split(&mut cut, 6.0);
        assert_eq!(cut.items[1].id, a.items[1].id);
        assert_ne!(cut.items[2].id, a.items[1].id);
        assert_eq!(summary(&a, &cut), "Clip 2 cut in two");
        let mut renumbered = cut.clone();
        renumbered.items[0].id = Some("another".into());
        assert_eq!(
            summary(&a, &renumbered),
            "Clip 2 cut in two",
            "an item is the same but for its id"
        );
        let mut gap = cut.clone();
        gap.items[2].in_s += 0.5;
        assert_eq!(summary(&a, &gap), "Clip added", "not back to back");
        let mut short = cut.clone();
        short.items[2].out_s -= 0.5;
        assert_eq!(summary(&a, &short), "Clip added", "not the whole clip");
        let mut graded = cut.clone();
        graded.items[0]
            .other
            .insert("from".into(), serde_json::json!({ "device": "iPhone" }));
        assert_eq!(
            summary(&a, &graded),
            "Clip added",
            "a clip before it changed too"
        );

        let mut trimmed = a.clone();
        trimmed.items[2].in_s = 1.0;
        assert_eq!(summary(&a, &trimmed), "Clip 3 trimmed");
        trimmed.items[0].out_s = 3.0;
        assert_eq!(summary(&a, &trimmed), "Clips trimmed");

        let mut apart = a.clone();
        separate(&mut apart, 0);
        separate(&mut apart, 2);
        assert_eq!(
            summary(&a, &apart),
            "Clip 1's sound separated · Clip 3's sound separated"
        );
        let mut back = apart.clone();
        back.items[0].sound_apart = false;
        back.audio.remove(0);
        assert_eq!(
            summary(&apart, &back),
            "Clip 1's sound brought back",
            "the sound that went with it isn't said again"
        );
    }

    /// The sounds' words, and the timeline's own: its name, frame, rate and export settings; two at most, and
    /// "Changed" where nothing else says it.
    #[test]
    fn the_sounds_and_settings_have_their_words() {
        let mut a = walk(&[("a", 4.0), ("b", 4.0)]);
        separate(&mut a, 0);
        separate(&mut a, 1);
        let mut gone = a.clone();
        gone.audio.remove(1);
        assert_eq!(summary(&a, &gone), "Sound removed");
        let mut moved = a.clone();
        moved.audio[1].at_s = 6.0;
        assert_eq!(summary(&a, &moved), "Sound moved");
        let mut trimmed = a.clone();
        trimmed.audio[0].out_s = 3.0;
        assert_eq!(summary(&a, &trimmed), "Sound trimmed");
        // Moved by its start being trimmed: trimmed, not moved, its length being another.
        trimmed.audio[1].at_s = 5.0;
        trimmed.audio[1].in_s = 1.0;
        assert_eq!(summary(&a, &trimmed), "Sound trimmed");
        // Moved and trimmed, each sound one way.
        moved.audio[0].in_s = 0.5;
        assert_eq!(summary(&a, &moved), "Sound moved · Sound trimmed");

        let b = walk(&[("a", 4.0)]);
        let mut framed = b.clone();
        (framed.width, framed.height) = (1920, 1080);
        assert_eq!(summary(&b, &framed), "Frame 1920 × 1080");
        let mut rated = b.clone();
        (rated.fps_num, rated.fps_den) = (2997, 100);
        assert_eq!(summary(&b, &rated), "Frame rate 29.97");
        assert_eq!(summary(&rated, &b), "Frame rate 30");
        (rated.fps_num, rated.fps_den) = (60, 2);
        assert_eq!(
            summary(&b, &rated),
            "Frame rate 30",
            "the same rate, written otherwise"
        );
        // The phone's export settings: top-level fields of its timeline.
        let mut encoded = b.clone();
        encoded
            .other
            .insert("video_codec".into(), serde_json::json!("hevc"));
        assert_eq!(summary(&b, &encoded), "Export settings");
        let mut filled = encoded.clone();
        filled.other.insert("fill".into(), true.into());
        assert_eq!(summary(&encoded, &filled), "Export settings");
        let mut many = b.clone();
        many.name = "Trip".into();
        (many.width, many.height) = (1080, 1920);
        many.other.insert("fill".into(), true.into());
        assert_eq!(summary(&b, &many), "Renamed “Trip” · Frame 1080 × 1920");

        // The overlays, as the phone names their steps.
        let with = |list: serde_json::Value| {
            let mut t = b.clone();
            t.other.insert("overlays".into(), list);
            t
        };
        let one = with(
            serde_json::json!([{ "id": "o1", "key": "k", "in_s": 0, "out_s": 2, "at_s": 1, "lane": 0 }]),
        );
        assert_eq!(summary(&b, &one), "Overlay added");
        assert_eq!(summary(&one, &b), "Overlay removed");
        let lifted = with(
            serde_json::json!([{ "id": "o1", "key": "k", "in_s": 0, "out_s": 2, "at_s": 1, "lane": 1 }]),
        );
        assert_eq!(summary(&one, &lifted), "Overlay moved");
        let cut = with(
            serde_json::json!([{ "id": "o1", "key": "k", "in_s": 0.5, "out_s": 2, "at_s": 1, "lane": 0 }]),
        );
        assert_eq!(summary(&one, &cut), "Overlay trimmed");
        let faded = with(
            serde_json::json!([{ "id": "o1", "key": "k", "in_s": 0, "out_s": 2, "at_s": 1, "lane": 0, "opacity": 0.5, "transform": { "scale": 0.5 } }]),
        );
        assert_eq!(summary(&one, &faded), "Overlay placed · Overlay’s opacity");
        // A title: words, never a missing clip; its words or look changed, "Title changed".
        let titled = with(
            serde_json::json!([{ "id": "t1", "kind": "title", "key": "title", "in_s": 0, "out_s": 4, "at_s": 0, "lane": 0, "title": { "text": "Hello" } }]),
        );
        assert!(!titled.missing(|_| false).contains(&"title".to_string()));
        let retitled = with(
            serde_json::json!([{ "id": "t1", "kind": "title", "key": "title", "in_s": 0, "out_s": 4, "at_s": 0, "lane": 0, "title": { "text": "Hello", "bold": true } }]),
        );
        assert_eq!(summary(&titled, &retitled), "Title changed");
        let same = with(
            serde_json::json!([{ "id": "t1", "kind": "title", "key": "title", "in_s": 0, "out_s": 4, "at_s": 0, "lane": 0, "title": { "text": "Hello", "size": 0.06, "colour": "#ffffff" } }]),
        );
        assert_eq!(
            summary(&titled, &same),
            "Changed",
            "a field written as its default is no change"
        );

        // Where a clip sits in the frame: placed, cropped, reset (the phone's TimelineHistoryTests).
        let mut placed = b.clone();
        placed.items[0].other.insert(
            "transform".into(),
            serde_json::json!({ "x": 0.2, "scale": 0.5 }),
        );
        assert_eq!(summary(&b, &placed), "Clip 1 placed");
        let mut cropped = placed.clone();
        cropped.items[0].other["transform"]["crop"] = serde_json::json!({ "left": 0.1 });
        assert_eq!(summary(&placed, &cropped), "Clip 1 cropped");
        assert_eq!(summary(&cropped, &b), "Clip 1 reset in the frame");
        let mut identity = b.clone();
        identity.items[0].other.insert(
            "transform".into(),
            serde_json::json!({ "x": 0, "scale": 1, "crop": {} }),
        );
        assert_eq!(
            summary(&b, &identity),
            "Changed",
            "an identity transform moves nothing"
        );

        let mut graded = b.clone();
        graded.items[0].grade = Some(EditParams::default());
        assert_eq!(summary(&b, &graded), "Changed");
        assert_eq!(summary(&b, &b), "Changed");
    }

    /// Numbers as the phone's `formatted()` writes them.
    #[test]
    fn numbers_are_written_as_the_phone_writes_them() {
        assert_eq!(formatted(30.0), "30");
        assert_eq!(formatted(29.97), "29.97");
        assert_eq!(formatted(30000.0 / 1001.0), "29.97003");
        assert_eq!(formatted(24000.0 / 1001.0), "23.976024");
        assert_eq!(formatted(0.5), "0.5");
        assert_eq!(formatted(1000.0), "1,000");
        assert_eq!(formatted(1234567.25), "1,234,567.25");
    }

    /// A clip of `seconds` at 30 frames a second, of sound alone (its `has_audio`), for `sound_args`.
    fn sounding(seconds: f64) -> Clip {
        serde_json::from_value(serde_json::json!({
            "key": "k", "rel": "a.m4a", "root": 0, "name": "a.m4a", "size": 1, "duration": seconds, "width": 16,
            "height": 16, "fpsNum": 30, "fpsDen": 1, "codec": "av1", "codecTag": "", "bits": 10, "fullRange": false,
            "colour": "hlg", "rotation": 0, "hasAudio": true, "timecode": null, "created": null, "camera": null,
        }))
        .unwrap()
    }

    /// A sound laid from before the timeline's start (the owner, 2026-12-23: a piece moved past 0:00 by another's
    /// movement is kept whole, and "won't make it to the export"): what lies before 0:00 isn't heard, the rest is
    /// heard from 0:00 where it would be, and one that lies wholly before it is left out.
    #[test]
    fn a_sound_laid_before_the_timelines_start_is_heard_from_its_start_on() {
        use crate::media::{self, Colour};
        let dir = tempfile::tempdir().unwrap();
        let Some(src) = crate::ffmpeg::tests::make_clip(dir.path(), "tone.mp4", Colour::Sdr, 3)
        else {
            return;
        };
        let clip = media::probe(&src, 0, "tone.mp4", "k".into()).unwrap();
        let plain = ClipEdit::default();
        let items = [Sound {
            path: &src,
            clip: Some(&clip),
            edit: &plain,
            seconds: 3.0,
            silent: true,
            speed: 1.0,
            fades: Fades::default(),
            gain: Gain::default(),
        }];
        let sound = |at_s: f64| SeparatedSound {
            id: None,
            key: "k".into(),
            in_s: 0.0,
            out_s: 2.5,
            at_s,
            other: Default::default(),
        };
        // 2.5 s from 1.5 s before the start: its last second is heard, over the timeline's first.
        let (early, gone) = (sound(-1.5), sound(-3.0));
        let laid = [&early, &gone].map(|sound| Laid {
            path: &src,
            clip: &clip,
            edit: &plain,
            sound,
        });
        let args = sound_args(&items, &laid, 3.0, &dir.path().join("sound.mp4"));
        let chain = args.join(" ");
        assert!(
            chain.contains("atrim=start=1.500000,asetpts=PTS-STARTPTS,adelay=delays=0:all=1[l0]"),
            "{chain}"
        );
        assert!(
            !chain.contains("[l1]"),
            "one wholly before the start is left out: {chain}"
        );
        let out = dir.path().join("sound.mp4");
        run(&args).unwrap();
        let level = |from: f64, to: f64| -> f64 {
            let o = std::process::Command::new(crate::ffmpeg::program())
                .args([
                    "-hide_banner",
                    "-nostdin",
                    "-ss",
                    &from.to_string(),
                    "-t",
                    &(to - from).to_string(),
                    "-i",
                ])
                .arg(&out)
                .args(["-af", "volumedetect", "-f", "null", "-"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stderr)
                .lines()
                .find_map(|l| l.split("mean_volume:").nth(1).map(str::to_string))
                .and_then(|v| v.trim().trim_end_matches(" dB").parse().ok())
                .unwrap_or(-200.0)
        };
        assert!(
            level(0.1, 0.9) > -50.0,
            "heard from the start: {} dB",
            level(0.1, 0.9)
        );
        assert!(
            level(1.2, 2.8) < -80.0,
            "and no longer than it is: {} dB",
            level(1.2, 2.8)
        );
        // Kept by a save's checks, and the timeline no longer for it.
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "t", "name": "n", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1, "items": [],
            "audio": [{ "key": "k", "in_s": 0, "out_s": 2.5, "at_s": -1.5 }], "updated": 0
        }))
        .unwrap();
        assert!(t.validate(|_| Some(3.0)).is_ok());
        assert_eq!(t.length_frames(), (1.0 * t.fps()) as u64);
    }

    /// A timeline without speeds or fades makes its sound with the same arguments as before they were read
    /// (taken from the code before them), so its film is the same, byte for byte.
    #[test]
    fn sound_without_speed_or_fades_is_made_as_before() {
        let clip = sounding(3.0);
        let p = std::path::PathBuf::from("/a.mp4");
        let loud = ClipEdit {
            in_s: 0.25,
            out_s: Some(1.25),
            volume_db: -6.0,
            ..ClipEdit::default()
        };
        let plain = ClipEdit {
            in_s: 1.0,
            out_s: Some(2.0),
            ..ClipEdit::default()
        };
        let sound = |edit, seconds, silent| Sound {
            path: &p,
            clip: Some(&clip),
            edit,
            seconds,
            silent,
            speed: 1.0,
            fades: Fades::default(),
            gain: Gain::default(),
        };
        let items = [sound(&loud, 1.0, false), sound(&plain, 0.5, true)];
        let s = SeparatedSound {
            id: None,
            key: "k".into(),
            in_s: 0.5,
            out_s: 2.0,
            at_s: 0.75,
            other: Default::default(),
        };
        let laid = [Laid {
            path: &p,
            clip: &clip,
            edit: &loud,
            sound: &s,
        }];
        let out = Path::new("/o.m4a");
        let before: [&[&str]; 2] = [
            &[
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-ss",
                "0.250000",
                "-t",
                "1.000000",
                "-i",
                "/a.mp4",
                "-ss",
                "0.500000",
                "-t",
                "1.500000",
                "-i",
                "/a.mp4",
                "-filter_complex",
                "[0:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-6.00dB,apad,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a0];anullsrc=r=48000:cl=stereo,atrim=duration=0.500000,asetpts=PTS-STARTPTS[a1];[1:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-6.00dB,atrim=duration=1.500000,asetpts=PTS-STARTPTS,adelay=delays=750:all=1[l0];[a0][a1]concat=n=2:v=0:a=1[story];[story][l0]amix=inputs=2:duration=first:normalize=0[sound]",
                "-map",
                "[sound]",
                "-c:a",
                "aac",
                "-b:a",
                "256k",
                "-f",
                "mp4",
                "/o.m4a",
            ],
            &[
                "-hide_banner",
                "-v",
                "error",
                "-nostdin",
                "-y",
                "-ss",
                "0.250000",
                "-t",
                "1.000000",
                "-i",
                "/a.mp4",
                "-filter_complex",
                "[0:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-6.00dB,apad,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a0];anullsrc=r=48000:cl=stereo,atrim=duration=0.500000,asetpts=PTS-STARTPTS[a1];[a0][a1]concat=n=2:v=0:a=1[sound]",
                "-map",
                "[sound]",
                "-c:a",
                "aac",
                "-b:a",
                "256k",
                "-f",
                "mp4",
                "/o.m4a",
            ],
        ];
        assert_eq!(sound_args(&items, &laid, 1.5, out), before[0]);
        assert_eq!(sound_args(&items, &[], 1.5, out), before[1]);
    }

    /// A piece's own level (`gain_db`, `muted`) is added to its clip's in the export, piece by piece: two halves of
    /// one clip at −6 dB, the second at −20 dB of its own, are played at −6 and −26 dB; a separated sound at +3 dB
    /// of its own at −3 dB; a piece muted, or its clip muted, is silence. Read as the clip's level is: kept to
    /// −40…+12 dB, none where it isn't a number, muted only where `true`.
    #[test]
    fn each_pieces_level_is_added_to_its_clips() {
        let clip = sounding(4.0);
        let p = std::path::PathBuf::from("/a.mp4");
        let file = ClipEdit {
            volume_db: -6.0,
            ..ClipEdit::default()
        };
        let muted = ClipEdit {
            muted: true,
            ..file.clone()
        };
        let gain = |v: serde_json::Value| Gain::of(v.as_object().unwrap());
        assert_eq!(gain(serde_json::json!({})), Gain::default());
        assert_eq!(
            gain(serde_json::json!({ "gain_db": -99, "muted": "yes" })),
            Gain {
                db: -40.0,
                muted: false
            }
        );
        assert_eq!(gain(serde_json::json!({ "gain_db": 30 })).db, 12.0);
        assert_eq!(gain(serde_json::json!({ "gain_db": "loud" })).db, 0.0);
        let half = |edit, gain| Sound {
            path: &p,
            clip: Some(&clip),
            edit,
            seconds: 1.0,
            silent: false,
            speed: 1.0,
            fades: Fades::default(),
            gain,
        };
        let quiet = Gain {
            db: -20.0,
            muted: false,
        };
        let off = Gain {
            db: 0.0,
            muted: true,
        };
        let items = [
            half(&file, Gain::default()),
            half(&file, quiet),
            half(&file, off),
            half(&muted, Gain::default()),
            half(
                &file,
                Gain {
                    db: 6.0,
                    muted: false,
                },
            ),
        ];
        let s: SeparatedSound = serde_json::from_value(serde_json::json!({
            "key": "k", "in_s": 0, "out_s": 1, "at_s": 0, "gain_db": 3
        }))
        .unwrap();
        let laid = [Laid {
            path: &p,
            clip: &clip,
            edit: &file,
            sound: &s,
        }];
        let args = sound_args(&items, &laid, 5.0, Path::new("/o.m4a"));
        let graph = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
        assert_eq!(
            graph,
            "[0:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-6.00dB,apad,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a0];\
             [1:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-26.00dB,apad,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a1];\
             anullsrc=r=48000:cl=stereo,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a2];\
             anullsrc=r=48000:cl=stereo,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a3];\
             [2:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,apad,atrim=duration=1.000000,asetpts=PTS-STARTPTS[a4];\
             [3:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,volume=-3.00dB,atrim=duration=1.000000,asetpts=PTS-STARTPTS,adelay=delays=0:all=1[l0];\
             [a0][a1][a2][a3][a4]concat=n=5:v=0:a=1[story];[story][l0]amix=inputs=2:duration=first:normalize=0[sound]",
            "−6 dB, −26 dB, muted by the piece, muted by the clip, 0 dB (−6 + 6: no filter); the sound at −3 dB"
        );
        // A sound muted on its own is left out of the mix.
        let mut hushed = s.clone();
        hushed.other.insert("muted".into(), true.into());
        let laid = [Laid {
            sound: &hushed,
            ..laid[0]
        }];
        let args = sound_args(&items[..1], &laid, 1.0, Path::new("/o.m4a"));
        assert!(!args.iter().any(|a| a.contains("[l0]")), "{args:?}");
        // History names it.
        let a = walk(&[("a", 4.0)]);
        let mut b = a.clone();
        b.items[0].other.insert("gain_db".into(), (-6).into());
        assert_eq!(summary(&a, &b), "Level");
    }

    /// The web's "the storyline is laid in whole frames" and the phone's `WholeFramesTests`, with the same answers:
    /// each item its nearest whole frames; a length that ends half way through a frame takes the frame before, so
    /// a clip cut in two on a frame keeps its frames and nothing after it moves.
    #[test]
    fn an_item_takes_whole_frames_and_keeps_them_when_cut() {
        let cut = 10.0 * 1001.0 / 24000.0;
        let mut t = walk(&[]);
        t.fps_num = 24;
        for _ in 0..100 {
            add(&mut t, "k", cut);
        }
        assert_eq!(t.frames_of(&t.items[0]), 10);
        assert_eq!((t.frames(), t.starts()[99]), (1000, 990.0 / 24.0));
        // 813.55 s at 30 a second is frame 24406 and a half: the frame before.
        let tie = walk(&[("a", 813.55), ("b", 1.0)]);
        assert_eq!(tie.frames_of(&tie.items[0]), 24406);
        for k in [2419u32, 2, 12000, 24405] {
            let mut halves = tie.clone();
            split(&mut halves, f64::from(k) / 30.0);
            assert_eq!(halves.items.len(), 3, "cut at frame {k}");
            assert_eq!(halves.frames_of(&halves.items[0]), u64::from(k));
            assert_eq!(halves.frames(), tie.frames(), "cut at frame {k}");
        }
    }

    /// The phone's `aClipsSpeedSetsItsLengthAndCutsStayInItsOwnSeconds`: a clip's length on the timeline is its cut
    /// at its speed, where the next starts with it; a cut and a separated sound stay in the clip's own seconds; fades
    /// are kept within the length; how much shows through a fade; the fields kept as they came.
    #[test]
    fn a_clips_speed_sets_its_length_and_its_fades_stay_within_it() {
        let mut p = walk(&[("a", 10.0), ("b", 4.0)]);
        p.items[0].other.insert("speed".into(), 2.into());
        assert_eq!(
            (p.items[0].duration(), p.duration(), p.starts()),
            (5.0, 9.0, vec![0.0, 5.0])
        );
        assert_eq!(p.frames_of(&p.items[0]), 150);
        // Cut at 2 s of the timeline: 4 s into the clip.
        split(&mut p, 2.0);
        assert_eq!(
            (p.items[0].out_s, p.items[1].in_s, p.items[1].speed()),
            (4.0, 4.0, 2.0)
        );
        // Its sound separated keeps the speed, so it lasts as long as its picture.
        separate(&mut p, 1);
        assert_eq!(
            (p.audio[0].speed(), p.audio[0].duration(), p.audio[0].cut()),
            (2.0, p.items[1].duration(), 6.0)
        );
        // Slowed, then fades longer than it, kept within it.
        p.items[2].other.insert("speed".into(), 0.5.into());
        assert_eq!(p.items[2].duration(), 8.0);
        let kept = Fades {
            fade_in: 6.0,
            fade_out: 6.0,
        }
        .within(p.items[2].duration());
        assert!((kept.fade_in + kept.fade_out - 8.0).abs() < 1e-9);
        assert_eq!(kept.fade_in, kept.fade_out, "both scaled down alike");
        let one = Fades {
            fade_in: 1.0,
            fade_out: 6.0,
        }
        .within(3.5);
        // Each first kept to the length (6 to 3.5), then both scaled down alike to fill it.
        assert!((one.fade_in + one.fade_out - 3.5).abs() < 1e-9);
        assert!((one.fade_out / one.fade_in - 3.5).abs() < 1e-9);
        let f = Fades {
            fade_in: 2.0,
            fade_out: 2.0,
        };
        assert_eq!(
            [
                f.at(0.0, 8.0),
                f.at(1.0, 8.0),
                f.at(4.0, 8.0),
                f.at(7.5, 8.0)
            ],
            [0.0, 0.5, 1.0, 0.25]
        );
        assert_eq!(Fades::default().at(0.0, 8.0), 1.0, "none: all of it");
        // Read as the phone reads them: a speed kept to 0.1…16, a fade not below nothing, a field that isn't a
        // number its default.
        let read = |v: serde_json::Value| -> Item {
            serde_json::from_value(
                serde_json::json!({ "key": "k", "in_s": 0, "out_s": 4 })
                    .as_object()
                    .unwrap()
                    .clone()
                    .into_iter()
                    .chain(v.as_object().unwrap().clone())
                    .collect::<serde_json::Map<_, _>>()
                    .into(),
            )
            .unwrap()
        };
        assert_eq!(read(serde_json::json!({ "speed": 40 })).speed(), 16.0);
        assert_eq!(read(serde_json::json!({ "speed": 0.01 })).speed(), 0.1);
        assert_eq!(read(serde_json::json!({ "speed": "fast" })).speed(), 1.0);
        assert_eq!(read(serde_json::json!({})).speed(), 1.0);
        assert_eq!(
            read(serde_json::json!({ "fade_in": -1, "fade_out": 0.5 })).fades(),
            Fades {
                fade_in: 0.0,
                fade_out: 0.5
            }
        );
        // Kept as they came: left out where the phone left them out, written back as it wrote them.
        let plain = serde_json::to_string(&walk(&[("a", 1.0)])).unwrap();
        assert!(!plain.contains("speed") && !plain.contains("fade_in"));
        let phone = serde_json::json!({
            "id": "p1", "name": "S", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1,
            "items": [{ "id": "i1", "key": "a", "in_s": 0.0, "out_s": 4.0, "speed": 2, "fade_in": 0.5, "fade_out": 1 }],
            "audio": [{ "id": "s1", "key": "a", "in_s": 0.0, "out_s": 4.0, "at_s": 0.0, "speed": 2, "fade_in": 0.5 }],
            "updated": 0,
            "overlays": [{ "id": "o1", "kind": "title", "key": "title", "in_s": 0, "out_s": 2, "at_s": 0, "fade_out": 0.25 }]
        });
        let t: Timeline = serde_json::from_value(phone.clone()).unwrap();
        assert_eq!(serde_json::to_value(&t).unwrap(), phone);
        assert_eq!(
            (t.items[0].duration(), t.audio[0].duration(), t.duration()),
            (2.0, 2.0, 2.0)
        );
        assert_eq!(crate::overlay::of(&t)[0].fades().fade_out, 0.25);
    }

    /// The phone's words for a clip's speed ("Clip 2 at 2×", a whole number without decimals, any other as Swift
    /// writes it) and for any fades ("Fades").
    #[test]
    fn speeds_and_fades_have_the_phones_words() {
        let a = walk(&[("a", 4.0), ("b", 4.0), ("c", 4.0)]);
        let mut fast = a.clone();
        fast.items[1].other.insert("speed".into(), 2.into());
        assert_eq!(summary(&a, &fast), "Clip 2 at 2×");
        let mut slow = fast.clone();
        slow.items[1].other.insert("speed".into(), 0.5.into());
        assert_eq!(summary(&fast, &slow), "Clip 2 at ½×");
        let mut odd = a.clone();
        odd.items[0].other.insert("speed".into(), 1.25.into());
        odd.items[2].other.insert("speed".into(), 3.0.into());
        assert_eq!(summary(&a, &odd), "Clip 1 at 1.25× · Clip 3 at 3×");
        assert_eq!(summary(&odd, &a), "Clip 1 at 1× · Clip 3 at 1×");
        // The same speed, written otherwise, or past the phone's range as it reads it: no change.
        let mut same = fast.clone();
        same.items[1].other.insert("speed".into(), 2.0.into());
        assert_eq!(summary(&fast, &same), "Changed");
        let mut trimmed = a.clone();
        trimmed.items[0].out_s = 3.0;
        trimmed.items[0].other.insert("speed".into(), 2.into());
        assert_eq!(summary(&a, &trimmed), "Clip 1 trimmed · Clip 1 at 2×");

        let mut faded = a.clone();
        faded.items[2].other.insert("fade_in".into(), 1.into());
        assert_eq!(summary(&a, &faded), "Fades");
        faded.items[2]
            .other
            .insert("transform".into(), serde_json::json!({ "x": 0.1 }));
        assert_eq!(summary(&a, &faded), "Fades · Clip 3 placed");
        let mut apart = a.clone();
        separate(&mut apart, 0);
        let mut sound_faded = apart.clone();
        sound_faded.audio[0]
            .other
            .insert("fade_out".into(), 0.5.into());
        assert_eq!(summary(&apart, &sound_faded), "Fades");
        let with = |o: serde_json::Value| {
            let mut t = a.clone();
            t.other.insert("overlays".into(), serde_json::json!([o]));
            t
        };
        let title = with(
            serde_json::json!({ "id": "t", "kind": "title", "key": "title", "in_s": 0, "out_s": 2 }),
        );
        let title_faded = with(
            serde_json::json!({ "id": "t", "kind": "title", "key": "title", "in_s": 0, "out_s": 2, "fade_in": 0.25 }),
        );
        assert_eq!(summary(&title, &title_faded), "Fades");

        // A sound's length is its cut at its speed: moved where that stays, trimmed where its cut changes.
        let mut quick = apart.clone();
        quick.audio[0].other.insert("speed".into(), 2.into());
        let mut moved = quick.clone();
        moved.audio[0].at_s = 1.0;
        assert_eq!(summary(&quick, &moved), "Sound moved");

        // A lane clip's own speed (the owner, 2026-12-17), as the phone says it: "Overlay at 2×", the first overlay
        // whose speed changed, after the overlays' other words and before a rename; its length its cut at its speed.
        let clip = |o: serde_json::Value| {
            let mut v = serde_json::json!({ "id": "o", "key": "k", "in_s": 0, "out_s": 4, "at_s": 1, "lane": 0 });
            v.as_object_mut()
                .unwrap()
                .extend(o.as_object().unwrap().clone());
            with(v)
        };
        let plain = clip(serde_json::json!({}));
        let fast = clip(serde_json::json!({ "speed": 2 }));
        assert_eq!(summary(&plain, &fast), "Overlay at 2×");
        assert_eq!(
            summary(&fast, &clip(serde_json::json!({ "speed": 0.5 }))),
            "Overlay at ½×"
        );
        assert_eq!(
            summary(&fast, &clip(serde_json::json!({ "speed": 2, "at_s": 3 }))),
            "Overlay moved",
            "at the same speed, the same length"
        );
        assert_eq!(
            summary(&plain, &clip(serde_json::json!({ "speed": 2, "at_s": 3 }))),
            "Overlay at 2×",
            "a length changed is no move"
        );
        let mut renamed = clip(serde_json::json!({ "speed": 1.25, "opacity": 0.5 }));
        renamed.name = "Run".into();
        assert_eq!(
            summary(&plain, &renamed),
            "Overlay’s opacity · Overlay at 1.25×"
        );
        renamed.other.remove("overlays");
        renamed.other.insert(
            "overlays".into(),
            serde_json::json!([{ "id": "o", "key": "k", "in_s": 0, "out_s": 4, "at_s": 1, "lane": 0, "speed": 3 }]),
        );
        assert_eq!(summary(&plain, &renamed), "Overlay at 3× · Renamed “Run”");
        // A picture's speed is always 1: nothing to say.
        let picture = |o: serde_json::Value| {
            let mut v = serde_json::json!({ "id": "o", "kind": "picture", "key": "k", "in_s": 0, "out_s": 4 });
            v.as_object_mut()
                .unwrap()
                .extend(o.as_object().unwrap().clone());
            with(v)
        };
        assert_eq!(
            summary(
                &picture(serde_json::json!({})),
                &picture(serde_json::json!({ "speed": 2 }))
            ),
            "Changed"
        );
    }

    /// Decoded sound, mono 48 kHz, as numbers.
    fn pcm(file: &Path) -> Vec<f32> {
        let o = std::process::Command::new(crate::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-i"])
            .arg(file)
            .args(["-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
            .output()
            .unwrap();
        assert!(o.status.success());
        o.stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    /// A stretch's pitch, in Hz, by its zero crossings.
    fn pitch(pcm: &[f32], from: f64, to: f64) -> f64 {
        let s = &pcm[(from * 48000.0) as usize..(to * 48000.0) as usize];
        let crossings = s
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        crossings as f64 / 2.0 / (to - from)
    }

    /// A stretch's level, in dB (its root mean square).
    fn level(pcm: &[f32], from: f64, to: f64) -> f64 {
        let s = &pcm[(from * 48000.0) as usize..(to * 48000.0) as usize];
        let power = s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64;
        10.0 * power.max(1e-20).log10()
    }

    /// A clip's sound at its speed keeps its pitch: four seconds of a clip at twice its speed, 440 Hz for two and
    /// 880 Hz for two, fill two seconds, each tone where it falls and as it was; a second of it laid at half its
    /// speed lasts two, still at 440 Hz, coming in from silence over its fade; an item's fade out goes to silence.
    #[test]
    fn sound_at_its_speed_keeps_its_pitch_and_fades() {
        if !crate::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("tones.m4a");
        let made = std::process::Command::new(crate::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-filter_complex"])
            .arg("sine=f=440:d=2[a];sine=f=880:d=2[b];[a][b]concat=n=2:v=0:a=1,volume=0.5[s]")
            .args(["-map", "[s]", "-c:a", "aac", "-b:a", "192k"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        let clip = sounding(4.0);
        let whole = ClipEdit {
            in_s: 0.0,
            out_s: Some(4.0),
            ..ClipEdit::default()
        };
        let items = [
            Sound {
                path: &src,
                clip: Some(&clip),
                edit: &whole,
                seconds: 2.0,
                silent: false,
                speed: 2.0,
                fades: Fades {
                    fade_in: 0.0,
                    fade_out: 0.25,
                },
                gain: Gain::default(),
            },
            Sound {
                path: &src,
                clip: Some(&clip),
                edit: &whole,
                seconds: 2.0,
                silent: true,
                speed: 1.0,
                fades: Fades::default(),
                gain: Gain::default(),
            },
        ];
        let slow: SeparatedSound = serde_json::from_value(serde_json::json!({
            "key": "k", "in_s": 0, "out_s": 1, "at_s": 2, "speed": 0.5, "fade_in": 1
        }))
        .unwrap();
        assert_eq!(slow.duration(), 2.0);
        let laid = [Laid {
            path: &src,
            clip: &clip,
            edit: &whole,
            sound: &slow,
        }];
        let out = dir.path().join("sound.m4a");
        let args = sound_args(&items, &laid, 4.0, &out);
        assert!(
            args.iter()
                .any(|a| a.contains("atempo=2.000000") && a.contains("atempo=0.500000"))
        );
        run(&args).unwrap();
        let s = pcm(&out);
        let length = s.len() as f64 / 48000.0;
        assert!(
            (length - 4.0).abs() < 0.06,
            "as long as the storyline: {length} s"
        );
        let (low, high, laid) = (
            pitch(&s, 0.1, 0.9),
            pitch(&s, 1.1, 1.6),
            pitch(&s, 3.1, 3.9),
        );
        assert!(
            (low - 440.0).abs() < 440.0 * 0.03,
            "the first tone at 2×: {low} Hz"
        );
        assert!(
            (high - 880.0).abs() < 880.0 * 0.03,
            "the second at 2×: {high} Hz"
        );
        assert!(
            (laid - 440.0).abs() < 440.0 * 0.03,
            "laid at 0.5×: {laid} Hz"
        );
        // The item's fade out: down to silence at its end.
        let (held, going) = (level(&s, 1.2, 1.7), level(&s, 1.95, 2.0));
        assert!(
            going < held - 15.0,
            "faded out: {going} dB against {held} dB"
        );
        // The laid sound's fade in, linear over its first second: a quarter of the way about −12 dB, then all of it.
        let (start, quarter, full) = (
            level(&s, 2.0, 2.05),
            level(&s, 2.2, 2.3),
            level(&s, 3.2, 3.9),
        );
        assert!(
            start < full - 25.0,
            "from silence: {start} dB against {full} dB"
        );
        assert!(
            (quarter - (full + 20.0 * 0.25f64.log10())).abs() < 2.5,
            "a quarter in: {quarter} dB against {full} dB"
        );
    }
}
