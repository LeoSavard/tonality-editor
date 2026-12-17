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
    /// The clip's key.
    pub key: String,
    /// Seconds of the clip.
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
/// `muted`). Sounds may overlap; the lanes the phone stacks them in aren't kept. A sound past the storyline's end is
/// cut there.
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
    pub fn duration(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }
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
            audio: Vec::new(),
            items: Vec::new(),
            updated: now_ms,
            other: Default::default(),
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

    /// The prototype's checks before an export, against each clip's length (`None`: no such clip, refused).
    pub fn validate(&self, duration_of: impl Fn(&str) -> Option<f64>) -> Result<()> {
        self.check(duration_of, false)
    }

    /// The checks before a save, where a timeline is shared between devices: a clip this server doesn't hold
    /// (`None`) is kept as it is, its cut checked only where the clip is here (`missing` names them).
    pub fn validate_held(&self, duration_of: impl Fn(&str) -> Option<f64>) -> Result<()> {
        self.check(duration_of, true)
    }

    /// The clips the timeline names (its items', its sounds' and its overlays': a video's clip, a picture's key),
    /// each once, that `held` says aren't here.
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
            ensure!(
                s.at_s.is_finite() && s.at_s >= 0.0,
                "sound {i}: where it starts"
            );
            let Some(d) = duration_of(&s.key) else {
                ensure!(allow_missing, "sound {i}: no such clip");
                ensure!(s.in_s >= 0.0 && s.out_s > s.in_s, "sound {i}: in and out");
                continue;
            };
            ensure!(
                s.in_s >= 0.0 && s.out_s > s.in_s && s.out_s <= d + 0.05,
                "sound {i}: in and out must lie in the clip ({d:.3} s)"
            );
            ensure!(
                s.at_s.is_finite() && s.at_s >= 0.0,
                "sound {i}: where it starts"
            );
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
    // A sound's length, as the phone's `duration`: its cut, unclamped.
    let length = |s: &SeparatedSound| s.out_s - s.in_s;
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
    let (oa, ob) = (crate::overlay::of(a), crate::overlay::of(b));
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
        if pairs().any(|(x, y)| {
            (x.at_s != y.at_s && x.out_s - x.in_s == y.out_s - y.in_s) || x.lane != y.lane
        }) {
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
/// item's frames last. `silent`: its sound was separated (`Item::sound_apart`), and it is silence here.
pub struct Sound<'a> {
    pub path: &'a Path,
    pub clip: &'a Clip,
    pub edit: &'a ClipEdit,
    pub seconds: f64,
    pub silent: bool,
}

/// A separated sound as it is mixed in (`SeparatedSound`): its clip's file, what it is, the clip's own edit (its
/// level and mute), and where it is cut and laid.
pub struct Laid<'a> {
    pub path: &'a Path,
    pub clip: &'a Clip,
    pub edit: &'a ClipEdit,
    pub sound: &'a SeparatedSound,
}

/// The `ffmpeg` arguments that make a timeline's sound: each item's, cut to its in and out at its clip's level, or
/// silence (no sound, muted, or separated), each exactly as long as its frames, one after another; then each
/// separated sound mixed in where it is laid, at its clip's level, the whole as long as the storyline. 48 kHz stereo
/// AAC into `out`.
pub fn sound_args(items: &[Sound], laid: &[Laid], out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-nostdin", "-y"]
        .map(String::from)
        .into();
    let mut chains = Vec::new();
    let mut input = 0;
    for (i, it) in items.iter().enumerate() {
        let d = format!("{:.6}", it.seconds);
        if it.clip.has_audio && !it.edit.muted && !it.silent {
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
    let mut mixed = Vec::new();
    for (j, l) in laid.iter().enumerate() {
        if !l.clip.has_audio || l.edit.muted || l.sound.duration() <= 0.0 {
            continue;
        }
        let d = format!("{:.6}", l.sound.duration());
        a.extend([
            "-ss".into(),
            format!("{:.6}", l.sound.in_s),
            "-t".into(),
            d.clone(),
        ]);
        a.extend(["-i".into(), l.path.display().to_string()]);
        let level = l
            .edit
            .volume_filter()
            .map(|v| format!("{v},"))
            .unwrap_or_default();
        let delay = (l.sound.at_s.max(0.0) * 1000.0).round() as u64;
        chains.push(format!(
            "[{input}:a:0]aresample=48000,aformat=sample_rates=48000:channel_layouts=stereo,{level}\
             atrim=duration={d},asetpts=PTS-STARTPTS,adelay=delays={delay}:all=1[l{j}]"
        ));
        mixed.push(format!("[l{j}]"));
        input += 1;
    }
    if mixed.is_empty() {
        chains.push(format!("{joined}concat=n={}:v=0:a=1[sound]", items.len()));
    } else {
        // The storyline's sound sets the length (`duration=first`): a separated sound past its end is cut there.
        chains.push(format!("{joined}concat=n={}:v=0:a=1[story]", items.len()));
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
    /// heard from there, and one running past the storyline's end is cut with it.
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
            clip: &clip,
            edit: &plain,
            seconds: 1.0,
            silent: true,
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
        run(&sound_args(&items, &laid, &out)).unwrap();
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
            (length - 1.0).abs() < 0.06,
            "as long as the storyline: {length} s"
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
        // Without it, the item's own sound (not separated) is heard from the start.
        let items = [Sound {
            silent: false,
            ..items.into_iter().next().unwrap()
        }];
        run(&sound_args(&items, &[], &out)).unwrap();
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
                second.in_s = t.items[i].in_s + (at - start);
                t.items[i].out_s = second.in_s;
                t.items.insert(i + 1, second);
                return;
            }
            start += d;
        }
    }

    /// An item's sound laid on its own at the timeline's second track (the phone's `Project.separateSound`).
    fn separate(t: &mut Timeline, i: usize) {
        let at_s: f64 = t.items[..i].iter().map(Item::duration).sum();
        let it = &mut t.items[i];
        it.sound_apart = true;
        t.audio.push(SeparatedSound {
            id: Some(format!("sound-{i}")),
            key: it.key.clone(),
            in_s: it.in_s,
            out_s: it.out_s,
            at_s,
            other: Default::default(),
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
}
