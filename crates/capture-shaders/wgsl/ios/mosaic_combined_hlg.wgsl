// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/grey_params.wgsl
//! requires: ios/mosaic_blocks.wgsl
//! requires: raw/grey.wgsl
//! requires: video/hlg_block.wgsl
// The combined picture of a take's mosaic, its frame as decoded (ios/mosaic_blocks.wgsl, raw/grey.wgsl): the grey
// map at the sensor's full size given the half size's colour, or the grey alone (`G.colour` 0), with the take's
// corrections or local ones (`G.local`), as HLG BT.2020, 10-bit, in the two planes of an iPhone biplanar buffer the
// sensor's size (video/hlg_block.wgsl). `G.black` and `G.white` are on `M.out_scale`'s scale. The highlights are not
// reconstructed. One invocation writes a 2 × 2 block, which is a block of sensels.
//
// The planes are declared `r32uint` and `rg32uint`; on Metal the buffer's own 16-bit planes are bound, as for
// hlg_biplanar.wgsl.

// The output's chroma, as hlg_biplanar.wgsl's: 0 4:2:0, 1 4:2:2, 2 4:4:4.
override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> M: MosaicParams;
@group(0) @binding(1) var<uniform> G: GreyParams;
@group(0) @binding(2) var src_luma: texture_2d<u32>;
@group(0) @binding(3) var src_chroma: texture_2d<u32>;
@group(0) @binding(4) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(5) var chroma: texture_storage_2d<rg32uint, write>;

fn levels() -> vec2f { return vec2f(G.black, G.white); }

// The block's four pixels, made once for the four.
var<private> pixels: array<vec4f, 4>;

fn block_rgb(p: vec2u) -> vec3f {
  return pixels[p.x % 2u + 2u * (p.y % 2u)].xyz;
}
fn put_luma(p: vec2u, code: u32) {
  textureStore(luma, p, vec4u(code, 0u, 0u, 0u));
}
fn put_chroma(c: vec2u, codes: vec2u) {
  textureStore(chroma, c, vec4u(codes, 0u, 0u));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= G.plane_size.x || id.y >= G.plane_size.y) { return; }
  pixels = grey_pixels(vec2i(id.xy), G.gains, G.aligned != 0u, G.colour != 0u, G.local != 0u, G.floor);
  hlg_block(id.xy, G.to_output, CHROMA);
}
