// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The same things found in two frames: Tonalité for iPhone's `Match.swift` (Packages/TonaliteKit/Sources/Stitch),
//! written again. Places of one frame, each looked for in the other near where the frames' rotations say it is,
//! by the correlation of a small patch drawn as the other frame would see it, on small pictures first and the full
//! one last, to a fraction of a pixel. A place is a corner where the frame has one and an edge where it has only
//! that: each match says how surely it is known each way (an edge only across itself), and `adjust` weighs it so.
//!
//! `places` is the same method for the server's own solve, on its proxies; this is the phone's, on the phone's
//! pictures, number for number.

use super::align::overlap;
use super::frame::Frame;
use super::picture::{LUMA, Luminance, Picture};
use super::steady;
use rayon::prelude::*;

/// One thing seen by two frames: where, in each one's full picture (pixels), and how surely.
#[derive(Clone, Copy, Debug)]
pub struct Match {
    pub a: usize,
    pub b: usize,
    pub pa: (f64, f64),
    pub pb: (f64, f64),
    /// The patches' correlation there.
    pub score: f32,
    /// How surely `pb` is known: along `axis` (of length one, in b's picture) and across it, each one over the
    /// square of the pixels it may be off by. Nothing across: an edge.
    pub axis: (f64, f64),
    pub along: f64,
    pub across: f64,
    /// The size of the pixels it was found on, in the full picture's: 1 on the picture itself.
    pub scale: f64,
}

impl Match {
    /// How far `q` is from `pb`, each way weighed by how surely it is known: in pixels for a thing known to a
    /// pixel.
    #[inline(always)]
    pub fn weighed(&self, q: (f64, f64)) -> (f64, f64) {
        let (rx, ry) = (q.0 - self.pb.0, q.1 - self.pb.1);
        (
            self.along.sqrt() * (rx * self.axis.0 + ry * self.axis.1),
            self.across.sqrt() * (ry * self.axis.0 - rx * self.axis.1),
        )
    }
}

/// A frame's luminance to compare on: its picture's own, or one of its smaller levels.
struct Layer<'a> {
    /// Its pixels' size in the full picture's.
    scale: f64,
    level: Option<&'a Luminance>,
    picture: &'a Picture,
}

impl Layer<'_> {
    /// At (x, y) of the full picture; `None` outside.
    #[inline(always)]
    fn sample(&self, x: f64, y: f64) -> Option<f32> {
        if let Some(level) = self.level {
            return level.sample((x + 0.5) / self.scale - 0.5, (y + 0.5) / self.scale - 0.5);
        }
        let c = self.picture.sample(x, y)?;
        Some(LUMA[0] * c[0] + LUMA[1] * c[1] + LUMA[2] * c[2])
    }
}

/// The layer of `f` whose pixels span nearest `angle` radians.
fn layer(f: &Frame, angle: f64) -> Layer<'_> {
    let pixel = f.pixel_angle();
    let mut best = Layer {
        scale: f.levels[0].scale,
        level: Some(&f.levels[0]),
        picture: &f.picture,
    };
    let mut apart = steady::ln(best.scale * pixel / angle).abs();
    if f.levels[0].scale > 1.0 && steady::ln(pixel / angle).abs() < apart {
        best = Layer {
            scale: 1.0,
            level: None,
            picture: &f.picture,
        };
        apart = steady::ln(pixel / angle).abs();
    }
    for l in f.levels.iter().skip(1) {
        if steady::ln(l.scale * pixel / angle).abs() < apart {
            best = Layer {
                scale: l.scale,
                level: Some(l),
                picture: &f.picture,
            };
            apart = steady::ln(l.scale * pixel / angle).abs();
        }
    }
    best
}

/// Places of a frame to look for in another, in its full picture's pixels: in each cell of a grid `across` cells
/// along the long side, the point whose surroundings change most in the direction they change least (a corner:
/// Shi and Tomasi's measure), on the frame's first level; where no point of the cell is a corner, the one whose
/// surroundings change most in any direction (an edge); none where nothing changes at all.
pub fn corners(f: &Frame, across: usize) -> Vec<(f64, f64)> {
    let Some(l) = f.levels.first() else {
        return vec![];
    };
    if !(l.width >= 48 && l.height >= 48) {
        return vec![];
    }
    let (w, h) = (l.width, l.height);
    let (cell, border) = ((w.max(h) / across).max(8), 10usize);
    let (cols, rows) = (
        ((w - 2 * border) / cell).max(1),
        ((h - 2 * border) / cell).max(1),
    );
    let v = &l.values[..];
    let (mut gx, mut gy) = (vec![0.0f32; w * h], vec![0.0f32; w * h]);
    gx.par_chunks_mut(w)
        .zip(gy.par_chunks_mut(w))
        .enumerate()
        .for_each(|(y, (gx, gy))| {
            if y == 0 || y + 1 >= h {
                return;
            }
            for x in 1..(w - 1) {
                let i = y * w + x;
                gx[x] = (v[i + 1] - v[i - 1]) / 2.0;
                gy[x] = (v[i + w] - v[i - w]) / 2.0;
            }
        });
    let found: Vec<Option<(f64, f64)>> = (0..rows)
        .into_par_iter()
        .flat_map_iter(|r| {
            let step = if cell > 40 { 2 } else { 1 };
            let (gx, gy) = (&gx, &gy);
            (0..cols).map(move |c| {
                // A change of four parts in a thousand at least: in the direction of least change for a corner,
                // of most for an edge.
                let (mut best, mut edge) = (1.6e-5f32, 1.6e-5f32);
                let (mut at, mut at_edge) = (None, None);
                let (y0, x0) = (border + r * cell, border + c * cell);
                for y in (y0..(h - border).min(y0 + cell)).step_by(step) {
                    for x in (x0..(w - border).min(x0 + cell)).step_by(step) {
                        let (mut a, mut b, mut d, mut mean) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                        for dy in 0..7 {
                            let row = (y + dy - 3) * w + x;
                            for dx in 0..7 {
                                let i = row + dx - 3;
                                a += gx[i] * gx[i];
                                b += gx[i] * gy[i];
                                d += gy[i] * gy[i];
                                mean += v[i];
                            }
                        }
                        mean /= 49.0;
                        let root = ((a - d) * (a - d) + 4.0 * b * b).sqrt();
                        let size = 49.0 * (mean * mean + 1e-8);
                        let (least, most) =
                            (((a + d) - root) / 2.0 / size, ((a + d) + root) / 2.0 / size);
                        if least > best {
                            (best, at) = (least, Some((x, y)));
                        }
                        if most > edge {
                            (edge, at_edge) = (most, Some((x, y)));
                        }
                    }
                }
                let place = at.or(at_edge)?;
                Some((
                    (place.0 as f64 + 0.5) * l.scale - 0.5,
                    (place.1 as f64 + 0.5) * l.scale - 0.5,
                ))
            })
        })
        .collect();
    found.into_iter().flatten().collect()
}

/// What one look found: where (a shift of b's full picture's pixels from where the frames said), how well, and
/// how surely each way: `axis` the way it is known best, `off` the pixels of the full picture it may be off by
/// along it and across it (infinite across: an edge). No `off`: the best place of those tried and no more.
#[derive(Clone, Copy)]
struct Found {
    shift: (f64, f64),
    score: f32,
    axis: (f64, f64),
    off: Option<(f64, f64)>,
}

/// The most pixels of its layer a place may be off by, each way, and still count that way.
const LOOSEST: f64 = 3.0;
/// How much more alike a far place's surroundings must be than a near one's for the far one to be taken.
const CLEARLY: f32 = 0.05;

/// One place looked around: the patch of `la` around `p`, `half` of its pixels each way, against `lb` around
/// `q` + `shift`, drawn through `j` (b's pixels a pixel of a), tried `radius` of `lb`'s pixels each way. The best
/// shift and its correlation; when it `decides`, to a fraction of a pixel and with how surely it is known (from
/// the patch's own structure tensor), or as it was tried when the patch says nothing surely there.
#[allow(clippy::too_many_arguments)]
fn look(
    la: &Layer,
    lb: &Layer,
    p: (f64, f64),
    q: (f64, f64),
    j: (f64, f64, f64, f64),
    shift: (f64, f64),
    half: i32,
    radius: i32,
    decides: bool,
) -> Option<Found> {
    let n = (2 * half + 1) as usize;
    let count = n * n;
    let mut t = vec![0.0f32; count];
    let mut at = vec![(0.0f64, 0.0f64); count];
    let (mut sum, mut squares) = (0.0f32, 0.0f32);
    for v in -half..=half {
        for u in -half..=half {
            let (dx, dy) = (u as f64 * la.scale, v as f64 * la.scale);
            let s = la.sample(p.0 + dx, p.1 + dy)?;
            let k = (v + half) as usize * n + (u + half) as usize;
            t[k] = s;
            at[k] = (
                q.0 + shift.0 + j.0 * dx + j.1 * dy,
                q.1 + shift.1 + j.2 * dx + j.3 * dy,
            );
            sum += s;
            squares += s * s;
        }
    }
    let mean = sum / count as f32;
    let variance = squares / count as f32 - mean * mean;
    if !(variance > 1e-12) {
        return None;
    }
    // The correlation with the patch moved by (ox, oy) of the full picture's pixels; `None` off the picture.
    let correlation = |ox: f64, oy: f64| -> Option<f32> {
        let (mut b, mut bb, mut tb) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..count {
            let s = lb.sample(at[k].0 + ox, at[k].1 + oy)?;
            b += s;
            bb += s * s;
            tb += t[k] * s;
        }
        let mb = b / count as f32;
        let vb = bb / count as f32 - mb * mb;
        if !(vb > 1e-12) {
            return None;
        }
        Some((tb / count as f32 - mean * mb) / (variance * vb).sqrt())
    };
    let (mut best, mut best_score) = ((0i32, 0i32), -2.0f32);
    for oy in -radius..=radius {
        for ox in -radius..=radius {
            let Some(c) = correlation(ox as f64 * lb.scale, oy as f64 * lb.scale) else {
                continue;
            };
            if c > best_score {
                (best, best_score) = ((ox, oy), c);
            }
        }
    }
    if !(best_score > -1.0) {
        return None;
    }
    let tried = Found {
        shift: (
            shift.0 + best.0 as f64 * lb.scale,
            shift.1 + best.1 as f64 * lb.scale,
        ),
        score: best_score,
        axis: (1.0, 0.0),
        off: None,
    };
    if !decides {
        return Some(tried);
    }
    // M, in a's layer's pixels: the gradients' spread about their mean, less what the patch's own values explain
    // of it.
    let (mut sx, mut sy, mut sxx, mut sxy, mut syy) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut stx, mut sty, mut st, mut stt) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for v in 1..(n - 1) {
        for u in 1..(n - 1) {
            let gx = (t[v * n + u + 1] - t[v * n + u - 1]) as f64 / 2.0;
            let gy = (t[(v + 1) * n + u] - t[(v - 1) * n + u]) as f64 / 2.0;
            let c = (t[v * n + u] - mean) as f64;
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
    (sx, sy, st) = (sx / inner, sy / inner, st / inner);
    let spread = stt / inner - st * st;
    if !(spread > 1e-12) {
        return Some(tried);
    }
    let (cx, cy) = (stx / inner - st * sx, sty / inner - st * sy);
    let mxx = ((sxx / inner - sx * sx - cx * cx / spread) / spread).max(0.0);
    let myy = ((syy / inner - sy * sy - cy * cy / spread) / spread).max(0.0);
    let mxy = (sxy / inner - sx * sy - cx * cy / spread) / spread;
    // Then for a shift of b's full picture: δa = J⁻¹ δb / a's scale.
    let det = j.0 * j.3 - j.1 * j.2;
    if !(det.abs() > 1e-6) {
        return Some(tried);
    }
    let k = 1.0 / (det * la.scale);
    let (ia, ib, ic, id) = (j.3 * k, -j.1 * k, -j.2 * k, j.0 * k);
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
        (wxy, most - wxx)
    } else {
        (most - wyy, wxy)
    };
    let length = (axis.0 * axis.0 + axis.1 * axis.1).sqrt();
    axis = if length > 1e-12 {
        (axis.0 / length, axis.1 / length)
    } else {
        (1.0, 0.0)
    };
    let across = (-axis.1, axis.0);

    // How far off it may be each way, in the full picture's pixels; an edge is known across itself alone.
    let unsure = 2.0 * (1.0 - best_score.min(1.0)) as f64 + 0.02;
    let off = |m: f64| -> f64 {
        if m > 1e-12 {
            (unsure / m).sqrt()
        } else {
            f64::INFINITY
        }
    };
    let limit = LOOSEST * lb.scale;
    let mut known = (off(most), off(least));
    if !(known.0 <= limit) {
        return Some(tried);
    }
    let mut both = known.1 <= limit;
    // A top inside what was tried: both ways for a corner; for an edge, along its normal.
    if both {
        if !(best.0.abs() < radius && best.1.abs() < radius) {
            return Some(tried);
        }
    } else if !((best.0 as f64 * axis.0 + best.1 as f64 * axis.1).abs() <= radius as f64 - 1.0) {
        return Some(tried);
    }
    // The top of the parabola through three correlations `h` apart, from the middle one; `None` when it is no top.
    let top = |minus: Option<f32>, middle: f32, plus: Option<f32>, h: f64| -> Option<f64> {
        let (minus, plus) = (minus?, plus?);
        let curve = minus - 2.0 * middle + plus;
        if !(curve < -1e-6) {
            return None;
        }
        Some(
            (h * (minus - plus) as f64 / (2.0 * curve) as f64)
                .min(h)
                .max(-h),
        )
    };
    let mut centre = (best.0 as f64 * lb.scale, best.1 as f64 * lb.scale);
    // Along each of its own directions, a pixel apart and then half of one.
    for h in [lb.scale, lb.scale / 2.0] {
        let Some(middle) = correlation(centre.0, centre.1) else {
            return Some(tried);
        };
        let Some(e) = top(
            correlation(centre.0 - h * axis.0, centre.1 - h * axis.1),
            middle,
            correlation(centre.0 + h * axis.0, centre.1 + h * axis.1),
            h,
        ) else {
            return Some(tried);
        };
        let mut f = 0.0;
        if both {
            match top(
                correlation(centre.0 - h * across.0, centre.1 - h * across.1),
                middle,
                correlation(centre.0 + h * across.0, centre.1 + h * across.1),
                h,
            ) {
                Some(found) => f = found,
                None => both = false,
            }
        }
        centre = (
            centre.0 + e * axis.0 + f * across.0,
            centre.1 + e * axis.1 + f * across.1,
        );
        best_score = middle.max(best_score);
    }
    if !both {
        known.1 = f64::INFINITY;
    }
    Some(Found {
        shift: (shift.0 + centre.0, shift.1 + centre.1),
        score: best_score,
        axis,
        off: Some(known),
    })
}

/// `corners` of `a` found in `b`: those the frames' rotations put inside `b`, and whose patch correlates `least`
/// at least: on small pictures first and the full one last, each look starting from where the one before found
/// it. Each place is also looked for four times as far, from pictures four times smaller again, where the frames
/// have any that small; found both near and far, it is where its surroundings are more alike (`CLEARLY`).
fn pair(
    a: &Frame,
    b: &Frame,
    ia: usize,
    ib: usize,
    corners: &[(f64, f64)],
    reach: i32,
    least: f32,
) -> Vec<Match> {
    if corners.is_empty() || a.levels.is_empty() || b.levels.is_empty() {
        return vec![];
    }
    let fine = a.pixel_angle().max(b.pixel_angle());
    let middle = (a.levels[0].scale * a.pixel_angle()).max(b.levels[0].scale * b.pixel_angle());
    let mut stages: Vec<(f64, i32, i32)> = vec![(middle * 4.0, 4, reach), (middle, 6, 3)];
    if fine < middle / 1.5 {
        stages.push((fine, 7, (middle / fine / 2.0).ceil() as i32 + 1));
    }
    let layers: Vec<(Layer, Layer)> = stages
        .iter()
        .map(|s| (layer(a, s.0), layer(b, s.0)))
        .collect();
    // The pictures to look far on, where the frames have any that small.
    let far = (layer(a, middle * 16.0), layer(b, middle * 16.0));
    let looks_far =
        far.0.scale >= 3.0 * layers[0].0.scale && far.1.scale >= 3.0 * layers[0].1.scale;
    let (bw, bh) = (b.picture.width as f64, b.picture.height as f64);
    let margin = 0.03 * bw.min(bh);
    let out: Vec<Option<Match>> = corners
        .par_iter()
        .map(|&p| {
            let q = b.project(a.direction(p.0, p.1))?;
            if !(q.0 > margin && q.1 > margin && q.0 < bw - 1.0 - margin && q.1 < bh - 1.0 - margin)
            {
                return None;
            }
            let h = 8.0;
            let qx = b.project(a.direction(p.0 + h, p.1))?;
            let qy = b.project(a.direction(p.0, p.1 + h))?;
            let j = (
                (qx.0 - q.0) / h,
                (qy.0 - q.0) / h,
                (qx.1 - q.1) / h,
                (qy.1 - q.1) / h,
            );
            // The looks one after the other from `start`: what the finest sure one found, on which pixels, and
            // how alike the place's surroundings were on the small pictures.
            let found = |start: (f64, f64)| -> Option<(Found, f64, f32)> {
                let mut shift = start;
                let mut kept = None;
                let mut around = 1.0f32;
                for (s, stage) in stages.iter().enumerate() {
                    let Some(found) = look(
                        &layers[s].0,
                        &layers[s].1,
                        p,
                        q,
                        j,
                        shift,
                        stage.1,
                        stage.2,
                        s > 0 || stages.len() == 1,
                    ) else {
                        break;
                    };
                    if s == 0 && stages.len() > 1 {
                        around = found.score;
                    }
                    shift = found.shift;
                    if found.off.is_some() && found.score >= least {
                        kept = Some((found, layers[s].1.scale, around));
                    }
                }
                kept
            };
            // From where the frames said, and from where the far look found the place if that is elsewhere: of
            // the two, the one whose surroundings are more alike, and the nearer unless the farther's clearly are.
            let mut kept = found((0.0, 0.0));
            if looks_far
                && let Some(guide) = look(&far.0, &far.1, p, q, j, (0.0, 0.0), 4, reach, false)
                && guide.shift.0.abs() + guide.shift.1.abs() > 0.0
                && let Some(other) = found(guide.shift)
            {
                match &kept {
                    Some(near) => {
                        if other.2 > near.2 + CLEARLY {
                            kept = Some(other);
                        }
                    }
                    None => kept = Some(other),
                }
            }
            let (found, scale, _) = kept?;
            let off = found.off?;
            // No surer than half a pixel of the picture it was found on, however sharp the patch.
            let (along, across) = (off.0.max(0.5 * scale), off.1.max(0.5 * scale));
            Some(Match {
                a: ia,
                b: ib,
                pa: p,
                pb: (q.0 + found.shift.0, q.1 + found.shift.1),
                score: found.score,
                axis: found.axis,
                along: 1.0 / (along * along),
                across: if across.is_finite() {
                    1.0 / (across * across)
                } else {
                    0.0
                },
                scale,
            })
        })
        .collect();
    out.into_iter().flatten().collect()
}

/// The pairs of frames that may see the same things: their views closer than their half diagonals together.
fn pairs(frames: &[Frame]) -> Vec<(usize, usize)> {
    let half_diagonal = |f: &Frame| -> f64 {
        steady::atan(
            ((f.picture.width * f.picture.width + f.picture.height * f.picture.height) as f64)
                .sqrt()
                / 2.0
                / f.camera.focal,
        )
    };
    let forwards: Vec<[f64; 3]> = frames.iter().map(Frame::forward).collect();
    let near: Vec<(usize, usize)> = (0..frames.len())
        .flat_map(|i| ((i + 1)..frames.len()).map(move |j| (i, j)))
        .filter(|&(i, j)| {
            let (fi, fj) = (forwards[i], forwards[j]);
            let apart =
                steady::acos((fi[0] * fj[0] + fi[1] * fj[1] + fi[2] * fj[2]).clamp(-1.0, 1.0));
            apart < half_diagonal(&frames[i]) + half_diagonal(&frames[j])
        })
        .collect();
    near.into_par_iter()
        .filter(|&(i, j)| {
            overlap(&frames[i], &frames[j]) > 0.03 || overlap(&frames[j], &frames[i]) > 0.03
        })
        .collect()
}

/// Every pair's matches, and how many pairs there were.
pub fn all(frames: &[Frame], least: f32) -> (Vec<Match>, usize) {
    let corners: Vec<Vec<(f64, f64)>> = frames.par_iter().map(|f| corners(f, 24)).collect();
    let pairs = pairs(frames);
    let mut out = vec![];
    for &(i, j) in &pairs {
        out.extend(pair(&frames[i], &frames[j], i, j, &corners[i], 4, least));
    }
    (out, pairs.len())
}
