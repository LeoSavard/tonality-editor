// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! One ExifTool process kept open (`-stay_open`), so tens of thousands of photos pay Perl's start-up once per
//! worker rather than three times per photo. A request is its arguments, one per line, then `-execute`; the
//! reply is everything up to `{ready}`. ExifTool is run as a program, as the worker runs it, not linked.
//!
//! Never `-q` here: it silences the `{ready}` that ends a reply, and the reader would wait for ever (found on the
//! first test run). And a watchdog: a request taking longer than `TIMEOUT` has its ExifTool killed, so the read
//! ends, the photo is recorded as failed, and the worker starts another.

use anyhow::{Context, Result, bail};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The embedded JPEGs a RAW may hold, as ExifTool names them; the largest is the camera's rendering.
pub const PREVIEW_TAGS: [&str; 3] = ["JpgFromRaw", "PreviewImage", "OtherImage"];

/// What the camera was set to, by maker: the tags a photo's rendering can depend on. Read with `-G1`, so the
/// maker's own Contrast is told from EXIF's generic one.
pub const SETTING_TAGS: &[&str] = &[
    "Make",
    "Model",
    "ISO",
    "ExposureCompensation",
    "WhiteBalance",
    "ColorSpace#",
    "InteropIndex",
    "ProfileDescription",
    "Contrast",
    "Saturation",
    "Sharpness",
    "Brightness",
    "Hue",
    "Clarity",
    // Nikon
    "PictureControlName",
    "PictureControlBase",
    "PictureControlAdjust",
    "PictureControlQuickAdjust",
    "FilterEffect",
    "ToningEffect",
    "ActiveD-Lighting",
    "VignetteControl",
    "HighISONoiseReduction",
    // Sony
    "CreativeStyle",
    "DynamicRangeOptimizer",
    "PictureEffect",
    // Fujifilm
    "FilmMode",
    "DynamicRange",
    "DynamicRangeSetting",
    "HighlightTone",
    "ShadowTone",
    "ColorChromeEffect",
    "GrainEffect",
    // Canon, Panasonic
    "PictureStyle",
    "PhotoStyle",
];

/// The longest one request may take before its ExifTool is killed.
pub const TIMEOUT: Duration = Duration::from_secs(120);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct ExifTool {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    /// When the request in flight began (ms since the epoch); 0 when none is.
    busy: Arc<AtomicU64>,
    closed: Arc<AtomicBool>,
}

impl ExifTool {
    pub fn start() -> Result<Self> {
        let mut child = Command::new("exiftool")
            .args(["-stay_open", "True", "-@", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("starting exiftool — is it installed?")?;
        let stdin = child.stdin.take().context("exiftool stdin")?;
        let stdout = BufReader::new(child.stdout.take().context("exiftool stdout")?);
        let (busy, closed) = (
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicBool::new(false)),
        );
        // The watchdog: a request past `TIMEOUT` has its ExifTool killed, which ends the read below.
        let (b, c, pid) = (busy.clone(), closed.clone(), child.id());
        std::thread::spawn(move || {
            while !c.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
                let since = b.load(Ordering::Relaxed);
                if since != 0 && now_ms().saturating_sub(since) > TIMEOUT.as_millis() as u64 {
                    eprintln!(
                        "exiftool {pid}: a request took over {} s; stopping it",
                        TIMEOUT.as_secs()
                    );
                    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
                    return;
                }
            }
        });
        Ok(Self {
            child,
            stdin,
            stdout,
            busy,
            closed,
        })
    }

    /// Run one command; its text output (ExifTool's own messages included).
    fn run(&mut self, args: &[String]) -> Result<String> {
        for a in args {
            if a.contains('\n') {
                bail!("an argument with a newline can't go to exiftool: {a:?}");
            }
            writeln!(self.stdin, "{a}")?;
        }
        writeln!(self.stdin, "-execute")?;
        self.stdin.flush()?;
        self.busy.store(now_ms(), Ordering::Relaxed);
        let mut out = String::new();
        let result = loop {
            let mut line = String::new();
            match self.stdout.read_line(&mut line) {
                Ok(0) => {
                    break Err(anyhow::anyhow!(
                        "exiftool stopped (or was stopped after {} s)",
                        TIMEOUT.as_secs()
                    ));
                }
                Err(e) => break Err(e.into()),
                Ok(_) => {}
            }
            if line.trim_end() == "{ready}" {
                break Ok(out);
            }
            out.push_str(&line);
        };
        self.busy.store(0, Ordering::Relaxed);
        result
    }

    /// The camera settings of `path`, as ExifTool's JSON object (keys `Group:Tag`).
    pub fn settings(&mut self, path: &Path) -> Result<serde_json::Map<String, serde_json::Value>> {
        let mut args: Vec<String> = vec!["-j".into(), "-G1".into()];
        args.extend(SETTING_TAGS.iter().map(|t| format!("-{t}")));
        args.push(path.display().to_string());
        let text = self.run(&args)?;
        // Any message ExifTool printed comes before the JSON.
        let text = text.find('[').map(|i| &text[i..]).unwrap_or(&text);
        let json: serde_json::Value = serde_json::from_str(text)
            .with_context(|| format!("exiftool JSON for {}", path.display()))?;
        json.as_array()
            .and_then(|a| a.first())
            .and_then(|o| o.as_object())
            .cloned()
            .context("exiftool returned no object")
    }

    /// The space the camera's JPEG is in, read exactly as Tonalité reads it (`tonality_raw::decoded::exif`):
    /// the same ungrouped, numeric tags, so ExifTool chooses among duplicates as it does for Tonalité. (A Nikon
    /// may say Adobe RGB only in its maker note; asking EXIF's group alone read it as sRGB.)
    pub fn space(&mut self, path: &Path) -> Result<tonality_color::camera::SourceSpace> {
        let args: Vec<String> = [
            "-j",
            "-n",
            "-ColorSpace",
            "-InteropIndex",
            "-ProfileDescription",
        ]
        .iter()
        .map(|s| s.to_string())
        .chain([path.display().to_string()])
        .collect();
        let text = self.run(&args)?;
        let text = text.find('[').map(|i| &text[i..]).unwrap_or(&text);
        let json: serde_json::Value =
            serde_json::from_str(text).context("exiftool JSON for the colour space")?;
        let tags = json
            .as_array()
            .and_then(|a| a.first())
            .context("exiftool returned no object")?;
        let text = |k: &str| {
            tags.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let cs = tags
            .get("ColorSpace")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as u32;
        Ok(tonality_color::camera::SourceSpace::from_tags(
            &text("ProfileDescription"),
            cs,
            &text("InteropIndex"),
        ))
    }

    /// The lens tags of `path`, as `tonality_raw::read_extras` reads them (ungrouped), for the file's own lens
    /// correction or lensfun's.
    pub fn lens_tags(&mut self, path: &Path) -> Result<serde_json::Value> {
        let mut args: Vec<String> = vec!["-j".into()];
        args.extend(tonality_raw::lens::TAGS.iter().map(|t| t.to_string()));
        args.push(path.display().to_string());
        let text = self.run(&args)?;
        let text = text.find('[').map(|i| &text[i..]).unwrap_or(&text);
        let json: serde_json::Value =
            serde_json::from_str(text).context("exiftool JSON for the lens")?;
        json.get(0).cloned().context("exiftool returned no object")
    }

    /// Every tag of `path` ExifTool reads, by group (`-G1 -a -u`), binary values base64 (`-b`) so rendering
    /// tables (Nikon's `ContrastCurve`, a DNG's profile) come whole; the embedded images are left out here, and
    /// anything else too long is dropped by `record::trim_tags`.
    pub fn everything(&mut self, path: &Path) -> Result<serde_json::Value> {
        let mut args: Vec<String> = ["-j", "-G1", "-a", "-u", "-b"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        for t in [
            "PreviewImage",
            "JpgFromRaw",
            "OtherImage",
            "ThumbnailImage",
            "PreviewTIFF",
            "ThumbnailTIFF",
            "OriginalRawFileData",
        ] {
            args.push("-x".into());
            args.push(t.into());
        }
        args.push(path.display().to_string());
        let text = self.run(&args)?;
        let text = text.find('[').map(|i| &text[i..]).unwrap_or(&text);
        let json: serde_json::Value =
            serde_json::from_str(text).context("exiftool JSON for every tag")?;
        let mut tags = json
            .get(0)
            .cloned()
            .context("exiftool returned no object")?;
        crate::record::trim_tags(&mut tags);
        Ok(tags)
    }

    /// The largest embedded JPEG of `path`, written by ExifTool into `dir` and read back; none when the file has
    /// none. The files are removed after.
    pub fn largest_preview(&mut self, path: &Path, dir: &Path) -> Result<Option<Vec<u8>>> {
        std::fs::create_dir_all(dir)?;
        let stem = format!("p{}", std::process::id());
        let pattern = dir.join(format!("{stem}.%t.jpg"));
        let mut args: Vec<String> = vec!["-b".into()];
        args.extend(PREVIEW_TAGS.iter().map(|t| format!("-{t}")));
        args.push("-W!".into());
        args.push(pattern.display().to_string());
        args.push(path.display().to_string());
        self.run(&args)?;
        let mut best: Option<Vec<u8>> = None;
        for tag in PREVIEW_TAGS {
            let f: PathBuf = dir.join(format!("{stem}.{tag}.jpg"));
            if let Ok(bytes) = std::fs::read(&f) {
                let _ = std::fs::remove_file(&f);
                if bytes.starts_with(&[0xFF, 0xD8])
                    && best.as_ref().is_none_or(|b| bytes.len() > b.len())
                {
                    best = Some(bytes);
                }
            }
        }
        Ok(best)
    }
}

impl Drop for ExifTool {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        let _ = writeln!(self.stdin, "-stay_open\nFalse");
        let _ = self.stdin.flush();
        let _ = self.child.wait();
    }
}

/// The text of a setting, whichever group wrote it: the maker's own group first.
pub fn setting(tags: &serde_json::Map<String, serde_json::Value>, name: &str) -> Option<String> {
    let mut found: Option<(bool, String)> = None;
    for (k, v) in tags {
        let (group, tag) = k.split_once(':').unwrap_or(("", k));
        if tag != name {
            continue;
        }
        let maker = !matches!(
            group,
            "IFD0" | "ExifIFD" | "InteropIFD" | "Composite" | "File" | "System"
        );
        let text = match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if found
            .as_ref()
            .is_none_or(|(was_maker, _)| maker && !was_maker)
        {
            found = Some((maker, text));
        }
    }
    found.map(|(_, t)| t)
}
