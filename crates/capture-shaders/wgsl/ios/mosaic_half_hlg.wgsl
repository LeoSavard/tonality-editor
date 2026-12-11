// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! requires: uniforms/mosaic_params.wgsl
//! requires: uniforms/half_params.wgsl
//! requires: ios/mosaic_curve.wgsl
//! requires: raw/half.wgsl
//! requires: video/hlg_block.wgsl
// The half-size develop in one pass, for a take's mosaic: a decoded frame of mosaic_pack.wgsl's (its 16-bit luma and
// chroma planes, the 10-bit codes in their high bits) → one pixel of HLG BT.2020 for each 2 × 2 block of sensels, in
// the two planes of a biplanar buffer half the sensor's size (raw/half.wgsl, video/hlg_block.wgsl). The mosaic's
// planes are a block's four sensels already, so nothing is unpacked: each code goes back through the curve
// (mosaic_curve.wgsl), and with `M.differences` red and blue are rebuilt from their four greens, as
// mosaic_unpack.wgsl rebuilds them. The sensels are taken at `M.out_scale` times the camera's, as the full develop
// reads them, and `P.black` and `P.white` are on that scale. The highlights are not reconstructed
// (half_hlg_biplanar.wgsl is the develop that does). One invocation writes a 2 × 2 block of the picture.
//
// The planes written are declared `r32uint` and `rg32uint`; on Metal the buffer's own 16-bit planes are bound, as
// for hlg_biplanar.wgsl.

// The output's chroma, as hlg_biplanar.wgsl's: 0 4:2:0, 1 4:2:2, 2 4:4:4.
override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> M: MosaicParams;
@group(0) @binding(1) var<uniform> P: HalfParams;
@group(0) @binding(2) var src_luma: texture_2d<u32>;
@group(0) @binding(3) var src_chroma: texture_2d<u32>;
@group(0) @binding(4) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(5) var chroma: texture_storage_2d<rg32uint, write>;

// The green of the even rows (blue's) and of the odd rows (red's) of block `b`, as mosaic_unpack.wgsl reads them.
fn even_green(b: vec2u) -> u32 { return textureLoad(src_luma, b, 0).r >> 6u; }
fn odd_green(b: vec2u) -> u32 { return textureLoad(src_luma, vec2u(b.x + M.plane_size.x, b.y), 0).r >> 6u; }

// A code of the plane whose codes span `range` → the sensel, normalised.
fn normal(code: f32, range: vec2f) -> f32 {
  let v = mosaic_value_f(code, M.curve_zero, M.full_scale, range) * M.out_scale;
  return max((v - P.black) / (P.white - P.black), 0.0);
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
  let code = f32(textureLoad(src_chroma, q, 0).g >> 6u);
  if (M.differences == 0u) { return normal(code, M.chroma_range); }
  // Blue's other greens: the even-row green of the block to its left, the odd-row green of the block above.
  let left = select(q.x, q.x - 1u, q.x > 0u);
  let above = select(q.y, q.y - 1u, q.y > 0u);
  let greens = even_green(q) + odd_green(q) + even_green(vec2u(left, q.y)) + odd_green(vec2u(q.x, above));
  return normal(rebuilt(code, greens), M.luma_range);
}

fn block_rgb(p: vec2u) -> vec3f {
  return half_rgb(vec2i(p), P.aligned != 0u);
}
fn put_luma(p: vec2u, code: u32) {
  textureStore(luma, p, vec4u(code, 0u, 0u, 0u));
}
fn put_chroma(c: vec2u, codes: vec2u) {
  textureStore(chroma, c, vec4u(codes, 0u, 0u));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (2u * id.x >= P.plane_size.x || 2u * id.y >= P.plane_size.y) { return; }
  hlg_block(id.xy, P.to_output, CHROMA);
}
