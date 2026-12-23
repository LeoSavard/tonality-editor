// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Rotations between the world and a camera, and a camera's intrinsics: Tonalité for iPhone's `Rotation.swift`
//! (Packages/TonaliteKit/Sources/Still), written again. The world has z up, against gravity, x and y level; a
//! camera has x along the sensor's rows, y down its columns, z out of the lens. A rotation takes a world direction
//! to the camera's.

use super::steady;

pub type V3 = [f64; 3];

/// Row-major.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation(pub [f64; 9]);

impl Rotation {
    pub const IDENTITY: Rotation = Rotation([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);

    /// `self` after `b`.
    pub fn mul(&self, b: &Rotation) -> Rotation {
        let (a, b) = (&self.0, &b.0);
        let mut out = [0.0; 9];
        for r in 0..3 {
            for c in 0..3 {
                out[r * 3 + c] =
                    a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
            }
        }
        Rotation(out)
    }

    #[inline(always)]
    pub fn apply(&self, v: V3) -> V3 {
        let m = &self.0;
        [
            m[0] * v[0] + m[1] * v[1] + m[2] * v[2],
            m[3] * v[0] + m[4] * v[1] + m[5] * v[2],
            m[6] * v[0] + m[7] * v[1] + m[8] * v[2],
        ]
    }

    /// The other way: by the transpose.
    #[inline(always)]
    pub fn back(&self, v: V3) -> V3 {
        let m = &self.0;
        [
            m[0] * v[0] + m[3] * v[1] + m[6] * v[2],
            m[1] * v[0] + m[4] * v[1] + m[7] * v[2],
            m[2] * v[0] + m[5] * v[1] + m[8] * v[2],
        ]
    }

    pub fn transposed(&self) -> Rotation {
        let m = &self.0;
        Rotation([m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]])
    }

    /// About the world's z (yaw, positive turning left seen from above), then about the camera's level x (pitch,
    /// positive up), then about its axis (roll): a camera looking along +x of the world, level, upright with its
    /// rows level, turned so.
    pub fn camera(yaw: f64, pitch: f64, roll: f64) -> Rotation {
        let base = Rotation([0.0, -1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0]);
        let (cy, sy, cp, sp, cr, sr) = (
            steady::cos(yaw),
            steady::sin(yaw),
            steady::cos(pitch),
            steady::sin(pitch),
            steady::cos(roll),
            steady::sin(roll),
        );
        let yaw_w = Rotation([cy, -sy, 0.0, sy, cy, 0.0, 0.0, 0.0, 1.0]);
        let pitch_c = Rotation([1.0, 0.0, 0.0, 0.0, cp, sp, 0.0, -sp, cp]);
        let roll_c = Rotation([cr, sr, 0.0, -sr, cr, 0.0, 0.0, 0.0, 1.0]);
        roll_c.mul(&pitch_c).mul(&base).mul(&yaw_w.transposed())
    }

    /// Where the camera looks, in the world.
    pub fn forward(&self) -> V3 {
        [self.0[6], self.0[7], self.0[8]]
    }

    /// The angle of the rotation, radians: from its sine and its cosine both. The cosine alone (the trace) cannot
    /// tell a small turn from none: one step of rounding in a trace of 3 reads as 2e-8 radians.
    pub fn angle(&self) -> f64 {
        let m = &self.0;
        let v = [m[7] - m[5], m[2] - m[6], m[3] - m[1]];
        steady::atan2(
            (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() / 2.0,
            (m[0] + m[4] + m[8] - 1.0) / 2.0,
        )
    }

    /// A turn about an axis (the vector's direction) by an angle (its length, radians), exactly (Rodrigues).
    #[inline(always)]
    pub fn turn(a: V3) -> Rotation {
        let t = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
        if t <= 1e-15 {
            return Rotation::IDENTITY;
        }
        let (x, y, z) = (a[0] / t, a[1] / t, a[2] / t);
        let (c, s) = (steady::cos(t), steady::sin(t));
        let k = 1.0 - c;
        Rotation([
            c + x * x * k,
            x * y * k - z * s,
            x * z * k + y * s,
            y * x * k + z * s,
            c + y * y * k,
            y * z * k - x * s,
            z * x * k - y * s,
            z * y * k + x * s,
            c + z * z * k,
        ])
    }

    /// The turn this rotation is, as `turn` takes it: its axis times its angle (under π).
    pub fn vector(&self) -> V3 {
        let m = &self.0;
        let v = [m[7] - m[5], m[2] - m[6], m[3] - m[1]];
        let s = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() / 2.0;
        let t = self.angle();
        if t < 1e-7 {
            return [v[0] / 2.0, v[1] / 2.0, v[2] / 2.0];
        }
        if s > 1e-6 {
            return [
                v[0] * t / (2.0 * s),
                v[1] * t / (2.0 * s),
                v[2] * t / (2.0 * s),
            ];
        }
        // Half a turn: the axis from the diagonal, its signs from the largest of them.
        let d = [
            ((m[0] + 1.0) / 2.0).max(0.0).sqrt(),
            ((m[4] + 1.0) / 2.0).max(0.0).sqrt(),
            ((m[8] + 1.0) / 2.0).max(0.0).sqrt(),
        ];
        let axis = if d[0] >= d[1] && d[0] >= d[2] {
            [
                d[0],
                (m[1] + m[3]) / (4.0 * d[0]),
                (m[2] + m[6]) / (4.0 * d[0]),
            ]
        } else if d[1] >= d[2] {
            [
                (m[1] + m[3]) / (4.0 * d[1]),
                d[1],
                (m[5] + m[7]) / (4.0 * d[1]),
            ]
        } else {
            [
                (m[2] + m[6]) / (4.0 * d[2]),
                (m[5] + m[7]) / (4.0 * d[2]),
                d[2],
            ]
        };
        [axis[0] * t, axis[1] * t, axis[2] * t]
    }
}

/// A pinhole camera's intrinsics: focal length and centre, in pixels of its frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Intrinsics {
    pub focal: f64,
    pub cx: f64,
    pub cy: f64,
}

impl Intrinsics {
    /// From a frame's own intrinsic matrix (row-major 3 × 3), the two focal lengths averaged.
    pub fn from_matrix(k: Option<[f64; 9]>) -> Option<Intrinsics> {
        let k = k?;
        (k[0] > 0.0 && k[4] > 0.0).then(|| Intrinsics {
            focal: (k[0] + k[4]) / 2.0,
            cx: k[2],
            cy: k[5],
        })
    }

    /// From the long side's field of view (degrees) of a `width` × `height` frame, centred.
    pub fn from_field_of_view(degrees: f64, width: usize, height: usize) -> Intrinsics {
        let f = width.max(height) as f64 / 2.0 / steady::tan(degrees * steady::PI / 360.0);
        Intrinsics {
            focal: f,
            cx: width as f64 / 2.0,
            cy: height as f64 / 2.0,
        }
    }

    pub fn scaled(&self, s: f64) -> Intrinsics {
        Intrinsics {
            focal: self.focal * s,
            cx: self.cx * s,
            cy: self.cy * s,
        }
    }
}
