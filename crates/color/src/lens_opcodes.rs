// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A lens correction as the DNG specification's own opcodes, for a client that renders those and not this crate's
//! knots (the phone, docs/DEVICES.md, "What an edit needs to render"). The correction is the one the lens pass
//! applies (`crate::lens::Effective`: the edit's strengths taken, and the zoom that keeps blank edges out), fitted as
//! `WarpRectilinear` (opcode 1) and `FixVignetteRadial` (opcode 3) as the DNG 1.4 specification, chapter 6,
//! defines them. Nothing here changes what the server renders; it only describes it in another form.
//!
//! Both opcodes measure the radius from the optical centre `(cx, cy)`, normalised so that 1 is the longest distance
//! from it to a corner of the image.
//!
//! - `WarpRectilinear`, per plane: the destination pixel at normalised offset `(dx, dy)` from the centre, with
//!   `r² = dx² + dy²`, is read from the centre plus `m · (f · dx + tangential, f · dy + tangential)`, where
//!   `f = kr0 + kr1 r² + kr2 r⁴ + kr3 r⁶` and `m` is the normalising distance. One plane applies to every channel;
//!   three are red, green and blue. The server's model is radial, so the tangential terms `kt0`, `kt1` are zero.
//!   Lateral chromatic aberration is red's and blue's own planes, each the green plane's reach times the channel's
//!   own ratio, as the lens pass reads them.
//! - `FixVignetteRadial`: each pixel multiplied by `1 + k0 r² + k1 r⁴ + k2 r⁶ + k3 r⁸ + k4 r¹⁰` at its own radius.
//!   The lens pass takes the gain at the radius a pixel is *read from*, so this applies to the uncorrected image,
//!   before the warp. (The pass takes green's radius for all three channels; red's and blue's own differ from it by
//!   lateral CA's ratio, a few parts in ten thousand.)
//!
//! The zoom is folded into the warp: the polynomial reads where the server's frame reads, so nothing more is scaled
//! or cropped afterwards.

use serde::{Deserialize, Serialize};

use crate::lens::{CHROMATIC, DISTORTION, Effective, VIGNETTING, oriented_center};

/// The correction as DNG opcodes, for an image of a given size and orientation.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Opcodes {
    /// The optical centre, 0…1 of the image's width and height from its top-left: both opcodes' `cx`, `cy`.
    pub center: [f64; 2],
    /// `None` when the edit corrects neither distortion nor lateral chromatic aberration.
    pub warp_rectilinear: Option<Warp>,
    /// `None` when the edit leaves vignetting alone.
    pub fix_vignette_radial: Option<Vignette>,
}

/// `WarpRectilinear`'s planes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Warp {
    /// One plane (every channel) or three (red, green, blue), each `[kr0, kr1, kr2, kr3, kt0, kt1]`.
    pub planes: Vec<[f64; 6]>,
    /// The largest distance, over the radius, between where a plane's polynomial reads and where the lens pass
    /// does, as a share of the normalising distance (radius 1): multiplied by it in pixels, it is the error in pixels.
    pub max_error: f64,
}

/// `FixVignetteRadial`'s coefficients.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Vignette {
    /// `k0 … k4`.
    pub k: [f64; 5],
    /// The largest difference, over the radius, between the polynomial's gain and the lens pass's, relative to it.
    pub max_error: f64,
}

/// Radii the polynomials are fitted at, evenly over `0 ..= 1`.
const FIT_SAMPLES: usize = 257;
/// Radii their error is measured at.
const CHECK_SAMPLES: usize = 2049;

/// `e` as DNG opcodes for an image of `frame` pixels (width, height) in the orientation `flip` (LibRaw's bits, as
/// `crate::lens::oriented_center` takes them) gives it from the sensor's. `center` is the profile's optical centre,
/// in the unoriented image (`LensProfile::center`). The radii are the same in any orientation; only the centre
/// moves.
pub fn opcodes(e: &Effective, center: [f64; 2], frame: [u32; 2], flip: i32) -> Opcodes {
    let c = oriented_center(center, flip);
    let (w, h) = (f64::from(frame[0].max(1)), f64::from(frame[1].max(1)));
    // The normalising distance, in half-diagonals (the unit of `Effective`'s radius).
    let m = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
        .iter()
        .map(|k| ((k[0] - c[0]) * w).hypot((k[1] - c[1]) * h))
        .fold(0.0, f64::max);
    let q = m / (w.hypot(h) / 2.0);
    let warp = (e.flags & (DISTORTION | CHROMATIC) != 0).then(|| {
        let reach = |plane: usize| {
            move |rho: f64| {
                let k = e.at(rho * q * e.zoom);
                let ratio = if plane == 0 { 1.0 } else { k[plane] };
                e.zoom * k[0] * ratio
            }
        };
        let planes: Vec<usize> = if e.flags & CHROMATIC != 0 {
            vec![1, 0, 2]
        } else {
            vec![0]
        };
        let mut max_error = 0.0f64;
        let planes = planes
            .into_iter()
            .map(|p| {
                let f = reach(p);
                let k = fit::<4>(|j, rho| rho.powi(2 * j as i32), &f, |rho| rho);
                let poly = |rho: f64| (0..4).map(|j| k[j] * rho.powi(2 * j as i32)).sum::<f64>();
                max_error = max_error.max(worst(|rho| rho * (poly(rho) - f(rho)).abs()));
                [k[0], k[1], k[2], k[3], 0.0, 0.0]
            })
            .collect();
        Warp { planes, max_error }
    });
    let vignette = (e.flags & VIGNETTING != 0).then(|| {
        let gain = |rho: f64| e.at(rho * q)[3];
        let k = fit::<5>(
            |j, rho| rho.powi(2 * (j as i32 + 1)),
            |rho| gain(rho) - 1.0,
            |rho| 1.0 / gain(rho).max(1e-6),
        );
        let poly = |rho: f64| {
            1.0 + (0..5)
                .map(|j| k[j] * rho.powi(2 * (j as i32 + 1)))
                .sum::<f64>()
        };
        let max_error = worst(|rho| (poly(rho) / gain(rho).max(1e-6) - 1.0).abs());
        Vignette { k, max_error }
    });
    Opcodes {
        center: c,
        warp_rectilinear: warp,
        fix_vignette_radial: vignette,
    }
}

/// The largest value of `f` over `0 ..= 1`, at `CHECK_SAMPLES` radii.
fn worst(f: impl Fn(f64) -> f64) -> f64 {
    (0..CHECK_SAMPLES)
        .map(|i| f(i as f64 / (CHECK_SAMPLES - 1) as f64))
        .fold(0.0, f64::max)
}

/// Least squares over `0 ..= 1`: the `N` coefficients of `basis(j, r)` that come nearest `target(r)`, each radius's
/// residual weighted by `weight(r)`.
fn fit<const N: usize>(
    basis: impl Fn(usize, f64) -> f64,
    target: impl Fn(f64) -> f64,
    weight: impl Fn(f64) -> f64,
) -> [f64; N] {
    let mut a = [[0.0; N]; N];
    let mut b = [0.0; N];
    for i in 0..FIT_SAMPLES {
        let r = i as f64 / (FIT_SAMPLES - 1) as f64;
        let w = weight(r).powi(2);
        let phi: [f64; N] = std::array::from_fn(|j| basis(j, r));
        let t = target(r);
        for j in 0..N {
            b[j] += w * phi[j] * t;
            for k in 0..N {
                a[j][k] += w * phi[j] * phi[k];
            }
        }
    }
    solve(a, b)
}

/// `a x = b` by Gaussian elimination with partial pivoting; zero where `a` is singular.
fn solve<const N: usize>(mut a: [[f64; N]; N], mut b: [f64; N]) -> [f64; N] {
    for col in 0..N {
        let pivot = (col..N)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap_or(col);
        if a[pivot][col].abs() < 1e-300 {
            return [0.0; N];
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..N {
            let f = a[row][col] / a[col][col];
            for k in col..N {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; N];
    for row in (0..N).rev() {
        let s: f64 = (row + 1..N).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - s) / a[row][row];
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lens::{Curve, LensProfile, R_MAX, effective};
    use crate::params::Lens;

    fn profile(center: [f64; 2]) -> LensProfile {
        let n = 97;
        LensProfile {
            id: "test".into(),
            label: "test".into(),
            center,
            // Gentle barrel, as an even polynomial: the fit should find it again.
            distortion: Some(Curve::sample(n, R_MAX, |r| {
                1.0 - 0.04 * r * r + 0.01 * r.powi(4)
            })),
            ca_red: Some(Curve::sample(n, R_MAX, |r| 1.0 + 0.0004 * r * r)),
            ca_blue: Some(Curve::sample(n, R_MAX, |r| 1.0 - 0.0003 * r * r)),
            vignetting: Some(Curve::sample(n, R_MAX, |r| {
                1.0 + 0.6 * r * r + 0.2 * r.powi(4)
            })),
            required: false,
        }
    }

    /// Where the polynomials read, against where the lens pass does, for a centred and an off-centre axis: within a
    /// few ten-thousandths of the radius, and the gain within a few in ten thousand.
    #[test]
    fn the_polynomials_read_where_the_lens_pass_does() {
        for center in [[0.5, 0.5], [0.46, 0.53]] {
            let p = profile(center);
            let (w, h) = (6000u32, 4000u32);
            let e = effective(&p, &Lens::default(), f64::from(w) / f64::from(h));
            let o = opcodes(&e, center, [w, h], 0);
            let warp = o.warp_rectilinear.as_ref().unwrap();
            assert_eq!(warp.planes.len(), 3);
            assert!(warp.max_error < 2e-4, "{center:?}: {}", warp.max_error);
            let v = o.fix_vignette_radial.as_ref().unwrap();
            assert!(v.max_error < 1e-3, "{center:?}: {}", v.max_error);
            // A corner pixel, read through the green plane, lands where the lens pass reads it.
            let c = [center[0] * f64::from(w), center[1] * f64::from(h)];
            let corner = [0.0, 0.0];
            let d = [corner[0] - c[0], corner[1] - c[1]];
            let m = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]
                .iter()
                .map(|k| (k[0] * f64::from(w) - c[0]).hypot(k[1] * f64::from(h) - c[1]))
                .fold(0.0, f64::max);
            let rho = d[0].hypot(d[1]) / m;
            let g = warp.planes[1];
            let f = g[0] + g[1] * rho.powi(2) + g[2] * rho.powi(4) + g[3] * rho.powi(6);
            let hd = f64::from(w).hypot(f64::from(h)) / 2.0;
            let u = [d[0] / hd * e.zoom, d[1] / hd * e.zoom];
            let s = e.source(u);
            let (want, got) = (
                [c[0] + s[0] * hd, c[1] + s[1] * hd],
                [c[0] + d[0] * f, c[1] + d[1] * f],
            );
            assert!(
                (want[0] - got[0]).hypot(want[1] - got[1]) < 1.0,
                "{center:?}: {want:?} against {got:?}"
            );
        }
    }

    /// Off, nothing; distortion alone is one plane; the centre follows the orientation.
    #[test]
    fn what_the_edit_leaves_off_is_absent() {
        let p = profile([0.4, 0.5]);
        let off = Lens {
            distortion: 0.0,
            lateral_ca: 0.0,
            vignetting: 0.0,
            ..Default::default()
        };
        let o = opcodes(&effective(&p, &off, 1.5), p.center, [300, 200], 0);
        assert!(o.warp_rectilinear.is_none() && o.fix_vignette_radial.is_none());
        let only = Lens {
            lateral_ca: 0.0,
            vignetting: 0.0,
            ..Default::default()
        };
        let o = opcodes(&effective(&p, &only, 1.5), p.center, [200, 300], 6);
        assert_eq!(o.warp_rectilinear.unwrap().planes.len(), 1);
        assert!(o.fix_vignette_radial.is_none());
        assert!((o.center[0] - 0.5).abs() < 1e-12 && (o.center[1] - 0.4).abs() < 1e-12);
    }
}
