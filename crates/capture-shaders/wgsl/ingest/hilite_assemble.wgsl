// SPDX-License-Identifier: BSD-2-Clause
// Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
// Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that
// the conditions of the BSD 2-Clause licence are met; see NOTICE and THIRD_PARTY_NOTICES.md for the full text.
// Ported from vkdt src/pipe/modules/hilite/assemble.comp @ 13756b3e18143f0f468b4a0cf34d6e787fcf2819
//! requires: ingest/hilite_expand.wgsl
// Expand the coarse level into the clipped pixels of the fine one, a push-pull fill (hilite_expand.wgsl). in_size
// is the coarse size; out_size is the fine (output) size.

@group(0) @binding(0) var<uniform> P: IngestParams;
@group(0) @binding(1) var fine_tex: texture_2d<f32>;
@group(0) @binding(2) var coarse: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d<rgba32float, write>;

fn hilite_fine(p: vec2i) -> vec4f {
  return textureLoad(fine_tex, p, 0);
}

fn hilite_coarse(p: vec2i) -> vec4f {
  return textureLoad(coarse, p, 0);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let opos = vec2i(id.xy);
  let o = hilite_assemble(opos, P.in_size, P.clip, P.wb.rgb);
  textureStore(dst, opos, vec4f(o, 1.0));
}
