// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Lens blur and haze by distance (module `depth`; DESIGN.md §15, "Depth effects"): passes of their own between
//! the lens pass and develop, on camera-native linear light, reading the depth mask and the airlight the `masks`
//! module made (`crate::model_masks`). The uniform is `tonality_color::depth`'s and the passes
//! `tonality_engine::depth`'s, the same the browser runs.
//!
//! Every render calls through here. Without the module there is never a map (`Worker::depth_map` is `None`), so
//! the calls hand back what they were given; an edit that blurs or hazes by distance is refused before it gets
//! here (`crate::needs`).

use std::sync::Arc;

use anyhow::Result;
use tonality_color::EditParams;

use crate::Worker;
use crate::export::{Kit, Rendering};

#[cfg(feature = "depth")]
pub use with::*;
#[cfg(not(feature = "depth"))]
pub use without::*;

/// A tile's rectangle `(x, y, w, h)` of a frame `frame` pixels big, developed by `develop` as the whole picture
/// would be: with the blur's reach of margin around it, the margin's corner on the low-resolution grid the whole
/// picture's blur uses, and the tile then kept. Straight through `develop` when nothing blurs.
pub fn with_reach(
    edit: &EditParams,
    depth: Option<&InFrame>,
    frame: [u32; 2],
    (ux, uy, uw, uh): (u32, u32, u32, u32),
    develop: impl Fn(u32, u32, u32, u32) -> Result<Vec<f32>>,
) -> Result<Vec<f32>> {
    let Some((k, reach)) = blur_reach(edit, depth, frame) else {
        return develop(ux, uy, uw, uh);
    };
    let (ex, ey) = (
        ux.saturating_sub(reach) / k * k,
        uy.saturating_sub(reach) / k * k,
    );
    let (ew, eh) = (
        (ux + uw + reach).min(frame[0]) - ex,
        (uy + uh + reach).min(frame[1]) - ey,
    );
    let wide = develop(ex, ey, ew, eh)?;
    let (mx, my) = (ux - ex, uy - ey);
    let mut data = Vec::with_capacity((uw * uh * 4) as usize);
    for y in 0..uh {
        let row = ((my + y) * ew + mx) as usize * 4;
        data.extend_from_slice(&wide[row..row + uw as usize * 4]);
    }
    Ok(data)
}

#[cfg(feature = "depth")]
mod with {
    use super::*;
    use tonality_engine::RgbaF32;

    /// A photo's depth mask and its airlight, from the cache.
    pub struct DepthMap {
        pub image: RgbaF32,
        pub airlight: [f32; 3],
    }

    /// A depth map in the frame a render's source is in, with the photo's own edges.
    pub struct InFrame<'a> {
        map: &'a DepthMap,
        texture: wgpu::Texture,
    }

    impl Worker {
        /// The depth mask and airlight when `edit` blurs or hazes by distance and this worker has them; `None`
        /// otherwise, and the depth passes don't run.
        pub async fn depth_map(self: &Arc<Self>, key: &str, edit: &EditParams) -> Option<DepthMap> {
            tonality_color::depth::pack(edit, [0.0; 3], [1, 1], [0.0; 2])?;
            let png = self.mask(key, "depth").await.unwrap_or_else(|e| {
                tracing::warn!("depth for {key}: {e:#}");
                None
            })?;
            Some(DepthMap {
                image: crate::model_masks::decode_grey(&png).ok()?,
                airlight: self.airlight(key).await?,
            })
        }
    }

    /// `map` in the frame of `photo`: taken back through the orientation `flip` still has to apply, lens-corrected
    /// as the source is (without vignetting), as a mask is, and given the photo's own edges
    /// (`DepthPass::refined`). `photo` is the whole frame in linear light, lens-corrected — never a tile, since
    /// the two are sampled across the same frame. Done before any tiling: it depends on no slider.
    pub fn in_frame<'a>(
        kit: &Kit,
        rendering: &Rendering,
        edit: &EditParams,
        map: Option<&'a DepthMap>,
        photo: &wgpu::Texture,
        flip: i32,
    ) -> Option<InFrame<'a>> {
        let map = map?;
        let mut geometry = edit.clone();
        if let Some(lens) = &mut geometry.lens {
            lens.vignetting = 0.0;
        }
        let base = tonality_engine::upload_rgba16(
            &kit.gpu,
            &map.image
                .clone()
                .oriented(tonality_engine::inverse_flip(flip)),
        );
        let texture = rendering.correct(kit, &geometry, base);
        let out = tonality_color::depth::refined_size([photo.width(), photo.height()]);
        let texture = kit
            .depth
            .refined(&kit.gpu, photo, &texture, out)
            .unwrap_or(texture);
        Some(InFrame { map, texture })
    }

    /// `source` — the whole frame, `frame` pixels, or a tile of it at `offset` — through the edit's haze and
    /// lens blur, when `depth` is here. A tile needs `DepthParams::reach` of margin around what is kept of it
    /// to come out as the whole picture would (`with_reach`).
    pub fn effects(
        kit: &Kit,
        edit: &EditParams,
        depth: Option<&InFrame>,
        source: wgpu::Texture,
        frame: [u32; 2],
        offset: [u32; 2],
    ) -> wgpu::Texture {
        let Some(d) = depth else {
            return source;
        };
        match tonality_color::depth::pack(
            edit,
            d.map.airlight,
            frame,
            [offset[0] as f32, offset[1] as f32],
        ) {
            Some(params) => kit.depth.apply(&kit.gpu, &source, &d.texture, &params),
            None => source,
        }
    }

    /// The blur's low-resolution scale and its reach in the frame's pixels, when the edit blurs.
    pub(super) fn blur_reach(
        edit: &EditParams,
        depth: Option<&InFrame>,
        frame: [u32; 2],
    ) -> Option<(u32, u32)> {
        let p = tonality_color::depth::pack(edit, depth?.map.airlight, frame, [0.0; 2])?;
        p.blurs().then(|| (p.scale(), p.reach()))
    }
}

#[cfg(not(feature = "depth"))]
mod without {
    use super::*;

    /// A photo's depth mask: there is none without the module.
    pub enum DepthMap {}

    pub struct InFrame<'a>(std::marker::PhantomData<&'a DepthMap>);

    impl Worker {
        pub async fn depth_map(self: &Arc<Self>, _: &str, _: &EditParams) -> Option<DepthMap> {
            None
        }
    }

    pub fn in_frame<'a>(
        _: &Kit,
        _: &Rendering,
        _: &EditParams,
        _: Option<&'a DepthMap>,
        _: &wgpu::Texture,
        _: i32,
    ) -> Option<InFrame<'a>> {
        None
    }

    pub fn effects(
        _: &Kit,
        _: &EditParams,
        _: Option<&InFrame>,
        source: wgpu::Texture,
        _: [u32; 2],
        _: [u32; 2],
    ) -> wgpu::Texture {
        source
    }

    pub(super) fn blur_reach(
        _: &EditParams,
        _: Option<&InFrame>,
        _: [u32; 2],
    ) -> Option<(u32, u32)> {
        None
    }
}
