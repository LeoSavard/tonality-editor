// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Originally published by GitHub user hanatos in vkdt (https://github.com/hanatos/vkdt); ported to WGSL and published here by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/hilite/reduce.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/common.wgsl
// Clipping-aware Gauss reduce: blur one pyramid level down, disregarding clipped pixels, desaturating colours
// near white. Changed from vkdt: alpha no longer carries the local edge strength, which only vkdt's blend in
// assemble read. It carries each pixel's weight instead (`hilite_weight`, set by half): the average is
// weighted by it and its own weight is the share of its taps that had any, so a coarse pixel is the colour of
// the brightest measured pixels under it, not of whatever dark thing stands beside the clipped area.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba32float, write>;

const W = array<f32, 5>(1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0);

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let opos = vec2i(id.xy);
  var white = P.clip;
  if (!(white > 0.0)) { white = 1.0; }
  let w = W;
  var col = vec3f(0.0);
  let wb = hilite_wb(P.wb.rgb);
  var wgt = 0.0;
  for (var jj = -2; jj <= 2; jj++) {
    for (var ii = -2; ii <= 2; ii++) {
      let tap = textureLoad(src, clamp_px(2 * opos + vec2i(ii, jj), P.in_size), 0);
      var rgb = tap.rgb;
      let u = w[ii + 2] * w[jj + 2] * tap.a;
      let rgbw = rgb * wb;
      let cmax = max(rgbw.r, max(rgbw.g, rgbw.b));
      let cmin = min(rgbw.r, min(rgbw.g, rgbw.b));
      let sat = (cmax - cmin) / max(1e-3, cmax);
      if (u > 0.0 && all(rgb < vec3f(white))) {
        let s = smoothstep(0.2, 1.0, max(rgb.r, max(rgb.g, rgb.b)) / white);
        var t = smoothstep(0.15, 0.9, sat);
        let ds = P.desat * P.desat;
        t = clamp(5.0 * ds * ds * s * t, 0.0, 1.0);
        rgb = mix(rgb, vec3f(cmax + cmin) / wb * 0.5, t);
        col += rgb * u;
        wgt += u;
      }
    }
  }
  // The kernel's weights sum to 1, so `wgt` is the weighted share of the taps that were measured.
  if (wgt > 0.0) { col /= wgt; } else { col = vec3f(1.0); }
  textureStore(dst, opos, vec4f(col, wgt));
}
