// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_conv.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_discr.wgsl
// Vertical/horizontal discriminator at every pixel; diagonal discriminator and low-pass green at red/blue pixels
// (rcd_discr.wgsl), one pixel for each invocation.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var cfa_tex: texture_2d<f32>;
@group(0) @binding(2) var vh_out: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var pq_out: texture_storage_2d<r32float, write>;
@group(0) @binding(4) var lp_out: texture_storage_2d<r32float, write>;

var<private> ipos: vec2i;

fn cfa(x: i32, y: i32) -> f32 {
  return textureLoad(cfa_tex, clamp_px(ipos + vec2i(x, y), P.in_size), 0).r;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  ipos = vec2i(id.xy);
  textureStore(vh_out, ipos, vec4f(rcd_vh(), 0.0, 0.0, 0.0));
  if (((ipos.x + ipos.y) & 1) == 0) {
    textureStore(pq_out, ipos, vec4f(rcd_pq(), 0.0, 0.0, 0.0));
    textureStore(lp_out, ipos, vec4f(rcd_lp(), 0.0, 0.0, 0.0));
  } else {
    textureStore(pq_out, ipos, vec4f(0.0));
    textureStore(lp_out, ipos, vec4f(0.0));
  }
}
