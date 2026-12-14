// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/grey_params.wgsl
//! requires: ios/mosaic_blocks.wgsl
//! requires: raw/half.wgsl
// The colour map beside the grey map (raw/grey.wgsl), for a take's mosaic, its frame as decoded
// (ios/mosaic_blocks.wgsl): the half size's camera RGB (raw/half.wgsl), white-balanced and linear, one pixel for each
// 2 × 2 block, 16 bits a channel: 0 at black, 65535 at the sensor's white, alpha 65535. `G.black` and `G.white` are
// on `M.out_scale`'s scale; `G.aligned` brings red and blue to the middle of their block.

@group(0) @binding(0) var<uniform> M: MosaicParams;
@group(0) @binding(1) var<uniform> G: GreyParams;
@group(0) @binding(2) var src_luma: texture_2d<u32>;
@group(0) @binding(3) var src_chroma: texture_2d<u32>;
@group(0) @binding(4) var dst: texture_storage_2d<rgba16uint, write>;

fn levels() -> vec2f { return vec2f(G.black, G.white); }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= G.plane_size.x || id.y >= G.plane_size.y) { return; }
  let rgb = half_rgb(vec2i(id.xy), G.aligned != 0u);
  let v = vec3u(round(clamp(rgb, vec3f(0.0), vec3f(1.0)) * 65535.0));
  textureStore(dst, id.xy, vec4u(v, 65535u));
}
