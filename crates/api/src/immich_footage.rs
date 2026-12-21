// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Footage in Immich (modules `devices`, `immich` and `video`; docs/DEVICES.md, "Footage in Immich"), where it is
//! turned on (`[devices] videos_in_immich`, or Settings → Devices): a video a phone brought in from its Photos or
//! Files, and the films developed here from its takes, go into the person's own Immich library, filed by Immich as
//! everything uploaded to it is, rather than into the videos folder. A take's mosaic and its sidecars stay in the take's
//! folder; each film sent is recorded by its key, with the take it was developed from, so the server still finds the
//! take's motion for it and reads the film where Immich keeps it, to grade, cut and render, for that person only.
//! Nothing of Tonalité's is written inside Immich's library: the film goes through Immich's API, under the person's
//! own key.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tonality_video::media::{self, Clip};

use crate::App;
use crate::immich::Immich;
use crate::person::{self, Person};

/// The setting as made in Settings → Devices (kind and id), over `[devices] videos_in_immich`.
const SETTING: (&str, &str) = ("device-settings", "immich");

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Setting {
    on: bool,
}

/// Films sent to a person's Immich, by their key (`Held`).
pub const FILMS: &str = "immich-films";
/// The films of each take that are in Immich, by the take (`take_id`).
const TAKES: &str = "immich-takes";

/// A film this server sent to a person's Immich.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// Its asset in Immich.
    pub asset: String,
    /// Whose Immich it is in: only they reach it here.
    pub person: String,
    /// Its name in Immich.
    pub name: String,
    /// The take it was developed from, its path in the videos folder, and the film's name there (`developed.mp4`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// A take's films in Immich.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TakeFilms {
    pub films: Vec<TakeFilm>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TakeFilm {
    /// Its name as the take would have it (`developed.mp4`).
    pub file: String,
    pub key: String,
    pub asset: String,
    pub person: String,
    /// Its size when sent, so a phone knows not to send it again.
    #[serde(default)]
    pub size: u64,
}

fn take_id(take: &str) -> String {
    hex::encode(&Sha256::digest(take.as_bytes())[..16])
}

/// Whether footage goes to Immich, and whether that was set here rather than in the configuration. Never without
/// Immich sign-in.
pub async fn setting(app: &App) -> (bool, bool) {
    let set = app.store.get::<Setting>(SETTING.0, SETTING.1).await;
    let on = set.map_or(app.config.devices.videos_in_immich, |s| s.on);
    (on && app.signin.is_some(), set.is_some())
}

/// Immich and whoever is asking, when their footage goes there.
pub async fn target(app: &App) -> Option<(Immich, Person)> {
    if !setting(app).await.0 {
        return None;
    }
    let p = person::current()?;
    Some((app.signin.as_ref()?.immich.clone(), p))
}

/// The folders a film Immich keeps may be in, as this server sees them: every root Immich reads.
pub fn held_folders(config: &crate::config::Config) -> Vec<PathBuf> {
    config
        .roots
        .iter()
        .filter(|r| r.immich_prefix.is_some())
        .map(|r| r.mount.clone())
        .collect()
}

/// The name a take's film is given in Immich: the take's own folders' names, not `developed.mp4` for every take.
pub fn name_for_take(take: &str, file: &str) -> String {
    let parts: Vec<&str> = take.rsplit('/').take(2).collect();
    let stem: Vec<&str> = parts.into_iter().rev().collect();
    let (base, ext) = file.rsplit_once('.').unwrap_or((file, "mp4"));
    let size = base.strip_prefix("developed").unwrap_or("");
    format!("{}{size}.{ext}", stem.join("-"))
}

/// Send the film at `path` to `p`'s Immich as `name`, recorded by its key (with the take it came from, and its name
/// there). Answers the key, the asset, and whether Immich had it already.
pub async fn send(
    app: &App,
    immich: &Immich,
    p: &Person,
    path: &Path,
    name: &str,
    captured: &str,
    take: Option<(&str, &str)>,
) -> Result<(String, String, bool)> {
    let at = path.to_path_buf();
    let key = tokio::task::spawn_blocking(move || media::key(&at)).await??;
    let size = std::fs::metadata(path)?.len();
    let (asset, duplicate) = immich.upload_file(&p.api_key, path, name, captured).await?;
    let held = Held {
        asset: asset.clone(),
        person: p.id.clone(),
        name: name.to_string(),
        take: take.map(|t| t.0.to_string()),
        file: take.map(|t| t.1.to_string()),
    };
    app.store
        .put(FILMS, &key, &held)
        .await
        .context("recording the film sent to Immich")?;
    if let Some((take, file)) = take {
        let film = TakeFilm {
            file: file.to_string(),
            key: key.clone(),
            asset: asset.clone(),
            person: p.id.clone(),
            size,
        };
        app.store
            .update(TAKES, &take_id(take), |t: Option<TakeFilms>| {
                let mut t = t.unwrap_or_default();
                t.films
                    .retain(|f| !(f.file == film.file && f.person == film.person));
                t.films.push(film);
                t
            })
            .await
            .context("recording the take's film")?;
    }
    Ok((key, asset, duplicate))
}

/// The films of take `take` (its path in the videos folder) in whoever is asking's Immich.
pub async fn take_films(app: &App, take: &str) -> Vec<TakeFilm> {
    let me = person::id();
    app.store
        .get::<TakeFilms>(TAKES, &take_id(take))
        .await
        .unwrap_or_default()
        .films
        .into_iter()
        .filter(|f| f.person == me)
        .collect()
}

/// The film `key` as sent, if it is whoever is asking's.
pub async fn held(app: &App, key: &str) -> Option<Held> {
    if !media::is_key(key) {
        return None;
    }
    app.store
        .get::<Held>(FILMS, key)
        .await
        .filter(|h| h.person == person::id())
}

/// The folder of the take film `key` was developed from, where its motion is: steadying reads it there.
pub async fn take_dir(app: &App, key: &str) -> Option<PathBuf> {
    let take = held(app, key).await?.take?;
    let dir = app.config.devices.videos.as_ref()?.join(take);
    dir.is_dir().then_some(dir)
}

/// The clip of film `key`, kept in whoever is asking's Immich, read where Immich has it now (`known`, the library's
/// clip, where its file is still there). `None` for a film that isn't theirs, or that Immich hasn't filed yet in a
/// folder this server sees.
pub async fn clip(app: &Arc<App>, key: &str, known: Option<Clip>) -> Option<Clip> {
    let held = held(app, key).await?;
    if let Some(c) = known.filter(|c| app.video.source_path(c).is_file()) {
        return Some(c);
    }
    let p = person::current()?;
    let asset = app
        .signin
        .as_ref()?
        .immich
        .asset(&p.api_key, &held.asset)
        .await
        .map_err(|e| tracing::warn!("footage in Immich: asset {}: {e:#}", held.asset))
        .ok()?;
    let path = crate::immich_source::mount_path(&app.config, &asset.original_path)?;
    crate::video::clips_of(app, vec![path])
        .await
        .into_iter()
        .map(|(_, c)| c)
        .find(|c| c.key == key)
}

/// Where the file `key` sent to whoever is asking's Immich is now, as this server sees it (a picture, which isn't a
/// clip), if it sees it.
#[cfg(feature = "video-editor")]
pub async fn path_of(app: &App, key: &str) -> Option<PathBuf> {
    let held = held(app, key).await?;
    let p = person::current()?;
    let asset = app
        .signin
        .as_ref()?
        .immich
        .asset(&p.api_key, &held.asset)
        .await
        .ok()?;
    let path = crate::immich_source::mount_path(&app.config, &asset.original_path)?;
    path.is_file().then_some(path)
}

/// `clip`, waited for while Immich files the film (it moves a new asset into its library once it has read it): up
/// to `wait`.
pub async fn settle(app: &Arc<App>, key: &str, wait: std::time::Duration) -> Option<Clip> {
    let start = std::time::Instant::now();
    loop {
        if let Some(c) = clip(app, key, app.video.get(key)).await {
            return Some(c);
        }
        if start.elapsed() >= wait {
            return None;
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

/// `GET /api/devices/footage/immich` — whether footage goes to Immich (`on`), whether that was set here (`setHere`),
/// the configuration's (`config`), whether there is an Immich to send it to (`available`), and whether whoever is
/// asking may change it (`mayChange`).
pub async fn get_setting(State(app): State<Arc<App>>) -> Response {
    let (on, set_here) = setting(&app).await;
    Json(json!({
        "on": on, "setHere": set_here, "config": app.config.devices.videos_in_immich,
        "available": app.signin.is_some(), "mayChange": person::administers(&app),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct SettingBody {
    on: Option<bool>,
}

/// `PUT /api/devices/footage/immich { on }`: footage into Immich or not, over the configuration; `null` goes back to
/// the configuration's. The administrator's alone. Answered as `GET`.
pub async fn put_setting(State(app): State<Arc<App>>, Json(body): Json<SettingBody>) -> Response {
    if !person::administers(&app) {
        return (
            StatusCode::FORBIDDEN,
            "Only this server's administrator chooses where phone footage goes.",
        )
            .into_response();
    }
    let done = match body.on {
        Some(on) => app.store.put(SETTING.0, SETTING.1, &Setting { on }).await,
        None => {
            app.store.delete(SETTING.0, SETTING.1).await;
            Ok(())
        }
    };
    if let Err(e) = done {
        return crate::internal(e);
    }
    get_setting(State(app)).await
}

#[derive(Deserialize)]
pub struct CheckBody {
    /// Whole files' SHA-1s, in hex, as Immich keys what it holds.
    sha1: Vec<String>,
}

/// `POST /api/device/footage/immich/check { sha1: [...] }` — which of these files the device's person's Immich holds
/// already (uploaded to it: a file Immich reads from a folder of its own is keyed by its path, so isn't found), each
/// `{ sha1, asset }`, `asset` null where it doesn't: a video brought in from Photos that Immich's own app backed up
/// needn't be sent. `404` where footage doesn't go to Immich.
pub async fn check(State(app): State<Arc<App>>, Json(body): Json<CheckBody>) -> Response {
    let Some((immich, p)) = target(&app).await else {
        return (
            StatusCode::NOT_FOUND,
            "This server doesn't send footage to Immich (Settings → Devices).",
        )
            .into_response();
    };
    let sha1: Vec<String> = body.sha1.iter().map(|s| s.to_ascii_lowercase()).collect();
    if sha1.len() > 1000
        || !sha1
            .iter()
            .all(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return (
            StatusCode::BAD_REQUEST,
            "Up to 1000 SHA-1s, each 40 hex digits.",
        )
            .into_response();
    }
    match immich.held(&p.api_key, &sha1).await {
        Ok(held) => {
            let results: Vec<_> = sha1
                .iter()
                .zip(held)
                .map(|(s, a)| json!({ "sha1": s, "asset": a }))
                .collect();
            Json(json!({ "results": results })).into_response()
        }
        Err(e) => (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_takes_film_is_named_by_its_folders() {
        assert_eq!(
            name_for_take("2026/12.December/2026-12-11/run-1/take-01", "developed.mp4"),
            "run-1-take-01.mp4"
        );
        assert_eq!(
            name_for_take("2026/2026-12-11/run-1/take-02", "developed-half.mov"),
            "run-1-take-02-half.mov"
        );
        assert_eq!(name_for_take("take", "developed.mp4"), "take.mp4");
    }
}
