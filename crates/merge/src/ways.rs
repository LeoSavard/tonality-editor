// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The ways a server merges a phone's panorama package (docs/DEVICES.md, "Panoramas"; docs/research/
//! multi-frame-and-denoise.md, "Three ways"). The owner, 2026-12-23: "I want the best quality possible, so if the
//! phone is limited to what was done tonight, that's fine, if the server can do better, then by all means it
//! should", and "Offer a choice to the user after they received their render from the server to either have the
//! same, but higher resolution, or the server's better render, at the cost of compute that not everyone can
//! afford".
//!
//! So a package is merged first as the phone would have (`Way::Phone`): what its sender gets is the picture the
//! phone made, or would make. Then two more can be asked for, each a picture of its own beside the first:
//! `Way::Larger`, the phone's decisions drawn at the frames' own scale (the phone writes 150 million pixels at
//! most), and `Way::Server`, this server's own solve, whose bands are blended across the seams and which costs
//! several times the memory. `offers` says what each would be and what it needs, without merging anything, and
//! `merge_package` (feature `editor`) makes one.

use crate::package::Package;
pub use crate::stitch::Limits;
use crate::stitch::{self, Decided};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One way to merge a package.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// The phone's picture: drawn as the phone's merge decided (its `merge.json`), nothing searched or fitted
    /// here, the same but for what the two develops round differently. A package the phone has not merged is
    /// merged by the phone's method, at this server's limits rather than the phone's.
    #[default]
    Phone,
    /// The phone's picture, larger: the same decisions at the frames' own scale, or as near it as the limits allow
    /// (`Decided::larger`). Only for a package the phone merged, smaller than that.
    Larger,
    /// This server's own solve (`pano`, through `own`): its own matching, its bands blended across the seams, cut
    /// to a rectangle, in the camera's own colour. Another picture, and several times the memory.
    Server,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Phone, Way::Larger, Way::Server];

    /// As routes and files say it.
    pub fn name(self) -> &'static str {
        match self {
            Way::Phone => "phone",
            Way::Larger => "larger",
            Way::Server => "server",
        }
    }

    pub fn parse(s: &str) -> Option<Way> {
        Way::ALL.into_iter().find(|w| w.name() == s)
    }

    /// What its picture's file is named after the package's own name: the phone's way has the name the phone
    /// gives its merge.
    pub fn suffix(self) -> &'static str {
        match self {
            Way::Phone => "",
            Way::Larger => "_larger",
            Way::Server => "_server",
        }
    }
}

/// What one way would make of a package, said before it is made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    pub way: Way,
    /// The picture's size where it is known beforehand: the phone's and the larger are, the server's own solve's
    /// is not until it has solved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<usize>,
    /// How many times larger than the phone's picture, for the larger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub times: Option<f64>,
    /// The memory it takes at its most, bytes: measured, with a sixth added (`needs`, `own::needs`).
    pub needs: u64,
}

/// The memory the phone's method takes at its most for `frames` pixels in all and a picture of `out`, bytes.
/// Measured on six runs over four of the owner's packages on 2026-12-23 (2 to 44 frames of 12 million pixels,
/// pictures of 13 to 400 million: 0.7 to 8.7 GB), within 0.15 GB of each; a sixth is added for what was not
/// measured.
pub fn needs(frames: u64, out: u64) -> u64 {
    (300_000_000 + frames * 71 / 10 + out * 12) / 6 * 7
}

/// The same for this server's own solve, whose picture before it is cut is `canvas` pixels (`own::needs`, kept
/// here too so that it can be said without the feature `editor`).
pub fn needs_own(frames: u64, canvas: u64) -> u64 {
    (1_000_000_000 + frames * 67 / 10 + canvas * 42) / 6 * 7
}

/// The memory this machine can give now, bytes, where it says (Linux's `MemAvailable`).
pub fn free_memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// What the phone's merge of the package in `folder` decided, if its file is there, reads, and is this method's
/// and of the record's frames. (Whether every number fits the frames as developed is `Decided::fits`, asked when
/// they are.)
fn decided(folder: &Path, package: &Package) -> Option<Decided> {
    Decided::read(folder).filter(|d| {
        d.solution.method == stitch::METHOD
            && d.solution.width > 0
            && d.solution.height > 0
            && d.solution.plan_focal > 0.0
            && d.solution.frames.len() == package.frames.len()
            && d.solution
                .frames
                .iter()
                .zip(&package.frames)
                .all(|(p, f)| p.name == f.file && p.focal > 0.0)
    })
}

/// The picture a limit allows of `pixels`: all of them, or as many as a square of its longest side.
fn within(limits: &Limits, pixels: u64) -> u64 {
    let mut most = pixels;
    if limits.max_pixels > 0 {
        most = most.min(limits.max_pixels as u64);
    }
    if limits.max_edge > 0 {
        most = most.min((limits.max_edge as u64).pow(2));
    }
    most
}

/// What each way would make of the package in `folder`, within `limits`: the phone's always, the larger where
/// the phone decided and the picture can be larger, the server's own always. Nothing is merged; the record and
/// what the phone decided are read. An error for a folder whose record does not read.
pub fn offers(folder: &Path, limits: &Limits) -> Result<Vec<Offer>, String> {
    let package = Package::read(folder)?;
    let frames: u64 = package
        .frames
        .iter()
        .map(|f| (f.width * f.height) as u64)
        .sum();
    let decided = decided(folder, &package);
    let mut out = vec![];
    match &decided {
        Some(d) => out.push(Offer {
            way: Way::Phone,
            width: Some(d.solution.width),
            height: Some(d.solution.height),
            times: None,
            needs: needs(frames, (d.solution.width * d.solution.height) as u64),
        }),
        // Decided here: a picture has no more pixels than its frames.
        None => out.push(Offer {
            way: Way::Phone,
            width: None,
            height: None,
            times: None,
            needs: needs(frames, within(limits, frames)),
        }),
    }
    if let Some((larger, times)) = decided.as_ref().and_then(|d| d.larger(limits)) {
        let s = &larger.solution;
        out.push(Offer {
            way: Way::Larger,
            width: Some(s.width),
            height: Some(s.height),
            times: Some(times),
            needs: needs(frames, (s.width * s.height) as u64),
        });
    }
    // The server's own picture before it is cut: about the phone's at the frames' own scale where the phone
    // decided, else no more than its frames.
    let canvas = match &decided {
        Some(d) => {
            let s = &d.solution;
            let full = (s.frames[0].focal / s.plan_focal).max(1.0);
            within(
                limits,
                ((s.width * s.height) as f64 * full * full).round() as u64,
            )
        }
        None => within(limits, frames),
    };
    out.push(Offer {
        way: Way::Server,
        width: None,
        height: None,
        times: None,
        needs: needs_own(frames, canvas),
    });
    Ok(out)
}

/// A package as one way merged it.
#[derive(Clone, Debug)]
pub struct Made {
    pub way: Way,
    pub width: usize,
    pub height: usize,
    /// The method that made it (`stitch::METHOD`, `pano::METHOD`).
    pub method: &'static str,
    /// The phone's way: drawn as the phone decided, not decided here.
    pub as_decided: bool,
    /// The larger way: how many times larger than the phone's.
    pub times: Option<f64>,
    /// What was done, a line a step.
    pub notes: Vec<String>,
}

#[cfg(feature = "editor")]
fn refuse(what: &str, needed: u64, memory: Option<u64>) -> Result<(), String> {
    match memory {
        Some(free) if needed > free => Err(format!(
            "{what} needs about {:.0} GB of memory; {:.0} GB is free on this server.",
            needed as f64 / 1e9,
            free as f64 / 1e9
        )),
        _ => Ok(()),
    }
}

/// The package in `folder` merged one `way` into a linear DNG at `out`, within `limits`. `memory`: what this
/// machine can give (`free_memory`), a merge that needs more being refused with a sentence before it begins;
/// `None` asks nothing. `say` gets what the server's own solve found, a line at a time; `progress` each step's
/// name and the share of it done, and stops the merge by answering false.
#[cfg(feature = "editor")]
#[allow(clippy::too_many_arguments)]
pub fn merge_package(
    gpu: &tonality_engine::Gpu,
    ingest: &tonality_engine::Ingest,
    folder: &Path,
    out: &Path,
    software: &str,
    way: Way,
    limits: &Limits,
    memory: Option<u64>,
    say: &dyn Fn(String),
    progress: &stitch::Progress,
) -> Result<Made, String> {
    use crate::{own, pano};
    let package = Package::read(folder)?;
    let frames: u64 = package
        .frames
        .iter()
        .map(|f| (f.width * f.height) as u64)
        .sum();
    if way == Way::Server {
        let made = own::package(
            gpu,
            ingest,
            folder,
            out,
            software,
            &own::Take::default(),
            &own::Shape {
                max_edge: limits.max_edge,
                memory,
                ..Default::default()
            },
            say,
            progress,
        )?;
        return Ok(Made {
            way,
            width: made.width,
            height: made.height,
            method: pano::METHOD,
            as_decided: false,
            times: None,
            notes: vec![format!("method: {}", pano::METHOD)],
        });
    }
    let found = decided(folder, &package);
    let larger = found.as_ref().and_then(|d| d.larger(limits));
    // Before a frame is developed: what the picture will take.
    match (way, &found, &larger) {
        (Way::Larger, None, _) => {
            return Err(
                "The phone decided nothing of this panorama: there is no picture of its to draw larger."
                    .into(),
            );
        }
        (Way::Larger, Some(_), None) => {
            return Err(
                "The phone's picture is as large as its frames, or as this server's editor opens whole, already."
                    .into(),
            );
        }
        (Way::Larger, Some(_), Some((l, _))) => refuse(
            "Drawing it larger",
            needs(frames, (l.solution.width * l.solution.height) as u64),
            memory,
        )?,
        (_, Some(d), _) => refuse(
            "Merging it",
            needs(frames, (d.solution.width * d.solution.height) as u64),
            memory,
        )?,
        (_, None, _) => refuse("Merging it", needs(frames, within(limits, frames)), memory)?,
    }
    let develop = |m: &stitch::mosaic::Mosaic, wb: [f32; 3], clip: f32| {
        stitch::editor::develop(gpu, ingest, m, wb, clip)
    };
    let developed = stitch::develop(folder, &stitch::Pictures::Developed(&develop), progress)?;
    // What was decided must fit the frames as they developed: decisions of other frames are left, and the
    // phone's way decides here; the larger way has nothing to draw.
    let found = found.filter(|d| d.fits(&developed.frames).is_ok());
    let mut merged = match (way, &found) {
        (Way::Larger, Some(d)) => stitch::drawn_larger(developed.frames, d, limits, progress)?,
        (Way::Larger, None) => {
            return Err("What the phone decided is not of these frames.".into());
        }
        (_, Some(d)) => stitch::drawn(developed.frames, d, progress)?,
        (_, None) => stitch::panorama(
            developed.frames,
            developed.notes,
            &stitch::Options {
                max_pixels: if limits.max_pixels > 0 {
                    limits.max_pixels
                } else {
                    usize::MAX
                },
                max_edge: limits.max_edge,
                ..Default::default()
            },
            progress,
        )?,
    };
    merged.taken = Some(developed.taken);
    stitch::editor::write(out, folder, &merged, software)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Made {
        way,
        width: merged.picture.width,
        height: merged.picture.height,
        method: stitch::METHOD,
        as_decided: merged.as_decided && merged.larger.is_none(),
        times: merged.larger,
        notes: merged.notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names are the routes', and each way's file is told from the others'.
    #[test]
    fn a_way_has_a_name_and_a_file() {
        for way in Way::ALL {
            assert_eq!(Way::parse(way.name()), Some(way));
            assert_eq!(
                serde_json::to_string(&way).unwrap(),
                format!("\"{}\"", way.name())
            );
        }
        assert_eq!(Way::parse("best"), None);
        assert_eq!(Way::default(), Way::Phone);
        assert_eq!(
            Way::ALL.map(Way::suffix),
            ["", "_larger", "_server"],
            "the phone's way keeps the name the phone gives its merge"
        );
    }

    /// What was measured, within a quarter of what `needs` says: 44 frames of 12 million pixels drawn at 150 and
    /// at 400 million took 5.8 and 8.7 GB; this server's own solve of them onto 254 million, 15.1 GB.
    #[test]
    fn what_a_merge_needs_is_what_was_measured() {
        let frame = 4032 * 3024;
        for (needed, measured) in [
            (needs(44 * frame, 15354 * 9770), 5.8e9),
            (needs(44 * frame, 25028 * 15980), 8.7e9),
            (needs(17 * frame, 13828 * 10846), 3.5e9),
            (needs(2 * frame, 3028 * 4228), 0.7e9),
            (needs_own(44 * frame, 20864 * 12160), 15.1e9),
            (needs_own(10 * frame, 13184 * 8448), 6.4e9),
            (needs_own(2 * frame, 3072 * 4224), 1.5e9),
        ] {
            let ratio = needed as f64 / measured;
            assert!((1.0..1.4).contains(&ratio), "{needed} for {measured}");
        }
        assert_eq!(within(&Limits::EDITOR, 1 << 40), 16_384 * 16_384);
        assert_eq!(within(&Limits::EDITOR, 1000), 1000);
    }
}
