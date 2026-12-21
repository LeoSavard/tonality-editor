// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Against a real photo: a child seen from behind, facing a mirror, her reflection's face in the upper right.
//! Needs the weights (`dev/ml-models`) and `testdata/cache/img1024.rgb`; skipped without them.

use super::*;

/// Runs `test` on a thread with the stack the models need, or skips it.
fn with_models(test: impl FnOnce(Ml, Picture) + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            if let Some((ml, photo)) = setup() {
                test(
                    ml,
                    Picture {
                        width: 1024,
                        height: 1024,
                        rgb: &photo,
                    },
                );
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn setup() -> Option<(Ml, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let models = std::env::var_os("TONALITY_ML_MODELS")
        .map(PathBuf::from)
        .unwrap_or(root.join("target/ml-models"));
    let photo = std::fs::read(root.join("testdata/cache/img1024.rgb")).ok();
    if !models.join("yunet.bpk").is_file() || photo.is_none() {
        eprintln!(
            "skipped: no weights in {} or no test photo",
            models.display()
        );
        return None;
    }
    Some((
        // Where `tonality-ml` itself would run them, so a machine without a discrete GPU tests the CPU path.
        Ml::new(&models, Precision::Auto, Compute::Auto.resolve().0).expect("a device"),
        photo.unwrap(),
    ))
}

fn at(planes: &Planes, (x, y): (f32, f32), channel: usize) -> u8 {
    let (px, py) = (
        (x * planes.width as f32) as usize,
        (y * planes.height as f32) as usize,
    );
    planes.data[(py * planes.width as usize + px) * planes.channels as usize + channel]
}

#[test]
fn finds_the_face_in_the_mirror() {
    with_models(|mut ml, photo| {
        let faces = ml.faces(photo).unwrap();
        assert_eq!(faces.len(), 1, "{faces:?}");
        let [x, y, w, h] = faces[0].bounds;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        assert!(
            faces[0].score > 0.8 && (0.8..0.9).contains(&cx) && (0.2..0.3).contains(&cy),
            "{faces:?}"
        );
        // Eyes above the nose, the nose above the mouth.
        let l = faces[0].landmarks;
        assert!(l[0][1] < l[2][1] && l[2][1] < l[3][1], "{l:?}");
    });
}

#[test]
fn separates_the_subject_from_the_door() {
    with_models(|mut ml, photo| {
        let mask = ml.subject(photo, 512).unwrap();
        assert_eq!((mask.width, mask.height, mask.channels), (512, 512, 1));
        assert!(at(&mask, (0.35, 0.4), 0) > 240, "her back");
        assert!(at(&mask, (0.05, 0.2), 0) < 15, "the door");
    });
}

#[test]
fn tells_hair_from_clothes() {
    with_models(|mut ml, photo| {
        let parts = ml.parts(photo, 256).unwrap();
        assert_eq!(parts.channels as usize, PARTS.len());
        let best = |p| {
            (0..PARTS.len())
                .max_by_key(|&c| at(&parts, p, c))
                .map(|c| PARTS[c])
                .unwrap()
        };
        assert_eq!(best((0.35, 0.35)), "hair");
        assert_eq!(best((0.4, 0.8)), "clothes");
        assert_eq!(best((0.05, 0.2)), "background");
    });
}

#[test]
fn puts_the_reflection_at_the_mirror() {
    with_models(|mut ml, photo| {
        let depth = ml.depth(photo, 518).unwrap();
        assert_eq!((depth.width, depth.height, depth.channels), (518, 518, 1));
        // Her back is nearer than her face in the mirror, which is as far as the mirror is.
        let (back, reflection) = (at(&depth, (0.35, 0.4), 0), at(&depth, (0.85, 0.25), 0));
        assert!(
            back > reflection + 40,
            "back {back}, reflection {reflection}"
        );
        let (lo, hi) = (
            depth.data.iter().min().unwrap(),
            depth.data.iter().max().unwrap(),
        );
        assert!(
            *lo == 0 && *hi == 255,
            "stretched to the full range: {lo}…{hi}"
        );
    });
}

/// The trimap's erosion and dilation (the add-on matte-vitmatte): a square of radius r, the image's edges no
/// different from inside it.
#[test]
fn erodes_and_dilates_by_a_square() {
    let size = 9;
    let mut one = vec![false; size * size];
    one[4 * size + 4] = true;
    let grown = super::dilate(&one, size, 2);
    assert_eq!(grown.iter().filter(|g| **g).count(), 25, "a 5 × 5 square");
    assert!(grown[2 * size + 2] && grown[6 * size + 6] && !grown[size + 4] && !grown[4 * size + 7]);
    let block: Vec<bool> = (0..size * size).map(|i| i % size < 5).collect();
    let shrunk = super::erode(&block, size, 1);
    assert!(
        (0..size).all(|y| shrunk[y * size + 3] && !shrunk[y * size + 4]),
        "the edge moved in by one"
    );
    assert!(
        shrunk[0] && shrunk[(size - 1) * size],
        "the image's own edge isn't eroded"
    );
}

/// Each model's graph against what ONNX Runtime answered for the same input when the graph was exported
/// (addons/reference.py), in the precision the model runs in: within the model's limits ([`POLICIES`]). A weight
/// that was never written, an operator read differently, a precision that isn't enough: all pass the build and
/// only show here. Needs the references (`TONALITY_ML_PARITY`, a folder of `<name>.parity.json`) and the weights
/// (`TONALITY_ML_MODELS`; an add-on's in `TONALITY_ML_ADD_ONS`); skipped without the references.
#[test]
fn parity_with_onnx_runtime() {
    let Some(references) = std::env::var_os("TONALITY_ML_PARITY").map(PathBuf::from) else {
        eprintln!("skipped: TONALITY_ML_PARITY doesn't name the references");
        return;
    };
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let models = std::env::var_os("TONALITY_ML_MODELS")
                .map(PathBuf::from)
                .unwrap_or(root.join("target/ml-models"));
            // Where `tonality-ml` itself would run them: the CPU is held to the same references.
            let mut ml =
                Ml::new(&models, Precision::Auto, Compute::Auto.resolve().0).expect("a device");
            let (mut ran, mut past) = (0, Vec::new());
            for json in parity::Reference::all(&references).expect("the references") {
                let reference = parity::Reference::read(&json).expect("a reference");
                // Other graphs' references may sit in the folder: a probe's, an add-on's that isn't built in.
                if !Ml::models().contains(&reference.graph.as_str()) {
                    continue;
                }
                let limits = policy(&reference.graph).limits;
                let outputs = ml
                    .graph(&reference.graph, &reference.inputs)
                    .unwrap_or_else(|e| panic!("{}: {e:#}", reference.name));
                assert_eq!(
                    (outputs.len(), limits.len()),
                    (reference.outputs.len(), reference.outputs.len()),
                    "{}: outputs here and limits, against the outputs recorded",
                    reference.name
                );
                for (n, (ours, theirs)) in outputs.iter().zip(&reference.outputs).enumerate() {
                    let difference = parity::Difference::between(ours, &theirs.values)
                        .unwrap_or_else(|e| panic!("{} output {n}: {e:#}", reference.name));
                    eprintln!("{} output {n}: {difference}", reference.name);
                    if let Some(what) = difference.past(&limits[n]) {
                        past.push(format!("{} output {n}: {what}", reference.name));
                    }
                }
                ran += 1;
            }
            assert!(
                ran > 0,
                "no reference in {} is for a model of this build",
                references.display()
            );
            assert!(past.is_empty(), "past their limits:\n{}", past.join("\n"));
        })
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// A cache is tuned at one level for its whole life: every candidate when this build made it, CubeCL's own when
/// it holds tuning from before ([`tunes_every_candidate`]).
#[test]
fn a_cache_keeps_the_tuning_level_it_was_made_with() {
    let dir = std::env::temp_dir().join(format!("tonality-ml-level-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Not there yet, then there and empty: new both times.
    let new = dir.join("new");
    assert!(tunes_every_candidate(&new) && tunes_every_candidate(&new));
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(tunes_every_candidate(&empty));
    // With something of CubeCL's in it and no note: made before, left as it was, however often it is asked.
    let old = dir.join("old");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("default.db"), b"tuning").unwrap();
    assert!(!tunes_every_candidate(&old) && !tunes_every_candidate(&old));
    assert!(!old.join("tuning-level.txt").exists());
    // A new one stays what it is once CubeCL has written to it.
    std::fs::write(new.join("default.db"), b"tuning").unwrap();
    assert!(tunes_every_candidate(&new));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_model_has_a_policy() {
    for model in Ml::models() {
        policy(model);
    }
}

/// The inputs the check runs a model on: there for every model, the same each time, and of their shapes. A
/// prompt's points and labels apart, values from -1 to 1.
#[test]
fn every_model_has_fixed_inputs() {
    for model in Ml::models() {
        let inputs = Ml::fixed_inputs(model);
        assert!(!inputs.is_empty(), "{model}");
        for (n, input) in inputs.iter().enumerate() {
            assert_eq!(
                input.values.len(),
                input.shape.iter().product::<usize>(),
                "{model} input {n}"
            );
            assert_eq!(input.values, Ml::fixed_inputs(model)[n].values, "{model}");
            if input.shape.len() != 4 || input.shape[1] == 1 {
                continue; // a prompt
            }
            let (least, most) = input
                .values
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, m), v| (l.min(*v), m.max(*v)));
            assert!(
                (-1.0..-0.99).contains(&least) && (0.99..1.0).contains(&most),
                "{model}: {least} to {most}"
            );
        }
    }
}

/// A prompt as SAM 2.1's decoder takes it: points inside, then outside, then the box's corners, in pixels of the
/// 1024² picture, the slots left over empty; one with too many points, or none, refused.
#[test]
fn a_prompt_fills_the_decoder_s_slots() {
    let prompt = Prompt {
        points: vec![[0.5, 0.25]],
        outside: vec![[0.0, 1.0]],
        bounds: Some([0.25, 0.125, 0.75, 1.5]),
    };
    let (points, labels) = prompt.slots().unwrap();
    assert_eq!(labels, [1, 0, 2, 3, -1, -1, -1, -1]);
    assert_eq!(
        &points[..8],
        &[512.0, 256.0, 0.0, 1024.0, 256.0, 128.0, 768.0, 1024.0]
    );
    assert!(points[8..].iter().all(|p| *p == 0.0));
    let crowded = Prompt {
        points: vec![[0.5, 0.5]; 7],
        bounds: Some([0.0, 0.0, 1.0, 1.0]),
        ..Prompt::default()
    };
    assert!(crowded.slots().is_err());
    assert!(Prompt::default().slots().is_err());
    let json: Prompt =
        serde_json::from_str(r#"{"points": [[0.5, 0.5]], "box": [0, 0, 1, 1]}"#).unwrap();
    assert_eq!(json.bounds, Some([0.0, 0.0, 1.0, 1.0]));
}

/// SAM 2.1's labels, recorded as f32, read back as integers; one that isn't whole refused.
#[test]
fn integer_inputs_come_back_as_integers() {
    let labels = parity::Values {
        shape: vec![1, 1, 4],
        values: vec![1.0, 2.0, 3.0, -1.0],
    };
    assert_eq!(labels.integers().unwrap(), [1, 2, 3, -1]);
    let off = parity::Values {
        shape: vec![1],
        values: vec![0.5],
    };
    assert!(off.integers().is_err());
}

/// Two runs that ought to agree: to the bit, within the model's limits, or not.
#[test]
fn tells_two_runs_that_agree_from_two_that_dont() {
    use parity::Agreement;
    let limits = Limits::new(0.001, 0.01, 0.999);
    let kept: Vec<f32> = (0..1000).map(|i| (i as f32 / 50.0).sin()).collect();
    assert!(matches!(
        Agreement::of(&kept, &kept, &limits).unwrap(),
        Agreement::ToTheBit
    ));
    // The last digits, as another choice of kernel gives.
    let nearly: Vec<f32> = kept.iter().map(|v| v + 0.0002).collect();
    assert!(matches!(
        Agreement::of(&kept, &nearly, &limits).unwrap(),
        Agreement::Within(_)
    ));
    // Something else computed: a tenth of the values far off.
    let mut other = kept.clone();
    other.iter_mut().step_by(10).for_each(|v| *v += 0.5);
    let Agreement::Past(_, what) = Agreement::of(&kept, &other, &limits).unwrap() else {
        panic!("a tenth of the values half a unit off is past the limits");
    };
    assert!(what.contains("mean"), "{what}");
    assert!(Agreement::of(&kept, &kept[..10], &limits).is_err());
}

/// Each model, alone on the GPU, takes what its policy says it needs. What burn holds once it has run: no more
/// than a tenth above (the plan would let it run where it doesn't fit) and no less than three quarters (it would
/// be kept from GPUs it fits). And what the process takes of the GPU while it runs, by the driver's count: no
/// more than the policy and the process's overhead, on its first run too, which tunes its kernels (the test has
/// a new cache of its own). The driver also sees what is taken outside burn's pools and given back before the
/// run ends: CubeCL's device probe was that, 2 GB of it ([`keep_tuning_in`]). With the references of the parity
/// test, for their inputs; skipped without them. Alone on the GPU means alone: run it with `--test-threads=1`.
#[test]
fn needs_the_gpu_memory_its_policy_says() {
    let Some(references) = std::env::var_os("TONALITY_ML_PARITY").map(PathBuf::from) else {
        eprintln!("skipped: TONALITY_ML_PARITY doesn't name the references");
        return;
    };
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let models = std::env::var_os("TONALITY_ML_MODELS")
                .map(PathBuf::from)
                .unwrap_or(root.join("target/ml-models"));
            let cache =
                std::env::temp_dir().join(format!("tonality-ml-needs-{}", std::process::id()));
            keep_tuning_in(&cache);
            // What each model takes of the GPU: measured on the GPU, whatever `auto` would choose here.
            let mut ml = Ml::new(&models, Precision::Auto, Compute::Gpu).expect("GPU");
            let total = ml.gpu.total;
            let recorded: Vec<parity::Reference> = parity::Reference::all(&references)
                .expect("the references")
                .iter()
                .map(|json| parity::Reference::read(json).expect("a reference"))
                .collect();
            let (mut measured, mut off) = (0, Vec::new());
            for model in Ml::models() {
                let Some(reference) = recorded.iter().find(|r| r.graph == model) else {
                    continue;
                };
                const SLACK: u64 = 64 << 20;
                let (mut taken, mut held) = ([None, None], 0);
                for most in &mut taken {
                    ml.unload("");
                    *most = most_taken_while(total, || {
                        ml.graph(model, &reference.inputs)
                            .unwrap_or_else(|e| panic!("{model}: {e:#}"));
                    });
                    held = ml.held().0;
                }
                let needs = ml.needs(model);
                let mb = |bytes: Option<u64>| bytes.map_or("?".to_string(), |b| (b >> 20).to_string());
                eprintln!(
                    "{model}: holds {} MB; the process took {} MB of the GPU in its first run, {} MB in its second; its policy: {} MB of weights and {} MB to run",
                    held >> 20,
                    mb(taken[0]),
                    mb(taken[1]),
                    needs.weights >> 20,
                    needs.scratch >> 20
                );
                if held > needs.alone() / 10 * 11 + SLACK || held + SLACK < needs.alone() / 4 * 3 {
                    off.push(format!(
                        "{model} holds {} MB, its policy says {} MB",
                        held >> 20,
                        needs.alone() >> 20
                    ));
                }
                let most = needs.alone() + memory::OVERHEAD;
                for (run, took) in taken.iter().enumerate() {
                    if let Some(took) = took.filter(|t| *t > most) {
                        off.push(format!(
                            "{model}'s run {} took {} MB of the GPU, its policy and the overhead allow {} MB",
                            run + 1,
                            took >> 20,
                            most >> 20
                        ));
                    }
                }
                measured += 1;
            }
            let _ = std::fs::remove_dir_all(&cache);
            assert!(
                measured > 0,
                "no reference in {} is for a model of this build",
                references.display()
            );
            assert!(off.is_empty(), "{}", off.join("\n"));
        })
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// The most the driver counts for this process on the GPU while `run` runs, sampled every few milliseconds by a
/// thread with its own view of the GPU; `None` where the driver doesn't say.
fn most_taken_while(total: Option<u64>, run: impl FnOnce()) -> Option<u64> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let done = std::sync::Arc::new(AtomicBool::new(false));
    let watcher = {
        let done = done.clone();
        std::thread::spawn(move || {
            let gpu = memory::Gpu::new(total);
            let mut most = gpu.used();
            while !done.load(Ordering::Relaxed) {
                most = most.max(gpu.used());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            most
        })
    };
    run();
    done.store(true, Ordering::Relaxed);
    watcher.join().expect("the watcher")
}

#[test]
fn measures_a_difference() {
    let theirs: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
    let mut ours = theirs.clone();
    ours[10] += 0.5;
    let d = parity::Difference::between(&ours, &theirs).unwrap();
    assert!((d.max - 0.5).abs() < 1e-6 && (d.mean - 0.0005).abs() < 1e-6 && d.p99 == 0.0);
    assert!(
        d.correlation > 0.99 && (d.relative - 0.001).abs() < 1e-5,
        "{d:?}"
    );
    let limits = Limits::new(0.001, 0.001, 0.9999);
    let past = d.past(&limits).expect("its correlation is past the limit");
    assert!(
        past.contains("correlation") && !past.contains("mean"),
        "{past}"
    );
    assert_eq!(
        d.past(&Limits::new(0.001, 0.001, 0.0)),
        None,
        "not asked for"
    );
    // Not a number where the recorded value is one: past any limit.
    ours[10] = f32::NAN;
    let d = parity::Difference::between(&ours, &theirs).unwrap();
    assert!(d.max.is_infinite() && d.past(&Limits::new(1e9, 1e9, 0.0)).is_some());
    assert!(parity::Difference::between(&ours[..3], &theirs).is_err());
}
