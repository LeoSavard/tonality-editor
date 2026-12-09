// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! requires: ingest/common.wgsl
// The arithmetic of normalize.wgsl at one pixel, so that the pass and normalize_half_tile.wgsl run it alike: hot-pixel
// suppression on Bayer sensors, a sample far above all four same-colour neighbours two pixels away replaced by
// their mean. It reads the samples through a function the including file defines:
//   fn norm(p: vec2i) -> f32   the raw sample at `p` clamped to the frame, less the black level, scaled to 1 at
//                              sensor saturation, and at least 0

fn normalized(p: vec2i, sensor: u32, clip: f32) -> f32 {
  var v = norm(p);
  if (sensor == 0u) {
    let a = norm(p + vec2i(2, 0));
    let b = norm(p - vec2i(2, 0));
    let c = norm(p + vec2i(0, 2));
    let d = norm(p - vec2i(0, 2));
    let m = max(max(a, b), max(c, d));
    if (v > 4.0 * m && v > 0.05 && v < clip) {
      v = 0.25 * (a + b + c + d);
    }
  }
  return v;
}
