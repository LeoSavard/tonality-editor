// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The constants of the GPU ingest (`shaders/ingest/*.wgsl`: normalisation, RCD demosaic, highlight
//! reconstruction), named here so the contract with the phone (`contract/server/pipeline.json`, `ingest`) reads them
//! from the code and a test holds each shader to its literal. The shaders are what render; these are their twins,
//! and `the_ingest_shaders_have_these_constants` says where each one is written.

/// Highlight reconstruction never draws a value more than this many times the clip level (`common.wgsl`).
pub const HILITE_HEADROOM: f64 = 16.0;
/// The binomial kernel the highlight pyramid reduces and assembles with (`hilite_reduce.wgsl`,
/// `hilite_assemble.wgsl`), summing to 1.
pub const HILITE_PYRAMID_WEIGHTS: [f64; 5] =
    [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
/// How far the estimate of what clipped is drawn toward neutral (`IngestParams::desat`, read by
/// `hilite_reduce.wgsl` as `P.desat`).
pub const DESATURATION: f64 = 0.3;
/// Below this share of the clip level a sample is measured, not clipped, when the pyramid is doubled back
/// (`hilite_doub.wgsl`).
pub const SOFT_WHITE: f64 = 0.97;
/// The reduce's desaturation rises with a tap's brightness over the clip level, between these shares of it, and
/// with its saturation, between these; its strength is `REDUCE_GAIN × desat⁴` (`hilite_reduce.wgsl`).
pub const REDUCE_LUMA_EDGES: [f64; 2] = [0.2, 1.0];
pub const REDUCE_SATURATION_EDGES: [f64; 2] = [0.15, 0.9];
pub const REDUCE_GAIN: f64 = 5.0;
/// How fast the fine level takes over from the upsampled coarse one as its alpha rises (`hilite_assemble.wgsl`).
pub const ASSEMBLE_ALPHA_GAIN: f64 = 4.0;
/// RCD's guard against a zero gradient or variance (`rcd_green.wgsl`, `rcd_rb_green.wgsl`, `rcd_rb_diag.wgsl`,
/// `rcd_conv.wgsl`), and the low-pass's floor (`rcd_conv.wgsl`).
pub const RCD_EPSILON: f64 = 1e-5;
pub const RCD_LOW_PASS_EPSILON: f64 = 1e-6;
/// The ceilings RCD's green estimate and its red and blue are held under, in the sensor's 16-bit units.
pub const RCD_CLAMP: [f64; 2] = [65534.0, 65535.0];
/// A Bayer sample more than this many times its four same-colour neighbours' largest, above this level and under
/// the clip, is a hot pixel and takes their mean (`normalize.wgsl`).
pub const HOT_PIXEL_RATIO: f64 = 4.0;
pub const HOT_PIXEL_FLOOR: f64 = 0.05;

#[cfg(test)]
mod tests {
    use super::*;

    /// Each shader writes the constant above as the literal this builds from it.
    #[test]
    fn the_ingest_shaders_have_these_constants() {
        let common = include_str!("../../../shaders/ingest/common.wgsl");
        let reduce = include_str!("../../../shaders/ingest/hilite_reduce.wgsl");
        let assemble = include_str!("../../../shaders/ingest/hilite_assemble.wgsl");
        let doub = include_str!("../../../shaders/ingest/hilite_doub.wgsl");
        let green = include_str!("../../../shaders/ingest/rcd_green.wgsl");
        let rb_green = include_str!("../../../shaders/ingest/rcd_rb_green.wgsl");
        let rb_diag = include_str!("../../../shaders/ingest/rcd_rb_diag.wgsl");
        let conv = include_str!("../../../shaders/ingest/rcd_conv.wgsl");
        let normalize = include_str!("../../../shaders/ingest/normalize.wgsl");

        let kernel = format!(
            "const W = array<f32, 5>({});",
            HILITE_PYRAMID_WEIGHTS
                .iter()
                .map(|w| format!("{:?} / 16.0", w * 16.0))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let [lo, hi] = REDUCE_LUMA_EDGES;
        let [slo, shi] = REDUCE_SATURATION_EDGES;
        let [green_cap, rb_cap] = RCD_CLAMP;
        let holds: [(&str, &str, String); 14] = [
            (
                "common.wgsl",
                common,
                format!("const HILITE_HEADROOM = {HILITE_HEADROOM:?};"),
            ),
            ("hilite_reduce.wgsl", reduce, kernel.clone()),
            ("hilite_assemble.wgsl", assemble, kernel),
            (
                "hilite_doub.wgsl",
                doub,
                format!("let softw = {SOFT_WHITE} * white;"),
            ),
            (
                "hilite_reduce.wgsl",
                reduce,
                format!("smoothstep({lo}, {hi:?}, max(rgb.r, max(rgb.g, rgb.b)) / white)"),
            ),
            (
                "hilite_reduce.wgsl",
                reduce,
                format!("smoothstep({slo}, {shi}, sat)"),
            ),
            (
                "hilite_reduce.wgsl",
                reduce,
                format!("clamp({REDUCE_GAIN:?} * ds * ds * s * t, 0.0, 1.0)"),
            ),
            (
                "hilite_assemble.wgsl",
                assemble,
                format!("clamp({ASSEMBLE_ALPHA_GAIN:?} * fine4.a, 0.0, 1.0)"),
            ),
            (
                "rcd_green.wgsl",
                green,
                format!("let eps = {RCD_EPSILON:e};"),
            ),
            (
                "rcd_rb_green.wgsl",
                rb_green,
                format!("let eps = {RCD_EPSILON:e};"),
            ),
            (
                "rcd_rb_diag.wgsl",
                rb_diag,
                format!("let eps = {RCD_EPSILON:e};"),
            ),
            (
                "rcd_conv.wgsl",
                conv,
                format!("max({RCD_LOW_PASS_EPSILON:e}, lp)"),
            ),
            ("rcd_green.wgsl", green, format!("0.0, {green_cap:?})")),
            (
                "normalize.wgsl",
                normalize,
                format!("if (v > {HOT_PIXEL_RATIO:?} * m && v > {HOT_PIXEL_FLOOR} && v < P.clip)"),
            ),
        ];
        for (file, text, want) in holds {
            assert!(
                text.contains(&want),
                "shaders/ingest/{file} should hold `{want}`"
            );
        }
        assert!(conv.contains(&format!("({RCD_EPSILON:e} + vhs.x + vhs.y)")));
        assert!(rb_green.contains(&format!("0.0, {rb_cap:?})")));
        assert!(rb_diag.contains(&format!("0.0, {rb_cap:?})")));
        assert!((HILITE_PYRAMID_WEIGHTS.iter().sum::<f64>() - 1.0).abs() < 1e-15);
    }
}
