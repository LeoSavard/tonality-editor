// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Where each frame is taken from: Tonalité for iPhone's `Seams.swift` (Packages/TonaliteKit/Sources/Stitch),
//! written again. Blended everywhere they overlap, frames of moving things show them twice; instead each place of
//! the picture comes from one frame, and the seams between frames are cut where the frames agree (Kwatra et al.,
//! "Graphcut Textures", SIGGRAPH 2003; the cut by `maxflow`). On a coarse grid over the plan, each frame is seen
//! as the log of its luminance (its exposure corrected); the frames are laid one after another, each cut against
//! what is already laid; then each grid cell's frame is softened over a cell each way, so that a seam is a narrow
//! blend rather than a step.

use super::frame::{EDGE, Frame};
use super::maxflow::MaxFlow;
use super::photometric::Photometric;
use super::picture::{Picture, lost};
use super::render::Plan;
use super::steady;
use rayon::prelude::*;

/// The softened frames kept a cell.
const KEPT: usize = 4;

/// What a frame costs a cell for each unit of the log of detail it lacks against the other (`Look::detail`).
const SHARPNESS: f64 = 0.1;
/// The level, of white 1, where the detail is believed by half (`Look::light`).
const DIM: f32 = 0.01;
/// How far from its frame's edge a detail is claimed whole (`Look::inner`): nearer, by the share of the way there. The
/// first and last of the sensor's rows have two to four times the noise of the middle ones, at any light, and a cut
/// that took it for detail ran along the frames' ends, and gave whole places to the noisier frame.
const CLAIMED: f32 = 0.25;
/// What a frame given twice the other's light, or more, costs a cell where its own is lost and the other's is not
/// (`Look::blown`); less where it was given less than twice, and nothing between frames of one exposure, which lose
/// the same but for their shading.
const LOST: f64 = 1.0;

pub struct Seams {
    /// Pixels of the plan a cell is wide and high.
    pub cell: usize,
    pub width: usize,
    pub height: usize,
    /// The frame each cell comes from; -1 none.
    pub labels: Vec<i16>,
    /// Each cell's softened frames: `KEPT` frames and their shares a cell, -1 for none.
    soft_frames: Vec<i16>,
    soft_shares: Vec<f32>,
    /// What the cut cost, and how many cells two frames or more saw.
    pub notes: String,
}

impl Seams {
    /// The plan's pixel (x, y)'s share for frame `i`: the softened shares of the four cells around it, bilinear.
    #[inline(always)]
    pub fn share(&self, i: usize, x: usize, y: usize) -> f32 {
        let (width, height) = (self.width as i64, self.height as i64);
        let (fx, fy) = (
            (x as f64 + 0.5) / self.cell as f64 - 0.5,
            (y as f64 + 0.5) / self.cell as f64 - 0.5,
        );
        let (x0, y0) = (
            (fx.floor() as i64).min(width - 1).max(0),
            (fy.floor() as i64).min(height - 1).max(0),
        );
        let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
        let (tx, ty) = (
            (fx - x0 as f64).min(1.0).max(0.0) as f32,
            (fy - y0 as f64).min(1.0).max(0.0) as f32,
        );
        let label = i as i16;
        let at = |cx: i64, cy: i64| -> f32 {
            let base = (cy * width + cx) as usize * KEPT;
            for k in 0..KEPT {
                if self.soft_frames[base + k] == label {
                    return self.soft_shares[base + k];
                }
            }
            0.0
        };
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bottom = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bottom * ty
    }

    /// Seams already cut, here or on the phone (`super::Decided`): `labels` is the frame each cell of the grid
    /// was given, and the softening is made again from them. `None` when they are not a grid of that size for
    /// these frames.
    pub fn decided(
        frames: &[Frame],
        plan: &Plan,
        photometric: &Photometric,
        cell: usize,
        (gw, gh): (usize, usize),
        labels: Vec<i16>,
    ) -> Option<Seams> {
        if !(cell > 0
            && gw == plan.width.div_ceil(cell)
            && gh == plan.height.div_ceil(cell)
            && labels.len() == gw * gh
            && labels
                .iter()
                .all(|l| *l >= -1 && (*l as i64) < frames.len() as i64))
        {
            return None;
        }
        let looks: Vec<Look> = frames
            .par_iter()
            .enumerate()
            .map(|(i, f)| look(f, i, plan, cell, gw, gh, photometric))
            .collect();
        let (soft_frames, soft_shares) = soften(&labels, &looks, gw, gh, 1);
        Some(Seams {
            cell,
            width: gw,
            height: gh,
            labels,
            soft_frames,
            soft_shares,
            notes: String::new(),
        })
    }

    /// The labels as runs, row after row: a frame (-1 none), then how many cells in a row it has, and so on: how
    /// what was decided is written (`super::Cut::runs`).
    pub fn runs(&self) -> Vec<i64> {
        let mut out = vec![];
        let mut i = 0;
        while i < self.labels.len() {
            let mut j = i + 1;
            while j < self.labels.len() && self.labels[j] == self.labels[i] {
                j += 1;
            }
            out.extend([self.labels[i] as i64, (j - i) as i64]);
            i = j;
        }
        out
    }

    /// The labels of `runs`; `None` when they are not `count` cells' worth.
    pub fn labels(runs: &[i64], count: usize) -> Option<Vec<i16>> {
        if !runs.len().is_multiple_of(2) {
            return None;
        }
        let mut out: Vec<i16> = Vec::with_capacity(count);
        for &[label, n] in runs.as_chunks::<2>().0 {
            if !(label >= -1
                && label <= i16::MAX as i64
                && n > 0
                && out.len() as i64 + n <= count as i64)
            {
                return None;
            }
            out.extend(std::iter::repeat_n(label as i16, n as usize));
        }
        (out.len() == count).then_some(out)
    }

    /// The seams for `frames` through `plan`, on a grid of at most `cells` cells: the frame the others overlap
    /// most first, then each the frame that overlaps those laid most, each cut against those before; a seam
    /// softened over a cell each way.
    pub fn cut(
        frames: &[Frame],
        plan: &Plan,
        photometric: &Photometric,
        cells: usize,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<Seams> {
        let blend = 1i64;
        let cell = (((plan.width * plan.height) as f64 / cells as f64)
            .sqrt()
            .ceil() as usize)
            .max(1);
        let (gw, gh) = (plan.width.div_ceil(cell), plan.height.div_ceil(cell));
        // Each frame's look, over the cells its outline covers.
        let looks: Vec<Look> = frames
            .par_iter()
            .enumerate()
            .map(|(i, f)| look(f, i, plan, cell, gw, gh, photometric))
            .collect();
        if !progress(0.1) {
            return None;
        }
        let (labels, cost, shared) = laid(&looks, gw, gh, progress)?;

        let (soft_frames, soft_shares) = soften(&labels, &looks, gw, gh, blend);
        if !progress(1.0) {
            return None;
        }
        Some(Seams {
            cell,
            width: gw,
            height: gh,
            labels,
            soft_frames,
            soft_shares,
            notes: format!(
                "seams cut on a grid of {gw} × {gh} ({cell} px a cell), {shared} cells seen twice or more, cost {:.1}",
                cost as f64 / 1000.0
            ),
        })
    }
}

/// The frame each cell of a grid of `gw` × `gh` cells comes from (-1 none), for frames the grid sees as `looks`: the
/// frame the others overlap most first, then each time the frame that overlaps those laid most, each cut against
/// what is laid where the two agree. With it, what the cuts cost (thousandths of a log unit) and how many cells
/// two frames or more saw. `None` when `progress` (told 0.1 to 0.9) stops it. This server's own merge cuts its
/// seams with it too (`pano::Canvas::cut`), from looks of its own making.
pub(crate) fn laid(
    looks: &[Look],
    gw: usize,
    gh: usize,
    progress: &(dyn Fn(f64) -> bool + Sync),
) -> Option<(Vec<i16>, i64, usize)> {
    // The overlaps, in cells, for the order.
    let count = looks.len();
    let mut overlap = vec![vec![0i64; count]; count];
    for i in 0..count {
        for j in (i + 1)..count {
            let (a, b) = (&looks[i], &looks[j]);
            let (x0, x1) = (a.x0.max(b.x0), (a.x0 + a.w).min(b.x0 + b.w));
            let (y0, y1) = (a.y0.max(b.y0), (a.y0 + a.h).min(b.y0 + b.h));
            if !(x0 < x1 && y0 < y1) {
                continue;
            }
            let mut n = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    if a.index(x, y).is_some() && b.index(x, y).is_some() {
                        n += 1;
                    }
                }
            }
            overlap[i][j] = n;
            overlap[j][i] = n;
        }
    }
    // The first of those the others overlap most, then each time the first of those that overlap the laid
    // most.
    let mut order: Vec<usize> = vec![];
    let mut laid = vec![false; count];
    if count > 0 {
        let mut start = 0;
        for i in 1..count {
            if overlap[start].iter().sum::<i64>() < overlap[i].iter().sum::<i64>() {
                start = i;
            }
        }
        order.push(start);
        laid[start] = true;
    }
    while order.len() < count {
        let with =
            |a: usize| -> i64 { (0..count).filter(|l| laid[*l]).map(|l| overlap[a][l]).sum() };
        let mut next = None;
        for i in (0..count).filter(|i| !laid[*i]) {
            match next {
                Some(best) if !(with(best) < with(i)) => {}
                _ => next = Some(i),
            }
        }
        let next = next.unwrap();
        order.push(next);
        laid[next] = true;
    }

    let mut labels = vec![-1i16; gw * gh];
    let mut laid_value = vec![0.0f32; gw * gh];
    let mut laid_inner = vec![0.0f32; gw * gh];
    let mut laid_detail = vec![0.0f32; gw * gh];
    let mut laid_light = vec![0.0f32; gw * gh];
    let mut laid_blown = vec![0.0f32; gw * gh];
    let mut cost: i64 = 0;
    let mut shared = 0usize;
    for (step, &k) in order.iter().enumerate() {
        let look = &looks[k];
        // The cells this frame covers: those already laid are cut between the laid and this frame.
        let mut node = vec![-1i32; look.w * look.h];
        let mut cells: Vec<(usize, usize)> = vec![];
        for v in 0..look.h {
            for u in 0..look.w {
                let at = v * look.w + u;
                if !(look.inner[at] >= 0.0) {
                    continue;
                }
                let (x, y) = (look.x0 + u, look.y0 + v);
                let g = y * gw + x;
                if labels[g] < 0 {
                    labels[g] = k as i16;
                    laid_value[g] = look.value[at];
                    laid_inner[g] = look.inner[at];
                    laid_detail[g] = look.detail[at];
                    laid_light[g] = look.light[at];
                    laid_blown[g] = look.blown[at];
                } else {
                    node[at] = cells.len() as i32;
                    cells.push((x, y));
                }
            }
        }
        shared += cells.len();
        if !cells.is_empty() {
            // The graph: the source keeps what is laid, the sink takes this frame. Costs in thousandths of a
            // log unit.
            let mut graph = MaxFlow::new(cells.len());
            let scale = 1000.0f64;
            // How much the laid frame and this one differ at a cell: their logs apart, at most 1 (a moving
            // thing is as bad as can be wherever it is).
            let differ = |x: usize, y: usize| -> f64 {
                match look.index(x, y) {
                    Some(i) => (laid_value[y * gw + x] - look.value[i]).abs().min(1.0) as f64,
                    None => 1.0,
                }
            };
            let floor = 0.02f64;
            for (n, &(x, y)) in cells.iter().enumerate() {
                let (i, g) = (look.index(x, y).unwrap(), y * gw + x);
                // A frame near its own edge is a little worse (its fall-off, its lens's softness).
                let mut keep = 0.05 * (1.0 - laid_inner[g]) as f64;
                let mut take = 0.05 * (1.0 - look.inner[i]) as f64;
                // A frame blurred where the other is sharp is worse, by how much detail it lacks. Only where there
                // is light: in a dark scene the cut ran along the frames' very ends, where their noise is most; and
                // less near the end of the frame that claims it, where at any light the noise is more.
                let more = (look.detail[i] - laid_detail[g]).min(2.0).max(-2.0);
                let claim = ((if more > 0.0 {
                    look.inner[i]
                } else {
                    laid_inner[g]
                }) / CLAIMED)
                    .min(1.0);
                let sharper = (more * look.light[i].min(laid_light[g]) * claim) as f64;
                if sharper > 0.0 {
                    keep += SHARPNESS * sharper;
                } else {
                    take -= SHARPNESS * sharper;
                }
                // A frame that lost its light there gives way to one that was given less and has it.
                let gone = (laid_blown[g] - look.blown[i]) as f64;
                let given =
                    (looks[labels[g] as usize].exposure - look.exposure) / std::f64::consts::LN_2;
                if gone > 0.0 {
                    keep += LOST * gone * given.max(0.0).min(1.0);
                } else {
                    take -= LOST * gone * (-given).max(0.0).min(1.0);
                }
                // Neighbours not in the graph: the laid alone (the cut must not take this frame beside it
                // without paying) or this frame alone (the same, the other way).
                for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                    let (qx, qy) = (x as i64 + dx, y as i64 + dy);
                    if !(qx >= 0 && qy >= 0 && qx < gw as i64 && qy < gh as i64) {
                        continue;
                    }
                    let (qx, qy) = (qx as usize, qy as usize);
                    let in_frame = look.index(qx, qy);
                    if let Some(j) = in_frame
                        && node[j] >= 0
                    {
                        continue;
                    }
                    let there = labels[qy * gw + qx];
                    let laid_there = there >= 0 && there != k as i16;
                    let d = 2.0 * differ(x, y) + floor;
                    if in_frame.is_none() && laid_there {
                        take += d; // beside the laid only
                    } else if in_frame.is_some() && !laid_there {
                        keep += d; // beside this frame only
                    }
                }
                graph.set_terminals(n, (take * scale) as i64, (keep * scale) as i64);
                // Edges to the right and below, within the graph.
                for (dx, dy) in [(1usize, 0usize), (0, 1)] {
                    let (qx, qy) = (x + dx, y + dy);
                    let Some(j) = look.index(qx, qy) else {
                        continue;
                    };
                    if node[j] < 0 {
                        continue;
                    }
                    let c = ((differ(x, y) + differ(qx, qy) + floor) * scale) as i64;
                    graph.add_edge(n, node[j] as usize, c, c);
                }
            }
            cost += graph.solve();
            for (n, &(x, y)) in cells.iter().enumerate() {
                if graph.on_source_side(n) {
                    continue;
                }
                let (i, g) = (look.index(x, y).unwrap(), y * gw + x);
                labels[g] = k as i16;
                laid_value[g] = look.value[i];
                laid_inner[g] = look.inner[i];
                laid_detail[g] = look.detail[i];
                laid_light[g] = look.light[i];
                laid_blown[g] = look.blown[i];
            }
        }
        if !progress(0.1 + 0.8 * (step + 1) as f64 / order.len() as f64) {
            return None;
        }
    }
    Some((labels, cost, shared))
}

/// Softened: each cell's share of each frame, the mean over the cells `blend` around it of those whose frame
/// covers this cell (a frame never given where it does not see). Of frames with as many cells, the first.
fn soften(
    labels: &[i16],
    looks: &[Look],
    gw: usize,
    gh: usize,
    blend: i64,
) -> (Vec<i16>, Vec<f32>) {
    let mut soft_frames = vec![-1i16; gw * gh * KEPT];
    let mut soft_shares = vec![0.0f32; gw * gh * KEPT];
    soft_frames
        .par_chunks_mut(gw * KEPT)
        .zip(soft_shares.par_chunks_mut(gw * KEPT))
        .enumerate()
        .for_each(|(y, (sf, ss))| {
            let mut counts: Vec<(i16, f32)> = Vec::with_capacity(9);
            for x in 0..gw {
                counts.clear();
                for dy in -blend..=blend {
                    for dx in -blend..=blend {
                        let (qx, qy) = (x as i64 + dx, y as i64 + dy);
                        if !(qx >= 0 && qy >= 0 && qx < gw as i64 && qy < gh as i64) {
                            continue;
                        }
                        let l = labels[qy as usize * gw + qx as usize];
                        if !(l >= 0 && looks[l as usize].index(x, y).is_some()) {
                            continue;
                        }
                        match counts.iter_mut().find(|c| c.0 == l) {
                            Some(c) => c.1 += 1.0,
                            None => counts.push((l, 1.0)),
                        }
                    }
                }
                counts.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                counts.truncate(KEPT);
                let sum = counts.iter().fold(0.0f32, |s, c| s + c.1);
                for (k, c) in counts.iter().enumerate() {
                    sf[x * KEPT + k] = c.0;
                    ss[x * KEPT + k] = c.1 / sum.max(1e-6);
                }
            }
        });
    (soft_frames, soft_shares)
}

/// Each frame as the grid sees it: where it covers, the log of its corrected luminance and how far from its edges.
#[derive(Default)]
pub(crate) struct Look {
    pub(crate) x0: usize,
    pub(crate) y0: usize,
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) value: Vec<f32>,
    /// From 0 at its edge to 1 a half of its short side in; -1 outside.
    pub(crate) inner: Vec<f32>,
    /// How much fine detail it has there: the log of the mean size of its luminance's Laplacian (of the log) at
    /// its finest level, over the cell and the cells around. Where two frames see the same, the one with less is
    /// blurred: shaken, or out of focus.
    pub(crate) detail: Vec<f32>,
    /// How far that is to be believed, up to 1: in the dark the noise is what is fine, and the frame with more of
    /// it is the worse one.
    pub(crate) light: Vec<f32>,
    /// How far its light there is lost, 0 to 1: a channel at the sensor's white or next to it.
    pub(crate) blown: Vec<f32>,
    /// The light its frame was given (`Frame::exposure`).
    pub(crate) exposure: f64,
}

impl Look {
    /// Where in its own cells the grid's cell (x, y) is, if it sees it.
    #[inline(always)]
    pub(crate) fn index(&self, x: usize, y: usize) -> Option<usize> {
        if !(x >= self.x0 && y >= self.y0) {
            return None;
        }
        let (u, v) = (x - self.x0, y - self.y0);
        if !(u < self.w && v < self.h) {
            return None;
        }
        let i = v * self.w + u;
        (self.inner[i] >= 0.0).then_some(i)
    }
}

/// How far the light is lost about `p`: the brightest of the three channels at nine places up to `reach` pixels away
/// (`picture::lost`), their mean.
fn blown(picture: &Picture, p: (f64, f64), reach: f64) -> f32 {
    let mut sum = 0.0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let x = (p.0 + dx as f64 * reach).round();
            let y = (p.1 + dy as f64 * reach).round();
            let Some(c) = picture.sample(
                x.max(0.0).min((picture.width - 1) as f64),
                y.max(0.0).min((picture.height - 1) as f64),
            ) else {
                continue;
            };
            sum += lost(c[0].max(c[1]).max(c[2]));
        }
    }
    sum / 9.0
}

/// Frame `i` on the grid: for each cell its outline covers, the log of its luminance (corrected by its exposure,
/// from the luminance level nearest the cell's size), how far in from its edges, and its detail.
fn look(
    v: &Frame,
    i: usize,
    plan: &Plan,
    cell: usize,
    gw: usize,
    gh: usize,
    photometric: &Photometric,
) -> Look {
    let (mut lo, mut hi) = ((i64::MAX, i64::MAX), (i64::MIN, i64::MIN));
    let (w, h, n) = (v.picture.width as f64, v.picture.height as f64, 32);
    for k in 0..=n {
        let t = k as f64 / n as f64;
        for (x, y) in [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)] {
            let Some(p) = plan
                .projection
                .place(plan.middle.apply(v.direction(x - 0.5, y - 0.5)))
            else {
                continue;
            };
            let (px, py) = (
                ((p.0 * plan.focal + plan.origin.0) / cell as f64) as i64,
                ((p.1 * plan.focal + plan.origin.1) / cell as f64) as i64,
            );
            lo = (lo.0.min(px), lo.1.min(py));
            hi = (hi.0.max(px), hi.1.max(py));
        }
    }
    if !(lo.0 <= hi.0) {
        return Look::default();
    }
    let (x0, y0) = ((lo.0 - 1).max(0), (lo.1 - 1).max(0));
    let (x1, y1) = ((hi.0 + 1).min(gw as i64 - 1), (hi.1 + 1).min(gh as i64 - 1));
    if !(x0 <= x1 && y0 <= y1) {
        return Look::default();
    }
    let (x0, y0, x1, y1) = (x0 as usize, y0 as usize, x1 as usize, y1 as usize);
    let (lw, lh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut look = Look {
        x0,
        y0,
        w: lw,
        h: lh,
        value: vec![0.0; lw * lh],
        inner: vec![-1.0; lw * lh],
        detail: vec![],
        light: vec![0.0; lw * lh],
        blown: vec![0.0; lw * lh],
        exposure: v.exposure,
    };
    // The level whose pixels are nearest a cell's size in the frame: the frame's pixels a plan pixel, at its
    // middle.
    let ratio = v.camera.focal / plan.focal * cell as f64;
    let mut level = 0;
    for (k, l) in v.levels.iter().enumerate() {
        if l.scale <= ratio.max(1.0) {
            level = k;
        }
    }
    let (lum, fine) = (&v.levels[level], &v.levels[0]);
    let mut raw = vec![-1.0f32; lw * lh];
    let half = 0.5 * w.min(h);
    // What the frame was given beyond the reference is not counted as light: it may be the sensor's gain, which
    // makes the noise brighter with the rest.
    let less = steady::exp(-v.exposure.max(0.0)) as f32;
    let lg = |j: usize| -> f32 { steady::lnf(fine.values[j].max(1e-4)) };
    for cy in y0..=y1 {
        for cx in x0..=x1 {
            let (px, py) = (cx * cell + cell / 2, cy * cell + cell / 2);
            let Some(d) = plan.direction(px.min(plan.width - 1), py.min(plan.height - 1)) else {
                continue;
            };
            let Some(p) = v.project(d) else { continue };
            let edge = (p.0 + 0.5)
                .min(w - 0.5 - p.0)
                .min(p.1 + 0.5)
                .min(h - 0.5 - p.1)
                - EDGE;
            if !(edge > 0.0) {
                continue;
            }
            let Some(l) = lum.sample((p.0 + 0.5) / lum.scale - 0.5, (p.1 + 0.5) / lum.scale - 0.5)
            else {
                continue;
            };
            let k = (cy - y0) * lw + (cx - x0);
            look.value[k] = steady::lnf(l.max(1e-4) / photometric.factor(i, v, p.0, p.1));
            look.inner[k] = (edge / half).min(1.0) as f32;
            let least = l * less;
            look.light[k] = least * least / (least * least + DIM * DIM);
            look.blown[k] = blown(&v.picture, p, ratio / 2.0);
            // The detail: the Laplacian at the finest level, at points a pixel or more apart across the cell.
            let (fx, fy) = (
                (p.0 + 0.5) / fine.scale - 0.5,
                (p.1 + 0.5) / fine.scale - 0.5,
            );
            let reach = ((ratio / fine.scale / 2.0).round() as i64).max(1);
            let stride = (reach / 2).max(1) as usize;
            let (mut sum, mut count) = (0.0f32, 0.0f32);
            for dy in (-reach..=reach).step_by(stride) {
                for dx in (-reach..=reach).step_by(stride) {
                    let (x, y) = (fx.round() as i64 + dx, fy.round() as i64 + dy);
                    if !(x >= 1
                        && y >= 1
                        && x < fine.width as i64 - 1
                        && y < fine.height as i64 - 1)
                    {
                        continue;
                    }
                    let c = y as usize * fine.width + x as usize;
                    sum += (4.0 * lg(c)
                        - lg(c - 1)
                        - lg(c + 1)
                        - lg(c - fine.width)
                        - lg(c + fine.width))
                    .abs();
                    count += 1.0;
                }
            }
            raw[k] = if count > 0.0 { sum / count } else { -1.0 };
        }
    }
    // Smoothed over the cells around (two each way), where the frame covers.
    look.detail = vec![0.0; lw * lh];
    for v in 0..lh {
        for u in 0..lw {
            if !(look.inner[v * lw + u] >= 0.0) {
                continue;
            }
            let (mut sum, mut count) = (0.0f32, 0.0f32);
            for dv in -2i64..=2 {
                for du in -2i64..=2 {
                    let (a, b) = (u as i64 + du, v as i64 + dv);
                    if !(a >= 0 && b >= 0 && a < lw as i64 && b < lh as i64) {
                        continue;
                    }
                    let r = raw[b as usize * lw + a as usize];
                    if !(r >= 0.0) {
                        continue;
                    }
                    sum += r;
                    count += 1.0;
                }
            }
            look.detail[v * lw + u] =
                steady::lnf(0.01 + if count > 0.0 { sum / count } else { 0.0 });
        }
    }
    look
}
