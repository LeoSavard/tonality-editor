// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The capture module off the phone (tonality-nle's docs/CAPTURE.md, "On the server"): a take's mosaic developed on a Linux
//! machine's GPU, through the WGSL the phone runs. `take` reads a take folder, `gpu` runs the recorder's kernels on
//! wgpu, `develop` is the develop itself (full size, or half with no demosaic), `ffmpeg` decodes the mosaic and
//! encodes the picture, as a separate program (docs/VIDEO.md, "ffmpeg in the image"), and `movie` puts the three together for a whole take.
//! `grey` makes the grey map at full size and the colour beside it, with their corrections. `analysis` gives a take's
//! frames as numbers, and `synth` draws a take for the tests. `prores` develops a ProRes RAW movie the same way, its
//! frames from the decoder program (`tonality-prores-raw`, not in this repository: docs/VIDEO.md, "ProRes RAW"). The command-line tool is
//! `tonality-capture` (`src/main.rs`); the worker's module `video` calls this library (docs/VIDEO.md, step 4).

pub mod analysis;
pub mod develop;
pub mod ffmpeg;
pub mod gpu;
pub mod grey;
pub mod movie;
pub mod prores;
pub mod synth;
pub mod take;
