// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The way back from video/hlg.wgsl's codes, to look at what was recorded: 10-bit narrow-range BT.2020 Y′CbCr →
// HLG R′G′B′, the signal a screen that shows HLG takes.

// A 10-bit narrow-range luma code → Y′: 0 at black (64), 1 at the nominal peak (940), beyond them in the margins.
fn luma_of_10(code: f32) -> f32 {
  return (code - 64.0) / 876.0;
}

// A 10-bit narrow-range chroma code → Cb or Cr, -0.5 to 0.5 around 512.
fn chroma_of_10(code: f32) -> f32 {
  return (code - 512.0) / 896.0;
}

// Non-constant-luminance BT.2020 Y′CbCr → R′G′B′: video/hlg.wgsl's `ycbcr_2020` undone.
fn rgb_2020(ycc: vec3f) -> vec3f {
  let r = ycc.x + 1.4746 * ycc.z;
  let b = ycc.x + 1.8814 * ycc.y;
  let g = (ycc.x - 0.2627 * r - 0.0593 * b) / 0.6780;
  return vec3f(r, g, b);
}
