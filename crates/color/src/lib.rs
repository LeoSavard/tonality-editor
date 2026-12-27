// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Colour maths shared by the worker and the browser (via wasm32). Everything the develop shaders need that
//! is cheaper to compute once per edit than once per pixel lives here.

pub mod auto;
pub mod camera;
pub mod cct;
pub mod channels;
pub mod color_range;
pub mod dcp;
pub mod depth;
pub mod developer;
pub mod dng;
pub mod geometry;
pub mod icc;
pub mod ingest;
pub mod jmh;
pub mod lens;
pub mod lens_opcodes;
pub mod levels;
pub mod lut;
pub mod maps;
pub mod mask_refine;
pub mod mat;
pub mod needs;
pub mod noise;
pub mod params;
pub mod parity;
pub mod process;
pub mod ranges;
pub mod slide;
pub mod spectral;
mod spectral_data;
pub mod spline;
pub mod stock;
pub mod tone;
pub mod upright;

pub use params::{DevelopParams, DisplaySpace, EditParams, Packed, SourceKind, pack};

#[cfg(test)]
mod uniforms {
    use tonality_uniform::Requirement as R;

    /// `shaders/uniforms/` holds this crate's uniform structs as WGSL, generated from them, and naga lays
    /// each one out as Rust does. `npm run uniforms` in `web/` rewrites the files after a change.
    #[test]
    fn uniforms() {
        tonality_uniform::check::uniforms(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders"),
            &[
                R::of::<crate::params::DevelopParams>(),
                R::of::<crate::params::MaskLayer>(),
                R::of::<crate::params::MaskParams>(),
                R::of::<crate::params::ProfileParams>(),
                R::of::<crate::params::DefringeParams>(),
                R::of::<crate::lut::LookParams>(),
                R::of::<crate::channels::ChannelParams>(),
                R::of::<crate::params::EdgeParams>(),
                R::of::<crate::params::GradientParams>(),
                R::of::<crate::geometry::WarpParams>(),
                R::of::<crate::lens::LensParams>(),
                R::of::<crate::depth::DepthParams>(),
                R::of::<crate::depth::DepthRefineParams>(),
            ],
        );
    }
}
