// SPDX-License-Identifier: Apache-2.0
//! The masks a render needs made from the photo before it starts: a colour-range layer's selection. Brush
//! strokes and gradients are drawn on the GPU as the render goes (`Rendering::mask_textures`).
use crate::Worker;
use anyhow::Result;
use std::sync::Arc;

impl Worker {
    /// The masks `edit` names that are made from the photo, in its order: `None` for a layer that is drawn
    /// instead, or that this version doesn't render, which then weighs nothing. Each is the mask's value in
    /// every channel, in the proxy's frame, ready for `Rendering::mask_textures`.
    pub async fn mask_images(
        self: &Arc<Self>,
        key: &str,
        edit: &sidecar_color::EditParams,
    ) -> Vec<Option<sidecar_engine::RgbaF32>> {
        let mut out = Vec::new();
        for m in edit.masks.iter().take(sidecar_color::params::MAX_MASKS) {
            if m.mask == sidecar_color::color_range::COLOR && m.renders() {
                out.push(
                    self.color_selection(key, edit, m)
                        .await
                        .unwrap_or_else(|e| {
                            tracing::warn!("colour range for {key}: {e:#}");
                            None
                        }),
                );
            } else {
                out.push(None);
            }
        }
        out
    }

    /// A colour-range layer's mask (`sidecar_color::color_range::select`): the proxy at the selection's size,
    /// judged through the edit's own white balance and camera matrix.
    async fn color_selection(
        self: &Arc<Self>,
        key: &str,
        edit: &sidecar_color::EditParams,
        layer: &sidecar_color::params::MaskAdjustment,
    ) -> Result<Option<sidecar_engine::RgbaF32>> {
        use sidecar_color::color_range::{SIZE, select};
        let range = layer.color.clone().unwrap_or_default();
        let (width, height, bytes) = self.proxy(key, SIZE).await?;
        let proxy = sidecar_engine::RgbaF32::from_f16_bytes(width, height, &bytes);
        let meta = self.cached_meta(key).await?;
        let packed =
            crate::export::Rendering::of(&meta.info).pack(edit, sidecar_color::DisplaySpace::Srgb);
        let develop: sidecar_color::DevelopParams = bytemuck::pod_read_unaligned(&packed.uniform);
        let sel = select(&range, &develop, &proxy.data, width, height, None);
        Ok(Some(sidecar_engine::RgbaF32 {
            width,
            height,
            data: sel.iter().flat_map(|&v| [v as f32 / 255.0; 4]).collect(),
        }))
    }
}
