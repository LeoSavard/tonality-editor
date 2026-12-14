// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Capture now, develop later (tonality-nle's docs/research/OPEN-GATE.md, "The mosaic, recorded"): a linear sensel ↔ a 10-bit code,
// 12 bits in 10, through the square root of (sensel − zero). With black − zero = r / a for the sensor's noise
// (variance r + a × (sensel − black)), it is the noise's generalised Anscombe transform: every code is the same
// fraction of the noise from black to white, so neither the 10-bit rounding nor the codec's loss falls more on the
// shadows than on the highlights ("12 bits in 10: the curve"). `range` is the codes for `zero` and for `full_scale`:
// video range for the HEVC encoder. A take written before the zero existed has it at 0.

// The code before it is rounded: the colour-difference packing subtracts its greens from it first.
fn mosaic_code_f(v: u32, zero: f32, full_scale: f32, range: vec2f) -> f32 {
  let x = sqrt(clamp((f32(v) - zero) / (full_scale - zero), 0.0, 1.0));
  return range.x + x * (range.y - range.x);
}

fn mosaic_code(v: u32, zero: f32, full_scale: f32, range: vec2f) -> u32 {
  return u32(round(mosaic_code_f(v, zero, full_scale, range)));
}

// A code back to its sensel; a red or blue rebuilt from its greens comes as a fraction.
fn mosaic_value_f(code: f32, zero: f32, full_scale: f32, range: vec2f) -> f32 {
  let x = clamp((code - range.x) / (range.y - range.x), 0.0, 1.0);
  return zero + (full_scale - zero) * x * x;
}

fn mosaic_value(code: u32, zero: f32, full_scale: f32, range: vec2f) -> f32 {
  return mosaic_value_f(f32(code), zero, full_scale, range);
}

// The colour-difference packing (mosaic_pack.wgsl): a difference `d` between two codes of the luma plane → its
// offset from the chroma plane's middle, and back. Kept as it is up to `knee` either way; beyond, squeezed in
// proportion, so that the largest difference there can be, the luma range's `span`, reaches `half`, the chroma
// range's half-width. Only in strongly saturated light does a difference pass the knee.
fn mosaic_squeeze(d: f32, knee: f32, span: f32, half: f32) -> f32 {
  let a = abs(d);
  if (a <= knee) { return d; }
  return sign(d) * (knee + (a - knee) * (half - knee) / (span - knee));
}

fn mosaic_unsqueeze(s: f32, knee: f32, span: f32, half: f32) -> f32 {
  let a = abs(s);
  if (a <= knee) { return s; }
  return sign(s) * (knee + (a - knee) * (span - knee) / (half - knee));
}
