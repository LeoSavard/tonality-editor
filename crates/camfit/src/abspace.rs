// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! A blind A/B of the perceptual space the look stages would work in: OKLab (Ottosson, 2020) against CAM16-UCS's
//! J, M, h (Li, Luo, Li, Xu, Melgosa, Brill, Cui, Hou: "Comprehensive color solutions: CAM16, CAT16, and
//! CAM16-UCS", Color Research & Application 42(6), 2017), written from the paper.
//!
//! What the two spaces differ in is how well a hue holds when chroma changes. Each photo is rendered at the editor's
//! defaults (linear Display P3), then the same three operations are made in each space, at constant lightness and
//! hue as that space measures them:
//!
//! - `vivid`: chroma ×1.5;
//! - `bleach`: chroma falling to nothing as lightness nears white (a path to white);
//! - `gamut`: nothing but the mapping every row ends with — Display P3 into sRGB, chroma compressed toward the
//!   gamut's edge with the same soft knee in both spaces.
//!
//! Which side is OKLab is chosen per row by a hash, and kept out of the folder the page is served from.

use crate::colour;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tonality_color::camera::SourceSpace;
use tonality_color::mat;

type V3 = [f64; 3];

fn p3_to_xyz() -> mat::M3 {
    mat::inverse(&SourceSpace::DisplayP3.xyz_to_rgb())
}

fn xyz_to_srgb() -> mat::M3 {
    SourceSpace::Srgb.xyz_to_rgb()
}

// ---------------------------------------------------------------------------------------------- OKLab (from XYZ)

const XYZ_TO_LMS: mat::M3 = [
    [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
    [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
    [0.048_200_301_2, 0.264_366_269_1, 0.633_851_707_0],
];
const LMS_TO_LAB: mat::M3 = [
    [0.210_454_255_3, 0.793_617_785_0, -0.004_072_046_8],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_766_0],
];

fn oklab(xyz: V3) -> V3 {
    let lms = mat::apply(&XYZ_TO_LMS, &xyz).map(|v| v.cbrt());
    mat::apply(&LMS_TO_LAB, &lms)
}

fn oklab_inv(lab: V3) -> V3 {
    let lms = mat::apply(&mat::inverse(&LMS_TO_LAB), &lab).map(|v| v * v * v);
    mat::apply(&mat::inverse(&XYZ_TO_LMS), &lms)
}

// -------------------------------------------------------------------------------------------------------- CAM16

const M16: mat::M3 = [
    [0.401_288, 0.650_173, -0.051_461],
    [-0.250_268, 1.204_414, 0.045_854],
    [-0.002_079, 0.048_952, 0.953_127],
];

/// CAM16 under display viewing: D65 white at Y 100, adapting luminance 20 cd/m², background 20, dim surround,
/// the illuminant discounted (D = 1).
pub struct Cam16 {
    d_rgb: V3,
    f_l: f64,
    n: f64,
    z: f64,
    nbb: f64,
    c: f64,
    nc: f64,
    a_w: f64,
}

fn adapt(f_l: f64, x: f64) -> f64 {
    let t = (f_l * x.abs() / 100.0).powf(0.42);
    x.signum() * 400.0 * t / (t + 27.13) + 0.1
}

fn unadapt(f_l: f64, y: f64) -> f64 {
    let v = y - 0.1;
    let a = v.abs().min(399.999);
    v.signum() * (100.0 / f_l) * (27.13 * a / (400.0 - a)).powf(1.0 / 0.42)
}

impl Cam16 {
    pub fn new() -> Self {
        Self::with([95.047, 100.0, 108.883], 20.0, 20.0, (0.9, 0.59, 0.9), true)
    }

    /// Any viewing conditions: the white (Y 100), adapting luminance, background, surround (F, c, Nc), and whether
    /// the illuminant is discounted (D = 1) or D follows the CIE formula.
    pub fn with(white: V3, l_a: f64, y_b: f64, surround: (f64, f64, f64), discount: bool) -> Self {
        let (f, c, nc) = surround;
        let k = 1.0 / (5.0 * l_a + 1.0);
        let k4 = k.powi(4);
        let f_l = 0.2 * k4 * (5.0 * l_a) + 0.1 * (1.0 - k4).powi(2) * (5.0 * l_a).cbrt();
        let n = y_b / white[1];
        let z = 1.48 + n.sqrt();
        let nbb = 0.725 * n.powf(-0.2);
        let rgb_w = mat::apply(&M16, &white);
        let d = if discount {
            1.0
        } else {
            (f * (1.0 - (1.0 / 3.6) * ((-l_a - 42.0) / 92.0).exp())).clamp(0.0, 1.0)
        };
        let d_rgb = rgb_w.map(|v| d * white[1] / v + 1.0 - d);
        let a = [0, 1, 2].map(|i| adapt(f_l, rgb_w[i] * d_rgb[i]));
        let a_w = (2.0 * a[0] + a[1] + a[2] / 20.0 - 0.305) * nbb;
        Cam16 {
            d_rgb,
            f_l,
            n,
            z,
            nbb,
            c,
            nc,
            a_w,
        }
    }

    /// XYZ (Y of white 100) → J, M, h (radians).
    pub fn forward(&self, xyz: V3) -> V3 {
        let rgb = mat::apply(&M16, &xyz);
        let ra = [0, 1, 2].map(|i| adapt(self.f_l, rgb[i] * self.d_rgb[i]));
        let a = ra[0] - 12.0 * ra[1] / 11.0 + ra[2] / 11.0;
        let b = (ra[0] + ra[1] - 2.0 * ra[2]) / 9.0;
        let h = b.atan2(a);
        let big_a = (2.0 * ra[0] + ra[1] + ra[2] / 20.0 - 0.305) * self.nbb;
        let j = 100.0 * (big_a / self.a_w).max(0.0).powf(self.c * self.z);
        let e_t = 0.25 * ((h + 2.0).cos() + 3.8);
        let t = (50000.0 / 13.0 * self.nc * self.nbb * e_t * (a * a + b * b).sqrt())
            / (ra[0] + ra[1] + 21.0 / 20.0 * ra[2]);
        let c =
            t.max(0.0).powf(0.9) * (j / 100.0).sqrt() * (1.64 - 0.29f64.powf(self.n)).powf(0.73);
        [j, c * self.f_l.powf(0.25), h]
    }

    /// J, M, h → XYZ.
    pub fn inverse(&self, jmh: V3) -> V3 {
        let [j, m, h] = jmh;
        if j <= 0.0 {
            return [0.0; 3];
        }
        let c = m / self.f_l.powf(0.25);
        let t =
            (c / ((j / 100.0).sqrt() * (1.64 - 0.29f64.powf(self.n)).powf(0.73))).powf(1.0 / 0.9);
        let big_a = self.a_w * (j / 100.0).powf(1.0 / (self.c * self.z));
        let p2 = big_a / self.nbb + 0.305;
        let p3 = 21.0 / 20.0;
        let (a, b) = if t <= 0.0 {
            (0.0, 0.0)
        } else {
            let e_t = 0.25 * ((h + 2.0).cos() + 3.8);
            let p1 = 50000.0 / 13.0 * self.nc * self.nbb * e_t / t;
            let (s, co) = h.sin_cos();
            if s.abs() >= co.abs() {
                let p4 = p1 / s;
                let b = p2 * (2.0 + p3) * (460.0 / 1403.0)
                    / (p4 + (2.0 + p3) * (220.0 / 1403.0) * (co / s) - 27.0 / 1403.0
                        + p3 * (6300.0 / 1403.0));
                (b * co / s, b)
            } else {
                let p5 = p1 / co;
                let a = p2 * (2.0 + p3) * (460.0 / 1403.0)
                    / (p5 + (2.0 + p3) * (220.0 / 1403.0)
                        - (27.0 / 1403.0 - p3 * (6300.0 / 1403.0)) * (s / co));
                (a, a * s / co)
            }
        };
        let ra = [
            (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0,
            (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0,
            (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0,
        ];
        let rgb = [0, 1, 2].map(|i| unadapt(self.f_l, ra[i]) / self.d_rgb[i]);
        mat::apply(&mat::inverse(&M16), &rgb)
    }
}

impl Default for Cam16 {
    fn default() -> Self {
        Self::new()
    }
}

// -------------------------------------------------------------------------------------------- the two spaces

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Space {
    Oklab,
    Jmh,
}

/// A colour as (lightness 0…1, chroma, hue in radians) in `space`, from linear XYZ (Y of white 1).
fn to_lch(space: Space, cam: &Cam16, xyz: V3) -> V3 {
    match space {
        Space::Oklab => {
            let l = oklab(xyz);
            [l[0], (l[1] * l[1] + l[2] * l[2]).sqrt(), l[2].atan2(l[1])]
        }
        Space::Jmh => {
            let j = cam.forward(xyz.map(|v| v * 100.0));
            [j[0] / 100.0, j[1], j[2]]
        }
    }
}

fn from_lch(space: Space, cam: &Cam16, lch: V3) -> V3 {
    match space {
        Space::Oklab => oklab_inv([lch[0], lch[1] * lch[2].cos(), lch[1] * lch[2].sin()]),
        Space::Jmh => cam
            .inverse([lch[0] * 100.0, lch[1], lch[2]])
            .map(|v| v / 100.0),
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Op {
    Vivid,
    Bleach,
    Gamut,
}

impl Op {
    fn name(self) -> &'static str {
        match self {
            Op::Vivid => "Vivid: chroma ×1.5",
            Op::Bleach => "Highlights bleached toward white",
            Op::Gamut => "Wide-gamut colour brought into sRGB",
        }
    }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn in_srgb(xyz: V3) -> bool {
    mat::apply(&xyz_to_srgb(), &xyz)
        .iter()
        .all(|v| (-1e-4..=1.0 + 1e-4).contains(v))
}

/// The operation, then the mapping into sRGB: chroma compressed toward the edge of sRGB at this lightness and hue,
/// identity below 75 % of the edge, a tanh knee above it. Returns linear sRGB.
fn render_pixel(space: Space, cam: &Cam16, op: Op, p3: [f32; 3]) -> V3 {
    let xyz = mat::apply(&p3_to_xyz(), &p3.map(|v| v.max(0.0) as f64));
    if xyz[1] <= 1e-6 {
        return [0.0; 3];
    }
    let mut lch = to_lch(space, cam, xyz);
    match op {
        Op::Vivid => lch[1] *= 1.5,
        Op::Bleach => lch[1] *= 1.0 - smoothstep(0.62, 0.98, lch[0]),
        Op::Gamut => {}
    }
    // The edge of sRGB at this lightness and hue, by bisection on chroma.
    let fits = |c: f64| in_srgb(from_lch(space, cam, [lch[0], c, lch[2]]));
    let out = if !fits(0.0) {
        // Lighter than sRGB's white (or darker than black): no chroma helps.
        [lch[0].min(1.0), 0.0, lch[2]]
    } else {
        let mut hi = lch[1].max(1e-6) * 2.0 + 0.05;
        while fits(hi) && hi < 400.0 {
            hi *= 2.0;
        }
        let mut lo = 0.0;
        for _ in 0..18 {
            let mid = 0.5 * (lo + hi);
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let edge = lo.max(1e-9);
        let r = lch[1] / edge;
        let k = 0.75;
        let r2 = if r <= k {
            r
        } else {
            k + (1.0 - k) * ((r - k) / (1.0 - k)).tanh()
        };
        [lch[0], r2 * edge, lch[2]]
    };
    mat::apply(&xyz_to_srgb(), &from_lch(space, cam, out)).map(|v| v.clamp(0.0, 1.0))
}

fn write_jpeg(path: &Path, w: u32, h: u32, srgb: &[V3]) -> Result<()> {
    let bytes: Vec<u8> = srgb
        .iter()
        .flat_map(|p| p.map(|v| (colour::encode(v as f32) * 255.0 + 0.5) as u8))
        .collect();
    let enc = jpeg_encoder::Encoder::new_file(path, 92)?;
    enc.encode(&bytes, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)?;
    Ok(())
}

#[derive(Deserialize)]
struct Pick {
    rel: String,
    why: String,
}

#[derive(Serialize, Deserialize)]
pub struct Row {
    pub id: usize,
    pub photo: usize,
    pub op: Op,
    pub title: String,
    pub a: String,
    pub b: String,
}

/// Render the A/B: images and `manifest.json` into `out` (served), the key into `key`.
pub fn run(
    photos: &Path,
    library: &Path,
    out: &Path,
    key: &Path,
    lensfun: Option<&Path>,
) -> Result<()> {
    let picks: Vec<Pick> =
        serde_json::from_slice(&std::fs::read(photos).context("the photo list")?)?;
    let db = lensfun
        .map(tonality_raw::lensfun::Database::load)
        .unwrap_or_default();
    std::fs::create_dir_all(out)?;
    let cam = Cam16::new();
    let mut rows = Vec::new();
    let mut answers = Vec::new();
    for (i, pick) in picks.iter().enumerate() {
        let img =
            match crate::analyse::render_default(&library.join(&pick.rel), &pick.rel, 1600, &db) {
                Ok(img) => img,
                Err(e) => {
                    println!("ab-space: photo {} ({}): {e:#}", i + 1, pick.why);
                    continue;
                }
            };
        for op in [Op::Vivid, Op::Bleach, Op::Gamut] {
            let id = rows.len();
            // Which side is which: a hash of the row, so it is fixed and not guessable from the order.
            let mut hsh: u64 = 0xcbf2_9ce4_8422_2325;
            for b in format!("{}-{:?}-{}", pick.rel, op, id).bytes() {
                hsh ^= b as u64;
                hsh = hsh.wrapping_mul(0x0100_0000_01b3);
            }
            let a_space = if hsh & 1 == 0 {
                Space::Oklab
            } else {
                Space::Jmh
            };
            let b_space = if a_space == Space::Oklab {
                Space::Jmh
            } else {
                Space::Oklab
            };
            for (side, space) in [("a", a_space), ("b", b_space)] {
                let threads = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4);
                let chunk = img.px.len().div_ceil(threads);
                let mut px = vec![[0.0f64; 3]; img.px.len()];
                std::thread::scope(|s| {
                    for (src, dst) in img.px.chunks(chunk).zip(px.chunks_mut(chunk)) {
                        let cam = &cam;
                        s.spawn(move || {
                            for (p, o) in src.iter().zip(dst.iter_mut()) {
                                *o = render_pixel(space, cam, op, *p);
                            }
                        });
                    }
                });
                write_jpeg(&out.join(format!("row{id}-{side}.jpg")), img.w, img.h, &px)?;
            }
            println!("ab-space: photo {} · {}", i + 1, op.name());
            rows.push(Row {
                id,
                photo: i + 1,
                op,
                title: format!("Photo {} · {}", i + 1, op.name()),
                a: format!("row{id}-a.jpg"),
                b: format!("row{id}-b.jpg"),
            });
            answers.push(serde_json::json!({"row": id, "a": a_space, "b": b_space, "photo": pick.rel, "why": pick.why}));
        }
    }
    std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&rows)?)?;
    std::fs::write(key, serde_json::to_vec_pretty(&answers)?)?;
    println!("ab-space: {} rows", rows.len());
    Ok(())
}

// ------------------------------------------------------------------------------------- the defaults' A/B

/// The defaults a new photo could start with, each a whole rendering (docs/research/rendering-pipeline.md):
///
/// - `T`: Tonalité's today.
/// - `R`: the tone curve the cameras draw — black point −5.8 stops and white point 4.65 (Blacks −73, Whites −51 on
///   the sliders), fitted to the cameras' median curve with sensor saturation kept at white — and Out-of-gamut
///   colour at 100.
/// - `C`: `R`, with the tone pad at the cameras' average (X 50, Y 25): contrast adds colour, bright colours lean to
///   white.
///
/// Each starts at the exposure the camera intended (`tonality_raw::intent`), as a new photo does in the editor.
pub fn default_variant(name: &str, intent: f64) -> tonality_color::EditParams {
    let mut e = tonality_color::EditParams::default();
    e.exposure.ev = intent;
    // Named outright: the defaults are C's since the owner chose it. T is the rendering before (process version
    // 11, today's points); R and C have the cameras' points.
    (e.tone.per_channel, e.tone.to_white, e.tone.gamut_map) = (0.0, 0.0, 0.0);
    if name == "T" {
        e.process_version = tonality_color::params::CAMERA_POINTS_VERSION - 1;
    } else {
        e.tone.gamut_map = 100.0;
    }
    if name == "C" {
        e.tone.per_channel = 50.0;
        e.tone.to_white = 25.0;
    }
    e
}

#[derive(Serialize)]
struct PageRow {
    id: usize,
    title: String,
    a: String,
    b: String,
}

/// The defaults' A/B: each photo in the three variants, as sRGB JPEGs, and its three pairs blind; the page's rows in
/// `out/manifest.json`, which side is which in `key`.
pub fn run_defaults(
    photos: &Path,
    library: &Path,
    out: &Path,
    key: &Path,
    lensfun: Option<&Path>,
) -> Result<()> {
    let picks: Vec<Pick> =
        serde_json::from_slice(&std::fs::read(photos).context("the photo list")?)?;
    let db = lensfun
        .map(tonality_raw::lensfun::Database::load)
        .unwrap_or_default();
    std::fs::create_dir_all(out)?;
    let (mut rows, mut answers) = (Vec::new(), Vec::new());
    for (i, pick) in picks.iter().enumerate() {
        let path = library.join(&pick.rel);
        let intent = tonality_raw::RawFile::metadata(&path)
            .map(|mut info| {
                tonality_raw::read_extras(&path, &mut info);
                info.exposure_intent.unwrap_or(0.0)
            })
            .unwrap_or(0.0);
        let mut files = std::collections::BTreeMap::new();
        for name in ["T", "R", "C"] {
            let edit = default_variant(name, intent);
            match crate::analyse::render_edit(
                &path,
                &pick.rel,
                1600,
                &db,
                &edit,
                tonality_color::DisplaySpace::Srgb,
            ) {
                Ok(img) => {
                    let file = format!("p{}-{}.jpg", i + 1, name);
                    let px: Vec<V3> = img
                        .px
                        .iter()
                        .map(|p| p.map(|v| (v as f64).clamp(0.0, 1.0)))
                        .collect();
                    write_jpeg(&out.join(&file), img.w, img.h, &px)?;
                    files.insert(name, file);
                }
                Err(e) => println!("ab-defaults: photo {} ({}): {e:#}", i + 1, pick.why),
            }
        }
        if files.len() < 3 {
            continue;
        }
        for (x, y) in [("T", "R"), ("R", "C"), ("T", "C")] {
            let id = rows.len();
            let mut hsh: u64 = 0xcbf2_9ce4_8422_2325;
            for b in format!("{}-{x}{y}-{id}", pick.rel).bytes() {
                hsh ^= b as u64;
                hsh = hsh.wrapping_mul(0x0100_0000_01b3);
            }
            let (a, b) = if hsh & 1 == 0 { (x, y) } else { (y, x) };
            rows.push(PageRow {
                id,
                title: format!("Photo {}", i + 1),
                a: files[a].clone(),
                b: files[b].clone(),
            });
            answers.push(serde_json::json!({"row": id, "a": a, "b": b, "photo": pick.rel, "why": pick.why, "intent": intent}));
        }
        println!(
            "ab-defaults: photo {} rendered (exposure intent {intent:+.1})",
            i + 1
        );
    }
    std::fs::write(out.join("manifest.json"), serde_json::to_vec_pretty(&rows)?)?;
    std::fs::write(key, serde_json::to_vec_pretty(&answers)?)?;
    println!("ab-defaults: {} rows", rows.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cam16_matches_the_published_example() {
        // colour-science's documented example for CAM16 (BSD-3-Clause; the reference values only): XYZ 19.01, 20.00,
        // 21.78 under a white of 95.05, 100, 108.88, L_A 318.31, Y_b 20, average surround, illuminant not discounted
        // → J 41.731, M 0.10884, h 217.068°.
        let cam = Cam16::with(
            [95.05, 100.0, 108.88],
            318.31,
            20.0,
            (1.0, 0.69, 1.0),
            false,
        );
        let jmh = cam.forward([19.01, 20.0, 21.78]);
        assert!((jmh[0] - 41.731).abs() < 0.01, "J {}", jmh[0]);
        assert!((jmh[1] - 0.10884).abs() < 0.002, "M {}", jmh[1]);
        assert!(
            (jmh[2].to_degrees().rem_euclid(360.0) - 217.068).abs() < 0.5,
            "h {}",
            jmh[2].to_degrees()
        );
    }

    #[test]
    fn cam16_round_trips_and_white_is_white() {
        let cam = Cam16::new();
        let w = cam.forward([95.047, 100.0, 108.883]);
        assert!((w[0] - 100.0).abs() < 1e-6, "J of white {}", w[0]);
        assert!(w[1] < 1e-3, "M of white {}", w[1]);
        for xyz in [
            [20.0, 25.0, 10.0],
            [41.0, 21.0, 2.0],
            [18.0, 7.0, 95.0],
            [5.0, 5.4, 6.0],
            [70.0, 80.0, 30.0],
        ] {
            let back = cam.inverse(cam.forward(xyz));
            for i in 0..3 {
                assert!(
                    (back[i] - xyz[i]).abs() < 1e-6 * xyz[i].max(1.0) * 100.0,
                    "{xyz:?} → {back:?}"
                );
            }
        }
    }

    #[test]
    fn oklab_round_trips_and_mapping_lands_in_srgb() {
        let xyz = [0.3, 0.25, 0.4];
        let back = oklab_inv(oklab(xyz));
        for i in 0..3 {
            assert!((back[i] - xyz[i]).abs() < 1e-9);
        }
        let cam = Cam16::new();
        // A saturated Display P3 green, outside sRGB: both spaces bring it inside.
        for space in [Space::Oklab, Space::Jmh] {
            let o = render_pixel(space, &cam, Op::Gamut, [0.1, 0.9, 0.1]);
            assert!(o.iter().all(|v| (0.0..=1.0).contains(v)), "{o:?}");
            // An sRGB grey is left alone.
            let g = render_pixel(space, &cam, Op::Gamut, [0.2, 0.2, 0.2]);
            let srgb_grey = mat::apply(&xyz_to_srgb(), &mat::apply(&p3_to_xyz(), &[0.2, 0.2, 0.2]));
            for i in 0..3 {
                assert!(
                    (g[i] - srgb_grey[i]).abs() < 2e-3,
                    "{space:?} {g:?} {srgb_grey:?}"
                );
            }
        }
    }
}
