// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/rcd_discr.wgsl
// What rcd_conv.wgsl writes, to the bit, a 32 × 16 tile at a time, for rcd_fill.wgsl. The tile's samples and four
// around are loaded into workgroup memory once, clamped to the frame as rcd_conv's loads are, instead of being
// loaded up to forty times each from the texture. The discriminators' high-passes are computed once for each centre,
// on the tile and one pixel around, where rcd_conv computes each for the three pixels that share it
// (rcd_discr.wgsl). The diagonal discriminator and the low-pass green, which rcd_conv writes at red and blue pixels
// and as 0 at green ones, go into one texture of red and blue pixels only (`rcd_rb_texel`): half the bytes of
// rcd_conv's two. Each invocation takes a horizontal pair of pixels, one green and one red or blue,
// so that every invocation of a SIMD group computes a diagonal discriminator and a low-pass green, where one
// pixel for each invocation leaves half of them waiting.

// Two switches, each on by default, to measure what it saves on a given GPU; the output is the same either way.
// `RCD_PACKED` false: `pqlp_out` is as large as the frame, written at every pixel (0 at green ones), as rcd_conv
// writes its two textures. `RCD_SHARED_TAPS` false: each pixel's discriminators from its own samples
// (`rcd_vh`, `rcd_pq`), not from high-passes shared through workgroup memory.
override RCD_PACKED: bool = true;
override RCD_SHARED_TAPS: bool = true;

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var cfa_tex: texture_2d<f32>;
@group(0) @binding(2) var vh_out: texture_storage_2d<r32float, write>;
// .r the diagonal discriminator, .g the low-pass green.
@group(0) @binding(3) var pqlp_out: texture_storage_2d<rg32float, write>;

const CONV_W = 32;
const CONV_H = 16;
// How far the discriminators reach (rcd_discr.wgsl), and the array's sides: the tile and that on either side.
const CONV_REACH = 4;
const CONV_SPAN_X = 40;
const CONV_SPAN_Y = 24;
// Samples each of the 256 invocations loads: CONV_SPAN_X × CONV_SPAN_Y / 256, rounded up.
const CONV_LOADS = 4;
// The high-passes' centres: the tile and one around, and the red and blue ones in a row of that.
const CONV_TAPS_X = 34;
const CONV_TAPS_Y = 18;
const CONV_TAPS_HALF = 17;

var<workgroup> conv_cfa: array<f32, 960>;
// `rcd_vh_taps(0)` at every pixel of the tile and one around.
var<workgroup> conv_vh_taps: array<vec2f, 612>;
// `rcd_pq_taps(0)` at their red and blue pixels.
var<workgroup> conv_pq_taps: array<vec2f, 306>;

var<private> ipos: vec2i;
// The frame position of `conv_cfa[0]`.
var<private> conv_corner: vec2i;

fn cfa(x: i32, y: i32) -> f32 {
  let l = ipos + vec2i(x, y) - conv_corner;
  return conv_cfa[l.y * CONV_SPAN_X + l.x];
}

// The high-passes centred on pixel `q`, in the tile whose first pixel is `o` or one around.
fn vh_taps(q: vec2i, o: vec2i) -> vec2f {
  let l = q - o + vec2i(1);
  return conv_vh_taps[l.y * CONV_TAPS_X + l.x];
}

fn pq_taps(q: vec2i, o: vec2i) -> vec2f {
  let l = q - o + vec2i(1);
  return conv_pq_taps[l.y * CONV_TAPS_HALF + l.x / 2];
}

// `rcd_vh` at `q`, from the high-passes along its columns and rows.
fn tile_vh(q: vec2i, o: vec2i) -> f32 {
  return rcd_vh_from(vec2f(vh_taps(q + vec2i(-1, 0), o).x, vh_taps(q + vec2i(0, -1), o).y), vh_taps(q, o),
                     vec2f(vh_taps(q + vec2i(1, 0), o).x, vh_taps(q + vec2i(0, 1), o).y));
}

// `rcd_pq` at the red or blue pixel `q`, from the high-passes along its diagonals.
fn tile_pq(q: vec2i, o: vec2i) -> f32 {
  return rcd_pq_from(vec2f(pq_taps(q + vec2i(-1, -1), o).x, pq_taps(q + vec2i(-1, 1), o).y), pq_taps(q, o),
                     vec2f(pq_taps(q + vec2i(1, 1), o).x, pq_taps(q + vec2i(1, -1), o).y));
}

@compute @workgroup_size(16, 16)
fn main(
  @builtin(workgroup_id) tile: vec3u,
  @builtin(local_invocation_id) lid: vec3u,
  @builtin(local_invocation_index) index: u32,
) {
  let o = vec2i(tile.xy) * vec2i(CONV_W, CONV_H);
  conv_corner = o - vec2i(CONV_REACH);
  // All of an invocation's loads before any store, so that they overlap.
  var sample: array<f32, CONV_LOADS>;
  for (var r = 0; r < CONV_LOADS; r++) {
    let i = min(i32(index) + 256 * r, CONV_SPAN_X * CONV_SPAN_Y - 1);
    sample[r] = textureLoad(cfa_tex, clamp_px(conv_corner + vec2i(i % CONV_SPAN_X, i / CONV_SPAN_X), P.in_size), 0).r;
  }
  for (var r = 0; r < CONV_LOADS; r++) {
    let i = i32(index) + 256 * r;
    if (i < CONV_SPAN_X * CONV_SPAN_Y) {
      conv_cfa[i] = sample[r];
    }
  }
  workgroupBarrier();
  if (RCD_SHARED_TAPS) {
    for (var i = i32(index); i < CONV_TAPS_X * CONV_TAPS_Y; i += 256) {
      ipos = o - vec2i(1) + vec2i(i % CONV_TAPS_X, i / CONV_TAPS_X);
      conv_vh_taps[i] = rcd_vh_taps(0);
    }
    // The red and blue pixels of each row, those whose coordinates sum to an even number.
    for (var i = i32(index); i < CONV_TAPS_HALF * CONV_TAPS_Y; i += 256) {
      let y = o.y - 1 + i / CONV_TAPS_HALF;
      ipos = vec2i(o.x - 1 + 2 * (i % CONV_TAPS_HALF) + ((o.x - 1 + y) & 1), y);
      conv_pq_taps[i] = rcd_pq_taps(0);
    }
    workgroupBarrier();
  }
  // The pair starts on an even column: its red or blue pixel is its first on an even row, its second on an odd one.
  let a = o + vec2i(2 * i32(lid.x), i32(lid.y));
  let rb = a + vec2i(a.y & 1, 0);
  let g = a + vec2i(1 - (a.y & 1), 0);
  var vh_rb: f32;
  var pq: f32;
  var vh_g: f32;
  if (RCD_SHARED_TAPS) {
    vh_rb = tile_vh(rb, o);
    pq = tile_pq(rb, o);
    vh_g = tile_vh(g, o);
  } else {
    ipos = rb;
    vh_rb = rcd_vh();
    pq = rcd_pq();
    ipos = g;
    vh_g = rcd_vh();
  }
  ipos = rb;
  let lp = rcd_lp();
  let size = vec2i(P.out_size);
  if (all(rb < size)) {
    textureStore(vh_out, rb, vec4f(vh_rb, 0.0, 0.0, 0.0));
    textureStore(pqlp_out, rcd_pqlp_texel(rb, RCD_PACKED), vec4f(pq, lp, 0.0, 0.0));
  }
  if (all(g < size)) {
    textureStore(vh_out, g, vec4f(vh_g, 0.0, 0.0, 0.0));
    if (!RCD_PACKED) {
      textureStore(pqlp_out, g, vec4f(0.0));
    }
  }
}
