// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: uniforms/half_params.wgsl
//! requires: raw/half.wgsl
//! requires: video/hlg_block.wgsl
// The end of the half-size develop that keeps Tonalité's care of the mosaic: the frame normalised, hot pixels
// taken out and the highlights reconstructed as for the full develop (the ingest up to `hilite_doub`), then this
// pass in RCD's place: each 2 × 2 block of the mosaic → one pixel of HLG BT.2020, 10-bit, in the two planes of a
// biplanar buffer half the sensor's size (raw/half.wgsl, video/hlg_block.wgsl). Given the normalised mosaic
// instead of the reconstructed one, it is the develop without the highlights.
//
// The mosaic read is Tonalité's: cropped to the RGGB phase, so it starts at the frame's sensel `P.origin` ((1, 1)
// for the iPhone's BGGR) and is `P.in_size`. The picture is still one pixel for each block of the whole frame, as
// btp2_half_hlg.wgsl and mosaic_half_hlg.wgsl write it: a sensel the crop left out, along one edge, is taken from
// the same colour two sensels in. One invocation writes a 2 × 2 block of the picture.
//
// The planes are declared `r32uint` and `rg32uint`; on Metal the buffer's own 16-bit planes are bound, as for
// hlg_biplanar.wgsl.

// The output's chroma, as hlg_biplanar.wgsl's: 0 4:2:0, 1 4:2:2, 2 4:4:4.
override CHROMA: u32 = 0u;

@group(0) @binding(0) var<uniform> P: HalfParams;
@group(0) @binding(1) var cfa_tex: texture_2d<f32>;
@group(0) @binding(2) var luma: texture_storage_2d<r32uint, write>;
@group(0) @binding(3) var chroma: texture_storage_2d<rg32uint, write>;

// The frame's sensel (x, y), from the mosaic.
fn at(x: i32, y: i32) -> f32 {
  let size = vec2i(P.in_size);
  var q = vec2i(x, y) - vec2i(P.origin);
  q = select(q, q + vec2i(2), q < vec2i(0));
  q = select(q, q - vec2i(2), q >= size);
  return textureLoad(cfa_tex, clamp(q, vec2i(0), size - vec2i(1)), 0).r;
}

// The first sensel of block `b`, clamped to the frame.
fn first(b: vec2i) -> vec2i {
  return 2 * clamp(b, vec2i(0), vec2i(P.plane_size) - vec2i(1));
}
fn half_blue(b: vec2i) -> f32 {
  let p = first(b);
  return at(p.x, p.y);
}
fn half_red(b: vec2i) -> f32 {
  let p = first(b);
  return at(p.x + 1, p.y + 1);
}
fn half_green(b: vec2i) -> f32 {
  let p = first(b);
  return 0.5 * (at(p.x + 1, p.y) + at(p.x, p.y + 1));
}

fn block_rgb(p: vec2u) -> vec3f {
  return half_rgb(vec2i(p), P.aligned != 0u);
}
fn put_luma(p: vec2u, code: u32) {
  textureStore(luma, p, vec4u(code, 0u, 0u, 0u));
}
fn put_chroma(c: vec2u, codes: vec2u) {
  textureStore(chroma, c, vec4u(codes, 0u, 0u));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (2u * id.x >= P.plane_size.x || 2u * id.y >= P.plane_size.y) { return; }
  hlg_block(id.xy, P.to_output, CHROMA);
}
