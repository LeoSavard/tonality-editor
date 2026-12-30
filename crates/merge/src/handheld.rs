// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Frames of a focus stack taken by hand, brought to one of them
//! (docs/research/multi-frame-and-denoise.md, "Focus stacks taken by hand").
//!
//! By hand the camera moves between frames as the focus does: the picture shifts by tens of pixels, its scale
//! by a few parts in a hundred (a quarter, through a long stack), and near things move against far ones. And
//! what is sharp in one frame is a blur in the next, so few details are shared: matching them (`align::align`)
//! finds thirty where it needs hundreds. What two such frames do share is their coarse picture, which defocus
//! leaves alone. So every frame is blurred first, until a frame in focus and one out of it look alike; then
//!
//! 1. an **affine map** from the reference to the frame, with a gain and an offset of its light, by least
//!    squares on the blurred pictures themselves (Lucas and Kanade's way, small pictures first), started from
//!    the map of the frame's neighbour: neighbours differ little, the ends of a stack a lot;
//! 2. a **shift at each point of a grid**, for what an affine map cannot say (parallax, a lens that breathes
//!    unevenly): the move that best lays the frame's blurred picture over the reference's around the point,
//!    believed by how much there is to see there, smoothed, and held to a few pixels;
//! 3. how **alike** the two blurred pictures then are (their correlation): a frame that is not is left out,
//!    rather than the whole stack refused.

use crate::align::{self, Grey, H};
use rayon::prelude::*;

/// How much the frames are blurred before they are compared, in pixels of a proxy 1600 long.
pub const BLUR: f64 = 6.0;
/// Under this, a frame's blurred picture is not the reference's: the subject moved, or it is another view.
pub const ALIKE: f32 = 0.9;
/// A frame must see this much of what the reference sees.
pub const COVERS: f32 = 0.5;

/// What is left after the affine map: a shift in the reference's pixels at each point of a grid `cell` apart,
/// bilinear between.
#[derive(Clone, Debug)]
pub struct Shift {
    pub cols: usize,
    pub rows: usize,
    pub cell: f64,
    pub dx: Vec<f32>,
    pub dy: Vec<f32>,
}

impl Shift {
    pub fn none() -> Self {
        Self {
            cols: 0,
            rows: 0,
            cell: 1.0,
            dx: vec![],
            dy: vec![],
        }
    }

    pub fn at(&self, x: f64, y: f64) -> [f64; 2] {
        if self.cols < 2 || self.rows < 2 {
            return [0.0, 0.0];
        }
        let u = (x / self.cell).clamp(0.0, self.cols as f64 - 1.0 - 1e-6);
        let v = (y / self.cell).clamp(0.0, self.rows as f64 - 1.0 - 1e-6);
        let (i, j) = (u as usize, v as usize);
        let (a, b) = ((u - i as f64) as f32, (v - j as f64) as f32);
        let k = j * self.cols + i;
        let mix = |g: &[f32]| {
            (g[k] * (1.0 - a) + g[k + 1] * a) * (1.0 - b)
                + (g[k + self.cols] * (1.0 - a) + g[k + self.cols + 1] * a) * b
        };
        [mix(&self.dx) as f64, mix(&self.dy) as f64]
    }

    /// The same shift on a picture `s` times larger.
    pub fn scaled(&self, s: f64) -> Self {
        Self {
            cols: self.cols,
            rows: self.rows,
            cell: self.cell * s,
            dx: self.dx.iter().map(|v| v * s as f32).collect(),
            dy: self.dy.iter().map(|v| v * s as f32).collect(),
        }
    }
}

/// A frame brought to the reference.
#[derive(Clone, Debug)]
pub struct Placed {
    /// Reference → frame, in pixels of the proxies.
    pub h: H,
    pub shift: Shift,
    /// How alike the blurred pictures are once placed (−1 to 1).
    pub alike: f32,
    /// The share of the reference the frame sees.
    pub covers: f32,
    /// The frame's scale against the reference: over 1, the frame is the more magnified.
    pub scale: f64,
}

impl Placed {
    pub fn kept(&self) -> bool {
        self.alike >= ALIKE && self.covers >= COVERS
    }
}

/// `g` blurred to about a Gaussian of `sigma`: three box means.
pub fn blurred(g: &Grey, sigma: f64) -> Grey {
    let r = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0).round().max(1.0) as isize;
    let (w, h) = (g.w, g.h);
    let mut a = g.data.clone();
    let mut b = vec![0f32; w * h];
    for _ in 0..3 {
        b.par_chunks_mut(w).zip(a.par_chunks(w)).for_each(|(o, s)| {
            let at = |i: isize| s[i.clamp(0, w as isize - 1) as usize] as f64;
            let mut acc: f64 = (-r..=r).map(at).sum();
            for (x, v) in o.iter_mut().enumerate() {
                *v = (acc / (2 * r + 1) as f64) as f32;
                acc += at(x as isize + r + 1) - at(x as isize - r);
            }
        });
        let cols: Vec<Vec<f32>> = (0..w)
            .into_par_iter()
            .map(|x| {
                let at = |i: isize| b[i.clamp(0, h as isize - 1) as usize * w + x] as f64;
                let mut acc: f64 = (-r..=r).map(at).sum();
                (0..h)
                    .map(|y| {
                        let v = (acc / (2 * r + 1) as f64) as f32;
                        acc += at(y as isize + r + 1) - at(y as isize - r);
                        v
                    })
                    .collect()
            })
            .collect();
        for (x, col) in cols.iter().enumerate() {
            for (y, v) in col.iter().enumerate() {
                a[y * w + x] = *v;
            }
        }
    }
    Grey { w, h, data: a }
}

/// `g` a whole number of times smaller: the mean of each square.
fn smaller(g: &Grey, f: usize) -> Grey {
    let (w, h) = ((g.w / f).max(1), (g.h / f).max(1));
    let data = (0..w * h)
        .into_par_iter()
        .map(|k| {
            let (x, y) = (k % w, k / w);
            let mut s = 0f32;
            for b in 0..f {
                for a in 0..f {
                    s += g.at((x * f + a) as i32, (y * f + b) as i32);
                }
            }
            s / (f * f) as f32
        })
        .collect();
    Grey { w, h, data }
}

/// Bilinear; None outside.
fn sample(g: &Grey, x: f64, y: f64) -> Option<f32> {
    if !(x >= 0.0 && y >= 0.0 && x <= (g.w - 1) as f64 && y <= (g.h - 1) as f64) {
        return None;
    }
    let (x0, y0) = (
        (x as usize).min(g.w.saturating_sub(2)),
        (y as usize).min(g.h.saturating_sub(2)),
    );
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let i = y0 * g.w + x0;
    let (x1, y1) = (if g.w > 1 { 1 } else { 0 }, if g.h > 1 { g.w } else { 0 });
    let top = g.data[i] * (1.0 - fx) + g.data[i + x1] * fx;
    let bot = g.data[i + y1] * (1.0 - fx) + g.data[i + y1 + x1] * fx;
    Some(top * (1.0 - fy) + bot * fy)
}

/// x with A x = b by elimination with the largest pivot.
fn solve(mut a: Vec<f64>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i * n + c].abs().total_cmp(&a[j * n + c].abs()))?;
        if a[p * n + c].abs() < 1e-14 {
            return None;
        }
        if p != c {
            for k in 0..n {
                a.swap(p * n + k, c * n + k);
            }
            b.swap(p, c);
        }
        for r in c + 1..n {
            let f = a[r * n + c] / a[c * n + c];
            for k in c..n {
                a[r * n + k] -= f * a[c * n + k];
            }
            b[r] -= f * b[c];
        }
    }
    let mut x = vec![0f64; n];
    for r in (0..n).rev() {
        let s: f64 = (r + 1..n).map(|k| a[r * n + k] * x[k]).sum();
        x[r] = (b[r] - s) / a[r * n + r];
    }
    Some(x)
}

/// The affine map from `reference` to `frame` (both blurred already), from `start`: least squares on the
/// pictures, with a gain and an offset of the reference's light, on pictures 16, 8, 4 and 2 times smaller.
pub fn affine(reference: &Grey, frame: &Grey, start: &H) -> Option<H> {
    // [a b tx; c d ty] in pixels of the full proxies.
    let mut m = [
        start[0][0],
        start[0][1],
        start[0][2],
        start[1][0],
        start[1][1],
        start[1][2],
    ];
    for f in [16usize, 8, 4, 2] {
        let (r, t) = (smaller(reference, f), smaller(frame, f));
        // A level under a hundred pixels long says nothing a finer one does not say better.
        if r.w.max(r.h) < 96 {
            continue;
        }
        let k = f as f64;
        // The map on this level's pixels (a pixel's middle is (x + ½)·f − ½ of the full picture's).
        let mut q = [
            m[0],
            m[1],
            (m[2] + (m[0] + m[1] - 1.0) * (k - 1.0) / 2.0) / k,
            m[3],
            m[4],
            (m[5] + (m[3] + m[4] - 1.0) * (k - 1.0) / 2.0) / k,
        ];
        let (cx, cy, norm) = (r.w as f64 / 2.0, r.h as f64 / 2.0, r.w.max(r.h) as f64);
        let (mut gain, mut bias) = (1.0f64, 0.0f64);
        for _ in 0..60 {
            // Normal equations of 8 unknowns, a row of the picture at a time.
            let rows: Vec<([f64; 64], [f64; 8], f64)> = (1..r.h - 1)
                .into_par_iter()
                .map(|y| {
                    let (mut ata, mut atb, mut n) = ([0f64; 64], [0f64; 8], 0f64);
                    for x in 1..r.w - 1 {
                        let (u, v) = (x as f64 - cx, y as f64 - cy);
                        let (px, py) = (
                            q[0] * x as f64 + q[1] * y as f64 + q[2],
                            q[3] * x as f64 + q[4] * y as f64 + q[5],
                        );
                        let (Some(c), Some(l), Some(rr), Some(up), Some(dn)) = (
                            sample(&t, px, py),
                            sample(&t, px - 1.0, py),
                            sample(&t, px + 1.0, py),
                            sample(&t, px, py - 1.0),
                            sample(&t, px, py + 1.0),
                        ) else {
                            continue;
                        };
                        let (gx, gy) = (((rr - l) / 2.0) as f64, ((dn - up) / 2.0) as f64);
                        let rv = r.data[y * r.w + x] as f64;
                        let res = c as f64 - gain * rv - bias;
                        let j = [gx * u, gx * v, gx, gy * u, gy * v, gy, -rv, -1.0];
                        for a in 0..8 {
                            atb[a] -= j[a] * res;
                            for b in a..8 {
                                ata[a * 8 + b] += j[a] * j[b];
                            }
                        }
                        n += 1.0;
                    }
                    (ata, atb, n)
                })
                .collect();
            let (mut ata, mut atb, mut n) = (vec![0f64; 64], vec![0f64; 8], 0f64);
            for (a, b, c) in &rows {
                for i in 0..64 {
                    ata[i] += a[i];
                }
                for i in 0..8 {
                    atb[i] += b[i];
                }
                n += c;
            }
            if n < 0.3 * (r.w * r.h) as f64 {
                return None;
            }
            for a in 0..8 {
                for b in 0..a {
                    ata[a * 8 + b] = ata[b * 8 + a];
                }
                ata[a * 8 + a] *= 1.0 + 1e-6;
            }
            let d = solve(ata, atb)?;
            // The first six are of the map about the picture's middle, in this level's pixels.
            q[0] += d[0];
            q[1] += d[1];
            q[2] += d[2] - (d[0] * cx + d[1] * cy);
            q[3] += d[3];
            q[4] += d[4];
            q[5] += d[5] - (d[3] * cx + d[4] * cy);
            gain += d[6];
            bias += d[7];
            let moved = (d[0].abs() + d[1].abs() + d[3].abs() + d[4].abs()) * norm / 2.0
                + d[2].abs()
                + d[5].abs();
            if moved < 0.01 {
                break;
            }
        }
        m = [
            q[0],
            q[1],
            q[2] * k - (q[0] + q[1] - 1.0) * (k - 1.0) / 2.0,
            q[3],
            q[4],
            q[5] * k - (q[3] + q[4] - 1.0) * (k - 1.0) / 2.0,
        ];
        let det = m[0] * m[4] - m[1] * m[3];
        if !(0.25..4.0).contains(&det) {
            return None;
        }
    }
    Some([[m[0], m[1], m[2]], [m[3], m[4], m[5]], [0.0, 0.0, 1.0]])
}

/// What the affine map leaves, at each point of a grid: `Shift`, in the reference's pixels.
pub fn dense(reference: &Grey, frame: &Grey, h: &H) -> Shift {
    let cell = 32.0f64;
    let half = 24i32;
    let (cols, rows) = (
        (reference.w as f64 / cell).ceil() as usize + 1,
        (reference.h as f64 / cell).ceil() as usize + 1,
    );
    let found: Vec<(f32, f32, f32)> = (0..cols * rows)
        .into_par_iter()
        .map(|k| {
            let (cx, cy) = (
                ((k % cols) as f64 * cell) as i32,
                ((k / cols) as f64 * cell) as i32,
            );
            let (mut dx, mut dy, mut sure) = (0f64, 0f64, 0f32);
            for _ in 0..5 {
                let (mut sxx, mut sxy, mut syy, mut sxt, mut syt) = (0f64, 0f64, 0f64, 0f64, 0f64);
                let (mut sx, mut sy, mut st, mut n) = (0f64, 0f64, 0f64, 0f64);
                for y in (cy - half).max(1)..=(cy + half).min(reference.h as i32 - 2) {
                    for x in (cx - half).max(1)..=(cx + half).min(reference.w as i32 - 2) {
                        let p = align::apply(h, [x as f64 + dx, y as f64 + dy]);
                        let Some(f) = sample(frame, p[0], p[1]) else {
                            continue;
                        };
                        let ix = ((reference.at(x + 1, y) - reference.at(x - 1, y)) / 2.0) as f64;
                        let iy = ((reference.at(x, y + 1) - reference.at(x, y - 1)) / 2.0) as f64;
                        let it = (f - reference.at(x, y)) as f64;
                        sxx += ix * ix;
                        sxy += ix * iy;
                        syy += iy * iy;
                        sxt += ix * it;
                        syt += iy * it;
                        sx += ix;
                        sy += iy;
                        st += it;
                        n += 1.0;
                    }
                }
                if n < 0.4 * ((2 * half + 1) * (2 * half + 1)) as f64 {
                    return (0.0, 0.0, 0.0);
                }
                // About the window's means: a frame lighter there is not a frame moved.
                sxx -= sx * sx / n;
                sxy -= sx * sy / n;
                syy -= sy * sy / n;
                sxt -= sx * st / n;
                syt -= sy * st / n;
                let det = sxx * syy - sxy * sxy;
                let trace = sxx + syy;
                let least = trace / 2.0 - (trace * trace / 4.0 - det).max(0.0).sqrt();
                if det < 1e-14 || least / n < 1e-7 {
                    return (0.0, 0.0, 0.0);
                }
                dx -= (syy * sxt - sxy * syt) / det;
                dy -= (sxx * syt - sxy * sxt) / det;
                sure = (least / n) as f32;
                if dx.abs() > 12.0 || dy.abs() > 12.0 {
                    return (0.0, 0.0, 0.0);
                }
            }
            (dx as f32, dy as f32, sure.min(1e-3))
        })
        .collect();
    // Smoothed by how sure each point is; a point with nothing to see takes its neighbours'.
    let spread = |g: &[f32]| -> Vec<f32> {
        (0..cols * rows)
            .map(|k| {
                let (x, y) = ((k % cols) as i32, (k / cols) as i32);
                let mut s = 0f32;
                for b in -1..=1i32 {
                    for a in -1..=1i32 {
                        let (u, v) = (
                            (x + a).clamp(0, cols as i32 - 1) as usize,
                            (y + b).clamp(0, rows as i32 - 1) as usize,
                        );
                        s += g[v * cols + u]
                            * if a == 0 { 2.0 } else { 1.0 }
                            * if b == 0 { 2.0 } else { 1.0 };
                    }
                }
                s / 16.0
            })
            .collect()
    };
    let mut dx: Vec<f32> = found.iter().map(|f| f.0 * f.2).collect();
    let mut dy: Vec<f32> = found.iter().map(|f| f.1 * f.2).collect();
    let mut sure: Vec<f32> = found.iter().map(|f| f.2).collect();
    for _ in 0..4 {
        (dx, dy, sure) = (spread(&dx), spread(&dy), spread(&sure));
    }
    for k in 0..cols * rows {
        if sure[k] > 1e-12 {
            dx[k] /= sure[k];
            dy[k] /= sure[k];
        } else {
            (dx[k], dy[k]) = (0.0, 0.0);
        }
    }
    Shift {
        cols,
        rows,
        cell,
        dx,
        dy,
    }
}

/// How alike the blurred pictures are with the frame placed (their correlation where the frame sees), and the
/// share of the reference it sees.
pub fn alike(reference: &Grey, frame: &Grey, h: &H, shift: &Shift) -> (f32, f32) {
    let rows: Vec<[f64; 6]> = (0..reference.h)
        .into_par_iter()
        .step_by(2)
        .map(|y| {
            let mut s = [0f64; 6];
            for x in (0..reference.w).step_by(2) {
                let d = shift.at(x as f64, y as f64);
                let p = align::apply(h, [x as f64 + d[0], y as f64 + d[1]]);
                let Some(f) = sample(frame, p[0], p[1]) else {
                    continue;
                };
                let (a, b) = (reference.data[y * reference.w + x] as f64, f as f64);
                s[0] += 1.0;
                s[1] += a;
                s[2] += b;
                s[3] += a * a;
                s[4] += b * b;
                s[5] += a * b;
            }
            s
        })
        .collect();
    let mut s = [0f64; 6];
    for r in &rows {
        for i in 0..6 {
            s[i] += r[i];
        }
    }
    let all = (reference.h.div_ceil(2) * reference.w.div_ceil(2)) as f64;
    if s[0] < 16.0 {
        return (0.0, 0.0);
    }
    let (va, vb, cov) = (
        s[3] - s[1] * s[1] / s[0],
        s[4] - s[2] * s[2] / s[0],
        s[5] - s[1] * s[2] / s[0],
    );
    (
        (cov / (va * vb).max(1e-20).sqrt()) as f32,
        (s[0] / all) as f32,
    )
}

fn product(a: &H, b: &H) -> H {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// Every frame of `proxies` (log luminance, about 1600 long, in the order taken) brought to `reference`:
/// outwards from it, each from its neighbour's map and then against the reference itself. None for a frame no
/// map was found for; one found but not alike says so (`Placed::kept`).
pub fn place(proxies: &[Grey], reference: usize) -> Vec<Option<Placed>> {
    let id: H = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let sigma = BLUR * proxies[reference].w.max(proxies[reference].h) as f64 / 1600.0;
    let low: Vec<Grey> = proxies.iter().map(|g| blurred(g, sigma)).collect();
    let n = proxies.len();
    let mut maps: Vec<Option<H>> = vec![None; n];
    maps[reference] = Some(id);
    let ranges: [Vec<usize>; 2] = [(reference + 1..n).collect(), (0..reference).rev().collect()];
    for range in ranges {
        let mut prev = reference;
        for i in range {
            let step = affine(&low[prev], &low[i], &id);
            let guess = step.zip(maps[prev]).map(|(s, m)| product(&s, &m));
            maps[i] = guess.and_then(|g| affine(&low[reference], &low[i], &g).or(Some(g)));
            if maps[i].is_some() {
                prev = i;
            }
        }
    }
    maps.into_par_iter()
        .enumerate()
        .map(|(i, m)| {
            let h = m?;
            let shift = if i == reference {
                Shift::none()
            } else {
                dense(&low[reference], &low[i], &h)
            };
            let (alike, covers) = alike(&low[reference], &low[i], &h, &shift);
            let scale = (h[0][0] * h[1][1] - h[0][1] * h[1][0]).abs().sqrt();
            // The map takes the reference's pixels to the frame's: a frame that is the more magnified spreads
            // the reference over more of its own pixels.
            Some(Placed {
                h,
                shift,
                alike,
                covers,
                scale,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up scene: blobs of many sizes, seen through `map`, blurred by `soft`.
    fn scene(w: usize, h: usize, map: impl Fn(f64, f64) -> (f64, f64) + Sync, soft: f64) -> Grey {
        let blobs: Vec<(f64, f64, f64, f64)> = (0..500u64)
            .map(|k| {
                let r = |s: u64| ((k * 2654435761 + s * 40503) % 10007) as f64 / 10007.0;
                (
                    r(1) * 1.4 - 0.2,
                    r(2) * 1.4 - 0.2,
                    0.006 + 0.03 * r(3) * r(3),
                    r(4) - 0.5,
                )
            })
            .collect();
        let data = (0..w * h)
            .into_par_iter()
            .map(|k| {
                let (x, y) = map((k % w) as f64, (k / w) as f64);
                let (u, v) = (x / w as f64, y / w as f64);
                let mut s = 0.0;
                for b in &blobs {
                    let d2 = (u - b.0).powi(2) + (v - b.1).powi(2);
                    s += b.3 * (-d2 / (2.0 * b.2 * b.2)).exp();
                }
                s as f32
            })
            .collect();
        let g = Grey { w, h, data };
        if soft > 0.0 { blurred(&g, soft) } else { g }
    }

    #[test]
    fn frames_taken_by_hand_are_brought_to_the_middle_one() {
        let (w, h) = (480, 320);
        // Five frames: the scale and the place run through them, each blurred differently.
        let frames: Vec<Grey> = (0..5)
            .map(|i| {
                scene(
                    w,
                    h,
                    |x, y| {
                        // The frame's pixel sees the scene where the reference's pixel that maps to it does.
                        let s = 1.0 + 0.03 * (i as f64 - 2.0);
                        let (tx, ty) = (9.0 * (i as f64 - 2.0), -5.0 * (i as f64 - 2.0));
                        ((x - 240.0 - tx) / s + 240.0, (y - 160.0 - ty) / s + 160.0)
                    },
                    [0.6, 0.3, 0.0, 0.4, 0.7][i],
                )
            })
            .collect();
        let placed = place(&frames, 2);
        for (i, p) in placed.iter().enumerate() {
            let p = p.as_ref().expect("placed");
            assert!(p.kept(), "frame {i}: alike {} covers {}", p.alike, p.covers);
            assert!(
                (p.scale - (1.0 + 0.03 * (i as f64 - 2.0))).abs() < 0.012,
                "frame {i}: scale {}",
                p.scale
            );
            // A point of the reference lands where the truth says, within three pixels of 480: this scene is smooth
            // once blurred, and maps a percent apart lay it over itself equally well (0.99997 alike either way).
            // A photograph holds a map far tighter; this test is of the method's whole, not of its precision.
            for (x, y) in [(120.0, 80.0), (360.0, 240.0), (240.0, 160.0)] {
                let d = p.shift.at(x, y);
                let q = align::apply(&p.h, [x + d[0], y + d[1]]);
                let s = 1.0 + 0.03 * (i as f64 - 2.0);
                let e = (
                    s * (x - 240.0) + 240.0 + 9.0 * (i as f64 - 2.0),
                    s * (y - 160.0) + 160.0 - 5.0 * (i as f64 - 2.0),
                );
                assert!(
                    (q[0] - e.0).abs() < 3.0 && (q[1] - e.1).abs() < 3.0,
                    "frame {i} at {x},{y}: {q:?} against {e:?}"
                );
            }
        }
    }

    #[test]
    fn another_view_is_left_out() {
        let (w, h) = (480, 320);
        let a = scene(w, h, |x, y| (x, y), 0.0);
        let b = scene(w, h, |x, y| (x + 2.0, y + 1.0), 2.0);
        // Elsewhere in the scene altogether.
        let c = scene(
            w,
            h,
            |x, y| (w as f64 - x + 300.0, h as f64 - y + 500.0),
            0.0,
        );
        let placed = place(&[b, a, c], 1);
        assert!(placed[0].as_ref().is_some_and(|p| p.kept()));
        assert!(!placed[2].as_ref().is_some_and(|p| p.kept()));
    }
}
