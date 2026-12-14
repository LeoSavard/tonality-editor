// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/btp2_params.wgsl
//! requires: raw/btp2.wgsl
// A 'btp2' frame, its rows bound as 32-bit words (an `r32uint` view of the CVPixelBuffer: 1584 words a row at
// 4224 sensels), unpacked into the mosaic Tonalité's ingest reads (`ingest/normalize.wgsl`), cropped from
// `origin` so that the mosaic starts on a red sensel.

@group(0) @binding(0) var<uniform> P: Btp2Params;
@group(0) @binding(1) var words: texture_2d<u32>;
@group(0) @binding(2) var dst: texture_storage_2d<r32uint, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let x = id.x + P.origin.x;
  let y = id.y + P.origin.y;
  let g = 3u * (x / 8u);
  let w = vec3u(
    textureLoad(words, vec2u(g, y), 0).r,
    textureLoad(words, vec2u(g + 1u, y), 0).r,
    textureLoad(words, vec2u(g + 2u, y), 0).r,
  );
  textureStore(dst, id.xy, vec4u(btp2_sensel(w, x % 8u), 0u, 0u, 0u));
}
