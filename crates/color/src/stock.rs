// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Film stocks as data (DESIGN.md §7, "Stocks"; docs/STOCKS.md): the stock file — what a maker's datasheet says,
//! read into numbers — its validation, and what the renderer derives from it.
//!
//! A stock file carries the sheet's own data and nothing derived from it: the spectral sensitivity sampled at
//! `SAMPLES` wavelengths, the characteristic curve as the points read off its graph, and which sheet, developer
//! and time they came from. Tonalité ships no stock: a file is imported into an install and stays there.
//!
//! A characteristic curve is density over log exposure: fog, a toe, a straight line and, for some stocks, a
//! shoulder. It is fitted here as `D = fog + G·(w·sp((E − e₀)/w) − c·v·sp((E − e₁)/v))`, `sp(u) = ln(1 + eᵘ)`: a
//! toe that becomes the straight line, then a shoulder taking `c` of its gradient away. Middle grey sits 1.2 log E
//! (Zone V four stops over Zone I) above the speed point at fog + 0.1 — where Kodak's Tri-X 400 curve puts it, its
//! speed point falling on ISO 400's 0.8 / 400 lux·s. Tonalité keeps the curve's shape, not its gradient, which is
//! the print's to set (Contrast): the curve in stops from grey, scaled to slope 1 at grey.

use serde::{Deserialize, Serialize};

use crate::spectral::SAMPLES;

/// What a stock file's `format` says.
pub const FORMAT: &str = "tonality-stock";
/// What a stock file said before Tonalité (2026-11-21): still read, so imported stocks keep working.
pub const FORMAT_BEFORE: &str = "sidecar-stock";
/// The format version this build reads. A file of another version is refused, never guessed at.
pub const FORMAT_VERSION: u32 = 1;
/// The first wavelength sampled, in nm; the others follow every `STEP_NM`.
pub const FIRST_NM: f64 = 380.0;
pub const STEP_NM: f64 = 10.0;
/// The last wavelength sampled: `FIRST_NM + (SAMPLES − 1) · STEP_NM`.
pub const LAST_NM: f64 = FIRST_NM + (SAMPLES as f64 - 1.0) * STEP_NM;
/// The largest a stock file may be, in bytes.
pub const FILE_LIMIT: usize = 256 * 1024;

/// One stock, as its file holds it (docs/STOCKS.md, field by field).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct StockFile {
    /// Always `"tonality-stock"`.
    pub format: String,
    /// `FORMAT_VERSION`.
    pub version: u32,
    /// What edits name it by (`Monochrome::film`): lowercase letters, digits and dashes.
    pub id: String,
    /// The stock's name as its maker writes it.
    pub name: String,
    pub maker: String,
    /// The datasheet every number was read from.
    pub sheet: Sheet,
    /// A black-and-white stock's data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub black_and_white: Option<BlackAndWhite>,
    /// A colour stock's data (rendered from phase 5c on; checked and kept until then).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub colour: Option<Colour>,
    /// How the sheet was read: tools, calibration, corrections made by eye.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub notes: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct Sheet {
    pub title: String,
    /// The maker's publication number, as F-4017.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub publication: Option<String>,
    /// As the sheet dates itself: `2018-11`, `2016-02`.
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct BlackAndWhite {
    pub sensitivity: Spectrum,
    pub curve: CharacteristicCurve,
    /// The sheet's ISO speed, for `tonality-dev stock check` to compare the curve's speed point with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub iso: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct Colour {
    /// The three emulsion layers, by the light each records.
    pub red: Layer,
    pub green: Layer,
    pub blue: Layer,
    /// Each dye's spectral density, as the sheet draws it.
    pub cyan: Spectrum,
    pub magenta: Spectrum,
    pub yellow: Spectrum,
    /// The sheet's ISO speed: the exposure a metered middle grey gets (ISO 2720).
    pub iso: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct Layer {
    pub sensitivity: Spectrum,
    pub curve: CharacteristicCurve,
}

/// A spectral quantity sampled from `FIRST_NM` to `LAST_NM` every `STEP_NM`, as read off a graph.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct Spectrum {
    /// Where on the sheet: page and graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub graph: Option<String>,
    pub unit: SpectrumUnit,
    /// The wavelengths the sheet's graph shows, in nm: its axis, not where its trace happens to stop.
    pub covers: [f64; 2],
    /// The graph's floor, where `unit` has one that is not zero: a log scale's bottom. Inside `covers`, a
    /// wavelength whose value is null is below it — the film sees nothing there that the sheet shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub floor: Option<f64>,
    /// `SAMPLES` values, the first at `FIRST_NM`. Null outside `covers`, and inside it below `floor`.
    pub values: Vec<Option<f64>>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub enum SpectrumUnit {
    /// Relative, in whatever scale the sheet draws: only the shape is used.
    Relative,
    /// log₁₀ of a sensitivity (Kodak's "log sensitivity"); 10^value is taken, then only the shape.
    Log10,
    /// Spectral density (a dye's), in the sheet's own scale.
    Density,
}

/// A characteristic curve: density over log exposure, as the points read off the sheet's graph.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct CharacteristicCurve {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub graph: Option<String>,
    /// The developer the curve was made in, as the sheet names it.
    pub developer: String,
    /// Its time and temperature, as the sheet gives them: `8 min, 20 °C`.
    pub development: String,
    pub exposure: ExposureUnit,
    /// (log₁₀ exposure, density), log exposure increasing.
    pub points: Vec<[f64; 2]>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub enum ExposureUnit {
    /// log₁₀ of lux·seconds: the speed point can be checked against the sheet's ISO.
    LuxSeconds,
    /// Relative log exposure, as many sheets draw it.
    Relative,
}

/// Why a stock file was refused: the quantity, and what about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub quantity: String,
    pub problem: String,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.quantity.is_empty() {
            write!(f, "{}", self.problem)
        } else {
            write!(f, "{}: {}", self.quantity, self.problem)
        }
    }
}

impl std::error::Error for Refusal {}

fn refuse<T>(quantity: &str, problem: impl Into<String>) -> Result<T, Refusal> {
    Err(Refusal {
        quantity: quantity.into(),
        problem: problem.into(),
    })
}

/// The wavelength of sample `i`.
pub fn nm(i: usize) -> f64 {
    FIRST_NM + i as f64 * STEP_NM
}

/// What an id may be: what an edit stores, a file name on the server, a path segment of a URL.
pub fn valid_id(id: &str) -> bool {
    (1..=48).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !id.starts_with('-')
}

/// One stop in log₁₀ exposure.
const STOP: f64 = std::f64::consts::LOG10_2;

/// Middle grey above the speed point (fog + 0.1), in log exposure: Zone V four stops over Zone I.
pub const GREY_ABOVE_SPEED_POINT: f64 = 1.2;

/// The worst a fit may miss one of its curve's points by, in density, before the file is refused: past it the
/// points are not a toe, a straight line and a shoulder, or were read wrongly.
pub const FIT_TOLERANCE: f64 = 0.05;

impl Spectrum {
    /// The values the model reads: null — below the floor, or past a graph's end where its trace had reached
    /// zero — is none, everything else as written. Only after `check`, which refuses a null the sheet doesn't
    /// account for.
    pub(crate) fn linear(&self) -> [f64; SAMPLES] {
        std::array::from_fn(|i| match (self.unit, self.values[i]) {
            (_, None) => 0.0,
            (SpectrumUnit::Log10, Some(v)) => 10f64.powf(v),
            (_, Some(v)) => v,
        })
    }

    /// The shape, largest 1: what black and white's table takes.
    pub fn normalised(&self) -> [f64; SAMPLES] {
        let s = self.linear();
        let max = s.iter().cloned().fold(0.0, f64::max);
        s.map(|v| v / max)
    }

    /// Whether the sheet shows the film seeing nothing at sample `i`: 0 on a linear scale, below the floor on a
    /// log one.
    fn is_nothing(&self, i: usize) -> bool {
        match (self.unit, self.values[i]) {
            (SpectrumUnit::Log10, v) => v.is_none() && self.floor.is_some(),
            (_, v) => v == Some(0.0),
        }
    }

    fn check(&self, quantity: &str) -> Result<(), Refusal> {
        if self.values.len() != SAMPLES {
            return refuse(
                quantity,
                format!(
                    "{} values; the format samples {SAMPLES}, {FIRST_NM}–{LAST_NM} nm every {STEP_NM} nm",
                    self.values.len()
                ),
            );
        }
        let [from, to] = self.covers;
        if !(from.is_finite() && to.is_finite() && from < to) {
            return refuse(quantity, "covers must be two wavelengths, the first lower");
        }
        // The model weighs every wavelength from FIRST_NM to LAST_NM. A sheet that shows less is not completed —
        // except by nothing: where the trace has reached zero inside the graph, it is zero past the graph's end.
        let inside = |i: usize| (from..=to).contains(&nm(i));
        let Some(first) = (0..SAMPLES).find(|&i| inside(i)) else {
            return refuse(
                quantity,
                format!("the sheet covers {from}–{to} nm, none of what the model samples"),
            );
        };
        let last = (0..SAMPLES).rfind(|&i| inside(i)).unwrap_or(first);
        for (edge, short) in [(first, from > FIRST_NM), (last, to < LAST_NM)] {
            if short && !self.is_nothing(edge) {
                return refuse(
                    quantity,
                    format!(
                        "the sheet covers {from}–{to} nm; the model needs {FIRST_NM}–{LAST_NM} nm, and the trace has \
                         not reached zero by {} nm: a spectrum is never extended past what its sheet shows",
                        nm(edge)
                    ),
                );
            }
        }
        if let Some(i) = (0..SAMPLES).find(|&i| !inside(i) && self.values[i].is_some()) {
            return refuse(
                quantity,
                format!(
                    "a value at {} nm, outside the {from}–{to} nm the sheet covers",
                    nm(i)
                ),
            );
        }
        for (i, v) in self.values.iter().enumerate().filter(|(i, _)| inside(*i)) {
            match v {
                Some(v) if !v.is_finite() => {
                    return refuse(
                        quantity,
                        format!("the value at {} nm is not a number", nm(i)),
                    );
                }
                Some(v) if *v < 0.0 && self.unit != SpectrumUnit::Log10 => {
                    return refuse(quantity, format!("the value at {} nm is negative", nm(i)));
                }
                Some(v) if self.floor.is_some_and(|f| *v < f) => {
                    return refuse(
                        quantity,
                        format!("the value at {} nm is below the graph's floor", nm(i)),
                    );
                }
                None if self.unit == SpectrumUnit::Log10 && self.floor.is_none() => {
                    return refuse(
                        quantity,
                        format!(
                            "no value at {} nm, and no floor to say the film sees nothing there",
                            nm(i)
                        ),
                    );
                }
                None if self.unit != SpectrumUnit::Log10 => {
                    return refuse(
                        quantity,
                        format!(
                            "no value at {} nm: on a linear scale the film's nothing is 0, written as 0",
                            nm(i)
                        ),
                    );
                }
                _ => {}
            }
        }
        if !self.linear().iter().any(|&v| v > 0.0) {
            return refuse(quantity, "nothing above zero");
        }
        Ok(())
    }
}

/// A curve fitted to a sheet's points: `D = fog + G·(w·sp((E − e₀)/w) − c·v·sp((E − e₁)/v))`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fit {
    pub fog: f64,
    pub gradient: f64,
    pub e0: f64,
    pub w: f64,
    pub e1: f64,
    pub v: f64,
    pub c: f64,
}

fn sp(u: f64) -> f64 {
    if u > 0.0 {
        u + (-u).exp().ln_1p()
    } else {
        u.exp().ln_1p()
    }
}

fn sigmoid(u: f64) -> f64 {
    1.0 / (1.0 + (-u).exp())
}

/// Nelder–Mead on `f` from `x0`, the simplex's other corners `steps` away along each axis.
fn nelder_mead<const N: usize>(
    f: impl Fn(&[f64; N]) -> f64,
    x0: [f64; N],
    steps: [f64; N],
    iterations: usize,
) -> ([f64; N], f64) {
    let mut pts: Vec<[f64; N]> = std::iter::once(x0)
        .chain((0..N).map(|i| {
            let mut p = x0;
            p[i] += steps[i];
            p
        }))
        .collect();
    let mut vals: Vec<f64> = pts.iter().map(&f).collect();
    for _ in 0..iterations {
        let mut order: Vec<usize> = (0..=N).collect();
        order.sort_by(|&a, &b| vals[a].total_cmp(&vals[b]));
        pts = order.iter().map(|&i| pts[i]).collect();
        vals = order.iter().map(|&i| vals[i]).collect();
        let centroid: [f64; N] =
            std::array::from_fn(|j| pts[..N].iter().map(|p| p[j]).sum::<f64>() / N as f64);
        let worst = pts[N];
        let towards = |t: f64| -> [f64; N] {
            std::array::from_fn(|j| centroid[j] + t * (centroid[j] - worst[j]))
        };
        let refl = towards(1.0);
        let fr = f(&refl);
        if fr < vals[0] {
            let exp = towards(2.0);
            let fe = f(&exp);
            (pts[N], vals[N]) = if fe < fr { (exp, fe) } else { (refl, fr) };
        } else if fr < vals[N - 1] {
            (pts[N], vals[N]) = (refl, fr);
        } else {
            let con = towards(-0.5);
            let fc = f(&con);
            if fc < vals[N] {
                (pts[N], vals[N]) = (con, fc);
            } else {
                let best = pts[0];
                for k in 1..=N {
                    pts[k] = std::array::from_fn(|j| best[j] + 0.5 * (pts[k][j] - best[j]));
                    vals[k] = f(&pts[k]);
                }
            }
        }
    }
    let i = (0..=N)
        .min_by(|&a, &b| vals[a].total_cmp(&vals[b]))
        .unwrap_or(0);
    (pts[i], vals[i])
}

impl Fit {
    pub fn density(&self, e: f64) -> f64 {
        self.fog
            + self.gradient
                * (self.w * sp((e - self.e0) / self.w)
                    - self.c * self.v * sp((e - self.e1) / self.v))
    }

    /// The fit of a sheet's points, by Nelder–Mead on the squared density error from nine starts (the shoulder
    /// none, some or much, near the end of the data or past it). The same steps as the full build's
    /// `crates/color/film-data/sheets/fit.py`, so a curve fits as it did there.
    pub fn of(points: &[[f64; 2]]) -> Fit {
        let err = |p: &[f64; 7]| {
            let [fog, g, e0, w, e1, v, c] = *p;
            if w < 0.05 || v < 0.05 || !(0.0..=1.0).contains(&c) || g <= 0.0 {
                return 1e9;
            }
            let fit = Fit {
                fog,
                gradient: g,
                e0,
                w,
                e1,
                v,
                c,
            };
            points
                .iter()
                .map(|&[e, d]| (fit.density(e) - d).powi(2))
                .sum::<f64>()
        };
        let (first, last) = (points[0][0], points[points.len() - 1][0]);
        let low = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
        let mut best: Option<([f64; 7], f64)> = None;
        for c0 in [0.0, 0.3, 0.6] {
            for e1 in [last - 0.8, last - 0.3, last + 0.3] {
                let x0 = [low, 0.6, first + 0.3 * (last - first), 0.25, e1, 0.3, c0];
                let (p, v) = nelder_mead(err, x0, [0.02, 0.1, 0.2, 0.1, 0.3, 0.1, 0.2], 6000);
                if best.is_none_or(|(_, b)| v < b) {
                    best = Some((p, v));
                }
            }
        }
        let [fog, gradient, e0, w, e1, v, c] = best.expect("nine starts").0;
        Fit {
            fog,
            gradient,
            e0,
            w,
            e1,
            v,
            c,
        }
    }

    /// The worst miss over `points`, in density, and where.
    pub fn worst(&self, points: &[[f64; 2]]) -> (f64, f64) {
        points
            .iter()
            .map(|&[e, d]| ((self.density(e) - d).abs(), e))
            .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
    }

    pub fn rms(&self, points: &[[f64; 2]]) -> f64 {
        (points
            .iter()
            .map(|&[e, d]| (self.density(e) - d).powi(2))
            .sum::<f64>()
            / points.len() as f64)
            .sqrt()
    }

    /// The log exposure where density is fog + 0.1.
    pub fn speed_point(&self) -> f64 {
        let (mut lo, mut hi) = (self.e0 - 5.0, self.e1 + 5.0);
        for _ in 0..100 {
            let mid = (lo + hi) / 2.0;
            if self.density(mid) < self.fog + 0.1 {
                lo = mid
            } else {
                hi = mid
            }
        }
        lo
    }

    /// Middle grey's log exposure.
    pub fn grey(&self) -> f64 {
        self.speed_point() + GREY_ABOVE_SPEED_POINT
    }

    pub fn curve(&self) -> Curve {
        let grey = self.grey();
        Curve {
            toe_at: (self.e0 - grey) / STOP,
            toe_width: self.w / STOP,
            shoulder_at: (self.e1 - grey) / STOP,
            shoulder_width: self.v / STOP,
            shoulder: self.c,
        }
    }
}

/// A stock's curve in stops from middle grey: its toe, and its shoulder taking `shoulder` of the gradient away.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct Curve {
    pub toe_at: f64,
    pub toe_width: f64,
    pub shoulder_at: f64,
    pub shoulder_width: f64,
    pub shoulder: f64,
}

impl Curve {
    /// The curve's shape in stops: the toe's softplus less the shoulder's.
    fn f(&self, x: f64) -> f64 {
        self.toe_width * sp((x - self.toe_at) / self.toe_width)
            - self.shoulder * self.shoulder_width * sp((x - self.shoulder_at) / self.shoulder_width)
    }

    fn slope(&self, x: f64) -> f64 {
        sigmoid((x - self.toe_at) / self.toe_width)
            - self.shoulder * sigmoid((x - self.shoulder_at) / self.shoulder_width)
    }

    /// The stops from middle grey a print gives exposure `x` (stops from grey): through grey with slope 1, bent
    /// into fog below the toe and over above the shoulder. `develop/stock.wgsl` is the same.
    pub fn print_stops(&self, x: f64) -> f64 {
        (self.f(x) - self.f(0.0)) / self.slope(0.0)
    }

    /// Where the deepest shadows end up, in stops from grey: the fog they flatten into.
    pub fn floor(&self) -> f64 {
        -self.f(0.0) / self.slope(0.0)
    }
}

/// What the renderer takes from a black-and-white stock: derived from its file, never stored in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, export_to = "stock/"))]
pub struct StockModel {
    pub id: String,
    pub name: String,
    /// The spectral sensitivity's shape, largest 1, at `SAMPLES` wavelengths from `FIRST_NM`.
    pub sensitivity: Vec<f64>,
    pub curve: Curve,
}

impl StockModel {
    pub fn sensitivity(&self) -> Option<[f64; SAMPLES]> {
        self.sensitivity.as_slice().try_into().ok()
    }
}

/// How far a traced curve may wander, in density, and still be flat or falling: a tracing's noise.
const TRACE_NOISE: f64 = 0.02;
/// The stretch of log H at each end over which a colour layer's curve must be flat.
const FLAT_END: f64 = 0.2;

/// A colour layer's curve as the slide model reads it (`crate::slide`): Status A density over log H in lux·s,
/// falling with exposure (reversal), and flat at both ends — the sheet showing its D-max and its D-min — since
/// the model holds the curve past them.
fn check_colour_curve(quantity: &str, c: &CharacteristicCurve) -> Result<(), Refusal> {
    let p = &c.points;
    if p.len() < 8 {
        return refuse(
            quantity,
            format!("{} points; at least 8 are needed", p.len()),
        );
    }
    if p.iter().flatten().any(|v| !v.is_finite()) {
        return refuse(quantity, "a point is not a number");
    }
    if p.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return refuse(quantity, "log exposure must increase from point to point");
    }
    if c.exposure != ExposureUnit::LuxSeconds {
        return refuse(
            quantity,
            "its exposure is relative; a colour stock's layers are placed by their curves' lux·seconds",
        );
    }
    let (first, last) = (p[0], p[p.len() - 1]);
    if first[1] <= last[1] {
        return refuse(
            quantity,
            "density rises with exposure: a colour negative, and Tonalité renders reversal stocks only",
        );
    }
    if let Some(w) = p.windows(2).find(|w| w[1][1] > w[0][1] + TRACE_NOISE) {
        return refuse(
            quantity,
            format!(
                "density rises again at log H {}: not a reversal curve",
                w[1][0]
            ),
        );
    }
    for (end, name, flat) in [
        (
            first,
            "D-max",
            p.iter()
                .take_while(|q| q[0] <= first[0] + FLAT_END)
                .collect::<Vec<_>>(),
        ),
        (
            last,
            "D-min",
            p.iter().skip_while(|q| q[0] < last[0] - FLAT_END).collect(),
        ),
    ] {
        if flat.len() < 2 || flat.iter().any(|q| (q[1] - end[1]).abs() > TRACE_NOISE) {
            return refuse(
                quantity,
                format!(
                    "the curve is not flat over its last {FLAT_END} log H at log H {}: the sheet does not show its \
                     {name}, and the model needs it to",
                    end[0]
                ),
            );
        }
    }
    Ok(())
}

/// A characteristic curve's points, checked and fitted, with what the model needs of their range.
fn check_curve(quantity: &str, c: &CharacteristicCurve) -> Result<Fit, Refusal> {
    let p = &c.points;
    if p.len() < 8 {
        return refuse(
            quantity,
            format!(
                "{} points; at least 8 are needed to fit a toe, a straight line and a shoulder",
                p.len()
            ),
        );
    }
    if p.iter().flatten().any(|v| !v.is_finite()) {
        return refuse(quantity, "a point is not a number");
    }
    if let Some(w) = p.windows(2).find(|w| w[1][0] <= w[0][0]) {
        return refuse(
            quantity,
            format!(
                "log exposure must increase: {} comes after {}",
                w[1][0], w[0][0]
            ),
        );
    }
    if let Some(q) = p.iter().find(|q| q[1] < 0.0) {
        return refuse(quantity, format!("a negative density at log E {}", q[0]));
    }
    let fit = Fit::of(p);
    let (worst, at) = fit.worst(p);
    if worst > FIT_TOLERANCE {
        return refuse(
            quantity,
            format!(
                "the points are not a toe, a straight line and a shoulder: the fit misses log E {at:.2} by {worst:.3} \
                 density (at most {FIT_TOLERANCE})"
            ),
        );
    }
    let (first, last) = (p[0][0], p[p.len() - 1][0]);
    let speed = fit.speed_point();
    // The toe down to fog: where the speed point (and so grey) is read.
    if first > speed - 0.1 {
        return refuse(
            quantity,
            format!(
                "it starts at log E {first:.2}, but its speed point (fog + 0.1) is at {speed:.2}: the sheet must \
                 show the toe down to fog, from at least {:.2}",
                speed - 0.1
            ),
        );
    }
    // Up to the print's white at the default tone: past it the fit would be the only thing the render stood on.
    let white = fit.grey() + crate::params::DEFAULT_WHITE_EV * STOP;
    if last < white {
        return refuse(
            quantity,
            format!(
                "it ends at log E {last:.2}; the model needs it to {white:.2}, white at {} stops over middle grey",
                crate::params::DEFAULT_WHITE_EV
            ),
        );
    }
    Ok(fit)
}

impl StockFile {
    /// Read a file: JSON, then `check`.
    pub fn parse(bytes: &[u8]) -> Result<StockFile, Refusal> {
        if bytes.len() > FILE_LIMIT {
            return refuse(
                "",
                format!("larger than {} KB: not a stock file", FILE_LIMIT / 1024),
            );
        }
        // The format and version first, so a file from a later Tonalité says so rather than failing on a field.
        let head: serde_json::Value =
            serde_json::from_slice(bytes).or_else(|e| refuse("", format!("not JSON: {e}")))?;
        if !matches!(
            head.get("format").and_then(|v| v.as_str()),
            Some(FORMAT) | Some(FORMAT_BEFORE)
        ) {
            return refuse(
                "format",
                format!("not a stock file (format must be \"{FORMAT}\")"),
            );
        }
        match head.get("version").and_then(|v| v.as_u64()) {
            Some(v) if v == FORMAT_VERSION as u64 => {}
            Some(v) => {
                return refuse(
                    "version",
                    format!("format version {v}; this Tonalité reads version {FORMAT_VERSION}"),
                );
            }
            None => return refuse("version", "missing"),
        }
        let file: StockFile =
            serde_json::from_value(head).or_else(|e| refuse("", e.to_string()))?;
        file.check()?;
        Ok(file)
    }

    /// Everything the model needs is there and covers what it must (docs/STOCKS.md, "What is refused").
    pub fn check(&self) -> Result<(), Refusal> {
        if !valid_id(&self.id) {
            return refuse(
                "id",
                "lowercase letters, digits and dashes, at most 48, not starting with a dash",
            );
        }
        if self.name.trim().is_empty() {
            return refuse("name", "empty");
        }
        if self.maker.trim().is_empty() {
            return refuse("maker", "empty");
        }
        if self.sheet.title.trim().is_empty() || self.sheet.date.trim().is_empty() {
            return refuse(
                "sheet",
                "a title and a date are needed: every number is read from a sheet",
            );
        }
        match (&self.black_and_white, &self.colour) {
            (None, None) => refuse("", "neither blackAndWhite nor colour data"),
            (Some(_), Some(_)) => refuse(
                "",
                "both blackAndWhite and colour data: one stock is one or the other",
            ),
            (Some(bw), None) => {
                bw.sensitivity.check("spectral sensitivity")?;
                check_curve("characteristic curve", &bw.curve)?;
                if bw.iso.is_some_and(|i| !(i.is_finite() && i > 0.0)) {
                    return refuse("iso", "must be a positive number");
                }
                Ok(())
            }
            (None, Some(c)) => {
                for (name, l) in [("red", &c.red), ("green", &c.green), ("blue", &c.blue)] {
                    l.sensitivity
                        .check(&format!("{name} layer's spectral sensitivity"))?;
                    check_colour_curve(&format!("{name} layer's characteristic curve"), &l.curve)?;
                }
                for (name, d) in [
                    ("cyan", &c.cyan),
                    ("magenta", &c.magenta),
                    ("yellow", &c.yellow),
                ] {
                    d.check(&format!("{name} dye's spectral density"))?;
                }
                if !(c.iso.is_finite() && c.iso > 0.0) {
                    return refuse("iso", "must be a positive number");
                }
                Ok(())
            }
        }
    }

    /// The fit of a black-and-white stock's curve; `None` for a colour stock.
    pub fn fit(&self) -> Option<Fit> {
        self.black_and_white
            .as_ref()
            .map(|bw| Fit::of(&bw.curve.points))
    }

    /// What the renderer takes from a black-and-white stock. `None` for a colour stock.
    pub fn model(&self) -> Option<StockModel> {
        let bw = self.black_and_white.as_ref()?;
        Some(StockModel {
            id: self.id.clone(),
            name: self.name.clone(),
            sensitivity: bw.sensitivity.normalised().to_vec(),
            curve: Fit::of(&bw.curve.points).curve(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The synthetic stock the tests and the parity case use: made for the purpose, named so nobody takes it for
    /// a product.
    pub const SYNTHETIC: &str = include_str!("../testdata/synthetic-stock.json");

    /// What the synthetic stock's curve was made from (`testdata/synthetic-stock.json`'s notes).
    const MADE_FROM: Fit = Fit {
        fog: 0.2,
        gradient: 0.65,
        e0: -2.5,
        w: 0.3,
        e1: 0.2,
        v: 0.2,
        c: 0.3,
    };

    #[test]
    fn the_synthetic_stock_reads_and_fits_back_what_it_was_made_from() {
        let f = StockFile::parse(SYNTHETIC.as_bytes()).unwrap();
        let points = &f.black_and_white.as_ref().unwrap().curve.points;
        let fit = f.fit().unwrap();
        assert!(fit.rms(points) < 0.002, "rms {}", fit.rms(points));
        for e in [-3.5, -2.5, -1.5, 0.0, 0.8] {
            assert!(
                (fit.density(e) - MADE_FROM.density(e)).abs() < 0.005,
                "at {e}: {} against {}",
                fit.density(e),
                MADE_FROM.density(e)
            );
        }
        assert!((fit.speed_point() - MADE_FROM.speed_point()).abs() < 0.01);
        let m = f.model().unwrap();
        assert_eq!(m.sensitivity.len(), SAMPLES);
        assert_eq!(m.sensitivity.iter().cloned().fold(0.0, f64::max), 1.0);
    }

    /// Every stock's print keeps grey and its slope there, and flattens into fog below its toe.
    #[test]
    fn a_curve_keeps_grey_and_bends_at_its_ends() {
        let c = MADE_FROM.curve();
        assert!(c.print_stops(0.0).abs() < 1e-12);
        let slope = (c.print_stops(0.01) - c.print_stops(-0.01)) / 0.02;
        assert!((slope - 1.0).abs() < 1e-3, "slope {slope}");
        assert!(c.floor() < -2.5, "floor {}", c.floor());
        let top = (c.print_stops(6.01) - c.print_stops(5.99)) / 0.02;
        assert!(top < 0.9, "the shoulder: slope {top} six stops over grey");
    }

    fn with(edit: impl FnOnce(&mut serde_json::Value)) -> Result<StockFile, Refusal> {
        let mut v: serde_json::Value = serde_json::from_str(SYNTHETIC).unwrap();
        edit(&mut v);
        StockFile::parse(&serde_json::to_vec(&v).unwrap())
    }

    /// What doesn't cover what the model needs is refused, saying which quantity and which range — never
    /// completed by holding the last value.
    #[test]
    fn what_the_sheet_does_not_cover_is_refused() {
        let e = with(|v| v["version"] = 2.into()).unwrap_err();
        assert_eq!(e.quantity, "version");
        assert!(e.problem.contains("reads version 1"), "{e}");
        let e = with(|v| v["format"] = "lut".into()).unwrap_err();
        assert_eq!(e.quantity, "format");

        let e =
            with(|v| v["blackAndWhite"]["sensitivity"]["covers"] = serde_json::json!([400, 700]))
                .unwrap_err();
        assert_eq!(e.quantity, "spectral sensitivity");
        assert!(
            e.problem.contains("400–700 nm")
                && e.problem.contains("380–730 nm")
                && e.problem.contains("not reached zero by 400 nm"),
            "{e}"
        );

        let e = with(|v| v["blackAndWhite"]["sensitivity"]["values"][3] = serde_json::Value::Null)
            .unwrap_err();
        assert!(e.problem.contains("410 nm"), "{e}");

        // The toe cut off: the speed point can't be read.
        let e = with(|v| {
            let pts = v["blackAndWhite"]["curve"]["points"]
                .as_array_mut()
                .unwrap();
            pts.retain(|p| p[0].as_f64().unwrap() > -2.0);
        })
        .unwrap_err();
        assert_eq!(e.quantity, "characteristic curve");
        assert!(e.problem.contains("toe down to fog"), "{e}");

        // The top cut off: white is past the data.
        let e = with(|v| {
            let pts = v["blackAndWhite"]["curve"]["points"]
                .as_array_mut()
                .unwrap();
            pts.retain(|p| p[0].as_f64().unwrap() < -1.0);
        })
        .unwrap_err();
        assert!(e.problem.contains("the model needs it to"), "{e}");

        let e = with(|v| v["id"] = "HP5 Plus".into()).unwrap_err();
        assert_eq!(e.quantity, "id");
        let e = with(|v| v["unknownField"] = 1.into()).unwrap_err();
        assert!(e.problem.contains("unknown field"), "{e}");
    }

    /// A colour stock is a reversal one, its layers' curves in lux·seconds and flat at both ends.
    #[test]
    fn a_colour_stock_is_checked_as_the_slide_model_reads_it() {
        const COLOUR: &str = include_str!("../testdata/synthetic-colour-stock.json");
        let f = StockFile::parse(COLOUR.as_bytes()).unwrap();
        assert!(f.model().is_none() && crate::slide::Slide::from_stock(&f).is_some());
        let with = |edit: &dyn Fn(&mut serde_json::Value)| {
            let mut v: serde_json::Value = serde_json::from_str(COLOUR).unwrap();
            edit(&mut v);
            StockFile::parse(&serde_json::to_vec(&v).unwrap()).unwrap_err()
        };
        let e = with(&|v| v["colour"]["red"]["curve"]["exposure"] = "relative".into());
        assert!(
            e.quantity.starts_with("red layer") && e.problem.contains("lux·seconds"),
            "{e}"
        );
        let e = with(&|v| {
            v["colour"]["green"]["curve"]["points"]
                .as_array_mut()
                .unwrap()
                .reverse()
        });
        assert!(e.problem.contains("must increase"), "{e}");
        let e = with(&|v| {
            for p in v["colour"]["green"]["curve"]["points"]
                .as_array_mut()
                .unwrap()
            {
                p[1] = (3.5 - p[1].as_f64().unwrap()).into();
            }
        });
        assert!(e.problem.contains("colour negative"), "{e}");
        // The shoulder cut off: D-min is not shown.
        let e = with(&|v| {
            let pts = v["colour"]["blue"]["curve"]["points"]
                .as_array_mut()
                .unwrap();
            pts.retain(|p| p[0].as_f64().unwrap() < -1.0);
        });
        assert!(
            e.quantity.starts_with("blue layer") && e.problem.contains("D-min"),
            "{e}"
        );
        let e = with(&|v| v["colour"]["iso"] = 0.into());
        assert_eq!(e.quantity, "iso");
    }

    /// Zero stays zero: a graph that ends short of what the model samples is read as nothing past its end, where
    /// its trace had already reached nothing inside it — and is refused where it had not, or where the file
    /// carries a value from past the graph.
    #[test]
    fn a_trace_at_zero_at_its_graphs_end_is_zero_past_it() {
        let shape = |i: usize| 1.0 - (i as f64 - 17.0).abs() / 20.0;
        let linear = Spectrum {
            graph: None,
            unit: SpectrumUnit::Relative,
            covers: [400.0, 700.0],
            floor: None,
            values: (0..SAMPLES)
                .map(|i| match nm(i) {
                    n if !(400.0..=700.0).contains(&n) => None,
                    _ => Some(shape(i)),
                })
                .collect(),
        };
        // 400 nm and 700 nm are inside the graph and not zero there.
        assert!(linear.check("x").is_err());
        let mut reached = linear.clone();
        reached.values[2] = Some(0.0);
        reached.values[32] = Some(0.0);
        reached.check("x").unwrap();
        let n = reached.normalised();
        assert_eq!((n[0], n[1], n[2], n[17], n[35]), (0.0, 0.0, 0.0, 1.0, 0.0));
        // One end at zero doesn't excuse the other.
        let mut one_end = reached.clone();
        one_end.values[32] = Some(0.2);
        let e = one_end.check("x").unwrap_err();
        assert!(e.problem.contains("not reached zero by 700 nm"), "{e}");
        // Nothing is carried from past the graph.
        let mut past = reached.clone();
        past.values[34] = Some(0.0);
        let e = past.check("x").unwrap_err();
        assert!(e.problem.contains("720 nm, outside"), "{e}");

        // On a log scale, nothing is below the floor.
        let log = Spectrum {
            graph: None,
            unit: SpectrumUnit::Log10,
            covers: [350.0, 698.0],
            floor: Some(0.0),
            values: (0..SAMPLES)
                .map(|i| (i < 30).then_some(2.0 - i as f64 * 0.05))
                .collect(),
        };
        log.check("x").unwrap();
        assert_eq!(log.normalised()[33], 0.0);
        let mut not_yet = log.clone();
        not_yet.values[31] = Some(0.1);
        assert!(not_yet.check("x").is_err());
    }

    /// A log scale's floor: below it the sheet shows the film seeing nothing, which is read as none.
    #[test]
    fn a_log_spectrum_below_its_floor_is_none() {
        let s = Spectrum {
            graph: None,
            unit: SpectrumUnit::Log10,
            covers: [250.0, 750.0],
            floor: Some(0.0),
            values: (0..SAMPLES)
                .map(|i| (i < 30).then_some(2.0 - i as f64 * 0.05))
                .collect(),
        };
        s.check("x").unwrap();
        let n = s.normalised();
        assert_eq!(n[0], 1.0);
        assert_eq!(n[31], 0.0);
        let mut no_floor = s.clone();
        no_floor.floor = None;
        assert!(no_floor.check("x").is_err());
    }
}
