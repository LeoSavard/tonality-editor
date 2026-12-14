// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::GreyParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct GreyParams {
  // Size of each Bayer plane: the frame's in 2 × 2 blocks, half the sensor's (2112 × 1512 for 4224 × 3024).
  plane_size: vec2u,
  // The combined picture: 1, the half size's red and blue brought to the middle of their block, as
  // `HalfParams::aligned`.
  aligned: u32,
  // The combined picture: 1 to give the grey the half size's colour; 0 for the grey alone, as a grey picture.
  colour: u32,
  // The levels of the sensels read, on their own scale: the camera's for a 'btp2' frame (16 and 4095), `out_scale`
  // times those for a take's mosaic (256 and 65520).
  black: f32,
  white: f32,
  // The combined picture: added to the grey and to the colour before their ratio is taken, so that in the noise
  // near black the colour holds still (normalised: 1 is the sensor's white).
  floor: f32,
  _pad0: u32,
  // Each colour's correction, in the order a BGGR block's sensels lie: blue, the green of the even rows, the green
  // of the odd rows, red.
  gains: vec4f,
  // The corrections' statistics: a block counts when its four sensels are all within `low` and `high`
  // (normalised)…
  low: f32,
  high: f32,
  // …and its red and blue within `ratio` of its greens' mean, either way.
  ratio: f32,
  // 1: each sensel also corrected by the half size's colour where it lies, so that a patch of colour reads as
  // grey without the mosaic's pattern (`grey_pixels`); 0: by the corrections alone.
  local: u32,
  // The combined picture: as `OutputParams::to_output`, white-balanced camera RGB → scene-linear BT.2020, with
  // the exposure and HLG's scale folded in.
  to_output: mat3x3f,
}
