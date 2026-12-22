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
//!
//! With the add-on `segment-sam21`, each person has a mask of their own (`person-1`, `person-2`…, largest first;
//! `people.rs`), listed in `names` after `clothes`, and each face names its person (`faces[n].person`).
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

/// The masks an edit can name, in the order the editor lists them. A person's (`person-1`…) come after `clothes`,
/// as many as the photo has ([`is_person`]).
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

/// Whether `name` is a person's mask: `person-` and a number from 1.
pub fn is_person(name: &str) -> bool {
    name.strip_prefix("person-")
        .and_then(|n| n.parse::<usize>().ok())
        .is_some_and(|n| {
            (1..=crate::people::MOST).contains(&n) && name == crate::people::name(n - 1)
        })
}

/// Each person's mask's long edge: SAM 2.1 draws at 256² over a 1024² picture, so 1024 holds all it knows.
const PEOPLE_EDGE: u32 = 1024;

/// How the faces are prompted (`people::Prompting`): chosen by measuring (docs/research/people-masks.md).
const PROMPTING: crate::people::Prompting = crate::people::Prompting::PointAndBox;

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
                paths.push(("people.json", self.mask_path(key, "people.json")));
                paths.push(("faces.json", self.mask_path(key, "faces.json")));
                let person_path = {
                    let me = self.clone();
                    let key = key.to_string();
                    move |name: &str| me.mask_path(&key, &format!("{name}.png"))
                };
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
                    let mut faces = ml.faces(&picture)?;
                    // Each person's mask (the add-on `segment-sam21`), from the faces and the subject; nothing where
                    // the add-on isn't there, and nothing, said in the log, where the GPU has no room for it.
                    let people = if ml.can_segment() {
                        match people(&ml, &picture, &faces, &subject, &parts) {
                            Ok(people) => people,
                            Err(e) => {
                                tracing::warn!("no masks per person for {}: {e:#}", path.display());
                                None
                            }
                        }
                    } else {
                        None
                    };
                    let mut listed = Vec::new();
                    if let Some((w, h, people)) = &people {
                        for (n, person) in people.iter().enumerate() {
                            let name = crate::people::name(n);
                            write_atomic(&person_path(&name), &grey_png(*w, *h, &person.mask)?)?;
                            let face = match person.found {
                                crate::people::Found::Face(i) => {
                                    faces[i].person = Some(name.clone());
                                    Some(i)
                                }
                                crate::people::Found::Faceless => None,
                            };
                            listed.push(serde_json::json!({ "name": name, "face": face, "score": person.score }));
                        }
                    }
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
                            "people.json" => serde_json::to_vec(&listed)?,
                            // Which model made the subject, by its id: whether it may be refined.
                            "subject.json" => {
                                serde_json::to_vec(&serde_json::json!({ "by": subject.made_by }))?
                            }
                            // By what the program said made each: with add-ons, the model that answers
                            // depends on the room the GPU had (`Ml::credits`).
                            "models.json" => {
                                let mut credits = ml.credits(&subject, &parts, &depth);
                                if !listed.is_empty() {
                                    credits.insert(
                                        "person".to_string(),
                                        crate::ml::credit("segment-sam21"),
                                    );
                                }
                                serde_json::to_vec(&credits)?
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
        let people: Vec<String> = tokio::fs::read(self.mask_path(key, "people.json"))
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<serde_json::Value>>(&b).ok())
            .unwrap_or_default()
            .iter()
            .filter_map(|p| p["name"].as_str().map(str::to_string))
            .filter(|n| is_person(n))
            .collect();
        let mut names = Vec::new();
        for name in NAMES {
            if name == "depth" {
                // Each person after `clothes`, already kept only where they are large enough.
                names.extend(people.iter().cloned());
            }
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
        let known = NAMES.contains(&name) || is_person(name);
        if !known || !self.masks(key).await?.available {
            return Ok(None);
        }
        if is_person(name) && !self.masks(key).await?.names.iter().any(|n| n == name) {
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

/// Each person's mask (`people.rs`), in a frame of [`PEOPLE_EDGE`] at most, largest first: the faces prompted first,
/// then what is left of the subject where the parts model sees a person. `None` where there is no one.
#[allow(clippy::type_complexity)]
fn people(
    ml: &crate::ml::Ml,
    picture: &Picture,
    faces: &[Face],
    subject: &crate::ml::Planes,
    parts: &crate::ml::Planes,
) -> Result<Option<(u32, u32, Vec<crate::people::Person>)>> {
    use crate::people::{self, Grey, Person};
    let subject = Grey {
        width: subject.width,
        height: subject.height,
        data: subject.data.clone(),
    };
    // Hair, skin and clothes together: where the parts model sees a person.
    let channels = parts.channels as usize;
    let person_parts: Vec<usize> = ["hair", "body-skin", "face-skin", "clothes"]
        .iter()
        .map(|n| PARTS.iter().position(|p| p == n).expect("a part"))
        .collect();
    let seen = Grey {
        width: parts.width,
        height: parts.height,
        data: parts
            .data
            .as_chunks::<1>()
            .0
            .chunks(channels)
            .map(|px| {
                person_parts
                    .iter()
                    .map(|&c| px[c][0] as u32)
                    .sum::<u32>()
                    .min(255) as u8
            })
            .collect(),
    };
    let prompts = people::face_prompts(faces, &subject, PROMPTING);
    let ask = |prompts: &[people::Prompt]| -> Result<(u32, u32, Vec<Person>)> {
        let json: Vec<serde_json::Value> = prompts.iter().map(|p| p.json()).collect();
        let (planes, scores) = ml.segment(picture, &json, PEOPLE_EDGE)?;
        let n = planes.channels as usize;
        let people = prompts
            .iter()
            .enumerate()
            .map(|(c, p)| Person {
                found: p.found,
                score: scores[c],
                mask: planes.data.iter().skip(c).step_by(n).copied().collect(),
            })
            .collect();
        Ok((planes.width, planes.height, people))
    };
    // The people's frame: SAM's masks fitted within PEOPLE_EDGE, as the picture is.
    let (mut w, mut h) = fit(picture.width, picture.height, PEOPLE_EDGE);
    let mut found: Vec<Person> = Vec::new();
    if !prompts.is_empty() {
        (w, h, found) = ask(&prompts)?;
    }
    if found.len() < people::MOST {
        // What is left of the subject, in the people's frame.
        let subject_here = nearest(&subject, w, h);
        let mut taken = vec![0u8; (w * h) as usize];
        for p in &found {
            taken
                .iter_mut()
                .zip(&p.mask)
                .for_each(|(t, m)| *t = (*t).max(*m));
        }
        let mut faceless = people::faceless_prompts(&subject_here, &taken, &seen);
        faceless.truncate(people::MOST - found.len());
        if !faceless.is_empty() {
            let (fw, fh, more) = ask(&faceless)?;
            anyhow::ensure!(
                (fw, fh) == (w, h),
                "SAM's masks came at {fw} × {fh}, not {w} × {h}"
            );
            for person in more {
                if people::keeps_faceless(person.score, &person.mask, &taken) {
                    taken
                        .iter_mut()
                        .zip(&person.mask)
                        .for_each(|(t, m)| *t = (*t).max(*m));
                    found.push(person);
                }
            }
        }
    }
    if found.is_empty() {
        return Ok(None);
    }
    people::separate(&mut found);
    let found = people::by_size(found);
    Ok((!found.is_empty()).then_some((w, h, found)))
}

/// `w × h` fitted within `edge` on its long side (never enlarged), exactly as `tonality-ml` fits its masks
/// (`tonality_ml::resample::fit`).
fn fit(w: u32, h: u32, edge: u32) -> (u32, u32) {
    let scale = (edge as f32 / w.max(h) as f32).min(1.0);
    (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    )
}

/// `grey` at `w × h`, each pixel the nearest.
fn nearest(grey: &crate::people::Grey, w: u32, h: u32) -> crate::people::Grey {
    let data = (0..w * h)
        .map(|i| {
            let x = ((i % w) as u64 * grey.width as u64 / w as u64) as u32;
            let y = ((i / w) as u64 * grey.height as u64 / h as u64) as u32;
            grey.data[(y * grey.width + x) as usize]
        })
        .collect();
    crate::people::Grey {
        width: w,
        height: h,
        data,
    }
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
    /// with every mask, on a server with the add-ons `subject-hr`, `depth-da3`, `matte-vitmatte` and `segment-sam21`,
    /// where BiRefNet HR made the subject (so its edge is not offered for refining), with two people: one whose face
    /// was found, and one seen from behind. `TONALITY_CONTRACT_WRITE=1` writes it again.
    #[test]
    fn the_contract_s_mask_set_is_the_worker_s() {
        let ml = crate::ml::Ml::with_add_ons(&[
            "subject-hr",
            "depth-da3",
            "matte-vitmatte",
            "segment-sam21",
        ]);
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
            names: NAMES
                .iter()
                .flat_map(|n| match *n {
                    "depth" => vec!["person-1", "person-2", "depth"],
                    n => vec![n],
                })
                .map(str::to_string)
                .collect(),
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
                person: Some("person-1".to_string()),
            }],
            airlight: Some([0.62, 0.71, 0.83]),
            made_by: {
                let mut credits = ml.credits(&subject, &by("multiclass"), &by("depth-da3"));
                credits.insert("person".to_string(), crate::ml::credit("segment-sam21"));
                credits
            },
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
        assert!(set.names.iter().filter(|n| is_person(n)).count() == 2 && ml.can_segment());
    }

    /// A person's mask's name is `person-` and a number from 1, as `people::name` writes it, and nothing else.
    #[test]
    fn a_person_s_mask_is_told_by_its_name() {
        assert!(is_person("person-1") && is_person("person-16"));
        for not in [
            "person-0",
            "person-01",
            "person-17",
            "person-",
            "person-x",
            "person",
            "subject",
        ] {
            assert!(!is_person(not), "{not}");
        }
    }

    /// The photos with people among the release check's fixtures (dev/release/fixtures.tsv), under
    /// `TONALITY_FIXTURES` or `testdata/cache`.
    const PEOPLE_FIXTURES: [&str; 16] = [
        "library/2019/03.March/2019-03-12/IMG_1768.CR2",
        "library/2017/02.February/2017-02-01/survey_5285.NEF",
        "library/2017/08.August/2017-08-26/xtrans-blown.dng",
        "library/2018/06.June/2018-06-25/d5test_3085.RAF",
        "library/2025/08.August/2025-08-14/hilite-d5-sky-8pc.NEF",
        "library/2025/10.October/2025-10-19/hilite-d5-overcast-10pc.NEF",
        "library/2026/10.October/2026-10-27/cm_5639.NEF",
        "library/audit34/06/IMG_3058.dng",
        "library/audit34/07/IMG_3129.dng",
        "library/crawl/2026/phone/DSC_0094.JPG",
        "library/crawl/2026/phone/IMG_2917.heic",
        "library/crawl/2026/raw/_D5N3075.NEF",
        "library/crawl/2026/raw/DSC01899.ARW",
        "library/crawl/2026/raw/DSCF5152.RAF",
        "library/crawl/2026/raw/File152.cr2",
        "library/crawl/2026/raw/interop.dng",
    ];

    /// The share of `a`'s pixels (at least half selected) that `b` has too, both in one frame.
    fn shared(a: &[u8], b: &[u8]) -> f32 {
        let area = a.iter().filter(|v| **v >= 128).count().max(1);
        let both = a
            .iter()
            .zip(b)
            .filter(|(x, y)| **x >= 128 && **y >= 128)
            .count();
        both as f32 / area as f32
    }

    /// Each person has a mask of their own, on the fixtures with people (module `masks` with the add-on
    /// `segment-sam21`: `TONALITY_ML`, `TONALITY_ML_MODELS` and `TONALITY_ADD_ONS` naming it; skipped without). Judged
    /// by numbers alone: the masks are listed after `clothes`, largest first; each face found is inside its own person
    /// and no other's; two people share almost none of their pixels; a person lies at least half within the subject
    /// (BiRefNet's subject is the main one, and can leave a person behind it out). With `TONALITY_PEOPLE_DUMP`, what
    /// was made is written there for comparing models (a folder a photo: the picture the models read, its faces,
    /// subject and each prompting's masks).
    #[tokio::test]
    async fn each_person_has_a_mask_of_their_own() {
        let tmp = tempfile::tempdir().unwrap();
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(ml) = w.ml.clone().filter(|m| m.can_segment()) else {
            return eprintln!("skipping: no tonality-ml with the add-on segment-sam21");
        };
        let root = std::env::var_os("TONALITY_FIXTURES")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache")
            });
        let dump = std::env::var_os("TONALITY_PEOPLE_DUMP").map(PathBuf::from);
        let (mut photos, mut people, mut problems) = (0, 0, Vec::new());
        for rel in PEOPLE_FIXTURES {
            let path = root.join(rel);
            if !path.is_file() {
                eprintln!("skipping {rel}: not among the fixtures");
                continue;
            }
            let key = match w.ingest(path.clone()).await {
                Ok(meta) => meta.asset_key,
                Err(e) => {
                    eprintln!("skipping {rel}: {e:#}");
                    continue;
                }
            };
            let started = std::time::Instant::now();
            let set = w.masks(&key).await.unwrap();
            let took = started.elapsed();
            assert!(set.available, "{rel}");
            let persons: Vec<&String> = set.names.iter().filter(|n| is_person(n)).collect();
            let at = |name: &str| set.names.iter().position(|n| n == name);
            let decode = |png: Vec<u8>| {
                let m = decode_grey(&png).unwrap();
                let data: Vec<u8> = m
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| (p[0] * 255.0).round() as u8)
                    .collect();
                (m.width, m.height, data)
            };
            let mut masks = Vec::new();
            for (n, name) in persons.iter().enumerate() {
                assert_eq!(**name, crate::people::name(n), "{rel}: {:?}", set.names);
                assert!(
                    at(name) > at("clothes").or(at("subject")) && at(name) < at("depth"),
                    "{rel}: {:?}",
                    set.names
                );
                masks.push(decode(
                    w.mask(&key, name)
                        .await
                        .unwrap()
                        .expect("listed, so served"),
                ));
            }
            let subject = decode(w.mask(&key, "subject").await.unwrap().unwrap());
            let area = |m: &[u8]| m.iter().filter(|v| **v >= 128).count();
            let mut said = Vec::new();
            for (n, (mw, mh, m)) in masks.iter().enumerate() {
                if n > 0 {
                    assert!(area(m) <= area(&masks[n - 1].2), "{rel}: largest first");
                }
                for (o, (_, _, other)) in masks.iter().enumerate().skip(n + 1) {
                    let s = shared(m, other);
                    if s >= 0.01 {
                        problems.push(format!(
                            "{rel}: person {} and {} share {s:.3} of the first",
                            n + 1,
                            o + 1
                        ));
                    }
                }
                // The subject in this person's frame.
                let (sw, sh, sd) = &subject;
                let inside: Vec<u8> = (0..mw * mh)
                    .map(|i| sd[((i / mw * sh / mh) * sw + (i % mw) * sw / mw) as usize])
                    .collect();
                let within = shared(m, &inside);
                said.push(format!(
                    "person {}: {:.2} % of the photo, {within:.2} within the subject",
                    n + 1,
                    area(m) as f32 * 100.0 / m.len() as f32
                ));
                if within <= 0.5 {
                    problems.push(format!(
                        "{rel}: person {} is {within:.2} within the subject",
                        n + 1
                    ));
                }
            }
            // A face is inside its person: the middle of its box (half its width and height) mostly in that person's
            // mask and mostly in no other's. The nose alone isn't enough: SAM, SAM 3 too, may leave a pixel of a
            // face out that YuNet put its nose on.
            let covered = |m: &[u8], mw: u32, mh: u32, [x, y, bw, bh]: [f32; 4]| {
                let (x0, x1) = (
                    ((x + bw / 4.0) * mw as f32) as u32,
                    ((x + bw * 0.75) * mw as f32) as u32,
                );
                let (y0, y1) = (
                    ((y + bh / 4.0) * mh as f32) as u32,
                    ((y + bh * 0.75) * mh as f32) as u32,
                );
                let (mut inside, mut all) = (0, 0);
                for py in y0.min(mh - 1)..=y1.min(mh - 1) {
                    for px in x0.min(mw - 1)..=x1.min(mw - 1) {
                        all += 1;
                        inside += (m[(py * mw + px) as usize] >= 128) as u32;
                    }
                }
                inside as f32 / all.max(1) as f32
            };
            for (f, face) in set.faces.iter().enumerate() {
                let Some(person) = &face.person else { continue };
                let n = persons
                    .iter()
                    .position(|p| *p == person)
                    .expect("a face names a listed person");
                for (o, (mw, mh, m)) in masks.iter().enumerate() {
                    let c = covered(m, *mw, *mh, face.bounds);
                    if o == n && c < 0.5 {
                        problems.push(format!("{rel}: face {f} is {c:.2} inside {person}"));
                    } else if o != n && c >= 0.5 {
                        problems.push(format!(
                            "{rel}: face {f}, {person}'s, is {c:.2} inside person {} too",
                            o + 1
                        ));
                    }
                }
            }
            eprintln!(
                "{rel}: {} faces, {} people in {:.1} s{}",
                set.faces.len(),
                persons.len(),
                took.as_secs_f64(),
                said.iter().map(|s| format!("; {s}")).collect::<String>()
            );
            photos += 1;
            people += persons.len();
            if let Some(dump) = &dump {
                dump_people(&w, &ml, &key, &dump.join(path.file_stem().unwrap()), &set).await;
            }
        }
        eprintln!("{photos} photos, {people} people");
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    /// What `each_person_has_a_mask_of_their_own` writes for comparing models: the picture the models read
    /// (`picture.rgb`, its size in `picture.json`), the faces, the subject, the worker's people, and for each way of
    /// prompting (`people::Prompting`) its prompts and masks, each mask SAM's own before the people are separated.
    async fn dump_people(
        w: &Arc<Worker>,
        ml: &crate::ml::Ml,
        key: &str,
        dir: &std::path::Path,
        set: &MaskSet,
    ) {
        use crate::people::{self, Grey, Prompting};
        std::fs::create_dir_all(dir).unwrap();
        let (pw, ph, bytes) = w.proxy(key, DEFAULT_EDGE, true).await.unwrap();
        let info = w.cached_meta(key).await.unwrap().info;
        let kit = w.gpu.clone().unwrap();
        let (input_edge, _) = edges(ml.has_subject_hr());
        let picture = default_rendering(&kit, &info, pw, ph, &bytes, input_edge).unwrap();
        std::fs::write(dir.join("picture.rgb"), &picture.rgb).unwrap();
        std::fs::write(
            dir.join("picture.json"),
            serde_json::to_vec(
                &serde_json::json!({ "width": picture.width, "height": picture.height }),
            )
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.join("faces.json"),
            serde_json::to_vec(&set.faces).unwrap(),
        )
        .unwrap();
        for file in ["subject.png", "people.json"] {
            let _ = std::fs::copy(w.mask_path(key, file), dir.join(file));
        }
        for name in set.names.iter().filter(|n| is_person(n)) {
            std::fs::copy(
                w.mask_path(key, &format!("{name}.png")),
                dir.join(format!("{name}.png")),
            )
            .unwrap();
        }
        let subject =
            decode_grey(&std::fs::read(w.mask_path(key, "subject.png")).unwrap()).unwrap();
        let subject = Grey {
            width: subject.width,
            height: subject.height,
            data: subject
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| (p[0] * 255.0).round() as u8)
                .collect(),
        };
        for (label, prompting) in [
            ("point", Prompting::Point),
            ("box", Prompting::PointAndBox),
            ("others", Prompting::PointBoxAndOthers),
        ] {
            let prompts = people::face_prompts(&set.faces, &subject, prompting);
            if prompts.is_empty() {
                continue;
            }
            let json: Vec<serde_json::Value> = prompts
                .iter()
                .map(|p| {
                    let mut j = p.json();
                    j["face"] = match p.found {
                        people::Found::Face(i) => serde_json::json!(i),
                        people::Found::Faceless => serde_json::Value::Null,
                    };
                    j
                })
                .collect();
            let started = std::time::Instant::now();
            let (planes, scores) = ml.segment(&picture, &json, PEOPLE_EDGE).unwrap();
            let ms = started.elapsed().as_secs_f64() * 1e3;
            let n = planes.channels as usize;
            for c in 0..n {
                let one: Vec<u8> = planes.data.iter().skip(c).step_by(n).copied().collect();
                std::fs::write(
                    dir.join(format!("{label}-{}.png", c + 1)),
                    grey_png(planes.width, planes.height, &one).unwrap(),
                )
                .unwrap();
            }
            std::fs::write(
                dir.join(format!("{label}.json")),
                serde_json::to_vec(
                    &serde_json::json!({ "prompts": json, "scores": scores, "ms": ms }),
                )
                .unwrap(),
            )
            .unwrap();
        }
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
