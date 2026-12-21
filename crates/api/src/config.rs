// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality.toml`.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub server: Server,
    /// The folders that can be browsed, and the only places a sidecar is ever written.
    #[serde(default)]
    pub roots: Vec<Root>,
    #[serde(default)]
    pub lensfun: Lensfun,
    /// The Immich library and sign-in (module `immich`). Without the module, `[immich]` is ignored.
    #[cfg(feature = "immich")]
    #[serde(default)]
    pub immich: crate::immich::ImmichConfig,
    /// Paired phones (module `devices`). Without the module, `[devices]` is ignored.
    #[cfg(feature = "devices")]
    #[serde(default)]
    pub devices: crate::devices::DevicesConfig,
    /// Footage read from folders (module `video`). Without the module, `[video]` is ignored.
    #[cfg(feature = "video")]
    #[serde(default)]
    pub video: crate::video::VideoConfig,
    /// Send footage (modules `devices` and `video`): where the photos sent from a computer go. Without the modules,
    /// `[push]` is ignored.
    #[cfg(all(feature = "devices", feature = "video"))]
    #[serde(default)]
    pub push: crate::push::PushConfig,
}

impl Config {
    /// Whether there is anything to serve: a photo folder, or (module `video`) a folder of footage. A server of
    /// footage alone has no photo folder.
    pub fn has_folders(&self) -> bool {
        #[cfg(feature = "video")]
        if !crate::video::folders(self).is_empty() {
            return true;
        }
        !self.roots.is_empty()
    }
}

/// The lensfun database, fetched for lenses whose files carry no correction (DESIGN.md §15). Not shipped in
/// the image: downloaded at run time, CC BY-SA 3.0, credited in the notices.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Lensfun {
    pub enabled: bool,
    /// A listing of the database files in the shape of GitHub's contents API.
    pub index: String,
    /// Fetch again when the worker's copy is older than this.
    pub refresh_days: u64,
}

impl Default for Lensfun {
    fn default() -> Self {
        Self {
            enabled: true,
            index: "https://api.github.com/repos/lensfun/lensfun/contents/data/db".into(),
            refresh_days: 30,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct Server {
    /// Loopback by default: there is no sign-in, so whoever reaches this address edits the photos.
    pub listen: String,
    /// Where the worker listens. `tonality serve` sets it to the loopback port its own worker took.
    pub worker_url: String,
    /// The built web app. Unset: the one compiled into the binary (`--features embed-web`), else
    /// `/usr/share/tonality/web`, where the image puts it.
    pub web_root: Option<PathBuf>,
    pub state_dir: PathBuf,
    /// The worker's cache (decoded photos, proxies, masks, finished exports): `tonality serve --cache`, which sets it
    /// here as it starts the worker, so it is not read from the configuration. A device's uploads wait under
    /// `devices/` in it (module `devices`).
    #[serde(skip, default = "image_cache")]
    pub cache_dir: PathBuf,
    /// Accept parity renders from a browser (`POST /api/debug/parity`), for checking a phone's WebGPU against the
    /// server's. Development only: the fixtures are in development builds alone.
    pub parity_uploads: bool,
    /// With sign-in (module `immich`): whether a signed-in person may open a photo by its path, `/open?path=…`.
    /// Off by default: the folders they may browse are theirs to open, and Immich says which of its photos are.
    /// Without sign-in there is one person, who may always.
    #[cfg(feature = "immich")]
    pub allow_path_open: bool,
}

/// The image's cache folder.
fn image_cache() -> PathBuf {
    "/cache".into()
}

impl Default for Server {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8080".into(),
            worker_url: "http://127.0.0.1:8081".into(),
            web_root: None,
            state_dir: "/state".into(),
            cache_dir: image_cache(),
            parity_uploads: false,
            #[cfg(feature = "immich")]
            allow_path_open: false,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Root {
    pub name: String,
    /// The folder, as this process sees it.
    pub mount: PathBuf,
    /// Where Immich keeps this folder, as an asset's `originalPath` starts (module `immich`): how an Immich asset
    /// is found on disk. `None` for a folder Immich knows nothing about.
    #[cfg(feature = "immich")]
    #[serde(default)]
    pub immich_prefix: Option<String>,
    /// The storage template photos here are filed by (modules `intake` and `immich`), as Immich writes it:
    /// `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}`. Where a shared photo is looked for by its capture
    /// date, and where an imported one is put. Empty: no template — nothing is looked for by date, and an import
    /// lands in the folder itself.
    #[cfg(feature = "intake")]
    #[serde(default)]
    pub template: String,
    /// The language the template's month names are written in (`en`, `fr`).
    #[cfg(feature = "intake")]
    #[serde(default = "english")]
    pub month_locale: String,
    /// Immich's internal library keeps one folder per person (storage label, or user id) before the template.
    #[cfg(feature = "immich")]
    #[serde(default)]
    pub per_user: bool,
    /// Immich moves the originals here (its storage template, the internal library): a new sidecar is one Immich
    /// must be asked to discover, or it would leave it behind when it moves the photo. Off for an external
    /// library, which Immich's own scan reads.
    #[cfg(feature = "immich")]
    #[serde(default)]
    pub moves_files: bool,
    /// The editing folder (module `intake`): photos uploaded from a device land here — with the module `immich`,
    /// instead of in Immich. At most one root is; the first one marked wins.
    #[cfg(feature = "intake")]
    #[serde(default)]
    pub intake: bool,
    /// How many photos the editing folder may hold; 0 for no limit. Beside Immich it is a workbench, not a shelf
    /// (a volume beside the image, which left alone grows until the host fills up); as a server's only place for
    /// uploads it holds what the person sets (`./install` asks). Only the editing folder reads this.
    #[cfg(feature = "intake")]
    #[serde(default = "four")]
    pub intake_limit: usize,
}

#[cfg(feature = "intake")]
fn english() -> String {
    "en".into()
}

#[cfg(feature = "intake")]
fn four() -> usize {
    4
}

impl Root {
    /// A folder and its name, with nothing a module adds.
    pub fn new(name: impl Into<String>, mount: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            mount: mount.into(),
            #[cfg(feature = "immich")]
            immich_prefix: None,
            #[cfg(feature = "intake")]
            template: String::new(),
            #[cfg(feature = "intake")]
            month_locale: english(),
            #[cfg(feature = "immich")]
            per_user: false,
            #[cfg(feature = "immich")]
            moves_files: false,
            #[cfg(feature = "intake")]
            intake: false,
            #[cfg(feature = "intake")]
            intake_limit: four(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// The editing folder, where there is one (module `intake`).
    #[cfg(feature = "intake")]
    pub fn intake_root(&self) -> Option<&Root> {
        self.roots.iter().find(|r| r.intake)
    }

    /// Canonical mounts of every root, for the sidecar writer's guard.
    pub fn canonical_mounts(&self) -> Vec<PathBuf> {
        self.roots
            .iter()
            .filter_map(|r| r.mount.canonicalize().ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration written for the full Tonalité still loads: what the core has no use for is ignored.
    #[test]
    /// An older Tonalité's configuration — its `[immich]` table, a root's `immich_prefix` — still loads; the
    /// keys the core has no use for are ignored.
    fn a_fuller_configuration_still_loads() {
        let c: Config = toml::from_str(
            r#"
            [server]
            listen = "0.0.0.0:8080"
            secure_cookies = true

            [immich]
            url = "http://immich:2283"

            [[roots]]
            name = "library"
            immich_prefix = "/data/library"
            mount = "/photos/library"
            template = "{{y}}/{{filename}}"
            "#,
        )
        .unwrap();
        assert_eq!(c.server.listen, "0.0.0.0:8080");
        assert_eq!(c.roots[0].mount, Path::new("/photos/library"));
    }

    /// The example the docs point to parses, and says what it seems to.
    #[test]
    fn the_example_configuration_loads() {
        let c = Config::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/tonality.toml.example"),
        )
        .unwrap();
        assert_eq!(c.server.listen, "127.0.0.1:8080");
        assert_eq!(c.roots.len(), 2);
        assert!(c.lensfun.enabled);
    }
}
