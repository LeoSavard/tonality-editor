// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! `tonality-dev stock ends <file>`: what the ends a colour stock's graphs do not show could weigh (below).
//! `tonality-dev stock check <file>`: a stock file as an import would take it (docs/STOCKS.md) — refused with the
//! quantity and range, or its fitted curve, how closely the fit follows the sheet's points, and, for a curve in
//! lux·seconds with the sheet's ISO, where its speed point falls against that ISO.

use anyhow::{Result, bail};
use std::path::Path;
use tonality_color::stock::{ExposureUnit, Fit, StockFile};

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
        let c = file.colour.as_ref().unwrap();
        println!("a colour reversal stock, ISO {}", c.iso);
        for (name, l) in [("red", &c.red), ("green", &c.green), ("blue", &c.blue)] {
            let p = &l.curve.points;
            println!(
                "{name} layer: {} points, log H {:.2} to {:.2} lux·s, D-max {:.2}, D-min {:.2}; sensitivity over {}–{} nm",
                p.len(),
                p[0][0],
                p[p.len() - 1][0],
                p[0][1],
                p[p.len() - 1][1],
                l.sensitivity.covers[0],
                l.sensitivity.covers[1]
            );
        }
        return Ok(());
    };
    let s = &bw.sensitivity;
    let sampled: Vec<String> = s
        .normalised()
        .iter()
        .enumerate()
        .map(|(i, v)| format!("{:.0} {v:.3}", tonality_color::stock::nm(i)))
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

/// How a spectrum is filled past the ends of its graph, for `ends`: none of these is what an import does.
#[derive(Clone, Copy, PartialEq)]
enum Fill {
    /// Nothing past the graph: no sensitivity, no dye.
    Zero,
    /// The value at the graph's last sample, held.
    Hold,
    /// The trace's last step, continued in the graph's own scale (down to a log scale's floor, or to 0).
    Slope,
}

/// `s` on the model's grid, linear, filled past its graph's ends by `fill`; and which samples those are.
fn filled(s: &tonality_color::stock::Spectrum, fill: Fill) -> ([f64; 36], [bool; 36]) {
    use tonality_color::stock::{SpectrumUnit, nm};
    let log = s.unit == SpectrumUnit::Log10;
    let lin = |v: Option<f64>| match v {
        None => 0.0,
        Some(v) if log => 10f64.powf(v),
        Some(v) => v,
    };
    let inside = |i: usize| (s.covers[0]..=s.covers[1]).contains(&nm(i));
    let first = (0..36).find(|&i| inside(i)).unwrap_or(0);
    let last = (0..36).rfind(|&i| inside(i)).unwrap_or(35);
    let mut out = [0.0; 36];
    let mut missing = [false; 36];
    for i in 0..36 {
        if inside(i) {
            out[i] = lin(s.values[i]);
            continue;
        }
        missing[i] = true;
        // The edge sample, the one inward of it, and how many steps past the edge this sample is.
        let (edge, inward, steps) = if i < first {
            (first, first + 1, (first - i) as f64)
        } else {
            (last, last - 1, (i - last) as f64)
        };
        out[i] = match (fill, s.values[edge], s.values[inward]) {
            (Fill::Zero, ..) | (_, None, _) => 0.0,
            (Fill::Hold, e, _) => lin(e),
            (Fill::Slope, Some(e), Some(n)) => {
                let v = e + (e - n) * steps;
                match s.floor {
                    Some(f) if log && v < f => 0.0,
                    _ if log => 10f64.powf(v),
                    _ => v.max(0.0),
                }
            }
            (Fill::Slope, e, None) => lin(e),
        };
    }
    (out, missing)
}

/// `tonality-dev stock ends <file>`: a colour stock's file read without the import's check, and what the
/// wavelengths its graphs do not show could weigh — each layer's share of its response from them, the share of
/// the viewing light there, and how far the rendered slide moves between filling them with nothing, with the
/// graph's last value, and with its last slope. A measurement for deciding what an import should do; an import
/// itself fills nothing (docs/STOCKS.md).
pub fn ends(path: &Path) -> Result<()> {
    use palette::color_difference::Ciede2000;
    use tonality_color::slide::{
        Densitometer, Slide, light_table_share, parse_spectrum, stand_in_standards,
    };
    use tonality_color::stock::nm;

    let file: StockFile = serde_json::from_slice(&std::fs::read(path)?)?;
    let Some(c) = &file.colour else {
        bail!("{}: not a colour stock", path.display());
    };
    let read = |var: &str| {
        std::env::var(var)
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok())
    };
    let (meter, reference) = match (read("TONALITY_STATUS_A"), read("TONALITY_ISO_DAYLIGHT")) {
        (Some(a), Some(d)) => {
            println!(
                "measured through the standards TONALITY_STATUS_A and TONALITY_ISO_DAYLIGHT name"
            );
            (
                Densitometer::parse(&a).map_err(anyhow::Error::msg)?,
                parse_spectrum(&d).map_err(anyhow::Error::msg)?,
            )
        }
        _ => {
            println!(
                "measured through the stand-in densitometer and D55, NOT ISO 5-3 Status A and ISO 7589 daylight: \
                 set TONALITY_STATUS_A and TONALITY_ISO_DAYLIGHT for the real ones"
            );
            stand_in_standards()
        }
    };
    let layers = [("red", &c.red), ("green", &c.green), ("blue", &c.blue)];
    let dyes = [
        ("cyan", &c.cyan),
        ("magenta", &c.magenta),
        ("yellow", &c.yellow),
    ];
    let lights = [
        (
            "daylight (D65)",
            tonality_color::spectral::light("daylight", 6500.0).unwrap(),
        ),
        (
            "tungsten (2,848 K)",
            tonality_color::spectral::light("tungsten", 2848.0).unwrap(),
        ),
    ];
    let names = |m: &[bool; 36]| {
        let v: Vec<String> = (0..36)
            .filter(|&i| m[i])
            .map(|i| format!("{:.0}", nm(i)))
            .collect();
        if v.is_empty() {
            "none".into()
        } else {
            format!("{} nm", v.join(", "))
        }
    };

    println!(
        "\nSensitivities: each layer's share of its response to a white surface that comes from past its graph"
    );
    for (name, l) in layers {
        let s = &l.sensitivity;
        let (_, missing) = filled(s, Fill::Zero);
        println!(
            "  {name}: the sheet covers {}–{} nm; not shown: {}",
            s.covers[0],
            s.covers[1],
            names(&missing)
        );
        for (fill, label) in [(Fill::Hold, "held"), (Fill::Slope, "slope")] {
            let (v, _) = filled(s, fill);
            let shares: Vec<String> = lights
                .iter()
                .map(|(ln, light)| {
                    let all: f64 = (0..36).map(|i| v[i] * light[i]).sum();
                    let out: f64 = (0..36)
                        .filter(|&i| missing[i])
                        .map(|i| v[i] * light[i])
                        .sum();
                    format!(
                        "{ln} {:.3} % ({:+.4} stop)",
                        100.0 * out / all,
                        (all / (all - out)).log2()
                    )
                })
                .collect();
            println!("    {label:<6} {}", shares.join("; "));
        }
    }

    println!(
        "\nDyes: the share of the light table's X, Y, Z at the wavelengths a dye's graph does not show"
    );
    for (name, d) in dyes {
        let (_, missing) = filled(d, Fill::Zero);
        let share = light_table_share(|i| missing[i]);
        let edge: Vec<String> = (0..36)
            .filter(|&i| {
                !missing[i]
                    && (i == 0
                        || i == 35
                        || missing[i.saturating_sub(1)]
                        || missing[(i + 1).min(35)])
            })
            .map(|i| format!("{:.0} nm {:.3}", nm(i), d.values[i].unwrap_or(0.0)))
            .collect();
        println!(
            "  {name}: covers {}–{} nm; not shown: {}; at its ends {}; X {:.4} %, Y {:.4} %, Z {:.4} %",
            d.covers[0],
            d.covers[1],
            names(&missing),
            edge.join(", "),
            100.0 * share[0],
            100.0 * share[1],
            100.0 * share[2]
        );
    }

    let build = |sens: Fill, dye: Fill| {
        Slide::from_parts(
            layers.map(|(_, l)| l.curve.points.iter().map(|p| (p[0], p[1])).collect()),
            layers.map(|(_, l)| filled(&l.sensitivity, sens).0),
            dyes.map(|(_, d)| filled(d, dye).0),
            c.iso,
        )
    };
    // Scene colours: a lattice over linear Rec.2020 around middle grey, black left out.
    let steps = [0.0, 0.05, 0.18, 0.45, 0.9];
    let mut colours: Vec<[f64; 3]> = Vec::new();
    for r in steps {
        for g in steps {
            for b in steps {
                if r + g + b > 0.0 {
                    colours.push([r, g, b]);
                }
            }
        }
    }
    let lab = |rgb: [f64; 3]| {
        let s = tonality_color::mat::apply(&tonality_color::mat::REC2020_TO_SRGB, &rgb);
        crate::parity::lab(&[s[0] as f32, s[1] as f32, s[2] as f32])
    };
    println!(
        "\nThe rendered slide, against nothing past the graphs (ΔE2000 over {} scene colours; 1 is about the least \
         difference seen side by side)",
        colours.len()
    );
    let base = build(Fill::Zero, Fill::Zero);
    for (ln, light) in &lights {
        println!("  {ln}");
        let of = |s: &Slide| -> Vec<_> {
            colours
                .iter()
                .map(|&c| lab(s.render(c, light, &meter, &reference)))
                .collect()
        };
        let zero = of(&base);
        for (label, s, d) in [
            ("sensitivities held", Fill::Hold, Fill::Zero),
            ("sensitivities by slope", Fill::Slope, Fill::Zero),
            ("dyes held", Fill::Zero, Fill::Hold),
            ("dyes by slope", Fill::Zero, Fill::Slope),
            ("both held", Fill::Hold, Fill::Hold),
            ("both by slope", Fill::Slope, Fill::Slope),
        ] {
            let other = of(&build(s, d));
            let mut de: Vec<(f32, usize)> = zero
                .iter()
                .zip(&other)
                .enumerate()
                .map(|(i, (a, b))| (a.difference(*b), i))
                .collect();
            de.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mean = de.iter().map(|d| d.0).sum::<f32>() / de.len() as f32;
            let (max, at) = de[de.len() - 1];
            println!(
                "    {label:<24} mean {mean:.3}  p99 {:.3}  max {max:.3} at scene {:?}",
                de[de.len() * 99 / 100].0,
                colours[at]
            );
        }
    }
    Ok(())
}
