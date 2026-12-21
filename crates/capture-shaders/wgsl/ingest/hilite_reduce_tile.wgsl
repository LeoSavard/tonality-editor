// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/hilite_reduce_tap.wgsl
// What hilite_reduce.wgsl writes, to the bit, a tile of 16 × 8 pixels at a time. Each pixel averages 5 × 5 taps two
// apart, so a tap of the finer level is read by six pixels on average, and its desaturation computed for each:
// here the tile's 35 × 19 taps are read and computed once (hilite_reduce_tap.wgsl), into workgroup memory, and
// summed from there in the pass's order.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba32float, write>;

const W = array<f32, 5>(1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0);
const REDUCE_W = 16;
const REDUCE_H = 8;
// The taps' span: twice the tile, and two on either side, less one.
const REDUCE_SPAN_X = 35;
const REDUCE_SPAN_Y = 19;

var<workgroup> reduce_taps: array<vec4f, 665>;

@compute @workgroup_size(16, 8)
fn main(
  @builtin(workgroup_id) tile: vec3u,
  @builtin(local_invocation_id) lid: vec3u,
  @builtin(local_invocation_index) index: u32,
) {
  var white = P.clip;
  if (!(white > 0.0)) { white = 1.0; }
  let wb = hilite_wb(P.wb.rgb);
  let o = vec2i(tile.xy) * vec2i(REDUCE_W, REDUCE_H);
  let corner = 2 * o - vec2i(2);
  for (var i = i32(index); i < REDUCE_SPAN_X * REDUCE_SPAN_Y; i += REDUCE_W * REDUCE_H) {
    let q = corner + vec2i(i % REDUCE_SPAN_X, i / REDUCE_SPAN_X);
    reduce_taps[i] = hilite_reduce_tap(textureLoad(src, clamp_px(q, P.in_size), 0), white, wb, P.desat);
  }
  workgroupBarrier();
  let opos = o + vec2i(lid.xy);
  if (opos.x >= i32(P.out_size.x) || opos.y >= i32(P.out_size.y)) { return; }
  let w = W;
  var col = vec3f(0.0);
  var wgt = 0.0;
  let l = 2 * vec2i(lid.xy);
  for (var jj = -2; jj <= 2; jj++) {
    for (var ii = -2; ii <= 2; ii++) {
      let tap = reduce_taps[(l.y + jj + 2) * REDUCE_SPAN_X + l.x + ii + 2];
      let u = w[ii + 2] * w[jj + 2] * tap.a;
      if (u > 0.0) {
        col += tap.rgb * u;
        wgt += u;
      }
    }
  }
  // The kernel's weights sum to 1, so `wgt` is the weighted share of the taps that were measured.
  if (wgt > 0.0) { col /= wgt; } else { col = vec3f(1.0); }
  textureStore(dst, opos, vec4f(col, wgt));
}
