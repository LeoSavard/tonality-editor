// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::PreviewParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct PreviewParams {
  // Size of the output's luma plane.
  out_size: vec2u,
  // Size of the preview written: the output's divided by `scale`, rounded down.
  preview_size: vec2u,
  // Output pixels on a side of the block that each preview pixel averages.
  scale: u32,
  // 1 to count each preview pixel into the waveforms, 0 for the picture alone.
  waves: u32,
  _pad0: u32,
  _pad1: u32,
}
