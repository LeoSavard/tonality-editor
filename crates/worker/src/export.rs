// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Full-resolution render for export: decode → GPU demosaic (Bayer) or LibRaw Markesteijn (X-Trans) → develop
//! (shared WGSL) → orientation, or the edit's crop and geometry with it → optional resample → 8-bit JPEG with dither or 16-bit TIFF → ICC profile →
//! metadata copied from the RAW by ExifTool → `sc:Sidecar` in the export's XMP.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc::UnboundedSender as Sender;
use tonality_color::camera::CameraColor;
use tonality_color::lens::{LensParams, LensProfile};
use tonality_color::{DisplaySpace, EditParams, Packed, SourceKind};
use tonality_engine::{MosaicInput, RgbaF32};
use tonality_raw::RawFile;

const SRGB_ICC: &[u8] = include_bytes!("../../../assets/icc/sRGB-v4.icc");
const P3_ICC: &[u8] = include_bytes!("../../../assets/icc/DisplayP3-v4.icc");

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Jpeg,
    /// 8 bits a channel, compressed without loss, in one flat picture that may be transparent.
    Png,
    Tiff,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Jpeg => "jpg",
            Format::Png => "png",
            Format::Tiff => "tif",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderRequest {
    pub job_id: String,
    pub path: PathBuf,
    pub file_name: String,
    pub edit: EditParams,
    pub format: Format,
    pub color_space: DisplaySpace,
    pub quality: u8,
    pub long_edge: Option<u32>,
    /// Written into the export's XMP.
    pub sidecar: serde_json::Value,
    /// The asset key, for the masks made from the photo's proxy.
    #[serde(default)]
    pub key: String,
    /// The photo was never edited, and `edit` is nobody's choice: it is drawn as the editor opens it where its
    /// file asks for a crop (`Rendering::starting`). An export made without the photo ever being opened.
    #[serde(default)]
    pub unedited: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum Progress {
    #[serde(rename_all = "camelCase")]
    Stage { stage: String, overall: f32 },
    #[serde(rename_all = "camelCase")]
    Done {
        file: String,
        sha1: String,
        bytes: u64,
        width: u32,
        height: u32,
    },
    #[serde(rename_all = "camelCase")]
    Failed { message: String },
}

pub struct Kit {
    pub gpu: tonality_engine::Gpu,
    pub ingest: tonality_engine::Ingest,
    pub develop: tonality_engine::DevelopPass,
    pub detail: tonality_engine::detail::Detail,
    pub lens: tonality_engine::lens::LensPass,
    pub warp: tonality_engine::warp::WarpPass,
    pub brush: tonality_engine::brush::Brush,
    pub retouch: tonality_engine::retouch::RetouchPass,
    /// Lens blur and haze by distance (module `depth`).
    #[cfg(feature = "depth")]
    pub depth: tonality_engine::depth::DepthPass,
    /// A video frame in and out of the develop (module `video`).
    #[cfg(feature = "video")]
    pub video: tonality_engine::video::VideoPass,
    pub lensfun: std::sync::Arc<crate::lensfun::Lensfun>,
}

/// The edit's retouch spots applied to `source`, a texture `flip` away from the edit's oriented frame (0 for an
/// oriented one), as a new texture; `None` when the edit has none. First of all, before detail and the lens.
pub fn retouch(
    kit: &Kit,
    rendering: &Rendering,
    edit: &EditParams,
    source: &wgpu::Texture,
    flip: i32,
) -> Option<wgpu::Texture> {
    if edit.spots.is_empty() {
        return None;
    }
    let m = tonality_color::geometry::sensor_from_oriented(flip);
    let size = [source.width(), source.height()];
    let spots: Vec<_> = edit
        .spots
        .iter()
        .map(|s| {
            tonality_engine::retouch::PixelSpot::new(s, size, |p| {
                tonality_color::geometry::map(&m, p)
            })
        })
        .collect();
    // Red eye judges red in white-balanced light: the camera's as-shot balance, as the browser does.
    let m = rendering.color.as_shot_mul;
    let wb = [m[0] as f32, m[1] as f32, m[2] as f32];
    Some(kit.retouch.apply(&kit.gpu, source, &spots, wb))
}

pub fn detail_settings(edit: &EditParams) -> tonality_engine::detail::DetailSettings {
    let d = &edit.detail;
    tonality_engine::detail::DetailSettings {
        denoise_luminance: d.denoise_luminance as f32,
        denoise_chroma: d.denoise_chroma as f32,
        sharpen_amount: d.sharpen_amount as f32,
        sharpen_radius: d.sharpen_radius as f32,
        sharpen_iterations: d.sharpen_iterations,
        // Slot `i` is `edit.masks[i]`, as the mask textures are.
        layers: edit
            .masks
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.renders_with(&crate::PROVIDED) && (m.noise != 0.0 || m.sharpness != 0.0)
            })
            .map(|(slot, m)| tonality_engine::detail::LayerDetail {
                slot,
                noise: m.noise as f32,
                sharpness: m.sharpness as f32,
                amount: (m.amount / 100.0) as f32,
                invert: m.invert,
            })
            .collect(),
    }
}

/// How a photo's pixels are developed: the colour model, whether they are sensor light or a picture
/// something else already rendered (`SourceKind`, which picks the develop pass's tone path), and the lens
/// correction the file carries.
#[derive(Clone, Debug)]
pub struct Rendering {
    pub color: CameraColor,
    pub kind: SourceKind,
    pub lens: Option<LensProfile>,
    /// Width ÷ height before orientation: where the frame's edges are for the lens pass's zoom.
    pub sensor_aspect: f64,
    /// The orientation the texture being corrected already has, relative to the sensor: the RAW path's
    /// full-resolution texture is unoriented (0), a proxy or LibRaw's X-Trans decode is oriented.
    pub lens_flip: i32,
    /// How much the camera brightened its own picture, in stops, where the file says (`RawInfo::exposure_intent`).
    pub exposure_intent: Option<f64>,
    /// The crop the file asks an editor to start with (`RawInfo::user_crop`: where a merged panorama's picture is
    /// whole).
    pub user_crop: Option<tonality_raw::UserCrop>,
}

impl Rendering {
    /// For a texture oriented as the file says — a proxy.
    pub fn of(info: &tonality_raw::RawInfo) -> Self {
        let [w, h] = info.sensor_size();
        Self {
            color: info.color.clone(),
            kind: info.source_kind,
            lens: info.lens_profile.clone(),
            sensor_aspect: if h > 0 { w as f64 / h as f64 } else { 1.5 },
            lens_flip: info.orientation_flip,
            exposure_intent: info.exposure_intent,
            user_crop: info.user_crop,
        }
    }

    /// A picture something else rendered: no sensor data and nothing about its lens left to correct.
    pub fn developed(color: CameraColor) -> Self {
        Self {
            color,
            kind: SourceKind::Developed,
            lens: None,
            sensor_aspect: 1.5,
            lens_flip: 0,
            exposure_intent: None,
            user_crop: None,
        }
    }

    /// The edit a photo never edited opens with in the editor (`edit-session.svelte.ts`, `begin`): the defaults,
    /// with the lens correction this rendering's file (or lensfun) provides at full strength, the exposure the
    /// camera intended (Fujifilm's DR200 and DR400), to the hundredth of a stop as the editor shows it, and the
    /// crop the file asks for (a merged panorama's, to where its picture is whole).
    pub fn unedited(&self) -> EditParams {
        let mut edit = EditParams::default();
        if let Some(profile) = &self.lens {
            edit.lens = Some(tonality_color::params::Lens {
                profile: profile.id.clone(),
                ..Default::default()
            });
        }
        if let Some(ev) = self.exposure_intent.filter(|ev| *ev != 0.0) {
            edit.exposure.ev = (ev * 100.0).round() / 100.0;
        }
        edit.geometry = self.file_geometry();
        edit
    }

    /// The crop this rendering's file asks an editor to start with, as a geometry: nothing turned or straightened.
    fn file_geometry(&self) -> Option<tonality_color::geometry::Geometry> {
        let c = self.user_crop?;
        Some(tonality_color::geometry::Geometry {
            crop: tonality_color::geometry::Crop {
                left: c.left,
                top: c.top,
                right: c.right,
                bottom: c.bottom,
            },
            ..Default::default()
        })
    }

    /// For a photo never edited (`unedited`), drawn without being opened (a library's tile, an export of it):
    /// `edit` with the crop its file asks for, where it asks for one and `edit` has no geometry; `None` where
    /// there is nothing to add. The crop alone, of what `unedited` gives: a tile without the black rim of a
    /// merged panorama (the owner, 2026-12-23). The lens correction and the camera's exposure stay the editor's
    /// to show and save (DESIGN.md §15).
    pub fn starting(&self, edit: &EditParams, unedited: bool) -> Option<EditParams> {
        if !unedited || edit.geometry.is_some() {
            return None;
        }
        let geometry = self.file_geometry()?;
        Some(EditParams {
            geometry: Some(geometry),
            ..edit.clone()
        })
    }

    pub fn pack(&self, edit: &EditParams, display: DisplaySpace) -> Packed {
        self.pack_with(edit, display, crate::PROVIDED)
    }

    /// `pack`, for a film's frame on a display `headroom` times brighter than SDR white (0 or 1 for SDR). A frame
    /// holds no transparency: where the channels' tool has no fill, it is black.
    pub fn pack_for(&self, edit: &EditParams, display: DisplaySpace, headroom: f64) -> Packed {
        let with = tonality_color::params::Provided {
            headroom,
            opaque: true,
            ..crate::PROVIDED
        };
        self.pack_with(edit, display, with)
    }

    fn pack_with(
        &self,
        edit: &EditParams,
        display: DisplaySpace,
        with: tonality_color::params::Provided,
    ) -> Packed {
        let with = tonality_color::params::Provided {
            stock: crate::stocks::for_edit(edit).map(|s| (*s).clone()),
            slide: crate::stocks::slide_for_edit(edit).map(|s| s.model),
            ..with
        };
        tonality_color::params::pack_with(edit, &self.color, self.kind, display, &with)
    }

    /// The lens pass's uniforms for this edit over a texture holding the whole frame at `frame` pixels, with
    /// the output and input textures placed at `out_offset` and `in_offset` in it. `None` when there is no
    /// profile, the edit leaves lens correction off, or every strength is zero.
    pub fn lens_params(
        &self,
        edit: &EditParams,
        frame: [u32; 2],
        out_offset: [f64; 2],
        in_offset: [f64; 2],
    ) -> Option<LensParams> {
        let (profile, lens) = (self.lens.as_ref()?, edit.lens.as_ref()?);
        let e = tonality_color::lens::effective(profile, lens, self.sensor_aspect);
        (e.flags != 0).then(|| {
            tonality_color::lens::pack(
                &e,
                profile.center,
                frame,
                self.lens_flip,
                out_offset,
                in_offset,
            )
        })
    }

    /// Correct a whole-frame texture, if the edit asks for it.
    pub fn correct(&self, kit: &Kit, edit: &EditParams, source: wgpu::Texture) -> wgpu::Texture {
        let frame = [source.width(), source.height()];
        match self.lens_params(edit, frame, [0.0; 2], [0.0; 2]) {
            Some(p) => kit.lens.apply(&kit.gpu, &source, &p, frame),
            None => source,
        }
    }

    /// The edit's masks as textures covering the same frame as a source of `frame` pixels this rendering
    /// corrects. A colour range's selection (`masks`, from `Worker::mask_images`), gradients and brush strokes are
    /// placed in the photo as shown; `flip` is the orientation the
    /// source still has to have applied, which they are taken back through. The lens correction then moves them
    /// as it moves the source — without vignetting, whose gain would change a mask's values rather than where
    /// they are.
    pub fn mask_textures(
        &self,
        kit: &Kit,
        edit: &EditParams,
        masks: &[Option<RgbaF32>],
        flip: i32,
        frame: [u32; 2],
    ) -> Vec<Option<wgpu::Texture>> {
        let mut geometry = edit.clone();
        if let Some(lens) = &mut geometry.lens {
            lens.vignetting = 0.0;
        }
        let to_source = tonality_color::geometry::sensor_from_oriented(flip);
        edit.masks
            .iter()
            .take(tonality_color::params::MAX_MASKS)
            .enumerate()
            .map(|(i, layer)| {
                if !layer.renders_with(&crate::PROVIDED) {
                    return None;
                }
                // Painted masks are at the source's resolution up to 4,096 px on the long edge: a mask is
                // sampled through a linear filter, and nothing a brush or a gradient draws needs more.
                let scale = (MASK_EDGE as f64 / frame[0].max(frame[1]) as f64).min(1.0);
                let size = frame.map(|v| ((v as f64 * scale).round() as u32).max(1));
                let base = match (
                    &layer.gradient,
                    layer.mask == tonality_color::params::GRADIENT,
                ) {
                    // A gradient is drawn, in the source's orientation, from where it sits in the photo as
                    // shown.
                    (Some(g), true) => {
                        let shown = if flip & 4 != 0 {
                            [size[1], size[0]]
                        } else {
                            size
                        };
                        Some(kit.brush.gradient(
                            &kit.gpu,
                            &g.uniform(shown, size, |p| {
                                tonality_color::geometry::map(&to_source, p)
                            }),
                        ))
                    }
                    // A colour range's selection comes in the proxy's frame, oriented as the photo is shown.
                    _ => masks.get(i).cloned().flatten().map(|m| {
                        tonality_engine::upload_rgba16(
                            &kit.gpu,
                            &m.oriented(tonality_engine::inverse_flip(flip)),
                        )
                    }),
                };
                if layer.strokes.is_empty() && layer.range.is_none() && layer.edge.is_none() {
                    return Some(self.correct(kit, &geometry, base?));
                }
                // A range, strokes or an edge: painted, the range windowing the base first, the edge last.
                let strokes: Vec<_> = layer
                    .strokes
                    .iter()
                    .map(|s| {
                        tonality_engine::brush::stroke_px(s, size, |p| {
                            tonality_color::geometry::map(&to_source, p)
                        })
                    })
                    .collect();
                let painted = kit.brush.paint(
                    &kit.gpu,
                    base.as_ref(),
                    size,
                    tonality_color::params::MaskRange::uniform(layer.range.as_ref()),
                    &strokes,
                );
                let painted = match &layer.edge {
                    Some(edge) => kit.brush.edge(&kit.gpu, painted, edge),
                    None => painted,
                };
                Some(
                    match self.lens_params(&geometry, size, [0.0; 2], [0.0; 2]) {
                        Some(p) => kit.brush.correct(&kit.gpu, &painted, &p),
                        None => painted,
                    },
                )
            })
            .collect()
    }

    /// Crop, straighten, keystone and turn a developed texture holding the whole picture in the orientation
    /// `flip` leaves pending, into the output, oriented. `None` when the edit has no geometry: the caller
    /// orients as before.
    pub fn warp(
        &self,
        kit: &Kit,
        edit: &EditParams,
        developed: &wgpu::Texture,
        flip: i32,
    ) -> Option<wgpu::Texture> {
        let g = edit.geometry.as_ref().filter(|g| !g.is_identity())?;
        let picture = oriented_size([developed.width(), developed.height()], flip);
        let out = tonality_color::geometry::output_size(g, picture);
        Some(kit.warp.apply(
            &kit.gpu,
            developed,
            &tonality_color::geometry::warp_params(g, picture, flip, out, [0.0; 2], out, [0.0; 2]),
        ))
    }
}

/// Long edge brush strokes are drawn at on the worker.
const MASK_EDGE: u32 = 4096;

/// A texture's size once `flip` is applied.
pub fn oriented_size(size: [u32; 2], flip: i32) -> [u32; 2] {
    if flip & 4 != 0 {
        [size[1], size[0]]
    } else {
        size
    }
}

/// `pack`'s mask uniforms, curves, and the textures for them, ready for `DevelopPass::render`.
pub fn masks_for<'a>(
    packed: &'a Packed,
    textures: &'a [Option<wgpu::Texture>],
    frame: [f32; 4],
    look: Option<&'a crate::luts::Loaded>,
    slide: Option<&'a crate::stocks::Ready>,
) -> tonality_engine::Masks<'a> {
    let mut params = packed.masks;
    params.frame = frame;
    tonality_engine::Masks {
        params,
        textures: textures.iter().map(Option::as_ref).collect(),
        curves: &packed.mask_curves,
        mono: &packed.mono_lut,
        local: None,
        haze: None,
        density: None,
        profile: packed.profile.as_ref(),
        defringe: packed.defringe.as_deref(),
        channels: packed.channels.as_deref(),
        look: look.map(crate::luts::Loaded::look),
        // The two go together: without the stock, `pack` left the exposures empty and the uniform off.
        slide_exposure: &packed.slide_exposure,
        slide_response: slide.map_or(&[], |s| &s.profile.response),
    }
}

/// Full-resolution linear RGB on the GPU, the orientation still to apply, and how to develop it. RAW comes
/// from LibRaw and the demosaic; a JPEG, HEIC or TIFF was developed by whatever wrote it, so it is decoded
/// straight to display-linear light, with a colour model standing for its own primaries. `tone_map`: with the tone
/// map a linear DNG carries (`EditParams::camera_tone_map`). A picture larger than a texture comes averaged down
/// (`full_source_kind`).
pub fn full_source_for(
    kit: &Kit,
    path: &Path,
    tone_map: bool,
) -> Result<(wgpu::Texture, i32, Rendering)> {
    full_source_kind(kit, path, tone_map).map(|s| (s.texture, s.flip, s.rendering))
}

/// How a photo's full-resolution source was decoded (`full_source_kind`), which says how a proxy can be made from it
/// as `Worker::proxy` decodes one (`derive_proxy` in lib.rs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceDecode {
    /// A RAW's mosaic demosaiced on the GPU: the ingest's downsample of it is the very proxy a decode makes.
    Mosaic,
    /// A linear DNG at full resolution: a proxy is its pixels binned, as `linear_dng::decode_with` bins them.
    LinearDng,
    /// A JPEG, HEIC or TIFF at full resolution: a proxy is its pixels area-averaged.
    Decoded,
    /// By LibRaw (X-Trans, or a file with no mosaic), where a proxy is decoded otherwise: none is made from it.
    LibRaw,
}

/// A photo's source, decoded (`full_source_kind`).
pub struct Source {
    /// The picture on the GPU: all of it at its own size, or with `full` the whole averaged down by a whole
    /// factor to fit a texture (its overview).
    pub texture: wgpu::Texture,
    /// The orientation still to apply.
    pub flip: i32,
    pub rendering: Rendering,
    pub decode: SourceDecode,
    /// For a picture larger than a texture (a linear DNG: a merged panorama): where its own pixels are read
    /// from, a rectangle at a time (`crate::regions`).
    pub full: Option<std::sync::Arc<crate::regions::Full>>,
}

/// `full_source_for`, how the source was decoded, and for a picture larger than one of this GPU's textures where
/// its own pixels are read from.
pub fn full_source_kind(kit: &Kit, path: &Path, tone_map: bool) -> Result<Source> {
    full_source_within(
        kit,
        path,
        tone_map,
        kit.gpu.device.limits().max_texture_dimension_2d,
    )
}

/// `full_source_kind` for textures of at most `edge` pixels a side: the GPU's own limit, or less for a test of
/// what a larger picture gets.
pub fn full_source_within(kit: &Kit, path: &Path, tone_map: bool, edge: u32) -> Result<Source> {
    // Never under the whole-frame maps' size, which are made from the overview of a picture held averaged down.
    let edge = edge.max(tonality_color::maps::MAP_LONG);
    if tonality_raw::decoded::is_supported(path) {
        let exif = tonality_raw::decoded::exif(path);
        let decoded = tonality_raw::decoded::decode(path, exif.orientation_flip, exif.space)?;
        let img = RgbaF32 {
            width: decoded.width,
            height: decoded.height,
            data: decoded.rgba,
        };
        let rendering = Rendering::developed(decoded.space.camera_color());
        return Ok(Source {
            texture: tonality_engine::upload_rgba16(&kit.gpu, &img),
            flip: decoded.pending_flip,
            rendering,
            decode: SourceDecode::Decoded,
            full: None,
        });
    }
    if tonality_raw::linear_dng::is_supported(path) {
        // A merged panorama can be several times wider than the largest texture the GPU takes: the texture is
        // then the whole averaged down, and the picture's own pixels are read from the file as they are asked for.
        let info = kit.lensfun.described(
            path,
            tonality_raw::linear_dng::info(path, &tonality_raw::decoded::exif(path))?,
        );
        let mut rendering = Rendering::of(&info);
        rendering.lens_flip = 0;
        let reader = tonality_raw::linear_dng::Reader::open(path, tone_map)?;
        let d = reader.averaged(edge)?;
        let img = RgbaF32 {
            width: d.width,
            height: d.height,
            data: d.rgba,
        };
        let [w, h] = reader.size();
        return Ok(Source {
            texture: tonality_engine::upload_rgba16(&kit.gpu, &img),
            flip: info.orientation_flip,
            rendering,
            decode: SourceDecode::LinearDng,
            full: (w.max(h) > edge)
                .then(|| std::sync::Arc::new(crate::regions::Full::new(reader, edge))),
        });
    }
    let mut raw = RawFile::open(path)?;
    let info = kit.lensfun.described(path, raw.info());
    let mut rendering = Rendering::of(&info);
    let (texture, flip, demosaiced) = full_source_with(kit, &mut raw)?;
    // `full_source` either leaves the orientation to apply (the GPU demosaic) or has applied it (LibRaw).
    rendering.lens_flip = if flip == 0 { info.orientation_flip } else { 0 };
    let decode = if demosaiced {
        SourceDecode::Mosaic
    } else {
        SourceDecode::LibRaw
    };
    Ok(Source {
        texture,
        flip,
        rendering,
        decode,
        full: None,
    })
}

/// Full-resolution camera-native linear RGB on the GPU, and the orientation still to apply.
pub fn full_source(kit: &Kit, raw: &mut RawFile) -> Result<(wgpu::Texture, i32)> {
    full_source_with(kit, raw).map(|(t, flip, _)| (t, flip))
}

/// `full_source`, and whether the mosaic was demosaiced on the GPU (rather than by LibRaw, for X-Trans and files
/// with no mosaic).
fn full_source_with(kit: &Kit, raw: &mut RawFile) -> Result<(wgpu::Texture, i32, bool)> {
    let info = raw.info();
    let mul = info.color.as_shot_mul;
    let wb = [mul[0] as f32, 1.0, mul[2] as f32];
    Ok(match raw.mosaic() {
        Ok(m) if !m.is_xtrans() => {
            let input = MosaicInput {
                width: m.width,
                height: m.height,
                data: &m.data,
                black: m.black,
                white: m.white,
                pattern: m.pattern,
                period: m.period,
                crop: m.crop,
            };
            (
                kit.ingest.demosaic(&kit.gpu, &input, wb, true)?,
                m.flip,
                true,
            )
        }
        _ => {
            // X-Trans and non-mosaic files: LibRaw on the CPU (Markesteijn 3-pass for X-Trans), orientation
            // applied. Clipping is flagged as the proxy flags it, so the two agree on what was clipped.
            let linear = raw.develop_linear(false)?;
            (
                tonality_engine::upload_rgba16(
                    &kit.gpu,
                    &RgbaF32 {
                        width: linear.width,
                        height: linear.height,
                        data: linear.rgba(),
                    },
                ),
                0,
                false,
            )
        }
    })
}

fn stage(tx: &Sender<Progress>, name: &str, overall: f32) {
    let _ = tx.send(Progress::Stage {
        stage: name.into(),
        overall,
    });
}

/// Triangular dither in [-1, 1) from a cheap integer hash, so 8-bit output has no banding.
fn tri_noise(i: u64) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    let a = (x & 0xFFFF) as f32 / 65536.0;
    let b = ((x >> 16) & 0xFFFF) as f32 / 65536.0;
    a - b
}

pub fn srgb_encode(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub fn icc_for(space: DisplaySpace) -> &'static [u8] {
    static REC2020: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    match space {
        DisplaySpace::Srgb => SRGB_ICC,
        DisplaySpace::DisplayP3 => P3_ICC,
        DisplaySpace::Rec2020 => REC2020.get_or_init(tonality_color::icc::rec2020),
    }
}

/// Display-linear RGBA → 8-bit sRGB-encoded RGB, dithered so gradients don't band.
fn to_rgb8(img: &RgbaF32) -> Vec<u8> {
    let mut rgb = vec![0u8; img.width as usize * img.height as usize * 3];
    put_rgb8(&mut rgb, 3, img.width, 0, 0, img, false);
    rgb
}

/// Whether `edit` renders a picture that is transparent somewhere: the channels' tool with no fill behind it.
pub fn transparent(edit: &EditParams) -> bool {
    edit.channels.as_ref().is_some_and(|c| c.transparent())
}

/// `img` written into `rgb`, a picture `width` pixels across in 8-bit sRGB-encoded samples, `n` of them a pixel, with
/// its corner at `(x, y)`. The dither is each pixel's own by its place in the whole picture, so a picture written in
/// parts is the picture written whole. `transparent`: `img`'s alpha is an opacity. Of three samples it is over black, as
/// a JPEG holds none; a fourth holds it, and where that is nothing so is the colour, which no one sees and which would
/// only be noise to compress.
fn put_rgb8(
    rgb: &mut [u8],
    n: usize,
    width: u32,
    x: u32,
    y: u32,
    img: &RgbaF32,
    transparent: bool,
) {
    use rayon::prelude::*;
    let (width, iw) = (width as usize, img.width as usize);
    if iw == 0 {
        return;
    }
    rgb[y as usize * width * n..]
        .par_chunks_mut(width * n)
        .zip(img.data.par_chunks(iw * 4))
        .enumerate()
        .for_each(|(row, (out, line))| {
            let first = (y as usize + row) * width + x as usize;
            for (col, p) in line.as_chunks::<4>().0.iter().enumerate() {
                let at = (x as usize + col) * n;
                let opacity = if transparent {
                    p[3].clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let mut over = opacity;
                if n == 4 {
                    out[at + 3] = (opacity * 255.0 + 0.5) as u8;
                    if out[at + 3] == 0 {
                        continue;
                    }
                    over = 1.0;
                }
                for (c, v) in p[..3].iter().enumerate() {
                    let noise = tri_noise((first + col) as u64 * 3 + c as u64);
                    out[at + c] =
                        (srgb_encode(*v) * over * 255.0 + noise + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
}

/// The same in 16-bit samples, which need no dither; `n` of them a pixel, the fourth `img`'s alpha.
fn put_rgb16(rgb: &mut [u16], n: usize, width: u32, x: u32, y: u32, img: &RgbaF32) {
    use rayon::prelude::*;
    let (width, iw) = (width as usize, img.width as usize);
    if iw == 0 {
        return;
    }
    rgb[y as usize * width * n..]
        .par_chunks_mut(width * n)
        .zip(img.data.par_chunks(iw * 4))
        .for_each(|(out, line)| {
            for (col, p) in line.as_chunks::<4>().0.iter().enumerate() {
                let at = (x as usize + col) * n;
                for c in 0..3 {
                    out[at + c] = (srgb_encode(p[c]) * 65535.0 + 0.5) as u16;
                }
                if n == 4 {
                    out[at + 3] = (p[3].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                }
            }
        });
}

/// A JPEG in memory: the export's encoder, and the server-rendered preview that stands in for the browser's
/// develop pass where there is no WebGPU.
pub fn jpeg_bytes(img: &RgbaF32, quality: u8, space: DisplaySpace) -> Result<Vec<u8>> {
    jpeg_of(&to_rgb8(img), img.width, img.height, quality, space)
}

fn jpeg_of(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    space: DisplaySpace,
) -> Result<Vec<u8>> {
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        bail!(
            "JPEG is limited to 65,535 pixels per side; export a PNG or TIFF, or set a long edge"
        );
    }
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100));
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
    enc.add_icc_profile(icc_for(space))?;
    enc.encode(
        rgb,
        width as u16,
        height as u16,
        jpeg_encoder::ColorType::Rgb,
    )?;
    Ok(out)
}

/// A PNG: `samples` 8 bits each, three a pixel or four with the opacity, its colour space said by its profile.
fn write_png(
    samples: &[u8],
    width: u32,
    height: u32,
    clear: bool,
    space: DisplaySpace,
    out: &Path,
) -> Result<()> {
    let mut info = png::Info::with_size(width, height);
    info.color_type = match clear {
        true => png::ColorType::Rgba,
        false => png::ColorType::Rgb,
    };
    info.bit_depth = png::BitDepth::Eight;
    info.icc_profile = Some(std::borrow::Cow::Borrowed(icc_for(space)));
    let file = std::io::BufWriter::new(std::fs::File::create(out)?);
    let mut enc = png::Encoder::with_info(file, info)?;
    enc.set_compression(png::Compression::Balanced);
    let mut w = enc.write_header()?;
    w.write_image_data(samples)?;
    w.finish()?;
    Ok(())
}

/// An export's picture in its file's own samples: what a whole render is turned into, and what a picture made in
/// tiles is put together in, since a large one would not fit in memory as floats beside its file.
struct Coded {
    width: u32,
    height: u32,
    samples: Samples,
    /// The picture's alpha is its opacity (`transparent`): kept in a PNG or a TIFF as a fourth sample, over black in a
    /// JPEG.
    transparent: bool,
}

enum Samples {
    /// A JPEG's.
    Rgb8(Vec<u8>),
    /// A PNG's, three a pixel, or four of a transparent picture.
    Png(Vec<u8>),
    /// A TIFF's.
    Rgb16(Vec<u16>),
}

impl Coded {
    /// A picture `width × height` for `format`, nothing put in it yet. Refused with a sentence where the format
    /// cannot hold one that size.
    fn new(format: Format, width: u32, height: u32, transparent: bool) -> Result<Self> {
        let pixels = width as usize * height as usize;
        let samples = match format {
            Format::Jpeg => {
                if width > u16::MAX as u32 || height > u16::MAX as u32 {
                    bail!(
                        "JPEG is limited to 65,535 pixels per side; export a PNG or TIFF, or set a long edge"
                    );
                }
                Samples::Rgb8(vec![0; pixels * 3])
            }
            Format::Png => Samples::Png(vec![0; pixels * if transparent { 4 } else { 3 }]),
            Format::Tiff => {
                // A classic TIFF's offsets are 32 bits: 4 GB with its directory, of 6 bytes a pixel, 8 with alpha.
                let n = pixels * if transparent { 4 } else { 3 };
                if n as u64 * 2 > u32::MAX as u64 - (1 << 20) {
                    bail!(
                        "A 16-bit TIFF holds 4 GB, about {} million pixels: this picture has {} million; set a long edge or export a PNG or JPEG",
                        if transparent { 536 } else { 715 },
                        width as u64 * height as u64 / 1_000_000
                    );
                }
                Samples::Rgb16(vec![0; n])
            }
        };
        Ok(Self {
            width,
            height,
            samples,
            transparent,
        })
    }

    fn of(format: Format, img: &RgbaF32, transparent: bool) -> Result<Self> {
        let mut coded = Self::new(format, img.width, img.height, transparent)?;
        coded.put(0, 0, img);
        Ok(coded)
    }

    /// `img` (display-linear) put with its corner at `(x, y)`.
    fn put(&mut self, x: u32, y: u32, img: &RgbaF32) {
        let n = if self.transparent { 4 } else { 3 };
        match &mut self.samples {
            Samples::Rgb8(rgb) => put_rgb8(rgb, 3, self.width, x, y, img, self.transparent),
            Samples::Png(rgb) => put_rgb8(rgb, n, self.width, x, y, img, self.transparent),
            Samples::Rgb16(rgb) => put_rgb16(rgb, n, self.width, x, y, img),
        }
    }

    fn write(&self, req: &RenderRequest, out: &Path) -> Result<()> {
        self.write_samples(req.quality, req.color_space, out)
    }

    fn write_samples(&self, quality: u8, space: DisplaySpace, out: &Path) -> Result<()> {
        match &self.samples {
            Samples::Rgb8(rgb) => {
                std::fs::write(out, jpeg_of(rgb, self.width, self.height, quality, space)?)?
            }
            Samples::Png(rgb) => {
                write_png(rgb, self.width, self.height, self.transparent, space, out)?
            }
            Samples::Rgb16(rgb) => {
                use tiff::encoder::{TiffEncoder, colortype};
                let mut t = TiffEncoder::new(std::io::BufWriter::new(std::fs::File::create(out)?))?;
                let mut image = t.new_image::<colortype::RGB16>(self.width, self.height)?;
                image
                    .encoder()
                    .write_tag(tiff::tags::Tag::IccProfile, icc_for(space))?;
                if self.transparent {
                    image.extra_samples(&[tiff::tags::ExtraSamples::UnassociatedAlpha])?;
                }
                image.write_data(rgb)?;
            }
        }
        Ok(())
    }
}

/// A picture made a part at a time and averaged down as it comes, to at most `long_edge` on its longer side: the
/// area filter `RgbaF32::downsampled` gives a whole picture, without the whole picture.
struct Averaged {
    /// For each of the picture's columns and rows, the output's it falls in and the share of each it is.
    across: Vec<Vec<(usize, f32)>>,
    down: Vec<Vec<(usize, f32)>>,
    out: RgbaF32,
}

impl Averaged {
    /// `None` where the picture is no longer than `long_edge`: there is nothing to average.
    fn new(size: [u32; 2], long_edge: u32) -> Option<Self> {
        let scale = (long_edge as f64 / size[0].max(size[1]) as f64).min(1.0);
        if scale >= 1.0 {
            return None;
        }
        let (dw, dh) = (
            ((size[0] as f64 * scale).round() as u32).max(1),
            ((size[1] as f64 * scale).round() as u32).max(1),
        );
        // `area_weights` says which source pixels each output pixel takes; turned about, where each goes.
        let turned = |src: u32, dst: u32| {
            let mut to = vec![vec![]; src as usize];
            for (d, from) in tonality_engine::area_weights(src, dst)
                .into_iter()
                .enumerate()
            {
                for (s, w) in from {
                    to[s].push((d, w));
                }
            }
            to
        };
        Some(Self {
            across: turned(size[0], dw),
            down: turned(size[1], dh),
            out: RgbaF32 {
                width: dw,
                height: dh,
                data: vec![0.0; dw as usize * dh as usize * 4],
            },
        })
    }

    fn put(&mut self, x: u32, y: u32, img: &RgbaF32) {
        let (iw, ow) = (img.width as usize, self.out.width as usize);
        for (row, line) in img.data.chunks(iw * 4).enumerate() {
            for &(dy, wy) in &self.down[y as usize + row] {
                for (col, p) in line.as_chunks::<4>().0.iter().enumerate() {
                    for &(dx, wx) in &self.across[x as usize + col] {
                        let to = (dy * ow + dx) * 4;
                        for c in 0..4 {
                            self.out.data[to + c] += p[c] * (wx * wy);
                        }
                    }
                }
            }
        }
    }
}

/// The RAW's metadata copied into the export by ExifTool. Without ExifTool installed — the single binary on a
/// desktop that never had it (docs/SERVERLESS.md) — the export goes out without it, and the log says so once;
/// an ExifTool that runs and fails is still an error.
fn copy_metadata(raw: &Path, out: &Path, width: u32, height: u32) -> Result<()> {
    copy_metadata_with("exiftool", raw, out, width, height)
}

/// `copy_metadata` by the program named `exiftool`, so a test can name one that isn't installed.
fn copy_metadata_with(
    exiftool: &str,
    raw: &Path,
    out: &Path,
    width: u32,
    height: u32,
) -> Result<()> {
    static WARNED: std::sync::Once = std::sync::Once::new();
    let status = match std::process::Command::new(exiftool)
        .args(["-q", "-q", "-overwrite_original", "-TagsFromFile"])
        .arg(raw)
        .args([
            "-all:all",
            "--PreviewImage",
            "--ThumbnailImage",
            "--JpgFromRaw",
            "--OtherImage",
            "--ICC_Profile:all",
            "-Orientation#=1",
        ])
        .arg(format!("-ExifImageWidth={width}"))
        .arg(format!("-ExifImageHeight={height}"))
        .arg(format!("-Software=Tonality {}", env!("CARGO_PKG_VERSION")))
        .arg(out)
        .status()
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            WARNED.call_once(|| {
                tracing::warn!("exiftool is not installed: exports carry no camera metadata")
            });
            return Ok(());
        }
        result => result.context("running exiftool")?,
    };
    if !status.success() {
        bail!("exiftool couldn't copy metadata ({status})");
    }
    Ok(())
}

/// The photo export's develop, on the GPU: `source`, as `full_source_for` gives it (`flip` still to apply), through
/// `edit`'s retouch, detail, lens correction, depth and develop, for an SDR screen in `display`: linear light in its
/// primaries, its white 1, still `flip` away from upright and before the edit's crop and geometry (`Rendering::warp`).
/// `masks` and `depth` as `render` takes them; `stage` hears each step as the export reports it.
#[allow(clippy::too_many_arguments)]
pub fn develop(
    kit: &Kit,
    rendering: &Rendering,
    edit: &EditParams,
    masks: &[Option<RgbaF32>],
    depth: Option<&crate::depth::DepthMap>,
    mut source: wgpu::Texture,
    flip: i32,
    display: DisplaySpace,
    stage: impl Fn(&str, f32),
) -> Result<wgpu::Texture> {
    if let Some(retouched) = retouch(kit, rendering, edit, &source, flip) {
        stage("retouch", 0.3);
        source = retouched;
    }

    // Masks cover the whole frame, here and in develop: the detail pass reads them for its layers.
    let mask_textures =
        rendering.mask_textures(kit, edit, masks, flip, [source.width(), source.height()]);
    let settings = detail_settings(edit);
    if !settings.is_noop() {
        stage("detail", 0.35);
        let noise = kit.detail.noise(&kit.gpu, &source)?;
        let frame = [0.0, 0.0, source.width() as f32, source.height() as f32];
        let layer_masks = tonality_engine::detail::DetailMasks {
            textures: mask_textures.iter().map(Option::as_ref).collect(),
            frame,
        };
        source = kit
            .detail
            .apply(&kit.gpu, source, &noise, &settings, Some(&layer_masks));
    }
    if edit.lens.is_some() {
        stage("lens", 0.42);
        source = rendering.correct(kit, edit, source);
    }
    if let Some(depth) = crate::depth::in_frame(kit, rendering, edit, depth, &source, flip) {
        stage("depth", 0.44);
        let frame = [source.width(), source.height()];
        source = crate::depth::effects(kit, edit, Some(&depth), source, frame, [0, 0]);
    }

    stage("develop", 0.45);
    let packed = rendering.pack(edit, display);
    let look = crate::luts::for_edit(edit, display)?;
    let slide = crate::stocks::slide_for_edit(edit);
    kit.develop.render(
        &kit.gpu,
        &source,
        &packed.uniform,
        &packed.lut,
        &masks_for(
            &packed,
            &mask_textures,
            [0.0; 4],
            look.as_ref(),
            slide.as_ref(),
        ),
    )
}

/// The side of the tiles a picture larger than a texture is exported in.
pub const TILE: u32 = 4096;

/// `masks` are the edit's masks made from the photo, in the order it names them (`Worker::mask_images`).
pub fn render(
    kit: &Kit,
    req: &RenderRequest,
    masks: &[Option<RgbaF32>],
    depth: Option<&crate::depth::DepthMap>,
    outbox: &Path,
    tx: &Sender<Progress>,
) -> Result<Progress> {
    let edge = kit.gpu.device.limits().max_texture_dimension_2d;
    render_within(kit, req, masks, depth, outbox, tx, edge, TILE)
}

/// `render` for textures of at most `edge` pixels a side, a larger picture made in tiles of `tile`: the GPU's own
/// limit and `TILE`, or less for a test of what a larger picture gets.
#[allow(clippy::too_many_arguments)]
pub fn render_within(
    kit: &Kit,
    req: &RenderRequest,
    masks: &[Option<RgbaF32>],
    depth: Option<&crate::depth::DepthMap>,
    outbox: &Path,
    tx: &Sender<Progress>,
    edge: u32,
    tile: u32,
) -> Result<Progress> {
    stage(tx, "decode", 0.02);
    stage(tx, "demosaic", 0.15);
    let source = full_source_within(kit, &req.path, req.edit.camera_tone_map(), edge)?;
    // A photo never edited is exported as the editor opens it, where its file asks for a crop.
    let started = source
        .rendering
        .starting(&req.edit, req.unedited)
        .map(|edit| RenderRequest {
            edit,
            ..req.clone()
        });
    let req = started.as_ref().unwrap_or(req);
    let coded = match &source.full {
        Some(full) => in_tiles(kit, req, masks, depth, &source, full, tile, tx)?,
        None => whole(kit, req, masks, depth, source, tx)?,
    };

    stage(tx, "encode", 0.7);
    let dir = outbox.join(&req.job_id);
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(&req.file_name);
    let tmp = dir.join(format!(".{}.tmp.{}", req.file_name, req.format.extension()));
    coded.write(req, &tmp)?;

    stage(tx, "metadata", 0.88);
    copy_metadata(&req.path, &tmp, coded.width, coded.height)?;
    tonality_xmp::embed_in_image(&tmp, &req.sidecar)?;
    std::fs::rename(&tmp, &out)?;
    let sha1 = tonality_xmp::sha1_file(&out)?;
    let bytes = std::fs::metadata(&out)?.len();
    Ok(Progress::Done {
        file: req.file_name.clone(),
        sha1,
        bytes,
        width: coded.width,
        height: coded.height,
    })
}

/// A picture that fits a texture: developed whole on the GPU, read back, averaged down where a long edge asks.
fn whole(
    kit: &Kit,
    req: &RenderRequest,
    masks: &[Option<RgbaF32>],
    depth: Option<&crate::depth::DepthMap>,
    source: Source,
    tx: &Sender<Progress>,
) -> Result<Coded> {
    let (flip, rendering) = (source.flip, source.rendering);
    let developed = develop(
        kit,
        &rendering,
        &req.edit,
        masks,
        depth,
        source.texture,
        flip,
        req.color_space,
        |name, overall| stage(tx, name, overall),
    )?;
    let mut img = match rendering.warp(kit, &req.edit, &developed, flip) {
        Some(warped) => {
            stage(tx, "geometry", 0.55);
            drop(developed);
            tonality_engine::read_rgba16(&kit.gpu, &warped)?
        }
        None => {
            let img = tonality_engine::read_rgba16(&kit.gpu, &developed)?;
            drop(developed);
            img.oriented(flip)
        }
    };
    if let Some(edge) = req.long_edge {
        stage(tx, "resample", 0.6);
        img = img.downsampled(edge);
    }
    Coded::of(req.format, &img, transparent(&req.edit))
}

/// A picture larger than a texture: each tile of the output developed from the part of the file it reads
/// (`crate::regions`), and put straight into the file's own samples, or into the smaller picture a long edge
/// asks for. Neither the source nor the developed picture is ever whole on the GPU, or whole in memory as floats.
#[allow(clippy::too_many_arguments)]
fn in_tiles(
    kit: &Kit,
    req: &RenderRequest,
    masks: &[Option<RgbaF32>],
    depth: Option<&crate::depth::DepthMap>,
    source: &Source,
    full: &std::sync::Arc<crate::regions::Full>,
    tile: u32,
    tx: &Sender<Progress>,
) -> Result<Coded> {
    let overview = std::sync::Arc::new(source.texture.clone());
    let regions = crate::regions::Regions::new(
        kit,
        crate::regions::Photo {
            source: &overview,
            full: Some(full),
            flip: source.flip,
            noise: full.noise(kit)?,
            rendering: &source.rendering,
        },
        &req.edit,
        masks,
        depth,
        req.color_space,
    )?;
    let [width, height] = regions.output_size();
    let mut averaged = req
        .long_edge
        .and_then(|edge| Averaged::new([width, height], edge));
    let clear = transparent(&req.edit);
    // Before any tile is developed: a size the format cannot hold is said now.
    let mut coded = match &averaged {
        Some(a) => Coded::new(req.format, a.out.width, a.out.height, clear)?,
        None => Coded::new(req.format, width, height, clear)?,
    };
    let tile = tile.max(16);
    let tiles = width.div_ceil(tile) as usize * height.div_ceil(tile) as usize;
    let mut done = 0;
    for y in (0..height).step_by(tile as usize) {
        for x in (0..width).step_by(tile as usize) {
            if tx.is_closed() {
                bail!("the export was given up");
            }
            let part = regions.output(x, y, tile.min(width - x), tile.min(height - y))?;
            match &mut averaged {
                Some(a) => a.put(x, y, &part),
                None => coded.put(x, y, &part),
            }
            done += 1;
            stage(tx, "develop", 0.2 + 0.45 * done as f32 / tiles as f32);
        }
    }
    if let Some(a) = averaged {
        stage(tx, "resample", 0.66);
        coded.put(0, 0, &a.out);
    }
    Ok(coded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, seed: u32) -> RgbaF32 {
        RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h * 4)
                .map(|i| {
                    ((i.wrapping_mul(2_654_435_761).wrapping_add(seed) >> 8) % 1000) as f32 / 900.0
                })
                .collect(),
        }
    }

    fn part(img: &RgbaF32, x: u32, y: u32, w: u32, h: u32) -> RgbaF32 {
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let at = ((row * img.width + x) * 4) as usize;
            data.extend_from_slice(&img.data[at..at + (w * 4) as usize]);
        }
        RgbaF32 {
            width: w,
            height: h,
            data,
        }
    }

    /// A transparent picture: a TIFF keeps the opacity as a fourth sample, unassociated, which a reader finds said; a
    /// JPEG has the picture over black.
    #[test]
    fn a_tiff_keeps_transparency_and_a_jpeg_is_over_black() {
        let img = RgbaF32 {
            width: 3,
            height: 1,
            data: [
                [1.0, 0.5, 0.0, 1.0],
                [1.0, 1.0, 1.0, 0.5],
                [1.0, 1.0, 1.0, 0.0],
            ]
            .concat(),
        };
        let Samples::Rgb8(jpeg) = Coded::of(Format::Jpeg, &img, true).unwrap().samples else {
            panic!("a JPEG's samples are 8 bits");
        };
        assert!(
            jpeg[0] >= 254 && jpeg[3].abs_diff(128) <= 1 && jpeg[6] <= 1,
            "{jpeg:?}"
        );

        let coded = Coded::of(Format::Tiff, &img, true).unwrap();
        let Samples::Rgb16(tiff) = &coded.samples else {
            panic!("a TIFF's samples are 16 bits");
        };
        assert_eq!((tiff[3], tiff[7], tiff[11]), (65535, 32768, 0));
        assert_eq!(tiff[8], 65535, "the colour under it stays");
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("clear.tif");
        coded.write_samples(90, DisplaySpace::Srgb, &out).unwrap();
        let mut d = tiff::decoder::Decoder::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(d.colortype().unwrap(), tiff::ColorType::RGBA(16));
        assert_eq!(
            d.get_tag_u16_vec(tiff::tags::Tag::ExtraSamples).unwrap(),
            [2],
            "unassociated alpha"
        );
    }

    /// A PNG keeps a transparent picture's opacity as a fourth sample, and no colour where there is nothing to see; an
    /// opaque one has three. Read back, with its profile.
    #[test]
    fn a_png_is_flat_and_keeps_transparency() {
        let img = RgbaF32 {
            width: 3,
            height: 1,
            data: [
                [1.0, 0.5, 0.0, 1.0],
                [1.0, 1.0, 1.0, 0.5],
                [1.0, 1.0, 1.0, 0.0],
            ]
            .concat(),
        };
        let dir = tempfile::tempdir().unwrap();
        let read = |clear: bool, space: DisplaySpace| {
            let out = dir.path().join(format!("{clear}.png"));
            let coded = Coded::of(Format::Png, &img, clear).unwrap();
            coded.write_samples(90, space, &out).unwrap();
            let file = std::io::BufReader::new(std::fs::File::open(&out).unwrap());
            let mut r = png::Decoder::new(file).read_info().unwrap();
            let mut px = vec![0; r.output_buffer_size().unwrap()];
            let frame = r.next_frame(&mut px).unwrap();
            assert_eq!(frame.bit_depth, png::BitDepth::Eight);
            assert_eq!(r.info().icc_profile.as_deref(), Some(icc_for(space)));
            (frame.color_type, px)
        };
        let (kind, px) = read(true, DisplaySpace::DisplayP3);
        assert_eq!(kind, png::ColorType::Rgba);
        assert_eq!((px[3], px[7], px[11]), (255, 128, 0));
        assert!(
            px[4] >= 254,
            "the colour is whole under half an opacity: {px:?}"
        );
        assert_eq!(px[8..], [0; 4], "nothing to see, nothing kept");
        let (kind, px) = read(false, DisplaySpace::Srgb);
        assert_eq!((kind, px.len()), (png::ColorType::Rgb, 9));
        assert!(px[6] >= 254, "an opaque edit's alpha says nothing");
    }

    /// A picture put into its file's samples in parts is the picture put whole, sample for sample: the JPEG's
    /// dither is each pixel's by its place in the picture, not in the part.
    #[test]
    fn samples_put_in_parts_are_the_picture_put_whole() {
        let img = picture(53, 37, 7);
        for format in [Format::Jpeg, Format::Png, Format::Tiff] {
            let whole = Coded::of(format, &img, false).unwrap();
            let mut parts = Coded::new(format, 53, 37, false).unwrap();
            for (x, y, w, h) in [
                (0, 0, 20, 16),
                (20, 0, 33, 16),
                (0, 16, 53, 1),
                (0, 17, 7, 20),
                (7, 17, 46, 20),
            ] {
                parts.put(x, y, &part(&img, x, y, w, h));
            }
            match (&whole.samples, &parts.samples) {
                (Samples::Rgb8(a), Samples::Rgb8(b)) => assert!(a == b, "8 bits"),
                (Samples::Png(a), Samples::Png(b)) => assert!(a == b, "a PNG's 8 bits"),
                (Samples::Rgb16(a), Samples::Rgb16(b)) => assert!(a == b, "16 bits"),
                _ => panic!("two formats"),
            }
        }
        assert_eq!(
            to_rgb8(&img),
            match Coded::of(Format::Jpeg, &img, false).unwrap().samples {
                Samples::Rgb8(rgb) => rgb,
                Samples::Png(_) | Samples::Rgb16(_) => unreachable!(),
            }
        );
        // What a format cannot hold is said before anything is made.
        assert!(Coded::new(Format::Jpeg, 65_536, 4, false).is_err());
    }

    /// A picture averaged down as its parts come is the picture averaged down whole (`RgbaF32::downsampled`), to
    /// the rounding of sums taken in another order; one no longer than the edge asked for is left alone.
    #[test]
    fn a_picture_averaged_down_in_parts_is_the_picture_averaged_down_whole() {
        let img = picture(301, 187, 3);
        let whole = img.downsampled(120);
        let mut parts = Averaged::new([301, 187], 120).unwrap();
        assert_eq!(
            (parts.out.width, parts.out.height),
            (whole.width, whole.height)
        );
        for (x, y, w, h) in [(0, 0, 150, 90), (150, 0, 151, 90), (0, 90, 301, 97)] {
            parts.put(x, y, &part(&img, x, y, w, h));
        }
        let worst = parts
            .out
            .data
            .iter()
            .zip(&whole.data)
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        assert!(worst < 1e-5, "{worst} apart at most");
        assert!(Averaged::new([301, 187], 301).is_none());
        assert!(Averaged::new([301, 187], 4000).is_none());
    }

    /// Without ExifTool installed the export goes out without the camera's metadata, rather than failing: every
    /// export from the single binary failed on a desktop that never had it (9c13fc1; docs/REGRESSIONS.md). One that
    /// runs and fails is still an error.
    #[test]
    fn an_exiftool_not_installed_is_no_failed_export() {
        let dir = tempfile::tempdir().unwrap();
        let (raw, out) = (dir.path().join("a.dng"), dir.path().join("a.jpg"));
        std::fs::write(&raw, b"raw").unwrap();
        std::fs::write(&out, b"jpeg").unwrap();
        copy_metadata_with("tonality-no-such-exiftool", &raw, &out, 4, 3).unwrap();
        assert!(copy_metadata_with("false", &raw, &out, 4, 3).is_err());
    }
}
