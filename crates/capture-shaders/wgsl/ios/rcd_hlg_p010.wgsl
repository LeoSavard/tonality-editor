// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! requires: uniforms/output_params.wgsl
//! requires: video/hlg.wgsl
//! requires: ingest/rcd_tile.wgsl
// The end of the develop in one pass: RCD's fill (Tonalité's `ingest/rcd_tile.wgsl`, after
// `ingest/rcd_conv_tile.wgsl`) and the HLG output (`hlg_p010.wgsl`), a tile at a time in workgroup memory. Nothing
// full-size is written but the P010 planes: not RCD's green, red and blue (`rcd_green`, `rcd_rb_diag`), nor the
// developed frame (`rcd_rb_green`), which the passes write and read back. One workgroup for each 32 × 32 tile of the
// output; each invocation writes a 2 × 2 block, four luma samples and their mean chroma. The developed pixels stay
// in 32-bit floats to the output, where the passes keep them in 16.
@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var<uniform> O: OutputParams;
@group(0) @binding(2) var cfa_tex: texture_2d<f32>;
@group(0) @binding(3) var vh_tex: texture_2d<f32>;
@group(0) @binding(4) var pqlp_tex: texture_2d<f32>;
@group(0) @binding(5) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(6) var chroma: texture_storage_2d<rg32uint, write>;

fn at(t: texture_2d<f32>, x: i32, y: i32) -> f32 {
  return textureLoad(t, clamp_px(ipos + vec2i(x, y), P.in_size), 0).r;
}
fn cfa(x: i32, y: i32) -> f32 { return at(cfa_tex, x, y); }
fn vh(x: i32, y: i32) -> f32 { return at(vh_tex, x, y); }
// rcd_conv_tile.wgsl's discriminator and low-pass green, 0 at green pixels as rcd_conv writes them.
fn pqlp(x: i32, y: i32) -> vec2f {
  let q = clamp_px(ipos + vec2i(x, y), P.in_size);
  return select(vec2f(0.0), textureLoad(pqlp_tex, rcd_rb_texel(q), 0).rg, rgGB(q) != 1);
}
fn pq(x: i32, y: i32) -> f32 { return pqlp(x, y).x; }
fn lp(x: i32, y: i32) -> f32 { return pqlp(x, y).y; }

@compute @workgroup_size(16, 16)
fn main(
  @builtin(workgroup_id) tile: vec3u,
  @builtin(local_invocation_id) lid: vec3u,
  @builtin(local_invocation_index) index: u32,
) {
  let first = tile.xy * u32(RCD_TILE);
  rcd_tile_fill(vec2i(O.origin + first), P.in_size, P.wb.rgb, i32(index));
  let b = tile.xy * 16u + lid.xy;
  if (2u * b.x >= O.out_size.x || 2u * b.y >= O.out_size.y) {
    return;
  }
  var c = vec2f(0.0);
  for (var k = 0u; k < 4u; k++) {
    let p = 2u * b + vec2u(k % 2u, k / 2u);
    ipos = vec2i(min(O.origin + p, O.in_size - vec2u(1u)));
    let ycc = hlg_ycc(rcd_rgb() / P.wb.rgb, O.to_output);
    textureStore(luma, p, vec4u(narrow_10_luma(ycc.x) << 6u, 0u, 0u, 0u));
    c += 0.25 * ycc.yz;
  }
  textureStore(chroma, b, vec4u(narrow_10_chroma(c.x) << 6u, narrow_10_chroma(c.y) << 6u, 0u, 0u));
}
