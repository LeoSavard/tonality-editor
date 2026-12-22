// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Places of one frame found in another where `align`'s corners find nothing. A room has more edges than corners
//! (a shelf, a door, a window's frame) and a blurred proxy of it holds no corner at all; an edge that breaks at a
//! seam is what the eye finds first. This is Tonalité for iPhone's matcher (its `Sources/Stitch/Match.swift`,
//! docs/PANORAMA.md, "Matches"), the same math written again for the proxies here:
//!
//! - **A place** is, in each cell of a grid over the frame, the point whose surroundings change most in the
//!   direction they change least (a corner: Shi and Tomasi, "Good features to track", CVPR 1994), or, where the
//!   cell has no corner, the one whose surroundings change most in any direction (an edge).
//! - **It is looked for** near where the device says it is in the other frame, by the correlation of a small patch
//!   drawn as the other frame would see it, on small pictures first and the proxy last, to a fraction of a pixel.
//!   It is also looked for four times as far on pictures four times smaller again; found both near and far, it is
//!   where its surroundings are more alike.
//! - **How surely it is known** comes from the patch itself: the spread of its gradients (the structure tensor of
//!   Lucas and Kanade's tracker, IJCAI 1981) says how fast the correlation falls each way. A corner is known both
//!   ways, an edge across itself only, and the adjustment weighs each match so (`pano::Known`).
//! - **The places of a pair that agree** (`agreeing`) are those the device was off by the same for: one shift for
//!   the frame to a first order, and a little more that grows across it.
//!
//! Everything is on log luminance, as the proxies are. Written from the papers, nothing ported from outside
//! Tonalité.

use crate::align::Grey;
use crate::linalg;
use rayon::prelude::*;

/// One place of a frame found in another, in each one's proxy pixels, and how surely.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// Where the device said it was in the second frame.
    pub said: [f64; 2],
    /// The patches' correlation there.
    pub score: f32,
    /// The way `b` is known best, of length one, in the second frame's picture.
    pub axis: [f64; 2],
    /// The pixels `b` may be off by along `axis` and across it. Infinite across: an edge, which says where it is
    /// along its normal and nothing of where along itself.
    pub off: [f64; 2],
}

impl Place {
    /// What a pixel's distance from `b` counts for along `axis` and across it: 1 when it is known to a pixel or
    /// better (as a corner's match is), less when less surely, nothing along an edge.
    pub fn weight(&self) -> [f64; 2] {
        let w = |off: f64| {
            if off.is_finite() {
                (1.0 / off).min(1.0)
            } else {
                0.0
            }
        };
        [w(self.off[0]), w(self.off[1])]
    }

    /// The direction across `axis`.
    pub fn across(&self) -> [f64; 2] {
        [-self.axis[1], self.axis[0]]
    }

    /// How far `e` (pixels of the second frame) is, each way weighed by how surely the place is known.
    fn weighed(&self, e: [f64; 2]) -> f64 {
        let (w, c) = (self.weight(), self.across());
        (w[0] * (e[0] * self.axis[0] + e[1] * self.axis[1]))
            .hypot(w[1] * (e[0] * c[0] + e[1] * c[1]))
    }
}

/// A frame's proxy and smaller pictures of it, each half the one before (down to a sixteenth).
pub struct Levels {
    levels: Vec<Grey>,
}

impl Levels {
    pub fn new(proxy: &Grey) -> Self {
        let mut levels = vec![proxy.clone()];
        while levels.len() < 5 {
            let g = levels.last().unwrap();
            let (w, h) = (g.w / 2, g.h / 2);
            if w.min(h) < 24 {
                break;
            }
            let data = (0..w * h)
                .map(|k| {
                    let i = 2 * (k / w) * g.w + 2 * (k % w);
                    (g.data[i] + g.data[i + 1] + g.data[i + g.w] + g.data[i + g.w + 1]) / 4.0
                })
                .collect();
            levels.push(Grey { w, h, data });
        }
        Self { levels }
    }

    /// Level `k` at (x, y) of the proxy; `None` outside it.
    fn sample(&self, k: usize, x: f64, y: f64) -> Option<f64> {
        let g = &self.levels[k];
        let s = (1usize << k) as f64;
        let (x, y) = ((x + 0.5) / s - 0.5, (y + 0.5) / s - 0.5);
        if !(x >= 0.0 && y >= 0.0 && x <= (g.w - 1) as f64 && y <= (g.h - 1) as f64) {
            return None;
        }
        let (x0, y0) = ((x as usize).min(g.w - 2), (y as usize).min(g.h - 2));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let i = y0 * g.w + x0;
        let v = |i: usize| g.data[i] as f64;
        Some(
            (v(i) * (1.0 - fx) + v(i + 1) * fx) * (1.0 - fy)
                + (v(i + g.w) * (1.0 - fx) + v(i + g.w + 1) * fx) * fy,
        )
    }
}

/// The least change that makes a place: four parts in a thousand a pixel (the proxies are log₂ luminance), squared.
const CHANGE: f32 = 3.3e-5;

/// Places of a frame to look for in another, in its proxy's pixels: one a cell of a grid `across` cells along the
/// long side, a corner where the cell has one, else an edge, none where nothing changes at all.
pub fn corners(proxy: &Grey, across: usize) -> Vec<[f64; 2]> {
    let (w, h) = (proxy.w, proxy.h);
    if w < 48 || h < 48 {
        return vec![];
    }
    let (cell, border) = ((w.max(h) / across).max(8), 10);
    let (cols, rows) = (
        ((w - 2 * border) / cell).max(1),
        ((h - 2 * border) / cell).max(1),
    );
    let v = &proxy.data;
    let mut gx = vec![0f32; w * h];
    let mut gy = vec![0f32; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            gx[i] = (v[i + 1] - v[i - 1]) / 2.0;
            gy[i] = (v[i + w] - v[i - w]) / 2.0;
        }
    }
    (0..rows * cols)
        .into_par_iter()
        .filter_map(|k| {
            let step = if cell > 40 { 2 } else { 1 };
            let (mut best, mut edge) = (CHANGE, CHANGE);
            let (mut at, mut at_edge) = (None, None);
            let (y0, x0) = (border + (k / cols) * cell, border + (k % cols) * cell);
            for y in (y0..(y0 + cell).min(h - border)).step_by(step) {
                for x in (x0..(x0 + cell).min(w - border)).step_by(step) {
                    // The structure tensor of the seven pixels square about (x, y), and its two sizes.
                    let (mut a, mut b, mut d) = (0f32, 0f32, 0f32);
                    for row in y - 3..=y + 3 {
                        for i in row * w + x - 3..=row * w + x + 3 {
                            a += gx[i] * gx[i];
                            b += gx[i] * gy[i];
                            d += gy[i] * gy[i];
                        }
                    }
                    let root = ((a - d) * (a - d) + 4.0 * b * b).sqrt();
                    let (least, most) = ((a + d - root) / 98.0, (a + d + root) / 98.0);
                    if least > best {
                        (best, at) = (least, Some([x as f64, y as f64]));
                    }
                    if most > edge {
                        (edge, at_edge) = (most, Some([x as f64, y as f64]));
                    }
                }
            }
            at.or(at_edge)
        })
        .collect()
}

/// What one look found: a shift of the second frame's pixels from where the device said, how well, and how
/// surely each way. No `off`: the best place of those tried and no more, for the next look to start from.
#[derive(Clone, Copy)]
struct Found {
    shift: [f64; 2],
    score: f32,
    axis: [f64; 2],
    off: Option<[f64; 2]>,
}

/// The most pixels of its level a place may be off by, each way, and still count that way.
const LOOSEST: f64 = 3.0;
/// How much more alike a far place's surroundings must be than a near one's for the far one to be taken
/// (correlation, on the small pictures).
const CLEARLY: f32 = 0.05;
/// The least correlation that is a match.
const LEAST: f32 = 0.8;

/// One place looked around on level `k`: the patch of `a` around `p`, `half` of the level's pixels each way,
/// against `b` around `q` + `shift`, drawn through `j` (the second frame's pixels a pixel of the first, by the
/// device's rotations and lens near there), tried `radius` of the level's pixels each way. The best shift and its
/// correlation; when it `decides`, to a fraction of a pixel and with how surely it is known, or as it was tried
/// when the patch says nothing surely there.
///
/// Near its top the correlation falls by half of δᵀ M δ for a shift δ, M the spread of the patch's gradients over
/// the patch's own, about their mean and less what the patch's values explain of them (a correlation does not see
/// a patch made brighter or lit more). So a shift is known to about √((2 (1 − ρ) + 0.02) / m) pixels along each
/// of M's own directions, ρ the correlation at the top and m M's size that way: a corner both ways, an edge across
/// itself only, a plain ramp not at all.
#[allow(clippy::too_many_arguments)]
fn look(
    a: &Levels,
    b: &Levels,
    k: usize,
    p: [f64; 2],
    q: [f64; 2],
    j: [f64; 4],
    shift: [f64; 2],
    half: i32,
    radius: i32,
    decides: bool,
) -> Option<Found> {
    let scale = (1usize << k) as f64;
    let n = (2 * half + 1) as usize;
    let count = n * n;
    let mut t = vec![0f64; count];
    let mut at = vec![[0f64; 2]; count];
    for v in -half..=half {
        for u in -half..=half {
            let (dx, dy) = (u as f64 * scale, v as f64 * scale);
            let i = (v + half) as usize * n + (u + half) as usize;
            t[i] = a.sample(k, p[0] + dx, p[1] + dy)?;
            at[i] = [
                q[0] + shift[0] + j[0] * dx + j[1] * dy,
                q[1] + shift[1] + j[2] * dx + j[3] * dy,
            ];
        }
    }
    let mean = t.iter().sum::<f64>() / count as f64;
    t.iter_mut().for_each(|v| *v -= mean);
    let variance = t.iter().map(|v| v * v).sum::<f64>() / count as f64;
    if variance <= 1e-12 {
        return None;
    }
    // The correlation with the patch moved by `o` of the proxy's pixels; `None` off the picture.
    let correlation = |o: [f64; 2]| -> Option<f32> {
        let (mut sb, mut sbb, mut stb) = (0.0, 0.0, 0.0);
        for (t, at) in t.iter().zip(&at) {
            let s = b.sample(k, at[0] + o[0], at[1] + o[1])?;
            sb += s;
            sbb += s * s;
            stb += t * s;
        }
        let mb = sb / count as f64;
        let vb = sbb / count as f64 - mb * mb;
        (vb > 1e-12).then(|| (stb / count as f64 / (variance * vb).sqrt()) as f32)
    };
    let (mut best, mut score) = ((0, 0), -2f32);
    for oy in -radius..=radius {
        for ox in -radius..=radius {
            if let Some(c) = correlation([ox as f64 * scale, oy as f64 * scale])
                && c > score
            {
                (best, score) = ((ox, oy), c);
            }
        }
    }
    if score <= -1.0 {
        return None;
    }
    let tried = Found {
        shift: [
            shift[0] + best.0 as f64 * scale,
            shift[1] + best.1 as f64 * scale,
        ],
        score,
        axis: [1.0, 0.0],
        off: None,
    };
    if !decides {
        return Some(tried);
    }
    // M, in the level's pixels of the first frame.
    let (mut sx, mut sy, mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut stx, mut sty, mut st, mut stt) = (0.0, 0.0, 0.0, 0.0);
    for v in 1..n - 1 {
        for u in 1..n - 1 {
            let gx = (t[v * n + u + 1] - t[v * n + u - 1]) / 2.0;
            let gy = (t[(v + 1) * n + u] - t[(v - 1) * n + u]) / 2.0;
            let c = t[v * n + u];
            sx += gx;
            sy += gy;
            sxx += gx * gx;
            sxy += gx * gy;
            syy += gy * gy;
            stx += c * gx;
            sty += c * gy;
            st += c;
            stt += c * c;
        }
    }
    let inner = ((n - 2) * (n - 2)) as f64;
    let (sx, sy, st) = (sx / inner, sy / inner, st / inner);
    let spread = stt / inner - st * st;
    if spread <= 1e-12 {
        return Some(tried);
    }
    let (cx, cy) = (stx / inner - st * sx, sty / inner - st * sy);
    let mxx = ((sxx / inner - sx * sx - cx * cx / spread) / spread).max(0.0);
    let myy = ((syy / inner - sy * sy - cy * cy / spread) / spread).max(0.0);
    let mxy = (sxy / inner - sx * sy - cx * cy / spread) / spread;
    // Then for a shift of the second frame's proxy: δa = J⁻¹ δb, over the level's scale.
    let det = j[0] * j[3] - j[1] * j[2];
    if det.abs() <= 1e-6 {
        return Some(tried);
    }
    let f = 1.0 / (det * scale);
    let (ia, ib, ic, id) = (j[3] * f, -j[1] * f, -j[2] * f, j[0] * f);
    let wxx = ia * (mxx * ia + mxy * ic) + ic * (mxy * ia + myy * ic);
    let wxy = ia * (mxx * ib + mxy * id) + ic * (mxy * ib + myy * id);
    let wyy = ib * (mxx * ib + mxy * id) + id * (mxy * ib + myy * id);
    let root = ((wxx - wyy) * (wxx - wyy) + 4.0 * wxy * wxy).sqrt();
    let (most, least) = (
        (wxx + wyy + root) / 2.0,
        ((wxx + wyy - root) / 2.0).max(0.0),
    );
    // The direction of `most`: (wxy, most − wxx), or (most − wyy, wxy), whichever is the longer.
    let mut axis = if (most - wxx).abs() > (most - wyy).abs() {
        [wxy, most - wxx]
    } else {
        [most - wyy, wxy]
    };
    let length = axis[0].hypot(axis[1]);
    axis = if length > 1e-12 {
        [axis[0] / length, axis[1] / length]
    } else {
        [1.0, 0.0]
    };
    let across = [-axis[1], axis[0]];
    // How far off it may be each way, in the proxy's pixels; an edge is known across itself alone.
    let off = |m: f64| {
        if m > 1e-12 {
            ((2.0 * (1.0 - score.min(1.0) as f64) + 0.02) / m).sqrt()
        } else {
            f64::INFINITY
        }
    };
    let limit = LOOSEST * scale;
    let mut known = [off(most), off(least)];
    if known[0] > limit {
        return Some(tried);
    }
    let mut both = known[1] <= limit;
    // A top inside what was tried: both ways for a corner; for an edge, along its normal (along itself the best
    // place is anywhere, and where it fell says nothing).
    if both {
        if best.0.abs() >= radius || best.1.abs() >= radius {
            return Some(tried);
        }
    } else if (best.0 as f64 * axis[0] + best.1 as f64 * axis[1]).abs() > radius as f64 - 1.0 {
        return Some(tried);
    }
    // The top of the parabola through three correlations `h` apart, from the middle one; `None` when it is no top.
    let top = |minus: Option<f32>, middle: f32, plus: Option<f32>, h: f64| -> Option<f64> {
        let (minus, plus) = (minus?, plus?);
        let curve = minus - 2.0 * middle + plus;
        (curve < -1e-6).then(|| (h * (minus - plus) as f64 / (2.0 * curve) as f64).clamp(-h, h))
    };
    let mut centre = [best.0 as f64 * scale, best.1 as f64 * scale];
    // Along each of its own directions, a pixel apart and then half of one (three points a whole pixel apart lean
    // towards the pixel's middle).
    for h in [scale, scale / 2.0] {
        let step = |d: [f64; 2], s: f64| [centre[0] + s * d[0], centre[1] + s * d[1]];
        let Some(middle) = correlation(centre) else {
            return Some(tried);
        };
        let Some(e) = top(
            correlation(step(axis, -h)),
            middle,
            correlation(step(axis, h)),
            h,
        ) else {
            return Some(tried);
        };
        let mut f = 0.0;
        if both {
            match top(
                correlation(step(across, -h)),
                middle,
                correlation(step(across, h)),
                h,
            ) {
                Some(found) => f = found,
                None => both = false,
            }
        }
        centre = [
            centre[0] + e * axis[0] + f * across[0],
            centre[1] + e * axis[1] + f * across[1],
        ];
        score = score.max(middle);
    }
    if !both {
        known[1] = f64::INFINITY;
    }
    Some(Found {
        shift: [shift[0] + centre[0], shift[1] + centre[1]],
        score,
        axis,
        off: Some(known),
    })
}

/// `corners` of the first frame found in the second: those `predict` (the device's word) puts inside it and whose
/// patch correlates well enough, on small pictures first and the proxy last, each look starting from where the one
/// before found it. The smallest only say where to look; a place the proxy says nothing sure of keeps what the
/// level above it found, known that much less surely. `window`: how far off the device may be, in the proxy's
/// pixels. Each place is looked for up to 24 pixels from where the device said, and, where the frames are large
/// enough and the window allows, up to 64 from pictures four times smaller again: found both near and far, it is
/// where its surroundings are more alike (a patch finds something like itself near anywhere).
pub fn pair(
    a: &Levels,
    b: &Levels,
    corners: &[[f64; 2]],
    predict: &(dyn Fn([f64; 2]) -> Option<[f64; 2]> + Sync),
    window: f64,
) -> Vec<Place> {
    let (bw, bh) = (b.levels[0].w as f64, b.levels[0].h as f64);
    let margin = 0.03 * bw.min(bh);
    let has = |k: usize| a.levels.len() > k && b.levels.len() > k;
    // (level, the patch's half, how far tried): a guide and two that decide, or the proxy alone when it is small.
    let stages: Vec<(usize, i32, i32)> = if has(2) {
        let near = ((window / 4.0) as i32).clamp(2, 6);
        vec![(2, 4, near), (1, 5, 3), (0, 6, 2)]
    } else {
        vec![(0, 6, 4)]
    };
    let far = (has(4) && window >= 48.0).then(|| ((window / 16.0) as i32).min(4));
    corners
        .par_iter()
        .filter_map(|&p| {
            let q = predict(p)?;
            let inside = q[0] > margin
                && q[1] > margin
                && q[0] < bw - 1.0 - margin
                && q[1] < bh - 1.0 - margin;
            if !inside {
                return None;
            }
            let h = 4.0;
            let (qx, qy) = (predict([p[0] + h, p[1]])?, predict([p[0], p[1] + h])?);
            let j = [
                (qx[0] - q[0]) / h,
                (qy[0] - q[0]) / h,
                (qx[1] - q[1]) / h,
                (qy[1] - q[1]) / h,
            ];
            // The looks one after the other from `start`: what the finest sure one found, on which pixels, and how
            // alike the place's surroundings were on the small pictures.
            let found = |start: [f64; 2]| -> Option<(Found, f64, f32)> {
                let (mut shift, mut kept, mut around) = (start, None, 1f32);
                for (s, &(k, half, radius)) in stages.iter().enumerate() {
                    let decides = s > 0 || stages.len() == 1;
                    let Some(f) = look(a, b, k, p, q, j, shift, half, radius, decides) else {
                        break;
                    };
                    if s == 0 && stages.len() > 1 {
                        around = f.score;
                    }
                    shift = f.shift;
                    if f.off.is_some() && f.score >= LEAST {
                        kept = Some((f, (1usize << k) as f64, around));
                    }
                }
                kept
            };
            // From where the device said, and from where the far look found the place if that is elsewhere: the
            // nearer unless the farther's surroundings are clearly more alike.
            let mut kept = found([0.0, 0.0]);
            if let Some(radius) = far {
                let guide = look(a, b, 4, p, q, j, [0.0, 0.0], 4, radius, false);
                let other = guide
                    .filter(|g| g.shift[0].abs() + g.shift[1].abs() > 0.0)
                    .and_then(|g| found(g.shift));
                if let Some(other) = other
                    && kept.is_none_or(|near| other.2 > near.2 + CLEARLY)
                {
                    kept = Some(other);
                }
            }
            let (f, scale, _) = kept?;
            let off = f.off?;
            // No surer than half a pixel of the picture it was found on, however sharp the patch.
            Some(Place {
                a: p,
                b: [q[0] + f.shift[0], q[1] + f.shift[1]],
                said: q,
                score: f.score,
                axis: f.axis,
                off: [off[0].max(0.5 * scale), off[1].max(0.5 * scale)],
            })
        })
        .collect()
}

/// The places of a pair that tell one story of how far off the device was: to a first order one shift for the
/// whole frame, and a little more that grows across it (a roll, a focal length not quite the device's), so the
/// shift is found first (the one most places agree with, each as surely as it is known: an edge says nothing of a
/// shift along itself) and then fitted with what grows across the frame, the places within 2.5 weighed pixels of
/// it kept. A thing matched to its like nearby, or one that moved, or one much nearer than the rest when the
/// camera moved, tells another story and is left out. `w`, `h`: the first frame's proxy.
pub fn agreeing(found: &[Place], w: usize, h: usize) -> Vec<Place> {
    let n = found.len();
    if n == 0 {
        return vec![];
    }
    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
    let o: Vec<[f64; 2]> = found
        .iter()
        .map(|p| [p.b[0] - p.said[0], p.b[1] - p.said[1]])
        .collect();
    // The shifts to try: each corner's own; each edge's, the least that agrees with it; two edges' together.
    let mut tries: Vec<[f64; 2]> = vec![];
    for (i, p) in found.iter().enumerate() {
        if p.off[1].is_finite() {
            tries.push(o[i]);
        } else {
            let d = dot(o[i], p.axis);
            tries.push([d * p.axis[0], d * p.axis[1]]);
        }
        for step in [7, 13] {
            let k = (i * step + 3) % n;
            let (pa, pb) = (p.axis, found[k].axis);
            let det = pa[0] * pb[1] - pa[1] * pb[0];
            if det.abs() > 0.5 {
                let (da, db) = (dot(o[i], pa), dot(o[k], pb));
                tries.push([
                    (da * pb[1] - db * pa[1]) / det,
                    (pa[0] * db - pb[0] * da) / det,
                ]);
            }
        }
    }
    let agree = |t: [f64; 2]| {
        found
            .iter()
            .zip(&o)
            .filter(|(p, o)| p.weighed([o[0] - t[0], o[1] - t[1]]) < 5.0)
            .count()
    };
    let shift = tries
        .par_iter()
        .map(|&t| (agree(t), t))
        .reduce_with(|x, y| {
            let nearer = x.1[0].hypot(x.1[1]) <= y.1[0].hypot(y.1[1]);
            if x.0 > y.0 || (x.0 == y.0 && nearer) {
                x
            } else {
                y
            }
        })
        .unwrap()
        .1;
    // What grows across the frame, from its middle, in pixels a half-diagonal.
    let (centre, unit) = (
        [(w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0],
        0.5 * (w as f64).hypot(h as f64),
    );
    let at = |m: &[f64], p: &Place| {
        let u = [(p.a[0] - centre[0]) / unit, (p.a[1] - centre[1]) / unit];
        (
            [
                m[0] + m[2] * u[0] + m[3] * u[1],
                m[1] + m[4] * u[0] + m[5] * u[1],
            ],
            u,
        )
    };
    let mut model = vec![shift[0], shift[1], 0.0, 0.0, 0.0, 0.0];
    for within in [5.0, 3.5, 2.5] {
        let mut ata = vec![vec![0.0; 6]; 6];
        let mut atb = vec![0.0; 6];
        for (p, o) in found.iter().zip(&o) {
            let (m, u) = at(&model, p);
            if p.weighed([o[0] - m[0], o[1] - m[1]]) >= within {
                continue;
            }
            for (d, weight) in [p.axis, p.across()].into_iter().zip(p.weight()) {
                let row = [
                    d[0],
                    d[1],
                    d[0] * u[0],
                    d[0] * u[1],
                    d[1] * u[0],
                    d[1] * u[1],
                ]
                .map(|v| v * weight);
                let rhs = weight * dot(d, *o);
                for i in 0..6 {
                    atb[i] += row[i] * rhs;
                    for k in 0..6 {
                        ata[i][k] += row[i] * row[k];
                    }
                }
            }
        }
        // Held to the device's word where the places say nothing (edges all one way, a few places in a corner).
        for (i, row) in ata.iter_mut().enumerate() {
            row[i] += if i < 2 { 1e-3 } else { 1.0 };
        }
        match linalg::solve(ata, atb) {
            Some(x) => model = x,
            None => break,
        }
    }
    found
        .iter()
        .zip(&o)
        .filter(|(p, o)| {
            let (m, _) = at(&model, p);
            p.weighed([o[0] - m[0], o[1] - m[1]]) < 2.5
        })
        .map(|(p, _)| *p)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash(x: i64, y: i64, s: u64) -> f64 {
        let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ s.wrapping_mul(0x1656_67B1_9E37_79F9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^= h >> 32;
        (h % 100_000) as f64 / 100_000.0
    }

    /// Smooth noise of several sizes: something everywhere, none of it twice.
    fn rough(x: f64, y: f64) -> f64 {
        let mut sum = 0.0;
        for (octave, size) in [48.0, 20.0, 9.0].into_iter().enumerate() {
            let (u, v) = (x / size, y / size);
            let (i, j) = (u.floor(), v.floor());
            let (fu, fv) = (u - i, v - j);
            let (su, sv) = (fu * fu * (3.0 - 2.0 * fu), fv * fv * (3.0 - 2.0 * fv));
            let c = |di: i64, dj: i64| hash(i as i64 + di, j as i64 + dj, octave as u64);
            sum += (c(0, 0) * (1.0 - su) + c(1, 0) * su) * (1.0 - sv)
                + (c(0, 1) * (1.0 - su) + c(1, 1) * su) * sv;
        }
        0.05 + 0.3 * sum
    }

    /// A frame of `world`, its corner at `at` of the world.
    fn frame(world: impl Fn(f64, f64) -> f64 + Sync, at: [f64; 2], w: usize, h: usize) -> Grey {
        let data: Vec<f32> = (0..w * h)
            .into_par_iter()
            .map(|k| world((k % w) as f64 + at[0], (k / w) as f64 + at[1]) as f32)
            .collect();
        Grey::log_luminance(w, h, data.into_iter())
    }

    fn median(mut v: Vec<f64>) -> f64 {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }

    /// A frame the device put 9 pixels from where it is, and one it put 50 pixels from it: the places are found
    /// where they are, to a fraction of a pixel, the second by the far look. Far, a place near the frame's border
    /// has no small picture around it to look far on and finds something like itself nearby instead: those tell no
    /// one story, and the places that agree leave them out.
    #[test]
    fn places_are_found_where_they_are() {
        let (w, h) = (640, 480);
        let a = frame(rough, [100.0, 80.0], w, h);
        for (moved, wrongly) in [([7.3, -5.6], 0.0), ([44.4, 23.7], 0.3)] {
            let b = frame(rough, [100.0 + moved[0], 80.0 + moved[1]], w, h);
            let (la, lb) = (Levels::new(&a), Levels::new(&b));
            let corners = corners(&a, 24);
            assert!(corners.len() > 200, "{} places", corners.len());
            // The device says the frames lie over each other; the second is `moved` further on.
            let found = pair(&la, &lb, &corners, &|p| Some(p), 80.0);
            let off = |p: &Place| (p.b[0] - p.a[0] + moved[0]).hypot(p.b[1] - p.a[1] + moved[1]);
            let wrong = found.iter().filter(|p| off(p) > 3.0).count();
            let middle = median(found.iter().map(off).collect());
            eprintln!(
                "moved {moved:?}: {} of {} places found, {wrong} wrong, median {middle:.3} px off",
                found.len(),
                corners.len()
            );
            assert!(found.len() > corners.len() / 2, "{} found", found.len());
            assert!(middle < 0.1 && wrong as f64 <= wrongly * found.len() as f64);
            let kept = agreeing(&found, w, h);
            // Wrong still: a place known both ways and not where it is. (An edge found further along itself says
            // nothing wrong.)
            let still = kept
                .iter()
                .filter(|p| p.off[1].is_finite() && off(p) > 3.0)
                .count();
            eprintln!("  {} agree, {still} of them wrong", kept.len());
            assert!(kept.len() * 10 >= (found.len() - wrong) * 9 && still == 0);
        }
    }

    /// One soft edge across the frame, at an angle: every place is an edge, known across itself and not along,
    /// found where it is across itself. Two such edges that cross say together where the frame is.
    #[test]
    fn an_edge_says_where_it_is_across_itself() {
        let (w, h) = (480, 360);
        let normal = [0.6, 0.8];
        let edge = |n: [f64; 2], c: f64| {
            move |x: f64, y: f64| 1.0 / (1.0 + (-(x * n[0] + y * n[1] - c) / 2.5).exp())
        };
        let one = edge(normal, 420.0);
        let world = move |x: f64, y: f64| 0.1 + 0.5 * one(x, y);
        let moved = [5.4, 3.1];
        let a = frame(world, [100.0, 80.0], w, h);
        let b = frame(world, [100.0 + moved[0], 80.0 + moved[1]], w, h);
        let found = pair(
            &Levels::new(&a),
            &Levels::new(&b),
            &corners(&a, 24),
            &|p| Some(p),
            40.0,
        );
        assert!(found.len() >= 8, "{} places", found.len());
        // The frame moved by `moved`, so a thing is at −`moved` in it; across the edge that is −moved · normal.
        let across = -(moved[0] * normal[0] + moved[1] * normal[1]);
        for p in &found {
            let d = (p.b[0] - p.a[0]) * normal[0] + (p.b[1] - p.a[1]) * normal[1];
            let along = (p.axis[0] * normal[0] + p.axis[1] * normal[1]).abs();
            assert!(p.off[1].is_infinite() && p.weight()[1] == 0.0, "{p:?}");
            assert!(
                along > 0.995 && (d - across).abs() < 0.2,
                "{p:?}: {d} for {across}"
            );
        }
        assert_eq!(agreeing(&found, w, h).len(), found.len());

        // A second edge across the first: the two together say the whole shift.
        let (one, two) = (edge(normal, 420.0), edge([0.8, -0.6], 130.0));
        let world = move |x: f64, y: f64| 0.1 + 0.5 * one(x, y) + 0.3 * two(x, y);
        let a = frame(world, [100.0, 80.0], w, h);
        let b = frame(world, [100.0 + moved[0], 80.0 + moved[1]], w, h);
        let found = pair(
            &Levels::new(&a),
            &Levels::new(&b),
            &corners(&a, 24),
            &|p| Some(p),
            40.0,
        );
        let kept = agreeing(&found, w, h);
        let edges = kept.iter().filter(|p| p.off[1].is_infinite()).count();
        eprintln!(
            "{} places, {} agree, {edges} of them edges",
            found.len(),
            kept.len()
        );
        assert!(kept.len() >= 16 && edges * 2 > kept.len());
        for p in &kept {
            let e = [p.b[0] - p.a[0] + moved[0], p.b[1] - p.a[1] + moved[1]];
            assert!(p.weighed(e) < 0.5, "{p:?}");
        }
    }
}
