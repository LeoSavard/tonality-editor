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
//!
//! The server's own merge keeps straight lines straight: it is flat wherever the phone's merge is, also for a
//! capture over 100° across, which its solve by itself would lay on a cylinder. And a fourth way,
//! `Way::Cylinder`, is that cylinder, for less memory and a smaller file. The owner, 2026-12-23, of a capture a
//! little over 100° across merged both ways: "I much prefer flat, but the memory budget is quite significant. I
//! would once again give the option to the user. Keep straight lines, more memory, more storage."; and of flat as
//! the rule: "I did choose flat as the default".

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
    /// This server's own solve (`pano`, through `own`): its own matching, its bands blended across the seams, in
    /// the camera's own colour. Another picture, and several times the memory. Flat, its straight lines
    /// straight, wherever the phone's is (`own::Lines::Straight`); all of its picture kept, its file saying
    /// where it is whole (`own::Rim::Kept`).
    Server,
    /// The server's own solve on a cylinder, as it lays a capture over 100° across or up by itself, where
    /// `Server` draws it flat: lines other than verticals bow, for less memory and a smaller file
    /// (`own::Lines::Cylinder`). Only for a package the phone merged flat, that wide.
    Cylinder,
}

impl Way {
    pub const ALL: [Way; 4] = [Way::Phone, Way::Larger, Way::Server, Way::Cylinder];

    /// As routes and files say it.
    pub fn name(self) -> &'static str {
        match self {
            Way::Phone => "phone",
            Way::Larger => "larger",
            Way::Server => "server",
            Way::Cylinder => "cylinder",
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
            Way::Cylinder => "_cylinder",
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

/// The same for this server's own solve, whose picture, ragged rim and all, is `canvas` pixels (`own::needs`,
/// kept here too so that it can be said without the feature `editor`).
pub fn needs_own(frames: u64, canvas: u64) -> u64 {
    (1_000_000_000 + frames * 67 / 10 + canvas * 42) / 6 * 7
}

/// How much larger than its whole part this server's own solve's picture is taken to be, for what it will need:
/// 1.01 to 1.25 on the owner's packages on a cylinder (more drawn flat, which the estimate's leave covers).
const OWN_CANVAS: f64 = 1.15;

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

/// `limits`, held also to the picture the phone's method can draw from `frames` pixels in all with `memory` bytes to
/// give (`needs`, turned about): a picture this machine cannot hold at its frames' own size now is drawn as large as
/// it can, not refused. `None` asks nothing of the memory.
pub fn fitted(limits: &Limits, frames: u64, memory: Option<u64>) -> Limits {
    let Some(free) = memory else {
        return *limits;
    };
    let most = ((free / 7 * 6).saturating_sub(300_000_000 + frames * 71 / 10) / 12).max(1) as usize;
    Limits {
        max_pixels: if limits.max_pixels > 0 {
            limits.max_pixels.min(most)
        } else {
            most
        },
        ..*limits
    }
}

/// The most pixels this server's own solve's picture may have, for `frames` pixels in all and
/// `memory` bytes to give (`needs_own`, turned about).
pub fn fitted_own(frames: u64, memory: u64) -> u64 {
    (memory / 7 * 6).saturating_sub(1_000_000_000 + frames * 67 / 10) / 42
}

/// From how wide a flat picture of the phone's this server's own solve takes a cylinder by itself, degrees: it
/// does from 100° as it measures a capture (`pano::layout`, in steps of 5° and after its own solve), so
/// `Way::Cylinder` is offered from a little under. Where the solve's picture is flat by itself after all, the way
/// says so and makes nothing (`own::CYLINDER_FLAT`).
const CYLINDER_FROM: f64 = 90.0;

/// The farthest a flat picture of the phone's may reach from its middle, degrees, for this server's own solve to
/// draw it flat too (`pano::FLAT_REACH` and `own`'s leeway). Since the phone's method 6 its flat pictures go to 65°,
/// the far edges of the view cut: there the own merge is not flat by itself, and has no cylinder beside it.
const OWN_FLAT_TO: f64 = 57.0;

/// A flat picture the phone decided, as this server's own solve would see it: `Some` where that solve by itself
/// takes a cylinder of it (`CYLINDER_FROM`), with how much smaller a cylinder's picture is than the flat one's. Across, a
/// cylinder is as wide as the angle where the flat picture is as wide as its tangents; up, the flat picture's top
/// and bottom rise toward its sides by 1 / cos of the angle there, and a cylinder's do not: 0.44 in all at 52°
/// either side (0.51 measured on the owner's widest package, where this says 0.52). `None` for a picture that is not
/// flat, or narrow, or flat and wider than this server's own merge draws flat (`OWN_FLAT_TO`).
fn wide_and_flat(d: &Decided) -> Option<f64> {
    let s = &d.solution;
    if s.projection != stitch::render::Projection::Flat
        || s.origin.len() != 2
        || s.plan_focal <= 0.0
    {
        return None;
    }
    // The picture's edges on its plane, in focal lengths from the middle, and as angles.
    let edges = |origin: f64, size: usize| {
        let (lo, hi) = (
            (0.5 - origin) / s.plan_focal,
            (size as f64 - 0.5 - origin) / s.plan_focal,
        );
        (hi - lo, lo.atan(), hi.atan())
    };
    let (across, left, right) = edges(s.origin[0], s.width);
    let (_, top, bottom) = edges(s.origin[1], s.height);
    let reach = (-left).max(right).max(-top).max(bottom).to_degrees();
    ((right - left).max(bottom - top).to_degrees() >= CYLINDER_FROM
        && reach < OWN_FLAT_TO
        && across > 0.0)
        .then(|| ((right - left) / across * left.abs().max(right.abs()).cos()).min(1.0))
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

/// What each way would make of the package in `folder`, within `limits` and with `memory` bytes to give (`None`
/// asks nothing of it): the phone's always, the larger where the phone decided and the picture can be larger, the
/// server's own always, and the server's own on a cylinder where the phone drew a flat picture wide enough for
/// the server's solve to take a cylinder by itself (`wide_and_flat`). The larger and the server's own are as large as
/// the memory allows where their frames' own size needs more (`fitted`). Nothing is merged; the record and what
/// the phone decided are read. An error for a folder whose record does not read.
pub fn offers(folder: &Path, limits: &Limits, memory: Option<u64>) -> Result<Vec<Offer>, String> {
    let package = Package::read(folder)?;
    let frames: u64 = package
        .frames
        .iter()
        .map(|f| (f.width * f.height) as u64)
        .sum();
    let limits = &fitted(limits, frames, memory);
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
    // The server's own picture, which is what its memory goes by: about the phone's at the frames' own scale,
    // held to the limits in its own shape (a wide picture's long side meets the longest side allowed long before
    // its pixels would fill a square of it), and a seventh more for its ragged rim;
    // where the phone decided nothing, no more than its frames. An estimate, within three tenths over on the
    // owner's packages (29.1, 14.1 and 8.1 GB said where 24.5, 11.1 and 6.3 were taken, and 17.9 where 15.1 for
    // the widest on a cylinder): the merge itself asks again once it has solved, of the picture it will really
    // make (`own::stitch`).
    let canvas = match &decided {
        Some(d) => {
            let s = &d.solution;
            let (w, h) = (s.width as f64, s.height as f64);
            let mut by = (s.frames[0].focal / s.plan_focal).max(1.0);
            if limits.max_edge > 0 {
                by = by.min(limits.max_edge as f64 / w.max(h));
            }
            if limits.max_pixels > 0 {
                by = by.min((limits.max_pixels as f64 / (w * h)).sqrt());
            }
            (w * h * by * by * OWN_CANVAS).round() as u64
        }
        None => within(limits, frames),
    };
    // Its own memory's: 42 bytes a pixel where the phone's method takes 12 (`own::stitch` makes it so).
    let fit = |canvas: u64| match memory {
        Some(free) => canvas.min(fitted_own(frames, free).max(1)),
        None => canvas,
    };
    out.push(Offer {
        way: Way::Server,
        width: None,
        height: None,
        times: None,
        needs: needs_own(frames, fit(canvas)),
    });
    // The canvas above is the phone's picture's, and the server's own is flat where that is. Where it is wide
    // too, the same on a cylinder is a smaller picture, and the further way.
    if let Some(smaller) = decided.as_ref().and_then(wide_and_flat) {
        out.push(Offer {
            way: Way::Cylinder,
            width: None,
            height: None,
            times: None,
            needs: needs_own(frames, fit((canvas as f64 * smaller).round() as u64)),
        });
    }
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
    if matches!(way, Way::Server | Way::Cylinder) {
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
                lines: if way == Way::Cylinder {
                    own::Lines::Cylinder
                } else {
                    own::Lines::Straight
                },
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
    // As large as this machine's memory allows now, where the frames' own size needs more.
    let limits = &fitted(limits, frames, memory);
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
                "The phone's picture is as large as its frames, or as this server's files and memory allow, already."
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
            ["", "_larger", "_server", "_cylinder"],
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
        assert_eq!(within(&Limits::EDITOR, 1 << 40), 600_000_000);
        let edge = Limits {
            max_pixels: 0,
            max_edge: 16_384,
        };
        assert_eq!(within(&edge, 1 << 40), 16_384 * 16_384);
        assert_eq!(within(&Limits::EDITOR, 1000), 1000);
    }

    /// What the phone decided of the contract's package (`contract/phone/panorama.json`, two frames of 4224 ×
    /// 3024), at two thirds of the frames' scale.
    fn decided_small() -> Decided {
        let placed = |name: &str| stitch::Placed {
            name: name.into(),
            rotation: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            focal: 3000.0,
            cx: 2112.0,
            cy: 1512.0,
            k1: 0.0,
            k2: 0.0,
            stand: None,
            warp: None,
            gain: 0.0,
            colour: None,
            tone: None,
        };
        Decided {
            version: 1,
            method: stitch::METHOD.into(),
            notes: vec![stitch::METHOD.into(), "4000 × 2000".into()],
            solution: stitch::Solution {
                method: stitch::METHOD.into(),
                root: 0,
                frames: vec![placed("001-main.dng"), placed("002-main.dng")],
                surface: None,
                falloff: Default::default(),
                projection: stitch::render::Projection::Flat,
                middle: vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                plan_focal: 2000.0,
                origin: vec![-2000.0, -1000.0],
                width: 4000,
                height: 2000,
                seams: None,
                baseline_exposure: 0.0,
                headroom: 1.0,
            },
        }
    }

    /// Where the phone drew a flat picture wide enough for this server's solve to take a cylinder of it by itself,
    /// the server's own merge is said to need the flat picture's canvas, and the same on a cylinder is offered
    /// too, needing less: smaller across by the angle over the tangent, and by the cosine at its sides up. A
    /// narrower picture, or one the phone did not draw flat, has no such way.
    #[test]
    fn the_own_merge_on_a_cylinder_is_offered_where_flat_is_wide() {
        let tmp = tempfile::tempdir().unwrap();
        let record = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/phone/panorama.json");
        std::fs::copy(&record, tmp.path().join(crate::package::FILE)).unwrap();
        let frames = 2 * 4224 * 3024;
        let write = |d: &Decided| {
            std::fs::write(
                tmp.path().join(stitch::DECIDED_NAME),
                serde_json::to_vec(d).unwrap(),
            )
            .unwrap()
        };
        // 52° either side of the middle across (a tangent of 1.28), 27° up and down.
        let mut wide = decided_small();
        (wide.solution.width, wide.solution.height) = (5120, 2000);
        wide.solution.origin = vec![2560.0, 1000.0];
        write(&wide);
        let all = offers(tmp.path(), &Limits::EDITOR, None).unwrap();
        assert_eq!(all.iter().map(|o| o.way).collect::<Vec<_>>(), Way::ALL);
        let canvas = 7680.0 * 3000.0 * OWN_CANVAS;
        assert_eq!(all[2].needs, needs_own(frames, canvas.round() as u64));
        let smaller = 2.0 * 1.28f64.atan() / 2.56 * 1.28f64.atan().cos();
        assert!((smaller - 0.4365).abs() < 0.001, "{smaller}");
        let cylinder = needs_own(frames, (canvas * smaller).round() as u64);
        assert!(
            all[3].needs.abs_diff(cylinder) < 1_000_000,
            "{} for {cylinder}",
            all[3].needs
        );
        assert!(all[3].needs < all[2].needs);
        assert_eq!(
            serde_json::to_value(&all[3]).unwrap(),
            serde_json::json!({ "way": "cylinder", "needs": all[3].needs })
        );
        // Memory for the cylinder alone: the flat one is offered as large as that allows, which is smaller.
        let fit = offers(tmp.path(), &Limits::EDITOR, Some(all[3].needs)).unwrap();
        assert!(fit[2].needs <= all[3].needs && fit[3].needs == all[3].needs);
        // Tall instead: as wide a view up and down is a cylinder too.
        let mut tall = decided_small();
        (tall.solution.width, tall.solution.height) = (2000, 5120);
        tall.solution.origin = vec![1000.0, 2560.0];
        write(&tall);
        let all = offers(tmp.path(), &Limits::EDITOR, None).unwrap();
        assert_eq!(all.last().map(|o| o.way), Some(Way::Cylinder));
        // 85° across: the solve takes a flat picture by itself.
        let mut narrow = decided_small();
        (narrow.solution.width, narrow.solution.height) = (3664, 2000);
        narrow.solution.origin = vec![1832.0, 1000.0];
        write(&narrow);
        let ways = |d: &Decided| {
            write(d);
            offers(tmp.path(), &Limits::EDITOR, None)
                .unwrap()
                .iter()
                .map(|o| o.way)
                .collect::<Vec<_>>()
        };
        assert!(!ways(&narrow).contains(&Way::Cylinder));
        // Flat to 65° from its middle, its far edges cut: wider than the own merge draws flat, which is then a
        // cylinder or a sphere by itself.
        let mut cut = decided_small();
        (cut.solution.width, cut.solution.height) = (8578, 8578);
        cut.solution.origin = vec![4289.0, 4289.0];
        assert!(!ways(&cut).contains(&Way::Cylinder));
        // Not flat on the phone: too wide for a flat picture there, so here, and the own merge is the cylinder.
        wide.solution.projection = stitch::render::Projection::Cylinder;
        assert!(!ways(&wide).contains(&Way::Cylinder));
    }

    /// A package the phone has not merged is offered the phone's way and this server's own; one it has, at less
    /// than its frames' scale, the same picture larger too, with its size and how many times; what the phone
    /// decided of other frames counts for nothing; a folder without a record is an error.
    #[test]
    fn each_way_is_offered_with_what_it_would_be() {
        let tmp = tempfile::tempdir().unwrap();
        let record = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contract/phone/panorama.json");
        std::fs::copy(&record, tmp.path().join(crate::package::FILE)).unwrap();
        let frames = 2 * 4224 * 3024;

        let alone = offers(tmp.path(), &Limits::EDITOR, None).unwrap();
        assert_eq!(
            alone.iter().map(|o| o.way).collect::<Vec<_>>(),
            [Way::Phone, Way::Server]
        );
        assert_eq!((alone[0].width, alone[0].times), (None, None));
        assert_eq!(alone[0].needs, needs(frames, frames));
        assert_eq!(alone[1].needs, needs_own(frames, frames));

        let decided = decided_small();
        let write = |d: &Decided| {
            std::fs::write(
                tmp.path().join(stitch::DECIDED_NAME),
                serde_json::to_vec(d).unwrap(),
            )
            .unwrap()
        };
        write(&decided);
        let all = offers(tmp.path(), &Limits::EDITOR, None).unwrap();
        assert_eq!(
            all.iter().map(|o| o.way).collect::<Vec<_>>(),
            [Way::Phone, Way::Larger, Way::Server]
        );
        assert_eq!((all[0].width, all[0].height), (Some(4000), Some(2000)));
        assert_eq!(
            (all[1].width, all[1].height, all[1].times),
            (Some(6000), Some(3000), Some(1.5))
        );
        assert_eq!(all[1].needs, needs(frames, 6000 * 3000));
        assert!(all[0].needs < all[1].needs && all[1].needs < all[2].needs);
        assert_eq!(
            all[2].needs,
            needs_own(frames, (6000.0 * 3000.0 * OWN_CANVAS).round() as u64),
            "its own picture taken to be the larger one's size, and its rim"
        );
        // As a route says one: the size where it is known, nothing where it is not.
        assert_eq!(
            serde_json::to_value(&all[1]).unwrap(),
            serde_json::json!({
                "way": "larger", "width": 6000, "height": 3000, "times": 1.5, "needs": all[1].needs,
            })
        );
        assert_eq!(
            serde_json::to_value(&all[2]).unwrap(),
            serde_json::json!({ "way": "server", "needs": all[2].needs })
        );
        // A limit under the frames' scale holds the larger picture to it; at the phone's size there is none.
        let held = offers(
            tmp.path(),
            &Limits {
                max_pixels: 0,
                max_edge: 5000,
            },
            None,
        )
        .unwrap();
        assert_eq!((held[1].width, held[1].times), (Some(5000), Some(1.25)));
        assert_eq!(
            held[2].needs,
            needs_own(frames, (5000.0 * 2500.0 * OWN_CANVAS).round() as u64),
            "held to the longest side in the picture's own shape, not a square of it"
        );
        let none = offers(
            tmp.path(),
            &Limits {
                max_pixels: 0,
                max_edge: 4000,
            },
            None,
        )
        .unwrap();
        assert_eq!(
            none.iter().map(|o| o.way).collect::<Vec<_>>(),
            [Way::Phone, Way::Server]
        );
        // Memory under what the frames' own size needs holds the larger picture, and the server's own, to what
        // it allows: offered at that size, which then fits; with room for all of it, as with nothing said.
        let room = needs(frames, 5000 * 2500);
        let fit = offers(tmp.path(), &Limits::EDITOR, Some(room)).unwrap();
        let (w, h) = (fit[1].width.unwrap(), fit[1].height.unwrap());
        assert!((4990..=5000).contains(&w) && h * 2 == w, "{w} × {h}");
        assert!(fit[1].needs <= room);
        // The server's own needs a gigabyte before its first pixel: it is offered at its least, and does not fit.
        assert!(fit[2].needs < all[2].needs && fit[2].needs > room);
        let own = needs_own(frames, 4000 * 2000);
        let fit = offers(tmp.path(), &Limits::EDITOR, Some(own)).unwrap();
        assert!(fit[2].needs <= own && fit[2].needs > own / 10 * 9);
        assert_eq!(
            offers(tmp.path(), &Limits::EDITOR, Some(1 << 40)).unwrap(),
            all
        );
        // With next to none, no larger picture is offered: the merge itself says what it needs.
        let little = offers(tmp.path(), &Limits::EDITOR, Some(1 << 20)).unwrap();
        assert_eq!(
            little.iter().map(|o| o.way).collect::<Vec<_>>(),
            [Way::Phone, Way::Server]
        );

        // Decisions of other frames: as if the phone had decided nothing.
        let mut other = decided.clone();
        other.solution.frames[1].name = "003-main.dng".into();
        write(&other);
        assert_eq!(offers(tmp.path(), &Limits::EDITOR, None).unwrap(), alone);

        assert!(offers(&tmp.path().join("nothing"), &Limits::EDITOR, None).is_err());
    }
}
