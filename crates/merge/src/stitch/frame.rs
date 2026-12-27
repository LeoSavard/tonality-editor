// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A frame to merge: its picture, where it looks, its camera, and how a direction of the world falls on it. The
//! `Frame` of Tonalité for iPhone's `Align.swift` (Packages/TonaliteKit/Sources/Stitch), written again.

use super::lens::{Distortion, Stand, Warp};
use super::picture::{Luminance, Picture};
use super::rotation::{Intrinsics, Rotation, V3};

/// A frame's outermost pixels are left out of every merge: the develop has no neighbours to make their colours
/// from, and they come out fringed.
pub const EDGE: f64 = 2.0;

#[derive(Clone)]
pub struct Frame {
    pub name: String,
    /// The lens, for its corners' fall-off: frames of one lens share it.
    pub lens: String,
    pub picture: Picture,
    /// World → camera; refined by `align`.
    pub rotation: Rotation,
    pub camera: Intrinsics,
    /// How much this frame counts where frames overlap.
    pub priority: f32,
    /// The light it recorded against the reference frame's (seconds × ISO, over the gain its file states), as a log, where
    /// it is known: its
    /// picture is as its own exposure made it, 1 the sensor's white, and its gain begins from this. 0, the
    /// reference's own, or a picture brought to it already.
    pub exposure: f64,
    /// The stops over its picture's values the editor opens it at, by itself: what its file states of its gain
    /// (`super::opens`).
    pub opens: f32,
    /// Its luminance, smaller and smaller, for the alignment and the exposure fit.
    pub levels: Vec<Luminance>,
    /// The lens's distortion and what is left after it: none until `adjust` finds them.
    pub distortion: Distortion,
    pub warp: Option<Warp>,
    /// Where the camera stood for this frame, if `adjust` found that it moved between frames.
    pub stand: Option<Stand>,
}

impl Frame {
    pub fn new(
        name: &str,
        lens: &str,
        picture: Picture,
        rotation: Rotation,
        camera: Intrinsics,
    ) -> Frame {
        let levels = Luminance::levels(&picture, 1600, 64);
        Frame {
            name: name.to_string(),
            lens: lens.to_string(),
            picture,
            rotation,
            camera,
            priority: 1.0,
            exposure: 0.0,
            opens: super::EDITOR_EXPOSURE,
            levels,
            distortion: Distortion::none(),
            warp: None,
            stand: None,
        }
    }

    /// The same frame with its picture `factor` times smaller each way, for a merge written that much smaller than
    /// its frames. It keeps no luminance levels: it is for rendering alone.
    pub fn reduced(&self, factor: usize) -> Frame {
        if !(factor > 1 && self.picture.width / factor >= 2 && self.picture.height / factor >= 2) {
            return self.clone();
        }
        let mut out = self.clone();
        out.picture = self.picture.reduced(factor);
        out.camera = self.camera.scaled(1.0 / factor as f64);
        out.warp = self.warp.as_ref().map(|w| w.reduced(factor as f64));
        out.levels = vec![];
        out
    }

    /// The pixel a world direction falls on, in the full picture; `None` behind the camera or beyond what its lens
    /// draws.
    #[inline(always)]
    pub fn project(&self, d: V3) -> Option<(f64, f64)> {
        self.project_turned(d, &self.rotation)
    }

    /// Whether a world direction falls on the frame.
    pub fn sees(&self, d: V3) -> bool {
        self.project(d).is_some_and(|p| {
            p.0 >= 0.0
                && p.1 >= 0.0
                && p.0 <= (self.picture.width - 1) as f64
                && p.1 <= (self.picture.height - 1) as f64
        })
    }

    /// `project` for the frame turned to `rotation`.
    #[inline(always)]
    pub fn project_turned(&self, d: V3, rotation: &Rotation) -> Option<(f64, f64)> {
        let from = seen(d, self.stand.as_ref())?;
        let mut p = drawn(rotation.apply(from), &self.camera, &self.distortion)?;
        if let Some(warp) = &self.warp {
            let w = warp.at(p.0, p.1);
            p = (p.0 - w.0, p.1 - w.1);
        }
        Some(p)
    }

    /// The world direction of a pixel of the full picture.
    #[inline(always)]
    pub fn direction(&self, x: f64, y: f64) -> V3 {
        let (mut px, mut py) = (x, y);
        if let Some(warp) = &self.warp {
            // Where the pinhole has what the picture shows at (x, y): the displacement there, looked up twice.
            let mut w = warp.at(px, py);
            w = warp.at(x + w.0, y + w.1);
            (px, py) = (x + w.0, y + w.1);
        }
        let mut xn = (px + 0.5 - self.camera.cx) / self.camera.focal;
        let mut yn = (py + 0.5 - self.camera.cy) / self.camera.focal;
        if !self.distortion.is_none() {
            (xn, yn) = self.distortion.undistort(xn, yn);
        }
        let ray = self.rotation.back([xn, yn, 1.0]);
        // From where the camera stood, the surface's point along the ray: its direction from the panorama's middle.
        if let Some(stand) = &self.stand
            && let Some(point) = stand.surface.point(stand.centre, ray)
        {
            return point;
        }
        ray
    }

    /// The direction the frame's middle looks, of length one (with the camera where it stood).
    pub fn forward(&self) -> V3 {
        let d = self.direction(
            self.picture.width as f64 / 2.0 - 0.5,
            self.picture.height as f64 / 2.0 - 0.5,
        );
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if n > 0.0 {
            [d[0] / n, d[1] / n, d[2] / n]
        } else {
            self.rotation.forward()
        }
    }

    /// Radians a pixel spans at the middle.
    #[inline(always)]
    pub fn pixel_angle(&self) -> f64 {
        1.0 / self.camera.focal
    }
}

/// A world direction as a camera that stood at `stand` sees the surface's point along it; `d` itself for a camera
/// that stood where the others did. `None` where the surface has no point.
#[inline(always)]
pub fn seen(d: V3, stand: Option<&Stand>) -> Option<V3> {
    let Some(stand) = stand else { return Some(d) };
    let k = stand.surface.nearness(d);
    if !(k > 1e-9) {
        return None;
    }
    Some([
        d[0] - k * stand.centre[0],
        d[1] - k * stand.centre[1],
        d[2] - k * stand.centre[2],
    ])
}

/// The pixel a direction in the camera's own axes is drawn at, before the frame's warp; `None` behind the camera
/// or beyond what its lens draws.
#[inline(always)]
pub fn drawn(v: V3, camera: &Intrinsics, lens: &Distortion) -> Option<(f64, f64)> {
    if !(v[2] > 1e-6) {
        return None;
    }
    let (mut x, mut y) = (v[0] / v[2], v[1] / v[2]);
    if !lens.is_none() {
        (x, y) = lens.distort(x, y)?;
    }
    Some((
        camera.focal * x + camera.cx - 0.5,
        camera.focal * y + camera.cy - 0.5,
    ))
}
