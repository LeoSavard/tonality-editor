// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Edit parameters as stored in `sc:Sidecar`, and their packing into the develop uniform buffer.

use serde::{Deserialize, Serialize};
use tonality_uniform::Uniform;

use crate::camera::{self, CameraColor};
use crate::mat::{self, M3};
use crate::spline::{LUT_SIZE, monotone_lut};
use crate::tone;

/// The rendering an edit was made under. The core started where the full Tonalité stood, at 10. 11: Highlights
/// below zero keeps a bright region's texture (`light_uniform`), at the owner's decision for every edit, old
/// ones included; there are no older renderings to migrate from. 12: a RAW's Blacks and Whites at 0 sit on the
/// cameras' points (`CAMERA_POINTS_VERSION`); an edit from before keeps its version, and with it its points. 13: a
/// file's own tone map (Apple's ProRAW) is on unless the edit turns it off (`CAMERA_TONE_MAP_VERSION`); an edit
/// from before has it off, as its picture was made.
/// Bump it when the same stored edit would render a different picture, and say how an edit from before keeps its
/// own (docs/DESIGN.md, "Process version").
pub const PROCESS_VERSION: u32 = 13;

/// From this process version, a RAW's Blacks and Whites at 0 put black and white on `CAMERA_BLACK_EV` and
/// `CAMERA_WHITE_EV`; before it, on `DEFAULT_BLACK_EV` and `DEFAULT_WHITE_EV`. The sliders move both alike from
/// wherever they sit (`black_ev` and `white_ev` are slider positions), so an edit keeps its look under its own
/// version and a new one reads 0 at its start. A developed file's tones are its own (`display_tone`).
pub const CAMERA_POINTS_VERSION: u32 = 12;

/// From this process version, the tone map a file carries (`ProfileGainTableMap`: Apple's ProRAW) is applied unless
/// the edit says otherwise (`EditParams::camera_tone_map`); before it, it is not, as the decode then never applied
/// one. The owner's choice (2026-12-08): a switch saved with each photo, on for a new one.
pub const CAMERA_TONE_MAP_VERSION: u32 = 13;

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

/// Local contrast at two scales and haze, each −100…100. Texture and Clarity: 0 leaves the picture alone, 100
/// doubles the band's contrast in stops, −100 removes it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Presence {
    /// Fine detail: what lies within `TEXTURE_RADIUS` of the long edge, of up to about a fifth of a stop.
    pub texture: f64,
    /// Middle detail: between `TEXTURE_RADIUS` and `CLARITY_RADIUS`, of up to about half a stop.
    pub clarity: f64,
    /// Haze, by the dark channel prior (DESIGN.md §7, "Dehaze"): 100 removes what the prior finds, −100 doubles
    /// it. Works without the depth model; the Depth section's Haze is the same air with distance from the model.
    pub dehaze: f64,
}

/// The texture band's guided-filter radius and ε (in log₂ units squared): detail finer than this share of the
/// long edge, and gentler than √ε stops, is the band; anything stronger is an edge and kept as it is.
pub const TEXTURE_RADIUS: f64 = 0.003;
pub const TEXTURE_EPS: f64 = 0.04;
/// The clarity band's: out to this share of the long edge, gentler than √ε stops.
pub const CLARITY_RADIUS: f64 = 0.025;
pub const CLARITY_EPS: f64 = 0.25;

impl Presence {
    /// The uniform's `local`: each band's change in contrast (−1…1), 1 when either is non-zero, and Dehaze
    /// (−1…1).
    pub fn uniform(p: Option<&Presence>) -> [f32; 4] {
        let Some(p) = p else { return [0.0; 4] };
        let unit = |v: f64| (v.clamp(-100.0, 100.0) / 100.0) as f32;
        let (t, c) = (unit(p.texture), unit(p.clarity));
        let on = if t != 0.0 || c != 0.0 { 1.0 } else { 0.0 };
        [t, c, on, unit(p.dehaze)]
    }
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
/// stand-in says 1.15, and three stops is the whole picture.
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
    /// keeps its hue instead of turning as one channel clips. A RAW only. Absent is 0; a new edit starts at 100.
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
            gamut_map: 100.0,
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
    /// Which mask, by name: one of `MASK_NAMES`, which the worker's models make and cache (never stored
    /// here), or `brush`, which starts empty and is only what the strokes paint.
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
        let known_model = |name: &str| with.model_masks && MASK_NAMES.contains(&name);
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
        MASK_NAMES.contains(&self.mask.as_str())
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

/// The develop modules' uniform (592 bytes). Its WGSL declaration,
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
    /// Texture and Clarity (`Presence::uniform`): the fine and middle bands' change in contrast, −1…1; z 1 when
    /// either is on or the light controls keep detail, so develop reads the local-contrast map; w Dehaze, −1…1 (0: no haze map is read).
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
    /// the scene's light before the tone curve (`Mixer::scene`, a RAW only); z Vibrance, −1…1; w unused.
    pub pipeline: [f32; 4],
}

/// Contrast slider value → logistic steepness.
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
        LIGHT_RAMP_WIDTH * x.powi(3) * (1.0 - 0.5 * x) + (t - LIGHT_RAMP_WIDTH).max(0.0)
    };
    let [h, s, k, _] = light.map(f64::from);
    (1.0 + k) * (u + h * ramp(u - LIGHT_RAMP_FROM) + s * ramp(-u - LIGHT_RAMP_FROM))
}

/// `DevelopParams::light` for these tone settings.
fn light_uniform(t: &Tone) -> [f32; 4] {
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
    let mut local = Presence::uniform(edit.presence.as_ref());
    if light[3] > 0.0 {
        // Highlights below zero reads the pixel's surroundings from the local-contrast map.
        local[2] = 1.0;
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
            0.0,
        ],
    };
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
        assert_eq!(Presence::uniform(None), [0.0; 4]);
        assert_eq!(Presence::uniform(Some(&Presence::default()))[2], 0.0);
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
            1.0,
            "a new edit starts compressed"
        );
        e.tone.gamut_map = 0.0;
        assert_eq!(amount(&e, SourceKind::Raw), 0.0);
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
        assert_eq!(p.uniform.len(), 608);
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

    /// The editor reads Whites from `WHITE_ZERO_EV` (`web/src/lib/state/edit-view.ts`), which must be this
    /// crate's `DEFAULT_WHITE_EV`, or Whites at 0 would not be the default rendering.
    #[test]
    fn the_editors_whites_zero_is_the_default_white_point() {
        let ts = include_str!("../../../web/src/lib/state/edit-view.ts");
        let line = ts
            .lines()
            .find(|l| l.starts_with("export const WHITE_ZERO_EV = "))
            .expect("WHITE_ZERO_EV in edit-view.ts");
        let value: f64 = line["export const WHITE_ZERO_EV = ".len()..]
            .trim_end_matches(';')
            .parse()
            .unwrap();
        assert_eq!(value, DEFAULT_WHITE_EV);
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
            "../testdata/synthetic-colour-stock.json"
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
