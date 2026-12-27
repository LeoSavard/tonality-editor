// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The frames' brightness and colour made to agree where they overlap: Tonalité for iPhone's `Photometric.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again. Each frame a gain, each lens its corners' fall-off (as the
//! log of it: a r² + b r⁴, r from the middle to the half diagonal), fitted together by least squares on the logs
//! of the luminance both frames see at the same points; then each frame a colour (one more gain for each of red,
//! green and blue: `coloured`) and, if asked, what that leaves taken out gently by each frame's own smooth
//! correction on a grid, for each of the three (`smoothed_at`). A frame taken when the light had changed (a screen
//! lighting a room, a cloud over the sun) is brought to the others, in brightness and in colour.
//!
//! All three read the same places (`colours::sights`), each believed by its light, and settle on what most of them
//! say. The places are kept in the phone's order: the sums over them are the phone's sums.

use super::colours::Sight;
use super::frame::Frame;
use super::picture::LUMA;
use super::steady;
use super::tones::Tones;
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

/// The most the tone smoothing may change a point: two stops either way.
const TONE_LIMIT: f32 = 2.0 * std::f32::consts::LN_2;

/// One sample of a fit: `coef`'s unknowns make `value`, believed by `weight`.
struct Row {
    coef: Vec<(usize, f64)>,
    value: f64,
    weight: f64,
}

impl Row {
    /// What the unknowns `x` leave of its value.
    #[inline(always)]
    fn left(&self, x: &[f64]) -> f64 {
        self.value - self.coef.iter().fold(0.0, |s, (k, c)| s + c * x[*k])
    }
}

/// How far off a sample still counts for half (Cauchy's weight): the middle error's size, as a deviation, between
/// 0.04 and 0.15.
pub(super) fn spread(errors: &[f64]) -> f64 {
    let sizes: Vec<f64> = errors.iter().map(|e| e.abs()).collect();
    (1.4826 * middle(&sizes)).max(0.04).min(0.15)
}

/// Least squares twelve times over, each row weighed by its own weight and by how near the fit before it is: what
/// most rows say. With it its residual, of the rows as weighed at the end.
fn settle(rows: &[Row], unknowns: usize) -> Option<(Vec<f64>, f64)> {
    let mut x = vec![0.0f64; unknowns];
    let mut residual = 0.0;
    for _ in 0..12 {
        let errors: Vec<f64> = rows.par_iter().map(|r| r.left(&x)).collect();
        let scale = spread(&errors);
        let weights: Vec<f64> = rows
            .iter()
            .zip(&errors)
            .map(|(r, e)| r.weight / (1.0 + (e / scale) * (e / scale)))
            .collect();
        x = solve(rows, &weights, unknowns)?;
        let (mut sum, mut all) = (0.0, 0.0);
        for (r, w) in rows.iter().zip(&weights) {
            let left = r.left(&x);
            sum += w * left * left;
            all += w;
        }
        residual = if all > 0.0 { (sum / all).sqrt() } else { 0.0 };
    }
    Some((x, residual))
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
    /// changes their colour too: with a gain alone such a frame is a patch of another colour in the picture. Each
    /// sample is weighed by its light and by how near the fit before it is (`settle`): the fit settles on what most
    /// samples say. Of the frames that share places, the middle one of each colour keeps none.
    pub fn coloured(&self, frames: &[Frame], sights: &[Sight]) -> Photometric {
        let mut out = self.clone();
        out.colour = vec![];
        if !(frames.len() >= 2 && sights.len() >= 20 * frames.len()) {
            return out;
        }
        let shares = sharing(frames.len(), sights);
        // Red's for every frame, then green's, then blue's.
        let mut found: Vec<Vec<f64>> = Vec::with_capacity(3);
        for c in 0..3 {
            let rows: Vec<Row> = sights
                .par_iter()
                .map(|s| Row {
                    coef: vec![(s.a, 1.0), (s.b, -1.0)],
                    value: s.apart(c) - self.plain(s.a, &frames[s.a], s.pa.0, s.pa.1)
                        + self.plain(s.b, &frames[s.b], s.pb.0, s.pb.1),
                    weight: s.weight(c),
                })
                .collect();
            let Some((x, _)) = settle(&rows, frames.len()) else {
                return out;
            };
            let level = middle_of(&x, &shares);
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
    /// green and blue. A phone's own raw needs it: the lens's fall-off is corrected in it before an app has it, and
    /// by less in a dark direction than in a bright one, whatever is held. Each sample is weighed as the colours'
    /// are, each grid point held to its neighbours and towards none (`Tones`).
    pub fn smoothed_at(&self, frames: &[Frame], sights: &[Sight]) -> Photometric {
        if sights.len() < 2 * NODES {
            return self.clone();
        }
        let system = Tones::new(frames, sights);
        let mut grids: Vec<Vec<f32>> = vec![vec![]; frames.len()];
        for c in 0..3 {
            let values: Vec<f64> = sights
                .par_iter()
                .map(|s| {
                    s.apart(c) - self.plain(s.a, &frames[s.a], s.pa.0, s.pa.1)
                        + self.plain(s.b, &frames[s.b], s.pb.0, s.pb.1)
                        - if self.colour.is_empty() {
                            0.0
                        } else {
                            self.colour[s.a][c] - self.colour[s.b][c]
                        }
                })
                .collect();
            let weights: Vec<f64> = sights.iter().map(|s| s.weight(c)).collect();
            let x = system.settle(&values, &weights);
            for (f, grid) in grids.iter_mut().enumerate() {
                grid.extend(
                    x[f * NODES..(f + 1) * NODES]
                        .iter()
                        .map(|t| (*t as f32).max(-TONE_LIMIT).min(TONE_LIMIT)),
                );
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
    /// `sights`: the places the frames share, each believed by its light.
    ///
    /// Frames exposed each on its own (`Frame::exposure`) begin from what their exposures gave them: what is fitted,
    /// and levelled, is what is left. So the picture is as bright as the reference exposure made it, however many
    /// frames were given more light or less, and a frame that shares no place with another still has its own.
    pub fn fit(frames: &[Frame], sights: &[Sight], reference: usize, level: bool) -> Photometric {
        let lenses = lenses_to_fit(frames, reference);
        let fitted = Self::fit_with(frames, sights, reference, &lenses, level);
        if fitted.falloff.is_empty() {
            return fitted;
        }
        let believable = (-3.0 * std::f64::consts::LN_2)..=(0.5 * std::f64::consts::LN_2);
        for (lens, (a, b)) in &fitted.falloff {
            let r2 = fitted.reach.get(lens).copied().unwrap_or(1.0);
            if !believable.contains(&(a * r2 + b * r2 * r2)) {
                return Self::fit_with(frames, sights, reference, &[], level);
            }
        }
        fitted
    }

    fn fit_with(
        frames: &[Frame],
        sights: &[Sight],
        reference: usize,
        lenses: &[String],
        level: bool,
    ) -> Photometric {
        // Unknowns: a gain for each frame, then a and b for each lens.
        let n_gains = frames.len();
        let unknowns = n_gains + 2 * lenses.len();
        let known = || Photometric {
            gains: frames.iter().map(|f| f.exposure).collect(),
            ..Self::none(n_gains)
        };
        if !(n_gains >= 2 && sights.len() >= 20 * unknowns) {
            return known();
        }
        // Each frame's lens among those fitted.
        let lens_of: Vec<Option<usize>> = frames
            .iter()
            .map(|f| lenses.iter().position(|l| *l == f.lens))
            .collect();
        let mut far = vec![0.0f64; lenses.len()];
        let mut rows: Vec<Row> = Vec::with_capacity(sights.len());
        for s in sights {
            let ra = radius2(&frames[s.a], s.pa.0, s.pa.1);
            let rb = radius2(&frames[s.b], s.pb.0, s.pb.1);
            let mut coef = Vec::with_capacity(6);
            coef.extend([(s.a, 1.0), (s.b, -1.0)]);
            if let Some(li) = lens_of[s.a] {
                coef.extend([(n_gains + 2 * li, ra), (n_gains + 2 * li + 1, ra * ra)]);
                far[li] = far[li].max(ra);
            }
            if let Some(lj) = lens_of[s.b] {
                coef.extend([(n_gains + 2 * lj, -rb), (n_gains + 2 * lj + 1, -rb * rb)]);
                far[lj] = far[lj].max(rb);
            }
            rows.push(Row {
                coef,
                value: s.apart(3) - (frames[s.a].exposure - frames[s.b].exposure),
                weight: s.weight(3),
            });
        }
        let Some((solution, residual)) = settle(&rows, unknowns) else {
            return known();
        };
        // The others' against the reference's; or against the middle one of those that share places.
        let shares = sharing(n_gains, sights);
        let zero = if level {
            middle_of(&solution, &shares)
        } else {
            solution[reference]
        };
        let gains = (0..n_gains)
            .map(|i| frames[i].exposure + if shares[i] { solution[i] - zero } else { 0.0 })
            .collect();
        let mut falloff = BTreeMap::new();
        let mut reach = BTreeMap::new();
        for (k, lens) in lenses.iter().enumerate() {
            let at = n_gains + 2 * k;
            falloff.insert(lens.clone(), (solution[at], solution[at + 1]));
            // A lens no shared place was seen through has none.
            if lens_of
                .iter()
                .zip(&shares)
                .any(|(l, s)| *l == Some(k) && *s)
            {
                reach.insert(lens.clone(), far[k]);
            }
        }
        Photometric {
            gains,
            falloff,
            reach,
            samples: sights.len(),
            residual,
            colour: vec![],
            tone: vec![],
        }
    }
}

/// The frames that share a place with another.
fn sharing(count: usize, sights: &[Sight]) -> Vec<bool> {
    let mut shares = vec![false; count];
    for s in sights {
        shares[s.a] = true;
        shares[s.b] = true;
    }
    shares
}

/// The middle one of what the frames that share places have in `x`.
fn middle_of(x: &[f64], shares: &[bool]) -> f64 {
    let sharing: Vec<f64> = shares
        .iter()
        .zip(x)
        .filter(|(s, _)| **s)
        .map(|(_, x)| *x)
        .collect();
    middle(&sharing)
}

/// The middle one of `values`: of an even number, the mean of the two in the middle.
pub(super) fn middle(values: &[f64]) -> f64 {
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

/// Least squares by the normal equations, each row by its weight in `weights`, a little ridge to keep a lens's
/// fall-off finite where no overlap says.
fn solve(rows: &[Row], weights: &[f64], n: usize) -> Option<Vec<f64>> {
    let (mut a, mut b) = (vec![0.0f64; n * n], vec![0.0f64; n]);
    for (row, weight) in rows.iter().zip(weights) {
        let w = weight.sqrt();
        let value = row.value * w;
        for (i, ci) in &row.coef {
            let ci = ci * w;
            b[*i] += ci * value;
            for (j, cj) in &row.coef {
                a[i * n + j] += ci * (cj * w);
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
