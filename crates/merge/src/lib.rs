// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Multi-frame work (docs/research/multi-frame-and-denoise.md): aligning frames first; HDR merge, panoramas,
//! HDRIs and focus stacks build on it, and each writes its result as a linear DNG. A burst of one exposure is
//! merged on the mosaic (`burst`), and a panorama as Tonalité for iPhone packages it is read by `package`; two of
//! its frames that hold no corner are matched by their places, edges among them (`places`). A package is merged one of
//! three ways (`ways`): as the phone merges it (`stitch`), the same larger, or by this crate's own solve (`pano`,
//! with the editor's means in `own`).

pub mod align;
pub mod blend;
pub mod burst;
pub mod focus;
pub mod handheld;
pub mod hdr;
pub mod hdri;
pub mod linalg;
#[cfg(feature = "editor")]
pub mod own;
pub mod package;
pub mod pano;
pub mod places;
pub mod stitch;
pub mod ways;
