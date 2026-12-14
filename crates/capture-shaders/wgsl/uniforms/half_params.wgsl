// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::HalfParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct HalfParams {
  // Size of each Bayer plane, which is the picture's: half the sensor's (2112 × 1512 for 4224 × 3024), even.
  plane_size: vec2u,
  // Reading Tonalité's mosaic (`half_hlg_biplanar.wgsl`): its size, the frame's cropped to the RGGB phase…
  in_size: vec2u,
  // …and the frame's sensel at its (0, 0): (1, 1) for the iPhone's BGGR.
  origin: vec2u,
  // 1: red and blue are brought to the middle of their block from the four nearest of their colour (9, 3, 3 and
  // 1 over 16); 0: each is taken where it lies, a quarter of a pixel off (`raw/half.wgsl`).
  aligned: u32,
  _pad0: u32,
  // The levels of the sensels read, on their own scale: the camera's for a 'btp2' frame (16 and 4095), `out_scale`
  // times those for a take's mosaic (256 and 65520). Tonalité's mosaic is normalised already and needs neither.
  black: f32,
  white: f32,
  _pad1: u32,
  _pad2: u32,
  // As `OutputParams::to_output`: white-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's
  // scale folded in.
  to_output: mat3x3f,
}
