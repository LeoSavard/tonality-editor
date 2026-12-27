// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Videos and pictures over a timeline's storyline (module `video-editor`; docs/VIDEO.md, "Overlays"; the owner,
//! 2026-12-16: free lanes, each overlay keeping its own time when the storyline's clips move), as Tonalité for iPhone
//! writes them (`Cut/Overlay.swift`): the timeline's top-level `overlays`, kept by the server as it is (a field of the
//! timeline's `other`), read here.
//!
//! `{ id, kind, key, in_s, out_s, at_s, lane, transform, opacity, from }`: `kind` `video` (the default) or `picture`;
//! a video's `in_s`/`out_s` its cut of its clip, a picture's 0 and how long it shows; `at_s` where it starts on the
//! timeline; `lane` from 0, just above the storyline, a higher lane drawn over a lower one, or below 0, under the
//! storyline (−1 just under it, −2 under that; the owner, 2026-12-17), two overlays never overlapping on one lane;
//! `transform` as an item's (`crate::transform`); `opacity` 0 to 1, 1 where left out. A video's own `speed` and
//! `sound_apart`, as a storyline item's (the owner, 2026-12-17: a clip keeps both when it moves onto a lane): its
//! length on the timeline its cut at its speed, its sound playing from the timeline's `audio` where it is apart.
//! Nothing is cut at the storyline's end: the timeline lasts until the last overlay ends (`Timeline::length_frames`).

use serde::{Deserialize, Serialize};
use tonality_color::EditParams;

use anyhow::{Result, ensure};

use crate::edit::ClipEdit;
use crate::timeline::{Fades, Gain, SeparatedSound, Timeline, speed_of};
use crate::transform::Transform;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Video,
    Picture,
    /// Words drawn over the picture (`title`); its `key` is `title`, no clip's.
    Title,
}

/// A title's words and look, as the phone writes them (`Cut/Title.swift`): each field missing takes its default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Title {
    /// The words; `\n` between lines.
    pub text: String,
    /// The preset it was made from: `lower-third`, `centred`, `caption` or `plain`. It names it only: the fields are
    /// what is drawn.
    pub style: String,
    /// The font's size, a share of the frame's height (0.01 to 0.5).
    pub size: f64,
    /// `#rrggbb`.
    pub colour: String,
    /// A box behind the words: black at 55 %, its corners rounded by 0.6 × the padding.
    #[serde(rename = "box")]
    pub boxed: bool,
    pub bold: bool,
    /// `leading`, `centre` or `trailing`.
    pub align: String,
}

impl Default for Title {
    fn default() -> Self {
        Title {
            text: String::new(),
            style: "plain".into(),
            size: 0.06,
            colour: "#ffffff".into(),
            boxed: false,
            bold: false,
            align: "centre".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    /// A video's clip key; a picture's key.
    pub key: String,
    #[serde(default)]
    pub in_s: f64,
    pub out_s: f64,
    #[serde(default)]
    pub at_s: f64,
    /// From 0 over the storyline, a higher lane over a lower one; below 0 under it (`below`), −1 the nearest. Kept to
    /// −16…16, as the phone reads it.
    #[serde(default, deserialize_with = "lane_of")]
    pub lane: i32,
    #[serde(default = "one")]
    pub opacity: f64,
    /// The rest as the device wrote it (`transform`, `from`, …).
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

fn one() -> f64 {
    1.0
}

/// A lane as the phone reads it: a whole number, kept to −16…16.
fn lane_of<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
    Ok(i64::deserialize(d)?.clamp(-16, 16) as i32)
}

impl Overlay {
    /// A title's words and look (`None` for a video or a picture); fields it can't read take their defaults.
    pub fn title(&self) -> Option<Title> {
        (self.kind == Kind::Title).then(|| {
            self.other
                .get("title")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default()
        })
    }

    /// It lies on a lane under the storyline, drawn beneath it: it shows wherever the storyline's layer doesn't
    /// cover (a gap, past the storyline's end, around a clip cropped or made smaller, through a fade).
    pub fn below(&self) -> bool {
        self.lane < 0
    }

    /// How much of its clip it plays, in seconds of the clip (a picture's or a title's, how long it shows).
    pub fn cut(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }

    /// How long it lasts on the timeline: its cut at its speed (the phone's `Overlay.duration`).
    pub fn duration(&self) -> f64 {
        self.cut() / self.speed()
    }

    /// How fast a video's clip plays (the phone's `speed`, kept among its own fields, as an item's: 2 twice as fast,
    /// half as long on the timeline; 1 where left out, kept to 0.1…16, 1 where it isn't a number). A picture's and a
    /// title's are always 1: each shows for its length.
    pub fn speed(&self) -> f64 {
        if self.kind != Kind::Video {
            return 1.0;
        }
        speed_of(&self.other)
    }

    /// A video's sound plays apart (the phone's `sound_apart`, kept among its own fields, as an item's): from the
    /// timeline's `audio`, where the phone put it when it was separated; the overlay itself is silent.
    pub fn sound_apart(&self) -> bool {
        self.other
            .get("sound_apart")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    }

    pub fn end_s(&self) -> f64 {
        self.at_s + self.duration()
    }

    /// Where its picture sits in the frame, as an item's.
    pub fn transform(&self) -> Transform {
        self.other
            .get("transform")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    /// Seconds of the timeline over which it comes in at its start and goes at its end (`fade_in`, `fade_out`, as
    /// an item's): its opacity, and a video's sound its level.
    pub fn fades(&self) -> Fades {
        Fades::of(&self.other)
    }

    /// A video's own level on top of its clip's (`gain_db`, `muted`, as an item's: `timeline::Gain`).
    pub fn gain(&self) -> Gain {
        Gain::of(&self.other)
    }

    /// A video's own grade (`grade`, an `EditParams` as a storyline item's; agreed with the phone, docs/PEER.md
    /// S-73), kept among its own fields as it was written: `None` where it has none (or a picture's, a title's).
    /// `Err` where one is written that can't be read (`check` refuses it).
    pub fn grade(&self) -> Result<Option<EditParams>> {
        match self.other.get("grade") {
            Some(g) if self.kind == Kind::Video && !g.is_null() => {
                Ok(Some(serde_json::from_value(g.clone())?))
            }
            _ => Ok(None),
        }
    }

    /// A video's clip's own edit, with this overlay's grade where it has one (an identity grade its own too: as it
    /// came), its clip's where it has none, settled: the same rule as a storyline item's (`timeline::Item::edit`).
    /// The overlay's in and out cut it where it is read.
    pub fn edit(&self, clip: &ClipEdit) -> ClipEdit {
        ClipEdit {
            grade: self.grade().ok().flatten().or_else(|| clip.grade.clone()),
            ..clip.clone()
        }
        .settled()
    }

    /// A video's sound, mixed in as a separated sound is (`timeline::sound_args`, `Laid`): its cut of its clip,
    /// laid where the overlay starts, at its clip's level and mute with its own on top, at its speed keeping its
    /// pitch, with the overlay's fades, heard to its end (past the storyline's too). None is heard where it is apart
    /// (`sound_apart`): the export leaves it out.
    pub fn sound(&self) -> SeparatedSound {
        let mut other = serde_json::Map::new();
        for k in ["fade_in", "fade_out", "gain_db", "muted"] {
            if let Some(v) = self.other.get(k) {
                other.insert(k.into(), v.clone());
            }
        }
        let speed = self.speed();
        if speed != 1.0 {
            other.insert("speed".into(), speed.into());
        }
        SeparatedSound {
            id: self.id.clone(),
            key: self.key.clone(),
            in_s: self.in_s,
            out_s: self.out_s,
            at_s: self.at_s,
            other,
        }
    }

    /// An export's checks, as a separated sound's: where it starts, and a video's cut within its clip of `duration`
    /// seconds (`None` for a picture, which shows for `out_s − in_s`).
    pub fn check(&self, i: usize, duration: Option<f64>) -> Result<()> {
        ensure!(
            self.at_s.is_finite() && self.at_s >= 0.0,
            "overlay {i}: where it starts"
        );
        ensure!(
            self.in_s >= 0.0 && self.out_s > self.in_s,
            "overlay {i}: in and out"
        );
        if let Some(d) = duration {
            ensure!(
                self.out_s <= d + 0.05,
                "overlay {i}: in and out must lie in the clip ({d:.3} s)"
            );
        }
        if let Err(e) = self.grade() {
            anyhow::bail!("overlay {i}: its grade can't be read ({e})");
        }
        Ok(())
    }

    /// How much it covers what is under it, kept to 0…1.
    pub fn opacity(&self) -> f64 {
        if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

/// A timeline's overlays, as its `overlays` field holds them: an entry that can't be read is left out (as the phone
/// leaves out what it can't read), none where there are none.
pub fn of(t: &Timeline) -> Vec<Overlay> {
    t.other
        .get("overlays")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| serde_json::from_value::<Overlay>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The order overlays are drawn in a stretch, bottom first, over black (the phone's `StorylineComposition`): by
/// lane, low to high, so the lanes under the storyline come first, the farthest first (−2, then −1), then (after
/// the storyline's own layer, which goes between the last lane `below` and lane 0) the lanes over it, 0, 1, …; on a
/// lane, in the order they start.
pub fn drawn(a: &Overlay, b: &Overlay) -> std::cmp::Ordering {
    a.lane.cmp(&b.lane).then(a.at_s.total_cmp(&b.at_s))
}

/// The clips a timeline's video overlays name, each once, in the order they come.
pub fn clips(t: &Timeline) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for o in of(t) {
        if o.kind == Kind::Video && !out.contains(&o.key) {
            out.push(o.key);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_read_as_the_phone_writes_them() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1, "items": [],
            "updated": 0,
            "overlays": [
                { "id": "a", "kind": "picture", "key": "k1", "in_s": 0, "out_s": 4, "at_s": 1.5, "lane": 1,
                  "transform": { "scale": 0.5 }, "opacity": 0.75, "from": { "device": "iPhone" } },
                { "id": "b", "key": "k2", "out_s": 2 },
                { "id": "c" }
            ]
        }))
        .unwrap();
        let o = of(&t);
        assert_eq!(o.len(), 2, "an entry without a key or out is left out");
        assert_eq!(
            (o[0].kind, o[0].lane, o[0].opacity(), o[0].end_s()),
            (Kind::Picture, 1, 0.75, 5.5)
        );
        assert_eq!(o[0].transform().scale, 0.5);
        assert_eq!(o[0].other["from"]["device"], "iPhone");
        assert_eq!(
            (o[1].kind, o[1].in_s, o[1].at_s, o[1].lane, o[1].opacity()),
            (Kind::Video, 0.0, 0.0, 0, 1.0)
        );
        assert!(o[1].transform().is_identity());
        // Kept as written: the timeline writes its overlays back unchanged.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["overlays"][2], serde_json::json!({ "id": "c" }));
    }

    /// A video on a lane is graded as a storyline clip is: its own grade where it has one, an identity one as it
    /// came, its clip's where it has none (PEER S-73). A grade that can't be read is refused by the export's checks.
    #[test]
    fn an_overlays_own_grade_is_over_its_clips() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "items": [],
            "overlays": [
                { "key": "k", "out_s": 1, "grade": { "exposure": { "ev": -0.5 } } },
                { "key": "k", "out_s": 1, "lane": 1 },
                { "key": "k", "out_s": 1, "lane": 2, "grade": { "processVersion": 12 } },
                { "key": "k", "out_s": 1, "lane": 3, "grade": null },
                { "kind": "picture", "key": "p", "out_s": 1, "lane": 4, "grade": { "exposure": { "ev": 1.0 } } },
                { "key": "k", "out_s": 1, "lane": 5, "grade": { "exposure": "bright" } }
            ]
        }))
        .unwrap();
        let o = of(&t);
        let mut library = EditParams::default();
        library.exposure.ev = 0.8;
        let clip = ClipEdit {
            grade: Some(library.clone()),
            turns: 1,
            ..ClipEdit::default()
        };
        let own = o[0].edit(&clip);
        assert_eq!(
            (own.grade.as_ref().map(|g| g.exposure.ev), own.turns),
            (Some(-0.5), 1),
            "its own grade, the clip's turn"
        );
        assert_eq!(o[1].edit(&clip).grade, Some(library.clone()), "its clip's");
        assert_eq!(o[2].edit(&clip).grade, None, "its own identity: as it came");
        assert_eq!(o[3].edit(&clip).grade, Some(library), "null is none");
        assert_eq!(o[4].grade().unwrap(), None, "a picture's isn't read yet");
        assert!(o[5].grade().is_err());
        assert!(o[5].check(5, Some(2.0)).is_err());
        assert!(o[0].check(0, Some(2.0)).is_ok());
        // Kept as the phone wrote it.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(
            back["overlays"][2]["grade"],
            serde_json::json!({ "processVersion": 12 })
        );
    }

    /// The clips an export needs include its overlays': a video's clip and a picture's key are named as missing
    /// where they aren't here, each once; a video overlay's sound is laid where it starts; its cut is checked.
    #[test]
    fn overlays_name_their_clips_and_are_checked() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "items": [{ "key": "a", "in_s": 0, "out_s": 2 }],
            "audio": [{ "key": "s", "in_s": 0, "out_s": 1, "at_s": 0 }],
            "overlays": [
                { "key": "v", "in_s": 0.5, "out_s": 1.5, "at_s": 0.25, "lane": 0 },
                { "kind": "picture", "key": "p", "out_s": 2 },
                { "key": "a", "out_s": 1, "lane": 1 },
                { "key": "v", "out_s": 1, "at_s": 3, "lane": 1 }
            ]
        }))
        .unwrap();
        assert_eq!(t.missing(|k| k == "a" || k == "s"), ["v", "p"]);
        assert_eq!(t.missing(|k| k != "p"), ["p"]);
        assert_eq!(clips(&t), ["v", "a"]);
        let o = of(&t);
        let sound = o[0].sound();
        assert_eq!(
            (sound.in_s, sound.out_s, sound.at_s, sound.key.as_str()),
            (0.5, 1.5, 0.25, "v")
        );
        assert!(o[0].check(0, Some(1.5)).is_ok());
        assert!(o[0].check(0, Some(1.0)).is_err(), "past its clip's end");
        assert!(o[1].check(1, None).is_ok(), "a picture's length is its own");
        let mut early = o[0].clone();
        early.at_s = -1.0;
        assert!(early.check(0, None).is_err());
    }

    /// A clip at another speed, with its sound apart, moved onto a lane keeps both (the owner, 2026-12-17; the
    /// phone's `aSpedClipWithItsSoundApartMovesOntoALaneAndBack`, as far as the server reads it): the fields read as
    /// the phone writes them, its length on the timeline its cut at its speed (trimmed, and at another speed), the
    /// timeline to its end, its sound at its speed, and an item with both read back as it came.
    #[test]
    fn a_sped_clip_with_its_sound_apart_lies_on_a_lane_for_its_cut_at_its_speed() {
        let read = |overlays: serde_json::Value| -> Timeline {
            serde_json::from_value(serde_json::json!({
                "id": "p1", "name": "S", "fps_num": 24, "fps_den": 1,
                "items": [{ "key": "b", "in_s": 0, "out_s": 2, "speed": 2, "sound_apart": true }],
                "audio": [{ "key": "a", "in_s": 0, "out_s": 8, "at_s": 1, "speed": 2 }],
                "overlays": overlays
            }))
            .unwrap()
        };
        // Item 0 of 8 s at 2×, its sound separated, then moved onto lane 0 from 1 s.
        let t = read(serde_json::json!([
            { "id": "o", "kind": "video", "key": "a", "in_s": 0, "out_s": 8, "at_s": 1, "lane": 0, "speed": 2,
              "sound_apart": true }
        ]));
        let o = &of(&t)[0];
        assert_eq!((o.speed(), o.sound_apart()), (2.0, true));
        assert_eq!((o.cut(), o.duration(), o.end_s()), (8.0, 4.0, 5.0));
        assert_eq!(
            t.length_frames(),
            5 * 24,
            "the timeline to its end at its speed"
        );
        let sound = o.sound();
        assert_eq!(
            (sound.speed(), sound.cut(), sound.duration(), sound.at_s),
            (2.0, 8.0, 4.0, 1.0),
            "its sound at its speed, where it is not apart"
        );
        // Its end a second earlier on the timeline: two seconds less of its clip (the phone's trim).
        let t = read(serde_json::json!([
            { "id": "o", "key": "a", "in_s": 0, "out_s": 6, "at_s": 1, "speed": 2, "sound_apart": true }
        ]));
        assert_eq!(of(&t)[0].duration(), 3.0);
        // At half its speed: 12 s.
        let t = read(serde_json::json!([
            { "id": "o", "key": "a", "in_s": 0, "out_s": 6, "at_s": 1, "speed": 0.5, "sound_apart": true }
        ]));
        assert!((of(&t)[0].duration() - 12.0).abs() < 1e-9);
        assert_eq!(t.length_frames(), 13 * 24);
        // Kept as written; back in the storyline, an item with both, as it came.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["overlays"][0]["speed"], 0.5);
        assert_eq!(back["overlays"][0]["sound_apart"], true);
        assert_eq!((t.items[0].speed(), t.items[0].sound_apart), (2.0, true));
        // Left out: 1 and its own sound. Kept to 0.1…16, 1 where it isn't a number; a picture's and a title's 1.
        let t = read(serde_json::json!([
            { "key": "a", "out_s": 2 },
            { "key": "a", "out_s": 2, "speed": 40, "sound_apart": false },
            { "key": "a", "out_s": 2, "speed": "fast" },
            { "kind": "picture", "key": "p", "out_s": 2, "speed": 2 },
            { "kind": "title", "key": "title", "out_s": 2, "speed": 2 }
        ]));
        let speeds: Vec<(f64, bool, f64)> = of(&t)
            .iter()
            .map(|o| (o.speed(), o.sound_apart(), o.duration()))
            .collect();
        assert_eq!(
            speeds,
            [
                (1.0, false, 2.0),
                (16.0, false, 0.125),
                (1.0, false, 2.0),
                (1.0, false, 2.0),
                (1.0, false, 2.0)
            ]
        );
        assert!(
            of(&t)[0].sound().other.get("speed").is_none(),
            "its sound at 1 as it always was"
        );
    }

    /// Lanes under the storyline (the owner, 2026-12-17): a negative lane is read, kept to −16…16 as the phone
    /// keeps it, and drawn beneath the storyline, the farthest first; then the lanes over it, low to high, each in
    /// the order its overlays start.
    #[test]
    fn lanes_under_the_storyline_are_drawn_beneath_it_the_farthest_first() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "items": [{ "key": "a", "in_s": 0, "out_s": 2 }],
            "overlays": [
                { "id": "up", "key": "v", "out_s": 1, "lane": 1 },
                { "id": "under", "key": "v", "out_s": 1, "at_s": 0.5, "lane": -1 },
                { "id": "over", "key": "v", "out_s": 1, "lane": 0 },
                { "id": "farthest", "key": "v", "out_s": 1, "lane": -2 },
                { "id": "under-later", "key": "v", "out_s": 1, "at_s": 1.5, "lane": -1 },
                { "id": "deep", "key": "v", "out_s": 1, "lane": -40 },
                { "id": "high", "key": "v", "out_s": 1, "lane": 99 }
            ]
        }))
        .unwrap();
        let mut o = of(&t);
        assert_eq!(o.len(), 7, "a negative lane is read");
        assert_eq!((o[5].lane, o[6].lane), (-16, 16), "kept to −16…16");
        o.sort_by(drawn);
        let order: Vec<(&str, bool)> = o
            .iter()
            .map(|o| (o.id.as_deref().unwrap(), o.below()))
            .collect();
        assert_eq!(
            order,
            [
                ("deep", true),
                ("farthest", true),
                ("under", true),
                ("under-later", true),
                ("over", false),
                ("up", false),
                ("high", false)
            ]
        );
    }
}
