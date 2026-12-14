// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/grey_params.wgsl
//! requires: ios/mosaic_blocks.wgsl
//! requires: raw/grey.wgsl
// The grey map of a take's mosaic, its frame as decoded (ios/mosaic_blocks.wgsl, raw/grey.wgsl): every sensel times
// its colour's correction (and with `G.local` its local colour's, `grey_pixels`), at the sensor's full size, 16-bit
// linear: 0 at black, 65535 at the sensor's white, a corrected value beyond it clipped there. `G.black` and
// `G.white` are on `M.out_scale`'s scale. One invocation writes a 2 × 2 block. The map is declared `r32uint`; on
// Metal a 16-bit texture is bound.

@group(0) @binding(0) var<uniform> M: MosaicParams;
@group(0) @binding(1) var<uniform> G: GreyParams;
@group(0) @binding(2) var src_luma: texture_2d<u32>;
@group(0) @binding(3) var src_chroma: texture_2d<u32>;
@group(0) @binding(4) var dst: texture_storage_2d<r32uint, write>;

fn levels() -> vec2f { return vec2f(G.black, G.white); }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= G.plane_size.x || id.y >= G.plane_size.y) { return; }
  let g = grey_pixels(vec2i(id.xy), G.gains, G.aligned != 0u, false, G.local != 0u, G.floor);
  for (var k = 0u; k < 4u; k++) {
    let v = u32(round(clamp(g[k].w, 0.0, 1.0) * 65535.0));
    textureStore(dst, 2u * id.xy + vec2u(k % 2u, k / 2u), vec4u(v, 0u, 0u, 0u));
  }
}
