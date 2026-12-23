// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! How far two renderings of the same develop may differ and still count as the same picture: the bounds the
//! parity harness holds the browser to (`tonality-dev parity`, crates/devtools/src/parity.rs; CLAUDE.md,
//! "Conventions"), and that the phone holds its own develop to. They are here, in the crate every side depends on,
//! so the contract with the phone (`contract/server/pipeline.json`, written by the worker's `contract` test) reads
//! them from the code rather than from a copy.

/// The mean ΔE2000 over a rendered frame, at most.
pub const MEAN_LIMIT: f32 = 0.5;
/// The 99th percentile of ΔE2000 over a rendered frame, at most.
pub const P99_LIMIT: f32 = 2.0;
