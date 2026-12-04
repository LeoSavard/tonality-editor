// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The tables, fitted from the measured photos (`analyse`), and how the camera's settings move them.
//!
//! - **Groups**: one table per camera model and picture style (Nikon's Picture Control, Sony's Creative Style,
//!   Fujifilm's Film Mode, Canon's Picture Style, Panasonic's Photo Style). Four photos in five fit it; the fifth
//!   (by id, so the split is the same every run) tests it: the mean distance to the camera before and after.
//! - **Settings**: in a group, every other setting that takes at least two values on enough photos is weighed —
//!   a table per value, how far apart they are (over the colours the group's photos hold), against how far apart
//!   two halves of the same value's photos are (the noise of the measure). A setting moves the rendering when the
//!   first clearly exceeds the second.
//! - **Numeric settings** (contrast −3…+3 and the like): a straight line per cell through the values' tables, so
//!   a table can follow the setting; tested on the held-out photos against the group's single table.

use crate::analyse::{self, Record};
use crate::colour;
use crate::grid::Lut;
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Size of a group's table, and of the tables a setting's values get (less data each).
pub const GROUP_SIZE: usize = 33;
pub const VALUE_SIZE: usize = 17;
/// The most pairs one fit holds: past it, each photo gives fewer.
const MAX_PAIRS: usize = 4_000_000;
/// The settings that name a picture style, by maker.
const STYLE_KEYS: &[&str] = &[
    "PictureControlName",
    "CreativeStyle",
    "FilmMode",
    "PictureStyle",
    "PhotoStyle",
];
/// Settings never weighed: they describe the photo, not how the camera rendered it.
const NOT_RENDERING: &[&str] = &["ISO", "ExposureCompensation", "PictureControlBase"];

pub fn style_of(r: &Record) -> String {
    STYLE_KEYS
        .iter()
        .find_map(|k| r.settings.get(*k).cloned())
        .unwrap_or_else(|| "default".into())
}

pub fn is_test(id: &str) -> bool {
    u64::from_str_radix(id, 16)
        .map(|v| v % 5 == 0)
        .unwrap_or(false)
}

/// A setting's value as a number, where it is one: "+1", "-2 (soft)", "0 (normal)", or the words cameras use
/// for the middle and the ends.
pub fn numeric(v: &str) -> Option<f64> {
    let t = v.trim();
    let lead: String = t
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
        .collect();
    if let Ok(n) = lead.parse::<f64>() {
        return Some(n);
    }
    match t.to_ascii_lowercase().as_str() {
        "normal" | "standard" => Some(0.0),
        "low" | "soft" | "weak" => Some(-1.0),
        "high" | "hard" | "strong" => Some(1.0),
        _ => None,
    }
}

/// A setting's value as it is grouped: a white balance given in kelvin (a different number nearly every photo)
/// is one value, "Kelvin (set)", against the modes (Auto1, Daylight…).
fn category<'a>(key: &str, value: &'a str) -> &'a str {
    if key == "WhiteBalance"
        && value.ends_with('K')
        && value[..value.len() - 1].chars().all(|c| c.is_ascii_digit())
    {
        return "Kelvin (set)";
    }
    value
}

fn safe(s: &str) -> String {
    let t: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    t.trim_matches('-').to_string()
}

/// The pairs of `ids`, each photo weighing the same, thinned so the whole stays under `MAX_PAIRS`.
fn gather(out: &Path, ids: &[&str]) -> Vec<([f32; 3], [f32; 3], f64)> {
    let per = (MAX_PAIRS / ids.len().max(1)).max(50);
    let mut pairs = Vec::new();
    for id in ids {
        let Ok(s) = analyse::read_samples(out, id) else {
            continue;
        };
        let step = (s.len() as f64 / per as f64).max(1.0);
        let take = ((s.len() as f64 / step) as usize).max(1);
        let w = 1.0 / take as f64;
        for k in 0..take {
            let p = s[(k as f64 * step) as usize];
            pairs.push(([p[0], p[1], p[2]], [p[3], p[4], p[5]], w));
        }
    }
    pairs
}

/// Mean over photos of each photo's mean ΔE: Tonalité's defaults, and through `lut`.
fn test_error(out: &Path, ids: &[&str], lut: Option<&Lut>) -> (f64, f64, usize) {
    let (mut before, mut after, mut n) = (0f64, 0f64, 0usize);
    for id in ids {
        let Ok(s) = analyse::read_samples(out, id) else {
            continue;
        };
        if s.is_empty() {
            continue;
        }
        let (mut b, mut a) = (0f64, 0f64);
        for p in &s {
            let (i, t) = ([p[0], p[1], p[2]], [p[3], p[4], p[5]]);
            b += colour::delta_e(i, t) as f64;
            a += colour::delta_e(lut.map(|l| l.eval(i)).unwrap_or(i), t) as f64;
        }
        before += b / s.len() as f64;
        after += a / s.len() as f64;
        n += 1;
    }
    (before / n.max(1) as f64, after / n.max(1) as f64, n)
}

/// How far apart two tables are over the colours a group holds: the mean ΔE between their outputs.
fn table_distance(a: &Lut, b: &Lut, inputs: &[[f32; 3]]) -> f64 {
    inputs
        .iter()
        .map(|i| colour::delta_e(a.eval(*i), b.eval(*i)) as f64)
        .sum::<f64>()
        / inputs.len().max(1) as f64
}

#[derive(Serialize)]
pub struct GroupResult {
    pub camera: String,
    pub style: String,
    pub photos: usize,
    pub test_photos: usize,
    pub before: f64,
    pub after: f64,
    pub table: String,
    pub settings: Vec<SettingResult>,
}

#[derive(Serialize)]
pub struct SettingResult {
    pub setting: String,
    /// Each value and its photo count.
    pub values: Vec<(String, usize)>,
    /// The largest distance between two values' tables (ΔE ×100).
    pub effect: f64,
    /// Two halves of the commonest value: the measure's own noise.
    pub noise: f64,
    /// For a numeric setting: held-out error with the per-setting line, against the group's single table.
    pub numeric: Option<(f64, f64)>,
}

pub struct Options {
    pub out: PathBuf,
    pub min_photos: usize,
    pub min_per_value: usize,
}

pub fn run(opt: &Options) -> Result<()> {
    let text = std::fs::read_to_string(opt.out.join("images.jsonl"))
        .context("no images.jsonl: run `analyse` first")?;
    let records: Vec<Record> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let mut groups: BTreeMap<(String, String), Vec<&Record>> = BTreeMap::new();
    for r in &records {
        groups
            .entry((r.model.clone(), style_of(r)))
            .or_default()
            .push(r);
    }
    println!("fit: {} photos in {} groups", records.len(), groups.len());
    let mut results = Vec::new();
    for ((camera, style), rs) in &groups {
        if rs.len() < opt.min_photos {
            continue;
        }
        let train: Vec<&str> = rs
            .iter()
            .filter(|r| !is_test(&r.id))
            .map(|r| r.id.as_str())
            .collect();
        let test: Vec<&str> = rs
            .iter()
            .filter(|r| is_test(&r.id))
            .map(|r| r.id.as_str())
            .collect();
        let t0 = std::time::Instant::now();
        let lut = Lut::fit(GROUP_SIZE, &gather(&opt.out, &train));
        let (before, after, n_test) = test_error(&opt.out, &test, Some(&lut));
        let table = opt
            .out
            .join("luts")
            .join(safe(camera))
            .join(format!("{}.cube", safe(style)));
        lut.write_cube(&table, &format!("{camera} · {style} (camera matching)"))?;
        println!(
            "fit: {camera} · {style}: {} photos, held-out {n_test}: {before:.2} → {after:.2} ΔE, {:.0} s",
            rs.len(),
            t0.elapsed().as_secs_f64()
        );
        // The colours this group holds, to weigh tables over.
        let inputs: Vec<[f32; 3]> = gather(
            &opt.out,
            &train
                .iter()
                .copied()
                .step_by((train.len() / 60).max(1))
                .collect::<Vec<_>>(),
        )
        .iter()
        .step_by(37)
        .map(|p| p.0)
        .take(20_000)
        .collect();
        let settings = weigh_settings(opt, rs, &lut, &inputs);
        results.push(GroupResult {
            camera: camera.clone(),
            style: style.clone(),
            photos: rs.len(),
            test_photos: n_test,
            before,
            after,
            table: table
                .strip_prefix(&opt.out)
                .unwrap_or(&table)
                .display()
                .to_string(),
            settings,
        });
    }
    std::fs::write(
        opt.out.join("fit.json"),
        serde_json::to_string_pretty(&results)?,
    )?;
    std::fs::write(
        opt.out.join("report.md"),
        report(&records, &results, &opt.out),
    )?;
    println!(
        "fit: wrote {} and {}",
        opt.out.join("report.md").display(),
        opt.out.join("fit.json").display()
    );
    Ok(())
}

fn weigh_settings(
    opt: &Options,
    rs: &[&Record],
    group_lut: &Lut,
    inputs: &[[f32; 3]],
) -> Vec<SettingResult> {
    let mut keys: BTreeMap<&str, BTreeMap<&str, Vec<&Record>>> = BTreeMap::new();
    for r in rs {
        for (k, v) in &r.settings {
            if STYLE_KEYS.contains(&k.as_str()) || NOT_RENDERING.contains(&k.as_str()) {
                continue;
            }
            keys.entry(k)
                .or_default()
                .entry(category(k, v))
                .or_default()
                .push(r);
        }
    }
    let mut out = Vec::new();
    for (key, values) in keys {
        let big: Vec<(&str, &Vec<&Record>)> = values
            .iter()
            .filter(|(_, v)| v.len() >= opt.min_per_value)
            .map(|(k, v)| (*k, v))
            .collect();
        if big.len() < 2 || values.len() > 16 {
            continue;
        }
        let mut tables: Vec<(&str, Lut, usize)> = Vec::new();
        for (v, recs) in &big {
            let ids: Vec<&str> = recs
                .iter()
                .filter(|r| !is_test(&r.id))
                .map(|r| r.id.as_str())
                .collect();
            if ids.len() >= 3 {
                tables.push((v, Lut::fit(VALUE_SIZE, &gather(&opt.out, &ids)), recs.len()));
            }
        }
        if tables.len() < 2 {
            continue;
        }
        let mut effect = 0f64;
        for i in 0..tables.len() {
            for j in i + 1..tables.len() {
                effect = effect.max(table_distance(&tables[i].1, &tables[j].1, inputs));
            }
        }
        // The noise: the commonest value's photos in two halves.
        let (_, commonest) = big.iter().max_by_key(|(_, r)| r.len()).unwrap();
        let ids: Vec<&str> = commonest.iter().map(|r| r.id.as_str()).collect();
        let (a, b): (Vec<&str>, Vec<&str>) =
            ids.iter()
                .enumerate()
                .fold((vec![], vec![]), |(mut a, mut b), (k, id)| {
                    if k % 2 == 0 {
                        a.push(*id)
                    } else {
                        b.push(*id)
                    }
                    (a, b)
                });
        let noise = table_distance(
            &Lut::fit(VALUE_SIZE, &gather(&opt.out, &a)),
            &Lut::fit(VALUE_SIZE, &gather(&opt.out, &b)),
            inputs,
        );
        let numeric = numeric_model(opt, &tables, &big, group_lut);
        out.push(SettingResult {
            setting: key.to_string(),
            values: values
                .iter()
                .map(|(v, r)| (v.to_string(), r.len()))
                .collect(),
            effect,
            noise,
            numeric,
        });
    }
    out.sort_by(|a, b| (b.effect / b.noise.max(1e-6)).total_cmp(&(a.effect / a.noise.max(1e-6))));
    out
}

/// A straight line per cell through the values' tables, for a setting whose values are numbers: tested on the
/// held-out photos of those values, against the group's single table. (with-line, single-table)
fn numeric_model(
    opt: &Options,
    tables: &[(&str, Lut, usize)],
    big: &[(&str, &Vec<&Record>)],
    group_lut: &Lut,
) -> Option<(f64, f64)> {
    let xs: Vec<(f64, &Lut, f64)> = tables
        .iter()
        .filter_map(|(v, l, n)| numeric(v).map(|x| (x, l, *n as f64)))
        .collect();
    if xs.len() < 2 || xs.len() != tables.len() {
        return None;
    }
    let n = xs[0].1.v.len();
    let (sw, sx, sxx) = xs.iter().fold((0.0, 0.0, 0.0), |(a, b, c), (x, _, w)| {
        (a + w, b + w * x, c + w * x * x)
    });
    let den = sw * sxx - sx * sx;
    if den.abs() < 1e-9 {
        return None;
    }
    let (mut a, mut b) = (vec![[0f32; 3]; n], vec![[0f32; 3]; n]);
    for cell in 0..n {
        for c in 0..3 {
            let (sy, sxy) = xs.iter().fold((0.0, 0.0), |(p, q), (x, l, w)| {
                (p + w * l.v[cell][c] as f64, q + w * x * l.v[cell][c] as f64)
            });
            let slope = (sw * sxy - sx * sy) / den;
            a[cell][c] = ((sy - slope * sx) / sw) as f32;
            b[cell][c] = slope as f32;
        }
    }
    let size = xs[0].1.n;
    let (mut with_line, mut single, mut m) = (0f64, 0f64, 0usize);
    for (v, recs) in big {
        let Some(x) = numeric(v) else { continue };
        let at = Lut {
            n: size,
            v: a.iter()
                .zip(&b)
                .map(|(p, q)| {
                    [
                        p[0] + x as f32 * q[0],
                        p[1] + x as f32 * q[1],
                        p[2] + x as f32 * q[2],
                    ]
                    .map(|t| t.clamp(0.0, 1.0))
                })
                .collect(),
        };
        let test: Vec<&str> = recs
            .iter()
            .filter(|r| is_test(&r.id))
            .map(|r| r.id.as_str())
            .collect();
        if test.is_empty() {
            continue;
        }
        let (_, e_line, k) = test_error(&opt.out, &test, Some(&at));
        let (_, e_single, _) = test_error(&opt.out, &test, Some(group_lut));
        with_line += e_line * k as f64;
        single += e_single * k as f64;
        m += k;
    }
    (m > 0).then(|| (with_line / m as f64, single / m as f64))
}

fn report(records: &[Record], results: &[GroupResult], out: &Path) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Camera colour fit\n");
    let _ = writeln!(
        s,
        "{} photos measured (Tonalité at its defaults against each RAW's embedded JPEG, both in Display P3). Distances are mean OKLab ΔE ×100 per photo, on photos held out of the fit (one in five).\n",
        records.len()
    );
    // What failed, by stage.
    if let Ok(text) = std::fs::read_to_string(out.join("failed.jsonl")) {
        let mut stages: BTreeMap<String, usize> = BTreeMap::new();
        for l in text.lines() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(l) {
                *stages
                    .entry(v["stage"].as_str().unwrap_or("?").to_string())
                    .or_default() += 1;
            }
        }
        if !stages.is_empty() {
            let _ = writeln!(
                s,
                "Not measured: {}.\n",
                stages
                    .iter()
                    .map(|(k, v)| format!("{v} at {k}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    let _ = writeln!(
        s,
        "## Tables\n\n| Camera | Style | Photos | Held out | Defaults → camera | With the table | Table |\n|---|---|---|---|---|---|---|"
    );
    for g in results {
        // A group none of whose photos fell in the held-out fifth was not tested: no score, rather than a perfect one.
        let (before, after) = if g.test_photos == 0 {
            ("not tested".to_string(), "—".to_string())
        } else {
            (format!("{:.2}", g.before), format!("{:.2}", g.after))
        };
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | `{}` |",
            g.camera, g.style, g.photos, g.test_photos, before, after, g.table
        );
    }
    let _ = writeln!(
        s,
        "\n## What the settings do\n\nPer group, each setting that took two or more values on enough photos: the largest distance between its values' tables, against the noise (two halves of the commonest value). A ratio well above 1 is a setting that changes the rendering. For a number-valued setting, the held-out error with a table that follows it, against the group's single table.\n"
    );
    for g in results.iter().filter(|g| !g.settings.is_empty()) {
        let _ = writeln!(
            s,
            "### {} · {}\n\n| Setting | Values (photos) | Effect | Noise | Ratio | Following it / single table |\n|---|---|---|---|---|---|",
            g.camera, g.style
        );
        for st in &g.settings {
            let vals = st
                .values
                .iter()
                .map(|(v, n)| format!("{v} ({n})"))
                .collect::<Vec<_>>()
                .join(", ");
            let num = st
                .numeric
                .map(|(a, b)| format!("{a:.2} / {b:.2}"))
                .unwrap_or_else(|| "—".into());
            let _ = writeln!(
                s,
                "| {} | {} | {:.2} | {:.2} | {:.1} | {} |",
                st.setting,
                vals,
                st.effect,
                st.noise,
                st.effect / st.noise.max(1e-6),
                num
            );
        }
        let _ = writeln!(s);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_as_numbers_where_they_are() {
        assert_eq!(numeric("+1"), Some(1.0));
        assert_eq!(numeric("-2 (soft)"), Some(-2.0));
        assert_eq!(numeric("0 (normal)"), Some(0.0));
        assert_eq!(numeric("Normal"), Some(0.0));
        assert_eq!(numeric("Hard"), Some(1.0));
        assert_eq!(numeric("Auto"), None);
        assert_eq!(numeric("F0/Standard (Provia)"), None);
    }

    #[test]
    fn the_held_out_split_is_one_in_five_and_stable() {
        let ids: Vec<String> = (0..5000)
            .map(|k| analyse::id_of(&format!("2024/{k}.NEF")))
            .collect();
        let n = ids.iter().filter(|i| is_test(i)).count();
        assert!((900..1100).contains(&n), "{n}");
        assert_eq!(ids.iter().filter(|i| is_test(i)).count(), n);
    }
}
