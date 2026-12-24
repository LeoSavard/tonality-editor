// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The server's own solve of a panorama, with the editor's own means (feature `editor`): what stands between
//! `pano`, which has no GPU and writes no file, and the editor's ingest and its DNG writer. `stitch` is any
//! camera's frames (`tonality-dev pano`); `package` is a phone's package solved this way rather than the phone's
//! (`tonality-dev pano-package --own`, and the worker's "server" way: `crate::ways`). It was `tonality-dev`'s
//! alone until 2026-12-23, when the worker came to need it.
//!
//! Frames are solved on 1600-pixel proxies, then each is demosaiced at full resolution, warped and blended in
//! turn into bands that cover the whole picture: one full frame is held at a time, but the picture's bands are
//! what it costs (`ways::needs_own`), which is why not every machine can afford it.

use crate::stitch::Progress;
use crate::{burst, linalg, package, pano};
use std::path::Path;
use tonality_engine::{Gpu, Ingest};

const STOPPED: &str = "the merge was stopped";

/// What `Lines::Cylinder` is refused with where the solve's own picture is flat: there is no cylinder to make.
pub const CYLINDER_FLAT: &str = "This server's own merge of it is flat without being asked, its view narrow enough: on a cylinder it would save nothing.";

/// The most pixels a stitch's picture has: what the editor opens (`stitch::Limits::EDITOR`).
const MOST_PIXELS: usize = 600_000_000;

/// How far past `pano::FLAT_REACH` a solved panorama may reach and still be drawn flat: a way is offered from
/// where the phone said its frames looked, and the solve moves them by a degree or so.
const FLAT_LEEWAY: f64 = 2.0;

/// What becomes of a stitch's ragged rim, where no frame looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rim {
    /// Kept, and the file says where the picture is whole (the DNG's `DefaultUserCrop`, as the phone's merge
    /// writes it: `stitch::whole`), so an editor opens it cropped to that and can show the rest. The owner,
    /// 2026-12-23, of a crop that can be undone, for this merge too: "I agree with your suggestion".
    #[default]
    Kept,
    /// Cut off for good: the picture is the largest rectangle every part of which a frame saw, as every stitch
    /// was until then.
    Cut,
    /// Kept, and nothing said of it.
    Unsaid,
}

/// Whether a wide panorama's straight lines stay straight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    /// Flat, its straight lines straight, wherever no frame reaches further than `pano::FLAT_REACH` from the
    /// middle: also where the solve by itself would take a cylinder (a capture over 100° across or up). The
    /// owner, 2026-12-23: "I much prefer flat", and of this as the rule, "I did choose flat as the default".
    /// Wider than that, what the solve takes.
    #[default]
    Straight,
    /// What the solve takes by itself, a cylinder, where `Straight` would draw that capture flat: other lines
    /// than verticals bow, for less memory and a smaller file (the owner, 2026-12-23: "I would once again give
    /// the option to the user", `ways::Way::Cylinder`). Refused with a sentence where the picture would be the
    /// one `Straight` makes.
    Cylinder,
}

/// How a stitch is laid out, and how large it may be.
#[derive(Clone, Debug)]
pub struct Shape {
    /// `None`: the solve chooses.
    pub projection: Option<pano::Projection>,
    /// Of the frames' own scale.
    pub scale: f64,
    pub rim: Rim,
    /// The longest side the picture may have before it is cut, 0 for any (`crate::stitch::Limits`).
    pub max_edge: usize,
    /// The memory this machine can give, bytes: a picture that needs more (`ways::needs_own`) is made as large as
    /// it allows, and refused before it is begun where that is no picture at all.
    pub memory: Option<u64>,
    /// The seams cut around what moved between the frames (`pano::Canvas::cut`); without, each direction from
    /// the frame nearest it, as this solve's first version drew every picture: for comparing the two.
    pub cut: bool,
    /// Not read when `projection` is given.
    pub lines: Lines,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            projection: None,
            scale: 1.0,
            rim: Rim::default(),
            max_edge: 0,
            memory: None,
            cut: true,
            lines: Lines::default(),
        }
    }
}

/// The frames of a stitch and what is known of them before it.
pub struct Frames<'a> {
    pub names: Vec<String>,
    /// Each frame's own file: its size, which way up, its colour.
    pub infos: Vec<tonality_raw::RawInfo>,
    /// What each let in (shutter × ISO ÷ f²): the exposure solve's prior.
    pub lights: Vec<f64>,
    pub optics: pano::Optics,
    /// What the device that took them said of where they looked, when it did.
    pub priors: Option<pano::Priors>,
    /// The focal length the device gives, in pixels of the frame it took; held to two parts in a hundred, as
    /// Tonalité for iPhone's own merge holds it. Read with `priors`.
    pub focal_pixels: Option<f64>,
    /// The solved focal length, said the way the frames' own files say theirs.
    pub focal_note: &'a dyn Fn(f64) -> String,
    pub software: &'a str,
    /// When the first was taken, as the picture's file says it (`DngNotes::taken`): local time and its offset.
    pub taken: Option<(String, String)>,
}

/// A stitch as it was written.
pub struct Stitched {
    pub width: usize,
    pub height: usize,
    /// Red, green and blue a pixel, the camera's own, as the file holds them.
    pub rgb: Vec<f32>,
    /// The colour they are in: the middle frame's.
    pub color: tonality_color::camera::CameraColor,
    /// Cut to where it is whole (`Rim::Cut`).
    pub cropped: bool,
    /// Where the picture is whole, as its file says it (`Rim::Kept`): `[x0, y0, x1, y1]` in its pixels. `None`
    /// where it is whole everywhere, or nothing is said.
    pub whole: Option<[u32; 4]>,
    /// The picture before it was cut.
    pub canvas: (usize, usize),
    pub projection: pano::Projection,
}

/// Which way is up in the displayed picture, as a direction on the sensor, from LibRaw's flip.
pub fn sensor_up(flip: i32) -> [f64; 2] {
    let flip = flip & 7;
    if flip & 4 != 0 {
        [if flip & 1 != 0 { 1.0 } else { -1.0 }, 0.0]
    } else {
        [0.0, if flip & 2 != 0 { 1.0 } else { -1.0 }]
    }
}

fn input(m: &tonality_raw::Mosaic) -> tonality_engine::MosaicInput<'_> {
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

/// Frames solved on proxies, the seams cut on them around what moved, then each frame demosaiced at full
/// resolution, warped and blended in turn, and the picture written at `out` as a linear DNG in the camera's own
/// colour. `mosaic` gives a frame's sensor data, and is asked
/// twice for each. `say` is told what was found, a line at a time; `progress` each step's name and the share of
/// it done, and stops the stitch by answering false.
#[allow(clippy::too_many_arguments)]
pub fn stitch(
    gpu: &Gpu,
    ingest: &Ingest,
    out: &Path,
    frames: &Frames,
    shape: &Shape,
    mosaic: &mut dyn FnMut(usize) -> Result<tonality_raw::Mosaic, String>,
    say: &dyn Fn(String),
    progress: &Progress,
) -> Result<Stitched, String> {
    use pano::{Canvas, Input};
    let t0 = std::time::Instant::now();
    let step = |name: &str, share: f64| -> Result<(), String> {
        if progress(name, share) {
            Ok(())
        } else {
            Err(STOPPED.to_string())
        }
    };
    let files = &frames.names;
    // One white balance for every frame (the middle one's), so the proxies compare alike.
    let middle = &frames.infos[files.len() / 2];
    let mul = middle.color.as_shot_mul;
    let wb = [mul[0] as f32, 1.0, mul[2] as f32];
    let mut inputs = vec![];
    for (k, i) in frames.infos.iter().enumerate() {
        step("Developing", k as f64 / files.len() as f64)?;
        let m = mosaic(k)?;
        // The frame's size is the demosaic's: a mosaic that doesn't start on red loses a row or a column to it, so
        // the file's own size is not always the picture's.
        let rgb = ingest
            .demosaic(gpu, &input(&m), wb, false)
            .map_err(|e| format!("{}: {e}", files[k]))?;
        let (sw, sh) = (rgb.width(), rgb.height());
        let p = ingest
            .downsample_and_read(gpu, rgb, 1600)
            .map_err(|e| format!("{}: {e}", files[k]))?;
        let up = sensor_up(i.orientation_flip);
        inputs.push(Input {
            w: sw as usize,
            h: sh as usize,
            proxy: crate::align::Grey::log_luminance(
                p.width as usize,
                p.height as usize,
                p.data.chunks(4).map(|c| (c[0] + c[1] + c[2]) / 3.0),
            ),
            up,
            light: frames.lights[k],
            ceiling: 0.6,
            colour: Some(pano::Small::averaged(
                p.width as usize,
                p.height as usize,
                |k| [p.data[k * 4], p.data[k * 4 + 1], p.data[k * 4 + 2]],
            )),
        });
    }
    step("Solving", 0.0)?;
    let optics = &frames.optics;
    let half_diagonal = 0.5 * (inputs[0].w as f64).hypot(inputs[0].h as f64);
    let mut priors = frames.priors.clone();
    if let (Some(p), Some(px)) = (&mut priors, frames.focal_pixels) {
        p.focal = Some((px / half_diagonal, 0.02));
    }
    let mut sol = pano::solve_primed(&inputs, optics, None, priors.as_ref())?;
    // Frames of one exposure, as a phone's package is: one that differs was taken when the light had changed, and
    // the reference is no more the right one than its neighbours. The picture is as bright as the middle one.
    let lights = || frames.lights.iter().copied();
    if lights().fold(f64::MIN, f64::max) <= 1.01 * lights().fold(f64::MAX, f64::min) {
        sol.level();
    }
    say(format!(
        "solved in {:.1} s: reference {} · focal {:.4} half-diagonals ({} said {:.4}){} · k1 {:+.4} · rms {:.3} px of the proxy",
        t0.elapsed().as_secs_f64(),
        files[sol.reference],
        sol.lens.focal,
        if priors.as_ref().is_some_and(|p| p.focal.is_some()) {
            "the device"
        } else {
            "homographies"
        },
        sol.focal_initial,
        (frames.focal_note)(sol.lens.focal * half_diagonal),
        sol.lens.k1,
        sol.rms.max(0.0)
    ));
    for l in &sol.links {
        if l.known.is_empty() {
            say(format!(
                "  {} ↔ {}: {} inliers, {} refined",
                files[l.i],
                files[l.j],
                l.inliers,
                l.a.len()
            ));
        } else {
            say(format!(
                "  {} ↔ {}: no corners; {} places agreed, {} kept, {} of them edges",
                files[l.i],
                files[l.j],
                l.inliers,
                l.a.len(),
                l.known.iter().filter(|k| k.weight[1] == 0.0).count()
            ));
        }
    }
    // How far each frame ended from where the device said, against the reference.
    let off = |i: usize| -> Option<f64> {
        let p = &priors.as_ref()?.rotations;
        let turn = |v: &[Option<linalg::M3>]| {
            Some(linalg::mul(&v[i]?, &linalg::transpose(&v[sol.reference]?)))
        };
        let apart = linalg::mul(&turn(&sol.rotations)?, &linalg::transpose(&turn(p)?));
        Some(linalg::norm(linalg::rotation_vector(&apart)).to_degrees())
    };
    for (i, f) in files.iter().enumerate() {
        match sol.rotations[i] {
            Some(_) => say(format!(
                "  {f}: gain {:+.2} EV{}{}{}",
                sol.gains[i].log2(),
                Some(sol.colours[i].map(f64::log2))
                    .filter(|c| c.iter().any(|v| v.abs() >= 0.005))
                    .map_or(String::new(), |c| format!(
                        ", colour {:+.2}, {:+.2}, {:+.2}",
                        c[0], c[1], c[2]
                    )),
                off(i).map_or(String::new(), |d| format!(
                    ", {d:.2}° from where the device said"
                )),
                if sol.placed.contains(&i) {
                    "; no matches join it to the reference, placed by the device's word"
                } else {
                    ""
                }
            )),
            None => say(format!("  {f}: joins nothing; left out")),
        }
    }
    if optics.vignetting.is_empty() {
        say(format!(
            "  vignetting fitted: {:+.2} EV at the corners",
            sol.lens.flatten(1.0).log2()
        ));
    }
    let sizes: Vec<(usize, usize)> = inputs.iter().map(|i| (i.w, i.h)).collect();
    let projection = match shape.projection {
        None => {
            // What the solve takes by itself, found on a layout too small to be refused for its size.
            let own = pano::layout(&sol, &sizes, None, 0.02, MOST_PIXELS, false)?.projection;
            let reach = pano::flat_reach(&sol, &sizes);
            let may_be_flat = reach < pano::FLAT_REACH + FLAT_LEEWAY;
            match shape.lines {
                Lines::Straight if own != pano::Projection::Rectilinear && may_be_flat => {
                    say(format!(
                        "flat, its lines kept straight, where the solve by itself takes {own:?}: its frames reach {reach:.1}° from the middle"
                    ));
                    Some(pano::Projection::Rectilinear)
                }
                Lines::Straight => None,
                Lines::Cylinder if own == pano::Projection::Rectilinear => {
                    return Err(CYLINDER_FLAT.into());
                }
                Lines::Cylinder if !may_be_flat => {
                    return Err(format!(
                        "This server's own merge of it is not flat as it is: its frames reach {reach:.0}° from its middle, and {:.0}° is the most a flat picture holds. The picture would be the same.",
                        pano::FLAT_REACH
                    ));
                }
                Lines::Cylinder => {
                    say(format!(
                        "{own:?}, as the solve takes by itself, where the picture could be flat: its frames reach {reach:.1}° from the middle"
                    ));
                    None
                }
            }
        }
        given => given,
    };
    let layout = |scale: f64| pano::layout(&sol, &sizes, projection, scale, MOST_PIXELS, false);
    // A picture of more pixels than the editor opens is made smaller, not refused (a wide capture drawn flat is
    // several times its frames): measured on a layout a quarter the scale, which draws nothing and rounds up.
    let mut from = shape.scale;
    let quarter = layout(shape.scale / 4.0)?;
    let pixels = (quarter.w * quarter.h) as f64 * 16.0;
    if pixels > MOST_PIXELS as f64 * 0.95 {
        from *= (MOST_PIXELS as f64 * 0.95 / pixels).sqrt();
        say(format!(
            "at {from:.3} of the frames' scale: the picture would be {:.0} million pixels, and {} is the most",
            pixels / 1e6,
            MOST_PIXELS / 1_000_000
        ));
    }
    let mut lay = layout(from)?;
    // The longer side at the frames' own scale, which a layout's scale is said against below.
    let whole_long = lay.w.max(lay.h) as f64 / from;
    if shape.max_edge > 0 {
        // The longer side the picture would have: the whole of it, or what the cut will leave, found on a small
        // layout of the same frames (which frame sees what is known before any is blended).
        let whole = lay.w.max(lay.h);
        let mut long = whole as f64;
        if shape.rim == Rim::Cut {
            let small = layout(from * (2000.0 / long).min(1.0))?;
            let (sw, sh) = (small.w, small.h);
            let (_, seen) = Canvas::new(&sol, &sizes, small).finish();
            let (x0, y0, x1, y1) = pano::largest_rectangle(&seen, sw, sh, 2);
            long *= (x1 - x0).max(y1 - y0) as f64 / sw.max(sh) as f64;
        }
        if long > shape.max_edge as f64 {
            // A little under, for what the small layout could not say to the pixel.
            lay = layout(from * shape.max_edge as f64 / long * 0.997)?;
            say(format!(
                "at {:.3} of the frames' scale: its longer side would be {long:.0} pixels, and {} is the most asked for",
                lay.w.max(lay.h) as f64 / whole as f64 * from,
                shape.max_edge
            ));
        }
    }
    say(format!(
        "{:?}, {} × {}{}, {} bands",
        lay.projection,
        lay.w,
        lay.h,
        if lay.wrap { ", a full turn" } else { "" },
        lay.levels
    ));
    if let Some(memory) = shape.memory {
        let frames: u64 = sizes.iter().map(|(w, h)| (w * h) as u64).sum();
        let needs = |lay: &pano::Layout| crate::ways::needs_own(frames, (lay.w * lay.h) as u64);
        // More than is free: as large as what is free allows, where that is still a picture (a million pixels).
        let most = crate::ways::fitted_own(frames, memory);
        if needs(&lay) > memory && most >= 1_000_000 {
            let was = (lay.w, lay.h);
            let by = (most as f64 / (lay.w * lay.h) as f64).sqrt() * 0.997;
            lay = layout(lay.w.max(lay.h) as f64 / whole_long * by)?;
            say(format!(
                "at {:.3} of the frames' scale: {} × {} would need about {:.0} GB of memory, and {:.0} GB is free",
                lay.w.max(lay.h) as f64 / whole_long,
                was.0,
                was.1,
                crate::ways::needs_own(frames, (was.0 * was.1) as u64) as f64 / 1e9,
                memory as f64 / 1e9
            ));
        }
        let needed = needs(&lay);
        if needed > memory {
            return Err(format!(
                "This server's own merge of it needs about {:.0} GB of memory for a picture of {} × {}; {:.0} GB is free.",
                needed as f64 / 1e9,
                lay.w,
                lay.h,
                memory as f64 / 1e9
            ));
        }
    }
    let mut canvas = Canvas::new(&sol, &sizes, lay.clone());
    if shape.cut {
        step("Cutting seams", 0.0)?;
        match canvas.cut(&inputs, pano::SEAM_CELLS, &|share| {
            progress("Cutting seams", share)
        }) {
            Some(note) => say(note),
            None => return Err(STOPPED.to_string()),
        }
    } else {
        say("each direction from the frame nearest it: the seams not cut".to_string());
    }
    let placed = sol.rotations.iter().filter(|r| r.is_some()).count().max(1);
    let mut done = 0;
    for i in 0..files.len() {
        if sol.rotations[i].is_none() {
            continue;
        }
        step("Blending", done as f64 / placed as f64)?;
        let m = mosaic(i)?;
        let tex = ingest
            .demosaic(gpu, &input(&m), wb, true)
            .map_err(|e| format!("{}: {e}", files[i]))?;
        let img = tonality_engine::read_rgba16(gpu, &tex).map_err(|e| e.to_string())?;
        if (img.width as usize, img.height as usize) != sizes[i] {
            return Err(format!(
                "{}: demosaiced to {}×{}, expected {:?}",
                files[i], img.width, img.height, sizes[i]
            ));
        }
        let rgb: Vec<f32> = img
            .data
            .chunks(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        drop(img);
        canvas.add(i, &rgb);
        done += 1;
        say(format!(
            "  blended {} ({:.0} s)",
            files[i],
            t0.elapsed().as_secs_f64()
        ));
    }
    step("Finishing", 0.0)?;
    let (img, seen) = canvas.finish();
    // Where every pixel was seen by a frame; and what is kept: that, or all of the picture.
    let seen_in = match shape.rim {
        Rim::Unsaid => None,
        _ => Some(pano::largest_rectangle(&seen, lay.w, lay.h, 8)),
    };
    let (mut x0, mut y0, mut x1, mut y1) = match (shape.rim, seen_in) {
        (Rim::Cut, Some(r)) => r,
        _ => (0, 0, lay.w, lay.h),
    };
    if shape.max_edge > 0 {
        // The limit is kept to the pixel: what is over is taken off both ends alike.
        let trim = |a: &mut usize, b: &mut usize| {
            let over = (*b - *a).saturating_sub(shape.max_edge);
            (*a, *b) = (*a + over / 2, *b - (over - over / 2));
        };
        trim(&mut x0, &mut x1);
        trim(&mut y0, &mut y1);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    // Said in the file, in the pixels kept: nothing where that is all of them, or none.
    let whole = seen_in
        .filter(|_| shape.rim == Rim::Kept)
        .map(|(a0, b0, a1, b1)| {
            (
                a0.clamp(x0, x1) - x0,
                b0.clamp(y0, y1) - y0,
                a1.clamp(x0, x1) - x0,
                b1.clamp(y0, y1) - y0,
            )
        })
        .filter(|&(a0, b0, a1, b1)| a0 < a1 && b0 < b1 && (a0, b0, a1, b1) != (0, 0, w, h))
        .map(|(a0, b0, a1, b1)| [a0 as u32, b0 as u32, a1 as u32, b1 as u32]);
    // All of the picture is the picture as it stands: no second copy of it is held.
    let rgb: Vec<f32> = if (w, h) == (lay.w, lay.h) {
        img
    } else {
        let cut = (y0..y1)
            .flat_map(|y| {
                img[(y * lay.w + x0) * 3..(y * lay.w + x1) * 3]
                    .iter()
                    .copied()
            })
            .collect();
        drop(img);
        cut
    };
    step("Writing", 0.0)?;
    let ri = &frames.infos[sol.reference];
    let limit = sol
        .rotations
        .iter()
        .zip(sol.gains.iter().zip(&sol.colours))
        .filter(|(r, _)| r.is_some())
        .map(|(_, (g, c))| g * c[0].min(c[1]).min(c[2]))
        .fold(f64::MAX, f64::min);
    tonality_raw::dng_write::write_with(
        out,
        w as u32,
        h as u32,
        &rgb,
        &tonality_raw::dng_write::DngMeta {
            make: &ri.make,
            model: &ri.model,
            software: frames.software,
            color: &middle.color,
            orientation: 1,
            noise: None,
            // A frame's white, in the picture's radiance, is its gain and its colour's least (more where
            // vignetting was lifted).
            linear_response_limit: Some(limit),
        },
        // Which solve made it, as a phone's package merged by the phone's method says its own.
        &tonality_raw::dng_write::DngNotes {
            description: Some(&format!("method: {}", pano::METHOD)),
            taken: frames
                .taken
                .as_ref()
                .map(|(date, offset)| (date.as_str(), Some(offset.as_str()))),
            default_user_crop: whole,
            ..Default::default()
        },
    )
    .map_err(|e| format!("{}: {e}", out.display()))?;
    say(format!(
        "{} × {}{} → {} ({:.0} MB) in {:.0} s",
        w,
        h,
        match (shape.rim, whole) {
            (Rim::Cut, _) => " cropped".to_string(),
            (_, Some([a0, b0, a1, b1])) => format!(", whole in {} × {}", a1 - a0, b1 - b0),
            _ => String::new(),
        },
        out.display(),
        std::fs::metadata(out).map_or(0, |m| m.len()) as f64 / 1e6,
        t0.elapsed().as_secs_f64()
    ));
    Ok(Stitched {
        width: w,
        height: h,
        rgb,
        color: middle.color.clone(),
        cropped: shape.rim == Rim::Cut,
        whole,
        canvas: (lay.w, lay.h),
        projection: lay.projection,
    })
}

/// What a package's own solve may use of it.
#[derive(Clone, Debug)]
pub struct Take {
    /// Each direction's burst merged here from the sensor's own frames, where the phone kept them.
    pub bursts: bool,
    /// What the phone's motion said of where each frame looked, as priors.
    pub motion: bool,
}

impl Default for Take {
    fn default() -> Self {
        Take {
            bursts: false,
            motion: true,
        }
    }
}

/// A panorama as Tonalité for iPhone packages it (`package`; docs/research/multi-frame-and-denoise.md, "A phone's
/// panorama"), solved here rather than as the phone solves it, and written at `out`: each direction's mosaic DNG,
/// or with `take.bursts` the sensor's own frames of it merged here (`burst`) where the phone kept them; the
/// frames solved with what the phone's motion said of them (`pano::Priors`: a frame that matches nothing stands
/// where it said, and the horizon is level by its gravity) unless `take.motion` is off; then stitched (`stitch`).
#[allow(clippy::too_many_arguments)]
pub fn package(
    gpu: &Gpu,
    ingest: &Ingest,
    folder: &Path,
    out: &Path,
    software: &str,
    take: &Take,
    shape: &Shape,
    say: &dyn Fn(String),
    progress: &Progress,
) -> Result<Stitched, String> {
    use package::{Frame, Package};
    let package = Package::read(folder)?;
    let n = package.frames.len();
    if n < 2 {
        return Err("a panorama needs two frames".into());
    }
    let motion = package.motion(folder);
    say(format!(
        "{} · {} lens · {n} directions · taken {}{}",
        package
            .device
            .as_deref()
            .unwrap_or("a device that does not say"),
        package.lens,
        package.taken,
        match &package.held {
            Some(h) => format!(
                " · held at {} from the {}",
                match (h.exposure_seconds, h.iso) {
                    (Some(s), Some(iso)) => format!("1/{:.0} s, ISO {iso:.0}", 1.0 / s),
                    _ => "what the camera chose".into(),
                },
                if h.from == "survey" {
                    "survey"
                } else {
                    "first frame"
                }
            ),
            None if package.exposure_held => " · exposure held".into(),
            None => " · exposure not held".into(),
        }
    ));
    if let Some(p) = &package.survey {
        say(format!(
            "  surveyed: {:.1} stops of scene, {} frame{} a direction, {:.2} px of blur{}",
            p.scene_stops,
            p.burst,
            if p.burst == 1 { "" } else { "s" },
            p.blur_pixels,
            p.parallax_pixels
                .map_or(String::new(), |v| format!(", {v:.0} px of parallax"))
        ));
    }
    match (&package.motion, &motion) {
        (Some(file), Some(m)) => say(format!(
            "  motion: {} samples over {:.1} s ({}, {})",
            m.samples.len(),
            m.samples.last().unwrap().time - m.samples[0].time,
            file.reference,
            file.file
        )),
        (Some(file), None) => say(format!(
            "  motion: {} does not read; the record's rotations stand",
            file.file
        )),
        (None, _) => say("  motion: none packaged; the record's rotations stand".into()),
    }
    for note in &package.notes {
        say(format!("  note: {note}"));
    }

    let open = |name: &str| -> Result<tonality_raw::RawFile, String> {
        tonality_raw::RawFile::open(&folder.join(name)).map_err(|e| format!("{name}: {e}"))
    };
    let raws: Vec<tonality_raw::RawFile> = package
        .frames
        .iter()
        .map(|f| open(&f.file))
        .collect::<Result<_, _>>()?;
    let infos: Vec<tonality_raw::RawInfo> = raws.iter().map(|r| r.info()).collect();

    // Where the phone said each frame looked: the record's rotation; for a burst merged here, its reference's.
    let mut said: Vec<linalg::M3> = package.frames.iter().map(|f| f.rotation.matrix()).collect();
    // Each direction merged here from the sensor's frames, where they were kept and asked for.
    let mut remerged: Vec<Option<tonality_raw::Mosaic>> = (0..n).map(|_| None).collect();
    if take.bursts {
        let mut directions = 0;
        for (i, f) in package.frames.iter().enumerate() {
            let kept = f.kept();
            // Kept on the phone and not sent: the direction's own DNG, which the phone merged from them, stands.
            if kept.is_empty() || !kept.iter().all(|k| folder.join(k).is_file()) {
                continue;
            }
            let mut mosaics: Vec<tonality_raw::Mosaic> = kept
                .iter()
                .map(|name| open(name)?.mosaic().map_err(|e| format!("{name}: {e}")))
                .collect::<Result<_, _>>()?;
            let first = &mosaics[0];
            if !(first.period == 2 && first.black.iter().all(|b| *b == first.black[0])) {
                return Err(format!(
                    "{}: a burst is merged on a Bayer mosaic of one black level",
                    kept[0]
                ));
            }
            for (m, name) in mosaics.iter().zip(&kept) {
                if (m.width, m.height, m.white, m.black, m.pattern)
                    != (
                        first.width,
                        first.height,
                        first.white,
                        first.black,
                        first.pattern,
                    )
                {
                    return Err(format!(
                        "{name} is not a frame of {}'s burst: another size, pattern or levels",
                        f.file
                    ));
                }
            }
            let (black, white) = (first.black[0], first.white);
            let data: Vec<&[u16]> = mosaics.iter().map(|m| &m.data[..]).collect();
            let done = f.merged.as_ref();
            let merged = burst::merge(
                &data,
                first.width as usize,
                first.height as usize,
                black,
                white,
                done.map(|m| m.reference).filter(|r| *r < kept.len()),
                done.and_then(|m| m.noise)
                    .map(|[a, b]| burst::Noise { a, b }),
            )
            .map_err(|e| format!("{}: {e}", f.file))?;
            let far = merged
                .moved
                .iter()
                .map(|m| m.0.abs().max(m.1.abs()))
                .max()
                .unwrap_or(0);
            say(format!(
                "  {}: {} of the sensor's frames merged on {}, worth {:.1}{}; noise {:.3}·x + {:.1}; the hand moved up to {far} sensels",
                f.file,
                kept.len(),
                kept[merged.reference],
                merged.effective,
                done.map_or(String::new(), |m| format!(
                    " (the phone's merge: {:.1})",
                    m.effective
                )),
                merged.noise.a,
                merged.noise.b
            ));
            said[i] = burst_rotation(f, merged.reference, motion.as_ref()).unwrap_or(said[i]);
            let mut m = mosaics.swap_remove(merged.reference);
            m.black = m.black.map(|b| b * merged.levels);
            m.white *= merged.levels;
            m.data = merged.data;
            // Against the phone's own merge of the same frames, where it is the same shape: the two are one
            // method written twice, so they should agree to a level or so.
            let theirs = raws[i].mosaic().map_err(|e| format!("{}: {e}", f.file))?;
            if (theirs.width, theirs.height, theirs.white) == (m.width, m.height, m.white) {
                let (sum, most) =
                    theirs
                        .data
                        .iter()
                        .zip(&m.data)
                        .fold((0u64, 0u16), |(sum, most), (a, b)| {
                            let d = a.abs_diff(*b);
                            (sum + d as u64, most.max(d))
                        });
                say(format!(
                    "    against the phone's own merge: {:.2} of {:.0} levels apart on average, {most} at most",
                    sum as f64 / m.data.len() as f64,
                    m.white
                ));
            }
            remerged[i] = Some(m);
            directions += 1;
        }
        if directions == 0 {
            return Err(
                "this panorama's bursts were not kept (the phone keeps them when \"Keep frames\" is on)"
                    .into(),
            );
        }
    }

    // What the phone's motion says of each frame's exposure: how far it turned while the shutter was open.
    if let Some(m) = &motion {
        for f in &package.frames {
            let (Some(e), Some(px)) = (f.exposure_seconds, f.focal_pixels()) else {
                continue;
            };
            if let Some(turned) = m.turned(f.time - e / 2.0, f.time + e / 2.0) {
                let blur = turned * px;
                if blur > 1.0 {
                    say(format!(
                        "  {}: the phone turned {blur:.1} px while it was exposed",
                        f.file
                    ));
                }
            }
        }
    }

    // The phone's own word for its lens: the middle of what its frames say.
    let mut focals: Vec<f64> = package
        .frames
        .iter()
        .filter_map(Frame::focal_pixels)
        .collect();
    focals.sort_by(f64::total_cmp);
    let focal = focals.get(focals.len() / 2).copied();
    let priors = take
        .motion
        .then(|| pano::Priors::new(said.iter().map(|r| Some(*r)).collect()));
    // What each frame let in: the record's, since the phone held it; the files' own when it does not say.
    let lights: Vec<f64> = package
        .frames
        .iter()
        .zip(&infos)
        .map(|(f, i)| match (f.exposure_seconds, f.iso) {
            (Some(s), Some(iso)) if s > 0.0 && iso > 0.0 => s * iso,
            _ => i.shutter_s as f64 * i.iso as f64,
        })
        .collect();
    let lights = if lights.iter().all(|l| *l > 0.0) {
        lights
    } else {
        vec![1.0; n]
    };
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let frames = Frames {
        names: package.frames.iter().map(|f| f.file.clone()).collect(),
        infos,
        lights,
        optics: pano::Optics {
            center: package.frames[0].center().unwrap_or([0.5, 0.5]),
            ..Default::default()
        },
        priors,
        focal_pixels: focal,
        focal_note: &|pixels| {
            focal.map_or(String::new(), |f| {
                format!(
                    " = {pixels:.0} px, {:+.2} % from the phone's {f:.0}",
                    (pixels / f - 1.0) * 100.0
                )
            })
        },
        software,
        taken: crate::stitch::taken_local(&name, &package.taken),
    };
    stitch(
        gpu,
        ingest,
        out,
        &frames,
        shape,
        &mut |i| match &remerged[i] {
            // Asked twice, so a copy each time.
            Some(m) => Ok(tonality_raw::Mosaic {
                width: m.width,
                height: m.height,
                data: m.data.clone(),
                black: m.black,
                white: m.white,
                pattern: m.pattern,
                period: m.period,
                flip: m.flip,
                crop: m.crop,
                adjusted: m.adjusted,
            }),
            None => raws[i]
                .mosaic()
                .map_err(|e| format!("{}: {e}", package.frames[i].file)),
        },
        say,
        progress,
    )
}

/// Where the phone said the camera looked for frame `k` of a direction's burst: the record's own word for that
/// frame, else its motion at the frame's time.
fn burst_rotation(
    f: &package::Frame,
    k: usize,
    motion: Option<&package::Motion>,
) -> Option<linalg::M3> {
    let b = f.burst.as_ref()?.get(k)?;
    b.rotation
        .map(|r| r.matrix())
        .or_else(|| motion?.rotation_at(b.time))
}
