// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Which projection a panorama is drawn on by itself, and how far out: Tonalité for iPhone's `Projections.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again.

use super::STEEP;
use super::frame::Frame;
use super::render::{Plan, Projection};
use super::rotation::Rotation;
use super::steady;

/// How far from its middle a flat picture is drawn, across and up, and a cylinder up and down, in units of the
/// focal length: 65° (the owner's choice, 2026-12-24).
pub const WIDEST: f64 = 2.1445069;
/// A flat picture that leaves out less than this is what a panorama takes by itself (the owner, 2026-12-24).
pub const FLAT_LEAVES: f64 = 1.0 / 3.0;

/// A panorama's view, as its frames' outlines say it: what the choice of a projection hangs on.
pub struct View {
    /// The middle of a flat picture: the frames' mean direction, its rows level, but for a view over 60° down or
    /// up, whose rows are the frames' own.
    pub flat: Rotation,
    /// The middle of a cylinder's or a sphere's picture: the same heading, at the horizon, so that verticals are.
    pub level: Rotation,
    /// How far the farthest corner is from the flat picture's middle, across or up as a flat picture lays it,
    /// radians: infinite where a corner is beside the middle or behind it.
    pub wide: f64,
    /// How far the frames see above or below the horizon, radians: by their outlines, a frame that looks up having
    /// the middle of its top edge far above its corners, and a quarter turn where one sees straight up or down.
    pub high: f64,
}

impl View {
    pub fn new(frames: &[Frame]) -> View {
        // The middle: the frames' mean direction, by their forward vectors.
        let mut f = [0.0f64; 3];
        for v in frames {
            let d = v.forward();
            f = [f[0] + d[0], f[1] + d[1], f[2] + d[2]];
        }
        let yaw = steady::atan2(f[1], f[0]);
        let n = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
        let pitch = steady::asin((f[2] / n.max(1e-9)).min(1.0).max(-1.0));
        let mut flat = Rotation::camera(yaw, pitch, 0.0);
        let level = Rotation::camera(yaw, 0.0, 0.0);
        // A view steeply down or up has no heading to speak of: at the pole the mean direction's yaw turns with the
        // slightest lean, and the picture with it. There the picture's rows are the frames' own, by the quarter turn
        // nearest the level picture.
        if pitch.abs() > STEEP && n > 1e-9 {
            let z = [f[0] / n, f[1] / n, f[2] / n];
            let mut r = [0.0f64; 3];
            for v in frames {
                let m = &v.rotation.0;
                r = [r[0] + m[0], r[1] + m[1], r[2] + m[2]];
            }
            let along = r[0] * z[0] + r[1] * z[1] + r[2] * z[2];
            r = [
                r[0] - along * z[0],
                r[1] - along * z[1],
                r[2] - along * z[2],
            ];
            let length = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
            // Frames held every which way have no rows in common: the level picture stays.
            if length > 0.5 * frames.len() as f64 {
                let x = [r[0] / length, r[1] / length, r[2] / length];
                let y = [
                    z[1] * x[2] - z[2] * x[1],
                    z[2] * x[0] - z[0] * x[2],
                    z[0] * x[1] - z[1] * x[0],
                ];
                let heading = flat;
                let mut best = f64::NEG_INFINITY;
                for quarter in 0..4 {
                    let (c, s) = (
                        [1.0, 0.0, -1.0, 0.0][quarter],
                        [0.0, 1.0, 0.0, -1.0][quarter],
                    );
                    let own = Rotation([
                        c * x[0] + s * y[0],
                        c * x[1] + s * y[1],
                        c * x[2] + s * y[2],
                        c * y[0] - s * x[0],
                        c * y[1] - s * x[1],
                        c * y[2] - s * x[2],
                        z[0],
                        z[1],
                        z[2],
                    ]);
                    let agrees = (0..6).fold(0.0, |sum, k| sum + own.0[k] * heading.0[k]);
                    if agrees > best {
                        (best, flat) = (agrees, own);
                    }
                }
            }
        }
        let (mut wide, mut high) = (0.0f64, 0.0f64);
        for v in frames {
            let (w, h) = (v.picture.width as f64, v.picture.height as f64);
            for (x, y) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
                let d = flat.apply(v.direction(x, y));
                wide = if d[2] > 0.0 {
                    wide.max(steady::atan2(d[0], d[2]).abs())
                        .max(steady::atan2(d[1], d[2]).abs())
                } else {
                    f64::INFINITY
                };
            }
            if let Some((lo, hi)) = Plan::bounds(v, Projection::Sphere, &level, 24) {
                high = high.max(-lo.1).max(hi.1);
            }
        }
        View {
            flat,
            level,
            wide,
            high,
        }
    }

    fn middle(&self, projection: Projection) -> Rotation {
        if projection == Projection::Flat {
            self.flat
        } else {
            self.level
        }
    }
}

/// The projection a panorama takes by itself: flat where every corner is within 55° of the middle, across and up,
/// seen from the middle itself; also where the view is wider, as long as that leaves out under a third of what the
/// frames saw (`FLAT_LEAVES`); else a cylinder around the vertical while all of it is within 60° of level, and a
/// sphere for a taller one.
pub fn own(frames: &[Frame]) -> Projection {
    let view = View::new(frames);
    let Some(first) = frames.first() else {
        return Projection::Flat;
    };
    let flat = || plan(frames, Projection::Flat, first.camera.focal, usize::MAX, 0);
    if view.wide < 55.0 * steady::PI / 180.0 || left_out(frames, &flat()) < FLAT_LEAVES {
        Projection::Flat
    } else if view.high < 60.0 * steady::PI / 180.0 {
        Projection::Cylinder
    } else {
        Projection::Sphere
    }
}

/// The picture's plan for a panorama's frames on `projection`, drawn as far out as it goes: a flat one to `WIDEST`,
/// a cylinder all the way round and to `WIDEST` up and down, a sphere everything.
pub fn plan(
    frames: &[Frame],
    projection: Projection,
    focal: f64,
    max_pixels: usize,
    max_edge: usize,
) -> Plan {
    let limit = match projection {
        Projection::Flat => (WIDEST, WIDEST),
        Projection::Cylinder => (steady::PI, WIDEST),
        Projection::Sphere => (steady::PI, steady::PI / 2.0),
    };
    let middle = View::new(frames).middle(projection);
    Plan::covering(
        frames, projection, middle, focal, max_pixels, max_edge, limit,
    )
}

/// The share of what `frames` saw that is beyond the edges of `plan`'s picture: of the sphere's directions, one
/// every 2° or so.
pub fn left_out(frames: &[Frame], plan: &Plan) -> f64 {
    let count = 10_000;
    let (mut seen, mut out) = (0usize, 0usize);
    for i in 0..count {
        // Evenly over the sphere: heights evenly from pole to pole, each turned from the last by the golden angle.
        let z = 1.0 - (2.0 * i as f64 + 1.0) / count as f64;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let a = i as f64 * steady::PI * (3.0 - 5.0f64.sqrt());
        let d = [r * steady::cos(a), r * steady::sin(a), z];
        if !frames.iter().any(|f| f.sees(d)) {
            continue;
        }
        seen += 1;
        let inside = plan
            .projection
            .place(plan.middle.apply(d))
            .is_some_and(|p| {
                let (x, y) = (
                    p.0 * plan.focal + plan.origin.0,
                    p.1 * plan.focal + plan.origin.1,
                );
                x >= 0.0 && y >= 0.0 && x <= plan.width as f64 && y <= plan.height as f64
            });
        out += usize::from(!inside);
    }
    if seen == 0 {
        0.0
    } else {
        out as f64 / seen as f64
    }
}
