// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The light a frame holds, as the develop takes it: linear Rec. 2020, display-referred, 1 the reference white. For
//! HLG and PQ that white is 203 cd/m², where ITU-R BT.2408 places graphics white and an SDR picture's white; for SDR
//! it is the picture's own white, so SDR footage sits at 203 cd/m² in an HLG render (docs/VIDEO.md, "Open
//! questions"). The reference for `shaders/video/transfer.wgsl`, which the GPU runs; the tests hold the two together.
//!
//! The formulas are ITU-R BT.2100's (HLG's OETF and OOTF, PQ's EOTF) and BT.1886's, from the Recommendations.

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

/// PQ's EOTF: the signal → cd/m² (0…10000), then relative to reference white.
pub fn pq_to_linear(e: f64) -> f64 {
    const M1: f64 = 2610.0 / 16384.0;
    const M2: f64 = 2523.0 / 4096.0 * 128.0;
    const C1: f64 = 3424.0 / 4096.0;
    const C2: f64 = 2413.0 / 4096.0 * 32.0;
    const C3: f64 = 2392.0 / 4096.0 * 32.0;
    let p = e.max(0.0).powf(1.0 / M2);
    10000.0 * ((p - C1).max(0.0) / (C2 - C3 * p)).powf(1.0 / M1) / REFERENCE_WHITE
}

/// BT.1886's EOTF on a display with a black of zero: a power of 2.4. SDR's white is reference white.
pub fn sdr_to_linear(e: f64) -> f64 {
    e.max(0.0).powf(2.4)
}

/// A pixel of `colour`, R'G'B' 0…1, → the develop's light. `None` for what the develop can't take yet.
pub fn to_linear(colour: Colour, rgb: [f64; 3]) -> Option<[f64; 3]> {
    Some(match colour {
        Colour::Hlg => hlg_to_linear(rgb),
        Colour::Pq => rgb.map(pq_to_linear),
        Colour::Sdr => rgb.map(sdr_to_linear),
        _ => return None,
    })
}

/// The number `shaders/video/transfer.wgsl` knows each colour by (`VideoParams::transfer`).
pub fn code(colour: Colour) -> Option<u32> {
    match colour {
        Colour::Sdr => Some(1),
        Colour::Hlg => Some(2),
        Colour::Pq => Some(3),
        _ => None,
    }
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

    /// The BT.2087 matrix keeps white.
    #[test]
    fn bt709_white_is_white() {
        for row in BT709_TO_BT2020 {
            assert!((row.iter().sum::<f64>() - 1.0).abs() < 1e-5);
        }
    }
}
