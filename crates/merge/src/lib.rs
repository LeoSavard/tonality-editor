// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Multi-frame work (docs/research/multi-frame-and-denoise.md): aligning frames first; HDR merge, panoramas,
//! HDRIs and focus stacks build on it, and each writes its result as a linear DNG.

pub mod align;
pub mod blend;
pub mod focus;
pub mod hdr;
pub mod hdri;
pub mod linalg;
pub mod pano;
