// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! J, M, h: lightness, colourfulness and hue from CAM16 (Li, Luo, Li, Xu, Melgosa, Brill, Cui, Hou: "Comprehensive
//! color solutions: CAM16, CAT16, and CAM16-UCS", Color Research & Application 42(6), 2017), written from the paper.
//!
//! The perceptual space the look and the path to white work in: chosen over OKLab by the owner in a blind A/B on
//! their own photos (docs/research/rendering-pipeline.md, 2026-11-30) — preferred 10 to 4, and 8 to 1 where bright
//! colours bleach toward white. Viewing conditions are a display's: D65 white, adapting luminance 20 cd/m², a
//! background of 20, dim surround, the illuminant discounted (D = 1).
//!
//! It runs on Tonalité's working space, linear Rec.2020 with white at 1, and `shaders/common/jmh.wgsl` is the same
//! arithmetic with the constants this module computes (`wgsl_constants`, checked by a test).

use crate::mat::{self, M3, V3};
use std::sync::OnceLock;

/// CAT16's matrix (Li et al. 2017, eq. 4).
const M16: M3 = [
    [0.401_288, 0.650_173, -0.051_461],
    [-0.250_268, 1.204_414, 0.045_854],
    [-0.002_079, 0.048_952, 0.953_127],
];

/// A viewing condition, with everything the forward and inverse models need folded into constants.
#[derive(Clone, Debug)]
pub struct Viewing {
    /// Input (white at Y 1) → the adapted cone responses before compression: `diag(D) · M16 · to_xyz · 100`.
    m_in: M3,
    m_out: M3,
    f_l: f64,
    /// `F_L^¼`, colourfulness from chroma.
    f_l4: f64,
    a_w: f64,
    nbb: f64,
    /// `c · z`, the exponent of J.
    cz: f64,
    nc: f64,
    /// `(1.64 − 0.29ⁿ)^0.73`, chroma from t.
    t_k: f64,
}

impl Viewing {
    /// The folded constants, for the contract (`contract/server/pipeline.json`, `colour.jmhIn`, `jmhOut`,
    /// `jmhViewing`) and `wgsl_constants`: the input and output matrices, then `f_l`, `f_l4`, `a_w`, `nbb`, `cz`,
    /// `nc`, `t_k` in that order.
    pub fn matrices(&self) -> (&M3, &M3) {
        (&self.m_in, &self.m_out)
    }

    pub fn factors(&self) -> [f64; 7] {
        [
            self.f_l, self.f_l4, self.a_w, self.nbb, self.cz, self.nc, self.t_k,
        ]
    }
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

impl Viewing {
    /// `to_xyz` takes the input space to XYZ with white at Y 1; `white` is that white in XYZ (Y 100); `surround`
    /// is (F, c, Nc); with `discount`, D is 1, else the CIE's formula.
    pub fn new(
        to_xyz: M3,
        white: V3,
        l_a: f64,
        y_b: f64,
        surround: (f64, f64, f64),
        discount: bool,
    ) -> Self {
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
        let scaled: M3 = to_xyz.map(|r| r.map(|v| v * 100.0));
        let m_in = mat::mul(&mat::diag(d_rgb), &mat::mul(&M16, &scaled));
        Viewing {
            m_out: mat::inverse(&m_in),
            m_in,
            f_l,
            f_l4: f_l.powf(0.25),
            a_w,
            nbb,
            cz: c * z,
            nc,
            t_k: (1.64 - 0.29f64.powf(n)).powf(0.73),
        }
    }

    /// A colour (white at 1) → J (0…100 for white), M, h (radians).
    pub fn forward(&self, c: V3) -> V3 {
        let rgb = mat::apply(&self.m_in, &c);
        let ra = rgb.map(|v| adapt(self.f_l, v));
        let a = ra[0] - 12.0 * ra[1] / 11.0 + ra[2] / 11.0;
        let b = (ra[0] + ra[1] - 2.0 * ra[2]) / 9.0;
        let h = b.atan2(a);
        let big_a = (2.0 * ra[0] + ra[1] + ra[2] / 20.0 - 0.305) * self.nbb;
        let j = 100.0 * (big_a / self.a_w).max(0.0).powf(self.cz);
        let e_t = 0.25 * ((h + 2.0).cos() + 3.8);
        let t = (50000.0 / 13.0 * self.nc * self.nbb * e_t * (a * a + b * b).sqrt())
            / (ra[0] + ra[1] + 21.0 / 20.0 * ra[2]);
        let chroma = t.max(0.0).powf(0.9) * (j / 100.0).sqrt() * self.t_k;
        [j, chroma * self.f_l4, h]
    }

    /// J, M, h → the colour.
    pub fn inverse(&self, jmh: V3) -> V3 {
        let [j, m, h] = jmh;
        if j <= 0.0 {
            return [0.0; 3];
        }
        let chroma = m.max(0.0) / self.f_l4;
        let t = (chroma / ((j / 100.0).sqrt() * self.t_k)).powf(1.0 / 0.9);
        let big_a = self.a_w * (j / 100.0).powf(1.0 / self.cz);
        let p2 = big_a / self.nbb + 0.305;
        let p3 = 21.0 / 20.0;
        let (a, b) = if t <= 0.0 {
            (0.0, 0.0)
        } else {
            let e_t = 0.25 * ((h + 2.0).cos() + 3.8);
            let p1 = 50000.0 / 13.0 * self.nc * self.nbb * e_t / t;
            let (s, co) = h.sin_cos();
            if s.abs() >= co.abs() {
                let b = p2 * (2.0 + p3) * (460.0 / 1403.0)
                    / (p1 / s + (2.0 + p3) * (220.0 / 1403.0) * (co / s) - 27.0 / 1403.0
                        + p3 * (6300.0 / 1403.0));
                (b * co / s, b)
            } else {
                let a = p2 * (2.0 + p3) * (460.0 / 1403.0)
                    / (p1 / co + (2.0 + p3) * (220.0 / 1403.0)
                        - (27.0 / 1403.0 - p3 * (6300.0 / 1403.0)) * (s / co));
                (a, a * s / co)
            }
        };
        let ra = [
            (460.0 * p2 + 451.0 * a + 288.0 * b) / 1403.0,
            (460.0 * p2 - 891.0 * a - 261.0 * b) / 1403.0,
            (460.0 * p2 - 220.0 * a - 6300.0 * b) / 1403.0,
        ];
        mat::apply(&self.m_out, &ra.map(|v| unadapt(self.f_l, v)))
    }
}

/// Tonalité's viewing: linear Rec.2020 (D65, white at 1) on a display.
pub fn display() -> &'static Viewing {
    static V: OnceLock<Viewing> = OnceLock::new();
    V.get_or_init(|| {
        let to_xyz = mat::inverse(&mat::XYZ_TO_REC2020);
        let white = mat::apply(&to_xyz, &[100.0, 100.0, 100.0]);
        Viewing::new(to_xyz, white, 20.0, 20.0, (0.9, 0.59, 0.9), true)
    })
}

/// The pad's Y (`Tone::to_white`): colourfulness falling as lightness nears white, at constant J and h, by
/// `amount` (0…1) — the path to white the owner chose in the A/B. `develop/tone.wgsl`'s `tone_to_white` mirrors it.
pub fn to_white(c: V3, amount: f64) -> V3 {
    if amount <= 0.0 {
        return c;
    }
    let v = display();
    let [j, m, h] = v.forward(c);
    let t = ((j / 100.0 - TO_WHITE_FROM) / (TO_WHITE_TO - TO_WHITE_FROM)).clamp(0.0, 1.0);
    let up = t * t * (3.0 - 2.0 * t);
    v.inverse([j, m * (1.0 - amount * up), h])
}

/// `Tone::gamut_map`: a working colour `c` (linear Rec.2020) taken to a display through `work_to_disp`, its
/// colourfulness compressed toward the display's edge at constant J and h — identity below `1 − 0.25 × amount` of
/// the way to the edge, a tanh knee above it — instead of each channel clipped. A colour lighter than the display's
/// white at any colourfulness goes to that white's grey. Returns the display's linear values, before the per-channel
/// clamp every output ends with. `develop/output.wgsl`'s `gamut_map_jmh` mirrors it.
pub fn gamut_map(c: V3, work_to_disp: &M3, amount: f64) -> V3 {
    let v = display();
    let fits = |d: V3| d.iter().all(|x| (-1e-4..=1.0 + 1e-4).contains(x));
    let at = |j: f64, m: f64, h: f64| mat::apply(work_to_disp, &v.inverse([j, m, h]));
    let [j, m, h] = v.forward(c);
    if amount <= 0.0 || m <= 1e-4 {
        return mat::apply(work_to_disp, &c);
    }
    let grey = at(j, 0.0, h);
    if !fits(grey) {
        return grey;
    }
    let mut hi = (m * 2.0).max(1.0);
    for _ in 0..GAMUT_GROW {
        if !fits(at(j, hi, h)) {
            break;
        }
        hi *= 2.0;
    }
    let mut lo = 0.0;
    for _ in 0..GAMUT_STEPS {
        let mid = 0.5 * (lo + hi);
        if fits(at(j, mid, h)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let edge = lo.max(1e-6);
    let r = m / edge;
    let k = 1.0 - 0.25 * amount.min(1.0);
    let r2 = if r <= k {
        r
    } else {
        k + (1.0 - k) * ((r - k) / (1.0 - k)).min(10.0).tanh()
    };
    at(j, r2 * edge, h)
}

/// OKLab's hue centres of the mixer's eight bands (`develop/mixer.wgsl`'s `MIX_CENTERS`), radians.
const OKLAB_MIX_CENTRES: [f64; 8] = [0.436, 0.960, 1.745, 2.443, 3.403, 4.538, 5.149, 5.760];

const XYZ_TO_OKLMS: M3 = [
    [0.818_933_010_1, 0.361_866_742_4, -0.128_859_713_7],
    [0.032_984_543_6, 0.929_311_871_5, 0.036_145_638_7],
    [0.048_200_301_2, 0.264_366_269_1, 0.633_851_707_0],
];
const OKLMS_TO_LAB: M3 = mat::LMS_TO_OKLAB;

/// The mixer's band centres in h: the colours at OKLab's centres (lightness 0.7, chroma 0.12) taken to J, M, h, so a
/// band names the same colours in both spaces. Radians, rising.
pub fn mix_centres() -> [f64; 8] {
    let to_2020 = mat::mul(&mat::XYZ_TO_REC2020, &mat::inverse(&XYZ_TO_OKLMS));
    let from_lab = mat::inverse(&OKLMS_TO_LAB);
    OKLAB_MIX_CENTRES.map(|h| {
        let lms = mat::apply(&from_lab, &[0.7, 0.12 * h.cos(), 0.12 * h.sin()]).map(|v| v * v * v);
        let c = mat::apply(&to_2020, &lms);
        display().forward(c)[2].rem_euclid(std::f64::consts::TAU)
    })
}

/// How far Vibrance reaches: colours below this colourfulness are lifted (or lowered) the most, those above it
/// not at all; and the gain at ±100.
pub const VIBRANCE_REACH: f64 = 40.0;
pub const VIBRANCE_GAIN: f64 = 0.6;
/// The mixer's guard in M: a neutral has no hue to move.
pub const MIX_GUARD: [f64; 2] = [3.0, 12.0];

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The look stage on the scene's light (`develop/look.wgsl`'s `scene_look`): the mixer's bands in J, M, h when
/// `bands_on` (each band as packed: hue shift in radians, chroma gain − 1, lightness shift in OKLab units ×100 in J),
/// then Vibrance (−1…1).
pub fn scene_look(c: V3, bands: &[[f64; 4]; 8], bands_on: bool, vibrance: f64) -> V3 {
    let v = display();
    let [j, m, h0] = v.forward(c);
    if m < 1e-4 {
        return c;
    }
    let tau = std::f64::consts::TAU;
    let h = h0.rem_euclid(tau);
    let (mut j2, mut m2, mut h2) = (j, m, h);
    if bands_on {
        let centres = mix_centres();
        let mut adj = [0.0; 3];
        for i in 0..8 {
            let k = (i + 1) % 8;
            let (c0, mut c1) = (centres[i], centres[k]);
            let mut hh = h;
            if k == 0 {
                c1 += tau;
                if hh < c0 {
                    hh += tau;
                }
            }
            if hh >= c0 && hh < c1 {
                let t = (hh - c0) / (c1 - c0);
                let w0 = 0.5 + 0.5 * (std::f64::consts::PI * t).cos();
                adj = [0, 1, 2].map(|q| w0 * bands[i][q] + (1.0 - w0) * bands[k][q]);
                break;
            }
        }
        let guard = smoothstep(MIX_GUARD[0], MIX_GUARD[1], m);
        h2 = h + adj[0] * guard;
        m2 = m * (1.0 + adj[1] * guard).max(0.0);
        j2 = (j + adj[2] * 100.0 * guard).max(0.0);
    }
    if vibrance != 0.0 {
        let weak = 1.0 - smoothstep(0.0, VIBRANCE_REACH, m2);
        m2 *= (1.0 + VIBRANCE_GAIN * vibrance * weak).max(0.0);
    }
    v.inverse([j2, m2, h2])
}

/// Primaries as a white-keeping 3×3 on linear Rec.2020: each of the working space's primaries turned in h and
/// scaled in M (`params::Primaries`), the columns then scaled so white maps to white.
pub fn primaries_matrix(p: &crate::params::Primaries) -> M3 {
    use crate::params::{PRIMARY_HUE_DEGREES, PRIMARY_STRENGTH};
    let v = display();
    let turn = |i: usize, hue: f64, strength: f64| -> V3 {
        let mut e = [0.0; 3];
        e[i] = 1.0;
        let [j, m, h] = v.forward(e);
        let dh = (hue.clamp(-100.0, 100.0) / 100.0 * PRIMARY_HUE_DEGREES).to_radians();
        let gain = (1.0 + strength.clamp(-100.0, 100.0) / 100.0 * PRIMARY_STRENGTH).max(0.0);
        v.inverse([j, m * gain, h + dh])
    };
    let cols = [
        turn(0, p.red_hue, p.red_saturation),
        turn(1, p.green_hue, p.green_saturation),
        turn(2, p.blue_hue, p.blue_saturation),
    ];
    let a: M3 = std::array::from_fn(|r| std::array::from_fn(|c| cols[c][r]));
    let k = mat::apply(&mat::inverse(&a), &[1.0, 1.0, 1.0]);
    std::array::from_fn(|r| std::array::from_fn(|c| a[r][c] * k[c]))
}

/// The gamut mapping's search: doublings of the first guess, then halvings of the bracket (2⁻¹⁴ of it).
pub const GAMUT_GROW: usize = 6;
pub const GAMUT_STEPS: usize = 14;

/// Where the path to white starts and ends, in J/100: the A/B's bleach.
pub const TO_WHITE_FROM: f64 = 0.62;
pub const TO_WHITE_TO: f64 = 0.98;

/// A value as the shader's literal holds it: written with `decimals` decimals and read back, so what the GPU
/// executes (and what the phone's Swift and Metal carry as the same text) is the number, not the f64 it was
/// computed as.
pub fn shader_literal(v: f64, decimals: usize) -> f64 {
    format!("{v:.decimals$}").parse().unwrap()
}

/// The folded viewing and the mixer's centres as `shaders/common/jmh.wgsl` holds them: the matrices and factors
/// to 9 decimals, the centres to 6. `wgsl_constants` writes these, and the contract (`contract/server/
/// pipeline.json`, `colour.jmhIn`, `jmhOut`, `jmhViewing`, `mixCentres`) carries these, so the two can never
/// disagree.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderLiterals {
    pub m_in: M3,
    pub m_out: M3,
    /// `f_l`, `f_l4`, `a_w`, `nbb`, `cz`, `nc`, `t_k`.
    pub factors: [f64; 7],
    pub mix_centres: [f64; 8],
}

pub const SHADER_DECIMALS: usize = 9;
pub const MIX_CENTRES_DECIMALS: usize = 6;

pub fn shader_literals() -> ShaderLiterals {
    let v = display();
    let m = |m: &M3| m.map(|r| r.map(|x| shader_literal(x, SHADER_DECIMALS)));
    ShaderLiterals {
        m_in: m(&v.m_in),
        m_out: m(&v.m_out),
        factors: v.factors().map(|x| shader_literal(x, SHADER_DECIMALS)),
        mix_centres: mix_centres().map(|x| shader_literal(x, MIX_CENTRES_DECIMALS)),
    }
}

/// The constants `shaders/common/jmh.wgsl` holds, as WGSL, from `shader_literals`.
pub fn wgsl_constants() -> String {
    let l = shader_literals();
    let d = SHADER_DECIMALS;
    let row =
        |m: &M3, i: usize| format!("vec3f({:.d$}, {:.d$}, {:.d$})", m[i][0], m[i][1], m[i][2]);
    let mut s = String::new();
    for i in 0..3 {
        s += &format!("const JMH_IN_{i} = {};\n", row(&l.m_in, i));
    }
    for i in 0..3 {
        s += &format!("const JMH_OUT_{i} = {};\n", row(&l.m_out, i));
    }
    let [f_l, f_l4, a_w, nbb, cz, nc, t_k] = l.factors;
    s += &format!("const JMH_FL = {f_l:.d$};\n");
    s += &format!("const JMH_FL4 = {f_l4:.d$};\n");
    s += &format!("const JMH_AW = {a_w:.d$};\n");
    s += &format!("const JMH_NBB = {nbb:.d$};\n");
    s += &format!("const JMH_CZ = {cz:.d$};\n");
    s += &format!("const JMH_NC = {nc:.d$};\n");
    s += &format!("const JMH_TK = {t_k:.d$};\n");
    s += &format!(
        "const JMH_MIX_CENTRES = array<f32, 8>({});\n",
        l.mix_centres
            .iter()
            .map(|v| format!("{v:.0$}", MIX_CENTRES_DECIMALS))
            .collect::<Vec<_>>()
            .join(", ")
    );
    s += &format!(
        "const JMH_MIX_GUARD = vec2f({:.6}, {:.6});\n",
        MIX_GUARD[0], MIX_GUARD[1]
    );
    s += &format!("const JMH_VIBRANCE_REACH = {:.6};\n", VIBRANCE_REACH);
    s += &format!("const JMH_VIBRANCE_GAIN = {:.6};\n", VIBRANCE_GAIN);
    s += &format!("const JMH_TO_WHITE_FROM = {:.9};\n", TO_WHITE_FROM);
    s += &format!("const JMH_TO_WHITE_TO = {:.9};\n", TO_WHITE_TO);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_published_example() {
        // colour-science's documented CAM16 example (reference values only, BSD-3-Clause): XYZ 19.01, 20.00, 21.78
        // under a white of 95.05, 100, 108.88, L_A 318.31, Y_b 20, average surround, illuminant not discounted
        // → J 41.731, M 0.10884, h 217.068°.
        let v = Viewing::new(
            mat::IDENTITY,
            [95.05, 100.0, 108.88],
            318.31,
            20.0,
            (1.0, 0.69, 1.0),
            false,
        );
        let jmh = v.forward([0.1901, 0.2000, 0.2178]);
        assert!((jmh[0] - 41.731).abs() < 0.01, "J {}", jmh[0]);
        assert!((jmh[1] - 0.10884).abs() < 0.002, "M {}", jmh[1]);
        assert!(
            (jmh[2].to_degrees().rem_euclid(360.0) - 217.068).abs() < 0.5,
            "h {}",
            jmh[2].to_degrees()
        );
    }

    #[test]
    fn white_is_j_100_and_colours_round_trip() {
        let v = display();
        let w = v.forward([1.0, 1.0, 1.0]);
        assert!((w[0] - 100.0).abs() < 1e-6 && w[1] < 1e-3, "{w:?}");
        for c in [
            [0.2, 0.25, 0.1],
            [0.4, 0.05, 0.02],
            [0.02, 0.05, 0.6],
            [0.9, 0.9, 0.85],
            [0.7, -0.02, 0.1],
        ] {
            let back = v.inverse(v.forward(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-7, "{c:?} → {back:?}");
            }
        }
    }

    #[test]
    fn to_white_keeps_dark_colours_and_takes_bright_ones_to_neutral() {
        let dark = [0.05, 0.01, 0.01];
        let same = to_white(dark, 1.0);
        for i in 0..3 {
            assert!((same[i] - dark[i]).abs() < 1e-9);
        }
        let bright = [0.98, 0.9, 0.7];
        let w = to_white(bright, 1.0);
        let jmh = display().forward(w);
        assert!(jmh[1] < 0.5, "M left {}", jmh[1]);
        // Lightness and hue held.
        let before = display().forward(bright);
        assert!((jmh[0] - before[0]).abs() < 1e-6);
    }

    #[test]
    fn gamut_mapping_lands_inside_and_holds_lightness_and_hue() {
        let to_srgb = mat::REC2020_TO_SRGB;
        // A saturated Rec.2020 green, far outside sRGB.
        let c = [0.05, 0.6, 0.05];
        let d = gamut_map(c, &to_srgb, 1.0);
        assert!(d.iter().all(|x| (-1e-3..=1.0 + 1e-3).contains(x)), "{d:?}");
        let (before, after) = (
            display().forward(c),
            display().forward(mat::apply(&mat::inverse(&to_srgb), &d)),
        );
        assert!(
            (before[0] - after[0]).abs() < 0.05,
            "J {} → {}",
            before[0],
            after[0]
        );
        assert!(
            (before[2] - after[2]).abs() < 1e-3,
            "h {} → {}",
            before[2],
            after[2]
        );
        // An sRGB grey and an sRGB colour well inside are left as they were.
        for c in [[0.2, 0.2, 0.2], [0.2, 0.15, 0.1]] {
            let d = gamut_map(c, &to_srgb, 1.0);
            let plain = mat::apply(&to_srgb, &c);
            for i in 0..3 {
                assert!(
                    (d[i] - plain[i]).abs() < 1e-6,
                    "{c:?}: {d:?} against {plain:?}"
                );
            }
        }
        // At 0 nothing happens.
        assert_eq!(gamut_map(c, &to_srgb, 0.0), mat::apply(&to_srgb, &c));
    }

    #[test]
    fn band_centres_rise_and_the_look_stage_is_the_identity_at_rest() {
        let c = mix_centres();
        for i in 1..8 {
            assert!(c[i] > c[i - 1], "{c:?}");
        }
        let zero = [[0.0; 4]; 8];
        for colour in [[0.3, 0.1, 0.05], [0.05, 0.2, 0.4], [0.18, 0.18, 0.18]] {
            let out = scene_look(colour, &zero, true, 0.0);
            for i in 0..3 {
                assert!((out[i] - colour[i]).abs() < 1e-7, "{colour:?} → {out:?}");
            }
        }
    }

    #[test]
    fn vibrance_lifts_muted_colours_more_than_strong_ones() {
        let zero = [[0.0; 4]; 8];
        let gain = |c: V3| {
            let before = display().forward(c)[1];
            display().forward(scene_look(c, &zero, false, 1.0))[1] / before
        };
        let muted = gain([0.20, 0.18, 0.16]);
        let strong = gain([0.40, 0.04, 0.02]);
        assert!(
            muted > 1.4 && strong < 1.1,
            "muted ×{muted}, strong ×{strong}"
        );
    }

    #[test]
    fn a_band_turns_its_own_hue_and_leaves_neutrals() {
        // The blue band (index 5) a quarter of the way round: blues turn, a red and a grey stay.
        let mut bands = [[0.0; 4]; 8];
        bands[5] = [0.3, 0.0, 0.0, 0.0];
        let turned = |c: V3| {
            let (a, b) = (
                display().forward(c)[2],
                display().forward(scene_look(c, &bands, true, 0.0))[2],
            );
            (b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
        };
        assert!(turned([0.04, 0.08, 0.35]) > 0.15);
        assert!(turned([0.35, 0.05, 0.03]).abs() < 1e-6);
        let grey = scene_look([0.2, 0.2, 0.2], &bands, true, 0.0);
        assert!(grey.iter().all(|v| (v - 0.2).abs() < 1e-6), "{grey:?}");
    }

    #[test]
    fn primaries_keep_white_and_turn_their_primary() {
        use crate::params::Primaries;
        let id = primaries_matrix(&Primaries::default());
        for r in 0..3 {
            for c in 0..3 {
                assert!(
                    (id[r][c] - if r == c { 1.0 } else { 0.0 }).abs() < 1e-6,
                    "{id:?}"
                );
            }
        }
        let m = primaries_matrix(&Primaries {
            red_hue: 100.0,
            blue_saturation: -100.0,
            ..Default::default()
        });
        let white = mat::apply(&m, &[1.0, 1.0, 1.0]);
        assert!(white.iter().all(|v| (v - 1.0).abs() < 1e-9), "{white:?}");
        let red = mat::apply(&m, &[1.0, 0.0, 0.0]);
        let (h0, h1) = (
            display().forward([1.0, 0.0, 0.0])[2],
            display().forward(red)[2],
        );
        assert!((h1 - h0).abs() > 0.1, "red's hue {h0} → {h1}");
    }

    #[test]
    fn the_shader_has_these_constants() {
        let shader = include_str!("../../../shaders/common/jmh.wgsl");
        assert!(
            shader.contains(&wgsl_constants()),
            "shaders/common/jmh.wgsl is stale; its constants are:\n{}",
            wgsl_constants()
        );
    }
}
