// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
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

use anyhow::{Context, Result};
use axum::{
    extract::{Path as UrlPath, Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::{Config, Root};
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

/// Map an Immich `originalPath` to Tonalité's view of the same file, through the root that holds it.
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

/// Whether the root holding `original` is one Immich moves its files in.
fn moves_files(config: &Config, original: &Path) -> bool {
    let Ok(real) = original.canonicalize() else {
        return false;
    };
    config
        .roots
        .iter()
        .any(|r| r.moves_files && r.mount.canonicalize().is_ok_and(|m| real.starts_with(m)))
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
    /// When it was taken, as the share wrote it.
    pub taken: Option<String>,
    /// Kept as text: iOS may format it with thousands separators ("43,165,696") or units.
    pub size: Option<String>,
    /// An Immich asset id, from a pasted photo link.
    pub immich: Option<String>,
}

impl OpenQuery {
    fn is_ours(&self) -> bool {
        self.immich.is_some() || self.sha1.is_some() || self.name.is_some()
    }

    fn size_bytes(&self) -> Option<u64> {
        let digits: String = self
            .size
            .as_deref()?
            .chars()
            .take_while(|c| !c.is_alphabetic())
            .filter(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    }
}

/// A found original, and its Immich id where Immich has it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub path: PathBuf,
    pub file_name: String,
    pub immich_asset_id: Option<String>,
    pub taken: Option<String>,
}

#[derive(Debug)]
pub enum Resolved {
    Found(Candidate),
    /// Several it could be: the person chooses (`crate::intake`'s pick routes).
    Choose(Vec<Candidate>),
    NotFound,
}

pub(crate) fn from_asset(app: &App, a: &ImmichAsset) -> Option<Candidate> {
    let path = mount_path(&app.config, &a.original_path)?;
    path.is_file().then(|| Candidate {
        path,
        file_name: a.original_file_name.clone(),
        immich_asset_id: Some(a.id.clone()),
        taken: a.local_date_time.clone(),
    })
}

/// Compared case-insensitively: Immich's filename search is.
fn stem(name: &str) -> String {
    tonality_template::stem_of(name).to_ascii_lowercase()
}

async fn sha1_of(path: PathBuf) -> Option<String> {
    tokio::task::spawn_blocking(move || tonality_xmp::sha1_file(&path).ok())
        .await
        .ok()?
}

/// Whoever is asking and their Immich, where there is sign-in.
type Asking<'a> = Option<(&'a Immich, &'a Person)>;

/// The folder a root's photos are under for whoever is asking.
fn mount_for(root: &Root, who: Asking) -> PathBuf {
    match who {
        Some((_, p)) if root.per_user => {
            root.mount.join(p.storage_label.as_deref().unwrap_or(&p.id))
        }
        _ => root.mount.clone(),
    }
}

/// How many files the name walk gathers before it stops looking, and how many the picker offers.
const WALK_LIMIT: usize = 20;
const PICKER_LIMIT: usize = 50;

/// From what a link or a share gives to an original on disk, in this order: the Immich asset by id → Immich's
/// checksum search (exact bytes, internal library) → the storage template's folders for the capture date, by name
/// → Immich's filename search → every configured folder, by name. Without Immich, the folders alone.
pub(crate) async fn resolve(app: &App, who: Asking<'_>, q: &OpenQuery) -> Result<Resolved> {
    let elsewhere = |a: &ImmichAsset| {
        anyhow::anyhow!(
            "Immich has this photo at {}, which isn't inside a folder Tonalité is configured for",
            a.original_path
        )
    };
    // A pasted Immich link: the asset id gives the original's path directly (and proves access).
    if let (Some((immich, p)), Some(id)) = (who, q.immich.as_deref()) {
        let asset = immich.asset(&p.api_key, id).await?;
        return from_asset(app, &asset)
            .map(Resolved::Found)
            .ok_or_else(|| elsewhere(&asset));
    }
    if let (Some((immich, p)), Some(sha1)) = (who, q.sha1.as_deref().filter(|s| s.len() == 40)) {
        let assets = immich
            .search(&p.api_key, json!({ "checksum": sha1 }))
            .await?;
        if let Some(found) = assets.iter().find_map(|a| from_asset(app, a)) {
            return Ok(Resolved::Found(found));
        }
        if let Some(a) = assets.first() {
            return Err(elsewhere(a));
        }
    }
    // The storage template, by capture date and name: the folders the template gives for the date, matched
    // rather than joined, so a layout that isn't quite the template's is still searched.
    if let (Some(name), Some(date)) = (
        q.name.as_deref(),
        q.taken
            .as_deref()
            .and_then(tonality_template::parse_capture_date),
    ) {
        let mut found = Vec::new();
        for root in app.config.roots.iter() {
            // The root's own template, and the photos' scheme where Settings → Storage sends photos there: a photo
            // sent since is filed by it (`storage`).
            let mut schemes: Vec<(String, String)> = Vec::new();
            if !root.template.is_empty() {
                schemes.push((root.template.clone(), root.month_locale.clone()));
            }
            if let Some((_, s)) = crate::storage::photos_in(app, Some(&root.name))
                && !schemes.contains(&(s.template.clone(), s.month_locale.clone()))
                && s.template != "{{filename}}"
            {
                schemes.push((s.template, s.month_locale));
            }
            for (template, locale) in schemes {
                let mount = mount_for(root, who);
                let (name, size) = (name.to_string(), q.size_bytes());
                let list = tokio::task::spawn_blocking(move || {
                    tonality_template::find_by_date_and_name(
                        &mount, &template, &locale, date, &name, size,
                    )
                })
                .await?;
                found.extend(list);
            }
        }
        if let Some(r) = settle(app, who, q, found).await? {
            return Ok(r);
        }
    }
    if let (Some((immich, p)), Some(name)) = (who, q.name.as_deref()) {
        let want = stem(name);
        let assets = immich
            .search(&p.api_key, json!({ "originalFileName": want }))
            .await?;
        let mut list: Vec<Candidate> = assets
            .iter()
            .filter(|a| stem(&a.original_file_name) == want)
            .filter_map(|a| from_asset(app, a))
            .collect();
        list.sort_by_key(|c| !tonality_raw::formats::is_raw(&c.path));
        if let Some(sha1) = q.sha1.as_deref().filter(|s| s.len() == 40)
            && list.len() <= 10
        {
            let mut exact = Vec::new();
            for c in &list {
                if sha1_of(c.path.clone()).await.as_deref() == Some(sha1) {
                    exact.push(c.clone());
                }
            }
            if !exact.is_empty() {
                list = exact;
            }
        }
        match list.len() {
            0 => {}
            1 => return Ok(Resolved::Found(list.remove(0))),
            _ => return Ok(Resolved::Choose(list)),
        }
    }
    // The name walk: every configured folder, by the exact name — what is left when the date path missed (a
    // layout the template doesn't describe, a share without a capture date) and Immich can't say.
    if let Some(name) = q.name.as_deref() {
        let want = stem(name);
        let mut found = Vec::new();
        for root in &app.config.roots {
            let (mount, name) = (mount_for(root, who), name.to_string());
            let list = tokio::task::spawn_blocking(move || {
                tonality_template::find_by_name(&mount, &name, WALK_LIMIT)
            })
            .await?;
            found.extend(list.into_iter().filter(|c| {
                c.path
                    .file_name()
                    .and_then(|f| f.to_str())
                    .is_some_and(|f| stem(f) == want)
            }));
        }
        if let Some(r) = settle(app, who, q, found).await? {
            return Ok(r);
        }
    }
    Ok(Resolved::NotFound)
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// From files found on disk, the answer: the best-ranked — or, given a hash, the one whose bytes match whatever
/// its rank — each confirmed with Immich where there is one, which also proves the person may see it. `None`
/// when nothing survives.
async fn settle(
    app: &App,
    who: Asking<'_>,
    q: &OpenQuery,
    mut found: Vec<tonality_template::Candidate>,
) -> Result<Option<Resolved>> {
    found.sort_by_key(|c| c.rank);
    let Some(best) = found.first().map(|c| c.rank) else {
        return Ok(None);
    };
    let mut tied = Vec::new();
    if let Some(sha1) = q.sha1.as_deref().filter(|s| s.len() == 40) {
        for c in found.iter().take(10) {
            if sha1_of(c.path.clone()).await.as_deref() == Some(sha1) {
                tied.push(c.clone());
            }
        }
    }
    // Files holding the same bytes are one photo, under one key: there is nothing to choose between.
    tied.truncate(1);
    if tied.is_empty() {
        tied = found.into_iter().filter(|c| c.rank == best).collect();
    }
    let mut confirmed = Vec::new();
    for c in tied {
        let file_name = name_of(&c.path);
        let Some((immich, p)) = who else {
            confirmed.push(Candidate {
                path: c.path,
                file_name,
                immich_asset_id: None,
                taken: None,
            });
            continue;
        };
        // A folder Immich knows nothing about (the editing folder) has nothing to confirm with.
        let Some(original_path) = immich_path(&app.config, &c.path) else {
            confirmed.push(Candidate {
                path: c.path,
                file_name,
                immich_asset_id: None,
                taken: None,
            });
            continue;
        };
        let assets = immich
            .search(&p.api_key, json!({ "originalPath": original_path }))
            .await?;
        if let Some(a) = assets.iter().find(|a| a.original_path == original_path) {
            confirmed.push(Candidate {
                path: c.path,
                file_name,
                immich_asset_id: Some(a.id.clone()),
                taken: a.local_date_time.clone(),
            });
        }
    }
    Ok(match confirmed.len() {
        0 => None,
        1 => Some(Resolved::Found(confirmed.remove(0))),
        _ => Some(Resolved::Choose(confirmed)),
    })
}

/// The picker's search: Immich's filename search, or the folders' own files without it.
pub(crate) async fn search_by_name(
    app: &App,
    who: Asking<'_>,
    name: &str,
) -> Result<Vec<Candidate>> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let Some((immich, p)) = who else {
        let mut out = Vec::new();
        for root in &app.config.roots {
            let (mount, name) = (root.mount.clone(), name.to_string());
            out.extend(
                tokio::task::spawn_blocking(move || {
                    tonality_template::find_by_name(&mount, &name, PICKER_LIMIT)
                })
                .await?,
            );
        }
        out.sort_by_key(|c| c.rank);
        out.truncate(PICKER_LIMIT);
        return Ok(out
            .into_iter()
            .map(|c| Candidate {
                file_name: name_of(&c.path),
                path: c.path,
                immich_asset_id: None,
                taken: None,
            })
            .collect());
    };
    let assets = immich
        .search(&p.api_key, json!({ "originalFileName": name }))
        .await?;
    Ok(assets.iter().filter_map(|a| from_asset(app, a)).collect())
}

#[derive(Default, Serialize, Deserialize)]
struct ImmichAssetRecord {
    id: String,
}

/// A found original admitted as the core admits a folder's — by its file, under its SHA-1 — with its Immich id
/// kept in this module's own records.
pub(crate) async fn admit(app: &Arc<App>, c: Candidate) -> Result<String> {
    let key = crate::admit(app, c.path, c.file_name).await?;
    if let Some(id) = c.immich_asset_id {
        app.store
            .put("immich-assets", &key, &ImmichAssetRecord { id })
            .await?;
    }
    Ok(key)
}

/// `GET /open?immich=…` (a pasted link) or `?sha1=…&name=…&taken=…&size=…` (a share): the photo found, admitted,
/// and opened in the editor; several it could be, or none, go to the pick page. Every other `/open` is the
/// core's. A layer, so the core's route stays as it is.
pub async fn open_layer(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let q: Option<OpenQuery> = (req.uri().path() == "/open")
        .then(|| axum::extract::Query::<OpenQuery>::try_from_uri(req.uri()).ok())
        .flatten()
        .map(|q| q.0)
        .filter(OpenQuery::is_ours);
    let Some(q) = q else {
        return next.run(req).await;
    };
    let signed = signed_in(&app);
    let who = signed.as_ref().map(|(s, p)| (&s.immich, p));
    let query = q.name.clone().unwrap_or_default();
    let sha1 = q
        .sha1
        .as_deref()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let pick = |list: Vec<Candidate>| async {
        match crate::picks::new_pick(&app, query, list, sha1).await {
            Ok(token) => Redirect::to(&format!("/pick/{token}")).into_response(),
            Err(e) => crate::internal(e),
        }
    };
    match resolve(&app, who, &q).await {
        Ok(Resolved::Found(c)) if !tonality_raw::formats::is_editable(&c.path) => error_page(
            StatusCode::UNPROCESSABLE_ENTITY,
            &crate::cant_open(&c.file_name),
        ),
        Ok(Resolved::Found(c)) => match admit(&app, c).await {
            Ok(key) => Redirect::to(&format!("/edit/{key}")).into_response(),
            Err(e) => error_page(StatusCode::UNPROCESSABLE_ENTITY, &format!("{e:#}")),
        },
        Ok(Resolved::Choose(list)) => pick(list).await,
        Ok(Resolved::NotFound) => pick(Vec::new()).await,
        Err(e) => error_page(StatusCode::NOT_FOUND, &format!("{e:#}")),
    }
}

/// What `/open` answers when it can't open the photo: a page, since it is a link the person followed.
fn error_page(status: StatusCode, message: &str) -> Response {
    let escaped = message.replace('&', "&amp;").replace('<', "&lt;");
    (
        status,
        Html(format!(
            "<!doctype html><meta name=viewport content='width=device-width'><title>Tonalité</title>\
             <body style='background:#161616;color:#f4f4f4;font:15px system-ui;padding:24px'>\
             <h1 style='font-size:18px'>Tonalité couldn't open that photo</h1><p style='color:#c6c6c6'>{escaped}</p>"
        )),
    )
        .into_response()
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

/// `crate::hooks::sidecar_created`: a new sidecar beside a photo in a folder Immich moves files in (`moves_files`,
/// its internal library). Immich only moves a sidecar with its original when it knows of it, so it is asked to
/// look — at most once an hour, with the admin key. An external library's scan finds sidecars by itself.
pub(crate) fn sidecar_created(app: &Arc<App>, original: &Path) {
    let Some(s) = app.signin.as_ref() else { return };
    let Some(key) = s.admin_key.clone() else {
        return;
    };
    if immich_path(&app.config, original).is_none() || !moves_files(&app.config, original) {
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
        .map(tonality_xmp::rfc3339)
        .unwrap_or_else(tonality_xmp::utc_now);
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
                immich_prefix: Some("/data/library".into()),
                ..Root::new("library", mount)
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

    /// A new sidecar is announced to Immich only in a folder it moves files in.
    #[test]
    fn only_a_folder_immich_moves_files_in_asks_for_discovery() {
        let tmp = tempfile::tempdir().unwrap();
        let (internal, external) = (tmp.path().join("internal"), tmp.path().join("external"));
        for d in [&internal, &external] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("a.NEF"), b"raw").unwrap();
        }
        let mut moving = Root::new("internal", internal.clone());
        moving.moves_files = true;
        let config = Config {
            roots: vec![moving, Root::new("external", external.clone())],
            ..Default::default()
        };
        assert!(moves_files(&config, &internal.join("a.NEF")));
        assert!(!moves_files(&config, &external.join("a.NEF")));
    }
}
