// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! How close any global colour mapping could ever come, per photo: the floor under every table.
//!
//! For a sample of measured photos, each photo's own table (17³) is fitted to half its pairs (alternate pixels)
//! and tested on the other half. What is left is what no mapping of colour to colour can remove for that photo:
//! processing that varies across the frame (local tone mapping, vignetting control), the JPEG's own 8-bit
//! quantization and compression, noise, misregistration. Set beside it: the group's shared table, and the
//! quantization alone (the camera's colours moved by half an 8-bit step).

use crate::analyse::{self, Record};
use crate::colour;
use crate::fit::style_of;
use crate::grid::Lut;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

fn mean_de(pairs: &[[f32; 6]], f: impl Fn([f32; 3]) -> [f32; 3]) -> f64 {
    pairs
        .iter()
        .map(|p| colour::delta_e(f([p[0], p[1], p[2]]), [p[3], p[4], p[5]]) as f64)
        .sum::<f64>()
        / pairs.len().max(1) as f64
}

pub fn run(out: &Path, sample: usize) -> Result<()> {
    let text = std::fs::read_to_string(out.join("images.jsonl")).context("no images.jsonl")?;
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
    println!(
        "| Camera | Style | Photos sampled | Defaults | Own table, own pixels | Own table, other pixels | 8-bit step alone |"
    );
    println!("|---|---|---|---|---|---|---|");
    for ((camera, style), rs) in groups.iter().filter(|(_, v)| v.len() >= 100) {
        let step = (rs.len() / sample).max(1);
        let (mut d, mut own, mut other, mut quant, mut n) = (0f64, 0f64, 0f64, 0f64, 0usize);
        for r in rs.iter().step_by(step).take(sample) {
            let Ok(s) = analyse::read_samples(out, &r.id) else {
                continue;
            };
            if s.len() < 1000 {
                continue;
            }
            let (a, b): (Vec<[f32; 6]>, Vec<[f32; 6]>) =
                s.iter()
                    .enumerate()
                    .fold((vec![], vec![]), |(mut a, mut b), (k, p)| {
                        if k % 2 == 0 {
                            a.push(*p)
                        } else {
                            b.push(*p)
                        }
                        (a, b)
                    });
            let lut = Lut::fit(
                17,
                &a.iter()
                    .map(|p| ([p[0], p[1], p[2]], [p[3], p[4], p[5]], 1.0))
                    .collect::<Vec<_>>(),
            );
            d += mean_de(&s, |i| i);
            own += mean_de(&a, |i| lut.eval(i));
            other += mean_de(&b, |i| lut.eval(i));
            // The camera's colour moved by half an 8-bit step, alternately up and down: what quantization alone costs.
            quant += s
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let h = if k % 2 == 0 {
                        0.5 / 255.0
                    } else {
                        -0.5 / 255.0
                    };
                    colour::delta_e([p[3] + h, p[4] - h, p[5] + h], [p[3], p[4], p[5]]) as f64
                })
                .sum::<f64>()
                / s.len() as f64;
            n += 1;
        }
        let k = n.max(1) as f64;
        println!(
            "| {camera} | {style} | {n} | {:.2} | {:.2} | {:.2} | {:.2} |",
            d / k,
            own / k,
            other / k,
            quant / k
        );
    }
    Ok(())
}
