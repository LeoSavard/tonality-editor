// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// HLG (ITU-R BT.2100) and BT.2020 Y′CbCr in 10 bits, narrow range: the signal an iPhone records and plays.

// BT.2100's HLG OETF: scene-linear E in [0, 1] → signal E′ in [0, 1].
fn hlg_oetf(e: f32) -> f32 {
  let a = 0.17883277;
  let b = 0.28466892;
  let c = 0.55991073;
  let x = clamp(e, 0.0, 1.0);
  if (x <= 1.0 / 12.0) {
    return sqrt(3.0 * x);
  }
  return a * log(12.0 * x - b) + c;
}

fn hlg_oetf3(e: vec3f) -> vec3f {
  return vec3f(hlg_oetf(e.r), hlg_oetf(e.g), hlg_oetf(e.b));
}

// Non-constant-luminance Y′CbCr from BT.2020 R′G′B′ (BT.2020 Table 4): Y′ in [0, 1], Cb and Cr in [-0.5, 0.5].
fn ycbcr_2020(rgb: vec3f) -> vec3f {
  let y = 0.2627 * rgb.r + 0.6780 * rgb.g + 0.0593 * rgb.b;
  return vec3f(y, (rgb.b - y) / 1.8814, (rgb.r - y) / 1.4746);
}

// A developed pixel (camera RGB, white balance undone) → HLG Y′CbCr, through `to_output`
// (`OutputParams::to_output`: camera RGB → scene-linear BT.2020, HLG's scale folded in).
fn hlg_ycc(cam: vec3f, to_output: mat3x3f) -> vec3f {
  return ycbcr_2020(hlg_oetf3(max(to_output * cam, vec3f(0.0))));
}

// 10-bit narrow-range code values (BT.2100 Table 9): Y′ 64 to 940, Cb and Cr 64 to 960 around 512.
fn narrow_10_luma(y: f32) -> u32 {
  return u32(clamp(round(64.0 + 876.0 * y), 64.0, 940.0));
}

fn narrow_10_chroma(c: f32) -> u32 {
  return u32(clamp(round(512.0 + 896.0 * c), 64.0, 960.0));
}
