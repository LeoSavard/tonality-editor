// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A phone's panorama merged as the phone merges it (docs/research/multi-frame-and-denoise.md, "The phone's own
//! merge, here"): Tonalité for iPhone's `Stitch` (tonalite-ios, Packages/TonaliteKit/Sources/Stitch; its
//! docs/PANORAMA.md says why each step is what it is), written again file for file, so that a package carried on
//! here gives the picture the phone itself would have made of it. `pano` is the server's own solve, kept beside it
//! for any camera's frames; this is the phone's method for the phone's packages, and each says in its result
//! which made it.
//!
//! The steps: each direction's mosaic developed by the editor's ingest (`mosaic`), aligned on the pictures within
//! half a degree of where the phone's motion said (`align`), matched (`matches`), adjusted together with the lens
//! and, where the camera moved between frames, where it stood (`adjust`), their exposures brought together
//! (`photometric`), the seams cut where the frames agree (`seams`, `maxflow`), and the picture drawn (`render`).
//!
//! Everything is computed in the phone's order and at its precision: `f32` where the phone has `Float`, sums added
//! in the same sequence, the first of equals where it takes the first. What runs on every core here is what gives
//! the same answer in any order. `contract/phone/panorama-merge.json`, made by the phone's tests, holds what the
//! phone's merge decides of two made-up panoramas; `contract` draws the same pictures and holds this merge to it.
//! `METHOD` is the phone's `Merge.method`: when the phone's changes, that file changes with it and the test here
//! fails until this follows.

// Written as the phone has it. A test that is false of a number that is none (`!(a > b)`, the phone's
// `guard a > b else`) stays that test, and a value held between two bounds by `max` and `min` stays held: a number
// that is none comes out a bound, where `clamp` would pass it on.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::manual_clamp)]

pub mod adjust;
pub mod align;
pub mod colours;
#[cfg(test)]
mod contract;
#[cfg(feature = "editor")]
pub mod editor;
pub mod frame;
pub mod lens;
pub mod matches;
mod maxflow;
pub mod meet;
pub mod mosaic;
pub mod photometric;
pub mod picture;
pub mod render;
pub mod rotation;
pub mod seams;
pub mod steady;
mod tones;
pub mod whole;

use crate::{burst, package};
use frame::Frame;
use photometric::Photometric;
use render::{Plan, Projection, Rendered};
use rotation::{Intrinsics, Rotation};
use seams::Seams;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The method's name and number, the last of every merge's notes: the phone's `Merge.method`.
///
/// 2 (2026-12-24): the frames' gains are levelled on the middle one of them, not on the frame the others are
/// placed from; each frame has a colour; the tone smoothing is of red, green and blue each (`photometric`).
///
/// 3 (2026-12-24): once the seams are cut, the frames are made to meet along them (`meet`); a frame's warp is a
/// grid as fine as whoever fitted it made it, 8 × 8 points or 29 × 29.
///
/// 4 (2026-12-24): the fits read the dark places two frames share, each believed by its light, where they read
/// only what is over a hundredth of white; the tone smoothing gives way to what moved and is held less; the seams
/// take the noise of a dark place for detail no more (`colours::Sight::weight`, `tones`, `seams::Look::light`).
pub const METHOD: &str = "Tonalité stitch 5";

/// The exposure Tonalité's editor shows a camera's mosaic DNG at, whatever the file's own BaselineExposure: a
/// merge of the camera's frames is written to open as bright as its middle frame does in the editor.
pub const EDITOR_EXPOSURE: f32 = 1.15;

/// How far from where the phone's motion said a panorama's frame is searched for, radians.
const PANORAMA_RANGE: f64 = 0.5 * std::f64::consts::PI / 180.0;
/// The pitch past which a panorama's view counts as steep, radians.
const STEEP: f64 = 60.0 * std::f64::consts::PI / 180.0;

/// What a merge may leave out, and how large it may be.
#[derive(Clone, Debug)]
pub struct Options {
    /// The tone smoothing pass (`Photometric::smoothed_at`).
    pub smooth_tones: bool,
    /// Each place taken from one frame, the seams cut where the frames agree.
    pub cut_seams: bool,
    /// The frames, their lens and what the camera's own move left, fitted together.
    pub adjust: bool,
    /// Once the seams are cut, the frames made to meet along them (`meet`).
    pub meet: bool,
    /// The most pixels the picture may have: more, and it is written smaller.
    pub max_pixels: usize,
    /// The longest side the picture may have, 0 for any: the phone has no such limit; the editor here opens a
    /// picture longer than its graphics card's textures at a whole fraction of its size (`Limits`).
    pub max_edge: usize,
    /// Decide here, whatever the package's folder says a merge of it decided already (`Decided`).
    pub decide: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            smooth_tones: true,
            cut_seams: true,
            adjust: true,
            meet: true,
            max_pixels: 150_000_000,
            max_edge: 0,
            decide: false,
        }
    }
}

/// What a merge decided, as numbers: the phone's `Merge.Solution`, field for field, as its JSON has it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Solution {
    pub method: String,
    /// The frame the others were placed from.
    pub root: usize,
    pub frames: Vec<Placed>,
    /// The surface the cameras stood before (round, x, y, z), if they were found to have moved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<Vec<f64>>,
    /// Each lens's fall-off: a, b and the farthest r² it was measured at.
    pub falloff: BTreeMap<String, Vec<f64>>,
    pub projection: Projection,
    /// World → the picture's middle, row-major.
    pub middle: Vec<f64>,
    pub plan_focal: f64,
    pub origin: Vec<f64>,
    pub width: usize,
    pub height: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seams: Option<Cut>,
    pub baseline_exposure: f32,
    /// What the frames' values were divided by to fit under the file's white (`Rendered::headroom`).
    pub headroom: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Placed {
    pub name: String,
    /// World → camera, row-major.
    pub rotation: Vec<f64>,
    pub focal: f64,
    pub cx: f64,
    pub cy: f64,
    pub k1: f64,
    pub k2: f64,
    /// Where the camera stood, if it was found to have moved between frames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stand: Option<Vec<f64>>,
    /// The frame's warp: every point's displacement across, then every point's down, of a square grid (the
    /// adjustment's 8 × 8 points, or the 29 × 29 of a frame moved to meet its neighbours, `meet`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warp: Option<Vec<f32>>,
    /// The log of what its picture is divided by; what its red, green and blue are each divided by besides; and
    /// its three tone grids', red's, green's then blue's.
    pub gain: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Vec<f32>>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Cut {
    pub cell: usize,
    pub width: usize,
    pub height: usize,
    /// The cells given to each frame.
    pub cells: Vec<usize>,
    /// Which cells: the grid's labels as runs (`Seams::runs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs: Option<Vec<i64>>,
}

/// What a merge of a panorama decided, as the phone writes it beside its merged picture (`DECIDED_NAME`, its
/// `Merge.Decided`) and as it travels with the package: whoever has it and the frames draws the same picture
/// without searching or fitting anything again (`drawn`). Two merges that each decide for themselves need not
/// agree: the frames each develops on its own graphics hardware differ in a few values in a hundred thousand, and a search
/// can land elsewhere for less (docs/research/multi-frame-and-denoise.md, "The phone's own merge, here").
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Decided {
    pub version: u32,
    pub method: String,
    /// The merge's notes, the last of them the picture's size.
    pub notes: Vec<String>,
    pub solution: Solution,
}

/// The file a panorama's folder keeps what its merge decided in.
pub const DECIDED_NAME: &str = "merge.json";

impl Decided {
    /// What `folder`'s merge decided, if it was written there and reads.
    pub fn read(folder: &Path) -> Option<Decided> {
        serde_json::from_slice(&std::fs::read(folder.join(DECIDED_NAME)).ok()?).ok()
    }

    /// Whether this is this method's and of these frames, and whole: what `drawn` asks of it.
    pub fn fits(&self, frames: &[Frame]) -> Result<(), String> {
        fits(self, frames)
    }

    /// The same decisions for a larger picture, and how many times larger: every frame where it was found to
    /// look, with its lens, its exposure and its share of the picture, the picture's own scale alone changed. The
    /// phone writes a picture at 150 million pixels at most, for its memory, so a large panorama's is smaller than
    /// its frames (docs/research/multi-frame-and-denoise.md, "Against the server's own solve"); this is that
    /// picture at the frames' own scale, or as near it as `limits` allow. The seams are the same ones on a grid
    /// whose cells are as much larger, to the nearest pixel: each new cell is given the frame of the cell that
    /// was at its middle. `None` when the picture would be no larger, or by under a fiftieth.
    pub fn larger(&self, limits: &Limits) -> Option<(Decided, f64)> {
        let s = &self.solution;
        let (w, h) = (s.width as f64, s.height as f64);
        // A pixel of the first frame a pixel of the picture: what the merge plans when nothing limits it.
        let mut by = s.frames.first()?.focal / s.plan_focal;
        if limits.max_edge > 0 {
            by = by.min(limits.max_edge as f64 / w.max(h));
        }
        if limits.max_pixels > 0 {
            by = by.min((limits.max_pixels as f64 / (w * h)).sqrt());
        }
        if !(by >= 1.02) {
            return None;
        }
        let (width, height) = ((w * by).round() as usize, (h * by).round() as usize);
        let seams = match &s.seams {
            Some(cut) => {
                let was = Seams::labels(cut.runs.as_ref()?, cut.width * cut.height)?;
                let cell = ((cut.cell as f64 * by).round() as usize).max(1);
                let (gw, gh) = (width.div_ceil(cell), height.div_ceil(cell));
                // The cell of the grid as it was under the middle of cell `i` of the new one.
                let under = |i: usize, most: usize| {
                    ((((i as f64 + 0.5) * cell as f64 / by) / cut.cell as f64) as usize)
                        .min(most - 1)
                };
                let columns: Vec<usize> = (0..gw).map(|x| under(x, cut.width)).collect();
                let mut cells = vec![0usize; cut.cells.len()];
                let mut runs: Vec<i64> = vec![];
                for y in 0..gh {
                    let row = under(y, cut.height) * cut.width;
                    for &x in &columns {
                        let label = was[row + x] as i64;
                        if let Some(n) = cells.get_mut(label as usize).filter(|_| label >= 0) {
                            *n += 1;
                        }
                        match runs.as_mut_slice() {
                            [.., last, n] if *last == label => *n += 1,
                            _ => runs.extend([label, 1]),
                        }
                    }
                }
                Some(Cut {
                    cell,
                    width: gw,
                    height: gh,
                    cells,
                    runs: Some(runs),
                })
            }
            None => None,
        };
        let mut notes = self.notes.clone();
        // Before the method's name, which stays the last of the notes before the picture's size.
        notes.insert(
            notes.len().saturating_sub(2),
            format!(
                "drawn {by:.3} times larger than the {} × {} it was decided at",
                s.width, s.height
            ),
        );
        Some((
            Decided {
                version: self.version,
                method: self.method.clone(),
                notes,
                solution: Solution {
                    plan_focal: s.plan_focal * by,
                    origin: s.origin.iter().map(|o| o * by).collect(),
                    width,
                    height,
                    seams,
                    ..s.clone()
                },
            },
            by,
        ))
    }
}

/// How large a picture this machine may be asked for: the phone's own limit is its memory (`Options::max_pixels`,
/// 150 million); a server's are its file's and its editor's. Tonalité's editor shows and exports a picture of any
/// size at its own pixels (one larger than a graphics card's texture in tiles, `tonality-worker`'s `regions`), so
/// what is left is what the files hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most pixels, 0 for any.
    pub max_pixels: usize,
    /// The longest side, 0 for any.
    pub max_edge: usize,
}

impl Limits {
    /// The editor's: 600 million pixels, which as the half floats of a linear DNG are 3.6 GB before their
    /// compression, under the 4 GB a classic TIFF's offsets reach (`tonality_raw::dng_write`); and 65,535 pixels a
    /// side, the most a JPEG export has. A machine's memory may hold a picture to less (`ways`).
    pub const EDITOR: Limits = Limits {
        max_pixels: 600_000_000,
        max_edge: 65_535,
    };
}

/// A merge: its picture, what was done and what was decided.
pub struct Merged {
    pub picture: Rendered,
    /// What the merge did, a line a step; the last says the picture's size.
    pub notes: Vec<String>,
    /// The notes as the picture's file carries them (its ImageDescription): all but the last, in one line.
    pub description: String,
    pub solution: Solution,
    /// TIFF's orientation for the picture.
    pub orientation: u16,
    /// When the panorama's first frame was taken, ISO 8601, where the merge was of a package.
    pub taken: Option<String>,
    /// The picture was drawn as a merge had decided already (the phone's), nothing searched or fitted here.
    pub as_decided: bool,
    /// How many times larger than it was decided at, where it was drawn larger (`drawn_larger`).
    pub larger: Option<f64>,
}

impl Merged {
    /// What this merge decided, as it is written beside its picture.
    pub fn decided(&self) -> Decided {
        Decided {
            version: 1,
            method: self.solution.method.clone(),
            notes: self.notes.clone(),
            solution: self.solution.clone(),
        }
    }
}

/// What a merge says of its progress: the step's name and the share of it done. Answering false stops the merge.
pub type Progress<'a> = dyn Fn(&str, f64) -> bool + Sync + 'a;

const STOPPED: &str = "the merge was stopped";

/// The panorama in `folder`, a package as Tonalité for iPhone writes it (`package`), merged as the phone merges
/// it. A direction whose burst was kept and not merged yet is merged here first (`burst`). `develop`: the
/// editor's ingest for one mosaic (`mosaic::Develop`).
pub fn merge(
    folder: &Path,
    options: &Options,
    develop: &mosaic::Develop,
    progress: &Progress,
) -> Result<Merged, String> {
    let developed = self::develop(folder, &Pictures::Developed(develop), progress)?;
    // What the phone's merge of this panorama decided, if it came with the package and is this method's: the
    // picture is then the phone's. Decisions that do not fit these frames are left, and the merge decides.
    let decided = (!options.decide)
        .then(|| Decided::read(folder))
        .flatten()
        .filter(|d| fits(d, &developed.frames).is_ok());
    let mut merged = match decided {
        Some(decided) => drawn(developed.frames, &decided, progress)?,
        None => panorama(developed.frames, developed.notes, options, progress)?,
    };
    merged.taken = Some(developed.taken);
    Ok(merged)
}

/// Whether what was decided is this method's and of these frames, and whole.
fn fits(decided: &Decided, frames: &[Frame]) -> Result<(), String> {
    let s = &decided.solution;
    if s.method != METHOD {
        return Err(format!("decided by {}: this merge is {METHOD}", s.method));
    }
    let grid = 3 * photometric::NODES;
    // A warp: every point's displacement across, then every point's down, of a square grid.
    let warped =
        |v: &Vec<f32>| v.len().is_multiple_of(2) && lens::Warp::side_of(v.len() / 2).is_some();
    let whole = s.frames.len() == frames.len()
        && s.frames.iter().zip(frames).all(|(p, f)| {
            p.name == f.name
                && p.rotation.len() == 9
                && p.stand.as_ref().is_none_or(|v| v.len() == 3)
                && p.warp.as_ref().is_none_or(warped)
                && p.colour.as_ref().is_none_or(|v| v.len() == 3)
                && p.tone.as_ref().is_none_or(|v| v.len() == grid)
        })
        && s.middle.len() == 9
        && s.origin.len() == 2
        && s.surface.as_ref().is_none_or(|v| v.len() == 4)
        && s.headroom > 0.0
        && s.width > 0
        && s.height > 0
        && !decided.notes.is_empty();
    if whole {
        Ok(())
    } else {
        Err("what was decided is not of these frames".into())
    }
}

/// A panorama's developed frames drawn as a merge already decided, on the phone or here (`Decided`): nothing is
/// searched or fitted, each frame is put where it was found to look, with its lens, its exposure and its share of
/// the picture, and the picture drawn. Of the same frames it is the picture that merge made, but for what the two
/// develops round differently. An error when what was decided is another method's or of other frames.
pub fn drawn(frames: Vec<Frame>, decided: &Decided, progress: &Progress) -> Result<Merged, String> {
    let headroom = decided.solution.headroom;
    let mut merged = drawn_as(frames, decided, Some(headroom), progress)?;
    merged.solution.baseline_exposure = decided.solution.baseline_exposure;
    Ok(merged)
}

/// `drawn`, at the frames' own scale or as near it as `limits` allow (`Decided::larger`): the same picture,
/// larger. What the values are divided by to fit under the file's white is found again, since a frame drawn
/// larger keeps brighter points; the picture opens as bright. An error when it would be no larger.
pub fn drawn_larger(
    frames: Vec<Frame>,
    decided: &Decided,
    limits: &Limits,
    progress: &Progress,
) -> Result<Merged, String> {
    fits(decided, &frames)?;
    let (larger, by) = decided
        .larger(limits)
        .ok_or("the picture is as large as its frames, or as the limits allow, already")?;
    let mut merged = drawn_as(frames, &larger, None, progress)?;
    merged.larger = Some(by);
    Ok(merged)
}

fn drawn_as(
    mut frames: Vec<Frame>,
    decided: &Decided,
    headroom: Option<f32>,
    progress: &Progress,
) -> Result<Merged, String> {
    fits(decided, &frames)?;
    let s = &decided.solution;
    let nine = |v: &[f64]| -> Rotation { Rotation(std::array::from_fn(|k| v[k])) };
    let surface = s.surface.as_ref().map(|v| lens::Surface {
        round: v[0],
        x: v[1],
        y: v[2],
        z: v[3],
    });
    for (f, p) in frames.iter_mut().zip(&s.frames) {
        f.rotation = nine(&p.rotation);
        f.camera = Intrinsics {
            focal: p.focal,
            cx: p.cx,
            cy: p.cy,
        };
        f.distortion = lens::Distortion::new(p.k1, p.k2);
        f.stand = p
            .stand
            .as_ref()
            .zip(surface)
            .map(|(c, surface)| lens::Stand {
                centre: [c[0], c[1], c[2]],
                surface,
            });
        f.warp = p.warp.as_ref().and_then(|w| {
            let n = w.len() / 2;
            lens::Warp::new(
                f.picture.width as f64,
                f.picture.height as f64,
                w[..n].to_vec(),
                w[n..].to_vec(),
            )
        });
    }
    let photometric = Photometric {
        gains: s.frames.iter().map(|p| p.gain).collect(),
        falloff: s
            .falloff
            .iter()
            .filter(|(_, v)| v.len() >= 2)
            .map(|(lens, v)| (lens.clone(), (v[0], v[1])))
            .collect(),
        reach: s
            .falloff
            .iter()
            .filter(|(_, v)| v.len() >= 3)
            .map(|(lens, v)| (lens.clone(), v[2]))
            .collect(),
        colour: if s.frames.iter().all(|p| p.colour.is_some()) {
            s.frames
                .iter()
                .map(|p| {
                    let c = p.colour.as_deref().unwrap_or(&[0.0; 3]);
                    [c[0], c[1], c[2]]
                })
                .collect()
        } else {
            vec![]
        },
        tone: if s.frames.iter().all(|p| p.tone.is_some()) {
            s.frames
                .iter()
                .map(|p| p.tone.clone().unwrap_or_default())
                .collect()
        } else {
            vec![]
        },
        ..Default::default()
    };
    let plan = Plan {
        projection: s.projection,
        middle: nine(&s.middle),
        focal: s.plan_focal,
        origin: (s.origin[0], s.origin[1]),
        width: s.width,
        height: s.height,
        orientation: 1,
    };
    let seams = match &s.seams {
        Some(cut) => {
            if !progress("Cutting seams", 0.0) {
                return Err(STOPPED.into());
            }
            Some(
                cut.runs
                    .as_ref()
                    .and_then(|runs| Seams::labels(runs, cut.width * cut.height))
                    .and_then(|labels| {
                        Seams::decided(
                            &frames,
                            &plan,
                            &photometric,
                            cut.cell,
                            (cut.width, cut.height),
                            labels,
                        )
                    })
                    .ok_or("what was decided does not say where its seams are")?,
            )
        }
        None => None,
    };
    let lines = decided.notes[..decided.notes.len() - 1].to_vec();
    let mut merged = draw(
        frames,
        &plan,
        &photometric,
        seams.as_ref(),
        lines,
        s.root,
        EDITOR_EXPOSURE,
        headroom,
        progress,
    )?;
    merged.as_decided = true;
    Ok(merged)
}

/// A panorama's folder read and its frames developed.
pub struct Developed {
    pub frames: Vec<Frame>,
    /// When the first frame was taken, ISO 8601.
    pub taken: String,
    pub notes: Vec<String>,
}

/// Where a panorama's developed frames come from.
pub enum Pictures<'a> {
    /// Each direction's mosaic developed here, by the editor's ingest.
    Developed(&'a mosaic::Develop<'a>),
    /// Developed elsewhere, handed in by the frame's file name: this merge checked against the phone's on the
    /// frames the phone itself developed (`tonality-dev pano-package --pictures`).
    Given(&'a (dyn Fn(&str) -> Result<picture::Picture, String> + Sync)),
}

/// The first half of `merge`: the folder read, each direction's mosaic developed.
pub fn develop(
    folder: &Path,
    pictures: &Pictures,
    progress: &Progress,
) -> Result<Developed, String> {
    let pano = package::Package::read(folder)?;
    let count = pano.frames.len();
    if count < 2 {
        return Err("a panorama needs two frames".into());
    }
    let read =
        |name: &str| mosaic::Mosaic::read(&folder.join(name)).map_err(|e| format!("{name}: {e}"));
    // The light each frame recorded, against the first's, where the record says every one's exposure: each is
    // developed as its own exposure made it. That is its seconds × ISO over the gain its DNG states
    // (`BaselineExposure`): an iPhone's sensor gives a frame a part of its ISO and leaves the rest to that, another
    // part from one exposure to the next. Where the record says no exposure, that gain alone.
    let asked: Vec<f64> = pano
        .frames
        .iter()
        .map(|f| f.exposure_seconds.unwrap_or(0.0) * f.iso.unwrap_or(0.0))
        .collect();
    let said = asked.iter().all(|l| *l > 0.0 && l.is_finite());
    let mut first_light: Option<f64> = None;
    let mut reference: Option<f32> = None;
    let mut frames: Vec<Frame> = Vec::with_capacity(count);
    let (mut bursts, mut burst_frames, mut light) = (0usize, 0usize, 0.0f64);
    for (k, f) in pano.frames.iter().enumerate() {
        if !progress("Developing", k as f64 / count as f64) {
            return Err(STOPPED.into());
        }
        // One frame's mosaic at a time: read (or merged from its burst), developed, let go.
        let kept: Vec<&str> = f
            .burst
            .iter()
            .flatten()
            .filter_map(|b| b.file.as_deref())
            .collect();
        let dng = if f.merged.is_none() && kept.len() >= 2 {
            let burst = kept
                .iter()
                .map(|name| read(name))
                .collect::<Result<Vec<_>, _>>()?;
            let (merged, effective) = merge_burst(burst).map_err(|e| format!("{}: {e}", f.file))?;
            (bursts, burst_frames, light) =
                (bursts + 1, burst_frames + kept.len(), light + effective);
            Some(merged)
        } else {
            if let Some(m) = &f.merged {
                (bursts, burst_frames, light) =
                    (bursts + 1, burst_frames + m.frames, light + m.effective);
            }
            match pictures {
                Pictures::Developed(_) => Some(read(&f.file)?),
                Pictures::Given(_) => None,
            }
        };
        // Pictures developed elsewhere come without what their files state: it is read here, where there are files.
        let stated = match &dng {
            Some(dng) => dng.baseline_exposure,
            None if said => read(&f.file).map_or(0.0, |dng| dng.baseline_exposure),
            None => 0.0,
        };
        let recorded = asked[k] / steady::exp2(stated as f64);
        let share = recorded / *first_light.get_or_insert(recorded);
        let picture = match (pictures, &dng) {
            (Pictures::Developed(develop), Some(dng)) => {
                let first = *reference.get_or_insert(dng.baseline_exposure);
                let scale = if said {
                    1.0
                } else {
                    steady::exp2f(dng.baseline_exposure - first)
                };
                let picture = mosaic::develop(dng, scale, develop);
                if said {
                    picture.map(|p| p.whitened(share as f32))
                } else {
                    picture
                }
            }
            (Pictures::Given(given), _) => given(&f.file),
            (Pictures::Developed(_), None) => unreachable!("a frame developed here was read"),
        }
        .map_err(|e| format!("{}: {e}", f.file))?;
        let camera = Intrinsics::from_matrix(f.intrinsics)
            .or_else(|| {
                f.field_of_view
                    .map(|v| Intrinsics::from_field_of_view(v, f.width, f.height))
            })
            .unwrap_or_else(|| Intrinsics::from_field_of_view(70.0, picture.width, picture.height));
        let mut frame = Frame::new(&f.file, &pano.lens, picture, Rotation(f.rotation.m), camera);
        if said {
            frame.exposure = steady::ln(share);
        }
        frames.push(frame);
    }
    let mut notes = vec![format!(
        "panorama of {count} frames, {}{}",
        pano.lens,
        if pano.exposure_held {
            ", exposure held"
        } else {
            ""
        }
    )];
    if bursts > 0 {
        notes.push(format!(
            "{bursts} directions merged from {burst_frames} of the sensor's frames, {:.1} frames' light each on average",
            light / bursts as f64
        ));
    }
    let most = frames
        .iter()
        .fold(f64::NEG_INFINITY, |m, f| m.max(f.exposure));
    let least = frames.iter().fold(f64::INFINITY, |m, f| m.min(f.exposure));
    if most - least > 0.1 * std::f64::consts::LN_2 {
        notes.push(format!(
            "each direction exposed on its own, {:+.1} to {:+.1} stops from the first",
            least / std::f64::consts::LN_2,
            most / std::f64::consts::LN_2
        ));
    }
    Ok(Developed {
        frames,
        taken: pano.taken,
        notes,
    })
}

/// When a package was taken, as its merged picture's file says it: EXIF's date and time by the phone's own clock
/// (`YYYY:MM:DD HH:MM:SS`), as the phone's merge writes it, and how far that clock was from UTC (`+HH:MM`).
/// `taken` is the record's, in UTC (`2026-12-18T07:30:15Z`); the phone names the package's folder by its own
/// clock (`panorama-20261218-093015`), which tells the two apart. A folder named otherwise: UTC, and its offset
/// says so. `None` for a `taken` that is no such date: no date is written rather than a wrong one.
pub fn taken_local(folder: &str, taken: &str) -> Option<(String, String)> {
    let number = |s: &str| -> Option<i64> {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    // Days since 1970-01-01 of a date of the Gregorian calendar, and back (the usual whole-number forms, by
    // eras of 400 years from a March 1st).
    let days = |y: i64, m: i64, d: i64| -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let (era, month) = (y.div_euclid(400), if m > 2 { m - 3 } else { m + 9 });
        let year = y - era * 400;
        let day = (153 * month + 2) / 5 + d - 1;
        era * 146_097 + year * 365 + year / 4 - year / 100 + day - 719_468
    };
    let date = |days: i64| -> (i64, i64, i64) {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let day = z - era * 146_097;
        let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
        let of_year = day - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let m = if month < 10 { month + 3 } else { month - 9 };
        (
            year + era * 400 + i64::from(m <= 2),
            m,
            of_year - (153 * month + 2) / 5 + 1,
        )
    };
    let seconds = |y: &str, mo: &str, d: &str, h: &str, mi: &str, s: &str| -> Option<i64> {
        let (y, mo, d, h, mi, s) = (
            number(y)?,
            number(mo)?,
            number(d)?,
            number(h)?,
            number(mi)?,
            number(s)?,
        );
        ((1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60 && s < 61)
            .then(|| days(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s)
    };
    // 2026-12-18T07:30:15Z, with or without a fraction of a second.
    let t = taken.strip_suffix('Z')?;
    let t = t.split_once('.').map_or(
        t,
        |(whole, fraction)| if number(fraction).is_some() { whole } else { t },
    );
    if !(t.len() == 19 && t.is_ascii() && [4, 7, 10, 13, 16].map(|i| t.as_bytes()[i]) == *b"--T::")
    {
        return None;
    }
    let utc = seconds(
        &t[0..4],
        &t[5..7],
        &t[8..10],
        &t[11..13],
        &t[14..16],
        &t[17..19],
    )?;
    // The folder's own date: eight digits, a dash, six digits.
    let b = folder.as_bytes();
    let local = (0..b.len().saturating_sub(14)).find_map(|i| {
        let stamp = folder.get(i..i + 15)?;
        (stamp.as_bytes()[8] == b'-' && (i == 0 || !b[i - 1].is_ascii_digit())).then_some(())?;
        seconds(
            &stamp[0..4],
            &stamp[4..6],
            &stamp[6..8],
            &stamp[9..11],
            &stamp[11..13],
            &stamp[13..15],
        )
    });
    // A clock is a whole number of quarter hours from UTC, at most fourteen hours; the folder is named when the
    // capture begins and `taken` is its first frame, minutes apart at most.
    let offset = local
        .map(|local| ((local - utc) as f64 / 900.0).round() as i64 * 900)
        .filter(|o| o.abs() <= 14 * 3600 && local.is_some_and(|l| (l - utc - o).abs() <= 600))
        .unwrap_or(0);
    let at = utc + offset;
    let (y, m, d) = date(at.div_euclid(86_400));
    let of_day = at.rem_euclid(86_400);
    Some((
        format!(
            "{y:04}:{m:02}:{d:02} {:02}:{:02}:{:02}",
            of_day / 3600,
            of_day / 60 % 60,
            of_day % 60
        ),
        format!(
            "{}{:02}:{:02}",
            if offset < 0 { '-' } else { '+' },
            offset.abs() / 3600,
            offset.abs() / 60 % 60
        ),
    ))
}

/// A direction's kept frames into one: the reference's file with the merged sensels, its levels 16 times the
/// sensor's (the phone's `BurstMerge.merge` of DNGs), and the frames' worth of light it holds.
fn merge_burst(mut frames: Vec<mosaic::Mosaic>) -> Result<(mosaic::Mosaic, f64), String> {
    let first = &frames[0];
    if !frames.iter().all(|f| {
        (f.width, f.height, &f.pattern, f.black, f.white)
            == (
                first.width,
                first.height,
                &first.pattern,
                first.black,
                first.white,
            )
    }) {
        return Err(
            "the frames of a burst are one size, one pattern and one sensor's levels".into(),
        );
    }
    const LEVELS: f32 = 16.0;
    if !(first.width.is_multiple_of(2)
        && first.height.is_multiple_of(2)
        && first.white * LEVELS <= 65535.5)
    {
        return Err("a burst's frames are whole blocks of at most 12 bits".into());
    }
    let (black, white) = (first.black, first.white);
    let data: Vec<&[u16]> = frames.iter().map(|f| &f.sensels[..]).collect();
    let merged = burst::merge(&data, first.width, first.height, black, white, None, None)?;
    if merged.levels != LEVELS {
        return Err("a burst's frames are whole blocks of at most 12 bits".into());
    }
    let mut dng = frames.swap_remove(merged.reference);
    dng.sensels = merged.data;
    dng.black = black * LEVELS;
    dng.white = (white * LEVELS).min(65535.0);
    Ok((dng, merged.effective))
}

/// The second half of `merge`: a panorama's developed frames, each looking where the phone's motion said, merged.
pub fn panorama(
    frames: Vec<Frame>,
    notes: Vec<String>,
    options: &Options,
    progress: &Progress,
) -> Result<Merged, String> {
    if frames.len() < 2 {
        return Err("a panorama needs two frames".into());
    }
    let motion: Vec<Rotation> = frames.iter().map(|f| f.rotation).collect();
    let (max_pixels, max_edge) = (options.max_pixels, options.max_edge);
    // The search about where the motion said is half a degree wide, no more: what the motion leaves, the matches
    // find, which look much farther on their own and are weighed by how surely each is known.
    finish(
        frames,
        EDITOR_EXPOSURE,
        &|frames| {
            let (projection, middle) = shape(frames);
            Plan::covering(
                frames,
                projection,
                middle,
                frames[0].camera.focal,
                max_pixels,
                max_edge,
            )
        },
        None,
        PANORAMA_RANGE,
        notes,
        "where the motion said",
        options.smooth_tones,
        options.cut_seams.then_some(2_000_000),
        options.adjust.then(adjust::Options::default),
        Some(&motion),
        true,
        options.meet.then(meet::Options::default),
        progress,
    )
}

/// The projection for a panorama, and its middle: flat if every frame is within 55° of the middle, else a
/// cylinder if within 60° up and down, else a sphere. The middle's rows level: the horizon stays level; but a flat
/// picture of a steep view (over 60° down or up) has the frames' own rows.
fn shape(frames: &[Frame]) -> (Projection, Rotation) {
    // The middle: the frames' mean direction, by their forward vectors.
    let mut f = [0.0f64; 3];
    for v in frames {
        let d = v.forward();
        f = [f[0] + d[0], f[1] + d[1], f[2] + d[2]];
    }
    let yaw = steady::atan2(f[1], f[0]);
    let n = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
    let pitch = steady::asin((f[2] / n.max(1e-9)).min(1.0).max(-1.0));
    let mut flat = Rotation::camera(yaw, pitch, 0.0);
    let level = Rotation::camera(yaw, 0.0, 0.0);
    // A view steeply down or up has no heading to speak of: at the pole the mean direction's yaw turns with the
    // slightest lean, and the picture with it. There the picture's rows are the frames' own, by the quarter turn
    // nearest the level picture.
    if pitch.abs() > STEEP && n > 1e-9 {
        let z = [f[0] / n, f[1] / n, f[2] / n];
        let mut r = [0.0f64; 3];
        for v in frames {
            let m = &v.rotation.0;
            r = [r[0] + m[0], r[1] + m[1], r[2] + m[2]];
        }
        let along = r[0] * z[0] + r[1] * z[1] + r[2] * z[2];
        r = [
            r[0] - along * z[0],
            r[1] - along * z[1],
            r[2] - along * z[2],
        ];
        let length = (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
        // Frames held every which way have no rows in common: the level picture stays.
        if length > 0.5 * frames.len() as f64 {
            let x = [r[0] / length, r[1] / length, r[2] / length];
            let y = [
                z[1] * x[2] - z[2] * x[1],
                z[2] * x[0] - z[0] * x[2],
                z[0] * x[1] - z[1] * x[0],
            ];
            let heading = flat;
            let mut best = f64::NEG_INFINITY;
            for quarter in 0..4 {
                let (c, s) = (
                    [1.0, 0.0, -1.0, 0.0][quarter],
                    [0.0, 1.0, 0.0, -1.0][quarter],
                );
                let own = Rotation([
                    c * x[0] + s * y[0],
                    c * x[1] + s * y[1],
                    c * x[2] + s * y[2],
                    c * y[0] - s * x[0],
                    c * y[1] - s * x[1],
                    c * y[2] - s * x[2],
                    z[0],
                    z[1],
                    z[2],
                ]);
                let agrees = (0..6).fold(0.0, |sum, k| sum + own.0[k] * heading.0[k]);
                if agrees > best {
                    (best, flat) = (agrees, own);
                }
            }
        }
    }
    let corners: Vec<[f64; 3]> = frames
        .iter()
        .flat_map(|v| {
            let (w, h) = (v.picture.width as f64, v.picture.height as f64);
            [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|c| v.direction(c.0, c.1))
        })
        .collect();
    // Flat if every corner is within 55° of the middle, across and up, seen from the middle itself.
    let limit = 55.0 * steady::PI / 180.0;
    let flat_fits = corners.iter().all(|c| {
        let d = flat.apply(*c);
        d[2] > 0.0
            && steady::atan2(d[0], d[2]).abs() < limit
            && steady::atan2(d[1], d[2]).abs() < limit
    });
    if flat_fits {
        return (Projection::Flat, flat);
    }
    // Wider: a cylinder around the vertical while every corner is within 60° of level, else a sphere.
    let mut up = 0.0f64;
    for c in &corners {
        let d = level.apply(*c);
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        up = up.max(steady::asin((d[1] / length.max(1e-9)).min(1.0).max(-1.0)).abs());
    }
    let projection = if up < 60.0 * steady::PI / 180.0 {
        Projection::Cylinder
    } else {
        Projection::Sphere
    };
    (projection, level)
}

/// Frames that look where they were said to, into a picture: the phone's `Merge.finish`.
#[allow(clippy::too_many_arguments)]
fn finish(
    mut frames: Vec<Frame>,
    reference: f32,
    make_plan: &dyn Fn(&[Frame]) -> Plan,
    root: Option<usize>,
    range: f64,
    notes: Vec<String>,
    said: &str,
    smooth_tones: bool,
    seam_cells: Option<usize>,
    adjust: Option<adjust::Options>,
    motion: Option<&[Rotation]>,
    level: bool,
    meet: Option<meet::Options>,
    progress: &Progress,
) -> Result<Merged, String> {
    let step = |name: &str| -> Result<(), String> {
        if progress(name, 0.0) {
            Ok(())
        } else {
            Err(STOPPED.to_string())
        }
    };
    step("Aligning")?;
    let report = align::refine(&mut frames, root, range, 0.5);
    let mut adjusted = None;
    if let Some(options) = &adjust {
        step("Adjusting")?;
        adjusted = Some(adjust::run(&mut frames, report.root, motion, options));
    }
    step("Matching exposures")?;
    // `level`: frames that are one camera's, of one exposure or each brought to the first's (a panorama): their
    // gains are levelled on the middle one, and each has its colour found.
    let sights = colours::sights(&frames, 2500);
    let mut photometric = Photometric::fit(&frames, &sights, report.root, level);
    if level || smooth_tones {
        if level {
            step("Matching colours")?;
            photometric = photometric.coloured(&frames, &sights);
        }
        if smooth_tones {
            step("Smoothing tones")?;
            photometric = photometric.smoothed_at(&frames, &sights);
        }
    }
    let plan = make_plan(&frames);
    let mut seams = None;
    if let Some(cells) = seam_cells {
        step("Cutting seams")?;
        seams = Some(
            Seams::cut(&frames, &plan, &photometric, cells, &|share| {
                progress("Cutting seams", share)
            })
            .ok_or(STOPPED)?,
        );
    }
    // Where the seams run, the frames are made to meet (`meet`); the seams' cells stay, softened again for the
    // frames as they now are, as whoever draws this merge from what it decided softens them.
    let mut met = None;
    if let (Some(options), Some(cut)) = (&meet, &seams) {
        step("Closing seams")?;
        let report = meet::run(&mut frames, &plan, cut, &photometric, options, &|share| {
            progress("Closing seams", share)
        })
        .ok_or(STOPPED)?;
        if report.measured > 0
            && let Some(mut again) = Seams::decided(
                &frames,
                &plan,
                &photometric,
                cut.cell,
                (cut.width, cut.height),
                cut.labels.clone(),
            )
        {
            again.notes = cut.notes.clone();
            seams = Some(again);
        }
        met = Some(report);
    }
    step("Merging")?;
    let mut lines = notes;
    lines.push(format!(
        "aligned from {}: {}",
        frames[report.root].name,
        (0..frames.len())
            .filter(|i| *i != report.root)
            .map(|i| if report.kept[i] {
                format!("kept {said} ({:.2})", report.score[i])
            } else {
                format!("turned {:.2}° ({:.2})", report.turned[i], report.score[i])
            })
            .collect::<Vec<_>>()
            .join(", ")
    ));
    if let Some(adjusted) = &adjusted {
        lines.push(adjusted.notes());
    }
    let ln2 = std::f64::consts::LN_2;
    lines.push(format!(
        "exposures: gains {} stops; fall-off {}; {} samples, residual {:.3}",
        photometric
            .gains
            .iter()
            .map(|g| format!("{:+.2}", g / ln2))
            .collect::<Vec<_>>()
            .join(", "),
        photometric
            .falloff
            .iter()
            .map(|(lens, (a, b))| format!("{lens} {a:.2}, {b:.2}"))
            .collect::<Vec<_>>()
            .join("; "),
        photometric.samples,
        photometric.residual
    ));
    if !photometric.colour.is_empty() {
        let most = photometric
            .colour
            .iter()
            .flatten()
            .fold(0.0f64, |m, c| m.max(c.abs()));
        lines.push(format!("colours matched, at most {:.2} stops", most / ln2));
    }
    if !photometric.tone.is_empty() {
        let most = photometric
            .tone
            .iter()
            .flatten()
            .fold(0.0f32, |m, t| m.max(t.abs()));
        lines.push(format!(
            "tones smoothed, at most {:.2} stops",
            most as f64 / ln2
        ));
    }
    if let Some(seams) = &seams {
        lines.push(seams.notes.clone());
    }
    if let Some(met) = &met {
        lines.push(met.notes());
    }
    lines.push(format!("method: {METHOD}"));
    draw(
        frames,
        &plan,
        &photometric,
        seams.as_ref(),
        lines,
        report.root,
        reference,
        None,
        progress,
    )
}

/// The last of a merge: the picture drawn from frames placed, corrected and cut, and what was decided written
/// down. `headroom`: what a merge already decided to divide the frames' values by; `None`, found here.
#[allow(clippy::too_many_arguments)]
fn draw(
    frames: Vec<Frame>,
    plan: &Plan,
    photometric: &Photometric,
    seams: Option<&Seams>,
    mut lines: Vec<String>,
    root: usize,
    reference: f32,
    headroom: Option<f32>,
    progress: &Progress,
) -> Result<Merged, String> {
    // A merge written smaller than its frames is drawn from the frames made that much smaller first, each pixel
    // the mean of those it covers: drawn from the large ones, fine texture would alias.
    let drawn: Vec<Frame> = frames
        .iter()
        .map(|f| f.reduced((f.camera.focal / plan.focal) as usize))
        .collect();
    let picture = render::render(
        &drawn,
        plan,
        photometric,
        reference,
        seams,
        headroom,
        &|share| progress("Merging", share),
    )
    .ok_or(STOPPED)?;
    drop(drawn);
    let description = lines.join("; ");
    lines.push(format!(
        "{} × {}, {}, {:.1} % unseen",
        picture.width,
        picture.height,
        picture.projection.name(),
        picture.empty * 100.0
    ));
    let solution = Solution {
        method: METHOD.to_string(),
        root,
        frames: frames
            .iter()
            .enumerate()
            .map(|(i, f)| Placed {
                name: f.name.clone(),
                rotation: f.rotation.0.to_vec(),
                focal: f.camera.focal,
                cx: f.camera.cx,
                cy: f.camera.cy,
                k1: f.distortion.k1,
                k2: f.distortion.k2,
                stand: f.stand.map(|s| s.centre.to_vec()),
                warp: f
                    .warp
                    .as_ref()
                    .map(|w| w.dx.iter().chain(&w.dy).copied().collect()),
                gain: photometric.gains[i],
                colour: photometric.colour.get(i).map(|c| c.to_vec()),
                tone: photometric.tone.get(i).cloned(),
            })
            .collect(),
        surface: frames
            .iter()
            .find_map(|f| f.stand)
            .map(|s| vec![s.surface.round, s.surface.x, s.surface.y, s.surface.z]),
        falloff: photometric
            .falloff
            .iter()
            .map(|(lens, (a, b))| {
                let mut v = vec![*a, *b];
                v.extend(photometric.reach.get(lens));
                (lens.clone(), v)
            })
            .collect(),
        projection: plan.projection,
        middle: plan.middle.0.to_vec(),
        plan_focal: plan.focal,
        origin: vec![plan.origin.0, plan.origin.1],
        width: plan.width,
        height: plan.height,
        seams: seams.map(|s| {
            let mut cells = vec![0usize; frames.len()];
            for l in &s.labels {
                if *l >= 0 {
                    cells[*l as usize] += 1;
                }
            }
            Cut {
                cell: s.cell,
                width: s.width,
                height: s.height,
                cells,
                runs: Some(s.runs()),
            }
        }),
        baseline_exposure: picture.baseline_exposure,
        headroom: picture.headroom,
    };
    Ok(Merged {
        picture,
        notes: lines,
        description,
        solution,
        orientation: plan.orientation,
        taken: None,
        as_decided: false,
        larger: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{Pictures, develop, picture::Picture, taken_local};

    /// A frame's light is what its record says of its exposure, against the first's; where one frame's record says
    /// nothing, no frame has one.
    #[test]
    fn a_frames_exposure_is_what_the_record_says() {
        let tmp = tempfile::tempdir().unwrap();
        let record = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/phone/panorama.json");
        let mut record: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(record).unwrap()).unwrap();
        let mut read = |seconds: serde_json::Value| {
            record["frames"][0]["exposureSeconds"] = 0.01.into();
            record["frames"][0]["iso"] = 100.into();
            record["frames"][1]["exposureSeconds"] = seconds;
            record["frames"][1]["iso"] = 200.into();
            std::fs::write(tmp.path().join(crate::package::FILE), record.to_string()).unwrap();
            let given = |_: &str| Ok(Picture::new(80, 64, vec![1000; 80 * 64 * 3]));
            let d = develop(tmp.path(), &Pictures::Given(&given), &|_, _| true).unwrap();
            let on_its_own = d.notes.iter().any(|n| {
                n == "each direction exposed on its own, +0.0 to +2.0 stops from the first"
            });
            (
                d.frames.iter().map(|f| f.exposure).collect::<Vec<_>>(),
                on_its_own,
            )
        };
        // Twice as long at twice the ISO: four times the light.
        let (exposures, noted) = read(0.02.into());
        assert_eq!(exposures[0], 0.0);
        assert!(
            (exposures[1] - 4f64.ln()).abs() < 1e-12 && noted,
            "{exposures:?}"
        );
        assert_eq!(read(serde_json::Value::Null), (vec![0.0, 0.0], false));
        // Their files leave three stops of that to a gain, and one and two thirds: their sensors recorded as much less.
        let files: Vec<String> = ["001-main.dng", "002-main.dng"].map(String::from).into();
        for (file, thirds) in files.iter().zip([9, 5]) {
            std::fs::write(tmp.path().join(file), mosaic(thirds)).unwrap();
        }
        let (exposures, _) = read(0.02.into());
        let want = (2.0 + 3.0 - 5.0 / 3.0) * std::f64::consts::LN_2;
        assert!(
            exposures[0] == 0.0 && (exposures[1] - want).abs() < 1e-6,
            "{exposures:?}"
        );
    }

    /// A mosaic of four sensels as the phone writes one, stating a BaselineExposure of so many thirds of a stop.
    fn mosaic(thirds: u32) -> Vec<u8> {
        let (colours, own, rational, sensels) = (8u32, 38u32, 116u32, 124u32);
        let mut file = b"II\x2a\0".to_vec();
        file.extend(colours.to_le_bytes());
        let mut directory = |tags: &[(u16, u16, u32)]| {
            file.extend((tags.len() as u16).to_le_bytes());
            for (tag, kind, value) in tags {
                file.extend(tag.to_le_bytes());
                file.extend(kind.to_le_bytes());
                file.extend(1u32.to_le_bytes());
                file.extend(value.to_le_bytes());
            }
            file.extend(0u32.to_le_bytes());
        };
        directory(&[(330, 4, own), (50730, 10, rational)]);
        directory(&[
            (256, 4, 2),
            (257, 4, 2),
            (258, 3, 16),
            (259, 3, 1),
            (262, 3, 32803),
            (273, 4, sensels),
        ]);
        for word in [thirds, 3] {
            file.extend(word.to_le_bytes());
        }
        file.extend([0u8; 8]);
        file
    }

    /// The date a merged picture's file carries is the phone's own clock's, told from the folder's name.
    #[test]
    fn a_package_is_dated_by_the_phones_clock() {
        let at = |folder: &str, taken: &str| {
            taken_local(folder, taken).map(|(date, offset)| format!("{date} {offset}"))
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(
            at("panorama-20261218-093015", "2026-12-18T07:30:15Z"),
            some("2026:12:18 09:30:15 +02:00")
        );
        // The first frame a few seconds after the folder was made; a copy the Finder numbered.
        assert_eq!(
            at("pano-20261218-093011 2", "2026-12-18T07:30:15.250Z"),
            some("2026:12:18 09:30:15 +02:00")
        );
        // Past midnight on the phone's side of the date line, a quarter hour's zone, a leap day.
        assert_eq!(
            at("panorama-20270101-080000", "2026-12-31T19:00:00Z"),
            some("2027:01:01 08:00:00 +13:00")
        );
        assert_eq!(
            at("panorama-20280229-054500", "2028-02-29T00:00:00Z"),
            some("2028:02:29 05:45:00 +05:45")
        );
        // A folder that says nothing, or something else: UTC, said as such.
        assert_eq!(
            at("holiday", "2026-12-18T07:30:15Z"),
            some("2026:12:18 07:30:15 +00:00")
        );
        assert_eq!(
            at("panorama-20200101-000000", "2026-12-18T07:30:15Z"),
            some("2026:12:18 07:30:15 +00:00")
        );
        assert_eq!(at("panorama-20261218-093015", "the 18th"), None);
        assert_eq!(at("panorama-20261218-093015", "2026-13-18T14:30:15Z"), None);
    }
}
