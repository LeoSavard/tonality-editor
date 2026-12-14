// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/mosaic_params.wgsl
//! requires: raw/btp2.wgsl
//! requires: ios/mosaic_curve.wgsl
// The capture stage: a 'btp2' frame (BGGR; its rows bound as 32-bit words, as in btp2_mosaic.wgsl) → its four Bayer
// planes in the two planes of a 4:2:2 10-bit biplanar buffer half as tall as the sensor
// (`kCVPixelFormatType_422YpCbCr10BiPlanarVideoRange`), for the hardware HEVC encoder:
//   luma, twice a plane wide: the green of the even rows (blue's), then the green of the odd rows (red's);
//   chroma, a plane wide: (red, blue), or with `P.differences` each as its difference from its four greens.
// Or, with `P.picture`, the mosaic as a picture in a 4:2:0 10-bit biplanar buffer the sensor's size
// (`kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange`): every sensel on the luma plane where the sensor has it, the
// chroma plane (a sample for each block) neutral, so that the movie is a grey picture of the scene that any player
// shows, the sensor's 2 × 2 pattern in it where the scene has colour.
// Each sensel through the square root of mosaic_curve.wgsl, from `P.curve_zero`. One invocation packs one 2 × 2 block.
//
// The differences (tonality-nle's docs/research/OPEN-GATE.md, "12 bits in 10: the curve"): red and blue each sit between four
// greens, and in most of a picture follow them, so what is left of them once the greens are taken away is small and
// smooth, and costs the codec less. The chroma plane then holds the middle of `P.chroma_range`, plus the red or blue's
// code on the luma plane's scale less the mean of its four greens' codes as the luma plane holds them, squeezed beyond
// `P.difference_knee` (mosaic_curve.wgsl) so that none is clipped. The greens are taken as rounded, as the develop
// will find them if the codec loses nothing; at the frame's edges a missing green is replaced by the one opposite it.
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

// A sensel's code on the luma plane: a green's, or any sensel's in a picture.
fn green_code(v: u32) -> u32 {
  return mosaic_code(v, P.curve_zero, P.full_scale, P.luma_range);
}

fn chroma_code(v: u32) -> u32 {
  return mosaic_code(v, P.curve_zero, P.full_scale, P.chroma_range) << 6u;
}

// A red or blue `v` less `greens`, the sum of its four greens' codes.
fn difference_code(v: u32, greens: u32) -> u32 {
  let d = mosaic_code_f(v, P.curve_zero, P.full_scale, P.luma_range) - 0.25 * f32(greens);
  let half = 0.5 * (P.chroma_range.y - P.chroma_range.x);
  let s = mosaic_squeeze(d, P.difference_knee, P.luma_range.y - P.luma_range.x, half);
  return u32(round(clamp(P.chroma_range.x + half + s, P.chroma_range.x, P.chroma_range.y))) << 6u;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.plane_size.x || id.y >= P.plane_size.y) { return; }
  let x = 2u * id.x;
  let y = 2u * id.y;
  if (P.picture != 0u) {
    for (var dy = 0u; dy < 2u; dy++) {
      for (var dx = 0u; dx < 2u; dx++) {
        textureStore(luma, vec2u(x + dx, y + dy), vec4u(green_code(sensel(x + dx, y + dy)) << 6u, 0u, 0u, 0u));
      }
    }
    let middle = u32(round(0.5 * (P.chroma_range.x + P.chroma_range.y))) << 6u;
    textureStore(chroma, id.xy, vec4u(middle, middle, 0u, 0u));
    return;
  }
  // BGGR: blue at (x, y), green at (x + 1, y) and (x, y + 1), red at (x + 1, y + 1).
  let even = green_code(sensel(x + 1u, y));
  let odd = green_code(sensel(x, y + 1u));
  textureStore(luma, id.xy, vec4u(even << 6u, 0u, 0u, 0u));
  textureStore(luma, vec2u(id.x + P.plane_size.x, id.y), vec4u(odd << 6u, 0u, 0u, 0u));
  if (P.differences == 0u) {
    textureStore(chroma, id.xy, vec4u(chroma_code(sensel(x + 1u, y + 1u)), chroma_code(sensel(x, y)), 0u, 0u));
    return;
  }
  // Red's other greens: right of it and below it; blue's: left of it and above it.
  let right = select(x, x + 2u, id.x + 1u < P.plane_size.x);
  let below = select(y, y + 2u, id.y + 1u < P.plane_size.y);
  let left = select(x + 1u, x - 1u, id.x > 0u);
  let above = select(y + 1u, y - 1u, id.y > 0u);
  let red_greens = even + odd + green_code(sensel(right, y + 1u)) + green_code(sensel(x + 1u, below));
  let blue_greens = even + odd + green_code(sensel(left, y)) + green_code(sensel(x, above));
  textureStore(chroma, id.xy, vec4u(difference_code(sensel(x + 1u, y + 1u), red_greens), difference_code(sensel(x, y), blue_greens), 0u, 0u));
}
