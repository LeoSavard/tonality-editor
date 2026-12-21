// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Masks from the models (module `masks`; `tonality-ml`): computed once per photo and cached beside its proxies, never
//! written next to the original (DESIGN.md §15). They are made from the proxy developed at default settings
//! — a normal-looking photo, which is what the models were trained on — so they don't depend on the edit and
//! never need recomputing when a slider moves.
//!
//! A mask is in the proxy's frame: oriented, before lens correction, the same frame as the focus mask, so the
//! editor and the export align it the way they already align that.
//!
//! `GET /v1/assets/{key}/masks`         `{ available, names, faces, airlight }`, computing them on first use
//! `GET /v1/assets/{key}/masks/{name}`  one mask as an 8-bit greyscale PNG
//!
//! The core's `masks.rs` asks `model_mask` for a layer naming one of these, and for a colour range kept within
//! one; without the module those layers are never rendered (`tonality_color::needs`).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

use crate::ml::{Face, PARTS, Picture};
use crate::{DEFAULT_EDGE, Worker, cache_generation, export, unique_tmp};

/// Bump when the models, or how masks are made from them, change: every cached mask is then made again.
/// 7: the masks a photo has (`present`) and the models that made each (`made_by`) kept beside them. 8: BiRefNet lite
/// in f32, ViTMatte only when asked ("Refine edges"), and BiRefNet HR sent the picture at 2048 (2026-12-04).
pub const MASK_REVISION: u32 = 8;

/// The masks an edit can name, in the order the editor lists them.
pub const NAMES: [&str; 8] = [
    "subject",
    "skin",
    "face-skin",
    "body-skin",
    "hair",
    "clothes",
    "depth",
    "sky",
];

/// A mask worth offering: at least this share of the photo at least half selected. Under it the model found
/// nothing there — no hair in a landscape — and its button would only add an empty layer (the owner,
/// 2026-12-01: the masks proposed "terms that are not relevant to an image").
const PRESENT: f32 = 0.002;

/// The share of a grey PNG's pixels at least half selected.
fn coverage(png_bytes: &[u8]) -> Result<f32> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("mask too large")?];
    let info = reader.next_frame(&mut buf)?;
    let px = &buf[..info.buffer_size()];
    Ok(px.iter().filter(|v| **v >= 128).count() as f32 / px.len().max(1) as f32)
}

/// The size the models look at: past BiRefNet lite's 1024² input nothing more is seen, and the subject mask keeps
/// that resolution. Where BiRefNet HR may make the subject, 2048 for both, the size it reads: sent 1024 it would
/// see an enlarged picture and add nothing (the owner, 2026-12-04). The other models shrink it themselves.
fn edges(hr: bool) -> (u32, u32) {
    if hr { (2048, 2048) } else { (1024, 1024) }
}
/// Refining reads BiRefNet lite's 1024² mask, so it is given the picture at that size.
const REFINE_EDGE: u32 = 1024;
/// The parts come from a 256² model, so 512 already holds all they know.
const PARTS_EDGE: u32 = 512;
/// Depth comes from a 518² model, and a layer on it is a smooth band of distance.
const DEPTH_EDGE: u32 = 518;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MaskSet {
    pub available: bool,
    pub names: Vec<String>,
    pub faces: Vec<Face>,
    /// The light haze tends to: the farthest part of the photo's colour, camera RGB as the proxy holds it.
    /// What haze by distance adds toward or takes away (`tonality_color::depth`).
    #[serde(default)]
    pub airlight: Option<[f32; 3]>,
    /// The models that made each mask, as the editor credits them (`ml::Ml::credits`).
    #[serde(default, rename = "madeBy")]
    pub made_by: std::collections::BTreeMap<String, String>,
    /// The subject's edge has been refined by ViTMatte ("Refine edges"): the subject mask is that one now, and the
    /// editor asks for it under another address than the first (masks are cached by address).
    #[serde(default)]
    pub refined: bool,
    /// "Refine edges" can be offered: the add-on `matte-vitmatte` is installed, the subject isn't refined yet, and
    /// BiRefNet HR, whose edge needs no refining, didn't make it.
    #[serde(default)]
    pub refinable: bool,
}

/// The sky mask's long edge: its edges come from the photo (`tonality_engine::sky`), so it is kept as fine as
/// the subject's.
const SKY_EDGE: u32 = 1024;

/// The sky (`tonality_engine::sky`): found in the depth map — the far plane, from the top edge, not the subject,
/// light — and drawn by the proxy, box-averaged to `SKY_EDGE`. Empty when there is none.
fn sky(
    proxy: &tonality_engine::RgbaF32,
    depth: &[u8],
    dw: u32,
    dh: u32,
    subject: (&[u8], u32, u32),
    wb: [f32; 3],
) -> (u32, u32, Vec<u8>) {
    let k = proxy.width.max(proxy.height).div_ceil(SKY_EDGE).max(1);
    let (w, h) = (proxy.width / k, proxy.height / k);
    let photo = tonality_engine::RgbaF32 {
        width: w,
        height: h,
        data: (0..w * h)
            .flat_map(|i| {
                let (bx, by) = (i % w * k, i / w * k);
                let mut s = [0f32; 3];
                for y in by..by + k {
                    for x in bx..bx + k {
                        let p = ((y * proxy.width + x) * 4) as usize;
                        for (c, v) in s.iter_mut().enumerate() {
                            *v += proxy.data[p + c].max(0.0);
                        }
                    }
                }
                let n = (k * k) as f32;
                [s[0] / n, s[1] / n, s[2] / n, 1.0]
            })
            .collect(),
    };
    // At the depth map's size: the photo's log luminance and the subject.
    let at = |x: u32, y: u32, sw: u32, sh: u32| {
        (
            ((x as f64 + 0.5) / dw as f64 * sw as f64) as u32,
            ((y as f64 + 0.5) / dh as f64 * sh as f64) as u32,
        )
    };
    // White-balanced, so a grey sky is grey and foliage green.
    let rgb: Vec<[f32; 3]> = (0..dw * dh)
        .map(|i| {
            let (x, y) = at(i % dw, i / dw, w, h);
            let p = ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
            [0, 1, 2].map(|c| photo.data[p + c] * wb[c])
        })
        .collect();
    let (sd, sw, sh) = subject;
    let subject: Vec<u8> = (0..dw * dh)
        .map(|i| {
            let (x, y) = at(i % dw, i / dw, sw, sh);
            sd[(y.min(sh - 1) * sw + x.min(sw - 1)) as usize]
        })
        .collect();
    let mask =
        match tonality_engine::sky::coarse(depth, dw as usize, dh as usize, &rgb, Some(&subject)) {
            Some(c) => tonality_engine::sky::refine(&photo, &c, dw as usize, dh as usize),
            None => vec![0; (w * h) as usize],
        };
    (w, h, mask)
}

/// The share of the photo, farthest first, whose colour is the airlight.
const AIRLIGHT_SHARE: f64 = 0.03;

/// The nearness the farthest `share` of `depth` lies at or under: the level a sort of the map would put at that
/// rank, counted over the map's 256 levels instead, with nothing copied or sorted.
fn farthest_cut(depth: &[u8], share: f64) -> u8 {
    let mut levels = [0usize; 256];
    for &d in depth {
        levels[d as usize] += 1;
    }
    let rank = (depth.len().saturating_sub(1) as f64 * share) as usize;
    let mut seen = 0;
    for (level, n) in levels.iter().enumerate() {
        seen += n;
        if seen > rank {
            return level as u8;
        }
    }
    255
}

/// The mean camera RGB of the proxy over the farthest `AIRLIGHT_SHARE` of the depth map (both in the same
/// frame, at their own sizes).
fn airlight(proxy: &tonality_engine::RgbaF32, depth: &[u8], dw: u32, dh: u32) -> [f32; 3] {
    let cut = farthest_cut(depth, AIRLIGHT_SHARE);
    let (mut sum, mut n) = ([0f64; 3], 0u64);
    for y in 0..dh {
        for x in 0..dw {
            if depth[(y * dw + x) as usize] > cut {
                continue;
            }
            let px = ((x as f64 + 0.5) / dw as f64 * proxy.width as f64) as u32;
            let py = ((y as f64 + 0.5) / dh as f64 * proxy.height as f64) as u32;
            let i =
                ((py.min(proxy.height - 1) * proxy.width + px.min(proxy.width - 1)) * 4) as usize;
            for (c, s) in sum.iter_mut().enumerate() {
                *s += proxy.data[i + c] as f64;
            }
            n += 1;
        }
    }
    sum.map(|v| (v / n.max(1) as f64) as f32)
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let tmp = unique_tmp(path);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn grey_png(width: u32, height: u32, data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut info = png::Info::with_size(width, height);
    info.color_type = png::ColorType::Grayscale;
    info.bit_depth = png::BitDepth::Eight;
    png::Encoder::with_info(&mut out, info)?
        .write_header()?
        .write_image_data(data)?;
    Ok(out)
}

impl Worker {
    /// `file` is a mask name with `.png`, `depth.json` or `faces.json` (written last: the set is done).
    /// Keyed by the photo, the revision and the add-ons that ran the models: masks made before an add-on was built
    /// (or after it was removed) are made again with the models there now.
    fn mask_path(&self, key: &str, file: &str) -> PathBuf {
        let add_ons = self
            .ml
            .as_ref()
            .map(|m| m.add_ons().join("+"))
            .filter(|a| !a.is_empty())
            .map_or_else(String::new, |a| format!("-{a}"));
        self.cache.join("masks").join(format!(
            "{key}-{}-m{MASK_REVISION}{add_ons}-{file}",
            cache_generation()
        ))
    }

    fn masks_done(&self, key: &str) -> bool {
        self.mask_path(key, "faces.json").is_file()
    }

    /// Every mask of this photo and its faces, computed on first use. Unavailable (not an error) without the
    /// models or a GPU.
    pub async fn masks(self: &Arc<Self>, key: &str) -> Result<MaskSet> {
        self.masks_with(key, false).await
    }

    /// As [`Worker::masks`]; with `refine_too`, the subject's edge refined in the same go, where the person chose
    /// both at once (Settings) and the add-on is there.
    pub async fn masks_with(self: &Arc<Self>, key: &str, refine_too: bool) -> Result<MaskSet> {
        let (Some(ml), Some(kit)) = (self.ml.clone(), self.gpu.clone()) else {
            return Ok(MaskSet::default());
        };
        let can_refine = ml.can_refine();
        if !self.masks_done(key) {
            // The proxy first: it takes this photo's decode turn itself, so it can't be held around it.
            let (w, h, bytes) = self.proxy(key, DEFAULT_EDGE, true).await?;
            // One computation per photo at a time, under a lock of its own: under the decode turn, every proxy
            // the editor asks for while the models run (seconds; minutes on a new install while they tune)
            // waited for them.
            let turn = self.decode_guard(&format!("masks:{key}")).await;
            if !self.masks_done(key) {
                let info = self.cached_meta(key).await?.info;
                let mut paths: Vec<(&'static str, PathBuf)> = NAMES
                    .iter()
                    .map(|n| (*n, self.mask_path(key, &format!("{n}.png"))))
                    .collect();
                paths.push(("depth.json", self.mask_path(key, "depth.json")));
                paths.push(("models.json", self.mask_path(key, "models.json")));
                paths.push(("subject.json", self.mask_path(key, "subject.json")));
                paths.push(("faces.json", self.mask_path(key, "faces.json")));
                let path = self
                    .paths
                    .lock()
                    .unwrap()
                    .get(key)
                    .cloned()
                    .unwrap_or_default();
                // The turn goes with the computation: a request given up on (the first run on a new install
                // takes minutes) drops its future, and the next must not start the same masks beside it.
                tokio::task::spawn_blocking(move || -> Result<()> {
                    let _turn = turn;
                    let started = std::time::Instant::now();
                    let (input_edge, subject_edge) = edges(ml.has_subject_hr());
                    let picture = default_rendering(&kit, &info, w, h, &bytes, input_edge)?;
                    let mut subject = ml.subject(&picture, subject_edge)?;
                    // Both steps at once: BiRefNet lite's subject refined, not BiRefNet HR's.
                    if refine_too
                        && ml.can_refine()
                        && subject.made_by.as_deref().is_none_or(|by| by == "birefnet")
                    {
                        subject = if input_edge == REFINE_EDGE {
                            ml.refine(&picture, REFINE_EDGE)?
                        } else {
                            let lite = default_rendering(&kit, &info, w, h, &bytes, REFINE_EDGE)?;
                            ml.refine(&lite, REFINE_EDGE)?
                        };
                    }
                    let parts = ml.parts(&picture, PARTS_EDGE)?;
                    let depth = ml.depth(&picture, DEPTH_EDGE)?;
                    let air = airlight(
                        &tonality_engine::RgbaF32::from_f16_bytes(w, h, &bytes),
                        &depth.data,
                        depth.width,
                        depth.height,
                    );
                    let sky = sky(
                        &tonality_engine::RgbaF32::from_f16_bytes(w, h, &bytes),
                        &depth.data,
                        depth.width,
                        depth.height,
                        (&subject.data, subject.width, subject.height),
                        {
                            let m = info.color.as_shot_mul;
                            [m[0] as f32, 1.0, m[2] as f32]
                        },
                    );
                    let faces = ml.faces(&picture)?;
                    let channel = |name: &str| {
                        let c = PARTS.iter().position(|p| *p == name).expect("a part");
                        parts
                            .data
                            .iter()
                            .skip(c)
                            .step_by(parts.channels as usize)
                            .copied()
                            .collect::<Vec<u8>>()
                    };
                    let (face, body) = (channel("face-skin"), channel("body-skin"));
                    let skin: Vec<u8> = face
                        .iter()
                        .zip(&body)
                        .map(|(a, b)| a.saturating_add(*b))
                        .collect();
                    for (name, target) in &paths {
                        let bytes = match *name {
                            "subject" => grey_png(subject.width, subject.height, &subject.data)?,
                            "skin" => grey_png(parts.width, parts.height, &skin)?,
                            "depth" => grey_png(depth.width, depth.height, &depth.data)?,
                            "sky" => grey_png(sky.0, sky.1, &sky.2)?,
                            "depth.json" => {
                                serde_json::to_vec(&serde_json::json!({ "airlight": air }))?
                            }
                            "faces.json" => serde_json::to_vec(&faces)?,
                            // Which model made the subject, by its id: whether it may be refined.
                            "subject.json" => {
                                serde_json::to_vec(&serde_json::json!({ "by": subject.made_by }))?
                            }
                            // By what the program said made each: with add-ons, the model that answers
                            // depends on the room the GPU had (`Ml::credits`).
                            "models.json" => {
                                serde_json::to_vec(&ml.credits(&subject, &parts, &depth))?
                            }
                            part => grey_png(parts.width, parts.height, &channel(part))?,
                        };
                        write_atomic(target, &bytes)?;
                    }
                    tracing::info!(
                        "masks for {} in {:.0} ms",
                        path.display(),
                        started.elapsed().as_secs_f64() * 1e3
                    );
                    Ok(())
                })
                .await??;
            }
        }
        let faces =
            serde_json::from_slice(&tokio::fs::read(self.mask_path(key, "faces.json")).await?)?;
        let airlight = self.airlight(key).await;
        let made_by = tokio::fs::read(self.mask_path(key, "models.json"))
            .await
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let by = self.subject_by(key).await;
        let refined = by.as_deref() == Some("birefnet+matte-vitmatte");
        Ok(MaskSet {
            available: true,
            names: self.present(key).await,
            faces,
            airlight,
            made_by,
            refined,
            refinable: can_refine && !refined && by.as_deref() != Some("subject-hr"),
        })
    }

    /// The id of the model that made this photo's subject mask, as `tonality-ml` named it; `None` before it says.
    async fn subject_by(&self, key: &str) -> Option<String> {
        let bytes = tokio::fs::read(self.mask_path(key, "subject.json"))
            .await
            .ok()?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        v["by"].as_str().map(str::to_string)
    }

    /// "Refine edges": the subject's edge refined by ViTMatte, in place of the first subject mask, which is kept
    /// beside it (`subject-first.png`). The other masks are unchanged. The mask set as it then is.
    pub async fn refine_subject(self: &Arc<Self>, key: &str) -> Result<MaskSet> {
        let (Some(ml), Some(kit)) = (self.ml.clone(), self.gpu.clone()) else {
            return Ok(MaskSet::default());
        };
        anyhow::ensure!(
            ml.can_refine(),
            "refining edges takes the add-on matte-vitmatte, which this server hasn't installed"
        );
        let set = self.masks(key).await?;
        if set.refined {
            return Ok(set);
        }
        let (w, h, bytes) = self.proxy(key, DEFAULT_EDGE, true).await?;
        let turn = self.decode_guard(&format!("masks:{key}")).await;
        let info = self.cached_meta(key).await?.info;
        let me = self.clone();
        let key_owned = key.to_string();
        tokio::task::spawn_blocking(move || -> Result<()> {
            let _turn = turn;
            let picture = default_rendering(&kit, &info, w, h, &bytes, REFINE_EDGE)?;
            let subject = ml.refine(&picture, REFINE_EDGE)?;
            let path = |file: &str| me.mask_path(&key_owned, file);
            if !path("subject-first.png").is_file() {
                std::fs::copy(path("subject.png"), path("subject-first.png"))?;
            }
            write_atomic(
                &path("subject.png"),
                &grey_png(subject.width, subject.height, &subject.data)?,
            )?;
            let mut credits: std::collections::BTreeMap<String, String> =
                std::fs::read(path("models.json"))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default();
            credits.insert(
                "subject".to_string(),
                crate::ml::credit(
                    subject
                        .made_by
                        .as_deref()
                        .unwrap_or("birefnet+matte-vitmatte"),
                ),
            );
            write_atomic(&path("models.json"), &serde_json::to_vec(&credits)?)?;
            write_atomic(
                &path("subject.json"),
                &serde_json::to_vec(&serde_json::json!({ "by": subject.made_by }))?,
            )?;
            Ok(())
        })
        .await??;
        self.masks(key).await
    }

    /// The masks this photo has something in (`PRESENT`), in `NAMES` order; depth always, as every photo has a
    /// distance. Kept beside the masks once worked out (`present.json`), from the masks themselves, so the ones
    /// made before it are judged the same way.
    async fn present(&self, key: &str) -> Vec<String> {
        let record = self.mask_path(key, "present.json");
        if let Some(names) = tokio::fs::read(&record)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        {
            return names;
        }
        let mut names = Vec::new();
        for name in NAMES {
            let keep = name == "depth"
                || match tokio::fs::read(self.mask_path(key, &format!("{name}.png"))).await {
                    // An unreadable mask is offered: better a button too many than one missing.
                    Ok(png) => coverage(&png).map_or(true, |c| c >= PRESENT),
                    Err(_) => false,
                };
            if keep {
                names.push(name.to_string());
            }
        }
        if let Err(e) = serde_json::to_vec(&names)
            .map_err(anyhow::Error::from)
            .and_then(|b| write_atomic(&record, &b))
        {
            tracing::warn!("keeping which masks {key} has: {e:#}");
        }
        names
    }

    pub(crate) async fn airlight(&self, key: &str) -> Option<[f32; 3]> {
        let json: serde_json::Value = serde_json::from_slice(
            &tokio::fs::read(self.mask_path(key, "depth.json"))
                .await
                .ok()?,
        )
        .ok()?;
        serde_json::from_value(json["airlight"].clone()).ok()
    }

    /// One mask's PNG, computing the photo's masks first if needed.
    pub async fn mask(self: &Arc<Self>, key: &str, name: &str) -> Result<Option<Vec<u8>>> {
        if !NAMES.contains(&name) || !self.masks(key).await?.available {
            return Ok(None);
        }
        let coarse = tokio::fs::read(self.mask_path(key, &format!("{name}.png")))
            .await
            .context("mask was not written")?;
        if !REFINED.contains(&name) {
            return Ok(Some(coarse));
        }
        // A part mask is served with its edges put where the photo's are, made once and kept beside it.
        let path = self.mask_path(key, &format!("{name}-refined.png"));
        if let Ok(bytes) = tokio::fs::read(&path).await {
            return Ok(Some(bytes));
        }
        let refined = self.refined(key, decode_grey(&coarse)?).await;
        let bytes: Vec<u8> = refined
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| (p[0] * 255.0).round() as u8)
            .collect();
        let png = grey_png(refined.width, refined.height, &bytes)?;
        write_atomic(&path, &png)?;
        Ok(Some(png))
    }
}

/// The masks from the 256² multi-class model, whose edges are refined against the photo: what `mask` serves, to
/// the browser and to every render, for these names.
const REFINED: [&str; 5] = ["hair", "skin", "face-skin", "body-skin", "clothes"];

impl Worker {
    /// `coarse` with its edges put where the photo's are (`tonality_color::mask_refine`), at the proxy's
    /// `color_range::SIZE`, the colour guide judged as shot — so a refined mask depends on the photo alone. Kept
    /// as it came when the proxy can't be had.
    async fn refined(
        self: &Arc<Self>,
        key: &str,
        coarse: tonality_engine::RgbaF32,
    ) -> tonality_engine::RgbaF32 {
        let made = async {
            let (width, height, bytes) = self
                .proxy(key, tonality_color::color_range::SIZE, true)
                .await?;
            let proxy = tonality_engine::RgbaF32::from_f16_bytes(width, height, &bytes);
            let meta = self.cached_meta(key).await?;
            let packed = crate::export::Rendering::of(&meta.info)
                .pack(&Default::default(), tonality_color::DisplaySpace::Srgb);
            let develop: tonality_color::DevelopParams =
                bytemuck::pod_read_unaligned(&packed.uniform);
            let mask: Vec<u8> = coarse
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| (p[0] * 255.0).round() as u8)
                .collect();
            let (mw, mh) = (coarse.width, coarse.height);
            let out = tokio::task::spawn_blocking(move || {
                tonality_color::mask_refine::refine(
                    &mask,
                    mw,
                    mh,
                    &proxy.data,
                    width,
                    height,
                    &develop,
                )
            })
            .await?;
            anyhow::Ok(tonality_engine::RgbaF32 {
                width,
                height,
                data: out.iter().flat_map(|&v| [v as f32 / 255.0; 4]).collect(),
            })
        };
        match made.await {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!("refining a mask for {key}: {e:#}");
                coarse
            }
        }
    }
}

pub(crate) fn decode_grey(png_bytes: &[u8]) -> Result<tonality_engine::RgbaF32> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("mask too large")?];
    let info = reader.next_frame(&mut buf)?;
    let data = buf[..info.buffer_size()]
        .iter()
        .flat_map(|&v| [v as f32 / 255.0; 4])
        .collect();
    Ok(tonality_engine::RgbaF32 {
        width: info.width,
        height: info.height,
        data,
    })
}

/// The proxy developed at default settings, as the 8-bit sRGB picture the models read.
fn default_rendering(
    kit: &export::Kit,
    info: &tonality_raw::RawInfo,
    w: u32,
    h: u32,
    proxy: &[u8],
    edge: u32,
) -> Result<Picture> {
    let img = tonality_engine::RgbaF32::from_f16_bytes(w, h, proxy).downsampled(edge);
    let source = tonality_engine::upload_rgba16(&kit.gpu, &img);
    let packed =
        export::Rendering::of(info).pack(&Default::default(), tonality_color::DisplaySpace::Srgb);
    let developed = kit.develop.render(
        &kit.gpu,
        &source,
        &packed.uniform,
        &packed.lut,
        &tonality_engine::Masks::none(),
    )?;
    let out = tonality_engine::read_rgba16(&kit.gpu, &developed)?;
    let rgb = out
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [0, 1, 2].map(|c| (export::srgb_encode(p[c]) * 255.0 + 0.5) as u8))
        .collect();
    Ok(Picture {
        width: out.width,
        height: out.height,
        rgb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mask set as the phone is answered it (`/api/device/assets/{key}/masks`, docs/DEVICES.md), kept as the
    /// server's example in `contract/server/device-masks.json` for the phone's tests (contract/README.md): a photo
    /// with every mask, on a server with the add-ons `subject-hr`, `depth-da3` and `matte-vitmatte`, where BiRefNet
    /// HR made the subject (so its edge is not offered for refining). `TONALITY_CONTRACT_WRITE=1` writes it again.
    #[test]
    fn the_contract_s_mask_set_is_the_worker_s() {
        let ml = crate::ml::Ml::with_add_ons(&["subject-hr", "depth-da3", "matte-vitmatte"]);
        let by = |made_by: &str| crate::ml::Planes {
            width: 1,
            height: 1,
            channels: 1,
            data: vec![0],
            made_by: Some(made_by.to_string()),
        };
        let subject = by("subject-hr");
        let set = MaskSet {
            available: true,
            names: NAMES.iter().map(|n| n.to_string()).collect(),
            faces: vec![Face {
                score: 0.93,
                bounds: [0.41, 0.18, 0.12, 0.16],
                landmarks: [
                    [0.44, 0.24],
                    [0.5, 0.24],
                    [0.47, 0.27],
                    [0.45, 0.3],
                    [0.49, 0.3],
                ],
            }],
            airlight: Some([0.62, 0.71, 0.83]),
            made_by: ml.credits(&subject, &by("multiclass"), &by("depth-da3")),
            refined: false,
            refinable: ml.can_refine() && subject.made_by.as_deref() != Some("subject-hr"),
        };
        let written = serde_json::to_string_pretty(&set).unwrap() + "\n";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/server/device-masks.json");
        if std::env::var("TONALITY_CONTRACT_WRITE").as_deref() == Ok("1") {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &written).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            written,
            "contract/server/device-masks.json is not what the worker answers: if the change is meant, run this test \
             with TONALITY_CONTRACT_WRITE=1"
        );
        assert!(set.names.iter().any(|n| n == "depth"));
        assert_eq!(set.made_by["subject"], "BiRefNet HR-matting");
    }

    /// A mask counts only its pixels at least half selected: an empty one (no hair in a landscape) isn't offered,
    /// one with a patch is.
    #[test]
    fn a_mask_is_offered_by_what_it_selects() {
        let empty = grey_png(100, 100, &[20; 10_000]).unwrap();
        assert_eq!(coverage(&empty).unwrap(), 0.0);
        assert!(coverage(&empty).unwrap() < PRESENT);
        let mut patch = vec![0u8; 10_000];
        patch[..500].fill(200);
        let patch = grey_png(100, 100, &patch).unwrap();
        assert!((coverage(&patch).unwrap() - 0.05).abs() < 1e-6);
        assert!(coverage(&patch).unwrap() >= PRESENT);
    }

    /// The histogram's cut is the sorted map's element at the same rank, for maps of every shape.
    #[test]
    fn the_farthest_cut_is_the_sorted_maps_rank() {
        let mut x: u32 = 0x9E37_79B9;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 24) as u8
        };
        for (len, share) in [
            (1usize, 0.03),
            (2, 0.03),
            (97, 0.03),
            (518 * 518, 0.03),
            (1000, 0.5),
            (1000, 1.0),
        ] {
            let depth: Vec<u8> = (0..len).map(|_| next()).collect();
            let mut sorted = depth.clone();
            sorted.sort_unstable();
            let expected = sorted[((len - 1) as f64 * share) as usize];
            assert_eq!(
                super::farthest_cut(&depth, share),
                expected,
                "{len} levels, share {share}"
            );
        }
        assert_eq!(super::farthest_cut(&[7; 50], 0.03), 7);
        assert_eq!(super::farthest_cut(&[], 0.03), 255);
    }
}
