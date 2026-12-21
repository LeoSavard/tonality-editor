// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A graph's answers here against the ones ONNX Runtime gave for the same inputs when the graph was exported.
//!
//! The export records them (addons/reference.py): `<name>.parity.json` names the graph, and beside it each input
//! and output is a file of little-endian f32. burn's outputs for those inputs, in the precision the model runs in,
//! are then compared with the recorded ones: a conversion that imports and compiles can still compute something
//! else (a weight that was never written, an operator read differently, f16 running out of digits), and only the
//! numbers show it.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Values and the shape they have.
#[derive(Clone, Debug)]
pub struct Values {
    pub shape: Vec<usize>,
    pub values: Vec<f32>,
}

impl Values {
    /// The values as the integers they are, for a graph's integer input: a reference records every tensor as f32
    /// (addons/reference.py), so SAM 2.1's labels, int64 in its graph, are whole numbers stored as f32 there, and are
    /// fed back as integers. An error where one isn't whole.
    pub fn integers(&self) -> Result<Vec<i64>> {
        self.values
            .iter()
            .map(|v| {
                ensure!(
                    v.fract() == 0.0 && v.is_finite(),
                    "{v} is not a whole number"
                );
                Ok(*v as i64)
            })
            .collect()
    }
}

/// What an export recorded for one set of inputs.
#[derive(Debug)]
pub struct Reference {
    /// The file's name without `.parity.json`.
    pub name: String,
    /// The graph the inputs are for: a model's id, or a probed graph's file name.
    pub graph: String,
    pub inputs: Vec<Values>,
    pub outputs: Vec<Values>,
}

#[derive(Deserialize)]
struct Record {
    graph: String,
    inputs: Vec<Recorded>,
    outputs: Vec<Recorded>,
}

#[derive(Deserialize)]
struct Recorded {
    file: String,
    shape: Vec<usize>,
}

impl Reference {
    pub fn read(json: &Path) -> Result<Self> {
        let record: Record = serde_json::from_slice(&std::fs::read(json)?)
            .with_context(|| format!("reading {}", json.display()))?;
        let dir = json.parent().unwrap_or(Path::new("."));
        let tensors = |list: Vec<Recorded>| -> Result<Vec<Values>> {
            list.into_iter()
                .map(|r| {
                    let path = dir.join(&r.file);
                    let bytes = std::fs::read(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    let values: Vec<f32> = bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b))
                        .collect();
                    ensure!(
                        values.len() == r.shape.iter().product::<usize>(),
                        "{} holds {} values, its shape {:?} says otherwise",
                        path.display(),
                        values.len(),
                        r.shape
                    );
                    Ok(Values {
                        shape: r.shape,
                        values,
                    })
                })
                .collect()
        };
        let name = json
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".parity.json"))
            .context("a reference is named <name>.parity.json")?;
        Ok(Self {
            name: name.to_string(),
            graph: record.graph,
            inputs: tensors(record.inputs)?,
            outputs: tensors(record.outputs)?,
        })
    }

    /// Every reference in `dir`, by name.
    pub fn all(dir: &Path) -> Result<Vec<PathBuf>> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with(".parity.json"))
            })
            .collect();
        found.sort();
        Ok(found)
    }
}

/// How far one output is from the recorded one.
#[derive(Clone, Copy, Debug)]
pub struct Difference {
    /// The largest |Δ|; infinite when a value here isn't a number where the recorded one is.
    pub max: f32,
    pub mean: f32,
    /// The |Δ| that 99 % of the values stay under.
    pub p99: f32,
    /// Pearson's, 1 when both are the same constant.
    pub correlation: f32,
    /// The mean |Δ| over the mean size of the recorded values: comparable between values of different scales,
    /// which is what tells where along a graph the digits go.
    pub relative: f32,
}

/// The most one output of a model may differ from the recorded one, in the output's own units.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub mean: f32,
    pub p99: f32,
    /// The least correlation; 0 where it isn't asked for: an output that is nearly one value everywhere (a sky
    /// map without sky, a face detector's scores without a face) has none worth the name.
    pub correlation: f32,
}

impl Limits {
    pub const fn new(mean: f32, p99: f32, correlation: f32) -> Self {
        Self {
            mean,
            p99,
            correlation,
        }
    }
}

impl Difference {
    pub fn between(ours: &[f32], theirs: &[f32]) -> Result<Self> {
        ensure!(
            ours.len() == theirs.len() && !ours.is_empty(),
            "{} values here, {} recorded",
            ours.len(),
            theirs.len()
        );
        let mut deltas: Vec<f32> = ours
            .iter()
            .zip(theirs)
            .map(|(a, b)| match (a.is_finite(), b.is_finite()) {
                (true, true) => (a - b).abs(),
                // The same infinity, or both not a number: the same answer.
                (false, false) if a.is_nan() == b.is_nan() && (a.is_nan() || a == b) => 0.0,
                _ => f32::INFINITY,
            })
            .collect();
        let n = deltas.len() as f64;
        let mean = (deltas.iter().map(|d| *d as f64).sum::<f64>() / n) as f32;
        deltas.sort_by(f32::total_cmp);
        let p99 = deltas[((deltas.len() - 1) as f64 * 0.99).round() as usize];
        let max = deltas[deltas.len() - 1];
        let (ma, mb) = (
            ours.iter().map(|v| *v as f64).sum::<f64>() / n,
            theirs.iter().map(|v| *v as f64).sum::<f64>() / n,
        );
        let (mut ab, mut aa, mut bb) = (0f64, 0f64, 0f64);
        for (a, b) in ours.iter().zip(theirs) {
            let (a, b) = (*a as f64 - ma, *b as f64 - mb);
            ab += a * b;
            aa += a * a;
            bb += b * b;
        }
        let correlation = if aa == 0.0 && bb == 0.0 {
            1.0
        } else {
            (ab / (aa * bb).sqrt()) as f32
        };
        let size = theirs
            .iter()
            .filter(|v| v.is_finite())
            .map(|v| v.abs() as f64)
            .sum::<f64>()
            / n;
        let relative = if size > 0.0 {
            (mean as f64 / size) as f32
        } else {
            mean
        };
        Ok(Self {
            max,
            mean,
            p99,
            correlation,
            relative,
        })
    }

    /// What is past `limits`, if anything is. A difference that isn't a number is past any limit.
    pub fn past(&self, limits: &Limits) -> Option<String> {
        let mut past = Vec::new();
        if self.mean.is_nan() || self.mean > limits.mean {
            past.push(format!("mean |Δ| {} > {}", self.mean, limits.mean));
        }
        if self.p99.is_nan() || self.p99 > limits.p99 {
            past.push(format!("99th percentile {} > {}", self.p99, limits.p99));
        }
        if limits.correlation > 0.0
            && (self.correlation.is_nan() || self.correlation < limits.correlation)
        {
            past.push(format!(
                "correlation {} < {}",
                self.correlation, limits.correlation
            ));
        }
        (!past.is_empty()).then(|| past.join(", "))
    }
}

/// Whether two runs of one output that ought to be the same are: the one made with the kernels kept in the cache
/// and the one made with kernels compiled anew (`tonality-ml check`).
#[derive(Clone, Debug)]
pub enum Agreement {
    /// Every value the same.
    ToTheBit,
    /// Not the same, and within the limits: the last digits, as another way of computing the same thing gives.
    Within(Difference),
    /// Past the model's limits, and what is: one of the two computed something else.
    Past(Difference, String),
}

impl Agreement {
    pub fn of(kept: &[f32], anew: &[f32], limits: &Limits) -> Result<Self> {
        if kept == anew {
            return Ok(Self::ToTheBit);
        }
        let difference = Difference::between(kept, anew)?;
        Ok(match difference.past(limits) {
            Some(what) => Self::Past(difference, what),
            None => Self::Within(difference),
        })
    }
}

impl std::fmt::Display for Difference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "max |Δ| {:.6}, mean {:.7}, 99th percentile {:.6}, correlation {:.6}, relative {:.5}",
            self.max, self.mean, self.p99, self.correlation, self.relative
        )
    }
}
