// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/mosaic_params.wgsl
//! requires: ios/mosaic_curve.wgsl
// The develop stage's first pass: a decoded frame of mosaic_pack.wgsl's (its 16-bit luma and chroma planes, the
// 10-bit codes in their high bits) → the mosaic again, `out_scale` times the sensels, from `origin` on, for the
// RAW ingest's normalisation (RawDeveloper's `.sensels` input). One invocation unpacks one 2 × 2 block. With
// `P.differences`, red and blue are rebuilt from their four greens as decoded, as mosaic_pack.wgsl took them away
// (a difference squeezed beyond the knee comes back as far, coarser). With `P.picture`, each sensel is on the luma
// plane where the sensor has it, and the chroma plane is not read.

@group(0) @binding(0) var<uniform> P: MosaicParams;
@group(0) @binding(1) var luma: texture_2d<u32>;
@group(0) @binding(2) var chroma: texture_2d<u32>;
@group(0) @binding(3) var dst: texture_storage_2d<r32uint, write>;

fn put(x: u32, y: u32, code: f32, range: vec2f) {
  if (x < P.origin.x || y < P.origin.y) { return; }
  let p = vec2u(x - P.origin.x, y - P.origin.y);
  if (p.x >= P.out_size.x || p.y >= P.out_size.y) { return; }
  let v = mosaic_value_f(code, P.curve_zero, P.full_scale, range) * P.out_scale;
  textureStore(dst, p, vec4u(u32(round(v)), 0u, 0u, 0u));
}

// The green of the even rows (blue's) and of the odd rows (red's) of the 2 × 2 block `b`.
fn even_green(b: vec2u) -> u32 { return textureLoad(luma, b, 0).r >> 6u; }
fn odd_green(b: vec2u) -> u32 { return textureLoad(luma, vec2u(b.x + P.plane_size.x, b.y), 0).r >> 6u; }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.plane_size.x || id.y >= P.plane_size.y) { return; }
  let x = 2u * id.x;
  let y = 2u * id.y;
  if (P.picture != 0u) {
    for (var dy = 0u; dy < 2u; dy++) {
      for (var dx = 0u; dx < 2u; dx++) {
        put(x + dx, y + dy, f32(textureLoad(luma, vec2u(x + dx, y + dy), 0).r >> 6u), P.luma_range);
      }
    }
    return;
  }
  let even = even_green(id.xy);
  let odd = odd_green(id.xy);
  let rb = vec2f(textureLoad(chroma, id.xy, 0).rg >> vec2u(6u));
  // BGGR, as packed: blue at (x, y), green at (x + 1, y) and (x, y + 1), red at (x + 1, y + 1).
  put(x + 1u, y, f32(even), P.luma_range);
  put(x, y + 1u, f32(odd), P.luma_range);
  if (P.differences == 0u) {
    put(x + 1u, y + 1u, rb.x, P.chroma_range);
    put(x, y, rb.y, P.chroma_range);
    return;
  }
  // Red's other greens: the odd-row green of the block to its right, the even-row green of the block below; blue's:
  // the even-row green of the block to its left, the odd-row green of the block above (the frame's edges as packed).
  let right = select(id.x, id.x + 1u, id.x + 1u < P.plane_size.x);
  let below = select(id.y, id.y + 1u, id.y + 1u < P.plane_size.y);
  let left = select(id.x, id.x - 1u, id.x > 0u);
  let above = select(id.y, id.y - 1u, id.y > 0u);
  let red_greens = even + odd + odd_green(vec2u(right, id.y)) + even_green(vec2u(id.x, below));
  let blue_greens = even + odd + even_green(vec2u(left, id.y)) + odd_green(vec2u(id.x, above));
  let half = 0.5 * (P.chroma_range.y - P.chroma_range.x);
  let d = rb - P.chroma_range.x - half;
  let span = P.luma_range.y - P.luma_range.x;
  put(x + 1u, y + 1u, mosaic_unsqueeze(d.x, P.difference_knee, span, half) + 0.25 * f32(red_greens), P.luma_range);
  put(x, y, mosaic_unsqueeze(d.y, P.difference_knee, span, half) + 0.25 * f32(blue_greens), P.luma_range);
}
