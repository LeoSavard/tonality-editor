// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The `merge` module's commands (docs/MODULES.md): `align`, `hdr`, `pano`, `pano-package`, `hdri` and `stack`,
//! through `tonality_merge`. Tools for now; the editor has no merge yet.

use anyhow::{Result, bail};

use crate::write_png;

/// `align <raw> <raw>…`: each consecutive pair aligned (`tonality_merge::align`) on 1600 px proxies of log
/// luminance — so brackets align as well as panning frames — with the inliers, their error, how much of the
/// first frame lands in the second, and the shift, turn and scale the homography amounts to.
pub fn align(files: &[&str]) -> Result<()> {
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let grey = |f: &str| -> Result<tonality_merge::align::Grey> {
        let raw = tonality_raw::RawFile::open(f.as_ref())?;
        let info = raw.info();
        let m = raw.mosaic()?;
        let mul = info.color.as_shot_mul;
        let p = ingest
            .proxy(
                &gpu,
                &tonality_engine::MosaicInput {
                    width: m.width,
                    height: m.height,
                    data: &m.data,
                    black: m.black,
                    white: m.white,
                    pattern: m.pattern,
                    period: m.period,
                    crop: m.crop,
                },
                [mul[0] as f32, 1.0, mul[2] as f32],
                1600,
            )?
            .oriented(m.flip);
        Ok(tonality_merge::align::Grey::log_luminance(
            p.width as usize,
            p.height as usize,
            p.data.chunks(4).map(|c| (c[0] + c[1] + c[2]) / 3.0),
        ))
    };
    let mut prev = grey(files[0])?;
    for pair in files.windows(2) {
        let next = grey(pair[1])?;
        let t0 = std::time::Instant::now();
        let name = |f: &str| {
            std::path::Path::new(f)
                .file_name()
                .map_or(f.to_string(), |n| n.to_string_lossy().into_owned())
        };
        match tonality_merge::align::align(&prev, &next) {
            Some(a) => {
                let h = a.h;
                let o = tonality_merge::align::overlap(&h, prev.w, prev.h, next.w, next.h);
                let c =
                    tonality_merge::align::apply(&h, [prev.w as f64 / 2.0, prev.h as f64 / 2.0]);
                let rot = h[1][0].atan2(h[0][0]).to_degrees();
                let scale = (h[0][0] * h[1][1] - h[0][1] * h[1][0]).sqrt();
                println!(
                    "{} → {}: {} of {} matches agree (rms {:.2} px) · overlap {:.0} % · centre moves ({:+.0}, {:+.0}) px · turn {:+.2}° · scale {:.3} · {:.1} s",
                    name(pair[0]),
                    name(pair[1]),
                    a.inliers,
                    a.matches,
                    a.rms,
                    100.0 * o,
                    c[0] - prev.w as f64 / 2.0,
                    c[1] - prev.h as f64 / 2.0,
                    rot,
                    scale,
                    t0.elapsed().as_secs_f64()
                );
            }
            None => println!("{} → {}: no alignment", name(pair[0]), name(pair[1])),
        }
        prev = next;
    }
    Ok(())
}

/// `hdr <out.dng> <raw>…`: a bracket merged into one linear DNG (`tonality_merge::hdr`). The reference is the
/// median exposure; every frame is aligned to it on proxies, its exposure step measured against it, its noise
/// measured, and it is merged in two streaming passes — the second dropping samples that disagree beyond their
/// noise — then written by `tonality_raw::dng_write`.
pub fn hdr(out: &std::path::Path, files: &[&str]) -> Result<()> {
    let t0 = std::time::Instant::now();
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let detail = tonality_engine::detail::Detail::new(&gpu)?;
    let m = merge_bracket(&gpu, &ingest, &detail, files)?;
    let raw = tonality_raw::RawFile::open(files[m.reference].as_ref())?;
    let info = raw.info();
    let mosaic = raw.mosaic()?;
    tonality_raw::dng_write::write(
        out,
        m.w as u32,
        m.h as u32,
        &m.rgb,
        &tonality_raw::dng_write::DngMeta {
            make: &info.make,
            model: &info.model,
            software: "Tonality (tonality-dev hdr)",
            color: &info.color,
            orientation: tonality_raw::decoded::orientation_from_flip(mosaic.flip),
            noise: None,
            // Where no frame measured the light, the darkest frame's saturation is all there is.
            linear_response_limit: (m.fell > 0).then_some(m.darkest * 0.95),
        },
    )?;
    let peak = m.rgb.iter().cloned().fold(0f32, f32::max);
    println!(
        "merged: peak {:.1}× the reference's white ({:+.1} EV), {} px measured by no frame · {} ({:.0} MB) in {:.0} s",
        peak,
        (peak as f64).log2(),
        m.fell,
        out.display(),
        std::fs::metadata(out)?.len() as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    );
    Ok(())
}

/// A bracket merged: camera-native linear RGB in the reference frame's radiance and geometry.
struct Merged {
    w: usize,
    h: usize,
    rgb: Vec<f32>,
    /// Which of the bracket's files is the reference.
    reference: usize,
    /// Pixels no frame measured, and the largest scale from a frame into the reference's radiance.
    fell: usize,
    darkest: f64,
}

/// Merge one bracket (`tonality_merge::hdr`): the reference is the median exposure; every frame is aligned to
/// it on proxies, its exposure step measured against it, its noise measured, and it is merged in two
/// streaming passes — the second dropping samples that disagree beyond their noise.
fn merge_bracket(
    gpu: &tonality_engine::Gpu,
    ingest: &tonality_engine::Ingest,
    detail: &tonality_engine::detail::Detail,
    files: &[&str],
) -> Result<Merged> {
    use tonality_merge::align::{Grey, H};
    use tonality_merge::hdr::{Accum, Frame};
    let raws: Vec<tonality_raw::RawFile> = files
        .iter()
        .map(|f| tonality_raw::RawFile::open(f.as_ref()))
        .collect::<Result<_, _>>()?;
    // What each frame let in, by its EXIF: shutter × ISO / f².
    let light: Vec<f64> = raws
        .iter()
        .map(|r| {
            let i = r.info();
            i.shutter_s as f64 * i.iso as f64 / (i.aperture as f64).max(0.7).powi(2)
        })
        .collect();
    let mut order: Vec<usize> = (0..raws.len()).collect();
    order.sort_by(|&a, &b| light[a].total_cmp(&light[b]));
    let reference = order[order.len() / 2];
    let input = |r: &tonality_raw::RawFile| -> Result<(tonality_raw::Mosaic, [f32; 3])> {
        let m = r.mosaic()?;
        let mul = r.info().color.as_shot_mul;
        Ok((m, [mul[0] as f32, 1.0, mul[2] as f32]))
    };
    fn mosaic(m: &tonality_raw::Mosaic) -> tonality_engine::MosaicInput<'_> {
        tonality_engine::MosaicInput {
            width: m.width,
            height: m.height,
            data: &m.data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period,
            crop: m.crop,
        }
    }
    // Alignment on proxies of log luminance, in the sensor's own orientation.
    let proxy = |r: &tonality_raw::RawFile| -> Result<Grey> {
        let (m, wb) = input(r)?;
        let p = ingest.proxy(gpu, &mosaic(&m), wb, 1600)?;
        Ok(Grey::log_luminance(
            p.width as usize,
            p.height as usize,
            p.data.chunks(4).map(|c| (c[0] + c[1] + c[2]) / 3.0),
        ))
    };
    let ref_proxy = proxy(&raws[reference])?;
    // Full-resolution frames, as the merge reads them.
    /// A frame at full resolution: width, height, RGB, clip flags, and its measured noise.
    type FullFrame = (
        usize,
        usize,
        Vec<f32>,
        Vec<bool>,
        tonality_engine::detail::Noise,
    );
    let full = |r: &tonality_raw::RawFile| -> Result<FullFrame> {
        let (m, wb) = input(r)?;
        let tex = ingest.demosaic(gpu, &mosaic(&m), wb, true)?;
        let noise = detail.noise(gpu, &tex)?;
        let img = tonality_engine::read_rgba16(gpu, &tex)?;
        let rgb = img
            .data
            .chunks(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let clipped = img.data.chunks(4).map(|p| p[3] > 0.0).collect();
        Ok((img.width as usize, img.height as usize, rgb, clipped, noise))
    };
    let (rw, rh, ref_rgb, ref_clipped, ref_noise) = full(&raws[reference])?;
    let id: H = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let per_channel = |n: &tonality_engine::detail::Noise| {
        n.model.map_or((3e-4, 3e-6), |(m, _)| {
            (3.0 * m.gain as f64, 3.0 * m.read as f64)
        })
    };
    // Per frame: the homography from the reference at full resolution, the scale into the reference's
    // radiance, and the noise. Scales are measured as a chain, outward from the reference in both directions,
    // each frame against its neighbour a step nearer — far apart, too few pixels are well exposed in both.
    println!(
        "reference {} ({} frames) · {rw}×{rh}",
        files[reference],
        files.len()
    );
    let n = raws.len();
    let mut plan: Vec<(H, f64, (f64, f64))> = vec![(id, 1.0, (0.0, 0.0)); n];
    plan[reference] = (id, 1.0, per_channel(&ref_noise));
    let rp = order.iter().position(|&i| i == reference).unwrap();
    let chains: [Vec<usize>; 2] = [
        order[rp + 1..].to_vec(),
        order[..rp].iter().rev().copied().collect(),
    ];
    for chain in chains {
        let (mut nb_i, mut nb_rgb, mut nb_clipped, mut nb_h, mut nb_scale) =
            (reference, ref_rgb.clone(), ref_clipped.clone(), id, 1.0);
        let (mut nb_w, mut nb_hh) = (rw, rh);
        for i in chain {
            let p = proxy(&raws[i])?;
            let s = rw as f64 / ref_proxy.w as f64;
            let h = match tonality_merge::align::align(&ref_proxy, &p) {
                Some(a) => {
                    let hp = a.h;
                    // Proxy → full: conjugate by the scale (pixel centres at +0.5).
                    let sc: H = [
                        [s, 0.0, 0.5 * s - 0.5],
                        [0.0, s, 0.5 * s - 0.5],
                        [0.0, 0.0, 1.0],
                    ];
                    let inv: H = [
                        [1.0 / s, 0.0, (0.5 - 0.5 * s) / s],
                        [0.0, 1.0 / s, (0.5 - 0.5 * s) / s],
                        [0.0, 0.0, 1.0],
                    ];
                    let mul = |a: &H, b: &H| -> H {
                        std::array::from_fn(|i| {
                            std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum())
                        })
                    };
                    println!(
                        "  {}: aligned, {} inliers, rms {:.2} px",
                        files[i], a.inliers, a.rms
                    );
                    // Between pixel centres, as `Accum::add` and `measured_ratio` apply it (the phone's too).
                    tonality_merge::align::between_centres(&mul(&sc, &mul(&hp, &inv)))
                }
                None => {
                    println!("  {}: no alignment; taken as it is", files[i]);
                    id
                }
            };
            let (w, hh, rgb, clipped, noise) = full(&raws[i])?;
            let exif = light[nb_i] / light[i];
            let frame = |w, h, rgb, clipped, from_ref| Frame {
                w,
                h,
                rgb,
                clipped,
                scale: 1.0,
                gain: 0.0,
                read: 0.0,
                from_ref,
            };
            let measured = tonality_merge::hdr::measured_ratio(
                &frame(nb_w, nb_hh, &nb_rgb, &nb_clipped, nb_h),
                &frame(w, hh, &rgb, &clipped, h),
                rw,
                rh,
            );
            // Half a stop from EXIF is not a bracket's rounding but a failed measurement: EXIF it is.
            let step = measured
                .filter(|m| (m.log2() - exif.log2()).abs() < 0.5)
                .unwrap_or(exif);
            let scale = nb_scale * step;
            println!(
                "    {:+.2} EV from the frame before by EXIF, {} measured → {:+.2} EV from the reference",
                -exif.log2(),
                measured.map_or("not".into(), |m| format!("{:+.2} EV", -m.log2())),
                -scale.log2()
            );
            plan[i] = (h, scale, per_channel(&noise));
            (nb_i, nb_rgb, nb_clipped, nb_h, nb_scale, nb_w, nb_hh) =
                (i, rgb, clipped, h, scale, w, hh);
        }
    }
    let mut first = None;
    for pass in 0..2 {
        let mut acc = Accum::new(rw, rh);
        for (i, r) in raws.iter().enumerate() {
            let (w, hh, rgb, clipped, _) = if i == reference {
                (rw, rh, ref_rgb.clone(), ref_clipped.clone(), ref_noise)
            } else {
                full(r)?
            };
            let (h, scale, (gain, read)) = plan[i];
            acc.add(
                &Frame {
                    w,
                    h: hh,
                    rgb: &rgb,
                    clipped: &clipped,
                    scale,
                    gain,
                    read,
                    from_ref: h,
                },
                if pass == 1 { first.as_deref() } else { None },
            );
        }
        let (est, fell) = acc.finish();
        if pass == 1 {
            return Ok(Merged {
                w: rw,
                h: rh,
                rgb: est,
                reference,
                fell,
                darkest: plan.iter().map(|p| p.1).fold(0.0, f64::max),
            });
        }
        first = Some(est);
    }
    unreachable!("the second pass returns")
}

/// The lens as the panorama solve wants it: the file's own profile (`info` after `read_extras`), else
/// lensfun's from `lensfun`, else nothing — and the solve fits distortion and vignetting itself.
fn pano_optics(
    info: &tonality_raw::RawInfo,
    lensfun: Option<&std::path::Path>,
) -> (tonality_merge::pano::Optics, String) {
    use tonality_merge::pano::{self, Optics};
    let profile = info.lens_profile.clone().or_else(|| {
        let db = tonality_raw::lensfun::Database::load(lensfun?);
        db.profile(info, info.lens_identity.as_ref()?)
    });
    let sample = |c: &Option<tonality_color::lens::Curve>| -> Vec<f64> {
        c.as_ref().map_or(vec![], |c| {
            (0..=96)
                .map(|k| c.eval(k as f64 / 96.0 * pano::R_MAX))
                .collect()
        })
    };
    match &profile {
        Some(p) => (
            Optics {
                center: p.center,
                distortion: sample(&p.distortion),
                ca: [sample(&p.ca_red), sample(&p.ca_blue)],
                vignetting: sample(&p.vignetting),
            },
            p.label.clone(),
        ),
        None => (
            Optics {
                center: [0.5, 0.5],
                ..Default::default()
            },
            "no profile; fitted".into(),
        ),
    }
}

/// Log₂ luminance of camera RGB (three floats a pixel), box-averaged down to at most `edge` on the long side:
/// a stitch's proxy from a frame already at full resolution.
fn grey_proxy(w: usize, h: usize, rgb: &[f32], edge: usize) -> tonality_merge::align::Grey {
    let f = w.max(h).div_ceil(edge).max(1);
    let (ow, oh) = (w / f, h / f);
    let lum: Vec<f32> = (0..ow * oh)
        .map(|k| {
            let (bx, by) = (k % ow, k / ow);
            let mut s = 0.0;
            for y in by * f..(by + 1) * f {
                for x in bx * f..(bx + 1) * f {
                    let i = (y * w + x) * 3;
                    s += (rgb[i] + rgb[i + 1] + rgb[i + 2]) / 3.0;
                }
            }
            s / (f * f) as f32
        })
        .collect();
    tonality_merge::align::Grey::log_luminance(ow, oh, lum.into_iter())
}

/// How `pano` and `pano-package` lay a stitch out and where they write it.
struct Shape {
    shape: tonality_merge::own::Shape,
    png: Option<std::path::PathBuf>,
}

impl Shape {
    fn new() -> Self {
        Self {
            shape: Default::default(),
            png: None,
        }
    }

    /// Takes `a` if it is one of the options every stitch has; `value` gives the word after it.
    fn option<'a>(&mut self, a: &str, mut value: impl FnMut() -> Result<&'a str>) -> Result<bool> {
        use tonality_merge::pano::Projection;
        match a {
            "--projection" => {
                let v = value()?;
                self.shape.projection =
                    Some(Projection::parse(v).ok_or_else(|| anyhow::anyhow!("no projection {v}"))?)
            }
            "--scale" => self.shape.scale = value()?.parse()?,
            "--max-edge" => self.shape.max_edge = value()?.parse()?,
            "--no-crop" => self.shape.rim = tonality_merge::own::Rim::Unsaid,
            "--cut" => self.shape.rim = tonality_merge::own::Rim::Cut,
            "--nearest" => self.shape.cut = false,
            "--png" => self.png = Some(std::path::PathBuf::from(value()?)),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The stitch (`tonality_merge::own::stitch`, or a package's through `own::package`) run with a GPU of this
    /// command's own, what it finds printed, and the preview written where one was asked for.
    fn run(
        &self,
        stitch: impl FnOnce(
            &tonality_engine::Gpu,
            &tonality_engine::Ingest,
            &dyn Fn(String),
        ) -> Result<tonality_merge::own::Stitched, String>,
    ) -> Result<()> {
        let gpu = tonality_engine::Gpu::new_headless()?;
        let ingest = tonality_engine::Ingest::new(&gpu)?;
        let made = stitch(&gpu, &ingest, &|line| println!("{line}")).map_err(anyhow::Error::msg)?;
        if let Some(png) = &self.png {
            crate::phone_merge::preview(
                &gpu,
                made.width,
                made.height,
                &made.rgb,
                &made.color,
                png,
            )?;
        }
        Ok(())
    }
}

/// `pano <out.dng> <raw>… [options]`: frames turned about one point, stitched into one linear DNG
/// (`tonality_merge::pano`). The lens profile is the first file's own, or lensfun's from `--lensfun <dir>`;
/// without either the solve fits distortion and vignetting itself. Frames are solved on proxies, then each
/// is demosaiced at full resolution, warped and blended in turn, so only one full frame is held at a time.
pub fn pano(out: &std::path::Path, args: &[&str]) -> Result<()> {
    let mut files = vec![];
    let (mut shape, mut lensfun) = (Shape::new(), None);
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        let mut value = || {
            it.next()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("{a} needs a value"))
        };
        match a {
            "--lensfun" => lensfun = Some(std::path::PathBuf::from(value()?)),
            a if shape.option(a, &mut value)? => {}
            f => files.push(f),
        }
    }
    anyhow::ensure!(files.len() >= 2, "a panorama needs two frames");
    let raws: Vec<tonality_raw::RawFile> = files
        .iter()
        .map(|f| tonality_raw::RawFile::open(f.as_ref()))
        .collect::<Result<_, _>>()?;
    let mut info = raws[0].info().clone();
    tonality_raw::read_extras(files[0].as_ref(), &mut info);
    let focal = info.focal_length_mm;
    for (r, f) in raws.iter().zip(&files) {
        let fl = r.info().focal_length_mm;
        anyhow::ensure!(
            (fl - focal).abs() <= 0.01 * focal.max(1.0),
            "{f} is at {fl} mm and {} at {focal} mm: one panorama is one focal length",
            files[0]
        );
    }
    let (optics, lens_label) = pano_optics(&info, lensfun.as_deref());
    println!(
        "{} {} · {} · {focal} mm · lens: {}",
        info.make, info.model, info.lens, lens_label
    );
    let infos: Vec<tonality_raw::RawInfo> = raws.iter().map(|r| r.info()).collect();
    let crop_factor = info.lens_identity.as_ref().and_then(|l| l.crop_factor);
    // The crop factor is of the file's own frame: half its width and height, to turn pixels back into its diagonals.
    let half_frame = infos[0].sensor_size().map(|v| v as f64 / 2.0);
    let frames = tonality_merge::own::Frames {
        names: files.iter().map(|f| f.to_string()).collect(),
        lights: infos
            .iter()
            .map(|i| i.shutter_s as f64 * i.iso as f64 / (i.aperture as f64).max(0.7).powi(2))
            .collect(),
        infos,
        optics,
        priors: None,
        focal_pixels: None,
        focal_note: &|pixels| {
            crop_factor.map_or(String::new(), |c| {
                let [w, h] = half_frame;
                format!(
                    " = {:.1} mm on this sensor (EXIF {focal} mm)",
                    pixels / w.hypot(h) * (43.27 / c) / 2.0
                )
            })
        },
        software: "Tonality (tonality-dev pano)",
        taken: None,
    };
    shape.run(|gpu, ingest, say| {
        tonality_merge::own::stitch(
            gpu,
            ingest,
            out,
            &frames,
            &shape.shape,
            &mut |i| raws[i].mosaic().map_err(|e| format!("{}: {e}", files[i])),
            say,
            &|_, _| true,
        )
    })
}

/// `pano-package <out.dng> <folder> [options]`: a panorama as Tonalité for iPhone packages it
/// (`tonality_merge::package`; docs/research/multi-frame-and-denoise.md, "A phone's panorama"), carried on from
/// its folder. Merged as the phone itself merges it (`tonality_merge::stitch`, through `phone_merge`), so that the
/// picture is the one the phone would have made; `--own` is the server's own solve instead, which is the rest of
/// this: each direction's mosaic DNG, or with `--bursts` the sensor's own frames of it merged here
/// (`tonality_merge::burst`) where the phone kept them; the frames solved with what the phone's motion said of
/// them (`pano::Priors`: a frame that matches nothing stands where it said, and the horizon is level by its
/// gravity), `--no-motion` to solve from the frames alone; then stitched as `pano` does.
pub fn pano_package(out: &std::path::Path, args: &[&str]) -> Result<()> {
    if let Some(at) = args.iter().position(|a| *a == "--way") {
        // One of the ways a server offers, as its job merges it.
        let (Some(way), [folder]) = (
            args.get(at + 1),
            &args
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != at && *i != at + 1)
                .map(|(_, a)| *a)
                .collect::<Vec<_>>()[..],
        ) else {
            bail!(
                "pano-package <out.dng> <folder> --way phone|larger|server|cylinder takes nothing else"
            );
        };
        return crate::phone_merge::pano_way(out, std::path::Path::new(folder), way);
    }
    if !args.contains(&"--own") {
        // As the phone merges it.
        let (mut options, mut folder) = (crate::phone_merge::Options::default(), None);
        let mut it = args.iter();
        while let Some(&a) = it.next() {
            let mut value = || {
                it.next()
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("{a} needs a value"))
            };
            match a {
                a if options.option(a, &mut value)? => {}
                "--bursts" | "--no-motion" | "--projection" | "--scale" | "--no-crop" | "--cut"
                | "--nearest" => bail!(
                    "{a} is the server's own solve's: with --own. Without it a package is merged as the phone \
                     merges it, which takes --no-tones, --no-seams, --no-adjust and --max-pixels"
                ),
                f if folder.is_none() && !f.starts_with("--") => {
                    folder = Some(std::path::Path::new(f))
                }
                other => bail!("pano-package takes one folder; what is {other}?"),
            }
        }
        let folder =
            folder.ok_or_else(|| anyhow::anyhow!("pano-package needs a panorama's folder"))?;
        return crate::phone_merge::pano_package(out, folder, &options);
    }
    let (mut shape, mut folder, mut bursts, mut use_motion) = (Shape::new(), None, false, true);
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        let mut value = || {
            it.next()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("{a} needs a value"))
        };
        match a {
            "--own" => {}
            "--bursts" => bursts = true,
            "--no-motion" => use_motion = false,
            a if shape.option(a, &mut value)? => {}
            f if folder.is_none() && !f.starts_with("--") => folder = Some(std::path::Path::new(f)),
            other => bail!("pano-package takes one folder; what is {other}?"),
        }
    }
    let folder = folder.ok_or_else(|| anyhow::anyhow!("pano-package needs a panorama's folder"))?;
    shape.run(|gpu, ingest, say| {
        tonality_merge::own::package(
            gpu,
            ingest,
            folder,
            out,
            "Tonality (tonality-dev pano-package)",
            &tonality_merge::own::Take {
                bursts,
                motion: use_motion,
            },
            &shape.shape,
            say,
            &|_, _| true,
        )
    })
}

/// `hdri <out.exr|.hdr> <raw>… [options]`: an HDRI — brackets merged per direction (`merge_bracket`), the
/// merged frames stitched onto the whole sphere (`tonality_merge::pano`), converted to a renderer's colour space
/// and written as OpenEXR or Radiance RGBE (`tonality_merge::hdri`). No tone curve and no local contrast: the
/// result is scene-linear light, relative to the reference frame's saturation, with the absolute scale in the
/// file's header (or applied to the pixels with `--absolute`).
pub fn hdri(out: &std::path::Path, args: &[&str]) -> Result<()> {
    use tonality_merge::hdri::{self, Space};
    use tonality_merge::pano::{self, Canvas, Input};
    let t0 = std::time::Instant::now();
    let mut files = vec![];
    let (mut period, mut space, mut half, mut absolute, mut scale, mut lensfun, mut png) =
        (None, Space::Rec709, false, false, 1.0, None, None);
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        let mut value = || {
            it.next()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("{a} needs a value"))
        };
        match a {
            "--brackets" => period = Some(value()?.parse::<usize>()?),
            "--space" => {
                let v = value()?;
                space = Space::parse(v).ok_or_else(|| anyhow::anyhow!("no colour space {v}"))?
            }
            "--half" => half = true,
            "--absolute" => absolute = true,
            "--scale" => scale = value()?.parse()?,
            "--lensfun" => lensfun = Some(std::path::PathBuf::from(value()?)),
            "--png" => png = Some(std::path::PathBuf::from(value()?)),
            f => files.push(f),
        }
    }
    let raws: Vec<tonality_raw::RawFile> = files
        .iter()
        .map(|f| tonality_raw::RawFile::open(f.as_ref()))
        .collect::<Result<_, _>>()?;
    let light: Vec<f64> = raws
        .iter()
        .map(|r| {
            let i = r.info();
            i.shutter_s as f64 * i.iso as f64 / (i.aperture as f64).max(0.7).powi(2)
        })
        .collect();
    let p = period.unwrap_or_else(|| hdri::bracket_period(&light));
    anyhow::ensure!(
        p >= 1 && files.len() % p == 0,
        "{} files don't divide into brackets of {p}",
        files.len()
    );
    let groups: Vec<&[&str]> = files.chunks(p).collect();
    println!(
        "{} directions, {} frame{} each",
        groups.len(),
        p,
        if p == 1 { "" } else { "s" }
    );
    let mut info = raws[0].info().clone();
    tonality_raw::read_extras(files[0].as_ref(), &mut info);
    let (optics, lens_label) = pano_optics(&info, lensfun.as_deref());
    println!(
        "{} {} · {} · lens: {lens_label}",
        info.make, info.model, info.lens
    );
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let detail = tonality_engine::detail::Detail::new(&gpu)?;
    // Merge every direction; each merged frame is kept (one per direction) for the stitch.
    let mut merged = vec![];
    let mut inputs = vec![];
    for g in &groups {
        let m = merge_bracket(&gpu, &ingest, &detail, g)?;
        let r = tonality_raw::RawFile::open(g[m.reference].as_ref())?;
        let ri = r.info();
        inputs.push(Input {
            w: m.w,
            h: m.h,
            proxy: grey_proxy(m.w, m.h, &m.rgb, 1600),
            up: tonality_merge::own::sensor_up(ri.orientation_flip),
            light: ri.shutter_s as f64 * ri.iso as f64 / (ri.aperture as f64).max(0.7).powi(2),
            // Above what the darkest frame measured, a merge is a guess; otherwise all of it is light.
            ceiling: if m.fell > 0 {
                (m.darkest * 0.6) as f32
            } else {
                f32::MAX
            },
            // Brackets merged a direction: each direction's light is its own merge's, and no colour is looked for.
            colour: None,
        });
        println!(
            "  {}: merged around {} ({:.0} s)",
            g.join(" "),
            g[m.reference],
            t0.elapsed().as_secs_f64()
        );
        merged.push((m.reference, m.rgb));
    }
    let sol = pano::solve(&inputs, &optics, None).map_err(anyhow::Error::msg)?;
    println!(
        "stitch solved: reference direction {} · focal {:.4} half-diagonals · rms {:.3} px of the proxy",
        sol.reference + 1,
        sol.lens.focal,
        sol.rms
    );
    for (k, r) in sol.rotations.iter().enumerate() {
        match r {
            Some(_) => println!("  direction {}: gain {:+.2} EV", k + 1, sol.gains[k].log2()),
            None => println!("  direction {}: joins nothing; left out", k + 1),
        }
    }
    let sizes: Vec<(usize, usize)> = inputs.iter().map(|i| (i.w, i.h)).collect();
    let lay =
        pano::layout(&sol, &sizes, None, scale, 600_000_000, true).map_err(anyhow::Error::msg)?;
    println!("equirectangular, {} × {}", lay.w, lay.h);
    let mut canvas = Canvas::new(&sol, &sizes, lay.clone());
    for (k, (_, rgb)) in merged.iter().enumerate() {
        canvas.add(k, rgb);
    }
    drop(merged);
    let (mut img, seen) = canvas.finish();
    let covered = seen.iter().filter(|&&s| s).count() as f64 / seen.len() as f64;
    // Camera RGB → white-balanced linear Rec.2020 (the as-shot white of the reference) → the asked space.
    let reference = &groups[sol.reference];
    let rr = tonality_raw::RawFile::open(reference[reference.len() / 2].as_ref())?;
    let ri = rr.info();
    let wb = tonality_color::camera::resolve(&ri.color, ri.color.as_shot_xy());
    use tonality_color::mat;
    let to_space = match space {
        Space::Rec2020 => mat::diag([1.0, 1.0, 1.0]),
        Space::Rec709 => mat::REC2020_TO_SRGB,
        Space::AcesCg => {
            let c = space.chromaticities();
            let ap1 = mat::rgb_to_xyz([c[0], c[1], c[2]], c[3]);
            mat::mul(
                &mat::inverse(&ap1),
                &mat::mul(
                    &mat::bradford(mat::D65, c[3]),
                    &mat::inverse(&mat::XYZ_TO_REC2020),
                ),
            )
        }
    };
    let m = mat::mul(&to_space, &mat::mul(&wb.cam_to_rec2020, &mat::diag(wb.mul)));
    let lum = hdri::white_luminance(ri.aperture as f64, ri.shutter_s as f64, ri.iso as f64)
        * sol.gains[sol.reference];
    let k = if absolute { lum as f32 } else { 1.0 };
    let mf = m.map(|r| r.map(|v| v as f32));
    img.chunks_mut(3).for_each(|p| {
        let c = [p[0], p[1], p[2]];
        for (o, row) in p.iter_mut().zip(&mf) {
            *o = k * (row[0] * c[0] + row[1] * c[1] + row[2] * c[2]);
        }
    });
    let white = Some(if absolute { 1.0 } else { lum });
    match out.extension().and_then(|e| e.to_str()) {
        Some("hdr") => hdri::write_hdr(out, lay.w, lay.h, &img, space, white)?,
        _ => hdri::write_exr(out, lay.w, lay.h, &img, space, white, half)?,
    }
    let peak = img.iter().cloned().fold(0f32, f32::max) / k;
    println!(
        "{:?}, {:.0} % of the sphere covered, peak {:+.1} EV over the reference's white, 1.0 = {:.0} cd/m² (ISO 12232, ±⅓ stop) → {} ({:.0} MB) in {:.0} s",
        space,
        covered * 100.0,
        (peak as f64).log2(),
        lum,
        out.display(),
        std::fs::metadata(out)?.len() as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    );
    if let Some(png) = png {
        // A look at it, not a rendering: Rec.709, middle grey at the covered median, a soft shoulder.
        let to709 = if space == Space::Rec709 {
            mat::diag([1.0, 1.0, 1.0])
        } else {
            mat::mul(&mat::REC2020_TO_SRGB, &mat::inverse(&to_space))
        };
        let f = lay.w.div_ceil(2048);
        let (ow, oh) = (lay.w / f, lay.h / f);
        let mut lums: Vec<f32> = img
            .chunks(3)
            .zip(&seen)
            .filter(|(_, s)| **s)
            .map(|(p, _)| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
            .collect();
        lums.sort_by(f32::total_cmp);
        let mid = lums.get(lums.len() / 2).copied().unwrap_or(1.0).max(1e-9);
        let mut data = vec![0f32; ow * oh * 4];
        for (k, d) in data.chunks_mut(4).enumerate() {
            let (x, y) = (k % ow * f, k / ow * f);
            let i = (y * lay.w + x) * 3;
            let c = mat::apply(
                &to709,
                &[img[i] as f64, img[i + 1] as f64, img[i + 2] as f64],
            );
            for ch in 0..3 {
                let v = (c[ch] as f32 / mid * 0.18).max(0.0);
                d[ch] = v / (1.0 + v) * 1.6;
            }
            d[3] = 1.0;
        }
        write_png(
            &tonality_engine::RgbaF32 {
                width: ow as u32,
                height: oh as u32,
                data,
            },
            &png,
        )?;
    }
    Ok(())
}

/// `stack <out.dng> <raw>… [--depth <out.png>] [--png <out.png>] [--force]`: a focus stack joined into one linear DNG
/// (`tonality_merge::focus`). Frames are aligned as a chain, each to its neighbour on proxies (neighbours differ
/// least in focus), the homographies composed onto the middle frame and carried to full resolution. Two
/// streaming passes: the first measures focus into a depth map, the second blends each frame by its share of
/// it; the result is cropped to what every frame saw.
pub fn stack(out: &std::path::Path, args: &[&str]) -> Result<()> {
    use tonality_merge::align::{self, Grey, H};
    use tonality_merge::blend::{self, Bands};
    use tonality_merge::focus::{self, Focus};
    let t0 = std::time::Instant::now();
    let (mut files, mut depth_png, mut png, mut force) = (vec![], None, None, false);
    // Frames on a tripod, matched by their details and chained; without it, as taken by hand (`handheld`).
    let mut tripod = false;
    // The order of focus is the order taken (a rail, or a lens stepped by the camera), not the order of scale.
    let mut as_taken = false;
    let mut step_asked: Option<usize> = None;
    let mut it = args.iter();
    while let Some(&a) = it.next() {
        match a {
            "--depth" => depth_png = it.next().map(std::path::PathBuf::from),
            "--tripod" => tripod = true,
            "--as-taken" => as_taken = true,
            "--step" => step_asked = it.next().and_then(|v| v.parse::<usize>().ok()),
            "--force" => force = true,
            "--png" => png = it.next().map(std::path::PathBuf::from),
            f => files.push(f),
        }
    }
    anyhow::ensure!(files.len() >= 2, "a stack needs two frames");
    let gpu = tonality_engine::Gpu::new_headless()?;
    let ingest = tonality_engine::Ingest::new(&gpu)?;
    let raws: Vec<tonality_raw::RawFile> = files
        .iter()
        .map(|f| tonality_raw::RawFile::open(f.as_ref()))
        .collect::<Result<_, _>>()?;
    let n = raws.len();
    let reference = n / 2;
    let mul = raws[reference].info().color.as_shot_mul;
    let wb = [mul[0] as f32, 1.0, mul[2] as f32];
    fn mosaic(m: &tonality_raw::Mosaic) -> tonality_engine::MosaicInput<'_> {
        tonality_engine::MosaicInput {
            width: m.width,
            height: m.height,
            data: &m.data,
            black: m.black,
            white: m.white,
            pattern: m.pattern,
            period: m.period,
            crop: m.crop,
        }
    }
    let proxies: Vec<Grey> = raws
        .iter()
        .map(|r| -> Result<Grey> {
            let m = r.mosaic()?;
            let p = ingest.proxy(&gpu, &mosaic(&m), wb, 1600)?;
            Ok(Grey::log_luminance(
                p.width as usize,
                p.height as usize,
                p.data.chunks(4).map(|c| (c[0] + c[1] + c[2]) / 3.0),
            ))
        })
        .collect::<Result<_>>()?;
    let mul3 = |a: &H, b: &H| -> H {
        std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
    };
    let id: H = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    // Reference → each frame on proxies, composed outward along the chain.
    let mut from_ref = vec![id; n];
    // Each frame's shift after its map, and its place in the order of focus; None, a frame left out.
    let mut shifts: Vec<Option<(tonality_merge::handheld::Shift, usize)>> = (0..n)
        .map(|i| Some((tonality_merge::handheld::Shift::none(), i)))
        .collect();
    if !tripod {
        let placed = tonality_merge::handheld::place(&proxies, reference);
        let mut kept: Vec<(usize, f64)> = vec![];
        for (i, p) in placed.iter().enumerate() {
            match p {
                Some(p) => {
                    println!(
                        "  {}: scale {:.4}, sees {:.0} % of the middle frame, {:.3} alike{}",
                        files[i],
                        p.scale,
                        p.covers * 100.0,
                        p.alike,
                        if p.kept() || force { "" } else { ": left out" }
                    );
                    if p.kept() || force {
                        from_ref[i] = p.h;
                        kept.push((i, p.scale));
                    }
                }
                None => println!("  {}: found nowhere, left out", files[i]),
            }
        }
        anyhow::ensure!(kept.len() >= 2, "fewer than two frames are of one view");
        // The order of focus is the order of scale: focusing nearer magnifies, as moving nearer does. The order
        // taken is not it, by hand.
        if !as_taken {
            kept.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        shifts = vec![None; n];
        for (rank, (i, _)) in kept.iter().enumerate() {
            shifts[*i] = Some((placed[*i].as_ref().unwrap().shift.clone(), rank));
        }
    }
    let chains: Vec<(Vec<usize>, isize)> = if tripod {
        vec![
            ((reference + 1..n).collect(), -1),
            ((0..reference).rev().collect(), 1),
        ]
    } else {
        vec![]
    };
    for (range, step) in chains {
        for i in range {
            let nb = (i as isize + step) as usize;
            let a = align::align(&proxies[nb], &proxies[i])
                .ok_or_else(|| anyhow::anyhow!("{} doesn't align with {}", files[i], files[nb]))?;
            let scale = (a.h[0][0] * a.h[1][1] - a.h[0][1] * a.h[1][0]).sqrt();
            // What changes between frames of a stack is focus: the alignment must be trustworthy (Brown and
            // Lowe's test), the scale no more than focus breathing, and the coarse picture — what defocus
            // leaves alone — the same. Otherwise the subject moved, and no stack can be made of it.
            let moved = tonality_merge::focus::coarse_difference(&proxies[nb], &proxies[i], &a.h);
            println!(
                "  {} → {}: {} inliers, rms {:.2} px, scale {:.4}, coarse difference {:.3} stops",
                files[nb], files[i], a.inliers, a.rms, scale, moved
            );
            let trusted = a.inliers >= 20 && a.inliers as f64 > 8.0 + 0.3 * a.matches as f64;
            if !force
                && (!trusted
                    || !(0.9..=1.1).contains(&scale)
                    || moved > tonality_merge::focus::MOVED)
            {
                bail!(
                    "{} and {} don't look like one focus stack ({}); --force stacks them anyway",
                    files[nb],
                    files[i],
                    if !trusted {
                        "too few matches agree"
                    } else if !(0.9..=1.1).contains(&scale) {
                        "the scale changes more than focusing can"
                    } else {
                        "the scene itself changed, not only its focus"
                    }
                );
            }
            from_ref[i] = mul3(&a.h, &from_ref[nb]);
        }
    }
    let full = |r: &tonality_raw::RawFile| -> Result<(usize, usize, Vec<f32>)> {
        let m = r.mosaic()?;
        let tex = ingest.demosaic(&gpu, &mosaic(&m), wb, true)?;
        let img = tonality_engine::read_rgba16(&gpu, &tex)?;
        let rgb = img
            .data
            .chunks(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        Ok((img.width as usize, img.height as usize, rgb))
    };
    let (rw, rh) = {
        let [w, h] = raws[reference].info().sensor_size();
        (w as usize, h as usize)
    };
    let s = rw as f64 / proxies[reference].w as f64;
    let to_full = |h: &H| -> H {
        let sc: H = [
            [s, 0.0, 0.5 * s - 0.5],
            [0.0, s, 0.5 * s - 0.5],
            [0.0, 0.0, 1.0],
        ];
        let inv: H = [
            [1.0 / s, 0.0, (0.5 - 0.5 * s) / s],
            [0.0, 1.0 / s, (0.5 - 0.5 * s) / s],
            [0.0, 0.0, 1.0],
        ];
        mul3(&sc, &mul3(h, &inv))
    };
    let used = shifts.iter().flatten().count();
    // How wide the detail is that says a frame is in focus, in pixels: about a thousandth of the picture's length.
    // At a pixel wide (a three-thousandth, until 2026-12-30) the measure followed the sensor's noise at ISO 1600:
    // a flower's middle came out soft though three frames had it sharp.
    let step = step_asked.unwrap_or((rw.max(rh) / 1000).max(1));
    let levels = 6;
    let mut focus = Focus::new(rw, rh);
    for (i, r) in raws.iter().enumerate() {
        let Some((shift, rank)) = &shifts[i] else {
            continue;
        };
        let (w, h, rgb) = full(r)?;
        let (v, a) =
            focus::warp_shifted(&rgb, w, h, &to_full(&from_ref[i]), &shift.scaled(s), rw, rh);
        focus.add(*rank, &focus::measure(&v, step), &a);
        println!(
            "  measured {} ({:.0} s)",
            files[i],
            t0.elapsed().as_secs_f64()
        );
    }
    let depth = focus.depth(levels);
    if let Some(p) = &depth_png {
        let f = rw.max(rh).div_ceil(1600);
        let (ow, oh) = (rw / f, rh / f);
        let data = (0..ow * oh)
            .flat_map(|k| {
                let v = depth[(k / ow * f) * rw + k % ow * f] / (used - 1).max(1) as f32;
                [v, v, v, 1.0]
            })
            .collect();
        write_png(
            &tonality_engine::RgbaF32 {
                width: ow as u32,
                height: oh as u32,
                data,
            },
            p,
        )?;
    }
    // Blend on a canvas padded to the bands' step.
    let unit = 1 << levels;
    let (pw, ph) = (rw.div_ceil(unit) * unit, rh.div_ceil(unit) * unit);
    let pad = |p: blend::Plane| -> blend::Plane {
        let mut o = blend::Plane::new(pw, ph, p.c);
        for y in 0..p.h {
            o.data[y * pw * p.c..(y * pw + p.w) * p.c]
                .copy_from_slice(&p.data[y * p.w * p.c..(y + 1) * p.w * p.c]);
        }
        o
    };
    let mut bands = Bands::new(pw, ph, levels, false);
    for (i, r) in raws.iter().enumerate() {
        let Some((shift, rank)) = &shifts[i] else {
            continue;
        };
        let (w, h, rgb) = full(r)?;
        let (v, a) =
            focus::warp_shifted(&rgb, w, h, &to_full(&from_ref[i]), &shift.scaled(s), rw, rh);
        let m = focus::weights(&depth, *rank, &a);
        bands.add(
            0,
            0,
            blend::fill(pad(v), pad(a), levels, false),
            pad(m),
            false,
        );
        println!(
            "  blended {} ({:.0} s)",
            files[i],
            t0.elapsed().as_secs_f64()
        );
    }
    let img = bands.finish();
    let (x0, y0, x1, y1) = tonality_merge::pano::largest_rectangle(&focus.covered, rw, rh, 8);
    let (w, h) = (x1 - x0, y1 - y0);
    let rgb: Vec<f32> = (y0..y1)
        .flat_map(|y| {
            img.data[(y * pw + x0) * 3..(y * pw + x1) * 3]
                .iter()
                .copied()
        })
        .collect();
    let info = raws[reference].info();
    let m = raws[reference].mosaic()?;
    tonality_raw::dng_write::write(
        out,
        w as u32,
        h as u32,
        &rgb,
        &tonality_raw::dng_write::DngMeta {
            make: &info.make,
            model: &info.model,
            software: "Tonality (tonality-dev stack)",
            color: &info.color,
            orientation: tonality_raw::decoded::orientation_from_flip(m.flip),
            noise: None,
            linear_response_limit: Some(1.0),
        },
    )?;
    println!(
        "{used} of {n} frames → {w} × {h} (of {rw} × {rh}) → {} ({:.0} MB) in {:.0} s",
        out.display(),
        std::fs::metadata(out)?.len() as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    );
    if let Some(p) = png {
        let f = w.max(h).div_ceil(1600);
        let (ow, oh) = (w / f, h / f);
        let small = tonality_engine::RgbaF32 {
            width: ow as u32,
            height: oh as u32,
            data: (0..ow * oh)
                .flat_map(|k| {
                    let i = ((k / ow * f) * w + k % ow * f) * 3;
                    [
                        rgb[i].max(0.0),
                        rgb[i + 1].max(0.0),
                        rgb[i + 2].max(0.0),
                        1.0,
                    ]
                })
                .collect(),
        }
        .oriented(m.flip);
        let packed = tonality_color::pack(
            &Default::default(),
            &info.color,
            tonality_raw::SourceKind::Raw,
            tonality_color::DisplaySpace::Srgb,
        );
        let pass = tonality_engine::DevelopPass::new(&gpu)?;
        write_png(&pass.run(&gpu, &small, &packed.uniform, &packed.lut)?, &p)?;
    }
    Ok(())
}
