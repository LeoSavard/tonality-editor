// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Immich's own copies of a file (module `immich`): the thumbnail and preview it makes of every photo and video,
//! and the encoded video it makes of a film (a 720p transcode, by its usual settings). Where Immich has one,
//! Tonalité shows it rather than making its own: a photo or a clip not edited yet is shown by Immich's thumbnail,
//! and a clip plays from Immich's encode (docs/VIDEO.md, "Immich's copies"). What is edited is always Tonalité's.
//!
//! A file is found in Immich by the path Immich gives it: through the root that holds it, where its
//! `immich_prefix` is set; else, for a folder of footage Immich scans under a path of its own, by the file's name
//! and its path inside the folder, after which the folder's prefix is known and the next is found by its path. It
//! is asked as the person asking, with their own key, so what they may not see in Immich isn't shown either.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
#[cfg(feature = "video")]
use axum::http::HeaderMap;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::App;

/// How long a file Immich doesn't have is taken as not there: Immich may import it meanwhile.
const RETRY: Duration = Duration::from_secs(600);

/// The largest edge Immich's small thumbnail serves well; past it, its preview.
const SMALL: u32 = 256;

#[derive(Clone)]
struct Found {
    id: Option<String>,
    /// Whether Immich has an encoded video of it, once asked (a film it plays as it is has none).
    #[cfg_attr(not(feature = "video"), allow(dead_code))]
    encoded: Option<bool>,
    at: Instant,
}

/// What Immich has, by person and file.
static FOUND: LazyLock<Mutex<HashMap<(String, PathBuf), Found>>> = LazyLock::new(Default::default);

/// Where Immich keeps each folder of footage, once one of its films was found there.
static PREFIX: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Default::default);

/// An asset of Immich's, and the key to ask for it with.
pub struct Asset {
    pub id: String,
    key: String,
}

/// The Immich asset at `path`, for the person asking. `inside`: the folder of footage `path` is in and its path
/// there, for a file outside the roots.
pub async fn asset_of(app: &App, path: &Path, inside: Option<(&Path, &str)>) -> Option<Asset> {
    let s = app.signin.as_ref()?;
    let p = crate::person::current()?;
    if p.api_key.is_empty() {
        return None;
    }
    let at = (p.id.clone(), path.to_path_buf());
    if let Some(f) = FOUND.lock().unwrap().get(&at).cloned() {
        match f.id {
            Some(id) => return Some(Asset { id, key: p.api_key }),
            None if f.at.elapsed() < RETRY => return None,
            None => {}
        }
    }
    let id = find(app, &s.immich, &p.api_key, path, inside).await;
    FOUND.lock().unwrap().insert(
        at,
        Found {
            id: id.clone(),
            encoded: None,
            at: Instant::now(),
        },
    );
    Some(Asset {
        id: id?,
        key: p.api_key,
    })
}

async fn find(
    app: &App,
    immich: &crate::immich::Immich,
    key: &str,
    path: &Path,
    inside: Option<(&Path, &str)>,
) -> Option<String> {
    let exact = |original: String| async move {
        immich
            .search(key, json!({ "originalPath": original }))
            .await
            .ok()?
            .into_iter()
            .find(|a| a.original_path == original)
            .map(|a| a.id)
    };
    if let Some(original) = crate::immich_source::immich_path(&app.config, path) {
        return exact(original).await;
    }
    let (folder, rel) = inside?;
    let rel = rel.trim_start_matches('/');
    let known = PREFIX.lock().unwrap().get(folder).cloned();
    if let Some(prefix) = known
        && let Some(id) = exact(format!("{prefix}/{rel}")).await
    {
        return Some(id);
    }
    // By its name, then the one whose path ends with the film's path in the folder: dated folders make that one.
    let name = rel.rsplit('/').next()?;
    let tail = format!("/{rel}");
    let mut found = immich
        .search(key, json!({ "originalFileName": name, "type": "VIDEO" }))
        .await
        .ok()?
        .into_iter()
        .filter(|a| a.original_path.ends_with(&tail));
    let a = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let prefix = a.original_path[..a.original_path.len() - tail.len()].to_string();
    PREFIX.lock().unwrap().insert(folder.to_path_buf(), prefix);
    Some(a.id)
}

/// Forget what Immich was found to have at `path`: an answer from it failed.
fn forget(path: &Path) {
    FOUND.lock().unwrap().retain(|(_, p), _| p != path);
}

/// Whether Immich has an encoded video of the film at `path` (`asset_of` found it), as against playing the film
/// itself: the size its playback gives isn't the film's own.
#[cfg(feature = "video")]
pub async fn encoded(app: &App, path: &Path, a: &Asset, film_size: u64) -> bool {
    let at = |p: &str| (p.to_string(), path.to_path_buf());
    let person = crate::person::current().map(|p| p.id).unwrap_or_default();
    if let Some(e) = FOUND
        .lock()
        .unwrap()
        .get(&at(&person))
        .and_then(|f| f.encoded)
    {
        return e;
    }
    let Some(s) = app.signin.as_ref() else {
        return false;
    };
    let size = match s
        .immich
        .fetch(&a.key, &a.id, "video/playback", &[("range", b"bytes=0-0")])
        .await
    {
        Ok(r) if r.status().is_success() => r
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next()?.parse::<u64>().ok())
            .or_else(|| r.content_length()),
        _ => None,
    };
    let encoded = size.is_some_and(|n| n != film_size);
    if size.is_some()
        && let Some(f) = FOUND.lock().unwrap().get_mut(&at(&person))
    {
        f.encoded = Some(encoded);
    }
    encoded
}

/// Immich's encoded video of an asset, with ranges.
#[cfg(feature = "video")]
pub async fn playback(app: &App, path: &Path, a: &Asset, headers: &HeaderMap) -> Option<Response> {
    let s = app.signin.as_ref()?;
    let pass: Vec<(&str, &[u8])> = [header::RANGE, header::IF_RANGE]
        .iter()
        .filter_map(|n| Some((n.as_str(), headers.get(n)?.as_bytes())))
        .collect();
    let r = s.immich.fetch(&a.key, &a.id, "video/playback", &pass).await;
    relay(
        r,
        path,
        &["content-range", "accept-ranges", "last-modified", "etag"],
    )
}

/// Immich's thumbnail of an asset, its small one or its preview as `long_edge` asks.
pub async fn thumbnail(app: &App, path: &Path, a: &Asset, long_edge: u32) -> Option<Response> {
    let s = app.signin.as_ref()?;
    let size = if long_edge <= SMALL {
        "thumbnail"
    } else {
        "preview"
    };
    let r = s
        .immich
        .fetch(&a.key, &a.id, &format!("thumbnail?size={size}"), &[])
        .await;
    let mut out = relay(r, path, &[])?;
    out.headers_mut().insert(
        header::CACHE_CONTROL,
        "private, max-age=3600".parse().unwrap(),
    );
    Some(out)
}

/// Immich's answer passed on, with its type and length and `more` headers; `None` (and the file forgotten) where it
/// failed, so the caller makes its own.
fn relay(r: anyhow::Result<reqwest::Response>, path: &Path, more: &[&str]) -> Option<Response> {
    let r = match r {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            tracing::debug!("Immich's copy of {}: {}", path.display(), r.status());
            forget(path);
            return None;
        }
        Err(e) => {
            tracing::debug!("Immich's copy of {}: {e:#}", path.display());
            return None;
        }
    };
    let mut out = Response::builder().status(StatusCode::from_u16(r.status().as_u16()).ok()?);
    for name in ["content-type", "content-length"].iter().chain(more) {
        if let Some(v) = r.headers().get(*name) {
            out = out.header(*name, v.as_bytes());
        }
    }
    Some(
        out.body(Body::from_stream(r.bytes_stream()))
            .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response()),
    )
}

#[cfg(all(test, feature = "video"))]
mod tests {
    use super::*;
    use axum::extract::{Json, Path as UrlPath};
    use axum::routing::{get, post};
    use std::sync::Arc;

    /// An Immich that knows two films of a folder it keeps under a path of its own, and a namesake elsewhere:
    /// `a1` encoded (its playback is smaller than the film), `a2` played as it is.
    async fn immich(asked: Arc<Mutex<Vec<serde_json::Value>>>) -> String {
        let assets = |path: &str, id: &str| json!({ "id": id, "originalPath": path, "originalFileName": path.rsplit('/').next().unwrap() });
        let routes = axum::Router::new()
            .route(
                "/api/search/metadata",
                post(move |Json(body): Json<serde_json::Value>| {
                    asked.lock().unwrap().push(body.clone());
                    let all = [
                        assets("/elsewhere/2022/05.May/VID_1.mp4", "x"),
                        assets("/mnt/X/Videos/2022/05.May/2022-05-12/VID_1.mp4", "a1"),
                        assets("/mnt/X/Videos/2022/05.May/2022-05-12/VID_2.mp4", "a2"),
                    ];
                    let items: Vec<_> = all
                        .into_iter()
                        .filter(
                            |a| match (&body["originalPath"], &body["originalFileName"]) {
                                (serde_json::Value::String(p), _) => a["originalPath"] == *p,
                                (_, serde_json::Value::String(n)) => a["originalFileName"] == *n,
                                _ => false,
                            },
                        )
                        .collect();
                    async move { Json(json!({ "assets": { "items": items } })) }
                }),
            )
            .route(
                "/api/assets/{id}/video/playback",
                get(|UrlPath(id): UrlPath<String>| async move {
                    let total = if id == "a1" { 1000 } else { 5000 };
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [
                            (header::CONTENT_RANGE, format!("bytes 0-0/{total}")),
                            (header::CONTENT_TYPE, "video/mp4".into()),
                        ],
                        "v",
                    )
                }),
            )
            .route(
                "/api/assets/{id}/thumbnail",
                get(|| async { ([(header::CONTENT_TYPE, "image/jpeg")], "jpeg") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        format!("http://{at}")
    }

    /// A film outside the roots is found by its name and its path in the folder, and the folder's place in
    /// Immich is then known, so the next is asked by its path; an encode is told from the film itself; Immich's
    /// thumbnail is passed on; a film Immich doesn't have isn't asked about again at once.
    #[tokio::test]
    async fn a_film_is_found_in_immich_and_its_copies_shown() {
        let tmp = tempfile::tempdir().unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        config.immich.url = immich(asked.clone()).await;
        let app = App::new(config).unwrap();
        let folder = tmp.path().join("videos");
        let film = |name: &str| folder.join(format!("2022/05.May/2022-05-12/{name}"));
        let me = crate::person::Person {
            id: "copies-test".into(),
            name: String::new(),
            email: String::new(),
            api_key: "k".into(),
            storage_label: None,
            admin: false,
        };
        crate::person::run_as(me, async {
            let rel = |n: &str| format!("2022/05.May/2022-05-12/{n}");
            let one = asset_of(&app, &film("VID_1.mp4"), Some((&folder, &rel("VID_1.mp4"))))
                .await
                .expect("found by name");
            assert_eq!(one.id, "a1", "not its namesake elsewhere");
            assert_eq!(
                PREFIX.lock().unwrap().get(&folder).map(String::as_str),
                Some("/mnt/X/Videos")
            );
            let two = asset_of(&app, &film("VID_2.mp4"), Some((&folder, &rel("VID_2.mp4"))))
                .await
                .unwrap();
            assert_eq!(two.id, "a2");
            assert_eq!(
                asked.lock().unwrap().last().unwrap()["originalPath"],
                "/mnt/X/Videos/2022/05.May/2022-05-12/VID_2.mp4",
                "asked by its path"
            );

            assert!(encoded(&app, &film("VID_1.mp4"), &one, 5000).await);
            assert!(
                !encoded(&app, &film("VID_2.mp4"), &two, 5000).await,
                "the film itself"
            );

            let thumb = thumbnail(&app, &film("VID_1.mp4"), &one, 480)
                .await
                .unwrap();
            assert_eq!(thumb.status(), StatusCode::OK);
            assert_eq!(thumb.headers()[header::CONTENT_TYPE], "image/jpeg");

            let before = asked.lock().unwrap().len();
            let gone = film("VID_3.mp4");
            assert!(
                asset_of(&app, &gone, Some((&folder, &rel("VID_3.mp4"))))
                    .await
                    .is_none()
            );
            let after = asked.lock().unwrap().len();
            assert!(after > before);
            assert!(
                asset_of(&app, &gone, Some((&folder, &rel("VID_3.mp4"))))
                    .await
                    .is_none()
            );
            assert_eq!(
                asked.lock().unwrap().len(),
                after,
                "not asked again at once"
            );
        })
        .await;
    }
}
