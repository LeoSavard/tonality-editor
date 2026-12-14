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
