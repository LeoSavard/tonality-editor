// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The merge's contract with the phone: `contract/phone/panorama-merge.json` holds what Tonalité for iPhone's merge
//! decides of two made-up panoramas (its `StitchTests/ContractTests.swift` makes the file). The same pictures are
//! drawn here, merged by this crate's writing of the method, and held to the phone's numbers.
//!
//! The world is the phone's `ContractWorld`, written again: a wall painted with noise, seen by pinhole cameras
//! that turn and step about. Every number of it comes from additions, multiplications, divisions and square roots
//! alone, which every machine rounds alike, so the pictures drawn here are the phone's to the bit. A change there
//! is a change here.

use super::frame::Frame;
use super::picture::{Picture, code};
use super::rotation::{Intrinsics, Rotation};
use super::{Decided, Merged, Options, Solution, drawn, panorama};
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
    vignette: f64,
    bump: f64,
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
            rgb[i] = code((sum[0] * k) as f32);
            rgb[i + 1] = code((sum[1] * k) as f32);
            rgb[i + 2] = code((sum[2] * k) as f32);
        }
    }
    Picture::new(width, height, rgb)
}

/// One frame of a case: where the phone's motion said it looked (the sines of its yaw and pitch), how far from
/// there it truly looked, where the camera stood, its exposure, and how far its middle is drawn aside.
#[derive(Clone, Copy)]
struct Shot {
    yaw: f64,
    pitch: f64,
    off: (f64, f64),
    position: [f64; 3],
    gain: f64,
    bump: f64,
}

struct Scene {
    /// The focal length the frames say, and the lens's own.
    said: f64,
    focal: f64,
    vignette: f64,
    shots: Vec<Shot>,
}

const WIDTH: usize = 384;
const HEIGHT: usize = 288;

/// Four frames, two over two, of a camera that only turned: each a little off where the motion said, the lens a
/// hundredth longer than the frames say, each frame its own exposure, the corners darker.
fn turned() -> Scene {
    let shot = |yaw, pitch, off, gain| Shot {
        yaw,
        pitch,
        off,
        position: [0.0; 3],
        gain,
        bump: 0.0,
    };
    Scene {
        said: 520.0,
        focal: 525.2,
        vignette: 0.25,
        shots: vec![
            shot(0.15, 0.11, (0.002, -0.001), 1.0),
            shot(-0.15, 0.11, (-0.003, 0.002), 1.08),
            shot(0.15, -0.11, (0.001, 0.003), 0.94),
            shot(-0.15, -0.11, (-0.002, -0.002), 1.03),
        ],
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
                    bump: if k == 1 { 3.0 } else { 0.0 },
                }
            })
            .collect(),
    }
}

/// The scene's frames as a panorama's come in: looking where the motion said.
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
                scene.vignette,
                s.bump,
            );
            Frame::new(
                &format!("{:03}-main.dng", k + 1),
                "main",
                picture,
                rotation(s.yaw, s.pitch),
                Intrinsics {
                    focal: scene.said,
                    cx: WIDTH as f64 / 2.0,
                    cy: HEIGHT as f64 / 2.0,
                },
            )
        })
        .collect()
}

/// `contract/phone/panorama-merge.json`.
#[derive(Deserialize)]
struct Contract {
    method: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    notes: Vec<String>,
    /// What the merge decided, as a `merge.json` has it, but for its seams' runs.
    solution: Solution,
    /// The seams' runs (`Cut::runs`) in one line, a space between two numbers.
    seams: Option<String>,
    /// The merged picture at eight places across and six down (red, green, blue each, 1 the file's white).
    probes: Vec<Vec<f32>>,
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
    let contract: Contract = serde_json::from_str(&text).expect("the contract reads");
    assert_eq!(
        contract.method,
        super::METHOD,
        "the phone's merge is now {:?} and this one {:?}: what the phone changed in its Stitch is to be written \
         here too, and METHOD with it (docs/PEER.md)",
        contract.method,
        super::METHOD
    );
    let scenes = [("turned", turned()), ("moved", moved())];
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
