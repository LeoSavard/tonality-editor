// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
// Generated from `nle_shaders::WaveformParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `NLE_WRITE_UNIFORMS=1 cargo test -p nle-shaders`.

struct WaveformParams {
  // 0 luma, 1 R′G′B′ over one another, 2 R′G′B′ side by side (a parade).
  mode: u32,
  // A trace's brightness for a count `n` in one cell is `1 - exp(-gain * n)`.
  gain: f32,
  _pad0: u32,
  _pad1: u32,
}
