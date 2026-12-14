// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/mosaic_params.wgsl
//! requires: ios/mosaic_curve.wgsl
// A take's mosaic as its movie holds it (mosaic_pack.wgsl), read a 2 × 2 block at a time, as raw/half.wgsl and
// raw/grey.wgsl read a mosaic: a decoded frame's 16-bit luma and chroma planes, the 10-bit codes in their high bits.
// The planes are a block's four sensels already, so nothing is unpacked: each code goes back through the curve
// (mosaic_curve.wgsl), and with `M.differences` red and blue are rebuilt from their four greens, as
// mosaic_unpack.wgsl rebuilds them. With `M.picture` the four are on the luma plane where the sensor has them. The sensels are taken at `M.out_scale` times the camera's, as the full develop
// reads them, then normalised: 0 at black, 1 at the sensor's white. A block outside the frame is taken from its edge.
//
// The including entry binds `M: MosaicParams` and the two planes, `src_luma` and `src_chroma`, and says:
//   fn levels() -> vec2f   black and white on `M.out_scale`'s scale (256 and 65520 for the main camera)

// The mosaic as a picture: block `b`'s sensel `d` along and down (BGGR: blue at (0, 0), red at (1, 1)).
fn picture_code(b: vec2u, d: vec2u) -> u32 { return textureLoad(src_luma, 2u * b + d, 0).r >> 6u; }

// The green of the even rows (blue's) and of the odd rows (red's) of block `b`, as mosaic_unpack.wgsl reads them.
fn even_green(b: vec2u) -> u32 {
  if (M.picture != 0u) { return picture_code(b, vec2u(1u, 0u)); }
  return textureLoad(src_luma, b, 0).r >> 6u;
}
fn odd_green(b: vec2u) -> u32 {
  if (M.picture != 0u) { return picture_code(b, vec2u(0u, 1u)); }
  return textureLoad(src_luma, vec2u(b.x + M.plane_size.x, b.y), 0).r >> 6u;
}

// A code of the plane whose codes span `range` → the sensel, normalised.
fn normal(code: f32, range: vec2f) -> f32 {
  let v = mosaic_value_f(code, M.curve_zero, M.full_scale, range) * M.out_scale;
  let l = levels();
  return max((v - l.x) / (l.y - l.x), 0.0);
}

// A difference from the chroma plane and the sum of its four greens' codes → the red or blue's code on the luma
// plane's scale.
fn rebuilt(code: f32, greens: u32) -> f32 {
  let half = 0.5 * (M.chroma_range.y - M.chroma_range.x);
  let d = code - M.chroma_range.x - half;
  return mosaic_unsqueeze(d, M.difference_knee, M.luma_range.y - M.luma_range.x, half) + 0.25 * f32(greens);
}

fn inside(b: vec2i) -> vec2u {
  return vec2u(clamp(b, vec2i(0), vec2i(M.plane_size) - vec2i(1)));
}
fn half_green(b: vec2i) -> f32 {
  let q = inside(b);
  return 0.5 * (normal(f32(even_green(q)), M.luma_range) + normal(f32(odd_green(q)), M.luma_range));
}
fn half_red(b: vec2i) -> f32 {
  let q = inside(b);
  if (M.picture != 0u) { return normal(f32(picture_code(q, vec2u(1u, 1u))), M.luma_range); }
  let code = f32(textureLoad(src_chroma, q, 0).r >> 6u);
  if (M.differences == 0u) { return normal(code, M.chroma_range); }
  // Red's other greens: the odd-row green of the block to its right, the even-row green of the block below.
  let right = select(q.x, q.x + 1u, q.x + 1u < M.plane_size.x);
  let below = select(q.y, q.y + 1u, q.y + 1u < M.plane_size.y);
  let greens = even_green(q) + odd_green(q) + odd_green(vec2u(right, q.y)) + even_green(vec2u(q.x, below));
  return normal(rebuilt(code, greens), M.luma_range);
}
fn half_blue(b: vec2i) -> f32 {
  let q = inside(b);
  if (M.picture != 0u) { return normal(f32(picture_code(q, vec2u(0u, 0u))), M.luma_range); }
  let code = f32(textureLoad(src_chroma, q, 0).g >> 6u);
  if (M.differences == 0u) { return normal(code, M.chroma_range); }
  // Blue's other greens: the even-row green of the block to its left, the odd-row green of the block above.
  let left = select(q.x, q.x - 1u, q.x > 0u);
  let above = select(q.y, q.y - 1u, q.y > 0u);
  let greens = even_green(q) + odd_green(q) + even_green(vec2u(left, q.y)) + odd_green(vec2u(q.x, above));
  return normal(rebuilt(code, greens), M.luma_range);
}

// The block's four sensels in the order they lie: blue, the even row's green, the odd row's green, red.
fn block_sensels(b: vec2i) -> vec4f {
  let q = inside(b);
  let greens = vec2f(normal(f32(even_green(q)), M.luma_range), normal(f32(odd_green(q)), M.luma_range));
  return vec4f(half_blue(b), greens, half_red(b));
}
