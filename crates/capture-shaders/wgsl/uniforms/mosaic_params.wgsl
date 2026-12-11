// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
// Generated from `nle_shaders::MosaicParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `NLE_WRITE_UNIFORMS=1 cargo test -p nle-shaders`.

struct MosaicParams {
  // Size of each Bayer plane: half the sensor's (2112 × 1512 for 4224 × 3024).
  plane_size: vec2u,
  // Unpacking: the sensel written at (0, 0) of the mosaic out ((1, 1): Tonalité's ingest starts on red).
  origin: vec2u,
  // Unpacking: size of the mosaic written (the developed frame's).
  out_size: vec2u,
  // The sensels' full scale: 4095 for 12 bits.
  full_scale: f32,
  // Unpacking: what the mosaic written multiplies the sensels by (16: black 256 and white 65520 for 16 and 4095,
  // the clean decoder's scale, keeping the fractions the curve gives back).
  out_scale: f32,
  // The codes for `curve_zero` and for full scale in the luma plane (64 and 940 in video range)…
  luma_range: vec2f,
  // …and in the chroma plane (64 and 960).
  chroma_range: vec2f,
  // Where the square root starts, in sensels: black less the sensor's read noise over its shot-noise gain (10 for
  // the main camera's black of 16); 0 in a take written before it existed (`mosaic_curve.wgsl`).
  curve_zero: f32,
  _pad0: f32,
  _pad10: u32,
  _pad11: u32,
}
