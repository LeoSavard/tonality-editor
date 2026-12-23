// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Two recordings of one moment found in each other by their sound (docs/AUDIO-SYNC.md): a camera's own sound and
//! a recorder's, or two cameras'. The phone has the same method, line for line, in `Cut/SoundMatch.swift`
//! (tonalite-ios), and both are held to `contract/server/sound-match.json`; a change here is a change there.
//!
//! Written from the published methods, not from any implementation: the cross-correlation of two signals by the
//! Fourier transform; its phase transform (C. H. Knapp and G. C. Carter, "The generalized correlation method for
//! estimation of time delay", IEEE Trans. ASSP 24(4), 1976), here with the magnitude raised to `PHAT_POWER` rather
//! than divided out whole, which keeps the bins that hold only noise from counting as much as those that hold the
//! sound; and the median of the slopes between pairs of points as a line's slope (H. Theil, 1950; P. K. Sen, 1968).
//!
//! The sounds come in mono at `RATE`, 16-bit. `a` is the picture's sound, `b` the recording; the answer says where
//! in `b`, in seconds, the moment `a` begins is heard (`Match::offset_s`, before `b`'s beginning where negative),
//! and how fast `b`'s clock runs against `a`'s (`Match::rate`).
//!
//! 1. **Coarse.** Each sound's onsets (`onsets`: the rise of its loudness, every `HOP` samples) are correlated at
//!    every lag at once (`coarse`), and the `CANDIDATES` best lags kept.
//! 2. **Fine.** At a candidate, windows of `WINDOW` samples along what the two share are correlated with the phase
//!    transform (`window_shift`), each giving the lag there to a fraction of a sample and how far its peak stands
//!    above the rest (`Z_MIN` to count). The candidate whose windows agree most is the match.
//! 3. **Drift.** Where the windows span `DRIFT_SPAN` seconds or more, a line through their lags gives the rate; a
//!    window further than `AGREE` from it doesn't count.
//! 4. **How sure.** From the windows that agree, how far their peaks stand, and whether another candidate did as
//!    well (`Verdict`). The thresholds are from synthetic sounds; the owner's own recordings are to set them.

use serde::Serialize;

/// The rate the sounds are read at, in mono.
pub const RATE: u32 = 8000;
/// Samples from one onset to the next: a hundredth of a second.
pub const HOP: usize = 80;
/// The coarse lags looked at closely.
pub const CANDIDATES: usize = 6;
/// A window of the fine match: 4.096 s. A shorter overlap takes the largest power of two it holds, down to
/// `WINDOW_MIN`.
pub const WINDOW: usize = 32768;
pub const WINDOW_MIN: usize = 4096;
/// The windows along an overlap, at most; a candidate is first tried on `TRIED` of them.
pub const WINDOWS: usize = 32;
pub const TRIED: usize = 5;
/// How far, in samples, a window's lag is looked for from where it is expected: the first from the coarse lag
/// (which is right to a hop or two), the others from their neighbour's.
pub const REACH_FIRST: usize = 2000;
pub const REACH_NEXT: usize = 400;
/// The power the cross-spectrum's magnitude is divided by: 1 is the phase transform, 0 the plain correlation.
pub const PHAT_POWER: f32 = 0.8;
/// The band that counts, in Hz: under it rumble and handling, over it little that two microphones share.
pub const BAND: (f32, f32) = (100.0, 3600.0);
/// A window counts when its peak stands this many deviations above its correlation's mean.
pub const Z_MIN: f32 = 7.0;
/// Windows agree within this of the line through them, in seconds.
pub const AGREE: f64 = 0.002;
/// The windows must span this long, in seconds, for a drift to be measured, and be this many.
pub const DRIFT_SPAN: f64 = 60.0;
pub const DRIFT_WINDOWS: usize = 4;
/// A rate further than this from 1 is no clock's drift: the line is taken flat.
pub const DRIFT_MOST: f64 = 0.0005;
/// Another place rivals the match where its windows' peaks stand this share of the match's.
pub const RIVAL: f64 = 0.7;
/// The least two sounds must share to be matched, in seconds.
pub const SHARED_LEAST: f64 = 0.5;

/// How sure a match is, in the words the review shows (docs/AUDIO-SYNC.md, §6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Sure,
    Likely,
    Unsure,
}

/// Where `a` is heard in `b`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    /// The time in `b`, in seconds, at which `a`'s first sample is heard (negative: before `b` begins).
    pub offset_s: f64,
    /// `b`'s seconds for one of `a`'s: 1 where no drift was measured. `a`'s time `t` is `b`'s `offset_s + rate * t`.
    pub rate: f64,
    pub verdict: Verdict,
    /// From 0 to 1, for sorting; `verdict` is what is shown.
    pub confidence: f64,
    /// The windows that held sound, and those of them that agree.
    pub windows: usize,
    pub agreed: usize,
    /// How far the agreeing windows' peaks stand above their correlations, the median, in deviations.
    pub strength: f64,
    /// The windows of the next best place that agreed there: a sound that repeats matches in two places.
    pub runner_up: usize,
    /// Whether the windows spanned enough for a drift to be measured.
    pub drift_measured: bool,
    /// The stretch of `a` the two share, in `a`'s seconds.
    pub shared_from_s: f64,
    pub shared_to_s: f64,
}

/// A radix-2 Fourier transform in place, of a power-of-two length; `inverse` leaves the sum unscaled.
pub fn fft(re: &mut [f32], im: &mut [f32], inverse: bool) {
    let n = re.len();
    debug_assert!(n.is_power_of_two() && im.len() == n);
    if n < 2 {
        return;
    }
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let sign = if inverse { 1.0f64 } else { -1.0f64 };
    let mut len = 2;
    while len <= n {
        let half = len / 2;
        let step = sign * 2.0 * std::f64::consts::PI / len as f64;
        // The turn of each place in the block, worked out in doubles once a stage.
        let turns: Vec<(f32, f32)> = (0..half)
            .map(|k| {
                let a = step * k as f64;
                (a.cos() as f32, a.sin() as f32)
            })
            .collect();
        let mut start = 0;
        while start < n {
            for (k, &(wr, wi)) in turns.iter().enumerate() {
                let (p, q) = (start + k, start + k + half);
                let tr = re[q] * wr - im[q] * wi;
                let ti = re[q] * wi + im[q] * wr;
                re[q] = re[p] - tr;
                im[q] = im[p] - ti;
                re[p] += tr;
                im[p] += ti;
            }
            start += len;
        }
        len <<= 1;
    }
}

/// A sound's onsets: the rise of its loudness (the logarithm of its energy, the lows turned down) from each `HOP`
/// samples to the next, never negative, with their mean taken off.
pub fn onsets(sound: &[i16]) -> Vec<f32> {
    let hops = sound.len() / HOP;
    let mut out = Vec::with_capacity(hops);
    let mut before = 0.0f32;
    let mut loud_before = 0.0f32;
    for h in 0..hops {
        let mut energy = 0.0f32;
        for &s in &sound[h * HOP..(h + 1) * HOP] {
            let x = f32::from(s) / 32768.0;
            let y = x - 0.97 * before;
            before = x;
            energy += y * y;
        }
        let loud = (1e-7 + energy / HOP as f32).log10();
        let rise = if h == 0 {
            0.0
        } else {
            (loud - loud_before).max(0.0)
        };
        loud_before = loud;
        out.push(rise);
    }
    let mean = out.iter().sum::<f32>() / out.len().max(1) as f32;
    for v in &mut out {
        *v -= mean;
    }
    out
}

/// The lags, in hops, at which `b`'s onsets best follow `a`'s (`b[k + lag]` against `a[k]`), the best first, each
/// with its score: the correlation over what the two share there, divided by the root of how much that is, so a
/// long overlap's noise doesn't outweigh a short one's match. Lags closer than a fifth of a second to a better one
/// are left out.
pub fn coarse(a: &[f32], b: &[f32], most: usize) -> Vec<(i64, f32)> {
    let (na, nb) = (a.len(), b.len());
    if na == 0 || nb == 0 {
        return Vec::new();
    }
    let n = (na + nb).next_power_of_two();
    let (mut ar, mut ai) = (vec![0.0f32; n], vec![0.0f32; n]);
    let (mut br, mut bi) = (vec![0.0f32; n], vec![0.0f32; n]);
    ar[..na].copy_from_slice(a);
    br[..nb].copy_from_slice(b);
    fft(&mut ar, &mut ai, false);
    fft(&mut br, &mut bi, false);
    for k in 0..n {
        // conj(A) · B
        let (xr, xi) = (ar[k] * br[k] + ai[k] * bi[k], ar[k] * bi[k] - ai[k] * br[k]);
        ar[k] = xr;
        ai[k] = xi;
    }
    fft(&mut ar, &mut ai, true);
    let least = shared_least_hops(na, nb);
    let mut scored: Vec<(i64, f32)> = Vec::new();
    for lag in -(na as i64 - 1)..nb as i64 {
        let shared = (na as i64).min(nb as i64 - lag) - 0i64.max(-lag);
        if shared < least as i64 {
            continue;
        }
        let v = ar[lag.rem_euclid(n as i64) as usize] / (shared as f32).sqrt();
        scored.push((lag, v));
    }
    scored.sort_by(|x, y| y.1.total_cmp(&x.1).then(x.0.cmp(&y.0)));
    let mut out: Vec<(i64, f32)> = Vec::new();
    for (lag, v) in scored {
        if out.len() == most {
            break;
        }
        if out.iter().all(|(l, _)| (l - lag).abs() > 20) {
            out.push((lag, v));
        }
    }
    out
}

/// The least two sounds' onsets must share at a lag for it to be scored: `SHARED_LEAST`, or a quarter of the
/// shorter where that is more, and never more than the shorter itself.
fn shared_least_hops(na: usize, nb: usize) -> usize {
    let short = na.min(nb);
    let least = (SHARED_LEAST * f64::from(RATE) / HOP as f64) as usize;
    least.max(short / 4).min(short)
}

/// One window's answer: `shift`, in samples and a fraction, is how much later than expected `b` holds what `a`
/// does; `z` how far the peak stands above the correlation's mean, in its deviations.
#[derive(Clone, Copy, Debug)]
pub struct Shift {
    pub shift: f64,
    pub z: f32,
}

/// `a` and `b`, two windows of one length (a power of two) expected to hold the same sound, correlated with the
/// phase transform: where, within `reach` samples either way, `b` follows `a`. `None` where either is silent.
pub fn window_shift(a: &[i16], b: &[i16], reach: usize) -> Option<Shift> {
    let n = a.len();
    debug_assert!(n.is_power_of_two() && b.len() == n);
    let quiet = |s: &[i16]| {
        let e: f64 = s.iter().map(|&v| f64::from(v) * f64::from(v)).sum();
        (e / n as f64).sqrt() < 8.0
    };
    if quiet(a) || quiet(b) {
        return None;
    }
    let hann = |i: usize| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
    let load = |s: &[i16]| -> (Vec<f32>, Vec<f32>) {
        let re = s
            .iter()
            .enumerate()
            .map(|(i, &v)| (f64::from(v) / 32768.0 * hann(i)) as f32)
            .collect();
        (re, vec![0.0f32; n])
    };
    let (mut ar, mut ai) = load(a);
    let (mut br, mut bi) = load(b);
    fft(&mut ar, &mut ai, false);
    fft(&mut br, &mut bi, false);
    let hz = RATE as f32 / n as f32;
    let (low, high) = (
        (BAND.0 / hz).ceil() as usize,
        (BAND.1 / hz).floor() as usize,
    );
    let mut weight = vec![0.0f32; n];
    let mut mean = 0.0f64;
    for k in low..=high.min(n / 2 - 1) {
        let (xr, xi) = (ar[k] * br[k] + ai[k] * bi[k], ar[k] * bi[k] - ai[k] * br[k]);
        let m = (xr * xr + xi * xi).sqrt().powf(PHAT_POWER);
        weight[k] = m;
        mean += f64::from(m);
    }
    let floor = (mean / (high - low + 1) as f64 * 1e-3) as f32 + f32::MIN_POSITIVE;
    for k in 0..n {
        // The band and its mirror; the rest is left out.
        let band = if k <= n / 2 { k } else { n - k };
        if band < low || band > high || band >= n / 2 {
            ar[k] = 0.0;
            ai[k] = 0.0;
            continue;
        }
        let (xr, xi) = (ar[k] * br[k] + ai[k] * bi[k], ar[k] * bi[k] - ai[k] * br[k]);
        let w = 1.0 / (weight[band] + floor);
        ar[k] = xr * w;
        ai[k] = xi * w;
    }
    fft(&mut ar, &mut ai, true);
    let sum: f64 = ar.iter().map(|&v| f64::from(v)).sum();
    let mean = sum / n as f64;
    let var: f64 = ar
        .iter()
        .map(|&v| (f64::from(v) - mean).powi(2))
        .sum::<f64>()
        / n as f64;
    let dev = var.sqrt();
    if dev <= 0.0 {
        return None;
    }
    let reach = reach.min(n / 2 - 1) as i64;
    let at = |s: i64| f64::from(ar[s.rem_euclid(n as i64) as usize]);
    let mut best = 0i64;
    for s in -reach..=reach {
        if at(s) > at(best) {
            best = s;
        }
    }
    // The peak's place between samples, by the parabola through it and its neighbours.
    let (l, c, r) = (at(best - 1), at(best), at(best + 1));
    let bend = l - 2.0 * c + r;
    let part = if bend < 0.0 {
        (0.5 * (l - r) / bend).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    Some(Shift {
        shift: best as f64 + part,
        z: ((c - mean) / dev) as f32,
    })
}

/// A window that counted: the middle of it in `a`'s samples, and the lag found there (`b`'s sample for `a`'s).
#[derive(Clone, Copy, Debug)]
struct Found {
    mid: f64,
    lag: f64,
    z: f32,
}

/// The windows of a candidate lag (in samples): `count` of them, evenly along what the two share, the middle one
/// first and the others outward from it, each looked for from its neighbour's lag. Answers those that counted and
/// how many held sound.
fn windows(a: &[i16], b: &[i16], lag: i64, count: usize) -> (Vec<Found>, usize) {
    let from = 0i64.max(-lag);
    let to = (a.len() as i64).min(b.len() as i64 - lag);
    let shared = (to - from).max(0) as usize;
    if shared < WINDOW_MIN {
        return (Vec::new(), 0);
    }
    let size = if shared >= WINDOW {
        WINDOW
    } else {
        1 << (usize::BITS - 1 - shared.leading_zeros())
    };
    let room = shared - size;
    let count = count.min(room / (size / 2) + 1).max(1);
    let start = |i: usize| -> usize {
        from as usize
            + if count == 1 {
                room / 2
            } else {
                (room as u128 * i as u128 / (count - 1) as u128) as usize
            }
    };
    let try_at = |i: usize, expected: f64, reach: usize| -> (Option<Found>, bool) {
        let s = start(i);
        // `b`'s window where the lag expected puts it, whole samples; what is left is the shift found.
        let whole = lag + expected.round() as i64;
        let bs = s as i64 + whole;
        if bs < 0 || bs as usize + size > b.len() {
            return (None, false);
        }
        let bs = bs as usize;
        match window_shift(&a[s..s + size], &b[bs..bs + size], reach) {
            Some(f) => (
                (f.z >= Z_MIN).then_some(Found {
                    mid: (s + size / 2) as f64,
                    lag: whole as f64 + f.shift,
                    z: f.z,
                }),
                true,
            ),
            None => (None, false),
        }
    };
    let mut found: Vec<Found> = Vec::new();
    let mut sounded = 0;
    let middle = count / 2;
    // The middle window, then outward on each side, each from the last one found on its side.
    let mut near = [0.0f64; 2];
    let mut reach = [REACH_FIRST; 2];
    let (first, heard) = try_at(middle, 0.0, REACH_FIRST);
    sounded += usize::from(heard);
    if let Some(f) = first {
        near = [f.lag - lag as f64; 2];
        reach = [REACH_NEXT; 2];
        found.push(f);
    }
    for step in 1..count {
        for (side, i) in [
            middle.checked_sub(step),
            Some(middle + step).filter(|&i| i < count),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(i) = i else { continue };
            let (f, heard) = try_at(i, near[side], reach[side]);
            sounded += usize::from(heard);
            if let Some(f) = f {
                near[side] = f.lag - lag as f64;
                reach[side] = REACH_NEXT;
                if found.is_empty() {
                    // The first found sets both sides' expectation.
                    near = [near[side]; 2];
                    reach = [REACH_NEXT; 2];
                }
                found.push(f);
            }
        }
    }
    (found, sounded)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// The line through the windows: `(lag at a's sample 0, slope)`, and which of them agree with it. The slope is 0
/// unless they span `DRIFT_SPAN` and are `DRIFT_WINDOWS` or more.
fn line(found: &[Found]) -> (f64, f64, Vec<bool>, bool) {
    let rate = f64::from(RATE);
    let span = found.iter().map(|f| f.mid).fold(f64::MIN, f64::max)
        - found.iter().map(|f| f.mid).fold(f64::MAX, f64::min);
    let measured = found.len() >= DRIFT_WINDOWS && span >= DRIFT_SPAN * rate;
    let mut slope = 0.0;
    if measured {
        let mut slopes = Vec::new();
        for (i, p) in found.iter().enumerate() {
            for q in &found[i + 1..] {
                if (q.mid - p.mid).abs() >= rate {
                    slopes.push((q.lag - p.lag) / (q.mid - p.mid));
                }
            }
        }
        slope = median(&mut slopes);
        if slope.abs() > DRIFT_MOST {
            slope = 0.0;
        }
    }
    let mut rests: Vec<f64> = found.iter().map(|f| f.lag - slope * f.mid).collect();
    let at0 = median(&mut rests);
    let agree = found
        .iter()
        .map(|f| (f.lag - slope * f.mid - at0).abs() <= AGREE * rate)
        .collect();
    (at0, slope, agree, measured)
}

/// Where `a` (the picture's sound) is heard in `b` (the recording), both mono at `RATE`. `None` where they share
/// nothing that can be told: one is silent or too short, or no place stands out.
pub fn match_sounds(a: &[i16], b: &[i16]) -> Option<Match> {
    let rate = f64::from(RATE);
    if (a.len().min(b.len()) as f64) < SHARED_LEAST * rate {
        return None;
    }
    let lags = coarse(&onsets(a), &onsets(b), CANDIDATES);
    // Each candidate tried on a few windows; the one most of whose windows agree is looked at whole.
    let mut tried: Vec<(i64, usize, f64)> = Vec::new();
    for &(hops, _) in &lags {
        let lag = hops * HOP as i64;
        let (found, _) = windows(a, b, lag, TRIED);
        if found.is_empty() {
            continue;
        }
        let (_, _, agree, _) = line(&found);
        let n = agree.iter().filter(|&&x| x).count();
        let mut zs: Vec<f64> = found
            .iter()
            .zip(&agree)
            .filter(|(_, ok)| **ok)
            .map(|(f, _)| f64::from(f.z))
            .collect();
        tried.push((lag, n, median(&mut zs)));
    }
    tried.sort_by(|x, y| y.1.cmp(&x.1).then(y.2.total_cmp(&x.2)).then(x.0.cmp(&y.0)));
    let &(lag, _, _) = tried.first()?;
    let (found, sounded) = windows(a, b, lag, WINDOWS);
    if found.is_empty() {
        return None;
    }
    let (at0, slope, agree, measured) = line(&found);
    let agreed = agree.iter().filter(|&&x| x).count();
    let mut zs: Vec<f64> = found
        .iter()
        .zip(&agree)
        .filter(|(_, ok)| **ok)
        .map(|(f, _)| f64::from(f.z))
        .collect();
    let strength = median(&mut zs);
    // Another place counts against this one only where it is another place: further than the reach of a window.
    // An echo of the same place is found a little way off, weaker: another place counts against this one only
    // where its peaks stand `RIVAL` as high.
    let runner_up = tried
        .iter()
        .skip(1)
        .filter(|(l, _, z)| {
            (l - lag).unsigned_abs() as usize > REACH_FIRST && *z >= RIVAL * strength
        })
        .map(|&(_, n, _)| n)
        .max()
        .unwrap_or(0);
    let share = agreed as f64 / sounded.max(1) as f64;
    let rivalled = runner_up * 2 >= agreed.min(TRIED) && runner_up > 0;
    let verdict = if rivalled || agreed == 0 {
        Verdict::Unsure
    } else if (agreed >= 3 && share >= 0.6 && strength >= 10.0)
        || (sounded <= 2 && agreed == sounded && strength >= 14.0)
    {
        Verdict::Sure
    } else if share >= 0.3 && strength >= 8.0 {
        Verdict::Likely
    } else {
        Verdict::Unsure
    };
    let confidence = if agreed == 0 {
        0.0
    } else {
        (share * (strength / 12.0).min(1.0) * if rivalled { 0.3 } else { 1.0 }).clamp(0.0, 1.0)
    };
    let offset = at0 / rate;
    let pace = 1.0 + slope;
    // What the two share, in `a`'s seconds: where `b` has begun and not yet ended.
    let len_a = a.len() as f64 / rate;
    let len_b = b.len() as f64 / rate;
    let shared_from = (-offset / pace).max(0.0);
    let shared_to = ((len_b - offset) / pace).min(len_a);
    Some(Match {
        offset_s: offset,
        rate: pace,
        verdict,
        confidence,
        windows: sounded,
        agreed,
        strength,
        runner_up,
        drift_measured: measured,
        shared_from_s: shared_from,
        shared_to_s: shared_to.max(shared_from),
    })
}

/// A timecode (`hh:mm:ss:ff`, or `;ff` for drop frame) as seconds since its midnight, at the rate its frames are
/// counted. Drop-frame codes skip two numbers (four at 59.94) each minute but every tenth, so that the code keeps
/// the clock's time: the numbers skipped are taken back off before the frames are timed.
pub fn timecode_seconds(code: &str, fps_num: u32, fps_den: u32) -> Option<f64> {
    if fps_num == 0 || fps_den == 0 {
        return None;
    }
    let drop = code.contains(';');
    let parts: Vec<u64> = code
        .split([':', ';'])
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [h, m, s, f] = parts[..] else { return None };
    let fps = f64::from(fps_num) / f64::from(fps_den);
    let nominal = fps.round().max(1.0) as u64;
    if m > 59 || s > 59 || f >= nominal {
        return None;
    }
    let mut frames = ((h * 60 + m) * 60 + s) * nominal + f;
    if drop {
        let skipped = nominal / 15; // 2 at 29.97, 4 at 59.94
        let minutes = h * 60 + m;
        frames -= skipped * (minutes - minutes / 10);
    }
    Some(frames as f64 / fps)
}

/// What is known of a file besides its sound, for the checks.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// Its sound's length, in seconds.
    pub seconds: f64,
    /// The time of day its first sample was recorded at, by its timecode (a film's) or its time reference (a
    /// Broadcast Wave file's), in seconds since midnight.
    pub timecode_s: Option<f64>,
    /// When it says it was made, in seconds since 1970.
    pub created_s: Option<f64>,
}

/// One check of the series, as the review lists it: `pass` is `None` where the check couldn't be made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub pass: Option<bool>,
    pub words: String,
}

/// How a match was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Waveform,
    Timecode,
}

/// The series of checks run on two files, and what they found.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// `None`: the two couldn't be matched; `checks` says why.
    pub method: Option<Method>,
    pub offset_s: Option<f64>,
    pub rate: f64,
    pub verdict: Option<Verdict>,
    pub confidence: f64,
    /// How far the recording has slipped by the end of what the two share, in milliseconds, where a drift was
    /// measured.
    pub drift_ms: Option<f64>,
    pub checks: Vec<Check>,
    #[serde(rename = "match")]
    pub found: Option<Match>,
}

/// Timecodes within this of the sounds' match agree with it, in seconds: two frames at 24 a second.
pub const TIMECODE_AGREES: f64 = 0.09;
/// Clocks within this of the sounds' match agree with it, in seconds.
pub const CLOCK_AGREES: f64 = 120.0;

fn span_words(s: f64) -> String {
    let s = s.abs();
    if s < 1.0 {
        format!("{:.0} ms", s * 1000.0)
    } else if s < 60.0 {
        format!("{s:.1} s")
    } else if s < 3600.0 {
        format!("{} min {} s", (s / 60.0) as u64, (s % 60.0) as u64)
    } else {
        format!(
            "{} h {} min",
            (s / 3600.0) as u64,
            ((s % 3600.0) / 60.0) as u64
        )
    }
}

/// A day's seconds brought to within half a day of zero: two times of day compared.
fn of_day(s: f64) -> f64 {
    (s + 43200.0).rem_euclid(86400.0) - 43200.0
}

/// The checks, in order, on the picture's sound `a` and the recording `b` (either `None`: the file has no sound),
/// with what is known of each (docs/AUDIO-SYNC.md, §2): the sounds themselves, then the timecodes and the files'
/// clocks against what the sounds found, or in its place where they found nothing.
pub fn check(a: Option<&[i16]>, about_a: &About, b: Option<&[i16]>, about_b: &About) -> Report {
    let mut checks = Vec::new();
    let both = a.is_some_and(|s| !s.is_empty()) && b.is_some_and(|s| !s.is_empty());
    checks.push(Check {
        id: "sound",
        pass: Some(both),
        words: match (
            a.is_some_and(|s| !s.is_empty()),
            b.is_some_and(|s| !s.is_empty()),
        ) {
            (true, true) => format!(
                "Both have sound: {} of the clip's, {} of the recording's.",
                span_words(about_a.seconds),
                span_words(about_b.seconds)
            ),
            (false, true) => "The clip has no sound of its own to match.".into(),
            (true, false) => "The recording has no sound.".into(),
            (false, false) => "Neither has sound.".into(),
        },
    });
    let found = match (a, b) {
        (Some(a), Some(b)) if both => match_sounds(a, b),
        _ => None,
    };
    if both {
        checks.push(match &found {
            Some(m) => Check {
                id: "waveform",
                pass: Some(m.verdict != Verdict::Unsure),
                words: format!(
                    "The sounds match with the clip beginning {} {} the recording does: {} of {} stretches agree{}.",
                    span_words(m.offset_s),
                    if m.offset_s >= 0.0 { "after" } else { "before" },
                    m.agreed,
                    m.windows,
                    if m.runner_up > 0 && m.verdict == Verdict::Unsure {
                        ", and another place matches about as well"
                    } else {
                        ""
                    }
                ),
            },
            None => Check {
                id: "waveform",
                pass: Some(false),
                words: "No place was found where the two sounds are the same.".into(),
            },
        });
    }
    let drift_ms = found
        .as_ref()
        .filter(|m| m.drift_measured)
        .map(|m| (m.rate - 1.0) * (m.shared_to_s - m.shared_from_s) * 1000.0);
    if let Some(m) = &found {
        checks.push(match drift_ms {
            Some(ms) => Check {
                id: "drift",
                pass: Some(true),
                words: if ms.abs() < 1.0 {
                    "The two clocks keep the same time over what they share.".into()
                } else {
                    format!(
                        "The recording's clock runs {:.0} parts in a million {}: {} by the end of what they share.",
                        ((m.rate - 1.0) * 1e6).abs(),
                        if m.rate > 1.0 { "fast" } else { "slow" },
                        span_words(ms / 1000.0)
                    )
                },
            },
            None => Check {
                id: "drift",
                pass: None,
                words: "Too short a stretch in common to measure the clocks' drift (a minute is needed).".into(),
            },
        });
    }
    // The timecodes: against the sounds' answer, or as the answer where the sounds gave none.
    let by_code = match (about_a.timecode_s, about_b.timecode_s) {
        (Some(ta), Some(tb)) => Some(of_day(ta - tb)),
        _ => None,
    };
    let mut method = found.as_ref().map(|_| Method::Waveform);
    let mut offset = found.as_ref().map(|m| m.offset_s);
    let mut verdict = found.as_ref().map(|m| m.verdict);
    let mut confidence = found.as_ref().map_or(0.0, |m| m.confidence);
    checks.push(match (by_code, &found) {
        (None, _) => Check {
            id: "timecode",
            pass: None,
            words: match (about_a.timecode_s.is_some(), about_b.timecode_s.is_some()) {
                (false, false) => "Neither file has a timecode.".into(),
                (true, false) => "The recording has no timecode.".into(),
                _ => "The clip has no timecode.".into(),
            },
        },
        (Some(code), Some(m)) => {
            let apart = of_day(code - m.offset_s);
            let agrees = apart.abs() <= TIMECODE_AGREES;
            if agrees && m.verdict != Verdict::Sure {
                // Two ways that agree are surer than either.
                verdict = Some(Verdict::Sure);
                confidence = confidence.max(0.9);
            }
            Check {
                id: "timecode",
                pass: Some(agrees),
                words: if agrees {
                    format!("The timecodes agree with the sounds, to {}.", span_words(apart))
                } else {
                    format!(
                        "The timecodes are {} from where the sounds match: they weren't set to one clock.",
                        span_words(apart)
                    )
                },
            }
        }
        (Some(code), None) => {
            // Inside what the two can share, the timecodes are the answer, to be checked by ear.
            let inside = code < about_b.seconds && code + about_a.seconds > 0.0;
            if inside {
                method = Some(Method::Timecode);
                offset = Some(code);
                verdict = Some(Verdict::Likely);
                confidence = 0.5;
            }
            Check {
                id: "timecode",
                pass: Some(inside),
                words: if inside {
                    format!(
                        "By their timecodes the clip begins {} {} the recording does.",
                        span_words(code),
                        if code >= 0.0 { "after" } else { "before" }
                    )
                } else {
                    "By their timecodes the two were not recorded at the same time.".into()
                },
            }
        }
    });
    // The files' clocks: only ever a second opinion, cameras' and recorders' clocks being set by hand.
    checks.push(match (about_a.created_s, about_b.created_s, offset) {
        (Some(ca), Some(cb), Some(o)) => {
            let apart = (ca - cb) - o;
            // A clock set to another hour, or to none, is off by whole hours.
            let hours = (apart / 3600.0).round();
            let rest = apart - hours * 3600.0;
            let pass = apart.abs() <= CLOCK_AGREES;
            Check {
                id: "clock",
                pass: Some(pass),
                words: if pass {
                    format!("The files' dates agree with the match, to {}.", span_words(apart))
                } else if hours != 0.0 && rest.abs() <= CLOCK_AGREES && hours.abs() <= 14.0 {
                    format!(
                        "The files' dates agree with the match but for {:.0} h: one clock is set to another time zone.",
                        hours.abs()
                    )
                } else {
                    format!(
                        "The files' dates are {} from the match: one of the clocks isn't set.",
                        span_words(apart)
                    )
                },
            }
        }
        (Some(_), Some(_), None) => Check {
            id: "clock",
            pass: None,
            words: "The files' dates alone can't place one in the other.".into(),
        },
        _ => Check {
            id: "clock",
            pass: None,
            words: "One of the files doesn't say when it was made.".into(),
        },
    });
    Report {
        method,
        offset_s: offset,
        rate: found.as_ref().map_or(1.0, |m| m.rate),
        verdict,
        confidence,
        drift_ms,
        checks,
        found,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that look random and are the same everywhere (the phone's tests make the same ones).
    struct Rand(u64);
    impl Rand {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f64) / (1u64 << 31) as f64 * 2.0 - 1.0
        }
    }

    /// Something like speech, `seconds` long: noise through a slow, uneven envelope, with silences.
    fn scene(seed: u64, seconds: f64) -> Vec<f64> {
        let n = (seconds * f64::from(RATE)) as usize;
        let mut r = Rand(seed);
        let mut out = Vec::with_capacity(n);
        let (mut level, mut target, mut low) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..n {
            if i % 1200 == 0 {
                let v = r.next();
                target = if v < -0.3 { 0.0 } else { 0.2 + 0.8 * v.abs() };
            }
            level += (target - level) * 0.01;
            low += (r.next() - low) * 0.35;
            out.push(level * low);
        }
        out
    }

    fn pcm(v: &[f64], gain: f64) -> Vec<i16> {
        v.iter()
            .map(|x| (x * gain * 20000.0).clamp(-32767.0, 32767.0) as i16)
            .collect()
    }

    /// `scene` as another microphone hears it: an echo, its own noise, another level.
    fn other_mic(v: &[f64], seed: u64, noise: f64) -> Vec<f64> {
        let mut r = Rand(seed);
        (0..v.len())
            .map(|i| {
                let echo = if i >= 437 { 0.4 * v[i - 437] } else { 0.0 }
                    + if i >= 1291 { 0.2 * v[i - 1291] } else { 0.0 };
                0.6 * (v[i] + echo) + noise * r.next()
            })
            .collect()
    }

    /// `v` read at `rate` of its own pace, from `from` samples in, `n` samples of it: a clock that drifts.
    fn resampled(v: &[f64], from: f64, rate: f64, n: usize) -> Vec<f64> {
        (0..n)
            .map(|i| {
                let x = from + i as f64 * rate;
                let k = x.floor() as usize;
                let f = x - k as f64;
                if k + 1 < v.len() {
                    v[k] * (1.0 - f) + v[k + 1] * f
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn the_transform_and_its_inverse_give_the_signal_back() {
        let mut r = Rand(1);
        let orig: Vec<f32> = (0..1024).map(|_| r.next() as f32).collect();
        let (mut re, mut im) = (orig.clone(), vec![0.0; 1024]);
        fft(&mut re, &mut im, false);
        fft(&mut re, &mut im, true);
        for (a, b) in re.iter().zip(&orig) {
            assert!((a / 1024.0 - b).abs() < 1e-4);
        }
    }

    #[test]
    fn a_clip_is_found_inside_a_long_recording() {
        let room = scene(7, 300.0);
        let b = pcm(&other_mic(&room, 11, 0.02), 1.0);
        // The clip: 20 s from 123.456 s in, heard by the camera.
        let from = (123.456 * f64::from(RATE)) as usize;
        let a = pcm(
            &other_mic(&room[from..from + 20 * RATE as usize], 13, 0.05),
            0.5,
        );
        let m = match_sounds(&a, &b).expect("a match");
        assert!((m.offset_s - 123.456).abs() < 0.0005, "{m:?}");
        assert_eq!(m.verdict, Verdict::Sure, "{m:?}");
        assert!(!m.drift_measured && m.rate == 1.0);
        assert!(m.shared_from_s == 0.0 && (m.shared_to_s - 20.0).abs() < 1e-6);
    }

    #[test]
    fn a_recording_begun_after_the_clip_is_a_negative_offset() {
        let room = scene(21, 60.0);
        let a = pcm(&room, 1.0);
        let b = pcm(&other_mic(&room[40000..], 5, 0.02), 1.0);
        let m = match_sounds(&a, &b).expect("a match");
        assert!((m.offset_s + 5.0).abs() < 0.0005, "{m:?}");
        assert!((m.shared_from_s - 5.0).abs() < 0.001 && (m.shared_to_s - 60.0).abs() < 0.001);
    }

    #[test]
    fn a_drifting_clock_is_measured() {
        let room = scene(3, 700.0);
        let a = pcm(&room[80000..80000 + 600 * RATE as usize], 1.0);
        // The recorder's clock 80 parts in a million fast: it has more samples for the same time.
        let rate = 1.0 + 80e-6;
        let n = (690.0 * f64::from(RATE)) as usize;
        let b = pcm(
            &other_mic(&resampled(&room, 0.0, 1.0 / rate, n), 9, 0.02),
            1.0,
        );
        let m = match_sounds(&a, &b).expect("a match");
        assert!(m.drift_measured, "{m:?}");
        assert!((m.rate - rate).abs() < 5e-6, "{m:?}");
        assert!((m.offset_s - 10.0 * rate).abs() < 0.001, "{m:?}");
        assert_eq!(m.verdict, Verdict::Sure);
    }

    #[test]
    fn another_recording_is_not_matched_surely() {
        let a = pcm(&scene(100, 30.0), 1.0);
        let b = pcm(&scene(200, 120.0), 1.0);
        let m = match_sounds(&a, &b);
        assert!(
            m.as_ref().is_none_or(|m| m.verdict == Verdict::Unsure),
            "{m:?}"
        );
    }

    #[test]
    fn silence_matches_nothing() {
        let a = vec![0i16; 80000];
        let b = pcm(&scene(4, 30.0), 1.0);
        assert_eq!(match_sounds(&a, &b), None);
    }

    #[test]
    fn a_stretch_one_microphone_missed_leaves_the_match() {
        let room = scene(31, 200.0);
        let mut heard = other_mic(&room, 2, 0.02);
        for v in &mut heard[60 * 8000..90 * 8000] {
            *v = 0.0;
        }
        let b = pcm(&heard, 1.0);
        let a = pcm(&room[20 * 8000..160 * 8000], 1.0);
        let m = match_sounds(&a, &b).expect("a match");
        assert!((m.offset_s - 20.0).abs() < 0.0005, "{m:?}");
        assert!(m.agreed < m.windows || m.windows < WINDOWS, "{m:?}");
        assert_ne!(m.verdict, Verdict::Unsure);
    }

    #[test]
    fn timecodes_are_read_as_seconds() {
        assert_eq!(timecode_seconds("01:00:00:00", 24, 1), Some(3600.0));
        assert_eq!(timecode_seconds("00:00:01:12", 24, 1), Some(1.5));
        // Counted at 30, played at 29.97: an hour of numbers is 3.6 s more.
        assert!((timecode_seconds("01:00:00:00", 30000, 1001).unwrap() - 3603.6).abs() < 1e-9);
        // Drop frame keeps the clock: an hour is an hour, to a frame.
        assert!((timecode_seconds("01:00:00;00", 30000, 1001).unwrap() - 3600.0).abs() < 0.04);
        assert!((timecode_seconds("00:10:00;00", 60000, 1001).unwrap() - 600.0).abs() < 0.02);
        assert_eq!(timecode_seconds("00:00:00:30", 30, 1), None);
        assert_eq!(timecode_seconds("nonsense", 30, 1), None);
    }

    /// The contract's cases (`contract/server/sound-match.json`), which the phone's `SoundMatchTests` makes again
    /// from the same numbers and holds its own method to: a room `seconds` long from `seed`; `a` the part of it
    /// from `a_from` for `a_seconds`, as the room is; `b` the room from `b_from` for `b_seconds` as another
    /// microphone hears it (`mic`, `noise`), its clock at `b_rate`.
    fn contract_cases() -> Vec<serde_json::Value> {
        let case = |name: &str,
                    seed: u64,
                    seconds: f64,
                    a: (f64, f64),
                    b: (f64, f64, f64),
                    mic: u64,
                    noise: f64| {
            serde_json::json!({ "name": name, "seed": seed, "seconds": seconds, "a_from": a.0, "a_seconds": a.1,
                "b_from": b.0, "b_seconds": b.1, "b_rate": b.2, "mic": mic, "noise": noise })
        };
        vec![
            case(
                "a clip inside a long recording",
                7,
                300.0,
                (123.456, 20.0),
                (0.0, 300.0, 1.0),
                11,
                0.02,
            ),
            case(
                "a recording begun after the clip",
                21,
                60.0,
                (0.0, 60.0),
                (5.0, 55.0, 1.0),
                5,
                0.02,
            ),
            case(
                "a short clip",
                40,
                90.0,
                (61.25, 3.0),
                (0.0, 90.0, 1.0),
                6,
                0.01,
            ),
            case(
                "a clock 80 parts in a million fast",
                3,
                700.0,
                (10.0, 600.0),
                (0.0, 690.0, 1.00008),
                9,
                0.02,
            ),
            case(
                "a noisy camera",
                55,
                200.0,
                (30.0, 45.0),
                (0.0, 200.0, 1.0),
                8,
                0.15,
            ),
        ]
    }

    fn sounds_of(c: &serde_json::Value) -> (Vec<i16>, Vec<i16>) {
        let f = |k: &str| c[k].as_f64().unwrap();
        let rate = f64::from(RATE);
        let room = scene(c["seed"].as_u64().unwrap(), f("seconds"));
        let from = (f("a_from") * rate) as usize;
        let a = pcm(&room[from..from + (f("a_seconds") * rate) as usize], 1.0);
        let n = (f("b_seconds") * rate) as usize;
        let heard = resampled(&room, f("b_from") * rate, 1.0 / f("b_rate"), n);
        let b = pcm(
            &other_mic(&heard, c["mic"].as_u64().unwrap(), f("noise")),
            1.0,
        );
        (a, b)
    }

    /// Each case's match, and the whole report of the first with a timecode and a date on each file: what the phone
    /// must find too (offsets to half a millisecond, rates to five parts in a million, the words the same).
    /// `TONALITY_CONTRACT_WRITE=1` writes the file again.
    #[test]
    fn the_contracts_cases_match_as_written() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/server/sound-match.json");
        let mut cases = Vec::new();
        for c in contract_cases() {
            let (a, b) = sounds_of(&c);
            let m = match_sounds(&a, &b).unwrap_or_else(|| panic!("{}: no match", c["name"]));
            cases.push(serde_json::json!({ "case": c, "match": m }));
        }
        let (a, b) = sounds_of(&contract_cases()[0]);
        let report = check(
            Some(&a),
            &about(
                20.0,
                Some(36123.5),
                Some(1_797_282_272.0 + 123.0 - 5.0 * 3600.0),
            ),
            Some(&b),
            &about(300.0, Some(36000.0), Some(1_797_282_272.0)),
        );
        let made = serde_json::json!({
            "about": "Sync audio: the sounds `tonality_video::sync`'s tests make from these numbers, and what the method finds in them. The phone's SoundMatchTests makes the same sounds and must find the same.",
            "rate": RATE,
            "cases": cases,
            "report": { "of": 0, "a": { "seconds": 20.0, "timecode_s": 36123.5, "created_s": 1_797_282_272.0 + 123.0 - 5.0 * 3600.0 },
                "b": { "seconds": 300.0, "timecode_s": 36000.0, "created_s": 1_797_282_272.0 }, "is": report },
        });
        if std::env::var("TONALITY_CONTRACT_WRITE").is_ok() {
            std::fs::write(&path, serde_json::to_string_pretty(&made).unwrap() + "\n").unwrap();
        }
        let kept: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&path).expect("contract/server/sound-match.json"),
        )
        .unwrap();
        // Numbers to the contract's tolerance, the rest exactly.
        fn same(a: &serde_json::Value, b: &serde_json::Value, at: &str) {
            match (a, b) {
                (serde_json::Value::Number(x), serde_json::Value::Number(y)) => {
                    let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                    let tol = if at.ends_with("rate") {
                        5e-6
                    } else if at.ends_with("strength") || at.ends_with("confidence") {
                        f64::MAX
                    } else {
                        5e-4
                    };
                    assert!((x - y).abs() <= tol, "{at}: {x} is not {y}");
                }
                (serde_json::Value::Object(x), serde_json::Value::Object(y)) => {
                    assert_eq!(
                        x.keys().collect::<Vec<_>>(),
                        y.keys().collect::<Vec<_>>(),
                        "{at}"
                    );
                    for (k, v) in x {
                        same(v, &y[k], &format!("{at}.{k}"));
                    }
                }
                (serde_json::Value::Array(x), serde_json::Value::Array(y)) => {
                    assert_eq!(x.len(), y.len(), "{at}");
                    for (i, (v, w)) in x.iter().zip(y).enumerate() {
                        same(v, w, &format!("{at}[{i}]"));
                    }
                }
                _ => assert_eq!(a, b, "{at}"),
            }
        }
        same(&made, &kept, "sound-match");
    }

    fn about(seconds: f64, timecode_s: Option<f64>, created_s: Option<f64>) -> About {
        About {
            seconds,
            timecode_s,
            created_s,
        }
    }

    #[test]
    fn the_checks_say_what_each_found() {
        let room = scene(7, 100.0);
        let b = pcm(&other_mic(&room, 11, 0.02), 1.0);
        let a = pcm(&room[30 * 8000..50 * 8000], 1.0);
        // Timecodes of one clock, dates an hour apart (a time zone).
        let r = check(
            Some(&a),
            &about(20.0, Some(36030.0), Some(1_000_000.0 + 30.0 + 3600.0)),
            Some(&b),
            &about(100.0, Some(36000.0), Some(1_000_000.0)),
        );
        assert_eq!(r.method, Some(Method::Waveform));
        assert!((r.offset_s.unwrap() - 30.0).abs() < 0.001);
        let by = |id: &str| r.checks.iter().find(|c| c.id == id).unwrap();
        assert_eq!(by("sound").pass, Some(true));
        assert_eq!(by("waveform").pass, Some(true));
        assert_eq!(by("drift").pass, None);
        assert_eq!(by("timecode").pass, Some(true));
        assert_eq!(by("clock").pass, Some(false));
        assert!(
            by("clock").words.contains("time zone"),
            "{}",
            by("clock").words
        );
        assert_eq!(
            r.checks.iter().map(|c| c.id).collect::<Vec<_>>(),
            ["sound", "waveform", "drift", "timecode", "clock"]
        );
    }

    #[test]
    fn timecodes_place_a_clip_whose_sound_says_nothing() {
        let b = pcm(&scene(4, 60.0), 1.0);
        let a = vec![0i16; 10 * 8000];
        let r = check(
            Some(&a),
            &about(10.0, Some(120.0), None),
            Some(&b),
            &about(60.0, Some(100.0), None),
        );
        assert_eq!(
            (r.method, r.verdict),
            (Some(Method::Timecode), Some(Verdict::Likely))
        );
        assert_eq!(r.offset_s, Some(20.0));
        // Timecodes that put them apart place nothing.
        let r = check(
            Some(&a),
            &about(10.0, Some(5000.0), None),
            Some(&b),
            &about(60.0, Some(100.0), None),
        );
        assert_eq!((r.method, r.offset_s), (None, None));
        // No sound at all in the clip, and no timecodes: nothing.
        let r = check(
            None,
            &about(0.0, None, None),
            Some(&b),
            &about(60.0, None, None),
        );
        assert_eq!(r.method, None);
        assert_eq!(r.checks[0].pass, Some(false));
    }
}
