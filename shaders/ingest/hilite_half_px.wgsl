// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/hilite/half.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/common.wgsl
// The arithmetic of hilite_half.wgsl for a Bayer block, and the weight it gives every pixel, so that the pass and
// normalize_half_tile.wgsl run it alike.

// A pixel's weight in the fill (`hilite_weight`) in alpha: nothing with a clipped channel, most about to clip.
fn hilite_half_weighted(rgba_in: vec4f, white: f32) -> vec4f {
  var rgba = rgba_in;
  let top = max(rgba.r, max(rgba.g, rgba.b));
  rgba.a = select(0.0, hilite_weight(top / white), top < white);
  return rgba;
}

// A Bayer block's pixel from its samples: `w` red at (0, 0), `z` and `x` green at (1, 0) and (0, 1), `y` blue at
// (1, 1); a clipped green is ignored where the other is usable.
fn hilite_half_bayer(w: f32, z_in: f32, x_in: f32, y: f32, white: f32) -> vec4f {
  var z = z_in;
  var x = x_in;
  if (x >= white) { x = z; }
  if (z >= white) { z = x; }
  return hilite_half_weighted(vec4f(w, (x + z) / 2.0, y, 1.0), white);
}
