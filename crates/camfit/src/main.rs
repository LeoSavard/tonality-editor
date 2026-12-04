// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! tonality-camfit: each camera's own colour rendering, measured from the JPEG it embeds in every RAW, fitted as
//! 3D tables Tonalité's LUT tool applies (Display P3), and how the camera's settings move them.
//! Standalone, so it can become a module of Tonalité; it runs on this machine's GPU through Tonalité's engine.
//!
//!   tonality-camfit scan    --library DIR --years 2021-2026 --manifest FILE
//!   tonality-camfit copy    --library DIR --manifest FILE --to DIR
//!   tonality-camfit analyse --raw DIR --out DIR [--jobs N] [--limit N] [--retry]
//!   tonality-camfit fit     --out DIR [--min-photos N] [--min-per-value N]
//!
//! `scan` lists a library's RAWs in the years given; `copy` copies them (the library is only read); `analyse`
//! measures each photo, resumably; `fit` makes the tables and the report (`report.md`, `fit.json`, `luts/`).

mod abspace;
mod analyse;
mod colour;
mod curves;
mod exiftool;
mod fit;
mod floor;
mod grid;
mod library;
mod matrix;
mod pipelines;
mod record;

use anyhow::{Context, Result, bail};
use std::path::PathBuf;

struct Args(Vec<String>);

impl Args {
    fn value(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .position(|a| a == name)
            .and_then(|i| self.0.get(i + 1))
            .cloned()
    }
    fn path(&self, name: &str) -> Result<PathBuf> {
        self.value(name)
            .map(PathBuf::from)
            .with_context(|| format!("{name} is needed"))
    }
    fn number(&self, name: &str, default: usize) -> Result<usize> {
        self.value(name)
            .map(|v| v.parse().with_context(|| format!("{name}: a number")))
            .unwrap_or(Ok(default))
    }
    fn flag(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }
}

fn main() -> Result<()> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = all.split_first() else {
        bail!("tonality-camfit scan | copy | analyse | fit — see the top of src/main.rs");
    };
    let a = Args(rest.to_vec());
    match cmd.as_str() {
        "scan" => {
            let years = a.value("--years").unwrap_or_else(|| "2021-2026".into());
            let (from, to) = years.split_once('-').context("--years FROM-TO")?;
            let entries = library::scan(&a.path("--library")?, from.parse()?..=to.parse()?)?;
            let bytes: u64 = entries.iter().map(|e| e.size).sum();
            library::write_manifest(&entries, &a.path("--manifest")?)?;
            println!(
                "scan: {} RAW files, {:.1} GB",
                entries.len(),
                bytes as f64 / 1e9
            );
        }
        "copy" => {
            let entries = library::read_manifest(&a.path("--manifest")?)?;
            let (from, to) = (a.path("--library")?, a.path("--to")?);
            // The library is only ever read: never copy into it, nor from inside the copy.
            std::fs::create_dir_all(&to)?;
            let (f, t) = (from.canonicalize()?, to.canonicalize()?);
            if t.starts_with(&f) || f.starts_with(&t) {
                bail!(
                    "--to {} and --library {} overlap: the library must stay untouched",
                    t.display(),
                    f.display()
                );
            }
            let (copied, kept, failed) = library::copy(&entries, &from, &to)?;
            println!("copy: {copied} copied, {kept} already there, {failed} failed");
        }
        "analyse" => {
            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4);
            analyse::run(&analyse::Options {
                raw: a.path("--raw")?,
                out: a.path("--out")?,
                jobs: a.number("--jobs", cores.saturating_sub(2).max(1))?,
                limit: a.value("--limit").map(|v| v.parse()).transpose()?,
                retry: a.flag("--retry"),
                lensfun: a.value("--lensfun").map(PathBuf::from),
                records: a.flag("--records"),
                stage: a
                    .value("--stage")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| std::env::temp_dir().join("camfit-stage")),
            })?;
        }
        "curves" => curves::run(&a.path("--out")?)?,
        "ab-defaults" => abspace::run_defaults(
            &a.path("--photos")?,
            &a.path("--library")?,
            &a.path("--out")?,
            &a.path("--key")?,
            a.value("--lensfun").map(PathBuf::from).as_deref(),
        )?,
        "ab-space" => abspace::run(
            &a.path("--photos")?,
            &a.path("--library")?,
            &a.path("--out")?,
            &a.path("--key")?,
            a.value("--lensfun").map(PathBuf::from).as_deref(),
        )?,
        "pipelines" => pipelines::run(&a.path("--out")?)?,
        "matrices" => matrix::run(&a.path("--out")?)?,
        "verify" => record::verify(&a.path("--out")?)?,
        "floor" => floor::run(&a.path("--out")?, a.number("--sample", 200)?)?,
        "fit" => fit::run(&fit::Options {
            out: a.path("--out")?,
            min_photos: a.number("--min-photos", 20)?,
            min_per_value: a.number("--min-per-value", 10)?,
        })?,
        other => bail!("unknown command {other}"),
    }
    Ok(())
}
