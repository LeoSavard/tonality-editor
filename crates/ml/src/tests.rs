// SPDX-License-Identifier: Apache-2.0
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
            let mut ml = Ml::new(&models, Precision::Auto).expect("GPU");
            let (mut ran, mut past) = (0, Vec::new());
            for json in parity::Reference::all(&references).expect("the references") {
                let reference = parity::Reference::read(&json).expect("a reference");
                // Other graphs' references may sit in the folder: a probe's, an add-on's that isn't built in.
                if !Ml::models().contains(&reference.graph.as_str()) {
                    continue;
                }
                let limits = policy(&reference.graph).limits;
                let outputs = ml
                    .graph(&reference.graph, &reference.inputs[0])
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

#[test]
fn every_model_has_a_policy() {
    for model in Ml::models() {
        policy(model);
    }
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
