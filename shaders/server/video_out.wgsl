// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: video/transfer.wgsl uniforms/video_params.wgsl
// A developed frame out to the film (module `video`): display light in Rec. 2020 over reference white, as the develop
// renders it for an HLG screen's headroom → HLG R'G'B' at 16 bits (`Rgba16Uint`, ffmpeg's rgba64le).

@group(0) @binding(0) var<uniform> V: VideoParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16uint, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(src);
  if (id.x >= size.x || id.y >= size.y) { return; }
  let e = linear_to_hlg(textureLoad(src, vec2i(id.xy), 0).rgb);
  textureStore(dst, vec2i(id.xy), vec4u(vec3u(round(clamp(e, vec3f(0.0), vec3f(1.0)) * 65535.0)), 65535u));
}
