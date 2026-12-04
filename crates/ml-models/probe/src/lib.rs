// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Any ONNX graphs as burn code: `build.rs` generates one module for each `*.onnx` in the folder
//! `TONALITY_PROBE_ONNX` names, and [`run`] calls the one asked for by name. For the conversion's tests on tiny
//! graphs (addons/onnxfix_test.py writes them, with ONNX Runtime's answers) and for trying a model before it has a
//! crate of its own: `tonality-ml probe` (feature `probe`) runs each and compares. Never in a release build, and
//! without the folder there are no graphs at all.
#![allow(clippy::all, unused)]
#![recursion_limit = "256"]

use burn::prelude::*;
use burn::tensor::DType;
use burn_store::{BurnpackStore, ModuleSnapshot};

fn next(inputs: &mut impl Iterator<Item = TensorData>) -> Result<TensorData, String> {
    inputs
        .next()
        .ok_or_else(|| "the graph takes more inputs than were given".to_string())
}

fn float<const D: usize>(data: TensorData, device: &Device, floats: Option<DType>) -> Tensor<D> {
    // Made in the precision asked for: made in the device's own first and cast after, an f32 input would
    // already have been rounded to f16.
    match floats {
        Some(dtype) => Tensor::<D>::from_data(data, (device, dtype)),
        None => Tensor::<D>::from_data(data, device),
    }
}

include!(concat!(env!("OUT_DIR"), "/probe/cases.rs"));
