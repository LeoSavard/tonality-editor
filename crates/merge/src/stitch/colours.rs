// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What the colour fits read: Tonalité for iPhone's `Colours.swift` (Packages/TonaliteKit/Sources/Stitch), written
//! again. Each frame's colours on a small picture, and the places two frames both see, with what each has there. A
//! frame's gain and its lens's fall-off are fitted on its luminance (`Photometric::fit`); what they leave is fitted
//! for red, green and blue each, on these.
//!
//! The small pictures are made a row at a time on every core and the places gathered a pair of frames at a time,
//! kept in the phone's order: the sums over them are the phone's sums.

use super::frame::Frame;
use super::picture::{Picture, value};
use super::steady;
use rayon::prelude::*;

/// A frame's colours, smaller: each pixel the mean of `scale` × `scale` of the picture's.
pub struct Colours {
    pub width: usize,
    pub height: usize,
    /// Its pixels' size against the picture's: 1, or a power of two.
    pub scale: f64,
    /// Red, green and blue a pixel, row-major.
    pub values: Vec<f32>,
}

impl Colours {
    /// The picture halved until at most `largest` on the long side: for a frame of the main camera, each pixel
    /// the mean of 16 × 16, which two frames a few pixels apart still share.
    pub fn new(p: &Picture, largest: usize) -> Colours {
        let mut f = 1usize;
        while p.width.max(p.height) / f > largest {
            f *= 2;
        }
        let (w, h) = ((p.width / f).max(1), (p.height / f).max(1));
        let (s, sw) = (p.pixels(), p.width);
        let k = 1.0 / (f * f) as f32;
        let mut values = vec![0.0f32; w * h * 3];
        values.par_chunks_mut(w * 3).enumerate().for_each(|(y, o)| {
            for x in 0..w {
                let mut sum = [0.0f32; 3];
                for dy in 0..f {
                    let mut i = ((y * f + dy) * sw + x * f) * 3;
                    for _ in 0..f {
                        sum[0] += value(s[i]);
                        sum[1] += value(s[i + 1]);
                        sum[2] += value(s[i + 2]);
                        i += 3;
                    }
                }
                o[x * 3] = sum[0] * k;
                o[x * 3 + 1] = sum[1] * k;
                o[x * 3 + 2] = sum[2] * k;
            }
        });
        Colours {
            width: w,
            height: h,
            scale: f as f64,
            values,
        }
    }

    /// Bilinear at (x, y) in the picture's own pixels; `None` outside.
    #[inline(always)]
    pub fn sample(&self, px: f64, py: f64) -> Option<[f32; 3]> {
        let (width, height) = (self.width, self.height);
        let (x, y) = ((px + 0.5) / self.scale - 0.5, (py + 0.5) / self.scale - 0.5);
        if !(width >= 2
            && height >= 2
            && x >= 0.0
            && y >= 0.0
            && x <= (width - 1) as f64
            && y <= (height - 1) as f64)
        {
            return None;
        }
        let (x0, y0) = ((x as usize).min(width - 2), (y as usize).min(height - 2));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let v = &self.values[..];
        let i = (y0 * width + x0) * 3;
        let j = i + width * 3;
        let c = |k: usize| -> f32 {
            let upper = v[i + k] + (v[i + 3 + k] - v[i + k]) * fx;
            let lower = v[j + k] + (v[j + 3 + k] - v[j + k]) * fx;
            upper + (lower - upper) * fy
        };
        Some([c(0), c(1), c(2)])
    }
}

/// One place two frames both see: where it is in each (their own pixels), and what each has there.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    pub a: usize,
    pub b: usize,
    pub pa: (f64, f64),
    pub pb: (f64, f64),
    pub va: [f32; 3],
    pub vb: [f32; 3],
}

impl Sight {
    /// The log of what `a` has over what `b` has, for red (0), green (1) or blue (2).
    #[inline(always)]
    pub fn apart(&self, c: usize) -> f64 {
        steady::ln(self.va[c] as f64) - steady::ln(self.vb[c] as f64)
    }
}

/// Neither dark nor near white in any of the three, where a log means something.
#[inline(always)]
fn usable(v: [f32; 3]) -> bool {
    v[0].min(v[1]).min(v[2]) > 0.004 && v[0].max(v[1]).max(v[2]) < 0.8
}

/// The places frames share: for every two frames, about `each` points over the first's small picture, kept where
/// the second sees them too. In the frames' order, then row by row.
pub fn sights(frames: &[Frame], each: usize) -> Vec<Sight> {
    let colours: Vec<Colours> = frames
        .iter()
        .map(|f| Colours::new(&f.picture, 400))
        .collect();
    let pairs: Vec<(usize, usize)> = (0..frames.len())
        .flat_map(|i| ((i + 1)..frames.len()).map(move |j| (i, j)))
        .collect();
    pairs
        .into_par_iter()
        .flat_map_iter(|(i, j)| {
            let (a, b, ca, cb) = (&frames[i], &frames[j], &colours[i], &colours[j]);
            let step = ((((ca.width * ca.height) as f64 / each as f64).sqrt()) as usize).max(1);
            let mut out = vec![];
            for y in (step / 2..ca.height).step_by(step) {
                for x in (step / 2..ca.width).step_by(step) {
                    let (px, py) = (
                        (x as f64 + 0.5) * ca.scale - 0.5,
                        (y as f64 + 0.5) * ca.scale - 0.5,
                    );
                    let Some(q) = b.project(a.direction(px, py)) else {
                        continue;
                    };
                    let Some(vb) = cb.sample(q.0, q.1) else {
                        continue;
                    };
                    let k = (y * ca.width + x) * 3;
                    let va = [ca.values[k], ca.values[k + 1], ca.values[k + 2]];
                    if !(usable(va) && usable(vb)) {
                        continue;
                    }
                    out.push(Sight {
                        a: i,
                        b: j,
                        pa: (px, py),
                        pb: q,
                        va,
                        vb,
                    });
                }
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stitch::picture::code;

    #[test]
    fn a_small_picture_is_the_mean_of_its_blocks() {
        // 800 × 400, each pixel its column's number in a hundredth: halved once, each value the mean of two
        // columns.
        let (w, h) = (800usize, 400usize);
        let mut rgb = vec![0u16; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let v = code(x as f32 / 1000.0);
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let c = Colours::new(&Picture::new(w, h, rgb), 400);
        assert_eq!((c.width, c.height, c.scale), (400, 200, 2.0));
        let at = |x: usize| c.values[(100 * c.width + x) * 3 + 1];
        assert!((at(100) - 0.2005).abs() < 1e-4, "{}", at(100));
        // Read where the picture has it: the picture's pixel 200.5 is the middle of the small one's pixel 100.
        let s = c.sample(200.5, 200.5).unwrap();
        assert!((s[0] - at(100)).abs() < 1e-6 && c.sample(-1.0, 3.0).is_none());
        // A picture already small is read as it is.
        let small = Colours::new(&Picture::new(4, 2, vec![code(0.5); 24]), 400);
        assert_eq!((small.width, small.height, small.scale), (4, 2, 1.0));
    }
}
