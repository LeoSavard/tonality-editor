// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The grey map (`shaders/raw/grey.wgsl`) on this machine's GPU, on drawn frames: each sensel is its value times its
//! colour's correction; the corrections undo a colour cast on a grey subject and are left at 1 where nothing is grey;
//! local corrections take the mosaic's pattern off a patch of colour; and the combined picture is the grey's where
//! the subject is grey.

use tonality_capture::develop::{Chroma, Developer, Mosaic, Size};
use tonality_capture::gpu;
use tonality_capture::grey::{Corrections, Maps};
use tonality_capture::synth::{self, Scene};
use tonality_capture::take::{MosaicLayout, btp2_pack};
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

const SENSOR: [u32; 2] = [256, 192];

/// A BGGR sensel's colour: 0 blue, 1 and 2 the greens of the even and odd rows, 3 red.
fn colour(x: u32, y: u32) -> usize {
    (x % 2 + 2 * (y % 2)) as usize
}

/// A grey subject, in sensels, each colour multiplied by `cast` (blue, greens, red), as a white balance a little
/// off would leave it. Its light is `light(x, y)`: 1 is the sensor's white.
fn grey_subject(cast: [f32; 4], light: impl Fn(f32, f32) -> f32) -> Vec<u16> {
    let [w, h] = SENSOR;
    let (black, white) = (16.0, 4095.0);
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let s = black + (white - black) * light(x as f32, y as f32) * cast[colour(x, y)];
            out.push(s.round().clamp(0.0, white) as u16);
        }
    }
    out
}

/// Light that changes slowly across the frame.
fn smooth(x: f32, y: f32) -> f32 {
    let (u, v) = (x / SENSOR[0] as f32, y / SENSOR[1] as f32);
    0.12 + 0.40 * u + 0.15 * (6.3 * v).sin().abs()
}

/// One light in each tile of 16 × 16 blocks, from 0.1 to 0.7: a subject on which a block's sensels all see the same
/// light, so that the corrections are the cast's and nothing else's. (A subject that brightens across a block makes
/// its greens a little brighter than its blue, by a fraction of a percent, as a real subject's slopes do; they
/// cancel over a frame, but not on a drawn one that brightens one way only.)
fn tiled(x: f32, y: f32) -> f32 {
    let (tx, ty) = ((x / 32.0) as u32, (y / 32.0) as u32);
    0.1 + 0.6 * ((tx * 7 + ty * 13) % 11) as f32 / 10.0
}

/// The mosaic's planes for `sensels`, as the phone writes them.
fn mosaic(gpu: &Gpu, layout: &MosaicLayout, sensels: &[u16]) -> Vec<u8> {
    let btp2 = btp2_pack(sensels, SENSOR[0] as usize);
    Mosaic::new(gpu, layout).unwrap().pack(&btp2).unwrap()
}

fn layout(differences: bool) -> MosaicLayout {
    MosaicLayout::new(SENSOR, 16.0, 4095.0, 30, differences)
}

#[test]
fn the_grey_map_is_each_sensel_times_its_correction() {
    let Some(gpu) = open() else { return };
    let scene = Scene::new(SENSOR[0], SENSOR[1]);
    let sensels = scene.sensels(0);
    let gains = [1.08, 0.99, 1.01, 0.93];
    for differences in [false, true] {
        let l = layout(differences);
        let planes = mosaic(&gpu, &l, &sensels);
        let maps = Maps::new(&gpu, &l, gains, true, false).unwrap();
        let (grey, colour_map) = maps.maps(&planes).unwrap();
        assert_eq!(grey.len(), (SENSOR[0] * SENSOR[1]) as usize);
        let [pw, ph] = l.plane_size();
        assert_eq!(colour_map.len(), (3 * pw * ph) as usize);
        let zero = l.curve_zero.unwrap();
        let mut worst = 0f32;
        for (i, (&s, &g)) in sensels.iter().zip(&grey).enumerate() {
            let (x, y) = (i as u32 % SENSOR[0], i as u32 / SENSOR[0]);
            let gain = gains[colour(x, y)];
            let want = ((f32::from(s) - 16.0) / 4079.0 * gain).clamp(0.0, 1.0) * 65535.0;
            // What the mosaic may change a sensel by (as `the_mosaic_gives_its_sensels_back`), on the map's scale.
            let step =
                2.0 * ((f32::from(s) - zero).max(1.0) * (l.full_scale - zero)).sqrt() / 876.0;
            let sensels_off = if differences {
                1.5 * step + 1.5
            } else {
                0.5 * step + 0.6
            };
            let allowed = sensels_off / 4079.0 * gain * 65535.0 + 1.0;
            let error = (f32::from(g) - want).abs();
            if want < 65535.0 {
                worst = worst.max(error / allowed);
                assert!(
                    error <= allowed,
                    "differences {differences}: sensel ({x}, {y}) was {s}, should map to {want:.0} and maps to {g}"
                );
            } else {
                // Clipped: past white stays at white, whatever the mosaic did near it.
                assert!(
                    g as f32 >= 65535.0 - allowed,
                    "a clipped sensel maps to {g}"
                );
            }
        }
        eprintln!(
            "differences {differences}: the worst error is {worst:.2} of what the mosaic allows"
        );
    }
}

#[test]
fn the_corrections_undo_a_cast_on_a_grey_subject() {
    let Some(gpu) = open() else { return };
    let cast = [0.90, 1.0, 1.0, 1.08];
    let l = layout(false);
    let planes = mosaic(&gpu, &l, &grey_subject(cast, tiled));
    let maps = Maps::new(&gpu, &l, [1.0; 4], true, false).unwrap();
    let (sums, counts) = maps.stats(&planes).unwrap();
    assert_eq!(sums.len(), maps.tile_count());
    let c = Corrections::estimate(&sums, &counts, vec![0]);
    assert_eq!(c.tiles, 48);
    assert_eq!(
        c.tiles_used, 48,
        "every tile of a grey subject counts: {c:?}"
    );
    assert_eq!(c.blocks_used, 48 * 256, "{c:?}");
    eprintln!("corrections {:?} for a cast of {cast:?}", c.gains);
    for (k, (&g, &cast)) in c.gains.iter().zip(&cast).enumerate() {
        assert!(
            (g * cast - 1.0).abs() < 0.001,
            "colour {k}: the correction {g} should undo a cast of {cast}"
        );
    }

    // Corrected, the subject reads as one grey: no sensel stands out from its block's mean by its colour.
    let maps = Maps::new(&gpu, &l, c.gains, true, false).unwrap();
    let (grey, _) = maps.maps(&planes).unwrap();
    let uncorrected = Maps::new(&gpu, &l, [1.0; 4], true, false)
        .unwrap()
        .maps(&planes)
        .unwrap()
        .0;
    let pattern = |map: &[u16]| {
        // The mean, over the blocks, of red's and blue's difference from their greens, in proportion.
        let (w, mut total, mut n) = (SENSOR[0] as usize, 0f64, 0f64);
        for by in 0..SENSOR[1] as usize / 2 {
            for bx in 0..w / 2 {
                let at = |dx: usize, dy: usize| f64::from(map[(2 * by + dy) * w + 2 * bx + dx]);
                let g = 0.5 * (at(1, 0) + at(0, 1));
                total += (at(0, 0) / g - 1.0).abs() + (at(1, 1) / g - 1.0).abs();
                n += 2.0;
            }
        }
        total / n
    };
    let (before, after) = (pattern(&uncorrected), pattern(&grey));
    eprintln!(
        "red and blue differ from their greens by {before:.4} uncorrected, {after:.4} corrected"
    );
    assert!(before > 0.04 && after < 0.002, "{before} → {after}");
}

#[test]
fn nothing_is_corrected_where_nothing_is_grey() {
    let Some(gpu) = open() else { return };
    // The flat scene's blue is 0.57 of its green: no block of it looks grey.
    let scene = Scene::flat(SENSOR[0], SENSOR[1]);
    let l = layout(false);
    let planes = mosaic(&gpu, &l, &scene.sensels(0));
    let maps = Maps::new(&gpu, &l, [1.0; 4], true, false).unwrap();
    let (sums, counts) = maps.stats(&planes).unwrap();
    let c = Corrections::estimate(&sums, &counts, vec![0]);
    assert_eq!(c.tiles_used, 0);
    assert_eq!(c.gains, [1.0; 4]);
    assert!(c.note.contains("too few"), "{}", c.note);
}

#[test]
fn local_corrections_take_the_pattern_off_a_patch_of_colour() {
    let Some(gpu) = open() else { return };
    let scene = Scene::flat(SENSOR[0], SENSOR[1]);
    for differences in [false, true] {
        let l = layout(differences);
        let planes = mosaic(&gpu, &l, &scene.sensels(0));
        let spread = |local: bool| {
            let (grey, _) = Maps::new(&gpu, &l, [1.0; 4], true, local)
                .unwrap()
                .maps(&planes)
                .unwrap();
            (
                grey.iter().max().unwrap() - grey.iter().min().unwrap(),
                grey,
            )
        };
        let (global, _) = spread(false);
        let (local, grey) = spread(true);
        // Blue, green and red of the flat colour, and the mean of a block's four: the grey every sensel should read.
        let [r, g, b] = Scene::FLAT;
        let want = (b + 2.0 * g + r) / 4.0 * 65535.0;
        let mean = grey.iter().map(|&v| f64::from(v)).sum::<f64>() / grey.len() as f64;
        eprintln!(
            "differences {differences}: {global} codes apart without, {local} with; {mean:.0} for {want:.0}"
        );
        assert!(
            global > 10_000,
            "the flat colour shows the pattern without: {global}"
        );
        assert!(
            local <= 2,
            "with local corrections the patch is one grey, not {local} codes apart"
        );
        assert!(
            (mean - f64::from(want)).abs() < 0.003 * 65535.0,
            "{mean} for {want}"
        );
    }
}

/// Where the subject is grey and changes slowly, the combined picture is the grey map's. (At an edge finer than a
/// block it is not: there the half size's colour, which the combined picture borrows, is false, as any half size's
/// is.)
#[test]
fn the_combined_picture_is_the_grey_where_the_subject_is_grey() {
    let Some(gpu) = open() else { return };
    let l = layout(false);
    let planes = mosaic(&gpu, &l, &grey_subject([1.0; 4], smooth));
    let frame = synth::frame(0.0);
    let develop = |colour: bool| {
        let size = Size::Grey {
            colour,
            local: false,
            aligned: true,
        };
        let developer = Developer::new(&gpu, &l, size, Chroma::C444).unwrap();
        assert_eq!(developer.output, SENSOR);
        let mut out = Vec::new();
        developer.develop(&planes, &frame, &mut out).unwrap();
        out.as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect::<Vec<u16>>()
    };
    let (grey, combined) = (develop(false), develop(true));
    assert_eq!(grey.len(), combined.len());
    let n = (SENSOR[0] * SENSOR[1]) as usize;
    // Away from the frame's edge, where the colour's neighbours are the edge's own.
    let [w, h] = SENSOR;
    let inner = |plane: usize, p: &[u16]| -> Vec<u16> {
        let mut out = Vec::new();
        for y in 4..h - 4 {
            for x in 4..w - 4 {
                out.push(p[plane * n + (y * w + x) as usize]);
            }
        }
        out
    };
    for (plane, name) in [(0, "luma"), (1, "Cb"), (2, "Cr")] {
        let (a, b) = (inner(plane, &grey), inner(plane, &combined));
        let worst = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
        let mean = a
            .iter()
            .zip(&b)
            .map(|(x, y)| f64::from(x.abs_diff(*y)))
            .sum::<f64>()
            / a.len() as f64;
        eprintln!("{name}: {worst} codes apart at worst, {mean:.3} on average");
        assert!(
            worst <= 3 && mean < 0.5,
            "{name}: {worst} codes apart at worst, {mean} on average"
        );
    }
    // The picture is not empty.
    let luma = inner(0, &grey);
    assert!(luma.iter().max().unwrap() - luma.iter().min().unwrap() > 200);
}

#[test]
fn the_corrections_are_read_as_the_phone_writes_them() {
    let text = r#"{
      "gains" : [1.031, 0.9998, 1.0002, 0.982],
      "order" : "blue, the green of the even rows, the green of the odd rows, red",
      "frames" : [0, 60, 120],
      "tiles" : 12540,
      "tilesUsed" : 4750,
      "blocksUsed" : 600000,
      "spread" : [[1.02, 1.04], [0.999, 1.0], [1.0, 1.001], [0.97, 0.99]],
      "note" : "estimated"
    }"#;
    let c: Corrections = serde_json::from_str(text).unwrap();
    assert_eq!(c.gains, [1.031, 0.9998, 1.0002, 0.982]);
    assert_eq!(
        (c.tiles, c.tiles_used, c.blocks_used),
        (12540, 4750, 600000)
    );
    let back: Corrections = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
    assert_eq!(back, c);
    // The fields written by hand alone are enough.
    let c: Corrections = serde_json::from_str(r#"{ "gains": [1, 1, 1, 1] }"#).unwrap();
    assert_eq!(c.gains, [1.0; 4]);
}
