// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// The RCD method is by Luis Sanz Rodríguez (LuisSR on GitHub).
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp ("rb@g") and its output step @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/rcd_rb_at_g.wgsl
// Red and blue at green pixels (rcd_rb_at_g.wgsl), one full-size pass; then undo white balance and attach clip
// coverage in alpha.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var vh_tex: texture_2d<f32>;
@group(0) @binding(2) var g_tex: texture_2d<f32>;
@group(0) @binding(3) var rb_tex: texture_2d<f32>;
@group(0) @binding(4) var norm_tex: texture_2d<f32>;
@group(0) @binding(5) var rgb_out: texture_storage_2d<rgba16float, write>;

var<private> ipos: vec2i;

fn px(x: i32, y: i32) -> vec2i { return clamp_px(ipos + vec2i(x, y), P.in_size); }
fn sg(x: i32, y: i32) -> f32 { return textureLoad(g_tex, px(x, y), 0).r; }
fn vh(x: i32, y: i32) -> f32 { return textureLoad(vh_tex, px(x, y), 0).r; }
fn rb(c: i32, x: i32, y: i32) -> f32 {
  let v = textureLoad(rb_tex, px(x, y), 0);
  return select(v.b, v.r, c == 0);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  ipos = vec2i(id.xy);
  let rgb = rcd_rgb();
  let clip = rcd_clipped(
    textureLoad(norm_tex, px(0, 0), 0).r, textureLoad(norm_tex, px(1, 0), 0).r,
    textureLoad(norm_tex, px(0, 1), 0).r, textureLoad(norm_tex, px(1, 1), 0).r, P.clip);
  textureStore(rgb_out, ipos, vec4f(rgb / P.wb.rgb, clip));
}
