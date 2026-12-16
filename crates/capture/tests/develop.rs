// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The develop on this machine's GPU (`TONALITY_CAPTURE_GPU` names another; `software` is Mesa's lavapipe), on drawn frames
//! small enough for a software renderer. What is checked: the mosaic gives its sensels back, the half-size kernels
//! give what the same arithmetic gives on the CPU, the three half-size kernels agree with each other, and the full
//! size, whose pixels are Tonalité's, covers its whole picture and agrees with the half size where no demosaic can
//! be wrong.

use tonality_capture::develop::{self, Chroma, Developer, Mosaic, Size};
use tonality_capture::gpu;
use tonality_capture::synth::{self, Scene};
use tonality_capture::take::{MosaicFrame, MosaicLayout, btp2_pack};
use tonality_engine::Gpu;

fn open() -> Option<Gpu> {
    match gpu::open(std::env::var("TONALITY_CAPTURE_GPU").ok().as_deref()) {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipped, with no GPU: {e:#}");
            None
        }
    }
}

fn codes(bytes: &[u8]) -> Vec<u16> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect()
}

/// A picture's planes: luma, Cb, Cr.
fn planes(bytes: &[u8], size: [u32; 2], chroma: Chroma) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let all = codes(bytes);
    let luma = (size[0] * size[1]) as usize;
    let [cw, ch] = chroma.plane(size);
    let c = (cw * ch) as usize;
    assert_eq!(all.len(), luma + 2 * c);
    (
        all[..luma].to_vec(),
        all[luma..luma + c].to_vec(),
        all[luma + c..].to_vec(),
    )
}

// video/hlg.wgsl, on the CPU.
fn hlg_oetf(e: f32) -> f32 {
    let x = e.clamp(0.0, 1.0);
    if x <= 1.0 / 12.0 {
        (3.0 * x).sqrt()
    } else {
        0.17883277 * (12.0 * x - 0.28466892).ln() + 0.559_910_7
    }
}

fn hlg_ycc(cam: [f32; 3], m: &[[f32; 4]; 3]) -> [f32; 3] {
    let lin: [f32; 3] =
        std::array::from_fn(|r| (m[0][r] * cam[0] + m[1][r] * cam[1] + m[2][r] * cam[2]).max(0.0));
    let rgb = lin.map(hlg_oetf);
    let y = 0.2627 * rgb[0] + 0.6780 * rgb[1] + 0.0593 * rgb[2];
    [y, (rgb[2] - y) / 1.8814, (rgb[0] - y) / 1.4746]
}

fn luma_code(y: f32) -> u16 {
    (64.0 + 876.0 * y).round().clamp(64.0, 940.0) as u16
}

fn chroma_code(c: f32) -> u16 {
    (512.0 + 896.0 * c).round().clamp(64.0, 960.0) as u16
}

/// raw/half.wgsl and video/hlg_block.wgsl on the CPU, from sensels in the camera's values.
fn half_reference(
    sensels: &[u16],
    [w, h]: [u32; 2],
    (black, white): (f32, f32),
    aligned: bool,
    m: &[[f32; 4]; 3],
    chroma: Chroma,
) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let (pw, ph) = ((w / 2) as i64, (h / 2) as i64);
    let s = |x: i64, y: i64| {
        ((f32::from(sensels[(y * i64::from(w) + x) as usize]) - black) / (white - black)).max(0.0)
    };
    let first = |bx: i64, by: i64| (2 * bx.clamp(0, pw - 1), 2 * by.clamp(0, ph - 1));
    let blue = |bx, by| {
        let (x, y) = first(bx, by);
        s(x, y)
    };
    let red = |bx, by| {
        let (x, y) = first(bx, by);
        s(x + 1, y + 1)
    };
    let green = |bx, by| {
        let (x, y) = first(bx, by);
        0.5 * (s(x + 1, y) + s(x, y + 1))
    };
    let rgb = |bx: i64, by: i64| {
        let (mut r, mut b) = (red(bx, by), blue(bx, by));
        if aligned {
            r = (9.0 * r + 3.0 * (red(bx - 1, by) + red(bx, by - 1)) + red(bx - 1, by - 1)) / 16.0;
            b = (9.0 * b + 3.0 * (blue(bx + 1, by) + blue(bx, by + 1)) + blue(bx + 1, by + 1))
                / 16.0;
        }
        [r, green(bx, by), b]
    };
    let ycc: Vec<[f32; 3]> = (0..ph)
        .flat_map(|y| (0..pw).map(move |x| (x, y)))
        .map(|(x, y)| hlg_ycc(rgb(x, y), m))
        .collect();
    let at = |x: i64, y: i64| ycc[(y * pw + x) as usize];
    let luma = ycc.iter().map(|v| luma_code(v[0])).collect();
    let [cw, ch] = chroma.plane([pw as u32, ph as u32]);
    let (mut cb, mut cr) = (Vec::new(), Vec::new());
    for y in 0..i64::from(ch) {
        for x in 0..i64::from(cw) {
            // The mean of the pixels a chroma sample stands for, taken before it is rounded.
            let mean: Vec<[f32; 3]> = match chroma {
                Chroma::C444 => vec![at(x, y)],
                Chroma::C422 => vec![at(2 * x, y), at(2 * x + 1, y)],
                Chroma::C420 => vec![
                    at(2 * x, 2 * y),
                    at(2 * x + 1, 2 * y),
                    at(2 * x, 2 * y + 1),
                    at(2 * x + 1, 2 * y + 1),
                ],
            };
            let n = mean.len() as f32;
            cb.push(chroma_code(mean.iter().map(|v| v[1]).sum::<f32>() / n));
            cr.push(chroma_code(mean.iter().map(|v| v[2]).sum::<f32>() / n));
        }
    }
    (luma, cb, cr)
}

/// The largest difference between two planes, and their mean difference.
fn apart(a: &[u16], b: &[u16]) -> (u16, f64) {
    assert_eq!(a.len(), b.len());
    let largest = a
        .iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0);
    let mean = a
        .iter()
        .zip(b)
        .map(|(x, y)| f64::from(x.abs_diff(*y)))
        .sum::<f64>()
        / a.len().max(1) as f64;
    (largest, mean)
}

/// A plane without its outermost `margin` samples.
fn inside(plane: &[u16], [w, h]: [u32; 2], margin: u32) -> Vec<u16> {
    let mut out = Vec::new();
    for y in margin..h - margin {
        for x in margin..w - margin {
            out.push(plane[(y * w + x) as usize]);
        }
    }
    out
}

const SENSOR: [u32; 2] = [256, 192];

fn packed(gpu: &Gpu, scene: &Scene, layout: &MosaicLayout) -> (Vec<u16>, Vec<u8>, Vec<u8>) {
    let sensels = scene.sensels(0);
    let btp2 = btp2_pack(&sensels, scene.width as usize);
    let planes = Mosaic::new(gpu, layout).unwrap().pack(&btp2).unwrap();
    (sensels, btp2, planes)
}

#[test]
fn the_mosaic_gives_its_sensels_back() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    for differences in [false, true] {
        let layout = scene.layout(30, differences);
        let (sensels, _, planes) = packed(&gpu, &scene, &layout);
        let back = Mosaic::new(&gpu, &layout)
            .unwrap()
            .sensels(&planes)
            .unwrap();
        assert_eq!(back.len(), sensels.len());
        let zero = layout.curve_zero.unwrap();
        let mut worst = 0f32;
        for (i, (&was, &is)) in sensels.iter().zip(&back).enumerate() {
            let is = f32::from(is) / layout.develop_scale;
            // A code's width in sensels at this level: the square root's slope turned round.
            let step = 2.0 * ((f32::from(was) - zero).max(1.0) * (layout.full_scale - zero)).sqrt()
                / 876.0;
            let allowed = if differences {
                1.5 * step + 1.5
            } else {
                0.5 * step + 0.6
            };
            let error = (is - f32::from(was)).abs();
            worst = worst.max(error / allowed);
            assert!(
                error <= allowed,
                "differences {differences}: sensel {i} was {was} and came back {is} (a code is {step} wide there)"
            );
        }
        eprintln!("differences {differences}: the worst error is {worst:.2} of what a code allows");
    }
}

#[test]
fn the_picture_is_each_sensel_where_the_sensor_has_it() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.picture_layout(30);
    layout.check().unwrap();
    let (sensels, btp2, picture) = packed(&gpu, &scene, &layout);
    assert_eq!(picture.len(), layout.movie_frame_bytes());
    let (w, h) = (SENSOR[0] as usize, SENSOR[1] as usize);
    let luma = codes(&picture[..2 * w * h]);
    let zero = layout.curve_zero.unwrap();
    let [lo, hi] = layout.luma_range;
    for (i, (&s, &c)) in sensels.iter().zip(&luma).enumerate() {
        let x = ((f32::from(s) - zero) / (layout.full_scale - zero))
            .clamp(0.0, 1.0)
            .sqrt();
        let code = (lo + x * (hi - lo)).round() as u16;
        assert_eq!(c >> 6, code, "sensel {i} ({}, {})", i % w, i / w);
    }
    // The chroma plane, a sample for each block, neutral: a grey picture.
    let chroma = codes(&picture[2 * w * h..]);
    assert_eq!(chroma.len(), w * h / 2);
    assert!(chroma.iter().all(|&c| c >> 6 == 512));

    // Back to the sensels, within a code's rounding.
    let back = Mosaic::new(&gpu, &layout)
        .unwrap()
        .sensels(&picture)
        .unwrap();
    for (i, (&was, &is)) in sensels.iter().zip(&back).enumerate() {
        let is = f32::from(is) / layout.develop_scale;
        let step = 2.0 * ((f32::from(was) - zero).max(1.0) * (layout.full_scale - zero)).sqrt()
            / (hi - lo);
        assert!(
            (is - f32::from(was)).abs() <= 0.5 * step + 0.6,
            "sensel {i} was {was} and came back {is}"
        );
    }

    // Each develop from the picture is the develop from the camera's frame, or from the four planes.
    let frame = synth::frame(0.0);
    for aligned in [false, true] {
        let size = Size::Half {
            highlights: false,
            aligned,
        };
        let developer = Developer::new(&gpu, &layout, size, Chroma::C422).unwrap();
        let mut got = Vec::new();
        developer.develop(&picture, &frame, &mut got).unwrap();
        let live = develop::btp2_half(&gpu, &layout, &btp2, &frame, aligned, Chroma::C422).unwrap();
        let (largest, mean) = apart(&codes(&got), &codes(&live));
        assert!(
            largest <= 3 && mean < 0.5,
            "half, aligned {aligned}: {largest} codes apart at worst, {mean} on average"
        );
    }
    let planes_layout = scene.layout(30, false);
    let (_, _, planes) = packed(&gpu, &scene, &planes_layout);
    for size in [
        Size::Full,
        Size::Half {
            highlights: true,
            aligned: true,
        },
        Size::Grey {
            colour: true,
            local: true,
            aligned: true,
        },
    ] {
        let develop = |layout: &MosaicLayout, input: &[u8]| {
            let developer = Developer::new(&gpu, layout, size, Chroma::C420).unwrap();
            let mut got = Vec::new();
            developer.develop(input, &frame, &mut got).unwrap();
            codes(&got)
        };
        let (largest, mean) = apart(
            &develop(&layout, &picture),
            &develop(&planes_layout, &planes),
        );
        eprintln!(
            "{size:?}: the picture and the planes {largest} codes apart at worst, {mean:.3} on average"
        );
        // The picture rounds red and blue on the luma plane's scale, the planes on the chroma plane's: a code's
        // difference, which RCD's choice of direction in this noisy scene can make a few more at an edge.
        let allowed = if size == Size::Full { 12 } else { 4 };
        assert!(
            largest <= allowed && mean < 0.5,
            "{size:?}: {largest} codes apart at worst, {mean} on average"
        );
    }
}

#[test]
fn the_half_size_kernel_is_the_arithmetic() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let (sensels, btp2, _) = packed(&gpu, &scene, &layout);
    let frame = synth::frame(0.0);
    let m = develop::to_output(&frame.matrix, frame.gain, 0.0);
    let half = layout.plane_size();
    for chroma in [Chroma::C420, Chroma::C422, Chroma::C444] {
        for aligned in [false, true] {
            let got = develop::btp2_half(&gpu, &layout, &btp2, &frame, aligned, chroma).unwrap();
            let (y, cb, cr) = planes(&got, half, chroma);
            let (ry, rcb, rcr) = half_reference(
                &sensels,
                SENSOR,
                (layout.black, layout.white),
                aligned,
                &m,
                chroma,
            );
            for (name, a, b) in [("luma", &y, &ry), ("Cb", &cb, &rcb), ("Cr", &cr, &rcr)] {
                let (largest, mean) = apart(a, b);
                assert!(
                    largest <= 1 && mean < 0.02,
                    "{chroma:?}, aligned {aligned}: {name} is {largest} codes from the arithmetic at worst, {mean} on average"
                );
            }
            // The picture has light and colour in it: the comparison is not of two empty frames.
            assert!(y.iter().max().unwrap() - y.iter().min().unwrap() > 300);
            assert!(cb.iter().max().unwrap() - cb.iter().min().unwrap() > 40);
        }
    }
}

#[test]
fn aligning_red_and_blue_changes_the_picture() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let (_, btp2, _) = packed(&gpu, &scene, &layout);
    let frame = synth::frame(0.0);
    let a = develop::btp2_half(&gpu, &layout, &btp2, &frame, false, Chroma::C444).unwrap();
    let b = develop::btp2_half(&gpu, &layout, &btp2, &frame, true, Chroma::C444).unwrap();
    assert_ne!(a, b, "the setting does nothing");
}

#[test]
fn the_half_size_from_the_mosaic_is_the_half_size_from_the_camera() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let frame = synth::frame(0.0);
    for differences in [false, true] {
        let layout = scene.layout(30, differences);
        let (_, btp2, mosaic) = packed(&gpu, &scene, &layout);
        for aligned in [false, true] {
            let size = Size::Half {
                highlights: false,
                aligned,
            };
            let developer = Developer::new(&gpu, &layout, size, Chroma::C422).unwrap();
            assert_eq!(developer.output, layout.plane_size());
            let mut got = Vec::new();
            developer.develop(&mosaic, &frame, &mut got).unwrap();
            let live =
                develop::btp2_half(&gpu, &layout, &btp2, &frame, aligned, Chroma::C422).unwrap();
            let (a, b) = (codes(&got), codes(&live));
            // Between them is only the mosaic's rounding to 10-bit codes: a code or two of the picture's.
            let (largest, mean) = apart(&a, &b);
            let allowed = if differences { 6 } else { 3 };
            assert!(
                largest <= allowed && mean < 0.5,
                "differences {differences}, aligned {aligned}: {largest} codes apart at worst, {mean} on average"
            );
        }
    }
}

#[test]
fn the_half_size_after_the_highlights_is_the_half_size_where_nothing_clips() {
    let Some(gpu) = open() else { return };
    let scene = Scene::smooth(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let (_, _, mosaic) = packed(&gpu, &scene, &layout);
    let frame = synth::frame(0.0);
    let half = layout.plane_size();
    for aligned in [false, true] {
        let mut pictures = Vec::new();
        for highlights in [false, true] {
            let size = Size::Half {
                highlights,
                aligned,
            };
            let developer = Developer::new(&gpu, &layout, size, Chroma::C444).unwrap();
            let mut got = Vec::new();
            developer.develop(&mosaic, &frame, &mut got).unwrap();
            pictures.push(planes(&got, half, Chroma::C444));
        }
        // Tonalité's ingest starts at the first red sensel, so the picture's outermost blocks reach past what it
        // read and are left out of the comparison.
        for (name, a, b) in [
            ("luma", &pictures[0].0, &pictures[1].0),
            ("Cb", &pictures[0].1, &pictures[1].1),
            ("Cr", &pictures[0].2, &pictures[1].2),
        ] {
            let (largest, mean) = apart(&inside(a, half, 2), &inside(b, half, 2));
            assert!(
                largest <= 1 && mean < 0.05,
                "aligned {aligned}: {name} is {largest} codes apart at worst, {mean} on average"
            );
        }
    }
}

#[test]
fn every_develop_covers_its_whole_picture() {
    let Some(gpu) = open() else { return };
    // Sizes that are not whole tiles: the last tile of each pass hangs over the edge.
    for sensor in [[328u32, 248u32], [264, 196]] {
        let scene = Scene::new(sensor[0], sensor[1]);
        let layout = scene.layout(30, false);
        let (_, _, mosaic) = packed(&gpu, &scene, &layout);
        let frame = synth::frame(0.0);
        for size in [
            Size::Full,
            Size::Half {
                highlights: true,
                aligned: true,
            },
            Size::Half {
                highlights: false,
                aligned: true,
            },
        ] {
            for chroma in [Chroma::C420, Chroma::C422, Chroma::C444] {
                // A new developer each time: its textures start at 0, which no pixel written can be.
                let developer = Developer::new(&gpu, &layout, size, chroma).unwrap();
                let mut got = Vec::new();
                developer.develop(&mosaic, &frame, &mut got).unwrap();
                let (y, cb, cr) = planes(&got, developer.output, chroma);
                assert!(
                    y.iter().all(|c| (64..=940).contains(c)),
                    "{sensor:?} {size:?} {chroma:?}: a luma sample was not written"
                );
                assert!(
                    cb.iter().chain(&cr).all(|c| (64..=960).contains(c)),
                    "{sensor:?} {size:?} {chroma:?}: a chroma sample was not written"
                );
            }
        }
    }
}

#[test]
fn the_full_size_of_one_colour_is_that_colour() {
    let Some(gpu) = open() else { return };
    let scene = Scene::flat(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let (_, _, mosaic) = packed(&gpu, &scene, &layout);
    let frame = synth::frame(0.0);
    let ycc = hlg_ycc(
        Scene::FLAT,
        &develop::to_output(&frame.matrix, frame.gain, 0.0),
    );
    let wanted = [luma_code(ycc[0]), chroma_code(ycc[1]), chroma_code(ycc[2])];
    for size in [
        Size::Full,
        Size::Half {
            highlights: true,
            aligned: true,
        },
        Size::Half {
            highlights: false,
            aligned: false,
        },
    ] {
        let developer = Developer::new(&gpu, &layout, size, Chroma::C420).unwrap();
        let mut got = Vec::new();
        developer.develop(&mosaic, &frame, &mut got).unwrap();
        let (y, cb, cr) = planes(&got, developer.output, Chroma::C420);
        for (name, plane, want) in [
            ("luma", &y, wanted[0]),
            ("Cb", &cb, wanted[1]),
            ("Cr", &cr, wanted[2]),
        ] {
            let worst = plane.iter().map(|c| c.abs_diff(want)).max().unwrap();
            assert!(
                worst <= 1,
                "{size:?}: {name} should be {want} everywhere and is {worst} codes from it somewhere"
            );
        }
    }
}

#[test]
fn the_full_size_agrees_with_the_half_size() {
    let Some(gpu) = open() else { return };
    let scene = Scene::smooth(SENSOR[0], SENSOR[1]);
    let layout = scene.layout(30, false);
    let (_, _, mosaic) = packed(&gpu, &scene, &layout);
    let frame = synth::frame(0.0);
    let develop = |size| {
        let developer = Developer::new(&gpu, &layout, size, Chroma::C444).unwrap();
        let mut got = Vec::new();
        developer.develop(&mosaic, &frame, &mut got).unwrap();
        (
            planes(&got, developer.output, Chroma::C444).0,
            developer.output,
        )
    };
    let (full, fs) = develop(Size::Full);
    let (half, hs) = develop(Size::Half {
        highlights: false,
        aligned: true,
    });
    assert_eq!(fs, [SENSOR[0] - 8, SENSOR[1] - 8]);
    // The full picture starts at sensel (4, 4): Tonalité's ingest from (1, 1), less RCD's border of three. So
    // block (i, j) of the half size is pixels (2i − 4, 2j − 4) to (2i − 3, 2j − 3) of the full.
    let (mut largest, mut sum, mut n) = (0f64, 0f64, 0u32);
    for j in 4..hs[1] - 4 {
        for i in 4..hs[0] - 4 {
            let mean = (0..4)
                .map(|k| {
                    f64::from(full[((2 * j - 4 + k / 2) * fs[0] + 2 * i - 4 + k % 2) as usize])
                })
                .sum::<f64>()
                / 4.0;
            let d = (mean - f64::from(half[(j * hs[0] + i) as usize])).abs();
            largest = largest.max(d);
            sum += d;
            n += 1;
        }
    }
    eprintln!(
        "full against half: {largest:.2} codes apart at worst, {:.3} on average",
        sum / f64::from(n)
    );
    assert!(largest <= 4.0 && sum / f64::from(n) < 1.0);
}

#[test]
fn a_frame_line_is_read_as_the_phone_writes_it() {
    let line = r#"{"gain":2.5,"matrix":[0.6,0.2,0.1,0.3,0.6,0.1,0,0.1,0.9],"t":0.033333}"#;
    let f: MosaicFrame = serde_json::from_str(line).unwrap();
    assert_eq!(f.gain, 2.5);
    assert_eq!(f.matrix[8], 0.9);
}

/// ProRes RAW's frames, developed from the sensor's own values (`SensorDeveloper`): one colour stays that colour on
/// every Bayer pattern, whichever corner red is in, at the decoder's levels.
#[test]
fn a_sensors_mosaic_of_one_colour_is_that_colour_on_every_pattern() {
    let Some(gpu) = open() else { return };
    let frame = synth::frame(0.0);
    let ycc = hlg_ycc(
        Scene::FLAT,
        &develop::to_output(&frame.matrix, frame.gain, 0.0),
    );
    let wanted = [luma_code(ycc[0]), chroma_code(ycc[1]), chroma_code(ycc[2])];
    let (black, white) = (256.0f32, 65520.0f32);
    let [w, h] = SENSOR;
    for pattern in 0..4u32 {
        // Red at site `pattern` of each 2 × 2 cell, blue on its diagonal (the decoder's §4.2).
        let red_at = [pattern % 2, pattern / 2];
        let sensels: Vec<u16> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let site = 2 * (y % 2) + x % 2;
                let c = if site == pattern {
                    0
                } else if site == 3 - pattern {
                    2
                } else {
                    1
                };
                (black + Scene::FLAT[c] * (white - black)).round() as u16
            })
            .collect();
        let developer = develop::SensorDeveloper::new(&gpu, SENSOR, red_at, Chroma::C420).unwrap();
        let mut got = Vec::new();
        developer
            .develop(&sensels, black, white, &frame, &mut got)
            .unwrap();
        let (y, cb, cr) = planes(&got, developer.output, Chroma::C420);
        for (name, plane, want) in [
            ("luma", &y, wanted[0]),
            ("Cb", &cb, wanted[1]),
            ("Cr", &cr, wanted[2]),
        ] {
            let worst = plane.iter().map(|c| c.abs_diff(want)).max().unwrap();
            assert!(
                worst <= 1,
                "pattern {pattern}: {name} should be {want} everywhere and is {worst} codes from it somewhere"
            );
        }
    }
}

/// `SensorDeveloper`'s frame as it was developed before the sensels went to the GPU as they come and the ingest
/// kept its textures: cropped and widened to 32 bits here, through `Ingest::demosaic_texture` with textures of its
/// own, then the HLG kernel, each step waited for.
fn sensor_reference(
    gpu: &Gpu,
    sensor: [u32; 2],
    red_at: [u32; 2],
    sensels: &[u16],
    (black, white): (f32, f32),
    frame: &MosaicFrame,
) -> Vec<u8> {
    use tonality_engine::ingest::{Ingest, MosaicTexture};
    use wgpu::TextureFormat as F;
    let [w, h] = [
        (sensor[0] - red_at[0]) / 2 * 2,
        (sensor[1] - red_at[1]) / 2 * 2,
    ];
    let size = [(w - 6) / 2 * 2, (h - 6) / 2 * 2];
    let cropped: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| u32::from(sensels[((y + red_at[1]) * sensor[0] + x + red_at[0]) as usize]))
        .collect();
    let mosaic = gpu::upload(gpu, w, h, F::R32Uint);
    gpu::fill(gpu, &mosaic, bytemuck::cast_slice(&cropped));
    let rgb = Ingest::new(gpu)
        .unwrap()
        .demosaic_texture(
            gpu,
            &MosaicTexture {
                texture: &mosaic,
                black: [black; 4],
                white,
                pattern: std::array::from_fn(|y| {
                    std::array::from_fn(|x| [[0, 1], [3, 2]][y % 2][x % 2])
                }),
                period: 2,
            },
            [1.0; 3],
            0.98,
        )
        .unwrap();
    let params = tonality_capture_shaders::OutputParams {
        in_size: [w, h],
        out_size: size,
        origin: [3; 2],
        _pad: [0; 2],
        to_output: develop::to_output(&frame.matrix, frame.gain, 0.0),
    };
    let luma = gpu::texture(gpu, size[0], size[1], F::R32Uint);
    let chroma = gpu::texture(gpu, size[0] / 2, size[1] / 2, F::Rg32Uint);
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    gpu::Kernels::new(gpu, &["hlg_p010"])
        .unwrap()
        .get("hlg_p010")
        .dispatch(
            gpu,
            &mut enc,
            &[bytemuck::bytes_of(&params)],
            &[&view(&rgb), &view(&luma), &view(&chroma)],
            [size[0] / 2, size[1] / 2],
        );
    let (read_luma, read_chroma) = (
        gpu::Readback::new(gpu, &luma),
        gpu::Readback::new(gpu, &chroma),
    );
    read_luma.copy(&mut enc, &luma);
    read_chroma.copy(&mut enc, &chroma);
    gpu.queue.submit([enc.finish()]);
    // A texel's low sixteen bits hold the code in their top ten.
    let code = |lo: u8, hi: u8| (u16::from_le_bytes([lo, hi]) >> 6).to_le_bytes();
    let (mut y, mut cb, mut cr) = (Vec::new(), Vec::new(), Vec::new());
    read_luma
        .rows(gpu, |row| {
            for texel in row.as_chunks::<4>().0 {
                y.extend(code(texel[0], texel[1]));
            }
        })
        .unwrap();
    read_chroma
        .rows(gpu, |row| {
            for texel in row.as_chunks::<8>().0 {
                cb.extend(code(texel[0], texel[1]));
                cr.extend(code(texel[4], texel[5]));
            }
        })
        .unwrap();
    [y, cb, cr].concat()
}

/// A mosaic no two of whose neighbours agree: a scene's slopes under noise, with a patch blown past white for the
/// highlights' reconstruction to fill. `seed` makes another frame of it.
fn rough_sensels(
    [w, h]: [u32; 2],
    red_at: [u32; 2],
    (black, white): (f32, f32),
    seed: u32,
) -> Vec<u16> {
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let mut n = (x.wrapping_mul(0x9E37_79B9) ^ y.wrapping_mul(0x85EB_CA6B))
                .wrapping_add(seed.wrapping_mul(0xC2B2_AE35));
            n ^= n >> 15;
            n = n.wrapping_mul(0x2C1B_3C6D);
            n ^= n >> 12;
            let noise = (n % 4096) as f32 / 4096.0 - 0.5;
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            // 0 red, 1 green, 2 blue at this site.
            let c = match ((x + red_at[0]) % 2, (y + red_at[1]) % 2) {
                (0, 0) => 0,
                (1, 1) => 2,
                _ => 1,
            };
            let level = [0.1 + 0.7 * u, 0.9 - 0.6 * v, 0.2 + 0.5 * u * v][c] + 0.05 * noise;
            let blown = (u - 0.6 - 0.1 * seed as f32).abs() < 0.12 && (v - 0.4).abs() < 0.15;
            let level = if blown { 1.2 + 0.2 * noise } else { level };
            (black + level * (white - black))
                .round()
                .clamp(0.0, 65535.0) as u16
        })
        .collect()
}

/// The develop of a sensor's frames gives the bytes it gave before it was made faster (`sensor_reference`), on every
/// Bayer pattern, on a sensor with a column and a row to spare, for frames in flight together and for one that
/// follows them through the same textures.
#[test]
fn a_sensors_frames_develop_to_the_same_bytes_as_before() {
    let Some(gpu) = open() else { return };
    let levels = (256.0f32, 65520.0f32);
    for sensor in [SENSOR, [SENSOR[0] + 1, SENSOR[1] + 1]] {
        for pattern in 0..4u32 {
            let red_at = [pattern % 2, pattern / 2];
            let developer =
                develop::SensorDeveloper::new(&gpu, sensor, red_at, Chroma::C420).unwrap();
            // Each frame its own gain, so that a frame read as another would show.
            let frames: Vec<(Vec<u16>, MosaicFrame)> = (0..3)
                .map(|i| {
                    let mut frame = synth::frame(f64::from(i));
                    frame.gain *= 1.0 + 0.25 * i as f32;
                    (rough_sensels(sensor, red_at, levels, i), frame)
                })
                .collect();
            let want: Vec<Vec<u8>> = frames
                .iter()
                .map(|(sensels, frame)| {
                    sensor_reference(&gpu, sensor, red_at, sensels, levels, frame)
                })
                .collect();
            let begin = |i: usize| {
                developer
                    .begin(&frames[i].0, levels.0, levels.1, &frames[i].1)
                    .unwrap()
            };
            let mut got = vec![Vec::new(); 3];
            let (first, second) = (begin(0), begin(1));
            developer.finish(first, &mut got[0]).unwrap();
            let third = begin(2);
            developer.finish(second, &mut got[1]).unwrap();
            developer.finish(third, &mut got[2]).unwrap();
            for i in 0..3 {
                assert_eq!(got[i].len(), developer.output_bytes());
                assert!(
                    got[i] == want[i],
                    "{sensor:?}, pattern {pattern}, frame {i}: {} bytes differ",
                    got[i].iter().zip(&want[i]).filter(|(a, b)| a != b).count()
                );
            }
            // Not a flat picture, and not three of the same.
            let (y, _, _) = planes(&got[0], developer.output, Chroma::C420);
            assert!(y.iter().max().unwrap() - y.iter().min().unwrap() > 200);
            assert!(got[0] != got[1] && got[1] != got[2]);
            // One at a time gives the same.
            let mut alone = Vec::new();
            developer
                .develop(&frames[1].0, levels.0, levels.1, &frames[1].1, &mut alone)
                .unwrap();
            assert!(alone == want[1], "{sensor:?}, pattern {pattern}: alone");
        }
    }
}
