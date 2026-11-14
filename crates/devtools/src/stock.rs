// SPDX-License-Identifier: Apache-2.0
//! `sidecar-dev stock check <file>`: a stock file as an import would take it (docs/STOCKS.md) — refused with the
//! quantity and range, or its fitted curve, how closely the fit follows the sheet's points, and, for a curve in
//! lux·seconds with the sheet's ISO, where its speed point falls against that ISO.

use anyhow::{Result, bail};
use sidecar_color::stock::{ExposureUnit, Fit, StockFile};
use std::path::Path;

pub fn check(path: &Path) -> Result<()> {
    let file = match StockFile::parse(&std::fs::read(path)?) {
        Ok(f) => f,
        Err(e) => bail!("refused: {e}"),
    };
    println!(
        "{} — {} ({}), from {} ({}{})",
        file.id,
        file.name,
        file.maker,
        file.sheet.title,
        file.sheet.date,
        file.sheet
            .publication
            .as_ref()
            .map(|p| format!(", {p}"))
            .unwrap_or_default()
    );
    let Some(bw) = &file.black_and_white else {
        println!("a colour stock: checked and kept; it renders from phase 5c on");
        for (name, l) in [
            ("red", &file.colour.as_ref().unwrap().red),
            ("green", &file.colour.as_ref().unwrap().green),
            ("blue", &file.colour.as_ref().unwrap().blue),
        ] {
            curve(&format!("{name} layer"), &l.curve.points, None);
        }
        return Ok(());
    };
    let s = &bw.sensitivity;
    let sampled: Vec<String> = s
        .normalised()
        .iter()
        .enumerate()
        .map(|(i, v)| format!("{:.0} {v:.3}", sidecar_color::stock::nm(i)))
        .collect();
    println!(
        "spectral sensitivity ({:?}, the sheet covers {}–{} nm), largest 1:\n  {}",
        s.unit,
        s.covers[0],
        s.covers[1],
        sampled.join(", ")
    );
    println!(
        "characteristic curve: {}, {}; {} points, log E {:.2} to {:.2}",
        bw.curve.developer,
        bw.curve.development,
        bw.curve.points.len(),
        bw.curve.points[0][0],
        bw.curve.points[bw.curve.points.len() - 1][0]
    );
    let iso = (bw.curve.exposure == ExposureUnit::LuxSeconds)
        .then_some(bw.iso)
        .flatten();
    curve("curve", &bw.curve.points, iso);
    Ok(())
}

fn curve(label: &str, points: &[[f64; 2]], iso: Option<f64>) {
    let fit = Fit::of(points);
    let (worst, at) = fit.worst(points);
    println!(
        "{label}: fog {:.3}, gradient {:.3}, e0 {:.3}, w {:.3}, e1 {:.3}, v {:.3}, c {:.3}; rms {:.4}, worst {worst:.4} at log E {at:.2}",
        fit.fog,
        fit.gradient,
        fit.e0,
        fit.w,
        fit.e1,
        fit.v,
        fit.c,
        fit.rms(points)
    );
    let c = fit.curve();
    println!(
        "{label}: speed point (fog + 0.1) at log E {:.3}, middle grey {:.3}; toe {:.2} stops from grey, width {:.2}; \
         shoulder {:.2} stops, width {:.2}, strength {:.3}; floor {:.2} stops",
        fit.speed_point(),
        fit.grey(),
        c.toe_at,
        c.toe_width,
        c.shoulder_at,
        c.shoulder_width,
        c.shoulder,
        c.floor()
    );
    let print: Vec<String> = (-6..=6)
        .map(|x| format!("{x:+} → {:+.2}", c.print_stops(x as f64)))
        .collect();
    println!("{label}: the print, stops from grey: {}", print.join(", "));
    if let Some(iso) = iso {
        // ISO 6 (black-and-white negative film): S = 0.8 / H_m, H_m the exposure in lux·s at fog + 0.1.
        let expected = (0.8 / iso).log10();
        println!(
            "{label}: ISO {iso} puts the speed point at log E {expected:.3}; the curve's is {:+.2} stops from it",
            (fit.speed_point() - expected) / std::f64::consts::LOG10_2
        );
    }
}
