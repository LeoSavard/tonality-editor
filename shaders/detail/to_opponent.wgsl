// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: detail/common.wgsl
// Linear RGB → variance-stabilized opponent channels: luminance through a square-root transform, so photon
// noise becomes signal-independent, and the chroma differences scaled by the same derivative. Alpha passes
// through. Two transforms (`P.c`):
//   0  the fixed one, y = 2·sqrt(luminance + ε) — Poisson noise with one assumed read-noise floor, which is
//      what an edit saved before PROCESS_VERSION 8 was denoised with;
//   1  the generalized Anscombe transform for this photo's measured noise, σ² = a·y + b
//      (`tonality_engine::noise`; a in P.a, b in P.b): unit-variance noise at every level, shadows to highlights.
//      It is written less its value at no light, t = (2/a)·(√(a·y + z) − √z) with z = ⅜·a² + b, and as
//      2·y / (√(a·y + z) + √z): the transform's own form, 2·√(y/a + ⅜ + b/a²), adds b/a² to every pixel, which for
//      noise that hardly grows with the light (a near 0, b not) is so large that a 32-bit float has nothing left
//      for the picture. This form tends to y / √b there, a Gaussian's, and every later pass reads differences.

@group(0) @binding(0) var<uniform> P: DetailParams;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var dst: texture_storage_2d<rgba32float, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.size.x || id.y >= P.size.y) { return; }
  let c = textureLoad(src, vec2i(id.xy), 0);
  let lum = max((c.r + c.g + c.b) / 3.0, 0.0);
  if (P.c == 1.0) {
    let a = max(P.a, 1e-12);
    let zero = 0.375 * a * a + max(P.b, 0.0);
    // The noise's standard deviation at this level, as the transform has it.
    let root = sqrt(a * lum + zero);
    textureStore(dst, vec2i(id.xy), vec4f(2.0 * lum / (root + sqrt(zero)), (c.r - c.g) / root, (c.b - c.g) / root, c.a));
    return;
  }
  let s = sqrt(lum + STAB_EPS);
  textureStore(dst, vec2i(id.xy), vec4f(2.0 * s, (c.r - c.g) / s, (c.b - c.g) / s, c.a));
}
