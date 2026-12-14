// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `deploy/options.toml`, the installer's checklist (docs/INTEGRATION-PLAN-3.md), against what the build has: a
//! module cannot be added to the build without becoming a checkbox, nor a checkbox without a module.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Options {
    option: Vec<Module>,
    switch: Vec<Switch>,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
struct Module {
    id: String,
    title: String,
    about: String,
    feature: String,
    requires: Vec<String>,
    ml: bool,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Switch {
    id: String,
    title: String,
    about: String,
    build_arg: String,
    on: String,
    off: String,
    default: bool,
    alone: bool,
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn options() -> Options {
    toml::from_str(&read("deploy/options.toml")).expect("deploy/options.toml")
}

/// `crates/tonality/Cargo.toml`'s features, each with what it turns on.
fn features() -> BTreeMap<String, Vec<String>> {
    let manifest: toml::Value = toml::from_str(&read("crates/tonality/Cargo.toml")).unwrap();
    manifest["features"]
        .as_table()
        .unwrap()
        .iter()
        .map(|(k, v)| {
            let on = v
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string());
            (k.clone(), on.collect())
        })
        .collect()
}

/// The installer is a shell script and reads the file line by line, so the file keeps to a form it can: a table
/// header, or one `key = value`, a value being a string with no quote or `#` in it, a boolean, or a one-line list
/// of such strings. No trailing comments.
#[test]
fn the_options_stay_in_the_form_the_installer_reads() {
    let string = |s: &str| {
        s.len() >= 2
            && s.starts_with('"')
            && s.ends_with('"')
            && !s[1..s.len() - 1].contains(['"', '#', '\\'])
    };
    for (n, line) in read("deploy/options.toml").lines().enumerate() {
        let n = n + 1;
        if line.is_empty() || line.starts_with('#') || line == "[[option]]" || line == "[[switch]]"
        {
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .unwrap_or_else(|| panic!("line {n}: not `key = value`: {line}"));
        assert!(
            !key.is_empty() && key.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "line {n}: key {key:?}"
        );
        let list = value
            .strip_prefix('[')
            .and_then(|v| v.strip_suffix(']'))
            .map(|v| v.is_empty() || v.split(", ").all(string));
        assert!(
            string(value) || value == "true" || value == "false" || list == Some(true),
            "line {n}: a value the installer can't read: {value}"
        );
    }
}

/// Every module of the `full` feature is an option and every option a module of it; what an option `requires`
/// is exactly the modules its feature turns on; ids are unique and plain.
#[test]
fn the_options_are_the_full_builds_modules() {
    let opts = options();
    let features = features();
    let full: BTreeSet<&str> = features["full"].iter().map(String::as_str).collect();
    let offered: BTreeSet<&str> = opts.option.iter().map(|o| o.feature.as_str()).collect();
    assert_eq!(
        offered, full,
        "deploy/options.toml's features against crates/tonality/Cargo.toml's `full`"
    );

    let mut ids = BTreeSet::new();
    for id in opts
        .option
        .iter()
        .map(|o| &o.id)
        .chain(opts.switch.iter().map(|s| &s.id))
    {
        assert!(
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "id {id:?}"
        );
        assert!(ids.insert(id.as_str()), "{id} is listed twice");
    }
    for o in &opts.option {
        assert!(!o.title.is_empty() && !o.about.is_empty(), "{}", o.id);
        assert_eq!(o.id, o.feature, "a module's id is its feature's name");
        let turns_on: BTreeSet<&str> = features[&o.feature]
            .iter()
            .filter(|f| !f.contains('/'))
            .map(String::as_str)
            .collect();
        let requires: BTreeSet<&str> = o.requires.iter().map(String::as_str).collect();
        assert_eq!(requires, turns_on, "{}: requires against its feature", o.id);
    }
    // The models are the `masks` module's; whatever needs them reaches them through `requires`.
    let ml: Vec<&str> = opts
        .option
        .iter()
        .filter(|o| o.ml)
        .map(|o| o.id.as_str())
        .collect();
    assert_eq!(ml, ["masks"]);
}

/// The names the server reports are the options' ids: each one in every build, all of them in the full one.
#[test]
fn the_options_are_what_capabilities_report() {
    let opts = options();
    let ids: BTreeSet<&str> = opts.option.iter().map(|o| o.id.as_str()).collect();
    let built: BTreeSet<&str> = tonality_api::MODULES.iter().copied().collect();
    assert!(
        built.is_subset(&ids),
        "MODULES {built:?} against the options {ids:?}"
    );
    if cfg!(all(
        feature = "luts",
        feature = "proof",
        feature = "copies",
        feature = "film",
        feature = "immich",
        feature = "masks",
        feature = "depth",
        feature = "devices",
        feature = "video"
    )) {
        assert_eq!(built, ids);
    }
}

/// docs/MODULES.md's "Modules present" names the same modules (a devtools-only module, `merge`, is not the
/// server's and not offered).
#[test]
fn the_options_are_the_modules_documented() {
    let doc = read("docs/MODULES.md");
    let table = doc
        .split("## Modules present")
        .nth(1)
        .expect("docs/MODULES.md: a section \"Modules present\"");
    let mut documented = BTreeSet::new();
    for row in table.lines().filter(|l| l.starts_with("| **")) {
        let cell = row.split(" | ").nth(1).expect("a Feature column");
        if cell.contains("tonality-devtools") {
            continue;
        }
        let feature = cell.split('`').nth(1).expect("the feature in backticks");
        documented.insert(feature.to_string());
    }
    let offered: BTreeSet<String> = options().option.into_iter().map(|o| o.feature).collect();
    assert_eq!(
        offered, documented,
        "deploy/options.toml against docs/MODULES.md"
    );
}

/// A switch names an argument the Dockerfile has.
#[test]
fn the_switches_are_the_dockerfiles_arguments() {
    let dockerfile = read("Dockerfile");
    for s in options().switch {
        assert!(
            dockerfile.contains(&format!("ARG {}=", s.build_arg)),
            "{}: the Dockerfile has no ARG {}",
            s.id,
            s.build_arg
        );
        assert_ne!(s.on, s.off, "{}", s.id);
    }
}
