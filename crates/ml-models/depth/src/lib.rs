// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Depth Anything V2 Small, the built-in depth: the graph burn-onnx generated from its ONNX file (`src/model.rs`, kept exactly as generated: rerun
//! `dev/ml-models` to change it). A crate of its own, so it compiles once and stays cached while `tonality-ml`, which
//! runs it, changes (docs/ARCHITECTURE.md, "Machine learning").
#![recursion_limit = "256"]
#![allow(clippy::all, unused)]

#[rustfmt::skip]
mod model;
pub use model::*;
