// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_capture_shaders::Btp2Params` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.

struct Btp2Params {
  // Size of the mosaic written: the frame's, less the crop.
  out_size: vec2u,
  // The first sensel read, so that the mosaic starts on red as Tonalité's ingest expects.
  origin: vec2u,
}
