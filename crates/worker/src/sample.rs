// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What lies under a point of the photo, for an editor without WebGPU (DESIGN.md §11, "Without WebGPU"): the
//! white-balance and film-base eyedroppers read the proxy as it was decoded, camera RGB before white balance; the
//! Measure probe reads the picture as develop made it, display-linear. The square, the averaging and what is left out
//! are the browser's (`DevelopPass.sampleSource` and `sampleDeveloped` in `web/src/lib/gpu/develop.ts`), over the
//! same proxy, so an eyedropper sets the same white balance with WebGPU and without.

use serde::{Deserialize, Serialize};

/// Which picture a sample is read from.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum From {
    /// The proxy as decoded: camera RGB before white balance, its alpha the ingest's clipping flag.
    Source,
    /// The edit developed over the proxy, before the geometry: display-linear, as the histogram counts it.
    Developed,
    /// The whole proxy as decoded, box-averaged to at most `blocks` on its long side: what a film negative starts
    /// from (`startNegative`).
    Blocks,
}

/// What a sample found: the mean RGB of the pixels counted (`None` when none was, every one clipped), the greatest
/// single channel among them, and how many there were. Read from the developed picture, also how much of the output
/// is at white and at black, as Measure counts them from the histogram (`clipping`).
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Sample {
    pub rgb: Option<[f64; 3]>,
    pub max: f64,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipping: Option<Clipping>,
}

/// The pixels of the output (cropped and turned) at white and at black, of `counted`: `$lib/measure`'s `Clipping`.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Clipping {
    pub at_white: u32,
    pub at_black: u32,
    pub counted: u32,
}

impl Clipping {
    /// From a histogram in `histogram.wgsl`'s layout (`overlays::histogram`): the last two counts, of all the pixels.
    pub fn of(histogram: &[u32]) -> Self {
        Self {
            at_white: histogram[1024],
            at_black: histogram[1025],
            counted: histogram[768..1024].iter().sum(),
        }
    }
}

/// JavaScript's `Math.round`, which the browser places the square with: halves go up.
fn js_round(v: f64) -> i64 {
    (v + 0.5).floor() as i64
}

/// The square `radius` pixels out from `at` (0…1 of a `width` × `height` picture), as the browser cuts it: centred on
/// the nearest pixel, clipped to the picture. `px` gives a pixel's RGBA; with `skip_clipped`, a pixel whose alpha is
/// above 0 (clipped, as the ingest flags it) is left out. Sums run row by row in f64, as the browser's do.
pub fn patch(
    width: u32,
    height: u32,
    at: [f64; 2],
    radius: u32,
    skip_clipped: bool,
    px: impl Fn(u32, u32) -> [f32; 4],
) -> Sample {
    let (w, h, r) = (width as i64, height as i64, radius as i64);
    let cx = js_round(at[0] * (w - 1) as f64);
    let cy = js_round(at[1] * (h - 1) as f64);
    let x0 = (cx - r).min(w - 1).max(0);
    let y0 = (cy - r).min(h - 1).max(0);
    let pw = w.min(cx + r + 1) - x0;
    let ph = h.min(cy + r + 1) - y0;
    let mut sum = [0f64; 3];
    let (mut max, mut n) = (0f64, 0u32);
    for y in y0..y0 + ph.max(0) {
        for x in x0..x0 + pw.max(0) {
            let p = px(x as u32, y as u32);
            if skip_clipped && p[3] > 0.0 {
                continue;
            }
            for c in 0..3 {
                sum[c] += p[c] as f64;
                max = max.max(p[c] as f64);
            }
            n += 1;
        }
    }
    Sample {
        rgb: (n > 0).then(|| sum.map(|s| s / n as f64)),
        max,
        count: n,
        clipping: None,
    }
}

/// A `width` × `height` picture box-averaged by the whole number of pixels that brings its long side to at most
/// `edge`, row by row, the remainder left out: `DevelopPass.sourcePixels`.
pub fn blocks(
    width: u32,
    height: u32,
    edge: u32,
    px: impl Fn(u32, u32) -> [f32; 4],
) -> Vec<[f64; 3]> {
    let k = width.max(height).div_ceil(edge.max(1)).max(1);
    let (w, h) = (width / k, height / k);
    let n = (k * k) as f64;
    let mut out = Vec::with_capacity((w * h) as usize);
    for by in 0..h {
        for bx in 0..w {
            let mut c = [0f64; 3];
            for y in by * k..(by + 1) * k {
                for x in bx * k..(bx + 1) * k {
                    let p = px(x, y);
                    for ch in 0..3 {
                        c[ch] += p[ch] as f64;
                    }
                }
            }
            out.push(c.map(|v| v / n));
        }
    }
    out
}

/// A pixel of a proxy's bytes: RGBA16F, little-endian, row by row.
pub fn f16_pixel(bytes: &[u8], width: u32, x: u32, y: u32) -> [f32; 4] {
    let i = (y as usize * width as usize + x as usize) * 8;
    std::array::from_fn(|c| {
        half::f16::from_le_bytes([bytes[i + c * 2], bytes[i + c * 2 + 1]]).to_f32()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ramp: red is x, green y, blue 1; alpha flags the pixel at (2, 2) as clipped.
    fn ramp(x: u32, y: u32) -> [f32; 4] {
        [
            x as f32,
            y as f32,
            1.0,
            if (x, y) == (2, 2) { 1.0 } else { 0.0 },
        ]
    }

    #[test]
    fn a_square_about_the_nearest_pixel_its_clipped_pixels_left_out() {
        // 5 × 5, the centre (2, 2), radius 1: nine pixels, the clipped centre left out.
        let s = patch(5, 5, [0.5, 0.5], 1, true, ramp);
        assert_eq!(s.count, 8);
        assert_eq!(s.rgb, Some([2.0, 2.0, 1.0]));
        assert_eq!(s.max, 3.0);
        let all = patch(5, 5, [0.5, 0.5], 1, false, ramp);
        assert_eq!(all.count, 9, "the probe counts every pixel");
    }

    #[test]
    fn the_square_is_clipped_to_the_picture_and_halves_round_up() {
        // At the corner only the inside counts: 2 × 2 of a radius-1 square.
        let s = patch(5, 5, [0.0, 0.0], 1, false, ramp);
        assert_eq!((s.count, s.rgb), (4, Some([0.5, 0.5, 1.0])));
        // 0.5 × 4 = 2 exactly, 0.625 × 4 = 2.5 → 3, as Math.round has it.
        let s = patch(5, 5, [0.625, 0.625], 0, false, ramp);
        assert_eq!(s.rgb, Some([3.0, 3.0, 1.0]));
        let clipped = patch(5, 5, [0.5, 0.5], 0, true, ramp);
        assert_eq!(
            (clipped.rgb, clipped.count),
            (None, 0),
            "nothing left: no colour"
        );
    }

    #[test]
    fn blocks_average_whole_squares_and_drop_the_rest() {
        // 5 × 3 to at most 2 a side: squares of 3, one of them, the last two columns left out.
        let b = blocks(5, 3, 2, ramp);
        assert_eq!(b, vec![[1.0, 1.0, 1.0]]);
        assert_eq!(
            blocks(4, 2, 8, ramp).len(),
            8,
            "small enough already: every pixel"
        );
    }

    #[test]
    fn a_proxy_pixel_is_read_from_its_half_floats() {
        let px = [0.25f32, 0.5, 1.0, 0.0, 2.0, 0.125, 0.0, 1.0];
        let bytes: Vec<u8> = px
            .iter()
            .flat_map(|&v| half::f16::from_f32(v).to_le_bytes())
            .collect();
        assert_eq!(f16_pixel(&bytes, 2, 1, 0), [2.0, 0.125, 0.0, 1.0]);
    }
}
