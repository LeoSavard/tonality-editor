// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The pipeline's contract with the phone (docs/PEER.md, "The rule", item 5; contract/README.md), as tests. The
//! owner's rule (2026-12-22): a user gets "the exact same result on both platforms", so the two pipelines "have to
//! agree systematically on each step".
//!
//! - `contract/server/pipeline.json` is written from the code's own constants, never retyped: the process version
//!   and the versions each rendering change took, the worker's generations, every constant that shapes a pixel in
//!   the develop (`tonality_color::params`, the engine's maps, haze and sky), the ingest's, the levels', the
//!   camera's, the white balance's, the colour matrices, the tone curve's and the parity bounds and measure. Each run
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
use tonality_color::{cct, ingest, jmh, levels, mat, params, parity, tone};

fn contract_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")
}

/// A single-precision constant as its shortest decimal, the text the code holds (`0.06`, not the double it
/// widens to), so the phone's `Float` or `Double` of the same text compares equal.
fn f32_value(v: f32) -> Value {
    json!(v.to_string().parse::<f64>().unwrap())
}

/// A 3×3 matrix as nine numbers, row-major: the way the shaders' `vec3f` rows and the phone's `Matrix3` read.
fn m3(m: &mat::M3) -> Value {
    json!(m.iter().flatten().copied().collect::<Vec<f64>>())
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
        // …and the GPU ingest's own constants (`tonality_color::ingest`, twins of `shaders/ingest/*.wgsl`).
        "ingest": {
            "generation": crate::INGEST_GENERATION,
            "metaRevision": crate::META_REVISION,
            "cameraGeneration": crate::CAMERA_GENERATION,
            "hiliteHeadroom": ingest::HILITE_HEADROOM,
            "hilitePyramidWeights": ingest::HILITE_PYRAMID_WEIGHTS,
            "desaturation": ingest::DESATURATION,
            "softWhite": ingest::SOFT_WHITE,
            "reduceLumaEdges": ingest::REDUCE_LUMA_EDGES,
            "reduceSaturationEdges": ingest::REDUCE_SATURATION_EDGES,
            "reduceGain": ingest::REDUCE_GAIN,
            "assembleAlphaGain": ingest::ASSEMBLE_ALPHA_GAIN,
            "rcdEpsilon": ingest::RCD_EPSILON,
            "rcdLowPassEpsilon": ingest::RCD_LOW_PASS_EPSILON,
            "rcdClamp": ingest::RCD_CLAMP,
            "hotPixelRatio": ingest::HOT_PIXEL_RATIO,
            "hotPixelFloor": ingest::HOT_PIXEL_FLOOR,
        },
        // Where a frame saturates and where the ingest clips (`tonality_color::levels`).
        "levels": {
            "bins": levels::BINS,
            "floor": f32_value(levels::FLOOR),
            "share": f32_value(levels::SHARE),
            "relief": f32_value(levels::RELIEF),
            "declared": f32_value(levels::DECLARED),
            "shortOfDeclared": f32_value(levels::SHORT_OF_DECLARED),
            "clipOfObserved": f32_value(levels::CLIP_OF_OBSERVED),
            "clipCap": f32_value(levels::CLIP_CAP),
        },
        // A camera's photo: the stand-in baseline, where its black and white points open, and the phone's
        // capture at HLG's scale (`tonality_color::params`).
        "camera": {
            "baselineEv": params::BASELINE_EV,
            "blackEv": params::CAMERA_BLACK_EV,
            "whiteEv": params::CAMERA_WHITE_EV,
            "captureScale": params::CAPTURE_SCALE,
        },
        // Temperature and tint ↔ chromaticity (`tonality_color::cct`): Krystek's locus, its normal, the slider's
        // scale, the range, and the inverse's search.
        "whiteBalance": {
            "planckianU": cct::PLANCKIAN_U,
            "planckianV": cct::PLANCKIAN_V,
            "normalFactors": cct::NORMAL_FACTORS,
            "tintScale": cct::TINT_SCALE,
            "temperatureRange": cct::TEMPERATURE_RANGE,
            "inverseScan": cct::INVERSE_SCAN,
            "goldenIterations": cct::GOLDEN_ITERATIONS,
        },
        // The colour matrices and the models on them (`tonality_color::mat`, `jmh`, `dcp`; `common/color.wgsl`,
        // `common/jmh.wgsl`, `develop/gamut.wgsl`, `develop/tone.wgsl`), each matrix row-major.
        "colour": colour(),
        // The tone curve's constants (`tonality_color::tone`, `params`, `spline`) and the sRGB curve's.
        "tone": {
            "greyEncoded": tone::GREY_ENCODED,
            "headroomStops": tone::HEADROOM_STOPS,
            "shoulderOrder": params::SHOULDER_ORDER,
            "blacksRange": tone::BLACKS_RANGE,
            "whitesRange": tone::WHITES_RANGE,
            "lutSize": tonality_color::spline::LUT_SIZE,
            "srgb": {
                "linearLimit": tone::srgb::LINEAR_LIMIT,
                "encodedLimit": tone::srgb::ENCODED_LIMIT,
                "slope": tone::srgb::SLOPE,
                "scale": tone::srgb::SCALE,
                "offset": tone::srgb::OFFSET,
                "gamma": tone::srgb::GAMMA,
            },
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
        // How far two renderings may differ and still be the same picture, and how the difference is measured
        // (`tonality_color::parity`). `meanLimit` and `p99Limit` are `meanDeltaE2000` and `p99DeltaE2000` under
        // the names the measure's keys use; both pairs stay.
        "parity": {
            "meanDeltaE2000": f32_value(parity::MEAN_LIMIT),
            "p99DeltaE2000": f32_value(parity::P99_LIMIT),
            "meanLimit": f32_value(parity::MEAN_LIMIT),
            "p99Limit": f32_value(parity::P99_LIMIT),
            "lab": parity::LAB,
            "deltaE": parity::DELTA_E,
            "p99Index": parity::P99_INDEX,
        },
    })
}

/// The `colour` group: every matrix the pipeline turns colour with, row-major, from the constants that define them.
fn colour() -> Value {
    // CAM16's folded viewing, the mixer's centres and the ACEScg matrices are computed in f64 but the shaders
    // hold them as rounded literals (9, 6 and 10 decimals), which the phone's Swift and Metal carry as the same
    // text: the contract carries the literals, through the formatting the shader tests hold the WGSL to
    // (`jmh::shader_literals`, `mat::shader_rec2020_to_ap1`), so the contract and the shaders cannot disagree.
    let literals = jmh::shader_literals();
    let (jmh_in, jmh_out) = (&literals.m_in, &literals.m_out);
    let [fl, fl4, aw, nbb, cz, nc, tk] = literals.factors;
    let (rec2020_to_ap1, ap1_to_rec2020) = mat::shader_rec2020_to_ap1();
    json!({
        "luma2020": mat::LUMA_2020,
        "xyzToRec2020": m3(&mat::XYZ_TO_REC2020),
        "rec2020ToP3": m3(&mat::REC2020_TO_P3),
        "rec2020ToSrgb": m3(&mat::REC2020_TO_SRGB),
        "bradford": m3(&mat::BRADFORD),
        "d65": mat::D65,
        "d50": tonality_color::dcp::D50,
        "prophoto": tonality_color::dcp::PROPHOTO_PRIMARIES.iter().flatten().copied().collect::<Vec<f64>>(),
        "rec2020ToLms": m3(&mat::REC2020_TO_LMS),
        "lmsToRec2020": m3(&mat::LMS_TO_REC2020),
        "lmsToLab": m3(&mat::LMS_TO_OKLAB),
        "labToLms": m3(&mat::OKLAB_TO_LMS),
        "jmhIn": m3(jmh_in),
        "jmhOut": m3(jmh_out),
        "jmhViewing": { "fl": fl, "fl4": fl4, "aw": aw, "nbb": nbb, "cz": cz, "nc": nc, "tk": tk },
        "mixCentres": literals.mix_centres,
        "rec2020ToAp1": m3(&rec2020_to_ap1),
        "ap1ToRec2020": m3(&ap1_to_rec2020),
        "gamutThreshold": mat::GAMUT_THRESHOLD,
        "gamutLimit": mat::GAMUT_LIMIT,
        "gamutPower": mat::GAMUT_POWER,
        "gamutGrow": jmh::GAMUT_GROW,
        "gamutSteps": jmh::GAMUT_STEPS,
        "hueHoldEpsilon": tone::HUE_HOLD_EPSILON,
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

/// The contract's rounded constants are the shaders' literals, number for number: `colour.jmhIn`, `jmhOut`,
/// `jmhViewing` and `mixCentres` read from `shaders/common/jmh.wgsl`, `rec2020ToAp1` and `ap1ToRec2020` from
/// `shaders/develop/gamut.wgsl`, each parsed from its text and compared exactly.
#[test]
fn the_contracts_rounded_constants_are_the_shaders_literals() {
    let jmh_wgsl = include_str!("../../../shaders/common/jmh.wgsl");
    let gamut_wgsl = include_str!("../../../shaders/develop/gamut.wgsl");
    let numbers = |text: &str, name: &str| -> Vec<f64> {
        let at = text
            .find(&format!("const {name} = "))
            .unwrap_or_else(|| panic!("{name}"));
        let body = &text[at..at + text[at..].find(';').unwrap()];
        let body = &body[body.find('=').unwrap() + 1..];
        body.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter(|t| t.contains('.'))
            .filter_map(|t| t.parse().ok())
            .collect()
    };
    let colour = pipeline()["colour"].clone();
    let values = |key: &str| -> Vec<f64> {
        colour[key]
            .as_array()
            .unwrap_or_else(|| panic!("{key}"))
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect()
    };
    for (key, name) in [("jmhIn", "JMH_IN"), ("jmhOut", "JMH_OUT")] {
        let shader: Vec<f64> = (0..3)
            .flat_map(|i| numbers(jmh_wgsl, &format!("{name}_{i}")))
            .collect();
        assert_eq!(values(key), shader, "{key}");
    }
    for (key, name) in [
        ("fl", "JMH_FL"),
        ("fl4", "JMH_FL4"),
        ("aw", "JMH_AW"),
        ("nbb", "JMH_NBB"),
        ("cz", "JMH_CZ"),
        ("nc", "JMH_NC"),
        ("tk", "JMH_TK"),
    ] {
        assert_eq!(
            vec![colour["jmhViewing"][key].as_f64().unwrap()],
            numbers(jmh_wgsl, name),
            "jmhViewing.{key}"
        );
    }
    assert_eq!(values("mixCentres"), numbers(jmh_wgsl, "JMH_MIX_CENTRES"));
    // gamut.wgsl writes `mat3x3f` by columns; the contract is row-major.
    for (key, name) in [
        ("rec2020ToAp1", "REC2020_TO_AP1"),
        ("ap1ToRec2020", "AP1_TO_REC2020"),
    ] {
        let cols = numbers(gamut_wgsl, name);
        assert_eq!(cols.len(), 9, "{name}");
        let rows: Vec<f64> = (0..9).map(|i| cols[(i % 3) * 3 + i / 3]).collect();
        assert_eq!(values(key), rows, "{key}");
    }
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
