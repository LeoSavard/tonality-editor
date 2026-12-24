// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The frames' brightness and colour made to agree where they overlap: Tonalité for iPhone's `Photometric.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again. Each frame a gain, each lens its corners' fall-off (as the
//! log of it: a r² + b r⁴, r from the middle to the half diagonal), fitted together by least squares on the logs
//! of the luminance both frames see at the same points; then each frame a colour (one more gain for each of red,
//! green and blue: `coloured`) and, if asked, what that leaves taken out gently by each frame's own smooth
//! correction on a grid, for each of the three (`smoothed`). A frame taken when the light had changed (a screen
//! lighting a room, a cloud over the sun) is brought to the others, in brightness and in colour.
//!
//! The samples are gathered a pair of frames at a time on every core and kept in the phone's order: the sums over
//! them are the phone's sums.

use super::colours::{self, Sight};
use super::frame::Frame;
use super::picture::LUMA;
use super::steady;
use rayon::prelude::*;
use std::collections::BTreeMap;

/// The tone smoothing's grid: this many points each way over a frame, corners included.
pub const TONE_GRID: usize = 6;
/// The points of one grid.
pub const NODES: usize = TONE_GRID * TONE_GRID;

#[derive(Clone, Debug, Default)]
pub struct Photometric {
    /// Each frame's gain, as a log: its picture divided by exp(gain) matches the others'.
    pub gains: Vec<f64>,
    /// Each lens's fall-off, as the log: (a, b) of a r² + b r⁴.
    pub falloff: BTreeMap<String, (f64, f64)>,
    /// The farthest r² each lens's fall-off was measured at: beyond it the correction is held, never
    /// extrapolated.
    pub reach: BTreeMap<String, f64>,
    /// The samples the fit used, and its residual (log units).
    pub samples: usize,
    pub residual: f64,
    /// Each frame's colour (`coloured`): the logs of what its red, green and blue are divided by, besides its
    /// gain; empty, none.
    pub colour: Vec<[f64; 3]>,
    /// The tone smoothing: for each frame, its correction's log on the grid, red's grid, then green's, then
    /// blue's; empty, none.
    pub tone: Vec<Vec<f32>>,
}

/// One frame's correction with its lens looked up once: what a loop over a merge's pixels divides by.
pub struct Curve {
    gain: f64,
    falloff: (f64, f64),
    reach: f64,
    middle: (f64, f64),
    half2: f64,
    size: (f64, f64),
    /// The frame's colour; `None`, none.
    colour: Option<[f64; 3]>,
    /// Where the frame's three tone grids start among the tones; `None`, none.
    tone: Option<usize>,
}

impl Curve {
    /// What the red, green and blue of a pixel at (x, y) of the frame are divided by; `tones`: the fit's own, one
    /// frame after the other.
    #[inline(always)]
    pub fn factors(&self, x: f64, y: f64, tones: &[f32]) -> [f32; 3] {
        let (dx, dy) = (x + 0.5 - self.middle.0, y + 0.5 - self.middle.1);
        let r2 = ((dx * dx + dy * dy) / self.half2).min(self.reach);
        let log = self.gain + self.falloff.0 * r2 + self.falloff.1 * r2 * r2;
        if self.colour.is_none() && self.tone.is_none() {
            let f = steady::exp(log) as f32;
            return [f, f, f];
        }
        let mut more = self.colour.unwrap_or([0.0; 3]);
        if let Some(tone) = self.tone {
            let (g, n) = (TONE_GRID, NODES);
            let u = ((x + 0.5) / self.size.0).max(0.0).min(1.0) * (g - 1) as f64;
            let v = ((y + 0.5) / self.size.1).max(0.0).min(1.0) * (g - 1) as f64;
            let (u0, v0) = ((u as usize).min(g - 2), (v as usize).min(g - 2));
            let (fu, fv) = ((u - u0 as f64) as f32, (v - v0 as f64) as f32);
            let grid = |i: usize| -> f32 {
                let upper = tones[i] + (tones[i + 1] - tones[i]) * fu;
                let lower = tones[i + g] + (tones[i + g + 1] - tones[i + g]) * fu;
                upper + (lower - upper) * fv
            };
            let i = tone + v0 * g + u0;
            more = [
                more[0] + grid(i) as f64,
                more[1] + grid(i + n) as f64,
                more[2] + grid(i + 2 * n) as f64,
            ];
        }
        [
            steady::exp(log + more[0]) as f32,
            steady::exp(log + more[1]) as f32,
            steady::exp(log + more[2]) as f32,
        ]
    }
}

/// The four grid points around (x, y) in `view`, and their bilinear weights.
#[inline(always)]
fn tone_nodes(view: &Frame, x: f64, y: f64) -> [(usize, f32); 4] {
    let g = TONE_GRID;
    let u = ((x + 0.5) / view.picture.width as f64).max(0.0).min(1.0) * (g - 1) as f64;
    let v = ((y + 0.5) / view.picture.height as f64).max(0.0).min(1.0) * (g - 1) as f64;
    let (u0, v0) = ((u as usize).min(g - 2), (v as usize).min(g - 2));
    let (fu, fv) = ((u - u0 as f64) as f32, (v - v0 as f64) as f32);
    [
        (v0 * g + u0, (1.0 - fu) * (1.0 - fv)),
        (v0 * g + u0 + 1, fu * (1.0 - fv)),
        ((v0 + 1) * g + u0, (1.0 - fu) * fv),
        ((v0 + 1) * g + u0 + 1, fu * fv),
    ]
}

/// The squared distance from the middle, the half diagonal 1.
#[inline(always)]
fn radius2(v: &Frame, x: f64, y: f64) -> f64 {
    let (dx, dy) = (x + 0.5 - v.camera.cx, y + 0.5 - v.camera.cy);
    let half2 =
        (v.picture.width * v.picture.width + v.picture.height * v.picture.height) as f64 / 4.0;
    (dx * dx + dy * dy) / half2
}

/// The most the tone smoothing may change a point: a stop either way.
const TONE_LIMIT: f32 = std::f32::consts::LN_2;

/// A row of a least-squares problem: its unknowns' coefficients and its value.
type Row<T> = (Vec<(usize, T)>, T);

/// The pairs of frames, in the phone's order.
fn pairs(count: usize) -> Vec<(usize, usize)> {
    (0..count)
        .flat_map(|i| ((i + 1)..count).map(move |j| (i, j)))
        .collect()
}

/// Points of `a`'s second level `b` sees too, `about` of them at most over the frame: where in `a`, where in `b`,
/// and both luminances, neither dark nor near white, where a log means something.
fn seen_by_both(
    a: &Frame,
    b: &Frame,
    about: f64,
    mut each: impl FnMut((f64, f64), (f64, f64), f32, f32),
) {
    let (la, lb) = (
        &a.levels[1.min(a.levels.len() - 1)],
        &b.levels[1.min(b.levels.len() - 1)],
    );
    let step = ((((la.width * la.height) as f64 / about).sqrt()) as usize).max(1);
    for y in (step / 2..la.height).step_by(step) {
        for x in (step / 2..la.width).step_by(step) {
            let (px, py) = (
                (x as f64 + 0.5) * la.scale - 0.5,
                (y as f64 + 0.5) * la.scale - 0.5,
            );
            let Some(q) = b.project(a.direction(px, py)) else {
                continue;
            };
            let Some(vb) = lb.sample((q.0 + 0.5) / lb.scale - 0.5, (q.1 + 0.5) / lb.scale - 0.5)
            else {
                continue;
            };
            let va = la.values[y * la.width + x];
            if !(va > 0.01 && vb > 0.01 && va < 0.8 && vb < 0.8) {
                continue;
            }
            each((px, py), q, va, vb);
        }
    }
}

impl Photometric {
    pub fn none(count: usize) -> Photometric {
        Photometric {
            gains: vec![0.0; count],
            ..Default::default()
        }
    }

    /// What the luminance of a pixel at (x, y) of frame `i` is divided by: where its red, green and blue are each
    /// divided by their own (`factors`), the three weighed as a luminance weighs them.
    #[inline(always)]
    pub fn factor(&self, i: usize, view: &Frame, x: f64, y: f64) -> f32 {
        let (log, more) = self.logs(i, view, x, y);
        let Some(more) = more else {
            return steady::exp(log) as f32;
        };
        steady::exp(
            log + LUMA[0] as f64 * more[0] + LUMA[1] as f64 * more[1] + LUMA[2] as f64 * more[2],
        ) as f32
    }

    /// What the red, green and blue of a pixel at (x, y) of frame `i` are divided by.
    #[inline(always)]
    pub fn factors(&self, i: usize, view: &Frame, x: f64, y: f64) -> [f32; 3] {
        let (log, more) = self.logs(i, view, x, y);
        let Some(more) = more else {
            let f = steady::exp(log) as f32;
            return [f, f, f];
        };
        [
            steady::exp(log + more[0]) as f32,
            steady::exp(log + more[1]) as f32,
            steady::exp(log + more[2]) as f32,
        ]
    }

    /// The log of what frame `i` is divided by at (x, y): its gain and its lens's fall-off, and what its colour
    /// and its tones add for red, green and blue; `None`, nothing.
    #[inline(always)]
    fn logs(&self, i: usize, view: &Frame, x: f64, y: f64) -> (f64, Option<[f64; 3]>) {
        let log = self.plain(i, view, x, y);
        if self.colour.is_empty() && self.tone.is_empty() {
            return (log, None);
        }
        let mut more = if self.colour.is_empty() {
            [0.0; 3]
        } else {
            self.colour[i]
        };
        if !self.tone.is_empty() {
            let mut t = [0.0f32; 3];
            for (k, w) in tone_nodes(view, x, y) {
                t[0] += w * self.tone[i][k];
                t[1] += w * self.tone[i][NODES + k];
                t[2] += w * self.tone[i][2 * NODES + k];
            }
            more = [
                more[0] + t[0] as f64,
                more[1] + t[1] as f64,
                more[2] + t[2] as f64,
            ];
        }
        (log, Some(more))
    }

    /// The log of frame `i`'s gain and its lens's fall-off at (x, y).
    #[inline(always)]
    fn plain(&self, i: usize, view: &Frame, x: f64, y: f64) -> f64 {
        let (a, b) = self.falloff.get(&view.lens).copied().unwrap_or((0.0, 0.0));
        let r2 =
            radius2(view, x, y).min(self.reach.get(&view.lens).copied().unwrap_or(f64::INFINITY));
        self.gains[i] + a * r2 + b * r2 * r2
    }

    /// Every frame's `Curve`, and the tone grids they read, one after the other.
    pub fn curves(&self, frames: &[Frame]) -> (Vec<Curve>, Vec<f32>) {
        let curves = frames
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let (w, h) = (v.picture.width, v.picture.height);
                Curve {
                    gain: self.gains[i],
                    falloff: self.falloff.get(&v.lens).copied().unwrap_or((0.0, 0.0)),
                    reach: self.reach.get(&v.lens).copied().unwrap_or(f64::INFINITY),
                    middle: (v.camera.cx, v.camera.cy),
                    half2: (w * w + h * h) as f64 / 4.0,
                    size: (w as f64, h as f64),
                    colour: self.colour.get(i).copied(),
                    tone: (!self.tone.is_empty()).then_some(i * 3 * NODES),
                }
            })
            .collect();
        (curves, self.tone.iter().flatten().copied().collect())
    }

    /// Each frame's colour found (`colour`): for each of red, green and blue, what the gains and the fall-off
    /// leave of the frames' differences at `sights`, as one more gain a frame. Light that changed between frames
    /// changes their colour too: with a gain alone such a frame is a patch of another colour in the picture. Least
    /// squares on the logs, twelve times over, each sample weighed by how near the fit before it is (Cauchy's
    /// weight, from no colour at all): the fit settles on what most samples say. Of the frames that share places,
    /// the middle one of each colour keeps none.
    pub fn coloured(&self, frames: &[Frame], sights: &[Sight]) -> Photometric {
        let mut out = self.clone();
        out.colour = vec![];
        if !(frames.len() >= 2 && sights.len() >= 20 * frames.len()) {
            return out;
        }
        let mut shares = vec![false; frames.len()];
        for s in sights {
            shares[s.a] = true;
            shares[s.b] = true;
        }
        // Red's for every frame, then green's, then blue's.
        let mut found: Vec<Vec<f64>> = Vec::with_capacity(3);
        for c in 0..3 {
            let rows: Vec<Row<f64>> = sights
                .par_iter()
                .map(|s| {
                    let value = s.apart(c) - self.plain(s.a, &frames[s.a], s.pa.0, s.pa.1)
                        + self.plain(s.b, &frames[s.b], s.pb.0, s.pb.1);
                    (vec![(s.a, 1.0), (s.b, -1.0)], value)
                })
                .collect();
            let mut x = vec![0.0f64; frames.len()];
            for _ in 0..12 {
                let errors: Vec<f64> = rows
                    .iter()
                    .map(|(coef, value)| value - coef.iter().fold(0.0, |s, (k, c)| s + c * x[*k]))
                    .collect();
                // How far off a sample still counts for half: the middle error's size, as a deviation, between
                // 0.04 and 0.15.
                let sizes: Vec<f64> = errors.iter().map(|e| e.abs()).collect();
                let scale = (1.4826 * middle(&sizes)).max(0.04).min(0.15);
                let weighed: Vec<Row<f64>> = rows
                    .iter()
                    .zip(&errors)
                    .map(|((coef, value), e)| {
                        let w = (1.0 / (1.0 + (e / scale) * (e / scale))).sqrt();
                        (coef.iter().map(|(k, c)| (*k, c * w)).collect(), value * w)
                    })
                    .collect();
                let Some(next) = solve(&weighed.iter().collect::<Vec<_>>(), frames.len()) else {
                    return out;
                };
                x = next;
            }
            let sharing: Vec<f64> = (0..frames.len())
                .filter(|i| shares[*i])
                .map(|i| x[i])
                .collect();
            let level = middle(&sharing);
            found.push(
                (0..frames.len())
                    .map(|i| if shares[i] { x[i] - level } else { 0.0 })
                    .collect(),
            );
        }
        out.colour = (0..frames.len())
            .map(|i| [found[0][i], found[1][i], found[2][i]])
            .collect();
        out
    }

    /// A tone smoothing pass over this fit: what the gains, the fall-off and the colours leave of the frames'
    /// differences where they overlap, taken out gently by each frame's own smooth correction for each of red,
    /// green and blue. Least squares on the logs, each grid point held to its neighbours and towards none, by
    /// conjugate gradients.
    pub fn smoothed(&self, frames: &[Frame]) -> Photometric {
        self.smoothed_at(frames, &colours::sights(frames, 2500))
    }

    pub fn smoothed_at(&self, frames: &[Frame], sights: &[Sight]) -> Photometric {
        let (g, nodes) = (TONE_GRID, NODES);
        let n = frames.len() * nodes;
        let mut grids: Vec<Vec<f32>> = vec![vec![]; frames.len()];
        for c in 0..3 {
            // Samples: each a pair of points, one in each frame, where both see the same place.
            let rows: Vec<Row<f32>> = sights
                .par_iter()
                .filter_map(|s| {
                    let (a, b) = (&frames[s.a], &frames[s.b]);
                    let d = s.apart(c) - self.plain(s.a, a, s.pa.0, s.pa.1)
                        + self.plain(s.b, b, s.pb.0, s.pb.1)
                        - if self.colour.is_empty() {
                            0.0
                        } else {
                            self.colour[s.a][c] - self.colour[s.b][c]
                        };
                    // A difference this large is something that moved, not a tone.
                    if !(d.abs() < 0.5) {
                        return None;
                    }
                    let mut coef = Vec::with_capacity(8);
                    coef.extend(tone_nodes(a, s.pa.0, s.pa.1).map(|(k, w)| (s.a * nodes + k, w)));
                    coef.extend(tone_nodes(b, s.pb.0, s.pb.1).map(|(k, w)| (s.b * nodes + k, -w)));
                    Some((coef, d as f32))
                })
                .collect();
            if rows.len() < 2 * nodes {
                return self.clone();
            }
            // Each grid point held to its neighbours (smoothness) as strongly as a tenth of the samples a point
            // has, and towards none by a hundredth.
            let per_node = (rows.len() * 8) as f32 / n as f32;
            let (smooth, ridge) = ((per_node * 0.1).max(1.0), (per_node * 0.01).max(0.1));
            let normal = |x: &[f32]| -> Vec<f32> {
                let mut out = vec![0.0f32; n];
                for (coef, _) in &rows {
                    let mut ax = 0.0f32;
                    for (k, c) in coef {
                        ax += c * x[*k];
                    }
                    for (k, c) in coef {
                        out[*k] += c * ax;
                    }
                }
                for f in 0..frames.len() {
                    for v in 0..g {
                        for u in 0..g {
                            let k = f * nodes + v * g + u;
                            out[k] += ridge * x[k];
                            if u + 1 < g {
                                let d = smooth * (x[k] - x[k + 1]);
                                out[k] += d;
                                out[k + 1] -= d;
                            }
                            if v + 1 < g {
                                let d = smooth * (x[k] - x[k + g]);
                                out[k] += d;
                                out[k + g] -= d;
                            }
                        }
                    }
                }
                out
            };
            let mut rhs = vec![0.0f32; n];
            for (coef, value) in &rows {
                for (k, c) in coef {
                    rhs[*k] += c * value;
                }
            }
            // Conjugate gradients from none.
            let mut x = vec![0.0f32; n];
            let (mut r, mut p) = (rhs.clone(), rhs);
            let mut rr = r.iter().fold(0.0f32, |s, v| s + v * v);
            let stop = rr * 1e-8;
            for _ in 0..300 {
                if !(rr > stop) {
                    break;
                }
                let ap = normal(&p);
                let pap = p.iter().zip(&ap).fold(0.0f32, |s, (p, ap)| s + p * ap);
                if !(pap > 0.0) {
                    break;
                }
                let alpha = rr / pap;
                for k in 0..n {
                    x[k] += alpha * p[k];
                    r[k] -= alpha * ap[k];
                }
                let next = r.iter().fold(0.0f32, |s, v| s + v * v);
                let beta = next / rr;
                for k in 0..n {
                    p[k] = r[k] + beta * p[k];
                }
                rr = next;
            }
            for (f, grid) in grids.iter_mut().enumerate() {
                grid.extend((0..nodes).map(|k| x[f * nodes + k].max(-TONE_LIMIT).min(TONE_LIMIT)));
            }
        }
        let mut out = self.clone();
        out.tone = grids;
        out
    }

    /// The fit, `reference` keeping a gain of 1; or, `level`, the middle one of the frames' gains: a panorama's
    /// frames are one exposure, and the frame the others are placed from is no more the right one than its
    /// neighbours (taken when the light was down, every other frame was brought down to it). Without enough
    /// overlap, no change. A lens's fall-off is believed from 3 stops down to half a stop up at the farthest point
    /// measured; a fit beyond is a fit of something else (parallax, a lamp, moving things): gains alone instead.
    pub fn fit(frames: &[Frame], reference: usize, level: bool) -> Photometric {
        let fitted = Self::fit_with(frames, reference, &lenses_to_fit(frames, reference), level);
        if fitted.falloff.is_empty() {
            return fitted;
        }
        let believable = (-3.0 * std::f64::consts::LN_2)..=(0.5 * std::f64::consts::LN_2);
        for (lens, (a, b)) in &fitted.falloff {
            let r2 = fitted.reach.get(lens).copied().unwrap_or(1.0);
            if !believable.contains(&(a * r2 + b * r2 * r2)) {
                return Self::fit_with(frames, reference, &[], level);
            }
        }
        fitted
    }

    fn fit_with(frames: &[Frame], reference: usize, lenses: &[String], level: bool) -> Photometric {
        let fit_falloff = !lenses.is_empty();
        // Unknowns: a gain for each frame but the reference, then a and b for each lens.
        let gain_index = |i: usize| -> Option<usize> {
            (i != reference).then(|| if i < reference { i } else { i - 1 })
        };
        let n_gains = frames.len() - 1;
        let unknowns = n_gains + if fit_falloff { 2 * lenses.len() } else { 0 };
        if unknowns == 0 {
            return Self::none(frames.len());
        }
        let lens_index = |name: &str| lenses.iter().position(|l| l == name);
        // Each pair's rows, and the farthest each of its two frames' lenses was measured at.
        let gathered: Vec<(Vec<Row<f64>>, f64, f64)> = pairs(frames.len())
            .into_par_iter()
            .map(|(i, j)| {
                let (a, b) = (&frames[i], &frames[j]);
                let (li, lj) = (lens_index(&a.lens), lens_index(&b.lens));
                let mut rows: Vec<Row<f64>> = vec![];
                let (mut far_a, mut far_b) = (0.0f64, 0.0f64);
                seen_by_both(a, b, 1500.0, |p, q, va, vb| {
                    let (ra, rb) = (radius2(a, p.0, p.1), radius2(b, q.0, q.1));
                    let mut coef: Vec<(usize, f64)> = Vec::with_capacity(6);
                    if let Some(gi) = gain_index(i) {
                        coef.push((gi, 1.0));
                    }
                    if let Some(gj) = gain_index(j) {
                        coef.push((gj, -1.0));
                    }
                    if let Some(li) = li {
                        coef.push((n_gains + 2 * li, ra));
                        coef.push((n_gains + 2 * li + 1, ra * ra));
                        far_a = far_a.max(ra);
                    }
                    if let Some(lj) = lj {
                        coef.push((n_gains + 2 * lj, -rb));
                        coef.push((n_gains + 2 * lj + 1, -rb * rb));
                        far_b = far_b.max(rb);
                    }
                    rows.push((coef, steady::ln(va as f64) - steady::ln(vb as f64)));
                });
                (rows, far_a, far_b)
            })
            .collect();
        let mut rows: Vec<Row<f64>> = vec![];
        let mut reach_of: BTreeMap<String, f64> = BTreeMap::new();
        // The frames that share a place with another.
        let mut shares = vec![false; frames.len()];
        for ((i, j), (pair, far_a, far_b)) in pairs(frames.len()).into_iter().zip(gathered) {
            if pair.is_empty() {
                continue;
            }
            shares[i] = true;
            shares[j] = true;
            for (frame, far) in [(i, far_a), (j, far_b)] {
                let lens = &frames[frame].lens;
                if lens_index(lens).is_some() {
                    let reach = reach_of.entry(lens.clone()).or_insert(0.0);
                    *reach = reach.max(far);
                }
            }
            rows.extend(pair);
        }
        if rows.len() < 20 * unknowns {
            return Self::none(frames.len());
        }
        // Least squares twice, the second without the samples far off the first (a moving thing, a misplaced
        // edge).
        let mut keep: Vec<&Row<f64>> = rows.iter().collect();
        let mut solution = vec![0.0f64; unknowns];
        let mut residual = 0.0;
        for pass in 0..2 {
            let Some(x) = solve(&keep, unknowns) else {
                return Self::none(frames.len());
            };
            let errors: Vec<f64> = keep
                .iter()
                .map(|(coef, value)| value - coef.iter().fold(0.0, |s, (k, c)| s + c * x[*k]))
                .collect();
            solution = x;
            residual =
                (errors.iter().fold(0.0, |s, e| s + e * e) / errors.len().max(1) as f64).sqrt();
            if pass == 0 {
                let limit = (3.0 * residual).max(0.02);
                keep = keep
                    .into_iter()
                    .zip(&errors)
                    .filter(|(_, e)| e.abs() < limit)
                    .map(|(r, _)| r)
                    .collect();
            }
        }
        let mut gains = vec![0.0f64; frames.len()];
        for (i, gain) in gains.iter_mut().enumerate() {
            if let Some(g) = gain_index(i) {
                *gain = solution[g];
            }
        }
        if level {
            let sharing: Vec<f64> = (0..frames.len())
                .filter(|i| shares[*i])
                .map(|i| gains[i])
                .collect();
            let level = middle(&sharing);
            for i in (0..frames.len()).filter(|i| shares[*i]) {
                gains[i] -= level;
            }
        }
        let mut falloff = BTreeMap::new();
        if fit_falloff {
            for (k, lens) in lenses.iter().enumerate() {
                falloff.insert(
                    lens.clone(),
                    (solution[n_gains + 2 * k], solution[n_gains + 2 * k + 1]),
                );
            }
        }
        reach_of.retain(|lens, _| falloff.contains_key(lens));
        Photometric {
            gains,
            falloff,
            reach: reach_of,
            samples: keep.len(),
            residual,
            colour: vec![],
            tone: vec![],
        }
    }
}

/// The middle one of `values`: of an even number, the mean of the two in the middle.
fn middle(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut s = values.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if s.len() % 2 == 1 {
        s[s.len() / 2]
    } else {
        (s[s.len() / 2 - 1] + s[s.len() / 2]) / 2.0
    }
}

/// The lenses whose fall-off the frames can tell: all when one lens has two frames, else all but the reference's
/// (frames of different lenses all looking one way share their middles, and only how the lenses differ can be
/// found).
fn lenses_to_fit(frames: &[Frame], reference: usize) -> Vec<String> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for f in frames {
        *counts.entry(&f.lens).or_insert(0) += 1;
    }
    let twice = counts.values().any(|c| *c >= 2);
    counts
        .keys()
        .filter(|lens| twice || **lens != frames[reference].lens)
        .map(|lens| lens.to_string())
        .collect()
}

/// Least squares by the normal equations, a little ridge to keep a lens's fall-off finite where no overlap says.
fn solve(rows: &[&Row<f64>], n: usize) -> Option<Vec<f64>> {
    let (mut a, mut b) = (vec![0.0f64; n * n], vec![0.0f64; n]);
    for (coef, value) in rows {
        for (i, ci) in coef {
            b[*i] += ci * value;
            for (j, cj) in coef {
                a[i * n + j] += ci * cj;
            }
        }
    }
    for i in 0..n {
        a[i * n + i] += 1e-6 * rows.len() as f64;
    }
    // Gaussian elimination with partial pivoting: the first of the largest.
    for c in 0..n {
        let mut p = c;
        for r in (c + 1)..n {
            if a[p * n + c].abs() < a[r * n + c].abs() {
                p = r;
            }
        }
        if !(a[p * n + c].abs() > 1e-12) {
            return None;
        }
        if p != c {
            for k in 0..n {
                a.swap(c * n + k, p * n + k);
            }
            b.swap(c, p);
        }
        for r in (c + 1)..n {
            let f = a[r * n + c] / a[c * n + c];
            if f == 0.0 {
                continue;
            }
            for k in c..n {
                a[r * n + k] -= f * a[c * n + k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0.0f64; n];
    for r in (0..n).rev() {
        let mut s = b[r];
        for k in (r + 1)..n {
            s -= a[r * n + k] * x[k];
        }
        x[r] = s / a[r * n + r];
    }
    Some(x)
}
