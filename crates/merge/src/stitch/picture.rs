// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A frame developed for merging, and its luminance at a few smaller sizes: Tonalité for iPhone's `Picture.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again. Linear Rec. 2020 (D65), 1 the sensor's white at the
//! reference frame's exposure, kept as 16-bit codes of its square root (up to 8, four stops over white). Every
//! sum is made in the phone's order and at its precision (`f32` where it has `Float`), so that the same picture
//! gives the same numbers on both.

use rayon::prelude::*;
use std::sync::Arc;

/// The largest value kept.
pub const TOP: f32 = 8.0;

/// Rec. 2020's luminance.
pub const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

#[inline(always)]
pub fn code(v: f32) -> u16 {
    ((v / TOP).max(0.0).sqrt().min(1.0) * 65535.0 + 0.5) as u16
}

#[inline(always)]
pub fn value(c: u16) -> f32 {
    let t = c as f32 * (1.0 / 65535.0);
    t * t * TOP
}

/// The levels, of the sensor's white, between which a pixel's light is taken as lost: not at all, and whole.
const WHITE: (f32, f32) = (0.8, 0.95);

/// How far a pixel's light is lost whose channel is `v`, 0 to 1.
#[inline(always)]
pub fn lost(v: f32) -> f32 {
    ((v - WHITE.0) / (WHITE.1 - WHITE.0)).max(0.0).min(1.0)
}

/// Red, green and blue a pixel, row-major, each `code` of its value. Shared, not copied, by the frames that hold it.
#[derive(Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    data: Arc<Vec<u16>>,
}

impl Picture {
    pub fn new(width: usize, height: usize, rgb: Vec<u16>) -> Picture {
        assert_eq!(rgb.len(), width * height * 3, "three values a pixel");
        Picture {
            width,
            height,
            data: Arc::new(rgb),
        }
    }

    pub fn pixels(&self) -> &[u16] {
        &self.data
    }

    /// The light lost in all three channels made `k` times brighter: for a frame that was given `k` times the
    /// reference's light, so that its white, once it is brought to the reference's brightness, is the reference's
    /// white and not a grey (a lamp in a dark corner that was given two stops more). What was there is not known,
    /// but that it was at least this bright.
    pub fn whitened(mut self, k: f32) -> Picture {
        if !(k > 1.0) {
            return self;
        }
        Arc::make_mut(&mut self.data)
            .par_chunks_mut(self.width * 3)
            .for_each(|row| {
                for p in row.as_chunks_mut::<3>().0 {
                    let c = [value(p[0]), value(p[1]), value(p[2])];
                    let t = lost(c[0].min(c[1]).min(c[2]));
                    if t > 0.0 {
                        let f = 1.0 + t * t * (3.0 - 2.0 * t) * (k - 1.0);
                        *p = [code(c[0] * f), code(c[1] * f), code(c[2] * f)];
                    }
                }
            });
        self
    }

    /// Bilinear, at (x, y) in pixels (0 the first pixel's centre); `None` outside.
    #[inline(always)]
    pub fn sample(&self, x: f64, y: f64) -> Option<[f32; 3]> {
        let (width, height) = (self.width, self.height);
        if !(x >= 0.0 && y >= 0.0 && x <= (width - 1) as f64 && y <= (height - 1) as f64) {
            return None;
        }
        let (x0, y0) = ((x as usize).min(width - 2), (y as usize).min(height - 2));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let p = &self.data[..];
        let i = (y0 * width + x0) * 3;
        let j = i + width * 3;
        let c = |k: usize| -> f32 {
            let (a, b) = (value(p[i + k]), value(p[i + 3 + k]));
            let (c, d) = (value(p[j + k]), value(p[j + 3 + k]));
            let upper = a + (b - a) * fx;
            let lower = c + (d - c) * fx;
            upper + (lower - upper) * fy
        };
        Some([c(0), c(1), c(2)])
    }

    /// Bicubic (Catmull-Rom's, through the pixels' own values), each value held between the least and the most of
    /// the four pixels around the place; bilinear along the picture's own edge. `None` outside.
    #[inline(always)]
    pub fn sample_cubic(&self, x: f64, y: f64) -> Option<[f32; 3]> {
        let (width, height) = (self.width, self.height);
        if !(x >= 1.0 && y >= 1.0 && x < (width as f64 - 2.0) && y < (height as f64 - 2.0)) {
            return self.sample(x, y);
        }
        let (x0, y0) = (x as usize, y as usize);
        let (wx, wy) = (cubic((x - x0 as f64) as f32), cubic((y - y0 as f64) as f32));
        let p = &self.data[..];
        let row = width * 3;
        let at = ((y0 - 1) * width + x0 - 1) * 3;
        let c = |k: usize| -> f32 {
            let mut sum = 0.0f32;
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for (v, wy) in wy.iter().enumerate() {
                let i = at + v * row + k;
                let (a, b, c, d) = (
                    value(p[i]),
                    value(p[i + 3]),
                    value(p[i + 6]),
                    value(p[i + 9]),
                );
                let across = a * wx[0] + b * wx[1] + c * wx[2] + d * wx[3];
                sum += across * wy;
                if v == 1 || v == 2 {
                    lo = lo.min(b.min(c));
                    hi = hi.max(b.max(c));
                }
            }
            hi.min(lo.max(sum))
        };
        Some([c(0), c(1), c(2)])
    }

    /// The picture `factor` times smaller each way: each pixel the mean of `factor` × `factor` of this one's.
    pub fn reduced(&self, factor: usize) -> Picture {
        if !(factor > 1 && self.width / factor >= 2 && self.height / factor >= 2) {
            return self.clone();
        }
        let (w, h) = (self.width / factor, self.height / factor);
        let (s, sw) = (&self.data[..], self.width);
        let k = 1.0 / (factor * factor) as f32;
        let mut out = vec![0u16; w * h * 3];
        out.par_chunks_mut(w * 3).enumerate().for_each(|(y, o)| {
            for x in 0..w {
                let mut sum = [0.0f32; 3];
                for dy in 0..factor {
                    let mut i = ((y * factor + dy) * sw + x * factor) * 3;
                    for _ in 0..factor {
                        sum[0] += value(s[i]);
                        sum[1] += value(s[i + 1]);
                        sum[2] += value(s[i + 2]);
                        i += 3;
                    }
                }
                o[x * 3] = code(sum[0] * k);
                o[x * 3 + 1] = code(sum[1] * k);
                o[x * 3 + 2] = code(sum[2] * k);
            }
        });
        Picture::new(w, h, out)
    }

    /// The brightest value in the picture.
    pub fn peak(&self) -> f32 {
        value(self.data.par_iter().copied().max().unwrap_or(0))
    }
}

/// Catmull-Rom's weights for the four values around a place `t` of the way from the second to the third.
#[inline(always)]
fn cubic(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

/// A picture's luminance, smaller: `scale` its pixels' size against the picture's (1, 2, 4 …).
#[derive(Clone)]
pub struct Luminance {
    pub width: usize,
    pub height: usize,
    pub scale: f64,
    pub values: Arc<Vec<f32>>,
}

impl Luminance {
    /// Bilinear at (x, y) in this level's pixels; `None` outside.
    #[inline(always)]
    pub fn sample(&self, x: f64, y: f64) -> Option<f32> {
        let (width, height) = (self.width, self.height);
        if !(x >= 0.0 && y >= 0.0 && x <= (width - 1) as f64 && y <= (height - 1) as f64) {
            return None;
        }
        let (x0, y0) = ((x as usize).min(width - 2), (y as usize).min(height - 2));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let v = &self.values[..];
        let i = y0 * width + x0;
        let upper = v[i] + (v[i + 1] - v[i]) * fx;
        let lower = v[i + width] + (v[i + width + 1] - v[i + width]) * fx;
        Some(upper + (lower - upper) * fy)
    }

    /// The picture's luminance at full size, or a power of two smaller until at most `largest` on the long side,
    /// then each half of the one before, down to `smallest` on the long side. The first through a tent twice the
    /// step wide ([1, 2, 1] / 4 each way at full size).
    pub fn levels(p: &Picture, largest: usize, smallest: usize) -> Vec<Luminance> {
        let mut f = 1usize;
        while p.width.max(p.height) / f > largest {
            f *= 2;
        }
        let (w, h) = (p.width / f, p.height / f);
        let reach = if f == 1 { 1 } else { f / 2 } as isize;
        let weights: Vec<f32> = if f == 1 {
            vec![0.25, 0.5, 0.25]
        } else {
            (-reach..(f as isize + reach))
                .map(|d| (1.0 - (d as f64 + 0.5 - f as f64 / 2.0).abs() / f as f64).max(0.0) as f32)
                .collect()
        };
        let s = p.pixels();
        let mut first = vec![0.0f32; (w * h).max(1)];
        if w > 0 && h > 0 {
            first.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
                for (x, o) in o.iter_mut().enumerate() {
                    let (mut sum, mut total) = (0.0f32, 0.0f32);
                    for (a, wy) in weights.iter().enumerate() {
                        let py = ((y * f) as isize + a as isize - reach)
                            .clamp(0, p.height as isize - 1)
                            as usize;
                        for (b, wx) in weights.iter().enumerate() {
                            let px = ((x * f) as isize + b as isize - reach)
                                .clamp(0, p.width as isize - 1)
                                as usize;
                            let i = (py * p.width + px) * 3;
                            let (r, g, b) = (value(s[i]), value(s[i + 1]), value(s[i + 2]));
                            let k = wy * wx;
                            sum += k * (LUMA[0] * r + LUMA[1] * g + LUMA[2] * b);
                            total += k;
                        }
                    }
                    *o = sum / total;
                }
            });
        }
        let mut out = vec![Luminance {
            width: w,
            height: h,
            scale: f as f64,
            values: Arc::new(first),
        }];
        loop {
            let last = out.last().unwrap();
            if last.width.max(last.height) / 2 < smallest {
                break;
            }
            let (w2, h2) = (last.width / 2, last.height / 2);
            let mut v = vec![0.0f32; w2 * h2];
            for y in 0..h2 {
                for x in 0..w2 {
                    let i = y * 2 * last.width + x * 2;
                    let top = last.values[i] + last.values[i + 1];
                    let bottom = last.values[i + last.width] + last.values[i + last.width + 1];
                    v[y * w2 + x] = (top + bottom) / 4.0;
                }
            }
            let next = Luminance {
                width: w2,
                height: h2,
                scale: last.scale * 2.0,
                values: Arc::new(v),
            };
            out.push(next);
        }
        out
    }
}
