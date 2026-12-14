// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/preview_params.wgsl
//! requires: video/hlg_decode.wgsl
//! requires: video/waveform.wgsl
// What is being recorded, small enough to show: ios/hlg_biplanar.wgsl's planes, in the layout `CHROMA` says (0
// 4:2:0, 1 4:2:2, 2 4:4:4), averaged over blocks of `P.scale` × `P.scale` pixels and turned back into HLG BT.2020
// R′G′B′ (video/hlg_decode.wgsl) for a Metal layer that shows HLG. Unless `P.waves` is 0, each preview pixel is also
// counted into the waveforms (video/waveform.wgsl) in its column: its R′, G′ and B′, and its Y′ as recorded.
//
// The planes are bound as the buffer's own 16-bit planes (`r16Uint`, `rg16Uint`), 10 bits in the top ten.

override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> P: PreviewParams;
@group(0) @binding(1) var luma: texture_2d<u32>;
@group(0) @binding(2) var chroma: texture_2d<u32>;
@group(0) @binding(3) var preview: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var<storage, read_write> bins: array<atomic<u32>, WAVE_BINS>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.preview_size.x || id.y >= P.preview_size.y) { return; }
  let s = P.scale;
  let p0 = id.xy * s;
  let last = P.out_size - vec2u(1u);
  var y = 0.0;
  for (var j = 0u; j < s; j++) {
    for (var i = 0u; i < s; i++) {
      y += f32(textureLoad(luma, min(p0 + vec2u(i, j), last), 0).x >> 6u);
    }
  }
  // The chroma plane's texels under the block: half as many across for 4:2:0 and 4:2:2, half as many down for 4:2:0.
  let step = select(select(vec2u(2u, 2u), vec2u(2u, 1u), CHROMA == 1u), vec2u(1u, 1u), CHROMA == 2u);
  let c0 = p0 / step;
  let cn = max(vec2u(s, s) / step, vec2u(1u, 1u));
  let clast = P.out_size / step - vec2u(1u);
  var c = vec2f(0.0);
  for (var j = 0u; j < cn.y; j++) {
    for (var i = 0u; i < cn.x; i++) {
      c += vec2f(textureLoad(chroma, min(c0 + vec2u(i, j), clast), 0).xy >> vec2u(6u));
    }
  }
  let n = f32(cn.x * cn.y);
  let ycc = vec3f(luma_of_10(y / f32(s * s)), chroma_of_10(c.x / n), chroma_of_10(c.y / n));
  let rgb = rgb_2020(ycc);
  textureStore(preview, id.xy, vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0));
  if (P.waves == 0u) { return; }

  let column = id.x * WAVE_COLUMNS / P.preview_size.x;
  atomicAdd(&bins[wave_bin(0u, wave_level(rgb.r), column)], 1u);
  atomicAdd(&bins[wave_bin(1u, wave_level(rgb.g), column)], 1u);
  atomicAdd(&bins[wave_bin(2u, wave_level(rgb.b), column)], 1u);
  atomicAdd(&bins[wave_bin(3u, wave_level(ycc.x), column)], 1u);
}
