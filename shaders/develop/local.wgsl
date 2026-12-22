// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: guided/common.wgsl
// Texture and Clarity (DESIGN.md §7, "Local contrast"): detail in log luminance at two scales, raised or
// lowered. Each band is the difference between edge-preserving bases — self-guided filters of the source's log
// luminance (He, Sun and Tang), whose coefficients the local-contrast map holds at low resolution and which are
// applied here against this pixel's own value, so edges stay at full resolution and don't halo. The change is
// a gain on all three channels alike: hue and saturation stay; only contrast moves.

// The furthest local contrast moves a pixel, in stops, approached smoothly.
const LOCAL_LIMIT = 1.5;

// Clarity from process version 14 (`tonality_color::params::CLARITY_VERSION`) is weighted to the midtones: by the
// level of the pixel's surroundings, exposed, in stops from middle grey, against the picture's black and white. It
// fades in over the first `CLARITY_SHADOW_RAMP` stops above black and out over the last `CLARITY_HIGHLIGHT_RAMP`
// below white, so the deep shadows' noise and the highlights near clipping are left alone.
const CLARITY_SHADOW_RAMP = 2.5;
const CLARITY_HIGHLIGHT_RAMP = 1.5;
// Black and white, in stops from grey, for a developed file, whose tone uniform holds its sliders instead: its
// white is 1 in linear light; its black, about as deep as an 8-bit file keeps.
const CLARITY_DEVELOPED_RANGE = vec2f(-6.0, 2.47);

// Clarity's weight at surroundings `level` stops from grey, between black and white `range` (stops from grey).
fn clarity_midtones(level: f32, range: vec2f) -> f32 {
  let shadows = smoothstep(range.x, range.x + CLARITY_SHADOW_RAMP, level);
  let highlights = 1.0 - smoothstep(range.y - CLARITY_HIGHLIGHT_RAMP, range.y, level);
  return shadows * highlights;
}

// `coef` is the map at this pixel: the texture band's base coefficients (a, b), then the edge-preserving middle
// band's; `wide` the wide band's (a, b), read from process version 14 on. `amount` is `DevelopParams.local`:
// Texture's change (−1…1), Clarity's gain, and in z which Clarity (1 before version 14, 2 from it). `range` is
// the picture's black and white in stops from grey (`clarity_midtones`).
fn local_contrast(c: vec3f, source: vec3f, coef: vec4f, wide: vec4f, amount: vec4f, range: vec2f) -> vec3f {
  let l = guided_guide(source, 1u);
  let fine_base = coef.x * l + coef.y;
  let mid_base = coef.z * l + coef.w;
  var delta: f32;
  if (amount.z > 1.5) {
    // Raised, the wide band, moderate edges and all; lowered, the edge-preserving one, so edges stay.
    let wide_base = wide.x * l + wide.y;
    let band = select(fine_base - mid_base, fine_base - wide_base, amount.y > 0.0);
    // The surroundings' level: this pixel's exposed light less its own detail against the wide base.
    let level = guided_guide(c, 1u) - log2(0.18) - (l - wide_base);
    delta = amount.x * (l - fine_base) + amount.y * clarity_midtones(level, range) * band;
  } else {
    delta = amount.x * (l - fine_base) + amount.y * (fine_base - mid_base);
  }
  let limited = LOCAL_LIMIT * tanh(delta / LOCAL_LIMIT);
  return c * exp2(limited);
}

// What the light controls keep (`develop/light.wgsl`): this pixel's log luminance less the clarity band's base,
// in stops — the texture within a region, as the source holds it. Zero across a strong edge, which the base
// follows, and bounded like the bands so a window the filter fits badly can't carry a tone far.
fn local_detail(source: vec3f, coef: vec4f) -> f32 {
  let delta = guided_guide(source, 1u) - (coef.z * guided_guide(source, 1u) + coef.w);
  return LOCAL_LIMIT * tanh(delta / LOCAL_LIMIT);
}
