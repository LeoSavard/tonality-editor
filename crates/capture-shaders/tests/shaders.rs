// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor

use tonality_capture_shaders::{
    DEVELOP, RECORDER, committed_paths, compose, files, kernels, licence, msl, notice, outputs,
    shaders_dir, swift, uniform_file, uniforms,
};
use tonality_uniform::Uniform;

/// `shaders/uniforms/` holds the uniform structs as WGSL, generated from them, and naga lays each out as Rust
/// does. `TONALITY_WRITE_UNIFORMS=1` rewrites the files instead.
#[test]
fn uniforms_match_their_structs() {
    let write = std::env::var_os("TONALITY_WRITE_UNIFORMS").is_some();
    for r in uniforms() {
        let path = shaders_dir().join(r.path());
        let want = uniform_file(&r);
        if std::fs::read_to_string(&path).unwrap_or_default() != want {
            assert!(
                write,
                "shaders/{} is stale: run TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders",
                r.path()
            );
            std::fs::write(&path, &want).unwrap();
        }
        let module = naga::front::wgsl::parse_str(&(r.declaration)()).unwrap();
        let (_, ty) = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(r.name))
            .unwrap();
        let naga::TypeInner::Struct { members, span } = &ty.inner else {
            panic!()
        };
        assert_eq!(*span as usize, r.size, "{}: size", r.name);
        for (m, f) in members.iter().zip((r.fields)()) {
            assert_eq!(m.name.as_deref(), Some(f.name.as_str()));
            assert_eq!(m.offset as usize, f.offset, "{}.{}: offset", r.name, f.name);
        }
    }
}

/// Every file of this project's shaders says its licence and who wrote it.
#[test]
fn every_shader_has_its_header() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().is_some_and(|x| x == "wgsl") {
                out.push(p)
            }
        }
    }
    let mut files = Vec::new();
    walk(&shaders_dir(), &mut files);
    // `ingest/` is Tonalité's own ingest as the phone's kernels were built from it, each file with its own header
    // (vkdt's, for RCD's).
    files.retain(|f| !f.starts_with(shaders_dir().join("ingest")));
    assert!(!files.is_empty());
    for f in files {
        let s = std::fs::read_to_string(&f).unwrap();
        let mut lines = s.lines();
        assert_eq!(
            lines.next(),
            Some("// SPDX-License-Identifier: Apache-2.0"),
            "{}",
            f.display()
        );
        assert_eq!(
            lines.next(),
            Some(
                "// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor"
            ),
            "{}",
            f.display()
        );
    }
}

/// The recorder's kernels and the develop compose, validate and translate to MSL, each with its function and
/// bindings.
#[test]
fn recorder_kernels_translate() {
    for k in &kernels() {
        assert!(compose(k.entry).is_ok(), "{}", k.entry);
        let t = msl::translate(k).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(
            t.source.contains(&format!("kernel void {}(", t.function)),
            "{}",
            k.name
        );
        assert!(!t.bindings.is_empty());
    }
}

/// A translation keeps what it was translated from: every source's licence in its SPDX line, every source's
/// notice (copyright, who wrote it, where it was ported from) in its opening comment. Most of the ingest is
/// vkdt's BSD-2-Clause code.
#[test]
fn translated_msl_keeps_the_notices() {
    for k in &kernels() {
        let t = msl::translate(k).unwrap();
        let spdx = t.source.lines().next().unwrap();
        let ids = spdx
            .strip_prefix("// SPDX-License-Identifier: ")
            .unwrap_or_else(|| panic!("{}: no SPDX line first", k.name));
        let head: String = t
            .source
            .lines()
            .take_while(|l| l.starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for f in files(k.entry).unwrap() {
            for id in licence(&f).unwrap().split(" AND ") {
                assert!(
                    ids.split(" AND ").any(|i| i == id),
                    "{}: {id} ({f}) missing",
                    k.name
                );
            }
            for line in notice(&f).unwrap() {
                assert!(
                    head.contains(&line),
                    "{}: {f}'s notice line {line:?} missing",
                    k.name
                );
            }
        }
    }
}

/// The phone's MSL, its table and its Swift structs are what the WGSL gives today, when a checkout of tonalite-ios
/// is named (`TONALITY_IOS_KERNELS=…/Packages/TonaliteKit/Sources/MetalKernels/Kernels`; `tonality-capture-msl <that
/// folder>` writes them). `DevelopUniforms.swift` is looked for there, then where the phone's `dev/sync-kernels`
/// moves it, `Sources/DevelopUniforms/` (`committed_paths`). A folder from before the develop was generated (no
/// `develop.metal`) is held to the recorder's kernels alone, and its table to theirs, until the phone syncs; it
/// says so.
#[test]
fn committed_msl_is_current() {
    let Some(dir) = std::env::var_os("TONALITY_IOS_KERNELS").map(std::path::PathBuf::from) else {
        return;
    };
    let with_develop = dir.join(format!("{}.metal", DEVELOP.name)).exists();
    let files = if with_develop {
        outputs().unwrap()
    } else {
        eprintln!(
            "{}: no {}.metal yet; the recorder's kernels alone are checked",
            dir.display(),
            DEVELOP.name
        );
        msl::outputs(RECORDER).unwrap()
    };
    for (name, text) in files {
        let paths = committed_paths(&dir, &name);
        let have = paths
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_else(|| {
                let tried: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
                panic!(
                    "{name} is missing: looked at {}; run tonality-capture-msl",
                    tried.join(" and ")
                )
            });
        assert_eq!(have, text, "{name} is stale: run tonality-capture-msl");
    }
}

/// A `.swift` output may sit in the phone's `Sources/DevelopUniforms/` target rather than beside the kernels; the
/// kernels and their table only ever beside the kernels.
#[test]
fn a_swift_output_is_also_looked_for_in_the_phones_uniforms_target() {
    let kernels = std::path::Path::new("Packages/TonaliteKit/Sources/MetalKernels/Kernels");
    assert_eq!(
        committed_paths(kernels, "DevelopUniforms.swift"),
        [
            kernels.join("DevelopUniforms.swift"),
            kernels.join("../../DevelopUniforms/DevelopUniforms.swift"),
        ]
    );
    assert_eq!(
        committed_paths(kernels, "develop.metal"),
        [kernels.join("develop.metal")]
    );
    assert_eq!(
        committed_paths(kernels, "kernels.json"),
        [kernels.join("kernels.json")]
    );
}

/// The develop kernel: the fragment pass's bindings to the number, in three groups, each given the slot the
/// phone binds it at; its output a storage texture; the tables' dimensions named; its uniform structs, the mask
/// layer's inside the masks', all in the table.
#[test]
fn the_develop_is_a_kernel_with_the_fragment_passs_bindings() {
    let t = msl::translate(&DEVELOP).unwrap_or_else(|e| panic!("{e:#}"));
    assert_eq!(t.function, "develop");
    assert_eq!(t.workgroup_size, [16, 16, 1]);
    assert!(t.threadgroup_memory.is_empty());
    let at = |group: u64, binding: u64| {
        t.bindings
            .iter()
            .find(|b| b["group"].as_u64().unwrap_or(0) == group && b["binding"] == binding)
            .unwrap_or_else(|| panic!("no binding {group}/{binding}"))
    };
    assert_eq!(t.bindings.len(), 8 + 11 + 1);
    assert_eq!(at(0, 0)["type"], "DevelopParams");
    assert_eq!(at(0, 0)["slot"], 0);
    assert_eq!(at(1, 0)["type"], "MaskParams");
    assert_eq!(at(1, 0)["slot"], 1);
    assert_eq!(at(0, 1)["kind"], "texture");
    assert_eq!(at(0, 1)["slot"], 0);
    assert!(at(0, 1).get("dimension").is_none(), "a plain 2D texture");
    assert_eq!(at(0, 2)["dimension"], "1d");
    assert_eq!(at(0, 3)["dimension"], "3d");
    assert_eq!(at(0, 4)["dimension"], "2d_array");
    assert_eq!(at(1, 1)["kind"], "sampler");
    assert_eq!(at(1, 1)["slot"], 0);
    assert_eq!(at(1, 10)["name"], "layer_curves_tex");
    assert_eq!(at(1, 10)["slot"], 15);
    let out = at(2, 0);
    assert_eq!(out["kind"], "storage_texture");
    assert_eq!(out["format"], "Rgba16Float");
    assert_eq!(out["writes"], true);
    assert_eq!(out["slot"], 16);
    let names: Vec<&str> = t.uniforms.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["DevelopParams", "MaskLayer", "MaskParams"]);
    let masks = &t.uniforms[2].1;
    let layers = masks["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "layers")
        .unwrap();
    assert_eq!(layers["struct"], "MaskLayer");
    assert_eq!(layers["count"], 8);
    assert!(t.source.contains("kernel void develop("));
    // The table and the Swift mirror are written beside the recorder's kernels.
    let files = outputs().unwrap();
    let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"develop.metal"));
    assert!(names.contains(&"DevelopUniforms.swift"));
    let table: serde_json::Value =
        serde_json::from_str(&files.iter().find(|(n, _)| n == "kernels.json").unwrap().1).unwrap();
    assert_eq!(table["kernels"]["develop"]["entry"], DEVELOP.entry);
    assert_eq!(
        table["uniforms"]["MaskLayer"]["size"],
        std::mem::size_of::<tonality_color::params::MaskLayer>()
    );
}

/// The develop's Swift mirror says what the Rust structs are: each struct's size, and each field at the offset
/// `#[derive(Uniform)]` reads from the struct, padding left out of the properties.
#[test]
fn the_develops_swift_mirror_is_the_rust_structs() {
    use tonality_color::params::{DevelopParams, MaskLayer, MaskParams};
    let swift = swift::uniforms(&DEVELOP).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(swift.starts_with(
        "// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub"
    ));
    fn check<T: Uniform>(swift: &str) {
        let decl = format!("public struct {}: Sendable {{", T::NAME);
        let body = &swift[swift
            .find(&decl)
            .unwrap_or_else(|| panic!("{} missing", T::NAME))..];
        let body = &body[..body
            .find(
                "
}
",
            )
            .unwrap()];
        assert!(
            body.contains(&format!("public static let byteSize = {}", T::SIZE)),
            "{}: byteSize {}",
            T::NAME,
            T::SIZE
        );
        for f in T::fields() {
            assert!(
                body.contains(&format!("(\"{}\", {}, ", f.name, f.offset)),
                "{}.{} at {} missing from the layout",
                T::NAME,
                f.name,
                f.offset
            );
            let property = !f.name.starts_with('_');
            let camel = f
                .name
                .split('_')
                .enumerate()
                .fold(String::new(), |mut s, (i, w)| {
                    if i == 0 {
                        s.push_str(w)
                    } else {
                        let mut c = w.chars();
                        s.extend(c.next().unwrap().to_uppercase());
                        s.push_str(c.as_str());
                    }
                    s
                });
            assert_eq!(
                body.contains(&format!("public var {camel}: ")),
                property,
                "{}.{}",
                T::NAME,
                f.name
            );
        }
    }
    check::<DevelopParams>(&swift);
    check::<MaskParams>(&swift);
    check::<MaskLayer>(&swift);
    assert!(
        swift.contains("public var camToWork: [SIMD3<Float>] = Array(repeating: .zero, count: 3)")
    );
    assert!(
        swift.contains("public var layers: [MaskLayer] = Array(repeating: MaskLayer(), count: 8)")
    );
    assert!(
        swift
            .contains("buffer.storeBytes(of: wbMul.z, toByteOffset: base + 0 + 8, as: Float.self)")
    );
}

/// No kernel stores into one component of a vector by an index computed as it runs (`v[k] = …` on a `vec2f`). Valid
/// WGSL, but a desktop Vulkan driver compiled it to a store to the other component in `ingest/rcd_tile.wgsl`'s
/// kernels: red and blue swapped at every green pixel of the tiled full size, while Metal and lavapipe were right
/// (48f900a; docs/REGRESSIONS.md). An `array<f32, N>` holds the same values and every driver gets it right. Checked
/// on every file that composes, since only that driver shows the swap.
#[test]
fn no_store_into_a_vector_by_a_computed_index() {
    use naga::{Block, Expression, Statement, TypeInner};
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out)
            } else if p.extension().is_some_and(|x| x == "wgsl") {
                out.push(p)
            }
        }
    }
    fn stores(
        module: &naga::Module,
        f: &naga::Function,
        block: &Block,
        name: &str,
        found: &mut Vec<String>,
    ) {
        for s in block.iter() {
            match s {
                Statement::Store { pointer, .. } => {
                    if let Expression::Access { base, .. } = f.expressions[*pointer] {
                        let ty = match f.expressions[base] {
                            Expression::LocalVariable(v) => Some(f.local_variables[v].ty),
                            Expression::GlobalVariable(v) => Some(module.global_variables[v].ty),
                            _ => None,
                        };
                        if let Some(ty) = ty
                            && matches!(module.types[ty].inner, TypeInner::Vector { .. })
                        {
                            found.push(format!(
                                "{name}: a vector stored into by a computed index in {}",
                                f.name.as_deref().unwrap_or("?")
                            ));
                        }
                    }
                }
                Statement::Block(b) => stores(module, f, b, name, found),
                Statement::If { accept, reject, .. } => {
                    stores(module, f, accept, name, found);
                    stores(module, f, reject, name, found);
                }
                Statement::Loop {
                    body, continuing, ..
                } => {
                    stores(module, f, body, name, found);
                    stores(module, f, continuing, name, found);
                }
                Statement::Switch { cases, .. } => {
                    for c in cases {
                        stores(module, f, &c.body, name, found);
                    }
                }
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    walk(&shaders_dir(), &mut files);
    let (mut checked, mut found) = (0, Vec::new());
    for path in files {
        let name = path
            .strip_prefix(shaders_dir())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(source) = compose(&name) else { continue };
        let Ok(module) = naga::front::wgsl::parse_str(&source) else {
            continue;
        };
        checked += 1;
        for (_, f) in module.functions.iter() {
            stores(&module, f, &f.body, &name, &mut found);
        }
        for e in &module.entry_points {
            stores(&module, &e.function, &e.function.body, &name, &mut found);
        }
    }
    assert!(
        checked > 20,
        "only {checked} files composed and parsed: the check reads too little"
    );
    assert!(found.is_empty(), "{}", found.join("\n"));
}
