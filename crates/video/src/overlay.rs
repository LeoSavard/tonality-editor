// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Videos and pictures over a timeline's storyline (module `video-editor`; docs/VIDEO.md, "Overlays"; the owner,
//! 2026-12-16: free lanes, each overlay keeping its own time when the storyline's clips move), as Tonalité for iPhone
//! writes them (`Cut/Overlay.swift`): the timeline's top-level `overlays`, kept by the server as it is (a field of the
//! timeline's `other`), read here.
//!
//! `{ id, kind, key, in_s, out_s, at_s, lane, transform, opacity, from }`: `kind` `video` (the default) or `picture`;
//! a video's `in_s`/`out_s` its cut of its clip, a picture's 0 and how long it shows; `at_s` where it starts on the
//! timeline; `lane` from 0, just above the storyline, a higher lane drawn over a lower one, two overlays never
//! overlapping on one lane; `transform` as an item's (`crate::transform`); `opacity` 0 to 1, 1 where left out.

use serde::{Deserialize, Serialize};

use crate::timeline::Timeline;
use crate::transform::Transform;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Video,
    Picture,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Overlay {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub kind: Kind,
    /// A video's clip key; a picture's key.
    pub key: String,
    #[serde(default)]
    pub in_s: f64,
    pub out_s: f64,
    #[serde(default)]
    pub at_s: f64,
    #[serde(default)]
    pub lane: u32,
    #[serde(default = "one")]
    pub opacity: f64,
    /// The rest as the device wrote it (`transform`, `from`, …).
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}

fn one() -> f64 {
    1.0
}

impl Overlay {
    /// How long it lasts on the timeline.
    pub fn duration(&self) -> f64 {
        (self.out_s - self.in_s).max(0.0)
    }

    pub fn end_s(&self) -> f64 {
        self.at_s + self.duration()
    }

    /// Where its picture sits in the frame, as an item's.
    pub fn transform(&self) -> Transform {
        self.other
            .get("transform")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    /// How much it covers what is under it, kept to 0…1.
    pub fn opacity(&self) -> f64 {
        if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

/// A timeline's overlays, as its `overlays` field holds them: an entry that can't be read is left out (as the phone
/// leaves out what it can't read), none where there are none.
pub fn of(t: &Timeline) -> Vec<Overlay> {
    t.other
        .get("overlays")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| serde_json::from_value::<Overlay>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_read_as_the_phone_writes_them() {
        let t: Timeline = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "x", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1, "items": [],
            "updated": 0,
            "overlays": [
                { "id": "a", "kind": "picture", "key": "k1", "in_s": 0, "out_s": 4, "at_s": 1.5, "lane": 1,
                  "transform": { "scale": 0.5 }, "opacity": 0.75, "from": { "device": "iPhone" } },
                { "id": "b", "key": "k2", "out_s": 2 },
                { "id": "c" }
            ]
        }))
        .unwrap();
        let o = of(&t);
        assert_eq!(o.len(), 2, "an entry without a key or out is left out");
        assert_eq!(
            (o[0].kind, o[0].lane, o[0].opacity(), o[0].end_s()),
            (Kind::Picture, 1, 0.75, 5.5)
        );
        assert_eq!(o[0].transform().scale, 0.5);
        assert_eq!(o[0].other["from"]["device"], "iPhone");
        assert_eq!(
            (o[1].kind, o[1].in_s, o[1].at_s, o[1].lane, o[1].opacity()),
            (Kind::Video, 0.0, 0.0, 0, 1.0)
        );
        assert!(o[1].transform().is_identity());
        // Kept as written: the timeline writes its overlays back unchanged.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["overlays"][2], serde_json::json!({ "id": "c" }));
    }
}
