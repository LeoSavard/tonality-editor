// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The least squares of the tone smoothing (`Photometric::smoothed_at`): Tonalité for iPhone's `Tones.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again. Every frame a grid of corrections, found from the places
//! two frames share. The unknowns are many (36 a frame) and each sample touches eight: the normal equations are
//! kept as blocks, one a frame and one for every two frames that overlap, and solved by conjugate gradients.

use super::colours::Sight;
use super::frame::Frame;
use super::photometric::{NODES, TONE_GRID, spread};
use std::ops::Range;

/// Where a sample is on a frame's grid: the first of the four points around it, and the four's weights.
#[derive(Clone, Copy)]
struct Place {
    first: usize,
    w: [f64; 4],
}

impl Place {
    fn new(v: &Frame, p: (f64, f64)) -> Place {
        let g = TONE_GRID;
        let u = ((p.0 + 0.5) / v.picture.width as f64).max(0.0).min(1.0) * (g - 1) as f64;
        let t = ((p.1 + 0.5) / v.picture.height as f64).max(0.0).min(1.0) * (g - 1) as f64;
        let (u0, t0) = ((u as usize).min(g - 2), (t as usize).min(g - 2));
        let (fu, ft) = (u - u0 as f64, t - t0 as f64);
        Place {
            first: t0 * g + u0,
            w: [
                (1.0 - fu) * (1.0 - ft),
                fu * (1.0 - ft),
                (1.0 - fu) * ft,
                fu * ft,
            ],
        }
    }

    /// The grid's value there, a frame's grid starting at `base`.
    #[inline(always)]
    fn of(&self, x: &[f64], base: usize) -> f64 {
        let (i, g) = (base + self.first, TONE_GRID);
        self.w[0] * x[i] + self.w[1] * x[i + 1] + self.w[2] * x[i + g] + self.w[3] * x[i + g + 1]
    }

    /// The four points and their weights.
    #[inline(always)]
    fn points(&self) -> [(usize, f64); 4] {
        let (i, g) = (self.first, TONE_GRID);
        [
            (i, self.w[0]),
            (i + 1, self.w[1]),
            (i + g, self.w[2]),
            (i + g + 1, self.w[3]),
        ]
    }
}

/// The samples of one pair of frames, one after the other in the list.
struct Pair {
    a: usize,
    b: usize,
    range: Range<usize>,
}

pub struct Tones {
    count: usize,
    places: Vec<(Place, Place)>,
    pairs: Vec<Pair>,
}

impl Tones {
    pub fn new(frames: &[Frame], sights: &[Sight]) -> Tones {
        let places = sights
            .iter()
            .map(|s| {
                (
                    Place::new(&frames[s.a], s.pa),
                    Place::new(&frames[s.b], s.pb),
                )
            })
            .collect();
        let mut pairs = vec![];
        let mut from = 0;
        for k in 1..=sights.len() {
            let first = &sights[from];
            if k == sights.len() || (sights[k].a, sights[k].b) != (first.a, first.b) {
                pairs.push(Pair {
                    a: first.a,
                    b: first.b,
                    range: from..k,
                });
                from = k;
            }
        }
        Tones {
            count: frames.len(),
            places,
            pairs,
        }
    }

    /// Every frame's grid, one after the other, for samples of `values`, each believed by its weight and by how
    /// near the fit before it is (Cauchy's weight): what moved between two frames pulls a tone little.
    pub fn settle(&self, values: &[f64], weights: &[f64]) -> Vec<f64> {
        let (n, g) = (NODES, TONE_GRID);
        let mut x = vec![0.0f64; self.count * n];
        for _ in 0..8 {
            let mut errors = values.to_vec();
            for p in &self.pairs {
                for k in p.range.clone() {
                    let (pa, pb) = &self.places[k];
                    errors[k] -= pa.of(&x, p.a * n) - pb.of(&x, p.b * n);
                }
            }
            let scale = spread(&errors);
            // The normal equations: a block a frame, a block a pair (what `a`'s points have to do with `b`'s).
            let mut own = vec![0.0f64; self.count * n * n];
            let mut shared = vec![0.0f64; self.pairs.len() * n * n];
            let mut right = vec![0.0f64; self.count * n];
            let mut light = vec![0.0f64; self.count];
            for (q, p) in self.pairs.iter().enumerate() {
                for k in p.range.clone() {
                    let e = errors[k] / scale;
                    let w = weights[k] / (1.0 + e * e);
                    let (pa, pb) = (self.places[k].0.points(), self.places[k].1.points());
                    light[p.a] += w;
                    light[p.b] += w;
                    for (i, wi) in pa {
                        right[p.a * n + i] += w * wi * values[k];
                        for (j, wj) in pa {
                            own[(p.a * n + i) * n + j] += w * wi * wj;
                        }
                        for (j, wj) in pb {
                            shared[(q * n + i) * n + j] -= w * wi * wj;
                        }
                    }
                    for (i, wi) in pb {
                        right[p.b * n + i] -= w * wi * values[k];
                        for (j, wj) in pb {
                            own[(p.b * n + i) * n + j] += w * wi * wj;
                        }
                    }
                }
            }
            // Each point held to its neighbours (smoothness) as strongly as a fiftieth of the samples one of its
            // frame's points has, and towards none by a five hundredth: of its own frame's, so that a dark
            // frame, whose samples weigh little, is held no harder than a bright one.
            for (f, light) in light.iter().enumerate() {
                let each = 4.0 * light / n as f64;
                let (smooth, ridge) = ((each * 0.02).max(1.0), (each * 0.002).max(0.1));
                let block = &mut own[f * n * n..(f + 1) * n * n];
                let tie = |block: &mut [f64], i: usize, j: usize| {
                    block[i * n + i] += smooth;
                    block[j * n + j] += smooth;
                    block[i * n + j] -= smooth;
                    block[j * n + i] -= smooth;
                };
                for i in 0..n {
                    block[i * n + i] += ridge;
                    if i % g + 1 < g {
                        tie(block, i, i + 1);
                    }
                    if i + g < n {
                        tie(block, i, i + g);
                    }
                }
            }
            x = self.solve(&own, &shared, &right, x);
        }
        x
    }

    /// The blocks times `x`.
    fn times(&self, own: &[f64], shared: &[f64], x: &[f64]) -> Vec<f64> {
        let n = NODES;
        let mut out = vec![0.0f64; x.len()];
        for f in 0..self.count {
            for i in 0..n {
                let mut sum = 0.0;
                for j in 0..n {
                    sum += own[(f * n + i) * n + j] * x[f * n + j];
                }
                out[f * n + i] += sum;
            }
        }
        for (q, p) in self.pairs.iter().enumerate() {
            for i in 0..n {
                let mut sum = 0.0;
                let xi = x[p.a * n + i];
                for j in 0..n {
                    let v = shared[(q * n + i) * n + j];
                    sum += v * x[p.b * n + j];
                    out[p.b * n + j] += v * xi;
                }
                out[p.a * n + i] += sum;
            }
        }
        out
    }

    /// Conjugate gradients on the blocks, from `start`.
    fn solve(&self, own: &[f64], shared: &[f64], right: &[f64], start: Vec<f64>) -> Vec<f64> {
        let square = |v: &[f64]| v.iter().fold(0.0f64, |s, v| s + v * v);
        let mut x = start;
        let mut r: Vec<f64> = right
            .iter()
            .zip(self.times(own, shared, &x))
            .map(|(b, ax)| b - ax)
            .collect();
        let mut p = r.clone();
        let mut rr = square(&r);
        let stop = square(right) * 1e-10;
        for _ in 0..300 {
            if !(rr > stop) {
                break;
            }
            let ap = self.times(own, shared, &p);
            let pap = p.iter().zip(&ap).fold(0.0f64, |s, (p, ap)| s + p * ap);
            if !(pap > 0.0) {
                break;
            }
            let alpha = rr / pap;
            for k in 0..x.len() {
                x[k] += alpha * p[k];
                r[k] -= alpha * ap[k];
            }
            let next = square(&r);
            let beta = next / rr;
            for k in 0..x.len() {
                p[k] = r[k] + beta * p[k];
            }
            rr = next;
        }
        x
    }
}
