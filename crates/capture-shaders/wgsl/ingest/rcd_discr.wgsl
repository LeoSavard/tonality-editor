// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_conv.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_common.wgsl
// RCD's discriminators and low-pass green. They read the mosaic through `fn cfa(x: i32, y: i32) -> f32`, which the
// including file defines, relative to the pixel at hand and clamped to the frame as `clamp_px` clamps, so that
// rcd_conv.wgsl (texture loads) and rcd_conv_tile.wgsl (workgroup memory) run the same arithmetic.
//
// Each discriminator sums high-passes along the three columns and rows (or diagonals) through the pixel; a
// high-pass is a function of its centre alone, so rcd_conv_tile.wgsl computes each once for the pixels that share it
// (`rcd_vh_taps(0)`, `rcd_pq_taps(0)` at that centre) and sums them as `rcd_vh_from` and `rcd_pq_from` do here.

// The vertical high-pass along the column `i` pixels across, and the horizontal one along the row `i` pixels down.
fn rcd_vh_taps(i: i32) -> vec2f {
  return vec2f(
    cfa(i, -3) - 3.0 * cfa(i, -2) - cfa(i, -1) + 6.0 * cfa(i, 0) - cfa(i, 1) - 3.0 * cfa(i, 2) + cfa(i, 3),
    cfa(-3, i) - 3.0 * cfa(-2, i) - cfa(-1, i) + 6.0 * cfa(0, i) - cfa(1, i) - 3.0 * cfa(2, i) + cfa(3, i));
}

// The vertical/horizontal discriminator from `rcd_vh_taps(-1)`, `(0)` and `(1)`.
fn rcd_vh_from(a: vec2f, b: vec2f, c: vec2f) -> f32 {
  var vhs = vec2f(0.0);
  vhs += a;
  vhs += b;
  vhs += c;
  vhs *= vhs;
  return vhs.x / (1e-5 + vhs.x + vhs.y);
}

// The vertical/horizontal discriminator, every pixel.
fn rcd_vh() -> f32 {
  return rcd_vh_from(rcd_vh_taps(-1), rcd_vh_taps(0), rcd_vh_taps(1));
}

// The diagonal high-passes centred `i` pixels along each diagonal: .x down the falling one, at (i, i); .y down the
// rising one, at (i, -i).
fn rcd_pq_taps(i: i32) -> vec2f {
  return vec2f(
    cfa(-3 + i, -3 + i) - cfa(1 + i, -1 + i) - cfa(1 + i, 1 + i) + cfa(3 + i, 3 + i) - 3.0 * (cfa(-2 + i, -2 + i) + cfa(2 + i, 2 + i)) + 6.0 * cfa(i, i),
    cfa(3 + i, -3 - i) - cfa(1 + i, -1 - i) - cfa(-1 + i, 1 - i) + cfa(-3 + i, 3 - i) - 3.0 * (cfa(2 + i, -2 - i) + cfa(-2 + i, 2 - i)) + 6.0 * cfa(i, -i));
}

// The diagonal discriminator from `rcd_pq_taps(-1)`, `(0)` and `(1)`.
fn rcd_pq_from(a: vec2f, b: vec2f, c: vec2f) -> f32 {
  var pqs = vec2f(1e-5);
  pqs += a;
  pqs += b;
  pqs += c;
  pqs *= pqs;
  return pqs.x / (pqs.x + pqs.y);
}

// The diagonal discriminator, at red and blue pixels.
fn rcd_pq() -> f32 {
  return rcd_pq_from(rcd_pq_taps(-1), rcd_pq_taps(0), rcd_pq_taps(1));
}

// Low-pass green, at red and blue pixels. vkdt computes this at the adjacent green pixel, centred on the red or
// blue one.
fn rcd_lp() -> f32 {
  let w = array<f32, 3>(0.5, 1.0, 0.5);
  var lp = 0.0;
  for (var j = -1; j <= 1; j++) {
    for (var i = -1; i <= 1; i++) {
      lp += w[j + 1] * w[i + 1] * cfa(i, j);
    }
  }
  return max(1e-6, lp);
}
