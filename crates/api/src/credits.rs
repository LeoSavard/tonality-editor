// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The credits: every project Tonalité relies on, as the web app's page /credits shows them, for the phone and
//! anyone else, with the notices they point to. The list is generated with the web app
//! (`web/scripts/credits.mjs`, `npm run credits`) and compiled in, so it is this build's. Every route here answers
//! without a session: it names open-source projects and nothing of anyone's.

use axum::http::header;
use axum::response::{IntoResponse, Response};

/// The list: `web/src/lib/credits/credits.json`.
pub const LIST: &str = include_str!("../../../web/src/lib/credits/credits.json");

/// The licence notices the list points to, as the image also ships them in `/usr/share/doc/tonality/`. At a release
/// CI adds the crates' own notices to THIRD_PARTY_NOTICES.md before this is compiled.
const NOTICE: &str = include_str!("../../../NOTICE");
const THIRD_PARTY_NOTICES: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");
const LICENCE: &str = include_str!("../../../LICENSE");

/// The paths of the notices, as the list's page links them.
pub const NOTICE_PATH: &str = "/api/credits/notice";
pub const THIRD_PARTY_PATH: &str = "/api/credits/third-party-notices";
pub const LICENCE_PATH: &str = "/api/credits/licence";

/// Whether `path` is one of these routes, which answer without a session (`signin::public`).
pub fn public(path: &str) -> bool {
    path == "/api/credits" || path.starts_with("/api/credits/")
}

/// `GET /api/credits` (and `/api/device/credits` for a paired phone): the list, as JSON (docs/PEER.md, S-29;
/// `contract/server/credits.json`).
pub async fn list() -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        LIST,
    )
        .into_response()
}

fn text(body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

/// `GET /api/credits/notice`: NOTICE.
pub async fn notice() -> Response {
    text(NOTICE)
}

/// `GET /api/credits/third-party-notices`: THIRD_PARTY_NOTICES.md, with the licence texts.
pub async fn third_party() -> Response {
    text(THIRD_PARTY_NOTICES)
}

/// `GET /api/credits/licence`: Tonalité's own licence, Apache-2.0.
pub async fn licence() -> Response {
    text(LICENCE)
}

#[cfg(test)]
mod tests {
    //! The list can't drift from the build: every crate the shipped programs name as a dependency, with the modules
    //! and add-ons that bring it, is in it, at a version Cargo.lock holds.
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn read_toml(path: &Path) -> toml::Table {
        std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .parse()
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn strings(v: Option<&toml::Value>) -> Vec<String> {
        v.and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The registry crates that the workspace crate in `dir` names as dependencies (normal and build) with
    /// `features` on, following its workspace crates the same way: what `cargo build` compiles for them, one level
    /// into the registry.
    fn direct_dependencies(roots: &[(&str, Vec<String>)]) -> BTreeSet<String> {
        let workspace = read_toml(&repo().join("Cargo.toml"));
        let shared = workspace["workspace"]["dependencies"].as_table().unwrap();
        let mut found = BTreeSet::new();
        // Each workspace crate reached, with the features it has been asked for so far.
        let mut asked: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
        let mut queue: Vec<(PathBuf, Vec<String>)> = roots
            .iter()
            .map(|(dir, f)| (repo().join(dir), f.clone()))
            .collect();
        while let Some((dir, features)) = queue.pop() {
            let dir = dir.canonicalize().unwrap();
            let have = asked.entry(dir.clone()).or_default();
            let before = have.len();
            have.extend(features);
            if before == have.len() && before > 0 {
                continue;
            }
            let manifest = read_toml(&dir.join("Cargo.toml"));
            let table = |name: &str| manifest.get(name).and_then(|t| t.as_table()).cloned();
            let defined = table("features").unwrap_or_default();
            // The features on, expanded: optional dependencies turned on, and features asked of dependencies.
            let mut on: BTreeSet<String> = BTreeSet::new();
            let mut optional_on: BTreeSet<String> = BTreeSet::new();
            let mut theirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut todo: Vec<String> = have.iter().cloned().collect();
            while let Some(f) = todo.pop() {
                if let Some(dep) = f.strip_prefix("dep:") {
                    optional_on.insert(dep.into());
                } else if let Some((dep, feature)) = f.split_once('/') {
                    let weak = dep.ends_with('?');
                    let dep = dep.trim_end_matches('?');
                    if !weak {
                        optional_on.insert(dep.into());
                    }
                    theirs.entry(dep.into()).or_default().push(feature.into());
                } else if on.insert(f.clone()) {
                    match defined.get(&f) {
                        Some(list) => todo.extend(strings(Some(list))),
                        // A feature that is an optional dependency's own name.
                        None => {
                            optional_on.insert(f);
                        }
                    }
                }
            }
            for section in ["dependencies", "build-dependencies"] {
                for (key, spec) in table(section).unwrap_or_default() {
                    let local = spec.as_table().cloned().unwrap_or_default();
                    if local.get("optional").and_then(|v| v.as_bool()) == Some(true)
                        && !optional_on.contains(&key)
                    {
                        continue;
                    }
                    let from_workspace =
                        local.get("workspace").and_then(|v| v.as_bool()) == Some(true);
                    let spec = if from_workspace {
                        shared[&key].as_table().cloned().unwrap_or_default()
                    } else {
                        local.clone()
                    };
                    let mut features = strings(local.get("features"));
                    features.extend(strings(spec.get("features")));
                    features.extend(theirs.get(&key).cloned().unwrap_or_default());
                    match spec.get("path").and_then(|p| p.as_str()) {
                        Some(path) => {
                            let base = if from_workspace { repo() } else { dir.clone() };
                            queue.push((base.join(path), features));
                        }
                        None => {
                            let name = spec.get("package").and_then(|p| p.as_str()).unwrap_or(&key);
                            found.insert(name.to_string());
                        }
                    }
                }
            }
        }
        found
    }

    /// The modules of `crates/tonality` (its `full`), and the add-ons (each recipe in addons/).
    fn modules_and_add_ons() -> (Vec<String>, Vec<String>) {
        let tonality = read_toml(&repo().join("crates/tonality/Cargo.toml"));
        let modules = strings(tonality["features"].get("full"));
        let mut add_ons: Vec<String> = std::fs::read_dir(repo().join("addons"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("Dockerfile").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|id| id != "template")
            .collect();
        add_ons.sort();
        (modules, add_ons)
    }

    fn list() -> serde_json::Value {
        serde_json::from_str(LIST).unwrap()
    }

    #[test]
    fn every_direct_dependency_of_the_shipped_crates_is_credited() {
        let (mut modules, add_ons) = modules_and_add_ons();
        modules.push("embed-web".into());
        let mut ml = vec!["import".to_string()];
        ml.extend(add_ons);
        let wanted = direct_dependencies(&[
            ("crates/tonality", modules),
            ("crates/color-wasm", vec![]),
            ("crates/ml", ml),
        ]);
        assert!(wanted.contains("wgpu") && wanted.contains("burn") && wanted.contains("axum"));
        let credited: BTreeSet<String> = list()["rust"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect();
        let missing: Vec<_> = wanted.difference(&credited).collect();
        assert!(
            missing.is_empty(),
            "not in web/src/lib/credits/credits.json (run `npm run credits` in web/): {missing:?}"
        );
    }

    #[test]
    fn every_credited_crate_is_at_a_version_the_lock_file_holds() {
        let lock = read_toml(&repo().join("Cargo.lock"));
        let locked: BTreeSet<(String, String)> = lock["package"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p["name"].as_str().unwrap().to_string(),
                    p["version"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        let list = list();
        let stale: Vec<String> = list["rust"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["name"].as_str().unwrap().to_string(),
                    c["version"].as_str().unwrap().to_string(),
                )
            })
            .filter(|c| !locked.contains(c))
            .map(|(n, v)| format!("{n} {v}"))
            .collect();
        assert!(
            stale.is_empty(),
            "not in Cargo.lock (run `npm run credits` in web/): {stale:?}"
        );
        assert_eq!(
            list["app"]["version"].as_str(),
            Some(env!("CARGO_PKG_VERSION")),
            "the credits name another version (run `npm run credits` in web/)"
        );
    }

    #[test]
    fn every_entry_names_its_licence_and_a_link() {
        let list = list();
        for kind in ["projects", "rust", "npm"] {
            for c in list[kind].as_array().unwrap() {
                let licence = c["licence"].as_str().unwrap_or_default();
                let url = c["url"].as_str().unwrap_or_default();
                assert!(!licence.is_empty(), "{kind}: {c}");
                assert!(url.starts_with("http"), "{kind}: {c}");
            }
        }
    }

    #[test]
    fn the_credits_answer_without_a_session() {
        assert!(public("/api/credits") && public(THIRD_PARTY_PATH) && public(NOTICE_PATH));
        assert!(public(LICENCE_PATH) && !public("/api/creditsx") && !public("/api/settings"));
    }
}
