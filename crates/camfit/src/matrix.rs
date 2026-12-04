// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Each camera's colour matrix, per body and picture style, fitted from the permanent records (`crate::record`).
//!
//! The model of a photo's centre: `camera ≈ T(e · D · C · scene)`.
//!
//! - `scene`: the sensor's own RGB before white balance, the lens's vignetting gain applied (the lens taken out).
//! - `C`: Tonalité's colorimetric matrix for that photo (the file's calibration at its white balance,
//!   `tonality_color::camera::resolve`), to linear Display P3. It differs per sensor, so it is not fitted.
//! - `D`: the fitted 3×3 matrix, its rows summing to 1 (white stays white): the camera's colour *look* relative
//!   to a colorimetric rendering. Because `C` has taken each sensor to the same space, `D`s compare across bodies
//!   and makers — the groupings.
//! - `T`: the camera's tone curve, one monotone curve on R, G and B, shared by the group.
//! - `e`: one exposure factor per photo (exposure compensation, Active D-Lighting's global part, metering).
//!
//! Only the centre of the frame (radius < `CENTRE` of the half-diagonal) is used, away from the lens's falloff and
//! the edges; pixels clipped in the RAW or the JPEG, near black, or on an edge are left out. `D`, `T` and the `e`s
//! are fitted in turn; four photos in five fit, the fifth (by id) is held out and gets only its own `e`.

use crate::analyse::Record;
use crate::colour;
use crate::fit::{is_test, style_of};
use crate::record;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use tonality_color::camera::{self, CameraColor};
use tonality_color::mat;

const PER_PHOTO: usize = 200;
const CENTRE: f32 = 0.55;
pub const MIN_PHOTOS: usize = 40;
const ITERATIONS: usize = 10;
pub(crate) const KNOTS: usize = 64;
const LO: f32 = -14.0;
const HI: f32 = 4.0;

/// A colour pair: Tonalité's colorimetric linear P3 (`C · scene`), the camera's linear P3.
pub(crate) type Pair = [f32; 6];

pub(crate) struct Photo {
    pub make: String,
    pub model: String,
    pub style: String,
    pub test: bool,
    pub pairs: Vec<Pair>,
}

/// Tonalité's camera → linear Display P3 matrix for a scene plane made with the as-shot multipliers.
fn colorimetric(cam: &CameraColor) -> mat::M3 {
    let wb = camera::resolve(cam, cam.as_shot_xy());
    // The scene plane is the sensor's RGB before white balance: the ingest balances for its demosaic and divides
    // the balance out again (`rcd_rb_green.wgsl`). `cam_to_rec2020` expects the camera's RGB times `wb.mul`, as the
    // develop shader applies it.
    mat::mul(
        &mat::REC2020_TO_P3,
        &mat::mul(&wb.cam_to_rec2020, &mat::diag(wb.mul)),
    )
}

fn luma(p: [f32; 3]) -> f32 {
    0.2290 * p[0] + 0.6917 * p[1] + 0.0793 * p[2]
}

/// The settings that shape a camera's tone, read from a record's tags (any group).
pub(crate) const TONE_TAGS: &[&str] = &[
    "ActiveD-Lighting",
    "Contrast",
    "Brightness",
    "PictureControlAdjust",
    "DynamicRangeOptimizer",
    "DynamicRangeSetting",
    "DevelopmentDynamicRange",
    "DynamicRange",
    "HighlightTone",
    "ShadowTone",
];

/// A record's centre: the camera's pairs, Tonalité's default render at the same pixels, and its tone settings.
pub(crate) struct Centre {
    pub camera: Vec<Pair>,
    pub render: Vec<Pair>,
    pub tone: BTreeMap<String, String>,
}

pub(crate) fn centre_of(out: &Path, r: &Record) -> Option<Centre> {
    let (h, planes) = record::read(&record::path(out, &r.id)).ok()?;
    let at = |n: &str| h.planes.iter().position(|p| p.name == n);
    let (scene, clip, gain, cam, ren) = (
        &planes[at("scene")?],
        &planes[at("clip")?],
        &planes[at("vignetting")?],
        &planes[at("camera")?],
        &planes[at("render")?],
    );
    let c: CameraColor = serde_json::from_value(h.camera.clone()).ok()?;
    let m = colorimetric(&c).map(|r| r.map(|v| v as f32));
    let (w, hh) = (h.w as i32, h.h as i32);
    let (cx, cy) = ((w - 1) as f32 / 2.0, (hh - 1) as f32 / 2.0);
    let half = ((w * w + hh * hh) as f32).sqrt() / 2.0;
    let rgb = |p: &[f32], i: usize| [p[i * 3], p[i * 3 + 1], p[i * 3 + 2]];
    let enc_luma = |x: i32, y: i32| luma(rgb(cam, (y * w + x) as usize).map(colour::encode));
    let (mut camera, mut render) = (Vec::new(), Vec::new());
    for y in 1..hh - 1 {
        for x in 1..w - 1 {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            if (dx * dx + dy * dy).sqrt() / half > CENTRE {
                continue;
            }
            let i = (y * w + x) as usize;
            let t = rgb(cam, i);
            let g = gain[i];
            if clip[i] > 0.002 || !g.is_finite() || t.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let te = t.map(colour::encode);
            // JPEG channels near clipping stay: the curve learns the clip, and dropping them would select on
            // the outcome (the most saturated colours).
            if luma(te) < 0.04 {
                continue;
            }
            let l = enc_luma(x, y);
            let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .map(|(ox, oy)| {
                    let n = rgb(cam, ((y + oy) * w + x + ox) as usize);
                    if n.iter().all(|v| v.is_finite()) {
                        (luma(n.map(colour::encode)) - l).abs()
                    } else {
                        1.0
                    }
                })
                .fold(0f32, f32::max);
            if edge > 0.06 {
                continue;
            }
            let s = rgb(scene, i).map(|v| v * g);
            let cp = colour::apply(&m, s);
            let rr = rgb(ren, i);
            if cp.iter().any(|v| !v.is_finite())
                || luma(cp) <= 0.0
                || rr.iter().any(|v| !v.is_finite())
            {
                continue;
            }
            camera.push([cp[0], cp[1], cp[2], t[0], t[1], t[2]]);
            render.push([cp[0], cp[1], cp[2], rr[0], rr[1], rr[2]]);
        }
    }
    if camera.len() < 50 {
        return None;
    }
    let step = (camera.len() as f64 / PER_PHOTO as f64).max(1.0);
    let pick = |v: &[Pair]| -> Vec<Pair> {
        (0..v.len().min(PER_PHOTO))
            .map(|k| v[(k as f64 * step) as usize])
            .collect()
    };
    let mut tone = BTreeMap::new();
    if let Some(o) = h.tags.as_object() {
        for (k, v) in o {
            let name = k.rsplit(':').next().unwrap_or(k);
            // Sony's own colour matrix: it tells a ZV-1 before its service from after (another calibration).
            if k == "SR2SubIFD:ColorMatrix"
                && let Some(s) = v.as_str()
            {
                tone.insert("Calibration".into(), s.chars().take(16).collect());
            }
            if TONE_TAGS.contains(&name) {
                let v = match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                tone.entry(name.to_string()).or_insert(v);
            }
        }
    }
    Some(Centre {
        camera: pick(&camera),
        render: pick(&render),
        tone,
    })
}

/// One record's pairs from the frame's centre: the camera's, or with `CAMFIT_TARGET=render` Tonalité's own default
/// render (a check of the colorimetric side).
fn pairs_of(out: &Path, r: &Record) -> Option<Vec<Pair>> {
    let c = centre_of(out, r)?;
    Some(
        if std::env::var("CAMFIT_TARGET").is_ok_and(|v| v == "render") {
            c.render
        } else {
            c.camera
        },
    )
}

/// A monotone tone curve, piecewise linear in log₂ of its input.
#[derive(Clone, Serialize)]
pub struct Curve {
    pub y: Vec<f32>,
}

pub(crate) fn knot_x(k: usize) -> f32 {
    LO + k as f32 * (HI - LO) / (KNOTS - 1) as f32
}

impl Curve {
    fn identity() -> Self {
        Curve {
            y: (0..KNOTS).map(|k| knot_x(k).exp2().min(1.0)).collect(),
        }
    }

    pub fn eval(&self, v: f32) -> f32 {
        if v <= 0.0 {
            return 0.0;
        }
        let pos = (v.log2() - LO) / (HI - LO) * (KNOTS - 1) as f32;
        if pos <= 0.0 {
            return self.y[0] * v / LO.exp2();
        }
        if pos >= (KNOTS - 1) as f32 {
            return self.y[KNOTS - 1];
        }
        let k = pos as usize;
        let f = pos - k as f32;
        self.y[k] * (1.0 - f) + self.y[k + 1] * f
    }

    /// Least squares under monotonicity: each pair spread over its two knots, then pool-adjacent-violators.
    fn fit(pairs: impl Iterator<Item = (f32, f32)>) -> Self {
        let (mut sy, mut sw) = (vec![0f64; KNOTS], vec![0f64; KNOTS]);
        for (x, y) in pairs {
            if x <= 0.0 {
                continue;
            }
            let pos =
                ((x.log2() - LO) / (HI - LO) * (KNOTS - 1) as f32).clamp(0.0, (KNOTS - 1) as f32);
            let k = (pos as usize).min(KNOTS - 2);
            let f = (pos - k as f32) as f64;
            sy[k] += (1.0 - f) * y as f64;
            sw[k] += 1.0 - f;
            sy[k + 1] += f * y as f64;
            sw[k + 1] += f;
        }
        // Pool adjacent violators over the knots that have data.
        let mut blocks: Vec<(f64, f64, usize, usize)> = Vec::new(); // (mean, weight, first, last)
        for k in 0..KNOTS {
            if sw[k] < 1e-6 {
                continue;
            }
            blocks.push((sy[k] / sw[k], sw[k], k, k));
            while blocks.len() > 1 && blocks[blocks.len() - 2].0 > blocks[blocks.len() - 1].0 {
                let b = blocks.pop().unwrap();
                let a = blocks.last_mut().unwrap();
                a.0 = (a.0 * a.1 + b.0 * b.1) / (a.1 + b.1);
                a.1 += b.1;
                a.3 = b.3;
            }
        }
        let mut y = vec![f32::NAN; KNOTS];
        for (m, _, a, b) in &blocks {
            for v in y.iter_mut().take(b + 1).skip(*a) {
                *v = *m as f32;
            }
        }
        // Knots with no data: interpolated between their neighbours, held flat past the ends.
        let known: Vec<usize> = (0..KNOTS).filter(|&k| y[k].is_finite()).collect();
        if known.is_empty() {
            return Self::identity();
        }
        for k in 0..KNOTS {
            if y[k].is_finite() {
                continue;
            }
            let below = known.iter().rev().find(|&&j| j < k);
            let above = known.iter().find(|&&j| j > k);
            y[k] = match (below, above) {
                (Some(&a), Some(&b)) => y[a] + (y[b] - y[a]) * (k - a) as f32 / (b - a) as f32,
                (Some(&a), None) => y[a],
                (None, Some(&b)) => y[b] * (knot_x(k) - knot_x(b)).exp2(),
                (None, None) => unreachable!(),
            };
        }
        Curve { y }
    }
}

#[derive(Clone)]
pub(crate) struct Model {
    pub d: mat::M3,
    pub curve: Curve,
}

fn apply64(m: &mat::M3, p: &Pair) -> [f32; 3] {
    let v = mat::apply(m, &[p[0] as f64, p[1] as f64, p[2] as f64]);
    v.map(|x| x as f32)
}

/// The photo's error at exposure `e`, squared, on the encoded scale.
fn sq_error(model: &Model, pairs: &[Pair], e: f32) -> f64 {
    pairs
        .iter()
        .map(|p| {
            let v = apply64(&model.d, p);
            (0..3)
                .map(|c| {
                    let a = colour::encode(model.curve.eval(e * v[c]));
                    let b = colour::encode(p[3 + c]);
                    ((a - b) as f64).powi(2)
                })
                .sum::<f64>()
        })
        .sum()
}

/// The exposure that fits a photo best under `model`, by golden section in log₂ around `start`.
fn best_exposure(model: &Model, pairs: &[Pair], start: f32) -> f32 {
    let (mut a, mut b) = (start.log2() - 3.0, start.log2() + 3.0);
    let g = 0.618_034_f32;
    let f = |l: f32| sq_error(model, pairs, l.exp2());
    let (mut c, mut d) = (b - g * (b - a), a + g * (b - a));
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..22 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - g * (b - a);
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + g * (b - a);
            fd = f(d);
        }
    }
    ((a + b) / 2.0).exp2()
}

/// Exposures for many photos at once, on all cores.
fn exposures(model: &Model, photos: &[&Photo], start: &[f32]) -> Vec<f32> {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let chunk = photos.len().div_ceil(threads).max(1);
    let mut out = vec![1.0; photos.len()];
    std::thread::scope(|s| {
        for ((ps, st), o) in photos
            .chunks(chunk)
            .zip(start.chunks(chunk))
            .zip(out.chunks_mut(chunk))
        {
            s.spawn(move || {
                for ((p, e0), e) in ps.iter().zip(st).zip(o.iter_mut()) {
                    *e = best_exposure(model, &p.pairs, *e0);
                }
            });
        }
    });
    out
}

/// D by Gauss–Newton on the error in the encoded picture, rows constrained to sum to 1. Fitting on the curve's
/// inverse instead loses every pixel where the curve has flattened — the most saturated ones — and so pulled D
/// towards less saturation (1.14 for a true 1.20 in `a_known_look_is_found`); here such a pixel simply weighs
/// nothing.
fn fit_d(model: &Model, photos: &[&Photo], e: &[f32]) -> mat::M3 {
    let mut d = model.d;
    for _ in 0..3 {
        for row in 0..3 {
            let (mut a00, mut a01, mut a11, mut b0, mut b1) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for (p, &ep) in photos.iter().zip(e) {
                let ep = ep as f64;
                for q in &p.pairs {
                    let c = [q[0] as f64, q[1] as f64, q[2] as f64];
                    let x = ep * (d[row][0] * c[0] + d[row][1] * c[1] + d[row][2] * c[2]);
                    let at = |v: f64| colour::encode(model.curve.eval(v.max(0.0) as f32)) as f64;
                    let r = colour::encode(q[3 + row]) as f64 - at(x);
                    let h = 1e-3 * x.abs().max(1e-4);
                    let slope = (at(x + h) - at(x - h)) / (2.0 * h);
                    let (g0, g1) = (slope * ep * (c[0] - c[2]), slope * ep * (c[1] - c[2]));
                    a00 += g0 * g0;
                    a01 += g0 * g1;
                    a11 += g1 * g1;
                    b0 += g0 * r;
                    b1 += g1 * r;
                }
            }
            let det = a00 * a11 - a01 * a01;
            if det.abs() < 1e-18 {
                continue;
            }
            let s0 = (b0 * a11 - b1 * a01) / det;
            let s1 = (a00 * b1 - a01 * b0) / det;
            d[row][0] += s0;
            d[row][1] += s1;
            d[row][2] = 1.0 - d[row][0] - d[row][1];
        }
    }
    d
}

/// The model of a set of photos: `T`, and `D` unless held at the identity.
pub(crate) fn fit_model(photos: &[&Photo], with_d: bool) -> (Model, Vec<f32>) {
    fit_model_n(photos, with_d, ITERATIONS)
}

fn fit_model_n(photos: &[&Photo], with_d: bool, iterations: usize) -> (Model, Vec<f32>) {
    let mut model = Model {
        d: mat::IDENTITY,
        curve: Curve::identity(),
    };
    let mut e = vec![1.0f32; photos.len()];
    for it in 0..iterations {
        if it > 0 {
            e = exposures(&model, photos, &e);
            let mut logs: Vec<f32> = e.iter().map(|v| v.log2()).collect();
            logs.sort_by(f32::total_cmp);
            let k = logs[logs.len() / 2].exp2();
            e.iter_mut().for_each(|v| *v /= k);
        }
        model.curve = Curve::fit(photos.iter().zip(&e).flat_map(|(p, &ep)| {
            let d = model.d;
            p.pairs.iter().flat_map(move |q| {
                let v = apply64(&d, q);
                (0..3).map(move |c| (ep * v[c], q[3 + c]))
            })
        }));
        if with_d && it > 0 {
            model.d = fit_d(&model, photos, &e);
        }
    }
    (model, e)
}

/// Mean OKLab ΔE ×100 per photo, each photo at its own best exposure under `model`.
pub(crate) fn error(model: &Model, photos: &[&Photo]) -> f64 {
    if photos.is_empty() {
        return f64::NAN;
    }
    let e = exposures(model, photos, &vec![1.0; photos.len()]);
    photos
        .iter()
        .zip(&e)
        .map(|(p, &ep)| {
            p.pairs
                .iter()
                .map(|q| {
                    let v = apply64(&model.d, q);
                    let a = v.map(|x| colour::encode(model.curve.eval(ep * x)));
                    let b = [q[3], q[4], q[5]].map(colour::encode);
                    colour::delta_e(a, b) as f64
                })
                .sum::<f64>()
                / p.pairs.len() as f64
        })
        .sum::<f64>()
        / photos.len() as f64
}

#[derive(Serialize)]
struct GroupOut {
    make: String,
    model: String,
    style: String,
    photos: usize,
    held_out: usize,
    /// The camera's look relative to Tonalité's colorimetric rendering.
    d: mat::M3,
    curve_log2_x: Vec<f32>,
    curve: Vec<f32>,
    /// Held-out error with the curve alone (D = identity), and with D.
    error_curve_only: f64,
    error_with_d: f64,
    /// Mean OKLab chroma of D·c over that of c, on the shared palette.
    chroma_ratio: f64,
}

#[derive(Serialize)]
struct UnseenOut {
    make: String,
    style: String,
    body: String,
    others: Vec<String>,
    /// The body's held-out error under its own fit, and under the fit of the other bodies of its maker and style.
    own: f64,
    from_others: f64,
}

pub fn run(out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(out.join("images.jsonl")).context("no images.jsonl")?;
    let records: Vec<Record> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    // CAMFIT_ONLY=<text>: only the records whose model contains it.
    let records: Vec<Record> = match std::env::var("CAMFIT_ONLY") {
        Ok(m) => records
            .into_iter()
            .filter(|r| r.model.contains(&m))
            .collect(),
        Err(_) => records,
    };
    println!("matrices: reading the centres of {} records", records.len());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let chunk = records.len().div_ceil(threads).max(1);
    let mut photos: Vec<Photo> = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = records
            .chunks(chunk)
            .map(|rs| {
                s.spawn(move || {
                    rs.iter()
                        .filter_map(|r| {
                            Some(Photo {
                                make: r.make.clone(),
                                model: r.model.clone(),
                                style: style_of(r),
                                test: is_test(&r.id),
                                pairs: pairs_of(out, r)?,
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            photos.extend(h.join().unwrap());
        }
    });
    println!(
        "matrices: {} photos with enough of a centre to fit",
        photos.len()
    );

    let mut groups: BTreeMap<(String, String), Vec<&Photo>> = BTreeMap::new();
    for p in &photos {
        groups
            .entry((p.model.clone(), p.style.clone()))
            .or_default()
            .push(p);
    }
    groups.retain(|_, v| v.len() >= MIN_PHOTOS);

    // A shared palette for comparing looks: colorimetric colours from every group, brought to mid-grey luminance.
    let palette: Vec<[f32; 3]> = groups
        .values()
        .flat_map(|ps| ps.iter().step_by((ps.len() / 40).max(1)).take(40))
        .flat_map(|p| p.pairs.iter().step_by(10).map(|q| [q[0], q[1], q[2]]))
        .filter_map(|c| {
            let l = luma(c);
            (l > 0.0).then(|| c.map(|v| v * 0.18 / l))
        })
        .collect();
    let look =
        |d: &mat::M3, c: &[f32; 3]| mat::apply(d, &c.map(|v| v as f64)).map(|v| v.max(0.0) as f32);
    let chroma = |c: [f32; 3]| {
        let l = colour::oklab_p3(c);
        (l[1] * l[1] + l[2] * l[2]).sqrt() as f64
    };

    let mut results: Vec<GroupOut> = Vec::new();
    let mut models: BTreeMap<(String, String), Model> = BTreeMap::new();
    for ((model_name, style), ps) in &groups {
        let train: Vec<&Photo> = ps.iter().copied().filter(|p| !p.test).collect();
        let test: Vec<&Photo> = ps.iter().copied().filter(|p| p.test).collect();
        let (curve_only, _) = fit_model(&train, false);
        let (full, _) = fit_model(&train, true);
        let r = GroupOut {
            make: ps[0].make.clone(),
            model: model_name.clone(),
            style: style.clone(),
            photos: ps.len(),
            held_out: test.len(),
            d: full.d,
            curve_log2_x: (0..KNOTS).map(knot_x).collect(),
            curve: full.curve.y.clone(),
            error_curve_only: error(&curve_only, &test),
            error_with_d: error(&full, &test),
            chroma_ratio: palette
                .iter()
                .map(|c| chroma(look(&full.d, c)))
                .sum::<f64>()
                / palette.iter().map(|c| chroma(*c)).sum::<f64>().max(1e-9),
        };
        println!(
            "matrices: {model_name} · {style}: {} photos, held-out {:.2} with the curve alone → {:.2} with D; chroma ×{:.3}",
            r.photos, r.error_curve_only, r.error_with_d, r.chroma_ratio
        );
        models.insert((model_name.clone(), style.clone()), full);
        results.push(r);
    }

    // Distances between looks: mean ΔE over the palette between D_a·c and D_b·c.
    let keys: Vec<(String, String)> = models.keys().cloned().collect();
    let dist = |a: &Model, b: &Model| {
        palette
            .iter()
            .map(|c| {
                colour::delta_e(
                    look(&a.d, c).map(colour::encode),
                    look(&b.d, c).map(colour::encode),
                ) as f64
            })
            .sum::<f64>()
            / palette.len().max(1) as f64
    };
    let distances: Vec<Vec<f64>> = keys
        .iter()
        .map(|a| keys.iter().map(|b| dist(&models[a], &models[b])).collect())
        .collect();
    let identity = Model {
        d: mat::IDENTITY,
        curve: Curve::identity(),
    };
    let from_colorimetric: Vec<f64> = keys.iter().map(|k| dist(&models[k], &identity)).collect();

    // An unseen body: fitted on the other bodies of its maker and style, tested on its held-out photos.
    let mut unseen: Vec<UnseenOut> = Vec::new();
    let mut families: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for ((m, s), ps) in &groups {
        families
            .entry((ps[0].make.clone(), s.clone()))
            .or_default()
            .push(m.clone());
    }
    for ((make, style), bodies) in families.iter().filter(|(_, b)| b.len() >= 2) {
        for body in bodies {
            let others: Vec<String> = bodies.iter().filter(|b| *b != body).cloned().collect();
            let train: Vec<&Photo> = others
                .iter()
                .flat_map(|o| {
                    groups[&(o.clone(), style.clone())]
                        .iter()
                        .copied()
                        .filter(|p| !p.test)
                })
                .collect();
            let test: Vec<&Photo> = groups[&(body.clone(), style.clone())]
                .iter()
                .copied()
                .filter(|p| p.test)
                .collect();
            let (m, _) = fit_model(&train, true);
            let u = UnseenOut {
                make: make.clone(),
                style: style.clone(),
                body: body.clone(),
                others: others.clone(),
                own: results
                    .iter()
                    .find(|r| &r.model == body && &r.style == style)
                    .map(|r| r.error_with_d)
                    .unwrap_or(f64::NAN),
                from_others: error(&m, &test),
            };
            println!(
                "matrices: unseen {body} · {style}: own fit {:.2}, from {} → {:.2}",
                u.own,
                others.join(", "),
                u.from_others
            );
            unseen.push(u);
        }
    }

    let json = serde_json::json!({
        "model": "camera ≈ T(e · D · C · scene), centre of the frame; D's rows sum to 1",
        "groups": results,
        "names": keys.iter().map(|(m, s)| format!("{m} · {s}")).collect::<Vec<_>>(),
        "distances": distances,
        "from_colorimetric": from_colorimetric,
        "unseen": unseen,
    });
    std::fs::write(out.join("matrices.json"), serde_json::to_vec_pretty(&json)?)?;

    let mut md = String::new();
    md.push_str("# Camera colour matrices\n\nModel: `camera ≈ T(e · D · C · scene)` on the centre of each frame; `C` is Tonalité's colorimetric matrix, `D` the camera's look (rows sum to 1), `T` its tone curve, `e` one exposure per photo. Errors are mean OKLab ΔE ×100 per held-out photo.\n\n");
    md.push_str("| Camera | Style | Photos | Curve alone | With D | Look's distance from colorimetric | Chroma | D |\n|---|---|---|---|---|---|---|---|\n");
    for (r, fc) in results.iter().zip(&from_colorimetric) {
        let d =
            r.d.map(|row| row.map(|v| format!("{v:.3}")).join(" "))
                .join(" / ");
        md.push_str(&format!(
            "| {} | {} | {} | {:.2} | {:.2} | {:.2} | ×{:.3} | {} |\n",
            r.model, r.style, r.photos, r.error_curve_only, r.error_with_d, fc, r.chroma_ratio, d
        ));
    }
    md.push_str("\n## Distances between looks\n\nMean ΔE between two groups' `D` over a shared palette of colours at mid-grey.\n\n| | ");
    md.push_str(
        &(0..keys.len())
            .map(|i| format!("{}", i + 1))
            .collect::<Vec<_>>()
            .join(" | "),
    );
    md.push_str(" |\n|---|");
    md.push_str(&"---|".repeat(keys.len()));
    md.push('\n');
    for (i, k) in keys.iter().enumerate() {
        md.push_str(&format!("| {} {} · {} | ", i + 1, k.0, k.1));
        md.push_str(
            &distances[i]
                .iter()
                .map(|v| format!("{v:.2}"))
                .collect::<Vec<_>>()
                .join(" | "),
        );
        md.push_str(" |\n");
    }
    md.push_str("\n## A body never seen\n\n| Maker | Style | Body | Own fit | From the others | Others |\n|---|---|---|---|---|---|\n");
    for u in &unseen {
        md.push_str(&format!(
            "| {} | {} | {} | {:.2} | {:.2} | {} |\n",
            u.make,
            u.style,
            u.body,
            u.own,
            u.from_others,
            u.others.join(", ")
        ));
    }
    let mut f = std::fs::File::create(out.join("matrices.md"))?;
    f.write_all(md.as_bytes())?;
    println!("matrices: wrote matrices.json and matrices.md");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_fits_monotone() {
        let pairs = (1..2000).map(|i| {
            let x = i as f32 / 1000.0;
            (x, (x / (x + 0.3)).min(1.0))
        });
        let c = Curve::fit(pairs);
        for k in 1..KNOTS {
            assert!(c.y[k] >= c.y[k - 1]);
        }
        let v = c.eval(0.5);
        assert!((v - 0.5 / 0.8).abs() < 0.01, "{v}");
    }

    #[test]
    fn a_known_look_is_found() {
        // Photos whose camera applied D (more saturation) and a curve: the fit should find D.
        let d_true: mat::M3 = [[1.2, -0.1, -0.1], [-0.1, 1.2, -0.1], [-0.1, -0.1, 1.2]];
        let curve = |x: f32| (x / (x + 0.25)) * 1.25;
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f32) / (1u64 << 31) as f32
        };
        let photos: Vec<Photo> = (0..60)
            .map(|_| {
                let e = 0.5 + rnd();
                let pairs = (0..150)
                    .map(|_| {
                        let c = [0.02 + 0.3 * rnd(), 0.02 + 0.3 * rnd(), 0.02 + 0.3 * rnd()];
                        let v = mat::apply(&d_true, &c.map(|x| x as f64)).map(|x| x as f32);
                        let t = v.map(|x| curve((e * x).max(0.0)).min(0.95));
                        [c[0], c[1], c[2], t[0], t[1], t[2]]
                    })
                    .collect();
                Photo {
                    make: "M".into(),
                    model: "B".into(),
                    style: "S".into(),
                    test: false,
                    pairs,
                }
            })
            .collect();
        let refs: Vec<&Photo> = photos.iter().collect();
        let (m, _) = fit_model(&refs, true);
        for (row, want) in m.d.iter().zip(&d_true) {
            for (v, w) in row.iter().zip(want) {
                assert!((v - w).abs() < 0.05, "D {:?}", m.d);
            }
        }
        assert!(error(&m, &refs) < error(&fit_model(&refs, false).0, &refs));
    }
}
