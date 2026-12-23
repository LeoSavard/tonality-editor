// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Where each frame looked, refined on the pictures themselves: the `Align` of Tonalité for iPhone's `Align.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again, for frames that come with what the phone's motion said.
//! Each frame is turned, a fraction of a degree at a time, until its luminance matches the frames already placed
//! where they overlap (their normalised correlation in small tiles), from the frame the others overlap most,
//! outwards; small pictures first, then larger ones.
//!
//! The scores of a grid or of a cube's points are worked out at once on every core; which of them wins is then
//! decided in the phone's order, so the answer is the phone's.

use super::frame::Frame;
use super::rotation::{Rotation, V3};
use rayon::prelude::*;

/// A point of a placed frame's luminance: its world direction, its value and the tile it falls in.
pub struct Sample {
    d: V3,
    v: f32,
    tile: usize,
}

const TILE: usize = 8;

/// Points of `a`'s luminance at `level` where `b` sees them.
fn samples(a: &Frame, level: usize, b: &Frame) -> Vec<Sample> {
    let l = &a.levels[level.min(a.levels.len() - 1)];
    // Every other point, or fewer on a large level: some 30 000 at most.
    let step = (((l.width * l.height) as f64 / 30_000.0).sqrt().ceil() as usize).max(2);
    let mut out = vec![];
    let across = l.width / (step * TILE) + 1;
    let margin = 0.08;
    let (bw, bh) = (b.picture.width as f64, b.picture.height as f64);
    for y in (step / 2..l.height).step_by(step) {
        for x in (step / 2..l.width).step_by(step) {
            let (px, py) = (
                (x as f64 + 0.5) * l.scale - 0.5,
                (y as f64 + 0.5) * l.scale - 0.5,
            );
            let d = a.direction(px, py);
            let Some(p) = b.project(d) else { continue };
            if !(p.0 > bw * margin
                && p.1 > bh * margin
                && p.0 < bw * (1.0 - margin)
                && p.1 < bh * (1.0 - margin))
            {
                continue;
            }
            out.push(Sample {
                d,
                v: l.values[y * l.width + x],
                tile: (y / (step * TILE)) * across + x / (step * TILE),
            });
        }
    }
    out
}

/// The level of `v` whose pixels span about `angle` radians.
fn level(v: &Frame, angle: f64) -> usize {
    let mut best = 0;
    for (i, l) in v.levels.iter().enumerate() {
        if l.scale * v.pixel_angle() <= angle * 1.5 {
            best = i;
        }
    }
    best
}

/// How well `child`, turned so, matches the samples: the correlation in each tile, weighted by its samples.
fn score(child: &Frame, level: usize, rotation: &Rotation, sets: &[Vec<Sample>]) -> f64 {
    let l = &child.levels[level];
    let (mut total, mut weight) = (0.0f64, 0.0f64);
    // Each tile's sums, six a tile: n, a, b, aa, bb, ab.
    let mut sums: Vec<f64> = vec![];
    for set in sets {
        let tiles = set.iter().map(|s| s.tile + 1).max().unwrap_or(0);
        sums.clear();
        sums.resize(tiles * 6, 0.0);
        for s in set {
            let Some(p) = child.project_turned(s.d, rotation) else {
                continue;
            };
            let Some(b) = l.sample((p.0 + 0.5) / l.scale - 0.5, (p.1 + 0.5) / l.scale - 0.5) else {
                continue;
            };
            let (a, bb, k) = (s.v as f64, b as f64, s.tile * 6);
            sums[k] += 1.0;
            sums[k + 1] += a;
            sums[k + 2] += bb;
            sums[k + 3] += a * a;
            sums[k + 4] += bb * bb;
            sums[k + 5] += a * bb;
        }
        for t in sums.as_chunks::<6>().0 {
            if !(t[0] >= 16.0) {
                continue;
            }
            let n = t[0];
            let (ma, mb) = (t[1] / n, t[2] / n);
            let cov = t[5] / n - ma * mb;
            let (va, vb) = (t[3] / n - ma * ma, t[4] / n - mb * mb);
            if !(va > 1e-10 && vb > 1e-10) {
                continue;
            }
            total += cov / (va * vb).sqrt() * n;
            weight += n;
        }
    }
    if weight >= 30.0 { total / weight } else { -2.0 }
}

/// The share of `a`'s picture that `b` sees, roughly.
pub fn overlap(a: &Frame, b: &Frame) -> f64 {
    let l = a.levels.last().unwrap();
    let (mut seen, mut all) = (0usize, 0usize);
    let (bw, bh) = (b.picture.width as f64, b.picture.height as f64);
    for y in (0..l.height).step_by(2) {
        for x in (0..l.width).step_by(2) {
            all += 1;
            let d = a.direction((x as f64 + 0.5) * l.scale, (y as f64 + 0.5) * l.scale);
            if let Some(p) = b.project(d)
                && p.0 >= 0.0
                && p.1 >= 0.0
                && p.0 < bw
                && p.1 < bh
            {
                seen += 1;
            }
        }
    }
    seen as f64 / all.max(1) as f64
}

/// What the alignment did to each frame.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Degrees each frame was turned.
    pub turned: Vec<f64>,
    /// Its correlation with the frames placed before it.
    pub score: Vec<f64>,
    /// Frames left where the motion said: too little in them to match (a correlation under the trust).
    pub kept: Vec<bool>,
    pub root: usize,
}

/// Refines every frame's rotation but the root's (the frame overlapping the others most, or `root`), each within
/// `range` radians of where it was said to look. A frame whose best match correlates under `trust` stays where it
/// was said to look.
pub fn refine(frames: &mut [Frame], root: Option<usize>, range: f64, trust: f64) -> Report {
    let count = frames.len();
    let mut report = Report {
        turned: vec![0.0; count],
        score: vec![1.0; count],
        kept: vec![false; count],
        root: 0,
    };
    if count <= 1 {
        return report;
    }
    let overlaps: Vec<Vec<f64>> = (0..count)
        .into_par_iter()
        .map(|i| {
            (0..count)
                .map(|j| {
                    if i != j {
                        overlap(&frames[i], &frames[j])
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    let sum = |row: &[f64]| row.iter().fold(0.0, |s, v| s + v);
    // The first of those that overlap the others most.
    let first = root.unwrap_or_else(|| {
        let mut best = 0;
        for i in 1..count {
            if sum(&overlaps[best]) < sum(&overlaps[i]) {
                best = i;
            }
        }
        best
    });
    report.root = first;
    let mut placed = vec![first];
    let mut left: Vec<usize> = (0..count).filter(|i| *i != first).collect();
    while !left.is_empty() {
        // The frame that overlaps the placed ones most; of two that overlap them alike, the first.
        let with = |a: usize| {
            placed
                .iter()
                .fold(0.0, |s, p| s + overlaps[a][*p] + overlaps[*p][a])
        };
        let mut at = 0;
        for k in 1..left.len() {
            if with(left[at]) < with(left[k]) {
                at = k;
            }
        }
        let next = left.remove(at);
        let neighbours: Vec<usize> = placed
            .iter()
            .copied()
            .filter(|p| overlaps[next][*p] + overlaps[*p][next] > 0.02)
            .collect();
        if !neighbours.is_empty() {
            let against: Vec<&Frame> = neighbours.iter().map(|p| &frames[*p]).collect();
            let (rotation, score) = refine_one(&frames[next], &against, range, true);
            report.score[next] = score;
            if score >= trust {
                report.turned[next] = rotation.mul(&frames[next].rotation.transposed()).angle()
                    * 180.0
                    / std::f64::consts::PI;
                frames[next].rotation = rotation;
            } else {
                report.kept[next] = true;
            }
        }
        placed.push(next);
    }
    report
}

type Turn = (f64, f64, f64);

/// One frame against those placed: a grid over the range on small pictures, then a finer search on larger ones.
fn refine_one(child: &Frame, placed: &[&Frame], range: f64, grid: bool) -> (Rotation, f64) {
    let start = child.rotation;
    let mut best: Turn = (0.0, 0.0, 0.0);
    let mut best_score = -2.0;
    // Coarse to fine: the grid over the range, if asked; then climbs, each finer than the one before, the last at
    // the picture's own pixels.
    let mut passes: Vec<(f64, bool)> = if grid {
        vec![(range / 12.0, true)]
    } else {
        vec![]
    };
    let mut angle = if grid { range / 24.0 } else { range / 2.0 };
    while angle > child.pixel_angle() * 1.5 {
        passes.push((angle, false));
        angle /= 2.0;
    }
    passes.push((child.pixel_angle(), false));
    for (angle, grid) in passes {
        let lc = level(child, angle);
        // The frames placed at pixels as large as the child's: a sharp picture against a blurred one leans.
        let seen = child.levels[lc].scale * child.pixel_angle();
        let sets: Vec<Vec<Sample>> = placed
            .par_iter()
            .map(|p| samples(p, level(p, seen), child))
            .collect();
        let s = |a: Turn| {
            score(
                child,
                lc,
                &Rotation::turn([a.0, a.1, a.2]).mul(&start),
                &sets,
            )
        };
        best_score = s(best);
        if grid {
            let n = 12i32;
            let tried: Vec<Turn> = (-n..=n)
                .flat_map(|i| (-n..=n).map(move |j| (i, j)))
                .map(|(i, j)| {
                    (
                        i as f64 * range / n as f64,
                        j as f64 * range / n as f64,
                        best.2,
                    )
                })
                .collect();
            let scores: Vec<f64> = tried.par_iter().map(|a| s(*a)).collect();
            for (a, v) in tried.iter().zip(scores) {
                if v > best_score {
                    (best, best_score) = (*a, v);
                }
            }
        }
        (best, best_score) = climb(&s, best, best_score, angle, angle / 8.0);
    }
    (
        Rotation::turn([best.0, best.1, best.2]).mul(&start),
        best_score,
    )
}

/// The top of `f` near `start`: the 27 points of a cube `step` across fitted with a quadratic, whose top is tried;
/// the best point of the cube kept when that is no better; the cube halved when its middle is best, down to
/// `smallest`.
fn climb(
    f: &(impl Fn(Turn) -> f64 + Sync),
    start: Turn,
    score: f64,
    step: f64,
    smallest: f64,
) -> (Turn, f64) {
    let (mut best, mut best_score, mut h) = (start, score, step);
    let mut rounds = 0;
    let at = |i: usize, axis: usize| -> i32 {
        (match axis {
            0 => i % 3,
            1 => i / 3 % 3,
            _ => i / 9,
        }) as i32
            - 1
    };
    while h >= smallest && rounds < 40 {
        rounds += 1;
        let v: Vec<f64> = (0..27usize)
            .into_par_iter()
            .map(|i| {
                if i == 13 {
                    best_score
                } else {
                    f((
                        best.0 + at(i, 0) as f64 * h,
                        best.1 + at(i, 1) as f64 * h,
                        best.2 + at(i, 2) as f64 * h,
                    ))
                }
            })
            .collect();
        let mut top = (13usize, best_score);
        for (i, v) in v.iter().enumerate() {
            if *v > top.1 {
                top = (i, *v);
            }
        }
        // The quadratic: gradient and curvature from the cube's faces and edges (in steps of h).
        let (mut g, mut hess) = ([0.0f64; 3], [[0.0f64; 3]; 3]);
        for a in 0..3 {
            let (mut plus, mut minus, mut middle) = (0.0, 0.0, 0.0);
            for (i, v) in v.iter().enumerate() {
                match at(i, a) {
                    1 => plus += v,
                    -1 => minus += v,
                    _ => middle += v,
                }
            }
            g[a] = (plus - minus) / 18.0;
            hess[a][a] = (plus + minus - 2.0 * middle) / 9.0;
            for b in (a + 1)..3 {
                let mut sum = 0.0;
                for (i, v) in v.iter().enumerate() {
                    sum += v * (at(i, a) * at(i, b)) as f64;
                }
                hess[a][b] = sum / 12.0;
                hess[b][a] = hess[a][b];
            }
        }
        let mut moved = false;
        if let Some(d) = solve3(&hess, [-g[0], -g[1], -g[2]]) {
            let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let k = if length > 2.0 { 2.0 / length } else { 1.0 };
            let a = (
                best.0 + d[0] * k * h,
                best.1 + d[1] * k * h,
                best.2 + d[2] * k * h,
            );
            let value = f(a);
            if value > top.1 + 1e-12 {
                (best, best_score, moved) = (a, value, true);
            }
        }
        if !moved && top.0 != 13 {
            best = (
                best.0 + at(top.0, 0) as f64 * h,
                best.1 + at(top.0, 1) as f64 * h,
                best.2 + at(top.0, 2) as f64 * h,
            );
            best_score = top.1;
            moved = true;
        }
        if !moved {
            h /= 2.0;
        }
    }
    (best, best_score)
}

/// x with A x = b for a 3 × 3 A (Cramer); `None` when A is nearly singular.
fn solve3(a: &[[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    fn det(m: &[[f64; 3]; 3]) -> f64 {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }
    let d = det(a);
    let size = a.iter().flatten().fold(0.0f64, |s, v| s.max(v.abs()));
    if !(d.abs() > 1e-12 * size * size * size && size > 0.0) {
        return None;
    }
    Some(std::array::from_fn(|c| {
        let mut m = *a;
        for r in 0..3 {
            m[r][c] = b[r];
        }
        det(&m) / d
    }))
}
