// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::MosaicParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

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
  // 1: the chroma plane holds red and blue as differences from their four greens, code(red or blue) less the mean
  // of its greens' codes, both on the luma plane's scale, from the middle of `chroma_range`; 0: red and blue
  // themselves (`mosaic_pack.wgsl`).
  differences: u32,
  // Holding differences: up to this many codes either way they are kept as they are; beyond it, squeezed so that
  // the largest possible (the luma range's span) reaches `chroma_range`'s ends, and none is clipped.
  difference_knee: f32,
  // 1: the mosaic as a picture, every sensel where the sensor has it on a luma plane the sensor's size, through
  // the luma plane's curve, with a neutral 4:2:0 chroma plane (a grey picture any player shows); 0: its four
  // Bayer planes (`plane_size` each) in 4:2:2.
  picture: u32,
}
