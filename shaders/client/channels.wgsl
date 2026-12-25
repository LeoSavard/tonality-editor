// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/channel_params.wgsl
// The channels' tool on the finished picture (DESIGN.md §7, "Channels"; `tonality_color::channels`), after develop and
// the look: red, green, blue and alpha each fed by the channel its row names, in linear sRGB; then the background
// behind what alpha lets through. An opacity is a channel's encoded value, as the picture shows it, and the mix is of
// encoded values, as every viewer of a transparent file makes it. Where the photosites changed places instead
// (`client/develop.wgsl`), their alpha arrives in the picture's and only the background is this pass's.

@group(0) @binding(0) var<uniform> C: ChannelParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;

// The sRGB curve carried past 0 and 1, for colours outside sRGB and an HDR screen's.
fn encode_any1(x: f32) -> f32 {
  let v = abs(x);
  if (v <= 0.0031308) { return 12.92 * x; }
  return sign(x) * (1.055 * pow(v, 1.0 / 2.4) - 0.055);
}

fn decode_any1(x: f32) -> f32 {
  let v = abs(x);
  if (v <= 0.04045) { return x / 12.92; }
  return sign(x) * pow((v + 0.055) / 1.055, 2.4);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(dst);
  if (id.x >= size.x || id.y >= size.y) { return; }
  let p = vec2i(id.xy);
  let here = textureLoad(src, p, 0);
  var c = here.rgb;
  var a = clamp(here.a, 0.0, 1.0);
  if (C.flags.x > 0.5) {
    let v = vec4f(C.to_srgb * c, 1.0);
    c = C.from_srgb * vec3f(dot(C.rows[0], v), dot(C.rows[1], v), dot(C.rows[2], v));
    a = clamp(encode_any1(dot(C.rows[3], v)), 0.0, 1.0);
  }
  if (C.background.w > 0.5) {
    if (a < 1.0) {
      let s = C.to_srgb * c;
      let e = mix(C.background.rgb, vec3f(encode_any1(s.r), encode_any1(s.g), encode_any1(s.b)), a);
      c = C.from_srgb * vec3f(decode_any1(e.r), decode_any1(e.g), decode_any1(e.b));
    }
    a = 1.0;
  }
  textureStore(dst, p, vec4f(clamp(c, vec3f(0.0), vec3f(C.flags.y)), a));
}
