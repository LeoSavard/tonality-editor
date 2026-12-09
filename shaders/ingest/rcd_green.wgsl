// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp ("g@rb") @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_g_at_rb.wgsl
// Green at red and blue pixels (rcd_g_at_rb.wgsl), one full-size pass. Output is white-balanced green at every pixel.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var cfa_tex: texture_2d<f32>;
@group(0) @binding(2) var vh_tex: texture_2d<f32>;
@group(0) @binding(3) var lp_tex: texture_2d<f32>;
@group(0) @binding(4) var g_out: texture_storage_2d<r32float, write>;

var<private> ipos: vec2i;

fn load(t: texture_2d<f32>, x: i32, y: i32) -> f32 {
  return textureLoad(t, clamp_px(ipos + vec2i(x, y), P.in_size), 0).r;
}
fn cfa(x: i32, y: i32) -> f32 { return load(cfa_tex, x, y); }
fn vh(x: i32, y: i32) -> f32 { return load(vh_tex, x, y); }
fn lp(x: i32, y: i32) -> f32 { return load(lp_tex, x, y); }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  ipos = vec2i(id.xy);
  textureStore(g_out, ipos, vec4f(rcd_green(rgGB(ipos), P.wb.g), 0.0, 0.0, 0.0));
}
