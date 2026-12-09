// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/hilite/reduce.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/common.wgsl
// The arithmetic of hilite_reduce.wgsl for one tap, so that the pass and hilite_reduce_tile.wgsl run it alike.

// A level's pixel as reduce averages it: its colour, desaturated near white, and its weight (`hilite_weight`, which
// half set), or none if a channel is clipped.
fn hilite_reduce_tap(tap: vec4f, white: f32, wb: vec3f, desat: f32) -> vec4f {
  var rgb = tap.rgb;
  let rgbw = rgb * wb;
  let cmax = max(rgbw.r, max(rgbw.g, rgbw.b));
  let cmin = min(rgbw.r, min(rgbw.g, rgbw.b));
  let sat = (cmax - cmin) / max(1e-3, cmax);
  let s = smoothstep(0.2, 1.0, max(rgb.r, max(rgb.g, rgb.b)) / white);
  var t = smoothstep(0.15, 0.9, sat);
  let ds = desat * desat;
  t = clamp(5.0 * ds * ds * s * t, 0.0, 1.0);
  rgb = mix(rgb, vec3f(cmax + cmin) / wb * 0.5, t);
  return vec4f(rgb, select(0.0, tap.a, all(tap.rgb < vec3f(white))));
}
