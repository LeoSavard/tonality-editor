// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The fallback preview's histogram and overlays (DESIGN.md §11, "Without WebGPU"): what the browser's view and
//! histogram passes do (`shaders/client/view.wgsl`, `shaders/client/histogram.wgsl`), done here over the image
//! the preview is about to encode — the same bins, thresholds and colours, so a browser without WebGPU reads the
//! same numbers and sees the same warnings, only when a slider is let go rather than while it moves.

use tonality_engine::RgbaF32;

/// R, G, B and luma, 256 bins each, then the pixels at white and at black: `histogram.wgsl`'s layout.
pub const HIST_BINS: usize = 1026;

pub const CLIP_HIGHS: u32 = 1;
pub const CLIP_LOWS: u32 = 2;
pub const PEAKING: u32 = 4;
/// Show a mask (`req.mask`, a layer of the edit): what it leaves out goes grey and dim, as `view.wgsl`'s `SHOW_MASK`.
pub const SHOW_MASK: u32 = 8;
/// With `SHOW_MASK`: the mask is inverted, as its adjustment is. The worker sets it from the layer.
pub const MASK_INVERTED: u32 = 16;
/// With `PEAKING`: peak only on the subject, the focus mask weighed by the subject mask (module `masks`), as the
/// editor's Subject does with WebGPU (`$lib/modules/masks/peaking.ts`, `weighByMask`).
pub const PEAK_SUBJECT: u32 = 32;

/// `view.wgsl`'s focus peaking colour, sRGB-encoded, and the share of the focus mask that counts as in focus
/// (`PEAK_THRESHOLD` in `view.ts`).
const PEAK_COLOUR: [f32; 3] = [0.98, 0.86, 0.15];
const PEAK_THRESHOLD: f32 = 0.5;

fn encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn decode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The display-linear values the view treats as at white and at black: half a code value from either end.
fn thresholds() -> (f32, f32) {
    (decode(254.5 / 255.0), decode(0.5 / 255.0))
}

fn bin(v: f32) -> usize {
    ((v.max(0.0) * 256.0) as usize).min(255)
}

/// The histogram of `img`, display-linear, as the screen shows it.
pub fn histogram(img: &RgbaF32) -> Vec<u32> {
    let (hi, lo) = thresholds();
    let mut bins = vec![0u32; HIST_BINS];
    for p in img.data.as_chunks::<4>().0 {
        let e = [encode(p[0]), encode(p[1]), encode(p[2])];
        bins[bin(e[0])] += 1;
        bins[256 + bin(e[1])] += 1;
        bins[512 + bin(e[2])] += 1;
        bins[768 + bin(0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2])] += 1;
        let m = p[0].max(p[1]).max(p[2]);
        if m >= hi {
            bins[1024] += 1;
        }
        if m <= lo {
            bins[1025] += 1;
        }
    }
    bins
}

/// The share of the picture a shown mask leaves out keeps of its luminance (`view.wgsl`).
const MASK_DIM: f32 = 0.35;

/// `mask`'s value (its first channel) at `img`'s pixel `i`, `img` being `width` × `height`: the nearest of its
/// pixels, as the mask covers the same frame at a size of its own (a colour range is selected smaller).
fn sample(mask: &RgbaF32, i: usize, width: u32, height: u32) -> f32 {
    let (x, y) = ((i as u32) % width, (i as u32) / width);
    let mx = (((x as f64 + 0.5) * mask.width as f64 / width as f64) as u32).min(mask.width - 1);
    let my = (((y as f64 + 0.5) * mask.height as f64 / height as f64) as u32).min(mask.height - 1);
    mask.data[(my * mask.width + mx) as usize * 4]
}

/// The board behind a transparent picture (`BOARD` in `client/view.wgsl`): two encoded greys in squares this many
/// pixels a side.
const BOARD: [f32; 2] = [0.45, 0.6];
const BOARD_SIDE: usize = 8;

/// `img` over the board, by its alpha, the mix of encoded values as the browser's view makes it; opaque after.
pub fn board(img: &mut RgbaF32) {
    let width = img.width as usize;
    for (i, p) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = p[3].clamp(0.0, 1.0);
        if a < 1.0 {
            let (x, y) = (i % width, i / width);
            let grey = BOARD[(x / BOARD_SIDE + y / BOARD_SIDE) % 2];
            for c in &mut p[..3] {
                *c = decode(grey + (crate::export::srgb_encode(*c) - grey) * a);
            }
        }
        p[3] = 1.0;
    }
}

/// Paint the overlays `flags` asks for into `img`, in the view's order: first the shown `mask` (a layer's, mapped to
/// `img`'s frame) dims what it leaves out, then highlights at white go red, shadows at black blue, and what `focus`
/// (the focus mask, mapped to `img`'s pixels) marks in focus the peaking colour.
pub fn paint(img: &mut RgbaF32, flags: u32, focus: Option<&RgbaF32>, mask: Option<&RgbaF32>) {
    let (hi, lo) = thresholds();
    let peak = PEAK_COLOUR.map(decode);
    let focus =
        focus.filter(|f| flags & PEAKING != 0 && f.width == img.width && f.height == img.height);
    let mask = mask.filter(|m| flags & SHOW_MASK != 0 && m.width > 0 && m.height > 0);
    let (width, height) = (img.width, img.height);
    for (i, p) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if let Some(m) = mask {
            let mut w = sample(m, i, width, height);
            if flags & MASK_INVERTED != 0 {
                w = 1.0 - w;
            }
            let grey = (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]) * MASK_DIM;
            for c in &mut p[..3] {
                *c = grey + (*c - grey) * w;
            }
        }
        let m = p[0].max(p[1]).max(p[2]);
        let colour = if flags & CLIP_HIGHS != 0 && m >= hi {
            Some([1.0, 0.0, 0.0])
        } else if flags & CLIP_LOWS != 0 && m <= lo {
            Some([0.0, 0.0, 1.0])
        } else if focus.is_some_and(|f| f.data[i * 4] >= PEAK_THRESHOLD) {
            Some(peak)
        } else {
            None
        };
        if let Some(c) = colour {
            p[..3].copy_from_slice(&c);
        }
    }
}

/// The part of `img` inside `region` (left, top, right, bottom, as fractions of it), at least a pixel each way:
/// what a zoomed-in editor without WebGPU shows, so only that is painted and encoded.
pub fn region(img: &RgbaF32, region: [f32; 4]) -> RgbaF32 {
    let at = |f: f32, n: u32| ((f.clamp(0.0, 1.0) * n as f32).round() as u32).min(n);
    let (x0, x1) = (at(region[0], img.width), at(region[2], img.width));
    let (y0, y1) = (at(region[1], img.height), at(region[3], img.height));
    let x0 = x0.min(img.width.saturating_sub(1));
    let y0 = y0.min(img.height.saturating_sub(1));
    let (w, h) = (x1.max(x0 + 1) - x0, y1.max(y0 + 1) - y0);
    let row = img.width as usize * 4;
    let data = (y0..y0 + h)
        .flat_map(|y| {
            let start = y as usize * row + x0 as usize * 4;
            img.data[start..start + w as usize * 4].iter().copied()
        })
        .collect();
    RgbaF32 {
        width: w,
        height: h,
        data,
    }
}

/// `focus` × `subject`, both 8-bit masks read as 0…1, at the focus mask's size with the subject read at its nearest
/// pixel, rounded to 8 bits: the browser's `weighByMask` (`$lib/modules/masks/peaking.ts`), so peaking on the subject
/// marks the same pixels with WebGPU and without.
pub fn weigh_by_mask(focus: &RgbaF32, subject: &RgbaF32) -> RgbaF32 {
    let byte = |v: f32| (v * 255.0).round() as u32;
    let (fw, fh) = (focus.width as usize, focus.height as usize);
    let (sw, sh) = (subject.width as usize, subject.height as usize);
    let mut data = Vec::with_capacity(focus.data.len());
    for y in 0..fh {
        let sy = (((y as f64 + 0.5) * sh as f64 / fh as f64).floor() as usize).min(sh - 1);
        for x in 0..fw {
            let sx = (((x as f64 + 0.5) * sw as f64 / fw as f64).floor() as usize).min(sw - 1);
            let f = byte(focus.data[(y * fw + x) * 4]);
            let s = byte(subject.data[(sy * sw + sx) * 4]);
            // JavaScript's Math.round: halves go up.
            let v = ((f * s) as f64 / 255.0 + 0.5).floor() as f32 / 255.0;
            data.extend_from_slice(&[v; 4]);
        }
    }
    RgbaF32 {
        width: focus.width,
        height: focus.height,
        data,
    }
}

/// An 8-bit grey PNG as a picture, 0…1 in every channel: how the cached focus mask is read back.
pub(crate) fn decode_grey(png_bytes: &[u8]) -> anyhow::Result<tonality_engine::RgbaF32> {
    use anyhow::Context;
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("mask too large")?];
    let info = reader.next_frame(&mut buf)?;
    let data = buf[..info.buffer_size()]
        .iter()
        .flat_map(|&v| [v as f32 / 255.0; 4])
        .collect();
    Ok(tonality_engine::RgbaF32 {
        width: info.width,
        height: info.height,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(pixels: &[[f32; 3]]) -> RgbaF32 {
        RgbaF32 {
            width: pixels.len() as u32,
            height: 1,
            data: pixels
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 1.0])
                .collect(),
        }
    }

    /// The bins and counts `histogram.wgsl` gives: encoded values, luma over the encoded channels, and white and
    /// black judged on the brightest channel half a code value from either end.
    #[test]
    fn bins_as_the_gpu_does() {
        let h = histogram(&img(&[
            [1.0, 1.0, 1.0],
            [0.0, 0.0, 0.0],
            [0.2158, 0.2158, 0.2158],
            [1.2, 0.1, 0.0],
        ]));
        assert_eq!(h.len(), HIST_BINS);
        assert_eq!(h[255], 2, "white, and the over-range red, in red's top bin");
        assert_eq!(h[0], 1);
        assert_eq!(h[128], 1, "linear 0.2158 encodes to 0.502");
        assert_eq!(
            h[1024], 2,
            "at white: the white pixel and the over-range red"
        );
        assert_eq!(h[1025], 1, "at black");
        assert_eq!(h[768..1024].iter().sum::<u32>(), 4);
    }

    #[test]
    fn paints_in_the_views_order() {
        let mut i = img(&[
            [1.0, 1.0, 1.0],
            [0.0, 0.0, 0.0],
            [0.3, 0.3, 0.3],
            [0.3, 0.3, 0.3],
        ]);
        let focus = RgbaF32 {
            width: 4,
            height: 1,
            data: [0.0, 0.0, 0.9, 0.1].iter().flat_map(|&v| [v; 4]).collect(),
        };
        paint(&mut i, CLIP_HIGHS | CLIP_LOWS | PEAKING, Some(&focus), None);
        assert_eq!(&i.data[0..3], &[1.0, 0.0, 0.0]);
        assert_eq!(&i.data[4..7], &[0.0, 0.0, 1.0]);
        assert!(
            (encode(i.data[8]) - 0.98).abs() < 1e-4 && (encode(i.data[10]) - 0.15).abs() < 1e-4,
            "in focus"
        );
        assert_eq!(
            &i.data[12..15],
            &[0.3, 0.3, 0.3],
            "out of focus, mid grey: untouched"
        );
        let mut j = img(&[[1.0, 1.0, 1.0]]);
        paint(&mut j, 0, None, None);
        assert_eq!(&j.data[0..3], &[1.0, 1.0, 1.0], "no flags, no paint");
    }

    /// A shown mask keeps what it covers and turns what it leaves out to its luminance at 0.35, as `view.wgsl` does,
    /// before the clipping is judged; inverted, the other way round. The mask may be smaller than the picture.
    #[test]
    fn a_shown_mask_dims_what_it_leaves_out() {
        let colour = [0.6, 0.3, 0.1];
        let grey = (0.2126 * 0.6 + 0.7152 * 0.3 + 0.0722 * 0.1) * 0.35;
        let mask = RgbaF32 {
            width: 2,
            height: 1,
            data: [1.0, 0.0].iter().flat_map(|&v| [v; 4]).collect(),
        };
        let mut i = img(&[colour, colour, colour, colour]);
        paint(&mut i, SHOW_MASK, None, Some(&mask));
        assert_eq!(&i.data[0..3], &colour, "covered: as it was");
        assert_eq!(&i.data[4..7], &colour);
        for c in &i.data[8..11] {
            assert!(
                (c - grey).abs() < 1e-6,
                "left out: grey and dim, {:?}",
                &i.data[8..11]
            );
        }
        let mut j = img(&[colour, colour]);
        paint(&mut j, SHOW_MASK | MASK_INVERTED, None, Some(&mask));
        assert!(
            (j.data[0] - grey).abs() < 1e-6 && j.data[4] == 0.6,
            "inverted"
        );
        let mut k = img(&[colour]);
        paint(&mut k, 0, None, Some(&mask));
        assert_eq!(&k.data[0..3], &colour, "not asked: not shown");
    }

    /// Peaking on the subject: the focus measure where the subject is, nothing where it isn't, in 8-bit steps as
    /// `weighByMask` rounds them; a subject mask of another size is read at its nearest pixel.
    #[test]
    fn the_subject_weighs_the_focus_mask() {
        let grey = |w: u32, v: &[u8]| RgbaF32 {
            width: w,
            height: 1,
            data: v.iter().flat_map(|&b| [b as f32 / 255.0; 4]).collect(),
        };
        let focus = grey(4, &[200, 200, 255, 129]);
        let subject = grey(2, &[0, 128]);
        let out = weigh_by_mask(&focus, &subject);
        let bytes: Vec<u8> = out
            .data
            .chunks(4)
            .map(|p| (p[0] * 255.0).round() as u8)
            .collect();
        // 255 × 128 / 255 = 128; 129 × 128 / 255 = 64.75 → 65.
        assert_eq!(bytes, [0, 0, 128, 65]);
    }

    #[test]
    fn region_keeps_the_part_asked_for() {
        let i = RgbaF32 {
            width: 4,
            height: 2,
            data: (0..8).flat_map(|v| [v as f32; 4]).collect(),
        };
        let r = region(&i, [0.5, 0.5, 1.0, 1.0]);
        assert_eq!((r.width, r.height), (2, 1));
        assert_eq!(
            r.data.chunks(4).map(|p| p[0]).collect::<Vec<_>>(),
            [6.0, 7.0]
        );
        let tiny = region(&i, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!((tiny.width, tiny.height), (1, 1), "never empty");
        assert_eq!(tiny.data[0], 7.0);
        let all = region(&i, [-1.0, -1.0, 2.0, 2.0]);
        assert_eq!((all.width, all.height, all.data.len()), (4, 2, 32));
    }
}
