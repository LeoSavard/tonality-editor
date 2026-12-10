// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
// Capture now, develop later (docs/research/OPEN-GATE.md, "Capture now, develop later"): a linear sensel ↔ a 10-bit
// code, through a square root, so that the code's step grows with the shot noise and stays under it from black to
// white (12 bits in 10). `range` is the codes for 0 and for `full_scale`: video range for the HEVC encoder.

fn mosaic_code(v: u32, full_scale: f32, range: vec2f) -> u32 {
  let x = sqrt(min(f32(v) / full_scale, 1.0));
  return u32(round(range.x + x * (range.y - range.x)));
}

fn mosaic_value(code: u32, full_scale: f32, range: vec2f) -> f32 {
  let x = clamp((f32(code) - range.x) / (range.y - range.x), 0.0, 1.0);
  return full_scale * x * x;
}
