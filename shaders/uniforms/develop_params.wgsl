// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_color::params::DevelopParams` by #[derive(Uniform)].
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
  // Where the curves act and how far bright colours go to white (`Tone::per_channel`, `Tone::to_white`), 0…1;
  // both 0 for a developed file, whose tones are its own.
  tone_mix: vec2f,
  // Per band: hue shift (radians), chroma gain − 1, lightness shift, unused.
  mixer: array<vec4f, 8>,
  // Black and white: x 1 when on, y the side of `Packed::mono_lut`'s cube, z 1 to output the film's exposure
  // for the map pass (black and white's adjacency map; colour film's halation), w unused.
  mono: vec4f,
  // Grain (`Grain::uniform`): standard deviation in stops (0 none), size as a share of the long edge, the
  // share a staining developer's stain hides at the white point (black and white only), 1 for a grain per
  // dye layer (module `film`).
  grain: vec4f,
  // Colour grading (`ColorGrading::uniform`): per wheel — shadows, midtones, highlights, global — the OKLab a
  // and b to add and the lightness shift.
  grade: array<vec4f, 4>,
  // Colour grading: x 1 on, y the shadows/highlights crossover in OKLab lightness, z the overlap exponent.
  grade_split: vec4f,
  // Texture and Clarity (`Presence::uniform`): Texture's change in contrast, −1…1, and Clarity's gain on its
  // band; z 0 when develop reads no local-contrast map, 1 when it does with Clarity as before process version 14
  // (or the light controls keep detail), 2 with Clarity as from 14; w Dehaze, −1…1 (0: no haze map is read).
  local: vec4f,
  // The light controls (`light_uniform`): Highlights' and Shadows' slope changes, Contrast as a slope less
  // one, and in w how much of a pixel's fine contrast they leave alone, 0…1 (0: each pixel on its own
  // luminance). x, y and z all zero is the identity.
  light: vec4f,
  // A film negative inverted (`Negative::uniform`): the film base's camera RGB, and 1/γ; all zero for a positive.
  negative: vec4f,
  // Black and white's developer (`crate::developer`): adjacency, its reach as a share of the long edge,
  // development's contrast factor, compensation. `[0, reach, 1, 0]`, the standard developer at normal
  // development, does nothing. In colour all zero but the reach, which carries halation's (`HALATION_MM`)
  // when it is on: the map's blur reads it either way.
  developer: vec4f,
  // A stock's curve (`crate::stock::Curve`), from a RAW: 1 on, the toe in stops from grey, its width, the
  // shoulder's strength.
  stock: vec4f,
  // The stock's shoulder in stops from grey, its width, unused ×2.
  shoulder: vec4f,
  // Film rendering (module `film`): amount 0…1 (0 is the neutral rendering), interlayer spread in log
  // exposure, halation's share of the red layer's exposure (0 none), unused.
  film: vec4f,
  // Colour film, spectrally (`crate::slide`): the amount 0…1 (0 off), the side of `Packed::slide_exposure`'s
  // cube, the side of the profile's response table, unused.
  slide: vec4f,
  // Where a layer response of 1 lands in the response table, per layer, and a decade of log H, as fractions
  // of its domain (`slide::SlideProfile`).
  slide_log_h: vec4f,
  // Blacks and Whites as a *developed file's* (`display_tone`): what comes out of a stock's chain is a rendered
  // picture, as a scanned slide is, so they and the curve grade it rather than reaching it through the neutral
  // rendering it replaced. All zero without a stock.
  //
  // The knee is held at 1 — no shoulder. It exists to recover headroom when a developed file's exposure is
  // raised; here Exposure has already moved the film along its own characteristic curve, whose shoulder is
  // the sheet's, and a second one would be counted twice. Highlights, Shadows and Contrast need nothing here:
  // they act on the scene's light before the film is exposed.
  slide_tone: vec4f,
  // An alternative process (`process::uniform`; module `film`): x 1 cyanotype, 2 tintype, 0 none; y the
  // cyanotype's peak density, z its luminance absorbance per unit density. `process_dark`: the cyanotype's
  // absorbance per channel per unit density, or the tintype's black japan; w their luminance.
  // `process_light`: the paper or the silver, w its luminance. All zero in colour.
  process: vec4f,
  process_dark: vec4f,
  process_light: vec4f,
  // The rendering pipeline's switches (docs/research/rendering-pipeline.md): x the gamut mapping's amount
  // (`Tone::gamut_map`, 0…1; 0 clips each channel, a developed file always); y 1 when the mixer acts in J, M, h on
  // the scene's light before the tone curve (`Mixer::scene`, a RAW only); z Vibrance, −1…1; w the display's
  // headroom over SDR white (`Provided::headroom`), 0 for SDR: the shoulder reaches it and the output is clamped
  // to it, not to 1 (`develop/tone.wgsl`). At 0 or 1 every photo renders to the bit as SDR.
  pipeline: vec4f,
  // A RAW's channels changed places on its photosites (`Channels::site_uniform`): red's, green's, blue's and
  // alpha's rows over the working colour, each with a constant; then x 1 when on. All zero otherwise.
  sites: array<vec4f, 5>,
}
