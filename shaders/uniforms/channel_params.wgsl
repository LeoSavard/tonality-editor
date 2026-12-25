// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_color::channels::ChannelParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `npm run uniforms` in web/.

struct ChannelParams {
  // The picture's display-linear primaries → linear sRGB, and back: a swap gives one picture on every screen.
  to_srgb: mat3x3f,
  from_srgb: mat3x3f,
  // Red's, green's, blue's and alpha's: how much of red, green and blue each takes, and a constant.
  rows: array<vec4f, 4>,
  // The colour behind, sRGB-encoded; w 1, or 0 for no fill, which leaves the picture's alpha.
  background: vec4f,
  // x: 1 to change the channels here, 0 where the photosites' already were; y: the most a channel holds (the
  // display's headroom over SDR white, 1 for SDR); z, w unused.
  flags: vec4f,
}
