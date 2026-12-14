// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::MonitorParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct MonitorParams {
  // The frame's size in 2 × 2 blocks: half the sensor's (2112 × 1512 for 4224 × 3024).
  blocks: vec2u,
  // Size of the picture written: `blocks` divided by `scale`, rounded down.
  size: vec2u,
  // Blocks on a side of each pixel of the picture.
  scale: u32,
  // 0 HLG, as the develop records it; 1 a standard-range picture (BT.709, its highlights rolled off to the
  // sensor's clip), shown in HLG at reference white.
  look: u32,
  // 0 the picture alone, 1 zebras, 2 false colour.
  overlay: u32,
  // 1 to count each pixel into the waveforms (`video/waveform.wgsl`), 0 not to.
  waves: u32,
  // Counts the frames, so that the zebras crawl.
  phase: u32,
  // The set of counters this frame adds to (four a set).
  slot: u32,
  // The sensels' black and white on their own scale (the camera's: 16 and 4095).
  black: f32,
  white: f32,
  // Clipped at or above this, 0 at black and 1 at white (the develop's clip, 0.98).
  clip: f32,
  // What `to_output` multiplies a sensel by, on top of the camera's matrix: 0.2647 times the camera's gain and
  // the develop's exposure (`RawDeveloper`), so that the waveform's luma is on the sensels' scale.
  exposure_scale: f32,
  // For the look: where the sensor's clip lands, in diffuse whites (the camera's gain and the exposure).
  clip_white: f32,
  _pad: u32,
  // As `OutputParams::to_output`: white-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's
  // scale folded in.
  to_output: mat3x3f,
}
