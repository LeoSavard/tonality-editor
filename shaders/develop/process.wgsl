// SPDX-License-Identifier: Apache-2.0
// Copyright Tonalité contributors
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! requires: common/color.wgsl
// Alternative processes (DESIGN.md §7, "Alternative processes"; module `film`; `tonality_color::process`), black
// and white only.

// The picture's luminance as the process's own tones. `process`: x 1 cyanotype, 2 tintype; z the cyanotype's
// luminance absorbance per unit density. A cyanotype is Prussian blue, by density, on its paper: `dark.rgb` its
// absorbance per channel per unit density, `light.rgb` the paper. A tintype is silver (`light.rgb`) mixed with
// its black japan (`dark.rgb`). `dark.w` and `light.w` are the two ends' luminances.
fn process_tones(c: vec3f, process: vec4f, dark: vec4f, light: vec4f) -> vec3f {
  let y = clamp(dot(c, LUMA_2020), 0.0, 1.0);
  if (process.x < 1.5) {
    let wanted = mix(dark.w, light.w, y);
    let d = -log2(max(wanted, 1e-6) / light.w) / (process.z * 3.3219280949);
    return light.rgb * exp2(-d * dark.rgb * 3.3219280949);
  }
  return mix(dark.rgb, light.rgb, y);
}
