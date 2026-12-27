// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Parity harness: the same composed WGSL, the same packed uniforms, the same source pixels, rendered by
//! wgpu natively and by WebGPU in a browser. Output must match perceptually: mean ΔE2000 ≤ 0.5, p99 ≤ 2.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tonality_color::camera::{Calibration, CameraColor};
use tonality_color::params::{EditParams, MaskAdjustment, MixerBand, WhiteBalanceMode};
use tonality_color::{DisplaySpace, SourceKind};
use tonality_engine::{DevelopPass, Gpu, RgbaF32};

// The bounds are the colour crate's, so the contract with the phone (`contract/server/pipeline.json`) reads them
// from the same place.
pub use tonality_color::parity::{MEAN_LIMIT, P99_LIMIT, ciede2000, lab, p99_index};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    width: u32,
    height: u32,
    /// `<name>.lens.bin` holds lens-pass uniforms, run over the source before develop.
    #[serde(default)]
    lens: bool,
    /// `<name>.mask<i>.u8`, one byte a pixel at `mask_size`, `<name>.masks.bin` their uniforms and
    /// `<name>.curves.f32` the layers' curves.
    #[serde(default)]
    masks: u32,
    #[serde(default)]
    mask_size: [u32; 2],
    /// `<name>.mono.f32` holds black and white's table over the colour cube.
    #[serde(default)]
    mono: bool,
    /// `<name>.spots.json` holds retouch spots (with the camera's as-shot multipliers), applied to the source
    /// before anything else.
    #[serde(default)]
    spots: bool,
    /// `<name>.profile.bin`, `.profile_hs.f32` and `.profile_lt.f32`: the camera profile pass's uniform and tables.
    #[serde(default)]
    profile: bool,
    /// `<name>.defringe.bin` holds the defringe pass's uniform, run over develop's input.
    #[serde(default)]
    defringe: bool,
    /// `<name>.channels.bin` holds the channels' pass's uniform, run over the finished picture.
    #[serde(default)]
    channels: bool,
    /// `<name>.look.bin` holds the LUT pass's uniform and `<name>.look.f32` its table, RGBA floats this many on
    /// a side; 0 for no LUT.
    #[serde(default)]
    look: u32,
    /// `<name>.slide_exposure.f32` and `<name>.slide_response.f32` hold a colour stock's two tables.
    #[serde(default)]
    slide: bool,
}

/// The parity case's LUT: a warm, contrasty grade that mixes channels, 17 on a side.
fn parity_lut() -> tonality_color::lut::CubeLut {
    let n = 17u32;
    let m = (n - 1) as f32;
    tonality_color::lut::CubeLut {
        title: Some("parity".into()),
        size: n,
        domain_min: [0.0; 3],
        domain_max: [1.0; 3],
        table: (0..n * n * n)
            .map(|i| {
                let c = [i % n, (i / n) % n, i / (n * n)].map(|v| v as f32 / m);
                [
                    (c[0] * 0.9 + c[1] * 0.15).powf(1.2).min(1.0),
                    (c[1] * 0.95 + 0.03 * c[2]).powf(1.1),
                    (c[2] * 0.8 + 0.1 * c[0]).powf(0.9),
                ]
            })
            .collect(),
    }
}

/// Masks for the parity case, at half the image's size so both renderers interpolate them: a soft disc and a
/// diagonal ramp.
const MASK_SIZE: [u32; 2] = [256, 128];

fn synthetic_masks() -> [Vec<u8>; 2] {
    let [w, h] = MASK_SIZE;
    let at = |f: &dyn Fn(f64, f64) -> f64| {
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                (f((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64).clamp(0.0, 1.0)
                    * 255.0)
                    .round() as u8
            })
            .collect::<Vec<u8>>()
    };
    let disc = at(&|u, v| 1.0 - (((u - 0.4) * 2.0).hypot(v - 0.5) * 3.0 - 0.6).clamp(0.0, 1.0));
    let ramp = at(&|u, v| u * 0.7 + v * 0.3);
    [disc, ramp]
}

/// The ZV-1 at 9.4 mm from its own tables (tonality_raw::lens), with a vignetting curve added so every part
/// of the lens pass — warp, per-channel CA, gain — runs in both renderers.
fn zv1() -> tonality_color::lens::LensProfile {
    use tonality_color::lens::Curve;
    let knots = |v: &[f64], scale: f64| {
        Curve(
            v.iter()
                .enumerate()
                .map(|(i, &x)| [i as f64 / (v.len() - 1) as f64, 1.0 + x * scale])
                .collect(),
        )
    };
    tonality_color::lens::LensProfile {
        id: "sony".into(),
        label: "From the file (Sony)".into(),
        center: [0.5, 0.5],
        distortion: Some(knots(
            &[
                1265.0, 1218.0, 1083.0, 860.0, 562.0, 209.0, -179.0, -580.0, -972.0, -1353.0,
                -1725.0,
            ],
            1.0 / 16384.0,
        )),
        ca_red: Some(knots(
            &[
                0.0, 0.0, 128.0, 128.0, 128.0, 256.0, 384.0, 512.0, 896.0, 1152.0, 1536.0,
            ],
            1.0 / 2097152.0,
        )),
        ca_blue: Some(knots(
            &[
                0.0, 896.0, 1024.0, 1024.0, 768.0, 512.0, 256.0, 0.0, 128.0, 0.0, 256.0,
            ],
            1.0 / 2097152.0,
        )),
        vignetting: Some(Curve(vec![[0.0, 1.0], [0.5, 1.15], [1.0, 1.9]])),
        required: true,
    }
}

fn adobe(m: [f64; 9]) -> [[f64; 3]; 3] {
    let m = m.map(|v| v / 10000.0);
    [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]
}

fn nikon_d850() -> CameraColor {
    CameraColor {
        as_shot_mul: [2.0996, 1.0, 1.4453],
        calibrations: vec![Calibration {
            temperature_k: 6504.0,
            xyz_to_camera: adobe([
                10405.0, -3755.0, -1270.0, -5461.0, 13787.0, 1793.0, -1040.0, 2015.0, 6785.0,
            ]),
        }],
        baseline_exposure: None,
        profile: None,
    }
}

/// A synthetic camera profile: a forward matrix pair, a HueSatMap that turns hues by an amount that varies round
/// the circle and with saturation, and a LookTable whose value divisions lift the shadows' saturation.
fn test_profile() -> tonality_color::dcp::Profile {
    use tonality_color::dcp::{HsvTable, Profile};
    let table = |dims: [u32; 3], f: &dyn Fn(u32, u32, u32) -> [f32; 3]| HsvTable {
        dims,
        data: (0..dims[2])
            .flat_map(|v| (0..dims[0]).flat_map(move |h| (0..dims[1]).map(move |s| (h, s, v))))
            .flat_map(|(h, s, v)| f(h, s, v))
            .collect(),
        srgb: false,
    };
    let fm = |k: f64| {
        [
            [0.62 + k, 0.21, 0.13],
            [0.27, 0.70 - k, 0.03],
            [0.03, 0.11, 0.68],
        ]
    };
    Profile {
        name: "Synthetic".into(),
        forward: vec![(2856.0, fm(0.02)), (6504.0, fm(0.0))],
        hue_sat: vec![
            (
                2856.0,
                table([24, 8, 1], &|h, s, _| {
                    [8.0 * (h as f32 * 0.5).sin(), 1.0 + 0.05 * s as f32, 1.0]
                }),
            ),
            (
                6504.0,
                table([24, 8, 1], &|h, s, _| {
                    [6.0 * (h as f32 * 0.5).cos(), 1.0 - 0.03 * s as f32, 1.0]
                }),
            ),
        ],
        look: Some(table([12, 6, 8], &|_, s, v| {
            [
                2.0,
                1.0 + 0.1 * (7 - v) as f32 / 7.0 * s as f32 / 5.0,
                1.0 - 0.02 * v as f32,
            ]
        })),
    }
}

fn fujifilm_xt4() -> CameraColor {
    CameraColor {
        as_shot_mul: [1.8672, 1.0, 1.7109],
        calibrations: vec![Calibration {
            temperature_k: 6504.0,
            xyz_to_camera: adobe([
                13426.0, -6334.0, -1177.0, -4244.0, 12136.0, 2371.0, -580.0, 1303.0, 5980.0,
            ]),
        }],
        baseline_exposure: None,
        profile: None,
    }
}

/// Synthetic camera-native source: exposure ramp, hue sweep, brightness × saturation grid, clipped highlights.
fn synthetic(camera: &CameraColor, width: u32, height: u32) -> RgbaF32 {
    let m = camera.as_shot_mul;
    let neutral = [1.0 / m[0], 1.0, 1.0 / m[2]];
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f64 / (width - 1) as f64;
            let band = y * 4 / height;
            let fy = ((y * 4) % height) as f64 / (height / 4) as f64 / 4.0;
            let (rgb, clip) = match band {
                0 => {
                    let v = 2f64.powf(-12.0 + 15.0 * fx);
                    (neutral.map(|n| n * v), 0.0)
                }
                1 => {
                    let h = std::f64::consts::TAU * fx;
                    let s = [0.0, 1.0, 2.0]
                        .map(|k| 0.5 + 0.5 * (h + k * std::f64::consts::TAU / 3.0).cos());
                    (
                        [s[0] * neutral[0], s[1], s[2] * neutral[2]].map(|v| 0.25 * v),
                        0.0,
                    )
                }
                2 => {
                    let v = 2f64.powf(-4.0 + 7.0 * fx);
                    let sat = fy * 4.0;
                    let c = [1.0, 0.35, 0.1].map(|p| 1.0 - sat * (1.0 - p));
                    (
                        [c[0] * neutral[0], c[1], c[2] * neutral[2]].map(|v2| v2 * v),
                        0.0,
                    )
                }
                _ => {
                    let v = 0.5 + 1.5 * fx;
                    (
                        [v.min(1.0) * 0.9, v.min(1.0), (v * 1.1).min(1.0) * 0.8],
                        (fx * 1.4 - 0.2).clamp(0.0, 1.0),
                    )
                }
            };
            data.extend_from_slice(&[rgb[0] as f32, rgb[1] as f32, rgb[2] as f32, clip as f32]);
        }
    }
    RgbaF32 {
        width,
        height,
        data,
    }
}

type Fixture = (
    String,
    CameraColor,
    SourceKind,
    EditParams,
    DisplaySpace,
    Option<tonality_color::lens::LensProfile>,
);

fn cases() -> Vec<Fixture> {
    let mut graded = EditParams::default();
    graded.white_balance.mode = WhiteBalanceMode::Custom;
    graded.white_balance.temperature_k = 4300.0;
    graded.white_balance.tint = 12.0;
    graded.exposure.ev = 1.3;
    graded.tone.contrast = 1.4;
    graded.tone.curve = vec![[0.0, 0.02], [0.25, 0.18], [0.7, 0.8], [1.0, 0.97]];
    graded.mixer.blue = MixerBand {
        hue: 0.0,
        saturation: 0.0,
        luminance: -40.0,
    };
    graded.mixer.orange = MixerBand {
        hue: 0.0,
        saturation: 30.0,
        luminance: 10.0,
    };
    graded.mixer.green = MixerBand {
        hue: 50.0,
        saturation: -20.0,
        luminance: 0.0,
    };

    let mut dark = EditParams::default();
    dark.exposure.ev = -2.0;
    dark.tone.contrast = 0.7;
    dark.tone.black_ev = -8.0;
    dark.tone.white_ev = 4.0;

    // A developed file (an iPhone HEIC's Display P3): the display-referred tone path, with every control moved.
    let mut phone = EditParams::default();
    phone.exposure.ev = 0.6;
    phone.tone.contrast = 1.3;
    phone.tone.white_ev = 3.5;
    phone.tone.black_ev = -9.0;
    phone.tone.curve = vec![[0.0, 0.0], [0.25, 0.22], [0.75, 0.8], [1.0, 1.0]];
    phone.mixer.orange = MixerBand {
        hue: 0.0,
        saturation: 20.0,
        luminance: 5.0,
    };
    let heic = || tonality_raw::SourceSpace::DisplayP3.camera_color();

    // Two masks, one inverted, every control moved: the mask stage in both renderers.
    let mut masked = graded.clone();
    masked.masks = vec![
        MaskAdjustment {
            mask: "subject".into(),
            exposure: 1.0,
            contrast: 30.0,
            saturation: -40.0,
            temperature: 40.0,
            ..Default::default()
        },
        MaskAdjustment {
            mask: "skin".into(),
            invert: true,
            amount: 70.0,
            exposure: -0.7,
            tint: -30.0,
            saturation: 25.0,
            ..Default::default()
        },
    ];

    // Layers reaching the whole edit: their own white and black points, curves and mixer, on a RAW and on a
    // developed file, whose tone path the layer's parameters blend through differently.
    let layer_mixer = tonality_color::params::Mixer {
        blue: MixerBand {
            hue: -30.0,
            saturation: 60.0,
            luminance: 20.0,
        },
        red: MixerBand {
            hue: 20.0,
            saturation: -50.0,
            luminance: -10.0,
        },
        ..Default::default()
    };
    let layers = vec![
        MaskAdjustment {
            mask: "subject".into(),
            whites: -60.0,
            blacks: 40.0,
            curve: vec![[0.0, 0.05], [0.25, 0.32], [0.75, 0.7], [1.0, 0.95]],
            exposure: 0.4,
            ..Default::default()
        },
        MaskAdjustment {
            mask: "brush".into(),
            invert: true,
            amount: 80.0,
            mixer: layer_mixer,
            contrast: -20.0,
            whites: 30.0,
            ..Default::default()
        },
    ];
    let layered = EditParams {
        masks: layers.clone(),
        ..graded.clone()
    };
    let phone_layered = EditParams {
        masks: layers,
        ..phone.clone()
    };

    // Black and white: a film type behind a filter, read from the table over the colour cube; with layers too.
    let mono = |e: &EditParams, film: &str, filter: &str| EditParams {
        monochrome: Some(tonality_color::params::Monochrome {
            film: film.into(),
            filter: filter.into(),
            ..Default::default()
        }),
        ..e.clone()
    };
    let (graded_mono, layered_mono) = (
        mono(&graded, "panchromatic", "red"),
        mono(&layered, "orthochromatic", "none"),
    );

    // Grain: the hash and both octaves, in black and white, in colour and on a developed file.
    let grain = |e: &EditParams, amount: f64, size: f64| EditParams {
        grain: Some(tonality_color::params::Grain {
            amount,
            size,
            layered: false,
        }),
        ..e.clone()
    };
    let (grain_mono, grain_colour, grain_heic) = (
        grain(&graded_mono, 80.0, 100.0),
        grain(&graded, 60.0, 30.0),
        grain(&phone, 100.0, 100.0),
    );
    // Film rendering (module `film`): the per-channel curves blended with the neutral path, with and without
    // layers on top; its halation, the red layer's exposure blurred over the map each side builds; grain per dye
    // layer, three noises each by its own layer's density.
    let film = |e: &EditParams| EditParams {
        film: Some(tonality_color::params::Film {
            amount: 80.0,
            interlayer: 60.0,
            ..Default::default()
        }),
        ..e.clone()
    };
    let (graded_film, layered_film) = (film(&graded), film(&layered));
    let film_halation = EditParams {
        film: Some(tonality_color::params::Film {
            halation: 100.0,
            ..graded_film.film.clone().unwrap()
        }),
        ..graded_film.clone()
    };
    let grain_film = grain(&graded_film, 60.0, 30.0);
    let mut grain_film_layers = grain(&graded_film, 70.0, 40.0);
    grain_film_layers.grain.as_mut().unwrap().layered = true;
    // A colour stock from its file: the synthetic one, through the stand-in standards.
    let slide = |e: &EditParams, amount: f64, light: &str| EditParams {
        film: Some(tonality_color::params::Film {
            amount,
            stock: "tonality-synthetic-colour".into(),
            light: light.into(),
            ..Default::default()
        }),
        ..e.clone()
    };
    let (slide_graded, slide_mixed) = (
        slide(&graded, 100.0, "daylight"),
        slide(&layered, 70.0, "tungsten"),
    );
    // Black and white under a light other than daylight.
    let mut mono_tungsten = grain(&layered_mono, 50.0, 60.0);
    mono_tungsten.monochrome.as_mut().unwrap().light = "tungsten".into();
    // Developers (every build: the stages are not gated): adjacency through the map each side builds from the
    // picture, development, compensation, the stain's grain masking; and a light other than daylight.
    let developed_mono = |e: &EditParams, developer: &str, development: f64, light: &str| {
        let mut e = e.clone();
        let m = e.monochrome.as_mut().unwrap();
        (m.developer, m.development, m.light) = (developer.into(), development, light.into());
        e
    };
    let dev_acutance = developed_mono(&grain_mono, "acutance", 1.0, "daylight");
    let dev_staining = developed_mono(
        &grain(&layered_mono, 50.0, 60.0),
        "staining",
        -1.0,
        "tungsten",
    );
    let dev_compensating = developed_mono(&graded_mono, "compensating", 0.5, "white-balance");
    // A stock from its file: the synthetic test stock's sensitivity and curve (`SYNTHETIC_STOCK`), with grain and
    // a developer, and behind a red filter.
    let mut stock_grain = developed_mono(&grain_mono, "staining", 0.0, "daylight");
    stock_grain.monochrome.as_mut().unwrap().film = "tonality-synthetic".into();
    let mut stock_red = graded_mono.clone();
    stock_red.monochrome.as_mut().unwrap().film = "tonality-synthetic".into();
    // Alternative processes: the black and white printed as a cyanotype, and made as a tintype.
    let process = |name: &str| {
        let mut e = graded_mono.clone();
        e.monochrome.as_mut().unwrap().process = name.into();
        e
    };
    let (cyanotype, tintype) = (process("cyanotype"), process("tintype"));
    let mut lens = EditParams {
        lens: Some(tonality_color::params::Lens {
            profile: "sony".into(),
            ..Default::default()
        }),
        ..graded.clone()
    };
    lens.lens.as_mut().unwrap().lateral_ca = 150.0;

    // Defringe both bands, wide, so the hue band's purples and greens beside the bands' edges are taken.
    let defringe = EditParams {
        defringe: Some(tonality_color::params::Defringe {
            purple: 100.0,
            green: 80.0,
            purple_hue: [260.0, 350.0],
            ..Default::default()
        }),
        ..graded.clone()
    };

    // A colour range's uniformity on the first synthetic mask: hue and saturation pulled toward its centre.
    let mut uniformity = masked.clone();
    uniformity.masks[0].mask = tonality_color::color_range::COLOR.into();
    uniformity.masks[0].color = Some(tonality_color::color_range::ColorRange {
        hue: 40.0,
        uniformity_hue: 80.0,
        uniformity_saturation: 60.0,
        ..Default::default()
    });

    // Red and blue in each other's place, green off or alpha fed by green, over a colour and over nothing.
    use tonality_color::channels::{Backdrop, Channel, ChannelStage, Channels};
    let channels = |c: Channels| EditParams {
        channels: Some(c),
        ..graded.clone()
    };
    let swapped = Channels {
        red: Channel::Blue,
        blue: Channel::Red,
        ..Default::default()
    };
    let sites = channels(Channels {
        stage: ChannelStage::Photosites,
        alpha: Channel::Green,
        green: Channel::Alpha,
        background: Backdrop {
            hue: 250.0,
            saturation: 70.0,
            luminance: 40.0,
        },
        ..swapped.clone()
    });
    let picture = channels(Channels {
        off: vec![Channel::Green],
        ..swapped.clone()
    });
    let clear = channels(Channels {
        alpha: Channel::Red,
        red: Channel::Alpha,
        fill: false,
        ..Default::default()
    });

    #[cfg_attr(not(feature = "luts"), allow(unused_mut))]
    let mut cases: Vec<Fixture> = vec![
        (
            "channels-sites".into(),
            nikon_d850(),
            SourceKind::Raw,
            sites,
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            "channels-picture".into(),
            nikon_d850(),
            SourceKind::Raw,
            picture,
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            "channels-clear".into(),
            nikon_d850(),
            SourceKind::Raw,
            clear,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "defringe".into(),
            nikon_d850(),
            SourceKind::Raw,
            defringe,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "as-shot-srgb".into(),
            nikon_d850(),
            SourceKind::Raw,
            EditParams::default(),
            DisplaySpace::Srgb,
            None,
        ),
        (
            "graded-p3".into(),
            nikon_d850(),
            SourceKind::Raw,
            graded.clone(),
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            "xtrans-dark".into(),
            fujifilm_xt4(),
            SourceKind::Raw,
            dark,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "heic-default".into(),
            heic(),
            SourceKind::Developed,
            EditParams::default(),
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            "heic-graded".into(),
            heic(),
            SourceKind::Developed,
            phone,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "lens-zv1".into(),
            nikon_d850(),
            SourceKind::Raw,
            lens,
            DisplaySpace::Srgb,
            Some(zv1()),
        ),
        (
            "uniformity".into(),
            nikon_d850(),
            SourceKind::Raw,
            uniformity,
            DisplaySpace::Srgb,
            None,
        ),
        (
            // The tone pad: X past halfway to per channel, Y full — the path to white in J, M, h
            // (`shaders/common/jmh.wgsl`), on a bright graded frame so most of it bleaches.
            "tone-pad".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.tone.per_channel = 60.0;
                e.tone.to_white = 100.0;
                e
            },
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            // The look stage before the tones in J, M, h (`develop/look.wgsl`): the graded frame's mixer bands moved
            // to the scene, Vibrance, and Primaries folded into the camera's matrix.
            "look".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.mixer.scene = true;
                e.vibrance = 45.0;
                e.primaries = Some(tonality_color::params::Primaries {
                    red_hue: -40.0,
                    blue_saturation: 30.0,
                    ..Default::default()
                });
                e
            },
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            // Gamut mapping in J, M, h (`develop/output.wgsl`) for an sRGB display, on the bright graded frame.
            "gamut-map".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.saturation = 40.0;
                e.tone.gamut_map = 100.0;
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            "masks".into(),
            nikon_d850(),
            SourceKind::Raw,
            masked,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "layers".into(),
            nikon_d850(),
            SourceKind::Raw,
            layered.clone(),
            DisplaySpace::Srgb,
            None,
        ),
        (
            "heic-layers".into(),
            heic(),
            SourceKind::Developed,
            phone_layered,
            DisplaySpace::DisplayP3,
            None,
        ),
        (
            // Colour grading's three ranges and the global wheel, with the crossover moved.
            "grading".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                use tonality_color::params::{ColorGrading, GradeWheel};
                let mut e = graded.clone();
                e.color_grading = Some(ColorGrading {
                    shadows: GradeWheel {
                        hue: 230.0,
                        saturation: 60.0,
                        luminance: -20.0,
                    },
                    midtones: GradeWheel {
                        hue: 60.0,
                        saturation: 25.0,
                        luminance: 5.0,
                    },
                    highlights: GradeWheel {
                        hue: 70.0,
                        saturation: 45.0,
                        luminance: 10.0,
                    },
                    global: GradeWheel {
                        hue: 150.0,
                        saturation: 10.0,
                        luminance: 0.0,
                    },
                    blending: 70.0,
                    balance: -30.0,
                });
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // Texture raised and Clarity lowered, then the other way: the browser builds the local-contrast map
            // with the same guided passes the server does.
            "local".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.presence = Some(tonality_color::params::Presence {
                    texture: 60.0,
                    clarity: 80.0,
                    dehaze: 0.0,
                });
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // Dehaze: the dark channel, the airlight found on the GPU, the transmission refined — the browser's
            // passes against the server's.
            "dehaze".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.presence = Some(tonality_color::params::Presence {
                    dehaze: 70.0,
                    ..Default::default()
                });
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // The light stage (`PROCESS_VERSION` 10): Highlights, Shadows and Contrast per pixel, in stops.
            "light".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = EditParams::default();
                e.tone.highlights = -70.0;
                e.tone.shadows = 45.0;
                e.tone.contrast = 1.35;
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // Light by region: Highlights well below zero reads the local-contrast map's clarity band.
            "light-region".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                let mut e = EditParams::default();
                e.tone.highlights = -70.0;
                e.tone.shadows = 45.0;
                e.tone.contrast = 1.35;
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // The light stage (`PROCESS_VERSION` 10): Highlights, Shadows and Contrast per pixel, in stops.
            "heic-light".into(),
            heic(),
            SourceKind::Developed,
            {
                let mut e = EditParams::default();
                e.tone.highlights = -70.0;
                e.tone.shadows = 45.0;
                e.tone.contrast = 1.35;
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // Retouch: a heal, a clone and a red eye on the source before develop, in both renderers.
            "retouch".into(),
            nikon_d850(),
            SourceKind::Raw,
            {
                use tonality_color::params::{Spot, SpotKind};
                let mut e = graded.clone();
                e.spots = vec![
                    Spot {
                        kind: SpotKind::Heal,
                        at: [0.3, 0.5],
                        from: [0.6, 0.4],
                        radius: 0.05,
                        ..Default::default()
                    },
                    Spot {
                        kind: SpotKind::Clone,
                        at: [0.8, 0.3],
                        from: [0.2, 0.7],
                        radius: 0.04,
                        feather: 50.0,
                        opacity: 80.0,
                    },
                    Spot {
                        kind: SpotKind::RedEye,
                        at: [0.5, 0.8],
                        from: [0.5, 0.8],
                        radius: 0.06,
                        ..Default::default()
                    },
                ];
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            // A camera profile from the file: forward matrices, a HueSatMap and a LookTable with value divisions,
            // run by the profile pass in both renderers.
            "profile".into(),
            {
                let mut c = nikon_d850();
                c.profile = Some(Box::new(test_profile()));
                c
            },
            SourceKind::Raw,
            {
                let mut e = graded.clone();
                e.camera_profile = Some(tonality_color::params::FILE_PROFILE.into());
                e
            },
            DisplaySpace::Srgb,
            None,
        ),
        (
            "mono-red".into(),
            nikon_d850(),
            SourceKind::Raw,
            graded_mono,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "mono-ortho-layers".into(),
            nikon_d850(),
            SourceKind::Raw,
            layered_mono,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "grain-mono".into(),
            nikon_d850(),
            SourceKind::Raw,
            grain_mono,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "grain-colour".into(),
            nikon_d850(),
            SourceKind::Raw,
            grain_colour,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "mono-tungsten-layers".into(),
            nikon_d850(),
            SourceKind::Raw,
            mono_tungsten,
            DisplaySpace::Srgb,
            None,
        ),
        (
            "grain-heic".into(),
            heic(),
            SourceKind::Developed,
            grain_heic,
            DisplaySpace::DisplayP3,
            None,
        ),
    ];
    for (name, edit, display) in [
        ("dev-acutance", dev_acutance, DisplaySpace::Srgb),
        ("dev-staining-layers", dev_staining, DisplaySpace::Srgb),
        (
            "dev-compensating",
            dev_compensating,
            DisplaySpace::DisplayP3,
        ),
        ("stock-synthetic", stock_grain, DisplaySpace::Srgb),
        ("stock-synthetic-red", stock_red, DisplaySpace::Srgb),
        ("cyanotype", cyanotype, DisplaySpace::Srgb),
        ("tintype", tintype, DisplaySpace::Srgb),
        ("film", graded_film, DisplaySpace::Srgb),
        ("film-layers", layered_film, DisplaySpace::DisplayP3),
        ("film-halation", film_halation, DisplaySpace::Srgb),
        ("grain-film", grain_film, DisplaySpace::Srgb),
        ("grain-film-layers", grain_film_layers, DisplaySpace::Srgb),
        ("slide-synthetic", slide_graded, DisplaySpace::Srgb),
        (
            "slide-synthetic-mixed",
            slide_mixed,
            DisplaySpace::DisplayP3,
        ),
    ] {
        cases.push((
            name.into(),
            nikon_d850(),
            SourceKind::Raw,
            edit,
            display,
            None,
        ));
    }
    // A film negative inverted by its density, its base an orange mask (every build: the stage is not gated).
    cases.push((
        "negative".into(),
        nikon_d850(),
        SourceKind::Raw,
        EditParams {
            negative: Some(tonality_color::params::Negative {
                base: [0.9, 0.55, 0.3],
                gamma: 0.6,
            }),
            ..graded.clone()
        },
        DisplaySpace::Srgb,
        None,
    ));
    // A LUT at most of its strength, built for video (Rec.709, γ 2.4), over a P3 display (module `luts`).
    #[cfg(feature = "luts")]
    cases.push((
        "look".into(),
        nikon_d850(),
        SourceKind::Raw,
        EditParams {
            lut: Some(tonality_color::lut::LookLut {
                id: "0000000000000000".into(),
                name: "parity".into(),
                amount: 80.0,
                space: tonality_color::lut::LutSpace::Rec709,
            }),
            ..graded.clone()
        },
        DisplaySpace::DisplayP3,
        None,
    ));
    cases
}

/// The synthetic stock the tests use (`crates/color/testdata/synthetic-stock.json`): made for the purpose, it
/// describes no product. `pack_with` takes it only for an edit naming it.
fn synthetic_stock() -> tonality_color::stock::StockModel {
    tonality_color::stock::StockFile::parse(include_bytes!(
        "../../color/testdata/synthetic-stock.json"
    ))
    .expect("the synthetic stock reads")
    .model()
    .expect("it is black and white")
}

/// The synthetic colour stock (`crates/color/testdata/synthetic-colour-stock.json`), which describes no product,
/// profiled through the stand-in standards (`tonality_color::slide::stand_in_standards`), which are no standard:
/// the chain is what both sides are compared on. A small response table keeps the fixtures small.
fn synthetic_slide() -> (
    tonality_color::slide::SlideModel,
    tonality_color::slide::SlideProfile,
) {
    let file = tonality_color::stock::StockFile::parse(include_bytes!(
        "../../color/testdata/synthetic-colour-stock.json"
    ))
    .expect("the synthetic colour stock reads");
    let slide = tonality_color::slide::Slide::from_stock(&file).expect("it is colour");
    let (meter, light) = tonality_color::slide::stand_in_standards();
    let profile = slide.profile_sized(&meter, &light, 33);
    (slide.model(&file.id, &file.name, &profile), profile)
}

pub fn fixtures(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut index = Vec::new();
    let (slide_model, slide_profile) = synthetic_slide();
    for (name, camera, source, edit, display, profile) in cases() {
        let src = synthetic(&camera, 512, 256);
        // With the `masks` module the renderers are given the model masks (here, synthetic textures), so a layer
        // on one renders; the core's renderers aren't, and it weighs nothing.
        let packed = tonality_color::params::pack_with(
            &edit,
            &camera,
            source,
            display,
            &tonality_color::params::Provided {
                model_masks: cfg!(feature = "masks"),
                stock: Some(synthetic_stock()),
                slide: Some(slide_model.clone()),
                ..Default::default()
            },
        );
        std::fs::write(dir.join(format!("{name}.src.f16")), src.to_f16_bytes())?;
        std::fs::write(dir.join(format!("{name}.uniform.bin")), &packed.uniform)?;
        std::fs::write(
            dir.join(format!("{name}.lut.f32")),
            bytemuck::cast_slice(&packed.lut),
        )?;
        let lens = match (&profile, &edit.lens) {
            (Some(p), Some(l)) => {
                let e = tonality_color::lens::effective(p, l, src.width as f64 / src.height as f64);
                let u = tonality_color::lens::pack(
                    &e,
                    p.center,
                    [src.width, src.height],
                    0,
                    [0.0; 2],
                    [0.0; 2],
                );
                std::fs::write(dir.join(format!("{name}.lens.bin")), bytemuck::bytes_of(&u))?;
                true
            }
            _ => false,
        };
        let spots = !edit.spots.is_empty();
        if spots {
            let m = camera.as_shot_mul;
            std::fs::write(
                dir.join(format!("{name}.spots.json")),
                serde_json::to_vec(&serde_json::json!({
                    "spots": edit.spots,
                    "wb": [m[0] as f32, m[1] as f32, m[2] as f32],
                }))?,
            )?;
        }
        let has_profile = packed.profile.is_some();
        if let Some(p) = &packed.profile {
            std::fs::write(dir.join(format!("{name}.profile.bin")), &p.uniform)?;
            std::fs::write(
                dir.join(format!("{name}.profile_hs.f32")),
                bytemuck::cast_slice(&p.hue_sat),
            )?;
            std::fs::write(
                dir.join(format!("{name}.profile_lt.f32")),
                bytemuck::cast_slice(&p.look),
            )?;
        }
        let mono = !packed.mono_lut.is_empty();
        if mono {
            std::fs::write(
                dir.join(format!("{name}.mono.f32")),
                bytemuck::cast_slice(&packed.mono_lut),
            )?;
        }
        let slide = !packed.slide_exposure.is_empty();
        if slide {
            std::fs::write(
                dir.join(format!("{name}.slide_exposure.f32")),
                bytemuck::cast_slice(&packed.slide_exposure),
            )?;
            std::fs::write(
                dir.join(format!("{name}.slide_response.f32")),
                bytemuck::cast_slice(&slide_profile.response),
            )?;
        }
        let look = match &edit.lut {
            Some(l) => {
                let lut = parity_lut();
                let u = l.uniform(display, &lut.header()).unwrap();
                std::fs::write(dir.join(format!("{name}.look.bin")), u)?;
                std::fs::write(
                    dir.join(format!("{name}.look.f32")),
                    bytemuck::cast_slice(&lut.rgba()),
                )?;
                lut.size
            }
            None => 0,
        };
        let defringe = packed.defringe.is_some();
        if let Some(u) = &packed.defringe {
            std::fs::write(dir.join(format!("{name}.defringe.bin")), u)?;
        }
        let channels = packed.channels.is_some();
        if let Some(u) = &packed.channels {
            std::fs::write(dir.join(format!("{name}.channels.bin")), u)?;
        }
        let masks = edit.masks.len().min(2) as u32;
        if masks > 0 {
            for (i, m) in synthetic_masks().iter().take(masks as usize).enumerate() {
                std::fs::write(dir.join(format!("{name}.mask{i}.u8")), m)?;
            }
            std::fs::write(
                dir.join(format!("{name}.masks.bin")),
                bytemuck::bytes_of(&packed.masks),
            )?;
            std::fs::write(
                dir.join(format!("{name}.curves.f32")),
                bytemuck::cast_slice(&packed.mask_curves),
            )?;
        }
        println!(
            "{name}: white balance {:.0} K, tint {:+.1}{}{}",
            packed.temperature_k,
            packed.tint,
            if lens { ", lens pass" } else { "" },
            if masks > 0 {
                format!(", {masks} masks")
            } else {
                String::new()
            }
        );
        index.push(Case {
            name,
            width: src.width,
            height: src.height,
            lens,
            masks,
            mask_size: if masks > 0 { MASK_SIZE } else { [0; 2] },
            mono,
            spots,
            profile: has_profile,
            defringe,
            channels,
            look,
            slide,
        });
    }
    std::fs::write(dir.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}

fn load_index(dir: &Path) -> Result<Vec<Case>> {
    Ok(serde_json::from_slice(
        &std::fs::read(dir.join("index.json"))
            .context("index.json — run `parity fixtures` first")?,
    )?)
}

pub fn native(dir: &Path, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let gpu = Gpu::new_headless()?;
    println!(
        "native adapter: {} ({:?})",
        gpu.adapter_info.name, gpu.adapter_info.backend
    );
    let pass = DevelopPass::new(&gpu)?;
    let lens_pass = tonality_engine::lens::LensPass::new(&gpu)?;
    let retouch = tonality_engine::retouch::RetouchPass::new(&gpu)?;
    for case in load_index(dir)? {
        let src = RgbaF32::from_f16_bytes(
            case.width,
            case.height,
            &std::fs::read(dir.join(format!("{}.src.f16", case.name)))?,
        );
        let uniform = std::fs::read(dir.join(format!("{}.uniform.bin", case.name)))?;
        let lut: Vec<f32> =
            bytemuck::cast_slice(&std::fs::read(dir.join(format!("{}.lut.f32", case.name)))?)
                .to_vec();
        let mut tex = tonality_engine::upload_rgba16(&gpu, &src);
        if case.spots {
            let json: serde_json::Value = serde_json::from_slice(&std::fs::read(
                dir.join(format!("{}.spots.json", case.name)),
            )?)?;
            let spots: Vec<tonality_color::params::Spot> =
                serde_json::from_value(json["spots"].clone())?;
            let wb: [f32; 3] = serde_json::from_value(json["wb"].clone())?;
            let size = [case.width, case.height];
            let px: Vec<_> = spots
                .iter()
                .map(|s| tonality_engine::retouch::PixelSpot::new(s, size, |p| p))
                .collect();
            tex = retouch.apply(&gpu, &tex, &px, wb);
        }
        if case.lens {
            let bytes = std::fs::read(dir.join(format!("{}.lens.bin", case.name)))?;
            let params: tonality_color::lens::LensParams = bytemuck::pod_read_unaligned(&bytes);
            tex = lens_pass.apply(&gpu, &tex, &params, [case.width, case.height]);
        }
        let profile = case
            .profile
            .then(|| -> Result<tonality_color::params::ProfilePass> {
                let f32s = |suffix: &str| -> Result<Vec<f32>> {
                    Ok(bytemuck::pod_collect_to_vec(&std::fs::read(
                        dir.join(format!("{}.{suffix}", case.name)),
                    )?))
                };
                Ok(tonality_color::params::ProfilePass {
                    uniform: std::fs::read(dir.join(format!("{}.profile.bin", case.name)))?,
                    hue_sat: f32s("profile_hs.f32")?,
                    look: f32s("profile_lt.f32")?,
                })
            })
            .transpose()?;
        let mut mask_textures = Vec::new();
        for i in 0..case.masks {
            let bytes = std::fs::read(dir.join(format!("{}.mask{i}.u8", case.name)))?;
            let img = RgbaF32 {
                width: case.mask_size[0],
                height: case.mask_size[1],
                data: bytes.iter().flat_map(|&v| [v as f32 / 255.0; 4]).collect(),
            };
            mask_textures.push(Some(tonality_engine::upload_rgba16(&gpu, &img)));
        }
        let curves: Vec<f32> = if case.masks > 0 {
            bytemuck::cast_slice(&std::fs::read(
                dir.join(format!("{}.curves.f32", case.name)),
            )?)
            .to_vec()
        } else {
            Vec::new()
        };
        let mono: Vec<f32> = if case.mono {
            bytemuck::cast_slice(&std::fs::read(dir.join(format!("{}.mono.f32", case.name)))?)
                .to_vec()
        } else {
            Vec::new()
        };
        let table = |what: &str| -> Result<Vec<f32>> {
            Ok(match case.slide {
                true => bytemuck::cast_slice(&std::fs::read(
                    dir.join(format!("{}.slide_{what}.f32", case.name)),
                )?)
                .to_vec(),
                false => Vec::new(),
            })
        };
        let (slide_exposure, slide_response) = (table("exposure")?, table("response")?);
        let defringe = match case.defringe {
            true => Some(std::fs::read(
                dir.join(format!("{}.defringe.bin", case.name)),
            )?),
            false => None,
        };
        let channels = match case.channels {
            true => Some(std::fs::read(
                dir.join(format!("{}.channels.bin", case.name)),
            )?),
            false => None,
        };
        let (look_uniform, look_table) = match case.look {
            0 => (Vec::new(), Vec::new()),
            _ => (
                std::fs::read(dir.join(format!("{}.look.bin", case.name)))?,
                bytemuck::pod_collect_to_vec::<u8, f32>(&std::fs::read(
                    dir.join(format!("{}.look.f32", case.name)),
                )?),
            ),
        };
        let look = (case.look > 0).then_some(tonality_engine::develop::Look {
            uniform: &look_uniform,
            size: case.look,
            table: &look_table,
        });
        let masks = if case.masks > 0 {
            let params: tonality_color::params::MaskParams = bytemuck::pod_read_unaligned(
                &std::fs::read(dir.join(format!("{}.masks.bin", case.name)))?,
            );
            tonality_engine::Masks {
                params,
                textures: mask_textures.iter().map(Option::as_ref).collect(),
                curves: &curves,
                mono: &mono,
                local: None,
                haze: None,
                density: None,
                profile: profile.as_ref(),
                defringe: defringe.as_deref(),
                channels: channels.as_deref(),
                look,
                slide_exposure: &slide_exposure,
                slide_response: &slide_response,
            }
        } else {
            tonality_engine::Masks {
                mono: &mono,
                profile: profile.as_ref(),
                defringe: defringe.as_deref(),
                channels: channels.as_deref(),
                look,
                slide_exposure: &slide_exposure,
                slide_response: &slide_response,
                ..tonality_engine::Masks::none()
            }
        };
        let img =
            tonality_engine::read_rgba16(&gpu, &pass.render(&gpu, &tex, &uniform, &lut, &masks)?)?;
        std::fs::write(
            out.join(format!("{}.native.f16", case.name)),
            img.to_f16_bytes(),
        )?;
    }
    Ok(())
}

/// A rendered pixel's L*a*b*, as `tonality_color::parity::lab` defines it: linear Rec.2020, unclamped, in f64.
fn pixel_lab(p: &[f32]) -> [f64; 3] {
    lab([p[0] as f64, p[1] as f64, p[2] as f64])
}

pub fn compare(dir: &Path, out: &Path) -> Result<()> {
    compare_with(dir, out, out)
}

/// `compare`, the browser's renders read from `browser` rather than beside the native ones: a run a phone uploaded
/// (`POST /api/debug/parity`), checked against this machine's native renders.
pub fn compare_with(dir: &Path, out: &Path, browser: &Path) -> Result<()> {
    let mut failed = false;
    for case in load_index(dir)? {
        let read = |kind: &str| -> Result<RgbaF32> {
            let path = if kind == "browser" { browser } else { out }
                .join(format!("{}.{kind}.f16", case.name));
            Ok(RgbaF32::from_f16_bytes(
                case.width,
                case.height,
                &std::fs::read(&path).with_context(|| path.display().to_string())?,
            ))
        };
        let (a, b) = (read("native")?, read("browser")?);
        // The measure is the phone's (`tonality_color::parity`): Rec.2020 → D65 L*a*b* in f64, unclamped,
        // CIEDE2000 as Sharma writes it, the 99th percentile at `ceil(0.99 n) − 1`.
        let mut de: Vec<f64> = a
            .data
            .chunks(4)
            .zip(b.data.chunks(4))
            .map(|(p, q)| ciede2000(pixel_lab(p), pixel_lab(q)))
            .collect();
        de.sort_by(f64::total_cmp);
        let mean = de.iter().sum::<f64>() / de.len() as f64;
        let p99 = de[p99_index(de.len())];
        let max = *de.last().unwrap();
        let ok = mean <= MEAN_LIMIT as f64 && p99 <= P99_LIMIT as f64;
        failed |= !ok;
        println!(
            "{:<14} mean ΔE {mean:.4}  p99 {p99:.4}  max {max:.4}  {}",
            case.name,
            if ok { "pass" } else { "FAIL" }
        );
    }
    if failed {
        bail!("parity outside limits (mean ≤ {MEAN_LIMIT}, p99 ≤ {P99_LIMIT})");
    }
    Ok(())
}
