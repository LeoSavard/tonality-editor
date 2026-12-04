// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The colour arithmetic the fit stands on, from Tonalité's own constants (`tonality_color::camera::SourceSpace`,
//! `tonality_color::mat`) so the tool can never drift from the editor: a camera JPEG's encoded values to linear
//! Display P3, the space the tables are fitted in (the LUT tool's `LutSpace::DisplayP3`: P3 primaries, D65, the
//! sRGB curve), and OKLab for the distances reported.

use tonality_color::camera::SourceSpace;
use tonality_color::mat;

/// From a camera JPEG's space (sRGB or Adobe RGB, linear) to linear Display P3.
pub fn to_p3(space: SourceSpace) -> [[f32; 3]; 3] {
    let p3 = SourceSpace::DisplayP3.xyz_to_rgb();
    let from = mat::inverse(&space.xyz_to_rgb());
    let m = mat::mul(&p3, &from);
    m.map(|r| r.map(|v| v as f32))
}

pub fn apply(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Linear → the sRGB curve (the encoding of `LutSpace::DisplayP3`), clamped to 0…1 as a table's domain is.
pub fn encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// The sRGB curve's inverse.
pub fn decode(v: f32) -> f32 {
    SourceSpace::DisplayP3.decode(v)
}

/// Linear Display P3 → OKLab (Ottosson, 2020; through XYZ).
pub fn oklab_p3(rgb: [f32; 3]) -> [f32; 3] {
    // P3 → XYZ → OKLab's LMS, composed once.
    static M: std::sync::OnceLock<[[f32; 3]; 3]> = std::sync::OnceLock::new();
    let m = M.get_or_init(|| {
        let xyz = mat::inverse(&SourceSpace::DisplayP3.xyz_to_rgb());
        const XYZ_TO_LMS: mat::M3 = [
            [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
            [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
            [0.048_200_301_2, 0.264_366_269_1, 0.633_851_707_0],
        ];
        mat::mul(&XYZ_TO_LMS, &xyz).map(|r| r.map(|v| v as f32))
    });
    let lms = apply(m, rgb).map(|v| v.max(0.0).cbrt());
    [
        0.210_454_26 * lms[0] + 0.793_617_8 * lms[1] - 0.004_072_047 * lms[2],
        1.977_998_5 * lms[0] - 2.428_592_2 * lms[1] + 0.450_593_7 * lms[2],
        0.025_904_037 * lms[0] + 0.782_771_77 * lms[1] - 0.808_675_77 * lms[2],
    ]
}

/// The distance reported everywhere: OKLab ΔE ×100 between two P3-encoded colours.
pub fn delta_e(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (la, lb) = (oklab_p3(a.map(decode)), oklab_p3(b.map(decode)));
    100.0 * ((la[0] - lb[0]).powi(2) + (la[1] - lb[1]).powi(2) + (la[2] - lb[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_white_and_primaries_land_where_p3_says() {
        let m = to_p3(SourceSpace::Srgb);
        // White stays white (both D65).
        let w = apply(&m, [1.0, 1.0, 1.0]);
        assert!(w.iter().all(|v| (v - 1.0).abs() < 1e-4), "{w:?}");
        // sRGB red inside P3: the published matrix's first column is (0.8225, 0.0332, 0.0171).
        let r = apply(&m, [1.0, 0.0, 0.0]);
        assert!(
            (r[0] - 0.8225).abs() < 2e-3
                && (r[1] - 0.0332).abs() < 2e-3
                && (r[2] - 0.0171).abs() < 2e-3,
            "{r:?}"
        );
    }

    #[test]
    fn adobe_green_is_outside_p3() {
        // Adobe RGB's green lies beyond P3's toward cyan-green: in P3 it needs a negative red.
        let g = apply(&to_p3(SourceSpace::AdobeRgb), [0.0, 1.0, 0.0]);
        assert!(g[0] < -0.1 && g[1] > 0.9, "{g:?}");
    }

    #[test]
    fn the_curve_round_trips_and_oklab_white_is_l1() {
        for v in [0.0, 0.002, 0.18, 0.5, 1.0] {
            assert!((decode(encode(v)) - v).abs() < 1e-5);
        }
        let w = oklab_p3([1.0, 1.0, 1.0]);
        assert!(
            (w[0] - 1.0).abs() < 2e-3 && w[1].abs() < 2e-3 && w[2].abs() < 2e-3,
            "{w:?}"
        );
        assert!(delta_e([0.5, 0.5, 0.5], [0.5, 0.5, 0.5]) < 1e-4);
    }
}
