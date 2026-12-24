// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The channels' tool on a RAW's photosites (DESIGN.md §7, "Channels"; `tonality_color::channels`): the camera's red,
// green and blue change places, white-balanced and exposed. `sites` (`Channels::site_uniform`) holds it as rows over
// the working colour, so it runs once haze, which is measured in the photo's own colours, is out of the way.

fn site_channels(c: vec3f, sites: array<vec4f, 5>) -> vec3f {
  let v = vec4f(c, 1.0);
  return vec3f(dot(sites[0], v), dot(sites[1], v), dot(sites[2], v));
}

// The opacity the photosites feeding alpha give: their light, encoded as a picture shows it.
fn site_alpha(c: vec3f, sites: array<vec4f, 5>) -> f32 {
  let v = clamp(dot(sites[3], vec4f(c, 1.0)), 0.0, 1.0);
  if (v <= 0.0031308) { return 12.92 * v; }
  return min(1.055 * pow(v, 1.0 / 2.4) - 0.055, 1.0);
}
