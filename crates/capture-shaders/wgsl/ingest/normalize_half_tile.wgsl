// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/normalize_at.wgsl
//! requires: ingest/hilite_half_px.wgsl
// What normalize.wgsl and then hilite_half.wgsl write for a Bayer sensor, to the bit, 32 × 32 pixels at a time: the
// tile's samples and two around are normalised once into workgroup memory, where the hot-pixel test reads its
// neighbours (normalize_at.wgsl), and half takes each 2 × 2 block from there (hilite_half_px.wgsl) instead of
// reading back the normalised mosaic. The including file defines
//   fn norm_sample(p: vec2i) -> f32   normalize.wgsl's `norm`: the raw sample at `p` clamped to the frame, less the
//                                     black level, scaled to 1 at sensor saturation, and at least 0
// and runs 16 × 16 invocations, a workgroup for each tile, which call `normalize_half_block` in uniform control flow.

const NH_TILE = 32;
// The array's side: the tile and two on either side.
const NH_SPAN = 36;
// Samples each of the 256 invocations normalises: NH_SPAN² / 256, rounded up.
const NH_LOADS = 6;

var<workgroup> nh_norm: array<f32, 1296>;
// The frame position of `nh_norm[0]`.
var<private> nh_corner: vec2i;

fn norm(p: vec2i) -> f32 {
  let l = p - nh_corner;
  return nh_norm[l.y * NH_SPAN + l.x];
}

struct NormalizeHalf {
  // The block's normalised samples, at (0, 0), (1, 0), (0, 1) and (1, 1).
  norm: vec4f,
  // hilite_half's pixel for the block.
  half: vec4f,
}

// The block of invocation `lid` (`index` in its workgroup) of the workgroup for tile `tile`, with clip level `clip`.
fn normalize_half_block(tile: vec2u, lid: vec2u, index: u32, clip: f32) -> NormalizeHalf {
  nh_corner = vec2i(tile) * NH_TILE - vec2i(2);
  // All of an invocation's loads before any store, so that they overlap.
  var sample: array<f32, NH_LOADS>;
  for (var r = 0; r < NH_LOADS; r++) {
    let i = min(i32(index) + 256 * r, NH_SPAN * NH_SPAN - 1);
    sample[r] = norm_sample(nh_corner + vec2i(i % NH_SPAN, i / NH_SPAN));
  }
  for (var r = 0; r < NH_LOADS; r++) {
    let i = i32(index) + 256 * r;
    if (i < NH_SPAN * NH_SPAN) {
      nh_norm[i] = sample[r];
    }
  }
  workgroupBarrier();
  let o = vec2i(tile) * NH_TILE + 2 * vec2i(lid);
  let n = vec4f(normalized(o, 0u, clip), normalized(o + vec2i(1, 0), 0u, clip), normalized(o + vec2i(0, 1), 0u, clip),
                normalized(o + vec2i(1, 1), 0u, clip));
  return NormalizeHalf(n, hilite_half_bayer(n.x, n.y, n.z, n.w, clip));
}
