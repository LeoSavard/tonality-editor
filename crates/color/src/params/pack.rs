// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The packing of an edit (`EditParams`, the parent module) into what the develop pass runs on: the develop
//! uniform (`DevelopParams`), the tone curve's LUT, the masks' uniform and curves, and the optional passes' own.
//! The model stays in `params.rs`; everything here reads it and writes numbers for the GPU, so a change to how a
//! control renders is made here (and in its WGSL), and a change to what an edit stores is made there.

use super::*;
use crate::camera::{self, CameraColor};
use crate::mat::{self, M3};
use crate::spline::{LUT_SIZE, monotone_lut};
use crate::tone;

pub const CONTRAST_SCALE: f64 = 7.0;

/// How far Highlights and Shadows at ±100 change the slope of the tones past their ramps (`develop/light.wgsl`):
/// Highlights −100 and Shadows +100 take it to a quarter, so a texture there keeps at least a quarter of its
/// contrast. Set by eye on 2026-11-09, a step stronger than the half first tried, for creative room.
pub const LIGHT_SLOPE_RANGE: f64 = 0.75;
/// Contrast as a slope in stops per stop around grey: the stored value 1 + slider/100 (0.3…2) taken halfway, so
/// +100 is 1.5 and −70 is 0.65.
pub const LIGHT_CONTRAST_GAIN: f64 = 0.5;

/// Where Highlights' and Shadows' ramps begin, in stops from grey, and how wide they are (`develop/light.wgsl`,
/// which this mirrors).
const LIGHT_RAMP_FROM: f64 = 0.5;
const LIGHT_RAMP_WIDTH: f64 = 1.0;

/// The light stage on a luminance `u` stops from grey, for a packed `light`: the stops it renders at. Mirrors
/// `light_apply` in `develop/light.wgsl` for a pixel that is its surroundings' level (no local detail), for
/// tests and for the curve the editor draws.
pub fn light_stops(u: f64, light: [f32; 4]) -> f64 {
    let ramp = |t: f64| {
        let x = (t / LIGHT_RAMP_WIDTH).clamp(0.0, 1.0);
        // `x * x * x`, as `light_ramp` in `develop/light.wgsl` and the phone write it: one spelling of the cube.
        LIGHT_RAMP_WIDTH * x * x * x * (1.0 - 0.5 * x) + (t - LIGHT_RAMP_WIDTH).max(0.0)
    };
    let [h, s, k, _] = light.map(f64::from);
    (1.0 + k) * (u + h * ramp(u - LIGHT_RAMP_FROM) + s * ramp(-u - LIGHT_RAMP_FROM))
}

/// `DevelopParams::light` for these tone settings.
pub(super) fn light_uniform(t: &Tone) -> [f32; 4] {
    let light = [
        (t.highlights.clamp(-100.0, 100.0) / 100.0 * LIGHT_SLOPE_RANGE) as f32,
        (t.shadows.clamp(-100.0, 100.0) / 100.0 * LIGHT_SLOPE_RANGE) as f32,
        ((t.contrast - 1.0) * LIGHT_CONTRAST_GAIN).max(-0.9) as f32,
    ];
    // Highlights below zero reads its ramp from the pixel's surroundings, in a line from not at all at 0 to
    // wholly at −100 (`light_apply`), so a bright region brought down keeps its texture's contrast.
    let keep = (-t.highlights / 100.0).clamp(0.0, 1.0) as f32;
    [light[0], light[1], light[2], keep]
}

/// A developed file's tone settings, from the same stored fields a RAW uses so the editor's sliders need no
/// second meaning: Blacks and Whites as −1…1 (the slider over 100), and the shoulder's knee, which only drops
/// below white once exposure pushes the picture past it. Contrast is the light stage's (`light_uniform`).
fn display_tone(edit: &EditParams) -> [f32; 4] {
    let t = &edit.tone;
    let blacks = ((DEFAULT_BLACK_EV - t.black_ev) / 3.0).clamp(-1.0, 1.0);
    let whites = ((DEFAULT_WHITE_EV - t.white_ev) / 2.0).clamp(-1.0, 1.0);
    let knee = if edit.exposure.ev > 0.0 {
        (1.0 - 0.3 * edit.exposure.ev).clamp(0.4, 1.0)
    } else {
        1.0
    };
    [blacks as f32, whites as f32, 1.0, knee as f32]
}

pub struct Packed {
    pub uniform: Vec<u8>,
    pub lut: Vec<f32>,
    pub temperature_k: f64,
    pub tint: f64,
    /// `MaskParams` for the edit's masks, frame left at the whole image; texture `i` is `edit.masks[i]`'s.
    pub masks: MaskParams,
    /// The layers' own curves, `MAX_MASKS` rows of `LUT_SIZE`: row `i` is `edit.masks[i]`'s, the identity
    /// for a layer without one.
    pub mask_curves: Vec<f32>,
    /// Black and white's exposures over the colour cube (`crate::spectral::mono_lut`); empty in colour.
    pub mono_lut: Vec<f32>,
    /// A colour stock's layer responses over the colour cube (`crate::slide::Slide::exposure_lut`), four floats
    /// an entry; empty unless the edit names a stock *and* the caller provided it (`Provided::slide`). The
    /// response table it goes with is the stock's profile's.
    pub slide_exposure: Vec<f32>,
    /// The camera profile pass, when the edit renders with one that has tables (`FILE_PROFILE`).
    pub profile: Option<ProfilePass>,
    /// The defringe pass's uniform (`DefringeParams`), when the edit takes fringes out.
    pub defringe: Option<Vec<u8>>,
    /// The channels' pass over the finished picture (`ChannelParams`), when the edit moves or turns one off.
    pub channels: Option<Vec<u8>>,
}

/// Row-major 3×3 → WGSL `mat3x3f` columns.
pub(crate) fn to_mat3(m: &M3) -> [[f32; 4]; 3] {
    [0, 1, 2].map(|j| [m[0][j] as f32, m[1][j] as f32, m[2][j] as f32, 0.0])
}

/// The tone map's parameters for these tone settings and exposure — the global edit's, or a layer's. A RAW:
/// black EV, white EV, the curve's steepness and its pivot. Highlights, Shadows and Contrast are not here: they
/// are the light stage's (`light_uniform`), and the white point and steepness are the rendering's own.
fn tone_params(
    edit: &EditParams,
    developed: bool,
    stock: Option<&crate::stock::Curve>,
) -> [f32; 4] {
    let t = &edit.tone;
    if developed {
        // A developed file has no scene above its own white to recover: whatever wrote it already chose
        // where white went, and `display_tone` grades what is there.
        return display_tone(edit);
    }
    let (points_black, white) = t.points(edit.process_version);
    let (mut black, mut k) = (points_black, CONTRAST_SCALE);
    // A stock's print puts its fog just above paper black, half a stop under the floor its toe flattens the
    // shadows into, as a printer chooses exposure and grade for a negative; Blacks still moves it from there. The
    // steepness follows the narrower range, so the midtones keep the contrast they have without a stock.
    if let Some(curve) = stock {
        black = (t.black_ev - DEFAULT_BLACK_EV + curve.floor() - 0.5).min(white - 1.0);
        k *= (white - black) / (white - points_black);
    }
    [
        black as f32,
        white as f32,
        k as f32,
        tone::pivot_for(black, white, k) as f32,
    ]
}

fn mixer_params(mixer: &Mixer) -> [[f32; 4]; 8] {
    mixer.bands().map(|b| {
        [
            (b.hue.clamp(-100.0, 100.0) / 100.0 * 30f64.to_radians()) as f32,
            (b.saturation.clamp(-100.0, 100.0) / 100.0) as f32,
            (b.luminance.clamp(-100.0, 100.0) / 100.0 * 0.15) as f32,
            0.0,
        ]
    })
}

/// The identity curve, as a LUT row.
fn identity_lut() -> Vec<f32> {
    (0..LUT_SIZE)
        .map(|i| i as f32 / (LUT_SIZE - 1) as f32)
        .collect()
}

/// A layer at full weight: its white and black points moved from the global ones as the global sliders move
/// them (Whites ±100 is ∓2 EV, Blacks ±100 is ∓3 EV), and exposure added, which a developed file's shoulder
/// follows.
fn layer_edit(edit: &EditParams, m: &MaskAdjustment) -> EditParams {
    let mut e = edit.clone();
    e.tone.white_ev -= m.whites.clamp(-100.0, 100.0) / 100.0 * 2.0;
    e.tone.black_ev -= m.blacks.clamp(-100.0, 100.0) / 100.0 * 3.0;
    e.exposure.ev += m.exposure.clamp(-5.0, 5.0);
    e
}

/// What a caller provides beyond the core when it packs an edit: the parts of modules the render needs from it.
/// The core's own `pack` provides nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Provided {
    /// The model masks' textures (module `masks`): a layer on one gets its weight.
    pub model_masks: bool,
    /// The stock `edit.monochrome.film` names, when the caller has it (module `film`; from the install's stock
    /// files: the server reads them, the browser is handed them). Callers don't render an edit whose stock is
    /// missing (`crate::needs`); packed without it anyway, black and white falls back to the panchromatic class,
    /// its curve left out.
    pub stock: Option<crate::stock::StockModel>,
    /// The colour stock `edit.film.stock` names, with its profile's numbers, when the caller has both (module
    /// `film`, on an install whose operator supplied the two standards a profile is measured through). Packed
    /// without it anyway, film rendering falls back to the per-channel curves.
    pub slide: Option<crate::slide::SlideModel>,
    /// The display's headroom over SDR white, for an HDR render (a video's, module `video`: HLG's 1000 cd/m² over
    /// 203); 0 or 1 for SDR, which every photo is. The tone stage's shoulder reaches it (`DevelopParams::pipeline`).
    pub headroom: f64,
    /// What is rendered holds no transparency (a film's frame): the channels' tool with no fill is over black.
    pub opaque: bool,
}

/// Everything the develop pass needs for `edit` on a photo from `camera`: the uniform, the tone curve's LUT,
/// the masks' uniform and curves, and the optional passes' own (camera profile, defringe).
pub fn pack(
    edit: &EditParams,
    camera: &CameraColor,
    source: SourceKind,
    display: DisplaySpace,
) -> Packed {
    pack_with(edit, camera, source, display, &Provided::default())
}

/// `pack`, with what the caller provides beyond the core (`Provided`).
pub fn pack_with(
    edit: &EditParams,
    camera: &CameraColor,
    source: SourceKind,
    display: DisplaySpace,
    with: &Provided,
) -> Packed {
    let stock = with.stock.as_ref().filter(|s| {
        edit.monochrome
            .as_ref()
            .is_some_and(|m| m.film == s.id && crate::spectral::film_sensitivity(&m.film).is_none())
    });
    let white_xy = match edit.white_balance.mode {
        WhiteBalanceMode::AsShot => camera.as_shot_xy(),
        WhiteBalanceMode::Custom => {
            crate::cct::temp_tint_to_xy(edit.white_balance.temperature_k, edit.white_balance.tint)
        }
    };
    let mut wb = camera::resolve(camera, white_xy);
    let developed = source == SourceKind::Developed;
    // The file's camera profile, when the edit asks for it: its forward matrix in place of the inverted colour
    // matrix — white-balanced camera RGB to XYZ under D50, adapted to D65 for the working space and normalised so
    // the white maps to white, as `resolve` does.
    let dcp = (!developed && edit.camera_profile.as_deref() == Some(FILE_PROFILE))
        .then_some(camera.profile.as_deref())
        .flatten();
    if let Some(fm) = dcp.and_then(|p| p.forward_at(wb.temperature_k)) {
        let mut m = mat::mul(
            &mat::XYZ_TO_REC2020,
            &mat::mul(&mat::bradford(crate::dcp::D50, mat::D65), &fm),
        );
        let white = mat::apply(&m, &[1.0, 1.0, 1.0]);
        for (row, w) in m.iter_mut().zip(white) {
            for v in row.iter_mut() {
                *v /= w;
            }
        }
        wb.cam_to_rec2020 = m;
    }
    let mono_lut = edit
        .monochrome
        .as_ref()
        .and_then(|m| {
            let light = crate::spectral::light(&m.light, wb.temperature_k)?;
            // A film class by its id; a stock by its file's sensitivity; a stock this install lacks as the class.
            let film = crate::spectral::film_sensitivity(&m.film)
                .or_else(|| stock.and_then(|s| s.sensitivity()))
                .or_else(|| crate::spectral::film_sensitivity("panchromatic"))?;
            crate::spectral::mono_lut_for(&film, &m.filter, &light)
        })
        .unwrap_or_default();
    let mono = !mono_lut.is_empty();
    // Colour film, spectrally: the stock's own chain, from its sensitivities under the scene's light, tabulated
    // here per edit, and its profile. Black and white and a developed file both take precedence, as they do over
    // film rendering.
    let slide = (!developed && !mono)
        .then(|| {
            let film = edit.film.as_ref()?;
            let model = with.slide.as_ref().filter(|s| s.id == film.stock)?;
            let light = crate::spectral::light(&film.light, wb.temperature_k)?;
            Some((model.exposure_lut(&light)?, model))
        })
        .flatten();
    let amount = |f: &Film| (f.amount.clamp(0.0, 100.0) / 100.0) as f32;
    // A stock's curve, from a RAW: a developed file's tones were already set by whatever wrote it.
    let curve = stock.filter(|_| mono && !developed).map(|s| s.curve);
    let tone = tone_params(edit, developed, curve.as_ref());
    let (grade, grade_split) = ColorGrading::uniform(edit.color_grading.as_ref());
    let light = light_uniform(&edit.tone);
    let mut local = Presence::uniform(edit.presence.as_ref(), edit.process_version);
    if light[3] > 0.0 {
        // Highlights below zero reads the pixel's surroundings from the local-contrast map.
        local[2] = local[2].max(1.0);
    }
    let mut params = DevelopParams {
        wb_mul: wb.mul.map(|v| v as f32),
        // A developed file is already a picture — its own maker placed its grey — so the baseline is a RAW's
        // alone. `edit.exposure.ev` is the person's, on top.
        exposure: 2f64.powf(edit.exposure.ev + baseline_for(camera, developed)) as f32,
        cam_to_work: to_mat3(&match &edit.primaries {
            Some(p) => mat::mul(&crate::jmh::primaries_matrix(p), &wb.cam_to_rec2020),
            None => wb.cam_to_rec2020,
        }),
        work_to_disp: to_mat3(match display {
            DisplaySpace::Srgb => &mat::REC2020_TO_SRGB,
            DisplaySpace::DisplayP3 => &mat::REC2020_TO_P3,
            DisplaySpace::Rec2020 => &mat::IDENTITY,
        }),
        tone,
        display_referred: if developed { 1.0 } else { 0.0 },
        saturation: (edit.saturation.clamp(-100.0, 100.0) / 100.0) as f32,
        tone_mix: if developed {
            [0.0; 2]
        } else {
            [
                (edit.tone.per_channel.clamp(0.0, 100.0) / 100.0) as f32,
                (edit.tone.to_white.clamp(0.0, 100.0) / 100.0) as f32,
            ]
        },
        mixer: mixer_params(&edit.mixer),
        mono: if mono_lut.is_empty() {
            [0.0; 4]
        } else {
            [1.0, crate::spectral::GRID as f32, 0.0, 0.0]
        },
        // Grain per dye layer only where colour film is rendered from a RAW: black and white has one emulsion,
        // and a developed file is a print.
        grain: {
            let mut g = Grain::uniform(edit.grain.as_ref());
            if !developed
                && !mono
                && edit.film.is_some()
                && edit.grain.as_ref().is_some_and(|g| g.layered)
            {
                g[3] = 1.0;
            }
            g
        },
        grade,
        grade_split,
        local,
        light,
        // A developed file is a picture already, never a negative to invert.
        negative: if developed {
            [0.0; 4]
        } else {
            Negative::uniform(edit.negative.as_ref())
        },
        developer: [0.0; 4],
        stock: match curve {
            Some(c) => [1.0, c.toe_at as f32, c.toe_width as f32, c.shoulder as f32],
            None => [0.0; 4],
        },
        shoulder: match curve {
            Some(c) => [c.shoulder_at as f32, c.shoulder_width as f32, 0.0, 0.0],
            None => [0.0, 1.0, 0.0, 0.0],
        },
        // A stock's chain is its sheet's alone: the approximation's curves, interlayer spread and halation have
        // no part in it.
        film: match (&edit.film, developed || mono || slide.is_some()) {
            (Some(f), false) => [
                amount(f),
                (f.interlayer.clamp(0.0, 100.0) / 100.0 * FILM_INTERLAYER) as f32,
                (f.halation.clamp(0.0, 100.0) / 100.0 * HALATION_MAX) as f32,
                0.0,
            ],
            _ => [0.0; 4],
        },
        slide: match (&slide, &edit.film) {
            (Some((_, m)), Some(f)) => {
                [amount(f), crate::spectral::GRID as f32, m.side as f32, 0.0]
            }
            _ => [0.0; 4],
        },
        slide_log_h: match &slide {
            Some((_, m)) => [m.offsets[0], m.offsets[1], m.offsets[2], m.scale],
            None => [0.0; 4],
        },
        slide_tone: match &slide {
            Some(_) => {
                let mut t = display_tone(edit);
                t[3] = 1.0;
                t
            }
            None => [0.0; 4],
        },
        process: [0.0; 4],
        process_dark: [0.0; 4],
        process_light: [0.0; 4],
        pipeline: [
            if developed {
                0.0
            } else {
                (edit.tone.gamut_map.clamp(0.0, 100.0) / 100.0) as f32
            },
            if edit.mixer.scene && !developed {
                1.0
            } else {
                0.0
            },
            (edit.vibrance.clamp(-100.0, 100.0) / 100.0) as f32,
            if with.headroom > 1.0 {
                with.headroom as f32
            } else {
                0.0
            },
        ],
        sites: [[0.0; 4]; 5],
    };
    let channels = edit.channels.as_ref().filter(|c| !c.is_identity());
    if let Some(c) = channels
        && c.stage_on(developed) == crate::channels::ChannelStage::Photosites
    {
        params.sites = c.site_uniform(&match &edit.primaries {
            Some(p) => mat::mul(&crate::jmh::primaries_matrix(p), &wb.cam_to_rec2020),
            None => wb.cam_to_rec2020,
        });
    }
    // Halation's reach goes where the map's blur reads it: the developer's reach lane, which colour never uses.
    if params.film[2] > 0.0 {
        params.developer[1] = (HALATION_MM * 1000.0 / FRAME_MICRONS) as f32;
    }
    // Black and white's developer and development, and what they do to the grain.
    if let Some(m) = edit.monochrome.as_ref().filter(|_| mono) {
        let d = crate::developer::developer(&m.developer);
        params.developer = [
            d.adjacency as f32,
            (d.reach_mm * 1000.0 / FRAME_MICRONS) as f32,
            crate::developer::gamma(m.development) as f32,
            d.compensation as f32,
        ];
        params.grain[0] *= (d.grain * crate::developer::development_grain(m.development)) as f32;
        params.grain[2] = d.stain as f32;
        if let Some([p, dark, light]) = crate::process::uniform(&m.process) {
            (params.process, params.process_dark, params.process_light) = (p, dark, light);
        }
    }
    let mut masks = MaskParams {
        frame: [0.0; 4],
        count: 0,
        _pad: [0; 3],
        layers: [MaskLayer::default(); MAX_MASKS],
    };
    let mut mask_curves = Vec::with_capacity(MAX_MASKS * LUT_SIZE);
    for i in 0..MAX_MASKS {
        let m = edit.masks.get(i);
        match m.filter(|m| m.renders_with(with) && m.has_curve()) {
            Some(m) => mask_curves.extend(monotone_lut(&m.curve, LUT_SIZE)),
            None => mask_curves.extend(identity_lut()),
        }
        let Some(m) = m else { continue };
        masks.count += 1;
        // Kept in its slot, so texture `i` stays `edit.masks[i]`'s, at no weight.
        if !m.renders_with(with) {
            continue;
        }
        let g = mask_gains(camera, &wb, m);
        let unit = |v: f64| (v.clamp(-100.0, 100.0) / 100.0) as f32;
        let tone_map = tone_params(&layer_edit(edit, m), developed, curve.as_ref());
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        masks.layers[i] = MaskLayer {
            gain: [
                g[0] as f32,
                g[1] as f32,
                g[2] as f32,
                m.exposure.clamp(-5.0, 5.0) as f32,
            ],
            tone: [
                unit(m.contrast),
                unit(m.saturation),
                (m.amount.clamp(0.0, 100.0) / 100.0) as f32,
                flag(m.invert),
            ],
            tone_map,
            flags: [
                flag(m.has_curve()),
                flag(m.mixer != Mixer::default()),
                flag(tone_map != tone),
                0.0,
            ],
            mixer: mixer_params(&m.mixer),
            uniformity: m
                .color
                .as_ref()
                .filter(|_| m.mask == crate::color_range::COLOR)
                .map_or([0.0; 4], |c| c.uniformity()),
        };
    }
    Packed {
        uniform: bytemuck::bytes_of(&params).to_vec(),
        lut: monotone_lut(&edit.tone.curve, LUT_SIZE),
        temperature_k: wb.temperature_k,
        tint: wb.tint,
        masks,
        mask_curves,
        mono_lut,
        slide_exposure: slide.map(|(lut, _)| lut).unwrap_or_default(),
        profile: dcp.and_then(|p| {
            // The LookTable applies after the file's own BaselineExposure and the person's exposure (DNG 1.6, chapter
            // 6) — not after Tonalité's placement of grey, which is a rendering choice of its own.
            let look_exposure =
                2f64.powf(edit.exposure.ev + camera.baseline_exposure.unwrap_or(0.0)) as f32;
            profile_pass(p, &params, wb.temperature_k, look_exposure)
        }),
        // A developed file's fringes were the camera's to take out; it is still offered, as its pixels are light too.
        defringe: Defringe::uniform(edit.defringe.as_ref(), &params),
        channels: channels
            .and_then(|c| c.uniform(developed, display, with.headroom, with.opaque))
            .map(|u| bytemuck::bytes_of(&u).to_vec()),
    }
}

/// The camera profile pass for `p` under this develop's uniform: its tables at the white balance's `temperature`,
/// in a 3D texture's layout, and the matrices that carry develop's white-balanced camera RGB to ProPhoto and back.
fn profile_pass(
    p: &crate::dcp::Profile,
    d: &DevelopParams,
    temperature: f64,
    look_exposure: f32,
) -> Option<ProfilePass> {
    let hue_sat = p.hue_sat_at(temperature);
    let look = p.look.clone().filter(crate::dcp::HsvTable::is_valid);
    if hue_sat.is_none() && look.is_none() {
        return None;
    }
    let cam: M3 = std::array::from_fn(|r| std::array::from_fn(|c| d.cam_to_work[c][r] as f64));
    let to = mat::mul(&crate::dcp::rec2020_to_prophoto(), &cam);
    let dims = |t: &Option<crate::dcp::HsvTable>| {
        t.as_ref()
            .map_or([0; 4], |t| [t.dims[0], t.dims[1], t.dims[2], t.srgb as u32])
    };
    let rgba = |t: &Option<crate::dcp::HsvTable>| {
        t.as_ref().map_or(vec![], |t| {
            t.data
                .chunks(3)
                .flat_map(|e| [e[0], e[1], e[2], 0.0])
                .collect()
        })
    };
    let u = ProfileParams {
        to_prophoto: to_mat3(&to),
        from_prophoto: to_mat3(&mat::inverse(&to)),
        wb: [d.wb_mul[0], d.wb_mul[1], d.wb_mul[2], 0.0],
        hue_sat: dims(&hue_sat),
        look: dims(&look),
        exposure: [look_exposure, d.exposure, 0.0, 0.0],
    };
    Some(ProfilePass {
        uniform: bytemuck::bytes_of(&u).to_vec(),
        hue_sat: rgba(&hue_sat),
        look: rgba(&look),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ramp's cube is spelled `x * x * x`, as the shader and the phone spell it; it was `x.powi(3)`. The two
    /// are the same number, bit for bit, in f64 and as the f32 the uniform carries, over the whole range the
    /// ramp is asked at (its `x` is clamped to 0…1; the sweep goes well past both ends).
    #[test]
    fn the_ramps_cube_is_the_same_number_either_way() {
        let ramp = |t: f64, cube: &dyn Fn(f64) -> f64| {
            let x = (t / LIGHT_RAMP_WIDTH).clamp(0.0, 1.0);
            LIGHT_RAMP_WIDTH * cube(x) * (1.0 - 0.5 * x) + (t - LIGHT_RAMP_WIDTH).max(0.0)
        };
        let mut n = 0;
        for i in -4000..=4000 {
            let t = i as f64 * 1e-3;
            let (a, b) = (ramp(t, &|x| x.powi(3)), ramp(t, &|x| x * x * x));
            assert_eq!(a.to_bits(), b.to_bits(), "f64 at t = {t}: {a} against {b}");
            assert_eq!((a as f32).to_bits(), (b as f32).to_bits(), "f32 at t = {t}");
            n += 1;
        }
        assert_eq!(n, 8001);
    }

    /// At rest, grading is off and packs to zeros; a wheel pushes chroma along its hue with no lightness
    /// change, and Balance moves the crossover.
    #[test]
    fn grading_packs_its_wheels() {
        assert_eq!(ColorGrading::uniform(None).1[0], 0.0);
        assert_eq!(
            ColorGrading::uniform(Some(&ColorGrading::default())).1[0],
            0.0
        );
        let g = ColorGrading {
            shadows: GradeWheel {
                hue: 90.0,
                saturation: 50.0,
                luminance: 0.0,
            },
            balance: 100.0,
            ..Default::default()
        };
        let (w, split) = ColorGrading::uniform(Some(&g));
        assert_eq!(split[0], 1.0);
        assert!(w[0][0].abs() < 1e-6 && (w[0][1] - (0.5 * GRADE_CHROMA) as f32).abs() < 1e-6);
        assert_eq!(w[0][2], 0.0, "a colour, not a lightness");
        assert!(
            (split[1] - 0.25).abs() < 1e-6,
            "balance 100 puts the crossover in the darks"
        );
        let e = EditParams {
            color_grading: Some(g),
            ..Default::default()
        };
        let p = pack(
            &e,
            &crate::camera::nikon_d850(),
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        let d: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(d.grade_split[0], 1.0);
        assert!(
            serde_json::to_value(EditParams::default())
                .unwrap()
                .get("colorGrading")
                .is_none()
        );
    }

    #[test]
    fn presence_packs_its_bands_and_is_absent_at_rest() {
        assert_eq!(Presence::uniform(None, PROCESS_VERSION), [0.0; 4]);
        assert_eq!(
            Presence::uniform(Some(&Presence::default()), PROCESS_VERSION)[2],
            0.0
        );
        let e = EditParams {
            presence: Some(Presence {
                texture: -50.0,
                clarity: 250.0,
                dehaze: 40.0,
            }),
            ..Default::default()
        };
        let p = pack(
            &e,
            &crate::camera::nikon_d850(),
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        let d: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(d.local, [-0.5, CLARITY_GAIN_MAX as f32, 2.0, 0.4]);
        // An edit from before process version 14 keeps the Clarity it was made with.
        let old = EditParams {
            process_version: CLARITY_VERSION - 1,
            ..e.clone()
        };
        let p = pack(
            &old,
            &crate::camera::nikon_d850(),
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        let d: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(d.local, [-0.5, 1.0, 1.0, 0.4]);
        assert!(
            serde_json::to_value(EditParams::default())
                .unwrap()
                .get("presence")
                .is_none()
        );
    }

    #[test]
    fn the_look_stage_packs_and_is_absent_at_rest() {
        let camera = crate::camera::nikon_d850();
        let packed = |e: &EditParams, kind| {
            let p = pack(e, &camera, kind, DisplaySpace::Srgb);
            *bytemuck::from_bytes::<DevelopParams>(&p.uniform)
        };
        let mut e = EditParams::default();
        e.tone.gamut_map = 0.0;
        let rest = packed(&e, SourceKind::Raw);
        assert_eq!(rest.pipeline, [0.0; 4]);
        e.vibrance = 50.0;
        e.mixer.scene = true;
        let raw = packed(&e, SourceKind::Raw);
        assert_eq!(raw.pipeline[1], 1.0);
        assert!((raw.pipeline[2] - 0.5).abs() < 1e-6);
        // A developed file keeps the mixer after its tones; its Vibrance still counts.
        let dev = packed(&e, SourceKind::Developed);
        assert_eq!(dev.pipeline[1], 0.0);
        assert!((dev.pipeline[2] - 0.5).abs() < 1e-6);
        // Primaries fold into the camera's matrix: white still lands on white.
        e.primaries = Some(Primaries {
            red_hue: 60.0,
            green_saturation: -40.0,
            ..Default::default()
        });
        let with = packed(&e, SourceKind::Raw);
        assert_ne!(with.cam_to_work, rest.cam_to_work);
        // Absent from the sidecar at rest.
        let json = serde_json::to_string(&EditParams::default()).unwrap();
        for word in ["vibrance", "primaries", "scene"] {
            assert!(!json.contains(word), "{word} in {json}");
        }
    }

    #[test]
    fn gamut_mapping_packs_for_a_raw_only_and_is_absent_at_zero() {
        let camera = crate::camera::nikon_d850();
        let amount = |e: &EditParams, kind| {
            let p = pack(e, &camera, kind, DisplaySpace::Srgb);
            let u: &DevelopParams = bytemuck::from_bytes(&p.uniform);
            u.pipeline[0]
        };
        let mut e = EditParams::default();
        assert_eq!(
            amount(&e, SourceKind::Raw),
            0.0,
            "a new edit starts at Clip (the owner, 2026-12-08)"
        );
        e.tone.gamut_map = 100.0;
        assert_eq!(amount(&e, SourceKind::Raw), 1.0);
        e.tone.gamut_map = 40.0;
        assert!((amount(&e, SourceKind::Raw) - 0.4).abs() < 1e-6);
        // A developed file's colours were placed by what wrote it.
        assert_eq!(amount(&e, SourceKind::Developed), 0.0);
        // Absent from the sidecar at 0, so existing edits keep their ETag.
        e.tone.gamut_map = 0.0;
        let json = serde_json::to_string(&e).unwrap();
        assert!(!json.to_lowercase().contains("gamut"), "{json}");
    }

    #[test]
    fn a_raw_packs_the_baseline_into_exposure_and_a_developed_file_does_not() {
        let p = pack(
            &EditParams::default(),
            &crate::camera::nikon_d850(),
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        assert_eq!(p.uniform.len(), 688);
        assert_eq!(p.lut.len(), LUT_SIZE);
        // exposure sits at byte 12, and for a RAW at default it is the baseline, not 1.0
        let gain = |p: &Packed| f32::from_le_bytes(p.uniform[12..16].try_into().unwrap());
        assert_eq!(gain(&p), 2f64.powf(BASELINE_EV) as f32);
        let dev = pack(
            &EditParams::default(),
            &crate::camera::nikon_d850(),
            SourceKind::Developed,
            DisplaySpace::Srgb,
        );
        assert_eq!(
            gain(&dev),
            1.0,
            "a developed file was already rendered by whatever wrote it"
        );
    }

    /// The baseline is the rendering's, not the person's: it moves the gain a RAW is developed at, leaves a
    /// developed file alone, and adds to whatever Exposure the person set rather than replacing it.
    #[test]
    fn the_baseline_exposes_a_raw_and_leaves_a_developed_file_alone() {
        let cam = crate::camera::nikon_d850();
        let gain = |e: &EditParams, k| {
            let p = pack(e, &cam, k, DisplaySpace::Srgb);
            f32::from_le_bytes(p.uniform[12..16].try_into().unwrap()) as f64
        };
        let d = EditParams::default();
        assert!((gain(&d, SourceKind::Raw) - 2f64.powf(BASELINE_EV)).abs() < 1e-5);
        assert!((gain(&d, SourceKind::Developed) - 1.0).abs() < 1e-6);
        let mut plus = EditParams::default();
        plus.exposure.ev = 1.0;
        assert!(
            (gain(&plus, SourceKind::Raw) - 2f64.powf(1.0 + BASELINE_EV)).abs() < 1e-5,
            "the person's stacks on the baseline"
        );
    }

    #[test]
    fn global_saturation_packs_to_the_same_scale_a_mask_layer_uses() {
        let cam = crate::camera::nikon_d850();
        let neutral = pack(
            &EditParams::default(),
            &cam,
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        let params: &DevelopParams = bytemuck::from_bytes(&neutral.uniform);
        assert_eq!(params.saturation, 0.0);

        let edit = EditParams {
            saturation: 50.0,
            ..Default::default()
        };
        let boosted = pack(&edit, &cam, SourceKind::Raw, DisplaySpace::Srgb);
        let params: &DevelopParams = bytemuck::from_bytes(&boosted.uniform);
        assert_eq!(
            params.saturation, 0.5,
            "same -100..100 -> -1..1 scale as MaskAdjustment.saturation's `unit`"
        );
    }

    /// Grain packs its strength and its size on the frame; none, or none at amount 0, packs zeros.
    #[test]
    fn grain_packs_strength_and_size() {
        let cam = crate::camera::nikon_d850();
        let at = |grain: Option<Grain>| {
            let p = pack(
                &EditParams {
                    grain,
                    ..Default::default()
                },
                &cam,
                SourceKind::Raw,
                DisplaySpace::Srgb,
            );
            bytemuck::from_bytes::<DevelopParams>(&p.uniform).grain
        };
        assert_eq!(at(None), [0.0; 4]);
        assert_eq!(
            at(Some(Grain {
                amount: 0.0,
                size: 50.0,
                layered: false,
            })),
            [0.0; 4]
        );
        let g = at(Some(Grain {
            amount: 50.0,
            size: 100.0,
            layered: false,
        }));
        assert!((g[0] - 0.3).abs() < 1e-6);
        assert!((g[1] as f64 - 40.0 / 36_000.0).abs() < 1e-9);
        assert!(
            (Grain {
                amount: 0.0,
                size: 0.0,
                layered: false,
            }
            .microns()
                - 5.0)
                .abs()
                < 1e-9
        );
        assert!(
            serde_json::to_value(EditParams::default())
                .unwrap()
                .get("grain")
                .is_none()
        );
    }

    #[test]
    fn masks_pack_their_gains_and_weights() {
        let cam = crate::camera::nikon_d850();
        let mut e = EditParams::default();
        e.masks.push(MaskAdjustment {
            mask: BRUSH.into(),
            exposure: 1.0,
            contrast: 50.0,
            amount: 50.0,
            invert: true,
            ..Default::default()
        });
        e.masks.push(MaskAdjustment {
            mask: BRUSH.into(),
            temperature: 50.0,
            ..Default::default()
        });
        let m = pack(&e, &cam, SourceKind::Raw, DisplaySpace::Srgb).masks;
        assert_eq!(m.count, 2);
        assert_eq!(m.layers[0].gain, [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(m.layers[0].tone, [0.5, 0.0, 0.5, 1.0]);
        assert_eq!(
            m.layers[0].flags, [0.0; 4],
            "exposure alone leaves a RAW's tone map, curve and mixer"
        );
        let [r, g, b, _] = m.layers[1].gain;
        assert!(
            r > 1.0 && b < 1.0 && (g - 1.0).abs() < 1e-6,
            "warmer: more red, less blue, green fixed: {:?}",
            m.layers[1].gain
        );
    }

    #[test]
    fn a_layer_reaches_the_tone_map_curve_and_mixer() {
        let cam = crate::camera::nikon_d850();
        let mut e = EditParams::default();
        let mut mixer = Mixer::default();
        mixer.blue.saturation = 50.0;
        e.masks.push(MaskAdjustment {
            mask: BRUSH.into(),
            whites: 50.0,
            blacks: -30.0,
            curve: vec![[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]],
            mixer,
            strokes: vec![Stroke {
                points: vec![[0.5, 0.5]],
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(e.masks[0].renders());
        let p = pack(&e, &cam, SourceKind::Raw, DisplaySpace::Srgb);
        let l = p.masks.layers[0];
        assert_eq!(l.flags, [1.0, 1.0, 1.0, 0.0]);
        assert_eq!(
            (l.tone_map[0], l.tone_map[1]),
            (
                (CAMERA_BLACK_EV + 0.9) as f32,
                (CAMERA_WHITE_EV - 1.0) as f32
            )
        );
        assert_eq!(l.mixer[5][1], 0.5);
        assert_eq!(p.mask_curves.len(), MAX_MASKS * LUT_SIZE);
        assert!(
            p.mask_curves[LUT_SIZE / 2] > 0.55,
            "row 0 is the layer's curve"
        );
        assert!(
            (p.mask_curves[LUT_SIZE + LUT_SIZE / 2] - 0.5).abs() < 1e-3,
            "row 1 is the identity"
        );
    }

    /// Each slider does more the further it goes, where it is aimed: Highlights on a tone three stops over grey,
    /// Shadows on one five stops under.
    #[test]
    fn the_light_sliders_do_more_the_further_they_go() {
        let at = |h: f64, s: f64, u: f64| {
            let mut t = Tone::default();
            (t.highlights, t.shadows) = (h, s);
            light_stops(u, light_uniform(&t))
        };
        let down: Vec<f64> = [0.0, -25.0, -50.0, -75.0, -100.0]
            .map(|h| at(h, 0.0, 3.0))
            .to_vec();
        assert!(
            down.windows(2).all(|w| w[1] < w[0]),
            "Highlights down: {down:?}"
        );
        let up: Vec<f64> = [0.0, 25.0, 50.0, 100.0].map(|h| at(h, 0.0, 3.0)).to_vec();
        assert!(up.windows(2).all(|w| w[1] > w[0]), "Highlights up: {up:?}");
        let lift: Vec<f64> = [0.0, 25.0, 50.0, 100.0].map(|s| at(0.0, s, -5.0)).to_vec();
        assert!(lift.windows(2).all(|w| w[1] > w[0]), "Shadows up: {lift:?}");
        // Highlights −100 brings at least two stops past white into view.
        let white = DEFAULT_WHITE_EV;
        assert!(at(-100.0, 0.0, white + 2.0) <= white, "reaches past white");
    }

    /// Highlights reads the pixel's surroundings in a line from not at all at 0 to wholly at −100, and not at
    /// all above 0; the saved `keepDetail` of an edit made while that was its own slider is ignored.
    #[test]
    fn highlights_down_keeps_detail_in_proportion() {
        let w = |highlights: f64| {
            light_uniform(&Tone {
                highlights,
                ..Tone::default()
            })[3]
        };
        assert_eq!(
            [w(50.0), w(0.0), w(-25.0), w(-50.0), w(-100.0), w(-150.0)],
            [0.0, 0.0, 0.25, 0.5, 1.0, 1.0]
        );
        let old: Tone = serde_json::from_str(r#"{"highlights":-50,"keepDetail":100}"#).unwrap();
        assert_eq!(light_uniform(&old)[3], 0.5);
    }

    /// The light stage never turns tones over — a brighter pixel always renders at least as bright — and keeps
    /// at least half its slope, at every setting of the three controls; grey stays where it is.
    #[test]
    fn the_light_stage_is_monotone_and_leaves_grey() {
        for h in [-100.0, -60.0, -20.0, 0.0, 50.0, 100.0] {
            for s in [-100.0, -40.0, 0.0, 30.0, 100.0] {
                for c in [0.3, 1.0, 2.0] {
                    let mut t = Tone::default();
                    (t.highlights, t.shadows, t.contrast) = (h, s, c);
                    let l = light_uniform(&t);
                    assert!(light_stops(0.0, l).abs() < 1e-9, "grey moved: {h} {s} {c}");
                    let slope_floor = (1.0 - LIGHT_SLOPE_RANGE) * (1.0 + l[2] as f64);
                    let mut prev = light_stops(-10.0, l);
                    for i in 1..=2000 {
                        let u = -10.0 + i as f64 * 0.01;
                        let v = light_stops(u, l);
                        let slope = (v - prev) / 0.01;
                        assert!(
                            slope >= slope_floor - 0.02,
                            "{h} {s} {c}: slope {slope} at {u}"
                        );
                        prev = v;
                    }
                }
            }
        }
    }

    /// A developed file has no scene above its own white: whatever wrote it chose where white went, so
    /// Highlights grades what is there and nothing is pulled.
    #[test]
    fn a_developed_file_has_nothing_to_reach_for() {
        let cam = crate::camera::nikon_d850();
        let tone_of = |e: &EditParams| {
            let p = pack(e, &cam, SourceKind::Developed, DisplaySpace::Srgb);
            let u: &DevelopParams = bytemuck::from_bytes(&p.uniform);
            u.tone
        };
        let mut e = EditParams::default();
        let at_rest = tone_of(&e);
        e.tone.highlights = -100.0;
        assert_eq!(tone_of(&e), at_rest, "its tone parameters do not move");
    }

    #[test]
    fn a_developed_file_packs_neutral_at_default() {
        let p = pack(
            &EditParams::default(),
            &crate::camera::nikon_d850(),
            SourceKind::Developed,
            DisplaySpace::Srgb,
        );
        let params: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(params.tone, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((params.exposure, params.display_referred), (1.0, 1.0));

        let mut edit = EditParams::default();
        edit.tone.white_ev = DEFAULT_WHITE_EV - 2.0;
        edit.tone.black_ev = DEFAULT_BLACK_EV + 3.0;
        edit.exposure.ev = 1.0;
        let p = pack(
            &edit,
            &crate::camera::nikon_d850(),
            SourceKind::Developed,
            DisplaySpace::Srgb,
        );
        let params: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(
            params.tone,
            [-1.0, 1.0, 1.0, 0.7],
            "Blacks −100, Whites +100, shoulder at 0.7 for +1 EV"
        );
    }

    #[test]
    fn the_light_controls_pack_into_the_light_stage() {
        let cam = crate::camera::nikon_d850();
        let packed = |e: &EditParams, kind| {
            let p = pack(e, &cam, kind, DisplaySpace::Srgb);
            let u: DevelopParams = *bytemuck::from_bytes(&p.uniform);
            (u, p.lut)
        };
        let rest = EditParams::default();
        let (u0, lut0) = packed(&rest, SourceKind::Raw);
        assert_eq!(u0.light, [0.0; 4], "at rest the stage is the identity");
        assert_eq!(lut0.len(), LUT_SIZE);

        let mut e = rest.clone();
        e.tone.highlights = -100.0;
        e.tone.shadows = 50.0;
        e.tone.contrast = 1.4;
        for kind in [SourceKind::Raw, SourceKind::Developed] {
            let (u, lut) = packed(&e, kind);
            let (r, rlut) = packed(&rest, kind);
            assert_eq!(u.light[0], -LIGHT_SLOPE_RANGE as f32);
            assert_eq!(u.light[1], (0.5 * LIGHT_SLOPE_RANGE) as f32);
            assert!((u.light[2] - 0.2).abs() < 1e-6);
            assert_eq!(
                u.tone, r.tone,
                "{kind:?}: the tone map is the rendering's own"
            );
            assert_eq!(lut, rlut, "{kind:?}: no bump on the curve");
        }
    }

    #[test]
    fn monochrome_packs_its_table() {
        let cam = crate::camera::nikon_d850();
        let colour = pack(
            &EditParams::default(),
            &cam,
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        assert!(colour.mono_lut.is_empty());
        let edit = EditParams {
            monochrome: Some(Monochrome::default()),
            ..Default::default()
        };
        let p = pack(&edit, &cam, SourceKind::Raw, DisplaySpace::Srgb);
        let params: &DevelopParams = bytemuck::from_bytes(&p.uniform);
        assert_eq!(p.mono_lut.len(), crate::spectral::GRID.pow(3));
        assert_eq!(params.mono, [1.0, crate::spectral::GRID as f32, 0.0, 0.0]);
        let unknown = |film: &str, light: &str| EditParams {
            monochrome: Some(Monochrome {
                film: film.into(),
                light: light.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(
            pack(
                &unknown("panchromatic", "candle"),
                &cam,
                SourceKind::Raw,
                DisplaySpace::Srgb
            )
            .mono_lut
            .is_empty(),
            "an unknown light is colour"
        );
        // A film that is no class is a stock; without its file it renders as the panchromatic class, its curve
        // left out, and the edit keeps naming it.
        let missing = pack(
            &unknown("hp5-plus", "daylight"),
            &cam,
            SourceKind::Raw,
            DisplaySpace::Srgb,
        );
        assert_eq!(missing.mono_lut, p.mono_lut);
        assert_eq!(missing.uniform, p.uniform);
        assert_eq!(
            serde_json::to_value(Monochrome::default()).unwrap(),
            serde_json::json!({ "film": "panchromatic", "filter": "none" })
        );
    }

    #[test]
    fn a_file_that_states_its_baseline_is_believed_over_the_stand_in() {
        let plain = crate::camera::nikon_d850();
        let mut declares = plain.clone();
        declares.baseline_exposure = Some(4.13); // Apple's ProRAW
        let gain = |cam: &crate::camera::CameraColor, k| {
            let p = pack(&EditParams::default(), cam, k, DisplaySpace::Srgb);
            (f32::from_le_bytes(p.uniform[12..16].try_into().unwrap()) as f64).log2()
        };
        assert!((gain(&plain, SourceKind::Raw) - BASELINE_EV).abs() < 1e-5);
        assert!((gain(&declares, SourceKind::Raw) - 4.13).abs() < 1e-5);
        assert!(gain(&declares, SourceKind::Developed).abs() < 1e-6);
    }

    /// Film rendering (module `film`) packs for a RAW, and gives way to black and white and to a developed
    /// file; halation's reach goes in the developer's lane; absent, it is left out of the sidecar.
    #[test]
    fn film_packs_for_a_raw_and_gives_way() {
        let cam = crate::camera::nikon_d850();
        let at = |edit: &EditParams, source| {
            bytemuck::pod_read_unaligned::<DevelopParams>(
                &pack(edit, &cam, source, DisplaySpace::Srgb).uniform,
            )
        };
        assert_eq!(at(&EditParams::default(), SourceKind::Raw).film, [0.0; 4]);
        let edit = EditParams {
            film: Some(Film {
                amount: 50.0,
                interlayer: 100.0,
                halation: 100.0,
                ..Default::default()
            }),
            grain: Some(Grain {
                amount: 50.0,
                layered: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let raw = at(&edit, SourceKind::Raw);
        assert_eq!(
            raw.film,
            [0.5, FILM_INTERLAYER as f32, HALATION_MAX as f32, 0.0]
        );
        assert!(raw.developer[1] > 0.0, "halation's reach");
        assert_eq!(raw.grain[3], 1.0, "a grain per dye layer");
        let developed = at(&edit, SourceKind::Developed);
        assert_eq!((developed.film, developed.grain[3]), ([0.0; 4], 0.0));
        let mono = at(
            &EditParams {
                monochrome: Some(Default::default()),
                ..edit.clone()
            },
            SourceKind::Raw,
        );
        assert_eq!((mono.film, mono.grain[3]), ([0.0; 4], 0.0));
        let neutral = at(
            &EditParams {
                film: None,
                ..edit.clone()
            },
            SourceKind::Raw,
        );
        assert_eq!(neutral.grain[3], 0.0, "one grain without film");
        // Left out until chosen, and an edit from before the fields reads them as off.
        let json = serde_json::to_value(EditParams {
            film: Some(Film::default()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            json["film"],
            serde_json::json!({ "amount": 100.0, "interlayer": 45.0 })
        );
        assert!(
            serde_json::to_value(EditParams::default())
                .unwrap()
                .get("film")
                .is_none()
        );
        let old: Grain = serde_json::from_str(r#"{"amount":40,"size":50}"#).unwrap();
        assert!(!old.layered);
    }

    /// A colour stock renders only when the caller provides it (`Provided::slide`), and then the per-channel
    /// curves, interlayer spread and halation have no part: the stock's table is packed for the edit's light.
    #[test]
    fn a_colour_stock_packs_only_when_provided() {
        let cam = crate::camera::nikon_d850();
        let file = crate::stock::StockFile::parse(include_bytes!(
            "../../testdata/synthetic-colour-stock.json"
        ))
        .unwrap();
        let slide = crate::slide::Slide::from_stock(&file).unwrap();
        let (meter, light) = crate::slide::stand_in_standards();
        let profile = slide.profile_sized(&meter, &light, 2);
        let provided = Provided {
            slide: Some(slide.model(&file.id, &file.name, &profile)),
            ..Default::default()
        };
        let edit = |stock: &str, light: &str| EditParams {
            film: Some(Film {
                amount: 80.0,
                stock: stock.into(),
                light: light.into(),
                halation: 50.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        let at = |e: &EditParams, source, with: &Provided| {
            let p = pack_with(e, &cam, source, DisplaySpace::Srgb, with);
            (
                bytemuck::pod_read_unaligned::<DevelopParams>(&p.uniform),
                p.slide_exposure,
            )
        };
        let (d, table) = at(&edit(&file.id, "daylight"), SourceKind::Raw, &provided);
        assert_eq!(d.film, [0.0; 4], "the stock's chain is its sheet's alone");
        assert_eq!((d.slide[0], d.slide[2], d.slide_tone[3]), (0.8, 2.0, 1.0));
        assert_eq!(
            d.slide_log_h,
            [
                profile.offsets[0],
                profile.offsets[1],
                profile.offsets[2],
                profile.scale
            ]
        );
        assert!(!table.is_empty());
        let (_, tungsten) = at(&edit(&file.id, "tungsten"), SourceKind::Raw, &provided);
        assert_ne!(table, tungsten, "the exposures follow the scene's light");
        // Not provided, another stock, a developed file: no table, and never the stock's uniform.
        for (e, source, with) in [
            (
                edit(&file.id, "daylight"),
                SourceKind::Raw,
                Provided::default(),
            ),
            (
                edit("another", "daylight"),
                SourceKind::Raw,
                provided.clone(),
            ),
            (
                edit(&file.id, "daylight"),
                SourceKind::Developed,
                provided.clone(),
            ),
        ] {
            let (d, table) = at(&e, source, &with);
            assert!(table.is_empty() && d.slide == [0.0; 4] && d.slide_tone == [0.0; 4]);
        }
    }

    /// A new edit starts at the owner's choice of defaults; an edit saved before, which has none of the new fields,
    /// keeps the rendering it had; Blacks and Whites move both points alike; a developed file is untouched.
    #[test]
    fn new_edits_start_at_the_cameras_points_and_old_ones_keep_theirs() {
        let camera = crate::camera::nikon_d850();
        let tone_of = |e: &EditParams, kind| {
            let p = pack(e, &camera, kind, DisplaySpace::Srgb);
            bytemuck::from_bytes::<DevelopParams>(&p.uniform).tone
        };
        let new = EditParams::default();
        let t = tone_of(&new, SourceKind::Raw);
        assert_eq!(
            (t[0], t[1]),
            (CAMERA_BLACK_EV as f32, CAMERA_WHITE_EV as f32)
        );
        let saved = serde_json::to_value(&new).unwrap();
        assert_eq!(serde_json::from_value::<EditParams>(saved).unwrap(), new);

        // An edit as saved before: process version 11, every field the tone had then, none of the new ones.
        let mut old_json = serde_json::to_value(&new).unwrap();
        old_json["processVersion"] = 11.into();
        let tone = old_json["tone"].as_object_mut().unwrap();
        for k in ["perChannel", "toWhite", "gamutMap"] {
            tone.remove(k);
        }
        let old: EditParams = serde_json::from_value(old_json.clone()).unwrap();
        assert_eq!(
            (
                old.process_version,
                old.tone.per_channel,
                old.tone.to_white,
                old.tone.gamut_map
            ),
            (11, 0.0, 0.0, 0.0)
        );
        // One stored without a version at all is from before too.
        old_json.as_object_mut().unwrap().remove("processVersion");
        assert_eq!(serde_json::from_value::<EditParams>(old_json).unwrap(), old);
        let t = tone_of(&old, SourceKind::Raw);
        assert_eq!(
            (t[0], t[1]),
            (DEFAULT_BLACK_EV as f32, DEFAULT_WHITE_EV as f32)
        );

        let mut moved = new.clone();
        moved.tone.black_ev -= 1.5;
        moved.tone.white_ev += 0.5;
        let t = tone_of(&moved, SourceKind::Raw);
        assert!(
            (t[0] - (CAMERA_BLACK_EV - 1.5) as f32).abs() < 1e-6
                && (t[1] - (CAMERA_WHITE_EV + 0.5) as f32).abs() < 1e-6
        );

        assert_eq!(
            tone_of(&new, SourceKind::Developed),
            tone_of(&old, SourceKind::Developed)
        );
    }
}
