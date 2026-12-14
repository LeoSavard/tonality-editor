// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/output_params.wgsl
//! requires: video/hlg_block.wgsl
// Developed camera RGB (Tonalité's ingest: white-balanced, 1 at the clip level) → HLG BT.2020, 10-bit, into the two
// planes of an iPhone biplanar buffer: 4:2:0 (`kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange`, P010, for HEVC),
// 4:2:2 or 4:4:4 (`…422…`, `…444…`, for ProRes), as `CHROMA` says (video/hlg_block.wgsl). One invocation writes a
// 2 × 2 block. The output starts at `P.origin` in the developed frame, a few pixels in from its edges.
//
// The planes are declared `r32uint` and `rg32uint`, which every WGSL target can write; on Metal the buffer's own
// 16-bit planes are bound (`r16Uint`, `rg16Uint`), which a `texture2d<uint, access::write>` writes alike.

// 0 4:2:0, 1 4:2:2, 2 4:4:4.
override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> P: OutputParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(3) var chroma: texture_storage_2d<rg32uint, write>;

fn block_rgb(p: vec2u) -> vec3f {
  return textureLoad(src, min(P.origin + p, P.in_size - vec2u(1u)), 0).rgb;
}
fn put_luma(p: vec2u, code: u32) {
  textureStore(luma, p, vec4u(code, 0u, 0u, 0u));
}
fn put_chroma(c: vec2u, codes: vec2u) {
  textureStore(chroma, c, vec4u(codes, 0u, 0u));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (2u * id.x >= P.out_size.x || 2u * id.y >= P.out_size.y) { return; }
  hlg_block(id.xy, P.to_output, CHROMA);
}
