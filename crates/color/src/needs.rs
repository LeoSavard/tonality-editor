// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What an edit needs beyond the core to render as it was made (DESIGN.md §4, "What an edit needs"; docs/MODULES.md).
//!
//! The core renders every edit it can render completely, and none it can't: an edit that needs a module this build
//! lacks, or a stock or a LUT this install doesn't have, is not rendered at all — not in the editor, not in an
//! export, not as a thumbnail — rather than rendered as something it isn't. The editor says what is missing and
//! offers to load it, or to go on editing without it (`EditParams::without`).
//!
//! This is the one place that knows which edit fields belong to which module. A module that adds a field adds its
//! line here; the core's own fields need nothing.

use serde::{Deserialize, Serialize};

use crate::params::EditParams;

/// One thing an edit needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum Need {
    /// A module compiled into the build (its cargo feature's name, as `/api/capabilities` lists it).
    Module { name: String },
    /// A stock's file in this install (`Monochrome::film` or `Film::stock` naming one, module `film`).
    Stock { id: String },
    /// A LUT in this install (module `luts`), and the name it was chosen under.
    Lut { id: String, name: String },
}

/// Black and white's built-in film classes (`crate::spectral::film_sensitivity`): any other film is a stock.
fn is_class(film: &str) -> bool {
    crate::spectral::film_sensitivity(film).is_some()
}

impl EditParams {
    /// Everything this edit needs beyond the core, each once, modules first.
    pub fn needs(&self) -> Vec<Need> {
        let module = |name: &str| Need::Module { name: name.into() };
        let mut out = Vec::new();
        if let Some(l) = &self.lut {
            out.push(module("luts"));
            out.push(Need::Lut {
                id: l.id.clone(),
                name: l.name.clone(),
            });
        }
        if self.negative.is_some() {
            out.push(module("film"));
        }
        if self
            .masks
            .iter()
            .any(|m| m.uses_model() || m.within_model())
        {
            out.push(module("masks"));
        }
        if self.lens_blur.is_some() || self.haze != 0.0 {
            out.push(module("depth"));
        }
        let mut stocks = Vec::new();
        if let Some(f) = &self.film {
            out.push(module("film"));
            if !f.stock.is_empty() {
                stocks.push(Need::Stock {
                    id: f.stock.clone(),
                });
            }
        }
        if self.grain.as_ref().is_some_and(|g| g.layered) {
            out.push(module("film"));
        }
        if let Some(m) = &self.monochrome {
            if !is_class(&m.film) {
                out.push(module("film"));
                stocks.push(Need::Stock { id: m.film.clone() });
            }
            if m.developer != "standard" || m.development != 0.0 || !m.process.is_empty() {
                out.push(module("film"));
            }
        }
        out.extend(stocks);
        let mut seen = Vec::new();
        out.retain(|n| {
            let new = !seen.contains(n);
            seen.push(n.clone());
            new
        });
        out.sort_by_key(|n| !matches!(n, Need::Module { .. }));
        out
    }

    /// This edit without what `missing` names: what the person goes on editing from when they choose not to load
    /// it. A module takes all its fields with it; a stock leaves black and white on the panchromatic class and
    /// film rendering on its per-channel curves; a LUT goes. Everything else is kept as it was.
    pub fn without(&self, missing: &[Need]) -> EditParams {
        let mut e = self.clone();
        let lacks = |name: &str| {
            missing
                .iter()
                .any(|n| matches!(n, Need::Module { name: m } if m == name))
        };
        let film = lacks("film");
        if lacks("luts")
            || missing
                .iter()
                .any(|n| matches!(n, Need::Lut { id, .. } if e.lut.as_ref().is_some_and(|l| &l.id == id)))
        {
            e.lut = None;
        }
        if film {
            e.negative = None;
            e.film = None;
            if let Some(g) = &mut e.grain {
                g.layered = false;
            }
        }
        if let Some(f) = &mut e.film
            && missing
                .iter()
                .any(|n| matches!(n, Need::Stock { id } if id == &f.stock))
        {
            f.stock = String::new();
        }
        if lacks("masks") {
            e.masks.retain(|m| !(m.uses_model() || m.within_model()));
        }
        if lacks("depth") {
            e.lens_blur = None;
            e.haze = 0.0;
        }
        if let Some(m) = &mut e.monochrome {
            let stock_missing = missing
                .iter()
                .any(|n| matches!(n, Need::Stock { id } if id == &m.film));
            if (film || stock_missing) && !is_class(&m.film) {
                m.film = "panchromatic".into();
            }
            if film {
                m.developer = "standard".into();
                m.development = 0.0;
                m.process = String::new();
            }
        }
        e
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::{MaskAdjustment, Monochrome, Negative};

    #[test]
    fn the_core_needs_nothing() {
        assert!(EditParams::default().needs().is_empty());
        let mono = EditParams {
            monochrome: Some(Monochrome::default()),
            ..Default::default()
        };
        assert!(mono.needs().is_empty(), "a film class is the core's");
    }

    /// Each module's fields name it; a stock names the module and the stock; nothing is listed twice.
    #[test]
    fn a_modules_fields_name_it() {
        let e = EditParams {
            negative: Some(Negative::default()),
            monochrome: Some(Monochrome {
                film: "tri-x-400".into(),
                ..Default::default()
            }),
            masks: vec![MaskAdjustment {
                mask: "subject".into(),
                ..Default::default()
            }],
            lut: Some(crate::lut::LookLut {
                id: "0123456789abcdef".into(),
                name: "Look".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let m = |n: &str| Need::Module { name: n.into() };
        assert_eq!(
            e.needs(),
            [
                m("luts"),
                m("film"),
                m("masks"),
                Need::Lut {
                    id: "0123456789abcdef".into(),
                    name: "Look".into()
                },
                Need::Stock {
                    id: "tri-x-400".into()
                },
            ]
        );
    }

    /// Going on without what is missing takes exactly those parts away, and the rest stays.
    #[test]
    fn without_takes_only_what_is_missing() {
        let e = EditParams {
            negative: Some(Negative::default()),
            monochrome: Some(Monochrome {
                film: "tri-x-400".into(),
                developer: "staining".into(),
                process: "cyanotype".into(),
                filter: "red".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let stock_only = e.without(&[Need::Stock {
            id: "tri-x-400".into(),
        }]);
        let m = stock_only.monochrome.as_ref().unwrap();
        assert_eq!(
            (m.film.as_str(), m.developer.as_str(), m.filter.as_str()),
            ("panchromatic", "staining", "red")
        );
        assert_eq!(m.process, "cyanotype");
        assert!(stock_only.negative.is_some());
        let no_film = e.without(&[Need::Module {
            name: "film".into(),
        }]);
        assert!(no_film.needs().is_empty());
        assert_eq!(no_film.monochrome.unwrap().filter, "red");
        let printed = EditParams {
            monochrome: Some(Monochrome {
                process: "tintype".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            printed.needs(),
            [Need::Module {
                name: "film".into()
            }],
            "an alternative process is the film module's"
        );
    }

    /// Film rendering names the module, a colour stock the stock too; without the stock the per-channel curves
    /// are left, without the module nothing of it.
    #[test]
    fn film_rendering_names_the_module_and_its_stock() {
        use crate::params::{Film, Grain};
        let m = Need::Module {
            name: "film".into(),
        };
        let stock = Need::Stock {
            id: "a-slide".into(),
        };
        let e = EditParams {
            film: Some(Film {
                stock: "a-slide".into(),
                halation: 30.0,
                ..Default::default()
            }),
            grain: Some(Grain {
                layered: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(e.needs(), [m.clone(), stock.clone()]);
        let generic = e.without(&[stock]);
        assert_eq!(generic.needs(), std::slice::from_ref(&m));
        let f = generic.film.as_ref().unwrap();
        assert_eq!((f.stock.as_str(), f.halation), ("", 30.0));
        let core = e.without(&[m]);
        assert!(core.needs().is_empty() && core.film.is_none());
        assert_eq!(core.grain.unwrap().amount, Grain::default().amount);
        let grain_only = EditParams {
            grain: Some(Grain::default()),
            ..Default::default()
        };
        assert!(grain_only.needs().is_empty(), "one grain is the core's");
    }

    /// A layer on a model mask weighs nothing unless the caller provides the masks (module `masks`), and the
    /// edit then names the module; given the masks, it renders.
    #[test]
    fn a_model_mask_renders_only_where_the_masks_are_provided() {
        use crate::params::Provided;
        let subject = MaskAdjustment {
            mask: "subject".into(),
            ..Default::default()
        };
        assert!(!subject.renders());
        assert!(subject.renders_with(&Provided {
            model_masks: true,
            ..Default::default()
        }));
        let within = MaskAdjustment {
            mask: crate::color_range::COLOR.into(),
            color: Some(crate::color_range::ColorRange {
                within: Some("skin".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(
            !within.renders()
                && within.renders_with(&Provided {
                    model_masks: true,
                    ..Default::default()
                })
        );
        let e = EditParams {
            masks: vec![subject, within],
            ..Default::default()
        };
        assert_eq!(
            e.needs(),
            [Need::Module {
                name: "masks".into()
            }]
        );
        assert!(e.without(&e.needs()).masks.is_empty());
        // A person's own mask (`person-1`…) is a model's too; a name like one that isn't, not.
        let person = |name: &str| MaskAdjustment {
            mask: name.into(),
            ..Default::default()
        };
        assert!(person("person-2").uses_model() && !person("person-2").renders());
        assert!(person("person-2").renders_with(&Provided {
            model_masks: true,
            ..Default::default()
        }));
        for not in ["person-0", "person-02", "person-", "person-x"] {
            assert!(!person(not).uses_model(), "{not}");
        }
    }

    /// Lens blur and haze by distance are the depth module's, and going on without it takes both away.
    #[test]
    fn depth_effects_name_the_depth_module() {
        let depth = Need::Module {
            name: "depth".into(),
        };
        let blurred = EditParams {
            lens_blur: Some(Default::default()),
            ..Default::default()
        };
        let hazed = EditParams {
            haze: -30.0,
            ..Default::default()
        };
        assert_eq!(blurred.needs(), std::slice::from_ref(&depth));
        assert_eq!(hazed.needs(), std::slice::from_ref(&depth));
        let missing = std::slice::from_ref(&depth);
        assert_eq!(blurred.without(missing), EditParams::default());
        assert_eq!(hazed.without(missing), EditParams::default());
    }
}
