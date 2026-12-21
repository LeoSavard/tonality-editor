// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::OutputParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct OutputParams {
  // Size of the developed frame being read.
  in_size: vec2u,
  // Size of the luma plane written: even, and no larger than `in_size` less `origin`.
  out_size: vec2u,
  // The developed frame's pixel written first, at (0, 0): RCD's outermost two rows and columns are off
  // colour (it has no neighbours there), so the output leaves them out.
  origin: vec2u,
  _pad0: u32,
  _pad1: u32,
  // White-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's scale folded in: E = 1 is
  // HLG's peak, and diffuse white goes to 0.2647 (75 % signal, ITU-R BT.2408).
  to_output: mat3x3f,
}
