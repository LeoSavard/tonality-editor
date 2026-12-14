// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: video/transfer.wgsl uniforms/video_params.wgsl
// A video frame into the develop (module `video`): ffmpeg's 16-bit R'G'B' (rgba64le, as `Rgba16Uint`) → linear light
// in the working space, Rec. 2020, 1 the reference white. SDR's BT.709 primaries are taken to Rec. 2020 here.

@group(0) @binding(0) var<uniform> V: VideoParams;
@group(0) @binding(1) var src: texture_2d<u32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let size = textureDimensions(src);
  if (id.x >= size.x || id.y >= size.y) { return; }
  let e = vec3f(textureLoad(src, vec2i(id.xy), 0).rgb) / 65535.0;
  let c = V.to_work * video_to_linear(e, V.transfer);
  textureStore(dst, vec2i(id.xy), vec4f(c, 0.0));
}
