// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The masks a render needs made from the photo before it starts: a colour-range layer's selection, and with the
//! `masks` module a model's mask (`model_masks.rs`). Brush strokes and gradients are drawn on the GPU as the
//! render goes (`Rendering::mask_textures`).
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
        edit: &tonality_color::EditParams,
    ) -> Vec<Option<tonality_engine::RgbaF32>> {
        let mut out = Vec::new();
        for m in edit.masks.iter().take(tonality_color::params::MAX_MASKS) {
            if m.mask == tonality_color::color_range::COLOR && m.renders_with(&crate::PROVIDED) {
                out.push(
                    self.color_selection(key, edit, m)
                        .await
                        .unwrap_or_else(|e| {
                            tracing::warn!("colour range for {key}: {e:#}");
                            None
                        }),
                );
            } else {
                out.push(self.model_mask(key, m).await);
            }
        }
        out
    }

    /// A colour-range layer's mask (`tonality_color::color_range::select`): the proxy at the selection's size, with
    /// or without the file's tone map as the edit has it (`EditParams::camera_tone_map`), as the browser selects from
    /// the proxy it shows, judged through the edit's own white balance and camera matrix.
    async fn color_selection(
        self: &Arc<Self>,
        key: &str,
        edit: &tonality_color::EditParams,
        layer: &tonality_color::params::MaskAdjustment,
    ) -> Result<Option<tonality_engine::RgbaF32>> {
        use tonality_color::color_range::{SIZE, select};
        let range = layer.color.clone().unwrap_or_default();
        let (width, height, bytes) = self.proxy(key, SIZE, edit.camera_tone_map()).await?;
        let proxy = tonality_engine::RgbaF32::from_f16_bytes(width, height, &bytes);
        let meta = self.cached_meta(key).await?;
        let packed =
            crate::export::Rendering::of(&meta.info).pack(edit, tonality_color::DisplaySpace::Srgb);
        let develop: tonality_color::DevelopParams = bytemuck::pod_read_unaligned(&packed.uniform);
        let within = match range.within.as_deref() {
            Some(name) => match self.model_mask_bytes(key, name).await {
                Some(m) => Some(m),
                // Its model mask isn't here: nothing is selected, rather than everywhere.
                None => return Ok(None),
            },
            None => None,
        };
        let sel = select(
            &range,
            &develop,
            &proxy.data,
            width,
            height,
            within.as_ref().map(|(b, w, h)| (b.as_slice(), *w, *h)),
        );
        Ok(Some(tonality_engine::RgbaF32 {
            width,
            height,
            data: sel.iter().flat_map(|&v| [v as f32 / 255.0; 4]).collect(),
        }))
    }
}

impl Worker {
    /// A layer's model mask (module `masks`), ready for `Rendering::mask_textures`; `None` without the module, or
    /// for a layer that isn't one.
    async fn model_mask(
        self: &Arc<Self>,
        key: &str,
        layer: &tonality_color::params::MaskAdjustment,
    ) -> Option<tonality_engine::RgbaF32> {
        #[cfg(feature = "masks")]
        if layer.renders_with(&crate::PROVIDED) && layer.uses_model() {
            let png = self.mask(key, &layer.mask).await.unwrap_or_else(|e| {
                tracing::warn!("mask {} for {key}: {e:#}", layer.mask);
                None
            })?;
            return crate::model_masks::decode_grey(&png).ok();
        }
        let _ = (key, layer);
        None
    }

    /// A model mask's values, 0…255, and its size: what a colour range is kept within (module `masks`).
    async fn model_mask_bytes(
        self: &Arc<Self>,
        key: &str,
        name: &str,
    ) -> Option<(Vec<u8>, u32, u32)> {
        #[cfg(feature = "masks")]
        {
            let png = self.mask(key, name).await.ok()??;
            let m = crate::model_masks::decode_grey(&png).ok()?;
            let bytes = m
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| (p[0] * 255.0).round() as u8)
                .collect();
            Some((bytes, m.width, m.height))
        }
        #[cfg(not(feature = "masks"))]
        {
            let _ = (key, name);
            None
        }
    }
}
