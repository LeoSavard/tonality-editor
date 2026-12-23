// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The pipeline's contract with the phone (docs/PEER.md, "The rule", item 5; contract/README.md), as tests. The
//! owner's rule (2026-12-22): a user gets "the exact same result on both platforms", so the two pipelines "have to
//! agree systematically on each step".
//!
//! - `contract/server/pipeline.json` is written from the code's own constants, never retyped: the process version
//!   and the versions each rendering change took, the worker's generations, every constant that shapes a pixel in
//!   the develop (`tonality_color::params`, the engine's maps, haze and sky) and the parity bounds. Each run
//!   compares the stored file with the code and fails with the differences; `TONALITY_CONTRACT_WRITE=1` writes it
//!   again, for a change the phone has been told about (`crates/api/src/contract.rs`'s convention).
//! - `contract/phone/pipeline.json`, when `dev/peer --contract` has copied it, is the phone's own constants in the
//!   same shape, for what it implements. Every key it holds is held to the server's value, each difference named.
//!   Until the file is there the test passes, saying so.
//!
//! This module is in the worker because the worker sees every constant: it depends on `tonality-color` and
//! `tonality-engine`, and the generations are its own.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tonality_color::params;

fn contract_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")
}

/// A single-precision constant as its shortest decimal, the text the code holds (`0.06`, not the double it
/// widens to), so the phone's `Float` or `Double` of the same text compares equal.
fn f32_value(v: f32) -> Value {
    json!(v.to_string().parse::<f64>().unwrap())
}

/// The pipeline as this build has it, from its constants. Keys are the constants' names in camelCase, grouped by
/// the stage they shape.
fn pipeline() -> Value {
    json!({
        // The rendering an edit is made under, and the version each change of rendering took (`PROCESS_VERSION`'s
        // comment says how an edit from before keeps its own).
        "process": {
            "version": params::PROCESS_VERSION,
            "cameraPoints": params::CAMERA_POINTS_VERSION,
            "cameraToneMap": params::CAMERA_TONE_MAP_VERSION,
            "clarity": params::CLARITY_VERSION,
        },
        // What the worker's cached proxies, metadata and camera renderings were made by (`crate::INGEST_GENERATION`
        // and the others, which say what each step changed).
        "ingest": {
            "generation": crate::INGEST_GENERATION,
            "metaRevision": crate::META_REVISION,
            "cameraGeneration": crate::CAMERA_GENERATION,
        },
        "develop": {
            // The whole-frame maps develop binds (`tonality_engine::develop::MAP_LAYERS`) and their long edge
            // (`tonality_color::maps::MAP_LONG`).
            "mapLayers": tonality_engine::develop::MAP_LAYERS,
            "mapLong": tonality_color::maps::MAP_LONG,
            // Texture and Clarity (DESIGN.md §7, "Local contrast").
            "localContrast": {
                "textureRadius": params::TEXTURE_RADIUS,
                "textureEps": params::TEXTURE_EPS,
                "clarityRadius": params::CLARITY_RADIUS,
                "clarityEps": params::CLARITY_EPS,
                "clarityWideRadius": params::CLARITY_WIDE_RADIUS,
                "clarityWideEps": params::CLARITY_WIDE_EPS,
                "clarityGainMax": params::CLARITY_GAIN_MAX,
                "clarityGainLinear": params::CLARITY_GAIN_LINEAR,
                "localLimit": params::LOCAL_LIMIT,
                "clarityShadowRamp": params::CLARITY_SHADOW_RAMP,
                "clarityHighlightRamp": params::CLARITY_HIGHLIGHT_RAMP,
                "clarityDevelopedRange": params::CLARITY_DEVELOPED_RANGE,
            },
            // Exposure and the tone curve: where grey, black and white sit, and the shoulder.
            "tone": {
                "baselineEv": params::BASELINE_EV,
                "defaultBlackEv": params::DEFAULT_BLACK_EV,
                "defaultWhiteEv": params::DEFAULT_WHITE_EV,
                "cameraBlackEv": params::CAMERA_BLACK_EV,
                "cameraWhiteEv": params::CAMERA_WHITE_EV,
                "newPerChannel": params::NEW_PER_CHANNEL,
                "newToWhite": params::NEW_TO_WHITE,
                "shoulderOrder": params::SHOULDER_ORDER,
            },
            // The light controls' packing (`params/pack.rs`): Contrast's steepness, Highlights' and Shadows' slope.
            "light": {
                "contrastScale": params::CONTRAST_SCALE,
                "lightSlopeRange": params::LIGHT_SLOPE_RANGE,
                "lightContrastGain": params::LIGHT_CONTRAST_GAIN,
            },
            "grading": {
                "gradeChroma": params::GRADE_CHROMA,
                "gradeLightness": params::GRADE_LIGHTNESS,
            },
            "negative": {
                "negativeScale": params::NEGATIVE_SCALE,
            },
            "defringe": {
                "fringeReach": params::FRINGE_REACH,
                "fringeEdgeStops": params::FRINGE_EDGE_STOPS,
            },
            "mixer": {
                "primaryHueDegrees": params::PRIMARY_HUE_DEGREES,
                "primaryStrength": params::PRIMARY_STRENGTH,
            },
            "film": {
                "filmInterlayer": params::FILM_INTERLAYER,
                "halationMax": params::HALATION_MAX,
                "halationMm": params::HALATION_MM,
                "halationGreen": params::HALATION_GREEN,
                "grainStops": params::GRAIN_STOPS,
                "frameMicrons": params::FRAME_MICRONS,
            },
            "masks": {
                "maxMasks": params::MAX_MASKS,
                "maxEdge": params::MAX_EDGE,
                "maskNames": params::MASK_NAMES,
            },
            // Dehaze (`tonality_engine::haze`): the dark channel prior and its refinement.
            "haze": {
                "patch": tonality_engine::haze::PATCH,
                "refineRadius": tonality_engine::haze::REFINE_RADIUS,
                "refineEps": f32_value(tonality_engine::haze::REFINE_EPS),
                "omega": f32_value(tonality_engine::haze::OMEGA),
            },
            // The sky found from the depth map (`tonality_engine::sky`).
            "sky": {
                "far": f32_value(tonality_engine::sky::FAR),
                "farReach": f32_value(tonality_engine::sky::FAR_REACH),
                "rough": f32_value(tonality_engine::sky::ROUGH),
                "green": f32_value(tonality_engine::sky::GREEN),
                "skyDrop": f32_value(tonality_engine::sky::SKY_DROP),
                "band": f32_value(tonality_engine::sky::BAND),
                "neighbourhood": f32_value(tonality_engine::sky::NEIGHBOURHOOD),
            },
        },
        // How far two renderings may differ and still be the same picture (`tonality_color::parity`).
        "parity": {
            "meanDeltaE2000": f32_value(tonality_color::parity::MEAN_LIMIT),
            "p99DeltaE2000": f32_value(tonality_color::parity::P99_LIMIT),
        },
    })
}

/// `v` with every object's keys in order, at every depth, so the file diffs line by line whatever order the
/// map keeps them in.
fn sorted(v: Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .map(|(k, x)| (k, sorted(x)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect::<Map<_, _>>(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(sorted).collect()),
        x => x,
    }
}

/// Every key of `want` is in `got` with the same value, each difference with its path and the two sides named
/// (`sides`: whose `want` is, whose `got` is): a key `got` lacks, a value that differs (numbers compared as
/// numbers, 1 and 1.0 alike), an array of another length. `got` may hold more.
fn held(want: &Value, got: &Value, at: &str, sides: (&str, &str), out: &mut Vec<String>) {
    let (ours, theirs) = sides;
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => {
            for (k, v) in w {
                match g.get(k) {
                    Some(gv) => held(v, gv, &format!("{at}.{k}"), sides, out),
                    None => out.push(format!("{at}.{k}: {ours} has it, {theirs} doesn't")),
                }
            }
        }
        (Value::Array(w), Value::Array(g)) => {
            if w.len() != g.len() {
                out.push(format!(
                    "{at}: {ours} {} items, {theirs} {}",
                    w.len(),
                    g.len()
                ));
                return;
            }
            for (i, (a, b)) in w.iter().zip(g).enumerate() {
                held(a, b, &format!("{at}[{i}]"), sides, out);
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() > 1e-9 {
                out.push(format!("{at}: {ours} {a}, {theirs} {b}"));
            }
        }
        (a, b) if a != b => out.push(format!("{at}: {ours} {a}, {theirs} {b}")),
        _ => {}
    }
}

/// `contract/server/pipeline.json` is the code's constants: the process version and the versions each change of
/// rendering took, the worker's generations, every constant that shapes a pixel and the parity bounds.
/// `TONALITY_CONTRACT_WRITE=1` writes it; any other run fails on a difference, naming each.
#[test]
fn the_pipeline_is_its_example() {
    let path = contract_dir().join("server/pipeline.json");
    let now = sorted(pipeline());
    if std::env::var_os("TONALITY_CONTRACT_WRITE").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!(
            "no {} (TONALITY_CONTRACT_WRITE=1 writes it)",
            path.display()
        )
    });
    let stored: Value = serde_json::from_str(&text).unwrap();
    let mut out = Vec::new();
    held(
        &stored,
        &now,
        "pipeline",
        ("the file", "the code"),
        &mut out,
    );
    // The other way round for what the code has and the file hasn't; the values differing were named above.
    let mut added = Vec::new();
    held(
        &now,
        &stored,
        "pipeline",
        ("the code", "the file"),
        &mut added,
    );
    out.extend(added.into_iter().filter(|d| d.ends_with("doesn't")));
    assert!(
        out.is_empty(),
        "the pipeline differs from contract/server/pipeline.json (a change the phone must make too; \
         TONALITY_CONTRACT_WRITE=1 writes the file once docs/PEER.md says so):\n  {}",
        out.join("\n  ")
    );
}

/// The phone's `contract/phone/pipeline.json`, its own constants in the same shape for what it implements, agrees
/// with this server's: every key it holds has the server's value, and the server has every key it holds. Passes,
/// saying so, while the phone has not written one.
#[test]
fn the_phones_pipeline_is_the_servers() {
    let path = contract_dir().join("phone/pipeline.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!(
            "the phone has no pipeline.json yet: nothing to hold (dev/peer --contract copies the phone's examples)"
        );
        return;
    };
    let phone: Value = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("the phone's pipeline.json doesn't parse: {e}"));
    let mut out = Vec::new();
    held(
        &phone,
        &sorted(pipeline()),
        "pipeline",
        ("the phone", "the server"),
        &mut out,
    );
    assert!(
        out.is_empty(),
        "the phone's pipeline (contract/phone/pipeline.json) differs from the server's; the two must agree on each \
         step (docs/PEER.md, \"The rule\", 5):\n  {}",
        out.join("\n  ")
    );
}
