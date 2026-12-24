// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Frames made to meet along the seams: Tonalité for iPhone's `Meet.swift` (Packages/TonaliteKit/Sources/Stitch),
//! written again. The adjustment brings the frames together as wholes (a turn each, the lens, where the camera
//! stood before one surface, a warp of 8 × 8 points fitted to matches spread over each frame); a phone turned at
//! arm's length before things near and far leaves more than that holds, and whatever a seam cannot go around
//! shows twice or broken across it.
//!
//! So, once the seams are cut, the frames are compared where it counts: at places along each seam, a patch of one
//! frame is looked for in the other, both drawn through all the merge knows of them. What is found between them
//! is asked of the two frames' warps, half each, on a grid fine enough to follow it (29 × 29 points), as smooth as
//! the places allow and held to nothing elsewhere; then the seams are measured again, a few times in all. The
//! idea is Lin, Jiang, Cheong, Do and Lu's ("SEAGULL: seam-guided local alignment for parallax-tolerant image
//! stitching", ECCV 2016: align for the seam, not for the whole overlap), with the frames' warps of Zhang and Liu
//! ("Parallax-tolerant image stitching", CVPR 2014); the comparison is a normalised cross-correlation searched
//! coarse to fine (Lewis, "Fast normalized cross-correlation", Vision Interface 1995).
//!
//! What it cannot do: bring together a thing and what is behind it, or frames the adjustment left further apart
//! than the search looks. Those places are left as they were.
//!
//! Every sum is made in the phone's order and at its precision, with no sine or logarithm of its own: the contract
//! holds this to the phone's.

use super::frame::{self, EDGE, Frame};
use super::lens::Warp;
use super::photometric::Photometric;
use super::picture::LUMA;
use super::render::Plan;
use super::rotation::V3;
use super::seams::Seams;
use rayon::prelude::*;

#[derive(Clone, Debug)]
pub struct Options {
    /// The points a side of the grid a frame's warp is fitted on: 4 × 7 + 1, which holds the adjustment's 8 × 8
    /// exactly.
    pub nodes: usize,
    /// How far apart two frames are looked for, each way, pixels of the frames.
    pub search: usize,
    /// Half the side of the patch compared at full size, pixels of the frames.
    pub radius: usize,
    /// A place is measured about every this many pixels of the picture along a seam.
    pub spacing: usize,
    /// No point of a warp is moved further than this, pixels of the frame.
    pub cap: f64,
    /// How many times the seams are measured and the warps fitted.
    pub passes: usize,
    /// How much two neighbouring points of a warp are held together, and each point to nothing, against the pull
    /// of one place that is sure.
    pub smooth: f64,
    pub hold: f64,
    /// How far off a warp's fit a place counts for half, pixels of the frame.
    pub off: f64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            nodes: 29,
            search: 48,
            radius: 12,
            spacing: 18,
            cap: 48.0,
            passes: 3,
            smooth: 0.25,
            hold: 0.01,
            off: 4.0,
        }
    }
}

/// One place on a seam: the two frames, where (pixels of the picture), and how far from there `b` shows what `a`
/// shows there (pixels of the picture).
#[derive(Clone, Copy, Debug)]
struct Found {
    a: usize,
    b: usize,
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    /// The frames' pixels a pixel of the picture: what was found was looked for at the frames' own size.
    scale: f64,
    /// How much it counts, from 0 (barely told) to 1.
    worth: f64,
    /// The way it is known best (across the patch's main edge), of length one, and how well the other way is
    /// known against it, from 0 (an edge alone) to 1.
    axis: (f64, f64),
    across: f64,
}

impl Found {
    /// How far apart, pixels of the frames.
    fn apart(&self) -> f64 {
        (self.dx * self.dx + self.dy * self.dy).sqrt() * self.scale
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// The places looked at along the seams, and those where the two frames could be told apart or together.
    pub places: usize,
    pub measured: usize,
    /// How far apart the two frames were as the seams were cut, pixels of the frames: at the middle place, and at
    /// the place nine in ten are closer than.
    pub before: (f64, f64),
    /// The same in the end.
    pub after: (f64, f64),
    /// The largest displacement of a warp in the end, pixels of its frame.
    pub warped: f64,
}

impl Report {
    /// The phone's wording.
    pub fn notes(&self) -> String {
        if self.measured == 0 {
            return format!(
                "frames not moved at the seams: nothing to tell them by at {} places",
                self.places
            );
        }
        format!(
            "frames met at the seams: at {} places of {} they were {:.1} px apart (nine in ten under {:.1}), then \
             {:.1} ({:.1}); warped by up to {:.1} px",
            self.measured,
            self.places,
            self.before.0,
            self.before.1,
            self.after.0,
            self.after.1,
            self.warped
        )
    }
}

/// A place to measure: the two frames, and where in the picture.
type Place = (usize, usize, f64, f64);

/// `frames` moved to meet along `seams`, as cut through `plan` with the exposures `photometric` found. The seams'
/// own cells are not moved: whoever draws from them softens them again for the frames as they now are
/// (`Seams::decided`). `None` when `progress` answers false.
pub fn run(
    frames: &mut [Frame],
    plan: &Plan,
    seams: &Seams,
    photometric: &Photometric,
    options: &Options,
    progress: &(dyn Fn(f64) -> bool + Sync),
) -> Option<Report> {
    let mut report = Report::default();
    let places = places(seams, options.spacing);
    report.places = places.len();
    if places.is_empty() {
        return Some(report);
    }
    let spread = |found: &[Found]| -> (f64, f64) {
        let mut d: Vec<f64> = found.iter().map(Found::apart).collect();
        d.sort_by(|a, b| a.total_cmp(b));
        if d.is_empty() {
            return (0.0, 0.0);
        }
        (d[d.len() / 2], d[(d.len() - 1).min(d.len() * 9 / 10)])
    };
    for pass in 0..options.passes.max(1) {
        let found = measure(frames, &places, plan, photometric, options);
        if pass == 0 {
            (report.measured, report.before) = (found.len(), spread(&found));
        }
        if found.is_empty() {
            return Some(report);
        }
        fit(frames, &found, plan, options);
        if !progress((pass + 1) as f64 / (options.passes + 1) as f64) {
            return None;
        }
    }
    report.after = spread(&measure(frames, &places, plan, photometric, options));
    report.warped = frames
        .iter()
        .filter_map(|f| f.warp.as_ref().map(Warp::largest))
        .fold(0.0, f64::max);
    progress(1.0).then_some(report)
}

// Measuring

/// The places measured: the middles of the edges between two cells of the seams' grid given to two frames, row
/// after row (a cell's right edge, then its lower one), one in every few so that they are about `spacing` pixels
/// apart along a seam.
fn places(seams: &Seams, spacing: usize) -> Vec<Place> {
    let mut places = vec![];
    let (gw, gh, cell) = (seams.width, seams.height, seams.cell as f64);
    let every = ((spacing + seams.cell / 2) / seams.cell).max(1);
    let mut count = 0usize;
    for cy in 0..gh {
        for cx in 0..gw {
            let a = seams.labels[cy * gw + cx];
            if a < 0 {
                continue;
            }
            if cx + 1 < gw {
                let b = seams.labels[cy * gw + cx + 1];
                if b >= 0 && b != a {
                    if count.is_multiple_of(every) {
                        places.push((
                            a as usize,
                            b as usize,
                            (cx as f64 + 1.0) * cell - 0.5,
                            (cy as f64 + 0.5) * cell - 0.5,
                        ));
                    }
                    count += 1;
                }
            }
            if cy + 1 < gh {
                let b = seams.labels[(cy + 1) * gw + cx];
                if b >= 0 && b != a {
                    if count.is_multiple_of(every) {
                        places.push((
                            a as usize,
                            b as usize,
                            (cx as f64 + 0.5) * cell - 0.5,
                            (cy as f64 + 1.0) * cell - 0.5,
                        ));
                    }
                    count += 1;
                }
            }
        }
    }
    places
}

/// The small search's reduction, and how far apart (steps of the patch's lattice) a frame's own pixels are worked
/// out exactly: between, they are read off those.
const STEP: usize = 4;
const KNOT: usize = 8;

/// From 0 at `low` to 1 at `high`: what a thing barely over its threshold counts for. Nothing here is taken or
/// left at a threshold outright: two machines that differ in a last digit would then differ in a whole place.
#[inline(always)]
fn ramp(v: f64, low: f64, high: f64) -> f64 {
    ((v - low) / (high - low)).min(1.0).max(0.0)
}

/// How far apart the two frames are at each of `places`; the places where nothing tells are left out.
fn measure(
    frames: &[Frame],
    places: &[Place],
    plan: &Plan,
    photometric: &Photometric,
    options: &Options,
) -> Vec<Found> {
    let (curves, tones) = photometric.curves(frames);
    let (focal, origin) = (plan.focal, plan.origin);
    places
        .par_iter()
        .map(|&(a, b, px, py)| {
            // The patches' lattice: the frames' own pixels, as many to a pixel of the picture as the merge is
            // written smaller than its frames.
            let scale = ((frames[a].camera.focal / focal) as usize).max(1) as f64;
            // Frame `i`'s luminance, as the merge draws it, on the lattice out to ±`half` about the place:
            // `None` if the frame does not see all of it.
            let patch = |i: usize, half: usize| -> Option<Vec<f32>> {
                let v = &frames[i];
                let (w, h) = (v.picture.width as f64, v.picture.height as f64);
                // Where the frame has the lattice's knots.
                let cells = half.div_ceil(KNOT);
                let m = 2 * cells + 1;
                let mut at = vec![0.0f64; m * m * 2];
                for j in 0..m {
                    for i in 0..m {
                        let x = px + ((i as i64 - cells as i64) * KNOT as i64) as f64 / scale;
                        let y = py + ((j as i64 - cells as i64) * KNOT as i64) as f64 / scale;
                        let flat = plan.projection.direction(
                            (x + 0.5 - origin.0) / focal,
                            (y + 0.5 - origin.1) / focal,
                        )?;
                        let p = v.project(plan.middle.back(flat))?;
                        if !((p.0 + 0.5)
                            .min(w - 0.5 - p.0)
                            .min(p.1 + 0.5)
                            .min(h - 0.5 - p.1)
                            - EDGE
                            > 0.0)
                        {
                            return None;
                        }
                        at[(j * m + i) * 2] = p.0;
                        at[(j * m + i) * 2 + 1] = p.1;
                    }
                }
                // The frame's exposure and colour as they are at the place: over a patch they barely change.
                let centre = (cells * m + cells) * 2;
                let f = curves[i].factors(at[centre], at[centre + 1], &tones);
                let weight = [LUMA[0] / f[0], LUMA[1] / f[1], LUMA[2] / f[2]];
                let n = 2 * half + 1;
                let mut values = vec![0.0f32; n * n];
                for row in 0..n {
                    let ty = (row + cells * KNOT - half) as f64 / KNOT as f64;
                    let j = (ty as usize).min(m - 2);
                    let fy = ty - j as f64;
                    for column in 0..n {
                        let tx = (column + cells * KNOT - half) as f64 / KNOT as f64;
                        let i = (tx as usize).min(m - 2);
                        let fx = tx - i as f64;
                        let q = (j * m + i) * 2;
                        let below = q + 2 * m;
                        let upper_x = at[q] * (1.0 - fx) + at[q + 2] * fx;
                        let lower_x = at[below] * (1.0 - fx) + at[below + 2] * fx;
                        let upper_y = at[q + 1] * (1.0 - fx) + at[q + 3] * fx;
                        let lower_y = at[below + 1] * (1.0 - fx) + at[below + 3] * fx;
                        let c = v.picture.sample(
                            upper_x * (1.0 - fy) + lower_x * fy,
                            upper_y * (1.0 - fy) + lower_y * fy,
                        )?;
                        values[row * n + column] =
                            weight[0] * c[0] + weight[1] * c[1] + weight[2] * c[2];
                    }
                }
                Some(values)
            };
            matched(a, b, px, py, scale, options, &patch)
        })
        .collect::<Vec<Option<Found>>>()
        .into_iter()
        .flatten()
        .collect()
}

/// `p` (a square of side `n`) less its own mean over ±`r` about each value, for the square of side `m` whose
/// corner is at (`x0`, `y0`): what is finer than that, the slow light gone. The mean is of what the patch has:
/// fewer values at its edges.
fn fine(p: &[f32], n: usize, r: usize, x0: usize, y0: usize, m: usize) -> Vec<f32> {
    // Sums along the rows the square's means reach, then down them.
    let top = y0.saturating_sub(r);
    let bottom = (n - 1).min(y0 + m - 1 + r);
    let height = bottom - top + 1;
    let mut rows = vec![0.0f32; height * m];
    for v in 0..height {
        for u in 0..m {
            let x = x0 + u;
            let mut sum = 0.0f32;
            for k in x.saturating_sub(r)..=(n - 1).min(x + r) {
                sum += p[(top + v) * n + k];
            }
            rows[v * m + u] = sum;
        }
    }
    let mut out = vec![0.0f32; m * m];
    for v in 0..m {
        let y = y0 + v;
        let (first, last) = (y.saturating_sub(r), (n - 1).min(y + r));
        for u in 0..m {
            let x = x0 + u;
            let mut sum = 0.0f32;
            for k in first..=last {
                sum += rows[(k - top) * m + u];
            }
            let across = (n - 1).min(x + r) - x.saturating_sub(r) + 1;
            out[v * m + u] = p[y * n + x] - sum / (across * (last - first + 1)) as f32;
        }
    }
    out
}

/// A patch's mean and the mean of its squares about it.
fn moments(t: &[f32]) -> (f32, f32) {
    let n = t.len() as f32;
    let mut sum = 0.0f32;
    for v in t {
        sum += v;
    }
    let mean = sum / n;
    let mut squares = 0.0f32;
    for v in t {
        squares += (v - mean) * (v - mean);
    }
    (mean, squares / n)
}

/// How alike `t` (a square of side `nt`, its mean `tm` and spread `tv`) and the part of `s` (side `ns`) whose
/// corner is at (`ox`, `oy`) are: their correlation about their own means, from −1 to 1.
#[allow(clippy::too_many_arguments)]
fn score(
    t: &[f32],
    nt: usize,
    s: &[f32],
    ns: usize,
    ox: usize,
    oy: usize,
    tm: f32,
    tv: f32,
) -> f32 {
    let (mut sum, mut squares, mut cross) = (0.0f32, 0.0f32, 0.0f32);
    for v in 0..nt {
        let row = (oy + v) * ns + ox;
        for u in 0..nt {
            let q = s[row + u];
            sum += q;
            squares += q * q;
            cross += q * t[v * nt + u];
        }
    }
    let n = (nt * nt) as f32;
    let sm = sum / n;
    let sv = squares / n - sm * sm;
    if !(sv > 1e-12 && tv > 1e-12) {
        return -1.0;
    }
    (cross / n - sm * tm) / (sv * tv).sqrt()
}

/// `p` (side `n`, half side `r`) `STEP` times smaller: each value the mean of `STEP` × `STEP`, on a lattice through
/// the place.
fn small(p: &[f32], n: usize, r: usize) -> (Vec<f32>, usize) {
    let half = r / STEP;
    let m = 2 * half + 1;
    let mut out = vec![0.0f32; m * m];
    let (n, r, half, step) = (n as i64, r as i64, half as i64, STEP as i64);
    for v in 0..m {
        for u in 0..m {
            let (mut sum, mut count) = (0.0f32, 0.0f32);
            for dv in 0..step {
                for du in 0..step {
                    let uu = r + (u as i64 - half) * step + du - step / 2;
                    let vv = r + (v as i64 - half) * step + dv - step / 2;
                    if uu >= 0 && vv >= 0 && uu < n && vv < n {
                        sum += p[(vv * n + uu) as usize];
                        count += 1.0;
                    }
                }
            }
            out[v * m + u] = sum / count.max(1.0);
        }
    }
    (out, m)
}

/// How far from (x, y) `b` shows what `a` shows there. Both are drawn about the place (`patch`), `b` as far around
/// as the search goes; they are compared `STEP` times smaller over the whole search, then at full size around the
/// best. `None` where either frame does not see all of its patch, or nothing tells.
fn matched(
    a: usize,
    b: usize,
    x: f64,
    y: f64,
    scale: f64,
    options: &Options,
    patch: &dyn Fn(usize, usize) -> Option<Vec<f32>>,
) -> Option<Found> {
    let step = STEP as i64;
    // `a` out to twice the radius, so that its small patch is as wide as the full one; `b` the search further.
    let ra = options.radius * 2;
    let rb = ra + options.search;
    let (na, nb) = (2 * ra + 1, 2 * rb + 1);
    let pa = patch(a, ra)?;
    let mut total = 0.0f32;
    for v in &pa {
        total += v;
    }
    let level = total / pa.len() as f32;
    if !(level > 1e-5) {
        return None;
    }
    // Small, `a` first: a place with nothing in it is left before `b` is drawn at all.
    let (raw_a, ma) = small(&pa, na, ra);
    let sa = fine(&raw_a, ma, 3, 0, 0, ma);
    let (am, av) = moments(&sa);
    let mut worth = ramp((av.sqrt() / level) as f64, 0.01, 0.02);
    if !(worth > 0.0) {
        return None;
    }
    let pb = patch(b, rb)?;
    let (raw_b, mb) = small(&pb, nb, rb);
    let sb = fine(&raw_b, mb, 3, 0, 0, mb);
    let reach = ((mb - ma) / 2) as i64;
    let wide = (2 * reach + 1) as usize;
    let mut best: (f32, i64, i64) = (-2.0, 0, 0);
    let mut scores = vec![-2.0f32; wide * wide];
    for oy in 0..wide {
        for ox in 0..wide {
            let s = score(&sa, ma, &sb, mb, ox, oy, am, av);
            scores[oy * wide + ox] = s;
            if s > best.0 {
                best = (s, ox as i64 - reach, oy as i64 - reach);
            }
        }
    }
    // Inside the search (a best at its rim is only the nearest to something further), good, and clearly the best:
    // nothing two steps or more from it comes near (a thing that repeats, a fold among folds).
    if !(best.1.abs() < reach && best.2.abs() < reach) {
        return None;
    }
    let mut next = -2.0f32;
    for oy in 0..wide {
        for ox in 0..wide {
            if (ox as i64 - reach - best.1).abs() > 2 || (oy as i64 - reach - best.2).abs() > 2 {
                next = next.max(scores[oy * wide + ox]);
            }
        }
    }
    worth *= ramp(best.0 as f64, 0.5, 0.7) * ramp((best.0 - next) as f64, 0.1, 0.2);
    if !(worth > 0.0) {
        return None;
    }
    // Full size: the middle of `a`'s patch, around where the small ones said.
    let r = options.radius;
    let n = 2 * r + 1;
    let t = fine(&pa, na, 6, ra - r, ra - r, n);
    let (tm, tv) = moments(&t);
    worth *= ramp((tv.sqrt() / level) as f64, 0.01, 0.02);
    if !(worth > 0.0) {
        return None;
    }
    let around = step + 1;
    let side = n + 2 * around as usize;
    let cx = (rb - r) as i64 + best.1 * step - around;
    let cy = (rb - r) as i64 + best.2 * step - around;
    if !(cx >= 0 && cy >= 0 && cx as usize + side <= nb && cy as usize + side <= nb) {
        return None;
    }
    let window = fine(&pb, nb, 6, cx as usize, cy as usize, side);
    let span = (2 * around + 1) as usize;
    let mut top: (f32, i64, i64) = (-2.0, 0, 0);
    let mut surface = vec![-2.0f32; span * span];
    for oy in 0..span {
        for ox in 0..span {
            let s = score(&t, n, &window, side, ox, oy, tm, tv);
            surface[oy * span + ox] = s;
            if s > top.0 {
                top = (s, ox as i64 - around, oy as i64 - around);
            }
        }
    }
    worth *= ramp(top.0 as f64, 0.6, 0.9);
    if !(worth > 0.0) {
        return None;
    }
    // Between pixels: a parabola through the best and its two neighbours, each way.
    let at = |dx: i64, dy: i64| -> Option<f32> {
        (dx.abs() <= around && dy.abs() <= around)
            .then(|| surface[((dy + around) * span as i64 + dx + around) as usize])
    };
    let (mut sx, mut sy) = (0.0f64, 0.0f64);
    if let (Some(low), Some(high)) = (at(top.1 - 1, top.2), at(top.1 + 1, top.2)) {
        let curve = (low + high - 2.0 * top.0) as f64;
        if curve < -1e-6 {
            sx = (0.5 * (low - high) as f64 / curve).min(0.5).max(-0.5);
        }
    }
    if let (Some(low), Some(high)) = (at(top.1, top.2 - 1), at(top.1, top.2 + 1)) {
        let curve = (low + high - 2.0 * top.0) as f64;
        if curve < -1e-6 {
            sy = (0.5 * (low - high) as f64 / curve).min(0.5).max(-0.5);
        }
    }
    // The patch's gradients: the way it is known best, and how well the other.
    let (mut jxx, mut jxy, mut jyy) = (0.0f64, 0.0f64, 0.0f64);
    for v in 1..(n - 1) {
        for u in 1..(n - 1) {
            let gx = (t[v * n + u + 1] - t[v * n + u - 1]) as f64;
            let gy = (t[(v + 1) * n + u] - t[(v - 1) * n + u]) as f64;
            jxx += gx * gx;
            jxy += gx * gy;
            jyy += gy * gy;
        }
    }
    let (trace, det) = (jxx + jyy, jxx * jyy - jxy * jxy);
    let gap = (trace * trace / 4.0 - det).max(0.0).sqrt();
    let (l1, l2) = (trace / 2.0 + gap, (trace / 2.0 - gap).max(0.0));
    let mut axis = (1.0f64, 0.0f64);
    if jxy.abs() > 1e-12 * trace.max(1e-30) {
        let (ex, ey) = (l1 - jyy, jxy);
        let length = (ex * ex + ey * ey).sqrt();
        if length > 0.0 {
            axis = (ex / length, ey / length);
        }
    } else if jyy > jxx {
        axis = (0.0, 1.0);
    }
    let across = if l1 > 0.0 {
        (l2 / (0.1 * l1)).min(1.0)
    } else {
        0.0
    };
    Some(Found {
        a,
        b,
        x,
        y,
        dx: ((best.1 * step + top.1) as f64 + sx) / scale,
        dy: ((best.2 * step + top.2) as f64 + sy) / scale,
        scale,
        worth,
        axis,
        across,
    })
}

// Fitting

/// What one place asks of one frame's warp: at (x, y) of the frame, that much more displacement, known along
/// `axis` as surely as `along` and across it as `across`.
#[derive(Clone, Copy, Debug)]
struct Pull {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    axis: (f64, f64),
    along: f64,
    across: f64,
}

/// Each frame's warp moved by what the places it has along the seams ask: the two frames of a place meet half way.
fn fit(frames: &mut [Frame], found: &[Found], plan: &Plan, options: &Options) {
    let direction = |x: f64, y: f64| -> Option<V3> {
        plan.projection
            .direction(
                (x + 0.5 - plan.origin.0) / plan.focal,
                (y + 0.5 - plan.origin.1) / plan.focal,
            )
            .map(|d| plan.middle.back(d))
    };
    let mut pulls: Vec<Vec<Pull>> = vec![vec![]; frames.len()];
    for f in found {
        // At the picture's (x, y) + d / 2, `a` is to show what it has at (x, y), and `b` what it has at (x, y) + d.
        let (hx, hy) = (f.x + f.dx / 2.0, f.y + f.dy / 2.0);
        for (i, sx, sy) in [(f.a, f.x, f.y), (f.b, f.x + f.dx, f.y + f.dy)] {
            let v = &frames[i];
            let pull = (|| {
                let (dh, ds) = (direction(hx, hy)?, direction(sx, sy)?);
                let (qh, qs) = (v.project(dh)?, v.project(ds)?);
                // Where a pinhole draws the half-way place: a warp is read there.
                let from = frame::seen(dh, v.stand.as_ref())?;
                let p = frame::drawn(v.rotation.apply(from), &v.camera, &v.distortion)?;
                // The way it is known best, in the frame's own pixels.
                let mut axis = f.axis;
                if let Some(qe) =
                    direction(hx + 4.0 * f.axis.0, hy + 4.0 * f.axis.1).and_then(|de| v.project(de))
                {
                    let (ex, ey) = (qe.0 - qh.0, qe.1 - qh.1);
                    let length = (ex * ex + ey * ey).sqrt();
                    if length > 1e-9 {
                        axis = (ex / length, ey / length);
                    }
                }
                Some(Pull {
                    x: p.0,
                    y: p.1,
                    dx: qh.0 - qs.0,
                    dy: qh.1 - qs.1,
                    axis,
                    along: f.worth,
                    across: f.worth * f.across,
                })
            })();
            if let Some(pull) = pull {
                pulls[i].push(pull);
            }
        }
    }
    let n = options.nodes;
    let fitted: Vec<Option<Warp>> = frames
        .par_iter()
        .zip(&pulls)
        .map(|(v, pulls)| {
            let (w, h) = (v.picture.width as f64, v.picture.height as f64);
            let (mut dx, mut dy) = grid(pulls, n, w, h, options)?;
            // What the frame's warp is now, on this grid, and what the places add.
            if let Some(old) = &v.warp {
                for row in 0..n {
                    for column in 0..n {
                        let d = old.at(
                            column as f64 / (n - 1) as f64 * w - 0.5,
                            row as f64 / (n - 1) as f64 * h - 0.5,
                        );
                        dx[row * n + column] += d.0;
                        dy[row * n + column] += d.1;
                    }
                }
            }
            for k in 0..(n * n) {
                let d = (dx[k] * dx[k] + dy[k] * dy[k]).sqrt();
                if d > options.cap {
                    (dx[k], dy[k]) = (dx[k] * options.cap / d, dy[k] * options.cap / d);
                }
            }
            Warp::new(
                w,
                h,
                dx.iter().map(|v| *v as f32).collect(),
                dy.iter().map(|v| *v as f32).collect(),
            )
        })
        .collect();
    for (f, w) in frames.iter_mut().zip(fitted) {
        if let Some(w) = w {
            f.warp = Some(w);
        }
    }
}

/// A grid of `n` × `n` displacements as smooth as its pulls allow: a membrane, held a little to nothing, solved by
/// conjugate gradients (Hestenes and Stiefel, 1952), five times over with the pulls far off the fit counting less
/// (Cauchy's weight, `off` pixels its scale: a place that asks for something else altogether is all but left out).
/// `None` for too few pulls to say anything.
fn grid(
    pulls: &[Pull],
    n: usize,
    w: f64,
    h: f64,
    options: &Options,
) -> Option<(Vec<f64>, Vec<f64>)> {
    if !(pulls.len() >= 8) {
        return None;
    }
    let mut worth = 0.0f64;
    for s in pulls {
        worth += (s.along + s.across) / 2.0;
    }
    if !(worth >= 4.0) {
        return None;
    }
    let (count, size) = (n * n, 2 * n * n);
    let (smooth, hold, off2) = (options.smooth, options.hold, options.off * options.off);
    let corners: Vec<(usize, [f64; 4])> = pulls
        .iter()
        .map(|s| {
            let (u0, v0, fu, fv) = Warp::around(s.x, s.y, w, h, n);
            (
                v0 * n + u0,
                [
                    (1.0 - fu) * (1.0 - fv),
                    fu * (1.0 - fv),
                    (1.0 - fu) * fv,
                    fu * fv,
                ],
            )
        })
        .collect();
    let mut weights = vec![1.0f64; pulls.len()];
    let mut g = vec![0.0f64; size];
    // What a pull's four points have of `x`, and what it gives back to them of (fx, fy).
    let read = |k: usize, x: &[f64]| -> (f64, f64) {
        let (i, share) = corners[k];
        (
            share[0] * x[i] + share[1] * x[i + 1] + share[2] * x[i + n] + share[3] * x[i + n + 1],
            share[0] * x[count + i]
                + share[1] * x[count + i + 1]
                + share[2] * x[count + i + n]
                + share[3] * x[count + i + n + 1],
        )
    };
    let give = |k: usize, fx: f64, fy: f64, out: &mut [f64]| {
        let (i, share) = corners[k];
        out[i] += share[0] * fx;
        out[i + 1] += share[1] * fx;
        out[i + n] += share[2] * fx;
        out[i + n + 1] += share[3] * fx;
        out[count + i] += share[0] * fy;
        out[count + i + 1] += share[1] * fy;
        out[count + i + n] += share[2] * fy;
        out[count + i + n + 1] += share[3] * fy;
    };
    // (ex, ey) weighed as pull `k` is known: along its axis and across it.
    let weighed = |k: usize, ex: f64, ey: f64, weights: &[f64]| -> (f64, f64) {
        let s = &pulls[k];
        let (ea, ec) = (ex * s.axis.0 + ey * s.axis.1, ey * s.axis.0 - ex * s.axis.1);
        let (fa, fc) = (weights[k] * s.along * ea, weights[k] * s.across * ec);
        (fa * s.axis.0 - fc * s.axis.1, fa * s.axis.1 + fc * s.axis.0)
    };
    let apply = |x: &[f64], weights: &[f64]| -> Vec<f64> {
        let mut out = vec![0.0f64; size];
        for k in 0..pulls.len() {
            let e = read(k, x);
            let f = weighed(k, e.0, e.1, weights);
            give(k, f.0, f.1, &mut out);
        }
        for part in [0, count] {
            for v in 0..n {
                for u in 0..n {
                    let i = part + v * n + u;
                    out[i] += hold * x[i];
                    if u + 1 < n {
                        let d = smooth * (x[i] - x[i + 1]);
                        out[i] += d;
                        out[i + 1] -= d;
                    }
                    if v + 1 < n {
                        let d = smooth * (x[i] - x[i + n]);
                        out[i] += d;
                        out[i + n] -= d;
                    }
                }
            }
        }
        out
    };
    let dot = |p: &[f64], q: &[f64]| -> f64 {
        let mut sum = 0.0f64;
        for k in 0..size {
            sum += p[k] * q[k];
        }
        sum
    };
    for _ in 0..5 {
        let mut b = vec![0.0f64; size];
        for (k, s) in pulls.iter().enumerate() {
            let f = weighed(k, s.dx, s.dy, &weights);
            give(k, f.0, f.1, &mut b);
        }
        // Conjugate gradients, from where the grid stands.
        let ag = apply(&g, &weights);
        let mut r = vec![0.0f64; size];
        for k in 0..size {
            r[k] = b[k] - ag[k];
        }
        let mut p = r.clone();
        let mut rr = dot(&r, &r);
        let stop = 1e-10 * dot(&b, &b).max(1e-30);
        for _ in 0..400 {
            if !(rr > stop) {
                break;
            }
            let ap = apply(&p, &weights);
            let pap = dot(&p, &ap);
            if !(pap > 0.0) {
                break;
            }
            let alpha = rr / pap;
            for k in 0..size {
                g[k] += alpha * p[k];
                r[k] -= alpha * ap[k];
            }
            let next = dot(&r, &r);
            let beta = next / rr;
            rr = next;
            for k in 0..size {
                p[k] = r[k] + beta * p[k];
            }
        }
        for (k, s) in pulls.iter().enumerate() {
            let at = read(k, &g);
            let (ex, ey) = (at.0 - s.dx, at.1 - s.dy);
            let (ea, ec) = (ex * s.axis.0 + ey * s.axis.1, ey * s.axis.0 - ex * s.axis.1);
            let e = (s.along * ea * ea + s.across * ec * ec).sqrt();
            weights[k] = off2 / (off2 + e * e);
        }
    }
    let dy = g.split_off(count);
    Some((g, dy))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(y: f64, dx: f64, dy: f64) -> Pull {
        Pull {
            x: 400.0,
            y,
            dx,
            dy,
            axis: (1.0, 0.0),
            along: 1.0,
            across: 1.0,
        }
    }

    fn warp(grid: (Vec<f64>, Vec<f64>)) -> Warp {
        Warp::new(
            800.0,
            600.0,
            grid.0.iter().map(|v| *v as f32).collect(),
            grid.1.iter().map(|v| *v as f32).collect(),
        )
        .expect("a square grid")
    }

    /// The phone's test of the same name. Places down the middle of a frame, each asking for six pixels to the
    /// right: the grid goes with them there, by most of it at once (the seams are measured again for the rest),
    /// and stays near nothing at the sides.
    #[test]
    fn a_warp_follows_its_places_and_leaves_the_rest_of_the_frame_alone() {
        let (w, h) = (800.0, 600.0);
        let line: Vec<Pull> = (0..17)
            .map(|k| pull(60.0 + 30.0 * k as f64, 6.0, 0.0))
            .collect();
        let options = Options::default();
        let n = options.nodes;
        let fitted = warp(grid(&line, n, w, h, &options).expect("enough places"));
        assert_eq!(fitted.side(), n);
        let middle = fitted.at(400.0, 300.0);
        assert!(
            middle.0 > 4.5 && middle.0 < 6.05 && middle.1.abs() < 0.05,
            "{middle:?} at the places"
        );
        for x in [10.0, 790.0] {
            let side = fitted.at(x, 300.0);
            assert!(
                side.0.abs() < 0.2 * middle.0 && side.1.abs() < 0.05,
                "{side:?} at the frame's side"
            );
        }
        // One place among them that asks for something else altogether (a thing that moved) is barely heard.
        let mut odd = line.clone();
        odd.push(pull(300.0, -30.0, 25.0));
        let with = warp(grid(&odd, n, w, h, &options).expect("enough places")).at(400.0, 300.0);
        assert!(
            (with.0 - middle.0).abs() < 0.5 && (with.1 - middle.1).abs() < 0.5,
            "{with:?} with the odd place, {middle:?} without"
        );
        // Too few places say nothing.
        assert!(grid(&line[..5], n, w, h, &options).is_none());
    }

    /// The adjustment's 8 × 8 points read on 29 × 29 are the same warp everywhere: 28 is four times 7.
    #[test]
    fn a_warps_grid_is_as_fine_as_its_points_say() {
        assert_eq!(Warp::side_of(64), Some(8));
        assert_eq!(Warp::side_of(841), Some(29));
        assert_eq!(Warp::side_of(4), Some(2));
        assert!(Warp::side_of(63).is_none() && Warp::side_of(1).is_none());
        assert!(Warp::side_of(0).is_none());
        let dx: Vec<f32> = (0..64).map(|i| (i % 8) as f32 * 0.4 - 1.0).collect();
        let dy: Vec<f32> = (0..64)
            .map(|i| ((i / 8) * (i % 3)) as f32 * -0.3 + 0.5)
            .collect();
        let coarse = Warp::new(320.0, 240.0, dx, dy).expect("8 × 8");
        let (mut fx, mut fy) = (vec![0f32; 841], vec![0f32; 841]);
        for row in 0..29 {
            for column in 0..29 {
                let d = coarse.at(
                    column as f64 / 28.0 * 320.0 - 0.5,
                    row as f64 / 28.0 * 240.0 - 0.5,
                );
                fx[row * 29 + column] = d.0 as f32;
                fy[row * 29 + column] = d.1 as f32;
            }
        }
        let fine = Warp::new(320.0, 240.0, fx, fy).expect("29 × 29");
        assert_eq!((fine.side(), coarse.side()), (29, 8));
        for (x, y) in [
            (0.0, 0.0),
            (17.3, 201.9),
            (160.0, 120.0),
            (319.0, 239.0),
            (250.5, 33.25),
        ] {
            let (a, b) = (coarse.at(x, y), fine.at(x, y));
            assert!(
                (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5,
                "({x}, {y}): {a:?} and {b:?}"
            );
        }
        // A warp of two lengths, or of a count that is no square, is none.
        assert!(Warp::new(320.0, 240.0, vec![0.0; 64], vec![0.0; 49]).is_none());
        assert!(Warp::new(320.0, 240.0, vec![0.0; 60], vec![0.0; 60]).is_none());
    }
}
