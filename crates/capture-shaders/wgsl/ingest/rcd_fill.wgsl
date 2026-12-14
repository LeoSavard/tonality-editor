// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/rcd_tile.wgsl
// RCD's fill in one pass (rcd_tile.wgsl), after rcd_conv_tile.wgsl: what rcd_green, rcd_rb_diag and rcd_rb_green
// write together, to the bit, without their full-size green and red/blue textures. One workgroup for each 32 × 32 tile; each
// invocation writes a 2 × 2 block.

// As rcd_conv_tile.wgsl's `RCD_PACKED`: `pqlp_tex` holds red and blue pixels only, else every pixel.
override RCD_PACKED: bool = true;

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var cfa_tex: texture_2d<f32>;
@group(0) @binding(2) var vh_tex: texture_2d<f32>;
@group(0) @binding(3) var pqlp_tex: texture_2d<f32>;
@group(0) @binding(4) var norm_tex: texture_2d<f32>;
@group(0) @binding(5) var rgb_out: texture_storage_2d<rgba16float, write>;

fn at(t: texture_2d<f32>, x: i32, y: i32) -> f32 {
  return textureLoad(t, clamp_px(ipos + vec2i(x, y), P.in_size), 0).r;
}
fn cfa(x: i32, y: i32) -> f32 { return at(cfa_tex, x, y); }
fn vh(x: i32, y: i32) -> f32 { return at(vh_tex, x, y); }
// rcd_conv_tile.wgsl's discriminator and low-pass green, 0 at green pixels as rcd_conv writes them.
fn pqlp(x: i32, y: i32) -> vec2f {
  let q = clamp_px(ipos + vec2i(x, y), P.in_size);
  return select(vec2f(0.0), textureLoad(pqlp_tex, rcd_pqlp_texel(q, RCD_PACKED), 0).rg, rgGB(q) != 1);
}
fn pq(x: i32, y: i32) -> f32 { return pqlp(x, y).x; }
fn lp(x: i32, y: i32) -> f32 { return pqlp(x, y).y; }

@compute @workgroup_size(16, 16)
fn main(
  @builtin(workgroup_id) tile: vec3u,
  @builtin(local_invocation_id) lid: vec3u,
  @builtin(local_invocation_index) index: u32,
) {
  let o = vec2i(tile.xy) * RCD_TILE;
  rcd_tile_fill(o, P.in_size, P.wb.rgb, i32(index));
  for (var k = 0; k < 4; k++) {
    let p = o + 2 * vec2i(lid.xy) + vec2i(k % 2, k / 2);
    if (any(p >= vec2i(P.out_size))) {
      continue;
    }
    ipos = p;
    let rgb = rcd_rgb();
    let clip = rcd_clipped(at(norm_tex, 0, 0), at(norm_tex, 1, 0), at(norm_tex, 0, 1), at(norm_tex, 1, 1), P.clip);
    textureStore(rgb_out, p, vec4f(rgb / P.wb.rgb, clip));
  }
}
