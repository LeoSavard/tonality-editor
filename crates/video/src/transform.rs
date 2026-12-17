// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Where a timeline item's picture sits in the frame (module `video-editor`, docs/VIDEO.md, "Placing a picture"):
//! moved, scaled, turned and cropped, in this use of the clip only, as Tonalité for iPhone saves it on the item
//! (`Cut/Transform.swift`): `transform`, `{"x", "y", "scale", "rotation", "crop": {"left", "top", "right",
//! "bottom"}}`, left out when it moves nothing, a missing key taking its default. The field stays in the item's
//! `other`, written back as it came; this module reads it. The timeline's `fill` (the phone's export setting) says
//! whether a picture of another shape fills the frame, cropped about its middle, or fits into it with black around.
//!
//! The maths are the phone's, so that its viewer's outline, its own export and the server's export agree.

use serde::{Deserialize, Serialize};

use crate::timeline::{Item, Timeline};

/// An item's transform. The identity (the default) is the picture as the timeline fits or fills it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transform {
    /// The picture's centre moved from the frame's, in fractions of the frame's width and height, right and down.
    pub x: f64,
    pub y: f64,
    /// Its size, 1 being as the timeline fits or fills it.
    pub scale: f64,
    /// Turned clockwise about the frame's centre, in degrees.
    pub rotation: f64,
    /// What is cut off each side, in fractions of the picture's width and height; the rest stays where it was.
    pub crop: Crop,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale: 1.0,
            rotation: 0.0,
            crop: Crop::default(),
        }
    }
}

/// What a transform cuts off each side of the picture, in fractions of its width and height, before the matrix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Crop {
    /// The least a picture keeps across and down: a hundredth of itself.
    pub const LEAST: f64 = 0.01;

    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// An affine map of the plane, `x' = a·x + c·y + tx`, `y' = b·x + d·y + ty`, as Core Graphics writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// `self`, then `next`.
    pub fn then(&self, next: &Self) -> Self {
        Self {
            a: self.a * next.a + self.b * next.c,
            b: self.a * next.b + self.b * next.d,
            c: self.c * next.a + self.d * next.c,
            d: self.c * next.b + self.d * next.d,
            tx: self.tx * next.a + self.ty * next.c + next.tx,
            ty: self.tx * next.b + self.ty * next.d + next.ty,
        }
    }

    pub fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        [
            self.a * p[0] + self.c * p[1] + self.tx,
            self.b * p[0] + self.d * p[1] + self.ty,
        ]
    }

    /// The map back; `None` where it squashes the plane (a scale of 0).
    pub fn inverted(&self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det.abs() <= 1e-12 {
            return None;
        }
        let (ia, ib, ic, id) = (self.d / det, -self.b / det, -self.c / det, self.a / det);
        Some(Self {
            a: ia,
            b: ib,
            c: ic,
            d: id,
            tx: -(ia * self.tx + ic * self.ty),
            ty: -(ib * self.tx + id * self.ty),
        })
    }

    /// Row-major 3 × 3, the last row `0 0 1`.
    pub fn rows(&self) -> [[f64; 3]; 3] {
        [
            [self.a, self.c, self.tx],
            [self.b, self.d, self.ty],
            [0.0, 0.0, 1.0],
        ]
    }

    fn translate(x: f64, y: f64) -> Self {
        Self {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }

    fn scale(s: f64) -> Self {
        Self {
            a: s,
            d: s,
            ..Self::IDENTITY
        }
    }

    /// Clockwise on a page whose y runs down.
    fn turn(degrees: f64) -> Self {
        let r = degrees.to_radians();
        Self {
            a: r.cos(),
            b: r.sin(),
            c: -r.sin(),
            d: r.cos(),
            tx: 0.0,
            ty: 0.0,
        }
    }
}

impl Transform {
    /// The item's transform: its `transform` field, a missing key its default; none (or one that can't be read, as
    /// the phone reads it) is the identity.
    pub fn of(item: &Item) -> Self {
        item.other
            .get("transform")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    /// How much a picture `source` wide and high is scaled into `frame`: fitted inside it, or filling it.
    pub fn fit(source: [f64; 2], frame: [f64; 2], fill: bool) -> f64 {
        let (sw, sh) = (source[0].max(1.0), source[1].max(1.0));
        let (across, down) = (frame[0] / sw, frame[1] / sh);
        if fill {
            across.max(down)
        } else {
            across.min(down)
        }
    }

    /// From the picture's pixels (`source` wide and high, from its top left, y down) to the frame's (`frame`, from
    /// its top left, y down): fitted into the frame or filling it, centred, then scaled and turned about the frame's
    /// centre and moved.
    pub fn matrix(&self, source: [f64; 2], frame: [f64; 2], fill: bool) -> Affine {
        self.matrix_at(source, frame, Self::fit(source, frame, fill))
    }

    /// As `matrix`, the picture scaled by `fit` before the transform's own scale rather than fitted or filling: 1 for
    /// a picture drawn at its own size in the frame's pixels (a title, the phone's `natural`).
    pub fn matrix_at(&self, source: [f64; 2], frame: [f64; 2], fit: f64) -> Affine {
        let (sw, sh) = (source[0].max(1.0), source[1].max(1.0));
        let (fw, fh) = (frame[0], frame[1]);
        Affine::translate(-sw / 2.0, -sh / 2.0)
            .then(&Affine::scale(fit * self.scale))
            .then(&Affine::turn(self.rotation))
            .then(&Affine::translate(
                fw / 2.0 + self.x * fw,
                fh / 2.0 + self.y * fh,
            ))
    }

    /// The part of the picture kept, in its pixels from its top left, y down: `[x, y, width, height]`.
    pub fn kept(&self, source: [f64; 2]) -> [f64; 4] {
        let c = &self.crop;
        let (l, r) = (c.left.clamp(0.0, 1.0), c.right.clamp(0.0, 1.0));
        let (t, b) = (c.top.clamp(0.0, 1.0), c.bottom.clamp(0.0, 1.0));
        let w = (1.0 - l - r).max(Crop::LEAST);
        let h = (1.0 - t - b).max(Crop::LEAST);
        [
            l.min(1.0 - Crop::LEAST) * source[0],
            t.min(1.0 - Crop::LEAST) * source[1],
            w * source[0],
            h * source[1],
        ]
    }

    /// The kept picture's corners in the frame, from its top left, clockwise: the outline the phone's viewer draws.
    pub fn corners(&self, source: [f64; 2], frame: [f64; 2], fill: bool) -> [[f64; 2]; 4] {
        let m = self.matrix(source, frame, fill);
        let [x, y, w, h] = self.kept(source);
        [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].map(|p| m.apply(p))
    }
}

/// Whether the timeline's pictures fill its frame (its `fill`, the phone's export setting), cropped about their
/// middle, rather than fit into it with black around (the default).
pub fn fills(t: &Timeline) -> bool {
    t.other
        .get("fill")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(p: [f64; 2], q: [f64; 2]) -> bool {
        (p[0] - q[0]).abs() < 1e-9 && (p[1] - q[1]).abs() < 1e-9
    }

    fn t(x: f64, y: f64, scale: f64, rotation: f64, crop: Crop) -> Transform {
        Transform {
            x,
            y,
            scale,
            rotation,
            crop,
        }
    }

    /// The phone's `aPortraitPictureFitsAPortraitFrameAndMovesScalesAndTurnsAboutItsCentre`.
    #[test]
    fn a_portrait_picture_fits_a_portrait_frame_and_moves_scales_and_turns_about_its_centre() {
        let (source, frame) = ([3016.0, 4216.0], [2160.0, 3840.0]);
        // Fitted: as wide as the frame, centred, black above and below.
        let fitted = Transform::default().corners(source, frame, false);
        let h = 4216.0 * 2160.0 / 3016.0;
        assert!(near(fitted[0], [0.0, (3840.0 - h) / 2.0]), "{fitted:?}");
        assert!(near(fitted[2], [2160.0, (3840.0 + h) / 2.0]), "{fitted:?}");
        // Half the size, a quarter of the frame to the right: its centre at 3/4 across.
        let moved = t(0.25, 0.0, 0.5, 0.0, Crop::default()).corners(source, frame, false);
        let centre = [
            (moved[0][0] + moved[2][0]) / 2.0,
            (moved[0][1] + moved[2][1]) / 2.0,
        ];
        assert!(near(centre, [1620.0, 1920.0]), "{centre:?}");
        assert!(((moved[1][0] - moved[0][0]) - 1080.0).abs() < 1e-9);
        // A quarter turn clockwise: the top left corner goes to the top right.
        let turned = t(0.0, 0.0, 1.0, 90.0, Crop::default()).corners(source, frame, false);
        assert!(turned[0][0] > 1080.0 && turned[0][1] < 1920.0, "{turned:?}");
        // The matrix and its inverse meet.
        let m = t(0.1, -0.2, 1.3, 17.0, Crop::default()).matrix(source, frame, true);
        assert!(near(
            m.inverted().unwrap().apply(m.apply([100.0, 200.0])),
            [100.0, 200.0]
        ));
    }

    /// The phone's `aCropKeepsTheRestWhereItWas`.
    #[test]
    fn a_crop_keeps_the_rest_where_it_was() {
        let (source, frame) = ([1000.0, 500.0], [1000.0, 500.0]);
        let cropped = t(
            0.0,
            0.0,
            1.0,
            0.0,
            Crop {
                left: 0.1,
                top: 0.2,
                right: 0.3,
                bottom: 0.0,
            },
        );
        let [x, y, w, h] = cropped.kept(source);
        assert!(x == 100.0 && y == 100.0 && (w - 600.0).abs() < 1e-9 && h == 400.0);
        let c = cropped.corners(source, frame, false);
        assert!(
            near(c[0], [100.0, 100.0]) && near(c[2], [700.0, 500.0]),
            "{c:?}"
        );
        // Never less than a hundredth.
        let all = t(
            0.0,
            0.0,
            1.0,
            0.0,
            Crop {
                left: 0.7,
                right: 0.7,
                ..Default::default()
            },
        )
        .kept(source);
        assert!((all[2] - 10.0).abs() < 1e-9, "{all:?}");
    }

    /// The phone's `aMovedScaledAndCroppedPictureLandsWhereItsCornersSay`, its corners (the pixels are the
    /// worker's test): white 64 × 32 in a 64 × 64 frame, half its size, a quarter right, its top half cropped.
    #[test]
    fn a_moved_scaled_and_cropped_picture_lands_where_its_corners_say() {
        let moved = t(
            0.25,
            0.0,
            0.5,
            0.0,
            Crop {
                top: 0.5,
                ..Default::default()
            },
        );
        let c = moved.corners([64.0, 32.0], [64.0, 64.0], false);
        assert!(
            near(c[0], [32.0, 32.0]) && near(c[2], [64.0, 40.0]),
            "{c:?}"
        );
    }

    /// Filling: the larger of the two ratios, the picture cropped about its middle.
    #[test]
    fn filling_covers_the_frame() {
        let c = Transform::default().corners([320.0, 180.0], [144.0, 144.0], true);
        assert!(
            near(c[0], [-56.0, 0.0]) && near(c[2], [200.0, 144.0]),
            "{c:?}"
        );
        let c = Transform::default().corners([320.0, 180.0], [144.0, 144.0], false);
        assert!(
            near(c[0], [0.0, 31.5]) && near(c[2], [144.0, 112.5]),
            "{c:?}"
        );
    }

    /// The phone's `theTransformIsSavedOnlyWhenItMovesSomething`, as the server reads it: the field kept in the
    /// item as it came, a missing key its default, none (or one that can't be read) the identity.
    #[test]
    fn the_transform_is_read_from_the_item_and_kept_as_it_came() {
        let json = r#"{"key":"a","in_s":0,"out_s":5,"transform":{"x":0.2,"crop":{"left":0.1}}}"#;
        let item: Item = serde_json::from_str(json).unwrap();
        assert_eq!(
            Transform::of(&item),
            t(
                0.2,
                0.0,
                1.0,
                0.0,
                Crop {
                    left: 0.1,
                    ..Default::default()
                }
            )
        );
        let back: serde_json::Value = serde_json::to_value(&item).unwrap();
        assert_eq!(
            back["transform"],
            serde_json::json!({"x": 0.2, "crop": {"left": 0.1}})
        );
        let plain: Item = serde_json::from_str(r#"{"key":"a","in_s":0,"out_s":5}"#).unwrap();
        assert!(Transform::of(&plain).is_identity());
        assert!(!serde_json::to_string(&plain).unwrap().contains("transform"));
        let odd: Item =
            serde_json::from_str(r#"{"key":"a","in_s":0,"out_s":5,"transform":"left"}"#).unwrap();
        assert!(Transform::of(&odd).is_identity());
    }

    #[test]
    fn a_timeline_fits_unless_it_fills() {
        let mut t = Timeline::create("T", 1);
        assert!(!fills(&t));
        t.other.insert("fill".into(), true.into());
        assert!(fills(&t));
        let back: Timeline = serde_json::from_str(&serde_json::to_string(&t).unwrap()).unwrap();
        assert!(fills(&back));
    }

    /// At its own size (a title): centred on the frame without being fitted to it, then scaled, turned and moved
    /// as any picture.
    #[test]
    fn a_picture_at_its_own_size_is_centred_then_placed() {
        let (source, frame) = ([100.0, 50.0], [1920.0, 1080.0]);
        let m = Transform::default().matrix_at(source, frame, 1.0);
        assert!(near(m.apply([0.0, 0.0]), [910.0, 515.0]));
        assert!(near(m.apply([100.0, 50.0]), [1010.0, 565.0]));
        let lower = t(-0.22, 0.3, 2.0, 90.0, Crop::default()).matrix_at(source, frame, 1.0);
        assert!(near(
            lower.apply([50.0, 25.0]),
            [960.0 - 422.4, 540.0 + 324.0]
        ));
        // Turned a quarter clockwise and doubled: its top left lands right of and above its centre.
        assert!(near(lower.apply([0.0, 0.0]), [537.6 + 50.0, 864.0 - 100.0]));
        let fitted = Transform::default().matrix(source, frame, false);
        assert_eq!(
            fitted,
            Transform::default().matrix_at(source, frame, Transform::fit(source, frame, false))
        );
    }
}
