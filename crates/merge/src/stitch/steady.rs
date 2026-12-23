// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The stitch's own sines, arctangents, exponentials and logarithms: the phone's `Steady` (Still/Steady.swift)
//! written again, step for step.
//!
//! A machine's maths library is not the next one's. glibc answers with one routine on a processor that has fused
//! multiply-add and with another on one that hasn't, Apple's library is a third, and a few of their results differ
//! in the last bit. The solve turns such a bit into a focal length that differs in the sixth figure and into other
//! seams (seen on 2026-12-23: the merge of `contract/phone/panorama-merge.json` came out otherwise on a server
//! whose processor has no AVX2). So nothing in the stitch asks the library. These use + − × ÷ and √ alone, which
//! every IEEE machine rounds alike, always in the same order: a reduction after Cody and Waite (*Software Manual
//! for the Elementary Functions*, 1980) and each function's own power series. They are within a few units in the
//! last place of the true value, which is all the stitch asks of them, and they are the same everywhere, which
//! the library's are not. `contract/phone/steady.json` holds values of each, to the bit.

// The numbers are written out, as in the phone's file, and a test holds each to its bits.
#![allow(clippy::approx_constant)]

/// π, and the halves and logarithms the stitch names.
pub const PI: f64 = 3.141592653589793;
pub const HALF_PI: f64 = 1.5707963267948966;
pub const LN2: f64 = 0.6931471805599453;

const TWO_OVER_PI: f64 = 0.6366197723675814;
/// π/2 in three pieces, the first two of 33 bits each, so a whole number of them is exact.
const HALF_PI_1: f64 = 1.5707963267341256;
const HALF_PI_2: f64 = 6.077100506303966e-11;
const HALF_PI_3: f64 = 2.0222662487959506e-21;
/// ln 2 in two pieces, the first of 32 bits.
const LN2_1: f64 = 0.6931471803691238;
const LN2_2: f64 = 1.9082149292705877e-10;
const INV_LN2: f64 = 1.4426950408889634;
const SQRT2: f64 = 1.4142135623730951;

/// `x` less the nearest whole number of quarter turns, and which quarter (0 to 3) that number is.
#[inline(always)]
fn quarter(x: f64) -> (f64, f64) {
    let k = (x * TWO_OVER_PI).round();
    let r = ((x - k * HALF_PI_1) - k * HALF_PI_2) - k * HALF_PI_3;
    (r, k - 4.0 * (k / 4.0).floor())
}

/// sin r, |r| ≤ π/4: its series to r¹⁷.
#[inline(always)]
fn sine(r: f64) -> f64 {
    let z = r * r;
    let mut p = 1.0 / 355687428096000.0;
    p = -1.0 / 1307674368000.0 + z * p;
    p = 1.0 / 6227020800.0 + z * p;
    p = -1.0 / 39916800.0 + z * p;
    p = 1.0 / 362880.0 + z * p;
    p = -1.0 / 5040.0 + z * p;
    p = 1.0 / 120.0 + z * p;
    p = -1.0 / 6.0 + z * p;
    r + r * z * p
}

/// cos r, |r| ≤ π/4: its series to r¹⁸.
#[inline(always)]
fn cosine(r: f64) -> f64 {
    let z = r * r;
    let mut p = -1.0 / 6402373705728000.0;
    p = 1.0 / 20922789888000.0 + z * p;
    p = -1.0 / 87178291200.0 + z * p;
    p = 1.0 / 479001600.0 + z * p;
    p = -1.0 / 3628800.0 + z * p;
    p = 1.0 / 40320.0 + z * p;
    p = -1.0 / 720.0 + z * p;
    p = 1.0 / 24.0 + z * p;
    1.0 - 0.5 * z + z * z * p
}

#[inline(always)]
pub fn sin(x: f64) -> f64 {
    let (r, q) = quarter(x);
    if q == 0.0 {
        sine(r)
    } else if q == 1.0 {
        cosine(r)
    } else if q == 2.0 {
        -sine(r)
    } else {
        -cosine(r)
    }
}

#[inline(always)]
pub fn cos(x: f64) -> f64 {
    let (r, q) = quarter(x);
    if q == 0.0 {
        cosine(r)
    } else if q == 1.0 {
        -sine(r)
    } else if q == 2.0 {
        -cosine(r)
    } else {
        sine(r)
    }
}

pub fn tan(x: f64) -> f64 {
    sin(x) / cos(x)
}

/// atan t, 0 ≤ t ≤ 1: the angle halved twice (tan(a/2) = t / (1 + √(1 + t²))), then its series to t²³.
#[inline(always)]
fn arc(t: f64) -> f64 {
    let t = t / (1.0 + (1.0 + t * t).sqrt());
    let t = t / (1.0 + (1.0 + t * t).sqrt());
    let z = t * t;
    let mut p = -1.0 / 23.0;
    p = 1.0 / 21.0 + z * p;
    p = -1.0 / 19.0 + z * p;
    p = 1.0 / 17.0 + z * p;
    p = -1.0 / 15.0 + z * p;
    p = 1.0 / 13.0 + z * p;
    p = -1.0 / 11.0 + z * p;
    p = 1.0 / 9.0 + z * p;
    p = -1.0 / 7.0 + z * p;
    p = 1.0 / 5.0 + z * p;
    p = -1.0 / 3.0 + z * p;
    p = 1.0 + z * p;
    4.0 * (t * p)
}

pub fn atan(x: f64) -> f64 {
    let a = x.abs();
    let r = if a > 1.0 {
        HALF_PI - arc(1.0 / a)
    } else {
        arc(a)
    };
    if x < 0.0 { -r } else { r }
}

/// The angle of (x, y) from the x axis, −π to π; 0 at the origin. Finite numbers only.
#[inline(always)]
pub fn atan2(y: f64, x: f64) -> f64 {
    let (ax, ay) = (x.abs(), y.abs());
    if ax == 0.0 && ay == 0.0 {
        return 0.0;
    }
    let mut q = arc(if ax >= ay { ay / ax } else { ax / ay });
    if ay > ax {
        q = HALF_PI - q;
    }
    if x < 0.0 {
        q = PI - q;
    }
    if y < 0.0 { -q } else { q }
}

#[inline(always)]
pub fn asin(x: f64) -> f64 {
    atan2(x, ((1.0 - x) * (1.0 + x)).sqrt())
}

pub fn acos(x: f64) -> f64 {
    atan2(((1.0 - x) * (1.0 + x)).sqrt(), x)
}

/// e^r, |r| ≤ ln 2 / 2: its series to r¹³.
#[inline(always)]
fn series(r: f64) -> f64 {
    let mut p = 1.0 / 6227020800.0;
    p = 1.0 / 479001600.0 + r * p;
    p = 1.0 / 39916800.0 + r * p;
    p = 1.0 / 3628800.0 + r * p;
    p = 1.0 / 362880.0 + r * p;
    p = 1.0 / 40320.0 + r * p;
    p = 1.0 / 5040.0 + r * p;
    p = 1.0 / 720.0 + r * p;
    p = 1.0 / 120.0 + r * p;
    p = 1.0 / 24.0 + r * p;
    p = 1.0 / 6.0 + r * p;
    p = 1.0 / 2.0 + r * p;
    p = 1.0 + r * p;
    1.0 + r * p
}

/// 2^k, −1022 ≤ k ≤ 1023.
#[inline(always)]
fn two_to(k: i32) -> f64 {
    f64::from_bits(((1023 + k) as u64) << 52)
}

/// p × 2^k, k a whole number from −1075 to 1024.
#[inline(always)]
fn scaled(p: f64, k: f64) -> f64 {
    let k = k as i32;
    if k > 1023 {
        p * two_to(1023) * two_to(k - 1023)
    } else if k < -1022 {
        p * two_to(-1022) * two_to(k + 1022)
    } else {
        p * two_to(k)
    }
}

#[inline(always)]
pub fn exp(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.782712893384 {
        return f64::INFINITY;
    }
    if x < -745.1332191019412 {
        return 0.0;
    }
    let k = (x * INV_LN2).round();
    scaled(series((x - k * LN2_1) - k * LN2_2), k)
}

/// 2^x; a whole x gives the power itself.
pub fn exp2(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 1024.0 {
        return f64::INFINITY;
    }
    if x < -1075.0 {
        return 0.0;
    }
    let k = x.round();
    scaled(series((x - k) * LN2), k)
}

/// `x` (positive, finite) as m × 2^e, 1/√2 < m ≤ √2.
#[inline(always)]
fn split(x: f64) -> (f64, f64) {
    let (mut bits, mut e) = (x.to_bits(), -1023.0);
    if bits >> 52 == 0 {
        // Below the smallest normal number: times 2⁵⁴ first.
        bits = (x * 18014398509481984.0).to_bits();
        e -= 54.0;
    }
    e += (bits >> 52) as f64;
    let mut m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
    if m > SQRT2 {
        m *= 0.5;
        e += 1.0;
    }
    (m, e)
}

/// ln m, 1/√2 < m ≤ √2: twice atanh((m − 1) / (m + 1)), its series to the 21st power.
#[inline(always)]
fn near_one(m: f64) -> f64 {
    let s = (m - 1.0) / (m + 1.0);
    let z = s * s;
    let mut p = 1.0 / 21.0;
    p = 1.0 / 19.0 + z * p;
    p = 1.0 / 17.0 + z * p;
    p = 1.0 / 15.0 + z * p;
    p = 1.0 / 13.0 + z * p;
    p = 1.0 / 11.0 + z * p;
    p = 1.0 / 9.0 + z * p;
    p = 1.0 / 7.0 + z * p;
    p = 1.0 / 5.0 + z * p;
    p = 1.0 / 3.0 + z * p;
    p = 1.0 + z * p;
    2.0 * s * p
}

/// The natural logarithm.
#[inline(always)]
pub fn ln(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return x;
    }
    let (m, e) = split(x);
    e * LN2_1 + (near_one(m) + e * LN2_2)
}

/// The logarithm to base 2; a power of two gives its exponent itself.
pub fn log2(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return x;
    }
    let (m, e) = split(x);
    e + near_one(m) * INV_LN2
}

/// The same of a single-precision number: worked in double precision, rounded once.
#[inline(always)]
pub fn lnf(x: f32) -> f32 {
    ln(x as f64) as f32
}

pub fn exp2f(x: f32) -> f32 {
    exp2(x as f64) as f32
}

pub fn log2f(x: f32) -> f32 {
    log2(x as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many representable numbers apart, for two of one sign.
    fn steps(a: f64, b: f64) -> u64 {
        if a == b {
            return 0;
        }
        (a.to_bits() as i64 - b.to_bits() as i64).unsigned_abs()
    }

    /// The pieces are the ones the phone's file has, bit for bit: a compiler that read a decimal otherwise would
    /// move every result.
    #[test]
    fn the_constants_are_the_phones() {
        for (v, bits) in [
            (PI, 0x400921FB54442D18u64),
            (HALF_PI, 0x3FF921FB54442D18),
            (TWO_OVER_PI, 0x3FE45F306DC9C883),
            (HALF_PI_1, 0x3FF921FB54400000),
            (HALF_PI_2, 0x3DD0B4611A600000),
            (HALF_PI_3, 0x3BA3198A2E037073),
            (LN2, 0x3FE62E42FEFA39EF),
            (LN2_1, 0x3FE62E42FEE00000),
            (LN2_2, 0x3DEA39EF35793C76),
            (INV_LN2, 0x3FF71547652B82FE),
            (SQRT2, 0x3FF6A09E667F3BCD),
        ] {
            assert_eq!(v.to_bits(), bits, "{v}");
        }
    }

    /// Each stays within a few steps of this machine's library over the stitch's range: they are the functions
    /// they are named for.
    #[test]
    fn they_are_the_functions_they_name() {
        let mut far = [0u64; 11];
        for i in -4000..=4000 {
            let x = i as f64 * 0.00390625 + 1e-3 / (i as f64 + 0.5);
            far[0] = far[0].max(steps(sin(x), x.sin()));
            far[1] = far[1].max(steps(cos(x), x.cos()));
            far[2] = far[2].max(steps(atan(x), x.atan()));
            far[3] = far[3].max(steps(exp(x), x.exp()));
            far[4] = far[4].max(steps(exp2(x), x.exp2()));
            far[5] = far[5].max(steps(atan2(x, 0.37 - x * x), x.atan2(0.37 - x * x)));
            let u = (i as f64 / 4000.0).clamp(-1.0, 1.0);
            far[6] = far[6].max(steps(asin(u), u.asin()));
            far[7] = far[7].max(steps(acos(u), u.acos()));
            let p = exp(x * 4.0) + 1e-12;
            far[8] = far[8].max(steps(ln(p), p.ln()));
            far[9] = far[9].max(steps(log2(p), p.log2()));
            let t = x * 0.09;
            far[10] = far[10].max(steps(tan(t), t.tan()));
        }
        // The sine and cosine cross zero, where a step is as small as the number: there, near enough.
        assert!(sin(PI).abs() < 2e-16 && cos(HALF_PI).abs() < 1e-16);
        assert!(far[2..].iter().all(|&f| f <= 4), "{far:?}");
        assert_eq!(exp2(10.0), 1024.0);
        assert_eq!(exp2(-3.0), 0.125);
        assert_eq!(log2(4096.0), 12.0);
        assert_eq!(ln(1.0), 0.0);
        assert_eq!(exp(0.0), 1.0);
        assert_eq!(atan2(0.0, 0.0), 0.0);
        assert_eq!(atan2(1.0, 0.0), HALF_PI);
        assert_eq!(atan2(0.0, -1.0), PI);
        assert!(ln(-1.0).is_nan() && asin(1.5).is_nan() && sin(f64::INFINITY).is_nan());
        assert_eq!(ln(0.0), f64::NEG_INFINITY);
        assert_eq!((exp(800.0), exp(-800.0)), (f64::INFINITY, 0.0));
        assert!((ln(5e-324) - 5e-324f64.ln()).abs() < 1e-12);
    }

    /// The phone's values of each (`contract/phone/steady.json`, written by its `StillTests`), to the bit: its
    /// file was made on one machine, and this one answers the same.
    #[test]
    fn they_are_the_phones_to_the_bit() {
        let text = include_str!("../../../../contract/phone/steady.json");
        let contract: std::collections::BTreeMap<String, Vec<Vec<String>>> =
            serde_json::from_str(text).unwrap();
        let read = |s: &String| f64::from_bits(u64::from_str_radix(s, 16).unwrap());
        let mut checked = 0;
        for (name, rows) in &contract {
            for row in rows {
                let v: Vec<f64> = row.iter().map(read).collect();
                let (got, expected) = match (name.as_str(), v.as_slice()) {
                    ("sin", [x, y]) => (sin(*x), *y),
                    ("cos", [x, y]) => (cos(*x), *y),
                    ("tan", [x, y]) => (tan(*x), *y),
                    ("atan", [x, y]) => (atan(*x), *y),
                    ("asin", [x, y]) => (asin(*x), *y),
                    ("acos", [x, y]) => (acos(*x), *y),
                    ("exp", [x, y]) => (exp(*x), *y),
                    ("exp2", [x, y]) => (exp2(*x), *y),
                    ("ln", [x, y]) => (ln(*x), *y),
                    ("log2", [x, y]) => (log2(*x), *y),
                    ("atan2", [y, x, a]) => (atan2(*y, *x), *a),
                    _ => panic!("steady.json: {name} is not a function here"),
                };
                assert_eq!(
                    got.to_bits(),
                    expected.to_bits(),
                    "{name} of {:?}: {got:e} here, {expected:e} on the phone",
                    &v[..v.len() - 1]
                );
                checked += 1;
            }
        }
        assert!(
            contract.len() == 11 && checked >= 400,
            "{checked} values of {} functions",
            contract.len()
        );
    }
}
