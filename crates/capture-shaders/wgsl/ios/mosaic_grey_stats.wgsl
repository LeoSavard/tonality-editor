// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/grey_params.wgsl
//! requires: ios/mosaic_blocks.wgsl
//! requires: raw/grey.wgsl
// What the grey map's corrections are estimated from, for a take's mosaic, its frame as decoded
// (ios/mosaic_blocks.wgsl, raw/grey.wgsl): for each tile of 16 × 16 blocks, the sums of the four sensels of its
// blocks that look grey, normalised and uncorrected (blue, even green, odd green, red), and how many there are. The
// host takes the corrections from the tiles' ratios. One workgroup a tile.

@group(0) @binding(0) var<uniform> M: MosaicParams;
@group(0) @binding(1) var<uniform> G: GreyParams;
@group(0) @binding(2) var src_luma: texture_2d<u32>;
@group(0) @binding(3) var src_chroma: texture_2d<u32>;
@group(0) @binding(4) var sums: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var counts: texture_storage_2d<r32float, write>;

fn levels() -> vec2f { return vec2f(G.black, G.white); }

@compute @workgroup_size(16, 16)
fn main(
  @builtin(global_invocation_id) id: vec3u,
  @builtin(local_invocation_index) li: u32,
  @builtin(workgroup_id) tile: vec3u,
) {
  let inside = id.x < G.plane_size.x && id.y < G.plane_size.y;
  var s = vec4f(0.0);
  if (inside) { s = block_sensels(vec2i(id.xy)); }
  let total = grey_tile(s, inside && grey_counts(s, G.low, G.high, G.ratio), li);
  if (li == 0u) {
    textureStore(sums, tile.xy, total);
    textureStore(counts, tile.xy, vec4f(grey_tile_count(), 0.0, 0.0, 0.0));
  }
}
