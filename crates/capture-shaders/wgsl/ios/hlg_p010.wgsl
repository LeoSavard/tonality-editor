// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! requires: uniforms/output_params.wgsl
//! requires: video/hlg.wgsl
// Developed camera RGB (Tonalité's ingest: white-balanced, 1 at the clip level) → HLG BT.2020, 10-bit 4:2:0, into
// the two planes of a `kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange` (P010) buffer: each value in the top
// ten bits of sixteen. One invocation writes a 2 × 2 block: four luma samples and their mean chroma. The output
// starts at `P.origin` in the developed frame, a few pixels in from its edges.
//
// The planes are declared `r32uint` and `rg32uint`, which every WGSL target can write; on Metal the buffer's own
// 16-bit planes are bound (`r16Uint`, `rg16Uint`), which a `texture2d<uint, access::write>` writes alike.

@group(0) @binding(0) var<uniform> P: OutputParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(3) var chroma: texture_storage_2d<rg32uint, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (2u * id.x >= P.out_size.x || 2u * id.y >= P.out_size.y) { return; }
  var c = vec2f(0.0);
  for (var k = 0u; k < 4u; k++) {
    let p = 2u * id.xy + vec2u(k % 2u, k / 2u);
    let cam = textureLoad(src, min(P.origin + p, P.in_size - vec2u(1u)), 0).rgb;
    let e = hlg_oetf3(max(P.to_output * cam, vec3f(0.0)));
    let ycc = ycbcr_2020(e);
    textureStore(luma, p, vec4u(narrow_10_luma(ycc.x) << 6u, 0u, 0u, 0u));
    c += 0.25 * ycc.yz;
  }
  textureStore(chroma, id.xy, vec4u(narrow_10_chroma(c.x) << 6u, narrow_10_chroma(c.y) << 6u, 0u, 0u));
}
