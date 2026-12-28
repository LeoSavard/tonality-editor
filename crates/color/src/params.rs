// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Edit parameters as stored in `sc:Sidecar`: the model of an edit. Their packing into the develop uniform
//! buffer is `params/pack.rs`.

use serde::{Deserialize, Serialize};
use tonality_uniform::Uniform;

use crate::camera::{self, CameraColor};
use crate::mat::{self, M3};

/// The rendering an edit was made under. The core started where the full Tonalité stood, at 10. 11: Highlights
/// below zero keeps a bright region's texture (`light_uniform`), at the owner's decision for every edit, old
/// ones included; there are no older renderings to migrate from. 12: a RAW's Blacks and Whites at 0 sit on the
/// cameras' points (`CAMERA_POINTS_VERSION`); an edit from before keeps its version, and with it its points. 13: a
/// file's own tone map (Apple's ProRAW) is on unless the edit turns it off (`CAMERA_TONE_MAP_VERSION`); an edit
/// from before has it off, as its picture was made. 14: Clarity calibrated to the common range (`CLARITY_VERSION`);
/// an edit from before keeps the Clarity it was made with.
/// Bump it when the same stored edit would render a different picture, and say how an edit from before keeps its
/// own (docs/DESIGN.md, "Process version").
pub const PROCESS_VERSION: u32 = 14;

/// From this process version, a RAW's Blacks and Whites at 0 put black and white on `CAMERA_BLACK_EV` and
/// `CAMERA_WHITE_EV`; before it, on `DEFAULT_BLACK_EV` and `DEFAULT_WHITE_EV`. The sliders move both alike from
/// wherever they sit (`black_ev` and `white_ev` are slider positions), so an edit keeps its look under its own
/// version and a new one reads 0 at its start. A developed file's tones are its own (`display_tone`).
pub const CAMERA_POINTS_VERSION: u32 = 12;

/// From this process version, the tone map a file carries (`ProfileGainTableMap`: Apple's ProRAW) is applied unless
/// the edit says otherwise (`EditParams::camera_tone_map`); before it, it is not, as the decode then never applied
/// one. The owner's choice (2026-12-08): a switch saved with each photo, on for a new one.
pub const CAMERA_TONE_MAP_VERSION: u32 = 13;

/// From this process version, Clarity is calibrated to the common range (`Presence::clarity_gain`, the wide band
/// `CLARITY_WIDE_RADIUS` and `CLARITY_WIDE_EPS`, weighted to the midtones in `develop/local.wgsl`); before it, it
/// raises the band between `TEXTURE_RADIUS` and `CLARITY_RADIUS` in proportion, as it always had. The owner's
/// choice (2026-12-21): small values stay gentle, and the top of the slider reaches the strong, gritty look.
pub const CLARITY_VERSION: u32 = 14;

/// An edit stored without a process version is from before there were two sets of points.
fn unversioned() -> u32 {
    CAMERA_POINTS_VERSION - 1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct EditParams {
    /// The rendering this edit was made under, kept as it was saved (`PROCESS_VERSION`). A new edit is at the
    /// current one.
    #[serde(default = "unversioned")]
    pub process_version: u32,
    pub white_balance: WhiteBalance,
    pub exposure: Exposure,
    pub tone: Tone,
    pub mixer: Mixer,
    /// Global chroma gain, −100…100, 0 at default — the same OKLCh scale `MaskAdjustment.saturation` uses, as
    /// the baseline every mask's own saturation adds to (`DevelopParams.saturation`,
    /// `shaders/develop/masks.wgsl`'s `mask_start`). Left out of the serialized edit at 0, so an edit that
    /// never touches it keeps the ETag it already had.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub saturation: f64,
    /// Vibrance, −100…100: colourfulness raised (or lowered) the more, the less colourful a colour already is, in
    /// J, M, h on the scene's light before the tone curve (`develop/look.wgsl`, `jmh::scene_look`) — the look stage
    /// (docs/research/rendering-pipeline.md). Left out of the serialized edit at 0.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub vibrance: f64,
    /// The working space's red, green and blue turned in hue and made stronger or weaker: one white-keeping 3×3
    /// folded into the camera's matrix (`jmh::primaries_matrix`), so it costs the GPU nothing. Absent is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub primaries: Option<Primaries>,
    /// Film rendering instead of the neutral one (DESIGN.md §7, "Colour film"; module `film`), for a RAW. Absent
    /// means neutral, and is left out of the serialized edit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub film: Option<Film>,
    /// Black and white, as a film type sees the light (DESIGN.md §7, "Black and white"): absent is colour, and
    /// is left out of the serialized edit. Takes the place of film rendering when both are set.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub monochrome: Option<Monochrome>,
    /// Film grain (DESIGN.md §7, "Grain"), in colour or black and white, from a RAW or a developed file. Absent
    /// is none, and is left out of the serialized edit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub grain: Option<Grain>,
    pub detail: Detail,
    /// Absent means off: photos edited before this field existed render unchanged. See DESIGN.md §15.
    pub lens: Option<Lens>,
    /// Crop, straighten, keystone and turns, after lens correction (`crate::geometry`). Absent means none, and
    /// is left out of the serialized edit so every edit made before it keeps its ETag.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub geometry: Option<crate::geometry::Geometry>,
    /// Adjustments through masks, at most `MAX_MASKS`. Left out of the serialized edit when empty, so an edit
    /// without masks keeps the ETag — and the history ids and export records keyed by it — it always had.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MaskAdjustment>>", optional))]
    pub masks: Vec<MaskAdjustment>,
    /// A lens blur by distance, from the depth mask (module `depth`; DESIGN.md §15, "Depth effects"). Absent is
    /// none, and is left out of the serialized edit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lens_blur: Option<LensBlur>,
    /// Haze by distance, from the depth mask (module `depth`): −100 takes it away, 100 adds it; 0, left out of
    /// the serialized edit, is none.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub haze: f64,
    /// Colour grading wheels (DESIGN.md §7, "Colour grading"): a colour and a lightness for the shadows,
    /// midtones and highlights, and one for all of it. Absent, and left out of the serialized edit, is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color_grading: Option<ColorGrading>,
    /// The channels' tool (`crate::channels`): each channel fed by another or turned off, on the finished picture
    /// or on a RAW's photosites, over a background colour. Absent, and left out of the serialized edit, is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub channels: Option<crate::channels::Channels>,
    /// Texture and Clarity (DESIGN.md §7, "Local contrast"): fine and middle detail in log luminance, raised or
    /// lowered against an edge-preserving base. Absent, and left out of the serialized edit, is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub presence: Option<Presence>,
    /// Heal, clone and red-eye spots (DESIGN.md §15, "Retouch"), applied in order to the photo before anything
    /// else. Empty, and left out of the serialized edit, is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Spot>>", optional))]
    pub spots: Vec<Spot>,
    /// The camera profile to render with (DESIGN.md §7, "Camera profiles"): `FILE_PROFILE` for the one the
    /// photo's file carries (`CameraColor::profile`); absent, and left out of the serialized edit, for the camera
    /// matrices alone, as before profiles existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub camera_profile: Option<String>,
    /// Purple and green fringes taken out (DESIGN.md §15, "Defringe"). Absent, and left out of the serialized edit,
    /// is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub defringe: Option<Defringe>,
    /// A 3D LUT applied after develop as a look (DESIGN.md §15, "3D LUTs"). Absent, and left out of the
    /// serialized edit, is none. A build without the `luts` module keeps it and renders without it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lut: Option<crate::lut::LookLut>,
    /// The photo is a film negative to invert (DESIGN.md §7, "Negatives"). Absent, and left out of the serialized
    /// edit, is a positive.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub negative: Option<Negative>,
    /// The tone map the photo's file carries (Apple's ProRAW), on or off. Absent, and left out of the serialized
    /// edit, is what the edit's process version says (`camera_tone_map`). Nothing for a file without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub camera_tone_map: Option<bool>,
}

/// Local contrast at two scales and haze, each −100…100. Texture: 0 leaves the picture alone, 100 doubles the band's
/// contrast in stops, −100 removes it. Clarity: as its process version says (`CLARITY_VERSION`, `clarity_gain`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Presence {
    /// Fine detail: what lies within `TEXTURE_RADIUS` of the long edge, of up to about a fifth of a stop.
    pub texture: f64,
    /// Middle detail, the midtones' above all: from process version 14, between `TEXTURE_RADIUS` and
    /// `CLARITY_WIDE_RADIUS`, of up to about three quarters of a stop, raised; lowered against the edge-preserving band
    /// (`CLARITY_RADIUS`). Before, the edge-preserving band both ways.
    pub clarity: f64,
    /// Haze, by the dark channel prior (DESIGN.md §7, "Dehaze"): 100 removes what the prior finds, −100 doubles
    /// it. Works without the depth model; the Depth section's Haze is the same air with distance from the model.
    pub dehaze: f64,
}

/// The texture band's guided-filter radius and ε (in log₂ units squared): detail finer than this share of the
/// long edge, and gentler than √ε stops, is the band; anything stronger is an edge and kept as it is.
pub const TEXTURE_RADIUS: f64 = 0.003;
pub const TEXTURE_EPS: f64 = 0.04;
/// The edge-preserving middle band's: out to this share of the long edge, gentler than √ε stops. Clarity's band
/// before process version 14, and from it Clarity's below zero; the light controls' base at any version
/// (`local_detail`).
pub const CLARITY_RADIUS: f64 = 0.025;
pub const CLARITY_EPS: f64 = 0.25;
/// Clarity's wide band above zero, from process version 14: further out, and a larger ε, so moderate edges —
/// a cloud's rim, a clump of leaves against the next — count as detail and are raised with it.
pub const CLARITY_WIDE_RADIUS: f64 = 0.03;
pub const CLARITY_WIDE_EPS: f64 = 0.5;
/// Clarity +100's gain on its band from process version 14: the band's contrast in stops is multiplied by one
/// more than this.
pub const CLARITY_GAIN_MAX: f64 = 2.5;
/// The response curve's slope at 0, as a share of the straight line's: below one, small values stay gentle.
pub const CLARITY_GAIN_LINEAR: f64 = 0.5;

impl Presence {
    /// The uniform's `local` for an edit at `process_version`: x Texture's change in contrast (−1…1); y
    /// Clarity's gain on its band (`clarity_gain`); z 0 when both are at rest, else 1 for Clarity before
    /// `CLARITY_VERSION` and 2 from it; w Dehaze (−1…1).
    pub fn uniform(p: Option<&Presence>, process_version: u32) -> [f32; 4] {
        let Some(p) = p else { return [0.0; 4] };
        let unit = |v: f64| v.clamp(-100.0, 100.0) / 100.0;
        let (t, c) = (unit(p.texture), unit(p.clarity));
        if t == 0.0 && c == 0.0 {
            return [0.0, 0.0, 0.0, unit(p.dehaze) as f32];
        }
        if process_version < CLARITY_VERSION {
            return [t as f32, c as f32, 1.0, unit(p.dehaze) as f32];
        }
        [
            t as f32,
            Self::clarity_gain(c) as f32,
            2.0,
            unit(p.dehaze) as f32,
        ]
    }

    /// Clarity's gain on its band from process version 14, for `c` = Clarity / 100: the band's contrast in stops
    /// is multiplied by 1 + gain. The response r = c · (λ + (1 − λ)·|c|), λ = `CLARITY_GAIN_LINEAR`, is odd,
    /// rises with c, and is gentle near 0; above zero it is scaled to `CLARITY_GAIN_MAX` on the wide band, below
    /// it reaches −1 at −100, which takes the edge-preserving band away.
    pub fn clarity_gain(c: f64) -> f64 {
        let c = c.clamp(-1.0, 1.0);
        let r = c * (CLARITY_GAIN_LINEAR + (1.0 - CLARITY_GAIN_LINEAR) * c.abs());
        if c > 0.0 { CLARITY_GAIN_MAX * r } else { r }
    }
}

/// The furthest local contrast moves a pixel, in stops, approached smoothly (`develop/local.wgsl`'s `LOCAL_LIMIT`).
pub const LOCAL_LIMIT: f64 = 1.5;
/// Clarity's midtone weight from process version 14 (`develop/local.wgsl`, which this mirrors): it fades in over
/// this many stops above black, and out over `CLARITY_HIGHLIGHT_RAMP` below white.
pub const CLARITY_SHADOW_RAMP: f64 = 2.5;
pub const CLARITY_HIGHLIGHT_RAMP: f64 = 1.5;
/// A developed file's black and white for that weight, in stops from grey: its white is 1 in linear light.
pub const CLARITY_DEVELOPED_RANGE: [f64; 2] = [-6.0, 2.47];

/// Texture and Clarity's change to one pixel, in stops, as `local_contrast` in `develop/local.wgsl` makes it (the
/// shader's mirror, for tests and for the phone's develop): `l` the source's log₂ luminance (Rec.2020 weights,
/// floored at 2⁻¹²), `exposed` the same of the pixel as develop has it when Clarity acts (after white balance,
/// exposure and the camera matrix), `coef` the map's first layer at the pixel (the texture band's a and b, then the
/// edge-preserving band's), `wide` its second (the wide band's a and b), `local` the uniform's
/// (`Presence::uniform`) and `range` black and white in stops from grey (a RAW's `DevelopParams::tone` x and y; a
/// developed file's `CLARITY_DEVELOPED_RANGE`). The pixel is multiplied by 2 to the result.
pub fn local_contrast_stops(
    l: f64,
    exposed: f64,
    coef: [f64; 4],
    wide: [f64; 2],
    local: [f32; 4],
    range: [f64; 2],
) -> f64 {
    let (t, c) = (local[0] as f64, local[1] as f64);
    let fine = coef[0] * l + coef[1];
    let mid = coef[2] * l + coef[3];
    let delta = if local[2] > 1.5 {
        let wide_base = wide[0] * l + wide[1];
        let band = if c > 0.0 {
            fine - wide_base
        } else {
            fine - mid
        };
        let level = exposed - 0.18f64.log2() - (l - wide_base);
        let smooth = |a: f64, b: f64, x: f64| {
            let u = ((x - a) / (b - a)).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        let weight = smooth(range[0], range[0] + CLARITY_SHADOW_RAMP, level)
            * (1.0 - smooth(range[1] - CLARITY_HIGHLIGHT_RAMP, range[1], level));
        t * (l - fine) + c * weight * band
    } else {
        t * (l - fine) + c * (fine - mid)
    };
    LOCAL_LIMIT * (delta / LOCAL_LIMIT).tanh()
}

/// One grading wheel: a colour to push toward and how far, and a lightness change.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct GradeWheel {
    /// Degrees, 0…360, around OKLCh's hue circle (0 a pinkish red, about 140 green, 265 blue).
    pub hue: f64,
    /// 0…100: how far toward that hue, up to `GRADE_CHROMA` in OKLab chroma.
    pub saturation: f64,
    /// −100…100: lighter or darker, up to `GRADE_LIGHTNESS` in OKLab lightness.
    pub luminance: f64,
}

/// Colour grading: the picture's tonal ranges each pushed toward a colour, after the tone map and the mixer,
/// in OKLab — so a wheel's colour moves chroma only, never lightness, and its luminance moves lightness only.
/// The three ranges are smooth weights over lightness that always sum to one.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct ColorGrading {
    pub shadows: GradeWheel,
    pub midtones: GradeWheel,
    pub highlights: GradeWheel,
    /// Everywhere, whatever the lightness.
    pub global: GradeWheel,
    /// 0…100: how much the ranges overlap; 50 is the default.
    pub blending: f64,
    /// −100…100: where shadows give way to highlights; negative favours the highlights (the split moves
    /// darker), positive the shadows.
    pub balance: f64,
}

impl Default for ColorGrading {
    fn default() -> Self {
        Self {
            shadows: GradeWheel::default(),
            midtones: GradeWheel::default(),
            highlights: GradeWheel::default(),
            global: GradeWheel::default(),
            blending: 50.0,
            balance: 0.0,
        }
    }
}

/// The furthest a wheel at 100 moves OKLab chroma: about what separates a neutral from a clearly tinted grey.
pub const GRADE_CHROMA: f64 = 0.06;
/// The furthest a wheel's luminance at ±100 moves OKLab lightness.
pub const GRADE_LIGHTNESS: f64 = 0.15;

impl ColorGrading {
    /// The uniform's four wheels (a, b and lightness shifts) and its split (on, crossover lightness, overlap
    /// exponent): what `develop/grading.wgsl` takes. All zero when every wheel is at rest.
    pub fn uniform(g: Option<&ColorGrading>) -> ([[f32; 4]; 4], [f32; 4]) {
        let Some(g) = g else {
            return ([[0.0; 4]; 4], [0.0; 4]);
        };
        let wheel = |w: &GradeWheel| {
            let c = w.saturation.clamp(0.0, 100.0) / 100.0 * GRADE_CHROMA;
            let h = w.hue.to_radians();
            [
                (c * h.cos()) as f32,
                (c * h.sin()) as f32,
                (w.luminance.clamp(-100.0, 100.0) / 100.0 * GRADE_LIGHTNESS) as f32,
                0.0,
            ]
        };
        let wheels = [
            wheel(&g.shadows),
            wheel(&g.midtones),
            wheel(&g.highlights),
            wheel(&g.global),
        ];
        let on = wheels.iter().any(|w| w.iter().any(|v| *v != 0.0));
        // The crossover in OKLab lightness, 0.5 at balance 0; the overlap exponent from 2 (narrow) to 0.5 (wide).
        let mid = 0.5 - g.balance.clamp(-100.0, 100.0) / 100.0 * 0.25;
        let q = 2.0 * 0.25f64.powf(g.blending.clamp(0.0, 100.0) / 100.0);
        (wheels, [on as u8 as f32, mid as f32, q as f32, 0.0])
    }
}

/// What a spot does.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum SpotKind {
    /// The source's texture, its light matched to the target's surroundings (gradient-domain cloning).
    #[default]
    Heal,
    /// The source as it is.
    Clone,
    /// A red pupil's red taken down to its green and blue.
    RedEye,
}

/// One retouch spot. Positions are in the photo as the masks are — oriented, before lens correction — as fractions
/// of its width and height; the radius is a share of the long edge.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Spot {
    pub kind: SpotKind,
    /// The place retouched.
    pub at: [f64; 2],
    /// Where heal and clone take from (unused by red eye).
    pub from: [f64; 2],
    pub radius: f64,
    /// 0…100: how much of the radius the edge fades over.
    pub feather: f64,
    /// 0…100.
    pub opacity: f64,
}

impl Default for Spot {
    fn default() -> Self {
        Self {
            kind: SpotKind::Heal,
            at: [0.5, 0.5],
            from: [0.6, 0.5],
            radius: 0.02,
            feather: 0.0,
            opacity: 100.0,
        }
    }
}

/// A film negative photographed or scanned: inverted by its density. A negative's transmittance T at a point is
/// 10^−D, and above its base the density is γ·log₁₀ of the exposure it had (the straight line of its
/// characteristic curve) — so the scene's light, per channel, is (T_base / T)^(1/γ). Dividing by the base removes
/// the orange mask and the light it was lit by exactly; γ undoes the film's contrast. Develop subtracts the base's
/// own level, so unexposed film is black, and scales grey into place (`NEGATIVE_SCALE`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Negative {
    /// The film base's camera RGB, as the photo holds it: an unexposed part of the film (its rebate, between frames).
    pub base: [f64; 3],
    /// The film's contrast, the slope of its characteristic curve: about 0.6 for colour negative.
    pub gamma: f64,
}

impl Default for Negative {
    fn default() -> Self {
        Self {
            base: [1.0; 3],
            gamma: 0.6,
        }
    }
}

/// What multiplies the inverted exposure above the base's (`(T_base / T)^(1/γ) − 1`) to put a typical negative's grey
/// near 0.18: grey sits about two decades of exposure above the film's threshold, 10^2 in those units.
pub const NEGATIVE_SCALE: f64 = 0.0018;

impl Negative {
    /// The uniform's `negative`: the base and 1/γ; zero when there is none.
    pub fn uniform(n: Option<&Negative>) -> [f32; 4] {
        let Some(n) = n else { return [0.0; 4] };
        [
            n.base[0].max(1e-6) as f32,
            n.base[1].max(1e-6) as f32,
            n.base[2].max(1e-6) as f32,
            (1.0 / n.gamma.clamp(0.2, 3.0)) as f32,
        ]
    }

    /// A camera colour of the negative inverted, as develop inverts it: what the eyedropper reads back.
    pub fn invert(&self, c: [f64; 3]) -> [f64; 3] {
        let g = 1.0 / self.gamma.clamp(0.2, 3.0);
        std::array::from_fn(|k| {
            ((self.base[k].max(1e-6) / c[k].max(1e-6 * self.base[k].max(1e-6))).powf(g) - 1.0)
                .max(0.0)
                * NEGATIVE_SCALE
        })
    }
}

/// `EditParams::camera_profile` for the profile the photo's own file carries.
pub const FILE_PROFILE: &str = "file";

/// The camera profile pass's uniform (`client/profile.wgsl`, 96 bytes). Its WGSL declaration,
/// `shaders/uniforms/profile_params.wgsl`, is generated from this struct (`tonality-uniform`).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct ProfileParams {
    /// White-balanced camera RGB → linear ProPhoto RGB (D50): the profile's forward matrix, as develop's matrix
    /// carries it, taken on into the space the DNG specification applies its tables in.
    #[uniform(wgsl = "mat3x3f")]
    pub to_prophoto: [[f32; 4]; 3],
    #[uniform(wgsl = "mat3x3f")]
    pub from_prophoto: [[f32; 4]; 3],
    /// The camera multipliers develop applies (`DevelopParams::wb_mul`); w unused.
    pub wb: [f32; 4],
    /// The HueSatMap's hue, saturation and value divisions (0 for none), and 1 when its values are sRGB-spaced.
    pub hue_sat: [u32; 4],
    /// The LookTable's, likewise.
    pub look: [u32; 4],
    /// x: the exposure the LookTable applies at — the file's BaselineExposure and the person's exposure, as the DNG
    /// specification has it; y: develop's own (`DevelopParams::exposure`), which the input already carries; z, w
    /// unused.
    pub exposure: [f32; 4],
}

/// What the camera profile pass needs: its uniform and its two tables, four floats an entry (hue shift, saturation
/// scale, value scale, unused), saturation fastest, then hue, then value — a 3D texture's order.
#[derive(Clone, Debug)]
pub struct ProfilePass {
    pub uniform: Vec<u8>,
    pub hue_sat: Vec<f32>,
    pub look: Vec<f32>,
}

/// Axial chromatic aberration: a lens focuses the colours at slightly different distances, so beside a high-contrast
/// edge one colour is sharp and another blurred, and a fringe of that colour shows — purple (blue and red out of
/// focus) or green. The fringe's signature is the pair: a fringe hue *and* a steep luminance edge within a few
/// pixels. Pixels with both are taken toward neutral at their own luminance; a purple flower, with no edge in
/// reach, keeps its colour.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Defringe {
    /// 0…100.
    pub purple: f64,
    /// The purple hues taken, OKLab hue in degrees, from and to.
    pub purple_hue: [f64; 2],
    pub green: f64,
    pub green_hue: [f64; 2],
}

impl Default for Defringe {
    fn default() -> Self {
        Self {
            purple: 0.0,
            purple_hue: [280.0, 345.0],
            green: 0.0,
            green_hue: [120.0, 165.0],
        }
    }
}

/// How far from an edge a fringe reaches, as a share of the long edge (a few pixels of a 24 MP frame), and the
/// contrast across that reach, in stops, that counts as an edge — from its start to full.
pub const FRINGE_REACH: f64 = 0.0008;
pub const FRINGE_EDGE_STOPS: [f64; 2] = [0.7, 1.5];

/// The defringe pass's uniform (`client/defringe.wgsl`, 144 bytes). Its WGSL declaration,
/// `shaders/uniforms/defringe_params.wgsl`, is generated from this struct (`tonality-uniform`).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct DefringeParams {
    /// Develop's matrix and its inverse: white-balanced camera RGB ↔ linear Rec.2020, where hue is judged.
    #[uniform(wgsl = "mat3x3f")]
    pub cam_to_work: [[f32; 4]; 3],
    #[uniform(wgsl = "mat3x3f")]
    pub work_to_cam: [[f32; 4]; 3],
    /// Develop's camera multipliers; w unused.
    pub wb: [f32; 4],
    /// Amount (0…1) and the hue band (radians, from and to); w unused.
    pub purple: [f32; 4],
    pub green: [f32; 4],
    /// x: the reach as a share of the long edge; y, z: the edge's contrast in stops, from and to; w: the whole
    /// frame's long edge in pixels, 0 to take the texture's.
    pub reach: [f32; 4],
}

impl Defringe {
    /// The pass's uniform for this edit's develop uniform, or `None` when there is nothing to do.
    pub fn uniform(d: Option<&Defringe>, develop: &DevelopParams) -> Option<Vec<u8>> {
        let d = d.filter(|d| d.purple > 0.0 || d.green > 0.0)?;
        let cam: M3 =
            std::array::from_fn(|r| std::array::from_fn(|c| develop.cam_to_work[c][r] as f64));
        let band = |amount: f64, hue: [f64; 2]| {
            [
                (amount.clamp(0.0, 100.0) / 100.0) as f32,
                hue[0].to_radians() as f32,
                hue[1].to_radians() as f32,
                0.0,
            ]
        };
        let u = DefringeParams {
            cam_to_work: develop.cam_to_work,
            work_to_cam: to_mat3(&mat::inverse(&cam)),
            wb: [develop.wb_mul[0], develop.wb_mul[1], develop.wb_mul[2], 0.0],
            purple: band(d.purple, d.purple_hue),
            green: band(d.green, d.green_hue),
            reach: [
                FRINGE_REACH as f32,
                FRINGE_EDGE_STOPS[0] as f32,
                FRINGE_EDGE_STOPS[1] as f32,
                0.0,
            ],
        };
        Some(bytemuck::bytes_of(&u).to_vec())
    }
}

/// A lens blur by distance: how far it reaches, where the focus is, and how deep the sharp band around it is.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct LensBlur {
    /// 0–100: the blur at the farthest from the focus, up to `crate::depth::MAX_BLUR` of the long edge.
    pub amount: f64,
    /// 0–100: the distance in focus, as the depth mask reads it (0 farthest, 100 nearest).
    pub focus: f64,
    /// 0–100: how much of the depth range around the focus stays sharp.
    pub range: f64,
}

impl Default for LensBlur {
    fn default() -> Self {
        Self {
            amount: 50.0,
            focus: 100.0,
            range: 10.0,
        }
    }
}

impl Default for EditParams {
    fn default() -> Self {
        Self {
            process_version: PROCESS_VERSION,
            white_balance: WhiteBalance::default(),
            exposure: Exposure::default(),
            tone: Tone::default(),
            mixer: Mixer::default(),
            saturation: 0.0,
            vibrance: 0.0,
            primaries: None,
            film: None,
            monochrome: None,
            grain: None,
            detail: Detail::default(),
            lens: None,
            geometry: None,
            masks: Vec::new(),
            lens_blur: None,
            haze: 0.0,
            color_grading: None,
            channels: None,
            presence: None,
            spots: Vec::new(),
            camera_profile: None,
            defringe: None,
            lut: None,
            negative: None,
            camera_tone_map: None,
        }
    }
}

impl EditParams {
    /// Whether the tone map a file carries is applied: as the edit says, else on from `CAMERA_TONE_MAP_VERSION`
    /// and off for an edit from before.
    pub fn camera_tone_map(&self) -> bool {
        self.camera_tone_map
            .unwrap_or(self.process_version >= CAMERA_TONE_MAP_VERSION)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum WhiteBalanceMode {
    #[default]
    AsShot,
    Custom,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct WhiteBalance {
    pub mode: WhiteBalanceMode,
    pub temperature_k: f64,
    pub tint: f64,
}

impl Default for WhiteBalance {
    fn default() -> Self {
        Self {
            mode: WhiteBalanceMode::AsShot,
            temperature_k: 5500.0,
            tint: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Exposure {
    pub ev: f64,
}

/// The baseline this rendering applies, in stops. A developed file gets none — its maker already placed its
/// grey. The **file's own** `BaselineExposure` is preferred to `BASELINE_EV`, because one is data the maker
/// wrote down and the other is a measured stand-in for files that did not: Apple's ProRAW says 4.13 where the
/// stand-in says 1.15, and three stops is the whole picture. A mosaic DNG states one where a linear DNG does, or
/// Tonalité's phone made it (`tonality_raw::linear_dng::stated_by_tonalite`); other makers' mosaics take the stand-in.
fn baseline_for(camera: &crate::camera::CameraColor, developed: bool) -> f64 {
    if developed {
        return 0.0;
    }
    camera.baseline_exposure.unwrap_or(BASELINE_EV)
}

/// Where a correctly exposed capture puts middle grey, in stops below sensor saturation, against the `0.18`
/// the tone curve assumes. Measured against the cameras' own JPEGs: median 1.15 stops over 196 files, 11
/// bodies, 14 lenses, four brands, and flat across scene brightness (`docs/history/ROADMAP.md`, "Middle grey sat a
/// stop below where the curve assumes").
///
/// One number for every camera, deliberately. Per body the median ran from 0.86 (Sony ZV-1) to 1.52 (Nikon
/// D5), which looks like an argument for a table — but the spread *within* a body is 0.17…0.45, nearly the
/// same size, and it does not follow the exposure program either (manual 0.39, aperture-priority 0.35,
/// program AE 0.44). So a per-model number would be fitting one photographer's habits as much as a camera's
/// behaviour. A table is what DNG's `BaselineExposure` is for, and is worth building when evidence from more
/// than one library asks for it.
pub const BASELINE_EV: f64 = 1.15;

/// A take from the phone's camera developed to scene-linear BT.2020 at HLG's scale (`tonality_capture`, the
/// phone's `Capture`): diffuse white, 1 after the camera's gain, lands at E = 0.2647, 75 % signal (ITU-R BT.2408).
pub const CAPTURE_SCALE: f64 = 0.2647;

impl Default for Exposure {
    fn default() -> Self {
        Self { ev: 0.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Tone {
    pub black_ev: f64,
    pub white_ev: f64,
    pub contrast: f64,
    /// Control points over display-encoded values, `[x, y]` in 0…1. Manually drawn only, as of
    /// `PROCESS_VERSION` 2 — Highlights and Shadows are `highlights`/`shadows` below, not points in here.
    pub curve: Vec<[f64; 2]>,
    /// −100…100 each: a smooth additive bump on top of `curve` (`spline::tone_curve_lut`), not a point in it,
    /// so drawing a custom curve can never have a slider silently steal or move one of its points.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub highlights: f64,
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub shadows: f64,
    /// 0–100: where the curves act (docs/research/colour-system.md). 0, the rendering since the start, is each
    /// pixel's luminance: its colour ratios kept, so contrast never adds colour and a bright colour never turns
    /// white. 100 is R, G and B apart with the hue held — the largest and smallest channel through the curves,
    /// the middle one placed between them where it was — so contrast adds colour and bright colours run to
    /// white, as a camera's or most raw developers' curves do. Between, a blend. A RAW only. Absent is 0 (an edit
    /// saved before it existed); a new edit starts at `NEW_PER_CHANNEL`.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub per_channel: f64,
    /// 0–100: the bright tones' colour taken toward neutral at their own luminance — so toward white — the more
    /// the nearer white they are (from the middle of the encoded range up). A RAW only. Absent is 0; a new edit
    /// starts at `NEW_TO_WHITE`.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub to_white: f64,
    /// 0–100: how colours beyond the display meet its edge. 0, the rendering since the start, clips each channel at
    /// the display's ceiling. Above 0, colourfulness is compressed toward the display's edge at constant lightness
    /// and hue in J, M, h (`jmh::gamut_map`): a soft knee from `1 − 0.25 × amount` of the way to the edge, so at 100
    /// from three quarters of it, as in the owner's A/B (docs/research/rendering-pipeline.md). A saturated light
    /// keeps its hue instead of turning as one channel clips. A RAW only. Absent is 0, and a new edit starts there too
    /// (the owner, 2026-12-08: "Out-of-gamut colour should be at Clip by default"); it started at 100 before.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub gamut_map: f64,
}

/// Where the default tone curve puts black and white, in stops from middle grey. The Blacks and Whites sliders
/// are offsets from these (the web app's `view.blacks` / `view.whites` mirror them).
pub const DEFAULT_BLACK_EV: f64 = -8.0;
/// What `whiteEv` a new edit starts at: the stops above middle grey that render as display white. Sensor
/// saturation sits **3.63 stops** over the grey `BASELINE_EV` places it at (IQR 3.48…3.81 across the
/// 196-file survey), so this is where a blown highlight renders as white instead of as light grey. It was
/// 4.5 — `0.18 × 2^4.5`, four times saturation — and the measured consequence was that **nothing in a render
/// reached white at all**: 0 of 196 frames held a single pixel there (`docs/history/ROADMAP.md`).
pub const DEFAULT_WHITE_EV: f64 = 3.63;

/// Where a RAW's black and white sit at Blacks and Whites 0 from `CAMERA_POINTS_VERSION`, in stops from middle grey: the tone curve the cameras
/// draw, fitted to their median curve over the owner's library with a blown highlight kept at white (black −5.8,
/// white 4.65: as sliders on the old points, Blacks −73 and Whites −51). Chosen with the tone pad at
/// `NEW_PER_CHANNEL`, `NEW_TO_WHITE` and Out-of-gamut colour at 100, by the owner's blind A/B of the defaults a
/// new photo starts with (2026-11-30, 11 photos, 33 pairs): that start against the rendering before, 8 to 3; against
/// the same points with the pad at its corner, 6 to 3, 2 the same (docs/research/rendering-pipeline.md).
pub const CAMERA_BLACK_EV: f64 = -5.8;
/// See `CAMERA_BLACK_EV`.
pub const CAMERA_WHITE_EV: f64 = 4.65;
/// The tone pad's X and Y a new edit starts at: the cameras' average (docs/research/rendering-pipeline.md).
pub const NEW_PER_CHANNEL: f64 = 50.0;
/// See `NEW_PER_CHANNEL`.
pub const NEW_TO_WHITE: f64 = 25.0;

/// The shoulder the rendering has above middle grey (`develop/tone.wgsl` mirrors it), chosen from pictures against orders 2 and 4
/// (`docs/history/ROADMAP.md`, "Tone curve above middle grey"): 2 gives most of the straight segment away, 4 buys
/// another half stop of it and flattens the last stops almost completely.
pub const SHOULDER_ORDER: f64 = 3.0;

impl Default for Tone {
    fn default() -> Self {
        Self {
            black_ev: DEFAULT_BLACK_EV,
            white_ev: DEFAULT_WHITE_EV,
            contrast: 1.0,
            curve: vec![[0.0, 0.0], [1.0, 1.0]],
            highlights: 0.0,
            shadows: 0.0,
            // A new edit's start (`CAMERA_BLACK_EV`); a field absent from a saved edit is 0, so the edits saved
            // before keep the rendering they had.
            per_channel: NEW_PER_CHANNEL,
            to_white: NEW_TO_WHITE,
            gamut_map: 0.0,
        }
    }
}

impl Tone {
    /// A RAW's black and white in stops from middle grey, before a stock moves black: the sliders' positions
    /// (`black_ev`, `white_ev`) from the points the edit's process version puts at 0 (`CAMERA_POINTS_VERSION`).
    pub fn points(&self, process_version: u32) -> (f64, f64) {
        if process_version >= CAMERA_POINTS_VERSION {
            (
                self.black_ev - DEFAULT_BLACK_EV + CAMERA_BLACK_EV,
                self.white_ev - DEFAULT_WHITE_EV + CAMERA_WHITE_EV,
            )
        } else {
            (self.black_ev, self.white_ev)
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct MixerBand {
    pub hue: f64,
    pub saturation: f64,
    pub luminance: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Mixer {
    pub red: MixerBand,
    pub orange: MixerBand,
    pub yellow: MixerBand,
    pub green: MixerBand,
    pub aqua: MixerBand,
    pub blue: MixerBand,
    pub purple: MixerBand,
    pub magenta: MixerBand,
    /// Where the edit's bands act (the global mixer's; a mask layer's follows it). Absent (false), the mixer since
    /// the start: in OKLab, after the tone curve. True: in J, M, h on the scene's light, before the tone curve — the
    /// look stage (docs/research/rendering-pipeline.md), so a band's change holds through exposure and contrast.
    /// The editor sets it when a photo's mixer is first moved from nothing; an edit that already had mixer values
    /// keeps them as they were. A RAW only: a developed file's mixer is always the first.
    #[serde(skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub scene: bool,
}

/// Primaries, −100…100 each: a primary's hue turned up to `PRIMARY_HUE_DEGREES` either way, its strength scaled
/// from ×(1 − `PRIMARY_STRENGTH`) to ×(1 + `PRIMARY_STRENGTH`).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Primaries {
    pub red_hue: f64,
    pub red_saturation: f64,
    pub green_hue: f64,
    pub green_saturation: f64,
    pub blue_hue: f64,
    pub blue_saturation: f64,
}

pub const PRIMARY_HUE_DEGREES: f64 = 20.0;
pub const PRIMARY_STRENGTH: f64 = 0.5;

impl Mixer {
    pub fn bands(&self) -> [MixerBand; 8] {
        [
            self.red,
            self.orange,
            self.yellow,
            self.green,
            self.aqua,
            self.blue,
            self.purple,
            self.magenta,
        ]
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Detail {
    pub sharpen_amount: f64,
    pub sharpen_radius: f64,
    pub sharpen_iterations: u32,
    pub denoise_luminance: f64,
    pub denoise_chroma: f64,
}

impl Default for Detail {
    fn default() -> Self {
        Self {
            sharpen_amount: 0.0,
            sharpen_radius: 1.0,
            sharpen_iterations: 10,
            denoise_luminance: 0.0,
            denoise_chroma: 0.0,
        }
    }
}

/// Film grain: the exposure each spot of the picture got, made to flicker the way silver halide's grains,
/// developed or not, make it; the tone curve then takes it, so grain is strongest in the midtones, fades into
/// the deep shadows and the clipped highlights, and grows with contrast, as a harder paper grade shows more of
/// it. Its size is measured on a 35 mm frame, so it is the same share of the picture at every resolution; where
/// a grain is smaller than a pixel, pixels average it out (Selwyn's law) as they would a scan's.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Grain {
    /// 0–100: at 100, a grain's exposure varies by `GRAIN_STOPS` (one standard deviation) in the densest
    /// parts of the negative.
    pub amount: f64,
    /// 0–100: the grain's size on a 35 mm frame (`Grain::microns`), 5 µm to 40 µm.
    pub size: f64,
    /// In colour film rendering (module `film`), a grain of its own in each dye layer — red, green and blue each
    /// flickering independently, each by its own layer's density — as colour film's three emulsions are grained
    /// apart. Off (and absent, so an edit made before it keeps its grain) is one grain for all three, as black
    /// and white has and a print is left with.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub layered: bool,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            amount: 40.0,
            size: 50.0,
            layered: false,
        }
    }
}

impl Grain {
    /// The grain's size on a 35 mm frame, in µm: 5 at size 0, doubling every third of the slider to 40.
    pub fn microns(&self) -> f64 {
        5.0 * 8f64.powf(self.size.clamp(0.0, 100.0) / 100.0)
    }

    /// `DevelopParams.grain`: the standard deviation in stops (0 is none) and the grain's size as a share of
    /// the frame's long edge.
    pub fn uniform(grain: Option<&Grain>) -> [f32; 4] {
        match grain.filter(|g| g.amount > 0.0) {
            Some(g) => [
                (g.amount.min(100.0) / 100.0 * GRAIN_STOPS) as f32,
                (g.microns() / FRAME_MICRONS) as f32,
                0.0,
                0.0,
            ],
            None => [0.0; 4],
        }
    }
}

/// Film rendering (module `film`): each of red, green and blue goes through the characteristic curve on its own,
/// as a colour film's three emulsion layers each have their own, instead of one curve on luminance with hue held.
/// That is what makes highlights fade toward white and lifts midtone saturation the way film does. Before the
/// curves, each layer's development holds its neighbours back (interlayer effects, from the inhibitors couplers
/// release), modelled as a spread in log exposure away from the pixel's mean: more separation, more colour,
/// neutrals untouched. Only for a RAW — a developed file was already rendered by whatever wrote it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Film {
    /// 0–100: how far from the neutral rendering toward film's.
    pub amount: f64,
    /// 0–100: interlayer effects, at 100 a spread of `FILM_INTERLAYER` in log exposure.
    pub interlayer: f64,
    /// A colour reversal stock of the install's (`crate::stock`, by id) to render spectrally — its own
    /// sensitivities, characteristic curves and dyes, from its file (`crate::slide`) — instead of the per-channel
    /// curves above. Empty (the default, left out of the serialized edit) is the approximation; `interlayer` has
    /// no part in a stock's chain, which is the sheet's, and is ignored.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub stock: String,
    /// What lit the scene, as `Monochrome.light` names it: a colour film is not white-balanced either, so it
    /// sees the surface's reflectance times the light. Only read with a `stock`; daylight, the default, is
    /// left out of the serialized edit.
    #[serde(skip_serializing_if = "is_daylight")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub light: String,
    /// 0–100: halation — light that crossed the emulsion, reflected off the back of the film base and exposed the
    /// red-sensitive bottom layer again, a red glow around bright things. 100 is a film with no anti-halation
    /// backing (`HALATION_MAX`); 0, and absent, is none.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub halation: f64,
}

impl Default for Film {
    fn default() -> Self {
        Self {
            amount: 100.0,
            interlayer: 45.0,
            stock: String::new(),
            light: "daylight".into(),
            halation: 0.0,
        }
    }
}

/// Interlayer 100 → each channel moves this far again from the mean of the three, in log exposure.
pub const FILM_INTERLAYER: f64 = 0.6;
/// Halation at 100: the share of the red layer's exposure reflected back into it, as off a film base with no
/// anti-halation backing (a cinema film with its rem-jet removed is the familiar case), where a backed film
/// keeps it near 1 %.
pub const HALATION_MAX: f64 = 0.15;
/// How far halation spreads: a Gaussian of this standard deviation in mm on a 36 mm frame. The light reflects off
/// the back of a base about 0.13 mm thick, the strongest of it at the critical angle (≈ 42° for n ≈ 1.5), so it
/// lands in a ring about 0.24 mm out: a Gaussian of 0.12 mm puts most of its weight within that.
pub const HALATION_MM: f64 = 0.12;
/// The share of the halo that exposes the green layer too: the reflected light is mostly red, which the green
/// layer above barely sees.
pub const HALATION_GREEN: f64 = 0.15;

/// Grain amount 100 → a standard deviation of this many stops in a grain's exposure.
pub const GRAIN_STOPS: f64 = 0.6;
/// The long edge of a 35 mm frame, which grain sizes are measured on.
pub const FRAME_MICRONS: f64 = 36_000.0;

/// Distortion, lateral CA and vignetting from the photo's profile, applied by the lens pass before develop
/// (`crate::lens`, DESIGN.md §15).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Lens {
    /// `LensProfile::id` of the profile it was set against: `dng`, `sony`, `fujifilm` or `lensfun:<maker>/<model>`.
    pub profile: String,
    /// Correction strength, 0…200; 100 is the profile's full correction.
    pub distortion: f64,
    pub lateral_ca: f64,
    pub vignetting: f64,
}

impl Default for Lens {
    fn default() -> Self {
        Self {
            profile: String::new(),
            distortion: 100.0,
            lateral_ca: 100.0,
            vignetting: 100.0,
        }
    }
}

/// Masks the develop pass takes at once: texture bindings, and the uniform array's length.
pub const MAX_MASKS: usize = 8;

/// A mask layer (DESIGN.md §15): a mask — one the models made, refined or not by brush strokes, or one painted
/// from nothing — and the adjustments it carries. Each value is added, weighted by the mask, to what the global
/// edit does there — `ev = global.ev + Σ wₖ · maskₖ.ev` — so a layer reaches every control the global edit has
/// for light and colour.
///
/// Every field past `tint` is left out of the serialized edit at its default: a layer that uses none of them
/// is written as 0.4 wrote it, keeps its ETag, and still renders in 0.4, which carries layers with fields it
/// doesn't know and skips rendering them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct MaskAdjustment {
    /// Which mask, by name: one of `MASK_NAMES` or a person's (`person-1`…; `is_model_mask`), which the worker's
    /// models make and cache (never stored here), or `brush`, which starts empty and is only what the strokes paint.
    pub mask: String,
    /// Apply to everything the mask leaves out: the background, for `subject`.
    pub invert: bool,
    /// How much of the mask applies, 0…100.
    pub amount: f64,
    /// Stops, added to the global exposure.
    pub exposure: f64,
    /// −100…100 each.
    pub contrast: f64,
    pub saturation: f64,
    /// Warmer (+) or cooler (−), and more magenta (+) or green (−), relative to the global white balance.
    pub temperature: f64,
    pub tint: f64,
    /// −100…100, as the global sliders: they move this layer's white and black points from the global ones.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub whites: f64,
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub blacks: f64,
    /// −100…100: sharpening added to the global Detail amount where the mask is (DESIGN.md §15, "Detail per
    /// layer"). Like the global one it is the server's — the loupe and export — not the editor's preview.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub sharpness: f64,
    /// −100…100: luminance noise reduction added to the global amount where the mask is, as `sharpness`.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub noise: f64,
    /// A curve over display-encoded values, applied after the global curve where the mask is. Highlights and
    /// Shadows move its 75 % and 25 % points, as the global sliders move the global curve's. Empty is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<[f64; 2]>>", optional))]
    pub curve: Vec<[f64; 2]>,
    /// Colour mixer values added to the global ones where the mask is.
    #[serde(skip_serializing_if = "is_default_mixer")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Mixer>", optional))]
    pub mixer: Mixer,
    /// Only where the mask's value lies in this range: a band of distance, for `depth`. None is the mask as
    /// it is. Applied before the strokes, so painting still adds to or takes from what the range selects.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub range: Option<MaskRange>,
    /// For a colour-range layer (`mask` = `color`): the colours it selects. None otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub color: Option<crate::color_range::ColorRange>,
    /// The layer's edge feathered and moved, after the range and the strokes. None is the mask as painted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub edge: Option<MaskEdge>,
    /// The shape of a `gradient` layer's mask. None for any other kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub gradient: Option<Gradient>,
    /// Brush strokes over the mask, in the order they were painted.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Stroke>>", optional))]
    pub strokes: Vec<Stroke>,
    /// Fields a newer Tonalité wrote (another kind of mask, a shape), kept as they are so saving here doesn't
    /// lose them. An entry this version can't render is carried along and skipped (`renders`).
    #[serde(flatten)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub other: serde_json::Map<String, serde_json::Value>,
}

pub(crate) fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_default_mixer(m: &Mixer) -> bool {
    *m == Mixer::default()
}

impl Default for MaskAdjustment {
    fn default() -> Self {
        Self {
            mask: String::new(),
            invert: false,
            amount: 100.0,
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
            whites: 0.0,
            blacks: 0.0,
            sharpness: 0.0,
            noise: 0.0,
            curve: Vec::new(),
            mixer: Mixer::default(),
            range: None,
            color: None,
            edge: None,
            gradient: None,
            strokes: Vec::new(),
            other: Default::default(),
        }
    }
}

/// A window over a mask's values, each 0…100: the layer applies fully where the mask is between `from` and
/// `to`, and fades out over `feather` beyond either end. On the depth mask, where near is 100, it selects a
/// band of distance.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct MaskRange {
    pub from: f64,
    pub to: f64,
    pub feather: f64,
}

impl MaskRange {
    /// As the brush composite shader takes it (`CompositeParams.range`): low and high ends and feather as
    /// 0…1, and w = 1 for "applied". `None` is all zeros: the mask as it is.
    pub fn uniform(range: Option<&MaskRange>) -> [f32; 4] {
        match range {
            Some(r) => {
                let (a, b) = (r.from.clamp(0.0, 100.0), r.to.clamp(0.0, 100.0));
                [
                    (a.min(b) / 100.0) as f32,
                    (a.max(b) / 100.0) as f32,
                    (r.feather.clamp(0.0, 100.0) / 100.0) as f32,
                    1.0,
                ]
            }
            None => [0.0; 4],
        }
    }
}

/// A layer's edge (DESIGN.md §15, "Mask edges"): the mask blurred over `width` and thresholded again, which
/// moves the edge by `shift` and softens it by `feather`.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct MaskEdge {
    /// 0–100: how far the edge reaches, up to `MAX_EDGE` of the long edge.
    pub width: f64,
    /// 0–100: how soft it is across that width; 0 is a crisp edge, only moved and smoothed.
    pub feather: f64,
    /// −100–100: the edge pushed inward (−) or outward (+), within the width.
    pub shift: f64,
}

impl Default for MaskEdge {
    fn default() -> Self {
        Self {
            width: 20.0,
            feather: 100.0,
            shift: 0.0,
        }
    }
}

/// Black and white: a film type (`crate::spectral::film_sensitivity`) behind a filter
/// (`crate::spectral::filter_transmission`), by id. One this version doesn't know renders in colour.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Monochrome {
    pub film: String,
    pub filter: String,
    /// The light the scene was lit by (`crate::spectral::light`): `daylight`, `tungsten` or `white-balance`.
    /// Daylight, the default, is left out of the serialized edit, so black and white made before this renders
    /// and hashes as it did.
    #[serde(skip_serializing_if = "is_daylight")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub light: String,
    /// The developer (`crate::developer::developer`): `standard`, the default and left out of the serialized
    /// edit, `fine-grain`, `acutance`, `compensating` or `staining`.
    #[serde(skip_serializing_if = "is_standard")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub developer: String,
    /// Development, −2 … 2: the zone system's N−2 … N+2, longer development for more contrast above the
    /// shadows. 0, left out of the serialized edit, is normal development.
    #[serde(skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "ts", ts(as = "Option<f64>", optional))]
    pub development: f64,
    /// An alternative process the black and white is printed or made as (`crate::process`; module `film`):
    /// `cyanotype` or `tintype`. Empty, the default and left out of the serialized edit, is a silver gelatin
    /// print.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<String>", optional))]
    pub process: String,
}

fn is_daylight(v: &str) -> bool {
    v == "daylight"
}

fn is_standard(v: &str) -> bool {
    v == "standard"
}

impl Default for Monochrome {
    fn default() -> Self {
        Self {
            film: "panchromatic".into(),
            filter: "none".into(),
            light: "daylight".into(),
            developer: "standard".into(),
            development: 0.0,
            process: String::new(),
        }
    }
}

/// The widest an edge reaches, as a fraction of the mask's long edge.
pub const MAX_EDGE: f64 = 0.05;

/// The edge passes for a mask of some size (`MaskEdge::plan`): averaged down by `scale`, blurred over
/// `radius` texels of that, then thresholded at `threshold` with a ramp `ramp` wide.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EdgePlan {
    pub scale: u32,
    pub small: [u32; 2],
    pub radius: f32,
    pub threshold: f32,
    pub ramp: f32,
}

impl MaskEdge {
    /// The passes for a mask `size` pixels big; `None` when the edge reaches less than half a pixel.
    pub fn plan(&self, size: [u32; 2]) -> Option<EdgePlan> {
        let reach = self.width.clamp(0.0, 100.0) / 100.0 * MAX_EDGE * size[0].max(size[1]) as f64;
        if reach < 0.5 {
            return None;
        }
        let scale = (reach / 16.0).ceil().max(1.0) as u32;
        Some(EdgePlan {
            scale,
            small: size.map(|v| v.div_ceil(scale)),
            radius: (reach / scale as f64) as f32,
            threshold: (0.5 - self.shift.clamp(-100.0, 100.0) / 100.0 * 0.45) as f32,
            ramp: (self.feather.clamp(0.0, 100.0) / 100.0).max(0.02) as f32,
        })
    }
}

/// The mask edge passes' uniform (48 bytes). Its WGSL declaration,
/// `shaders/uniforms/edge_params.wgsl`, is generated from this struct (`tonality-uniform`); the
/// `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct EdgeParams {
    /// The target, in pixels.
    pub size: [f32; 2],
    /// 0 average down, 1 blur along `dir`, 2 threshold at full size.
    pub mode: u32,
    /// Mode 0: how many source pixels one texel averages, each way.
    pub scale: f32,
    /// Mode 1: one texel across (1, 0) or down (0, 1).
    pub dir: [f32; 2],
    /// Mode 1: the Gaussian's reach in texels (sigma is half of it).
    pub radius: f32,
    pub _pad: f32,
    /// Mode 2: x the threshold (0.5 keeps the edge where it was; lower grows the mask), y the ramp's width.
    pub ramp: [f32; 4],
}

impl EdgePlan {
    /// Pass 0: average the mask down into `small`.
    pub fn down(&self) -> EdgeParams {
        EdgeParams {
            size: self.small.map(|v| v as f32),
            mode: 0,
            scale: self.scale as f32,
            ..Default::default()
        }
    }
    /// Pass 1: blur across (`down` false) or down.
    pub fn blur(&self, down: bool) -> EdgeParams {
        EdgeParams {
            size: self.small.map(|v| v as f32),
            mode: 1,
            dir: if down { [0.0, 1.0] } else { [1.0, 0.0] },
            radius: self.radius,
            ..Default::default()
        }
    }
    /// Pass 2: threshold into the mask, `size` pixels.
    pub fn threshold(&self, size: [u32; 2]) -> EdgeParams {
        EdgeParams {
            size: size.map(|v| v as f32),
            mode: 2,
            ramp: [self.threshold, self.ramp, 0.0, 0.0],
            ..Default::default()
        }
    }
}

/// A gradient layer's shape (DESIGN.md §15, "Gradients"), in the photo as shown before lens correction — the
/// frame strokes are stored in — so it stays on what it was placed over whatever lens correction, crop or
/// straighten do.
///
/// The weight falls *linearly* with position across the transition. A layer adds stops weighted by its mask,
/// so a linear weight is a density linear in position: what a soft graduated neutral-density filter is.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum Gradient {
    /// Full weight at and before `from`, none at and beyond `to`, along the line between them. Points are
    /// `[x, y]` as fractions of the photo's width and height.
    Linear { from: [f64; 2], to: [f64; 2] },
    /// Full weight inside an ellipse, fading to none at its edge. `centre` as fractions of width and height;
    /// `axes` the two semi-axes as fractions of the long edge; `angle` the first axis's direction, degrees
    /// clockwise from horizontal; `feather` 0…100, how much of the radius the fade takes (0 is a hard edge).
    Radial {
        centre: [f64; 2],
        axes: [f64; 2],
        angle: f64,
        feather: f64,
    },
}

/// The gradient pass's uniform (48 bytes, `client/gradient.wgsl`). Its WGSL declaration,
/// `shaders/uniforms/gradient_params.wgsl`, is generated from this struct (`tonality-uniform`); the `uniforms`
/// test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct GradientParams {
    /// The target, in pixels.
    pub size: [f32; 2],
    /// 0 linear, 1 radial.
    pub kind: u32,
    /// Radial: the share of the radius inside which the weight is full.
    pub inner: f32,
    /// Linear: `from` in xy, `to` in zw. Radial: the centre in xy. Target pixels.
    pub a: [f32; 4],
    /// Radial: the two semi-axes as vectors from the centre, xy and zw. Target pixels.
    pub b: [f32; 4],
}

impl Gradient {
    /// The uniform for a target `target` pixels big. `display` is the photo as shown (the frame the gradient
    /// is stored in), and `to_target` maps a point there, as fractions, into the target's fractions — the
    /// identity in the browser, the orientation still to apply on the worker. Axes are mapped as points, so
    /// any turn or mirror between the two frames comes out right.
    pub fn uniform(
        &self,
        display: [u32; 2],
        target: [u32; 2],
        to_target: impl Fn([f64; 2]) -> [f64; 2],
    ) -> GradientParams {
        let px = |p: [f64; 2]| {
            let q = to_target(p);
            [
                (q[0] * target[0] as f64) as f32,
                (q[1] * target[1] as f64) as f32,
            ]
        };
        let size = [target[0] as f32, target[1] as f32];
        match self {
            Gradient::Linear { from, to } => {
                let (f, t) = (px(*from), px(*to));
                GradientParams {
                    size,
                    kind: 0,
                    inner: 0.0,
                    a: [f[0], f[1], t[0], t[1]],
                    b: [0.0; 4],
                }
            }
            Gradient::Radial {
                centre,
                axes,
                angle,
                feather,
            } => {
                let (w, h) = (display[0].max(1) as f64, display[1].max(1) as f64);
                let long = w.max(h);
                let (s, c) = angle.to_radians().sin_cos();
                // The ends of the two semi-axes, as fractions of the shown photo.
                let end = |len: f64, dir: [f64; 2]| {
                    [
                        centre[0] + len.max(1e-6) * long * dir[0] / w,
                        centre[1] + len.max(1e-6) * long * dir[1] / h,
                    ]
                };
                let o = px(*centre);
                let ea = px(end(axes[0], [c, s]));
                let eb = px(end(axes[1], [-s, c]));
                GradientParams {
                    size,
                    kind: 1,
                    inner: (1.0 - feather.clamp(0.0, 100.0) / 100.0) as f32,
                    a: [o[0], o[1], 0.0, 0.0],
                    b: [ea[0] - o[0], ea[1] - o[1], eb[0] - o[0], eb[1] - o[1]],
                }
            }
        }
    }

    /// The weight at a point of the target, as the shader computes it — for tests and the worker's checks.
    pub fn weight(p: &GradientParams, at: [f32; 2]) -> f32 {
        if p.kind == 0 {
            let d = [p.a[2] - p.a[0], p.a[3] - p.a[1]];
            let len2 = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
            let t = ((at[0] - p.a[0]) * d[0] + (at[1] - p.a[1]) * d[1]) / len2;
            return 1.0 - t.clamp(0.0, 1.0);
        }
        let v = [at[0] - p.a[0], at[1] - p.a[1]];
        let proj = |ax: [f32; 2]| {
            (v[0] * ax[0] + v[1] * ax[1]) / (ax[0] * ax[0] + ax[1] * ax[1]).max(1e-12)
        };
        let r = (proj([p.b[0], p.b[1]]).powi(2) + proj([p.b[2], p.b[3]]).powi(2)).sqrt();
        if p.inner >= 1.0 {
            return (r <= 1.0) as u8 as f32;
        }
        (1.0 - (r - p.inner) / (1.0 - p.inner)).clamp(0.0, 1.0)
    }
}

/// One brush stroke on a mask. Coordinates are in the photo as it is shown before lens correction — the
/// frame the models' masks are made in — so a stroke stays on what it was painted over whatever the lens
/// correction, crop or straighten later do.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Stroke {
    /// Take the mask away instead of painting it in.
    pub erase: bool,
    /// Brush radius, as a fraction of the photo's long edge.
    pub radius: f64,
    /// 0 is a hard edge; 1 fades from the centre out.
    pub feather: f64,
    /// How much one stroke lays down, 0…1; painting over it again adds more.
    pub flow: f64,
    /// The path, `[x, y]` as fractions of the photo's width and height. One point is a dab.
    pub points: Vec<[f64; 2]>,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            erase: false,
            radius: 0.05,
            feather: 0.5,
            flow: 1.0,
            points: Vec::new(),
        }
    }
}

/// The masks a segmentation module would make (docs/MODULES.md, "Masks from models"). The core makes none of
/// them: a layer that names one is kept as written and weighs nothing.
pub const MASK_NAMES: [&str; 8] = [
    "subject",
    "skin",
    "face-skin",
    "body-skin",
    "hair",
    "clothes",
    "depth",
    "sky",
];
/// Whether `name` is a mask a segmentation module would make: one of [`MASK_NAMES`], or a person's own
/// (`person-1`, `person-2`…, one a person found in the photo, largest first).
pub fn is_model_mask(name: &str) -> bool {
    MASK_NAMES.contains(&name)
        || name
            .strip_prefix("person-")
            .is_some_and(|n| !n.starts_with('0') && n.parse::<u16>().is_ok_and(|n| n > 0))
}

/// A mask painted from nothing: only its strokes.
pub const BRUSH: &str = "brush";

/// A layer whose mask is a shape (`Gradient`), drawn rather than painted.
pub const GRADIENT: &str = "gradient";

impl MaskAdjustment {
    /// Whether this version knows how to render it: a brush, a gradient or a colour range over the whole
    /// picture, and nothing a newer version added to say it is something else.
    pub fn renders(&self) -> bool {
        self.renders_with(&Provided::default())
    }

    /// `renders`, where the caller provides what `with` says: with the model masks (module `masks`) a layer on
    /// one, or a colour range kept within one, renders too.
    pub fn renders_with(&self, with: &Provided) -> bool {
        let known_model = |name: &str| with.model_masks && is_model_mask(name);
        let color = self.mask == crate::color_range::COLOR
            && self
                .color
                .as_ref()
                .is_none_or(|c| c.within.as_deref().is_none_or(known_model));
        (self.mask == BRUSH
            || color
            || (self.mask == GRADIENT && self.gradient.is_some())
            || known_model(&self.mask))
            && self.other.is_empty()
    }

    /// Whether its mask is one a segmentation module would make.
    pub fn uses_model(&self) -> bool {
        is_model_mask(&self.mask)
    }

    /// Whether it is a colour range within a mask a segmentation module would make.
    pub fn within_model(&self) -> bool {
        self.mask == crate::color_range::COLOR
            && self.color.as_ref().is_some_and(|c| c.within.is_some())
    }

    fn has_curve(&self) -> bool {
        !self.curve.is_empty() && self.curve != [[0.0, 0.0], [1.0, 1.0]]
    }
}

/// One mask layer as the shader takes it, in `MaskParams`. Its WGSL declaration,
/// `shaders/uniforms/mask_layer.wgsl`, is generated from this struct (`tonality-uniform`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct MaskLayer {
    /// rgb: white-balance gains in camera space at full weight; w: exposure in stops.
    pub gain: [f32; 4],
    /// x: contrast, y: saturation (each −1…1), z: amount (0…1), w: 1 to invert.
    pub tone: [f32; 4],
    /// The tone map's parameters at full weight, as `DevelopParams::tone`.
    pub tone_map: [f32; 4],
    /// x: 1 when it has a curve (row `i` of the layer curves), y: 1 when it moves the mixer, z: 1 when it
    /// moves the tone map.
    pub flags: [f32; 4],
    /// Added to `DevelopParams::mixer` at full weight.
    pub mixer: [[f32; 4]; 8],
    /// A colour range's uniformity (`ColorRange`): x, y how far hue and saturation are pulled toward the range's
    /// centre (0…1), z that hue (radians, OKLab), w that saturation (OKLab chroma over lightness). Zero for none.
    pub uniformity: [f32; 4],
}

/// The mask layers' uniform (1,696 bytes). Its WGSL declaration,
/// `shaders/uniforms/mask_params.wgsl`, is generated from this struct (`tonality-uniform`); the
/// `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct MaskParams {
    /// xy: where the texture being developed sits in the frame the masks cover, in its pixels; zw: that
    /// frame's size (0 for the texture's own size — a whole image). A loupe tile sets both.
    pub frame: [f32; 4],
    pub count: u32,
    pub _pad: [u32; 3],
    pub layers: [MaskLayer; MAX_MASKS],
}

/// Relative white balance for a mask: gains in camera space that move the global white point `(t, tint)` by
/// the mask's temperature and tint. Temperature ±100 is ±40 mired, tint ±100 is ±30 tint units. The matrix
/// is kept from the global white balance; a local shift is small enough for that to hold.
fn mask_gains(
    camera: &CameraColor,
    global: &camera::ResolvedWhiteBalance,
    m: &MaskAdjustment,
) -> [f64; 3] {
    if m.temperature == 0.0 && m.tint == 0.0 {
        return [1.0; 3];
    }
    // Warmer means assuming a bluer light: a higher temperature, a lower mired value.
    let mired =
        (1e6 / global.temperature_k - 0.4 * m.temperature.clamp(-100.0, 100.0)).clamp(20.0, 1000.0);
    let tint = global.tint + 0.3 * m.tint.clamp(-100.0, 100.0);
    let local = camera::resolve(camera, crate::cct::temp_tint_to_xy(1e6 / mired, tint));
    [0, 1, 2].map(|i| local.mul[i] / global.mul[i])
}

/// What the source pixels are, which decides how the develop pass renders them.
///
/// A RAW is scene-referred: sensor light, which the base tone curve renders for display. A JPEG, HEIC, PNG
/// or TIFF is display-referred: whatever wrote it already rendered it — tone curve, white clip, gamut — and
/// none of that can be undone. Rendering it again as scene light tone-maps it twice (white at 82 %, the top
/// fifth of the range pressed into a tenth), so a developed file gets controls that act on the picture it
/// is: identity at default settings, and no step that promises recovery the file can't give.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum SourceKind {
    /// Metadata cached before this field existed is RAW.
    #[default]
    Raw,
    Developed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum DisplaySpace {
    #[default]
    Srgb,
    DisplayP3,
    /// ITU-R BT.2020 primaries, for export only: no screen shows it and no canvas takes it. The working space
    /// already is linear Rec.2020, so its matrix is the identity, and the file carries a profile synthesised
    /// from the primaries (`crate::icc::rec2020`).
    Rec2020,
}

/// The develop modules' uniform (688 bytes). Its WGSL declaration,
/// `shaders/uniforms/develop_params.wgsl`, is generated from this struct (`tonality-uniform`); the
/// `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct DevelopParams {
    /// Camera-space white balance multipliers, green = 1.
    pub wb_mul: [f32; 3],
    /// 2^EV.
    pub exposure: f32,
    /// Camera RGB → linear Rec.2020, recomputed on every white balance change. A `mat3x3f` is three columns,
    /// each padded to 16 bytes.
    #[uniform(wgsl = "mat3x3f")]
    pub cam_to_work: [[f32; 4]; 3],
    /// Linear Rec.2020 → the display's primaries (sRGB or Display P3).
    #[uniform(wgsl = "mat3x3f")]
    pub work_to_disp: [[f32; 4]; 3],
    /// A RAW: black EV, white EV, steepness, pivot. A developed file: blacks, whites, unused, knee.
    pub tone: [f32; 4],
    /// 0 for a RAW, 1 for a developed file — see `SourceKind`.
    pub display_referred: f32,
    /// Global chroma gain − 1 (OKLCh) — the mask-saturation baseline every layer's own saturation adds to.
    pub saturation: f32,
    /// Where the curves act and how far bright colours go to white (`Tone::per_channel`, `Tone::to_white`), 0…1;
    /// both 0 for a developed file, whose tones are its own.
    pub tone_mix: [f32; 2],
    /// Per band: hue shift (radians), chroma gain − 1, lightness shift, unused.
    pub mixer: [[f32; 4]; 8],
    /// Black and white: x 1 when on, y the side of `Packed::mono_lut`'s cube, z 1 to output the film's exposure
    /// for the map pass (black and white's adjacency map; colour film's halation), w unused.
    pub mono: [f32; 4],
    /// Grain (`Grain::uniform`): standard deviation in stops (0 none), size as a share of the long edge, the
    /// share a staining developer's stain hides at the white point (black and white only), 1 for a grain per
    /// dye layer (module `film`).
    pub grain: [f32; 4],
    /// Colour grading (`ColorGrading::uniform`): per wheel — shadows, midtones, highlights, global — the OKLab a
    /// and b to add and the lightness shift.
    pub grade: [[f32; 4]; 4],
    /// Colour grading: x 1 on, y the shadows/highlights crossover in OKLab lightness, z the overlap exponent.
    pub grade_split: [f32; 4],
    /// Texture and Clarity (`Presence::uniform`): Texture's change in contrast, −1…1, and Clarity's gain on its
    /// band; z 0 when develop reads no local-contrast map, 1 when it does with Clarity as before process version 14
    /// (or the light controls keep detail), 2 with Clarity as from 14; w Dehaze, −1…1 (0: no haze map is read).
    pub local: [f32; 4],
    /// The light controls (`light_uniform`): Highlights' and Shadows' slope changes, Contrast as a slope less
    /// one, and in w how much of a pixel's fine contrast they leave alone, 0…1 (0: each pixel on its own
    /// luminance). x, y and z all zero is the identity.
    pub light: [f32; 4],
    /// A film negative inverted (`Negative::uniform`): the film base's camera RGB, and 1/γ; all zero for a positive.
    pub negative: [f32; 4],
    /// Black and white's developer (`crate::developer`): adjacency, its reach as a share of the long edge,
    /// development's contrast factor, compensation. `[0, reach, 1, 0]`, the standard developer at normal
    /// development, does nothing. In colour all zero but the reach, which carries halation's (`HALATION_MM`)
    /// when it is on: the map's blur reads it either way.
    pub developer: [f32; 4],
    /// A stock's curve (`crate::stock::Curve`), from a RAW: 1 on, the toe in stops from grey, its width, the
    /// shoulder's strength.
    pub stock: [f32; 4],
    /// The stock's shoulder in stops from grey, its width, unused ×2.
    pub shoulder: [f32; 4],
    /// Film rendering (module `film`): amount 0…1 (0 is the neutral rendering), interlayer spread in log
    /// exposure, halation's share of the red layer's exposure (0 none), unused.
    pub film: [f32; 4],
    /// Colour film, spectrally (`crate::slide`): the amount 0…1 (0 off), the side of `Packed::slide_exposure`'s
    /// cube, the side of the profile's response table, unused.
    pub slide: [f32; 4],
    /// Where a layer response of 1 lands in the response table, per layer, and a decade of log H, as fractions
    /// of its domain (`slide::SlideProfile`).
    pub slide_log_h: [f32; 4],
    /// Blacks and Whites as a *developed file's* (`display_tone`): what comes out of a stock's chain is a rendered
    /// picture, as a scanned slide is, so they and the curve grade it rather than reaching it through the neutral
    /// rendering it replaced. All zero without a stock.
    ///
    /// The knee is held at 1 — no shoulder. It exists to recover headroom when a developed file's exposure is
    /// raised; here Exposure has already moved the film along its own characteristic curve, whose shoulder is
    /// the sheet's, and a second one would be counted twice. Highlights, Shadows and Contrast need nothing here:
    /// they act on the scene's light before the film is exposed.
    pub slide_tone: [f32; 4],
    /// An alternative process (`process::uniform`; module `film`): x 1 cyanotype, 2 tintype, 0 none; y the
    /// cyanotype's peak density, z its luminance absorbance per unit density. `process_dark`: the cyanotype's
    /// absorbance per channel per unit density, or the tintype's black japan; w their luminance.
    /// `process_light`: the paper or the silver, w its luminance. All zero in colour.
    pub process: [f32; 4],
    pub process_dark: [f32; 4],
    pub process_light: [f32; 4],
    /// The rendering pipeline's switches (docs/research/rendering-pipeline.md): x the gamut mapping's amount
    /// (`Tone::gamut_map`, 0…1; 0 clips each channel, a developed file always); y 1 when the mixer acts in J, M, h on
    /// the scene's light before the tone curve (`Mixer::scene`, a RAW only); z Vibrance, −1…1; w the display's
    /// headroom over SDR white (`Provided::headroom`), 0 for SDR: the shoulder reaches it and the output is clamped
    /// to it, not to 1 (`develop/tone.wgsl`). At 0 or 1 every photo renders to the bit as SDR.
    pub pipeline: [f32; 4],
    /// A RAW's channels changed places on its photosites (`Channels::site_uniform`): red's, green's, blue's and
    /// alpha's rows over the working colour, each with a constant; then x 1 when on. All zero otherwise.
    pub sites: [[f32; 4]; 5],
}

/// Contrast slider value → logistic steepness.
mod pack;
pub(crate) use pack::to_mat3;
pub use pack::{
    CONTRAST_SCALE, LIGHT_CONTRAST_GAIN, LIGHT_SLOPE_RANGE, Packed, Provided, light_stops, pack,
    pack_with,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// A linear gradient is full before its start and empty past its end, linear between; a radial one is full
    /// inside its inner radius and empty outside its ellipse. And a quarter turn between the shown photo and
    /// the target moves the shape with it: the same point of the photo gets the same weight in either frame.
    #[test]
    fn gradients_weigh_as_drawn_in_any_orientation() {
        let lin = Gradient::Linear {
            from: [0.2, 0.5],
            to: [0.6, 0.5],
        };
        let p = lin.uniform([1000, 500], [1000, 500], |q| q);
        let w = |x: f32, y: f32| Gradient::weight(&p, [x, y]);
        assert_eq!(w(100.0, 250.0), 1.0);
        assert!(
            (w(400.0, 10.0) - 0.5).abs() < 1e-6,
            "halfway, and the same on any line across"
        );
        assert_eq!(w(700.0, 250.0), 0.0);

        let rad = Gradient::Radial {
            centre: [0.5, 0.5],
            axes: [0.2, 0.1],
            angle: 30.0,
            feather: 50.0,
        };
        let shown = [1200u32, 800u32];
        let p = rad.uniform(shown, shown, |q| q);
        let c = [600.0f32, 400.0];
        let along = |r: f32, deg: f32, len: f32| {
            let (s, co) = deg.to_radians().sin_cos();
            [c[0] + r * len * co, c[1] + r * len * s]
        };
        // The long axis is 0.2 × 1200 = 240 px at 30°, the short one 120 px at 120°.
        assert_eq!(Gradient::weight(&p, along(0.4, 30.0, 240.0)), 1.0);
        assert!((Gradient::weight(&p, along(0.75, 30.0, 240.0)) - 0.5).abs() < 1e-4);
        assert!((Gradient::weight(&p, along(0.75, 120.0, 120.0)) - 0.5).abs() < 1e-4);
        assert_eq!(Gradient::weight(&p, along(1.01, 120.0, 120.0)), 0.0);

        // A quarter turn clockwise into an 800 × 1200 target: (x, y) shown → (1 − y, x).
        let turned = rad.uniform(shown, [800, 1200], |q| [1.0 - q[1], q[0]]);
        for &(x, y) in &[(0.5f32, 0.5f32), (0.6, 0.55), (0.45, 0.42), (0.7, 0.5)] {
            let a = Gradient::weight(&p, [x * 1200.0, y * 800.0]);
            let b = Gradient::weight(&turned, [(1.0 - y) * 800.0, x * 1200.0]);
            assert!((a - b).abs() < 1e-4, "({x}, {y}): {a} shown, {b} turned");
        }
    }

    #[test]
    fn a_gradient_layer_round_trips_and_renders() {
        let m = MaskAdjustment {
            mask: GRADIENT.into(),
            gradient: Some(Gradient::Radial {
                centre: [0.5, 0.4],
                axes: [0.3, 0.2],
                angle: 0.0,
                feather: 60.0,
            }),
            exposure: -1.0,
            ..Default::default()
        };
        let json = serde_json::to_value(&m).unwrap();
        assert_eq!(json["gradient"]["kind"], "radial");
        let back: MaskAdjustment = serde_json::from_value(json).unwrap();
        assert_eq!(back, m);
        assert!(back.renders());
        let shapeless = MaskAdjustment {
            mask: GRADIENT.into(),
            ..Default::default()
        };
        assert!(
            !shapeless.renders(),
            "a gradient layer with no shape draws nothing"
        );
    }

    /// An edge's reach follows the mask's size; it is blurred at a scale that keeps the radius within 16
    /// texels; shifting out lowers the threshold; an edge too narrow to see is none.
    #[test]
    fn edge_plans_follow_the_mask_size() {
        let edge = MaskEdge {
            width: 100.0,
            feather: 50.0,
            shift: 100.0,
        };
        let p = edge.plan([4000, 3000]).unwrap();
        assert_eq!((p.scale, p.small, p.radius), (13, [308, 231], 200.0 / 13.0));
        assert!((p.threshold - 0.05).abs() < 1e-6 && p.ramp == 0.5);
        let proxy = edge.plan([1000, 750]).unwrap();
        assert_eq!(
            (proxy.scale, proxy.radius),
            (4, 12.5),
            "the same edge on a proxy, in its pixels"
        );
        assert_eq!(MaskEdge { width: 0.0, ..edge }.plan([4000, 3000]), None);
        assert_eq!(
            MaskEdge {
                shift: -100.0,
                ..edge
            }
            .plan([100, 100])
            .unwrap()
            .threshold,
            0.95
        );
    }

    /// A layer's range stays out of the edit until set, packs low end first, and a depth layer renders.
    #[test]
    fn a_mask_range_is_left_out_until_set_and_packs_in_order() {
        let plain = MaskAdjustment {
            mask: BRUSH.into(),
            ..Default::default()
        };
        assert!(serde_json::to_value(&plain).unwrap().get("range").is_none());
        let r = MaskRange {
            from: 80.0,
            to: 20.0,
            feather: 10.0,
        };
        assert_eq!(MaskRange::uniform(Some(&r)), [0.2, 0.8, 0.1, 1.0]);
        assert_eq!(MaskRange::uniform(None), [0.0; 4]);
        let ranged = MaskAdjustment {
            range: Some(r),
            ..plain
        };
        assert!(ranged.renders());
        assert_eq!(
            serde_json::to_value(&ranged).unwrap()["range"],
            serde_json::json!({ "from": 80.0, "to": 20.0, "feather": 10.0 })
        );
    }

    #[test]
    fn saturation_is_left_out_until_set() {
        let json = serde_json::to_value(EditParams::default()).unwrap();
        assert!(json.get("saturation").is_none());
        let e = EditParams {
            saturation: 25.0,
            ..Default::default()
        };
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["saturation"], 25.0);
        let back: EditParams = serde_json::from_value(json).unwrap();
        assert_eq!(back, e);
    }

    /// An edit without masks serializes as it did before masks existed: its ETag, and everything keyed by it,
    /// must not change.
    #[test]
    fn an_edit_without_masks_serializes_as_before() {
        let json = serde_json::to_value(EditParams::default()).unwrap();
        assert!(json.get("masks").is_none());
        let mut e = EditParams::default();
        e.masks.push(MaskAdjustment {
            mask: BRUSH.into(),
            exposure: 0.5,
            ..Default::default()
        });
        let back: EditParams = serde_json::from_value(serde_json::to_value(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn lens_absent_by_default_present_when_set() {
        assert_eq!(EditParams::default().lens, None);

        let json = r#"{"lens":{"profile":"fujifilm/xf16mmf14","distortion":80}}"#;
        let e: EditParams = serde_json::from_str(json).unwrap();
        let lens = e.lens.clone().expect("lens present");
        assert_eq!(lens.profile, "fujifilm/xf16mmf14");
        assert_eq!(lens.distortion, 80.0);
        assert_eq!(lens.lateral_ca, 100.0);
        assert_eq!(lens.vignetting, 100.0);

        let round_tripped: EditParams =
            serde_json::from_value(serde_json::to_value(&e).unwrap()).unwrap();
        assert_eq!(round_tripped, e);
    }

    /// A layer that uses only what 0.4 knew is written exactly as 0.4 wrote it: a newer field at its default
    /// adds nothing, so its ETag and 0.4's ability to render it are unchanged.
    #[test]
    fn a_layer_with_only_old_fields_serializes_as_before() {
        let m = MaskAdjustment {
            mask: BRUSH.into(),
            exposure: 0.5,
            ..Default::default()
        };
        let json = serde_json::to_value(&m).unwrap();
        let keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            [
                "amount",
                "contrast",
                "exposure",
                "invert",
                "mask",
                "saturation",
                "temperature",
                "tint"
            ]
        );
        let back: MaskAdjustment = serde_json::from_value(json).unwrap();
        assert!(back.renders() && back.other.is_empty());
    }

    #[test]
    fn geometry_is_left_out_until_set() {
        let json = serde_json::to_value(EditParams::default()).unwrap();
        assert!(json.get("geometry").is_none());
        let e = EditParams {
            geometry: Some(crate::geometry::Geometry {
                angle: 2.5,
                ..Default::default()
            }),
            ..Default::default()
        };
        let back: EditParams = serde_json::from_value(serde_json::to_value(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn edit_params_round_trip_through_json() {
        let json = r#"{"exposure":{"ev":0.65},"mixer":{"blue":{"luminance":-35}}}"#;
        let e: EditParams = serde_json::from_str(json).unwrap();
        assert_eq!(e.exposure.ev, 0.65);
        assert_eq!(e.mixer.blue.luminance, -35.0);
        assert_eq!(e.tone.white_ev, DEFAULT_WHITE_EV);
        assert_eq!(e.lens, None);
        let back: EditParams = serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }

    /// A sidecar written by the full Tonalité carries fields the core has no module for: they are ignored, and
    /// the controls the core does have keep what they said.
    #[test]
    fn an_edit_with_fields_from_removed_modules_still_opens() {
        let json = r#"{"processVersion":10,"exposure":{"ev":0.3,"baselineEv":1.15,"highlightBlend":0},
            "tone":{"highlights":-40,"whiteZeroEv":3.63,"shoulderOrder":3,"perPixelLight":true},
            "film":{"amount":80,"stock":"x"},"negative":{"base":[1,1,1]},"haze":20,
            "monochrome":{"film":"orthochromatic","filter":"red","developer":"staining"}}"#;
        let e: EditParams = serde_json::from_str(json).unwrap();
        assert_eq!(e.exposure.ev, 0.3);
        assert_eq!(e.tone.highlights, -40.0);
        assert_eq!(e.monochrome.unwrap().filter, "red");
    }

    /// A scene exposed onto film of contrast γ, its density above the base γ·log₁₀(H / H₀), read through an orange
    /// mask lit by a coloured light, inverts to the scene's light above the threshold — the same through either mask,
    /// in proportion to the exposure.
    #[test]
    fn a_negative_inverts_to_the_scene_whatever_its_mask() {
        let gamma = 0.6;
        let film = |h: f64, base: [f64; 3]| -> [f64; 3] {
            let d = gamma * (h / 0.01).log10();
            base.map(|b| b * 10f64.powf(-d))
        };
        let scene = [0.02, 0.18, 0.9];
        for base in [[0.8, 0.45, 0.25], [0.6, 0.6, 0.6]] {
            let n = Negative { base, gamma };
            let out: Vec<[f64; 3]> = scene.iter().map(|&h| n.invert(film(h, base))).collect();
            for (o, &h) in out.iter().zip(&scene) {
                let want = (h / 0.01 - 1.0) * NEGATIVE_SCALE;
                for v in o {
                    assert!(
                        (v / want - 1.0).abs() < 1e-9,
                        "{base:?} {h}: {o:?} against {want}"
                    );
                }
            }
        }
        assert_eq!(Negative::uniform(None), [0.0; 4]);
        assert!(
            serde_json::to_value(EditParams::default())
                .unwrap()
                .get("negative")
                .is_none()
        );
    }

    /// The editor reads Whites and Blacks from `WHITE_ZERO_EV` and `BLACK_ZERO_EV` (`web/src/lib/state/ranges.ts`),
    /// which must be this crate's `DEFAULT_WHITE_EV` and `DEFAULT_BLACK_EV`, or Whites and Blacks at 0 would not be the
    /// default rendering, nor their ends the ends of `ranges::RANGES`.
    #[test]
    fn the_editors_whites_zero_is_the_default_white_point() {
        let ts = include_str!("../../../web/src/lib/state/ranges.ts");
        let read = |name: &str| -> f64 {
            let start = format!("export const {name} = ");
            let line = ts
                .lines()
                .find(|l| l.starts_with(&start))
                .unwrap_or_else(|| panic!("{name} in ranges.ts"));
            line[start.len()..].trim_end_matches(';').parse().unwrap()
        };
        assert_eq!(read("WHITE_ZERO_EV"), DEFAULT_WHITE_EV);
        assert_eq!(read("BLACK_ZERO_EV"), DEFAULT_BLACK_EV);
    }

    /// Clarity from process version 14: 0 is the identity, the response is odd and rises with the slider, gentle near
    /// 0 and `CLARITY_GAIN_MAX` at +100, −1 at −100; an edit from before keeps its uniform exactly as it was.
    #[test]
    fn clarity_is_calibrated_from_version_14_and_kept_before() {
        assert_eq!(Presence::clarity_gain(0.0), 0.0);
        let at = |v: f64, version: u32| {
            Presence::uniform(
                Some(&Presence {
                    clarity: v,
                    ..Default::default()
                }),
                version,
            )
        };
        assert_eq!(at(0.0, PROCESS_VERSION), [0.0; 4]);
        // The response curve, before its two scales, is odd.
        let r = |c: f64| {
            let g = Presence::clarity_gain(c);
            if c > 0.0 { g / CLARITY_GAIN_MAX } else { g }
        };
        let mut last = f64::NEG_INFINITY;
        for i in -100..=100 {
            let c = i as f64 / 100.0;
            assert!((r(-c) + r(c)).abs() < 1e-12, "odd at {c}");
            let g = Presence::clarity_gain(c);
            assert!(g > last || i == -100, "rises at {c}");
            last = g;
            let u = at(i as f64, PROCESS_VERSION);
            assert_eq!(u[1], g as f32);
            assert_eq!(u[2], if i == 0 { 0.0 } else { 2.0 });
        }
        assert_eq!(Presence::clarity_gain(1.0), CLARITY_GAIN_MAX);
        assert_eq!(Presence::clarity_gain(-1.0), -1.0);
        // Past the slider's ends, the ends.
        assert_eq!(at(250.0, PROCESS_VERSION), at(100.0, PROCESS_VERSION));
        // Gentle near 0: +10 well under the straight line through +100's gain.
        assert!(Presence::clarity_gain(0.1) < 0.6 * 0.1 * CLARITY_GAIN_MAX);
        // Before version 14, exactly the old uniform: Clarity / 100 on the edge-preserving band, z 1.
        for version in [CLARITY_VERSION - 1, CAMERA_POINTS_VERSION, unversioned()] {
            for v in [-100.0, -37.5, 0.0, 12.0, 80.0, 100.0, 140.0] {
                let p = Presence {
                    texture: 20.0,
                    clarity: v,
                    dehaze: -10.0,
                };
                let c = v.clamp(-100.0, 100.0) / 100.0;
                assert_eq!(
                    Presence::uniform(Some(&p), version),
                    [0.2, c as f32, 1.0, -0.1]
                );
            }
        }
        // A new edit is at the new calibration; one saved before reads its own version back.
        assert!(EditParams::default().process_version >= CLARITY_VERSION);
        let mut json = serde_json::to_value(EditParams::default()).unwrap();
        json["processVersion"] = (CLARITY_VERSION - 1).into();
        let old: EditParams = serde_json::from_value(json).unwrap();
        assert_eq!(old.process_version, CLARITY_VERSION - 1);
    }

    /// The phone's test vector (docs/PEER.md, S-28): one map texel's coefficients, a RAW's black and white at the
    /// cameras' points, the pixel exposed 1.5× its source, and the change in stops at five settings — Texture 0
    /// and Clarity +30, +100 and −50 at version 14, Clarity +60 at 13, and Texture +20 with Clarity +30 at 14.
    #[test]
    fn local_contrast_matches_the_phones_test_vector() {
        let (coef, wide, range) = ([0.95, -0.1, 0.85, -0.4], [0.75, -0.8], [-5.8, 4.65]);
        let settings = [
            (0.0, 30.0, 14),
            (0.0, 100.0, 14),
            (0.0, -50.0, 14),
            (0.0, 60.0, 13),
            (20.0, 30.0, 14),
        ];
        let table: [(f64, [f64; 5]); 7] = [
            (
                -10.0,
                [-0.080781, -0.404411, 0.033486, -0.409358, -0.160245],
            ),
            (-7.0, [-0.335482, -1.234801, 0.149502, -0.237973, -0.382612]),
            (-4.0, [-0.048733, -0.247711, 0.037492, -0.059968, -0.068702]),
            (-2.5, [0.097363, 0.482269, -0.018749, 0.029996, 0.092383]),
            (0.0, [0.335482, 1.234801, -0.11229, 0.179141, 0.354424]),
            (2.0, [0.33705, 1.237517, -0.119641, 0.296063, 0.374795]),
            (3.5, [0.0, 0.0, 0.0, 0.381443, 0.054975]),
        ];
        for (l, want) in table {
            for ((texture, clarity, version), want) in settings.iter().zip(want) {
                let local = Presence::uniform(
                    Some(&Presence {
                        texture: *texture,
                        clarity: *clarity,
                        dehaze: 0.0,
                    }),
                    *version,
                );
                let got = local_contrast_stops(l, l + 1.5f64.log2(), coef, wide, local, range);
                assert!(
                    (got - want).abs() < 2e-6,
                    "ℓ {l}, Texture {texture}, Clarity {clarity}, version {version}: {got} against {want}"
                );
            }
        }
    }

    /// `local_contrast_stops` mirrors `develop/local.wgsl` with the shader's own constants.
    #[test]
    fn the_shaders_local_constants_are_these() {
        let wgsl = include_str!("../../../shaders/develop/local.wgsl");
        let value = |name: &str| -> &str {
            let prefix = format!("const {name} = ");
            let line = wgsl
                .lines()
                .find(|l| l.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{name} in local.wgsl"));
            line[prefix.len()..].trim_end_matches(';')
        };
        let number = |name: &str| value(name).parse::<f64>().unwrap();
        assert_eq!(number("LOCAL_LIMIT"), LOCAL_LIMIT);
        assert_eq!(number("CLARITY_SHADOW_RAMP"), CLARITY_SHADOW_RAMP);
        assert_eq!(number("CLARITY_HIGHLIGHT_RAMP"), CLARITY_HIGHLIGHT_RAMP);
        let [lo, hi] = CLARITY_DEVELOPED_RANGE;
        assert_eq!(
            value("CLARITY_DEVELOPED_RANGE"),
            format!("vec2f({lo:.1}, {hi})")
        );
    }

    /// The browser builds the local-contrast map with the same bands (`web/src/lib/gpu/local.ts`).
    #[test]
    fn the_browsers_bands_are_these() {
        let ts = include_str!("../../../web/src/lib/gpu/local.ts");
        let value = |name: &str| -> f64 {
            let prefix = format!("const {name} = ");
            let line = ts
                .lines()
                .find(|l| l.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{name} in local.ts"));
            line[prefix.len()..].trim_end_matches(';').parse().unwrap()
        };
        assert_eq!(value("TEXTURE_RADIUS"), TEXTURE_RADIUS);
        assert_eq!(value("TEXTURE_EPS"), TEXTURE_EPS);
        assert_eq!(value("CLARITY_RADIUS"), CLARITY_RADIUS);
        assert_eq!(value("CLARITY_EPS"), CLARITY_EPS);
        assert_eq!(value("CLARITY_WIDE_RADIUS"), CLARITY_WIDE_RADIUS);
        assert_eq!(value("CLARITY_WIDE_EPS"), CLARITY_WIDE_EPS);
    }

    /// A file's own tone map (Apple's ProRAW): on for a new edit, off for one saved before process version 13, as
    /// its picture was made; either way as the edit says once it says. Left out of a saved edit until it does.
    #[test]
    fn the_files_tone_map_is_on_for_a_new_edit_and_off_for_one_from_before() {
        let new = EditParams::default();
        assert!(new.camera_tone_map());
        let saved = serde_json::to_value(&new).unwrap();
        assert!(saved.get("cameraToneMap").is_none());

        let mut old_json = saved.clone();
        old_json["processVersion"] = (CAMERA_TONE_MAP_VERSION - 1).into();
        let old: EditParams = serde_json::from_value(old_json.clone()).unwrap();
        assert!(!old.camera_tone_map());
        // Unversioned is from before too.
        old_json.as_object_mut().unwrap().remove("processVersion");
        assert!(
            !serde_json::from_value::<EditParams>(old_json)
                .unwrap()
                .camera_tone_map()
        );

        let off = EditParams {
            camera_tone_map: Some(false),
            ..new.clone()
        };
        assert!(!off.camera_tone_map());
        let saved = serde_json::to_value(&off).unwrap();
        assert_eq!(saved["cameraToneMap"], false);
        assert_eq!(serde_json::from_value::<EditParams>(saved).unwrap(), off);
        let on = EditParams {
            camera_tone_map: Some(true),
            ..old
        };
        assert!(on.camera_tone_map());
    }
}
