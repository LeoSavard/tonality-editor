// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! How far the same proxy drifts from one GPU to another, and what it costs (docs/PEER.md, S-71; docs/DESIGN.md,
//! "Explicit bilinear in the proxy's resample").
//!
//! `tonality-dev proxy-drift dump <raw | synthetic:WxH> <dir> [edge…]` decodes the file (or a synthetic RGGB mosaic
//! of that size) on this machine's GPU and writes, under `<dir>`: the full-size demosaic (`<tag>-full.f16`), its
//! proxy at each long edge (`<tag>-proxy-<edge>.f16`; 2560 and 768 by default, the editor's and the preview's), and
//! `<tag>.json`, the adapter and the sizes. It also times, several runs each, median: the whole proxy build (demosaic
//! and downsample), the downsample chain alone (the 2× halvings and the final resample) and the final resample
//! alone. Run it under two adapters (`TONALITY_GPU=none` for lavapipe) into two directories, then
//! `tonality-dev proxy-drift compare <dirA> <dirB>` prints, for each picture both hold: the values differing (as
//! half floats), the largest difference, and ΔE2000 over the pixels (mean, 99th percentile, largest), the
//! camera-native RGB read as linear Rec. 2020 for want of a camera matrix, by the parity gate's measure (`tonality_color::parity`). A drift in the proxy that the full-size picture
//! doesn't show is the downsample chain's.

use anyhow::{Context, Result, bail};
use std::path::Path;
use std::time::Instant;
use tonality_engine::{Gpu, Ingest, MosaicInput, RgbaF32};

/// How many runs each timing is the median of.
const RUNS: usize = 7;

pub fn dump(source: &str, dir: &Path, edges: &[u32]) -> Result<()> {
    let edges: Vec<u32> = if edges.is_empty() {
        vec![2560, 768]
    } else {
        edges.to_vec()
    };
    std::fs::create_dir_all(dir)?;
    let (tag, m) = source_of(source)?;
    let gpu = Gpu::new_headless()?;
    let ing = Ingest::new(&gpu)?;
    let adapter = format!(
        "{} ({:?}{})",
        gpu.adapter_info.name,
        gpu.adapter_info.backend,
        if gpu.adapter_info.device_type == wgpu::DeviceType::Cpu {
            ", software"
        } else {
            ""
        }
    );
    println!("{tag}: {}×{} mosaic on {adapter}", m.width, m.height);
    let input = MosaicInput {
        width: m.width,
        height: m.height,
        data: &m.data,
        black: m.black,
        white: m.white,
        pattern: m.pattern,
        period: m.period,
        crop: m.crop,
    };
    let wb = m.wb;
    let wait = || {
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
    };

    let full = ing.demosaic(&gpu, &input, wb, false)?;
    wait()?;
    let full_img = tonality_engine::read_rgba16(&gpu, &full)?;
    write_f16(&dir.join(format!("{tag}-full.f16")), &full_img)?;
    let mut sizes = serde_json::Map::new();
    sizes.insert(
        "full".into(),
        serde_json::json!([full.width(), full.height()]),
    );
    let mut timings = serde_json::Map::new();
    println!(
        "| picture | size | proxy build (ms) | downsample chain (ms) | resample pass (ms) |\n|---|---|---|---|---|"
    );
    for &edge in &edges {
        let proxy = ing.downsample(&gpu, full.clone(), edge);
        wait()?;
        let img = tonality_engine::read_rgba16(&gpu, &proxy)?;
        write_f16(&dir.join(format!("{tag}-proxy-{edge}.f16")), &img)?;
        sizes.insert(
            format!("proxy-{edge}"),
            serde_json::json!([img.width, img.height]),
        );
        // The chain's last input: the full picture halved while both sides stay at least twice the proxy's, which
        // `downsample_to` gives when asked for exactly that size (no resample follows).
        let target = [img.width, img.height];
        let mut halved = [full.width(), full.height()];
        while halved[0] >= target[0] * 2 && halved[1] >= target[1] * 2 {
            halved = [halved[0].div_ceil(2), halved[1].div_ceil(2)];
        }
        let before_resample = ing.downsample_to(&gpu, full.clone(), halved);
        wait()?;
        let whole = median(|| {
            let t = Instant::now();
            let f = ing.demosaic(&gpu, &input, wb, false)?;
            let p = ing.downsample(&gpu, f, edge);
            wait()?;
            drop(p);
            Ok(t.elapsed().as_secs_f64() * 1e3)
        })?;
        let chain = median(|| {
            let t = Instant::now();
            let p = ing.downsample(&gpu, full.clone(), edge);
            wait()?;
            drop(p);
            Ok(t.elapsed().as_secs_f64() * 1e3)
        })?;
        let pass = median(|| {
            let t = Instant::now();
            let p = ing.resample_to(&gpu, &before_resample, target);
            wait()?;
            drop(p);
            Ok(t.elapsed().as_secs_f64() * 1e3)
        })?;
        println!(
            "| {tag} proxy {edge} | {}×{} (resampled from {}×{}) | {whole:.2} | {chain:.2} | {pass:.3} |",
            img.width, img.height, halved[0], halved[1]
        );
        timings.insert(
            format!("proxy-{edge}"),
            serde_json::json!({
                "proxyBuildMs": whole,
                "downsampleChainMs": chain,
                "resamplePassMs": pass,
                "resampledFrom": halved,
            }),
        );
    }
    let json = serde_json::json!({
        "adapter": adapter,
        "sizes": sizes,
        "timingsMedianOf": RUNS,
        "timings": timings,
    });
    std::fs::write(
        dir.join(format!("{tag}.json")),
        serde_json::to_string_pretty(&json)? + "\n",
    )?;
    Ok(())
}

pub fn compare(a: &Path, b: &Path) -> Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(a)?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".f16") && b.join(n).exists())
        .collect();
    names.sort();
    if names.is_empty() {
        bail!("no picture is in both {} and {}", a.display(), b.display());
    }
    for side in [a, b] {
        for e in std::fs::read_dir(side)? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "json") {
                let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p)?)?;
                println!(
                    "{}: {}",
                    side.display(),
                    v["adapter"].as_str().unwrap_or("?")
                );
                break;
            }
        }
    }
    println!(
        "| picture | values | differing values | differing pixels | max abs Δ | ΔE2000 mean | p99 | max |\n|---|---|---|---|---|---|---|---|"
    );
    for name in names {
        let (pa, pb) = (std::fs::read(a.join(&name))?, std::fs::read(b.join(&name))?);
        if pa.len() != pb.len() {
            println!(
                "| {name} | sizes differ ({} and {} bytes) | | | | | | |",
                pa.len(),
                pb.len()
            );
            continue;
        }
        let (ha, hb): (&[u16], &[u16]) = (bytemuck::cast_slice(&pa), bytemuck::cast_slice(&pb));
        let differing = ha.iter().zip(hb).filter(|(x, y)| x != y).count();
        let (fa, fb) = (
            RgbaF32::from_f16_bytes(1, 1, &pa).data,
            RgbaF32::from_f16_bytes(1, 1, &pb).data,
        );
        let max_abs = fa
            .iter()
            .zip(&fb)
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        let mut pixels = 0usize;
        let mut de: Vec<f32> = fa
            .chunks(4)
            .zip(fb.chunks(4))
            .map(|(p, q)| {
                if p != q {
                    pixels += 1;
                }
                let rgb = |c: &[f32]| [c[0] as f64, c[1] as f64, c[2] as f64];
                tonality_color::parity::ciede2000(
                    tonality_color::parity::lab(rgb(p)),
                    tonality_color::parity::lab(rgb(q)),
                ) as f32
            })
            .collect();
        de.sort_by(f32::total_cmp);
        let mean = de.iter().map(|&d| d as f64).sum::<f64>() / de.len() as f64;
        let p99 = de[tonality_color::parity::p99_index(de.len())];
        let max = *de.last().unwrap();
        println!(
            "| {name} | {} | {differing} ({:.4} %) | {pixels} | {max_abs:.3e} | {mean:.5} | {p99:.4} | {max:.4} |",
            ha.len(),
            100.0 * differing as f64 / ha.len() as f64
        );
    }
    Ok(())
}

/// A mosaic to dump: `synthetic:WxH`, or a RAW file's.
struct Source {
    width: u32,
    height: u32,
    data: Vec<u16>,
    black: [f32; 4],
    white: f32,
    pattern: [[u8; 6]; 6],
    period: u32,
    crop: Option<[u32; 4]>,
    wb: [f32; 3],
}

fn source_of(source: &str) -> Result<(String, Source)> {
    if let Some(size) = source.strip_prefix("synthetic:") {
        let (w, h) = size
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
            .context("synthetic:WxH")?;
        return Ok((format!("synthetic-{w}x{h}"), synthetic(w, h)));
    }
    let path = Path::new(source);
    let raw = tonality_raw::RawFile::open(path)?;
    let info = raw.info();
    let m = raw.mosaic()?;
    let mul = info.color.as_shot_mul;
    let tag = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("raw")
        .to_string();
    Ok((
        tag,
        Source {
            width: m.width,
            height: m.height,
            data: m.data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period,
            crop: m.crop,
            wb: [mul[0] as f32, 1.0, mul[2] as f32],
        },
    ))
}

/// An RGGB mosaic with the things a resample is sensitive to: smooth gradients, fine noise, hard edges at
/// several angles, and a disc that clips.
fn synthetic(w: u32, h: u32) -> Source {
    let (black, white) = (600.0f32, 16383.0f32);
    let pattern = std::array::from_fn(|y| std::array::from_fn(|x| [[0, 1], [3, 2]][y % 2][x % 2]));
    let wb = [2.1f32, 1.0, 1.6];
    let data = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let c = pattern[(y % 2) as usize][(x % 2) as usize];
            let hash = (i.wrapping_mul(2654435761) >> 8) % 1000;
            let noise = hash as f32 / 1000.0 - 0.5;
            // A scene in linear light, per channel, under a warm light the white balance undoes.
            let mut scene = [
                0.35 + 0.5 * fx,
                0.3 + 0.4 * fy,
                0.25 + 0.3 * (1.0 - fx) * fy,
            ];
            let bars = ((fx * 40.0).floor() as u32 + (fy * 25.0).floor() as u32).is_multiple_of(2);
            let diagonal = (((fx + fy) * 30.0).floor() as u32).is_multiple_of(2);
            if fx > 0.6 && fy < 0.4 && bars {
                scene = scene.map(|v| v * 0.3);
            }
            if fx < 0.4 && fy > 0.6 && diagonal {
                scene = scene.map(|v| v * 0.4);
            }
            let (dx, dy) = (fx - 0.5, fy - 0.5);
            if dx * dx + dy * dy < 0.01 {
                scene = [4.0, 4.0, 4.0];
            }
            let channel = match c {
                0 => scene[0] / wb[0],
                2 => scene[2] / wb[2],
                _ => scene[1],
            };
            let level = channel * 0.5 + 0.015 * noise;
            (black + (white - black) * level).round().clamp(0.0, white) as u16
        })
        .collect();
    Source {
        width: w,
        height: h,
        data,
        black: [black; 4],
        white,
        pattern,
        period: 2,
        crop: None,
        wb,
    }
}

fn median(mut run: impl FnMut() -> Result<f64>) -> Result<f64> {
    let mut times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        times.push(run()?);
    }
    times.sort_by(f64::total_cmp);
    Ok(times[RUNS / 2])
}

fn write_f16(path: &Path, img: &RgbaF32) -> Result<()> {
    std::fs::write(path, img.to_f16_bytes())?;
    Ok(())
}
