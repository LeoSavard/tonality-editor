// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The light a frame holds, as the develop takes it: linear Rec. 2020, display-referred, 1 the reference white. For
//! HLG and PQ that white is 203 cd/m², where ITU-R BT.2408 places graphics white and an SDR picture's white; for SDR
//! it is the picture's own white, so SDR footage sits at 203 cd/m² in an HLG render (docs/VIDEO.md, "Open
//! questions"). The reference for `shaders/video/transfer.wgsl`, which the GPU runs; the tests hold the two together.
//!
//! The formulas are ITU-R BT.2100's (HLG's OETF and OOTF, PQ's EOTF) and BT.1886's, from the Recommendations; Apple
//! Log's is Apple's (the Apple Log Profile white paper, 2023, whose curve Apple Log 2's of 2025 keeps). Log footage
//! is scene light: 1 is a white of 100 % reflectance, taken as the reference white, as BT.2408 places diffuse white
//! (module `video-formats`).

use crate::media::Colour;

/// Reference white, cd/m² (ITU-R BT.2408).
pub const REFERENCE_WHITE: f64 = 203.0;
/// The HLG display the develop renders for: its nominal peak, cd/m² (BT.2100's reference, and the phone's).
pub const HLG_PEAK: f64 = 1000.0;
/// What an HLG screen holds above reference white: the develop's headroom for an HLG render.
pub const HLG_HEADROOM: f64 = HLG_PEAK / REFERENCE_WHITE;

/// BT.2100's HLG constants.
const A: f64 = 0.178_832_77;
const B: f64 = 1.0 - 4.0 * A;
const C: f64 = 0.559_910_73;

/// HLG's system gamma for a display of `peak` cd/m² (BT.2100, note 5f): 1.2 at 1000.
pub fn hlg_gamma(peak: f64) -> f64 {
    1.2 + 0.42 * (peak / 1000.0).log10()
}

/// BT.2020's luminance weights, for HLG's OOTF.
const LUMA: [f64; 3] = [0.2627, 0.6780, 0.0593];

/// HLG's inverse OETF: the signal (0…1) → scene light (0…1).
pub fn hlg_inverse_oetf(e: f64) -> f64 {
    if e <= 0.5 {
        e * e / 3.0
    } else {
        (((e - C) / A).exp() + B) / 12.0
    }
}

/// HLG's OETF: scene light (0…1) → the signal.
pub fn hlg_oetf(l: f64) -> f64 {
    let l = l.max(0.0);
    if l <= 1.0 / 12.0 {
        (3.0 * l).sqrt()
    } else {
        A * (12.0 * l - B).ln() + C
    }
}

/// An HLG pixel, R'G'B', → display light relative to reference white, on the `HLG_PEAK` display (OOTF).
pub fn hlg_to_linear(rgb: [f64; 3]) -> [f64; 3] {
    let e = rgb.map(hlg_inverse_oetf);
    let ys = LUMA[0] * e[0] + LUMA[1] * e[1] + LUMA[2] * e[2];
    let gain = HLG_PEAK * ys.max(0.0).powf(hlg_gamma(HLG_PEAK) - 1.0) / REFERENCE_WHITE;
    e.map(|c| c * gain)
}

/// Display light relative to reference white → HLG R'G'B' for the `HLG_PEAK` display (inverse OOTF, then OETF).
pub fn linear_to_hlg(rgb: [f64; 3]) -> [f64; 3] {
    let f = rgb.map(|c| (c * REFERENCE_WHITE / HLG_PEAK).max(0.0));
    let yd = LUMA[0] * f[0] + LUMA[1] * f[1] + LUMA[2] * f[2];
    if yd <= 0.0 {
        return [0.0; 3];
    }
    let gamma = hlg_gamma(HLG_PEAK);
    let ys = yd.powf(1.0 / gamma);
    let gain = ys.powf(1.0 - gamma);
    f.map(|c| hlg_oetf((c * gain).min(1.0)))
}

/// PQ's EOTF: the signal → cd/m² (0…10000), then relative to reference white (the colour crate's, which a still's
/// decoding shares).
pub use tonality_color::camera::{linear_to_pq, pq_to_linear};

/// BT.1886's EOTF on a display with a black of zero: a power of 2.4. SDR's white is reference white.
pub fn sdr_to_linear(e: f64) -> f64 {
    e.max(0.0).powf(2.4)
}

/// Apple Log's constants, as the white paper names them: below `R_T` a parabola from `R_0`, above it a log.
const LOG_R0: f64 = -0.056_410_88;
const LOG_RT: f64 = 0.01;
const LOG_C: f64 = 47.287_112_36;
const LOG_B: f64 = 0.009_640_52;
const LOG_GAMMA: f64 = 0.085_504_79;
const LOG_BETA: f64 = 0.693_369_45;

/// Apple Log's encoding: scene light (0.18 a grey card) → the signal.
pub fn apple_log_encode(r: f64) -> f64 {
    if r >= LOG_RT {
        LOG_GAMMA * (r + LOG_B).log2() + LOG_BETA
    } else if r >= LOG_R0 {
        LOG_C * (r - LOG_R0) * (r - LOG_R0)
    } else {
        0.0
    }
}

/// Apple Log's decoding: the signal → scene light, 1 a white of 100 % reflectance.
pub fn apple_log_to_linear(p: f64) -> f64 {
    let pt = LOG_C * (LOG_RT - LOG_R0) * (LOG_RT - LOG_R0);
    if p >= pt {
        (2f64).powf((p - LOG_BETA) / LOG_GAMMA) - LOG_B
    } else {
        (p.max(0.0) / LOG_C).sqrt() + LOG_R0
    }
}

/// A pixel of `colour`, R'G'B' 0…1, → the develop's light, still in the footage's primaries (`to_work` takes them
/// to Rec. 2020). `None` for what the develop can't take (the log curves without module `video-formats`).
pub fn to_linear(colour: Colour, rgb: [f64; 3]) -> Option<[f64; 3]> {
    code(colour)?;
    Some(match colour {
        Colour::Hlg => hlg_to_linear(rgb),
        Colour::Pq => rgb.map(pq_to_linear),
        Colour::Sdr => rgb.map(sdr_to_linear),
        Colour::AppleLog | Colour::AppleLog2 => rgb.map(apple_log_to_linear),
        _ => return None,
    })
}

/// The number `shaders/video/transfer.wgsl` knows each colour by (`VideoParams::transfer`): Apple Log's curve (both
/// of them) with module `video-formats` only.
pub fn code(colour: Colour) -> Option<u32> {
    match colour {
        Colour::Sdr => Some(1),
        Colour::Hlg => Some(2),
        Colour::Pq => Some(3),
        Colour::AppleLog | Colour::AppleLog2 if cfg!(feature = "formats") => Some(4),
        _ => None,
    }
}

/// The footage's primaries → Rec. 2020, the working space's: BT.709's for SDR, Apple Wide Gamut's for Apple Log 2,
/// none for the rest (BT.2020 already).
pub fn to_work(colour: Colour) -> [[f64; 3]; 3] {
    match colour {
        Colour::Sdr => BT709_TO_BT2020,
        Colour::AppleLog2 => awg_to_bt2020(),
        _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    }
}

/// Apple Wide Gamut, Apple Log 2's primaries (the Apple Log 2 white paper, 2025), with D65 white.
pub const AWG_PRIMARIES: [[f64; 2]; 3] = [[0.725, 0.301], [0.221, 0.814], [0.068, -0.076]];
/// BT.2020's primaries.
pub const BT2020_PRIMARIES: [[f64; 2]; 3] = [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046]];

/// Apple Wide Gamut → BT.2020, both D65: through XYZ, no adaptation.
pub fn awg_to_bt2020() -> [[f64; 3]; 3] {
    use tonality_color::mat;
    mat::mul(
        &mat::inverse(&mat::rgb_to_xyz(BT2020_PRIMARIES, mat::D65)),
        &mat::rgb_to_xyz(AWG_PRIMARIES, mat::D65),
    )
}

/// BT.709 primaries → BT.2020, for SDR footage: the working space is Rec. 2020 (ITU-R BT.2087's matrix).
pub const BT709_TO_BT2020: [[f64; 3]; 3] = [
    [0.627_404, 0.329_283, 0.043_313],
    [0.069_097, 0.919_541, 0.011_362],
    [0.016_391, 0.088_013, 0.895_595],
];

#[cfg(test)]
mod tests {
    use super::*;

    /// BT.2408: HLG's 75 % signal is reference white, 203 cd/m², on a 1000 cd/m² display.
    #[test]
    fn hlg_reference_white_is_one() {
        let w = hlg_to_linear([0.75; 3]);
        assert!((w[0] - 1.0).abs() < 2e-3, "{w:?}");
        let peak = hlg_to_linear([1.0; 3]);
        assert!((peak[0] - HLG_HEADROOM).abs() < 1e-6, "{peak:?}");
    }

    #[test]
    fn hlg_round_trips() {
        for rgb in [
            [0.75, 0.5, 0.2],
            [0.1, 0.1, 0.1],
            [1.0, 0.9, 0.95],
            [0.3, 0.6, 0.02],
        ] {
            let back = linear_to_hlg(hlg_to_linear(rgb));
            for k in 0..3 {
                assert!((back[k] - rgb[k]).abs() < 1e-7, "{rgb:?} → {back:?}");
            }
        }
        assert!((hlg_oetf(hlg_inverse_oetf(0.3)) - 0.3).abs() < 1e-12);
    }

    /// PQ: 0.58 is about 203 cd/m² (BT.2408's reference white in PQ is a signal of 58 %).
    #[test]
    fn pq_reference_white() {
        assert!(
            (pq_to_linear(0.58) - 1.0).abs() < 0.02,
            "{}",
            pq_to_linear(0.58)
        );
        assert!((pq_to_linear(1.0) * REFERENCE_WHITE - 10000.0).abs() < 1e-6);
    }

    /// Apple Log: a grey card is 0.4883 (colour-science's check value of the white paper's curve), a 90 % white 0.682,
    /// twelve times it the top of the signal; out and back in, a value is kept on both pieces of the curve.
    #[test]
    fn apple_log_grey_and_white() {
        assert!(
            (apple_log_encode(0.18) - 0.488_272_4).abs() < 1e-6,
            "{}",
            apple_log_encode(0.18)
        );
        assert!(
            (apple_log_encode(0.90) - 0.6817).abs() < 1e-3,
            "{}",
            apple_log_encode(0.9)
        );
        assert!(
            (apple_log_to_linear(1.0) - 12.0).abs() < 0.1,
            "{}",
            apple_log_to_linear(1.0)
        );
        for r in [-0.05, -0.01, 0.0, 0.005, 0.01, 0.18, 1.0, 8.0] {
            let back = apple_log_to_linear(apple_log_encode(r));
            assert!((back - r).abs() < 1e-9, "{r} → {back}");
        }
        assert!((apple_log_to_linear(0.0) - LOG_R0).abs() < 1e-12);
    }

    /// Apple Wide Gamut's primaries, taken to ACES 2065-1 by Bradford, are the ACES configuration's own matrix for
    /// Apple Log 2 (OpenColorIO-Config-ACES): the primaries are the white paper's. To BT.2020, white stays white.
    #[test]
    fn apple_wide_gamut() {
        use tonality_color::mat;
        let ap0 = mat::rgb_to_xyz(
            [[0.7347, 0.2653], [0.0, 1.0], [0.0001, -0.0770]],
            mat::ACES_WHITE,
        );
        let to_aces = mat::mul(
            &mat::inverse(&ap0),
            &mat::mul(
                &mat::bradford(mat::D65, mat::ACES_WHITE),
                &mat::rgb_to_xyz(AWG_PRIMARIES, mat::D65),
            ),
        );
        let ocio = [
            [
                0.694_961_049_318_096,
                0.241_405_268_785_364,
                0.063_633_681_896_54,
            ],
            [
                0.047_362_746_414_932_5,
                1.004_295_925_054_28,
                -0.051_658_671_469_215_8,
            ],
            [
                -0.021_989_789_359_883,
                -0.028_989_104_971_474_3,
                1.050_978_894_331_36,
            ],
        ];
        for i in 0..3 {
            for j in 0..3 {
                assert!((to_aces[i][j] - ocio[i][j]).abs() < 1e-6, "{to_aces:?}");
            }
        }
        for row in awg_to_bt2020() {
            assert!((row.iter().sum::<f64>() - 1.0).abs() < 1e-9, "{row:?}");
        }
        let m = awg_to_bt2020();
        assert!(
            (m[0][0] - 1.028_101).abs() < 1e-5 && (m[1][1] - 1.170_850).abs() < 1e-5,
            "{m:?}"
        );
    }

    /// The log curves are read with module `video-formats` only.
    #[test]
    fn log_needs_the_module() {
        assert_eq!(code(Colour::AppleLog).is_some(), cfg!(feature = "formats"));
        assert_eq!(code(Colour::AppleLog2).is_some(), cfg!(feature = "formats"));
        assert_eq!(code(Colour::ProResRaw), None);
    }

    /// The BT.2087 matrix keeps white.
    #[test]
    fn bt709_white_is_white() {
        for row in BT709_TO_BT2020 {
            assert!((row.iter().sum::<f64>() - 1.0).abs() < 1e-5);
        }
    }
}
