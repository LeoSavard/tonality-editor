// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: develop/tone.wgsl
// Film rendering (DESIGN.md §7, "Colour film"; module `film`; `tonality_color::params::Film`): the approximation
// that needs no stock — each channel through the base curve on its own, as each of a colour film's three layers
// has its own characteristic curve — and halation.

// Module 4 for a RAW, rendered as film: each channel through the base curve (`tone_curve_stops`) on its own,
// after interlayer effects spread the channels apart in log exposure (`spread` stops per stop away from their
// mean; a neutral has no spread to widen). Returns the encoded value per channel that the user's curve then
// takes; decoding it per channel finishes.
fn film_curve_in(c: vec3f, tone: vec4f, spread: f32, h: f32) -> vec3f {
  // A channel at zero has no log: hold it four stops under the black point, where the curve is flat anyway.
  let lowest = 0.18 * exp2(tone.x - 4.0);
  let x = log2(max(c, vec3f(lowest)) / 0.18);
  let xs = x + spread * (x - vec3f((x.r + x.g + x.b) / 3.0));
  return vec3f(tone_curve_stops(xs.r, tone, h), tone_curve_stops(xs.g, tone, h), tone_curve_stops(xs.b, tone, h));
}

// `HALATION_GREEN` in `tonality_color::params`: the share of the halo the green layer sees.
const HALATION_GREEN = 0.15;

// Halation (`Film.halation`): the red layer's exposure around this place (`halo`, blurred over the base's
// reflection), back into the red layer and a little of the green at `share` of it, as light before the grain.
// Normalised so a flat field is left as it was, as a print's colour correction would take out the cast a uniform
// reflection gives: what is left is the glow beside bright things.
fn film_halation(c: vec3f, halo: f32, share: f32) -> vec3f {
  let into = share * vec3f(1.0, HALATION_GREEN, 0.0);
  return (c + into * halo) / (1.0 + into);
}
