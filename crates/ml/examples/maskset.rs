// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Times a full mask set the way the worker makes one (crates/worker/src/ml.rs and model_masks.rs): one fresh
//! `tonality-ml serve` with one end of a socket pair as its stdin, then subject, parts, depth and faces in turn on
//! one picture. The clock starts before the process does, so the cold set pays for the GPU device, the weights and
//! the kernels; a second set in the same process is the warm one.
//!
//! One process is run first and not counted: a program's first start on a cache compiles its kernels (they are kept
//! per build of the program), and its second is what every later one is like. Its time is shown as `first`.
//!
//!     cargo run --release -p tonality-ml --example maskset -- --models weights --cache cache [--runs 5] photo.png
//!
//! `tools/coldstart.sh` starts one process per task instead: each task's cost alone, device included every time.

use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

/// The worker's requests for one photo, in its order, each with the long edge it asks for.
const SET: [(&str, u32); 4] = [
    ("subject", 1024),
    ("parts", 512),
    ("depth", 518),
    ("faces", 1024),
];

#[derive(Parser)]
#[command(about = "Times full mask sets, each from a fresh tonality-ml")]
struct Cli {
    /// The `tonality-ml` to time (default: the one built beside this example).
    #[arg(long)]
    program: Option<PathBuf>,
    #[arg(long, default_value = "/usr/share/tonality/models")]
    models: PathBuf,
    #[arg(long)]
    cache: Option<PathBuf>,
    /// Fresh processes to time.
    #[arg(long, default_value_t = 3)]
    runs: usize,
    /// Seconds to wait between a process's two sets: the second is then the set after a pause, not a set straight
    /// after another.
    #[arg(long, default_value_t = 0)]
    pause: u64,
    /// Passed on to `serve`: seconds without a request before it gives back the GPU memory it keeps.
    #[arg(long)]
    rest_after: Option<u64>,
    /// Passed on to `serve`: the most GPU memory the models may take, in GB.
    #[arg(long)]
    gpu_memory: Option<f64>,
    /// A PNG or JPEG.
    photo: PathBuf,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let program = match &cli.program {
        Some(p) => p.clone(),
        // target/release/examples/maskset → target/release/tonality-ml
        None => std::env::current_exe()?
            .parent()
            .and_then(Path::parent)
            .context("no folder above this example")?
            .join("tonality-ml"),
    };
    ensure!(
        program.is_file(),
        "{} is missing: build it, or give --program",
        program.display()
    );
    let (width, height, rgb) = decode(&cli.photo)?;
    let ([c, w], made_by) = one(&cli, &program, (width, height, &rgb))?;
    println!("first, not counted: cold {}; warm {}", line(&c), line(&w));
    // Which models answer depends on the room the GPU has: said once, as the first process had it.
    println!("made by: {}", made_by.join(", "));
    let (mut cold, mut warm) = (Vec::new(), Vec::new());
    for run in 1..=cli.runs {
        let ([c, w], _) = one(&cli, &program, (width, height, &rgb))?;
        println!("run {run}: cold {}; warm {}", line(&c), line(&w));
        cold.push(c);
        warm.push(w);
    }
    let totals = |sets: &[Vec<f64>]| -> Vec<f64> { sets.iter().map(|s| s.iter().sum()).collect() };
    println!(
        "{} runs: cold set {:.0} ms, warm set {:.0} ms",
        cli.runs,
        summarize(&totals(&cold)),
        summarize(&totals(&warm))
    );
    for (i, (task, _)) in SET.iter().enumerate() {
        let of = |sets: &[Vec<f64>]| summarize(&sets.iter().map(|s| s[i]).collect::<Vec<_>>());
        println!(
            "  {task}: cold {:.0} ms, warm {:.0} ms",
            of(&cold),
            of(&warm)
        );
    }
    Ok(())
}

/// The one number reported for a measurement repeated over several fresh processes, in milliseconds: the median.
/// It is what a person usually waits, and a run disturbed by something else on the GPU doesn't move it (the mean
/// would follow it; the minimum would hide what is usual). NaN when there is nothing to summarize.
fn summarize(samples_ms: &[f64]) -> f64 {
    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => sorted[n / 2],
        n => (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0,
    }
}

fn line(set: &[f64]) -> String {
    let tasks: Vec<String> = SET
        .iter()
        .zip(set)
        .map(|((task, _), ms)| format!("{task} {ms:.0}"))
        .collect();
    format!("{:.0} ms ({})", set.iter().sum::<f64>(), tasks.join(", "))
}

/// One process: a cold set, then a warm one; milliseconds per task, and the models that made each mask of the
/// warm set. The first task's time includes starting the process.
fn one(
    cli: &Cli,
    program: &Path,
    (width, height, rgb): (u32, u32, &[u8]),
) -> Result<([Vec<f64>; 2], Vec<String>)> {
    let (mut ours, theirs) = UnixStream::pair()?;
    let mut clock = Instant::now();
    let mut command = Command::new(program);
    command.arg("serve").arg("--models").arg(&cli.models);
    if let Some(cache) = &cli.cache {
        command.arg("--cache").arg(cache);
    }
    if let Some(seconds) = cli.rest_after {
        command.arg("--rest-after").arg(seconds.to_string());
    }
    if let Some(gb) = cli.gpu_memory {
        command.arg("--gpu-memory").arg(gb.to_string());
    }
    let mut child = command
        .stdin(Stdio::from(OwnedFd::from(theirs)))
        .spawn()
        .with_context(|| format!("starting {}", program.display()))?;
    let mut sets = [Vec::new(), Vec::new()];
    let mut made_by = Vec::new();
    for (n, set) in sets.iter_mut().enumerate() {
        if n > 0 && cli.pause > 0 {
            std::thread::sleep(std::time::Duration::from_secs(cli.pause));
            clock = Instant::now();
        }
        for (task, long_edge) in SET {
            let header = serde_json::json!({ "task": task, "width": width, "height": height, "longEdge": long_edge });
            let by = exchange(&mut ours, &header, rgb).context(task)?;
            if let (1, Some(by)) = (n, by) {
                made_by.push(format!("{task} {by}"));
            }
            set.push(clock.elapsed().as_secs_f64() * 1e3);
            clock = Instant::now();
        }
    }
    // Its stdin closing is how it is told to exit.
    drop(ours);
    ensure!(child.wait()?.success(), "tonality-ml failed");
    Ok((sets, made_by))
}

/// One framed request and its reply (the format is in src/main.rs); the reply's pixels are read and dropped. The
/// models the reply credits, when it does.
fn exchange(
    socket: &mut UnixStream,
    header: &serde_json::Value,
    pixels: &[u8],
) -> Result<Option<String>> {
    let header = serde_json::to_vec(header)?;
    socket.write_all(&(header.len() as u32).to_le_bytes())?;
    socket.write_all(&header)?;
    socket.write_all(pixels)?;
    let mut len = [0u8; 4];
    socket.read_exact(&mut len)?;
    let mut reply = vec![0u8; u32::from_le_bytes(len) as usize];
    socket.read_exact(&mut reply)?;
    let reply: serde_json::Value = serde_json::from_slice(&reply)?;
    ensure!(reply["ok"] == true, "{reply}");
    let size: u64 = ["width", "height", "channels"]
        .iter()
        .map(|k| reply[k].as_u64().unwrap_or(0))
        .product();
    std::io::copy(&mut Read::take(&mut *socket, size), &mut std::io::sink())?;
    Ok(reply["madeBy"].as_str().map(str::to_string))
}

/// A PNG or JPEG as 8-bit RGB (as `tonality-ml run` reads one).
fn decode(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let grey_or_rgb = |pixels: &[u8], channels: usize| -> Vec<u8> {
        pixels
            .chunks_exact(channels)
            .flat_map(|p| {
                if channels < 3 {
                    [p[0]; 3]
                } else {
                    [p[0], p[1], p[2]]
                }
            })
            .collect()
    };
    if bytes.starts_with(b"\x89PNG") {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0; reader.output_buffer_size().context("PNG too large")?];
        let info = reader.next_frame(&mut buf)?;
        let rgb = grey_or_rgb(&buf[..info.buffer_size()], info.color_type.samples());
        return Ok((info.width, info.height, rgb));
    }
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    let pixels = decoder.decode().context("decoding the JPEG")?;
    let info = decoder.info().context("JPEG has no frame header")?;
    let channels = decoder
        .output_colorspace()
        .map(|c| c.num_components())
        .unwrap_or(3);
    let (w, h) = (info.width as usize, info.height as usize);
    ensure!(pixels.len() == w * h * channels, "unexpected JPEG layout");
    Ok((w as u32, h as u32, grey_or_rgb(&pixels, channels)))
}
