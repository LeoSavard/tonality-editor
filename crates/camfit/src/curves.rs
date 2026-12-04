// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The cameras' tone curves: what each body and picture style does to brightness, how much of a curve is the style
//! and how much the body, what the tone settings change, and how each compares with Tonalité's own default curve.
//!
//! The model is `crate::matrix`'s, `camera ≈ T(e · D · C · scene)` on the centre of each frame. A curve and an
//! exposure trade against each other, so every curve is read anchored at mid-grey: `g` is the input that comes out
//! at 18 % (linear), and the curve is described in stops from `g` — how much contrast at grey, how many stops of
//! highlight before near-white, how deep before near-black, where black sits. Tonalité's own curve is fitted the
//! same way, from the default render each record keeps, at the same pixels.
//!
//! Settings (Active D-Lighting, Sony's DRO, Fujifilm's dynamic range and highlight and shadow tone, contrast) are
//! read from each record's tags; a setting's values are compared within one body and style, against the noise of
//! the measure (two halves of its commonest value, split by id).

use crate::analyse::Record;
use crate::colour;
use crate::fit::{is_test, style_of};
use crate::matrix::{self, Curve, Photo};
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

/// Photos a fit uses at most: a curve needs far fewer than the 34,000 of the D3.
const MAX_FIT: usize = 3000;
/// Photos a setting's value needs to be weighed.
const MIN_VALUE: usize = 40;

#[derive(Clone, Serialize)]
pub struct Shape {
    /// The input that comes out at 18 % (log₂).
    pub grey_log2: f32,
    /// The curve's output, sRGB-encoded, at these stops from grey.
    pub stops: Vec<f32>,
    pub output: Vec<f32>,
    /// Encoded output gained over the stop around grey (−½ to +½).
    pub contrast: f32,
    /// Stops above grey before the output reaches 0.97 encoded; stops below before it falls to 0.05.
    pub highlight_stops: f32,
    pub shadow_stops: f32,
    /// Encoded output 12 stops under grey.
    pub black: f32,
}

const STOPS: [f32; 10] = [-8.0, -6.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0];

fn grey_input(c: &Curve) -> f32 {
    let mut l = -14.0f32;
    while l < 4.0 {
        if c.eval(l.exp2()) >= 0.18 {
            return l;
        }
        l += 0.005;
    }
    4.0
}

pub fn shape(c: &Curve) -> Shape {
    let g = grey_input(c);
    let enc = |s: f32| colour::encode(c.eval((g + s).exp2()));
    let mut hi = 0.0f32;
    while hi < 10.0 && enc(hi) < 0.97 {
        hi += 0.02;
    }
    let mut lo = 0.0f32;
    while lo < 14.0 && enc(-lo) > 0.05 {
        lo += 0.02;
    }
    Shape {
        grey_log2: g,
        stops: STOPS.to_vec(),
        output: STOPS.iter().map(|s| enc(*s)).collect(),
        contrast: enc(0.5) - enc(-0.5),
        highlight_stops: hi,
        shadow_stops: lo,
        black: enc(-12.0),
    }
}

/// How far apart two curves are, anchored at grey: mean difference of encoded output from 6 stops under grey to 3
/// over, ×100 (points of a 0–100 scale).
pub fn distance(a: &Curve, b: &Curve) -> f64 {
    let (ga, gb) = (grey_input(a), grey_input(b));
    let mut n = 0;
    let mut sum = 0.0;
    let mut s = -6.0f32;
    while s <= 3.0 {
        let va = colour::encode(a.eval((ga + s).exp2()));
        let vb = colour::encode(b.eval((gb + s).exp2()));
        sum += (va - vb).abs() as f64;
        n += 1;
        s += 0.1;
    }
    100.0 * sum / n as f64
}

struct Item {
    camera: Photo,
    render: Photo,
    tone: BTreeMap<String, String>,
}

fn fit_curve(photos: &[&Photo], with_d: bool) -> Curve {
    let step = (photos.len() as f64 / MAX_FIT as f64).max(1.0);
    let sub: Vec<&Photo> = (0..photos.len().min(MAX_FIT))
        .map(|k| photos[(k as f64 * step) as usize])
        .collect();
    matrix::fit_model(&sub, with_d).0.curve
}

#[derive(Serialize)]
struct GroupCurves {
    make: String,
    model: String,
    style: String,
    photos: usize,
    camera: Shape,
    tonalite: Shape,
    /// Camera against Tonalité's default curve.
    distance_from_tonalite: f64,
    camera_curve: Vec<f32>,
    tonalite_curve: Vec<f32>,
}

#[derive(Serialize)]
struct SettingCurves {
    model: String,
    style: String,
    setting: String,
    /// Value, photos, shape, distance from the commonest value's curve.
    values: Vec<(String, usize, Shape, f64)>,
    /// Two halves of the commonest value, split by id: the measure's own noise.
    noise: f64,
}

pub fn run(out: &Path) -> Result<()> {
    let text = std::fs::read_to_string(out.join("images.jsonl")).context("no images.jsonl")?;
    let records: Vec<Record> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let records: Vec<Record> = match std::env::var("CAMFIT_ONLY") {
        Ok(m) => records
            .into_iter()
            .filter(|r| r.model.contains(&m))
            .collect(),
        Err(_) => records,
    };
    println!("curves: reading the centres of {} records", records.len());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let chunk = records.len().div_ceil(threads).max(1);
    let mut items: Vec<Item> = Vec::new();
    std::thread::scope(|s| {
        let handles: Vec<_> = records
            .chunks(chunk)
            .map(|rs| {
                s.spawn(move || {
                    rs.iter()
                        .filter_map(|r| {
                            let c = matrix::centre_of(out, r)?;
                            let photo = |pairs| Photo {
                                make: r.make.clone(),
                                model: r.model.clone(),
                                style: style_of(r),
                                test: is_test(&r.id),
                                pairs,
                            };
                            Some(Item {
                                camera: photo(c.camera),
                                render: photo(c.render),
                                tone: c.tone,
                            })
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for h in handles {
            items.extend(h.join().unwrap());
        }
    });
    println!("curves: {} photos", items.len());

    let mut groups: BTreeMap<(String, String), Vec<&Item>> = BTreeMap::new();
    for it in &items {
        groups
            .entry((it.camera.model.clone(), it.camera.style.clone()))
            .or_default()
            .push(it);
    }
    groups.retain(|_, v| v.len() >= matrix::MIN_PHOTOS);

    let mut results: Vec<GroupCurves> = Vec::new();
    let mut curves: BTreeMap<(String, String), Curve> = BTreeMap::new();
    for ((model, style), its) in &groups {
        let cam: Vec<&Photo> = its.iter().map(|i| &i.camera).collect();
        let ren: Vec<&Photo> = its.iter().map(|i| &i.render).collect();
        let c = fit_curve(&cam, true);
        let t = fit_curve(&ren, false);
        let (sc, st) = (shape(&c), shape(&t));
        println!(
            "curves: {model} · {style}: contrast {:.3} (Tonalité {:.3}), highlights {:.1} stops ({:.1}), shadows {:.1} ({:.1}); {:.1} from Tonalité",
            sc.contrast,
            st.contrast,
            sc.highlight_stops,
            st.highlight_stops,
            sc.shadow_stops,
            st.shadow_stops,
            distance(&c, &t)
        );
        results.push(GroupCurves {
            make: its[0].camera.make.clone(),
            model: model.clone(),
            style: style.clone(),
            photos: its.len(),
            distance_from_tonalite: distance(&c, &t),
            camera: sc,
            tonalite: st,
            camera_curve: c.y.clone(),
            tonalite_curve: t.y.clone(),
        });
        curves.insert((model.clone(), style.clone()), c);
    }

    // Style against body: curve distances within a maker.
    let keys: Vec<(String, String)> = curves.keys().cloned().collect();
    let names: Vec<String> = keys.iter().map(|(m, s)| format!("{m} · {s}")).collect();
    let distances: Vec<Vec<f64>> = keys
        .iter()
        .map(|a| {
            keys.iter()
                .map(|b| distance(&curves[a], &curves[b]))
                .collect()
        })
        .collect();

    // Settings within a body and style.
    let mut settings: Vec<SettingCurves> = Vec::new();
    for ((model, style), its) in &groups {
        for tag in matrix::TONE_TAGS {
            let mut by: BTreeMap<String, Vec<&Item>> = BTreeMap::new();
            for it in its {
                if let Some(v) = it.tone.get(*tag) {
                    by.entry(v.clone()).or_default().push(it);
                }
            }
            by.retain(|_, v| v.len() >= MIN_VALUE);
            if by.len() < 2 {
                continue;
            }
            let (common, _) = by
                .iter()
                .max_by_key(|(_, v)| v.len())
                .map(|(k, v)| (k.clone(), v.len()))
                .unwrap();
            let fit_of =
                |v: &[&Item]| fit_curve(&v.iter().map(|i| &i.camera).collect::<Vec<_>>(), true);
            let base = fit_of(&by[&common]);
            let halves: [Vec<&Item>; 2] = [
                by[&common]
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(k, _)| k % 2 == 0)
                    .map(|(_, i)| i)
                    .collect(),
                by[&common]
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(k, _)| k % 2 == 1)
                    .map(|(_, i)| i)
                    .collect(),
            ];
            let noise = distance(&fit_of(&halves[0]), &fit_of(&halves[1]));
            let mut values = Vec::new();
            for (v, its) in &by {
                let c = if *v == common {
                    base.clone()
                } else {
                    fit_of(its)
                };
                values.push((v.clone(), its.len(), shape(&c), distance(&c, &base)));
            }
            println!(
                "curves: {model} · {style} · {tag}: {} (noise {noise:.2})",
                values
                    .iter()
                    .map(|(v, n, s, d)| format!(
                        "{v} ({n}): contrast {:.3}, highlights {:.1}, shadows {:.1}, {d:.2} from {common}",
                        s.contrast, s.highlight_stops, s.shadow_stops
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            settings.push(SettingCurves {
                model: model.clone(),
                style: style.clone(),
                setting: tag.to_string(),
                values,
                noise,
            });
        }
    }

    let json = serde_json::json!({
        "model": "camera ≈ T(e · D · C · scene), centre of the frame; curves read anchored at 18 % grey",
        "knots_log2": (0..matrix::KNOTS).map(matrix::knot_x).collect::<Vec<_>>(),
        "groups": results,
        "names": names,
        "distances": distances,
        "settings": settings,
    });
    std::fs::write(out.join("curves.json"), serde_json::to_vec_pretty(&json)?)?;

    let mut md = String::from(
        "# Camera tone curves\n\nEach curve anchored at 18 % grey; outputs sRGB-encoded (0–1). Contrast: encoded gain over the stop around grey. Highlights: stops above grey before 0.97; shadows: stops below grey before 0.05. Distances: mean encoded difference from −6 to +3 stops, ×100.\n\n",
    );
    md.push_str("| Camera | Style | Photos | Contrast | Tonalité | Highlights (stops) | Tonalité | Shadows (stops) | Tonalité | −4 | −2 | +1 | +2 | Distance from Tonalité |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for r in &results {
        let o = |s: &Shape, stop: f32| s.output[STOPS.iter().position(|x| *x == stop).unwrap()];
        md.push_str(&format!(
            "| {} | {} | {} | {:.3} | {:.3} | {:.1} | {:.1} | {:.1} | {:.1} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} |\n",
            r.model,
            r.style,
            r.photos,
            r.camera.contrast,
            r.tonalite.contrast,
            r.camera.highlight_stops,
            r.tonalite.highlight_stops,
            r.camera.shadow_stops,
            r.tonalite.shadow_stops,
            o(&r.camera, -4.0),
            o(&r.camera, -2.0),
            o(&r.camera, 1.0),
            o(&r.camera, 2.0),
            r.distance_from_tonalite
        ));
    }
    md.push_str("\n## Settings\n\n| Camera | Style | Setting | Value | Photos | Contrast | Highlights | Shadows | From the commonest | Noise |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for s in &settings {
        for (v, n, sh, d) in &s.values {
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {:.3} | {:.1} | {:.1} | {:.2} | {:.2} |\n",
                s.model,
                s.style,
                s.setting,
                v,
                n,
                sh.contrast,
                sh.highlight_stops,
                sh.shadow_stops,
                d,
                s.noise
            ));
        }
    }
    std::fs::write(out.join("curves.md"), md)?;
    println!("curves: wrote curves.json and curves.md");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_is_read_at_grey() {
        // A plain power curve: grey where x^(1/2.2)... in linear output, T(x) = x, so grey is at 0.18.
        let c = Curve {
            y: (0..matrix::KNOTS)
                .map(|k| matrix::knot_x(k).exp2().min(1.0))
                .collect(),
        };
        let s = shape(&c);
        assert!(
            (s.grey_log2 - 0.18f32.log2()).abs() < 0.05,
            "{}",
            s.grey_log2
        );
        // Linear output to 0.97 encoded (0.934 linear) is log2(0.934/0.18) = 2.37 stops above grey.
        assert!(
            (s.highlight_stops - 2.37).abs() < 0.1,
            "{}",
            s.highlight_stops
        );
        assert!(distance(&c, &c) < 1e-9);
    }
}
