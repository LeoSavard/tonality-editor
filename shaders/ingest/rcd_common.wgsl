// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ratio Corrected Demosaicing as implemented in vkdt src/pipe/modules/demosaic/rcd_conv.comp and rcd_fill.comp
// @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819. vkdt fills one shared-memory tile per workgroup; this port splits the same steps into full-resolution
// passes (conv → green → red/blue at blue/red → red/blue at green) so no workgroup memory is needed; the three
// steps after conv are also written as functions (rcd_g_at_rb.wgsl, rcd_rb_at_br.wgsl, rcd_rb_at_g.wgsl) that
// rcd_tile.wgsl runs in one tile.
//! requires: ingest/common.wgsl

/// Colour of a pixel on a mosaic cropped to RGGB: 0 R, 1 G, 2 B.
fn rgGB(p: vec2i) -> i32 {
  if (((p.x + p.y) & 1) == 1) { return 1; }
  if ((p.y & 1) == 0) { return 0; }
  return 2;
}

// A red or blue pixel's texel in a texture of red and blue pixels only, half as wide: each row's side by side
// (rcd_conv_tile.wgsl's `pqlp`).
fn rcd_rb_texel(q: vec2i) -> vec2i {
  return vec2i(q.x / 2, q.y);
}

// Where pixel `q`'s discriminator and low-pass green are: `rcd_rb_texel(q)` when `packed`, else `q` itself, in a
// texture as large as the frame (0 at green pixels), as rcd_conv_tile.wgsl writes them with `RCD_PACKED` false.
fn rcd_pqlp_texel(q: vec2i, packed: bool) -> vec2i {
  return select(q, rcd_rb_texel(q), packed);
}

fn discriminator(c: f32, n: f32) -> f32 {
  return select(c, n, abs(0.5 - c) < abs(0.5 - n));
}

/// Clip coverage: 1 where any of a pixel's 2 × 2 original samples (it, and those right of and below it) is at the
/// clip level.
fn rcd_clipped(a: f32, b: f32, c: f32, d: f32, clip: f32) -> f32 {
  return select(0.0, 1.0, a >= clip || b >= clip || c >= clip || d >= clip);
}
