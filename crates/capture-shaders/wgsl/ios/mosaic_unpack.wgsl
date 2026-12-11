// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! requires: uniforms/mosaic_params.wgsl
//! requires: ios/mosaic_curve.wgsl
// The develop stage's first pass: a decoded frame of mosaic_pack.wgsl's (its 16-bit luma and chroma planes, the
// 10-bit codes in their high bits) → the mosaic again, `out_scale` times the sensels, from `origin` on, for the
// RAW ingest's normalisation (RawDeveloper's `.sensels` input). One invocation unpacks one 2 × 2 block.

@group(0) @binding(0) var<uniform> P: MosaicParams;
@group(0) @binding(1) var luma: texture_2d<u32>;
@group(0) @binding(2) var chroma: texture_2d<u32>;
@group(0) @binding(3) var dst: texture_storage_2d<r32uint, write>;

fn put(x: u32, y: u32, code: u32, range: vec2f) {
  if (x < P.origin.x || y < P.origin.y) { return; }
  let p = vec2u(x - P.origin.x, y - P.origin.y);
  if (p.x >= P.out_size.x || p.y >= P.out_size.y) { return; }
  let v = mosaic_value(code, P.curve_zero, P.full_scale, range) * P.out_scale;
  textureStore(dst, p, vec4u(u32(round(v)), 0u, 0u, 0u));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.plane_size.x || id.y >= P.plane_size.y) { return; }
  let x = 2u * id.x;
  let y = 2u * id.y;
  let even = textureLoad(luma, id.xy, 0).r >> 6u;
  let odd = textureLoad(luma, vec2u(id.x + P.plane_size.x, id.y), 0).r >> 6u;
  let rb = textureLoad(chroma, id.xy, 0).rg >> vec2u(6u);
  // BGGR, as packed: blue at (x, y), green at (x + 1, y) and (x, y + 1), red at (x + 1, y + 1).
  put(x + 1u, y, even, P.luma_range);
  put(x, y + 1u, odd, P.luma_range);
  put(x + 1u, y + 1u, rb.x, P.chroma_range);
  put(x, y, rb.y, P.chroma_range);
}
