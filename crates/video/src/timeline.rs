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
//! without sound (or muted) is silence.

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
    /// Milliseconds since 1970, when last saved.
    #[serde(default)]
    pub updated: u64,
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
    /// The clip's key.
    pub key: String,
    /// Seconds of the clip.
    pub in_s: f64,
    pub out_s: f64,
    /// The grade here, where the phone gave the item one; otherwise the clip's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<EditParams>,
}

impl Item {
    pub fn duration(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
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

/// The prototype's rule for an id: 1 to 40 of a–z, 0–9 and `-`.
pub fn is_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The frames a timeline offers: 4K and HD, either way up.
pub const FRAMES: &[[u32; 2]] = &[[3840, 2160], [1920, 1080], [2160, 3840], [1080, 1920]];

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
            items: Vec::new(),
            updated: now_ms,
        }
    }

    pub fn fps(&self) -> f64 {
        f64::from(self.fps_num) / f64::from(self.fps_den.max(1))
    }

    /// The frames an item takes on the storyline: its length at the timeline's rate, one at least.
    pub fn frames_of(&self, item: &Item) -> u64 {
        ((item.duration() * self.fps()).round() as u64).max(1)
    }

    /// The storyline's length, in frames.
    pub fn frames(&self) -> u64 {
        self.items.iter().map(|i| self.frames_of(i)).sum()
    }

    /// The storyline's length, in seconds, frame for frame as an export has it.
    pub fn duration(&self) -> f64 {
        self.frames() as f64 / self.fps()
    }

    /// The prototype's checks before a save or an export, against each clip's length (`None`: no such clip).
    pub fn validate(&self, duration_of: impl Fn(&str) -> Option<f64>) -> Result<()> {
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
            let Some(d) = duration_of(&it.key) else {
                anyhow::bail!("item {i}: no such clip");
            };
            ensure!(
                it.in_s >= 0.0 && it.out_s > it.in_s && it.out_s <= d + 0.05,
                "item {i}: in and out must lie in the clip ({d:.3} s)"
            );
        }
        Ok(())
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
/// item's frames last.
pub struct Sound<'a> {
    pub path: &'a Path,
    pub clip: &'a Clip,
    pub edit: &'a ClipEdit,
    pub seconds: f64,
}

/// The `ffmpeg` arguments that make a timeline's sound: each item's, cut to its in and out at its clip's level, or
/// silence (no sound, or muted), each exactly as long as its frames, one after another, 48 kHz stereo AAC into `out`.
pub fn sound_args(items: &[Sound], out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-nostdin", "-y"]
        .map(String::from)
        .into();
    let mut chains = Vec::new();
    let mut input = 0;
    for (i, it) in items.iter().enumerate() {
        let d = format!("{:.6}", it.seconds);
        if it.clip.has_audio && !it.edit.muted {
            a.extend([
                "-ss".into(),
                format!("{:.6}", it.edit.in_s),
                "-t".into(),
                d.clone(),
            ]);
            a.extend(["-i".into(), it.path.display().to_string()]);
            let level = it
                .edit
                .volume_filter()
                .map(|v| format!("{v},"))
                .unwrap_or_default();
            chains.push(format!(
                "[{input}:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,{level}apad,\
                 atrim=duration={d},asetpts=PTS-STARTPTS[a{i}]"
            ));
            input += 1;
        } else {
            chains.push(format!(
                "anullsrc=r=48000:cl=stereo,atrim=duration={d},asetpts=PTS-STARTPTS[a{i}]"
            ));
        }
    }
    let joined: String = (0..items.len()).map(|i| format!("[a{i}]")).collect();
    chains.push(format!("{joined}concat=n={}:v=0:a=1[sound]", items.len()));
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
            key: "k".into(),
            in_s: 0.5,
            out_s: 2.0,
            grade: None,
        }];
        let lengths = |k: &str| (k == "k").then_some(2.0);
        t.validate(lengths).unwrap();
        t.items[0].out_s = 2.2;
        assert!(t.validate(lengths).is_err());
        t.items[0] = Item {
            key: "gone".into(),
            in_s: 0.0,
            out_s: 1.0,
            grade: None,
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
            key: "k".into(),
            in_s,
            out_s,
            grade: None,
        };
        t.items = vec![it(0.0, 1.0), it(0.0, 0.51), it(0.0, 0.001)];
        assert_eq!(
            t.items.iter().map(|i| t.frames_of(i)).collect::<Vec<_>>(),
            [30, 15, 1]
        );
        assert_eq!(t.frames(), 46);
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
            key: "k".into(),
            in_s: 1.0,
            out_s: 2.0,
            grade: None,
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
}
