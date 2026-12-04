// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Rendering pipelines compared on the cameras: how close each structure can come to a camera's JPEG with its
//! parameters fitted, where Tonalité's output departs from the cameras stage by stage, and how each structure behaves
//! when pushed far from a camera's look.
//!
//! Every pipeline maps Tonalité's colorimetric colour `c` (linear Display P3, from `crate::matrix::centre_of`) at a
//! per-photo exposure `e` to a displayed colour, through a white-preserving 3×3 `D` (optional) and one monotone
//! curve `T`, plus what is particular to it:
//!
//! - `lum`: `T` on luminance, RGB scaled by the ratio (Tonalité's structure: hue and channel ratios kept).
//! - `rgb`: `T` on R, G and B each (the classic camera curve).
//! - `rgb-hue`: `T` per channel, the hue held (the DNG specification's method; the tone pad's X at 1).
//! - `pad`: Tonalité's tone pad: `lum` and `rgb-hue` mixed by X, then bright colours toward white by Y.
//! - `perceptual`: `T` on luminance, then chroma scaled in OKLab by a curve of output lightness (a path to white).
//! - `rgb+hue`: `rgb`, then a hue-dependent stage in OKLCh (per hue: a hue shift, a chroma scale, a lightness
//!   shift) — where looks such as film simulations live.
//! - `table`: `rgb` with `D`, then a 17³ table fitted on what is left (the upper bound of a global mapping).
//!
//! All are fitted the same way: Levenberg–Marquardt on the encoded error, numerical derivatives, the curve kept
//! monotone by construction, alternating with each photo's exposure. One photo in five is held out; it gets only its
//! own exposure. Distances are mean OKLab ΔE ×100 per held-out photo, on the centre of the frame.

use crate::analyse::Record;
use crate::colour;
use crate::fit::{is_test, style_of};
use crate::grid::Lut;
use crate::matrix;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use tonality_color::camera::SourceSpace;
use tonality_color::mat;

const KN: usize = 33;
const XLO: f32 = -12.0;
const XHI: f32 = 4.0;
const HUE_BINS: usize = 12;
const PATH_KNOTS: usize = 10;
const MIN_GROUP: usize = 200;
const TRAIN_PHOTOS: usize = 800;
const TRAIN_PIXELS: usize = 80;
const TEST_PHOTOS: usize = 500;
const OUTER: usize = 6;
const LM_STEPS: usize = 3;

type Pair = matrix::Pair;

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub enum Kind {
    Lum,
    Rgb,
    RgbHue,
    Pad,
    Perceptual,
    RgbPlusHue,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Lum => "lum",
            Kind::Rgb => "rgb",
            Kind::RgbHue => "rgb-hue",
            Kind::Pad => "pad",
            Kind::Perceptual => "perceptual",
            Kind::RgbPlusHue => "rgb+hue",
        }
    }
}

fn luma(p: [f32; 3]) -> f32 {
    0.2290 * p[0] + 0.6917 * p[1] + 0.0793 * p[2]
}

fn softplus(x: f64) -> f64 {
    if x > 30.0 { x } else { (1.0 + x.exp()).ln() }
}

fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

fn knot_x(k: usize) -> f32 {
    XLO + k as f32 * (XHI - XLO) / (KN - 1) as f32
}

/// Parameters: `D`'s six free entries, the curve's increments, then the pipeline's own.
#[derive(Clone)]
pub struct Params {
    pub kind: Kind,
    pub v: Vec<f64>,
    /// Derived: the curve's knot values.
    y: [f32; KN],
    d: [[f32; 3]; 3],
}

impl Params {
    fn new(kind: Kind) -> Self {
        let mut v = vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut prev = 0.0f64;
        for k in 0..KN {
            let y = (knot_x(k).exp2() as f64).min(1.0);
            let d = (y - prev).max(1e-6);
            v.push((d.exp() - 1.0).max(1e-9).ln());
            prev = y;
        }
        match kind {
            Kind::Pad => v.extend([0.0, -4.0]),
            Kind::Perceptual => v.extend(std::iter::repeat_n(0.0, PATH_KNOTS)),
            Kind::RgbPlusHue => v.extend(std::iter::repeat_n(0.0, 3 * HUE_BINS)),
            _ => {}
        }
        let mut p = Params {
            kind,
            v,
            y: [0.0; KN],
            d: [[0.0; 3]; 3],
        };
        p.derive();
        p
    }

    fn derive(&mut self) {
        let mut acc = 0.0f64;
        for k in 0..KN {
            acc += softplus(self.v[6 + k]);
            self.y[k] = acc as f32;
        }
        let v = &self.v;
        self.d = [
            [v[0] as f32, v[1] as f32, (1.0 - v[0] - v[1]) as f32],
            [v[2] as f32, v[3] as f32, (1.0 - v[2] - v[3]) as f32],
            [v[4] as f32, v[5] as f32, (1.0 - v[4] - v[5]) as f32],
        ];
    }

    fn extra(&self, i: usize) -> f64 {
        self.v[6 + KN + i]
    }

    fn curve(&self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        let pos = (x.log2() - XLO) / (XHI - XLO) * (KN - 1) as f32;
        if pos <= 0.0 {
            return self.y[0] * x / XLO.exp2();
        }
        if pos >= (KN - 1) as f32 {
            return self.y[KN - 1];
        }
        let k = pos as usize;
        let f = pos - k as f32;
        self.y[k] * (1.0 - f) + self.y[k + 1] * f
    }

    /// Displayed linear P3 for colorimetric `c` at exposure `e`.
    pub fn forward(&self, c: [f32; 3], e: f32) -> [f32; 3] {
        let v = colour::apply(&self.d, c).map(|x| x * e);
        let out = match self.kind {
            Kind::Lum => lum(self, v),
            Kind::Rgb => v.map(|x| self.curve(x)),
            Kind::RgbHue => hue_hold(v, v.map(|x| self.curve(x))),
            Kind::Pad => {
                let a = lum(self, v);
                let b = hue_hold(v, v.map(|x| self.curve(x)));
                let x = sigmoid(self.extra(0)) as f32;
                let m = [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * x);
                to_white(m, sigmoid(self.extra(1)) as f32)
            }
            Kind::Perceptual => {
                let t = lum(self, v);
                let lab = oklab(t);
                let k = path(self, lab[0]);
                from_oklab([lab[0], lab[1] * k, lab[2] * k])
            }
            Kind::RgbPlusHue => hue_stage(self, v.map(|x| self.curve(x))),
        };
        out.map(|x| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
    }
}

fn lum(p: &Params, v: [f32; 3]) -> [f32; 3] {
    let y = luma(v);
    if y <= 1e-9 {
        return [0.0; 3];
    }
    let s = p.curve(y) / y;
    v.map(|x| x * s)
}

/// The DNG specification's RGB tone curve method, as `shaders/develop/tone.wgsl` has it.
fn hue_hold(c: [f32; 3], o: [f32; 3]) -> [f32; 3] {
    let hi = c[0].max(c[1]).max(c[2]);
    let lo = c[0].min(c[1]).min(c[2]);
    if hi - lo < 1e-7 {
        return o;
    }
    let ohi = o[0].max(o[1]).max(o[2]);
    let olo = o[0].min(o[1]).min(o[2]);
    c.map(|x| olo + (ohi - olo) * (x - lo) / (hi - lo))
}

/// `tone_to_white`, as the shader has it.
fn to_white(c: [f32; 3], amount: f32) -> [f32; 3] {
    let y = luma(c).max(0.0);
    let t = ((colour::encode(y.min(1.0)) - 0.5) / 0.5).clamp(0.0, 1.0);
    let up = t * t * (3.0 - 2.0 * t);
    c.map(|x| x + (y - x) * amount * up)
}

/// Chroma scale by output lightness (OKLab L, 0…1): a curve of `PATH_KNOTS` knots, exp of each.
fn path(p: &Params, l: f32) -> f32 {
    let pos = (l.clamp(0.0, 1.0) * (PATH_KNOTS - 1) as f32).min((PATH_KNOTS - 1) as f32 - 1e-4);
    let k = pos as usize;
    let f = pos - k as f32;
    let a = p.extra(k) as f32;
    let b = p.extra(k + 1) as f32;
    (a + (b - a) * f).exp()
}

/// Per hue (OKLCh): a hue shift, a chroma scale and a lightness shift, interpolated around the circle; the lightness
/// shift weighed by chroma, so neutrals stay put.
fn hue_stage(p: &Params, c: [f32; 3]) -> [f32; 3] {
    let lab = oklab(c);
    let ch = (lab[1] * lab[1] + lab[2] * lab[2]).sqrt();
    if ch < 1e-5 {
        return c;
    }
    let h = lab[2].atan2(lab[1]);
    let pos = (h / std::f32::consts::TAU).rem_euclid(1.0) * HUE_BINS as f32;
    let k = pos as usize % HUE_BINS;
    let k1 = (k + 1) % HUE_BINS;
    let f = pos - pos.floor();
    let at = |base: usize| p.extra(base + k) as f32 * (1.0 - f) + p.extra(base + k1) as f32 * f;
    let (dh, ds, dl) = (at(0) * 0.5, at(HUE_BINS), at(2 * HUE_BINS) * 0.1);
    let w = ch / (ch + 0.03);
    let (h2, c2) = (h + dh * w, ch * ds.exp());
    from_oklab([lab[0] + dl * w, c2 * h2.cos(), c2 * h2.sin()])
}

const XYZ_TO_LMS: mat::M3 = [
    [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
    [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
    [0.048_200_301_2, 0.264_366_269_1, 0.633_851_707_0],
];

/// Display P3 → OKLab's LMS, and back.
type LmsPair = ([[f32; 3]; 3], [[f32; 3]; 3]);

fn p3_to_lms() -> &'static LmsPair {
    static M: std::sync::OnceLock<LmsPair> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let m = mat::mul(
            &XYZ_TO_LMS,
            &mat::inverse(&SourceSpace::DisplayP3.xyz_to_rgb()),
        );
        (
            m.map(|r| r.map(|v| v as f32)),
            mat::inverse(&m).map(|r| r.map(|v| v as f32)),
        )
    })
}

fn oklab(c: [f32; 3]) -> [f32; 3] {
    colour::oklab_p3(c)
}

fn from_oklab(lab: [f32; 3]) -> [f32; 3] {
    let l_ = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m_ = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s_ = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];
    let lms = [l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_];
    colour::apply(&p3_to_lms().1, lms)
}

struct Shot<'a> {
    pairs: &'a [Pair],
}

fn sq_error(p: &Params, pairs: &[Pair], e: f32) -> f64 {
    pairs
        .iter()
        .map(|q| {
            let o = p.forward([q[0], q[1], q[2]], e);
            (0..3)
                .map(|i| ((colour::encode(o[i]) - colour::encode(q[3 + i])) as f64).powi(2))
                .sum::<f64>()
        })
        .sum()
}

fn best_exposure(p: &Params, pairs: &[Pair], start: f32) -> f32 {
    let (mut a, mut b) = (start.log2() - 3.0, start.log2() + 3.0);
    let g = 0.618_034_f32;
    let f = |l: f32| sq_error(p, pairs, l.exp2());
    let (mut c, mut d) = (b - g * (b - a), a + g * (b - a));
    let (mut fc, mut fd) = (f(c), f(d));
    for _ in 0..20 {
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

fn threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

fn exposures(p: &Params, shots: &[Shot], start: &[f32]) -> Vec<f32> {
    let chunk = shots.len().div_ceil(threads()).max(1);
    let mut out = vec![1.0; shots.len()];
    std::thread::scope(|s| {
        for ((sh, st), o) in shots
            .chunks(chunk)
            .zip(start.chunks(chunk))
            .zip(out.chunks_mut(chunk))
        {
            s.spawn(move || {
                for ((x, e0), e) in sh.iter().zip(st).zip(o.iter_mut()) {
                    *e = best_exposure(p, x.pairs, *e0);
                }
            });
        }
    });
    out
}

/// All residuals (encoded, target − model) for the shots at their exposures, in a fixed order.
fn residuals(p: &Params, shots: &[Shot], e: &[f32]) -> Vec<f32> {
    let chunk = shots.len().div_ceil(threads()).max(1);
    let parts: Vec<Vec<f32>> = std::thread::scope(|s| {
        let hs: Vec<_> = shots
            .chunks(chunk)
            .zip(e.chunks(chunk))
            .map(|(sh, ee)| {
                s.spawn(move || {
                    let mut r = Vec::new();
                    for (x, &ep) in sh.iter().zip(ee) {
                        for q in x.pairs {
                            let o = p.forward([q[0], q[1], q[2]], ep);
                            for i in 0..3 {
                                r.push(colour::encode(q[3 + i]) - colour::encode(o[i]));
                            }
                        }
                    }
                    r
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    parts.concat()
}

fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for i in 0..n {
        let piv = (i..n).max_by(|&x, &y| a[x][i].abs().total_cmp(&a[y][i].abs()))?;
        if a[piv][i].abs() < 1e-14 {
            return None;
        }
        a.swap(i, piv);
        b.swap(i, piv);
        for r in i + 1..n {
            let f = a[r][i] / a[i][i];
            if f == 0.0 {
                continue;
            }
            let (head, tail) = a.split_at_mut(r);
            for (x, y) in tail[0][i..].iter_mut().zip(&head[i][i..]) {
                *x -= f * y;
            }
            b[r] -= f * b[i];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|c| a[i][c] * x[c]).sum();
        x[i] = (b[i] - s) / a[i][i];
    }
    Some(x)
}

/// Levenberg–Marquardt on the free parameters (all but `D` when `fix_d`).
fn lm(p: &mut Params, shots: &[Shot], e: &[f32], fix_d: bool, lambda: &mut f64) {
    let free: Vec<usize> = (0..p.v.len()).filter(|&j| !(fix_d && j < 6)).collect();
    let r0 = residuals(p, shots, e);
    let cost0: f64 = r0.iter().map(|v| (*v as f64).powi(2)).sum();
    // Jacobian of the model's encoded output (= −∂r), column by column.
    let cols: Vec<Vec<f32>> = free
        .iter()
        .map(|&j| {
            let mut q = p.clone();
            let h = 1e-3;
            q.v[j] += h;
            q.derive();
            let r1 = residuals(&q, shots, e);
            r0.iter()
                .zip(&r1)
                .map(|(a, b)| (a - b) / h as f32)
                .collect()
        })
        .collect();
    let n = free.len();
    let mut jtj = vec![vec![0.0f64; n]; n];
    let mut jtr = vec![0.0f64; n];
    for a in 0..n {
        for b in a..n {
            let s: f64 = cols[a]
                .iter()
                .zip(&cols[b])
                .map(|(x, y)| (*x as f64) * (*y as f64))
                .sum();
            jtj[a][b] = s;
            jtj[b][a] = s;
        }
        jtr[a] = cols[a]
            .iter()
            .zip(&r0)
            .map(|(x, r)| (*x as f64) * (*r as f64))
            .sum();
    }
    for _ in 0..6 {
        let mut a = jtj.clone();
        for i in 0..n {
            a[i][i] += *lambda * jtj[i][i].max(1e-9);
        }
        let Some(step) = solve(a, jtr.clone()) else {
            *lambda *= 10.0;
            continue;
        };
        let mut q = p.clone();
        for (k, &j) in free.iter().enumerate() {
            q.v[j] += step[k];
        }
        q.derive();
        let cost: f64 = residuals(&q, shots, e)
            .iter()
            .map(|v| (*v as f64).powi(2))
            .sum();
        if cost < cost0 {
            *p = q;
            *lambda = (*lambda * 0.3).max(1e-7);
            return;
        }
        *lambda *= 10.0;
    }
}

fn fit(kind: Kind, shots: &[Shot], fix_d: bool, start: Option<&Params>) -> Params {
    let mut p = start.cloned().unwrap_or_else(|| Params::new(kind));
    if p.kind != kind {
        let mut q = Params::new(kind);
        q.v[..6 + KN].copy_from_slice(&p.v[..6 + KN]);
        q.derive();
        p = q;
    }
    let mut e = vec![1.0f32; shots.len()];
    let mut lambda = 1e-2;
    for it in 0..OUTER {
        if it > 0 {
            e = exposures(&p, shots, &e);
            let mut logs: Vec<f32> = e.iter().map(|v| v.log2()).collect();
            logs.sort_by(f32::total_cmp);
            let k = logs[logs.len() / 2].exp2();
            e.iter_mut().for_each(|v| *v /= k);
        }
        for _ in 0..LM_STEPS {
            lm(&mut p, shots, &e, fix_d, &mut lambda);
        }
    }
    p
}

/// Mean ΔE per photo, each at its own best exposure.
fn error_of(
    f: impl Fn([f32; 3], f32) -> [f32; 3] + Sync,
    sq: impl Fn(&[Pair], f32) -> f64 + Sync,
    shots: &[Shot],
) -> f64 {
    let chunk = shots.len().div_ceil(threads()).max(1);
    let total: f64 = std::thread::scope(|s| {
        let hs: Vec<_> = shots
            .chunks(chunk)
            .map(|sh| {
                let (f, sq) = (&f, &sq);
                s.spawn(move || {
                    sh.iter()
                        .map(|x| {
                            // Golden search on this photo's exposure under `sq`.
                            let (mut a, mut b) = (-4.0f32, 4.0f32);
                            let g = 0.618_034_f32;
                            let (mut c, mut d) = (b - g * (b - a), a + g * (b - a));
                            let (mut fc, mut fd) = (sq(x.pairs, c.exp2()), sq(x.pairs, d.exp2()));
                            for _ in 0..24 {
                                if fc < fd {
                                    b = d;
                                    d = c;
                                    fd = fc;
                                    c = b - g * (b - a);
                                    fc = sq(x.pairs, c.exp2());
                                } else {
                                    a = c;
                                    c = d;
                                    fc = fd;
                                    d = a + g * (b - a);
                                    fd = sq(x.pairs, d.exp2());
                                }
                            }
                            let e = ((a + b) / 2.0).exp2();
                            x.pairs
                                .iter()
                                .map(|q| {
                                    let o = f([q[0], q[1], q[2]], e);
                                    colour::delta_e(
                                        o.map(colour::encode),
                                        [q[3], q[4], q[5]].map(colour::encode),
                                    ) as f64
                                })
                                .sum::<f64>()
                                / x.pairs.len() as f64
                        })
                        .sum::<f64>()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    total / shots.len().max(1) as f64
}

fn error(p: &Params, shots: &[Shot]) -> f64 {
    error_of(
        |c, e| p.forward(c, e),
        |pairs, e| sq_error(p, pairs, e),
        shots,
    )
}

/// Behaviour away from a camera's look, on synthetic colours (no photos): for six hues and a skin tone at moderate
/// chroma, an exposure ramp from −3 to +6 stops through the pipeline.
#[derive(Serialize, Clone)]
pub struct Behaviour {
    /// Largest hue drift (degrees, OKLab) while the output is below L 0.9.
    pub hue_drift: f64,
    /// Chroma left at +6 stops, as a share of the ramp's most: 0 is a clean path to white.
    pub chroma_at_top: f64,
    /// Mean chroma change when the curve's contrast is raised by half around grey.
    pub chroma_with_contrast: f64,
}

fn behaviour(p: &Params) -> Behaviour {
    let colours: [[f32; 3]; 7] = [
        [0.30, 0.10, 0.08],
        [0.25, 0.22, 0.05],
        [0.08, 0.25, 0.08],
        [0.06, 0.20, 0.25],
        [0.06, 0.09, 0.32],
        [0.24, 0.08, 0.26],
        [0.30, 0.18, 0.13],
    ];
    let (mut drift, mut top, mut sat) = (0f64, 0f64, 0f64);
    // The same pipeline with its curve steepened ×1.5 in log around grey.
    let mut steep = p.clone();
    let g = (0..400)
        .map(|i| XLO + i as f32 * (XHI - XLO) / 400.0)
        .find(|l| p.curve(l.exp2()) >= 0.18)
        .unwrap_or(-2.5);
    for (k, y) in steep.y.iter_mut().enumerate().take(KN) {
        let x = (knot_x(k) - g) * 1.5 + g;
        *y = p.curve(x.exp2());
    }
    for c0 in colours {
        let y0 = luma(c0);
        let base = c0.map(|v| v * 0.18 / y0);
        let lab0 = oklab(p.forward(base, 1.0));
        let h0 = lab0[2].atan2(lab0[1]);
        let mut cmax = 0f64;
        let mut s = -3.0f32;
        let mut last_c = 0.0;
        while s <= 6.0 {
            let o = oklab(p.forward(base.map(|v| v * s.exp2()), 1.0));
            let ch = ((o[1] * o[1] + o[2] * o[2]) as f64).sqrt();
            cmax = cmax.max(ch);
            if o[0] < 0.9 && ch > 0.02 {
                let mut d = (o[2].atan2(o[1]) - h0) as f64;
                d = (d + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                    - std::f64::consts::PI;
                drift = drift.max(d.abs().to_degrees());
            }
            last_c = ch;
            s += 0.25;
        }
        top += last_c / cmax.max(1e-9);
        let chroma = |q: &Params| {
            let o = oklab(q.forward(base, 1.0));
            ((o[1] * o[1] + o[2] * o[2]) as f64).sqrt()
        };
        sat += chroma(&steep) / chroma(p).max(1e-9) - 1.0;
    }
    Behaviour {
        hue_drift: drift,
        chroma_at_top: top / 7.0,
        chroma_with_contrast: sat / 7.0,
    }
}

#[derive(Serialize)]
struct GroupOut {
    camera: String,
    style: String,
    photos: usize,
    held_out: usize,
    /// The discrepancy, stage by stage (held-out mean ΔE).
    tonalite_as_is: f64,
    tonalite_exposure_matched: f64,
    camera_curve_on_luminance: f64,
    per_channel_curve: f64,
    with_matrix: f64,
    with_hue_stage: f64,
    with_table: f64,
    per_photo_floor: f64,
    /// Each pipeline fitted with D: held-out ΔE.
    pipelines: BTreeMap<String, f64>,
    /// The pad's fitted position (X: per-channel share, Y: toward white).
    pad: [f64; 2],
    /// Neutral rendering: the camera's mean OKLab a and b (×100) where Tonalité's colour is neutral.
    neutral_ab: [f64; 2],
    /// The hue stage (`rgb+hue`), per hue bin from OKLab's hue 0° in steps of 30°: hue shift (degrees), chroma
    /// scale, lightness shift (OKLab L ×100), each at full chroma.
    hue_stage: Vec<[f64; 3]>,
    /// The perceptual pipeline's chroma scale at output lightness 0, 1/9, … 1.
    path_to_white: Vec<f64>,
}

pub fn run(out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(out.join("images.jsonl")).context("no images.jsonl")?;
    let records: Vec<Record> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let records: Vec<Record> = match std::env::var("CAMFIT_ONLY") {
        Ok(m) => records
            .into_iter()
            .filter(|r| r.model.contains(&m))
            .collect(),
        Err(_) => records,
    };
    println!(
        "pipelines: reading the centres of {} records",
        records.len()
    );
    struct Item {
        key: (String, String),
        test: bool,
        camera: Vec<Pair>,
        render: Vec<Pair>,
    }
    let chunk = records.len().div_ceil(threads()).max(1);
    let mut items: Vec<Item> = Vec::new();
    std::thread::scope(|s| {
        let hs: Vec<_> = records
            .chunks(chunk)
            .map(|rs| {
                s.spawn(move || {
                    rs.iter()
                        .filter_map(|r| {
                            let c = matrix::centre_of(out, r)?;
                            let mut model = r.model.clone();
                            if model == "ZV-1"
                                && c.tone
                                    .get("Calibration")
                                    .is_some_and(|v| v.starts_with("1181"))
                            {
                                model = "ZV-1 (after its service)".into();
                            }
                            Some(Item {
                                key: (model, style_of(r)),
                                test: is_test(&r.id),
                                camera: c.camera,
                                render: c.render,
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in hs {
            items.extend(h.join().unwrap());
        }
    });
    let mut groups: BTreeMap<(String, String), Vec<&Item>> = BTreeMap::new();
    for it in &items {
        groups.entry(it.key.clone()).or_default().push(it);
    }
    groups.retain(|(_, s), v| v.len() >= MIN_GROUP && s != "Monochrome");
    println!("pipelines: {} photos, {} groups", items.len(), groups.len());

    let mut results = Vec::new();
    let mut reference: Option<(String, BTreeMap<String, Params>)> = None;
    for ((camera, style), its) in &groups {
        let pick = |test: bool, n: usize| -> Vec<&Item> {
            let v: Vec<&Item> = its.iter().copied().filter(|i| i.test == test).collect();
            let step = (v.len() as f64 / n as f64).max(1.0);
            (0..v.len().min(n))
                .map(|k| v[(k as f64 * step) as usize])
                .collect()
        };
        let train = pick(false, TRAIN_PHOTOS);
        let test = pick(true, TEST_PHOTOS);
        let thin: Vec<Vec<Pair>> = train
            .iter()
            .map(|i| {
                i.camera
                    .iter()
                    .step_by((i.camera.len() / TRAIN_PIXELS).max(1))
                    .copied()
                    .collect()
            })
            .collect();
        let thin_render: Vec<Vec<Pair>> = train
            .iter()
            .map(|i| {
                i.render
                    .iter()
                    .step_by((i.render.len() / TRAIN_PIXELS).max(1))
                    .copied()
                    .collect()
            })
            .collect();
        let shots: Vec<Shot> = thin.iter().map(|p| Shot { pairs: p }).collect();
        let render_shots: Vec<Shot> = thin_render.iter().map(|p| Shot { pairs: p }).collect();
        let test_shots: Vec<Shot> = test.iter().map(|i| Shot { pairs: &i.camera }).collect();

        // 0: Tonalité's render as it is, against the camera.
        let as_is = test
            .iter()
            .map(|i| {
                i.render
                    .iter()
                    .zip(&i.camera)
                    .map(|(r, c)| {
                        colour::delta_e(
                            [r[3], r[4], r[5]].map(colour::encode),
                            [c[3], c[4], c[5]].map(colour::encode),
                        ) as f64
                    })
                    .sum::<f64>()
                    / i.camera.len() as f64
            })
            .sum::<f64>()
            / test.len().max(1) as f64;
        // 1: Tonalité's own curve and structure (fitted to its render), each photo's exposure matched to the camera.
        let tonalite = fit(Kind::Lum, &render_shots, true, None);
        let matched = error(&tonalite, &test_shots);
        // 2–4: the camera's curve on luminance; per channel; with the matrix.
        let lum_cam = fit(Kind::Lum, &shots, true, Some(&tonalite));
        let rgb_nod = fit(Kind::Rgb, &shots, true, Some(&lum_cam));
        let mut fitted: BTreeMap<String, Params> = BTreeMap::new();
        let rgb = fit(Kind::Rgb, &shots, false, Some(&rgb_nod));
        for kind in [
            Kind::Lum,
            Kind::RgbHue,
            Kind::Pad,
            Kind::Perceptual,
            Kind::RgbPlusHue,
        ] {
            let start = if kind == Kind::Lum { &lum_cam } else { &rgb };
            fitted.insert(kind.name().into(), fit(kind, &shots, false, Some(start)));
        }
        fitted.insert("rgb".into(), rgb.clone());
        let mut pipelines: BTreeMap<String, f64> = fitted
            .iter()
            .map(|(k, p)| (k.clone(), error(p, &test_shots)))
            .collect();

        // The table: on what `rgb` leaves, fitted on the training photos at their exposures.
        let e_train = exposures(&rgb, &shots, &vec![1.0; shots.len()]);
        let rgb_ref = &rgb;
        let table_pairs: Vec<([f32; 3], [f32; 3], f64)> = shots
            .iter()
            .zip(&e_train)
            .flat_map(|(s, &e)| {
                s.pairs.iter().map(move |q| {
                    let o = rgb_ref.forward([q[0], q[1], q[2]], e).map(colour::encode);
                    (o, [q[3], q[4], q[5]].map(colour::encode), 1.0)
                })
            })
            .collect();
        let table = Lut::fit(17, &table_pairs);
        let with_table = error_of(
            |c, e| {
                table
                    .eval(rgb.forward(c, e).map(colour::encode))
                    .map(colour::decode)
            },
            |pairs, e| sq_error(&rgb, pairs, e),
            &test_shots,
        );
        pipelines.insert("table".into(), with_table);

        // The floor: each held-out photo's own 9³ table on half its pixels, tested on the other half.
        let floor = test
            .iter()
            .map(|i| {
                let e = best_exposure(&rgb, &i.camera, 1.0);
                let pts: Vec<([f32; 3], [f32; 3])> = i
                    .camera
                    .iter()
                    .map(|q| {
                        (
                            rgb.forward([q[0], q[1], q[2]], e).map(colour::encode),
                            [q[3], q[4], q[5]].map(colour::encode),
                        )
                    })
                    .collect();
                let fit_on: Vec<([f32; 3], [f32; 3], f64)> =
                    pts.iter().step_by(2).map(|(a, b)| (*a, *b, 1.0)).collect();
                let own = Lut::fit(9, &fit_on);
                let other: Vec<f64> = pts
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .map(|(a, b)| colour::delta_e(own.eval(*a), *b) as f64)
                    .collect();
                other.iter().sum::<f64>() / other.len().max(1) as f64
            })
            .sum::<f64>()
            / test.len().max(1) as f64;

        // Neutral rendering: where Tonalité's colour is neutral, the camera's own a, b.
        let (mut sa, mut sb, mut n) = (0f64, 0f64, 0f64);
        for i in &test {
            for q in &i.camera {
                let l = oklab([q[0], q[1], q[2]]);
                if (l[1] * l[1] + l[2] * l[2]).sqrt() < 0.01 {
                    let t = oklab([q[3], q[4], q[5]]);
                    sa += t[1] as f64;
                    sb += t[2] as f64;
                    n += 1.0;
                }
            }
        }
        let pad = &fitted["pad"];
        let g = GroupOut {
            camera: camera.clone(),
            style: style.clone(),
            photos: its.len(),
            held_out: test.len(),
            tonalite_as_is: as_is,
            tonalite_exposure_matched: matched,
            camera_curve_on_luminance: error(&lum_cam, &test_shots),
            per_channel_curve: error(&rgb_nod, &test_shots),
            with_matrix: pipelines["rgb"],
            with_hue_stage: pipelines["rgb+hue"],
            with_table,
            per_photo_floor: floor,
            pad: [sigmoid(pad.extra(0)), sigmoid(pad.extra(1))],
            neutral_ab: [100.0 * sa / n.max(1.0), 100.0 * sb / n.max(1.0)],
            hue_stage: {
                let h = &fitted["rgb+hue"];
                (0..HUE_BINS)
                    .map(|k| {
                        [
                            (h.extra(k) * 0.5).to_degrees(),
                            h.extra(HUE_BINS + k).exp(),
                            h.extra(2 * HUE_BINS + k) * 10.0,
                        ]
                    })
                    .collect()
            },
            path_to_white: (0..PATH_KNOTS)
                .map(|k| fitted["perceptual"].extra(k).exp())
                .collect(),
            pipelines,
        };
        println!(
            "pipelines: {camera} · {style}: as is {:.2} → exposure {:.2} → camera curve {:.2} → per channel {:.2} → matrix {:.2} → hue stage {:.2} → table {:.2}; floor {:.2} | {}",
            g.tonalite_as_is,
            g.tonalite_exposure_matched,
            g.camera_curve_on_luminance,
            g.per_channel_curve,
            g.with_matrix,
            g.with_hue_stage,
            g.with_table,
            g.per_photo_floor,
            g.pipelines
                .iter()
                .map(|(k, v)| format!("{k} {v:.2}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if camera == "X100F" && style.contains("Provia") {
            reference = Some((format!("{camera} · {style}"), fitted));
        }
        results.push(g);
    }

    let behaviours: BTreeMap<String, Behaviour> = reference
        .as_ref()
        .map(|(_, f)| f.iter().map(|(k, p)| (k.clone(), behaviour(p))).collect())
        .unwrap_or_default();
    for (k, b) in &behaviours {
        println!(
            "pipelines: behaviour {k}: hue drift {:.1}°, chroma left at +6 stops {:.2}, chroma with more contrast {:+.2}",
            b.hue_drift, b.chroma_at_top, b.chroma_with_contrast
        );
    }
    let json = serde_json::json!({
        "groups": results,
        "behaviour_reference": reference.as_ref().map(|(n, _)| n.clone()),
        "behaviour": behaviours,
    });
    std::fs::write(
        out.join("pipelines.json"),
        serde_json::to_vec_pretty(&json)?,
    )?;
    println!("pipelines: wrote pipelines.json");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_round_trips_and_the_identity_pipeline_is_near_identity() {
        let c = [0.3, 0.2, 0.1];
        let back = from_oklab(oklab(c));
        for i in 0..3 {
            assert!((back[i] - c[i]).abs() < 1e-4, "{back:?}");
        }
        // A new `rgb` pipeline's curve is the identity up to white.
        let p = Params::new(Kind::Rgb);
        let o = p.forward([0.2, 0.1, 0.05], 1.0);
        assert!(
            (o[0] - 0.2).abs() < 0.01 && (o[2] - 0.05).abs() < 0.01,
            "{o:?}"
        );
    }

    #[test]
    fn a_curve_on_luminance_is_recovered() {
        // Photos made by `lum` with a known contrast curve: the fit should match them closely.
        let mut truth = Params::new(Kind::Lum);
        for (k, y) in truth.y.iter_mut().enumerate().take(KN) {
            let x = knot_x(k).exp2();
            *y = (x / (x + 0.2) * 1.2).min(1.0);
        }
        let mut seed = 3u64;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) as f32) / (1u64 << 31) as f32
        };
        let data: Vec<Vec<Pair>> = (0..40)
            .map(|_| {
                let e = 0.6 + 0.8 * rnd();
                (0..60)
                    .map(|_| {
                        let c = [0.02 + 0.4 * rnd(), 0.02 + 0.4 * rnd(), 0.02 + 0.4 * rnd()];
                        let t = truth.forward(c, e);
                        [c[0], c[1], c[2], t[0], t[1], t[2]]
                    })
                    .collect()
            })
            .collect();
        let shots: Vec<Shot> = data.iter().map(|p| Shot { pairs: p }).collect();
        let p = fit(Kind::Lum, &shots, true, None);
        assert!(error(&p, &shots) < 0.6, "{}", error(&p, &shots));
    }
}
