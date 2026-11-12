// SPDX-License-Identifier: Apache-2.0
//! Immich as a source of photos (module `immich`; DESIGN.md §3): a photo opened from an Immich link or a share,
//! found on disk through the root that holds Immich's library (`Root::immich_prefix`); followed when Immich moves
//! it; and an export sent back into the library, stacked with its original.
//!
//! An Immich photo is opened the way a folder's is — admitted by its file, under the worker's key, the SHA-1 of
//! the original — so the same photo has the same key and the same sidecar whichever way it was opened. The asset's
//! Immich id is kept in this module's own records (`immich-assets`), which is all the core never needs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use axum::{
    extract::{Path as UrlPath, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::Config;
use crate::export::{ExportRequest, Job};
use crate::hooks::Delivered;
use crate::immich::{Immich, ImmichAsset};
use crate::person::Person;
use crate::{App, AssetRecord};

/// Where an export goes: into the library, to this device, or both.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Destination {
    #[default]
    Immich,
    Device,
    Both,
}

impl Destination {
    fn to_device(self) -> bool {
        matches!(self, Self::Device | Self::Both)
    }
}

/// Map an Immich `originalPath` to Sidecar's view of the same file, through the root that holds it.
pub fn mount_path(config: &Config, original_path: &str) -> Option<PathBuf> {
    config.roots.iter().find_map(|r| {
        let rest = original_path
            .strip_prefix(r.immich_prefix.as_deref()?.trim_end_matches('/'))?
            .strip_prefix('/')?;
        Some(r.mount.join(rest))
    })
}

/// Map a mounted file back to the `originalPath` Immich gives it. Both sides are resolved first: a mount reached
/// through a symlink otherwise never shares a prefix with its own canonical form.
pub fn immich_path(config: &Config, mounted: &Path) -> Option<String> {
    let real = mounted.canonicalize().ok()?;
    config.roots.iter().find_map(|r| {
        let rest = real.strip_prefix(r.mount.canonicalize().ok()?).ok()?;
        Some(format!(
            "{}/{}",
            r.immich_prefix.as_deref()?.trim_end_matches('/'),
            rest.to_string_lossy()
        ))
    })
}

fn signed_in(app: &App) -> Option<(&crate::signin::SignIn, Person)> {
    Some((app.signin.as_ref()?, crate::person::current()?))
}

/// The Immich asset at a mounted file. External-library assets can only be found this way: Immich gives them
/// `sha1("path:" + originalPath)` as their checksum instead of hashing the file.
async fn asset_at(
    app: &App,
    immich: &Immich,
    p: &Person,
    path: &Path,
) -> Result<Option<ImmichAsset>> {
    let Some(original_path) = immich_path(&app.config, path) else {
        return Ok(None);
    };
    Ok(immich
        .search(&p.api_key, json!({ "originalPath": original_path }))
        .await?
        .into_iter()
        .find(|a| a.original_path == original_path))
}

/// What a share or a link gives to open a photo by.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct OpenQuery {
    pub sha1: Option<String>,
    pub name: Option<String>,
    /// An Immich asset id, from a pasted photo link.
    pub immich: Option<String>,
}

impl OpenQuery {
    fn is_ours(&self) -> bool {
        self.immich.is_some() || self.sha1.is_some() || self.name.is_some()
    }
}

/// A found original, and its Immich id.
struct Found {
    path: PathBuf,
    file_name: String,
    immich_asset_id: String,
}

fn from_asset(app: &App, a: &ImmichAsset) -> Option<Found> {
    let path = mount_path(&app.config, &a.original_path)?;
    path.is_file().then(|| Found {
        path,
        file_name: a.original_file_name.clone(),
        immich_asset_id: a.id.clone(),
    })
}

fn stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

/// From a link or a share to an original on disk: the asset by id; else by checksum (exact bytes, internal
/// library); else Immich's filename search, RAWs first and narrowed by the share's bytes when it gave them.
/// (The full build also walked the storage template's folders; that crate isn't part of this one.)
async fn resolve(app: &App, immich: &Immich, p: &Person, q: &OpenQuery) -> Result<Found> {
    let elsewhere = |a: &ImmichAsset| {
        anyhow::anyhow!(
            "Immich has this photo at {}, which isn't inside a folder Sidecar is configured for",
            a.original_path
        )
    };
    if let Some(id) = q.immich.as_deref() {
        let asset = immich.asset(&p.api_key, id).await?;
        return from_asset(app, &asset).ok_or_else(|| elsewhere(&asset));
    }
    if let Some(sha1) = q.sha1.as_deref().filter(|s| s.len() == 40) {
        let assets = immich
            .search(&p.api_key, json!({ "checksum": sha1 }))
            .await?;
        if let Some(found) = assets.iter().find_map(|a| from_asset(app, a)) {
            return Ok(found);
        }
        if let Some(a) = assets.first() {
            return Err(elsewhere(a));
        }
    }
    if let Some(name) = q.name.as_deref() {
        let want = stem(name);
        let assets = immich
            .search(&p.api_key, json!({ "originalFileName": want }))
            .await?;
        let mut list: Vec<Found> = assets
            .iter()
            .filter(|a| stem(&a.original_file_name) == want)
            .filter_map(|a| from_asset(app, a))
            .collect();
        list.sort_by_key(|f| !sidecar_raw::formats::is_raw(&f.path));
        if let Some(sha1) = q.sha1.as_deref().filter(|s| s.len() == 40) {
            let mut exact = Vec::new();
            for f in list.iter().take(10) {
                let path = f.path.clone();
                let hash = tokio::task::spawn_blocking(move || sidecar_xmp::sha1_file(&path).ok())
                    .await
                    .ok()
                    .flatten();
                if hash.as_deref() == Some(sha1) {
                    exact.push(f.path.clone());
                }
            }
            if let Some(path) = exact.first() {
                list.retain(|f| &f.path == path);
            }
        }
        // Several left: the best-ranked opens (choosing among them is the pick route's, part 8c).
        if !list.is_empty() {
            return Ok(list.remove(0));
        }
    }
    bail!("Immich has no photo like that which Sidecar can reach")
}

#[derive(Default, Serialize, Deserialize)]
struct ImmichAssetRecord {
    id: String,
}

/// `GET /open?immich=…` or `?sha1=…&name=…` (a share): the photo found through Immich, admitted, and opened in the
/// editor. Every other `/open` is the core's. A layer, so the core's route stays as it is.
pub async fn open_layer(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let q: Option<OpenQuery> = (req.uri().path() == "/open")
        .then(|| axum::extract::Query::<OpenQuery>::try_from_uri(req.uri()).ok())
        .flatten()
        .map(|q| q.0)
        .filter(OpenQuery::is_ours);
    let (Some(q), Some((s, p))) = (q, signed_in(&app)) else {
        return next.run(req).await;
    };
    let opened = async {
        let found = resolve(&app, &s.immich, &p, &q).await?;
        let key = crate::admit(&app, found.path, found.file_name).await?;
        let rec = ImmichAssetRecord {
            id: found.immich_asset_id,
        };
        app.store.put("immich-assets", &key, &rec).await?;
        anyhow::Ok(key)
    };
    match opened.await {
        Ok(key) => Redirect::to(&format!("/edit/{key}")).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, format!("{e:#}")).into_response(),
    }
}

/// `crate::hooks::relocate`: the photo moved — Immich's storage template moves originals — so where Immich has
/// it now, by its id.
pub(crate) async fn relocate(app: &App, key: &str, rec: &AssetRecord) -> Option<AssetRecord> {
    let (s, p) = signed_in(app)?;
    let id = app
        .store
        .get::<ImmichAssetRecord>("immich-assets", key)
        .await?
        .id;
    let asset = s.immich.asset(&p.api_key, &id).await.ok()?;
    let found = from_asset(app, &asset)?;
    tracing::info!(
        "{} is gone; Immich has it at {}",
        rec.path.display(),
        found.path.display()
    );
    Some(AssetRecord {
        path: found.path,
        file_name: found.file_name,
    })
}

/// `GET /api/immich/assets/{id}/thumbnail` — Immich's own thumbnail of an asset, for the signed-in person.
pub async fn thumbnail(State(app): State<Arc<App>>, UrlPath(id): UrlPath<String>) -> Response {
    let Some((s, p)) = signed_in(&app) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return StatusCode::NOT_FOUND.into_response();
    }
    match s.immich.thumbnail(&p.api_key, &id).await {
        Ok(r) => {
            let kind = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("image/jpeg")
                .to_string();
            match r.bytes().await {
                Ok(b) => (
                    [
                        (header::CONTENT_TYPE, kind),
                        (header::CACHE_CONTROL, "private, max-age=86400".into()),
                    ],
                    b,
                )
                    .into_response(),
                Err(_) => StatusCode::BAD_GATEWAY.into_response(),
            }
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// When Immich last ran sidecar discovery, and whether a run is waiting.
#[derive(Default)]
pub struct Discovery {
    pending: bool,
    last: Option<Instant>,
}

/// `crate::hooks::sidecar_created`: a new sidecar beside a photo in Immich's library. Immich only moves a sidecar
/// with its original when it knows of it, so it is asked to look — at most once an hour, with the admin key.
pub(crate) fn sidecar_created(app: &Arc<App>, original: &Path) {
    let Some(s) = app.signin.as_ref() else { return };
    let Some(key) = s.admin_key.clone() else {
        return;
    };
    if immich_path(&app.config, original).is_none() {
        return;
    }
    let delay = {
        let mut d = s.discovery.lock().unwrap();
        if d.pending {
            return;
        }
        d.pending = true;
        d.last.map_or(Duration::ZERO, |l| {
            Duration::from_secs(3600).saturating_sub(l.elapsed())
        })
    };
    let app = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        let Some(s) = app.signin.as_ref() else { return };
        match s.immich.discover_missing_sidecars(&key).await {
            Ok(()) => tracing::info!("started Immich sidecar discovery"),
            Err(e) => tracing::warn!(
                "Immich sidecar discovery failed — a new sidecar may not move with its original: {e:#}"
            ),
        }
        let mut d = s.discovery.lock().unwrap();
        d.pending = false;
        d.last = Some(Instant::now());
    });
}

/// Whether an export entry already names its Immich asset.
fn in_immich(entry: &Value) -> bool {
    entry["immichAssetId"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
}

/// `crate::hooks::deliver`: the render uploaded into the signed-in person's library and stacked with its original
/// (the JPEG on top), unless it is going only to this device or is already there under this version.
pub(crate) async fn deliver(
    app: &Arc<App>,
    job: &Job,
    rec: &AssetRecord,
    req: &ExportRequest,
    file_name: &str,
    recorded: Option<&Value>,
) -> Result<Delivered> {
    let to_device = req.destination.to_device();
    let Some((s, p)) = signed_in(app).filter(|_| req.destination != Destination::Device) else {
        return Ok(Delivered {
            immich_asset_id: None,
            to_device: true,
        });
    };
    if let Some(id) = recorded
        .filter(|e| in_immich(e))
        .and_then(|e| e["immichAssetId"].as_str())
    {
        return Ok(Delivered {
            immich_asset_id: Some(id.to_string()),
            to_device,
        });
    }
    job.push("progress", json!({ "stage": "upload", "overall": 0.88 }));
    let file = app
        .http
        .get(app.worker(&format!("/v1/outbox/{}/{}", job.id, file_name)))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    let meta: Value = app
        .http
        .get(app.worker(&format!("/v1/assets/{}/meta", req.asset_key)))
        .send()
        .await?
        .json()
        .await?;
    let captured = meta["info"]["capturedUnix"]
        .as_i64()
        .filter(|&t| t > 0)
        .map(sidecar_xmp::rfc3339)
        .unwrap_or_else(sidecar_xmp::utc_now);
    let id = s
        .immich
        .upload(&p.api_key, file_name, file.to_vec(), &captured)
        .await
        .context("uploading to Immich")?;
    job.push("progress", json!({ "stage": "stack", "overall": 0.95 }));
    let raw = match app
        .store
        .get::<ImmichAssetRecord>("immich-assets", &req.asset_key)
        .await
    {
        Some(r) => Some(r.id),
        None => asset_at(app, &s.immich, &p, &rec.path).await?.map(|a| a.id),
    };
    if let Some(raw) = raw {
        s.immich
            .stack_export(&p.api_key, &raw, &id, req.format == "jpeg")
            .await?;
    }
    Ok(Delivered {
        immich_asset_id: Some(id),
        to_device,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Root;

    fn config(mount: &Path) -> Config {
        Config {
            roots: vec![Root {
                name: "library".into(),
                mount: mount.to_path_buf(),
                immich_prefix: Some("/data/library".into()),
            }],
            ..Default::default()
        }
    }

    /// An asset's `originalPath` maps to the file under the root that holds Immich's library, and back.
    #[test]
    fn an_immich_path_maps_to_the_mounted_file_and_back() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("alice/2026")).unwrap();
        std::fs::write(tmp.path().join("alice/2026/a.NEF"), b"raw").unwrap();
        let c = config(tmp.path());
        let mounted = mount_path(&c, "/data/library/alice/2026/a.NEF").unwrap();
        assert_eq!(mounted, tmp.path().join("alice/2026/a.NEF"));
        assert_eq!(
            immich_path(&c, &mounted).as_deref(),
            Some("/data/library/alice/2026/a.NEF")
        );
        assert!(mount_path(&c, "/elsewhere/a.NEF").is_none());
        assert!(mount_path(&c, "/data/libraryX/a.NEF").is_none());
    }

    #[test]
    fn a_share_or_a_link_is_the_modules_and_a_path_the_cores() {
        let q = |uri: &str| {
            axum::extract::Query::<OpenQuery>::try_from_uri(&uri.parse().unwrap())
                .unwrap()
                .0
        };
        assert!(q("/open?immich=00000000-0000-4000-8000-000000000001").is_ours());
        assert!(!q("/open?path=%2Fphotos%2Fa.NEF").is_ours());
    }
}
