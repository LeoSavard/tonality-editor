// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! The capture module off the phone (docs/CAPTURE.md, "On the server"): a take's mosaic developed on a Linux
//! machine's GPU, through the WGSL the phone runs. `take` reads a take folder, `gpu` runs the recorder's kernels on
//! wgpu, `develop` is the develop itself (full size, or half with no demosaic), `ffmpeg` decodes the mosaic and
//! encodes the picture, as a separate program (CLAUDE.md), and `movie` puts the three together for a whole take.
//! `grey` makes the grey map at full size and the colour beside it, with their corrections. `analysis` gives a take's
//! frames as numbers, and `synth` draws a take for the tests. The command-line tool is
//! `nle-develop` (`src/main.rs`); `nle`'s feature `capture` will call this library.

pub mod analysis;
pub mod develop;
pub mod ffmpeg;
pub mod gpu;
pub mod grey;
pub mod movie;
pub mod synth;
pub mod take;
