// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality-capture`: the recorder's takes developed on a Linux machine (tonality-nle's docs/CAPTURE.md, "On a Linux machine").

use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;
use tonality_capture::develop::{Chroma, Developer, Mosaic, Size};
use tonality_capture::ffmpeg::{Codec, Decoder, Tools};
use tonality_capture::movie::{self, Options};
use tonality_capture::synth::{self, Rate, Scene};
use tonality_capture::take::{self, MosaicFrame, MosaicLayout, Take};
use tonality_capture::{analysis, gpu, grey};

const USAGE: &str = "\
tonality-capture: the open-gate recorder's takes, developed on this machine's GPU.

  tonality-capture develop <take or folder of takes>... [options]
      Each take's mosaic.mov → developed-<size>.mov beside it.
      --size full | half | half-highlights | grey | combined
                           full: every sensel a pixel, demosaiced (4216 × 3016 from the open gate).
                           half: one pixel a 2 × 2 block, no demosaic (2112 × 1512). half-highlights:
                           half, after the hot-pixel test and the highlight reconstruction. grey: every
                           sensel a pixel of grey, times its colour's correction (grey.json beside the
                           take, estimated if missing), 4224 × 3024. combined: the grey given the half
                           size's colour. Default full.
      --unaligned          half, grey and combined: leave the half size's red and blue where the sensor
                           has them (half a sensel off)
      --global             grey and combined: correct each sensel by the take's corrections alone; by
                           default the colour where it lies corrects it as well, so that a patch of
                           colour reads as grey
      --chroma 420|422|444 the movie's chroma layout. Default 420.
      --codec x265|nvenc|prores|av1           Default x265 (any machine); nvenc is NVIDIA's hardware;
                           av1 (SVT-AV1, 4:2:0, into an .mp4) is what the server's own ffmpeg has.
      --mbit N             mean rate in Mbit/s. Default 0.12 bit a pixel at 30 frames a second.
      --crf N              constant quality instead of a rate (x265: 0 is lossless, 18 very good)
      --preset NAME        the encoder's speed setting (x265: medium; nvenc: p5)
      --encoder \"ARGS\"     these ffmpeg arguments instead of --codec, as they are
      --exposure STOPS     on top of the camera's gain
      --skip N --frames N  part of the take only (the sound is then left out)
      --out FILE           one take only: where the movie goes
      --no-sound  --force (write again a movie already there)

  tonality-capture prores-raw <movie> --out FILE [--codec ...] [--crf N] [--mbit N] [--exposure STOPS]
                           [--frames N] [--no-sound] [--force]
      A ProRes RAW movie developed as a take's full size, its frames from the decoder program
      (TONALITY_PRORES_RAW, or tonality-prores-raw on the path; not part of this repository).

  tonality-capture info <take>...                 what a take holds, and its size a minute
  tonality-capture frames <take> [--every N] [--skip N] [--frames N] [--out DIR]
      Frames of the mosaic as numbers: DIR/frameNNNNN.npy, 16-bit sensels of the whole sensor (NumPy),
      16 times the camera's values, and frames.json describing them. Default DIR: <take>/frames.
  tonality-capture maps <take> [--every N] [--frames N] [--out DIR] [--unaligned] [--global]
      The grey map and the colour beside it, for a program to measure: DIR/grey/frameNNNNN.png (16-bit
      grey, the sensor's size), DIR/colour/frameNNNNN.png (16-bit camera RGB, half the size) and
      maps.json describing them. The corrections are the take's grey.json, estimated and written there
      if missing. Default DIR: the take.
  tonality-capture ref <take> [--out DIR] [--no-compare]
      The take's reference frames (ref/frameNNNNN.bin, as the camera gave them) as .npy in the camera's own
      values, and what the recording lost: each compared with its frame of the mosaic (ref-compare.json).
  tonality-capture bench [--size ...] [--chroma ...] [--sensor WxH] [--frames N]
      The develop alone on a drawn frame, with no ffmpeg: milliseconds a frame on this GPU.
  tonality-capture synth <folder> [--sensor WxH] [--frames N] [--fps N] [--mbit N] [--differences | --picture] [--ref N]
      Writes a drawn take, to try the tool before a real take reaches this machine.
  tonality-capture gpus                           the GPUs this machine offers

  Everywhere: --gpu NAME (part of a name from `gpus`, or `software`), --ffmpeg PATH (or TONALITY_FFMPEG).
";

/// Options that take a value; every other `--name` is a switch.
const VALUED: &[&str] = &[
    "size", "chroma", "codec", "mbit", "crf", "preset", "encoder", "exposure", "skip", "frames",
    "out", "gpu", "ffmpeg", "every", "sensor", "fps", "ref",
];
const SWITCHES: &[&str] = &[
    "unaligned",
    "global",
    "no-sound",
    "force",
    "no-compare",
    "differences",
    "picture",
    "help",
];

struct Args {
    paths: Vec<PathBuf>,
    values: HashMap<String, String>,
    switches: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Self> {
        let mut out = Args {
            paths: Vec::new(),
            values: HashMap::new(),
            switches: Vec::new(),
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let Some(name) = a.strip_prefix("--") else {
                out.paths.push(PathBuf::from(a));
                continue;
            };
            let (name, inline) = match name.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (name, None),
            };
            if VALUED.contains(&name) {
                let value = match inline {
                    Some(v) => v,
                    None => it
                        .next()
                        .with_context(|| format!("--{name} needs a value"))?
                        .clone(),
                };
                out.values.insert(name.to_string(), value);
            } else if SWITCHES.contains(&name) {
                out.switches.push(name.to_string());
            } else {
                bail!(
                    "--{name} is not an option of tonality-capture (see tonality-capture --help)"
                );
            }
        }
        Ok(out)
    }

    fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>> {
        self.text(name)
            .map(|v| {
                v.parse()
                    .map_err(|_| anyhow::anyhow!("--{name} {v}: not a number it can take"))
            })
            .transpose()
    }

    fn size(&self) -> Result<Size> {
        let (aligned, local) = (!self.has("unaligned"), !self.has("global"));
        Ok(match self.text("size").unwrap_or("full") {
            "full" => Size::Full,
            "half" => Size::Half {
                highlights: false,
                aligned,
            },
            "half-highlights" => Size::Half {
                highlights: true,
                aligned,
            },
            "grey" => Size::Grey {
                colour: false,
                local,
                aligned,
            },
            "combined" => Size::Grey {
                colour: true,
                local,
                aligned,
            },
            other => bail!("--size {other}: full, half, half-highlights, grey or combined"),
        })
    }

    fn chroma(&self) -> Result<Chroma> {
        Ok(match self.text("chroma").unwrap_or("420") {
            "420" => Chroma::C420,
            "422" => Chroma::C422,
            "444" => Chroma::C444,
            other => bail!("--chroma {other}: 420, 422 or 444"),
        })
    }

    fn sensor(&self) -> Result<[u32; 2]> {
        let text = self.text("sensor").unwrap_or("4224x3024");
        let parsed = text
            .split_once(['x', 'X', '×'])
            .and_then(|(w, h)| Some([w.trim().parse().ok()?, h.trim().parse().ok()?]));
        let size: [u32; 2] = parsed.with_context(|| format!("--sensor {text}: as 4224x3024"))?;
        if !size[0].is_multiple_of(8) || !size[1].is_multiple_of(4) || size[0] < 64 || size[1] < 64
        {
            bail!("--sensor {text}: a width in eights and a height in fours, 64 at least");
        }
        Ok(size)
    }

    fn one_take(&self) -> Result<&Path> {
        match self.paths.as_slice() {
            [one] => Ok(one),
            _ => bail!("one take's folder is wanted"),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("tonality-capture: {e:#}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        print!("{USAGE}");
        return Ok(());
    };
    let a = Args::parse(rest)?;
    if a.has("help") || command == "--help" || command == "help" || command == "-h" {
        print!("{USAGE}");
        return Ok(());
    }
    match command.as_str() {
        "develop" => develop(&a),
        "prores-raw" => prores_raw(&a),
        "info" => info(&a),
        "frames" => frames(&a),
        "maps" => maps(&a),
        "ref" => reference(&a),
        "bench" => bench(&a),
        "synth" => synthetic(&a),
        "gpus" => {
            for adapter in gpu::adapters() {
                let i = adapter.get_info();
                println!("{}  ({:?}, {:?})", i.name, i.device_type, i.backend);
            }
            Ok(())
        }
        other => {
            bail!("{other} is not a command of tonality-capture (see tonality-capture --help)")
        }
    }
}

fn open_gpu(a: &Args) -> Result<tonality_engine::Gpu> {
    let wanted = a
        .text("gpu")
        .map(str::to_string)
        .or_else(|| std::env::var("TONALITY_CAPTURE_GPU").ok());
    let gpu = gpu::open(wanted.as_deref())?;
    eprintln!(
        "GPU: {} ({:?})",
        gpu.adapter_info.name, gpu.adapter_info.device_type
    );
    Ok(gpu)
}

fn progress(done: u64, total: u64) {
    if total > 0 {
        eprint!("\r  frame {done} of {total}   ");
    } else {
        eprint!("\r  frame {done}   ");
    }
    let _ = std::io::stderr().flush();
}

/// What a develop did, said on standard error.
fn tell(r: &movie::Report) {
    eprintln!(
        "\r  {} frames ({} filled) → {} × {} {} in {:.1} s: {:.1} frames a second",
        r.frames, r.filled, r.width, r.height, r.pix_fmt, r.seconds, r.frames_per_second
    );
    eprintln!(
        "  GPU {:.1} ms a frame; waited {:.1} s for the decoder, {:.1} s for the encoder",
        r.gpu_ms, r.waited_for_decoder, r.waited_for_encoder
    );
    eprintln!(
        "  {}: {:.1} MB, {:.1} Mbit/s",
        r.movie,
        r.bytes as f64 / 1e6,
        r.mbit_per_second
    );
}

fn codec_of(a: &Args) -> Result<Codec> {
    Ok(
        match (a.text("encoder"), a.text("codec").unwrap_or("x265")) {
            (Some(args), _) => Codec::Custom(args.split_whitespace().map(str::to_string).collect()),
            (None, "x265") => Codec::X265,
            (None, "nvenc") => Codec::Nvenc,
            (None, "prores") => Codec::ProRes,
            (None, "av1") => Codec::SvtAv1,
            (None, other) => bail!("--codec {other}: x265, nvenc, prores or av1"),
        },
    )
}

fn prores_raw(a: &Args) -> Result<()> {
    use tonality_capture::prores::{self, Program};
    let [movie] = a.paths.as_slice() else {
        bail!("prores-raw: one movie is wanted");
    };
    let out = a
        .text("out")
        .map(PathBuf::from)
        .context("prores-raw: --out FILE is wanted (the movie's folder may be read only)")?;
    let program = Program::find().context(
        "no ProRes RAW decoder: set TONALITY_PRORES_RAW, or put tonality-prores-raw on the path",
    )?;
    let options = Options {
        chroma: a.chroma()?,
        codec: codec_of(a)?,
        mbit: a.number("mbit")?,
        crf: a.number("crf")?,
        preset: a.text("preset").map(str::to_string),
        exposure: a.number("exposure")?.unwrap_or(0.0),
        frames: a.number("frames")?,
        sound: !a.has("no-sound"),
        force: a.has("force"),
        progress: Some(movie::Progress::new(progress)),
        ..Options::default()
    };
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    eprintln!("{}", movie.display());
    let r = prores::develop_movie(&gpu, &tools, &program, movie, &out, &options)?;
    if r.skipped {
        eprintln!("  {} is already there (--force writes it again)", r.movie);
    } else {
        tell(&r);
    }
    Ok(())
}

fn develop(a: &Args) -> Result<()> {
    if a.paths.is_empty() {
        bail!("develop: a take's folder, or a folder of takes, is wanted");
    }
    let mut takes = Vec::new();
    for p in &a.paths {
        let found = Take::find(p);
        if found.is_empty() {
            bail!(
                "{}: no take there (a folder with mosaic.mov and mosaic.json)",
                p.display()
            );
        }
        takes.extend(found);
    }
    let out = a.text("out").map(PathBuf::from);
    if out.is_some() && takes.len() != 1 {
        bail!(
            "--out is for one take, and {} were found: leave it out and each movie goes in its take's folder",
            takes.len()
        );
    }
    let codec = codec_of(a)?;
    let options = Options {
        size: a.size()?,
        chroma: a.chroma()?,
        codec,
        mbit: a.number("mbit")?,
        crf: a.number("crf")?,
        preset: a.text("preset").map(str::to_string),
        exposure: a.number("exposure")?.unwrap_or(0.0),
        skip: a.number("skip")?.unwrap_or(0),
        frames: a.number("frames")?,
        sound: !a.has("no-sound"),
        out,
        force: a.has("force"),
        progress: Some(movie::Progress::new(progress)),
    };
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    let mut failed = 0;
    for folder in &takes {
        eprintln!("{}", folder.display());
        match movie::develop_take(&gpu, &tools, folder, &options) {
            Ok(r) if r.skipped => {
                eprintln!("  {} is already there (--force writes it again)", r.movie)
            }
            Ok(r) => tell(&r),
            Err(e) => {
                failed += 1;
                eprintln!("\r  failed: {e:#}");
            }
        }
    }
    if failed > 0 {
        bail!("{failed} of {} takes failed", takes.len());
    }
    Ok(())
}

/// The files of a take a workstation develops from and measures with (tonality-nle's docs/CAPTURE.md, "A take folder").
const CARRIED: [&str; 10] = [
    "mosaic.mov",
    "mosaic.json",
    "mosaic-frames.jsonl",
    "motion.csv",
    "frames.csv",
    "depth.bin",
    "depth.jsonl",
    "depth.json",
    "stats.json",
    "settings.json",
];

fn info(a: &Args) -> Result<()> {
    if a.paths.is_empty() {
        bail!("info: a take's folder is wanted");
    }
    let tools = Tools::find(a.text("ffmpeg")).ok();
    for p in &a.paths {
        let found = Take::find(p);
        if found.is_empty() {
            bail!("{}: no take there", p.display());
        }
        for folder in found {
            let take = Take::open(&folder)?;
            let l = &take.layout;
            println!("{}", folder.display());
            println!(
                "  sensor {} × {}, black {} white {}, {} frames a second, turned {}°",
                l.sensor_width, l.sensor_height, l.black, l.white, l.fps, l.rotation
            );
            println!(
                "  mosaic version {}: {} × {} {}, chroma plane holds {}, curve from {}",
                l.version,
                l.movie_width,
                l.movie_height,
                l.codec,
                l.chroma.as_deref().unwrap_or("values"),
                l.curve_zero.unwrap_or(0.0)
            );
            let bytes = std::fs::metadata(take.movie())?.len();
            let frames = tools
                .as_ref()
                .and_then(|t| t.frame_times(&take.movie()).ok())
                .map_or(take.frames.len(), |t| t.len());
            let seconds = frames as f64 / f64::from(l.fps.max(1));
            println!(
                "  {frames} frames, {:.1} s, {:.1} MB: {:.0} MB a minute, {:.2} MB a frame, {:.1} Mbit/s",
                seconds,
                bytes as f64 / 1e6,
                bytes as f64 / 1e6 * 60.0 / seconds.max(1e-9),
                bytes as f64 / 1e6 / frames.max(1) as f64,
                bytes as f64 * 8.0 / 1e6 / seconds.max(1e-9),
            );
            println!(
                "  {} lines of gain and matrix; {} reference frames",
                take.frames.len(),
                analysis::references(&folder).len()
            );
            // The depth beside it, if the take has any (tonality-nle's docs/CAPTURE.md, "Depth").
            if let Ok(index) = std::fs::read_to_string(folder.join("depth.jsonl")) {
                let maps = index.lines().filter(|l| !l.trim().is_empty()).count();
                let bytes = std::fs::metadata(folder.join("depth.bin")).map_or(0, |m| m.len());
                println!(
                    "  depth: {maps} maps, {:.1} MB, {:.0} kB a map",
                    bytes as f64 / 1e6,
                    bytes as f64 / 1e3 / maps.max(1) as f64
                );
            }
            // What a workstation needs of the take: the mosaic and what describes it, not what is made from it.
            let carried: u64 = CARRIED
                .iter()
                .filter_map(|name| std::fs::metadata(folder.join(name)).ok())
                .map(|m| m.len())
                .sum();
            println!(
                "  to carry to a workstation: {:.1} MB (the mosaic, its sidecars and any depth)",
                carried as f64 / 1e6
            );
            let full = Developer::size_of(l, Size::Full);
            let half = Developer::size_of(
                l,
                Size::Half {
                    highlights: false,
                    aligned: true,
                },
            );
            println!(
                "  develops to {} × {} (full) or {} × {} (half)",
                full[0], full[1], half[0], half[1]
            );
        }
    }
    Ok(())
}

fn frames(a: &Args) -> Result<()> {
    let folder = a.one_take()?;
    let mut take = Take::open(folder)?;
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    let every: u64 = a.number("every")?.unwrap_or(1).max(1);
    let skip: u64 = a.number("skip")?.unwrap_or(0);
    let limit: Option<u64> = a.number("frames")?;
    let out = a
        .text("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| folder.join("frames"));
    std::fs::create_dir_all(&out)?;
    let l = take.layout.clone();
    let mosaic = Mosaic::new(&gpu, &l)?;
    let times = tools.frame_times(&take.movie()).unwrap_or_default();
    let mut decoder = Decoder::open(&tools, &take.movie(), &l)?;
    let mut planes = Vec::new();
    let (mut n, mut written) = (0u64, 0u64);
    let mut list = Vec::new();
    let mut early = false;
    while decoder.read(&mut planes)? {
        let index = n;
        n += 1;
        if index < skip || !(index - skip).is_multiple_of(every) {
            continue;
        }
        if limit.is_some_and(|m| written >= m) {
            early = true;
            break;
        }
        let t = match (times.get(index as usize), times.first()) {
            (Some(t), Some(first)) => t - first,
            _ => index as f64 / f64::from(l.fps.max(1)),
        };
        let sensels = mosaic.sensels(&planes)?;
        let name = format!("frame{index:05}.npy");
        analysis::write_npy(
            &out.join(&name),
            &sensels,
            l.sensor_width as usize,
            l.sensor_height as usize,
        )?;
        let f = take.nearest(t);
        list.push(serde_json::json!({ "file": name, "n": index, "t": t, "gain": f.gain, "matrix": f.matrix }));
        written += 1;
        progress(written, 0);
    }
    decoder.close(early)?;
    let (black, white) = l.levels();
    let about = serde_json::json!({
        "what": "sensels of the whole sensor decoded from mosaic.mov, row after row, uint16",
        "width": l.sensor_width, "height": l.sensor_height,
        "pattern": "BGGR: blue at even column and even row, red at odd and odd",
        "scale": l.develop_scale, "black": black, "white": white,
        "whiteBalanced": true,
        "matrix": "white-balanced camera RGB to XYZ (D65), row-major",
        "frames": list,
    });
    std::fs::write(out.join("frames.json"), serde_json::to_vec_pretty(&about)?)?;
    eprintln!("\r{written} frames in {}", out.display());
    Ok(())
}

fn maps(a: &Args) -> Result<()> {
    let folder = a.one_take()?;
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    let o = grey::MapOptions {
        out: a.text("out").map(PathBuf::from),
        every: a.number("every")?.unwrap_or(1).max(1),
        limit: a.number("frames")?,
        aligned: !a.has("unaligned"),
        local: !a.has("global"),
        progress: Some(progress),
    };
    let written = grey::write_take(&gpu, &tools, folder, &o)?;
    let c = grey::Corrections::read(folder).unwrap_or_else(grey::Corrections::none);
    eprintln!(
        "\r{written} frames in {}; corrections (blue, greens, red) {:.4} {:.4} {:.4} {:.4} from {} tiles",
        o.out.as_deref().unwrap_or(folder).display(),
        c.gains[0],
        c.gains[1],
        c.gains[2],
        c.gains[3],
        c.tiles_used
    );
    Ok(())
}

fn reference(a: &Args) -> Result<()> {
    let folder = a.one_take()?;
    let refs = analysis::references(folder);
    if refs.is_empty() {
        bail!(
            "{} has no reference frames (ref/frameNNNNN.bin): the recorder keeps them when its setting says so",
            folder.display()
        );
    }
    let out = a
        .text("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| folder.join("ref"));
    std::fs::create_dir_all(&out)?;
    let mut kept = Vec::new();
    for r in &refs {
        let sensels = r.sensels()?;
        analysis::write_npy(
            &out.join(format!("frame{:05}.npy", r.n)),
            &sensels,
            r.width,
            r.height,
        )?;
        kept.push(sensels);
    }
    eprintln!(
        "{} reference frames as .npy in {}",
        refs.len(),
        out.display()
    );
    if a.has("no-compare") {
        return Ok(());
    }

    // What the recording lost: each reference against the frame of the mosaic taken at the same instant.
    let take = Take::open(folder)?;
    let l = take.layout.clone();
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    let mosaic = Mosaic::new(&gpu, &l)?;
    let times = tools.frame_times(&take.movie())?;
    let first = times.first().copied().unwrap_or(0.0);
    let wanted: Vec<usize> = refs
        .iter()
        .map(|r| {
            (0..times.len())
                .min_by(|&i, &j| {
                    (times[i] - first - r.t)
                        .abs()
                        .total_cmp(&(times[j] - first - r.t).abs())
                })
                .unwrap_or(0)
        })
        .collect();
    let last = wanted.iter().copied().max().unwrap_or(0);
    let mut decoder = Decoder::open(&tools, &take.movie(), &l)?;
    let mut planes = Vec::new();
    let mut results = Vec::new();
    let mut index = 0usize;
    while index <= last && decoder.read(&mut planes)? {
        for (k, r) in refs.iter().enumerate() {
            if wanted[k] != index {
                continue;
            }
            if (r.width as u32, r.height as u32) != (l.sensor_width, l.sensor_height) {
                bail!("reference frame {} is not the take's size", r.n);
            }
            let decoded = mosaic.sensels(&planes)?;
            let c = analysis::compare(&kept[k], &decoded, l.develop_scale, r.black, r.white);
            eprintln!(
                "  frame {:5}: error {:.2} sensels RMS ({:.2} in the dark quarter, {:.2} in the bright), PSNR {:.1} dB",
                r.n, c.rms, c.rms_by_level[0], c.rms_by_level[3], c.psnr
            );
            results.push(
                serde_json::json!({ "n": r.n, "t": r.t, "movieFrame": index, "comparison": c }),
            );
        }
        index += 1;
    }
    decoder.close(true)?;
    let bytes = std::fs::metadata(take.movie())?.len();
    let report = serde_json::json!({
        "what": "each reference frame against its frame decoded from mosaic.mov, in the camera's sensel values",
        "movieBytes": bytes,
        "megabytesPerFrame": bytes as f64 / 1e6 / times.len().max(1) as f64,
        "megabitsPerSecond": bytes as f64 * 8.0 / 1e6 * f64::from(l.fps) / times.len().max(1) as f64,
        "frames": results,
    });
    std::fs::write(
        folder.join("ref-compare.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    eprintln!("{}", folder.join("ref-compare.json").display());
    Ok(())
}

fn bench(a: &Args) -> Result<()> {
    let sensor = a.sensor()?;
    let frames: u32 = a.number("frames")?.unwrap_or(30).max(1);
    let gpu = open_gpu(a)?;
    let scene = Scene::new(sensor[0], sensor[1]);
    let layout: MosaicLayout = scene.layout(30, false);
    let mosaic = Mosaic::new(&gpu, &layout)?;
    let planes = mosaic.pack(&take::btp2_pack(&scene.sensels(0), sensor[0] as usize))?;
    let sizes: Vec<Size> = match a.text("size") {
        Some(_) => vec![a.size()?],
        None => vec![
            Size::Full,
            Size::Half {
                highlights: true,
                aligned: true,
            },
            Size::Half {
                highlights: false,
                aligned: true,
            },
            Size::Grey {
                colour: false,
                local: false,
                aligned: true,
            },
            Size::Grey {
                colour: true,
                local: true,
                aligned: true,
            },
        ],
    };
    let frame: MosaicFrame = synth::frame(0.0);
    println!(
        "{} × {} sensels, {frames} frames each, upload and read-back included:",
        sensor[0], sensor[1]
    );
    for size in sizes {
        let developer = Developer::new(&gpu, &layout, size, a.chroma()?)?;
        let mut out = Vec::new();
        // The first frames compile the pipelines and fill the caches.
        for _ in 0..2 {
            developer.develop(&planes, &frame, &mut out)?;
        }
        let started = Instant::now();
        for _ in 0..frames {
            developer.develop(&planes, &frame, &mut out)?;
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
        println!(
            "  {:32} {} × {}: {:6.1} ms a frame, {:5.1} frames a second",
            size.name(),
            developer.output[0],
            developer.output[1],
            ms,
            1000.0 / ms
        );
    }
    Ok(())
}

fn synthetic(a: &Args) -> Result<()> {
    let folder = a.one_take()?;
    let sensor = a.sensor()?;
    let frames: u32 = a.number("frames")?.unwrap_or(30);
    let fps: u32 = a.number("fps")?.unwrap_or(30);
    let rate = match a.number::<f64>("mbit")? {
        Some(m) => Rate::Mbit(m),
        None => Rate::Lossless,
    };
    let tools = Tools::find(a.text("ffmpeg"))?;
    let gpu = open_gpu(a)?;
    let scene = Scene::new(sensor[0], sensor[1]);
    let layout = if a.has("picture") {
        scene.picture_layout(fps)
    } else {
        scene.layout(fps, a.has("differences"))
    };
    synth::write_take(
        &gpu,
        &tools,
        folder,
        &scene,
        &layout,
        frames,
        rate,
        a.number("ref")?.unwrap_or(0),
    )?;
    eprintln!("{frames} frames in {}", folder.display());
    Ok(())
}
