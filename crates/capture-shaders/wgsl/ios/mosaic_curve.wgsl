// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
// Capture now, develop later (docs/research/OPEN-GATE.md, "The mosaic, recorded"): a linear sensel ↔ a 10-bit code,
// 12 bits in 10, through the square root of (sensel − zero). With black − zero = r / a for the sensor's noise
// (variance r + a × (sensel − black)), it is the noise's generalised Anscombe transform: every code is the same
// fraction of the noise from black to white, so neither the 10-bit rounding nor the codec's loss falls more on the
// shadows than on the highlights ("12 bits in 10: the curve"). `range` is the codes for `zero` and for `full_scale`:
// video range for the HEVC encoder. A take written before the zero existed has it at 0.

fn mosaic_code(v: u32, zero: f32, full_scale: f32, range: vec2f) -> u32 {
  let x = sqrt(clamp((f32(v) - zero) / (full_scale - zero), 0.0, 1.0));
  return u32(round(range.x + x * (range.y - range.x)));
}

fn mosaic_value(code: u32, zero: f32, full_scale: f32, range: vec2f) -> f32 {
  let x = clamp((f32(code) - range.x) / (range.y - range.x), 0.0, 1.0);
  return zero + (full_scale - zero) * x * x;
}
