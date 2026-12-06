// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Compiles the LibRaw sources listed in LIB_OBJECTS of third_party/libraw/Makefile.dist, plus shim/shim.cpp.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(found) = find(&p, name) {
                return Some(found);
            }
        } else if p.file_name().is_some_and(|f| f == name) {
            return Some(p);
        }
    }
    None
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest
        .join("../../third_party/libraw")
        .canonicalize()
        .expect("third_party/libraw submodule");
    let makefile = fs::read_to_string(root.join("Makefile.dist")).expect("LibRaw Makefile.dist");
    let block = makefile
        .split("LIB_OBJECTS=")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    let objects: Vec<&str> = block
        .split(|c: char| c.is_whitespace() || c == '\\')
        .filter_map(|t| t.strip_prefix("object/")?.strip_suffix(".o"))
        .collect();
    assert!(objects.len() > 50, "unexpected LibRaw object list");

    // Apple's clang has no OpenMP (and there is no libgomp to link): on macOS LibRaw is built without it, which
    // only makes Fuji, Canon CR3 and Panasonic decompression single-threaded.
    let macos = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include(&root)
        .warnings(false)
        .opt_level(3)
        .define("USE_ZLIB", None)
        .define("USE_JPEG", None);
    if !macos {
        build.flag("-fopenmp");
    }
    // libjpeg on a Mac comes from Homebrew's jpeg-turbo: under /opt/homebrew on Apple silicon, /usr/local on Intel.
    if macos {
        for prefix in ["/opt/homebrew/opt/jpeg-turbo", "/usr/local/opt/jpeg-turbo"] {
            if Path::new(prefix).exists() {
                build.include(format!("{prefix}/include"));
                println!("cargo:rustc-link-search=native={prefix}/lib");
            }
        }
    }
    for obj in &objects {
        let src = find(&root.join("src"), &format!("{obj}.cpp"))
            .unwrap_or_else(|| panic!("no source for {obj}"));
        build.file(src);
    }
    build.file(manifest.join("shim/shim.cpp"));
    let compiler = build.get_compiler();
    build.compile("raw");
    println!("cargo:rustc-link-lib=z");

    // With TONALITY_STATIC_LIBS=1, libjpeg and libgomp are linked into the program instead of being looked up at run
    // time. The released single file is built so (.github/workflows/binary.yml): built on Ubuntu, it would otherwise
    // ask for Ubuntu's libjpeg.so.8, which Fedora and Debian don't have (theirs is libjpeg.so.62). Both licences allow
    // it: libjpeg-turbo's asks for the IJG line, which NOTICE carries; libgomp's GCC Runtime Library Exception covers
    // static linking. Each library is the compiler's own static one, found as the compiler finds it.
    println!("cargo:rerun-if-env-changed=TONALITY_STATIC_LIBS");
    let static_libs = !macos && env::var("TONALITY_STATIC_LIBS").is_ok_and(|v| v == "1");
    let link = |name: &str| {
        if !static_libs {
            println!("cargo:rustc-link-lib={name}");
            return;
        }
        let out = Command::new(compiler.path())
            .arg(format!("-print-file-name=lib{name}.a"))
            .output()
            .expect("the C++ compiler, to find a static library");
        let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        assert!(
            path.is_absolute() && path.is_file(),
            "TONALITY_STATIC_LIBS=1: no lib{name}.a where the compiler looks (install the static library)"
        );
        println!(
            "cargo:rustc-link-search=native={}",
            path.parent().unwrap().display()
        );
        println!("cargo:rustc-link-lib=static={name}");
    };
    link("jpeg");
    // OpenMP parallelizes Fuji, Canon CR3 and Panasonic decompression (libgomp: GPL with the GCC Runtime Library Exception).
    if !macos {
        link("gomp");
    }
    println!("cargo:rerun-if-changed=shim/shim.cpp");
    println!("cargo:rerun-if-changed=shim/shim.h");
    println!("cargo:rerun-if-changed={}", root.join("libraw").display());
}
