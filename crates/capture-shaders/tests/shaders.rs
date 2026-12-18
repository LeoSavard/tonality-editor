// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor

use tonality_capture_shaders::{
    RECORDER, compose, files, licence, msl, notice, shaders_dir, uniform_file, uniforms,
};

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

/// The recorder's kernels compose, validate and translate to MSL, each with its function and bindings.
#[test]
fn recorder_kernels_translate() {
    for k in RECORDER {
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
    for k in RECORDER {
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

/// The phone's MSL and its table are what the WGSL gives today, when a checkout of tonalite-ios is named
/// (`TONALITY_IOS_KERNELS=…/Packages/TonaliteKit/Sources/MetalKernels/Kernels`; `tonality-capture-msl <that folder>`
/// writes them).
#[test]
fn committed_msl_is_current() {
    let Some(dir) = std::env::var_os("TONALITY_IOS_KERNELS").map(std::path::PathBuf::from) else {
        return;
    };
    for (name, text) in msl::outputs(RECORDER).unwrap() {
        let have = std::fs::read_to_string(dir.join(&name)).unwrap_or_default();
        assert_eq!(have, text, "{name} is stale: run tonality-capture-msl");
    }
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
