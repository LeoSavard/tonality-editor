// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! requires: uniforms/mosaic_params.wgsl
//! requires: raw/btp2.wgsl
//! requires: ios/mosaic_curve.wgsl
// The capture stage: a 'btp2' frame (BGGR; its rows bound as 32-bit words, as in btp2_mosaic.wgsl) → its four Bayer
// planes in the two planes of a 4:2:2 10-bit biplanar buffer half as tall as the sensor
// (`kCVPixelFormatType_422YpCbCr10BiPlanarVideoRange`), for the hardware HEVC encoder:
//   luma, twice a plane wide: the green of the even rows (blue's), then the green of the odd rows (red's);
//   chroma, a plane wide: (red, blue).
// Each sensel through the square root of mosaic_curve.wgsl, from `P.curve_zero`. One invocation packs one 2 × 2 block.
//
// The planes are declared `r32uint` and `rg32uint`; on Metal the buffer's own 16-bit planes are bound, as for
// hlg_biplanar.wgsl.

@group(0) @binding(0) var<uniform> P: MosaicParams;
@group(0) @binding(1) var words: texture_2d<u32>;
@group(0) @binding(2) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(3) var chroma: texture_storage_2d<rg32uint, write>;

fn sensel(x: u32, y: u32) -> u32 {
  let g = 3u * (x / 8u);
  let w = vec3u(
    textureLoad(words, vec2u(g, y), 0).r,
    textureLoad(words, vec2u(g + 1u, y), 0).r,
    textureLoad(words, vec2u(g + 2u, y), 0).r,
  );
  return btp2_sensel(w, x % 8u);
}

fn luma_code(v: u32) -> u32 {
  return mosaic_code(v, P.curve_zero, P.full_scale, P.luma_range) << 6u;
}

fn chroma_code(v: u32) -> u32 {
  return mosaic_code(v, P.curve_zero, P.full_scale, P.chroma_range) << 6u;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.plane_size.x || id.y >= P.plane_size.y) { return; }
  let x = 2u * id.x;
  let y = 2u * id.y;
  // BGGR: blue at (x, y), green at (x + 1, y) and (x, y + 1), red at (x + 1, y + 1).
  textureStore(luma, id.xy, vec4u(luma_code(sensel(x + 1u, y)), 0u, 0u, 0u));
  textureStore(luma, vec2u(id.x + P.plane_size.x, id.y), vec4u(luma_code(sensel(x, y + 1u)), 0u, 0u, 0u));
  textureStore(chroma, id.xy, vec4u(chroma_code(sensel(x + 1u, y + 1u)), chroma_code(sensel(x, y)), 0u, 0u));
}
