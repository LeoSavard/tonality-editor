// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! What a clip is: its key, its streams and its colour, from `ffprobe` and from the few atoms of a QuickTime movie
//! that `ffprobe` does not report (PLAN.md §4.2–§4.4).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

/// How a clip's pixels are to be read into the working space (PLAN.md §4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colour {
    /// HLG, BT.2020: the iPhone's default (PLAN.md §4.2).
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

    /// Whether this prototype can make a proxy of it.
    pub fn proxyable(self) -> bool {
        !matches!(self, Colour::ProResRaw)
    }

    /// Whether this prototype can put it in an export (the log curves and RAW come with the renderer).
    pub fn exportable(self) -> bool {
        matches!(self, Colour::Hlg | Colour::Pq | Colour::Sdr)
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

/// One clip of the library, as probed.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// The rotation the file asks for, in degrees; not applied (iPhone clips have been landscape whatever it
    /// says: PLAN.md §4.4).
    pub rotation: i32,
    pub has_audio: bool,
    pub timecode: Option<String>,
    pub created: Option<String>,
    pub camera: Option<String>,
}

/// A clip's key: SHA-1 of its size and its first and last 4 MiB (PLAN.md §7: a sampled key at once; the full
/// hash later). Content, not path: a moved file keeps its key.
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
    let out = std::process::Command::new("ffprobe")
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
    let v = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .context("no video stream")?;
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");
    let format = &json["format"];
    let tags = &format["tags"];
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
        has_audio,
        timecode,
        created: tags["creation_time"].as_str().map(str::to_string),
        camera,
    })
}

fn parse_rate(r: &str) -> Option<(u32, u32)> {
    let (n, d) = r.split_once('/')?;
    let (n, d) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0).then_some((n, d))
}

/// The colour of a stream (PLAN.md §4.2).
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
        "bt709" | "iec61966-2-4" | "iec61966-2-1" | "smpte170m" | "bt470bg" | "bt470m"
        | "gamma22" | "" | "unknown" => {
            if codec == "prores" {
                Colour::Unknown
            } else {
                Colour::Sdr
            }
        }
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
/// failing, at the first thing that is not a well-formed atom (a camera may leave bytes after `moov`: PLAN.md §4.5).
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

/// The proxy's size: 1080 lines (or the source's, if smaller), even, keeping the shape.
pub fn proxy_size(c: &Clip) -> (u32, u32) {
    if c.height <= 1080 || c.width == 0 {
        return (c.width & !1, c.height & !1);
    }
    let w = (f64::from(c.width) * 1080.0 / f64::from(c.height)).round() as u32;
    (w & !1, 1080)
}

/// `ffmpeg` arguments that make a clip's proxy: 10-bit HEVC on the GPU (NVDEC resizing, NVENC encoding; PLAN.md
/// §4.8), tagged with the clip's colour as written by us, never inherited.
pub fn proxy_args(c: &Clip, src: &Path, out: &Path) -> Vec<String> {
    let (w, h) = proxy_size(c);
    let mut a: Vec<String> = vec![
        "-hide_banner".into(),
        "-v".into(),
        "error".into(),
        "-y".into(),
    ];
    let cuvid = match c.codec.as_str() {
        "hevc" => Some("hevc_cuvid"),
        "h264" => Some("h264_cuvid"),
        _ => None,
    };
    let tags = c
        .colour
        .tags(c.full_range)
        .map(|t| format!(",setparams={t}"))
        .unwrap_or_default();
    let vf = if let Some(dec) = cuvid {
        for x in [
            "-hwaccel",
            "cuda",
            "-hwaccel_output_format",
            "cuda",
            "-c:v",
            dec,
            "-resize",
        ] {
            a.push(x.into());
        }
        a.push(format!("{w}x{h}"));
        format!("scale_cuda=format=p010le{tags}")
    } else {
        format!("scale={w}:{h}:flags=bicubic,format=p010le{tags}")
    };
    // The rotation flag is overridden, not copied: iPhone clips have been landscape whatever it says
    // (PLAN.md §4.4), and a copied flag would turn the proxy on its side in every player.
    a.extend(["-display_rotation:v:0".into(), "0".into()]);
    a.push("-i".into());
    a.push(src.display().to_string());
    for x in ["-map", "0:v:0", "-map", "0:a:0?", "-vf"] {
        a.push(x.into());
    }
    a.push(vf);
    for x in [
        "-c:v",
        "hevc_nvenc",
        "-profile:v",
        "main10",
        "-preset",
        "p4",
        "-g",
        "30",
        "-b:v",
        "10M",
        "-tag:v",
        "hvc1",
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

/// `ffmpeg` arguments that make a clip's thumbnail from its proxy: HDR tone-mapped to SDR so it looks right on any
/// screen.
pub fn thumb_args(c: &Clip, proxy: &Path, out: &Path) -> Vec<String> {
    let at = (c.duration * 0.25).clamp(0.0, 2.0);
    let vf = match c.colour {
        Colour::Hlg | Colour::Pq => "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,\
             tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,scale=480:-2"
            .to_string(),
        _ => "scale=480:-2,format=yuv420p".to_string(),
    };
    [
        "-hide_banner",
        "-v",
        "error",
        "-y",
        "-noautorotate",
        "-ss",
        &format!("{at:.3}"),
        "-i",
        &proxy.display().to_string(),
        "-frames:v",
        "1",
        "-vf",
        &vf,
        "-q:v",
        "4",
        &out.display().to_string(),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(proxy_size(&c), (1920, 1080));
        let args = proxy_args(&c, Path::new("in.mov"), Path::new("out.mp4")).join(" ");
        assert!(args.contains("hevc_cuvid") && args.contains("-resize 1920x1080"));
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
}
