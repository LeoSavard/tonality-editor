// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The range each develop control offers, for every number of an edit a slider sets (DESIGN.md §4, "Values kept to
//! their range"): one table, `RANGES`. The server keeps a saved edit to it (`clamp`, on every route that saves an
//! `EditParams`); the web app's sliders take their ends from it (`web/src/lib/generated/edit/ranges.ts`, written from
//! this table by the `ts` feature's `export_bindings_edit_ranges` test and checked by `dev/ci-checks generated-ts`);
//! the phone reads it from `contract/server/edit-ranges.json` (docs/PEER.md, S-75). So the three can't drift.
//!
//! A path is the field's in the edit as it is saved (camelCase): `[]` any item of a list, `*` any key of an object
//! (the mixer's bands, the grading wheels). A value inside its range is never touched. One outside it is put at the
//! nearer end, or, for a value that goes round (`period`: a hue, a quarter turn), brought back by whole turns, which
//! renders as it did. Clamping is on save only: an edit saved before opens as it was saved.
//!
//! Left out, on purpose: what no slider sets — curve points, the crop, a spot's or gradient's position, the negative's
//! base, a stroke's brush — and a radial gradient's size, roundness and angle, which its handles set beyond what its
//! sliders show.

use serde_json::Value;

use crate::EditParams;
use crate::params::{DEFAULT_BLACK_EV, DEFAULT_WHITE_EV};

/// One control's range: the field, its ends, and for a value that goes round, the turn it is kept to by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub path: &'static str,
    pub min: f64,
    pub max: f64,
    /// A value that goes round: one outside `min…max` is brought back by whole turns of this.
    pub period: Option<f64>,
}

const fn r(path: &'static str, min: f64, max: f64) -> Range {
    Range {
        path,
        min,
        max,
        period: None,
    }
}

/// A hue in degrees, 0…360, which goes round.
const fn hue(path: &'static str) -> Range {
    Range {
        path,
        min: 0.0,
        max: 360.0,
        period: Some(360.0),
    }
}

/// Every slider's range, in the editor's order (its sections, then a mask layer's). The Light sliders' Contrast,
/// Whites and Blacks show positions that map to their fields (`web/src/lib/state/ranges.ts`); their ranges here are
/// the fields', at the positions' ends.
pub const RANGES: &[Range] = &[
    // White balance.
    r("whiteBalance.temperatureK", 2000.0, 12000.0),
    r("whiteBalance.tint", -150.0, 150.0),
    // Light. A developed file's Exposure slider shows ±2 of these ±5 (it holds no headroom past white).
    r("exposure.ev", -5.0, 5.0),
    // Contrast −70…100: the field is 1 + position / 100.
    r("tone.contrast", 0.3, 2.0),
    r("tone.highlights", -100.0, 100.0),
    r("tone.shadows", -100.0, 100.0),
    // Whites and Blacks −100…100: two stops and three either side of the default points.
    r(
        "tone.whiteEv",
        DEFAULT_WHITE_EV - 2.0,
        DEFAULT_WHITE_EV + 2.0,
    ),
    r(
        "tone.blackEv",
        DEFAULT_BLACK_EV - 3.0,
        DEFAULT_BLACK_EV + 3.0,
    ),
    // Tone rendering: the pad's X and Y, and Out-of-gamut colour.
    r("tone.perChannel", 0.0, 100.0),
    r("tone.toWhite", 0.0, 100.0),
    r("tone.gamutMap", 0.0, 100.0),
    // Texture, Clarity, Dehaze.
    r("presence.texture", -100.0, 100.0),
    r("presence.clarity", -100.0, 100.0),
    r("presence.dehaze", -100.0, 100.0),
    // Colour.
    r("saturation", -100.0, 100.0),
    r("vibrance", -100.0, 100.0),
    r("primaries.*", -100.0, 100.0),
    r("mixer.*.hue", -100.0, 100.0),
    r("mixer.*.saturation", -100.0, 100.0),
    r("mixer.*.luminance", -100.0, 100.0),
    // Colour grading: each wheel, and the split.
    hue("colorGrading.*.hue"),
    r("colorGrading.*.saturation", 0.0, 100.0),
    r("colorGrading.*.luminance", -100.0, 100.0),
    r("colorGrading.blending", 0.0, 100.0),
    r("colorGrading.balance", -100.0, 100.0),
    // Detail.
    r("detail.sharpenAmount", 0.0, 100.0),
    r("detail.sharpenRadius", 0.5, 2.0),
    r("detail.denoiseLuminance", 0.0, 100.0),
    r("detail.denoiseChroma", 0.0, 100.0),
    // Grain, film, black and white, negatives.
    r("grain.amount", 0.0, 100.0),
    r("grain.size", 0.0, 100.0),
    r("film.amount", 0.0, 100.0),
    r("film.interlayer", 0.0, 100.0),
    r("film.halation", 0.0, 100.0),
    r("monochrome.development", -2.0, 2.0),
    r("negative.gamma", 0.3, 1.5),
    // Lens correction and defringe.
    r("lens.distortion", 0.0, 200.0),
    r("lens.lateralCa", 0.0, 200.0),
    r("lens.vignetting", 0.0, 200.0),
    r("defringe.purple", 0.0, 100.0),
    hue("defringe.purpleHue[]"),
    r("defringe.green", 0.0, 100.0),
    hue("defringe.greenHue[]"),
    // Crop: Straighten, keystone and Aspect; the turns, quarter turns clockwise (Rotate's buttons, 0…3), go round.
    r(
        "geometry.angle",
        -crate::geometry::MAX_ANGLE_DEG,
        crate::geometry::MAX_ANGLE_DEG,
    ),
    r("geometry.vertical", -100.0, 100.0),
    r("geometry.horizontal", -100.0, 100.0),
    r("geometry.aspect", -100.0, 100.0),
    Range {
        path: "geometry.rotate",
        min: 0.0,
        max: 3.0,
        period: Some(4.0),
    },
    // Depth effects.
    r("lensBlur.amount", 0.0, 100.0),
    r("lensBlur.focus", 0.0, 100.0),
    r("lensBlur.range", 0.0, 100.0),
    r("haze", -100.0, 100.0),
    // A LUT's amount.
    r("lut.amount", 0.0, 100.0),
    // Channels: the background's wheel and lightness.
    hue("channels.background.hue"),
    r("channels.background.saturation", 0.0, 100.0),
    r("channels.background.luminance", 0.0, 100.0),
    // Retouch: Size (a share of the long edge, 0.2 % to 10 %, on a scale of its own), Feather, Opacity.
    r("spots[].radius", SPOT_RADIUS[0], SPOT_RADIUS[1]),
    r("spots[].feather", 0.0, 100.0),
    r("spots[].opacity", 0.0, 100.0),
    // A mask layer.
    r("masks[].amount", 0.0, 100.0),
    r("masks[].edge.width", 0.0, 100.0),
    r("masks[].edge.feather", 0.0, 100.0),
    r("masks[].edge.shift", -100.0, 100.0),
    r("masks[].gradient.feather", 0.0, 100.0),
    hue("masks[].color.hue"),
    r("masks[].color.width", 5.0, 180.0),
    r("masks[].color.saturation[]", 0.0, 100.0),
    r("masks[].color.feather", 1.0, 40.0),
    r("masks[].color.uniformityHue", 0.0, 100.0),
    r("masks[].color.uniformitySaturation", 0.0, 100.0),
    r("masks[].range.from", 0.0, 100.0),
    r("masks[].range.to", 0.0, 100.0),
    r("masks[].range.feather", 0.0, 50.0),
    r("masks[].exposure", -4.0, 4.0),
    r("masks[].contrast", -100.0, 100.0),
    r("masks[].whites", -100.0, 100.0),
    r("masks[].blacks", -100.0, 100.0),
    r("masks[].temperature", -100.0, 100.0),
    r("masks[].tint", -100.0, 100.0),
    r("masks[].saturation", -100.0, 100.0),
    r("masks[].mixer.*.hue", -100.0, 100.0),
    r("masks[].mixer.*.saturation", -100.0, 100.0),
    r("masks[].mixer.*.luminance", -100.0, 100.0),
    r("masks[].sharpness", -100.0, 100.0),
    r("masks[].noise", -100.0, 100.0),
];

/// A retouch spot's radius, a share of the long edge: Size 0 and 100 (`RetouchSection.svelte`, a scale of powers
/// between the two).
pub const SPOT_RADIUS: [f64; 2] = [0.002, 0.1];

/// The range `path` names, as `RANGES` writes it.
pub fn range(path: &str) -> Option<&'static Range> {
    RANGES.iter().find(|r| r.path == path)
}

/// `edit` kept to `RANGES`, and the fields that were outside, by their paths in the saved edit with each list's index
/// (`saturation`, `geometry.rotate`, `masks[1].exposure`), in the table's order. A value inside its range is left as
/// it is, to the bit; with nothing outside, the edit is not touched at all.
pub fn clamp(edit: &mut EditParams) -> Vec<String> {
    let Ok(mut v) = serde_json::to_value(&*edit) else {
        return Vec::new();
    };
    let out = clamp_value(&mut v);
    if !out.is_empty() {
        // Only numbers were replaced, by numbers of the same kind: the edit reads back.
        match serde_json::from_value(v) {
            Ok(kept) => *edit = kept,
            Err(e) => debug_assert!(false, "a clamped edit reads back: {e}"),
        }
    }
    out
}

/// `clamp` on an edit as JSON (a saved edit's form), in place: the paths kept to their ranges.
pub fn clamp_value(edit: &mut Value) -> Vec<String> {
    let mut out = Vec::new();
    for r in RANGES {
        let steps = steps(r.path);
        visit(edit, &steps, &mut String::new(), r, &mut out);
    }
    out
}

/// A path's steps: keys, `[]` and `*`.
fn steps(path: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for part in path.split('.') {
        let key = part.trim_end_matches("[]");
        out.push(key);
        out.extend(std::iter::repeat_n("[]", (part.len() - key.len()) / 2));
    }
    out
}

fn visit(v: &mut Value, steps: &[&str], at: &mut String, r: &Range, out: &mut Vec<String>) {
    let Some((step, rest)) = steps.split_first() else {
        keep(v, at, r, out);
        return;
    };
    let len = at.len();
    match *step {
        "[]" => {
            if let Value::Array(items) = v {
                for (i, x) in items.iter_mut().enumerate() {
                    at.push_str(&format!("[{i}]"));
                    visit(x, rest, at, r, out);
                    at.truncate(len);
                }
            }
        }
        "*" => {
            if let Value::Object(m) = v {
                for (k, x) in m.iter_mut() {
                    at.push('.');
                    at.push_str(k);
                    visit(x, rest, at, r, out);
                    at.truncate(len);
                }
            }
        }
        key => {
            if let Some(x) = v.get_mut(key) {
                if !at.is_empty() {
                    at.push('.');
                }
                at.push_str(key);
                visit(x, rest, at, r, out);
                at.truncate(len);
            }
        }
    }
}

/// The number at `v` kept to `r`, named in `out` where it was outside. Anything not a number is left to the edit's own
/// reading.
fn keep(v: &mut Value, at: &str, r: &Range, out: &mut Vec<String>) {
    let Some(x) = v.as_f64() else { return };
    if x >= r.min && x <= r.max {
        return;
    }
    let kept = match r.period {
        Some(p) => r.min + (x - r.min).rem_euclid(p),
        None => x.clamp(r.min, r.max),
    };
    // A whole number stays one (a turn); a number written whole whose end isn't (Contrast's 0.3) becomes a fraction.
    *v = if (v.is_u64() || v.is_i64()) && kept.fract() == 0.0 {
        Value::from(kept as i64)
    } else {
        Value::from(kept)
    };
    out.push(at.trim_start_matches('.').to_string());
}

/// The table as the web app and the phone read it: each path with its `min`, `max` and, where it goes round, `period`.
pub fn as_json() -> Value {
    let mut m = serde_json::Map::new();
    for r in RANGES {
        let mut e = serde_json::json!({ "min": r.min, "max": r.max });
        if let Some(p) = r.period {
            e["period"] = p.into();
        }
        m.insert(r.path.into(), e);
    }
    Value::Object(m)
}

/// A number as JavaScript reads it back to the same double: Rust's shortest round trip, without a trailing `.0`.
#[cfg(any(test, feature = "ts"))]
fn js_number(x: f64) -> String {
    format!("{x}")
}

/// `web/src/lib/generated/edit/ranges.ts`, from `RANGES`.
#[cfg(any(test, feature = "ts"))]
pub fn typescript() -> String {
    let mut s = String::new();
    s.push_str(
        "// Written by tonality-color's `export_bindings_edit_ranges` test from `RANGES` (crates/color/src/ranges.rs). Do not edit it by hand.\n",
    );
    s.push_str(
        "// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor\n\n",
    );
    s.push_str(
        "/** Each develop control's range, by its field's path in a saved edit (`[]` any item of a list, `*` any key): the\n \
         *  ends its slider offers, and what the server keeps a saved value to (DESIGN.md §4, \"Values kept to their range\").\n \
         *  `period`: the value goes round, and is brought back into its range by whole turns. */\n",
    );
    s.push_str("export const EDIT_RANGES = {\n");
    for r in RANGES {
        s.push_str(&format!(
            "\t'{}': {{ min: {}, max: {}{} }},\n",
            r.path,
            js_number(r.min),
            js_number(r.max),
            r.period
                .map(|p| format!(", period: {}", js_number(p)))
                .unwrap_or_default()
        ));
    }
    s.push_str("} as const;\n\nexport type EditRangePath = keyof typeof EDIT_RANGES;\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(v: Value) -> EditParams {
        let mut e = serde_json::to_value(EditParams::default()).unwrap();
        merge(&mut e, v);
        serde_json::from_value(e).unwrap()
    }

    fn merge(into: &mut Value, from: Value) {
        match (into, from) {
            (Value::Object(a), Value::Object(b)) => {
                for (k, v) in b {
                    merge(a.entry(k).or_insert(Value::Null), v);
                }
            }
            (slot, v) => *slot = v,
        }
    }

    #[test]
    fn a_value_out_of_range_is_kept_to_it_and_named() {
        let mut e = edit(serde_json::json!({
            "saturation": 1e308,
            "exposure": { "ev": -9.5 },
            "tone": { "contrast": 0.1, "whiteEv": 9.0 },
            "mixer": { "blue": { "hue": 250.0 } },
            "colorGrading": {
                "shadows": { "hue": 400.0, "saturation": 120.0, "luminance": 0.0 },
                "midtones": { "hue": 0.0, "saturation": 0.0, "luminance": 0.0 },
                "highlights": { "hue": -30.0, "saturation": 0.0, "luminance": 0.0 },
                "global": { "hue": 0.0, "saturation": 0.0, "luminance": 0.0 },
                "blending": 50.0, "balance": 0.0
            },
            "masks": [
                { "mask": "brush", "exposure": 1.0 },
                { "mask": "brush", "exposure": 9.0, "mixer": { "red": { "saturation": -300.0 } } }
            ],
        }));
        let clamped = clamp(&mut e);
        assert_eq!(
            clamped,
            [
                "exposure.ev",
                "tone.contrast",
                "tone.whiteEv",
                "saturation",
                "mixer.blue.hue",
                "colorGrading.highlights.hue",
                "colorGrading.shadows.hue",
                "colorGrading.shadows.saturation",
                "masks[1].exposure",
                "masks[1].mixer.red.saturation",
            ]
        );
        assert_eq!(e.saturation, 100.0);
        assert_eq!(e.exposure.ev, -5.0);
        assert_eq!(e.tone.contrast, 0.3);
        assert_eq!(e.tone.white_ev, DEFAULT_WHITE_EV + 2.0);
        assert_eq!(e.mixer.blue.hue, 100.0);
        let g = e.color_grading.unwrap();
        // A hue goes round: 400° is 40°, −30° is 330°, as they render.
        assert_eq!((g.shadows.hue, g.highlights.hue), (40.0, 330.0));
        assert_eq!(g.shadows.saturation, 100.0);
        assert_eq!((e.masks[0].exposure, e.masks[1].exposure), (1.0, 4.0));
        assert_eq!(e.masks[1].mixer.red.saturation, -100.0);
        // Kept, it is inside: a second pass finds nothing.
        assert!(clamp(&mut e).is_empty());
    }

    #[test]
    fn a_value_in_range_is_untouched_to_the_bit() {
        // Values with every bit of their mantissa used, at and near the ends: none moves, and the edit is the same.
        let odd = |x: f64| f64::from_bits(x.to_bits() | 0xF_FFFF);
        let sent = edit(serde_json::json!({
            "saturation": odd(99.0),
            "vibrance": -100.0,
            "exposure": { "ev": odd(4.0) },
            "tone": {
                "contrast": 1.0 + -70.0 / 100.0,
                "whiteEv": crate::params::DEFAULT_WHITE_EV - (100.0 / 100.0) * 2.0,
                "blackEv": -8.0 - (-100.0 / 100.0) * 3.0,
                "highlights": odd(-33.3)
            },
            "geometry": { "rotate": 3, "flip": false, "angle": odd(-44.9), "vertical": 100.0, "horizontal": 0.0,
                "aspect": 0.0, "crop": { "left": 0.1, "top": 0.0, "right": 1.0, "bottom": 1.0 }, "ratio": 0.0 },
            "spots": [{ "kind": "heal", "at": [0.5, 0.5], "from": [0.6, 0.5], "radius": 0.002 * (0.1f64 / 0.002).powf(1.0),
                "feather": 0.0, "opacity": 100.0 }],
            "masks": [{ "mask": "brush", "exposure": odd(-3.9), "curve": [[0.0, 0.0], [0.75, 0.9], [1.0, 1.0]] }],
        }));
        let mut e = sent.clone();
        assert_eq!(clamp(&mut e), Vec::<String>::new());
        assert_eq!(e, sent);
        assert_eq!(e.saturation.to_bits(), odd(99.0).to_bits());
        // And where one field was clamped, every other number is still the one sent.
        let mut e = sent.clone();
        e.vibrance = -101.0;
        assert_eq!(clamp(&mut e), ["vibrance"]);
        assert_eq!(
            EditParams {
                vibrance: -100.0,
                ..e.clone()
            },
            sent
        );
        assert_eq!(e.exposure.ev.to_bits(), odd(4.0).to_bits());
        assert_eq!(e.masks[0].exposure.to_bits(), odd(-3.9).to_bits());
    }

    /// `geometry.rotate` counts quarter turns clockwise (DESIGN.md §15; `Geometry::rotate`), 0…3, and the renderers
    /// read it modulo 4. A 90 — degrees, sent as turns — was taken without a word and rendered half a turn; it is now
    /// brought back by whole turns, to the 2 it renders as, and named, so the client can see it wasn't what it meant.
    #[test]
    fn a_rotate_of_90_is_brought_back_by_whole_turns_and_named() {
        let mut e = edit(serde_json::json!({ "geometry": {
            "rotate": 90, "flip": false, "angle": 0.0, "vertical": 0.0, "horizontal": 0.0, "aspect": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "right": 1.0, "bottom": 1.0 }, "ratio": 0.0 } }));
        let before = e.geometry.clone().unwrap();
        assert_eq!(clamp(&mut e), ["geometry.rotate"]);
        let g = e.geometry.unwrap();
        assert_eq!(g.rotate, 2);
        // The picture is the one it rendered before: the same map.
        assert_eq!(
            crate::geometry::to_picture(&g, 1.5),
            crate::geometry::to_picture(&before, 1.5)
        );
        assert_eq!(
            crate::geometry::output_size(&g, [6000, 4000]),
            crate::geometry::output_size(&before, [6000, 4000])
        );
        // A turn inside 0…3 is left alone; an angle past Straighten's ±45 is kept to it.
        let mut e = edit(serde_json::json!({ "geometry": {
            "rotate": 3, "flip": true, "angle": 90.0, "vertical": 0.0, "horizontal": 0.0, "aspect": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "right": 1.0, "bottom": 1.0 }, "ratio": 0.0 } }));
        assert_eq!(clamp(&mut e), ["geometry.angle"]);
        let g = e.geometry.unwrap();
        assert_eq!((g.rotate, g.angle), (3, 45.0));
    }

    #[test]
    fn every_path_names_a_number_of_the_edit() {
        // An edit with every part present: each path reaches at least one number, so none is misspelt.
        let full = edit(
            serde_json::from_str(
                r#"{
            "primaries": { "redHue": 1.0 },
            "colorGrading": {
                "shadows": { "hue": 1.0, "saturation": 1.0, "luminance": 1.0 },
                "midtones": { "hue": 0.0, "saturation": 0.0, "luminance": 0.0 },
                "highlights": { "hue": 0.0, "saturation": 0.0, "luminance": 0.0 },
                "global": { "hue": 0.0, "saturation": 0.0, "luminance": 0.0 },
                "blending": 50.0, "balance": 0.0
            },
            "presence": { "texture": 1.0, "clarity": 1.0, "dehaze": 1.0 },
            "saturation": 1.0, "vibrance": 1.0, "haze": 1.0,
            "tone": { "highlights": 1.0, "shadows": 1.0, "perChannel": 1.0, "toWhite": 1.0, "gamutMap": 1.0 },
            "grain": { "amount": 1.0, "size": 1.0 },
            "film": { "amount": 1.0, "interlayer": 1.0, "halation": 1.0 },
            "monochrome": { "film": "panchromatic", "filter": "none", "development": 1.0 },
            "negative": { "base": [1.0, 1.0, 1.0], "gamma": 0.6 },
            "lens": { "profile": "dng", "distortion": 100.0, "lateralCa": 100.0, "vignetting": 100.0 },
            "defringe": { "purple": 1.0, "purpleHue": [280.0, 345.0], "green": 1.0, "greenHue": [120.0, 165.0] },
            "geometry": { "rotate": 1, "flip": false, "angle": 1.0, "vertical": 1.0, "horizontal": 1.0, "aspect": 1.0,
                "crop": { "left": 0.0, "top": 0.0, "right": 1.0, "bottom": 1.0 }, "ratio": 0.0 },
            "lensBlur": { "amount": 1.0, "focus": 1.0, "range": 1.0 },
            "lut": { "id": "0123456789abcdef", "name": "a", "amount": 50.0, "space": "srgb" },
            "channels": { "background": { "hue": 1.0, "saturation": 1.0, "luminance": 1.0 }, "fill": true },
            "spots": [{ "kind": "heal", "at": [0.5, 0.5], "from": [0.6, 0.5], "radius": 0.02, "feather": 1.0, "opacity": 1.0 }],
            "masks": [{
                "mask": "gradient", "amount": 1.0, "exposure": 1.0, "contrast": 1.0, "saturation": 1.0,
                "temperature": 1.0, "tint": 1.0, "whites": 1.0, "blacks": 1.0, "sharpness": 1.0, "noise": 1.0,
                "mixer": { "red": { "hue": 1.0, "saturation": 1.0, "luminance": 1.0 } },
                "edge": { "width": 1.0, "feather": 1.0, "shift": 1.0 },
                "range": { "from": 1.0, "to": 1.0, "feather": 1.0 },
                "color": { "hue": 1.0, "width": 10.0, "saturation": [1.0, 2.0], "feather": 2.0,
                    "uniformityHue": 1.0, "uniformitySaturation": 1.0 },
                "gradient": { "kind": "radial", "centre": [0.5, 0.5], "axes": [0.2, 0.1], "angle": 0.0, "feather": 1.0 }
            }]
        }"#,
            )
            .unwrap(),
        );
        let v = serde_json::to_value(&full).unwrap();
        for r in RANGES {
            let mut found = Vec::new();
            let mut probe = v.clone();
            let far = Range {
                min: f64::MAX,
                max: f64::MAX,
                period: None,
                ..*r
            };
            visit(
                &mut probe,
                &steps(r.path),
                &mut String::new(),
                &far,
                &mut found,
            );
            assert!(
                !found.is_empty(),
                "{} reaches no number of the edit",
                r.path
            );
            assert!(r.min < r.max, "{}", r.path);
        }
    }

    /// The web app's table is this one (`dev/ci-checks generated-ts` writes it again and fails on a difference).
    #[cfg(feature = "ts")]
    #[test]
    fn export_bindings_edit_ranges() {
        let dir = std::env::var("TS_RS_EXPORT_DIR").unwrap_or_else(|_| "./bindings".into());
        let path = std::path::Path::new(&dir).join("edit").join("ranges.ts");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, typescript()).unwrap();
    }

    #[test]
    fn the_typescript_reads_each_end_back_to_the_same_double() {
        for r in RANGES {
            for x in [r.min, r.max] {
                assert_eq!(js_number(x).parse::<f64>().unwrap().to_bits(), x.to_bits());
            }
        }
        let ts = typescript();
        assert!(
            ts.contains("\t'geometry.rotate': { min: 0, max: 3, period: 4 },\n"),
            "{ts}"
        );
        assert!(ts.contains("\t'saturation': { min: -100, max: 100 },\n"));
    }
}
