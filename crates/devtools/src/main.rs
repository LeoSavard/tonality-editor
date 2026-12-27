// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality-dev parity fixtures <dir>`    write synthetic sources + packed uniforms for each parity case
//! `tonality-dev parity native <dir> <out>`  render every case with wgpu
//! `tonality-dev parity compare <dir> <out> [browser]`  compare <case>.native.f16 with <case>.browser.f16 (ΔE2000)
//! `tonality-dev develop <raw> <out.png> [long_edge]`  decode → proxy → GPU develop (as shot) → PNG; `TONALITY_EDIT`
//!                                        carries an edit, and (module `film`) `TONALITY_STOCK` a stock file, as `ingest`
//! `tonality-dev ingest <raw> <out.png> [long_edge]`  the scene-referred proxy alone
//! `tonality-dev linear-dng <dng> <out.png> [long_edge]`  a linear DNG developed; `TONALITY_EDIT` carries an edit
//! `tonality-dev png <in.f16> <width> <height> <out.png>`  sRGB-encode a display-linear RGBA16F dump for viewing
//! `tonality-dev compare-png <a.png> <b.png>`  ΔE2000 between two renders
//! `tonality-dev levels <raw>`             where the sensor data sits against black and white
//! `tonality-dev raw-readings <raw>`       LibRaw's own numbers for a file, as JSON (`tonality_raw::readings`)
//! `tonality-dev noise <raw>…`             the noise model measured from each file
//! `tonality-dev hilite-truth [--full] <raw> <ev>…`  reconstruction against ground truth: an unclipped frame,
//!                                        clipped by raising its mosaic `ev` stops, compared with itself
//! `tonality-dev lens <file>…`             the lens correction and identity each file yields
//! `tonality-dev profile <dng|dcp>…`       the camera profile each file carries (`tonality_color::dcp`)
//! `tonality-dev proxy-drift dump <raw | synthetic:WxH> <dir> [edge…]`  this GPU's full demosaic and proxies as
//!                                        RGBA16F dumps, with the proxy build, downsample chain and resample pass timed
//! `tonality-dev proxy-drift compare <dirA> <dirB>`  two GPUs' dumps compared: values differing, ΔE2000
//! With the `film` module (docs/MODULES.md):
//! `tonality-dev stock check <file.json>`  a stock file checked as an import checks it, its fitted curve, and its
//!                                        speed point against the sheet's ISO (docs/STOCKS.md)
//! `tonality-dev stock ends <file.json>`   a colour stock whose graphs end short of 380–730 nm: how much the
//!                                        missing ends could weigh, by rendering it with them filled three ways
//! With the `merge` module (docs/MODULES.md):
//! `tonality-dev align <raw> <raw>…`       each consecutive pair aligned, with inliers, overlap and motion
//! `tonality-dev hdr <out.dng> <raw>…`     a bracket merged into one linear DNG
//! `tonality-dev pano <out.dng> <raw>… [--projection rectilinear|cylindrical|spherical] [--scale s]
//!                  [--cut|--no-crop] [--nearest] [--lensfun <dir>] [--png <out.png>]`  frames stitched into one
//!                                        linear DNG, the seams cut around what moved (`--nearest`: each
//!                                        direction from the frame nearest it, as before the cut, to compare);
//!                                        all of the picture, its file saying where it is whole (`--cut`: cut
//!                                        to that for good; `--no-crop`: all of it, nothing said)
//! `tonality-dev pano-package <out.dng> <folder> [--solve] [--decided <merge.json>] [--no-tones] [--no-seams]
//!                  [--no-adjust] [--max-pixels n] [--max-edge n] [--larger] [--solution <out.json>]
//!                  [--pictures <dir>] [--keep-pictures <dir>] [--png <out.png>]`
//!                                        a panorama packaged by Tonalité for iPhone, into one linear DNG: drawn
//!                                        as the phone's merge decided where its folder says (`merge.json`, or
//!                                        the file `--decided` names), else merged here as the phone itself
//!                                        merges it (`--solve`: here whatever the folder says); `--solution`
//!                                        writes what was decided, `--pictures` merges frames the phone
//!                                        developed and `--keep-pictures` keeps those developed here;
//!                                        `--larger` draws what was decided at the frames' own scale, or as
//!                                        near it as `--max-edge` allows (the editor's 16384 when not given)
//!                                        (docs/research/multi-frame-and-denoise.md, "The phone's own merge, here")
//! `tonality-dev pano-package <out.dng> <folder> --way phone|larger|server|cylinder`  the same package as a server's
//!                                        job merges it, one of its ways (`tonality_merge::ways`): the
//!                                        phone's picture, the same larger, the server's own solve (flat
//!                                        wherever the phone's is), or that solve on a cylinder where it is
//!                                        drawn flat; says first what each would make and need
//! `tonality-dev pano-package <out.dng> <folder> --own [--bursts] [--no-motion] [--projection …] [--scale s]
//!                  [--max-edge n] [--cut|--no-crop] [--nearest] [--png <out.png>]`  the same package by the server's own solve: its frames
//!                                        (with `--bursts`, the sensor's own, merged here), placed with the
//!                                        phone's motion, stitched as `pano` does
//! `tonality-dev same <a.dng> <b.dng>`    how far two linear DNGs' pictures are from each other
//! `tonality-dev hdri <out.exr|out.hdr> <raw>… [--brackets n] [--space rec709|rec2020|acescg] [--half]
//!                  [--absolute] [--scale s] [--lensfun <dir>] [--png <out.png>]`  brackets merged per
//!                                        direction, stitched onto the whole sphere
//! `tonality-dev stack <out.dng> <raw>… [--depth <out.png>] [--png <out.png>] [--force]`  a focus stack into one DNG

mod drift;
#[cfg(feature = "merge")]
mod merge;
mod parity;
#[cfg(feature = "merge")]
mod phone_merge;
#[cfg(feature = "film")]
mod stock;

use anyhow::{Result, bail};

/// `pack` for sRGB, with the stock file `TONALITY_STOCK` names when the edit's black and white names its id (module
/// `film`).
fn pack_for(
    edit: &tonality_color::EditParams,
    color: &tonality_color::camera::CameraColor,
    kind: tonality_color::SourceKind,
) -> Result<tonality_color::Packed> {
    #[cfg(feature = "film")]
    let stock = match std::env::var("TONALITY_STOCK") {
        Ok(path) => Some(
            tonality_color::stock::StockFile::parse(&std::fs::read(&path)?)
                .map_err(|e| anyhow::anyhow!("{path}: {e}"))?
                .model()
                .ok_or_else(|| anyhow::anyhow!("{path}: not a black-and-white stock"))?,
        ),
        Err(_) => None,
    };
    #[cfg(not(feature = "film"))]
    let stock = None;
    Ok(tonality_color::params::pack_with(
        edit,
        color,
        kind,
        tonality_color::DisplaySpace::Srgb,
        &tonality_color::params::Provided {
            stock,
            ..Default::default()
        },
    ))
}

/// LibRaw's numbers for one file, as JSON: as it holds them after the unpack, the LibRaw release, and under
/// `changed_by_unpack` the value before the unpack of every field the unpack changed. A file LibRaw parses but
/// cannot unpack gives what it held after parsing, with `unpack_error`.
fn raw_readings(path: &std::path::Path) -> Result<()> {
    let mut raw = tonality_raw::RawFile::parse(path)?;
    let before = serde_json::to_value(raw.readings())?;
    // A failed unpack leaves LibRaw emptied: what it held after parsing is then the answer.
    let unpacked = raw.unpack();
    let mut out = match unpacked {
        Ok(()) => serde_json::to_value(raw.readings())?,
        Err(_) => before.clone(),
    };
    let obj = out.as_object_mut().expect("readings are an object");
    let changed: serde_json::Map<String, serde_json::Value> = before
        .as_object()
        .expect("readings are an object")
        .iter()
        .filter(|(k, v)| obj.get(*k) != Some(v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    obj.insert("changed_by_unpack".into(), changed.into());
    if let Err(e) = unpacked {
        obj.insert("unpack_error".into(), e.to_string().into());
    }
    obj.insert(
        "libraw_version".into(),
        tonality_raw::readings::libraw_version().into(),
    );
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["ingest", input, out, rest @ ..] => ingest(
            input.as_ref(),
            out.as_ref(),
            rest.first().map_or(Ok(1600), |v| v.parse())?,
        ),
        ["develop", input, out, rest @ ..] => develop(
            input.as_ref(),
            out.as_ref(),
            rest.first().map_or(Ok(1600), |v| v.parse())?,
        ),
        ["png", input, w, h, out] => {
            let img = tonality_engine::RgbaF32::from_f16_bytes(
                w.parse()?,
                h.parse()?,
                &std::fs::read(input)?,
            );
            write_png(&img, out.as_ref())
        }
        ["hilite-truth", input, evs @ ..] if !evs.is_empty() => hilite_truth(
            input.as_ref(),
            &evs.iter()
                .map(|v| v.parse())
                .collect::<Result<Vec<f32>, _>>()?,
        ),
        ["levels", input] => levels(input.as_ref()),
        ["raw-readings", input] => raw_readings(input.as_ref()),
        ["noise", files @ ..] if !files.is_empty() => noise(files),
        ["compare-png", a, b] => compare_png(a.as_ref(), b.as_ref()),
        #[cfg(feature = "film")]
        ["stock", "check", file] => stock::check(file.as_ref()),
        #[cfg(feature = "film")]
        ["stock", "ends", file] => stock::ends(file.as_ref()),
        #[cfg(feature = "merge")]
        ["align", files @ ..] if files.len() >= 2 => merge::align(files),
        #[cfg(feature = "merge")]
        ["hdr", out, files @ ..] if files.len() >= 2 => merge::hdr(out.as_ref(), files),
        #[cfg(feature = "merge")]
        ["pano", out, args @ ..] if args.len() >= 2 => merge::pano(out.as_ref(), args),
        #[cfg(feature = "merge")]
        ["pano-package", out, args @ ..] if !args.is_empty() => {
            merge::pano_package(out.as_ref(), args)
        }
        #[cfg(feature = "merge")]
        ["same", a, b] => phone_merge::same(a.as_ref(), b.as_ref()),
        #[cfg(feature = "merge")]
        ["hdri", out, args @ ..] if !args.is_empty() => merge::hdri(out.as_ref(), args),
        #[cfg(feature = "merge")]
        ["stack", out, args @ ..] if args.len() >= 2 => merge::stack(out.as_ref(), args),
        ["linear-dng", input, out, rest @ ..] => {
            let input: &std::path::Path = input.as_ref();
            let edge: u32 = rest.first().map_or(Ok(1600), |v| v.parse())?;
            let t0 = std::time::Instant::now();
            let info = tonality_raw::linear_dng::info(input, &tonality_raw::decoded::exif(input))?;
            // TONALITY_CAMERA_TONE_MAP=0: without the tone map the file carries (Apple's ProRAW), for an A/B.
            let tone_map = std::env::var("TONALITY_CAMERA_TONE_MAP").map_or(true, |v| v != "0");
            let img = tonality_raw::linear_dng::decode_with(input, edge, tone_map)?;
            let t_decode = t0.elapsed();
            let applied = img.camera_tone_map;
            let src = tonality_engine::RgbaF32 {
                width: img.width,
                height: img.height,
                data: img.rgba,
            }
            .oriented(info.orientation_flip);
            let gpu = tonality_engine::Gpu::new_headless()?;
            let pass = tonality_engine::DevelopPass::new(&gpu)?;
            let edit: tonality_color::EditParams = match std::env::var("TONALITY_EDIT") {
                Ok(json) => serde_json::from_str(&json)?,
                Err(_) => Default::default(),
            };
            let packed = tonality_color::pack(
                &edit,
                &info.color,
                info.source_kind,
                tonality_color::DisplaySpace::Srgb,
            );
            let out_img = pass.run(&gpu, &src, &packed.uniform, &packed.lut)?;
            write_png(&out_img, out.as_ref())?;
            println!(
                "{} {} · {}×{} → {}×{} · as shot {:.0} K {:+.0} · decode {:.1} s{}",
                info.make,
                info.model,
                info.width,
                info.height,
                out_img.width,
                out_img.height,
                packed.temperature_k,
                packed.tint,
                t_decode.as_secs_f64(),
                if applied { " · camera tone map" } else { "" }
            );
            Ok(())
        }
        ["lens", files @ ..] => {
            for f in files {
                let mut info = match tonality_raw::RawFile::metadata(f.as_ref()) {
                    Ok(i) => i,
                    Err(e) => {
                        println!("{f}\n  {e}");
                        continue;
                    }
                };
                tonality_raw::read_extras(f.as_ref(), &mut info);
                let p = info.lens_profile.as_ref();
                let has = |c: Option<&tonality_color::lens::Curve>, r: f64| {
                    c.map_or("-".to_string(), |c| format!("{:.4}", c.eval(r)))
                };
                println!(
                    "{f}\n  {} {} · lens {:?} · profile {} · distortion@1 {} · red@1 {} · blue@1 {} · vignetting@1 {}{}",
                    info.make,
                    info.model,
                    info.lens_identity.as_ref().and_then(|i| i.lens_id.clone()),
                    p.map_or("none", |p| p.id.as_str()),
                    has(p.and_then(|p| p.distortion.as_ref()), 1.0),
                    has(p.and_then(|p| p.ca_red.as_ref()), 1.0),
                    has(p.and_then(|p| p.ca_blue.as_ref()), 1.0),
                    has(p.and_then(|p| p.vignetting.as_ref()), 1.0),
                    if p.is_some_and(|p| p.required) {
                        " · required"
                    } else {
                        ""
                    },
                );
                if let Some(ev) = info.exposure_intent {
                    println!("  exposure intent {ev:+.2} stops");
                }
            }
            Ok(())
        }
        ["profile", files @ ..] if !files.is_empty() => {
            for f in files {
                match tonality_raw::linear_dng::profile_in(f.as_ref()) {
                    None => println!("{f}: no camera profile"),
                    Some(p) => println!(
                        "{f}: \"{}\" · forward matrices at {:?} K · HueSatMap {:?} · LookTable {:?}",
                        p.name,
                        p.forward.iter().map(|f| f.0).collect::<Vec<_>>(),
                        p.hue_sat
                            .iter()
                            .map(|t| (t.0, t.1.dims, t.1.srgb))
                            .collect::<Vec<_>>(),
                        p.look.as_ref().map(|t| (t.dims, t.srgb)),
                    ),
                }
            }
            Ok(())
        }
        ["proxy-drift", "dump", source, dir, edges @ ..] => {
            let edges = edges
                .iter()
                .map(|e| {
                    e.parse::<u32>()
                        .map_err(|_| anyhow::anyhow!("not a long edge: {e}"))
                })
                .collect::<Result<Vec<_>>>()?;
            drift::dump(source, dir.as_ref(), &edges)
        }
        ["proxy-drift", "compare", a, b] => drift::compare(a.as_ref(), b.as_ref()),
        ["parity", "fixtures", dir] => parity::fixtures(dir.as_ref()),
        ["parity", "native", dir, out] => parity::native(dir.as_ref(), out.as_ref()),
        ["parity", "compare", dir, out] => parity::compare(dir.as_ref(), out.as_ref()),
        ["parity", "compare", dir, out, browser] => {
            parity::compare_with(dir.as_ref(), out.as_ref(), browser.as_ref())
        }
        _ => bail!("usage: see the head of crates/devtools/src/main.rs"),
    }
}

fn write_png(img: &tonality_engine::RgbaF32, out: &std::path::Path) -> Result<()> {
    let enc = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let s = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    };
    let rgb: Vec<u8> = img
        .data
        .chunks(4)
        .flat_map(|p| [enc(p[0]), enc(p[1]), enc(p[2])])
        .collect();
    let mut e = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(out)?),
        img.width,
        img.height,
    );
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(&rgb)?;
    Ok(())
}

fn develop(input: &std::path::Path, out: &std::path::Path, long_edge: u32) -> Result<()> {
    use std::time::Instant;
    let t0 = Instant::now();
    let mut raw = tonality_raw::RawFile::open(input)?;
    let info = raw.info();
    let t_open = t0.elapsed();
    // Half-size demosaic unless more than half the sensor is asked for.
    let linear = raw.develop_linear(long_edge * 2 <= info.width.max(info.height))?;
    let t_demosaic = t0.elapsed();
    let proxy = tonality_engine::RgbaF32 {
        width: linear.width,
        height: linear.height,
        data: linear.rgba(),
    }
    .downsampled(long_edge);
    let t_proxy = t0.elapsed();
    let gpu = tonality_engine::Gpu::new_headless()?;
    let pass = tonality_engine::DevelopPass::new(&gpu)?;
    let edit: tonality_color::EditParams = match std::env::var("TONALITY_EDIT") {
        Ok(json) => serde_json::from_str(&json)?,
        Err(_) => Default::default(),
    };
    let packed = pack_for(&edit, &info.color, info.source_kind)?;
    let src = proxy;
    let t_gpu0 = std::time::Instant::now();
    let masks = tonality_engine::Masks {
        mono: &packed.mono_lut,
        ..tonality_engine::Masks::none()
    };
    let developed = pass.render(
        &gpu,
        &tonality_engine::upload_rgba16(&gpu, &src),
        &packed.uniform,
        &packed.lut,
        &masks,
    )?;
    let img = tonality_engine::read_rgba16(&gpu, &developed)?;
    let t_gpu = t_gpu0.elapsed();
    write_png(&img, out)?;
    println!(
        "{} {} ({:?}) {}×{} → proxy {}×{} · as shot {:.0} K {:+.0} · open {:.0} ms, half-size demosaic {:.0} ms, proxy {:.0} ms, GPU develop {:.0} ms",
        info.make,
        info.model,
        info.sensor,
        info.width,
        info.height,
        img.width,
        img.height,
        packed.temperature_k,
        packed.tint,
        t_open.as_secs_f64() * 1e3,
        (t_demosaic - t_open).as_secs_f64() * 1e3,
        (t_proxy - t_demosaic).as_secs_f64() * 1e3,
        t_gpu.as_secs_f64() * 1e3
    );
    Ok(())
}

/// What highlight reconstruction leaves behind, measured rather than squinted at: the proxy's alpha is the
/// fraction of source pixels that clipped under each output pixel, so bucketing by it sorts untouched picture
/// (0) from the heart of a blown area (1) with the reconstructed rim in between. For each bucket this prints
/// the mean chromaticity in white-balanced camera RGB — `r/(r+g+b)` and `b/(r+g+b)`, which a neutral renders
/// at 0.333 each — so a cast shows up as a number instead of an impression, and its sign says which way.
/// `--crop` writes the worst region magnified, for looking at.
/// Highlight reconstruction measured against the truth. A frame that clips nowhere is clipped on purpose: its
/// mosaic is raised `ev` stops and cut at the sensor's white, which saturates each colour where a longer
/// exposure would have, green and red and blue at their own scene luminance. The proxy of that is compared,
/// pixel for pixel, with the unclipped proxy raised by the same `ev`, which is what reconstruction should have
/// recovered. Reported by how much of each pixel clipped: the colour error (white-balanced chromaticity, and
/// its signed bias, which is the cast) and the brightness ratio in stops. `TONALITY_NO_HILITE=1` gives the
/// clipped baseline to beat.
fn hilite_truth(input: &std::path::Path, evs: &[f32]) -> Result<()> {
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ing = tonality_engine::Ingest::new(&gpu)?;
    let raw = tonality_raw::RawFile::open(input)?;
    let info = raw.info();
    let m = raw.mosaic()?;
    let mul = info.color.as_shot_mul;
    let wb = tonality_color::camera::resolve(&info.color, info.color.as_shot_xy());
    let run = |data: &[u16]| {
        let input_m = tonality_engine::MosaicInput {
            width: m.width,
            height: m.height,
            data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period,
            crop: m.crop,
        };
        ing.proxy(&gpu, &input_m, [mul[0] as f32, 1.0, mul[2] as f32], 1600)
    };
    let truth = run(&m.data)?;
    let clipped_already = truth.data.chunks(4).filter(|p| p[3] > 0.0).count();
    println!(
        "{} {} · proxy {}×{} · {:.3} % of the unraised proxy already touches clipping",
        info.make,
        info.model,
        truth.width,
        truth.height,
        100.0 * clipped_already as f64 / (truth.data.len() / 4) as f64
    );
    let blk = m.black.iter().copied().fold(f32::MAX, f32::min);
    const EDGES: [f32; 4] = [0.0, 0.5, 0.9, 1.01];
    for &ev in evs {
        let k = 2f32.powf(ev);
        let raised: Vec<u16> = m
            .data
            .iter()
            .map(|&v| (blk + (v as f32 - blk).max(0.0) * k).min(m.white) as u16)
            .collect();
        let got = run(&raised)?;
        let (mut n, mut err, mut blended, mut bias, mut stops, mut bad) = (
            [0u64; 4],
            [0f64; 4],
            [0f64; 4],
            [[0f64; 2]; 4],
            [Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            [0u64; 4],
        );
        for (t, g) in truth.data.chunks(4).zip(got.data.chunks(4)) {
            if t[3] > 0.0 {
                continue;
            }
            let bal = |p: &[f32], s: f64| {
                [
                    p[0] as f64 * wb.mul[0] * s,
                    p[1] as f64 * s,
                    p[2] as f64 * wb.mul[2] * s,
                ]
            };
            let (tc, gc) = (bal(t, k as f64), bal(g, 1.0));
            let (ts, gs) = (tc.iter().sum::<f64>(), gc.iter().sum::<f64>());
            if ts <= 1e-6 {
                continue;
            }
            let b = if g[3] <= 0.0 {
                0
            } else {
                EDGES
                    .iter()
                    .position(|&e| g[3] < e)
                    .unwrap_or(4)
                    .clamp(1, 3)
            };
            n[b] += 1;
            if !gs.is_finite() || gs <= 1e-9 {
                bad[b] += 1;
                continue;
            }
            let d = [gc[0] / gs - tc[0] / ts, gc[2] / gs - tc[2] / ts];
            err[b] += (d[0] * d[0] + d[1] * d[1]).sqrt();
            // The develop pass's highlight blend at its default (`exposure.wgsl`), toward the mean: the same
            // sum, so the chromaticity moves toward a third each by alpha × 0.5.
            let t = (g[3] as f64 * 0.5).clamp(0.0, 1.0);
            let e = [
                gc[0] / gs + (1.0 / 3.0 - gc[0] / gs) * t - tc[0] / ts,
                gc[2] / gs + (1.0 / 3.0 - gc[2] / gs) * t - tc[2] / ts,
            ];
            blended[b] += (e[0] * e[0] + e[1] * e[1]).sqrt();
            bias[b][0] += d[0];
            bias[b][1] += d[1];
            stops[b].push((gs / ts).log2());
        }
        println!(
            "  +{ev} EV       pixels   colour error (after blend)   bias r     bias b    stops vs truth (p10 / median / p90)   non-finite"
        );
        let names = ["unclipped", "clip < 0.5", "0.5–0.9", "≥ 0.9"];
        for b in 0..4 {
            if n[b] == 0 {
                continue;
            }
            let k = (n[b] - bad[b]).max(1) as f64;
            let s = &mut stops[b];
            s.sort_by(|a, b| a.total_cmp(b));
            let q = |f: f64| {
                s.get(((s.len() as f64 - 1.0) * f) as usize)
                    .copied()
                    .unwrap_or(f64::NAN)
            };
            println!(
                "  {:<11} {:>9}   {:>10.4}   ({:.4})       {:>+8.4}   {:>+8.4}   {:>+7.2} / {:>+7.2} / {:>+7.2}            {}",
                names[b],
                n[b],
                err[b] / k,
                blended[b] / k,
                bias[b][0] / k,
                bias[b][1] / k,
                q(0.1),
                q(0.5),
                q(0.9),
                bad[b]
            );
        }
    }
    Ok(())
}

/// Where each CFA colour actually saturates, by the histogram of the top of its range, beside the single
/// brightest sample the old heuristics keyed off (D6/D7 in docs/research/pipeline-review-2026-10.md). On a
/// frame with blown highlights the two should agree; where they don't, the histogram is the one that
/// survives a stuck pixel.
/// `noise <raw>…`: each file's measured noise model (`tonality_engine::noise`) on its full-resolution
/// demosaic, with the ratio read/gain that decides how far the fixed transform's assumption is from it
/// (the fixed transform is the model with read/gain = 0.0005 at gain 1), and the level bins it was fitted to.
fn noise(files: &[&str]) -> Result<()> {
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let detail = tonality_engine::detail::Detail::new(&gpu)?;
    for f in files {
        let path: &std::path::Path = f.as_ref();
        let raw = match tonality_raw::RawFile::open(path) {
            Ok(r) => r,
            Err(e) => {
                println!("{f}: {e}");
                continue;
            }
        };
        let info = raw.info();
        let Ok(m) = raw.mosaic() else {
            println!("{f}: not a mosaic");
            continue;
        };
        let mul = info.color.as_shot_mul;
        let input = tonality_engine::MosaicInput {
            width: m.width,
            height: m.height,
            data: &m.data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period,
            crop: m.crop,
        };
        let tex = ingest.demosaic(&gpu, &input, [mul[0] as f32, 1.0, mul[2] as f32], true)?;
        let side = 1024u32.min(tex.width()).min(tex.height());
        let crop = detail.crop(
            &gpu,
            &tex,
            (tex.width() - side) / 2,
            (tex.height() - side) / 2,
            side,
            side,
        );
        let lum: Vec<f32> = tonality_engine::read_rgba16(&gpu, &crop)?
            .data
            .chunks(4)
            .map(|p| (p[0] + p[1] + p[2]) / 3.0)
            .collect();
        match tonality_engine::noise::estimate(&lum, side as usize, side as usize) {
            Some((model, bins)) => {
                println!(
                    "{f}: {} {} ISO {} · σ² = {:.3e}·y + {:.3e} · read/gain {:.2e} · {} bins",
                    info.make,
                    info.model,
                    info.iso,
                    model.gain,
                    model.read,
                    model.read / model.gain.max(1e-12),
                    bins.len()
                );
                for b in bins {
                    println!(
                        "    level {:.5}  σ {:.5}  (model {:.5})  n {}",
                        b.level,
                        b.sigma,
                        model.sigma(b.level),
                        b.count
                    );
                }
            }
            None => println!(
                "{f}: {} {} · too few flat levels to fit",
                info.make, info.model
            ),
        }
    }
    Ok(())
}

/// `compare-png <a.png> <b.png>`: two 8-bit sRGB renders of the same picture at different sizes, both
/// box-averaged in linear light to the smaller one's size, compared by ΔE2000 (mean, p99, max) — the parity
/// harness's measure, for pictures that took different routes.
fn compare_png(a: &std::path::Path, b: &std::path::Path) -> Result<()> {
    use palette::{IntoColor, Lab, LinSrgb, color_difference::Ciede2000};
    let read = |p: &std::path::Path| -> Result<(u32, u32, Vec<f32>)> {
        let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p)?));
        let mut r = dec.read_info()?;
        let mut buf = vec![0; r.output_buffer_size().unwrap_or(0)];
        let info = r.next_frame(&mut buf)?;
        let ch = info.color_type.samples();
        let lin = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        let px = buf[..info.buffer_size()]
            .chunks(ch)
            .flat_map(|p| [lin(p[0]), lin(p[1]), lin(p[2])])
            .collect();
        Ok((info.width, info.height, px))
    };
    let ((aw, ah, ap), (bw, bh, bp)) = (read(a)?, read(b)?);
    let (w, h) = (aw.min(bw), ah.min(bh));
    let shrink = |sw: u32, sh: u32, p: &[f32]| -> Vec<[f32; 3]> {
        let mut sum = vec![[0f32; 4]; (w * h) as usize];
        for y in 0..sh {
            for x in 0..sw {
                let (tx, ty) = ((x * w / sw).min(w - 1), (y * h / sh).min(h - 1));
                let d = &mut sum[(ty * w + tx) as usize];
                let i = ((y * sw + x) * 3) as usize;
                d[0] += p[i];
                d[1] += p[i + 1];
                d[2] += p[i + 2];
                d[3] += 1.0;
            }
        }
        sum.iter()
            .map(|s| [s[0] / s[3], s[1] / s[3], s[2] / s[3]])
            .collect()
    };
    let (x, y) = (shrink(aw, ah, &ap), shrink(bw, bh, &bp));
    let mut de: Vec<f32> = x
        .iter()
        .zip(&y)
        .map(|(p, q)| {
            let l1: Lab = LinSrgb::new(p[0], p[1], p[2]).into_color();
            let l2: Lab = LinSrgb::new(q[0], q[1], q[2]).into_color();
            l1.difference(l2)
        })
        .collect();
    de.sort_by(f32::total_cmp);
    let mean = de.iter().sum::<f32>() / de.len() as f32;
    println!(
        "{}×{} vs {}×{} at {w}×{h}: ΔE2000 mean {mean:.3}, p99 {:.3}, max {:.3}",
        aw,
        ah,
        bw,
        bh,
        de[de.len() * 99 / 100],
        de[de.len() - 1]
    );
    Ok(())
}

fn levels(input: &std::path::Path) -> Result<()> {
    use tonality_raw::levels::TopOfRange;
    let raw = tonality_raw::RawFile::open(input)?;
    let info = raw.info();
    let m = raw.mosaic()?;
    println!(
        "{} {} \u{b7} {}\u{d7}{} \u{b7} declared maximum {} \u{b7} black {:?}",
        info.make, info.model, m.width, m.height, m.white, m.black
    );
    let mut tops: [TopOfRange; 4] = std::array::from_fn(|c| TopOfRange::new(m.white, m.black[c]));
    let mut seen = [0u64; 4];
    let mut brightest = [0u16; 4];
    for y in 0..m.height {
        for x in 0..m.width {
            let c = m.color_at(y, x) as usize;
            let v = m.data[(y * m.width + x) as usize];
            tops[c].add(v as f32);
            seen[c] += 1;
            brightest[c] = brightest[c].max(v);
        }
    }
    let got = tonality_raw::levels::clip_threshold(&tops);
    // How much of the frame actually reached saturation: what says whether a file can demonstrate anything
    // about highlights at all.
    let mut clipped = [0u64; 4];
    for y in 0..m.height {
        for x in 0..m.width {
            let c = m.color_at(y, x) as usize;
            let v = m.data[(y * m.width + x) as usize] as f32;
            if (v - m.black[c]) / (m.white - m.black[c]) >= got[c] {
                clipped[c] += 1;
            }
        }
    }
    let total: u64 = seen.iter().sum();
    let blown: u64 = clipped.iter().sum();
    println!(
        "  clipped: {:.4} % of samples",
        100.0 * blown as f64 / total.max(1) as f64
    );
    // What `Ingest::demosaic` actually uses: *one* number for every colour, from the brightest sample
    // anywhere in the mosaic. The per-colour "old heuristic" below is the same formula asked per channel,
    // which is what the other two decode paths do — it is not what the GPU path feeds the shaders.
    {
        let blk = m.black.iter().copied().fold(f32::MAX, f32::min);
        let max = m.data.iter().copied().max().unwrap_or(0) as f32;
        let white_obs = ((max - blk) / (m.white - blk)).min(1.0);
        let scalar = if white_obs > 0.5 {
            (white_obs * 0.98).min(0.985)
        } else {
            0.985
        };
        println!("  one threshold for all four colours, as the GPU path uses it: {scalar:.4}");
    }
    for c in 0..4 {
        if seen[c] == 0 {
            continue;
        }
        let span = m.white - m.black[c];
        let observed = (brightest[c] as f32 - m.black[c]) / span;
        // The same formula asked per channel, as `LinearImage::rgba` and the linear-DNG path ask it:
        // 98 % of this colour's observed maximum, capped at 98.5 %.
        let old = if observed > 0.5 {
            (observed * 0.98).min(0.985)
        } else {
            0.985
        };
        println!(
            "  colour {c}: {:>11} samples \u{b7} brightest {:.4} \u{b7} histogram {:.4} \u{b7} old heuristic {:.4}",
            seen[c], observed, got[c], old
        );
    }
    Ok(())
}

fn ingest(input: &std::path::Path, out: &std::path::Path, long_edge: u32) -> Result<()> {
    use std::time::Instant;
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let develop = tonality_engine::DevelopPass::new(&gpu)?;
    let t0 = Instant::now();
    let raw = tonality_raw::RawFile::open(input)?;
    let info = raw.info();
    let t_open = t0.elapsed();
    let m = raw.mosaic()?;
    let t_mosaic = t0.elapsed();
    let mul = info.color.as_shot_mul;
    let input_m = tonality_engine::MosaicInput {
        width: m.width,
        height: m.height,
        data: &m.data,
        black: m.black,
        white: m.white,
        pattern: m.pattern,
        period: m.period,
        crop: m.crop,
    };
    let mut proxy = ingest
        .proxy(
            &gpu,
            &input_m,
            [mul[0] as f32, 1.0, mul[2] as f32],
            long_edge,
        )?
        .oriented(m.flip);
    let t_gpu = t0.elapsed();
    let edit: tonality_color::EditParams = std::env::var("TONALITY_EDIT")
        .ok()
        .map(|j| serde_json::from_str(&j))
        .transpose()?
        .unwrap_or_default();
    // With `"lens": {…}` in TONALITY_EDIT, the file's own lens correction runs over the proxy first.
    if let Some(lens) = &edit.lens {
        let mut info = info.clone();
        tonality_raw::read_extras(input, &mut info);
        if let Some(profile) = &info.lens_profile {
            let [sw, sh] = info.sensor_size();
            let e = tonality_color::lens::effective(profile, lens, sw as f64 / sh as f64);
            let params = tonality_color::lens::pack(
                &e,
                profile.center,
                [proxy.width, proxy.height],
                m.flip,
                [0.0; 2],
                [0.0; 2],
            );
            let pass = tonality_engine::lens::LensPass::new(&gpu)?;
            let src = tonality_engine::upload_rgba16(&gpu, &proxy);
            proxy = tonality_engine::read_rgba16(
                &gpu,
                &pass.apply(&gpu, &src, &params, [proxy.width, proxy.height]),
            )?;
            println!(
                "lens: {} · flags {} · zoom {:.4}",
                profile.label, e.flags, e.zoom
            );
        } else {
            println!("lens: no profile in the file");
        }
    }
    let packed = pack_for(&edit, &info.color, info.source_kind)?;
    // Black and white's table too, which `run` leaves out.
    let img = tonality_engine::read_rgba16(
        &gpu,
        &develop.render(
            &gpu,
            &tonality_engine::upload_rgba16(&gpu, &proxy),
            &packed.uniform,
            &packed.lut,
            &tonality_engine::Masks {
                mono: &packed.mono_lut,
                ..tonality_engine::Masks::none()
            },
        )?,
    )?;
    write_png(&img, out)?;
    println!(
        "{} {} ({:?}) → GPU proxy {}×{} · open {:.0} ms, mosaic copy {:.0} ms, GPU ingest {:.0} ms",
        info.make,
        info.model,
        info.sensor,
        img.width,
        img.height,
        t_open.as_secs_f64() * 1e3,
        (t_mosaic - t_open).as_secs_f64() * 1e3,
        (t_gpu - t_mosaic).as_secs_f64() * 1e3
    );
    Ok(())
}
