// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: detail/common.wgsl
// Inverse of to_opponent: coarse residual plus shrunk details, back to linear RGB. With the generalized
// Anscombe transform (`P.c` 1) the luminance comes back through Mäkitalo and Foi's closed-form approximation of
// the exact unbiased inverse (IEEE TIP 2013): the denoised value estimates the *mean* of the transformed noise,
// and inverting it algebraically would darken the shadows, where that mean sits above the transform of the
// mean. `tonality_engine::noise::inverse` is the same arithmetic.

@group(0) @binding(0) var<uniform> P: DetailParams;
@group(0) @binding(1) var coarse: texture_2d<f32>;
@group(0) @binding(2) var details: texture_2d<f32>;
@group(0) @binding(3) var dst: texture_storage_2d<rgba16float, write>;

// The light for the denoised value `t` of to_opponent's transform (the generalized Anscombe transform less its
// value at no light; `zero` is ⅜·a² + b). With D = t + 2·√zero / a, the transform as Mäkitalo and Foi write it, their
// inverse a·(¼D² + ¼√(3/2)/D − 11/8/D² + ⅝√(3/2)/D³ − ⅛ − b/a²) is t·(¼·a·t + √zero) + a·(¼ + …), the large terms
// cancelled on paper rather than in a float; below D = 1 the algebraic inverse, t·(¼·a·t + √zero).
fn unbiased(t: f32, a: f32, zero: f32) -> f32 {
  let sz = sqrt(zero);
  var y = t * (0.25 * a * t + sz);
  // a·D.
  let ad = a * t + 2.0 * sz;
  if (ad >= a) {
    let q = a / ad;
    let r = 1.2247449;
    y += a * (0.25 + q * (0.25 * r + q * (-1.375 + q * 0.625 * r)));
  }
  return max(y, 0.0);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.size.x || id.y >= P.size.y) { return; }
  let p = vec2i(id.xy);
  let base = textureLoad(coarse, p, 0);
  let o = base.rgb + textureLoad(details, p, 0).rgb;
  let s = max(o.x / 2.0, 0.0);
  var lum = s * s - STAB_EPS;
  var scale = s;
  if (P.c == 1.0) {
    let a = max(P.a, 1e-12);
    let zero = 0.375 * a * a + max(P.b, 0.0);
    lum = unbiased(o.x, a, zero);
    // to_opponent's `root` for the denoised value.
    scale = max(0.5 * a * o.x + sqrt(zero), 0.0);
  }
  let c1 = o.y * scale;
  let c2 = o.z * scale;
  let g = lum - (c1 + c2) / 3.0;
  textureStore(dst, p, vec4f(g + c1, g, g + c2, base.a));
}
