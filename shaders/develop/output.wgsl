// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: common/jmh.wgsl
// Output transform: working space to display primaries, then the display's own ceiling.

// A detector saturates: past the brightest value a display can show there is nothing left to say, and the
// shoulder that used to roll off the top tenth never reached white at all — a neutral blown pixel came out
// at 252 of 255, and a channel had to reach 1.2 to encode as 255. Clipping per channel also bleaches a
// bright colour toward white the way film and sensors do, as one channel reaches the ceiling before the next.
// `ceiling` is the display's white: 1, or an HDR screen's brightest over SDR white (`DevelopParams::pipeline` w).
fn soft_clip1(x: f32, ceiling: f32) -> f32 {
  return clamp(x, 0.0, ceiling);
}

fn display_fits(d: vec3f, ceiling: f32) -> bool {
  return all(d >= vec3f(-1e-4)) && all(d <= vec3f(ceiling + 1e-4));
}

fn display_at(jmh: vec3f, work_to_disp: mat3x3f) -> vec3f {
  return work_to_disp * jmh_to_rec2020(jmh);
}

// `Tone::gamut_map`: colour beyond the display met at constant lightness and hue. Colourfulness M is compressed
// toward the display's edge in J, M, h — identity below `1 − 0.25 × amount` of the way, a tanh knee above — where
// clipping each channel would turn a saturated light's hue. A colour lighter than white at any colourfulness goes to
// its grey. `tonality_color::jmh::gamut_map` is the reference (the same search: 6 doublings, 14 halvings).
fn gamut_map_jmh(c: vec3f, work_to_disp: mat3x3f, amount: f32, ceiling: f32) -> vec3f {
  let jmh = rec2020_to_jmh(c);
  if (jmh.y <= 1e-4) { return work_to_disp * c; }
  let grey = display_at(vec3f(jmh.x, 0.0, jmh.z), work_to_disp);
  if (!display_fits(grey, ceiling)) { return grey; }
  var hi = max(jmh.y * 2.0, 1.0);
  for (var i = 0; i < 6; i++) {
    if (!display_fits(display_at(vec3f(jmh.x, hi, jmh.z), work_to_disp), ceiling)) { break; }
    hi = hi * 2.0;
  }
  var lo = 0.0;
  for (var i = 0; i < 14; i++) {
    let mid = 0.5 * (lo + hi);
    if (display_fits(display_at(vec3f(jmh.x, mid, jmh.z), work_to_disp), ceiling)) { lo = mid; } else { hi = mid; }
  }
  let edge = max(lo, 1e-6);
  let r = jmh.y / edge;
  let k = 1.0 - 0.25 * min(amount, 1.0);
  var r2 = r;
  // The argument capped: tanh is 1 to float precision at 10, and some implementations overflow past ~44 (NaN).
  if (r > k) { r2 = k + (1.0 - k) * tanh(min((r - k) / (1.0 - k), 10.0)); }
  return display_at(vec3f(jmh.x, r2 * edge, jmh.z), work_to_disp);
}

// `h`: the display's headroom over SDR white, 1 (or 0) for an SDR one.
fn output_transform(c: vec3f, work_to_disp: mat3x3f, display_referred: bool, gamut: f32, h: f32) -> vec3f {
  // SDR with its ceiling a literal, so it compiles as it always has (`tone_curve_stops`).
  if (h <= 1.0) { return output_to(c, work_to_disp, display_referred, gamut, 1.0); }
  return output_to(c, work_to_disp, display_referred, gamut, h);
}

fn output_to(c: vec3f, work_to_disp: mat3x3f, display_referred: bool, gamut: f32, ceiling: f32) -> vec3f {
  var d = work_to_disp * c;
  // A developed file's values were chosen for this range by whatever wrote it; rolling off its top tenth
  // would dim every highlight the file already placed.
  if (display_referred) { return clamp(d, vec3f(0.0), vec3f(ceiling)); }
  if (gamut > 0.0) { d = gamut_map_jmh(c, work_to_disp, gamut, ceiling); }
  return vec3f(soft_clip1(d.r, ceiling), soft_clip1(d.g, ceiling), soft_clip1(d.b, ceiling));
}
