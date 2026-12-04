// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! A 3D table fitted to colour pairs: input (Tonalité's colour) → target (the camera's), both P3-encoded 0…1.
//!
//! What is fitted is the change, target − input, on top of the identity (which a trilinear table reproduces
//! exactly): each pair's change is spread over the eight cells around its input, and the change field is the
//! smoothest one that agrees with the data where there is data — least squares with a neighbour term (λ) and a
//! faint pull toward no change (μ), solved by Gauss–Seidel. Cells no photo reached take the change of the ones
//! around them and, far from any, fade to none: black stays black, white white. Two passes then fit what is
//! left over, as the table will be read (trilinearly), so it agrees with the data as the LUT tool applies it.

use std::io::Write;

pub struct Acc {
    pub n: usize,
    w: Vec<f64>,
    t: Vec<[f64; 3]>,
}

impl Acc {
    pub fn new(n: usize) -> Self {
        Self {
            n,
            w: vec![0.0; n * n * n],
            t: vec![[0.0; 3]; n * n * n],
        }
    }

    fn corners(&self, c: [f32; 3]) -> [(usize, f64); 8] {
        let s = self.n - 1;
        // The cell below, at most the last one but one, so 1.0 reads the last cell at a fraction of exactly 1.
        let p = c.map(|v| v.clamp(0.0, 1.0) as f64 * s as f64);
        let i = p.map(|v| (v.floor() as usize).min(s - 1));
        let f = [p[0] - i[0] as f64, p[1] - i[1] as f64, p[2] - i[2] as f64];
        let n = self.n;
        std::array::from_fn(|k| {
            let (dr, dg, db) = (k & 1, (k >> 1) & 1, (k >> 2) & 1);
            let w = (if dr == 1 { f[0] } else { 1.0 - f[0] })
                * (if dg == 1 { f[1] } else { 1.0 - f[1] })
                * (if db == 1 { f[2] } else { 1.0 - f[2] });
            (((i[2] + db) * n + (i[1] + dg)) * n + (i[0] + dr), w)
        })
    }

    /// One pair, with a weight (each photo weighs the same: 1 / its pair count).
    pub fn add(&mut self, input: [f32; 3], target: [f32; 3], weight: f64) {
        for (idx, k) in self.corners(input) {
            let w = weight * k;
            self.w[idx] += w;
            for (acc, t) in self.t[idx].iter_mut().zip(target) {
                *acc += w * t as f64;
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    pub n: usize,
    /// Red fastest, then green, then blue, as `.cube` lists them.
    pub v: Vec<[f32; 3]>,
}

fn coord(n: usize, idx: usize) -> [f32; 3] {
    let s = (n - 1) as f32;
    [
        (idx % n) as f32 / s,
        ((idx / n) % n) as f32 / s,
        (idx / (n * n)) as f32 / s,
    ]
}

impl Lut {
    pub fn identity(n: usize) -> Self {
        Self {
            n,
            v: (0..n * n * n).map(|i| coord(n, i)).collect(),
        }
    }

    /// Trilinear lookup.
    pub fn eval(&self, c: [f32; 3]) -> [f32; 3] {
        let acc = Acc {
            n: self.n,
            w: Vec::new(),
            t: Vec::new(),
        };
        let mut out = [0f32; 3];
        for (idx, k) in acc.corners(c) {
            for (o, v) in out.iter_mut().zip(self.v[idx]) {
                *o += (k as f32) * v;
            }
        }
        out
    }

    /// The smoothest table near `base` (offsets on top of it) agreeing with `acc` (targets as offsets from
    /// `base`'s value at the same input are what `acc` holds when `residual` is true).
    fn solve(acc: &Acc, prior: &Lut, lambda: f64, mu: f64, iters: usize) -> Lut {
        let n = acc.n;
        let nz: Vec<f64> = acc.w.iter().copied().filter(|w| *w > 0.0).collect();
        let scale = if nz.is_empty() {
            1.0
        } else {
            nz.len() as f64 / nz.iter().sum::<f64>()
        };
        let mut v: Vec<[f64; 3]> = prior.v.iter().map(|c| c.map(|x| x as f64)).collect();
        let p: Vec<[f64; 3]> = prior.v.iter().map(|c| c.map(|x| x as f64)).collect();
        for _ in 0..iters {
            for idx in 0..n * n * n {
                let (r, g, b) = (idx % n, (idx / n) % n, idx / (n * n));
                let mut sum = [0f64; 3];
                let mut deg = 0f64;
                let mut nb = |j: usize| {
                    for c in 0..3 {
                        sum[c] += v[j][c];
                    }
                    deg += 1.0;
                };
                if r > 0 {
                    nb(idx - 1)
                }
                if r + 1 < n {
                    nb(idx + 1)
                }
                if g > 0 {
                    nb(idx - n)
                }
                if g + 1 < n {
                    nb(idx + n)
                }
                if b > 0 {
                    nb(idx - n * n)
                }
                if b + 1 < n {
                    nb(idx + n * n)
                }
                let w = acc.w[idx] * scale;
                for c in 0..3 {
                    v[idx][c] = (acc.t[idx][c] * scale + lambda * sum[c] + mu * p[idx][c])
                        / (w + lambda * deg + mu);
                }
            }
        }
        Lut {
            n,
            v: v.into_iter().map(|c| c.map(|x| x as f32)).collect(),
        }
    }

    /// Fit to weighted pairs `(input, target, weight)`.
    pub fn fit(n: usize, pairs: &[([f32; 3], [f32; 3], f64)]) -> Lut {
        // The change each pair asks for, smoothed into a field that fades to none away from the data.
        let mut acc = Acc::new(n);
        for (i, t, w) in pairs {
            acc.add(*i, [t[0] - i[0], t[1] - i[1], t[2] - i[2]], *w);
        }
        let zero = Lut {
            n,
            v: vec![[0.0; 3]; n * n * n],
        };
        let change = Self::solve(&acc, &zero, 0.5, 0.01, 300);
        let mut lut = Lut::identity(n);
        for (a, d) in lut.v.iter_mut().zip(&change.v) {
            for (x, dx) in a.iter_mut().zip(d) {
                *x = (*x + dx).clamp(0.0, 1.0);
            }
        }
        // What the trilinear reading leaves over, fitted again on top (offsets, pulled toward none).
        for _ in 0..2 {
            let mut res = Acc::new(n);
            for (i, t, w) in pairs {
                let e = lut.eval(*i);
                res.add(*i, [t[0] - e[0], t[1] - e[1], t[2] - e[2]], *w);
            }
            let zero = Lut {
                n,
                v: vec![[0.0; 3]; n * n * n],
            };
            let d = Self::solve(&res, &zero, 1.0, 0.05, 200);
            for (a, b) in lut.v.iter_mut().zip(&d.v) {
                for (x, dx) in a.iter_mut().zip(b) {
                    *x = (*x + dx).clamp(0.0, 1.0);
                }
            }
        }
        lut
    }

    /// As a `.cube` file (Adobe's Cube LUT Specification 1.0), which Tonalité's LUT tool reads.
    pub fn write_cube(&self, path: &std::path::Path, title: &str) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
        writeln!(f, "TITLE \"{}\"", title.replace('"', "'"))?;
        writeln!(
            f,
            "# Fitted by tonality-camfit: Tonalité's rendering at its defaults → the camera's own JPEG."
        )?;
        writeln!(
            f,
            "# Space: Display P3 (P3 primaries, D65, the sRGB curve) — choose Display P3 in the LUT tool."
        )?;
        writeln!(f, "LUT_3D_SIZE {}", self.n)?;
        for c in &self.v {
            writeln!(f, "{:.6} {:.6} {:.6}", c[0], c[1], c[2])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_reads_back_its_input() {
        let l = Lut::identity(9);
        for c in [
            [0.0, 0.0, 0.0],
            [0.3, 0.6, 0.9],
            [1.0, 1.0, 1.0],
            [0.123, 0.877, 0.5],
        ] {
            let e = l.eval(c);
            assert!(
                e.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-5),
                "{c:?} → {e:?}"
            );
        }
    }

    #[test]
    fn a_known_transform_is_recovered_where_there_is_data() {
        // The "camera": a gamma on each channel and a warm shift, sampled on a cloud of inputs.
        let cam = |c: [f32; 3]| {
            [
                (c[0].powf(0.8) + 0.03).min(1.0),
                c[1].powf(0.9),
                (c[2].powf(1.1) - 0.02).max(0.0),
            ]
        };
        let mut pairs = Vec::new();
        let mut s = 12345u64;
        let mut rnd = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 10_000) as f32 / 10_000.0
        };
        for _ in 0..40_000 {
            let c = [0.1 + 0.8 * rnd(), 0.1 + 0.8 * rnd(), 0.1 + 0.8 * rnd()];
            pairs.push((c, cam(c), 1.0));
        }
        let lut = Lut::fit(17, &pairs);
        let mut worst = 0f32;
        for _ in 0..500 {
            let c = [0.15 + 0.7 * rnd(), 0.15 + 0.7 * rnd(), 0.15 + 0.7 * rnd()];
            let (e, t) = (lut.eval(c), cam(c));
            worst = worst.max((0..3).map(|k| (e[k] - t[k]).abs()).fold(0.0, f32::max));
        }
        assert!(worst < 0.01, "worst error {worst}");
        // Far from any data (a corner), it stays sane: within the domain and near the identity's ordering.
        let corner = lut.eval([0.0, 0.0, 0.0]);
        assert!(
            corner.iter().all(|v| (0.0..=0.15).contains(v)),
            "{corner:?}"
        );
    }
}
