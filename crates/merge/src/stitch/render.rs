// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The merge's picture: Tonalité for iPhone's `Stitcher.swift` (Packages/TonaliteKit/Sources/Stitch), written
//! again. Every pixel is a direction of the world, through a projection (flat for a view narrow enough, a cylinder
//! around the vertical for a wide one, a sphere for a tall one); each frame that sees the direction gives its
//! colour, divided by its exposure's correction, weighed by how far it is from its own edges and by its priority;
//! or, given seams, from the frame the seams give each place, blended only across the seams.

use super::frame::{EDGE, Frame};
use super::photometric::Photometric;
use super::rotation::{Rotation, V3};
use super::seams::Seams;
use super::steady;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Projection {
    /// A pinhole's, around the middle: straight lines stay straight, for up to about 120°.
    Flat,
    /// Around the vertical: verticals stay vertical, as wide as wanted, not too tall.
    Cylinder,
    /// Longitude and latitude: anything, verticals vertical, the poles stretched.
    Sphere,
}

impl Projection {
    /// As the phone's notes name it.
    pub fn name(&self) -> &'static str {
        match self {
            Projection::Flat => "flat",
            Projection::Cylinder => "cylinder",
            Projection::Sphere => "sphere",
        }
    }

    /// The direction (in the middle camera's axes) at (u, v), in units of the focal length from the middle.
    #[inline(always)]
    pub fn direction(&self, u: f64, v: f64) -> Option<V3> {
        match self {
            Projection::Flat => Some([u, v, 1.0]),
            Projection::Cylinder => Some([steady::sin(u), v, steady::cos(u)]),
            Projection::Sphere => {
                if !(v.abs() <= steady::PI / 2.0) {
                    return None;
                }
                Some([
                    steady::cos(v) * steady::sin(u),
                    steady::sin(v),
                    steady::cos(v) * steady::cos(u),
                ])
            }
        }
    }

    /// The other way; `None` where the projection has no place for it.
    #[inline(always)]
    pub fn place(&self, d: V3) -> Option<(f64, f64)> {
        match self {
            Projection::Flat => (d[2] > 1e-3).then(|| (d[0] / d[2], d[1] / d[2])),
            Projection::Cylinder => {
                let r = (d[0] * d[0] + d[2] * d[2]).sqrt();
                (r > 1e-6).then(|| (steady::atan2(d[0], d[2]), d[1] / r))
            }
            Projection::Sphere => {
                let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                Some((
                    steady::atan2(d[0], d[2]),
                    steady::asin((d[1] / n).min(1.0).max(-1.0)),
                ))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub projection: Projection,
    /// World → the middle camera's axes (x right, y down, z ahead).
    pub middle: Rotation,
    /// Pixels per unit of the projection (a focal length).
    pub focal: f64,
    /// Where (u, v) = (0, 0) is, in pixels of the picture.
    pub origin: (f64, f64),
    pub width: usize,
    pub height: usize,
    /// TIFF's orientation for the result.
    pub orientation: u16,
}

impl Plan {
    /// The world direction of a pixel's centre.
    #[inline(always)]
    pub fn direction(&self, x: usize, y: usize) -> Option<V3> {
        let d = self.projection.direction(
            (x as f64 + 0.5 - self.origin.0) / self.focal,
            (y as f64 + 0.5 - self.origin.1) / self.focal,
        )?;
        Some(self.middle.back(d))
    }

    /// The rectangle frame `v` is in, in units of the focal length from the middle, its least corner and its
    /// greatest, from its outline read at `n` places a side; `None` for one a flat picture has no place for. Three
    /// things an outline's points alone do not say: a frame across the direction opposite the middle is at both
    /// ends of a cylinder or a sphere, and so all the way from one to the other; one with straight up or straight
    /// down in it reaches it, whatever its outline does, and has every heading; and one partly beside or behind
    /// the middle has no end in a flat picture.
    pub fn bounds(
        v: &Frame,
        projection: Projection,
        middle: &Rotation,
        n: usize,
    ) -> Option<((f64, f64), (f64, f64))> {
        let (mut lo, mut hi) = (
            (f64::INFINITY, f64::INFINITY),
            (f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        let mut add = |p: (f64, f64)| {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        };
        let mut round = false;
        let (w, h) = (v.picture.width as f64, v.picture.height as f64);
        for side in 0..4 {
            let mut before: Option<(V3, Option<(f64, f64)>)> = None;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let (x, y) = [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)][side];
                let d = middle.apply(v.direction(x - 0.5, y - 0.5));
                let p = projection.place(d);
                if let Some(p) = p {
                    add(p);
                }
                if let Some((last, was)) = before {
                    if projection == Projection::Flat {
                        // From before the middle's plane to beside it: where it crosses, all but.
                        if p.is_none() != was.is_none() {
                            let near = 2e-3;
                            let s = (near - last[2]) / (d[2] - last[2]);
                            if (0.0..=1.0).contains(&s)
                                && let Some(q) = projection.place([
                                    last[0] + s * (d[0] - last[0]),
                                    last[1] + s * (d[1] - last[1]),
                                    near,
                                ])
                            {
                                add(q);
                            }
                        }
                    } else if let (Some(p), Some(q)) = (p, was)
                        && (p.0 - q.0).abs() > steady::PI
                    {
                        round = true;
                    }
                }
                before = Some((d, p));
            }
        }
        if let Some(p) = projection.place(middle.apply(v.direction(w / 2.0 - 0.5, h / 2.0 - 0.5))) {
            add(p);
        }
        if projection != Projection::Flat {
            for end in [-1.0, 1.0] {
                if v.sees(middle.back([0.0, end, 0.0])) {
                    round = true;
                    let far = if projection == Projection::Sphere {
                        steady::PI / 2.0
                    } else {
                        1e6
                    };
                    add((0.0, end * far));
                }
            }
        }
        if round {
            (lo.0, hi.0) = (-steady::PI, steady::PI);
        }
        (lo.0 <= hi.0).then_some((lo, hi))
    }

    /// The plan that holds every frame: `middle` the view's middle and up, `focal` the pixels per radian wanted,
    /// at most `max_pixels` (the focal smaller if more), nothing drawn farther than `limit` from the middle, across
    /// and up, in units of the focal length. `max_edge`: the longest side it may have, 0 for any; the phone has no
    /// such limit, the editor here has one (`super::Limits`).
    pub fn covering(
        frames: &[Frame],
        projection: Projection,
        middle: Rotation,
        focal: f64,
        max_pixels: usize,
        max_edge: usize,
        limit: (f64, f64),
    ) -> Plan {
        let (mut lo, mut hi) = (
            (f64::INFINITY, f64::INFINITY),
            (f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        for v in frames {
            let Some((from, to)) = Plan::bounds(v, projection, &middle, 24) else {
                continue;
            };
            for p in [from, to] {
                let q = (
                    p.0.min(limit.0).max(-limit.0),
                    p.1.min(limit.1).max(-limit.1),
                );
                lo = (lo.0.min(q.0), lo.1.min(q.1));
                hi = (hi.0.max(q.0), hi.1.max(q.1));
            }
        }
        if !(lo.0 < hi.0 && lo.1 < hi.1) {
            return Plan {
                projection,
                middle,
                focal,
                origin: (0.0, 0.0),
                width: 1,
                height: 1,
                orientation: 1,
            };
        }
        let mut f = focal;
        let area = (hi.0 - lo.0) * (hi.1 - lo.1) * f * f;
        if area > max_pixels as f64 {
            f *= (max_pixels as f64 / area).sqrt();
        }
        let long = (hi.0 - lo.0).max(hi.1 - lo.1) * f;
        if max_edge > 0 && long > max_edge as f64 {
            f *= max_edge as f64 / long;
        }
        let width = ((((hi.0 - lo.0) * f).round() as usize) / 2 * 2).max(2);
        let height = ((((hi.1 - lo.1) * f).round() as usize) / 2 * 2).max(2);
        Plan {
            projection,
            middle,
            focal: f,
            origin: (-lo.0 * f, -lo.1 * f),
            width,
            height,
            orientation: 1,
        }
    }
}

/// A merge's picture.
pub struct Rendered {
    pub width: usize,
    pub height: usize,
    /// Red, green and blue a pixel, linear Rec. 2020 (D65), within the file's white (1.0, where DNG clips).
    pub rgb: Vec<f32>,
    pub projection: Projection,
    /// The stops a normal rendering brightens 1.0 by: the reference frame's, plus what the picture's brightest
    /// possible value needs.
    pub baseline_exposure: f32,
    /// The share of the picture no frame saw (black).
    pub empty: f64,
    /// What the frames' values were divided by to fit under the file's white: the brightest a corrected frame
    /// could be, and a little more.
    pub headroom: f32,
    /// Where the picture is whole: the largest rectangle every pixel of which a frame saw (`super::whole`), which
    /// its file says as the crop an editor starts with. `None` where that is all of the picture, or none of it.
    pub whole: Option<super::whole::Rectangle>,
}

/// Renders `frames` through `plan`. `baseline_exposure` is the reference frame's. `decided`: what a merge already
/// decided to divide the frames' values by (`super::Decided`); `None`, found here. `progress` gets the share of
/// rows done, and stops the render by answering false.
pub fn render(
    frames: &[Frame],
    plan: &Plan,
    photometric: &Photometric,
    baseline_exposure: f32,
    seams: Option<&Seams>,
    decided: Option<f32>,
    progress: &(dyn Fn(f64) -> bool + Sync),
) -> Option<Rendered> {
    // The brightest a corrected frame can be: its brightest pixel over its smallest correction.
    let mut brightest = 0.05f32;
    for (i, v) in frames.iter().enumerate() {
        let peak = v.picture.peak();
        for (x, y) in [
            (0.0, 0.0),
            (v.picture.width as f64 / 2.0, v.picture.height as f64 / 2.0),
        ] {
            let f = photometric.factors(i, v, x, y);
            brightest = brightest.max(peak / f[0].min(f[1]).min(f[2]));
        }
    }
    let headroom = decided.unwrap_or(brightest * 1.02);
    // Each frame's rows of the result, from its outline.
    let spans: Vec<(i64, i64)> = frames
        .iter()
        .map(|v| {
            let Some((lo, hi)) = Plan::bounds(v, plan.projection, &plan.middle, 32) else {
                return (i64::MAX, i64::MIN);
            };
            let row = |y: f64| (y * plan.focal + plan.origin.1) as i64;
            (row(lo.1) - 2, row(hi.1) + 2)
        })
        .collect();
    let (curves, tones) = photometric.curves(frames);
    let (width, height) = (plan.width, plan.height);
    let band = 32usize;
    let mut rgb = vec![0.0f32; width * height * 3];
    let mut empty = 0usize;
    // Whether a frame saw each pixel of the band, for where the picture is whole.
    let mut seen_rows = vec![0u8; width * band];
    let mut whole = super::whole::Whole::new(width);
    for (b, rows) in rgb.chunks_mut(width * band * 3).enumerate() {
        let y0 = b * band;
        let n = rows.len() / (width * 3);
        let near: Vec<usize> = (0..frames.len())
            .filter(|i| spans[*i].0 <= (y0 + n) as i64 && spans[*i].1 >= y0 as i64)
            .collect();
        empty += rows
            .par_chunks_mut(width * 3)
            .zip(seen_rows.par_chunks_mut(width))
            .enumerate()
            .map(|(r, (out, seen))| {
                let y = y0 + r;
                let mut empty = 0usize;
                for x in 0..width {
                    let (mut sum, mut weights) = ([0.0f32; 3], 0.0f32);
                    // The seams' shares, kept apart: used where they give this place to a frame that sees it.
                    let (mut cut_sum, mut cut_weights) = ([0.0f32; 3], 0.0f32);
                    if let Some(d) = plan.direction(x, y) {
                        for &i in &near {
                            let v = &frames[i];
                            let Some(p) = v.project(d) else { continue };
                            let (w, h) = (v.picture.width as f64, v.picture.height as f64);
                            // From the frame's edge, less its outermost pixels.
                            let edge = (p.0 + 0.5)
                                .min(w - 0.5 - p.0)
                                .min(p.1 + 0.5)
                                .min(h - 0.5 - p.1)
                                - EDGE;
                            if !(edge > 0.0) {
                                continue;
                            }
                            // Cubic between the frame's pixels: bilinear softens what falls between them, and
                            // softens it differently from one place to the next.
                            let Some(c) = v.picture.sample_cubic(p.0, p.1) else {
                                continue;
                            };
                            let feather = (edge / (0.5 * w.min(h))).min(1.0) as f32;
                            let weight = feather * feather * v.priority;
                            let factor = curves[i].factors(p.0, p.1, &tones);
                            sum[0] += c[0] * (weight / factor[0]);
                            sum[1] += c[1] * (weight / factor[1]);
                            sum[2] += c[2] * (weight / factor[2]);
                            weights += weight;
                            if let Some(seams) = seams {
                                let share = seams.share(i, x, y);
                                if share > 0.0 {
                                    cut_sum[0] += c[0] * (share / factor[0]);
                                    cut_sum[1] += c[1] * (share / factor[1]);
                                    cut_sum[2] += c[2] * (share / factor[2]);
                                    cut_weights += share;
                                }
                            }
                        }
                    }
                    if cut_weights > 1e-3 {
                        (sum, weights) = (cut_sum, cut_weights);
                    }
                    let o = &mut out[x * 3..x * 3 + 3];
                    seen[x] = u8::from(weights > 0.0);
                    if weights > 0.0 {
                        // Within the file's white (1.0, where DNG clips), as floats: no shadow lost to rounding.
                        let s = 1.0 / (weights * headroom);
                        o[0] = (sum[0] * s).min(1.0).max(0.0);
                        o[1] = (sum[1] * s).min(1.0).max(0.0);
                        o[2] = (sum[2] * s).min(1.0).max(0.0);
                    } else {
                        o.fill(0.0);
                        empty += 1;
                    }
                }
                empty
            })
            .sum::<usize>();
        for row in seen_rows.chunks(width).take(n) {
            whole.add(row);
        }
        if !progress((y0 + n) as f64 / height as f64) {
            return None;
        }
    }
    Some(Rendered {
        width,
        height,
        rgb,
        projection: plan.projection,
        baseline_exposure: baseline_exposure + steady::log2f(headroom),
        empty: empty as f64 / (width * height) as f64,
        headroom,
        whole: whole.rectangle(),
    })
}
