// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::WaveformParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct WaveformParams {
  // 0 luma, 1 R′G′B′ over one another, 2 R′G′B′ side by side (a parade).
  mode: u32,
  // A trace's brightness for a count `n` in one cell is `1 - exp(-gain * n)`.
  gain: f32,
  // The scale's lines: 0 HLG signal (`ios/preview.wgsl`'s), 1 stops under the sensor's clip
  // (`ios/monitor.wgsl`'s): one at each stop, the clip at the top.
  lines: u32,
  // With the stops: where middle grey lies, 0 at the bottom to 1 at the top, marked in green; below 0, unmarked.
  marker: f32,
}
