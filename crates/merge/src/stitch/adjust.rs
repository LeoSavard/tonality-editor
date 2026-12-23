// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Every frame's rotation, each lens's focal length and distortion, fitted together to the things the frames both
//! see: Tonalité for iPhone's `Adjust.swift` (Packages/TonaliteKit/Sources/Stitch), written again. A bundle
//! adjustment as Brown and Lowe's, over matches found near where `align` left the frames (`matches`), each match
//! counting less the farther off it is (Huber's loss), by Levenberg and Marquardt's method. The phone's motion
//! holds what the pictures say nothing about; where a turn alone leaves the frames far apart and the motion says
//! how they were turned, the camera's own move between them is fitted too, against one smooth surface through what
//! it saw (`lens::Surface`). What is left after it goes to each frame's warp.
//!
//! The sums that make the normal equations are added in the phone's order, one match after the other: the
//! derivatives are worked out on every core, the adding is not.

use super::frame::Frame;
use super::lens::{Distortion, Stand, Surface, Warp};
use super::matches::{self, Match};
use super::rotation::{Intrinsics, Rotation, V3};
use super::steady;
use rayon::prelude::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Options {
    /// Fit each lens's focal length and distortion: a lens three frames or more were taken with.
    pub lens: bool,
    /// Fit what is left to each frame's warp.
    pub warp: bool,
    /// How far a focal length may be from what its frame says, as a share (one standard deviation).
    pub focal_sigma: f64,
    /// How far a frame may turn from where it came in looking, radians.
    pub rotation_sigma: f64,
    /// How far two frames taken one after the other may turn against what the motion said between them, radians.
    pub relative_sigma: f64,
    /// How far off a match counts less and less from: in pixels for a match known to a pixel.
    pub huber: f64,
    /// The least correlation a match needs.
    pub least: f32,
    /// Find where the camera stood for each frame, when a turn alone leaves the frames apart and the phone's
    /// motion says how they were turned.
    pub stand: bool,
    /// How far the camera may have stood from where it stood for the middle frame, as a share of the distance to
    /// what it saw; and how far between two frames taken one after the other.
    pub stand_sigma: f64,
    pub step_sigma: f64,
    /// The matches' median weighed distance above which the camera's move is tried; and the share of it the move
    /// must bring the matches it was not fitted to within, to be kept.
    pub stand_above: f64,
    pub stand_gain: f64,
    /// The least a frame's own matches must say for the camera's move to be tried at all.
    pub stand_says: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            lens: true,
            warp: true,
            focal_sigma: 0.02,
            rotation_sigma: 1.0 * std::f64::consts::PI / 180.0,
            relative_sigma: 0.3 * std::f64::consts::PI / 180.0,
            huber: 2.0,
            least: 0.8,
            stand: true,
            stand_sigma: 0.5,
            step_sigma: 0.15,
            stand_above: 1.0,
            stand_gain: 0.7,
            stand_says: 60,
        }
    }
}

/// What a lens was found to be: its focal length against what the frames said, and its distortion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub focal: f64,
    pub k1: f64,
    pub k2: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub pairs: usize,
    pub matches: usize,
    /// Matches kept: the others were too far off (things that moved, or matched wrongly).
    pub used: usize,
    /// How far matched things are from where the frames put them, pixels (the median): as the frames came in,
    /// adjusted, and with their warps.
    pub before: f64,
    pub after: f64,
    pub remaining: f64,
    pub lenses: BTreeMap<String, Lens>,
    /// Degrees each frame was turned.
    pub turned: Vec<f64>,
    /// Each frame's largest warp, pixels.
    pub warped: Vec<f64>,
    /// When the frames are placed by where the camera stood as well as how it was turned: the surface fitted to
    /// what it saw, and the farthest it stood from where it stood for the middle frame.
    pub surface: Option<Surface>,
    pub stood: f64,
    /// When the camera's move was tried: how far the matches it was not fitted to were, with a turn alone and
    /// with the move.
    pub tried: Option<(f64, f64)>,
}

impl Report {
    pub fn notes(&self) -> String {
        if self.used == 0 {
            return format!(
                "not adjusted: {} matches in {} pairs",
                self.matches, self.pairs
            );
        }
        let mut s = format!(
            "adjusted on {} of {} matches in {} pairs: {:.2} px apart, then {:.2}",
            self.used, self.matches, self.pairs, self.before, self.after
        );
        for (name, l) in &self.lenses {
            s += &format!(
                "; {name} focal × {:.4}, distortion {:.4}, {:.4}",
                l.focal, l.k1, l.k2
            );
        }
        if self.surface.is_some() {
            s += &format!(
                "; a turn alone left the frames apart: each is placed by where the camera stood too, before one surface fitted to the matches (up to {:.3} of its distance)",
                self.stood
            );
        }
        if let Some((turn, moved)) = self.tried {
            s += &format!(
                "{} (the matches kept aside: {turn:.2} with a turn alone, {moved:.2} with where the camera stood{})",
                if self.surface.is_none() {
                    "; where the camera stood was tried"
                } else {
                    ""
                },
                if self.surface.is_none() {
                    ", and not kept"
                } else {
                    ""
                }
            );
        }
        let most = self.warped.iter().copied().fold(0.0, f64::max);
        if most > 0.0 {
            s += &format!(
                "; warped by up to {most:.1} px, {:.2} px left",
                self.remaining
            );
        }
        s
    }
}

/// A frame's camera: its focal length, its middle, its lens.
#[derive(Clone, Copy)]
struct Optics {
    focal: f64,
    cx: f64,
    cy: f64,
    lens: Distortion,
}

/// Where `b` sees what `a` has at `p`: as `Frame::direction` then `Frame::project`, without the warps. With a
/// `surface`, the cameras stood at `ca` and `cb`: a's ray to the surface, the point seen from b.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn transfer(
    p: (f64, f64),
    ra: &Rotation,
    oa: &Optics,
    rb: &Rotation,
    ob: &Optics,
    ca: V3,
    cb: V3,
    surface: Option<&Surface>,
) -> Option<(f64, f64)> {
    let (mut xn, mut yn) = (
        (p.0 + 0.5 - oa.cx) / oa.focal,
        (p.1 + 0.5 - oa.cy) / oa.focal,
    );
    if !oa.lens.is_none() {
        (xn, yn) = oa.lens.undistort(xn, yn);
    }
    let mut ray = ra.back([xn, yn, 1.0]);
    if let Some(surface) = surface {
        let point = surface.point(ca, ray)?;
        ray = [point[0] - cb[0], point[1] - cb[1], point[2] - cb[2]];
    }
    let v = rb.apply(ray);
    if !(v[2] > 1e-6) {
        return None;
    }
    let (mut x, mut y) = (v[0] / v[2], v[1] / v[2]);
    if !ob.lens.is_none() {
        (x, y) = ob.lens.distort(x, y)?;
    }
    Some((ob.focal * x + ob.cx - 0.5, ob.focal * y + ob.cy - 0.5))
}

/// Where the frames are, as the fit moves them.
#[derive(Clone)]
struct State {
    rotations: Vec<Rotation>,
    /// Each lens: the log of its focal length against the frames', k1, k2.
    lenses: Vec<[f64; 3]>,
    /// Where the camera stood for each frame, and the surface it saw: `None`, a turn alone.
    stands: Vec<V3>,
    surface: Option<Surface>,
}

/// What is fitted, and to what.
#[derive(Clone)]
struct Problem {
    matches: Vec<Match>,
    keep: Vec<bool>,
    /// Where each frame came in looking, and what the motion said of each, if it said.
    prior: Vec<Rotation>,
    said: Option<Vec<Rotation>>,
    /// Each frame's camera as it came in, and its lens's place among the lenses.
    base: Vec<Optics>,
    lens_of: Vec<usize>,
    /// Where each frame's three numbers and each lens's three are among the unknowns; `None`, held.
    frame_slot: Vec<Option<usize>>,
    lens_slot: Vec<Option<usize>>,
    /// Where each frame's place (three numbers) and the surface's four are; `None`, held or not fitted at all.
    stand_slot: Vec<Option<usize>>,
    surface_slot: Option<usize>,
    count: usize,
    options: Options,
    at: State,
}

const K1_SIGMA: f64 = 0.3;
const K2_SIGMA: f64 = 0.15;
/// How far the surface may be from a sphere (each of its four numbers; one standard deviation).
const SURFACE_SIGMA: f64 = 1.0;
/// The unknowns a match touches: its two frames' turns, their lenses, their places, the surface.
const TOUCHED: usize = 22;

impl Problem {
    /// `moves`: the camera's own move between frames is fitted too, against a surface (a sphere to begin with).
    #[allow(clippy::too_many_arguments)]
    fn new(
        frames: &[Frame],
        prior: &[Rotation],
        said: Option<&[Rotation]>,
        root: usize,
        lens_of: &[usize],
        free: &[bool],
        options: &Options,
        moves: bool,
    ) -> Problem {
        let mut next = 0;
        let mut take = |n: usize| {
            next += n;
            next - n
        };
        let frame_slot: Vec<Option<usize>> = (0..frames.len())
            .map(|i| (i != root).then(|| take(3)))
            .collect();
        let lens_slot: Vec<Option<usize>> = free.iter().map(|free| free.then(|| take(3))).collect();
        let stand_slot: Vec<Option<usize>> = (0..frames.len())
            .map(|i| (moves && i != root).then(|| take(3)))
            .collect();
        let surface_slot = moves.then(|| take(4));
        Problem {
            matches: vec![],
            keep: vec![],
            prior: prior.to_vec(),
            said: said.map(<[Rotation]>::to_vec),
            base: frames
                .iter()
                .map(|f| Optics {
                    focal: f.camera.focal,
                    cx: f.camera.cx,
                    cy: f.camera.cy,
                    lens: Distortion::none(),
                })
                .collect(),
            lens_of: lens_of.to_vec(),
            frame_slot,
            lens_slot,
            stand_slot,
            surface_slot,
            count: next,
            options: options.clone(),
            at: State {
                rotations: frames.iter().map(|f| f.rotation).collect(),
                lenses: (0..free.len())
                    .map(|l| {
                        let first = (0..frames.len())
                            .find(|i| lens_of[*i] == l)
                            .map_or(Distortion::none(), |i| frames[i].distortion);
                        [0.0, first.k1, first.k2]
                    })
                    .collect(),
                stands: vec![[0.0; 3]; frames.len()],
                surface: moves.then_some(Surface::SPHERE),
            },
        }
    }

    fn with(&mut self, matches: &[Match]) {
        self.matches = matches.to_vec();
        self.keep = vec![true; matches.len()];
    }

    #[inline(always)]
    fn optics_with(&self, i: usize, l: [f64; 3]) -> Optics {
        Optics {
            focal: self.base[i].focal * steady::exp(l[0]),
            cx: self.base[i].cx,
            cy: self.base[i].cy,
            lens: Distortion::new(l[1], l[2]),
        }
    }

    fn optics(&self, at: &State, i: usize) -> Optics {
        self.optics_with(i, at.lenses[self.lens_of[i]])
    }

    fn all_optics(&self, at: &State) -> Vec<Optics> {
        (0..self.base.len()).map(|i| self.optics(at, i)).collect()
    }

    /// How far each match is from where the frames put it: each way weighed by how surely the match is known
    /// there, which is what the fit makes least, and in plain pixels (an edge's across itself); `None` where the
    /// frames put it nowhere.
    fn distances(&self, at: &State) -> Vec<Option<(f64, f64)>> {
        let all = self.all_optics(at);
        self.matches
            .par_iter()
            .map(|m| {
                let q = transfer(
                    m.pa,
                    &at.rotations[m.a],
                    &all[m.a],
                    &at.rotations[m.b],
                    &all[m.b],
                    at.stands[m.a],
                    at.stands[m.b],
                    at.surface.as_ref(),
                )?;
                let w = m.weighed(q);
                let (rx, ry) = (q.0 - m.pb.0, q.1 - m.pb.1);
                Some((
                    (w.0 * w.0 + w.1 * w.1).sqrt(),
                    if m.across > 0.0 {
                        (rx * rx + ry * ry).sqrt()
                    } else {
                        (rx * m.axis.0 + ry * m.axis.1).abs()
                    },
                ))
            })
            .collect()
    }

    /// The median weighed distance of every match, kept or not: how well the frames fit what they both see.
    fn spread(&self) -> f64 {
        let mut d: Vec<f64> = self
            .distances(&self.at)
            .iter()
            .map(|d| d.map_or(f64::INFINITY, |d| d.0))
            .collect();
        d.sort_by(f64::total_cmp);
        if d.is_empty() { 0.0 } else { d[d.len() / 2] }
    }

    /// The median weighed distance of the matches kept.
    fn median(&self) -> f64 {
        let mut d: Vec<f64> = self
            .distances(&self.at)
            .iter()
            .zip(&self.keep)
            .filter_map(|(d, kept)| if *kept { d.map(|d| d.0) } else { None })
            .collect();
        d.sort_by(f64::total_cmp);
        if d.is_empty() { 0.0 } else { d[d.len() / 2] }
    }

    /// The median distance in pixels of the matches kept that say it best: those known both ways on the finest
    /// pictures any was found on; of all the matches kept when none is known both ways.
    fn pixels(&self) -> f64 {
        let finest = self
            .matches
            .iter()
            .zip(&self.keep)
            .filter(|(m, kept)| **kept && m.across > 0.0)
            .map(|(m, _)| m.scale)
            .fold(None, |least: Option<f64>, s| {
                Some(least.map_or(s, |l| l.min(s)))
            });
        let mut d = vec![];
        for ((m, kept), distance) in self
            .matches
            .iter()
            .zip(&self.keep)
            .zip(self.distances(&self.at))
        {
            if !*kept {
                continue;
            }
            let Some(distance) = distance else { continue };
            if let Some(finest) = finest
                && !(m.across > 0.0 && m.scale == finest)
            {
                continue;
            }
            d.push(distance.1);
        }
        d.sort_by(f64::total_cmp);
        if d.is_empty() { 0.0 } else { d[d.len() / 2] }
    }

    /// What is made least: half the matches' squared weighed distances (Huber's beyond `huber`) and the priors'.
    fn cost(&self, at: &State) -> f64 {
        let delta = self.options.huber;
        let mut sum = 0.0;
        for (d, kept) in self.distances(at).iter().zip(&self.keep) {
            if !*kept {
                continue;
            }
            // A match the frames put nowhere: free for a turn alone (it is behind the camera); with a surface, as
            // dear as one a hundred pixels off, or the fit would turn the surface away from what it cannot bring
            // together.
            let Some((d, _)) = *d else {
                if at.surface.is_some() {
                    sum += delta * (100.0 - delta / 2.0);
                }
                continue;
            };
            sum += if d <= delta {
                d * d / 2.0
            } else {
                delta * (d - delta / 2.0)
            };
        }
        sum + self.priors(at, None)
    }

    /// The priors' cost; and, given `h` and `g`, their share of the normal equations.
    fn priors(&self, at: &State, mut normal: Option<(&mut [f64], &mut [f64])>) -> f64 {
        let mut sum = 0.0;
        let n = self.count;
        let o = &self.options;
        let wr = 1.0 / (o.rotation_sigma * o.rotation_sigma);
        for i in 0..at.rotations.len() {
            let Some(s) = self.frame_slot[i] else {
                continue;
            };
            let v = at.rotations[i].mul(&self.prior[i].transposed()).vector();
            sum += wr * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) / 2.0;
            if let Some((h, g)) = &mut normal {
                for (k, value) in v.iter().enumerate() {
                    h[(s + k) * n + s + k] += wr;
                    g[s + k] += wr * value;
                }
            }
        }
        if let Some(said) = &self.said {
            let w = 1.0 / (o.relative_sigma * o.relative_sigma);
            for i in 0..(at.rotations.len() - 1) {
                let j = i + 1;
                let a = at.rotations[j].mul(&at.rotations[i].transposed());
                let v = a
                    .mul(&said[j].mul(&said[i].transposed()).transposed())
                    .vector();
                sum += w * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) / 2.0;
                let Some((h, g)) = &mut normal else { continue };
                let (si, sj) = (self.frame_slot[i], self.frame_slot[j]);
                // The turn of j adds to it as it is; the turn of i, taken back through the turn between them.
                let am = &a.0;
                if let Some(sj) = sj {
                    for k in 0..3 {
                        h[(sj + k) * n + sj + k] += w;
                        g[sj + k] += w * v[k];
                    }
                }
                if let Some(si) = si {
                    for k in 0..3 {
                        h[(si + k) * n + si + k] += w;
                        g[si + k] -= w * (am[k] * v[0] + am[3 + k] * v[1] + am[6 + k] * v[2]);
                    }
                }
                if let (Some(si), Some(sj)) = (si, sj) {
                    for r in 0..3 {
                        for c in 0..3 {
                            h[(sj + r) * n + si + c] -= w * am[r * 3 + c];
                            h[(si + c) * n + sj + r] -= w * am[r * 3 + c];
                        }
                    }
                }
            }
        }
        for (l, lens) in at.lenses.iter().enumerate() {
            let Some(s) = self.lens_slot[l] else { continue };
            let weights = [
                1.0 / (o.focal_sigma * o.focal_sigma),
                1.0 / (K1_SIGMA * K1_SIGMA),
                1.0 / (K2_SIGMA * K2_SIGMA),
            ];
            for (k, value) in lens.iter().enumerate() {
                sum += weights[k] * value * value / 2.0;
                if let Some((h, g)) = &mut normal {
                    h[(s + k) * n + s + k] += weights[k];
                    g[s + k] += weights[k] * value;
                }
            }
        }
        let (Some(surface), Some(surface_slot)) = (&at.surface, self.surface_slot) else {
            return sum;
        };
        // The camera stood near where it stood for the middle frame, and nearer still where it stood a moment
        // before (a hand does not jump): a frame nothing else places stands between its neighbours in time.
        let (wc, ws) = (
            1.0 / (o.stand_sigma * o.stand_sigma),
            1.0 / (o.step_sigma * o.step_sigma),
        );
        for i in 0..at.stands.len() {
            let c = at.stands[i];
            let s = self.stand_slot[i];
            if let Some(s) = s {
                for k in 0..3 {
                    sum += wc * c[k] * c[k] / 2.0;
                    if let Some((h, g)) = &mut normal {
                        h[(s + k) * n + s + k] += wc;
                        g[s + k] += wc * c[k];
                    }
                }
            }
            if i + 1 >= at.stands.len() {
                continue;
            }
            let next = at.stands[i + 1];
            let d = [next[0] - c[0], next[1] - c[1], next[2] - c[2]];
            let t = self.stand_slot[i + 1];
            for k in 0..3 {
                sum += ws * d[k] * d[k] / 2.0;
                let Some((h, g)) = &mut normal else { continue };
                if let Some(t) = t {
                    h[(t + k) * n + t + k] += ws;
                    g[t + k] += ws * d[k];
                }
                if let Some(s) = s {
                    h[(s + k) * n + s + k] += ws;
                    g[s + k] -= ws * d[k];
                }
                if let (Some(s), Some(t)) = (s, t) {
                    h[(s + k) * n + t + k] -= ws;
                    h[(t + k) * n + s + k] -= ws;
                }
            }
        }
        // The surface near a sphere: what nothing says otherwise (cameras that did not move say nothing of it).
        let wf = 1.0 / (SURFACE_SIGMA * SURFACE_SIGMA);
        for (k, value) in [surface.round - 1.0, surface.x, surface.y, surface.z]
            .into_iter()
            .enumerate()
        {
            sum += wf * value * value / 2.0;
            if let Some((h, g)) = &mut normal {
                h[(surface_slot + k) * n + surface_slot + k] += wf;
                g[surface_slot + k] += wf * value;
            }
        }
        sum
    }

    /// The normal equations at where the frames are: JᵀWJ and JᵀWr, the derivatives by differences.
    fn linearised(&self) -> (Vec<f64>, Vec<f64>) {
        let (n, at) = (self.count, &self.at);
        let all = self.all_optics(at);
        let e = 1e-6;
        // Each match's residual and its derivatives; `None` where it is not kept or the frames put it nowhere.
        let rows: Vec<Option<([f64; 2], [f64; TOUCHED * 2])>> = self
            .matches
            .par_iter()
            .zip(&self.keep)
            .map(|(m, kept)| {
                if !*kept {
                    return None;
                }
                let (ra, rb, oa, ob) =
                    (&at.rotations[m.a], &at.rotations[m.b], &all[m.a], &all[m.b]);
                let (ca, cb, f) = (at.stands[m.a], at.stands[m.b], at.surface.as_ref());
                let q = transfer(m.pa, ra, oa, rb, ob, ca, cb, f)?;
                let here = m.weighed(q);
                let mut jac = [0.0f64; TOUCHED * 2];
                let mut put = |slot: usize, moved: Option<(f64, f64)>| {
                    let Some(moved) = moved else { return };
                    let there = m.weighed(moved);
                    jac[slot * 2] = (there.0 - here.0) / e;
                    jac[slot * 2 + 1] = (there.1 - here.1) / e;
                };
                let nudge = |axis: usize| -> V3 {
                    std::array::from_fn(|k| if k == axis { e } else { 0.0 })
                };
                for axis in 0..3 {
                    let t = Rotation::turn(nudge(axis));
                    if self.frame_slot[m.a].is_some() {
                        put(axis, transfer(m.pa, &t.mul(ra), oa, rb, ob, ca, cb, f));
                    }
                    if self.frame_slot[m.b].is_some() {
                        put(3 + axis, transfer(m.pa, ra, oa, &t.mul(rb), ob, ca, cb, f));
                    }
                }
                if let (Some(surface), Some(_)) = (f, self.surface_slot) {
                    for axis in 0..3 {
                        let step = nudge(axis);
                        if self.stand_slot[m.a].is_some() {
                            let ca = [ca[0] + step[0], ca[1] + step[1], ca[2] + step[2]];
                            put(12 + axis, transfer(m.pa, ra, oa, rb, ob, ca, cb, f));
                        }
                        if self.stand_slot[m.b].is_some() {
                            let cb = [cb[0] + step[0], cb[1] + step[1], cb[2] + step[2]];
                            put(15 + axis, transfer(m.pa, ra, oa, rb, ob, ca, cb, f));
                        }
                    }
                    for which in 0..4 {
                        let mut nudged = *surface;
                        match which {
                            0 => nudged.round += e,
                            1 => nudged.x += e,
                            2 => nudged.y += e,
                            _ => nudged.z += e,
                        }
                        put(
                            18 + which,
                            transfer(m.pa, ra, oa, rb, ob, ca, cb, Some(&nudged)),
                        );
                    }
                }
                let (la, lb) = (self.lens_of[m.a], self.lens_of[m.b]);
                for which in 0..3 {
                    let nudged = |l: usize| -> [f64; 3] {
                        let mut v = at.lenses[l];
                        v[which] += e;
                        v
                    };
                    if self.lens_slot[la].is_some() {
                        let na = self.optics_with(m.a, nudged(la));
                        let nb = if la == lb {
                            self.optics_with(m.b, nudged(lb))
                        } else {
                            *ob
                        };
                        put(6 + which, transfer(m.pa, ra, &na, rb, &nb, ca, cb, f));
                    }
                    if lb != la && self.lens_slot[lb].is_some() {
                        let nb = self.optics_with(m.b, nudged(lb));
                        put(9 + which, transfer(m.pa, ra, oa, rb, &nb, ca, cb, f));
                    }
                }
                Some(([here.0, here.1], jac))
            })
            .collect();
        let (mut h, mut g) = (vec![0.0f64; n * n], vec![0.0f64; n]);
        let delta = self.options.huber;
        let mut slots = [None::<usize>; TOUCHED];
        for (m, row) in self.matches.iter().zip(&rows) {
            let Some((res, jac)) = row else { continue };
            let (la, lb) = (self.lens_of[m.a], self.lens_of[m.b]);
            for axis in 0..3 {
                slots[axis] = self.frame_slot[m.a].map(|s| s + axis);
                slots[3 + axis] = self.frame_slot[m.b].map(|s| s + axis);
                slots[6 + axis] = self.lens_slot[la].map(|s| s + axis);
                slots[9 + axis] = if lb != la {
                    self.lens_slot[lb].map(|s| s + axis)
                } else {
                    None
                };
                slots[12 + axis] = self.stand_slot[m.a].map(|s| s + axis);
                slots[15 + axis] = self.stand_slot[m.b].map(|s| s + axis);
            }
            for which in 0..4 {
                slots[18 + which] = self.surface_slot.map(|s| s + which);
            }
            let (rx, ry) = (res[0], res[1]);
            let d = (rx * rx + ry * ry).sqrt();
            let w = if d <= delta { 1.0 } else { delta / d };
            for p in 0..TOUCHED {
                let Some(sp) = slots[p] else { continue };
                let (px, py) = (jac[p * 2], jac[p * 2 + 1]);
                g[sp] += w * (px * rx + py * ry);
                for q in p..TOUCHED {
                    let Some(sq) = slots[q] else { continue };
                    let v = w * (px * jac[q * 2] + py * jac[q * 2 + 1]);
                    h[sp * n + sq] += v;
                    if q != p {
                        h[sq * n + sp] += v;
                    }
                }
            }
        }
        self.priors(at, Some((&mut h, &mut g)));
        (h, g)
    }

    /// The frames moved by a step of the unknowns.
    fn moved(&self, step: &[f64]) -> State {
        let at = &self.at;
        let mut out = at.clone();
        for i in 0..at.rotations.len() {
            if let Some(s) = self.frame_slot[i] {
                out.rotations[i] =
                    Rotation::turn([step[s], step[s + 1], step[s + 2]]).mul(&at.rotations[i]);
            }
        }
        for l in 0..at.lenses.len() {
            if let Some(s) = self.lens_slot[l] {
                out.lenses[l] = [
                    at.lenses[l][0] + step[s],
                    at.lenses[l][1] + step[s + 1],
                    at.lenses[l][2] + step[s + 2],
                ];
            }
        }
        let (Some(surface), Some(f)) = (&at.surface, self.surface_slot) else {
            return out;
        };
        for i in 0..at.stands.len() {
            if let Some(s) = self.stand_slot[i] {
                out.stands[i] = [
                    at.stands[i][0] + step[s],
                    at.stands[i][1] + step[s + 1],
                    at.stands[i][2] + step[s + 2],
                ];
            }
        }
        // The surface kept to one size: twice as near with the cameras moved half as far is the same pictures.
        let (kept, places) = Surface {
            round: surface.round + step[f],
            x: surface.x + step[f + 1],
            y: surface.y + step[f + 2],
            z: surface.z + step[f + 3],
        }
        .normalised();
        out.surface = Some(kept);
        for s in &mut out.stands {
            *s = [s[0] * places, s[1] * places, s[2] * places];
        }
        out
    }

    /// Levenberg and Marquardt's steps until the cost stops falling.
    fn descend(&mut self) {
        let count = self.count;
        if !(count > 0 && self.keep.contains(&true)) {
            return;
        }
        let mut now = self.cost(&self.at);
        let mut damping = 1e-3;
        for _ in 0..40 {
            let (h, g) = self.linearised();
            let minus: Vec<f64> = g.iter().map(|v| -v).collect();
            let mut better = false;
            for _ in 0..10 {
                let mut a = h.clone();
                for k in 0..count {
                    a[k * count + k] += damping * h[k * count + k] + 1e-12;
                }
                if let Some(step) = solve(a, &minus, count) {
                    let tried = self.moved(&step);
                    let cost = self.cost(&tried);
                    if cost.is_finite() && cost < now {
                        let gained = now - cost;
                        (self.at, now, better) = (tried, cost, true);
                        damping = (damping / 3.0f64).max(1e-9);
                        if gained < 1e-7 * now.max(1e-12) {
                            return;
                        }
                        break;
                    }
                }
                damping *= 4.0;
            }
            if !better {
                return;
            }
        }
    }

    /// The fit: all the matches, then without those left far off (things that moved, matches that are none).
    fn fit(&mut self) {
        self.descend();
        let d = self.distances(&self.at);
        let limit = (2.0 * self.options.huber).max(4.0 * self.median());
        for (keep, d) in self.keep.iter_mut().zip(&d) {
            *keep = d.map_or(f64::INFINITY, |d| d.0) <= limit;
        }
        self.descend();
    }

    /// The frames as the fit left them.
    fn apply(&self, frames: &mut [Frame]) {
        for (i, f) in frames.iter_mut().enumerate() {
            let o = self.optics(&self.at, i);
            f.rotation = self.at.rotations[i];
            f.camera = Intrinsics {
                focal: o.focal,
                cx: o.cx,
                cy: o.cy,
            };
            f.distortion = o.lens;
            f.stand = self.at.surface.map(|surface| Stand {
                centre: self.at.stands[i],
                surface,
            });
        }
    }
}

/// x with A x = b, A symmetric and positive (Cholesky's way); `None` when it is not.
fn solve(mut l: Vec<f64>, b: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut x = b.to_vec();
    for j in 0..n {
        let mut d = l[j * n + j];
        for k in 0..j {
            d -= l[j * n + k] * l[j * n + k];
        }
        if !(d.is_finite() && d > 1e-300) {
            return None;
        }
        let s = d.sqrt();
        l[j * n + j] = s;
        for i in (j + 1)..n {
            let mut v = l[i * n + j];
            for k in 0..j {
                v -= l[i * n + k] * l[j * n + k];
            }
            l[i * n + j] = v / s;
        }
    }
    for i in 0..n {
        let mut v = x[i];
        for k in 0..i {
            v -= l[i * n + k] * x[k];
        }
        x[i] = v / l[i * n + i];
    }
    for i in (0..n).rev() {
        let mut v = x[i];
        for k in (i + 1)..n {
            v -= l[k * n + i] * x[k];
        }
        x[i] = v / l[i * n + i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// One thing a frame's warp is fitted to: at (x, y) of the frame, the displacement wanted there, and how much it
/// counts along `axis` (of length one) and across it: 1 for a match known to a pixel, nothing across for an edge.
struct Pull {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
    axis: (f64, f64),
    along: f64,
    across: f64,
}

/// A frame's warp from where its matches still are against where the frames put them. A grid as smooth as its
/// samples are few, pulled to nothing where it has none; a sample far from its neighbours' counts less; no node
/// more than `cap`. `None` for too few samples, or a warp of under a fifth of a pixel.
fn warp(samples: &[Pull], width: usize, height: usize, cap: f64) -> Option<Warp> {
    let worth = samples
        .iter()
        .fold(0.0, |s, p| s + (p.along + p.across) / 2.0);
    if !(samples.len() >= 12 && worth >= 12.0) {
        return None;
    }
    let n = Warp::NODES;
    let (count, size) = (n * n, 2 * n * n);
    let (w, h) = (width as f64, height as f64);
    let density = (worth / ((n - 1) * (n - 1)) as f64).max(1.0);
    let (smooth, pull) = (density, 0.02 * density);
    let mut weights = vec![1.0f64; samples.len()];
    // The nodes' displacements: every x, then every y (an edge ties the two together).
    let mut g = vec![0.0f64; size];
    let at = |s: &Pull| -> ([usize; 4], [f64; 4]) {
        let (u0, v0, fu, fv) = Warp::around(s.x, s.y, w, h);
        let i = v0 * n + u0;
        (
            [i, i + 1, i + n, i + n + 1],
            [
                (1.0 - fu) * (1.0 - fv),
                fu * (1.0 - fv),
                (1.0 - fu) * fv,
                fu * fv,
            ],
        )
    };
    for _ in 0..3 {
        let (mut a, mut b) = (vec![0.0f64; size * size], vec![0.0f64; size]);
        for (k, s) in samples.iter().enumerate() {
            let (index, share) = at(s);
            // along · axis axisᵀ + across · (the other way)(the other way)ᵀ
            let wxx = weights[k] * (s.along * s.axis.0 * s.axis.0 + s.across * s.axis.1 * s.axis.1);
            let wxy = weights[k] * (s.along - s.across) * s.axis.0 * s.axis.1;
            let wyy = weights[k] * (s.along * s.axis.1 * s.axis.1 + s.across * s.axis.0 * s.axis.0);
            for p in 0..4 {
                let (xp, yp) = (index[p], count + index[p]);
                b[xp] += share[p] * (wxx * s.dx + wxy * s.dy);
                b[yp] += share[p] * (wxy * s.dx + wyy * s.dy);
                for q in 0..4 {
                    let (xq, yq) = (index[q], count + index[q]);
                    let c = share[p] * share[q];
                    a[xp * size + xq] += c * wxx;
                    a[xp * size + yq] += c * wxy;
                    a[yp * size + xq] += c * wxy;
                    a[yp * size + yq] += c * wyy;
                }
            }
        }
        for part in [0, count] {
            for v in 0..n {
                for u in 0..n {
                    let i = part + v * n + u;
                    a[i * size + i] += pull;
                    for j in [(u + 1 < n).then_some(i + 1), (v + 1 < n).then_some(i + n)]
                        .into_iter()
                        .flatten()
                    {
                        a[i * size + i] += smooth;
                        a[j * size + j] += smooth;
                        a[i * size + j] -= smooth;
                        a[j * size + i] -= smooth;
                    }
                }
            }
        }
        g = solve(a, &b, size)?;
        for (k, s) in samples.iter().enumerate() {
            let (index, share) = at(s);
            let (mut ex, mut ey) = (-s.dx, -s.dy);
            for p in 0..4 {
                ex += share[p] * g[index[p]];
                ey += share[p] * g[count + index[p]];
            }
            let (ea, ec) = (ex * s.axis.0 + ey * s.axis.1, ey * s.axis.0 - ex * s.axis.1);
            let e = (s.along * ea * ea + s.across * ec * ec).sqrt();
            weights[k] = if e <= 1.0 { 1.0 } else { 1.0 / e };
        }
    }
    let mut most = 0.0f64;
    let (mut gx, mut gy) = (g[..count].to_vec(), g[count..].to_vec());
    for i in 0..count {
        let d = (gx[i] * gx[i] + gy[i] * gy[i]).sqrt();
        if d > cap {
            (gx[i], gy[i]) = (gx[i] * cap / d, gy[i] * cap / d);
        }
        most = most.max(d.min(cap));
    }
    if !(most >= 0.2) {
        return None;
    }
    Some(Warp {
        width: w,
        height: h,
        dx: gx.iter().map(|v| *v as f32).collect(),
        dy: gy.iter().map(|v| *v as f32).collect(),
    })
}

/// Adjusts `frames` together: their rotations (`root`'s held), their lenses, where the camera stood for each if
/// it moved between them, their warps. `said`: what the phone's motion said of each frame, in the order they were
/// taken.
pub fn run(
    frames: &mut [Frame],
    root: usize,
    said: Option<&[Rotation]>,
    options: &Options,
) -> Report {
    let count = frames.len();
    let mut report = Report {
        turned: vec![0.0; count],
        warped: vec![0.0; count],
        ..Default::default()
    };
    if !(count >= 2 && frames.iter().all(|f| !f.levels.is_empty())) {
        return report;
    }
    let start: Vec<Rotation> = frames.iter().map(|f| f.rotation).collect();
    let mut names: Vec<String> = vec![];
    let lens_of: Vec<usize> = frames
        .iter()
        .map(|f| {
            names.iter().position(|n| *n == f.lens).unwrap_or_else(|| {
                names.push(f.lens.clone());
                names.len() - 1
            })
        })
        .collect();
    let mut found = matches::all(frames, options.least);
    (report.pairs, report.matches) = (found.1, found.0.len());
    if found.0.len() < 12 {
        return report;
    }
    // A lens is fitted when three frames or more were taken with it, and enough of their matches say.
    let free = |matches: &[Match]| -> Vec<bool> {
        (0..names.len())
            .map(|l| {
                options.lens
                    && lens_of.iter().filter(|o| **o == l).count() >= 3
                    && matches
                        .iter()
                        .filter(|m| lens_of[m.a] == l || lens_of[m.b] == l)
                        .count()
                        >= 60
            })
            .collect()
    };
    let motion = said.filter(|s| s.len() == count);
    let mut problem = Problem::new(
        frames,
        &start,
        motion,
        root,
        &lens_of,
        &free(&found.0),
        options,
        false,
    );
    problem.with(&found.0);
    report.before = problem.pixels();
    problem.fit();
    // A turn alone leaves the frames apart, and the motion says how they were turned: the camera moved between
    // them. The frames go back to where the motion said they looked, and stand where `align` showed them looking
    // from. A model with more to move always brings the matches it was fitted to closer: so it is fitted to three
    // matches in four, and kept when it brings the fourth, which it never saw, much closer than the turn alone
    // did. And it is tried only where every frame's own matches say where it stood.
    let mut stood = false;
    if options.stand
        && let Some(motion) = motion
        && count >= 3
    {
        let apart = problem.spread();
        let mut moving = Problem::new(
            frames,
            motion,
            Some(motion),
            root,
            &lens_of,
            &free(&found.0),
            options,
            true,
        );
        let part = |aside: bool| -> Vec<Match> {
            found
                .0
                .iter()
                .enumerate()
                .filter(|(k, _)| (k % 4 == 3) == aside)
                .map(|(_, m)| *m)
                .collect()
        };
        let (seen, unseen) = (part(false), part(true));
        // A match known both ways says two things, an edge one.
        let mut says = vec![0usize; count];
        for m in &seen {
            let n = if m.across > 0.0 { 2 } else { 1 };
            says[m.a] += n;
            says[m.b] += n;
        }
        if apart > options.stand_above && says.iter().all(|s| *s >= options.stand_says) {
            moving.with(&seen);
            moving.at.lenses = problem.at.lenses.clone();
            for i in 0..count {
                if i == root {
                    continue;
                }
                let (saw, looked) = (
                    problem.at.rotations[i].back([0.0, 0.0, 1.0]),
                    motion[i].back([0.0, 0.0, 1.0]),
                );
                let along = saw[0] * looked[0] + saw[1] * looked[1] + saw[2] * looked[2];
                moving.at.rotations[i] = motion[i];
                moving.at.stands[i] = [
                    saw[0] - along * looked[0],
                    saw[1] - along * looked[1],
                    saw[2] - along * looked[2],
                ];
            }
            moving.fit();
            let check = |fitted: &Problem| -> f64 {
                let mut p = fitted.clone();
                p.with(&unseen);
                p.spread()
            };
            let tried = (check(&problem), check(&moving));
            report.tried = Some(tried);
            if tried.1 < options.stand_gain * tried.0 {
                moving.with(&found.0);
                moving.fit();
                (problem, stood) = (moving, true);
            }
        }
    }
    // Where a lens was found to draw things more than a pixel and a half from where a pinhole would, at its
    // corner, matches were looked for in the wrong places near the edges: once more, from the frames as they are.
    let mut moved = 0.0f64;
    for (i, f) in frames.iter().enumerate() {
        let o = problem.optics(&problem.at, i);
        let (w, h) = (f.picture.width, f.picture.height);
        let r = ((w * w + h * h) as f64).sqrt() / 2.0 / problem.base[i].focal;
        let r2 = (r * r).min(o.lens.reach2);
        moved = moved.max(
            (o.focal * r * (1.0 + o.lens.k1 * r2 + o.lens.k2 * r2 * r2)
                - problem.base[i].focal * r)
                .abs(),
        );
    }
    problem.apply(frames);
    // The same where the camera was found to have moved, and where the frames came in far from where they are;
    // twice at most, while more matches are found.
    let mut rounds = if stood {
        2
    } else if moved > 1.5 || report.before > 8.0 {
        1
    } else {
        0
    };
    while rounds > 0 {
        rounds -= 1;
        let again = matches::all(frames, options.least);
        if again.0.len() < 12 {
            break;
        }
        let more = again.0.len() as f64 > 1.1 * found.0.len() as f64;
        found = again;
        report.matches = found.0.len();
        problem.with(&found.0);
        problem.fit();
        problem.apply(frames);
        if !more {
            break;
        }
    }
    if stood {
        report.surface = problem.at.surface;
        report.stood = problem
            .at
            .stands
            .iter()
            .map(|s| (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt())
            .fold(0.0, f64::max);
    }
    report.used = problem.keep.iter().filter(|k| **k).count();
    report.after = problem.pixels();
    for i in 0..count {
        report.turned[i] =
            frames[i].rotation.mul(&start[i].transposed()).angle() * 180.0 / std::f64::consts::PI;
    }
    for (l, name) in names.iter().enumerate() {
        if problem.lens_slot[l].is_some() {
            let v = problem.at.lenses[l];
            report.lenses.insert(
                name.clone(),
                Lens {
                    focal: steady::exp(v[0]),
                    k1: v[1],
                    k2: v[2],
                },
            );
        }
    }
    report.remaining = report.after;
    if !options.warp {
        return report;
    }
    // What is left: each match's two frames each take half of it, at where the other puts the thing in them.
    let caps: Vec<f64> = frames
        .iter()
        .map(|f| (0.015 * f.picture.width.min(f.picture.height) as f64).max(2.0))
        .collect();
    let mut samples: Vec<Vec<Pull>> = (0..count).map(|_| vec![]).collect();
    let at = &problem.at;
    let all = problem.all_optics(at);
    for m in &problem.matches {
        let seen = |pa: (f64, f64)| {
            transfer(
                pa,
                &at.rotations[m.a],
                &all[m.a],
                &at.rotations[m.b],
                &all[m.b],
                at.stands[m.a],
                at.stands[m.b],
                at.surface.as_ref(),
            )
        };
        let (Some(q), Some(p)) = (
            seen(m.pa),
            transfer(
                m.pb,
                &at.rotations[m.b],
                &all[m.b],
                &at.rotations[m.a],
                &all[m.a],
                at.stands[m.b],
                at.stands[m.a],
                at.surface.as_ref(),
            ),
        ) else {
            continue;
        };
        let (mut bx, mut by) = ((q.0 - m.pb.0) / 2.0, (q.1 - m.pb.1) / 2.0);
        let (mut ax, mut ay) = ((p.0 - m.pa.0) / 2.0, (p.1 - m.pa.1) / 2.0);
        // The way it is known best, in a's picture: a's pixels move b's by J, so what b knows along `axis`, a
        // knows along Jᵀ axis.
        let mut in_a = m.axis;
        if m.across < m.along {
            let h = 8.0;
            let (Some(qx), Some(qy)) = (seen((m.pa.0 + h, m.pa.1)), seen((m.pa.0, m.pa.1 + h)))
            else {
                continue;
            };
            let n = (
                m.axis.0 * (qx.0 - q.0) + m.axis.1 * (qx.1 - q.1),
                m.axis.0 * (qy.0 - q.0) + m.axis.1 * (qy.1 - q.1),
            );
            let length = (n.0 * n.0 + n.1 * n.1).sqrt();
            if !(length > 1e-9) {
                continue;
            }
            in_a = (n.0 / length, n.1 / length);
        }
        if m.across <= 0.0 {
            // An edge: where the match fell along it says nothing, and is left out of what is asked.
            let (b, a) = (bx * m.axis.0 + by * m.axis.1, ax * in_a.0 + ay * in_a.1);
            ((bx, by), (ax, ay)) = ((b * m.axis.0, b * m.axis.1), (a * in_a.0, a * in_a.1));
        }
        if !((bx * bx + by * by).sqrt() <= caps[m.b] && (ax * ax + ay * ay).sqrt() <= caps[m.a]) {
            continue;
        }
        let (along, across) = (m.along.min(1.0), m.across.min(1.0));
        samples[m.b].push(Pull {
            x: q.0,
            y: q.1,
            dx: bx,
            dy: by,
            axis: m.axis,
            along,
            across,
        });
        samples[m.a].push(Pull {
            x: p.0,
            y: p.1,
            dx: ax,
            dy: ay,
            axis: in_a,
            along,
            across,
        });
    }
    let warps: Vec<Option<Warp>> = (0..count)
        .into_par_iter()
        .map(|i| {
            warp(
                &samples[i],
                frames[i].picture.width,
                frames[i].picture.height,
                caps[i],
            )
        })
        .collect();
    for (i, w) in warps.into_iter().enumerate() {
        report.warped[i] = w.as_ref().map_or(0.0, Warp::largest);
        frames[i].warp = w;
    }
    if report.warped.iter().any(|w| *w > 0.0) {
        let finest = problem
            .matches
            .iter()
            .filter(|m| m.across > 0.0)
            .map(|m| m.scale)
            .fold(None, |least: Option<f64>, s| {
                Some(least.map_or(s, |l| l.min(s)))
            })
            .unwrap_or(1.0);
        let mut left = vec![];
        for (m, kept) in problem.matches.iter().zip(&problem.keep) {
            if !(*kept && m.across > 0.0 && m.scale == finest) {
                continue;
            }
            let Some(q) = frames[m.b].project(frames[m.a].direction(m.pa.0, m.pa.1)) else {
                continue;
            };
            left.push(((q.0 - m.pb.0) * (q.0 - m.pb.0) + (q.1 - m.pb.1) * (q.1 - m.pb.1)).sqrt());
        }
        left.sort_by(f64::total_cmp);
        if !left.is_empty() {
            report.remaining = left[left.len() / 2];
        }
    }
    report
}
