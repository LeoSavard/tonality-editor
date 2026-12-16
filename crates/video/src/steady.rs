// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video-steady` (docs/VIDEO.md, "Steadying"): a clip's shaking measured, and each frame's warp against it.
//! Tonalité for iPhone steadies the same two ways, and this is its code ported step for step
//! (`Cut/ClipEdit.swift`, `Cut/MotionSteadying.swift`, `Export/SteadyAnalysis.swift`):
//!
//! - **By the phone's motion**, where a take carries it (`motion.csv`, `frames.csv`, `stats.json` beside the film):
//!   where the camera looked at each frame, that path smoothed, and each frame turned from one to the other, a
//!   homography that undoes turns and tilts about all three axes, the roll included.
//! - **By the picture**, for any other film: how far each frame's picture moved from the one before, by phase
//!   correlation (the phone uses Vision's registration, which finds whole pixels; this finds a share of one), that
//!   path smoothed, and each frame shifted from one to the other.
//!
//! Either way the picture is enlarged just enough that a frame's edge never shows, at most by `Steadying::MARGIN` a
//! side. The result is the phone's `Steadying`, kept in the clip's edit; the worker applies it with its warp pass
//! (`frame_map`).

use std::f64::consts::PI;

use anyhow::{Result, bail};
use rayon::prelude::*;

use crate::edit::Steadying;

/// The width frames are measured at by the picture, as the phone's: a pixel here is a quarter of a 4K film's.
pub const MEASURE_WIDTH: u32 = 1024;

/// How long the steady path is smoothed over: a Gaussian's sigma, in seconds, as the phone's.
pub const SECONDS: f64 = 0.6;

/// The most the picture may be enlarged, a share of its size, unless asked otherwise: the clip page's slider starts
/// here and runs over `BUDGETS`. The phone's own steadying reaches `PHONE_BUDGET`.
pub const BUDGET: f32 = 0.1;
pub const BUDGETS: (f32, f32) = (0.02, 0.2);
pub const PHONE_BUDGET: f32 = 2.0 * Steadying::MARGIN;

/// A budget made sane: within `BUDGETS`, `BUDGET` where none or not a number.
pub fn budget(asked: Option<f32>) -> f32 {
    asked
        .filter(|b| b.is_finite())
        .map_or(BUDGET, |b| b.clamp(BUDGETS.0, BUDGETS.1))
}

/// How long `fit` smooths over, in seconds: longer than the phone's, as its corridor keeps the path within the budget
/// rather than a cap cutting it short.
pub const FIT_SECONDS: f64 = 1.5;

/// `v` blurred by a Gaussian of `sigma` samples, its window cut short at either end and weighed again.
fn blur(v: &[f64], sigma: f64) -> Vec<f64> {
    let reach = (3.0 * sigma).ceil() as usize;
    let weights: Vec<f64> = (0..=reach)
        .map(|k| (-((k * k) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    (0..v.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(reach), (i + reach).min(v.len() - 1));
            let (mut sum, mut total) = (0.0, 0.0);
            for (k, x) in v.iter().enumerate().take(hi + 1).skip(lo) {
                let w = weights[k.abs_diff(i)];
                sum += w * x;
                total += w;
            }
            sum / total
        })
        .collect()
}

/// `v` smoothed by a Gaussian of `sigma` samples over its whole window, even at its ends: past either end it is
/// carried on as its reflection through the straight line fitted to that end (a line's own continuation), so a pan
/// keeps its course to the last frame and the first and last seconds are smoothed as fully as the middle (the phone
/// narrows its window there instead, leaving them nearly as shot).
fn smooth_through(v: &[f64], sigma: f64) -> Vec<f64> {
    let n = v.len();
    if sigma <= 0.5 || n < 3 {
        return v.to_vec();
    }
    let reach = (3.0 * sigma).ceil() as usize;
    // The line through the first (or last) `m` samples, least squares: its value at sample `at`.
    let line = |idx: &[usize], at: f64| {
        let m = idx.len() as f64;
        let (sx, sy) = idx
            .iter()
            .fold((0.0, 0.0), |a, &i| (a.0 + i as f64, a.1 + v[i]));
        let (mx, my) = (sx / m, sy / m);
        let (sxy, sxx) = idx.iter().fold((0.0, 0.0), |a, &i| {
            let d = i as f64 - mx;
            (a.0 + d * (v[i] - my), a.1 + d * d)
        });
        let b = if sxx > 0.0 { sxy / sxx } else { 0.0 };
        my + b * (at - mx)
    };
    let m = reach.min(n);
    let start = line(&(0..m).collect::<Vec<_>>(), 0.0);
    let end = line(&(n - m..n).collect::<Vec<_>>(), (n - 1) as f64);
    let at = |i: isize| -> f64 {
        let last = n as isize - 1;
        if i < 0 {
            2.0 * start - v[(-i).min(last) as usize]
        } else if i > last {
            2.0 * end - v[(2 * last - i).max(0) as usize]
        } else {
            v[i as usize]
        }
    };
    let weights: Vec<f64> = (0..=reach)
        .map(|k| (-((k * k) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    let total: f64 = weights[0] + 2.0 * weights[1..].iter().sum::<f64>();
    (0..n as isize)
        .map(|i| {
            let r = reach as isize;
            (-r..=r)
                .map(|k| weights[k.unsigned_abs()] * at(i + k))
                .sum::<f64>()
                / total
        })
        .collect()
}

/// The most of `v` within `reach` samples either side.
fn widen(v: &[f64], reach: usize) -> Vec<f64> {
    (0..v.len())
        .map(|i| {
            let (lo, hi) = (i.saturating_sub(reach), (i + reach).min(v.len() - 1));
            v[lo..=hi].iter().fold(0f64, |a, x| a.max(*x))
        })
        .collect()
}

/// The path `p` (one axis) made steady within a corridor of `reach` either side of it. First smoothed (`sigma`
/// samples, as the phone's); then, where that leaves the corridor, by how much is widened by half that and blurred,
/// and the path moved by it, until it stays inside: a hand held still but jittering settles to a still view; a jolt
/// wider than the corridor is met by a path that eases towards it and back over that half, not one that follows it
/// frame by frame; a pan is kept (the smoothing keeps a straight line straight). It is held a tenth inside the
/// corridor, so the last hold, at the corridor itself, seldom moves it.
fn corridor(p: &[f64], sigma: f64, reach: f64) -> Vec<f64> {
    let n = p.len();
    let inner = 0.9 * reach;
    let half = ((sigma / 2.0).ceil() as usize).max(1);
    let mut s = smooth_through(p, sigma);
    for _ in 0..40 {
        let up: Vec<f64> = (0..n).map(|k| (p[k] - inner - s[k]).max(0.0)).collect();
        let down: Vec<f64> = (0..n).map(|k| (s[k] - p[k] - inner).max(0.0)).collect();
        if up.iter().chain(&down).all(|v| *v < 1e-9) {
            break;
        }
        let (lift, drop) = (
            blur(&widen(&up, half), half as f64 / 2.0),
            blur(&widen(&down, half), half as f64 / 2.0),
        );
        for k in 0..n {
            s[k] += lift[k] - drop[k];
        }
    }
    s.iter()
        .zip(p)
        .map(|(s, p)| s.clamp(p - reach, p + reach))
        .collect()
}

/// The server's steadying by the picture, from what the picture moved between each analysed frame and the one before
/// (as `from_shifts` takes it): the path made steady within the corridor `budget` allows (`corridor`), each frame
/// shifted onto it, the picture enlarged by just what the largest shift needs, never more than `budget`. Footage held
/// still but jittery is held still; a jolt is eased; a walk keeps its course. What was measured is kept (`moved`), so
/// another budget is fitted without measuring again.
pub fn fit(times: &[f64], motion: &[(f64, f64)], budget: f32) -> Steadying {
    let n = times.len().min(motion.len());
    let moved = Some(
        motion[..n]
            .iter()
            .flat_map(|m| [m.0 as f32, m.1 as f32])
            .collect(),
    );
    if n < 2 {
        return Steadying {
            budget: Some(budget),
            moved,
            ..from_shifts(times, motion, SECONDS)
        };
    }
    let (mut px, mut py) = (vec![0.0; n], vec![0.0; n]);
    for k in 1..n {
        px[k] = px[k - 1] + motion[k].0;
        py[k] = py[k - 1] + motion[k].1;
    }
    let rate = (n - 1) as f64 / (times[n - 1] - times[0]).max(1e-6);
    let sigma = FIT_SECONDS * rate;
    let reach = f64::from(budget) / 2.0;
    let (sx, sy) = (corridor(&px, sigma, reach), corridor(&py, sigma, reach));
    let dx: Vec<f32> = (0..n).map(|i| (sx[i] - px[i]) as f32).collect();
    let dy: Vec<f32> = (0..n).map(|i| (sy[i] - py[i]) as f32).collect();
    let most = dx.iter().chain(&dy).fold(0f32, |a, v| a.max(v.abs()));
    Steadying {
        times: times[..n].to_vec(),
        dx,
        dy,
        zoom: (1.0 + 2.0 * most).min(1.0 + budget),
        budget: Some(budget),
        moved,
        ..Default::default()
    }
}

/// `moved`, kept in a steadying by the picture, as `fit` takes it.
pub fn measured(s: &Steadying) -> Option<Vec<(f64, f64)>> {
    let m = s.moved.as_ref()?;
    (m.len() == 2 * s.times.len() && !s.times.is_empty()).then(|| {
        m.chunks(2)
            .map(|c| (f64::from(c[0]), f64::from(c[1])))
            .collect()
    })
}

/// A Gaussian of `sigma` samples, narrowed near either end to stay even about each sample (a steady pan keeps its
/// course to the ends, the first and last frames left where they are).
pub fn smooth(v: &[f64], sigma: f64) -> Vec<f64> {
    if sigma <= 0.5 {
        return v.to_vec();
    }
    let reach = (3.0 * sigma).ceil() as usize;
    let weights: Vec<f64> = (0..=reach)
        .map(|k| (-((k * k) as f64) / (2.0 * sigma * sigma)).exp())
        .collect();
    (0..v.len())
        .map(|i| {
            let r = reach.min(i).min(v.len() - 1 - i);
            let (mut sum, mut total) = (0.0, 0.0);
            for k in i - r..=i + r {
                let w = weights[k.abs_diff(i)];
                sum += w * v[k];
                total += w;
            }
            sum / total
        })
        .collect()
}

/// The steadying from what the picture moved between each analysed frame and the one before (the first frame's
/// none), shares of the frame, x right and y down: the path is their sum; the steady path, that path smoothed over
/// `seconds`; each frame shifted from its path to the steady one, at most `MARGIN`, and the frame enlarged by just
/// what the largest shift needs.
pub fn from_shifts(times: &[f64], motion: &[(f64, f64)], seconds: f64) -> Steadying {
    let n = times.len().min(motion.len());
    if n < 2 {
        return Steadying {
            times: times[..n].to_vec(),
            dx: vec![0.0; n],
            dy: vec![0.0; n],
            zoom: 1.0,
            ..Default::default()
        };
    }
    let (mut px, mut py) = (vec![0.0; n], vec![0.0; n]);
    for k in 1..n {
        px[k] = px[k - 1] + motion[k].0;
        py[k] = py[k - 1] + motion[k].1;
    }
    let rate = (n - 1) as f64 / (times[n - 1] - times[0]).max(1e-6);
    let (sx, sy) = (smooth(&px, seconds * rate), smooth(&py, seconds * rate));
    let m = f64::from(Steadying::MARGIN);
    let dx: Vec<f32> = (0..n)
        .map(|i| (sx[i] - px[i]).clamp(-m, m) as f32)
        .collect();
    let dy: Vec<f32> = (0..n)
        .map(|i| (sy[i] - py[i]).clamp(-m, m) as f32)
        .collect();
    let most = dx.iter().chain(&dy).fold(0f32, |a, v| a.max(v.abs()));
    Steadying {
        times: times[..n].to_vec(),
        dx,
        dy,
        zoom: 1.0 + 2.0 * most,
        ..Default::default()
    }
}

// --- By the picture: phase correlation ------------------------------------------------------------------------

/// A radix-2 FFT of one length: its bit reversal and twiddles.
struct Fft {
    n: usize,
    rev: Vec<usize>,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    fn new(n: usize) -> Self {
        let bits = n.trailing_zeros();
        let rev = (0..n)
            .map(|i| {
                if bits == 0 {
                    0
                } else {
                    i.reverse_bits() >> (usize::BITS - bits)
                }
            })
            .collect();
        let (cos, sin) = (0..n / 2)
            .map(|k| {
                let a = -2.0 * PI * k as f64 / n as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .unzip();
        Self { n, rev, cos, sin }
    }

    /// In place; the inverse unscaled.
    fn run(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
        let n = self.n;
        for (i, &j) in self.rev.iter().enumerate() {
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let sign = if inverse { -1.0 } else { 1.0 };
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (c, s) = (self.cos[k * step], sign * self.sin[k * step]);
                    let (a, b) = (start + k, start + k + len / 2);
                    let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len *= 2;
        }
    }
}

/// A 2D FFT over a power-of-two rectangle, rows then columns, in parallel.
struct Fft2 {
    w: usize,
    h: usize,
    rows: Fft,
    cols: Fft,
}

impl Fft2 {
    fn new(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            rows: Fft::new(w),
            cols: Fft::new(h),
        }
    }

    fn run(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
        let (w, h) = (self.w, self.h);
        re.par_chunks_mut(w)
            .zip(im.par_chunks_mut(w))
            .for_each(|(r, i)| self.rows.run(r, i, inverse));
        // Columns through a transposed copy, so each is contiguous.
        let (mut tr, mut ti) = (vec![0f32; w * h], vec![0f32; w * h]);
        for y in 0..h {
            for x in 0..w {
                tr[x * h + y] = re[y * w + x];
                ti[x * h + y] = im[y * w + x];
            }
        }
        tr.par_chunks_mut(h)
            .zip(ti.par_chunks_mut(h))
            .for_each(|(r, i)| self.cols.run(r, i, inverse));
        for y in 0..h {
            for x in 0..w {
                re[y * w + x] = tr[x * h + y];
                im[y * w + x] = ti[x * h + y];
            }
        }
    }
}

/// A frame's spectrum for phase correlation: the middle of its picture, a power of two each way, windowed.
pub struct Spectrum {
    re: Vec<f32>,
    im: Vec<f32>,
}

/// Measures frames of one size by phase correlation.
pub struct Correlator {
    /// The frame's size, and the middle's measured.
    size: [usize; 2],
    crop: [usize; 2],
    fft: Fft2,
    window: Vec<f32>,
}

impl Correlator {
    /// For frames of `width` × `height` 8-bit grey pixels, at least 16 each way.
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let (w, h) = (width as usize, height as usize);
        if w < 16 || h < 16 {
            bail!("a frame of {width} × {height} is too small to measure");
        }
        let floor2 = |v: usize| 1usize << (usize::BITS - 1 - v.leading_zeros());
        let crop = [floor2(w), floor2(h)];
        let hann = |n: usize| -> Vec<f32> {
            (0..n)
                .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos()) as f32)
                .collect()
        };
        let (wx, wy) = (hann(crop[0]), hann(crop[1]));
        let window = (0..crop[1])
            .flat_map(|y| wx.iter().map(|x| x * wy[y]).collect::<Vec<_>>())
            .collect();
        Ok(Self {
            size: [w, h],
            crop,
            fft: Fft2::new(crop[0], crop[1]),
            window,
        })
    }

    /// A frame's spectrum: its middle, less its mean, windowed.
    pub fn spectrum(&self, grey: &[u8]) -> Spectrum {
        let [w, h] = self.size;
        let [cw, ch] = self.crop;
        let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
        let mut re: Vec<f32> = (0..ch)
            .flat_map(|y| {
                let row = (y0 + y) * w + x0;
                grey[row..row + cw].iter().map(|v| f32::from(*v))
            })
            .collect();
        let mean = re.iter().sum::<f32>() / re.len() as f32;
        for (v, k) in re.iter_mut().zip(&self.window) {
            *v = (*v - mean) * k;
        }
        let mut im = vec![0f32; re.len()];
        self.fft.run(&mut re, &mut im, false);
        Spectrum { re, im }
    }

    /// How far the picture moved from `a` to `b`, in pixels, x right and y down: the peak of their normalised
    /// cross-power spectrum, to a share of a pixel by a parabola through it and its neighbours. None where either
    /// frame has nothing in it to follow.
    pub fn moved(&self, a: &Spectrum, b: &Spectrum) -> Option<(f64, f64)> {
        let [w, h] = self.crop;
        // B · conj(A): its inverse peaks at where `b`'s picture is against `a`'s.
        let (mut re, mut im) = (vec![0f32; w * h], vec![0f32; w * h]);
        let mut energy = 0f64;
        for i in 0..w * h {
            let (r, j) = (
                b.re[i] * a.re[i] + b.im[i] * a.im[i],
                b.im[i] * a.re[i] - b.re[i] * a.im[i],
            );
            let m = (r * r + j * j).sqrt();
            energy += f64::from(m);
            if m > 1e-12 {
                re[i] = r / m;
                im[i] = j / m;
            }
        }
        if energy < 1e-6 {
            return None;
        }
        self.fft.run(&mut re, &mut im, true);
        let (best, _) =
            re.iter().enumerate().fold(
                (0, f32::MIN),
                |b, (i, v)| if *v > b.1 { (i, *v) } else { b },
            );
        let (px, py) = (best % w, best / w);
        let at = |x: usize, y: usize| f64::from(re[(y % h) * w + (x % w)]);
        let peak = |l: f64, c: f64, r: f64| {
            let d = l - 2.0 * c + r;
            if d.abs() < 1e-12 {
                0.0
            } else {
                (0.5 * (l - r) / d).clamp(-0.5, 0.5)
            }
        };
        let fx = peak(at(px + w - 1, py), at(px, py), at(px + 1, py));
        let fy = peak(at(px, py + h - 1), at(px, py), at(px, py + 1));
        let signed = |p: usize, n: usize| {
            if p > n / 2 {
                p as f64 - n as f64
            } else {
                p as f64
            }
        };
        Some((signed(px, w) + fx, signed(py, h) + fy))
    }

    /// As `moved`, in shares of the whole frame's width and height.
    pub fn moved_share(&self, a: &Spectrum, b: &Spectrum) -> (f64, f64) {
        self.moved(a, b).map_or((0.0, 0.0), |(x, y)| {
            (x / self.size[0] as f64, y / self.size[1] as f64)
        })
    }
}

// --- By the phone's motion --------------------------------------------------------------------------------------

/// A rotation as a unit quaternion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quaternion {
    pub w: f64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// 3 × 3 matrices, row-major.
pub type M3 = [f64; 9];

pub fn mul(a: &M3, b: &M3) -> M3 {
    let mut c = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            c[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
        }
    }
    c
}

pub fn transpose(a: &M3) -> M3 {
    [a[0], a[3], a[6], a[1], a[4], a[7], a[2], a[5], a[8]]
}

pub fn apply(a: &M3, v: [f64; 3]) -> [f64; 3] {
    [
        a[0] * v[0] + a[1] * v[1] + a[2] * v[2],
        a[3] * v[0] + a[4] * v[1] + a[5] * v[2],
        a[6] * v[0] + a[7] * v[1] + a[8] * v[2],
    ]
}

/// A 3 × 3 matrix's inverse, or `None` if it has none.
pub fn inverse(a: &M3) -> Option<M3> {
    let c00 = a[4] * a[8] - a[5] * a[7];
    let c01 = a[5] * a[6] - a[3] * a[8];
    let c02 = a[3] * a[7] - a[4] * a[6];
    let det = a[0] * c00 + a[1] * c01 + a[2] * c02;
    if det.abs() < 1e-12 {
        return None;
    }
    let r = 1.0 / det;
    Some([
        c00 * r,
        (a[2] * a[7] - a[1] * a[8]) * r,
        (a[1] * a[5] - a[2] * a[4]) * r,
        c01 * r,
        (a[0] * a[8] - a[2] * a[6]) * r,
        (a[2] * a[3] - a[0] * a[5]) * r,
        c02 * r,
        (a[1] * a[6] - a[0] * a[7]) * r,
        (a[0] * a[4] - a[1] * a[3]) * r,
    ])
}

impl Quaternion {
    pub const IDENTITY: Self = Self {
        w: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(w: f64, x: f64, y: f64, z: f64) -> Self {
        Self { w, x, y, z }
    }

    pub fn normalised(self) -> Self {
        let n = self.dot(self).sqrt();
        if n > 0.0 {
            Self::new(self.w / n, self.x / n, self.y / n, self.z / n)
        } else {
            Self::IDENTITY
        }
    }

    fn dot(self, o: Self) -> f64 {
        self.w * o.w + self.x * o.x + self.y * o.y + self.z * o.z
    }

    fn neg(self) -> Self {
        Self::new(-self.w, -self.x, -self.y, -self.z)
    }

    /// Between `a` and `b`, `t` of the way, along the shorter arc.
    pub fn slerp(a: Self, b: Self, t: f64) -> Self {
        let (mut b, mut c) = (b, a.dot(b));
        if c < 0.0 {
            b = b.neg();
            c = -c;
        }
        if c > 0.9995 {
            return Self::new(
                a.w + (b.w - a.w) * t,
                a.x + (b.x - a.x) * t,
                a.y + (b.y - a.y) * t,
                a.z + (b.z - a.z) * t,
            )
            .normalised();
        }
        let theta = c.acos();
        let s = theta.sin();
        let (ka, kb) = (((1.0 - t) * theta).sin() / s, (t * theta).sin() / s);
        Self::new(
            ka * a.w + kb * b.w,
            ka * a.x + kb * b.x,
            ka * a.y + kb * b.y,
            ka * a.z + kb * b.z,
        )
    }

    /// The rotation's matrix: v' = M v.
    pub fn matrix(self) -> M3 {
        let Self { w, x, y, z } = self;
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - w * z),
            2.0 * (x * z + w * y),
            2.0 * (x * y + w * z),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - w * x),
            2.0 * (x * z - w * y),
            2.0 * (y * z + w * x),
            1.0 - 2.0 * (x * x + y * y),
        ]
    }

    /// The rotation of a rotation matrix.
    pub fn from_matrix(m: &M3) -> Self {
        let trace = m[0] + m[4] + m[8];
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Self::new(
                s / 4.0,
                (m[7] - m[5]) / s,
                (m[2] - m[6]) / s,
                (m[3] - m[1]) / s,
            )
        } else if m[0] > m[4] && m[0] > m[8] {
            let s = (1.0 + m[0] - m[4] - m[8]).sqrt() * 2.0;
            Self::new(
                (m[7] - m[5]) / s,
                s / 4.0,
                (m[1] + m[3]) / s,
                (m[2] + m[6]) / s,
            )
        } else if m[4] > m[8] {
            let s = (1.0 + m[4] - m[0] - m[8]).sqrt() * 2.0;
            Self::new(
                (m[2] - m[6]) / s,
                (m[1] + m[3]) / s,
                s / 4.0,
                (m[5] + m[7]) / s,
            )
        } else {
            let s = (1.0 + m[8] - m[0] - m[4]).sqrt() * 2.0;
            Self::new(
                (m[3] - m[1]) / s,
                (m[2] + m[6]) / s,
                (m[5] + m[7]) / s,
                s / 4.0,
            )
        };
        q.normalised()
    }
}

/// A take's motion and frames, as the phone's camera wrote them.
#[derive(Clone, Debug)]
pub struct TakeMotion {
    /// Core Motion's samples: host time, the phone's attitude (world ← phone).
    pub times: Vec<f64>,
    pub attitudes: Vec<Quaternion>,
    /// Each frame written: its time in the movie and its capture time on the host clock, by the movie's.
    pub movie_times: Vec<f64>,
    pub host_times: Vec<f64>,
    /// The camera's intrinsics in the sensor's pixels (the median of the frames'), and the sensor's size.
    pub focal: f64,
    pub centre: (f64, f64),
    pub sensor: (u32, u32),
}

/// The motion files beside a take's film, as Capture's `Motion.swift` writes them: all a take needs to be steadied
/// by its motion. The sensor's size is read beside them where it can be (`TakeMotion::sensor_beside`): a take whose
/// stop was cut short has no `stats.json`.
pub const MOTION_FILES: [&str; 2] = ["motion.csv", "frames.csv"];

impl TakeMotion {
    /// The picture's axes from the phone's (camera ← phone): x the phone's -y, y its -x, the lens along -z.
    pub const CAMERA_FROM_PHONE: M3 = [0.0, -1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0];

    /// From the texts of `motion.csv` and `frames.csv`, and the sensor's size (`stats.json`'s `captureSize`).
    pub fn parse(motion: &str, frames: &str, sensor: (u32, u32)) -> Result<Self> {
        fn table(text: &str) -> (Vec<&str>, Vec<Vec<&str>>) {
            let mut lines = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'));
            let Some(head) = lines.next() else {
                return (Vec::new(), Vec::new());
            };
            (
                head.split(',').collect(),
                lines.map(|l| l.split(',').collect()).collect(),
            )
        }
        fn column(h: &[&str], name: &str) -> Result<usize> {
            match h.iter().position(|c| *c == name) {
                Some(i) => Ok(i),
                None => bail!("the take's motion can't be read: no column {name}"),
            }
        }
        let num = |r: &[&str], i: usize| r.get(i).and_then(|v| v.parse::<f64>().ok());
        let (mh, mrows) = table(motion);
        let (t, qw, qx, qy, qz) = (
            column(&mh, "t")?,
            column(&mh, "qw")?,
            column(&mh, "qx")?,
            column(&mh, "qy")?,
            column(&mh, "qz")?,
        );
        let (mut times, mut attitudes) = (Vec::new(), Vec::new());
        for r in &mrows {
            if let (Some(a), Some(w), Some(x), Some(y), Some(z)) =
                (num(r, t), num(r, qw), num(r, qx), num(r, qy), num(r, qz))
            {
                times.push(a);
                attitudes.push(Quaternion::new(w, x, y, z).normalised());
            }
        }
        let (fh, frows) = table(frames);
        let (ft, fm, fx, cx, cy) = (
            column(&fh, "t")?,
            column(&fh, "movie")?,
            column(&fh, "fx")?,
            column(&fh, "cx")?,
            column(&fh, "cy")?,
        );
        let mut by_movie = Vec::new();
        let (mut focals, mut cxs, mut cys) = (Vec::new(), Vec::new(), Vec::new());
        for r in &frows {
            let (Some(m), Some(h)) = (num(r, fm), num(r, ft)) else {
                continue;
            };
            by_movie.push((m, h));
            if let (Some(a), Some(b), Some(c)) = (num(r, fx), num(r, cx), num(r, cy)) {
                focals.push(a);
                cxs.push(b);
                cys.push(c);
            }
        }
        if times.len() < 2 {
            bail!("the take's motion can't be read: fewer than two motion samples");
        }
        if by_movie.len() < 2 {
            bail!("the take's motion can't be read: fewer than two frames");
        }
        if focals.is_empty() {
            bail!("the take's motion can't be read: no intrinsics");
        }
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        by_movie.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self {
            times,
            attitudes,
            movie_times: by_movie.iter().map(|p| p.0).collect(),
            host_times: by_movie.iter().map(|p| p.1).collect(),
            focal: median(focals),
            centre: (median(cxs), median(cys)),
            sensor,
        })
    }

    /// The sensor's size from `stats.json`, if it says.
    /// The sensor's size from a take's `mosaic.json` (`sensorWidth`, `sensorHeight`).
    pub fn sensor_of_mosaic(layout: &str) -> Option<(u32, u32)> {
        let v: serde_json::Value = serde_json::from_str(layout).ok()?;
        let size = |k: &str| v.get(k)?.as_u64().and_then(|n| u32::try_from(n).ok());
        Some((size("sensorWidth")?, size("sensorHeight")?)).filter(|&(w, h)| w > 0 && h > 0)
    }

    /// The sensor's size for the take in `dir`: `stats.json`'s `captureSize`, else `mosaic.json`'s, else `film`'s
    /// own (a film developed at the sensor's size).
    pub fn sensor_beside(dir: &std::path::Path, film: (u32, u32)) -> (u32, u32) {
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok();
        read("stats.json")
            .and_then(|s| Self::sensor_of(&s))
            .or_else(|| read("mosaic.json").and_then(|s| Self::sensor_of_mosaic(&s)))
            .unwrap_or(film)
    }

    pub fn sensor_of(stats: &str) -> Option<(u32, u32)> {
        let v: serde_json::Value = serde_json::from_str(stats).ok()?;
        let s = v.get("captureSize")?.as_array()?;
        match s.as_slice() {
            [w, h] => Some((w.as_f64()? as u32, h.as_f64()? as u32)),
            _ => None,
        }
    }

    /// The host time of a time in the movie, between the frames' in proportion.
    pub fn host(&self, movie: f64) -> f64 {
        let (m, h) = (&self.movie_times, &self.host_times);
        let n = m.len();
        if movie <= m[0] {
            return h[0] + movie - m[0];
        }
        if movie >= m[n - 1] {
            return h[n - 1] + movie - m[n - 1];
        }
        let hi = m.partition_point(|t| *t <= movie).min(n - 1);
        let lo = hi - 1;
        h[lo] + (movie - m[lo]) / (m[hi] - m[lo]) * (h[hi] - h[lo])
    }

    /// The phone's attitude at a host time, between samples along the shorter arc.
    pub fn attitude(&self, t: f64) -> Quaternion {
        let n = self.times.len();
        if t <= self.times[0] {
            return self.attitudes[0];
        }
        if t >= self.times[n - 1] {
            return self.attitudes[n - 1];
        }
        let hi = self.times.partition_point(|s| *s <= t).min(n - 1);
        let lo = hi - 1;
        Quaternion::slerp(
            self.attitudes[lo],
            self.attitudes[hi],
            (t - self.times[lo]) / (self.times[hi] - self.times[lo]),
        )
    }

    /// Where the camera looked at a time in the movie (world ← camera).
    pub fn camera(&self, movie: f64, offset: f64) -> M3 {
        mul(
            &self.attitude(self.host(movie) + offset).matrix(),
            &transpose(&Self::CAMERA_FROM_PHONE),
        )
    }
}

/// A take steadied by its motion, for a film of `width` × `height` pixels: the sensor's picture cropped about its
/// middle, or scaled where the film is smaller by a quarter or more (a half-size develop). Each frame (at
/// `movie_times`) turned to the camera's path smoothed over `seconds`, the picture enlarged so that the turned frames
/// cover it for nine frames in ten, up to `budget`; a frame turned further is turned only as far as covers it.
pub fn from_motion(
    motion: &TakeMotion,
    movie_times: &[f64],
    width: u32,
    height: u32,
    seconds: f64,
    offset: f64,
    budget: f32,
) -> Steadying {
    let n = movie_times.len();
    if n < 2 {
        return from_shifts(movie_times, &vec![(0.0, 0.0); n], seconds);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let ratio = w / f64::from(motion.sensor.0);
    let scale = if ratio < 0.75 { ratio } else { 1.0 };
    let ox = (f64::from(motion.sensor.0) * scale - w) / 2.0;
    let oy = (f64::from(motion.sensor.1) * scale - h) / 2.0;
    let f = motion.focal * scale;
    let c = (motion.centre.0 * scale - ox, motion.centre.1 * scale - oy);
    let looked: Vec<Quaternion> = movie_times
        .iter()
        .map(|t| Quaternion::from_matrix(&motion.camera(*t, offset)))
        .collect();
    let rate = (n - 1) as f64 / (movie_times[n - 1] - movie_times[0]).max(1e-6);
    let sigma = (seconds * rate).max(0.5);
    let reach = (3.0 * sigma).ceil() as usize;
    let smooth: Vec<Quaternion> = (0..n)
        .map(|i| {
            let mut s = Quaternion::new(0.0, 0.0, 0.0, 0.0);
            let r = reach.min(i).min(n - 1 - i);
            for k in i - r..=i + r {
                let d = k.abs_diff(i) as f64;
                let wgt = (-(d * d) / (2.0 * sigma * sigma)).exp();
                let mut q = looked[k];
                if q.dot(looked[i]) < 0.0 {
                    q = q.neg();
                }
                s = Quaternion::new(
                    s.w + wgt * q.w,
                    s.x + wgt * q.x,
                    s.y + wgt * q.y,
                    s.z + wgt * q.z,
                );
            }
            s.normalised()
        })
        .collect();
    let turns: Vec<M3> = (0..n)
        .map(|i| mul(&transpose(&looked[i].matrix()), &smooth[i].matrix()))
        .collect();
    let homography = |turn: &M3, zoom: f64| -> M3 {
        let kinv = [
            1.0 / (f * zoom),
            0.0,
            -(w / 2.0) / (f * zoom) - (c.0 - w / 2.0) / f,
            0.0,
            1.0 / (f * zoom),
            -(h / 2.0) / (f * zoom) - (c.1 - h / 2.0) / f,
            0.0,
            0.0,
            1.0,
        ];
        let k = [f, 0.0, c.0, 0.0, f, c.1, 0.0, 0.0, 1.0];
        mul(&k, &mul(turn, &kinv))
    };
    let covers = |hm: &M3| -> bool {
        let slack = 1e-6 * w;
        [
            (0.0, 0.0),
            (w, 0.0),
            (0.0, h),
            (w, h),
            (w / 2.0, 0.0),
            (w / 2.0, h),
            (0.0, h / 2.0),
            (w, h / 2.0),
        ]
        .iter()
        .all(|&(x, y)| {
            let p = apply(hm, [x, y, 1.0]);
            if p[2] <= 0.0 {
                return false;
            }
            let (u, v) = (p[0] / p[2], p[1] / p[2]);
            u >= -slack && v >= -slack && u <= w + slack && v <= h + slack
        })
    };
    let most = 1.0 + f64::from(budget);
    let needed = |turn: &M3| -> f64 {
        let (mut lo, mut hi) = (1.0, most);
        if covers(&homography(turn, lo)) {
            return lo;
        }
        if !covers(&homography(turn, hi)) {
            return hi + 1.0;
        }
        for _ in 0..20 {
            let mid = (lo + hi) / 2.0;
            if covers(&homography(turn, mid)) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    };
    let mut needs: Vec<f64> = turns.iter().map(needed).collect();
    needs.sort_by(f64::total_cmp);
    let zoom = needs[(n * 9 / 10).min(n - 1)].max(1.0).min(most);
    let mut homographies = Vec::with_capacity(n * 9);
    for turn in &turns {
        let mut hm = homography(turn, zoom);
        if !covers(&hm) {
            let q = Quaternion::from_matrix(turn);
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..20 {
                let mid = (lo + hi) / 2.0;
                if covers(&homography(
                    &Quaternion::slerp(Quaternion::IDENTITY, q, mid).matrix(),
                    zoom,
                )) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            hm = homography(
                &Quaternion::slerp(Quaternion::IDENTITY, q, lo).matrix(),
                zoom,
            );
        }
        homographies.extend(hm.iter().map(|v| *v as f32));
    }
    Steadying {
        times: movie_times.to_vec(),
        dx: vec![0.0; n],
        dy: vec![0.0; n],
        zoom: zoom as f32,
        homographies: Some(homographies),
        size: Some([width, height]),
        budget: Some(budget),
        moved: None,
    }
}

// --- Applying it ------------------------------------------------------------------------------------------------

/// The map from a pixel of the steadied frame to where it reads in the frame, both as the worker decodes them:
/// `decoded` pixels, after `turns` quarter turns clockwise of a stored picture of `stored` pixels. Points, not texel
/// indices (a pixel's centre is at +0.5), row-major; the warp pass's map once in columns.
///
/// The steadying is the stored picture's, as it was measured: by shifts, out ↦ (out − c) / zoom + c − d about the
/// middle `c`, `d` the shift in pixels; by motion, its homography, in the pixels of the film it was made for. That map
/// is carried through the turn and the scale to the decoded picture.
pub fn frame_map(s: &Steadying, time: f64, stored: [u32; 2], turns: u8, decoded: [u32; 2]) -> M3 {
    let (sw, sh) = (f64::from(stored[0]), f64::from(stored[1]));
    let in_stored: M3 = match (s.homography(time), s.size) {
        (Some(hm), Some(size)) => {
            let to_film = [
                f64::from(size[0]) / sw,
                0.0,
                0.0,
                0.0,
                f64::from(size[1]) / sh,
                0.0,
                0.0,
                0.0,
                1.0,
            ];
            let from_film = inverse(&to_film).unwrap_or(IDENTITY);
            let hm = hm.map(f64::from);
            mul(&from_film, &mul(&hm, &to_film))
        }
        _ => {
            let (dx, dy) = s.shift(time);
            let z = f64::from(s.zoom.max(1.0));
            let (cx, cy) = (sw / 2.0, sh / 2.0);
            [
                1.0 / z,
                0.0,
                cx - cx / z - f64::from(dx) * sw,
                0.0,
                1.0 / z,
                cy - cy / z - f64::from(dy) * sh,
                0.0,
                0.0,
                1.0,
            ]
        }
    };
    // Stored → turned (clockwise quarter turns), then scaled to the decoded size.
    let (turn, turned): (M3, [f64; 2]) = match turns % 4 {
        1 => ([0.0, -1.0, sh, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0], [sh, sw]),
        2 => ([-1.0, 0.0, sw, 0.0, -1.0, sh, 0.0, 0.0, 1.0], [sw, sh]),
        3 => ([0.0, 1.0, 0.0, -1.0, 0.0, sw, 0.0, 0.0, 1.0], [sh, sw]),
        _ => (IDENTITY, [sw, sh]),
    };
    let scale = [
        f64::from(decoded[0]) / turned[0],
        0.0,
        0.0,
        0.0,
        f64::from(decoded[1]) / turned[1],
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let p = mul(&scale, &turn);
    let p_inv = inverse(&p).unwrap_or(IDENTITY);
    mul(&p, &mul(&in_stored, &p_inv))
}

/// A row-major map as WGSL `mat3x3f` columns, each padded to four.
pub fn columns(m: &M3) -> [[f32; 4]; 3] {
    [0, 1, 2].map(|c| [m[c] as f32, m[3 + c] as f32, m[6 + c] as f32, 0.0])
}

const IDENTITY: M3 = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::ClipEdit;

    #[test]
    fn steadying_follows_a_smooth_path_and_undoes_the_shake() {
        // Five seconds at 30 fps: a slow pan right (0.002 of the frame a frame) and a shake of ±0.01 every other
        // frame.
        let n = 150;
        let times: Vec<f64> = (0..n).map(|i| i as f64 / 30.0).collect();
        let shake: Vec<f64> = (0..n)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let mut motion = vec![(0.0, 0.0)];
        for k in 1..n {
            motion.push((0.002 + shake[k] - shake[k - 1], shake[k] - shake[k - 1]));
        }
        let s = from_shifts(&times, &motion, SECONDS);
        let (mut px, mut py) = (0.0, 0.0);
        let mut worst = 0f64;
        let mut previous: Option<(f64, f64)> = None;
        for k in 0..n {
            if k > 0 {
                px += motion[k].0;
                py += motion[k].1;
            }
            let at = (px + f64::from(s.dx[k]), py + f64::from(s.dy[k]));
            if let Some(p) = previous
                && k > 10
                && k < n - 10
            {
                worst = worst.max((at.1 - p.1).abs() + (at.0 - p.0 - 0.002).abs());
            }
            previous = Some(at);
        }
        assert!(worst < 0.002, "a steadied frame still jumps {worst}");
        assert!(s.zoom > 1.0 && s.zoom <= 1.0 + 2.0 * Steadying::MARGIN);
        let mid = s.shift((times[20] + times[21]) / 2.0);
        assert!((mid.0 - (s.dx[20] + s.dx[21]) / 2.0).abs() < 1e-6);
        assert_eq!(s.shift(-1.0).0, s.dx[0]);
        assert_eq!(s.shift(99.0).1, s.dy[n - 1]);
        assert!(s.is_whole() && !s.by_motion());
    }

    /// Where each frame's picture ends up, steadied: its path plus its shift.
    fn steadied(motion: &[(f64, f64)], s: &Steadying) -> Vec<(f64, f64)> {
        let (mut px, mut py) = (0.0, 0.0);
        motion
            .iter()
            .enumerate()
            .map(|(k, m)| {
                if k > 0 {
                    px += m.0;
                    py += m.1;
                }
                (px + f64::from(s.dx[k]), py + f64::from(s.dy[k]))
            })
            .collect()
    }

    #[test]
    fn footage_held_still_but_jittery_is_held_still_and_a_jolt_eased() {
        // Ten seconds at 30 fps: a hand held still, jittering by a share of a percent, and a jolt at five seconds
        // that throws the view 3 % aside and brings it back over a third of a second.
        let n = 300;
        let times: Vec<f64> = (0..n).map(|i| i as f64 / 30.0).collect();
        let pos = |k: usize| {
            let k = k as f64;
            let jitter = 0.004 * (k * 2.7).sin() + 0.002 * (k * 5.3).sin();
            let jolt = 0.03 * (-((k - 150.0) / 4.0).powi(2)).exp();
            (jitter + jolt, 0.5 * jitter)
        };
        let motion: Vec<(f64, f64)> = (0..n)
            .map(|k| {
                if k == 0 {
                    (0.0, 0.0)
                } else {
                    (pos(k).0 - pos(k - 1).0, pos(k).1 - pos(k - 1).1)
                }
            })
            .collect();
        for budget in [0.04, 0.1] {
            let s = fit(&times, &motion, budget);
            assert!(
                s.is_whole() && s.zoom <= 1.0 + budget + 1e-6,
                "zoom {} within {budget}",
                s.zoom
            );
            let at = steadied(&motion, &s);
            // Before the jolt, from the first frame, the jitter is gone: frame to frame, the view moves under a hundredth of
            // what the hand did (the jitter moves it by up to 1 % of the frame a frame). Where the jolt fits in the
            // corridor, the view stands still; in a tight one, it eases towards the jolt over the second before it.
            let calm = &at[0..90];
            let step = calm
                .windows(2)
                .fold(0f64, |a, w| a.max((w[1].0 - w[0].0).abs()));
            assert!(
                step < 1e-4,
                "budget {budget}: the still view still jitters {step}"
            );
            let spread = calm
                .iter()
                .fold(0f64, |a, p| a.max((p.0 - calm[0].0).abs()));
            // (Still within a tenth of a percent over its three seconds: the long smoothing leans towards the jolt
            // a little before it comes, 1.5 pixels at 1920 wide.)
            if budget >= 0.1 {
                assert!(
                    spread < 1e-3,
                    "budget {budget}: the still view wanders {spread}"
                );
            }
            // And nothing jumps, from the first frame to the last: the jolt, where the corridor makes the view follow
            // it, is eased.
            let jump = at.windows(2).fold(0f64, |a, w| {
                a.max((w[1].0 - w[0].0).abs() + (w[1].1 - w[0].1).abs())
            });
            assert!(jump < 0.003, "budget {budget}: a frame jumps {jump}");
        }
        // A tight budget follows the jolt further than a loose one, and enlarges less.
        let (tight, loose) = (fit(&times, &motion, 0.04), fit(&times, &motion, 0.1));
        assert!(tight.zoom < loose.zoom, "{} < {}", tight.zoom, loose.zoom);
        // What was measured is kept, and fits again to the same (to its 32-bit floats).
        let again = fit(&times, &measured(&loose).unwrap(), 0.1);
        assert!(
            again
                .dx
                .iter()
                .zip(&loose.dx)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        assert_eq!(
            (budget(None), budget(Some(1.0)), budget(Some(f32::NAN))),
            (BUDGET, BUDGETS.1, BUDGET)
        );
    }

    #[test]
    fn a_pan_keeps_its_course_and_its_shake_is_taken_out() {
        // As the phone's test: a pan with a shake every other frame, fitted within the default budget, its course
        // kept to the first and last frames.
        let n = 150;
        let times: Vec<f64> = (0..n).map(|i| i as f64 / 30.0).collect();
        let shake: Vec<f64> = (0..n)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let mut motion = vec![(0.0, 0.0)];
        for k in 1..n {
            motion.push((0.002 + shake[k] - shake[k - 1], shake[k] - shake[k - 1]));
        }
        let s = fit(&times, &motion, BUDGET);
        let at = steadied(&motion, &s);
        let worst = (1..n).fold(0f64, |a, k| {
            a.max((at[k].1 - at[k - 1].1).abs() + (at[k].0 - at[k - 1].0 - 0.002).abs())
        });
        assert!(worst < 0.002, "a steadied frame still jumps {worst}");
        assert!(s.zoom > 1.0 && s.zoom <= 1.0 + BUDGET);
    }

    /// A picture of `w` × `h` with something in it: blocks of noise, its content moved by (x, y) pixels, y down.
    fn picture(w: usize, h: usize, x: i64, y: i64) -> Vec<u8> {
        (0..h as i64)
            .flat_map(|j| {
                (0..w as i64).map(move |i| {
                    let (u, v) = (i - x, j - y);
                    let mut k = ((u >> 3).wrapping_mul(73_856_093)
                        ^ (v >> 3).wrapping_mul(19_349_663)) as u32;
                    k ^= k >> 13;
                    k = k.wrapping_mul(0x5bd1_e995);
                    k ^= k >> 15;
                    (k & 0xFF) as u8
                })
            })
            .collect()
    }

    #[test]
    fn the_shake_is_measured_which_way_the_picture_moved() {
        let c = Correlator::new(256, 144).unwrap();
        let (a, b) = (
            c.spectrum(&picture(256, 144, 0, 0)),
            c.spectrum(&picture(256, 144, 10, 6)),
        );
        let (x, y) = c.moved(&a, &b).unwrap();
        assert!((x - 10.0).abs() < 0.5 && (y - 6.0).abs() < 0.5, "{x}, {y}");
        let (x, y) = c.moved(&b, &a).unwrap();
        assert!((x + 10.0).abs() < 0.5 && (y + 6.0).abs() < 0.5, "{x}, {y}");
        let m = c.moved_share(&a, &b);
        assert!(
            (m.0 - 10.0 / 256.0).abs() < 1.5 / 256.0 && (m.1 - 6.0 / 144.0).abs() < 1.5 / 144.0
        );
        // A frame with nothing in it is no motion.
        let flat = c.spectrum(&vec![128; 256 * 144]);
        assert_eq!(c.moved_share(&flat, &b), (0.0, 0.0));
    }

    #[test]
    fn a_share_of_a_pixel_is_found() {
        // Noise on a grid of 3 pixels, read between its points (bilinear), sampled 2.5 and −1.25 pixels along.
        let noise = |u: i64, v: i64| -> f64 {
            let mut k = (u.wrapping_mul(73_856_093) ^ v.wrapping_mul(19_349_663)) as u32;
            k ^= k >> 13;
            k = k.wrapping_mul(0x5bd1_e995);
            k ^= k >> 15;
            f64::from(k & 0xFF)
        };
        let smooth = |dx: f64, dy: f64| -> Vec<u8> {
            (0..128)
                .flat_map(|j| {
                    (0..256).map(move |i| {
                        let (u, v) = ((i as f64 - dx) / 3.0, (j as f64 - dy) / 3.0);
                        let (u0, v0) = (u.floor(), v.floor());
                        let (fu, fv) = (u - u0, v - v0);
                        let (a, b) = (u0 as i64, v0 as i64);
                        let top = noise(a, b) * (1.0 - fu) + noise(a + 1, b) * fu;
                        let bottom = noise(a, b + 1) * (1.0 - fu) + noise(a + 1, b + 1) * fu;
                        (top * (1.0 - fv) + bottom * fv) as u8
                    })
                })
                .collect()
        };
        let c = Correlator::new(256, 128).unwrap();
        let (x, y) = c
            .moved(
                &c.spectrum(&smooth(0.0, 0.0)),
                &c.spectrum(&smooth(2.5, -1.25)),
            )
            .unwrap();
        assert!(
            (x - 2.5).abs() < 0.35 && (y + 1.25).abs() < 0.35,
            "{x}, {y}"
        );
    }

    /// A take's files: the phone panning about its x axis at `pan` degrees a second, a shake of `shake` degrees at
    /// 7 Hz about its y axis on top, for four seconds; frames at 30 a second, the host clock 1000 s ahead.
    fn take(pan: f64, shake: f64, still: bool) -> (String, String) {
        let mut motion =
            String::from("# from Capture's Motion.swift\nt,qw,qx,qy,qz,roll,pitch,yaw\n");
        for k in 0..=400 {
            let t = f64::from(k) / 100.0;
            let a = if still { 0.0 } else { pan * t * PI / 180.0 };
            let b = if still {
                0.0
            } else {
                shake * (2.0 * PI * 7.0 * t).sin() * PI / 180.0
            };
            let qa = Quaternion::new((a / 2.0).cos(), (a / 2.0).sin(), 0.0, 0.0);
            let qb = Quaternion::new((b / 2.0).cos(), 0.0, (b / 2.0).sin(), 0.0);
            let q = Quaternion::from_matrix(&mul(&qa.matrix(), &qb.matrix()));
            motion += &format!("{},{},{},{},{},0,0,0\n", 1000.0 + t, q.w, q.x, q.y, q.z);
        }
        let mut frames =
            String::from("n,t,movie,status,exposure_ms,agc,lux,lens,fx,fy,cx,cy,apple\n");
        for n in 0..120 {
            let m = f64::from(n) / 30.0;
            frames += &format!(
                "{n},{},{m},ok,8,1,100,wide,3000,3000,2112,1512,1\n",
                1000.0 + m
            );
        }
        (motion, frames)
    }

    /// Where the steadied picture's middle looks at each frame (a direction in the world).
    fn middles(s: &Steadying, take: &TakeMotion, w: u32, h: u32) -> Vec<[f64; 3]> {
        let (w, h) = (f64::from(w), f64::from(h));
        let scale = w / f64::from(take.sensor.0);
        let f = take.focal * scale;
        let c = (
            take.centre.0 * scale - (f64::from(take.sensor.0) * scale - w) / 2.0,
            take.centre.1 * scale - (f64::from(take.sensor.1) * scale - h) / 2.0,
        );
        s.times
            .iter()
            .map(|t| {
                let hm = s.homography(*t).unwrap().map(f64::from);
                let p = apply(&hm, [w / 2.0, h / 2.0, 1.0]);
                let d = [(p[0] / p[2] - c.0) / f, (p[1] / p[2] - c.1) / f, 1.0];
                let v = apply(&take.camera(*t, 0.0), d);
                let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                [v[0] / n, v[1] / n, v[2] / n]
            })
            .collect()
    }

    fn shaking(v: &[[f64; 3]]) -> f64 {
        let sum: f64 = (1..v.len() - 1)
            .map(|i| {
                let d: Vec<f64> = (0..3)
                    .map(|k| v[i - 1][k] - 2.0 * v[i][k] + v[i + 1][k])
                    .collect();
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            })
            .sum();
        sum / (v.len() - 2) as f64
    }

    #[test]
    fn a_takes_files_are_read() {
        let (m, f) = take(5.0, 0.3, false);
        let t = TakeMotion::parse(&m, &f, (4224, 3024)).unwrap();
        assert_eq!((t.times.len(), t.movie_times.len()), (401, 120));
        assert_eq!((t.focal, t.centre), (3000.0, (2112.0, 1512.0)));
        assert!((t.host(1.5) - 1001.5).abs() < 1e-9);
        assert!(TakeMotion::parse("t,qw\n1,1\n", &f, (4224, 3024)).is_err());
        assert_eq!(
            TakeMotion::sensor_of(r#"{"captureSize":[4224,3024],"frames":120}"#),
            Some((4224, 3024))
        );
        assert_eq!(TakeMotion::sensor_of("{}"), None);
    }

    /// A take whose stop was cut short has no `stats.json`: its sensor's size is `mosaic.json`'s, else the film's.
    #[test]
    fn the_sensors_size_is_read_from_whatever_the_take_has() {
        let dir = tempfile::tempdir().unwrap();
        let film = (1920, 1440);
        assert_eq!(TakeMotion::sensor_beside(dir.path(), film), film);
        std::fs::write(
            dir.path().join("mosaic.json"),
            r#"{"sensorWidth":4224,"sensorHeight":3024,"fps":30}"#,
        )
        .unwrap();
        assert_eq!(TakeMotion::sensor_beside(dir.path(), film), (4224, 3024));
        std::fs::write(
            dir.path().join("stats.json"),
            r#"{"captureSize":[4032,3024]}"#,
        )
        .unwrap();
        assert_eq!(TakeMotion::sensor_beside(dir.path(), film), (4032, 3024));
        assert_eq!(
            TakeMotion::sensor_of_mosaic(r#"{"sensorWidth":0,"sensorHeight":3024}"#),
            None
        );
    }

    #[test]
    fn a_still_phone_leaves_the_picture_as_it_is() {
        let (m, f) = take(0.0, 0.0, true);
        let t = TakeMotion::parse(&m, &f, (4224, 3024)).unwrap();
        let s = from_motion(&t, &t.movie_times, 1920, 1080, SECONDS, 0.0, PHONE_BUDGET);
        assert_eq!(s.zoom, 1.0);
        assert!(s.by_motion() && s.is_whole());
        assert_eq!(s.size, Some([1920, 1080]));
        let h = s.homography(2.0).unwrap();
        for (a, b) in h.iter().zip([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]) {
            assert!((a / h[8] - b).abs() < 1e-3, "{h:?}");
        }
    }

    #[test]
    fn a_pan_keeps_going_and_its_shake_is_taken_out() {
        let (m, f) = take(5.0, 0.3, false);
        let t = TakeMotion::parse(&m, &f, (4224, 3024)).unwrap();
        let s = from_motion(&t, &t.movie_times, 1920, 1080, SECONDS, 0.0, PHONE_BUDGET);
        assert!(s.zoom > 1.0 && s.zoom <= 1.0 + 2.0 * Steadying::MARGIN);
        let steadied = middles(&s, &t, 1920, 1080);
        let shaken = middles(
            &from_motion(&t, &t.movie_times, 1920, 1080, 0.01, 0.0, PHONE_BUDGET),
            &t,
            1920,
            1080,
        );
        assert!(shaking(&steadied) < shaking(&shaken) / 10.0);
        let angle = |a: [f64; 3], b: [f64; 3]| {
            (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]).min(1.0).acos() * 180.0 / PI
        };
        assert!((angle(steadied[20], steadied[100]) - 5.0 * 80.0 / 30.0).abs() < 1.0);
    }

    #[test]
    fn a_steadying_is_kept_as_the_phone_keeps_it() {
        let (m, f) = take(5.0, 0.3, false);
        let t = TakeMotion::parse(&m, &f, (4224, 3024)).unwrap();
        let edit = ClipEdit {
            steady: Some(from_motion(
                &t,
                &t.movie_times,
                1920,
                1080,
                SECONDS,
                0.0,
                PHONE_BUDGET,
            )),
            ..Default::default()
        };
        let back: ClipEdit = serde_json::from_str(&serde_json::to_string(&edit).unwrap()).unwrap();
        // As it went out, to the last digit JSON keeps.
        let (a, b) = (edit.steady.as_ref().unwrap(), back.steady.as_ref().unwrap());
        assert_eq!(
            (&a.homographies, a.size, a.zoom),
            (&b.homographies, b.size, b.zoom)
        );
        assert!(
            a.times
                .iter()
                .zip(&b.times)
                .all(|(x, y)| (x - y).abs() < 1e-12)
        );
        assert_eq!(b.homographies.as_ref().unwrap().len(), 120 * 9);
        // The phone's steadying by shifts, as it keeps one.
        let old = r#"{"steady":{"times":[0,1],"dx":[0,0.01],"dy":[0,0],"zoom":1.02}}"#;
        let read: ClipEdit = serde_json::from_str(old).unwrap();
        let s = read.steady.unwrap();
        assert!(!s.by_motion() && s.homography(0.5).is_none() && s.is_whole());
    }

    #[test]
    fn a_frames_map_follows_its_turn_and_size() {
        let shifted = Steadying {
            times: vec![0.0],
            dx: vec![0.1],
            dy: vec![0.0],
            zoom: 1.0,
            ..Default::default()
        };
        // Unturned: the output reads 20 pixels to its left (the picture moves right).
        let m = frame_map(&shifted, 0.0, [200, 100], 0, [200, 100]);
        let p = apply(&m, [100.0, 50.0, 1.0]);
        assert!(
            (p[0] - 80.0).abs() < 1e-4 && (p[1] - 50.0).abs() < 1e-4,
            "{p:?}"
        );
        // Turned clockwise, the stored picture's right is down: it reads 20 pixels up; at half size, 10.
        let m = frame_map(&shifted, 0.0, [200, 100], 1, [50, 100]);
        let p = apply(&m, [25.0, 50.0, 1.0]);
        assert!(
            (p[0] - 25.0).abs() < 1e-4 && (p[1] - 40.0).abs() < 1e-4,
            "{p:?}"
        );
        let m = frame_map(&shifted, 0.0, [200, 100], 3, [100, 200]);
        let p = apply(&m, [50.0, 100.0, 1.0]);
        assert!(
            (p[0] - 50.0).abs() < 1e-4 && (p[1] - 120.0).abs() < 1e-4,
            "{p:?}"
        );
        // Enlarged about the middle: the middle stays, a corner reads inside.
        let zoomed = Steadying {
            zoom: 1.25,
            dx: vec![0.0],
            ..shifted.clone()
        };
        let m = frame_map(&zoomed, 0.0, [200, 100], 2, [200, 100]);
        let mid = apply(&m, [100.0, 50.0, 1.0]);
        let corner = apply(&m, [0.0, 0.0, 1.0]);
        assert!((mid[0] - 100.0).abs() < 1e-4 && (mid[1] - 50.0).abs() < 1e-4);
        assert!((corner[0] - 20.0).abs() < 1e-4 && (corner[1] - 10.0).abs() < 1e-4);
        // A homography made for a film twice the size is the same map at this one's.
        let turned = Steadying {
            homographies: Some(vec![1.0, 0.0, -40.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            size: Some([400, 200]),
            ..shifted
        };
        let m = frame_map(&turned, 0.0, [200, 100], 0, [200, 100]);
        let p = apply(&m, [100.0, 50.0, 1.0]);
        assert!(
            (p[0] - 80.0).abs() < 1e-6 && (p[1] - 50.0).abs() < 1e-6,
            "{p:?}"
        );
        let c = columns(&m);
        assert_eq!((c[2][0], c[0][0], c[2][3]), (-20.0, 1.0, 0.0));
    }
}
