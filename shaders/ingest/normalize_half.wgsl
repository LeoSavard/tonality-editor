// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/normalize_half_tile.wgsl
// normalize.wgsl and hilite_half.wgsl in one pass for a Bayer sensor (normalize_half_tile.wgsl): the normalised
// mosaic and the highlight pyramid's first level, to the bit, without reading the mosaic back. in_size is the
// mosaic's size, out_size the level's. One workgroup for each 32 × 32 pixels; each invocation writes a 2 × 2 block
// and its pixel of the level.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var raw: texture_2d<u32>;
@group(0) @binding(2) var norm_out: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var half_out: texture_storage_2d<rgba32float, write>;

fn norm_sample(p: vec2i) -> f32 {
  let q = clamp_px(p, P.in_size);
  let k = pattern_slot(vec2u(q));
  let c = P.pattern[k.x][k.y];
  return max((f32(textureLoad(raw, q, 0).r) - P.black[c]) / (P.white - P.black[c]), 0.0);
}

@compute @workgroup_size(16, 16)
fn main(
  @builtin(workgroup_id) tile: vec3u,
  @builtin(local_invocation_id) lid: vec3u,
  @builtin(local_invocation_index) index: u32,
) {
  let b = normalize_half_block(tile.xy, lid.xy, index, P.clip);
  let ipos = tile.xy * 16u + lid.xy;
  for (var k = 0u; k < 4u; k++) {
    let p = 2u * ipos + vec2u(k % 2u, k / 2u);
    if (all(p < P.in_size)) {
      textureStore(norm_out, p, vec4f(b.norm[k], 0.0, 0.0, 0.0));
    }
  }
  if (all(ipos < P.out_size)) {
    textureStore(half_out, ipos, b.half);
  }
}
