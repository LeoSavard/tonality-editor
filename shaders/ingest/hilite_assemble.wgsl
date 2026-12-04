// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Originally published by GitHub user hanatos in vkdt (https://github.com/hanatos/vkdt); ported to WGSL and published here by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/hilite/assemble.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/common.wgsl
// Expand the coarse level into the clipped pixels of the fine one, a push-pull fill. in_size is the coarse
// size; out_size is the fine (output) size.
//
// Changed from vkdt: vkdt blends every pixel toward the coarse estimate (by `soft`, and by the coarse level's
// edge strength) and rescales it with weights exp(c − max(others)) that only make sense for values in [0, 1].
// Here a clipped channel is filled from the estimate fitted to the pixel's measured channels alone and
// bounded (common.wgsl, `hilite_fill`), and the estimate is weighted toward the brightest measured pixels
// (`hilite_weight`), which are what the clipped area continues. It can't overflow into NaN (D14);
// docs/research/pipeline-review-2026-10.md, "The highlight stack", and DESIGN.md §7, "Clipped highlights keep
// their colour", have the measurements against ground truth.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var fine_tex: texture_2d<f32>;
@group(0) @binding(2) var coarse: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d<rgba32float, write>;

const W = array<f32, 5>(1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0);

// A coarse pixel premultiplied by its weight, so the expansion is weighted by it.
fn load_coarse(p: vec2i) -> vec4f {
  let c = textureLoad(coarse, clamp_px(p, P.in_size), 0);
  return vec4f(c.rgb * c.a, c.a);
}

fn gauss_expand(opos: vec2i) -> vec3f {
  let w = W;
  var c = vec4f(0.0);
  let ipos = opos / 2;
  let d = (opos.x & 1) + 2 * (opos.y & 1);
  if (d == 0) {
    for (var ii = -1; ii <= 1; ii++) {
      for (var jj = -1; jj <= 1; jj++) {
        let k = w[2 * jj + 2] * w[2 * ii + 2];
        c += load_coarse(ipos + vec2i(ii, jj)) * k;
      }
    }
  } else if (d == 1) {
    for (var ii = 0; ii <= 1; ii++) {
      for (var jj = -1; jj <= 1; jj++) {
        let k = w[2 * jj + 2] * w[2 * ii + 1];
        c += load_coarse(ipos + vec2i(ii, jj)) * k;
      }
    }
  } else if (d == 2) {
    for (var ii = -1; ii <= 1; ii++) {
      for (var jj = 0; jj <= 1; jj++) {
        let k = w[2 * jj + 1] * w[2 * ii + 2];
        c += load_coarse(ipos + vec2i(ii, jj)) * k;
      }
    }
  } else {
    for (var ii = 0; ii <= 1; ii++) {
      for (var jj = 0; jj <= 1; jj++) {
        let k = w[2 * jj + 1] * w[2 * ii + 1];
        c += load_coarse(ipos + vec2i(ii, jj)) * k;
      }
    }
  }
  // Nothing measured anywhere near, at any scale: the light source's own colour.
  if (!(c.a > 0.0)) {
    let source = vec3f(1.0) / hilite_wb(P.wb.rgb);
    return source / max(source.r, max(source.g, source.b));
  }
  return c.rgb / c.a;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let opos = vec2i(id.xy);
  let upsm = gauss_expand(opos);
  let fine4 = textureLoad(fine_tex, opos, 0);
  let fine = fine4.rgb;
  let clipped = fine >= vec3f(P.clip);
  var o: vec3f;
  if (all(clipped)) {
    // Nothing measured (or a reduce level's "no measured tap" fallback): the estimate whole. doub fits it to
    // the mosaic.
    o = upsm;
  } else if (any(clipped)) {
    // Measured channels stay; clipped ones come from the estimate, fitted to the measured ones.
    let m = select(vec3f(1.0), vec3f(0.0), clipped);
    let est = hilite_fill(upsm, fine * m, m, fine, hilite_wb(P.wb.rgb), P.clip);
    o = select(fine, max(est, fine), clipped);
  } else {
    // Measured: its own colour as far as its weight goes, the coarser estimate for the rest (the pull of a
    // push-pull fill, Gortler et al. 1996), so the dark side of an edge hands on the bright side's colour.
    // A pixel a quarter covered by nearly clipped ones is its own.
    o = mix(upsm, fine, clamp(4.0 * fine4.a, 0.0, 1.0));
  }
  textureStore(dst, opos, vec4f(o, 1.0));
}
