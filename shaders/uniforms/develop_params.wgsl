// SPDX-License-Identifier: Apache-2.0
// Generated from `sidecar_color::params::DevelopParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `npm run uniforms` in web/.

struct DevelopParams {
  // Camera-space white balance multipliers, green = 1.
  wb_mul: vec3f,
  // 2^EV.
  exposure: f32,
  // Camera RGB → linear Rec.2020, recomputed on every white balance change. A `mat3x3f` is three columns,
  // each padded to 16 bytes.
  cam_to_work: mat3x3f,
  // Linear Rec.2020 → the display's primaries (sRGB or Display P3).
  work_to_disp: mat3x3f,
  // A RAW: black EV, white EV, steepness, pivot. A developed file: blacks, whites, unused, knee.
  tone: vec4f,
  // 0 for a RAW, 1 for a developed file — see `SourceKind`.
  display_referred: f32,
  // Global chroma gain − 1 (OKLCh) — the mask-saturation baseline every layer's own saturation adds to.
  saturation: f32,
  _pad0: f32,
  _pad1: f32,
  // Per band: hue shift (radians), chroma gain − 1, lightness shift, unused.
  mixer: array<vec4f, 8>,
  // Black and white: x 1 when on, y the side of `Packed::mono_lut`'s cube, unused ×2.
  mono: vec4f,
  // Grain (`Grain::uniform`): standard deviation in stops (0 none), size as a share of the long edge, the
  // share a staining developer's stain hides at the white point (black and white only),
  // unused ×2.
  grain: vec4f,
  // Colour grading (`ColorGrading::uniform`): per wheel — shadows, midtones, highlights, global — the OKLab a
  // and b to add and the lightness shift.
  grade: array<vec4f, 4>,
  // Colour grading: x 1 on, y the shadows/highlights crossover in OKLab lightness, z the overlap exponent.
  grade_split: vec4f,
  // Texture and Clarity (`Presence::uniform`): the fine and middle bands' change in contrast, −1…1; z 1 when
  // either is on or the light controls keep detail, so develop reads the local-contrast map; w Dehaze, −1…1 (0: no haze map is read).
  local: vec4f,
  // The light controls (`light_uniform`): Highlights' and Shadows' slope changes, Contrast as a slope less
  // one, and in w how much of a pixel's fine contrast they leave alone, 0…1 (0: each pixel on its own
  // luminance). x, y and z all zero is the identity.
  light: vec4f,
  // A film negative inverted (`Negative::uniform`): the film base's camera RGB, and 1/γ; all zero for a positive.
  negative: vec4f,
  // Black and white's developer (`crate::developer`): adjacency, its reach as a share of the long edge,
  // development's contrast factor, compensation. All zero in colour; `[0, reach, 1, 0]`, the standard
  // developer at normal development, does nothing.
  developer: vec4f,
  // A stock's curve (`crate::stock::Curve`), from a RAW: 1 on, the toe in stops from grey, its width, the
  // shoulder's strength.
  stock: vec4f,
  // The stock's shoulder in stops from grey, its width, unused ×2.
  shoulder: vec4f,
}
