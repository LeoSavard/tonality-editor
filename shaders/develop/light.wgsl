// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! requires: common/color.wgsl
// Module 2b — the light controls (DESIGN.md §7, "Light, per pixel"; `tonality_color::params::light_stops` mirrors
// it): Highlights,
// Shadows and Contrast as functions of each pixel's luminance alone, in stops from middle grey, the same for a
// RAW and a developed file. A pixel is light times colour: its luminance Y and its ratios R/Y, G/Y, B/Y. The
// controls choose a new Y and keep the ratios, as dimming or brightening real light does. (Keeping how colourful
// a colour looks instead — OKLab a and b — was the other side of the owner's A/B of 2026-11-09; it read as
// floating and digital, and is gone.)
//
// Highlights and Shadows each set the slope — the contrast, in stops per stop — of the tones past a ramp: Highlights
// −100 takes it to a quarter above 1½ stops over grey, which darkens the bright tones and brings what lay past white
// into view; Shadows +100 does the same below 1½ stops under grey, lifting the deep shadows while black stays
// black. The slope changes smoothly across the ramp and never reaches zero, so tones never turn over, a slider does
// more the further it goes, and grey (u = 0), which both ramps and Contrast leave alone, stays where it is.
//
// Highlights down, by region (DESIGN.md §7, "Light, by region"): a scene is light falling on surfaces, and
// what a pixel's luminance holds is the product of the two — the illumination, which varies slowly and across
// edges, times the surface's reflectance, which is the texture. Toning each pixel on its own luminance treats
// both alike, so a bright region brought down would lose its texture's contrast along with its level. So
// Highlights, as it goes below zero, reads its ramp less and less from the pixel and more from its
// surroundings: with `detail` the pixel's log luminance less its edge-preserving base (the clarity band's
// self-guided filter, `develop/local.wgsl`), the ramp is taken at u − w·detail, w rising in a line from 0 at
// Highlights 0 to 1 at −100. At w = 1 that is the darkroom's burn, or less light on that part of the scene:
// the level moves and the texture's contrast is the scene's. The base follows strong edges (the guided
// filter), so nothing spills across them. Shadows, Contrast and Highlights above zero stay per pixel.

/// Where Highlights' and Shadows' ramps begin, in stops from grey, and how wide they are.
const LIGHT_RAMP_FROM = 0.5;
const LIGHT_RAMP_WIDTH = 1.0;

/// The stops a slope change of 1 adds `t` stops past a ramp's start: the integral of the smoothstep that carries
/// the slope from its old value to its new one, then the full change beyond.
fn light_ramp(t: f32) -> f32 {
  let x = clamp(t / LIGHT_RAMP_WIDTH, 0.0, 1.0);
  return LIGHT_RAMP_WIDTH * x * x * x * (1.0 - 0.5 * x) + max(t - LIGHT_RAMP_WIDTH, 0.0);
}

/// `light`: x Highlights' and y Shadows' slope changes past their ramps (−0.75…0.75; positive Shadows lifts), z
/// Contrast as a slope in stops per stop less one, w how far Highlights reads the pixel's surroundings instead
/// of the pixel (0…1; `light_uniform` sets it from Highlights). x, y and z all zero is the identity. `detail`
/// is the pixel's log₂ luminance less its base's, 0 where there is no map.
fn light_apply(c: vec3f, light: vec4f, detail: f32) -> vec3f {
  if (light.x == 0.0 && light.y == 0.0 && light.z == 0.0) { return c; }
  let y = dot(c, LUMA_2020);
  if (y <= 1e-10) { return c; }
  let u = log2(y / 0.18);
  let b = u - light.w * detail;
  let v = (1.0 + light.z) * (u + light.x * light_ramp(b - LIGHT_RAMP_FROM) + light.y * light_ramp(-u - LIGHT_RAMP_FROM));
  return c * exp2(v - u);
}
