// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/hilite_expand.wgsl
//! requires: ingest/hilite_writeback.wgsl
// What hilite_assemble.wgsl at the pyramid's finest level and then hilite_doub.wgsl write, to the bit, in one pass:
// doub reads the finest assembled level one pixel to one block, so each invocation assembles its own pixel
// (hilite_expand.wgsl) and writes its block back (hilite_writeback.wgsl), and the finest assembled level is
// neither written nor read. in_size is the mosaic size, out_size the finest level's.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var cfa: texture_2d<f32>;
@group(0) @binding(2) var fine_tex: texture_2d<f32>;
@group(0) @binding(3) var coarse: texture_2d<f32>;
@group(0) @binding(4) var dst: texture_storage_2d<r32float, write>;

fn at(p: vec2i) -> f32 {
  return textureLoad(cfa, clamp_px(p, P.in_size), 0).r;
}

fn put(p: vec2i, v: f32) {
  textureStore(dst, p, vec4f(v, 0.0, 0.0, 0.0));
}

fn hilite_fine(p: vec2i) -> vec4f {
  return textureLoad(fine_tex, p, 0);
}

fn hilite_coarse(p: vec2i) -> vec4f {
  return textureLoad(coarse, p, 0);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let ipos = vec2i(id.xy);
  let estimate = hilite_assemble(ipos, textureDimensions(coarse), P.clip, P.wb.rgb);
  hilite_writeback(ipos, estimate, P.sensor, P.clip, P.wb.rgb);
}
