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

/// Frames out of a clip, turned, as `rgba64le` in its own colour: R'G'B', not yet light.
pub struct FrameReader {
    child: Child,
    out: ChildStdout,
    pub size: [u32; 2],
    buf: Vec<u8>,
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
        let (num, den) = fps;
        let mut vf = Vec::new();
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
            cmd.args(["-t", &format!("{:.6}", (out - edit.in_s).max(0.0))]);
        }
        cmd.args(["-map", "0:v:0", "-vf", &vf.join(",")])
            .args(["-fps_mode", "cfr", "-r", &format!("{num}/{den}")])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba64le", "pipe:1"]);
        Self::spawn(cmd, size)
    }

    /// One frame at `t` seconds of the file, turned by `edit`, at `size` once turned: a poster, or a still to grade.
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
            .args(["-ss", &format!("{:.6}", t.max(0.0))])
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
        })
    }

    /// The next frame, or `None` at the end.
    pub fn read_frame(&mut self) -> Result<Option<&[u8]>> {
        let mut got = 0;
        while got < self.buf.len() {
            match self.out.read(&mut self.buf[got..])? {
                0 if got == 0 => return Ok(None),
                0 => bail!("ffmpeg stopped inside a frame"),
                n => got += n,
            }
        }
        Ok(Some(&self.buf))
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
            bail!(
                "ffmpeg failed: {}",
                last_lines(&String::from_utf8_lossy(&out.stderr))
            );
        }
        Ok(())
    }
}

/// Graded frames into a film: 10-bit AV1 (SVT-AV1), HLG BT.2020 and tagged so, in MP4, with the clip's sound from its
/// file, cut to the same in and out, at its level (AAC), or none when muted.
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
    ) -> Result<Self> {
        Self::create_with(out, size, rate(c), Some((c, source, edit)))
    }

    /// Frames at `fps` into a film; with `sound`, the clip's from its file, as `create` has it; without, none.
    pub fn create_with(
        out: &Path,
        size: [u32; 2],
        fps: (u32, u32),
        sound: Option<(&Clip, &Path, &ClipEdit)>,
    ) -> Result<Self> {
        let (num, den) = fps;
        let mut cmd = Command::new(program());
        // SVT-AV1 logs on its own, whatever ffmpeg's level: errors only.
        cmd.env("SVT_LOG", "1");
        cmd.args(["-hide_banner", "-v", "error", "-nostdin", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba64le"])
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
        if let Some((_, source, edit)) = sound.filter(|(c, _, e)| c.has_audio && !e.muted) {
            if edit.in_s > 0.0 {
                cmd.args(["-ss", &format!("{:.6}", edit.in_s)]);
            }
            if let Some(o) = edit.out_s {
                cmd.args(["-t", &format!("{:.6}", (o - edit.in_s).max(0.0))]);
            }
            cmd.arg("-i")
                .arg(source)
                .args(["-map", "0:v:0", "-map", "1:a:0?"]);
            if let Some(af) = edit.volume_filter() {
                cmd.args(["-af", &af]);
            }
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
        } else {
            cmd.args(["-map", "0:v:0", "-an"]);
        }
        cmd.args([
            "-vf",
            "scale=out_color_matrix=bt2020:out_range=tv:flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p10le",
            "-c:v",
            "libsvtav1",
            "-preset",
            "6",
            "-crf",
            "24",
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
            "mp4",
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
            let _ = self.child.wait();
            bail!("ffmpeg stopped ({e}): {}", last_lines(&said));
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
        let mut writer = FrameWriter::create(&out, size, &clip, &src, &edit).unwrap();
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
}
