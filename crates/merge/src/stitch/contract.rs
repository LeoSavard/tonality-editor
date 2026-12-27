// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The merge's contract with the phone: `contract/phone/panorama-merge.json` holds what Tonalité for iPhone's merge
//! decides of three made-up panoramas (its `StitchTests/ContractTests.swift` makes the file). The same pictures are
//! drawn here, merged by this crate's writing of the method, and held to the phone's numbers.
//!
//! The world is the phone's `ContractWorld`, written again: a wall painted with noise, seen by pinhole cameras
//! that turn and step about. Every number of it comes from additions, multiplications, divisions and square roots
//! alone, which every machine rounds alike, so the pictures drawn here are the phone's to the bit. A change there
//! is a change here.

use super::frame::Frame;
use super::picture::{Picture, code};
use super::projections;
use super::render::Projection;
use super::rotation::{Intrinsics, Rotation};
use super::steady;
use super::{
    Decided, EDITOR_EXPOSURE, Limits, Merged, Options, Solution, drawn, drawn_larger, panorama,
};
use serde::Deserialize;

/// A number from 0 to 1 for a point of a lattice.
fn hash(i: i64, j: i64, seed: u64) -> f64 {
    let mut z = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / 9_007_199_254_740_992.0
}

/// The lattice's numbers, blended smoothly between its points.
fn smooth(x: f64, y: f64, seed: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (i as i64, j as i64);
    let (a, b) = (hash(i, j, seed), hash(i + 1, j, seed));
    let (c, d) = (hash(i, j + 1, seed), hash(i + 1, j + 1, seed));
    let (top, bottom) = (a + (b - a) * sx, c + (d - c) * sx);
    top + (bottom - top) * sy
}

/// Each cell of the lattice one number: hard edges and corners.
fn block(x: f64, y: f64, seed: u64) -> f64 {
    hash(x.floor() as i64, y.floor() as i64, seed)
}

/// The wall's linear colour at (u, v), in units of its distance.
fn colour(u: f64, v: f64) -> [f64; 3] {
    let soft = smooth(u * 3.0, v * 3.0, 1);
    let blocks = block(u * 14.0, v * 14.0, 2);
    let small = block(u * 45.0, v * 45.0, 3);
    let fine = smooth(u * 90.0, v * 90.0, 4);
    let light = 0.08 + 0.30 * soft + 0.22 * blocks + 0.10 * small + 0.08 * fine;
    let hue = smooth(u * 5.0, v * 5.0, 5);
    [light * (0.7 + 0.6 * hue), light, light * (1.3 - 0.6 * hue)]
}

/// World → camera for a camera turned left by the angle whose sine is `yaw` and up by the one whose sine is
/// `pitch`.
fn rotation(yaw: f64, pitch: f64) -> Rotation {
    let (s, sp) = (yaw, pitch);
    let (c, cp) = ((1.0 - s * s).sqrt(), (1.0 - sp * sp).sqrt());
    Rotation([s, -c, 0.0, sp * c, sp * s, -cp, cp * c, cp * s, sp])
}

/// A camera's picture of the wall, as a merge keeps a developed frame.
#[allow(clippy::too_many_arguments)]
fn picture(
    width: usize,
    height: usize,
    focal: f64,
    rotation: &Rotation,
    p: [f64; 3],
    gain: f64,
    tint: [f64; 3],
    vignette: f64,
    bump: f64,
    clipped: bool,
) -> Picture {
    let mut rgb = vec![0u16; width * height * 3];
    let r = &rotation.0;
    let (cx, cy) = (width as f64 / 2.0, height as f64 / 2.0);
    let half2 = (width * width + height * height) as f64 / 4.0;
    // From 1 at the middle (t = ½) to nothing six tenths of the way to an edge.
    let hill = |t: f64| -> f64 {
        let q = 1.0 - (2.0 * t - 1.0) * (2.0 * t - 1.0) / 0.36;
        if q > 0.0 { q * q } else { 0.0 }
    };
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0f64; 3];
            let b = bump
                * hill((x as f64 + 0.5) / width as f64)
                * hill((y as f64 + 0.5) / height as f64);
            for sy in 0..2 {
                for sx in 0..2 {
                    let px = (x as f64 + 0.25 + 0.5 * sx as f64 + b - cx) / focal;
                    let py = (y as f64 + 0.25 + 0.5 * sy as f64 - 0.5 * b - cy) / focal;
                    // The ray in the world, and where it meets the wall.
                    let d = [
                        r[0] * px + r[3] * py + r[6],
                        r[1] * px + r[4] * py + r[7],
                        r[2] * px + r[5] * py + r[8],
                    ];
                    let t = (1.0 - p[0]) / d[0];
                    let c = colour(-(p[1] + t * d[1]), -(p[2] + t * d[2]));
                    sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
                }
            }
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let k = gain * (1.0 - vignette * (dx * dx + dy * dy) / half2) / 4.0;
            let i = (y * width + x) * 3;
            let most = if clipped { 1.0f32 } else { f32::INFINITY };
            rgb[i] = code(((sum[0] * k * tint[0]) as f32).min(most));
            rgb[i + 1] = code(((sum[1] * k * tint[1]) as f32).min(most));
            rgb[i + 2] = code(((sum[2] * k * tint[2]) as f32).min(most));
        }
    }
    Picture::new(width, height, rgb)
}

/// One frame of a case: where the phone's motion said it looked (the sines of its yaw and pitch), how far from
/// there it truly looked, where the camera stood, its exposure, what its red, green and blue are each multiplied by
/// besides (the light's colour when it was taken), how far its middle is drawn aside, and the light its exposure is
/// said to have given it against the first's (seconds × ISO).
#[derive(Clone, Copy)]
struct Shot {
    yaw: f64,
    pitch: f64,
    off: (f64, f64),
    position: [f64; 3],
    gain: f64,
    tint: [f64; 3],
    bump: f64,
    light: f64,
    /// The stops its file states, at which the editor opens it (`Frame::opens`).
    opens: f32,
}

struct Scene {
    /// The focal length the frames say, and the lens's own.
    said: f64,
    focal: f64,
    vignette: f64,
    shots: Vec<Shot>,
    /// Its pictures end at the sensor's white, 1.
    clipped: bool,
}

const WIDTH: usize = 384;
const HEIGHT: usize = 288;

/// Four frames, two over two, of a camera that only turned: each a little off where the motion said, the lens a
/// hundredth longer than the frames say, each frame its own exposure, the corners darker; the third taken when the
/// light was half as bright, redder and less blue.
fn turned() -> Scene {
    let shot = |yaw, pitch, off, gain| Shot {
        yaw,
        pitch,
        off,
        position: [0.0; 3],
        gain,
        tint: if gain == 0.5 {
            [1.125, 1.0, 0.75]
        } else {
            [1.0; 3]
        },
        bump: 0.0,
        light: 1.0,
        opens: EDITOR_EXPOSURE,
    };
    Scene {
        said: 520.0,
        focal: 525.2,
        vignette: 0.25,
        shots: vec![
            shot(0.15, 0.11, (0.002, -0.001), 1.0),
            shot(-0.15, 0.11, (-0.003, 0.002), 1.08),
            shot(0.15, -0.11, (0.001, 0.003), 0.5),
            shot(-0.15, -0.11, (-0.002, -0.002), 1.03),
        ],
        clipped: false,
    }
}

/// Five frames in a row of a camera that stepped towards the wall and along it as it turned: a turn alone leaves
/// them apart. The second's middle is three pixels from where the others have it.
fn moved() -> Scene {
    Scene {
        said: 520.0,
        focal: 520.0,
        vignette: 0.2,
        shots: (0..5)
            .map(|k| {
                let step = (k - 2) as f64;
                Shot {
                    yaw: -0.12 * step,
                    pitch: 0.01 * step,
                    off: (0.0, 0.0),
                    position: [0.03 * step, 0.02 * step, 0.0],
                    gain: 1.0,
                    tint: [1.0; 3],
                    bump: if k == 1 { 3.0 } else { 0.0 },
                    light: 1.0,
                    opens: EDITOR_EXPOSURE,
                }
            })
            .collect(),
        clipped: false,
    }
}

/// Four frames in a row, each given its own exposure and saying it, near enough: four times the first's light, twice
/// and half, and opened by itself as its own file states. What is brightest in the second is lost there, and whole in the frames beside it where they see it.
fn exposed() -> Scene {
    let shot = |yaw, pitch, off, gain, light, opens| Shot {
        yaw,
        pitch,
        off,
        position: [0.0; 3],
        gain,
        tint: [1.0; 3],
        bump: 0.0,
        light,
        opens,
    };
    Scene {
        said: 520.0,
        focal: 520.0,
        vignette: 0.2,
        shots: vec![
            shot(0.3, 0.0, (0.001, -0.002), 0.4, 1.0, 1.9),
            shot(0.1, 0.01, (-0.002, 0.001), 1.65, 4.0, 0.4),
            shot(-0.1, -0.01, (0.002, 0.001), 0.78, 2.0, 1.1),
            shot(-0.3, 0.0, (-0.001, 0.002), 0.2, 0.5, 2.7),
        ],
        clipped: true,
    }
}

/// The scene's frames as a panorama's come in: looking where the motion said, and lost light as `develop` has it.
fn frames(scene: &Scene) -> Vec<Frame> {
    scene
        .shots
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let picture = picture(
                WIDTH,
                HEIGHT,
                scene.focal,
                &rotation(s.yaw + s.off.0, s.pitch + s.off.1),
                s.position,
                s.gain,
                s.tint,
                scene.vignette,
                s.bump,
                scene.clipped,
            )
            .whitened(s.light as f32);
            let mut frame = Frame::new(
                &format!("{:03}-main.dng", k + 1),
                "main",
                picture,
                rotation(s.yaw, s.pitch),
                Intrinsics {
                    focal: scene.said,
                    cx: WIDTH as f64 / 2.0,
                    cy: HEIGHT as f64 / 2.0,
                },
            );
            frame.exposure = steady::ln(s.light);
            frame.opens = s.opens;
            frame
        })
        .collect()
}

/// `contract/phone/panorama-merge.json`.
#[derive(Deserialize)]
struct Contract {
    method: String,
    cases: Vec<Case>,
    views: Vec<View>,
}

/// Frames that look somewhere, no pictures in them, and what the phone's merge makes of them: the projection it
/// takes by itself, and where each projection's picture ends.
#[derive(Deserialize)]
struct View {
    name: String,
    /// Each frame's size and focal length, pixels.
    width: usize,
    height: usize,
    focal: f64,
    /// Where each frame looks: yaw, pitch and roll, degrees.
    frames: Vec<[f64; 3]>,
    own: Projection,
    pictures: Vec<Ends>,
}

#[derive(Deserialize)]
struct Ends {
    projection: Projection,
    /// The share of what the frames saw that is beyond its edges.
    leaves: f64,
    origin: [f64; 2],
    width: usize,
    height: usize,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    notes: Vec<String>,
    /// What the merge decided, as a `merge.json` has it, but for its seams' runs and, until `unpacked`, its frames'
    /// warps.
    solution: Solution,
    /// The seams' runs (`Cut::runs`) in one line, a space between two numbers.
    seams: Option<String>,
    /// Each frame's warp (`Placed::warp`) in one line, a space between two numbers, and nothing for a frame that
    /// has none: a frame moved to meet its neighbours has 1 682 numbers (`meet`).
    #[serde(default)]
    warps: Option<Vec<Option<String>>>,
    /// The merged picture at eight places across and six down (red, green, blue each, 1 the file's white).
    probes: Vec<Vec<f32>>,
    /// Where the picture is whole, as the phone found it (`Stitcher.Result.whole`): x0, y0, x1, y1 in its
    /// pixels; left out where that is all of it.
    #[serde(default)]
    whole: Option<Vec<usize>>,
}

impl Case {
    /// As a merge has it: the frames' warps put back into `solution` from their lines.
    fn unpacked(mut self) -> Case {
        if let Some(warps) = self.warps.take() {
            assert_eq!(
                warps.len(),
                self.solution.frames.len(),
                "{}: a warp's line a frame",
                self.name
            );
            for (frame, line) in self.solution.frames.iter_mut().zip(warps) {
                frame.warp = line.map(|line| {
                    line.split(' ')
                        .map(|n| n.parse().expect("a number"))
                        .collect()
                });
            }
        }
        self
    }
}

/// Whether a picture is whole where the phone's is: the same rectangle, to two pixels a side (a pixel at the very
/// edge of a frame may be seen on one machine and not on another).
fn whole_as(
    theirs: &Option<Vec<usize>>,
    ours: Option<super::whole::Rectangle>,
) -> Result<(), String> {
    let ours = ours.map(|r| vec![r.x0, r.y0, r.x1, r.y1]);
    let near = match (theirs, &ours) {
        (None, None) => true,
        (Some(t), Some(o)) => t.len() == 4 && t.iter().zip(o).all(|(a, b)| a.abs_diff(*b) <= 2),
        _ => false,
    };
    if near {
        Ok(())
    } else {
        Err(format!(
            "whole where the phone's is {theirs:?}, here {ours:?}"
        ))
    }
}

/// What differs between the phone's merge of a case and this one's, beyond what two machines' own rounding of a
/// sine or a logarithm leaves; and the farthest apart anything compared was, by kind, for the log.
fn differences(
    theirs: &Case,
    ours: &Solution,
    probes: &[[f32; 3]],
) -> (Vec<String>, Vec<(String, f64)>) {
    let mut out = vec![];
    let mut farthest: Vec<(String, f64)> = vec![];
    let mut near = |what: String, kind: &str, x: &[f64], y: &[f64], within: f64, relative: bool| {
        if x.len() != y.len() {
            out.push(format!("{what}: {} numbers, {}", x.len(), y.len()));
            return;
        }
        for (k, (p, q)) in x.iter().zip(y).enumerate() {
            let apart = (p - q).abs()
                / if relative {
                    p.abs().max(q.abs()).max(1e-300)
                } else {
                    1.0
                };
            match farthest.iter_mut().find(|f| f.0 == kind) {
                Some(f) => f.1 = f.1.max(apart),
                None => farthest.push((kind.to_string(), apart)),
            }
            if !(apart <= within) {
                out.push(format!("{what}[{k}]: {p}, {q}"));
                return;
            }
        }
    };
    let wide =
        |v: &Option<Vec<f32>>| -> Vec<f64> { v.iter().flatten().map(|v| *v as f64).collect() };
    let s = &theirs.solution;
    let mut same = vec![];
    if s.method != ours.method {
        same.push(format!("method: {}, {}", s.method, ours.method));
    }
    if s.root != ours.root {
        same.push(format!("root: {}, {}", s.root, ours.root));
    }
    if s.frames.len() != ours.frames.len() {
        same.push(format!("frames: {}, {}", s.frames.len(), ours.frames.len()));
        return (same, vec![]);
    }
    for (f, g) in s.frames.iter().zip(&ours.frames) {
        let name = &f.name;
        if f.name != g.name {
            same.push(format!("a frame's name: {}, {}", f.name, g.name));
        }
        near(
            format!("{name} rotation"),
            "rotation",
            &f.rotation,
            &g.rotation,
            1e-7,
            false,
        );
        near(
            format!("{name} focal"),
            "focal",
            &[f.focal],
            &[g.focal],
            1e-6,
            true,
        );
        near(
            format!("{name} middle"),
            "middle",
            &[f.cx, f.cy],
            &[g.cx, g.cy],
            1e-6,
            false,
        );
        near(
            format!("{name} lens"),
            "lens",
            &[f.k1, f.k2],
            &[g.k1, g.k2],
            1e-6,
            false,
        );
        if f.stand.is_some() != g.stand.is_some() || f.warp.is_some() != g.warp.is_some() {
            same.push(format!("{name}: a stand or a warp on one side only"));
        }
        near(
            format!("{name} stand"),
            "stand",
            f.stand.as_deref().unwrap_or(&[]),
            g.stand.as_deref().unwrap_or(&[]),
            1e-6,
            false,
        );
        near(
            format!("{name} warp"),
            "warp",
            &wide(&f.warp),
            &wide(&g.warp),
            1e-3,
            false,
        );
        near(
            format!("{name} gain"),
            "gain",
            &[f.gain],
            &[g.gain],
            1e-6,
            false,
        );
        if f.colour.is_some() != g.colour.is_some() {
            same.push(format!("{name}: a colour on one side only"));
        }
        near(
            format!("{name} colour"),
            "colour",
            f.colour.as_deref().unwrap_or(&[]),
            g.colour.as_deref().unwrap_or(&[]),
            1e-6,
            false,
        );
        near(
            format!("{name} tone"),
            "tone",
            &wide(&f.tone),
            &wide(&g.tone),
            1e-5,
            false,
        );
    }
    if s.surface.is_some() != ours.surface.is_some() {
        same.push("a surface on one side only".into());
    }
    near(
        "surface".into(),
        "surface",
        s.surface.as_deref().unwrap_or(&[]),
        ours.surface.as_deref().unwrap_or(&[]),
        1e-6,
        false,
    );
    if s.falloff.keys().ne(ours.falloff.keys()) {
        same.push("the lenses whose fall-off was fitted".into());
    }
    for (lens, v) in &s.falloff {
        let w = ours.falloff.get(lens).map_or(&[][..], |w| &w[..]);
        near(format!("{lens} fall-off"), "fall-off", v, w, 1e-6, false);
    }
    if s.projection != ours.projection {
        same.push(format!(
            "projection: {:?}, {:?}",
            s.projection, ours.projection
        ));
    }
    near(
        "middle".into(),
        "plan",
        &s.middle,
        &ours.middle,
        1e-7,
        false,
    );
    near(
        "plan's focal".into(),
        "plan",
        &[s.plan_focal],
        &[ours.plan_focal],
        1e-6,
        true,
    );
    near(
        "origin".into(),
        "origin",
        &s.origin,
        &ours.origin,
        1e-3,
        false,
    );
    if (s.width, s.height) != (ours.width, ours.height) {
        same.push(format!(
            "size: {} × {}, {} × {}",
            s.width, s.height, ours.width, ours.height
        ));
    }
    match (&s.seams, &ours.seams) {
        (Some(a), Some(b)) => {
            if (a.cell, a.width, a.height) != (b.cell, b.width, b.height) {
                same.push("the seams' grid".into());
            }
            // A cell or two may fall to the other frame where the two cost the same to the last digit.
            for (k, (p, q)) in a.cells.iter().zip(&b.cells).enumerate() {
                if p.abs_diff(*q) > 2 + p.max(q) / 500 {
                    same.push(format!("seams: frame {k} has {p} cells, {q}"));
                }
            }
        }
        (None, None) => {}
        _ => same.push("seams on one side only".into()),
    }
    near(
        "baseline exposure".into(),
        "baseline exposure",
        &[s.baseline_exposure as f64],
        &[ours.baseline_exposure as f64],
        1e-5,
        false,
    );
    near(
        "headroom".into(),
        "headroom",
        &[s.headroom as f64],
        &[ours.headroom as f64],
        1e-5,
        true,
    );
    if theirs.probes.len() != probes.len() {
        same.push(format!("probes: {}, {}", theirs.probes.len(), probes.len()));
    }
    // Both as a file's half floats hold them: a value on the edge of two of them is a part in a thousand apart.
    let mut most = 0.0f64;
    for (k, (p, q)) in theirs.probes.iter().zip(probes).enumerate() {
        for c in 0..3.min(p.len()) {
            let apart = (p[c] - q[c]).abs();
            most = most.max(apart as f64 / p[c].max(q[c]).max(1e-3) as f64);
            if apart > 2e-5 + 2.5e-3 * p[c].max(q[c]) {
                same.push(format!("probe {k}: {p:?}, {q:?}"));
                break;
            }
        }
    }
    drop(near);
    farthest.push(("probes (relative)".into(), most));
    out.extend(same);
    (out, farthest)
}

/// The merged picture at the places read: eight across, six down, each the middle of its part of the picture, as
/// the half floats of its file hold it (the phone's are read back from its file).
fn probes(merged: &Merged) -> Vec<[f32; 3]> {
    let p = &merged.picture;
    (0..6)
        .flat_map(|j| {
            (0..8).map(move |i| ((2 * i + 1) * p.width / 16, (2 * j + 1) * p.height / 12))
        })
        .map(|(x, y)| {
            std::array::from_fn(|c| half::f16::from_f32(p.rgb[(y * p.width + x) * 3 + c]).to_f32())
        })
        .collect()
}

#[test]
fn the_merge_is_the_phones() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/phone/panorama-merge.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut contract: Contract = serde_json::from_str(&text).expect("the contract reads");
    contract.cases = contract.cases.into_iter().map(Case::unpacked).collect();
    assert_eq!(
        contract.method,
        super::METHOD,
        "the phone's merge is now {:?} and this one {:?}: what the phone changed in its Stitch is to be written \
         here too, and METHOD with it (docs/PEER.md)",
        contract.method,
        super::METHOD
    );
    let scenes = [
        ("turned", turned()),
        ("moved", moved()),
        ("exposed", exposed()),
    ];
    assert_eq!(
        contract
            .cases
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        scenes.iter().map(|s| s.0).collect::<Vec<_>>()
    );
    let said = |farthest: &[(String, f64)]| {
        farthest
            .iter()
            .map(|(kind, apart)| format!("{kind} {apart:.1e}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for (case, (name, scene)) in contract.cases.iter().zip(&scenes) {
        // Decided here: the same merge as the phone's.
        let notes = vec![format!(
            "panorama of {} frames, main, exposure held",
            scene.shots.len()
        )];
        let merged = panorama(frames(scene), notes, &Options::default(), &|_, _| true)
            .expect("the merge runs");
        let (apart, farthest) = differences(case, &merged.solution, &probes(&merged));
        println!("{name}:");
        for (ours, theirs) in merged.notes.iter().zip(&case.notes) {
            println!("  {ours}");
            if ours != theirs {
                println!("  the phone's: {theirs}");
            }
        }
        println!(
            "  decided here, farthest from the phone's: {}",
            said(&farthest)
        );
        assert!(
            apart.is_empty(),
            "{name}: this merge is not the phone's (the phone's, then this one's): {}",
            apart.join("; ")
        );
        // What the merge says of itself is the phone's wording too: its notes are the picture's description.
        assert_eq!(merged.notes.len(), case.notes.len(), "{name}: the notes");
        assert_eq!(
            merged.notes.last(),
            case.notes.last(),
            "{name}: the picture's size"
        );
        assert!(!merged.as_decided);
        // Whole where the phone's is, so that its file starts with the same crop.
        whole_as(&case.whole, merged.picture.whole).unwrap_or_else(|e| panic!("{name}: {e}"));
        println!(
            "  whole at {:?}, the phone's at {:?}",
            merged.picture.whole.map(|r| r.corners()),
            case.whole
        );
        assert!(
            case.whole.is_some(),
            "{name}: the contract says where it is whole"
        );

        // Drawn as the phone decided, from what its `merge.json` would say: the phone's picture, nothing searched.
        let mut decided = Decided {
            version: 1,
            method: case.solution.method.clone(),
            notes: case.notes.clone(),
            solution: case.solution.clone(),
        };
        if let Some(cut) = &mut decided.solution.seams {
            let runs = case
                .seams
                .as_ref()
                .expect("the contract has the seams it cut");
            cut.runs = Some(
                runs.split(' ')
                    .map(|n| n.parse().expect("a number"))
                    .collect(),
            );
        }
        let again =
            drawn(frames(scene), &decided, &|_, _| true).expect("the phone's merge is drawn");
        assert!(again.as_decided);
        assert_eq!(
            again.notes, case.notes,
            "{name}: drawn as decided, the notes are the phone's"
        );
        assert_eq!(
            again.solution, decided.solution,
            "{name}: drawn as decided, what was decided is kept"
        );
        let (apart, farthest) = differences(case, &again.solution, &probes(&again));
        println!(
            "  drawn as the phone decided, farthest from the phone's: {}",
            said(&farthest)
        );
        assert!(
            apart.is_empty(),
            "{name}: drawn as the phone decided, the picture is not the phone's: {}",
            apart.join("; ")
        );
        whole_as(&case.whole, again.picture.whole)
            .unwrap_or_else(|e| panic!("{name}: drawn as the phone decided, {e}"));
        // And what this merge writes of its own decisions draws its own picture again, to the last value.
        let own = merged.decided();
        let text = serde_json::to_string(&own).unwrap();
        let read: Decided = serde_json::from_str(&text).unwrap();
        assert_eq!(read, own, "{name}: what was decided reads back as written");
        let twice = drawn(frames(scene), &read, &|_, _| true).expect("this merge is drawn again");
        assert!(
            twice.picture.rgb == merged.picture.rgb,
            "{name}: drawn as decided here, the picture is another"
        );
        assert_eq!(
            twice.picture.baseline_exposure,
            merged.picture.baseline_exposure
        );
        assert_eq!(twice.picture.whole, merged.picture.whole);
    }
}

/// Each of the contract's views takes the projection the phone gives it, and each projection's picture ends where the
/// phone's does: all the way round, with a pole in it, or cut.
#[test]
fn the_views_are_the_phones() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/phone/panorama-merge.json");
    let contract: Contract =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).expect("the contract reads");
    assert!(contract.views.len() >= 8);
    for view in &contract.views {
        let (w, h) = (view.width, view.height);
        let frames: Vec<Frame> = view
            .frames
            .iter()
            .map(|look| {
                let [yaw, pitch, roll] = look.map(|a| a * steady::PI / 180.0);
                Frame::new(
                    "a frame",
                    "main",
                    Picture::new(w, h, vec![0; w * h * 3]),
                    Rotation::camera(yaw, pitch, roll),
                    Intrinsics {
                        focal: view.focal,
                        cx: w as f64 / 2.0,
                        cy: h as f64 / 2.0,
                    },
                )
            })
            .collect();
        assert_eq!(projections::own(&frames), view.own, "{}", view.name);
        for theirs in &view.pictures {
            let what = format!("{}, {}", view.name, theirs.projection.name());
            let plan = projections::plan(&frames, theirs.projection, view.focal, usize::MAX, 0);
            assert_eq!(
                (plan.width, plan.height),
                (theirs.width, theirs.height),
                "{what}"
            );
            let leaves = projections::left_out(&frames, &plan);
            assert!((leaves - theirs.leaves).abs() < 3e-4, "{what}: {leaves}");
            assert!(
                (plan.origin.0 - theirs.origin[0]).abs() < 1e-3
                    && (plan.origin.1 - theirs.origin[1]).abs() < 1e-3,
                "{what}: {:?}",
                plan.origin
            );
        }
    }
}

/// Another method's decisions, or other frames', are refused and not drawn wrongly.
#[test]
fn what_was_decided_elsewhere_must_fit() {
    let scene = turned();
    let notes = vec!["panorama of 4 frames, main, exposure held".to_string()];
    let merged = panorama(frames(&scene), notes, &Options::default(), &|_, _| true).unwrap();
    let decided = merged.decided();
    let refused = |d: &Decided| drawn(frames(&scene), d, &|_, _| true).is_err();
    assert!(!refused(&decided));
    let mut other = decided.clone();
    other.solution.method = "another merge 7".into();
    assert!(refused(&other));
    let mut fewer = decided.clone();
    fewer.solution.frames.pop();
    assert!(refused(&fewer));
    let mut renamed = decided.clone();
    renamed.solution.frames[1].name = "elsewhere.dng".into();
    assert!(refused(&renamed));
    let mut cut = decided.clone();
    cut.solution.seams.as_mut().unwrap().runs = None;
    assert!(refused(&cut));
    let mut short = decided.clone();
    short
        .solution
        .seams
        .as_mut()
        .unwrap()
        .runs
        .as_mut()
        .unwrap()
        .truncate(10);
    assert!(refused(&short));
}

/// A picture's values as the frames gave them (times what they were divided by to fit the file), averaged over
/// squares of `by` pixels: a large picture brought to a small one's size. `None` where a square holds a pixel no
/// frame saw.
fn averaged(merged: &Merged, by: usize) -> Vec<Option<[f32; 3]>> {
    let p = &merged.picture;
    let (w, h) = (p.width / by, p.height / by);
    (0..w * h)
        .map(|k| {
            let (x, y) = (k % w, k / w);
            let mut sum = [0.0f32; 3];
            for v in y * by..(y + 1) * by {
                for u in x * by..(x + 1) * by {
                    let i = (v * p.width + u) * 3;
                    if p.rgb[i] + p.rgb[i + 1] + p.rgb[i + 2] <= 0.0 {
                        return None;
                    }
                    for c in 0..3 {
                        sum[c] += p.rgb[i + c] * p.headroom;
                    }
                }
            }
            Some(sum.map(|s| s / (by * by) as f32))
        })
        .collect()
}

/// What a phone short of memory decided of a picture a quarter the size of its frames', drawn larger
/// (`drawn_larger`): every frame where it was decided, the seams' grid kept, each cell twice the pixels, and the
/// picture, averaged back down two by two, the small one.
#[test]
fn what_was_decided_is_drawn_larger() {
    for (name, scene) in [
        ("turned", turned()),
        ("moved", moved()),
        ("exposed", exposed()),
    ] {
        let notes = vec!["panorama, main, exposure held".to_string()];
        let whole = panorama(
            frames(&scene),
            notes.clone(),
            &Options::default(),
            &|_, _| true,
        )
        .unwrap();
        // Nothing to gain on a picture already at its frames' scale.
        assert!(whole.decided().larger(&Limits::EDITOR).is_none(), "{name}");
        let options = Options {
            max_pixels: whole.picture.width * whole.picture.height * 10 / 41,
            ..Default::default()
        };
        let small = panorama(frames(&scene), notes, &options, &|_, _| true).unwrap();
        let decided = small.decided();
        let cut = decided.solution.seams.clone().expect("seams were cut");
        // Its frames would allow a little over twice; twice exactly, by its longer side.
        let limits = Limits {
            max_pixels: 0,
            max_edge: 2 * small.picture.width.max(small.picture.height),
        };
        let large =
            drawn_larger(frames(&scene), &decided, &limits, &|_, _| true).expect("drawn larger");
        let (s, l) = (&small.picture, &large.picture);
        println!(
            "{name}: {} × {} at {} px a cell, drawn {} × {} at {}",
            s.width,
            s.height,
            cut.cell,
            l.width,
            l.height,
            large.solution.seams.as_ref().unwrap().cell
        );
        assert_eq!(large.larger, Some(2.0), "{name}");
        assert!(large.as_decided, "{name}");
        assert_eq!((l.width, l.height), (2 * s.width, 2 * s.height), "{name}");
        // Nothing of what was decided moved but the picture's own scale.
        let (was, now) = (&decided.solution, &large.solution);
        assert_eq!(now.frames, was.frames, "{name}: the frames");
        assert_eq!(now.plan_focal, 2.0 * was.plan_focal, "{name}");
        assert_eq!(now.origin, [2.0 * was.origin[0], 2.0 * was.origin[1]]);
        assert_eq!((&now.middle, now.projection), (&was.middle, was.projection));
        // Each cell twice the pixels: the same grid, the same frame to each cell.
        let grid = now.seams.as_ref().unwrap();
        assert_eq!(
            (grid.cell, grid.width, grid.height, &grid.runs, &grid.cells),
            (2 * cut.cell, cut.width, cut.height, &cut.runs, &cut.cells),
            "{name}: the seams"
        );
        let said = &large.notes[large.notes.len() - 3..];
        assert!(
            said[0].starts_with("drawn 2.000 times larger than the ")
                && said[1].starts_with("method: ")
                && said[2].starts_with(&format!("{} × {}", l.width, l.height)),
            "{name}: {said:?}"
        );
        // The same picture: averaged down two by two it is the small one, far nearer than the small one is to
        // itself a pixel aside.
        let (down, own) = (averaged(&large, 2), averaged(&small, 1));
        let (mut apart, mut aside, mut level, mut count) = (0.0f64, 0.0f64, 0.0f64, 0usize);
        for y in 0..s.height {
            for x in 0..s.width - 1 {
                let k = y * s.width + x;
                let (Some(a), Some(b), Some(c)) = (down[k], own[k], own[k + 1]) else {
                    continue;
                };
                for i in 0..3 {
                    apart += (a[i] - b[i]).abs() as f64;
                    aside += (c[i] - b[i]).abs() as f64;
                    level += b[i] as f64;
                }
                count += 1;
            }
        }
        println!(
            "  averaged down, {:.4} of its level from the small picture; the small picture a pixel aside, {:.4}; {} of {} pixels seen by both",
            apart / level,
            aside / level,
            count,
            s.width * s.height
        );
        assert!(count > s.width * s.height / 2, "{name}: {count} compared");
        assert!(
            apart / level < 0.02 && apart < aside / 4.0,
            "{name}: {apart} apart, {aside} a pixel aside, of {level}"
        );
    }
}

/// How much larger: the frames' own scale, under the longest side and the pixels allowed; the seams on a grid
/// whose cells are as much larger, to the nearest pixel, each given the frame that was at its middle.
#[test]
fn larger_is_as_large_as_the_limits_allow() {
    let scene = turned();
    let notes = vec!["panorama, main, exposure held".to_string()];
    let merged = panorama(frames(&scene), notes, &Options::default(), &|_, _| true).unwrap();
    // As a phone's merge of a large panorama says it: cells of 8 pixels, the picture at 0.6 of its frames' scale,
    // the left half the first frame's and the right the second's but for a row at the top that no frame saw.
    let mut decided = merged.decided();
    let s = &mut decided.solution;
    (s.width, s.height) = (15354, 9770);
    s.plan_focal = s.frames[0].focal * 0.6;
    let (gw, gh) = (1920usize, 1222usize);
    let mut runs = vec![-1, gw as i64];
    for _ in 1..gh {
        runs.extend([0, 960, 1, 960]);
    }
    s.seams = Some(super::Cut {
        cell: 8,
        width: gw,
        height: gh,
        cells: vec![960 * (gh - 1), 960 * (gh - 1), 0, 0],
        runs: Some(runs),
    });
    let any = Limits {
        max_pixels: 0,
        max_edge: 0,
    };
    let (full, by) = decided.larger(&any).expect("larger");
    assert!((by - 1.0 / 0.6).abs() < 1e-12);
    let f = &full.solution;
    assert_eq!((f.width, f.height), (25590, 16283));
    // 8 pixels a cell × 1.667: 13, on a grid that covers the picture.
    let cut = f.seams.as_ref().unwrap();
    assert_eq!((cut.cell, cut.width, cut.height), (13, 1969, 1253));
    // The same seams: a first row no frame saw, then the two halves, the line between them where it was (cell
    // 960 of 1920 across; 984 or 985 of 1969).
    let r = cut.runs.as_ref().unwrap();
    assert_eq!(r[..2], [-1, 1969]);
    assert!(r[2] == 0 && r[4] == 1 && (984..=985).contains(&r[3]) && r[3] + r[5] == 1969);
    assert_eq!(r.len(), 2 + 4 * 1252);
    assert_eq!(cut.cells[0] + cut.cells[1], 1969 * 1252);
    assert!(super::Seams::labels(r, 1969 * 1253).is_some());
    // The editor's limits leave it its frames' own scale: 416 million pixels.
    let (whole, by) = decided.larger(&Limits::EDITOR).unwrap();
    assert!((by - 1.0 / 0.6).abs() < 1e-12);
    assert_eq!(
        (whole.solution.width, whole.solution.height),
        (25590, 16283)
    );
    // A longest side: 16384 / 15354 = 1.067.
    let (edge, by) = decided
        .larger(&Limits {
            max_pixels: 0,
            max_edge: 16_384,
        })
        .unwrap();
    assert!((by - 16384.0 / 15354.0).abs() < 1e-12);
    assert_eq!((edge.solution.width, edge.solution.height), (16384, 10425));
    assert_eq!(edge.solution.seams.as_ref().unwrap().cell, 9);
    // As many pixels as 1.2 times each way.
    let (pixels, by) = decided
        .larger(&Limits {
            max_pixels: (15354.0 * 9770.0 * 1.2 * 1.2) as usize,
            max_edge: 0,
        })
        .unwrap();
    assert!((by - 1.2).abs() < 1e-6);
    assert_eq!(pixels.solution.seams.unwrap().cell, 10);
    // Under a fiftieth larger: not worth a picture.
    assert!(
        decided
            .larger(&Limits {
                max_pixels: 0,
                max_edge: 15600,
            })
            .is_none()
    );
    // Seams that do not say where they are cannot be drawn anywhere.
    decided.solution.seams.as_mut().unwrap().runs = None;
    assert!(decided.larger(&any).is_none());
}
