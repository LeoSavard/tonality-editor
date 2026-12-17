// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/place_params.wgsl
// A picture with its own transparency over a timeline's frame (module `video-editor`): as video_over.wgsl lays an
// overlay, but the picture carries its alpha, its colour premultiplied by it (a PNG's transparency). Read
// bilinearly as it is, premultiplied, so a transparent texel's colour never bleeds into its neighbours' (no dark
// fringe); then laid "source over" what is under it, in linear light, covering by its alpha times the overlay's
// opacity and the kept part's edge, as the phone's compositor lays a picture with alpha.

@group(0) @binding(0) var<uniform> P: PlaceParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var under: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.out_size.x || id.y >= P.out_size.y) { return; }
  let below = textureLoad(under, vec2i(id.xy), 0);
  // Where the pixel's centre falls in the picture, in its pixels from its top left.
  let q = (P.m * vec3f(vec2f(id.xy) + 0.5, 1.0)).xy;
  // How much of the pixel the kept part covers, across and down, in frame pixels; times the overlay's opacity.
  let inside = min(q - P.kept.xy, P.kept.zw - q) * P.scale + 0.5;
  let cover = clamp(inside, vec2f(0.0), vec2f(1.0));
  let k = cover.x * cover.y * P.opacity;
  if (k <= 0.0) {
    textureStore(dst, vec2i(id.xy), below);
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
  // Premultiplied: its colour already weighted by its alpha.
  let picture = mix(top, bottom, f.y);
  let a = clamp(picture.a, 0.0, 1.0) * k;
  textureStore(dst, vec2i(id.xy), vec4f(picture.rgb * k + below.rgb * (1.0 - a), a + below.a * (1.0 - a)));
}
