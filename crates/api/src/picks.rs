// SPDX-License-Identifier: Apache-2.0
//! The pick page (module `immich`; DESIGN.md §3): a photo shared from a phone that several photos could be, or
//! none, chosen among here; and the manifest that makes the web app a share target. Importing the shared file when
//! nothing matched is `intake`'s.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::immich_source::{self, Candidate};
use crate::store::random_hex;
use crate::{App, internal};

fn signed_in(app: &App) -> Option<(&crate::signin::SignIn, crate::person::Person)> {
    Some((app.signin.as_ref()?, crate::person::current()?))
}

/// What the pick page is choosing among, kept until it is answered.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PickRecord {
    person: String,
    query: String,
    candidates: Vec<Candidate>,
    /// The checksum `/open` was asked for. A photo shared from a phone carries it, and the share target kept the
    /// file under it: with this the pick page can offer to import that file when nothing matched.
    #[serde(default)]
    sha1: Option<String>,
}

pub(crate) async fn new_pick(
    app: &App,
    query: String,
    candidates: Vec<Candidate>,
    sha1: Option<String>,
) -> Result<String> {
    // An unanswered pick is a closed tab: a day is long enough for any that will be answered.
    app.store
        .sweep("picks", Duration::from_secs(24 * 3600))
        .await;
    let token = random_hex(16);
    let rec = PickRecord {
        person: crate::person::id(),
        query,
        candidates,
        sha1,
    };
    app.store.put("picks", &token, &rec).await?;
    Ok(token)
}

async fn pick_of(app: &App, token: &str) -> Option<PickRecord> {
    if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    app.store
        .get::<PickRecord>("picks", token)
        .await
        .filter(|r| r.person == crate::person::id())
}

#[derive(Deserialize)]
pub struct PickQuery {
    q: Option<String>,
}

/// `GET /api/picks/{token}[?q=…]` — the photos a share could be; with `q`, a search by name instead.
pub async fn get_pick(
    State(app): State<Arc<App>>,
    UrlPath(token): UrlPath<String>,
    Query(pq): Query<PickQuery>,
) -> Response {
    let Some(mut rec) = pick_of(&app, &token).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Some(q) = pq.q.filter(|q| !q.trim().is_empty()) {
        let signed = signed_in(&app);
        let who = signed.as_ref().map(|(s, p)| (&s.immich, p));
        match immich_source::search_by_name(&app, who, &q).await {
            Ok(list) => {
                rec.query = q;
                rec.candidates = list;
                if let Err(e) = app.store.put("picks", &token, &rec).await {
                    return internal(e);
                }
            }
            Err(e) => return (StatusCode::BAD_GATEWAY, format!("{e:#}")).into_response(),
        }
    }
    // The page is given names and Immich ids, never the server's paths.
    let candidates: Vec<_> = rec
        .candidates
        .iter()
        .map(|c| json!({ "fileName": c.file_name, "immichAssetId": c.immich_asset_id, "taken": c.taken }))
        .collect();
    Json(json!({ "query": rec.query, "candidates": candidates, "sha1": rec.sha1 })).into_response()
}

#[derive(Deserialize)]
pub struct PickChoice {
    index: usize,
}

/// `POST /api/picks/{token} { index }` — the one chosen, opened.
pub async fn choose_pick(
    State(app): State<Arc<App>>,
    UrlPath(token): UrlPath<String>,
    Json(choice): Json<PickChoice>,
) -> Response {
    let Some(rec) = pick_of(&app, &token).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(c) = rec.candidates.get(choice.index).cloned() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match immich_source::admit(&app, c).await {
        Ok(key) => {
            app.store.delete("picks", &token).await;
            Json(json!({ "assetKey": key })).into_response()
        }
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response(),
    }
}

/// `GET /manifest.webmanifest` — the web app's manifest with a share target added, so a phone can share a photo
/// to Tonalité. The static manifest is the core's, which opens nothing from a share.
pub async fn manifest() -> Response {
    let accept: Vec<String> = ["image/*", "application/octet-stream"]
        .iter()
        .map(|s| s.to_string())
        .chain(
            tonality_raw::formats::RAW_EXTENSIONS
                .iter()
                .map(|e| format!(".{e}")),
        )
        .collect();
    let manifest = json!({
        "name": "Tonalité",
        "short_name": "Tonalité",
        "description": "A RAW photo editor",
        "start_url": "/",
        "display": "standalone",
        "background_color": "#161616",
        "theme_color": "#161616",
        "icons": [{ "src": "/icon.svg", "sizes": "any", "type": "image/svg+xml", "purpose": "any" }],
        "share_target": {
            "action": "/share",
            "method": "POST",
            "enctype": "multipart/form-data",
            "params": { "files": [{ "name": "media", "accept": accept }] },
        },
    });
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/manifest+json",
        )],
        manifest.to_string(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, modified_unix: i64, exported: bool) -> FolderItem {
        FolderItem {
            asset_key: String::new(),
            file_name: name.into(),
            at: name.into(),
            bytes: 0,
            modified_unix,
            exported,
            edited: true,
        }
    }

    /// The oldest exported photo is the one that goes; one never exported is never chosen.
    #[test]
    fn only_an_exported_photo_makes_room() {
        let items = [
            item("old-unexported.NEF", 1, false),
            item("exported.NEF", 2, true),
            item("newer-exported.NEF", 3, true),
        ];
        assert_eq!(evictable(&items).unwrap().file_name, "exported.NEF");
        assert!(evictable(&items[..1]).is_none());
    }

    /// Only a photo inside the editing folder can be removed, with both spellings of its sidecar; the folders
    /// the template made go when they are empty, and the root stays.
    #[tokio::test]
    async fn removal_is_confined_to_the_editing_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("editing");
        let day = folder.join("2026/2026-11-14");
        std::fs::create_dir_all(&day).unwrap();
        for f in ["a.NEF", "a.NEF.xmp", "a.xmp"] {
            std::fs::write(day.join(f), b"x").unwrap();
        }
        std::fs::write(tmp.path().join("outside.NEF"), b"x").unwrap();
        let root = Root {
            intake: true,
            ..Root::new("Editing", &folder)
        };
        assert!(
            remove_original(&root, &tmp.path().join("outside.NEF"))
                .await
                .is_err()
        );
        assert!(
            remove_original(&root, &day.join("../../../outside.NEF"))
                .await
                .is_err()
        );
        assert!(remove_original(&root, &day.join("a.xmp")).await.is_err());
        let library = Root::new("Library", &folder);
        assert!(remove_original(&library, &day.join("a.NEF")).await.is_err());
        remove_original(&root, &day.join("a.NEF")).await.unwrap();
        assert!(tmp.path().join("outside.NEF").exists());
        assert!(folder.exists() && !folder.join("2026").exists());
    }

    /// The same photo imported twice is one file; a different photo of the same name gets a name of its own.
    #[tokio::test]
    async fn a_name_is_shared_only_by_the_same_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.NEF"), b"one").unwrap();
        let same = free_name(tmp.path(), "a.NEF", b"one").await.unwrap();
        assert_eq!(same, tmp.path().join("a.NEF"));
        let other = free_name(tmp.path(), "a.NEF", b"two").await.unwrap();
        assert_eq!(other, tmp.path().join("a-1.NEF"));
    }

    #[tokio::test]
    async fn the_share_target_accepts_every_raw_extension() {
        let body = axum::body::to_bytes(manifest().await.into_body(), 1 << 20)
            .await
            .unwrap();
        let m: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let accept = &m["share_target"]["params"]["files"][0]["accept"];
        for e in tonality_raw::formats::RAW_EXTENSIONS {
            assert!(accept.as_array().unwrap().contains(&json!(format!(".{e}"))));
        }
    }
}
