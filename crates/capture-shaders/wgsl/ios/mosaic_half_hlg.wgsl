// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/half_params.wgsl
//! requires: ios/mosaic_blocks.wgsl
//! requires: raw/half.wgsl
//! requires: video/hlg_block.wgsl
// The half-size develop in one pass, for a take's mosaic: a decoded frame of mosaic_pack.wgsl's (its 16-bit luma and
// chroma planes, the 10-bit codes in their high bits) → one pixel of HLG BT.2020 for each 2 × 2 block of sensels, in
// the two planes of a biplanar buffer half the sensor's size (raw/half.wgsl, video/hlg_block.wgsl). The mosaic's
// blocks are read as ios/mosaic_blocks.wgsl reads them, nothing unpacked; `P.black` and `P.white` are on
// `M.out_scale`'s scale. The highlights are not reconstructed (half_hlg_biplanar.wgsl is the develop that does).
// One invocation writes a 2 × 2 block of the picture.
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

// The mosaic's blocks (ios/mosaic_blocks.wgsl).
fn levels() -> vec2f { return vec2f(P.black, P.white); }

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
