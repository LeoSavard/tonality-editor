// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Several of a sensor's frames of one exposure into one, still a mosaic (docs/research/multi-frame-and-denoise.md,
//! "A burst on the mosaic"): one frame's noise over the square root of their number where nothing moved, and the
//! sharpest frame alone where something did. It works on the sensor's own values, before any demosaic, white
//! balance or tone curve, so the merged frame is developed exactly as a single frame is, and frames merged this way
//! blend with each other as single frames do: what a panorama's directions are made of.
//!
//! The same merge as Tonalité for iPhone's (tonalite-ios, `Packages/TonaliteKit/Sources/Still/BurstMerge.swift`: the
//! same steps and constants), so that a package whose bursts were kept (`package`) can be merged again here.
//! Written from the papers, nothing ported from anyone else:
//!
//! - Hasinoff, Sharlet, Geiss, Adams, Barron, Kainz, Chen and Levoy, "Burst photography for high dynamic range and
//!   low-light imaging on mobile cameras", SIGGRAPH Asia 2016 (HDR+), §4: the sharpest frame is the reference; each
//!   other frame is aligned to it tile by tile, coarse to fine, on a grey picture of half the mosaic's size (each
//!   2 × 2 block's mean), so that a tile moves by whole blocks and every sensel stays on its own colour. As read
//!   with Monod, Delon and Veit, "An analysis and implementation of the HDR+ burst denoising method", IPOL 2021,
//!   which gives the pyramid's sizes (factors 2, 4, 4; tiles of 16, 16, 16 and 8; a search of ±1 on the finest level
//!   by absolute differences, ±4 by squares on the others) and the raised-cosine window that joins half-overlapped
//!   tiles.
//! - Wronski, Garcia-Dorado, Ernst, Kelly, Krainin, Liang, Levoy and Milanfar, "Handheld multi-frame
//!   super-resolution", SIGGRAPH 2019, §5.2: the merge itself, in place of HDR+'s Wiener filter. How much a frame
//!   counts at a place is its local difference from the reference (a 3 × 3 mean) against what the sensor's noise
//!   alone would give: 1 where they agree, 0 where they do not, the least of the 5 × 5 around.
//! - The noise: a sensel's variance is a · x + b at level x above black, as DNG's NoiseProfile writes it. When the
//!   frames state none it is measured from the burst: the lower quartile of the differences between the reference
//!   and each aligned frame, by brightness (what moved or was misaligned is in the upper part).
//!
//! A frame is moved by whole 2 × 2 blocks only, never resampled: an edge that falls between is left to the
//! reference, and stays as sharp as one frame has it.

// Pictures read best with their subscripts.
#![allow(clippy::needless_range_loop)]

use rayon::prelude::*;

/// The sensor's noise: a sensel's variance is `a` · x + `b`, x its level above black, in the sensor's levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noise {
    pub a: f64,
    pub b: f64,
}

/// A burst merged.
#[derive(Clone, Debug)]
pub struct Merged {
    pub width: usize,
    pub height: usize,
    /// The merged mosaic, `levels` times the sensor's levels: the bits under the sensor's own are what the merge
    /// adds. Its black and white are the frames' times `levels`.
    pub data: Vec<u16>,
    pub levels: f32,
    /// The frame the others were brought to.
    pub reference: usize,
    /// The frames' worth of light held, on average over the picture: the count of frames where nothing moved.
    pub effective: f64,
    pub noise: Noise,
    /// Where each frame's picture is against the reference's, sensels across and down (its tiles' middle move).
    pub moved: Vec<(i32, i32)>,
    /// The share of each frame that was merged (1 for the reference).
    pub merged: Vec<f64>,
}

/// How many times the sensor's levels a merge of frames whose white is `white` is written at: 16 for a sensor of
/// 12 bits (as the phone writes it), fewer where 16 bits would not hold that.
pub fn levels(white: f32) -> f32 {
    (65535.0 / white.max(1.0)).floor().clamp(1.0, 16.0)
}

/// A picture of one value a pixel.
struct Plane {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

/// Each tile's move, for tiles of `tile` pixels at `xs` × `ys`.
struct Grid {
    xs: Vec<usize>,
    ys: Vec<usize>,
    tile: usize,
    dx: Vec<i32>,
    dy: Vec<i32>,
}

fn clamp(v: isize, n: usize) -> usize {
    v.clamp(0, n as isize - 1) as usize
}

/// Each 2 × 2 block's mean above black, and whether any of its sensels is at white.
fn grey(s: &[u16], width: usize, height: usize, black: f32, clip: f32) -> (Plane, Vec<u8>) {
    let (gw, gh) = (width / 2, height / 2);
    let mut v = vec![0f32; gw * gh];
    let mut flags = vec![0u8; gw * gh];
    v.par_chunks_mut(gw)
        .zip(flags.par_chunks_mut(gw))
        .enumerate()
        .for_each(|(y, (o, f))| {
            let (r0, r1) = (2 * y * width, (2 * y + 1) * width);
            for x in 0..gw {
                let (a, b, c, d) = (
                    s[r0 + 2 * x],
                    s[r0 + 2 * x + 1],
                    s[r1 + 2 * x],
                    s[r1 + 2 * x + 1],
                );
                o[x] = (a as u32 + b as u32 + c as u32 + d as u32) as f32 * 0.25 - black;
                f[x] = (a.max(b).max(c.max(d)) as f32 >= clip) as u8;
            }
        });
    (Plane { w: gw, h: gh, v }, flags)
}

/// Each `f` × `f` block's mean.
fn reduced(p: &Plane, f: usize) -> Plane {
    let (w, h) = (p.w / f, p.h / f);
    if w == 0 || h == 0 {
        return Plane {
            w: 0,
            h: 0,
            v: vec![],
        };
    }
    let k = 1.0 / (f * f) as f32;
    let mut v = vec![0f32; w * h];
    v.par_chunks_mut(w).enumerate().for_each(|(y, o)| {
        for (x, o) in o.iter_mut().enumerate() {
            let mut sum = 0.0;
            for dy in 0..f {
                let row = (y * f + dy) * p.w + x * f;
                sum += p.v[row..row + f].iter().sum::<f32>();
            }
            *o = sum * k;
        }
    });
    Plane { w, h, v }
}

/// How sharp a grey picture is: its neighbours' differences, summed over every other pixel.
fn sharpness(p: &Plane) -> f64 {
    let mut sum = 0.0;
    for y in (0..p.h.saturating_sub(1)).step_by(2) {
        for x in (0..p.w.saturating_sub(1)).step_by(2) {
            let i = y * p.w + x;
            sum += ((p.v[i + 1] - p.v[i]).abs() + (p.v[i + p.w] - p.v[i]).abs()) as f64;
        }
    }
    sum
}

/// A grey picture's light: its mean above black, over every fourth pixel each way.
fn light(p: &Plane) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for y in (0..p.h).step_by(4) {
        for x in (0..p.w).step_by(4) {
            sum += p.v[y * p.w + x].max(0.0) as f64;
            n += 1.0;
        }
    }
    if n > 0.0 { sum / n } else { 0.0 }
}

/// Where tiles of `tile` begin along a side of `size`, `step` apart, the last one ending at the side's end.
fn origins(size: usize, tile: usize, step: usize) -> Vec<usize> {
    if size <= tile {
        return vec![0];
    }
    let mut out: Vec<usize> = (0..=size - tile).step_by(step).collect();
    if out.last() != Some(&(size - tile)) {
        out.push(size - tile);
    }
    out
}

/// How much the reference's tile at (x0, y0) differs from the other picture's moved by (dx, dy): absolute
/// differences or their squares, summed; given up once past `stop`. Past an edge, the edge's pixel.
#[allow(clippy::too_many_arguments)]
fn cost(
    r: &Plane,
    a: &Plane,
    (x0, y0): (usize, usize),
    (tw, th): (usize, usize),
    (dx, dy): (i32, i32),
    squared: bool,
    stop: f32,
) -> f32 {
    let (w, h) = (r.w, r.h);
    let (ax0, ay0) = (x0 as isize + dx as isize, y0 as isize + dy as isize);
    let inside = ax0 >= 0 && ay0 >= 0 && ax0 as usize + tw <= w && ay0 as usize + th <= h;
    let mut sum = 0f32;
    for y in 0..th {
        let rr = (y0 + y) * w + x0;
        if inside {
            let ar = (ay0 as usize + y) * w + ax0 as usize;
            let pairs = r.v[rr..rr + tw].iter().zip(&a.v[ar..ar + tw]);
            if squared {
                sum += pairs.map(|(p, q)| (p - q) * (p - q)).sum::<f32>();
            } else {
                sum += pairs.map(|(p, q)| (p - q).abs()).sum::<f32>();
            }
        } else {
            let ay = clamp(ay0 + y as isize, h) * w;
            for x in 0..tw {
                let d = r.v[rr + x] - a.v[ay + clamp(ax0 + x as isize, w)];
                sum += if squared { d * d } else { d.abs() };
            }
        }
        if sum > stop {
            return sum;
        }
    }
    sum
}

/// The tile of `origins` (of size `tile`) whose middle is nearest `at`.
fn nearest(origins: &[usize], tile: usize, at: f64) -> usize {
    let (mut best, mut least) = (0, f64::INFINITY);
    for (i, &o) in origins.iter().enumerate() {
        let d = (o as f64 + tile as f64 / 2.0 - at).abs();
        if d < least {
            (best, least) = (i, d);
        }
    }
    best
}

/// Each tile of `reference` placed in `alt`: from the best of three coarser tiles' moves (the one over it and its
/// nearest neighbours across and down), then every move within `search` of it. A move is taken only when it is
/// better than noise alone could make it: a tile of n pixels of noise differs from the same tile elsewhere by a
/// sum whose deviation is about 0.75 / √n of itself (absolute differences) or √(2 / n) (squares), and the least
/// of many such sums is well under their mean. Taken freely, each tile of a plain wall went where its noise was
/// most like the reference's, and eight frames merged held a quarter less than eight frames' light.
fn align(
    reference: &Plane,
    alt: &Plane,
    tile: usize,
    step: usize,
    search: i32,
    squared: bool,
    coarse: Option<(&Grid, usize)>,
) -> Grid {
    let (xs, ys) = (
        origins(reference.w, tile, step),
        origins(reference.h, tile, step),
    );
    let size = (tile.min(reference.w), tile.min(reference.h));
    let pixels = ((size.0 * size.1) as f32).sqrt();
    // Three deviations of the difference of two such sums.
    let needs = 1.0 - (if squared { 6.0 } else { 3.2 } / pixels).min(0.5);
    let needs_first = 1.0 - (3.2 / pixels).min(0.5);
    let rows: Vec<Vec<(i32, i32)>> = ys
        .par_iter()
        .map(|&y0| {
            xs.iter()
                .map(|&x0| {
                    let mut start = (0i32, 0i32);
                    if let Some((c, factor)) = coarse {
                        let fx = (x0 as f64 + size.0 as f64 / 2.0) / factor as f64;
                        let fy = (y0 as f64 + size.1 as f64 / 2.0) / factor as f64;
                        let (ci, cj) = (nearest(&c.xs, c.tile, fx), nearest(&c.ys, c.tile, fy));
                        let (nx, ny) = (c.xs.len(), c.ys.len());
                        let side = |f: f64, o: usize| -> isize {
                            if f >= o as f64 + c.tile as f64 / 2.0 {
                                1
                            } else {
                                -1
                            }
                        };
                        let near = [
                            (ci, cj),
                            (clamp(ci as isize + side(fx, c.xs[ci]), nx), cj),
                            (ci, clamp(cj as isize + side(fy, c.ys[cj]), ny)),
                        ];
                        // The tile's own coarser tile, unless a neighbour's move is clearly better.
                        let mut least = f32::INFINITY;
                        for (n, &(u, v)) in near.iter().enumerate() {
                            let m = (
                                c.dx[v * nx + u] * factor as i32,
                                c.dy[v * nx + u] * factor as i32,
                            );
                            if n > 0 && m == start {
                                continue;
                            }
                            let value = cost(reference, alt, (x0, y0), size, m, false, least);
                            if n == 0 {
                                (least, start) = (value * needs_first, m);
                            } else if value < least {
                                (least, start) = (value, m);
                            }
                        }
                    }
                    let mut best = start;
                    let mut least = cost(
                        reference,
                        alt,
                        (x0, y0),
                        size,
                        start,
                        squared,
                        f32::INFINITY,
                    ) * needs;
                    for v in -search..=search {
                        for u in -search..=search {
                            if u == 0 && v == 0 {
                                continue;
                            }
                            let m = (start.0 + u, start.1 + v);
                            let value = cost(reference, alt, (x0, y0), size, m, squared, least);
                            if value < least {
                                (least, best) = (value, m);
                            }
                        }
                    }
                    best
                })
                .collect()
        })
        .collect();
    let (dx, dy) = rows.into_iter().flatten().unzip();
    Grid {
        xs,
        ys,
        tile,
        dx,
        dy,
    }
}

/// The sensor's noise from the frames themselves: at each brightness, the lower quartile of the differences
/// between the reference's grey picture and each aligned frame's (a quarter of a normal value's size is under
/// 0.3186 of its deviation); a grey pixel's difference has half a sensel's variance; a line through the
/// brightnesses, neither part under nothing.
fn estimate(reference: &Plane, others: &[(&Plane, &Grid, f32)], range: f32) -> Noise {
    const BINS: usize = 24;
    const CELLS: usize = 1024;
    let mut histogram = vec![0usize; BINS * CELLS];
    let mut total = [0usize; BINS];
    let mut lit = [0f64; BINS];
    let (w, h) = (reference.w, reference.h);
    for &(alt, grid, gain) in others {
        let (tw, th) = (grid.tile.min(w), grid.tile.min(h));
        // Every other tile each way: each place once.
        for j in (0..grid.ys.len()).step_by(2) {
            for i in (0..grid.xs.len()).step_by(2) {
                let k = j * grid.xs.len() + i;
                let (dx, dy) = (grid.dx[k] as isize, grid.dy[k] as isize);
                for y in (0..th).step_by(2) {
                    let gy = grid.ys[j] + y;
                    let ay = clamp(gy as isize + dy, h);
                    for x in (0..tw).step_by(2) {
                        let gx = grid.xs[i] + x;
                        let ax = clamp(gx as isize + dx, w);
                        let (r, a) = (reference.v[gy * w + gx], gain * alt.v[ay * w + ax]);
                        let m = ((r + a) / 2.0).max(0.0);
                        let bin =
                            (((m / range.max(1.0)).sqrt() * BINS as f32) as usize).min(BINS - 1);
                        histogram[bin * CELLS + (((r - a).abs() * 8.0) as usize).min(CELLS - 1)] +=
                            1;
                        total[bin] += 1;
                        lit[bin] += m as f64;
                    }
                }
            }
        }
    }
    // Each brightness: its level, its variance, and how much it counts.
    let mut points: Vec<(f64, f64, f64)> = vec![];
    for bin in 0..BINS {
        if total[bin] < 400 {
            continue;
        }
        let x = lit[bin] / total[bin] as f64;
        if x >= 0.85 * range as f64 {
            continue;
        }
        let (mut left, mut cell) = (total[bin] / 4, 0);
        while cell < CELLS - 1 && histogram[bin * CELLS + cell] <= left {
            left -= histogram[bin * CELLS + cell];
            cell += 1;
        }
        let within = left as f64 / histogram[bin * CELLS + cell].max(1) as f64;
        let deviation = (cell as f64 + within) / 8.0 / 0.31864;
        let variance = 2.0 * deviation * deviation;
        points.push((
            x,
            variance,
            total[bin] as f64 / (variance * variance + 1e-6),
        ));
    }
    let floor = 0.1;
    if points.is_empty() {
        return Noise { a: 0.0, b: floor };
    }
    let sum = |f: &dyn Fn(&(f64, f64, f64)) -> f64| -> f64 { points.iter().map(f).sum() };
    let (sw, sx, sxx) = (
        sum(&|p| p.2),
        sum(&|p| p.2 * p.0),
        sum(&|p| p.2 * p.0 * p.0),
    );
    let (sv, sxv) = (sum(&|p| p.2 * p.1), sum(&|p| p.2 * p.0 * p.1));
    let det = sxx * sw - sx * sx;
    let (mut a, mut b) = (0.0, sv / sw);
    if points.len() >= 2 && det > 1e-9 * sxx * sw {
        a = (sxv * sw - sx * sv) / det;
        b = (sxx * sv - sx * sxv) / det;
    }
    if a < 0.0 {
        (a, b) = (0.0, sv / sw);
    }
    if b < floor {
        b = floor;
        a = if sxx > 0.0 {
            ((sxv - b * sx) / sxx).max(0.0)
        } else {
            0.0
        };
    }
    Noise { a, b }
}

/// One row of tiles merged: what it adds to the sensel rows it covers.
struct Strip {
    num: Vec<f32>,
    den: Vec<f32>,
    held: f64,
    weighed: f64,
    share: Vec<f64>,
}

/// Merges `frames` (each `width` × `height` sensels of one exposure, a Bayer mosaic of whole 2 × 2 blocks; `black`
/// and `white` the sensor's levels). `reference`: the frame to keep where the others disagree; `None`, the
/// sharpest. `known`: the sensor's noise, when it is known; `None`, measured from the frames.
pub fn merge(
    frames: &[&[u16]],
    width: usize,
    height: usize,
    black: f32,
    white: f32,
    reference: Option<usize>,
    known: Option<Noise>,
) -> Result<Merged, String> {
    if frames.is_empty() {
        return Err("a burst needs a frame".into());
    }
    if width < 2 || height < 2 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(format!(
            "{width} × {height} is not a mosaic of whole 2 × 2 blocks"
        ));
    }
    if frames.iter().any(|f| f.len() != width * height) {
        return Err(format!("a burst's frames are all {width} × {height}"));
    }
    let count = frames.len();
    let levels = levels(white);
    if count == 1 {
        return Ok(Merged {
            width,
            height,
            data: frames[0]
                .iter()
                .map(|&v| (v as f32 * levels).min(65535.0) as u16)
                .collect(),
            levels,
            reference: 0,
            effective: 1.0,
            noise: known.unwrap_or(Noise { a: 0.0, b: 0.1 }),
            moved: vec![(0, 0)],
            merged: vec![1.0],
        });
    }
    let clip = white - (2f32).max((white - black) * 0.01);
    let greys: Vec<(Plane, Vec<u8>)> = frames
        .iter()
        .map(|f| grey(f, width, height, black, clip))
        .collect();
    let reference = match reference {
        Some(r) => r.min(count - 1),
        None => (0..count)
            .max_by(|&a, &b| sharpness(&greys[a].0).total_cmp(&sharpness(&greys[b].0)))
            .unwrap(),
    };
    let (gw, gh) = (width / 2, height / 2);

    // Each other frame's tiles, placed against the reference: coarse to fine.
    let pyramid = |g: &Plane| -> Vec<Plane> {
        let mut out: Vec<Plane> = vec![];
        for f in [2, 4, 4] {
            let next = reduced(out.last().unwrap_or(g), f);
            if next.w.min(next.h) < 8 {
                break;
            }
            out.push(next);
        }
        out
    };
    fn level<'a>(own: &'a Plane, above: &'a [Plane], l: usize) -> &'a Plane {
        if l == 0 { own } else { &above[l - 1] }
    }
    let ref_above = pyramid(&greys[reference].0);
    let ref_light = light(&greys[reference].0);
    let others: Vec<usize> = (0..count).filter(|&z| z != reference).collect();
    let mut grids: Vec<Option<Grid>> = (0..count).map(|_| None).collect();
    let mut gains = vec![1f32; count];
    for &z in &others {
        let alt_above = pyramid(&greys[z].0);
        let mut coarse: Option<(Grid, usize)> = None;
        for l in (0..=ref_above.len()).rev() {
            let (tile, step, search, squared) = match l {
                0 => (16, 8, 1, false),
                3 => (8, 8, 4, true),
                _ => (16, 16, 4, true),
            };
            let grid = align(
                level(&greys[reference].0, &ref_above, l),
                level(&greys[z].0, &alt_above, l),
                tile,
                step,
                search,
                squared,
                coarse.as_ref().map(|(g, f)| (g, *f)),
            );
            coarse = Some((grid, if l == 1 { 2 } else { 4 }));
        }
        grids[z] = coarse.map(|(g, _)| g);
        // A frame a little brighter or darker overall (a lamp's flicker) is brought to the reference's light.
        let own = light(&greys[z].0);
        gains[z] = if own > 1e-3 && ref_light > 1e-3 {
            (ref_light / own).clamp(0.8, 1.25) as f32
        } else {
            1.0
        };
    }
    let noise = known.unwrap_or_else(|| {
        let seen: Vec<(&Plane, &Grid, f32)> = others
            .iter()
            .map(|&z| (&greys[z].0, grids[z].as_ref().unwrap(), gains[z]))
            .collect();
        estimate(&greys[reference].0, &seen, white - black)
    });

    // The merge, tile by tile: half-overlapped, joined by a raised-cosine window.
    let first = grids[others[0]].as_ref().unwrap();
    let (xs, ys) = (&first.xs, &first.ys);
    let (tw, th) = (16.min(gw), 16.min(gh));
    let window = |n: usize| -> Vec<f32> {
        (0..n)
            .map(|k| {
                (0.5 - 0.5 * (2.0 * std::f64::consts::PI * (k as f64 + 0.5) / n as f64).cos())
                    as f32
            })
            .collect()
    };
    let (win_x, win_y) = (window(2 * tw), window(2 * th));
    let (a, b) = (noise.a as f32, noise.b.max(1e-4) as f32);
    let ref_s = frames[reference];
    let ref_flags = &greys[reference].1;
    let row = |j: usize| -> Strip {
        let gy0 = ys[j];
        let (dw, dh, mw, mh) = (tw + 6, th + 6, tw + 4, th + 4);
        // The reference around the tile, each of the block's four sensels on its own, and the noise of a 3 × 3
        // mean of differences there: twice a sensel's variance over 9.
        let mut ref_v = vec![0f32; 4 * dw * dh];
        let mut variance = vec![0f32; 4 * mw * mh];
        let mut diff = vec![0f32; 4 * dw * dh];
        let mut raw = vec![0f32; mw * mh];
        let mut rows = vec![0f32; tw * mh];
        let mut sum_v = vec![0f32; 4 * tw * th];
        let mut sum_w = vec![0f32; 4 * tw * th];
        let mut strip = Strip {
            num: vec![0.0; 2 * th * width],
            den: vec![0.0; 2 * th * width],
            held: 0.0,
            weighed: 0.0,
            share: vec![0.0; count],
        };
        for (xi, &gx0) in xs.iter().enumerate() {
            sum_v.fill(0.0);
            sum_w.fill(0.0);
            for yy in 0..dh {
                let gy = clamp(gy0 as isize - 3 + yy as isize, gh);
                for xx in 0..dw {
                    let gx = clamp(gx0 as isize - 3 + xx as isize, gw);
                    let (at, o) = (2 * gy * width + 2 * gx, 4 * (yy * dw + xx));
                    ref_v[o] = ref_s[at] as f32 - black;
                    ref_v[o + 1] = ref_s[at + 1] as f32 - black;
                    ref_v[o + 2] = ref_s[at + width] as f32 - black;
                    ref_v[o + 3] = ref_s[at + width + 1] as f32 - black;
                }
            }
            for yy in 0..mh {
                for xx in 0..mw {
                    for k in 0..4 {
                        let mut m = 0.0;
                        for v in 0..3 {
                            for u in 0..3 {
                                m += ref_v[4 * ((yy + v) * dw + xx + u) + k];
                            }
                        }
                        variance[4 * (yy * mw + xx) + k] = (a * (m / 9.0).max(0.0) + b) * 2.0 / 9.0;
                    }
                }
            }
            for &z in &others {
                let grid = grids[z].as_ref().unwrap();
                let i = j * xs.len() + xi;
                let (dx, dy) = (grid.dx[i] as isize, grid.dy[i] as isize);
                let gain = gains[z];
                let (alt_s, alt_flags) = (frames[z], &greys[z].1);
                // The difference from the reference around the tile, each colour's own.
                for yy in 0..dh {
                    let gy = clamp(gy0 as isize - 3 + yy as isize, gh);
                    let ay = clamp(gy0 as isize - 3 + yy as isize + dy, gh);
                    for xx in 0..dw {
                        let gx = clamp(gx0 as isize - 3 + xx as isize, gw);
                        let ax = clamp(gx0 as isize - 3 + xx as isize + dx, gw);
                        let (at, o) = (2 * ay * width + 2 * ax, 4 * (yy * dw + xx));
                        // Without end where only one of the two clipped.
                        if ref_flags[gy * gw + gx] != alt_flags[ay * gw + ax] {
                            diff[o..o + 4].fill(f32::INFINITY);
                        } else {
                            diff[o] = ref_v[o] - gain * (alt_s[at] as f32 - black);
                            diff[o + 1] = ref_v[o + 1] - gain * (alt_s[at + 1] as f32 - black);
                            diff[o + 2] = ref_v[o + 2] - gain * (alt_s[at + width] as f32 - black);
                            diff[o + 3] =
                                ref_v[o + 3] - gain * (alt_s[at + width + 1] as f32 - black);
                        }
                    }
                }
                // Their 3 × 3 means against the noise's: how much the frame counts at each place. The four
                // colours together (their mean: what is brighter or darker) and each alone (what changed colour).
                for yy in 0..mh {
                    for xx in 0..mw {
                        let (mut all, mut all_variance, mut most) = (0f32, 0f32, 0f32);
                        for k in 0..4 {
                            let mut d = 0.0;
                            for v in 0..3 {
                                for u in 0..3 {
                                    d += diff[4 * ((yy + v) * dw + xx + u) + k];
                                }
                            }
                            d /= 9.0;
                            let own = variance[4 * (yy * mw + xx) + k];
                            most = most.max(d * d / (5.0 * own));
                            all += d;
                            all_variance += own;
                        }
                        most = most.max(all * all / (4.0 * all_variance));
                        raw[yy * mw + xx] = if most.is_finite() {
                            (12.0 * (-most).exp() - 0.12).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                    }
                }
                // The least of the 5 × 5 around: across, then down.
                for yy in 0..mh {
                    for x in 0..tw {
                        rows[yy * tw + x] = raw[yy * mw + x..yy * mw + x + 5]
                            .iter()
                            .fold(f32::INFINITY, |m, &v| m.min(v));
                    }
                }
                let mut counted = 0f32;
                for y in 0..th {
                    let sy = clamp(gy0 as isize + y as isize + dy, gh);
                    for x in 0..tw {
                        let r = (0..5).fold(f32::INFINITY, |m, v| m.min(rows[(y + v) * tw + x]));
                        if r <= 0.0 {
                            continue;
                        }
                        counted += r;
                        let sx = clamp(gx0 as isize + x as isize + dx, gw);
                        for k in 0..4 {
                            let value = alt_s[(2 * sy + k / 2) * width + 2 * sx + k % 2] as f32;
                            let o = (2 * y + k / 2) * 2 * tw + 2 * x + k % 2;
                            sum_v[o] += r * (black + gain * (value - black));
                            sum_w[o] += r;
                        }
                    }
                }
                strip.share[z] += counted as f64 / (tw * th) as f64;
            }
            for y in 0..2 * th {
                let from = (2 * gy0 + y) * width + 2 * gx0;
                let to = y * width + 2 * gx0;
                for x in 0..2 * tw {
                    let o = y * 2 * tw + x;
                    let value = (ref_s[from + x] as f32 + sum_v[o]) / (1.0 + sum_w[o]);
                    let w = win_y[y] * win_x[x];
                    strip.num[to + x] += w * value;
                    strip.den[to + x] += w;
                    strip.held += (w * (1.0 + sum_w[o])) as f64;
                    strip.weighed += w as f64;
                }
            }
        }
        strip
    };
    let mut num = vec![0f32; width * height];
    let mut den = vec![0f32; width * height];
    let (mut held, mut weighed) = (0.0, 0.0);
    let mut share = vec![0f64; count];
    // A few rows of tiles at a time: each row's strip is two tiles tall, and they overlap by half.
    let js: Vec<usize> = (0..ys.len()).collect();
    for batch in js.chunks(32) {
        let strips: Vec<Strip> = batch.par_iter().map(|&j| row(j)).collect();
        for (&j, s) in batch.iter().zip(strips) {
            let at = 2 * ys[j] * width;
            for (o, v) in num[at..at + s.num.len()].iter_mut().zip(&s.num) {
                *o += v;
            }
            for (o, v) in den[at..at + s.den.len()].iter_mut().zip(&s.den) {
                *o += v;
            }
            held += s.held;
            weighed += s.weighed;
            for (o, v) in share.iter_mut().zip(&s.share) {
                *o += v;
            }
        }
    }
    let data: Vec<u16> = (0..width * height)
        .into_par_iter()
        .map(|i| {
            let value = if den[i] > 1e-6 {
                num[i] / den[i]
            } else {
                ref_s[i] as f32
            };
            (value * levels + 0.5).clamp(0.0, 65535.0) as u16
        })
        .collect();
    let tiles = (xs.len() * ys.len()) as f64;
    let mut moved = vec![(0, 0); count];
    let mut merged = vec![1.0; count];
    for &z in &others {
        let g = grids[z].as_ref().unwrap();
        let middle = |v: &[i32]| -> i32 {
            let mut s = v.to_vec();
            s.sort_unstable();
            2 * s[s.len() / 2]
        };
        moved[z] = (middle(&g.dx), middle(&g.dy));
        merged[z] = share[z] / tiles;
    }
    Ok(Merged {
        width,
        height,
        data,
        levels,
        reference,
        effective: held / weighed.max(1e-9),
        noise,
        moved,
        merged,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Random(u64);

    impl Random {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            z ^= z >> 31;
            (z >> 11) as f64 / (1u64 << 53) as f64
        }

        /// A normal value of deviation 1.
        fn normal(&mut self) -> f64 {
            (-2.0 * self.next().max(1e-12).ln()).sqrt()
                * (2.0 * std::f64::consts::PI * self.next()).cos()
        }
    }

    const BLACK: f32 = 256.0;
    const WHITE: f32 = 4095.0;
    const W: usize = 384;
    const H: usize = 256;

    /// A scene's light on the sensor, in a green sensel's levels above black: flat on the left, a slope in the
    /// middle, fine texture on the right.
    fn light(x: isize, y: isize) -> f64 {
        let (u, v) = (x as f64 / W as f64, y as f64 / H as f64);
        if u > 0.66 {
            900.0 + 500.0 * (x as f64 * 0.9).sin() * (y as f64 * 0.7).sin()
        } else if u > 0.33 {
            150.0 + 2400.0 * (u - 0.33) / 0.33 * (0.5 + 0.5 * v)
        } else {
            600.0
        }
    }

    /// How much of the light the sensel at (x, y) reads: red and blue less than green.
    fn colour(x: usize, y: usize) -> f64 {
        [0.5, 1.0, 1.0, 0.6][(y & 1) * 2 + (x & 1)]
    }

    fn scene(x: usize, y: usize) -> f64 {
        light(x as isize, y as isize) * colour(x, y)
    }

    /// A frame of the scene, the picture moved by `by` sensels over the sensor, with the sensor's noise: variance
    /// 0.5 · level + 9. `thing`: something bright, 24 sensels square, at a place of its own.
    fn frame(by: (isize, isize), random: &mut Random, thing: Option<(isize, isize)>) -> Vec<u16> {
        let mut out = vec![0u16; W * H];
        for y in 0..H {
            for x in 0..W {
                let mut level = light(x as isize - by.0, y as isize - by.1) * colour(x, y);
                if thing
                    .is_some_and(|t| (x as isize - t.0).abs() < 12 && (y as isize - t.1).abs() < 12)
                {
                    level = 2600.0 * colour(x, y);
                }
                let noisy = level + random.normal() * (0.5 * level + 9.0).sqrt();
                out[y * W + x] = (BLACK as f64 + noisy).round().clamp(0.0, WHITE as f64) as u16;
            }
        }
        out
    }

    /// The variance of a mosaic (`levels` times the sensor's levels) around the scene, over a box of sensels.
    fn variance(
        m: &[u16],
        levels: f64,
        x: std::ops::Range<usize>,
        y: std::ops::Range<usize>,
    ) -> f64 {
        let (mut sum, mut n) = (0.0, 0.0);
        for yy in y {
            for xx in x.clone() {
                let d = m[yy * W + xx] as f64 / levels - BLACK as f64 - scene(xx, yy);
                sum += d * d;
                n += 1.0;
            }
        }
        sum / n
    }

    fn refs(frames: &[Vec<u16>]) -> Vec<&[u16]> {
        frames.iter().map(|f| f.as_slice()).collect()
    }

    #[test]
    fn a_burst_of_a_still_scene_has_its_noise_divided_by_its_frames() {
        let mut random = Random(7);
        let frames: Vec<Vec<u16>> = (0..8).map(|_| frame((0, 0), &mut random, None)).collect();
        let out = merge(&refs(&frames), W, H, BLACK, WHITE, None, None).unwrap();
        assert_eq!(out.levels, 16.0);
        assert!(out.effective > 7.6, "{} frames' worth of 8", out.effective);
        // The flat part: the merge's variance an eighth of one frame's.
        let flat = variance(&out.data, 16.0, 16..110, 16..240);
        let one = variance(&frames[0], 1.0, 16..110, 16..240);
        assert!(
            (flat / (one / 8.0) - 1.0).abs() < 0.12,
            "the merge's variance {flat}, one frame's {one}"
        );
        // The noise it measured: variance = 0.5 x + 9.
        assert!((out.noise.a - 0.5).abs() < 0.12, "a {}", out.noise.a);
        assert!(out.noise.b < 40.0, "b {}", out.noise.b);
        // The texture is as it was: no blur from frames that did not move.
        let texture = variance(&out.data, 16.0, 270..370, 16..240);
        let one = variance(&frames[0], 1.0, 270..370, 16..240);
        assert!(
            texture < one / 5.0,
            "the texture's error {texture}, one frame's {one}"
        );
    }

    #[test]
    fn frames_moved_by_whole_blocks_are_brought_back_and_others_leave_the_reference_sharp() {
        let mut random = Random(11);
        let moves = [(0, 0), (4, -2), (-6, 2), (2, 8)];
        let frames: Vec<Vec<u16>> = moves.iter().map(|&m| frame(m, &mut random, None)).collect();
        let out = merge(&refs(&frames), W, H, BLACK, WHITE, Some(0), None).unwrap();
        assert_eq!(out.reference, 0);
        // Across, every part of the scene but the flat third says how far a frame moved.
        for (i, m) in moves.iter().enumerate().skip(1) {
            assert_eq!(
                out.moved[i].0 as isize, m.0,
                "frame {i} moved {:?}, truly {m:?}",
                out.moved[i]
            );
        }
        // Less than four frames' worth: along the edges a moved frame has nothing to give.
        assert!(out.effective > 3.1, "{} frames' worth of 4", out.effective);
        let texture = variance(&out.data, 16.0, 270..360, 24..230);
        let one = variance(&frames[0], 1.0, 270..360, 24..230);
        assert!(
            texture < one / 2.5,
            "the texture's error {texture}, one frame's {one}"
        );

        // Moved by one sensel, a frame's colours fall on the wrong sensels wherever it is put: where the picture
        // has detail the reference is kept alone, as sharp as it was.
        let odd = vec![
            frames[0].clone(),
            frame((1, 0), &mut random, None),
            frame((1, 1), &mut random, None),
        ];
        let kept = merge(&refs(&odd), W, H, BLACK, WHITE, Some(0), None).unwrap();
        let sharp = variance(&kept.data, 16.0, 270..360, 24..230);
        assert!(
            sharp < one * 1.15,
            "the texture's error {sharp}, the reference's {one}"
        );
    }

    #[test]
    fn what_moved_between_frames_is_taken_from_the_reference_alone() {
        let mut random = Random(23);
        // A bright thing that is somewhere else in every frame; in the reference, at (60, 60).
        let places = [
            (60, 60),
            (90, 120),
            (60, 180),
            (200, 60),
            (30, 30),
            (150, 200),
        ];
        let frames: Vec<Vec<u16>> = places
            .iter()
            .map(|&p| frame((0, 0), &mut random, Some(p)))
            .collect();
        let out = merge(&refs(&frames), W, H, BLACK, WHITE, Some(0), None).unwrap();
        // Where the thing was in the other frames, the scene alone: no ghost (a sixth of it would be 250 levels).
        for p in places.iter().skip(1) {
            let mut worst = 0f64;
            for y in p.1 - 8..p.1 + 8 {
                for x in p.0 - 8..p.0 + 8 {
                    if x % 2 == 1 && y % 2 == 0 {
                        let (x, y) = (x as usize, y as usize);
                        worst = worst.max(
                            (out.data[y * W + x] as f64 / 16.0 - BLACK as f64 - scene(x, y)).abs(),
                        );
                    }
                }
            }
            assert!(worst < 90.0, "a ghost of {worst} levels at {p:?}");
        }
        // In the reference's place, the thing itself.
        let there = out.data[60 * W + 61] as f64 / 16.0 - BLACK as f64;
        assert!((there - 2600.0).abs() < 150.0, "the thing reads {there}");
        // Elsewhere the frames still merge.
        assert!(out.effective > 5.0, "{} frames' worth of 6", out.effective);
    }

    #[test]
    fn one_frame_and_wrong_shapes() {
        let mut random = Random(3);
        let one = frame((0, 0), &mut random, None);
        let out = merge(&[&one], W, H, BLACK, WHITE, None, None).unwrap();
        assert!(out.effective == 1.0 && out.data[5] == one[5] * 16);
        // A sensor of 14 bits: 16 bits hold four times its levels.
        assert_eq!(levels(16383.0), 4.0);
        assert!(merge(&[&one, &one[1..]], W, H, BLACK, WHITE, None, None).is_err());
        assert!(merge(&[&one[..W * 3]], W, 3, BLACK, WHITE, None, None).is_err());
    }
}
