// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The camera's exposure intent: how much it brightened its own picture over the exposure it gave the sensor.
//!
//! Fujifilm's dynamic-range modes expose the sensor one stop (DR200) or two (DR400) under what the photographer
//! set, to keep highlights, and brighten the JPEG by as much. The RAW carries the darker exposure; developed as it
//! stands, such a photo opens one or two stops darker than the camera showed it. Measured on the owner's X100F
//! (docs/research/rendering-pipeline.md): against the camera's JPEG at mid-tones, 2.37 stops dark at DR400, 1.08 at
//! DR200, 0.14 at DR100. The setting is in the maker note: `DevelopmentDynamicRange` (100, 200 or 400) when chosen
//! by hand, `AutoDynamicRange` ("100%", "200%") when the camera chose it.

use serde_json::Value;

/// What `read_extras` asks ExifTool for, beside the lens and AF tags.
pub const TAGS: &[&str] = &[
    "-FujiFilm:DevelopmentDynamicRange",
    "-FujiFilm:AutoDynamicRange",
];

/// The intent in stops from ungrouped tags (`lens::ungrouped`), or `None` when the file says nothing or says 100 %.
pub fn from_tags(tags: &Value) -> Option<f64> {
    let percent = |name: &str| -> Option<f64> {
        let v = tags.get(name)?;
        let n = match v {
            Value::Number(n) => n.as_f64()?,
            Value::String(s) => s.trim().trim_end_matches('%').trim().parse().ok()?,
            _ => return None,
        };
        (n > 0.0).then_some(n)
    };
    let dr = percent("DevelopmentDynamicRange").or_else(|| percent("AutoDynamicRange"))?;
    let stops = (dr / 100.0).log2();
    (stops > 0.01 && stops <= 4.0).then_some(stops)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fujifilm_dynamic_range_is_read_as_stops() {
        assert_eq!(
            from_tags(&json!({"DevelopmentDynamicRange": 400})),
            Some(2.0)
        );
        assert_eq!(
            from_tags(&json!({"DevelopmentDynamicRange": "200"})),
            Some(1.0)
        );
        assert_eq!(from_tags(&json!({"AutoDynamicRange": "200%"})), Some(1.0));
        // DR100 brightens nothing; a file without the tags says nothing.
        assert_eq!(from_tags(&json!({"AutoDynamicRange": "100%"})), None);
        assert_eq!(from_tags(&json!({"Make": "NIKON CORPORATION"})), None);
        // The setting chosen by hand wins over the automatic one.
        assert_eq!(
            from_tags(&json!({"DevelopmentDynamicRange": 400, "AutoDynamicRange": "100%"})),
            Some(2.0)
        );
    }
}
