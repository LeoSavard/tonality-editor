// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Generated from `tonality_engine::video::VideoParams` by #[derive(Uniform)].
// Do not edit: change the Rust struct, then run `npm run uniforms` in web/.

struct VideoParams {
  // The footage's primaries → Rec. 2020: BT.709's for SDR, Apple Wide Gamut's for Apple Log 2, else the identity.
  to_work: mat3x3f,
  // The footage's transfer: 1 SDR (BT.1886), 2 HLG, 3 PQ, 4 Apple Log (`tonality_video::transfer::code`).
  transfer: u32,
  _pad0: u32,
  _pad1: u32,
  _pad2: u32,
}
