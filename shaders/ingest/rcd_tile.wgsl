// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/rcd_g_at_rb.wgsl
//! requires: ingest/rcd_rb_at_br.wgsl
//! requires: ingest/rcd_rb_at_g.wgsl
// RCD's fill for one tile of RCD_TILE × RCD_TILE pixels in one workgroup: the three steps rcd_green,
// rcd_rb_diag and rcd_rb_green run one after the other, with green and the red and blue between them kept in
// workgroup memory instead of full-size textures, as vkdt's rcd_fill.comp keeps them
// (src/pipe/modules/demosaic, @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819). The steps' arithmetic is their own
// functions', so a pixel comes out as the three passes give it, to the bit.
//
// An entry that includes this runs 16 × 16 invocations, one workgroup for each tile, and calls `rcd_tile_fill`
// from every invocation, in uniform control flow; then it sets `ipos` to each of its pixels and calls
// `rcd_rgb`. It defines what the steps read from textures, `cfa`, `vh`, `lp` and `pq` (rcd_g_at_rb.wgsl,
// rcd_rb_at_br.wgsl), clamped to the frame as the passes clamp them; this file defines `sg`, `opposite` and
// `rb` over the tile.
//
// A pixel's colour reads red and blue three pixels away (rcd_rb_at_g); those read the opposite colour three
// pixels further and green two further (rcd_rb_at_br). So the tile keeps green on its pixels and five around,
// and red and blue on six around. The arrays start on an even pixel, so that the red and blue pixels of a row
// pack two to a column: seven around on the left and top of a tile that starts on an odd one.

const RCD_TILE = 32;
// The arrays' side: RCD_TILE and seven on either side, even.
const RCD_SPAN = 46;
// Red and blue pixels in a row of the arrays.
const RCD_HALF = 23;
// Samples each of the 256 invocations loads: (RCD_TILE + 12)² / 256, rounded up.
const RCD_LOADS = 8;

// White-balanced green, every pixel.
var<workgroup> rcd_g: array<f32, 2116>;
// A red or blue pixel's own sample, white-balanced.
var<workgroup> rcd_own: array<f32, 1058>;
// The colour a red or blue pixel lacks (`rcd_other`).
var<workgroup> rcd_lack: array<f32, 1058>;

// The pixel at hand, in the frame.
var<private> ipos: vec2i;
// The frame position of the arrays' first element, and the frame's size.
var<private> rcd_corner: vec2i;
var<private> rcd_size: vec2u;

fn rcd_index(q: vec2i) -> i32 {
  let l = q - rcd_corner;
  return l.y * RCD_SPAN + l.x;
}

fn rcd_half_index(q: vec2i) -> i32 {
  let l = q - rcd_corner;
  return l.y * RCD_HALF + l.x / 2;
}

fn rcd_at(x: i32, y: i32) -> vec2i {
  return clamp_px(ipos + vec2i(x, y), rcd_size);
}

fn sg(x: i32, y: i32) -> f32 {
  return rcd_g[rcd_index(rcd_at(x, y))];
}

fn opposite(x: i32, y: i32) -> f32 {
  let q = rcd_at(x, y);
  return select(0.0, rcd_own[rcd_half_index(q)], rgGB(q) == 2 - rgGB(ipos));
}

fn rb(c: i32, x: i32, y: i32) -> f32 {
  let q = rcd_at(x, y);
  let k = rgGB(q);
  if (k == 1) {
    return 0.0;
  }
  let i = rcd_half_index(q);
  return select(rcd_lack[i], rcd_own[i], k == c);
}

// The `i`th red or blue pixel of the square of side `side` (even) whose first pixel is `c`, row by row: half of
// each row's pixels are red or blue, alternately on the first and second.
fn rcd_rb_pixel(c: vec2i, side: i32, i: i32) -> vec2i {
  let half = side / 2;
  let y = c.y + i / half;
  let x = c.x + ((c.x + y) & 1) + 2 * (i % half);
  return vec2i(x, y);
}

// Fills the tile whose first pixel is `o`, in a frame of `size` balanced by `wb`, for `rcd_rgb`: green, then
// the colour each red or blue pixel lacks. `lid` is the invocation's index in its workgroup. The interpolating
// loops run over red and blue pixels only, so that no invocation of a SIMD group waits on a green pixel's
// neighbours.
fn rcd_tile_fill(o: vec2i, size: vec2u, wb: vec3f, lid: i32) {
  rcd_size = size;
  rcd_corner = (o - vec2i(6)) & vec2i(-2);
  let last = vec2i(size) - vec2i(1);
  // Samples, white-balanced: red and blue on the tile and six around, green too (rcd_green at a green pixel). An
  // invocation's loads are all issued before any is used, which a loop that stores each before the next load does
  // not let the compiler do. Pixels outside the frame are loaded clamped and stored, and never read: the accessors
  // clamp first.
  let side = RCD_TILE + 12;
  var sample: array<f32, RCD_LOADS>;
  for (var r = 0; r < RCD_LOADS; r++) {
    let i = min(lid + 256 * r, side * side - 1);
    ipos = o - vec2i(6) + vec2i(i % side, i / side);
    sample[r] = cfa(0, 0);
  }
  for (var r = 0; r < RCD_LOADS; r++) {
    let i = lid + 256 * r;
    if (i < side * side) {
      let q = o - vec2i(6) + vec2i(i % side, i / side);
      let c = rgGB(q);
      if (c != 1) {
        rcd_own[rcd_half_index(q)] = sample[r] * select(wb.b, wb.r, c == 0);
      } else {
        rcd_g[rcd_index(q)] = sample[r] * wb.g;
      }
    }
  }
  // Green at red and blue pixels, five around.
  let wide = RCD_TILE + 10;
  for (var i = lid; i < wide * wide / 2; i += 256) {
    let q = rcd_rb_pixel(o - vec2i(5), wide, i);
    if (any(q < vec2i(0)) || any(q > last)) {
      continue;
    }
    ipos = q;
    rcd_g[rcd_index(q)] = rcd_green(rgGB(q), wb.g);
  }
  workgroupBarrier();
  // The colour red and blue pixels lack, three around.
  let near = RCD_TILE + 6;
  for (var i = lid; i < near * near / 2; i += 256) {
    let q = rcd_rb_pixel(o - vec2i(3), near, i);
    if (any(q < vec2i(0)) || any(q > last)) {
      continue;
    }
    ipos = q;
    rcd_lack[rcd_half_index(q)] = rcd_other();
  }
  workgroupBarrier();
}
