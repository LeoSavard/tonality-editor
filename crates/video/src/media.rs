// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What a clip is: its key, its streams and its colour, from `ffprobe` and from the few atoms of a QuickTime movie
//! that `ffprobe` does not report. From Tonalité NLE's prototype (`crates/nle`), as docs/VIDEO.md brings it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// How a clip's pixels are to be read into the working space (`crate::transfer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colour {
    /// HLG, BT.2020: the iPhone's default.
    Hlg,
    /// PQ (HDR10), BT.2020.
    Pq,
    /// BT.709 SDR (a stream that says xvYCC, or BT.470M with gamma 2.2, is read as BT.709).
    Sdr,
    /// Apple Log 2 (Apple Wide Gamut), named by the sample description's `logs` atom.
    AppleLog2,
    /// Apple Log (BT.2020).
    AppleLog,
    /// ProRes RAW: a Bayer mosaic, for the clean-room decoder (docs/specs/PRORES-RAW.md).
    ProResRaw,
    Unknown,
}

impl Colour {
    pub fn label(self) -> &'static str {
        match self {
            Colour::Hlg => "HLG",
            Colour::Pq => "PQ",
            Colour::Sdr => "SDR",
            Colour::AppleLog2 => "Apple Log 2",
            Colour::AppleLog => "Apple Log",
            Colour::ProResRaw => "ProRes RAW",
            Colour::Unknown => "unknown",
        }
    }

    /// Whether a proxy can be made of it: ProRes RAW waits for the clean-room decoder (module `video-formats`).
    pub fn proxyable(self) -> bool {
        !matches!(self, Colour::ProResRaw | Colour::Unknown)
    }

    /// Whether the develop can take it (`crate::transfer`): Apple Log and Apple Log 2 with module `video-formats`;
    /// ProRes RAW waits for the clean-room decoder (docs/VIDEO.md).
    pub fn renderable(self) -> bool {
        crate::transfer::code(self).is_some()
    }

    /// The `setparams` values that tag frames of this colour, where ffmpeg's own tags can't be trusted (some
    /// cameras' streams say BT.470M, others xvYCC). `None`: keep what the stream says.
    pub fn tags(self, full_range: bool) -> Option<String> {
        let range = if full_range { "pc" } else { "tv" };
        match self {
            Colour::Hlg => Some(format!(
                "color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc:range={range}"
            )),
            Colour::Pq => Some(format!(
                "color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range={range}"
            )),
            Colour::Sdr => Some(format!(
                "color_primaries=bt709:color_trc=bt709:colorspace=bt709:range={range}"
            )),
            _ => None,
        }
    }
}

/// One clip of the library, as probed. Its JSON is the api's, camelCase.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub key: String,
    /// The path inside its root.
    pub rel: String,
    pub root: usize,
    pub name: String,
    pub size: u64,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub codec: String,
    pub codec_tag: String,
    pub bits: u32,
    pub full_range: bool,
    pub colour: Colour,
    /// The rotation the file's display matrix asks for, in degrees, as ffprobe gives it (−90: a quarter turn
    /// clockwise).
    pub rotation: i32,
    /// Quarter turns clockwise that stand the stored picture upright (`Clip::flag_turns`). A clip's own turns
    /// (`crate::edit::ClipEdit::turns`) are on top of these. Worked out each time the clip is read, never kept from
    /// an older probe.
    #[serde(default)]
    pub upright: u8,
    pub has_audio: bool,
    pub timecode: Option<String>,
    /// The time of day its sound begins at, in seconds since midnight, where the file says: a Broadcast Wave
    /// file's time reference (EBU Tech 3285: samples since midnight), as recorders write it. Sync audio reads it
    /// as a film's timecode (`crate::sync`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_of_day: Option<f64>,
    pub created: Option<String>,
    /// The camera's model as the file names it, with the phone app's name where one wrote it (`iPhone 15 Pro ·
    /// Blackmagic Camera`).
    pub camera: Option<String>,
    /// Who made the camera, as the file says (`Apple`, `SONY`, `DJI`), else as its model or brand tells.
    #[serde(default)]
    pub make: Option<String>,
    /// The probe's version (`PROBE`): a probe kept from an older one is made again when the film is looked at.
    #[serde(default)]
    pub probed: u32,
    /// What the clip is, in words, to show and to filter by (`Clip::tags`). Worked out each time the clip is read.
    #[serde(default)]
    pub tags: Tags,
    /// A clip of sound alone (a recorder's WAV; `library::is_sound`): no picture, so no poster, grade or place
    /// in the storyline or on a lane; a timeline lays it as a sound. Its width, height and frame rate are 0, its
    /// codec its sound's, its colour unknown. Left out of its JSON where false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sound_only: bool,
}

/// The probe's version: 2 reads the camera's make.
pub const PROBE: u32 = 2;

/// A clip's tags: each one word or a few, as the Videos page shows them and filters by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tags {
    pub make: Option<String>,
    pub model: Option<String>,
    /// `portrait`, `landscape` or `square`, as it is shown (stood upright).
    pub orientation: String,
    /// `4K`, `1080p`… by the long edge.
    pub resolution: String,
    /// The frame rate, as `30 fps`, `29.97 fps`.
    pub rate: String,
    /// How long, in a few spans: `under 10 s`, `10 s – 1 min`, `1 – 5 min`, `over 5 min`.
    pub length: String,
    /// Its colour's name (`Colour::label`).
    pub colour: String,
    /// The year it was recorded, where it says.
    pub year: Option<String>,
}

impl Clip {
    /// A sound's tags: "sound" where a film says its shape, size and rate, and "Sound" as its colour, so one
    /// filter shows the sounds or leaves them out.
    fn sound_tags(&self) -> Tags {
        let length = match self.duration {
            d if d < 10.0 => "under 10 s",
            d if d < 60.0 => "10 s – 1 min",
            d if d < 300.0 => "1 – 5 min",
            _ => "over 5 min",
        };
        Tags {
            make: self.make.clone(),
            model: None,
            orientation: "sound".into(),
            resolution: "sound".into(),
            rate: "sound".into(),
            length: length.into(),
            colour: "Sound".into(),
            year: self
                .created
                .as_deref()
                .filter(|c| c.len() >= 4 && c[..4].bytes().all(|b| b.is_ascii_digit()))
                .map(|c| c[..4].to_string()),
        }
    }
}

/// The tags one can filter by, as the api names them.
pub const TAG_NAMES: [&str; 8] = [
    "make",
    "model",
    "orientation",
    "resolution",
    "rate",
    "length",
    "colour",
    "year",
];

impl Tags {
    /// The tag named `name` (one of `TAG_NAMES`), if the clip has it.
    pub fn get(&self, name: &str) -> Option<&str> {
        match name {
            "make" => self.make.as_deref(),
            "model" => self.model.as_deref(),
            "orientation" => Some(&self.orientation),
            "resolution" => Some(&self.resolution),
            "rate" => Some(&self.rate),
            "length" => Some(&self.length),
            "colour" => Some(&self.colour),
            "year" => self.year.as_deref(),
            _ => None,
        }
    }
}

impl Clip {
    /// The quarter turns clockwise its rotation flag asks for, as every player applies it, where the flag is
    /// trusted: Blackmagic Camera's ProRes RAW carries one that doesn't match its picture. A phone's take, developed
    /// there or here, has a true one.
    pub fn flag_turns(&self) -> u8 {
        let raw =
            matches!(self.codec_tag.as_str(), "aprn" | "aprh") || self.colour == Colour::ProResRaw;
        if raw
            && self
                .camera
                .as_deref()
                .is_some_and(|c| c.contains("Blackmagic"))
        {
            return 0;
        }
        turns_of(-self.rotation)
    }

    /// The clip's tags, from what it is and from `upright` (set first).
    pub fn tags(&self) -> Tags {
        if self.sound_only {
            return self.sound_tags();
        }
        let [w, h] = if self.upright % 2 == 1 {
            [self.height, self.width]
        } else {
            [self.width, self.height]
        };
        let long = w.max(h);
        let resolution = match long {
            7680.. => "8K",
            6144.. => "6K",
            5120.. => "5K",
            3840.. => "4K",
            2560.. => "2.7K",
            1920.. => "1080p",
            1280.. => "720p",
            _ => "SD",
        };
        let fps = if self.fps_den > 0 {
            self.fps_num as f64 / self.fps_den as f64
        } else {
            0.0
        };
        let rate = if fps <= 0.0 {
            "unknown rate".to_string()
        } else if (fps - fps.round()).abs() < 0.005 {
            format!("{} fps", fps.round())
        } else {
            format!("{:.2} fps", (fps * 100.0).floor() / 100.0)
        };
        let length = match self.duration {
            d if d < 10.0 => "under 10 s",
            d if d < 60.0 => "10 s – 1 min",
            d if d < 300.0 => "1 – 5 min",
            _ => "over 5 min",
        };
        let model = self
            .camera
            .as_deref()
            .map(|c| c.split(" · ").next().unwrap_or(c).trim().to_string())
            .filter(|m| !m.is_empty());
        Tags {
            make: self.make.clone(),
            model,
            orientation: match w.cmp(&h) {
                std::cmp::Ordering::Less => "portrait",
                std::cmp::Ordering::Greater => "landscape",
                std::cmp::Ordering::Equal => "square",
            }
            .into(),
            resolution: resolution.into(),
            rate,
            length: length.into(),
            colour: self.colour.label().into(),
            year: self
                .created
                .as_deref()
                .filter(|c| c.len() >= 4 && c[..4].bytes().all(|b| b.is_ascii_digit()))
                .map(|c| c[..4].to_string()),
        }
    }
}

/// Who made a camera, from its model alone: a probe kept from before the make was read.
pub fn make_of_model(model: Option<&str>) -> Option<String> {
    make_of(&serde_json::Value::Null, model)
}

/// Who made a camera, from a file's tags: the make it names, else what its model or brand tells.
fn make_of(tags: &serde_json::Value, model: Option<&str>) -> Option<String> {
    let named = [
        "com.apple.quicktime.make",
        "make",
        "com.android.manufacturer",
        "manufacturer",
    ]
    .iter()
    .find_map(|k| tags[*k].as_str())
    .map(str::trim)
    .filter(|m| !m.is_empty());
    if let Some(m) = named {
        return Some(m.to_string());
    }
    let model = model.unwrap_or("");
    let brand = tags["major_brand"].as_str().unwrap_or("");
    let encoder = tags["encoder"].as_str().unwrap_or("");
    if model.starts_with("iPhone") || model.starts_with("iPad") {
        Some("Apple".into())
    } else if brand == "XAVC" {
        Some("Sony".into())
    } else if model.contains("Blackmagic") || encoder.contains("Blackmagic") {
        Some("Blackmagic Design".into())
    } else if encoder.starts_with("DJI") {
        Some("DJI".into())
    } else if encoder.contains("GoPro") {
        Some("GoPro".into())
    } else {
        None
    }
}

/// Quarter turns clockwise, 0…3, of an angle clockwise in degrees: the nearest quarter.
pub fn turns_of(degrees: i32) -> u8 {
    ((degrees.rem_euclid(360) + 45) / 90 % 4) as u8
}

/// A clip's key: SHA-1 of its size and its first and last 4 MiB, a sampled key read at once where a full hash of a
/// film would take minutes. Content, not path: a moved file keeps its key, and with it its edit.
pub fn key(path: &Path) -> Result<String> {
    const SPAN: u64 = 4 << 20;
    let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let size = f.metadata()?.len();
    let mut h = Sha1::new();
    h.update(size.to_le_bytes());
    let mut buf = vec![0u8; SPAN.min(size) as usize];
    f.read_exact(&mut buf)?;
    h.update(&buf);
    if size > SPAN {
        let start = size.saturating_sub(SPAN).max(SPAN);
        f.seek(SeekFrom::Start(start))?;
        let mut tail = Vec::new();
        f.read_to_end(&mut tail)?;
        h.update(&tail);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn is_key(s: &str) -> bool {
    s.len() == 40
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Probe a file with `ffprobe` and the movie's own atoms.
pub fn probe(path: &Path, root: usize, rel: &str, key: String) -> Result<Clip> {
    let out = std::process::Command::new(crate::ffmpeg::probe_program())
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .context("running ffprobe")?;
    if !out.status.success() {
        bail!("ffprobe: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let logs = qt_logs_atom(path).unwrap_or(None);
    from_probe(
        &json,
        logs.as_deref(),
        root,
        rel,
        key,
        std::fs::metadata(path)?.len(),
    )
}

fn s<'a>(v: &'a serde_json::Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

/// Build a clip from `ffprobe`'s JSON and the `logs` atom, if any. Separate from `probe` for the tests.
pub fn from_probe(
    json: &serde_json::Value,
    logs: Option<&str>,
    root: usize,
    rel: &str,
    key: String,
    size: u64,
) -> Result<Clip> {
    let streams = json["streams"].as_array().cloned().unwrap_or_default();
    let format = &json["format"];
    let tags = &format["tags"];
    let Some(v) = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
    else {
        // No picture (a cover's image is not one): a clip of sound alone, where it has a sound.
        let a = streams
            .iter()
            .find(|s| s["codec_type"] == "audio")
            .context("no video stream, and no sound")?;
        let duration: f64 = s(format, "duration")
            .parse()
            .ok()
            .or_else(|| s(a, "duration").parse().ok())
            .unwrap_or(0.0);
        return Ok(Clip {
            key,
            rel: rel.to_string(),
            root,
            name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
            size,
            duration,
            width: 0,
            height: 0,
            fps_num: 0,
            fps_den: 1,
            codec: s(a, "codec_name").to_string(),
            codec_tag: s(a, "codec_tag_string").to_string(),
            bits: a["bits_per_raw_sample"]
                .as_str()
                .and_then(|b| b.parse().ok())
                .or_else(|| a["bits_per_sample"].as_u64().map(|b| b as u32))
                .unwrap_or(0),
            full_range: false,
            colour: Colour::Unknown,
            rotation: 0,
            upright: 0,
            has_audio: true,
            timecode: a["tags"]["timecode"]
                .as_str()
                .or_else(|| tags["timecode"].as_str())
                .map(str::to_string),
            time_of_day: time_of_day(&streams, tags),
            created: tags["creation_time"]
                .as_str()
                .or_else(|| tags["date"].as_str())
                .map(str::to_string),
            camera: tags["encoded_by"]
                .as_str()
                .or_else(|| tags["originator"].as_str())
                .map(str::to_string),
            make: None,
            probed: PROBE,
            tags: Tags::default(),
            sound_only: true,
        });
    };
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");
    let (fps_num, fps_den) = parse_rate(s(v, "avg_frame_rate"))
        .filter(|(n, _)| *n > 0)
        .or_else(|| parse_rate(s(v, "r_frame_rate")))
        .unwrap_or((0, 1));
    let pix = s(v, "pix_fmt");
    let full_range = s(v, "color_range") == "pc" || pix.starts_with("yuvj");
    let bits = if pix.contains("10") || pix.contains("12") || pix.contains("16") {
        10
    } else {
        8
    };
    let codec_tag = s(v, "codec_tag_string").to_string();
    let colour = classify(s(v, "codec_name"), &codec_tag, s(v, "color_transfer"), logs);
    let rotation = v["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|d| d["rotation"].as_i64()))
        .unwrap_or(0) as i32;
    let timecode = v["tags"]["timecode"]
        .as_str()
        .or_else(|| tags["timecode"].as_str())
        .or_else(|| streams.iter().find_map(|s| s["tags"]["timecode"].as_str()))
        .map(str::to_string);
    let model = tags["com.apple.quicktime.model"]
        .as_str()
        .map(str::to_string);
    let make = make_of(tags, model.as_deref());
    let software = tags["com.apple.quicktime.software"].as_str();
    let camera = match (model, software) {
        (Some(m), Some(sw)) if !sw.chars().all(|c| c.is_ascii_digit() || c == '.') => {
            Some(format!("{m} · {sw}"))
        }
        (Some(m), _) => Some(m),
        (None, _) if tags["major_brand"].as_str() == Some("XAVC") => Some("Sony (XAVC S)".into()),
        (None, _) => None,
    };
    Ok(Clip {
        key,
        rel: rel.to_string(),
        root,
        name: rel.rsplit('/').next().unwrap_or(rel).to_string(),
        size,
        duration: s(format, "duration").parse().unwrap_or(0.0),
        width: v["width"].as_u64().unwrap_or(0) as u32,
        height: v["height"].as_u64().unwrap_or(0) as u32,
        fps_num,
        fps_den,
        codec: s(v, "codec_name").to_string(),
        codec_tag,
        bits,
        full_range,
        colour,
        rotation,
        upright: 0, // `Clip::flag_turns`, set by the library on every read
        has_audio,
        timecode,
        time_of_day: time_of_day(&streams, tags),
        created: tags["creation_time"].as_str().map(str::to_string),
        camera,
        make,
        probed: PROBE,
        tags: Tags::default(),
        sound_only: false,
    })
}

/// A Broadcast Wave file's time reference (its `bext` chunk's, which ffprobe gives as the tag `time_reference`):
/// samples since midnight at its sound's own rate, as seconds.
fn time_of_day(streams: &[serde_json::Value], tags: &serde_json::Value) -> Option<f64> {
    let samples: f64 = tags["time_reference"].as_str()?.trim().parse().ok()?;
    let rate: f64 = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .and_then(|s| s["sample_rate"].as_str())?
        .parse()
        .ok()?;
    (rate > 0.0 && samples >= 0.0).then(|| samples / rate)
}

fn parse_rate(r: &str) -> Option<(u32, u32)> {
    let (n, d) = r.split_once('/')?;
    let (n, d) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0).then_some((n, d))
}

/// The colour of a stream.
pub fn classify(codec: &str, tag: &str, transfer: &str, logs: Option<&str>) -> Colour {
    if tag == "aprn" || tag == "aprh" || codec == "prores_raw" {
        return Colour::ProResRaw;
    }
    if let Some(l) = logs
        && l.contains("apple-log")
    {
        return if l.contains("wide-gamut") {
            Colour::AppleLog2
        } else {
            Colour::AppleLog
        };
    }
    match transfer {
        "arib-std-b67" => Colour::Hlg,
        "smpte2084" => Colour::Pq,
        // ProRes that says nothing of its transfer may be a camera's log: it is not taken for SDR. ProRes that says
        // BT.709 is (an iPhone's SDR ProRes tags all three as BT.709).
        "" | "unknown" if codec == "prores" => Colour::Unknown,
        "bt709" | "iec61966-2-4" | "iec61966-2-1" | "smpte170m" | "bt470bg" | "bt470m"
        | "gamma22" | "" | "unknown" => Colour::Sdr,
        _ => Colour::Unknown,
    }
}

/// The text of the `logs` atom in the first video sample description of a QuickTime movie, if there is one.
fn qt_logs_atom(path: &Path) -> Result<Option<String>> {
    let mut f = File::open(path)?;
    let end = f.metadata()?.len();
    let Some((mpos, msize)) = find_top(&mut f, end, b"moov")? else {
        return Ok(None);
    };
    if msize > 64 << 20 {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(mpos))?;
    let mut moov = vec![0u8; msize as usize];
    f.read_exact(&mut moov)?;
    let Some(i) = moov.windows(4).position(|w| w == b"logs") else {
        return Ok(None);
    };
    if i < 4 {
        return Ok(None);
    }
    let size = u32::from_be_bytes(moov[i - 4..i].try_into()?) as usize;
    let body = moov
        .get(i + 4..(i - 4 + size).min(moov.len()))
        .unwrap_or(&[]);
    let text: String = body
        .iter()
        .filter(|b| b.is_ascii_graphic())
        .map(|&b| b as char)
        .collect();
    Ok((!text.is_empty()).then_some(text))
}

/// A top-level atom's (start, size), walking the file's atoms without reading their contents. Stops, without
/// failing, at the first thing that is not a well-formed atom (a camera may leave bytes after `moov`).
fn find_top(f: &mut File, end: u64, want: &[u8; 4]) -> Result<Option<(u64, u64)>> {
    let mut pos = 0u64;
    let mut h = [0u8; 16];
    while pos + 8 <= end {
        f.seek(SeekFrom::Start(pos))?;
        let n = f.read(&mut h)?;
        if n < 8 {
            break;
        }
        let mut size = u64::from(u32::from_be_bytes(h[0..4].try_into()?));
        if size == 1 && n >= 16 {
            size = u64::from_be_bytes(h[8..16].try_into()?);
        } else if size == 0 {
            size = end - pos;
        }
        if size < 8
            || pos + size > end
            || !h[4..8].iter().all(|c| c.is_ascii_graphic() || *c == b' ')
        {
            break;
        }
        if &h[4..8] == want {
            return Ok(Some((pos, size)));
        }
        pos += size;
    }
    Ok(None)
}

/// The lines of a proxy: what a page's viewer has room for, and what Immich's own encodes are. A proxy's file is
/// named by it (the worker's `proxy_path`), so one made at another size is made again.
pub const PROXY_LINES: u32 = 720;

/// The proxy's size: `PROXY_LINES` lines (or the source's, if smaller), even, keeping the shape.
pub fn proxy_size(c: &Clip) -> (u32, u32) {
    if c.height <= PROXY_LINES || c.width == 0 {
        return (c.width & !1, c.height & !1);
    }
    let w = (f64::from(c.width) * f64::from(PROXY_LINES) / f64::from(c.height)).round() as u32;
    (w & !1, PROXY_LINES)
}

/// `ffmpeg` arguments that make a clip's proxy, what the browser plays: 10-bit AV1 (SVT-AV1, BSD) at 720 lines at
/// most (at a set quality, so its bit rate falls with its size), in the clip's own colour, tagged as written here rather than inherited, with its sound as AAC. AV1, not
/// HEVC: encoding HEVC is module `video-formats`' (patent pools), and AV1 plays in every current browser. Encoded on
/// the CPU; the GPU stays the develop's.
pub fn proxy_args(c: &Clip, src: &Path, out: &Path) -> Vec<String> {
    if c.sound_only {
        return sound_proxy_args(src, out);
    }
    let (w, h) = proxy_size(c);
    let tags = c
        .colour
        .tags(c.full_range)
        .map(|t| format!(",setparams={t}"))
        .unwrap_or_default();
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-y", "-noautorotate"]
        .map(String::from)
        .to_vec();
    // The rotation flag is overridden, not copied: iPhone clips have been landscape whatever it says, and a copied
    // flag would turn the proxy on its side in every player. The page turns it by the clip's own quarter turns.
    a.extend(["-display_rotation:v:0".into(), "0".into()]);
    a.push("-i".into());
    a.push(src.display().to_string());
    for x in ["-map", "0:v:0", "-map", "0:a:0?", "-vf"] {
        a.push(x.into());
    }
    a.push(format!(
        "scale={w}:{h}:flags=bicubic,format=yuv420p10le{tags}"
    ));
    for x in [
        "-c:v",
        "libsvtav1",
        "-preset",
        "10",
        "-crf",
        "32",
        "-g",
        "60",
        "-c:a",
        "aac",
        "-b:a",
        "160k",
        "-ac",
        "2",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
        "-progress",
        "pipe:1",
        "-nostats",
    ] {
        a.push(x.into());
    }
    a.push(out.display().to_string());
    a
}

/// `ffmpeg` arguments that make the preview of a clip of sound alone: its first sound as AAC in an MP4, as a
/// film's preview has its sound, with no picture (a cover's image left out). A browser plays it where it wouldn't
/// play a recorder's 32-bit float WAV.
fn sound_proxy_args(src: &Path, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-hide_banner", "-v", "error", "-y", "-i"]
        .map(String::from)
        .to_vec();
    a.push(src.display().to_string());
    for x in [
        "-map",
        "0:a:0",
        "-vn",
        "-c:a",
        "aac",
        "-b:a",
        "160k",
        "-ac",
        "2",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
        "-progress",
        "pipe:1",
        "-nostats",
    ] {
        a.push(x.into());
    }
    a.push(out.display().to_string());
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorders_wav_is_a_clip_of_sound_alone() {
        // ffprobe's answer for a Broadcast Wave file: one sound, its time reference among the format's tags.
        let json = serde_json::json!({
            "streams": [{ "codec_type": "audio", "codec_name": "pcm_s24le", "codec_tag_string": "[1][0][0][0]",
                          "sample_rate": "48000", "channels": 2, "bits_per_sample": 24, "duration": "600.000000" }],
            "format": { "duration": "600.000000",
                        "tags": { "time_reference": "1728000000", "date": "2026-12-01", "encoded_by": "ZOOM F3" } }
        });
        let c = from_probe(&json, None, 0, "day1/ZOOM0001.WAV", "k".into(), 172_800_000).unwrap();
        assert!(c.sound_only && c.has_audio);
        assert_eq!((c.width, c.height, c.fps_num, c.duration), (0, 0, 0, 600.0));
        assert_eq!(
            (c.codec.as_str(), c.bits, c.colour),
            ("pcm_s24le", 24, Colour::Unknown)
        );
        assert_eq!(
            c.time_of_day,
            Some(36000.0),
            "ten in the morning, at 48 kHz"
        );
        assert_eq!(c.camera.as_deref(), Some("ZOOM F3"));
        let t = c.tags();
        assert_eq!(
            (
                t.colour.as_str(),
                t.orientation.as_str(),
                t.length.as_str(),
                t.year.as_deref()
            ),
            ("Sound", "sound", "over 5 min", Some("2026"))
        );
        // Written with `soundOnly`, which a film's JSON leaves out.
        assert_eq!(serde_json::to_value(&c).unwrap()["soundOnly"], true);
        // Its preview is its sound alone.
        let args = proxy_args(&c, Path::new("in.wav"), Path::new("out.mp4")).join(" ");
        assert!(args.contains("-map 0:a:0 -vn -c:a aac") && !args.contains("libsvtav1"));
        // A file with a cover's image and a sound is a sound too; one with neither is refused.
        let cover = serde_json::json!({
            "streams": [{ "codec_type": "video", "codec_name": "mjpeg", "disposition": { "attached_pic": 1 } },
                        { "codec_type": "audio", "codec_name": "mp3" }],
            "format": { "duration": "3.5" }
        });
        assert!(
            from_probe(&cover, None, 0, "a.mp3", "k".into(), 1)
                .unwrap()
                .sound_only
        );
        let none = serde_json::json!({ "streams": [], "format": {} });
        assert!(from_probe(&none, None, 0, "a.wav", "k".into(), 1).is_err());
    }

    fn film(codec_tag: &str, colour: Colour, rotation: i32, camera: Option<&str>) -> Clip {
        Clip {
            key: "k".into(),
            rel: "a.mov".into(),
            root: 0,
            name: "a.mov".into(),
            size: 1,
            duration: 1.0,
            width: 3840,
            height: 2160,
            fps_num: 30,
            fps_den: 1,
            codec: "hevc".into(),
            codec_tag: codec_tag.into(),
            bits: 10,
            full_range: false,
            colour,
            rotation,
            upright: 0,
            has_audio: false,
            timecode: None,
            time_of_day: None,
            created: None,
            camera: camera.map(str::to_string),
            make: None,
            probed: PROBE,
            tags: Tags::default(),
            sound_only: false,
        }
    }

    /// ffprobe's angle is counter-clockwise: −90 is a phone held upright, a quarter turn clockwise to stand.
    #[test]
    fn a_rotation_flag_is_honoured() {
        assert_eq!(turns_of(0), 0);
        assert_eq!(turns_of(90), 1);
        assert_eq!(turns_of(-90), 3);
        assert_eq!(turns_of(180), 2);
        assert_eq!(turns_of(-180), 2);
        assert_eq!(turns_of(271), 3);
        assert_eq!(
            film("hvc1", Colour::Hlg, -90, Some("Apple")).flag_turns(),
            1
        );
        assert_eq!(film("hvc1", Colour::Hlg, 90, None).flag_turns(), 3);
        assert_eq!(film("avc1", Colour::Sdr, 180, Some("Sony")).flag_turns(), 2);
        assert_eq!(film("hvc1", Colour::Hlg, 0, None).flag_turns(), 0);
        // ProRes RAW from anyone else keeps its flag.
        assert_eq!(
            film("aprn", Colour::ProResRaw, -90, Some("Apple")).flag_turns(),
            1
        );
    }

    /// A clip's tags read as it is shown: a phone held upright is a portrait, its size the turned one's.
    #[test]
    fn tags_say_what_a_clip_is() {
        let mut c = film(
            "hvc1",
            Colour::Hlg,
            -90,
            Some("iPhone 15 Pro · Blackmagic Camera"),
        );
        (c.fps_num, c.fps_den, c.duration) = (30000, 1001, 42.0);
        c.created = Some("2026-12-14T21:04:32Z".into());
        c.make = Some("Apple".into());
        c.upright = c.flag_turns();
        let t = c.tags();
        assert_eq!(t.orientation, "portrait");
        assert_eq!(t.resolution, "4K");
        assert_eq!(t.rate, "29.97 fps");
        assert_eq!(t.length, "10 s – 1 min");
        assert_eq!(t.colour, "HLG");
        assert_eq!(t.year.as_deref(), Some("2026"));
        assert_eq!(t.model.as_deref(), Some("iPhone 15 Pro"));
        assert_eq!(t.get("make"), Some("Apple"));
        c.upright = 0;
        (c.fps_num, c.fps_den, c.duration, c.width, c.height) = (25, 1, 400.0, 1920, 1080);
        let t = c.tags();
        assert_eq!(
            (
                t.orientation.as_str(),
                t.resolution.as_str(),
                t.rate.as_str()
            ),
            ("landscape", "1080p", "25 fps")
        );
        assert_eq!(t.length, "over 5 min");
    }

    #[test]
    fn a_cameras_make_is_read_or_told() {
        let tags = serde_json::json!({ "com.apple.quicktime.make": "Apple" });
        assert_eq!(
            make_of(&tags, Some("iPhone 15 Pro")).as_deref(),
            Some("Apple")
        );
        assert_eq!(
            make_of(&serde_json::json!({}), Some("iPhone")).as_deref(),
            Some("Apple")
        );
        assert_eq!(
            make_of(&serde_json::json!({ "major_brand": "XAVC" }), None).as_deref(),
            Some("Sony")
        );
        assert_eq!(
            make_of(&serde_json::json!({ "encoder": "DJI OsmoPocket3" }), None).as_deref(),
            Some("DJI")
        );
        assert_eq!(
            make_of(&serde_json::json!({ "make": " Panasonic " }), None).as_deref(),
            Some("Panasonic")
        );
        assert_eq!(
            make_of(&serde_json::json!({ "encoder": "Lavf60" }), None),
            None
        );
    }

    #[test]
    fn blackmagic_prores_raw_is_not_turned_by_its_flag() {
        let camera = Some("Blackmagic Design Blackmagic Camera");
        assert_eq!(film("aprn", Colour::ProResRaw, -90, camera).flag_turns(), 0);
        assert_eq!(film("aprh", Colour::Unknown, 90, camera).flag_turns(), 0);
        // Its other films do: only its ProRes RAW is off.
        assert_eq!(film("hvc1", Colour::Hlg, -90, camera).flag_turns(), 1);
    }

    #[test]
    fn colours_of_common_cameras() {
        assert_eq!(classify("hevc", "hvc1", "arib-std-b67", None), Colour::Hlg);
        assert_eq!(classify("h264", "avc1", "iec61966-2-4", None), Colour::Sdr); // xvYCC (XAVC S)
        assert_eq!(classify("h264", "avc1", "", None), Colour::Sdr); // transfer not stated
        assert_eq!(classify("h264", "avc1", "bt470m", None), Colour::Sdr); // a stream that says BT.470M
        assert_eq!(
            classify("prores_raw", "aprn", "linear", None),
            Colour::ProResRaw
        );
        let log2 = "com.apple.apple-wide-gamut.apple-log";
        assert_eq!(
            classify("prores", "apch", "", Some(log2)),
            Colour::AppleLog2
        );
        assert_eq!(classify("prores", "apch", "", None), Colour::Unknown);
        assert_eq!(classify("prores", "apch", "unknown", None), Colour::Unknown);
        // An iPhone's SDR ProRes 422: BT.709 said outright.
        assert_eq!(classify("prores", "apcn", "bt709", None), Colour::Sdr);
        // Its Apple Log ProRes: the transfer unspecified, the `logs` atom naming it.
        let log = "com.apple.rec2020.apple-log";
        assert_eq!(
            classify("prores", "apcn", "unknown", Some(log)),
            Colour::AppleLog
        );
    }

    #[test]
    fn a_probe_of_an_iphone_hlg_clip() {
        let json = serde_json::json!({
            "streams": [
                {"codec_type": "video", "codec_name": "hevc", "codec_tag_string": "hvc1", "width": 3840,
                 "height": 2160, "avg_frame_rate": "60/1", "r_frame_rate": "60/1", "pix_fmt": "yuv420p10le",
                 "color_range": "tv", "color_transfer": "arib-std-b67",
                 "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}],
                 "tags": {"timecode": "16:53:26:02"}},
                {"codec_type": "audio", "codec_name": "pcm_s16le"}
            ],
            "format": {"duration": "11.0", "tags": {"com.apple.quicktime.model": "iPhone",
                       "com.apple.quicktime.software": "27.0.1"}}
        });
        let c = from_probe(&json, None, 0, "a/IMG_0004.mov", "k".into(), 1).unwrap();
        assert_eq!(
            (c.colour, c.width, c.fps_num, c.rotation, c.bits),
            (Colour::Hlg, 3840, 60, -90, 10)
        );
        assert!(c.has_audio && !c.full_range);
        assert_eq!(c.camera.as_deref(), Some("iPhone"));
        assert_eq!(proxy_size(&c), (1280, 720));
        let args = proxy_args(&c, Path::new("in.mov"), Path::new("out.mp4")).join(" ");
        assert!(
            args.contains("scale=1280:720") && args.contains("libsvtav1"),
            "{args}"
        );
        assert!(args.contains("-display_rotation:v:0 0 -i in.mov"), "{args}");
        assert!(args.contains("color_trc=arib-std-b67"), "{args}");
    }

    #[test]
    fn a_full_range_clip_is_sdr_and_tagged_so() {
        let json = serde_json::json!({
            "streams": [{"codec_type": "video", "codec_name": "h264", "codec_tag_string": "avc1",
                         "width": 3840, "height": 2160, "avg_frame_rate": "30000/1001", "pix_fmt": "yuvj420p"}],
            "format": {"duration": "43.0", "tags": {}}
        });
        let c = from_probe(&json, None, 0, "DSC_5345.MOV", "k".into(), 1).unwrap();
        assert_eq!(
            (c.colour, c.full_range, c.fps_num, c.fps_den),
            (Colour::Sdr, true, 30000, 1001)
        );
        let args = proxy_args(&c, Path::new("in"), Path::new("out")).join(" ");
        assert!(
            args.contains("color_trc=bt709:colorspace=bt709:range=pc"),
            "{args}"
        );
    }

    #[test]
    fn keys_are_lowercase_sha1() {
        assert!(is_key("0123456789abcdef0123456789abcdef01234567"));
        assert!(!is_key("../etc/passwd"));
        assert!(!is_key("0123456789ABCDEF0123456789abcdef01234567"));
    }

    /// The web names a clip's colour as the server writes it: Apple Log 2 was `apple-log-2` on the web and
    /// `apple-log2` here, and its clips read "Unknown colour" (2bd68f9; docs/REGRESSIONS.md). The web's `Colour` type
    /// is read from its file and held to the serialised names, both ways.
    #[test]
    fn the_web_names_each_colour_as_the_server_writes_it() {
        let ts = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../web/src/lib/modules/video/video.ts"),
        )
        .unwrap();
        let union = ts
            .split("export type Colour =")
            .nth(1)
            .and_then(|r| r.split(';').next())
            .expect("web/src/lib/modules/video/video.ts declares `Colour`");
        let mut web: Vec<String> = union
            .split('|')
            .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
            .collect();
        // Every colour is in the list below: a new one fails to compile here until it is added.
        let _every = |c: Colour| match c {
            Colour::Hlg
            | Colour::Pq
            | Colour::Sdr
            | Colour::AppleLog2
            | Colour::AppleLog
            | Colour::ProResRaw
            | Colour::Unknown => (),
        };
        let mut here: Vec<String> = [
            Colour::Hlg,
            Colour::Pq,
            Colour::Sdr,
            Colour::AppleLog2,
            Colour::AppleLog,
            Colour::ProResRaw,
            Colour::Unknown,
        ]
        .iter()
        .map(|c| {
            serde_json::to_value(c)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
        web.sort();
        here.sort();
        assert_eq!(web, here);
    }
}
