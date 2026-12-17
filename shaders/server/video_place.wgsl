// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/place_params.wgsl
// A timeline's picture placed in its frame (module `video-editor`): each frame pixel's centre taken back through the
// item's transform (tonality_video::transform, the phone's matrix) to the developed picture, read bilinearly in
// linear light within the part kept, black outside it. The kept part's edge is softened over one frame pixel, so a
// turned picture's edge isn't stepped and a picture meeting the frame's edge keeps its last pixels whole.

@group(0) @binding(0) var<uniform> P: PlaceParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  // Where the pixel's centre falls in the picture, in its pixels from its top left.
  let q = (P.m * vec3f(vec2f(id.xy) + 0.5, 1.0)).xy;
  // How much of the pixel the kept part covers, across and down, in frame pixels.
  let inside = min(q - P.kept.xy, P.kept.zw - q) * P.scale + 0.5;
  let cover = clamp(inside, vec2f(0.0), vec2f(1.0));
  if (cover.x * cover.y <= 0.0) {
    textureStore(dst, vec2i(id.xy), vec4f(0.0));
    return;
  }
  // The kept texels (their centres inside the kept part), read as if they went on past its edge.
  let size = vec2i(textureDimensions(src));
  let lo = clamp(vec2i(ceil(P.kept.xy - 0.5)), vec2i(0), size - 1);
  let hi = clamp(vec2i(floor(P.kept.zw - 0.5)), lo, size - 1);
  let s = clamp(q - 0.5, vec2f(lo), vec2f(hi));
  let b = vec2i(floor(s));
  let f = s - vec2f(b);
  let b1 = min(b + 1, hi);
  let top = mix(textureLoad(src, b, 0), textureLoad(src, vec2i(b1.x, b.y), 0), f.x);
  let bottom = mix(textureLoad(src, vec2i(b.x, b1.y), 0), textureLoad(src, b1, 0), f.x);
  textureStore(dst, vec2i(id.xy), mix(top, bottom, f.y) * (cover.x * cover.y));
}
