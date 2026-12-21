// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_engine::video::PlaceParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `npm run uniforms` in web/.

struct PlaceParams {
  // A frame pixel (its centre) → the picture's pixels, from its top left, as WGSL `mat3x3f` columns.
  m: mat3x3f,
  // The part of the picture kept, in its pixels: left, top, right, bottom. Black outside.
  kept: vec4f,
  // The frame's size.
  out_size: vec2u,
  // Frame pixels to one of the picture's (its fit times the transform's scale), for its edge, softened over one
  // frame pixel.
  scale: f32,
  // How much the picture covers the layers under it, 0 to 1 (the overlaying pass's; placing reads none).
  opacity: f32,
}
