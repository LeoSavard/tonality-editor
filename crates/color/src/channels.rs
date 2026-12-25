// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Channel swap (DESIGN.md §7, "Channels"): each channel of the picture — red, green, blue and alpha — fed by a
//! channel of one's choice, or by nothing. A RAW may have it done on its photosites, in the camera's own colour
//! (`site_uniform`, a stage of `client/develop.wgsl`); any photo may have it done on the finished picture
//! (`ChannelParams`, the pass `client/channels.wgsl`, after the look). Where the alpha channel lets the picture
//! through, a background colour shows, or with no fill nothing does and the picture is transparent there.

use serde::{Deserialize, Serialize};
use tonality_uniform::Uniform;

use crate::mat::{self, M3, V3};
use crate::params::{DisplaySpace, to_mat3};

/// A channel of a picture. Alpha as a source is full everywhere: a photo is opaque.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum Channel {
    Alpha,
    Green,
    Red,
    Blue,
}

/// Where the channels change places.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub enum ChannelStage {
    /// The finished picture's red, green and blue (sRGB's, whatever the screen's), after every other tool.
    #[default]
    Picture,
    /// What the camera's photosites recorded, white-balanced and exposed, before the light and colour tools. A RAW
    /// only: a developed file has none left, and takes `Picture` instead.
    Photosites,
}

/// The colour behind the picture, as its wheel and slider set it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Backdrop {
    /// OKLab hue in degrees, as a grading wheel's.
    pub hue: f64,
    /// 0…100: from grey to the most colourful sRGB holds at this hue and luminance.
    pub saturation: f64,
    /// 0…100: OKLab lightness, black to white.
    pub luminance: f64,
}

/// The channels' tool. A field names the channel its column's block came from; the editor always keeps one block a
/// column, and an edit that says otherwise renders as it says.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "edit/"))]
pub struct Channels {
    pub alpha: Channel,
    pub green: Channel,
    pub red: Channel,
    pub blue: Channel,
    /// The blocks turned off, by the channel they carry: each gives nothing wherever it stands.
    pub off: Vec<Channel>,
    pub stage: ChannelStage,
    /// The colour behind the picture where alpha lets it through: black until chosen.
    pub background: Backdrop,
    /// Whether that colour is there; false is no fill, the picture transparent, and the colour kept to come back to.
    /// (Not a `null` background: a sidecar leaves those out, `tonality_xmp`.)
    pub fill: bool,
}

impl Default for Channels {
    fn default() -> Self {
        Self {
            alpha: Channel::Alpha,
            green: Channel::Green,
            red: Channel::Red,
            blue: Channel::Blue,
            off: Vec::new(),
            stage: ChannelStage::default(),
            background: Backdrop::default(),
            fill: true,
        }
    }
}

/// One output channel as a sum: the weights of red, green and blue, and a constant (alpha's).
type Row = [f64; 4];

impl Channels {
    /// Whether every channel is in its own place and on: the picture as it was.
    pub fn is_identity(&self) -> bool {
        self.off.is_empty()
            && [self.alpha, self.green, self.red, self.blue]
                == [Channel::Alpha, Channel::Green, Channel::Red, Channel::Blue]
    }

    /// The stage this edit's swap takes place at on such a source: a developed file has no photosites left.
    pub fn stage_on(&self, developed: bool) -> ChannelStage {
        if developed {
            ChannelStage::Picture
        } else {
            self.stage
        }
    }

    fn row(&self, source: Channel) -> Row {
        if self.off.contains(&source) {
            return [0.0; 4];
        }
        match source {
            Channel::Red => [1.0, 0.0, 0.0, 0.0],
            Channel::Green => [0.0, 1.0, 0.0, 0.0],
            Channel::Blue => [0.0, 0.0, 1.0, 0.0],
            Channel::Alpha => [0.0, 0.0, 0.0, 1.0],
        }
    }

    /// Red's, green's, blue's and alpha's.
    fn rows(&self) -> [Row; 4] {
        [self.red, self.green, self.blue, self.alpha].map(|c| self.row(c))
    }

    /// `DevelopParams::sites`: the swap in the camera's colour as develop's working colour takes it, `cam_to_work`
    /// being camera RGB → working. Three rows and alpha's, each red, green, blue and a constant; then x 1, on.
    pub fn site_uniform(&self, cam_to_work: &M3) -> [[f32; 4]; 5] {
        let rows = self.rows();
        let back = mat::inverse(cam_to_work);
        // A row over camera RGB, as one over the working colour.
        let over_work = |r: &Row| -> Row {
            let c = |j: usize| (0..3).map(|k| r[k] * back[k][j]).sum::<f64>();
            [c(0), c(1), c(2), r[3]]
        };
        let rows = rows.map(|r| over_work(&r));
        let out = |i: usize| -> [f32; 4] {
            std::array::from_fn(|j| {
                (0..3).map(|k| cam_to_work[i][k] * rows[k][j]).sum::<f64>() as f32
            })
        };
        [
            out(0),
            out(1),
            out(2),
            rows[3].map(|v| v as f32),
            [1.0, 0.0, 0.0, 0.0],
        ]
    }

    /// The pass over the finished picture in `display`, or `None` where the channels are as they were. `opaque`: for
    /// something that holds no transparency (a film's frame), where no fill is black.
    pub fn uniform(
        &self,
        developed: bool,
        display: DisplaySpace,
        headroom: f64,
        opaque: bool,
    ) -> Option<ChannelParams> {
        if self.is_identity() {
            return None;
        }
        let to_srgb = match display {
            DisplaySpace::Srgb => mat::IDENTITY,
            DisplaySpace::DisplayP3 => {
                mat::mul(&mat::REC2020_TO_SRGB, &mat::inverse(&mat::REC2020_TO_P3))
            }
            DisplaySpace::Rec2020 => mat::REC2020_TO_SRGB,
        };
        let background = match (self.fill, opaque) {
            (true, _) => Some(self.background.srgb()),
            (false, true) => Some([0.0; 3]),
            (false, false) => None,
        };
        let here = self.stage_on(developed) == ChannelStage::Picture;
        Some(ChannelParams {
            to_srgb: to_mat3(&to_srgb),
            from_srgb: to_mat3(&match display {
                DisplaySpace::Srgb => mat::IDENTITY,
                _ => mat::inverse(&to_srgb),
            }),
            rows: self.rows().map(|r| r.map(|v| v as f32)),
            background: background
                .map_or([0.0; 4], |[r, g, b]| [r as f32, g as f32, b as f32, 1.0]),
            flags: [here as u8 as f32, headroom.max(1.0) as f32, 0.0, 0.0],
        })
    }

    /// Whether the picture this makes can be transparent somewhere: alpha isn't full everywhere, and nothing is behind.
    pub fn transparent(&self) -> bool {
        !self.fill && (self.alpha != Channel::Alpha || self.off.contains(&Channel::Alpha))
    }
}

/// The channels' pass over the finished picture (`client/channels.wgsl`, 192 bytes). Its WGSL declaration,
/// `shaders/uniforms/channel_params.wgsl`, is generated from this struct (`tonality-uniform`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct ChannelParams {
    /// The picture's display-linear primaries → linear sRGB, and back: a swap gives one picture on every screen.
    #[uniform(wgsl = "mat3x3f")]
    pub to_srgb: [[f32; 4]; 3],
    #[uniform(wgsl = "mat3x3f")]
    pub from_srgb: [[f32; 4]; 3],
    /// Red's, green's, blue's and alpha's: how much of red, green and blue each takes, and a constant.
    pub rows: [[f32; 4]; 4],
    /// The colour behind, sRGB-encoded; w 1, or 0 for no fill, which leaves the picture's alpha.
    pub background: [f32; 4],
    /// x: 1 to change the channels here, 0 where the photosites' already were; y: the most a channel holds (the
    /// display's headroom over SDR white, 1 for SDR); z, w unused.
    pub flags: [f32; 4],
}

/// OKLab → linear sRGB (Björn Ottosson, "A perceptual color space for image processing", 2020).
fn oklab_to_srgb([l, a, b]: V3) -> V3 {
    let cube = |v: f64| v * v * v;
    let (l, m, s) = (
        cube(l + 0.3963377774 * a + 0.2158037573 * b),
        cube(l - 0.1055613458 * a - 0.0638541728 * b),
        cube(l - 0.0894841775 * a - 1.2914855480 * b),
    );
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

impl Backdrop {
    /// The colour, sRGB-encoded. Saturation is a share of the most OKLab chroma sRGB holds at this hue and lightness
    /// (24 halvings from 0.4, past any), so 100 is a full colour at every luminance and none is clipped.
    pub fn srgb(&self) -> V3 {
        let l = self.luminance.clamp(0.0, 100.0) / 100.0;
        let (sin, cos) = self.hue.to_radians().sin_cos();
        let at = |c: f64| oklab_to_srgb([l, c * cos, c * sin]);
        let fits = |c: f64| at(c).iter().all(|v| (-1e-6..=1.0 + 1e-6).contains(v));
        let (mut lo, mut hi) = (0.0, 0.4);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if fits(mid) { lo = mid } else { hi = mid }
        }
        at(lo * self.saturation.clamp(0.0, 100.0) / 100.0).map(|v| {
            let v = v.clamp(0.0, 1.0);
            if v <= 0.0031308 {
                12.92 * v
            } else {
                1.055 * v.powf(1.0 / 2.4) - 0.055
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swapped() -> Channels {
        Channels {
            red: Channel::Blue,
            blue: Channel::Red,
            ..Default::default()
        }
    }

    fn dot(r: [f32; 4], v: [f64; 4]) -> f64 {
        r.iter().zip(v).map(|(a, b)| f64::from(*a) * b).sum()
    }

    #[test]
    fn at_rest_there_is_no_pass() {
        let c = Channels::default();
        assert!(c.is_identity());
        assert!(c.uniform(false, DisplaySpace::Srgb, 1.0, false).is_none());
        // A background alone shows nowhere: the picture is opaque.
        let c = Channels {
            fill: false,
            ..Default::default()
        };
        assert!(c.uniform(false, DisplaySpace::Srgb, 1.0, false).is_none());
        assert!(!c.transparent());
    }

    /// The photosites' swap over the working colour is the swap in the camera's colour.
    #[test]
    fn photosites_change_places_in_the_cameras_colour() {
        let m = [[0.7, 0.2, 0.1], [0.1, 1.1, -0.2], [0.02, -0.3, 1.28]];
        let cam = [0.31, 0.52, 0.17];
        let w = mat::apply(&m, &cam);
        let v = [w[0], w[1], w[2], 1.0];
        let u = swapped().site_uniform(&m);
        let want = mat::apply(&m, &[cam[2], cam[1], cam[0]]);
        for i in 0..3 {
            assert!((dot(u[i], v) - want[i]).abs() < 1e-6, "{i}");
        }
        assert!((dot(u[3], v) - 1.0).abs() < 1e-6, "alpha is full");
        assert_eq!(u[4][0], 1.0);

        // Alpha and red change places: red full, the opacity red's photosites'.
        let c = Channels {
            red: Channel::Alpha,
            alpha: Channel::Red,
            ..Default::default()
        };
        let u = c.site_uniform(&m);
        let want = mat::apply(&m, &[1.0, cam[1], cam[2]]);
        for i in 0..3 {
            assert!((dot(u[i], v) - want[i]).abs() < 1e-6, "{i}");
        }
        assert!((dot(u[3], v) - cam[0]).abs() < 1e-6);
    }

    #[test]
    fn a_block_turned_off_gives_nothing_wherever_it_stands() {
        let c = Channels {
            off: vec![Channel::Red],
            ..swapped()
        };
        let u = c.uniform(true, DisplaySpace::Srgb, 1.0, false).unwrap();
        assert_eq!(u.rows[0], [0.0, 0.0, 1.0, 0.0], "red shows blue");
        assert_eq!(u.rows[2], [0.0; 4], "blue would have shown red");
        assert_eq!(u.rows[3], [0.0, 0.0, 0.0, 1.0]);
    }

    /// Photosites are a RAW's; a developed file under such an edit changes its finished picture's channels.
    #[test]
    fn a_developed_file_has_only_the_finished_picture() {
        let c = Channels {
            stage: ChannelStage::Photosites,
            ..swapped()
        };
        let here = |developed| {
            c.uniform(developed, DisplaySpace::Srgb, 1.0, false)
                .unwrap()
                .flags[0]
        };
        assert_eq!((here(false), here(true)), (0.0, 1.0));
    }

    #[test]
    fn the_background_is_a_colour_or_nothing() {
        assert_eq!(Backdrop::default().srgb(), [0.0; 3]);
        let white = Backdrop {
            luminance: 100.0,
            ..Default::default()
        };
        assert!(white.srgb().iter().all(|v| (v - 1.0).abs() < 1e-3));
        // A full colour touches sRGB's edge at any luminance, and half of it is inside.
        for hue in [0.0, 29.0, 110.0, 142.0, 264.0, 328.0] {
            for luminance in [20.0, 50.0, 85.0] {
                let at = |saturation| {
                    Backdrop {
                        hue,
                        saturation,
                        luminance,
                    }
                    .srgb()
                };
                let edge = |c: V3| c.iter().any(|v| *v < 0.02 || *v > 0.999);
                assert!(edge(at(100.0)), "{hue} {luminance}: {:?}", at(100.0));
                assert!(!edge(at(25.0)), "{hue} {luminance}: {:?}", at(25.0));
            }
        }
        let clear = Channels {
            off: vec![Channel::Alpha],
            fill: false,
            ..Default::default()
        };
        assert!(clear.transparent());
        let w = |opaque| {
            clear
                .uniform(true, DisplaySpace::Srgb, 1.0, opaque)
                .unwrap()
                .background
        };
        assert_eq!((w(false), w(true)), ([0.0; 4], [0.0, 0.0, 0.0, 1.0]));
    }

    #[test]
    fn stored_as_said() {
        let c: Channels = serde_json::from_str(r#"{"red":"blue","blue":"red"}"#).unwrap();
        assert_eq!(c, swapped());
        let c: Channels = serde_json::from_str(
            r#"{"alpha":"red","red":"alpha","fill":false,"stage":"photosites"}"#,
        )
        .unwrap();
        assert!(!c.fill && c.stage == ChannelStage::Photosites);
        let back: Channels = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
