// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! ffmpeg, run as a separate program and never linked (docs/VIDEO.md, "ffmpeg in the image"): it decodes the mosaic's HEVC into raw frames on
//! a pipe, and encodes the developed frames from another. Frames cross the pipes in the decoder's and the
//! encoder's own planar layout (`yuv422p10le` and its kin), so that ffmpeg converts nothing: every code that
//! reaches a kernel is the code HEVC decoded, and every code a kernel wrote is the code encoded.

use crate::develop::Chroma;
use crate::take::MosaicLayout;
use anyhow::{Context, Result, bail};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Where ffmpeg and ffprobe are.
#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Tools {
    /// `given`, else the environment's `TONALITY_FFMPEG`, else `ffmpeg` on the path; ffprobe beside it, else on the path.
    pub fn find(given: Option<&str>) -> Result<Self> {
        let ffmpeg = PathBuf::from(
            given
                .map(str::to_string)
                .or_else(|| std::env::var("TONALITY_FFMPEG").ok())
                .unwrap_or_else(|| "ffmpeg".to_string()),
        );
        let beside = ffmpeg.with_file_name("ffprobe");
        let ffprobe = if ffmpeg.components().count() > 1 && beside.is_file() {
            beside
        } else {
            PathBuf::from("ffprobe")
        };
        let ok = Command::new(&ffmpeg)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if !ok.is_ok_and(|s| s.success()) {
            bail!(
                "ffmpeg does not run ({}): install it, or give its path with --ffmpeg or TONALITY_FFMPEG",
                ffmpeg.display()
            );
        }
        Ok(Self { ffmpeg, ffprobe })
    }

    fn probe(&self, args: &[&str], movie: &Path) -> Result<String> {
        let out = Command::new(&self.ffprobe)
            .args(["-v", "error"])
            .args(args)
            .arg(movie)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("running {}", self.ffprobe.display()))?;
        if !out.status.success() {
            bail!(
                "ffprobe on {}: {}",
                movie.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// The first sound stream's codec (`aac`, `pcm_s16le`, …), if the movie has sound.
    pub fn audio_codec(&self, movie: &Path) -> Result<Option<String>> {
        let text = self.probe(
            &[
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=codec_name",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ],
            movie,
        )?;
        Ok(text
            .lines()
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string))
    }

    /// The first video stream's pixel format and size.
    pub fn video(&self, movie: &Path) -> Result<(String, u32, u32)> {
        let text = self.probe(
            &[
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=pix_fmt,width,height",
                "-of",
                "default=noprint_wrappers=1",
            ],
            movie,
        )?;
        let field = |name: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
                .map(str::to_string)
                .with_context(|| format!("{}: no {name}", movie.display()))
        };
        Ok((
            field("pix_fmt")?,
            field("width")?.parse()?,
            field("height")?.parse()?,
        ))
    }

    /// Whether the movie has sound.
    pub fn has_sound(&self, movie: &Path) -> bool {
        self.probe(
            &[
                "-select_streams",
                "a:0",
                "-show_entries",
                "stream=index",
                "-of",
                "csv=p=0",
            ],
            movie,
        )
        .is_ok_and(|t| !t.trim().is_empty())
    }

    /// Every video frame's time, in seconds, in the order they are shown.
    pub fn frame_times(&self, movie: &Path) -> Result<Vec<f64>> {
        let text = self.probe(
            &[
                "-select_streams",
                "v:0",
                "-show_entries",
                "packet=pts_time",
                "-of",
                "csv=p=0",
            ],
            movie,
        )?;
        let mut times: Vec<f64> = text
            .lines()
            .filter_map(|l| l.trim().trim_end_matches(',').parse().ok())
            .collect();
        times.sort_by(f64::total_cmp);
        Ok(times)
    }
}

/// A frame of `yuv422p10le` or `yuv420p10le` (`chroma`: the luma plane, then Cb's, then Cr's, each code in the low
/// ten bits) → the two planes the phone's buffer holds and the kernels read: luma, then (Cb, Cr) pairs, each code
/// in the top ten bits of sixteen.
pub fn biplanar_from_planar(
    planar: &[u8],
    width: usize,
    height: usize,
    chroma: Chroma,
    out: &mut Vec<u8>,
) {
    let luma = 2 * width * height;
    let [cw, ch] = chroma.plane([width as u32, height as u32]);
    let plane = 2 * (cw * ch) as usize;
    assert_eq!(planar.len(), luma + 2 * plane);
    out.resize(luma + 2 * plane, 0);
    let shift = |s: &[u8; 2]| (u16::from_le_bytes(*s) << 6).to_le_bytes();
    let (y_out, c_out) = out.split_at_mut(luma);
    let y_in = planar[..luma].as_chunks::<2>().0;
    for (d, s) in y_out.as_chunks_mut::<2>().0.iter_mut().zip(y_in) {
        *d = shift(s);
    }
    let (cb, cr) = planar[luma..].split_at(plane);
    let (cb, cr) = (cb.as_chunks::<2>().0, cr.as_chunks::<2>().0);
    for ((d, b), r) in c_out.as_chunks_mut::<4>().0.iter_mut().zip(cb).zip(cr) {
        let (b, r) = (shift(b), shift(r));
        *d = [b[0], b[1], r[0], r[1]];
    }
}

/// The other way, for writing a mosaic as the phone's encoder is given it: the kernels' two planes →
/// `yuv422p10le` or `yuv420p10le` (`chroma`).
pub fn planar_from_biplanar(
    biplanar: &[u8],
    width: usize,
    height: usize,
    chroma: Chroma,
) -> Vec<u8> {
    let luma = 2 * width * height;
    let [cw, ch] = chroma.plane([width as u32, height as u32]);
    assert_eq!(biplanar.len(), luma + 4 * (cw * ch) as usize);
    let code = |s: &[u8]| (u16::from_le_bytes([s[0], s[1]]) >> 6).to_le_bytes();
    let mut out = Vec::with_capacity(biplanar.len());
    for s in biplanar[..luma].as_chunks::<2>().0 {
        out.extend_from_slice(&code(s));
    }
    for s in biplanar[luma..].as_chunks::<4>().0 {
        out.extend_from_slice(&code(&s[..2]));
    }
    for s in biplanar[luma..].as_chunks::<4>().0 {
        out.extend_from_slice(&code(&s[2..]));
    }
    out
}

/// The mosaic's movie, decoded frame by frame.
pub struct Decoder {
    child: Child,
    out: ChildStdout,
    width: usize,
    height: usize,
    chroma: Chroma,
    planar: Vec<u8>,
}

impl Decoder {
    /// `movie` must be as `layout` says: what the phone's capture stage writes, 4:2:2 10-bit for the four planes,
    /// 4:2:0 for the picture.
    pub fn open(tools: &Tools, movie: &Path, layout: &MosaicLayout) -> Result<Self> {
        let (width, height, chroma) = (
            layout.movie_width,
            layout.movie_height,
            layout.movie_chroma(),
        );
        let (pix_fmt, w, h) = tools.video(movie)?;
        if pix_fmt != chroma.pix_fmt() || (w, h) != (width, height) {
            bail!(
                "{} is {w} × {h} {pix_fmt}, where its mosaic.json says {width} × {height} {}",
                movie.display(),
                chroma.pix_fmt()
            );
        }
        // A mosaic is never turned, whatever its track says: its planes are the sensor's.
        let mut child = Command::new(&tools.ffmpeg)
            .args(["-v", "error", "-nostdin", "-noautorotate", "-i"])
            .arg(movie)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "-pix_fmt",
                chroma.pix_fmt(),
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("running {}", tools.ffmpeg.display()))?;
        let out = child.stdout.take().expect("a piped stdout");
        let frame = chroma.frame_bytes([width, height]);
        Ok(Self {
            child,
            out,
            width: width as usize,
            height: height as usize,
            chroma,
            planar: vec![0; frame],
        })
    }

    /// The next frame, as the kernels read it (`biplanar_from_planar`), into `frame`; false at the movie's end.
    pub fn read(&mut self, frame: &mut Vec<u8>) -> Result<bool> {
        let mut got = 0;
        while got < self.planar.len() {
            match self.out.read(&mut self.planar[got..])? {
                0 => break,
                n => got += n,
            }
        }
        if got == 0 {
            return Ok(false);
        }
        if got < self.planar.len() {
            bail!(
                "the decoder stopped inside a frame ({got} of {} bytes)",
                self.planar.len()
            );
        }
        biplanar_from_planar(&self.planar, self.width, self.height, self.chroma, frame);
        Ok(true)
    }

    /// Stops the decoder (before its end, if the caller has had enough) and says how it ended.
    pub fn close(mut self, early: bool) -> Result<()> {
        if early {
            // Stopped before its pipe is closed, so that it has nothing to complain of.
            let _ = self.child.kill();
            let _ = self.child.wait();
            return Ok(());
        }
        drop(self.out);
        let status = self.child.wait()?;
        if !status.success() {
            bail!("the decoder ended with {status}");
        }
        Ok(())
    }
}

/// How the developed movie is encoded.
#[derive(Clone, Debug, PartialEq)]
pub enum Codec {
    /// libx265 on the processor: any chroma layout, the slowest.
    X265,
    /// NVIDIA's hardware HEVC: fast; 4:2:0 on most cards.
    Nvenc,
    /// VA-API's hardware HEVC (Intel and AMD) on the render node `device`: 10-bit 4:2:0.
    Vaapi { device: String },
    /// ProRes 422 HQ or 4444 (`prores_ks`), all intra and large.
    ProRes,
    /// AV1 by SVT-AV1 (`libsvtav1`), 10-bit 4:2:0: what the server's own ffmpeg has (an LGPL build with no HEVC
    /// encoder, docs/VIDEO.md, "ffmpeg in the image"), as its clip renders do. For an `.mp4`.
    SvtAv1,
    /// These arguments to ffmpeg instead, as they are: another encoder and its settings.
    Custom(Vec<String>),
}

/// The movie to write.
#[derive(Clone, Debug)]
pub struct Output {
    pub size: [u32; 2],
    pub chroma: Chroma,
    /// The rate, `fps / fps_den` frames a second (`fps_den` 1 for a whole number).
    pub fps: u32,
    pub fps_den: u32,
    /// Degrees clockwise a player turns the picture upright (the take's `rotation`).
    pub rotation: i32,
    pub codec: Codec,
    /// The mean rate, in Mbit/s; or `crf`, a constant quality (x265's scale, lower is better), if given.
    pub mbit: f64,
    pub crf: Option<f64>,
    /// The encoder's own speed setting (x265: `medium`; nvenc: `p5`).
    pub preset: Option<String>,
    /// A movie whose sound is copied beside the picture: the take's mosaic.
    pub sound: Option<PathBuf>,
    /// Whether the picture is HLG BT.2020 and is to be marked so; a mosaic is not a picture and is not.
    pub hlg: bool,
}

/// BT.2020 primaries, HLG, narrow range: what the picture is, said to ffmpeg for its input and its output.
const HLG_TAGS: [&str; 8] = [
    "-color_range",
    "tv",
    "-colorspace",
    "bt2020nc",
    "-color_primaries",
    "bt2020",
    "-color_trc",
    "arib-std-b67",
];

impl Output {
    fn codec_args(&self) -> Result<Vec<String>> {
        let planar = self.chroma.pix_fmt();
        let rate = format!("{}k", (self.mbit * 1000.0).round() as u64);
        let mut a: Vec<String> = Vec::new();
        let mut push = |items: &[&str]| a.extend(items.iter().map(|s| s.to_string()));
        match &self.codec {
            Codec::X265 => {
                push(&["-c:v", "libx265", "-pix_fmt", planar, "-tag:v", "hvc1"]);
                push(&["-preset", self.preset.as_deref().unwrap_or("medium")]);
                let marks = if self.hlg {
                    ":colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited"
                } else {
                    ""
                };
                // A quality of 0 is x265's lossless mode: every code kept.
                let lossless = if self.crf == Some(0.0) {
                    ":lossless=1"
                } else {
                    ""
                };
                push(&["-x265-params", &format!("log-level=error{marks}{lossless}")]);
                match self.crf {
                    Some(crf) if crf > 0.0 => push(&["-crf", &crf.to_string()]),
                    Some(_) => {}
                    None => push(&["-b:v", &rate]),
                }
            }
            Codec::Nvenc => {
                // The card's own layouts: ffmpeg moves each code to the top of its sixteen bits, and changes none.
                let (pix_fmt, profile) = match self.chroma {
                    Chroma::C420 => ("p010le", "main10"),
                    Chroma::C422 => ("p210le", "rext"),
                    Chroma::C444 => ("yuv444p16le", "rext"),
                };
                push(&[
                    "-c:v",
                    "hevc_nvenc",
                    "-pix_fmt",
                    pix_fmt,
                    "-profile:v",
                    profile,
                ]);
                push(&[
                    "-tag:v",
                    "hvc1",
                    "-preset",
                    self.preset.as_deref().unwrap_or("p5"),
                ]);
                match self.crf {
                    Some(crf) => push(&["-rc", "constqp", "-qp", &crf.round().to_string()]),
                    None => push(&["-rc", "vbr", "-b:v", &rate, "-maxrate", &rate]),
                }
            }
            Codec::Vaapi { .. } => {
                if self.chroma != Chroma::C420 {
                    bail!("VA-API's HEVC takes 4:2:0 only: ask for --chroma 420");
                }
                push(&["-vf", "format=p010le,hwupload", "-c:v", "hevc_vaapi"]);
                push(&["-profile:v", "main10", "-tag:v", "hvc1"]);
                match self.crf {
                    Some(crf) => push(&["-rc_mode", "CQP", "-qp", &crf.round().to_string()]),
                    None => push(&["-rc_mode", "VBR", "-b:v", &rate, "-maxrate", &rate]),
                }
            }
            Codec::ProRes => {
                let profile = match self.chroma {
                    Chroma::C420 => bail!("ProRes has no 4:2:0: ask for --chroma 422 or 444"),
                    Chroma::C422 => "3",
                    Chroma::C444 => "4",
                };
                push(&[
                    "-c:v",
                    "prores_ks",
                    "-profile:v",
                    profile,
                    "-pix_fmt",
                    planar,
                ]);
                push(&["-vendor", "apl0"]);
            }
            Codec::SvtAv1 => {
                if self.chroma != Chroma::C420 {
                    bail!("SVT-AV1 takes 4:2:0 only: ask for --chroma 420");
                }
                push(&["-c:v", "libsvtav1", "-pix_fmt", planar]);
                push(&["-preset", self.preset.as_deref().unwrap_or("6")]);
                match self.crf {
                    Some(crf) => push(&["-crf", &crf.round().to_string()]),
                    None => push(&["-b:v", &rate]),
                }
            }
            Codec::Custom(args) => a.extend(args.iter().cloned()),
        }
        Ok(a)
    }
}

/// The developed movie, encoded frame by frame.
pub struct Encoder {
    child: Child,
    stdin: Option<ChildStdin>,
    frame_bytes: usize,
}

impl Encoder {
    pub fn open(tools: &Tools, output: &Output, path: &Path) -> Result<Self> {
        let mut cmd = Command::new(&tools.ffmpeg);
        // SVT-AV1 writes its settings to stderr unless asked for errors only.
        cmd.env("SVT_LOG", "1");
        cmd.args(["-v", "error", "-nostdin", "-y"]);
        if let Codec::Vaapi { device } = &output.codec {
            cmd.arg("-vaapi_device").arg(device);
        }
        cmd.args(["-f", "rawvideo"])
            .args(["-pix_fmt", output.chroma.pix_fmt()])
            .args([
                "-video_size",
                &format!("{}x{}", output.size[0], output.size[1]),
            ])
            .args([
                "-framerate",
                &format!("{}/{}", output.fps, output.fps_den.max(1)),
            ]);
        if output.hlg {
            cmd.args(HLG_TAGS);
        }
        if output.rotation.rem_euclid(360) != 0 {
            // The picture stays as the sensor has it and the track says how to turn it, as the phone's own movies
            // do: ffmpeg would otherwise turn the frames themselves. Its angle is counter-clockwise; the take's is
            // clockwise.
            cmd.args([
                "-noautorotate",
                "-display_rotation",
                &(-output.rotation).to_string(),
            ]);
        }
        cmd.args(["-i", "pipe:0"]);
        if let Some(sound) = &output.sound {
            cmd.arg("-i").arg(sound);
        }
        cmd.args(["-map", "0:v:0"]);
        if let Some(sound) = &output.sound {
            cmd.args(["-map", "1:a:0"]);
            // An MP4 holds AAC as it is; other sound (a QuickTime's PCM) is encoded to AAC by ffmpeg's own encoder.
            let copy = output.codec != Codec::SvtAv1
                || tools.audio_codec(sound).ok().flatten().as_deref() == Some("aac");
            if copy {
                cmd.args(["-c:a", "copy"]);
            } else {
                cmd.args(["-c:a", "aac", "-b:a", "256k"]);
            }
        }
        cmd.args(output.codec_args()?);
        if output.hlg {
            cmd.args(HLG_TAGS);
        }
        cmd.arg(path);
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .with_context(|| format!("running {}", tools.ffmpeg.display()))?;
        let stdin = child.stdin.take();
        Ok(Self {
            child,
            stdin,
            frame_bytes: output.chroma.frame_bytes(output.size),
        })
    }

    /// One frame, in the output's planar layout (`Developer::develop` writes it).
    pub fn write(&mut self, frame: &[u8]) -> Result<()> {
        assert_eq!(frame.len(), self.frame_bytes);
        self.stdin
            .as_mut()
            .expect("the encoder is open")
            .write_all(frame)
            .context("the encoder stopped taking frames (its own message is above)")
    }

    /// Ends the movie and waits for the encoder.
    pub fn finish(mut self) -> Result<()> {
        drop(self.stdin.take());
        let status = self.child.wait()?;
        if !status.success() {
            bail!("the encoder ended with {status} (its own message is above)");
        }
        Ok(())
    }

    /// Stops the encoder without finishing the movie.
    pub fn abandon(mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_layouts_hold_the_same_codes() {
        // 4 × 2: eight luma codes, then two rows of two (Cb, Cr) pairs, each in the top ten bits.
        let codes: Vec<u16> = (0..16).map(|i| 64 + 50 * i).collect();
        let biplanar: Vec<u8> = codes.iter().flat_map(|c| (c << 6).to_le_bytes()).collect();
        let planar = planar_from_biplanar(&biplanar, 4, 2, Chroma::C422);
        let read: Vec<u16> = planar
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(read[..8], codes[..8]);
        // Cb's plane, then Cr's.
        assert_eq!(read[8..12], [codes[8], codes[10], codes[12], codes[14]]);
        assert_eq!(read[12..], [codes[9], codes[11], codes[13], codes[15]]);
        let mut back = Vec::new();
        biplanar_from_planar(&planar, 4, 2, Chroma::C422, &mut back);
        assert_eq!(back, biplanar);
    }

    #[test]
    fn prores_has_no_420() {
        let output = Output {
            size: [64, 64],
            chroma: Chroma::C420,
            fps: 30,
            fps_den: 1,
            rotation: 0,
            codec: Codec::ProRes,
            mbit: 1.0,
            crf: None,
            preset: None,
            sound: None,
            hlg: true,
        };
        assert!(output.codec_args().is_err());
    }
}
