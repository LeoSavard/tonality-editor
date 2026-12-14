// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/half_params.wgsl
//! requires: ios/btp2_blocks.wgsl
//! requires: raw/half.wgsl
//! requires: video/hlg_block.wgsl
// The half-size develop in one pass, for a 'btp2' frame as the camera gives it (BGGR; its rows bound as 32-bit
// words, as in btp2_mosaic.wgsl): each 2 × 2 block of sensels → one pixel of HLG BT.2020, 10-bit, in the two planes
// of an iPhone biplanar buffer half the sensor's size (raw/half.wgsl, video/hlg_block.wgsl). Black is taken away
// and the sensor's white is 1, as Tonalité's normalisation leaves them; the highlights are not reconstructed and hot
// pixels are not looked for (half_hlg_biplanar.wgsl is the develop that does both). The frames arrive white-balanced,
// so a clipped highlight is white. One invocation writes a 2 × 2 block of the picture.
//
// The planes are declared `r32uint` and `rg32uint`; on Metal the buffer's own 16-bit planes are bound, as for
// hlg_biplanar.wgsl.

// The output's chroma, as hlg_biplanar.wgsl's: 0 4:2:0, 1 4:2:2, 2 4:4:4.
override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> P: HalfParams;
@group(0) @binding(1) var words: texture_2d<u32>;
@group(0) @binding(2) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(3) var chroma: texture_storage_2d<rg32uint, write>;

// The frame's blocks (ios/btp2_blocks.wgsl).
fn levels() -> vec2f { return vec2f(P.black, P.white); }
fn blocks() -> vec2u { return P.plane_size; }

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
