// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! ffmpeg, run as a separate program and never linked (docs/VIDEO.md, "ffmpeg in the image"): a job with its progress
//! (`run`, from Tonalité NLE's prototype), and the two pipes of a render, frames out of a clip (`FrameReader`) and
//! frames into a film (`FrameWriter`). A frame crosses either pipe as `rgba64le`: four 16-bit channels, which the GPU
//! takes as it is (`Rgba16Uint`). Alpha is ignored both ways.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::edit::ClipEdit;
use crate::media::{Clip, Colour};

/// The program, `ffmpeg` on the path unless `TONALITY_FFMPEG` names another.
pub fn program() -> PathBuf {
    std::env::var_os("TONALITY_FFMPEG").map_or_else(|| "ffmpeg".into(), PathBuf::from)
}

/// `ffprobe`, beside it.
pub fn probe_program() -> PathBuf {
    match std::env::var_os("TONALITY_FFMPEG") {
        Some(p) => PathBuf::from(p).with_file_name("ffprobe"),
        None => "ffprobe".into(),
    }
}

/// What a film is encoded as: AV1 (SVT-AV1, on the processor) in MP4 in every video build; HEVC (on the GPU) in a
/// QuickTime movie, as the phone writes, with module `video-formats`. Both 10-bit 4:2:0, HLG BT.2020.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    #[default]
    Av1,
    Hevc,
}

impl Codec {
    /// The film's extension: `mp4` for AV1, `mov` for HEVC.
    pub fn extension(self) -> &'static str {
        match self {
            Codec::Av1 => "mp4",
            Codec::Hevc => "mov",
        }
    }

    /// The container ffmpeg is told to write.
    pub fn muxer(self) -> &'static str {
        match self {
            Codec::Av1 => "mp4",
            Codec::Hevc => "mov",
        }
    }

    /// Whether this build and machine can write it: HEVC needs module `video-formats` and a GPU encoder (`hevc`).
    pub fn available(self) -> bool {
        match self {
            Codec::Av1 => true,
            Codec::Hevc => hevc().is_some(),
        }
    }
}

/// The GPU's HEVC encoder: NVIDIA's (NVENC) or VA-API's (Intel and AMD, through Mesa or Intel's driver). ffmpeg's
/// own encoders, its LGPL build having no x265 (docs/VIDEO.md, "ffmpeg in the image").
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hevc {
    Nvenc,
    Vaapi,
}

/// The render node VA-API encodes on.
pub const VAAPI_DEVICE: &str = "/dev/dri/renderD128";

impl Hevc {
    /// What goes before the inputs: VA-API's device.
    pub fn device_args(self) -> Vec<String> {
        match self {
            Hevc::Nvenc => Vec::new(),
            Hevc::Vaapi => vec!["-vaapi_device".into(), VAAPI_DEVICE.into()],
        }
    }

    /// What ends the filter chain, after a 10-bit 4:2:0 frame: the encoder's own layout (P010), uploaded for VA-API.
    pub fn filter(self) -> &'static str {
        match self {
            Hevc::Nvenc => "format=p010le",
            Hevc::Vaapi => "format=p010le,hwupload",
        }
    }

    /// The encoder and its settings: Main 10, a constant quality about the AV1 renders' own, tagged `hvc1` as
    /// Apple's players want.
    pub fn codec_args(self) -> Vec<String> {
        let a: &[&str] = match self {
            Hevc::Nvenc => &[
                "-c:v",
                "hevc_nvenc",
                "-profile:v",
                "main10",
                "-preset",
                "p6",
                "-tune",
                "hq",
                "-rc",
                "vbr",
                "-cq",
                "20",
                "-b:v",
                "0",
            ],
            Hevc::Vaapi => &[
                "-c:v",
                "hevc_vaapi",
                "-profile:v",
                "main10",
                "-rc_mode",
                "CQP",
                "-qp",
                "22",
            ],
        };
        let mut v: Vec<String> = a.iter().map(|s| s.to_string()).collect();
        v.extend(["-tag:v".into(), "hvc1".into()]);
        v
    }

    /// Whether it encodes here: a short film of ffmpeg's test pattern through it, as a render's frames go.
    fn works(self) -> bool {
        if self == Hevc::Vaapi && !Path::new(VAAPI_DEVICE).exists() {
            return false;
        }
        let mut cmd = Command::new(program());
        cmd.args(["-hide_banner", "-v", "error", "-nostdin"])
            .args(self.device_args())
            .args([
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=0.2",
            ])
            .args(["-vf", &format!("format=yuv420p10le,{}", self.filter())])
            .args(self.codec_args())
            .args(["-f", "null", "-"]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// The HEVC encoder this machine has (NVENC, else VA-API), found once by trying them; `None` without module
/// `video-formats`, or where neither encodes (no GPU passed to the container, or its driver lacks the encoder).
pub fn hevc() -> Option<Hevc> {
    if !cfg!(feature = "formats") {
        return None;
    }
    static FOUND: std::sync::OnceLock<Option<Hevc>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let found = [Hevc::Nvenc, Hevc::Vaapi].into_iter().find(|h| h.works());
        match found {
            Some(h) => tracing::info!("video: HEVC is encoded by {h:?}"),
            None => tracing::warn!(
                "video: no HEVC encoder works here (NVENC or VA-API): films are AV1 only"
            ),
        }
        found
    })
}

/// Whether ProRes RAW can be developed here (docs/VIDEO.md, "ProRes RAW"): module `video-formats`, and the decoder's
/// program, which this repository doesn't hold: `TONALITY_PRORES_RAW`, else `tonality-prores-raw` on the `PATH`.
pub fn prores_raw() -> bool {
    if !cfg!(feature = "formats") {
        return false;
    }
    if let Some(p) = std::env::var_os("TONALITY_PRORES_RAW") {
        return std::path::Path::new(&p).is_file();
    }
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|d| d.join("tonality-prores-raw").is_file())
    })
}

/// Whether ffmpeg is here and can encode AV1 (SVT-AV1): what module `video` needs to render.
pub fn available() -> bool {
    Command::new(program())
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|o| {
            o.status.success() && String::from_utf8_lossy(&o.stdout).contains("libsvtav1")
        })
}

/// Run `ffmpeg`, reporting progress (0..1) from its `-progress` output when `duration` is known.
pub async fn run(args: Vec<String>, duration: f64, mut progress: impl FnMut(f64)) -> Result<()> {
    let mut child = tokio::process::Command::new(program())
        .env("SVT_LOG", "1")
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("starting ffmpeg")?;
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut s).await;
        s
    });
    let mut lines = BufReader::new(stdout).lines();
    while let Some(line) = lines.next_line().await? {
        if let Some(us) = line.strip_prefix("out_time_us=")
            && let (Ok(us), true) = (us.parse::<f64>(), duration > 0.0)
        {
            progress((us / 1e6 / duration).clamp(0.0, 1.0));
        }
    }
    let status = child.wait().await?;
    let err = err_task.await.unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg failed: {}", last_lines(&err));
    }
    Ok(())
}

fn last_lines(err: &str) -> String {
    let last: Vec<&str> = err.lines().rev().take(4).collect();
    last.into_iter().rev().collect::<Vec<_>>().join(" | ")
}

/// The signal that ended a program, where one did (killed from outside: the system short of memory, or a person).
fn signal_of(status: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// Why ffmpeg, as the film's `role` (the decoder reading a clip, the encoder writing the film), stopped before the film
/// was finished, in a sentence: how it ended, and the last of what it said. It was "ffmpeg stopped (Broken pipe (os error
/// 32)): " where the encoder was killed and said nothing (the stress test).
fn stopped(role: &str, status: Option<std::process::ExitStatus>, said: &str) -> String {
    let how = match status {
        Some(s) => match (signal_of(&s), s.code()) {
            (Some(sig), _) => format!("it was stopped from outside (signal {sig})"),
            (None, Some(code)) => format!("it ended with code {code}"),
            (None, None) => "it ended".to_string(),
        },
        None => "it ended".to_string(),
    };
    let said = last_lines(said);
    if said.trim().is_empty() {
        format!("The {role} (ffmpeg) stopped before the film was finished: {how}.")
    } else {
        format!("The {role} (ffmpeg) stopped before the film was finished ({how}): {said}")
    }
}

/// The matrix and range ffmpeg reads a clip's YUV with, said outright: a stream's own tags can be wrong (`media`).
fn yuv_in(c: &Clip) -> String {
    let matrix = match c.colour {
        Colour::Sdr => "bt709",
        _ => "bt2020",
    };
    let range = if c.full_range { "pc" } else { "tv" };
    format!("in_color_matrix={matrix}:in_range={range}")
}

/// The frame rate a render keeps: the clip's own, 30 when it says none.
pub fn rate(c: &Clip) -> (u32, u32) {
    if c.fps_num > 0 && c.fps_den > 0 {
        (c.fps_num, c.fps_den)
    } else {
        (30, 1)
    }
}

/// `t` seconds of `c`, no later than within its last frame: ffmpeg's seek keeps the first frame starting at or after
/// it, so a time past the last frame's start (the clip's end, where a playhead stops) would find none. Half a frame
/// before the last one's start reaches it whatever rounding the file's times have.
pub fn last_frame(c: &Clip, t: f64) -> f64 {
    let (num, den) = rate(c);
    let frame = f64::from(den) / f64::from(num);
    let last = if c.duration.is_finite() && c.duration > 0.0 {
        (c.duration - 1.5 * frame).max(0.0)
    } else {
        f64::INFINITY
    };
    if t.is_finite() {
        t.clamp(0.0, last)
    } else {
        0.0
    }
}

/// Frames out of a clip, turned, as `rgba64le` in its own colour: R'G'B', not yet light.
pub struct FrameReader {
    child: Child,
    out: ChildStdout,
    pub size: [u32; 2],
    buf: Vec<u8>,
    /// What ffmpeg said, once read to its end (at the end of its frames).
    said: Option<String>,
}

impl FrameReader {
    /// The clip from `edit`'s in to its out, at the clip's frame rate (a constant one: a phone's variable rate is
    /// evened out, as the film it goes into has one), turned by `edit`, at `size` once turned (the clip's own, or
    /// smaller, the same shape).
    pub fn open(path: &Path, c: &Clip, edit: &ClipEdit, size: [u32; 2]) -> Result<Self> {
        Self::open_at(path, c, edit, size, rate(c))
    }

    /// As `open`, at the rate `fps` (a timeline's): the clip's frames conformed to it by their times.
    pub fn open_at(
        path: &Path,
        c: &Clip,
        edit: &ClipEdit,
        size: [u32; 2],
        fps: (u32, u32),
    ) -> Result<Self> {
        Self::open_at_speed(path, c, edit, size, fps, 1.0)
    }

    /// As `open_at`, the clip played at `speed` (a timeline item's: docs/VIDEO.md, "Speed and fades"): frame `n` is
    /// the clip's at `in + n / fps × speed` seconds, the frame showing then, the nearest at or before that time, as
    /// the phone's composition presents a stretched or squeezed cut (twice as fast skips every other frame, half as
    /// fast shows each twice). The clip's times divided by the speed, then `fps` with `round=up`: a frame lands on
    /// the first of the film's frames at or after its time, and each film frame shows the last that landed. At 1,
    /// `open_at` as it always read.
    pub fn open_at_speed(
        path: &Path,
        c: &Clip,
        edit: &ClipEdit,
        size: [u32; 2],
        fps: (u32, u32),
        speed: f64,
    ) -> Result<Self> {
        let (num, den) = fps;
        let stretched = speed != 1.0;
        let mut vf = Vec::new();
        if stretched {
            vf.push(format!("setpts=PTS/{speed:.6}"));
            vf.push(format!("fps={num}/{den}:start_time=0:round=up"));
        }
        if let Some(t) = edit.turn_filter() {
            vf.push(t.to_string());
        }
        vf.push(format!(
            "scale={}:{}:{}:flags=bicubic+accurate_rnd+full_chroma_int:out_range=pc",
            size[0],
            size[1],
            yuv_in(c)
        ));
        vf.push("format=rgba64le".into());
        let mut cmd = Command::new(program());
        // SVT-AV1 logs on its own, whatever ffmpeg's level: errors only.
        cmd.env("SVT_LOG", "1");
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-noautorotate"]);
        if edit.in_s > 0.0 {
            cmd.args(["-ss", &format!("{:.6}", edit.in_s)]);
        }
        cmd.arg("-i").arg(path);
        if let Some(out) = edit.out_s {
            // The film's seconds the cut lasts: its clip's at its speed.
            let length = (out - edit.in_s).max(0.0);
            let length = if stretched { length / speed } else { length };
            cmd.args(["-t", &format!("{length:.6}")]);
        }
        cmd.args(["-map", "0:v:0", "-vf", &vf.join(",")]);
        if stretched {
            // `fps` has made the rate: the frames as it gives them.
            cmd.args(["-fps_mode", "passthrough"]);
        } else {
            cmd.args(["-fps_mode", "cfr", "-r", &format!("{num}/{den}")]);
        }
        cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba64le", "pipe:1"]);
        Self::spawn(cmd, size)
    }

    /// One frame at `t` seconds of the file, turned by `edit`, at `size` once turned: a poster, or a still to grade. A
    /// time at or past the last frame's start (a playhead at the clip's end) is its last frame.
    pub fn frame_at(
        path: &Path,
        c: &Clip,
        edit: &ClipEdit,
        t: f64,
        size: [u32; 2],
    ) -> Result<Vec<u8>> {
        let mut vf = Vec::new();
        if let Some(turn) = edit.turn_filter() {
            vf.push(turn.to_string());
        }
        vf.push(format!(
            "scale={}:{}:{}:flags=bicubic+accurate_rnd+full_chroma_int:out_range=pc",
            size[0],
            size[1],
            yuv_in(c)
        ));
        vf.push("format=rgba64le".into());
        let mut cmd = Command::new(program());
        // SVT-AV1 logs on its own, whatever ffmpeg's level: errors only.
        cmd.env("SVT_LOG", "1");
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-noautorotate"])
            .args(["-ss", &format!("{:.6}", last_frame(c, t))])
            .arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-frames:v", "1", "-vf", &vf.join(",")])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba64le", "pipe:1"]);
        let mut reader = Self::spawn(cmd, size)?;
        let frame = reader.read_frame()?.context("no frame there")?.to_vec();
        reader.finish()?;
        Ok(frame)
    }

    /// The whole file's frames as 8-bit grey, as stored (not turned), at most `width` wide and even both ways, at the
    /// clip's frame rate (constant): what a steadying by the picture measures (module `video-steady`). Frame `i` is at
    /// `i / rate` seconds of the file.
    pub fn grey(path: &Path, c: &Clip, width: u32) -> Result<Self> {
        let (num, den) = rate(c);
        let w = (width.min(c.width.max(2)) & !1).max(2);
        let h = (((f64::from(c.height) * f64::from(w) / f64::from(c.width.max(1))).round() as u32)
            & !1)
            .max(2);
        let mut cmd = Command::new(program());
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-noautorotate"])
            .arg("-i")
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-vf",
                &format!("scale={w}:{h}:flags=area,format=gray"),
            ])
            .args(["-fps_mode", "cfr", "-r", &format!("{num}/{den}")])
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"]);
        Self::spawn_with(cmd, [w, h], 1)
    }

    fn spawn(cmd: Command, size: [u32; 2]) -> Result<Self> {
        Self::spawn_with(cmd, size, 8)
    }

    fn spawn_with(mut cmd: Command, size: [u32; 2], bytes: usize) -> Result<Self> {
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let out = child.stdout.take().unwrap();
        Ok(Self {
            child,
            out,
            size,
            buf: vec![0; size[0] as usize * size[1] as usize * bytes],
            said: None,
        })
    }

    /// The next frame, or `None` at the end.
    pub fn read_frame(&mut self) -> Result<Option<&[u8]>> {
        let mut got = 0;
        while got < self.buf.len() {
            match self.out.read(&mut self.buf[got..])? {
                // The end, unless ffmpeg was killed: its output then ends too, and a film read to there was taken
                // as whole (a timeline held the last frame read for the rest of the clip, and its export was done).
                0 if got == 0 => {
                    let said = self.said();
                    let status = self.child.wait().ok();
                    if status.as_ref().and_then(signal_of).is_some() {
                        bail!(stopped("decoder", status, &said));
                    }
                    return Ok(None);
                }
                0 => {
                    let said = self.said();
                    let status = self.child.wait().ok();
                    bail!(stopped("decoder", status, &said))
                }
                n => got += n,
            }
        }
        Ok(Some(&self.buf))
    }

    /// What ffmpeg said, read to its end (it closes it as it exits), and kept for `finish`.
    fn said(&mut self) -> String {
        if let Some(mut err) = self.child.stderr.take() {
            let mut said = String::new();
            let _ = err.read_to_string(&mut said);
            self.said = Some(said);
        }
        self.said.clone().unwrap_or_default()
    }

    /// Stop reading before the end: ffmpeg is stopped, whatever it had left.
    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Wait for ffmpeg, failing with what it said if it failed.
    pub fn finish(self) -> Result<()> {
        drop(self.out);
        let out = self.child.wait_with_output()?;
        if !out.status.success() {
            let said = self
                .said
                .unwrap_or_else(|| String::from_utf8_lossy(&out.stderr).into_owned());
            bail!("ffmpeg failed: {}", last_lines(&said));
        }
        Ok(())
    }
}

/// Graded frames into a film: 10-bit AV1 (SVT-AV1) in MP4 or HEVC (on the GPU) in a QuickTime movie, HLG BT.2020 and
/// tagged so, with the clip's sound from its file, cut to the same in and out, at its level (AAC), or none when muted.
pub struct FrameWriter {
    child: Child,
    input: Option<ChildStdin>,
    pub frames: u64,
}

impl FrameWriter {
    pub fn create(
        out: &Path,
        size: [u32; 2],
        c: &Clip,
        source: &Path,
        edit: &ClipEdit,
        codec: Codec,
    ) -> Result<Self> {
        Self::create_with(out, size, rate(c), Some((c, source, edit)), codec)
    }

    /// Frames at `fps` into a film; with `sound`, the clip's from its file, as `create` has it; without, none.
    pub fn create_with(
        out: &Path,
        size: [u32; 2],
        fps: (u32, u32),
        sound: Option<(&Clip, &Path, &ClipEdit)>,
        codec: Codec,
    ) -> Result<Self> {
        Self::encode(out, size, fps, sound, codec, false)
    }

    /// A graded preview's film (docs/VIDEO.md, "Graded previews"): the whole clip at its rate in AV1, encoded as fast
    /// and as small as a proxy is (`media::proxy_args`), with its sound as recorded, the page setting its level.
    pub fn create_preview(out: &Path, size: [u32; 2], c: &Clip, source: &Path) -> Result<Self> {
        Self::encode(
            out,
            size,
            rate(c),
            Some((c, source, &ClipEdit::default())),
            Codec::Av1,
            true,
        )
    }

    /// `create_with`, or with `quick` at a proxy's speed and quality.
    fn encode(
        out: &Path,
        size: [u32; 2],
        fps: (u32, u32),
        sound: Option<(&Clip, &Path, &ClipEdit)>,
        codec: Codec,
        quick: bool,
    ) -> Result<Self> {
        let hevc = match codec {
            Codec::Av1 => None,
            Codec::Hevc => Some(hevc().context(
                "this server can't encode HEVC (module video-formats, and NVENC or VA-API on its GPU)",
            )?),
        };
        let (num, den) = fps;
        let mut cmd = Command::new(program());
        // SVT-AV1 logs on its own, whatever ffmpeg's level: errors only.
        cmd.env("SVT_LOG", "1");
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-y"]);
        if let Some(h) = hevc {
            cmd.args(h.device_args());
        }
        cmd.args(["-f", "rawvideo", "-pix_fmt", "rgba64le"])
            .args(["-s", &format!("{}x{}", size[0], size[1])])
            .args(["-framerate", &format!("{num}/{den}")])
            .args([
                "-color_primaries",
                "bt2020",
                "-color_trc",
                "arib-std-b67",
                "-colorspace",
                "bt2020nc",
            ])
            .args(["-color_range", "pc", "-i", "pipe:0"]);
        if let Some((c, source, edit)) = sound.filter(|(c, _, e)| c.has_audio && !e.muted) {
            if edit.in_s > 0.0 {
                cmd.args(["-ss", &format!("{:.6}", edit.in_s)]);
            }
            // The sound is the clip's length at most; the picture, which arrives on the pipe, ends the film. Not
            // `-shortest`: a film's sound often ends a few hundredths of a second before its picture, and ffmpeg
            // would then stop reading the last frames, which broke the pipe and failed the render.
            let end = edit.out_s.unwrap_or(c.duration);
            if end > 0.0 {
                cmd.args(["-t", &format!("{:.6}", (end - edit.in_s).max(0.0))]);
            }
            cmd.arg("-i")
                .arg(source)
                .args(["-map", "0:v:0", "-map", "1:a:0?"]);
            if let Some(af) = edit.volume_filter() {
                cmd.args(["-af", &af]);
            }
            cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        } else {
            cmd.args(["-map", "0:v:0", "-an"]);
        }
        let mut vf = String::from(
            "scale=out_color_matrix=bt2020:out_range=tv:flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p10le",
        );
        match hevc {
            Some(h) => {
                vf = format!("{vf},{}", h.filter());
                cmd.args(["-vf", &vf]).args(h.codec_args());
            }
            None => {
                let (preset, crf) = if quick { ("10", "32") } else { ("6", "24") };
                cmd.args(["-vf", &vf])
                    .args(["-c:v", "libsvtav1", "-preset", preset, "-crf", crf]);
                if quick {
                    cmd.args(["-g", "60"]);
                }
            }
        }
        cmd.args([
            "-color_primaries",
            "bt2020",
            "-color_trc",
            "arib-std-b67",
            "-colorspace",
            "bt2020nc",
            "-color_range",
            "tv",
            "-movflags",
            "+faststart",
            "-f",
            codec.muxer(),
        ])
        .arg(out);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("starting ffmpeg")?;
        let input = child.stdin.take();
        Ok(Self {
            child,
            input,
            frames: 0,
        })
    }

    pub fn write(&mut self, frame: &[u8]) -> Result<()> {
        let input = self.input.as_mut().context("ffmpeg's input is closed")?;
        if let Err(e) = input.write_all(frame) {
            // ffmpeg quit: what it said is the reason, not the broken pipe.
            drop(self.input.take());
            let mut said = String::new();
            if let Some(mut err) = self.child.stderr.take() {
                let _ = err.read_to_string(&mut said);
            }
            let status = self.child.wait().ok();
            tracing::warn!("ffmpeg's input closed: {e}");
            bail!(stopped("encoder", status, &said));
        }
        self.frames += 1;
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        drop(self.input.take());
        let out = self.child.wait_with_output()?;
        if !out.status.success() {
            bail!(
                "ffmpeg failed: {}",
                last_lines(&String::from_utf8_lossy(&out.stderr))
            );
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A test clip, made by ffmpeg itself: `seconds` of its test pattern at 30 fps in `colour`, with a tone.
    pub(crate) fn make_clip(
        dir: &Path,
        name: &str,
        colour: Colour,
        seconds: u32,
    ) -> Option<PathBuf> {
        if !available() {
            eprintln!("skipping: no ffmpeg with SVT-AV1");
            return None;
        }
        let out = dir.join(name);
        let tags = colour.tags(false).unwrap();
        let st = Command::new(program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("testsrc2=size=320x180:rate=30:duration={seconds}"))
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={seconds}"))
            .args(["-vf", &format!("format=yuv420p10le,setparams={tags}")])
            .args([
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&out)
            .status()
            .ok()?;
        st.success().then_some(out)
    }

    /// A program that kills itself, as ffmpeg killed from outside, with its input, output and errors piped.
    fn killed() -> Child {
        Command::new("sh")
            .args(["-c", "sleep 0.2; kill -KILL $$"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// The decoder killed partway: its frames end, and that is an error saying so, never the film's end (a timeline's
    /// export held the last frame read for the rest of the clip, and was done).
    #[cfg(unix)]
    #[test]
    fn a_decoder_killed_is_not_the_end_of_the_film() {
        let mut child = killed();
        let out = child.stdout.take().unwrap();
        let mut reader = FrameReader {
            child,
            out,
            size: [2, 2],
            buf: vec![0; 32],
            said: None,
        };
        let e = reader.read_frame().expect_err("an error, not the end");
        assert_eq!(
            e.to_string(),
            "The decoder (ffmpeg) stopped before the film was finished: it was stopped from outside (signal 9)."
        );
    }

    /// The encoder killed partway: the film fails with a sentence saying so, not the broken pipe it left.
    #[cfg(unix)]
    #[test]
    fn an_encoder_killed_says_so_plainly() {
        let mut child = killed();
        let input = child.stdin.take();
        let mut writer = FrameWriter {
            child,
            input,
            frames: 0,
        };
        let frame = vec![0u8; 1 << 20];
        let e = (0..100)
            .find_map(|_| writer.write(&frame).err())
            .expect("the write fails");
        assert_eq!(
            e.to_string(),
            "The encoder (ffmpeg) stopped before the film was finished: it was stopped from outside (signal 9)."
        );
    }

    /// A recorder's WAV as ffmpeg writes one: probed as a clip of sound alone, and its preview its sound, no picture.
    #[test]
    fn a_wav_is_probed_as_a_sound_and_previewed_as_one() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("rec.wav");
        let made = std::process::Command::new(program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("sine=frequency=440:sample_rate=48000:duration=2")
            .args(["-c:a", "pcm_s24le"])
            .arg(&src)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return;
        }
        let clip = crate::media::probe(&src, 0, "rec.wav", "k".into()).unwrap();
        assert!(clip.sound_only && clip.has_audio);
        assert_eq!(
            (clip.codec.as_str(), clip.width, clip.bits),
            ("pcm_s24le", 0, 24)
        );
        assert!((clip.duration - 2.0).abs() < 0.01);
        let out = dir.path().join("proxy.mp4");
        let args = crate::media::proxy_args(&clip, &src, &out);
        assert!(
            std::process::Command::new(program())
                .args(&args)
                .output()
                .unwrap()
                .status
                .success()
        );
        let proxy = crate::media::probe(&out, 0, "proxy.mp4", "k".into()).unwrap();
        assert!(proxy.sound_only && proxy.codec == "aac" && (proxy.duration - 2.0).abs() < 0.1);
    }

    /// Out through the reader and back in through the writer: the frames, the size and the sound survive, cut.
    #[test]
    fn frames_go_out_and_back_in() {
        let dir = tempfile::tempdir().unwrap();
        let Some(src) = make_clip(dir.path(), "in.mp4", Colour::Hlg, 2) else {
            return;
        };
        let clip = crate::media::probe(&src, 0, "in.mp4", "k".into()).unwrap();
        assert_eq!(
            (clip.colour, clip.width, clip.has_audio),
            (Colour::Hlg, 320, true)
        );
        let edit = ClipEdit {
            in_s: 0.5,
            out_s: Some(1.5),
            turns: 1,
            volume_db: -6.0,
            ..Default::default()
        };
        let size = edit.turned([clip.width, clip.height]);
        assert_eq!(size, [180, 320]);
        let mut reader = FrameReader::open(&src, &clip, &edit, size).unwrap();
        let out = dir.path().join("out.mp4");
        let mut writer = FrameWriter::create(&out, size, &clip, &src, &edit, Codec::Av1).unwrap();
        while let Some(frame) = reader.read_frame().unwrap() {
            writer.write(frame).unwrap();
        }
        reader.finish().unwrap();
        assert_eq!(writer.frames, 30);
        writer.finish().unwrap();
        let made = crate::media::probe(&out, 0, "out.mp4", "k".into()).unwrap();
        assert_eq!(
            (made.colour, made.width, made.height, made.has_audio),
            (Colour::Hlg, 180, 320, true)
        );
        assert!((made.duration - 1.0).abs() < 0.1, "{}", made.duration);
        let still =
            FrameReader::frame_at(&src, &clip, &ClipEdit::default(), 1.0, [320, 180]).unwrap();
        assert_eq!(still.len(), 320 * 180 * 8);
        // At the clip's very end, where a playhead stops, and past it: its last frame, not an error (found by the
        // crawler: a poster asked for at the end was refused, "no frame there").
        for t in [clip.duration, clip.duration - 0.01, clip.duration + 5.0] {
            let end = FrameReader::frame_at(&src, &clip, &ClipEdit::default(), t, [320, 180]);
            assert_eq!(end.map(|f| f.len()).ok(), Some(320 * 180 * 8), "at {t}");
        }
        // Grey, as stored, the whole file, no wider than asked.
        let mut grey = FrameReader::grey(&src, &clip, 160).unwrap();
        assert_eq!(grey.size, [160, 90]);
        let mut frames = 0;
        while let Some(f) = grey.read_frame().unwrap() {
            assert_eq!(f.len(), 160 * 90);
            frames += 1;
        }
        grey.finish().unwrap();
        assert_eq!(frames, 60);
    }

    /// A film whose sound ends before its picture (as cameras' often do, by a few hundredths of a second) renders
    /// every frame: the picture ends the film, not the sound.
    #[test]
    fn a_sound_shorter_than_the_picture_keeps_every_frame() {
        if !available() {
            eprintln!("skipping: no ffmpeg with SVT-AV1");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("short-sound.mp4");
        let made = Command::new(program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=2")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1.5"])
            .args(["-vf", "format=yuv420p10le"])
            .args(["-c:v", "libsvtav1", "-preset", "12", "-c:a", "aac"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        let mut clip = crate::media::probe(&src, 0, "short-sound.mp4", "k".into()).unwrap();
        clip.colour = Colour::Hlg;
        assert!(clip.has_audio);
        let edit = ClipEdit::default();
        let size = [clip.width, clip.height];
        let mut reader = FrameReader::open(&src, &clip, &edit, size).unwrap();
        let out = dir.path().join("out.mp4");
        let mut writer = FrameWriter::create(&out, size, &clip, &src, &edit, Codec::Av1).unwrap();
        while let Some(frame) = reader.read_frame().unwrap() {
            writer.write(frame).unwrap();
        }
        reader.finish().unwrap();
        assert_eq!(writer.frames, 60);
        writer.finish().unwrap();
        let made = crate::media::probe(&out, 0, "out.mp4", "k".into()).unwrap();
        assert!((made.duration - 2.0).abs() < 0.1, "{}", made.duration);
    }
}
