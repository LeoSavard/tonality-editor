// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What a frame's picture is besides a pinhole's turned about its lens: the lens's distortion, where the camera
//! stood when it moved between frames, and what is left after both. Tonalité for iPhone's `Lens.swift`
//! (Packages/TonaliteKit/Sources/Stitch), written again; the reasons and the papers are there and in
//! THIRD_PARTY_NOTICES.md.

use super::rotation::V3;

/// A lens's radial distortion: a point the pinhole would draw at (x, y) (in focal lengths from the middle, r its
/// distance) is drawn at (x, y) · (1 + k1 r² + k2 r⁴): Brown's model, its first two radial terms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Distortion {
    pub k1: f64,
    pub k2: f64,
    /// The largest r² the drawn distance still grows with: beyond it a point far outside the lens's view would
    /// fold back into the picture, and is not drawn at all.
    pub reach2: f64,
}

impl Distortion {
    pub fn none() -> Distortion {
        Distortion::new(0.0, 0.0)
    }

    pub fn new(k1: f64, k2: f64) -> Distortion {
        // Where the derivative of r (1 + k1 r² + k2 r⁴), 1 + 3 k1 u + 5 k2 u², first reaches nothing (u = r²).
        let mut reach = 16.0f64;
        if k2.abs() < 1e-12 {
            if k1 < 0.0 {
                reach = reach.min(-1.0 / (3.0 * k1));
            }
        } else {
            let disc = 9.0 * k1 * k1 - 20.0 * k2;
            if disc >= 0.0 {
                for u in [
                    (-3.0 * k1 - disc.sqrt()) / (10.0 * k2),
                    (-3.0 * k1 + disc.sqrt()) / (10.0 * k2),
                ] {
                    if u > 0.0 {
                        reach = reach.min(u);
                    }
                }
            }
        }
        Distortion {
            k1,
            k2,
            reach2: reach * 0.98,
        }
    }

    #[inline(always)]
    pub fn is_none(&self) -> bool {
        self.k1 == 0.0 && self.k2 == 0.0
    }

    /// Where the lens draws the pinhole's (x, y); `None` beyond what it can draw.
    #[inline(always)]
    pub fn distort(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let r2 = x * x + y * y;
        if !(r2 < self.reach2) {
            return None;
        }
        let s = 1.0 + self.k1 * r2 + self.k2 * r2 * r2;
        Some((x * s, y * s))
    }

    /// The pinhole's point for one the lens drew at (x, y): its distance by Newton's method.
    #[inline(always)]
    pub fn undistort(&self, x: f64, y: f64) -> (f64, f64) {
        let (k1, k2) = (self.k1, self.k2);
        let rd = (x * x + y * y).sqrt();
        if !(rd > 1e-12) {
            return (x, y);
        }
        let mut r = rd;
        let most = self.reach2.sqrt();
        for _ in 0..8 {
            let r2 = r * r;
            let slope = 1.0 + 3.0 * k1 * r2 + 5.0 * k2 * r2 * r2;
            if !(slope > 1e-6) {
                break;
            }
            let next = r - (r * (1.0 + k1 * r2 + k2 * r2 * r2) - rd) / slope;
            let moved = (next - r).abs();
            r = next.max(0.0).min(most);
            if moved < 1e-13 {
                break;
            }
        }
        (x * r / rd, y * r / rd)
    }
}

/// What the frames look at, as far as the camera's own move between them goes: one smooth surface through the
/// things, whose nearness (one over its distance) in a direction is a constant plus the direction's share along a
/// line. Nothing along the line, a sphere around the camera; nothing constant, a flat wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// The constant: a sphere's share.
    pub round: f64,
    /// The line: a flat wall's share, and which way the wall faces.
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Surface {
    pub const SPHERE: Surface = Surface {
        round: 1.0,
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// One over the distance along `d`, times `d`'s length.
    #[inline(always)]
    pub fn nearness(&self, d: V3) -> f64 {
        self.round * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
            + self.x * d[0]
            + self.y * d[1]
            + self.z * d[2]
    }

    /// The point of the surface a camera standing at `c` sees along `r`; `None` where it sees none of it.
    #[inline(always)]
    pub fn point(&self, c: V3, r: V3) -> Option<V3> {
        let (x, y, z) = (self.x, self.y, self.z);
        let a = 1.0 - (x * c[0] + y * c[1] + z * c[2]);
        let b = x * r[0] + y * r[1] + z * r[2];
        let rr = r[0] * r[0] + r[1] * r[1] + r[2] * r[2];
        let cr = c[0] * r[0] + c[1] * r[1] + c[2] * r[2];
        let cc = c[0] * c[0] + c[1] * c[1] + c[2] * c[2];
        let w = self.round * self.round;
        let (qa, qb, qc) = (w * rr - b * b, 2.0 * (w * cr + a * b), w * cc - a * a);
        let disc = qb * qb - 4.0 * qa * qc;
        if !(disc >= 0.0) {
            return None;
        }
        let below = qb + disc.sqrt();
        if !(below > 1e-12) {
            return None;
        }
        let t = -2.0 * qc / below;
        if !(t > 0.0 && t.is_finite()) {
            return None;
        }
        Some([c[0] + t * r[0], c[1] + t * r[1], c[2] + t * r[2]])
    }

    /// The same surface with `round`² + the line's length² = 1, and what the cameras' places are multiplied by to
    /// keep every picture as it was.
    pub fn normalised(&self) -> (Surface, f64) {
        let s =
            (self.round * self.round + self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if !(s > 1e-12 && s.is_finite()) {
            return (Surface::SPHERE, 1.0);
        }
        (
            Surface {
                round: self.round / s,
                x: self.x / s,
                y: self.y / s,
                z: self.z / s,
            },
            s,
        )
    }
}

/// Where the camera stood for a frame, against where it stood for the panorama's middle, in the surface's unit;
/// and the surface (the same for every frame of a panorama).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub centre: V3,
    pub surface: Surface,
}

/// What is left between frames after their rotations and the lens: a displacement at each point of a square grid
/// over the frame, bilinear between them. The adjustment fits one of `NODES` points a side to its matches
/// (`adjust`); where the seams then run, the frames are brought together on a finer one (`meet`).
#[derive(Clone, Debug, PartialEq)]
pub struct Warp {
    /// The displacement at each grid point, pixels of the frame, row-major: the picture's content at (x, y) is
    /// shown where a pinhole's would be at (x, y) minus it.
    pub dx: Vec<f32>,
    pub dy: Vec<f32>,
    /// The frame's size, pixels.
    pub width: f64,
    pub height: f64,
    /// The grid's points a side.
    side: usize,
}

impl Warp {
    /// The points a side of the grid the adjustment fits.
    pub const NODES: usize = 8;

    /// The points a side of a square grid of `count` points, two at least; `None` if `count` is no such grid's.
    pub fn side_of(count: usize) -> Option<usize> {
        if count < 4 {
            return None;
        }
        let n = (count as f64).sqrt().round() as usize;
        (n * n == count).then_some(n)
    }

    /// A warp of a frame `width` × `height`: a displacement a point of a square grid, or `None`.
    pub fn new(width: f64, height: f64, dx: Vec<f32>, dy: Vec<f32>) -> Option<Warp> {
        let side = Self::side_of(dx.len()).filter(|_| dy.len() == dx.len())?;
        Some(Warp {
            dx,
            dy,
            width,
            height,
            side,
        })
    }

    pub fn side(&self) -> usize {
        self.side
    }

    /// The four points around (x, y) of a grid of `n` points a side, and their bilinear weights.
    #[inline(always)]
    pub fn around(x: f64, y: f64, width: f64, height: f64, n: usize) -> (usize, usize, f64, f64) {
        let u = ((x + 0.5) / width).max(0.0).min(1.0) * (n - 1) as f64;
        let v = ((y + 0.5) / height).max(0.0).min(1.0) * (n - 1) as f64;
        let (u0, v0) = ((u as usize).min(n - 2), (v as usize).min(n - 2));
        (u0, v0, u - u0 as f64, v - v0 as f64)
    }

    /// The displacement at (x, y).
    #[inline(always)]
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let n = self.side;
        let (u0, v0, fu, fv) = Self::around(x, y, self.width, self.height, n);
        let i = v0 * n + u0;
        let j = i + n;
        let (w00, w10, w01, w11) = (
            (1.0 - fu) * (1.0 - fv),
            fu * (1.0 - fv),
            (1.0 - fu) * fv,
            fu * fv,
        );
        let (dx, dy) = (&self.dx, &self.dy);
        (
            dx[i] as f64 * w00
                + dx[i + 1] as f64 * w10
                + dx[j] as f64 * w01
                + dx[j + 1] as f64 * w11,
            dy[i] as f64 * w00
                + dy[i + 1] as f64 * w10
                + dy[j] as f64 * w01
                + dy[j + 1] as f64 * w11,
        )
    }

    /// The largest displacement, pixels.
    pub fn largest(&self) -> f64 {
        self.dx
            .iter()
            .zip(&self.dy)
            .map(|(x, y)| ((x * x + y * y) as f64).sqrt())
            .fold(0.0, f64::max)
    }

    /// The same for the frame `factor` times smaller.
    pub fn reduced(&self, factor: f64) -> Warp {
        Warp {
            width: self.width / factor,
            height: self.height / factor,
            dx: self.dx.iter().map(|v| v / factor as f32).collect(),
            dy: self.dy.iter().map(|v| v / factor as f32).collect(),
            side: self.side,
        }
    }
}
