// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! How far two renderings of the same develop may differ and still count as the same picture: the bounds the
//! parity harness holds the browser to (`tonality-dev parity`, crates/devtools/src/parity.rs; CLAUDE.md,
//! "Conventions"), and that the phone holds its own develop to. They are here, in the crate every side depends on,
//! so the contract with the phone (`contract/server/pipeline.json`, written by the worker's `contract` test) reads
//! them from the code rather than from a copy.

/// The mean ΔE2000 over a rendered frame, at most.
pub const MEAN_LIMIT: f32 = 0.5;
/// The 99th percentile of ΔE2000 over a rendered frame, at most.
pub const P99_LIMIT: f32 = 2.0;

/// How the harness measures: the two pictures' linear Rec.2020, unclamped, taken to XYZ (D65) and CIE L*a*b* in
/// f64 (`lab`), the difference CIEDE2000 as Sharma, Wu and Dalal (2005) write it (`ciede2000`), and the 99th
/// percentile the value at `p99_index` of the sorted differences. The phone's harness is the same
/// (`ColorScience/Lab.swift`, `DeltaE.swift`, `PictureDifference` in its ingest tests), so the same two pictures
/// measure the same on both sides. The names are in `contract/server/pipeline.json` (`parity`).
pub const LAB: &str = "rec2020-d65-unclamped";
pub const DELTA_E: &str = "ciede2000-sharma2005";
pub const P99_INDEX: &str = "ceil";

/// The index of the 99th percentile in `n` sorted values: `ceil(0.99 n) − 1`, held inside the slice.
pub fn p99_index(n: usize) -> usize {
    ((n as f64 * 0.99).ceil() as usize).clamp(1, n.max(1)) - 1
}

/// CIE 1976 L*a*b* (CIE 15:2004, the exact rational constants) of a linear Rec.2020 colour, relative to D65:
/// `mat::XYZ_TO_REC2020`'s inverse, then the white `mat::D65`'s XYZ. Nothing is clamped: a channel past 1 or
/// below 0 counts as the difference it makes.
pub fn lab(rec2020: [f64; 3]) -> [f64; 3] {
    use crate::mat;
    use std::sync::OnceLock;
    static TO_XYZ: OnceLock<mat::M3> = OnceLock::new();
    let to_xyz = TO_XYZ.get_or_init(|| mat::inverse(&mat::XYZ_TO_REC2020));
    let xyz = mat::apply(to_xyz, &rec2020);
    let white = mat::xy_to_xyz(mat::D65);
    const EPSILON: f64 = 216.0 / 24389.0;
    const KAPPA: f64 = 24389.0 / 27.0;
    let f = |t: f64| {
        if t > EPSILON {
            t.cbrt()
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (
        f(xyz[0] / white[0]),
        f(xyz[1] / white[1]),
        f(xyz[2] / white[2]),
    );
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// ΔE00 between two L*a*b* colours, kL = kC = kH = 1: Sharma, Wu and Dalal (2005), "The CIEDE2000
/// Color-Difference Formula: Implementation Notes, Supplementary Test Data, and Mathematical Observations",
/// step by step as the paper numbers them.
pub fn ciede2000(c1: [f64; 3], c2: [f64; 3]) -> f64 {
    let pow25_7 = 6_103_515_625.0; // 25⁷
    let deg = std::f64::consts::PI / 180.0;
    let [l1, a1, b1] = c1;
    let [l2, a2, b2] = c2;

    let c_star1 = a1.hypot(b1);
    let c_star2 = a2.hypot(b2);
    let c_bar7 = ((c_star1 + c_star2) / 2.0).powi(7);
    let g = 0.5 * (1.0 - (c_bar7 / (c_bar7 + pow25_7)).sqrt());

    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let cp1 = a1p.hypot(b1);
    let cp2 = a2p.hypot(b2);

    let hue = |b: f64, a: f64| {
        if a == 0.0 && b == 0.0 {
            return 0.0;
        }
        let h = b.atan2(a) / deg;
        if h < 0.0 { h + 360.0 } else { h }
    };
    let hp1 = hue(b1, a1p);
    let hp2 = hue(b2, a2p);

    let d_l = l2 - l1;
    let d_c = cp2 - cp1;
    let chroma_product = cp1 * cp2;
    let mut dh = 0.0;
    if chroma_product != 0.0 {
        dh = hp2 - hp1;
        if dh > 180.0 {
            dh -= 360.0;
        } else if dh < -180.0 {
            dh += 360.0;
        }
    }
    let d_h = 2.0 * chroma_product.sqrt() * (dh / 2.0 * deg).sin();

    let l_bar = (l1 + l2) / 2.0;
    let c_bar_p = (cp1 + cp2) / 2.0;
    let mut h_bar = hp1 + hp2;
    if chroma_product != 0.0 {
        if (hp1 - hp2).abs() <= 180.0 {
            h_bar /= 2.0;
        } else {
            h_bar = if h_bar < 360.0 {
                (h_bar + 360.0) / 2.0
            } else {
                (h_bar - 360.0) / 2.0
            };
        }
    }

    let t = 1.0 - 0.17 * ((h_bar - 30.0) * deg).cos()
        + 0.24 * (2.0 * h_bar * deg).cos()
        + 0.32 * ((3.0 * h_bar + 6.0) * deg).cos()
        - 0.20 * ((4.0 * h_bar - 63.0) * deg).cos();
    let d_theta = 30.0 * (-((h_bar - 275.0) / 25.0).powi(2)).exp();
    let c_bar_p7 = c_bar_p.powi(7);
    let r_c = 2.0 * (c_bar_p7 / (c_bar_p7 + pow25_7)).sqrt();
    let l_off = (l_bar - 50.0) * (l_bar - 50.0);
    let s_l = 1.0 + 0.015 * l_off / (20.0 + l_off).sqrt();
    let s_c = 1.0 + 0.045 * c_bar_p;
    let s_h = 1.0 + 0.015 * c_bar_p * t;
    let r_t = -(2.0 * d_theta * deg).sin() * r_c;

    let l = d_l / s_l;
    let c = d_c / s_c;
    let h = d_h / s_h;
    (l * l + c * c + h * h + r_t * c * h).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sharma, Wu and Dalal's supplementary test data (2005, table 1): pairs 1, 7, 10, 13, 17, 25 and 34, each
    /// ΔE00 to the four decimals the paper prints. The pairs cover the hue-difference wrap, the a' scaling near
    /// grey, the 275° rotation term and a near-neutral.
    #[test]
    fn ciede2000_is_sharmas() {
        let pairs = [
            ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
            ([50.0, 0.0, 0.0], [50.0, -1.0, 2.0], 2.3669),
            ([50.0, 2.5, 0.0], [50.0, 0.0, -2.5], 4.3065),
            ([50.0, 2.5, 0.0], [50.0, 3.1736, 0.5854], 1.0),
            ([50.0, 2.5, 0.0], [73.0, 25.0, -18.0], 27.1492),
            (
                [60.2574, -34.0099, 36.2677],
                [60.4626, -34.1751, 39.4387],
                1.2644,
            ),
            (
                [2.0776, 0.0795, -1.1350],
                [0.9033, -0.0636, -0.5514],
                0.9082,
            ),
        ];
        for (a, b, want) in pairs {
            let got = ciede2000(a, b);
            assert!((got - want).abs() < 5e-5, "{a:?} {b:?}: {got} for {want}");
            let back = ciede2000(b, a);
            assert!((back - want).abs() < 5e-5, "{b:?} {a:?}: {back} for {want}");
        }
        assert_eq!(ciede2000([50.0, 0.0, 0.0], [50.0, 0.0, 0.0]), 0.0);
    }

    /// White is L* 100 and neutral (Rec.2020's white is D65); grey is where CIE puts it; and nothing is clamped:
    /// a channel past 1 is a difference, one below 0 a number.
    #[test]
    fn lab_is_rec2020_d65_unclamped() {
        let w = lab([1.0, 1.0, 1.0]);
        assert!((w[0] - 100.0).abs() < 1e-6, "{w:?}");
        assert!(w[1].abs() < 1e-3 && w[2].abs() < 1e-3, "{w:?}");
        let g = lab([0.18, 0.18, 0.18]);
        assert!((g[0] - 49.496).abs() < 1e-2, "{g:?}");
        assert!(ciede2000(lab([1.2, 1.0, 1.0]), lab([1.0, 1.0, 1.0])) > 1.0);
        assert_eq!(lab([0.0, 0.0, 0.0])[0], 0.0);
        let below = lab([-0.01, 0.0, 0.0]);
        assert!(below.iter().all(|v| v.is_finite()), "{below:?}");
    }

    #[test]
    fn p99_is_the_ceiling_index() {
        assert_eq!(p99_index(1), 0);
        assert_eq!(p99_index(100), 98);
        assert_eq!(p99_index(101), 99);
        assert_eq!(p99_index(1000), 989);
        assert_eq!(p99_index(1001), 990);
        assert_eq!(p99_index(0), 0);
    }
}
