// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video` (docs/VIDEO.md): what a clip is (`media`, from Tonalité NLE), where the footage is (`library`), a
//! clip's own edit (`edit`), the light a frame holds (`transfer`), the depth maps a phone records beside a take
//! (`depth`), and ffmpeg, run as a separate program and never linked (`ffmpeg`). The api lists and edits clips with
//! it; the worker, which owns the GPU, renders them.

pub mod depth;
pub mod edit;
pub mod ffmpeg;
pub mod library;
pub mod media;
/// Module `video-editor`: videos and pictures over a timeline's storyline.
#[cfg(feature = "timeline")]
pub mod overlay;
/// Module `video-steady`: steadying.
#[cfg(feature = "steady")]
pub mod steady;
/// Module `video-editor`: two recordings of one moment found in each other by their sound.
#[cfg(feature = "timeline")]
pub mod sync;
/// Module `video-editor`: timelines.
#[cfg(feature = "timeline")]
pub mod timeline;
pub mod transfer;
#[cfg(feature = "timeline")]
pub mod transform;
