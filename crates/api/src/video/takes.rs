// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The phone's takes (modules `video` and `devices`, docs/VIDEO.md, "A take's develop"): the folders of the videos
//! folder, `[devices] videos`, that hold a packed mosaic and its `mosaic.json`, and their develop here. A take is
//! developed by the worker beside its mosaic, into `developed.mp4` (full size) or `developed-half.mp4`: a 10-bit HLG
//! AV1 film the library then reads as any clip, to grade, cut and render. The videos folder is the one folder of
//! footage this server writes in, as it files the phone's takes there; a develop never writes over a film unless
//! asked to (`force`), and never touches the mosaic.

use std::collections::HashSet;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use tonality_video::ffmpeg::Codec;

use crate::App;

/// The takes being developed now, by folder: a second develop of one waits for the first by being refused.
static DEVELOPING: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

/// A develop's size, and the film it writes.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Size {
    /// Every sensel demosaicked: the sensor's frame, less a border the demosaic needs.
    #[default]
    Full,
    /// Each quad of sensels one pixel: half as wide and tall, and quick.
    Half,
}

impl Size {
    fn name(self) -> &'static str {
        match self {
            Size::Full => "full",
            Size::Half => "half",
        }
    }

    /// The film a develop at this size writes in the take: `developed.mp4` in AV1, `developed.mov` in HEVC (as the
    /// phone names its own).
    pub fn file(self, codec: Codec) -> String {
        let stem = match self {
            Size::Full => "developed",
            Size::Half => "developed-half",
        };
        format!("{stem}.{}", codec.extension())
    }
}

/// A take as listed: where it is in the videos folder, what the phone recorded, and its films.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Take {
    path: String,
    /// The packed mosaic's file and size.
    movie: String,
    movie_bytes: u64,
    sensor: [u32; 2],
    fps: u32,
    rotation: i32,
    /// The take's films (developed here, or by the phone), by name, each with its clip's key once read.
    films: Vec<serde_json::Value>,
    developing: bool,
}

fn videos(app: &App) -> Option<&FsPath> {
    app.config.devices.videos.as_deref()
}

/// A take's folder from its path in the videos folder: plain names only, and a `mosaic.json` in it.
fn take_dir(videos: &FsPath, path: &str) -> Option<PathBuf> {
    let plain = !path.is_empty()
        && path.split('/').all(|s| {
            !s.is_empty() && !s.starts_with('.') && !s.contains('\\') && !s.contains('\0')
        });
    let dir = videos.join(path);
    (plain && dir.join("mosaic.json").is_file()).then_some(dir)
}

fn describe(dir: &FsPath, path: String) -> Option<Take> {
    let layout: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("mosaic.json")).ok()?).ok()?;
    let movie = layout["movie"].as_str().unwrap_or("mosaic.mov").to_string();
    let n = |k: &str| layout[k].as_u64().unwrap_or(0) as u32;
    Some(Take {
        movie_bytes: std::fs::metadata(dir.join(&movie)).map_or(0, |m| m.len()),
        movie,
        sensor: [n("sensorWidth"), n("sensorHeight")],
        fps: layout["playbackFps"]
            .as_u64()
            .map_or(n("fps"), |f| f as u32),
        rotation: layout["rotation"].as_i64().unwrap_or(0) as i32,
        films: Vec::new(),
        developing: DEVELOPING.lock().unwrap().contains(dir),
        path,
    })
}

/// `GET /api/video/takes`: the takes in the videos folder, the latest first, each with its films.
pub async fn list(State(app): State<Arc<App>>) -> Response {
    let Some(root) = videos(&app).map(FsPath::to_path_buf) else {
        return Json(json!({ "videos": false, "takes": [] })).into_response();
    };
    let found = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let mut out = Vec::new();
        for path in tonality_video::library::takes_in(&root)? {
            let dir = root.join(&path);
            if let Some(take) = describe(&dir, path) {
                out.push((take, tonality_video::library::films_in(&dir)?));
            }
        }
        Ok(out)
    })
    .await;
    let found = match found {
        Ok(Ok(f)) => f,
        Ok(Err(e)) => return crate::internal(e),
        Err(e) => return crate::internal(e.into()),
    };
    let mut takes = Vec::new();
    for (mut take, films) in found {
        let clips = super::device::by_content(&app, films.clone()).await;
        take.films = films
            .iter()
            .map(|p| {
                let key = clips.iter().find(|(c, _)| c == p).map(|(_, c)| &c.key);
                json!({ "file": p.file_name().map(|n| n.to_string_lossy()), "key": key })
            })
            .collect();
        takes.push(take);
    }
    takes.reverse();
    Json(json!({ "videos": true, "takes": takes })).into_response()
}

#[derive(Deserialize)]
pub struct DevelopBody {
    path: String,
    #[serde(default)]
    size: Size,
    #[serde(default)]
    force: bool,
    /// `av1` (the default) or `hevc` (module `video-formats`).
    #[serde(default)]
    codec: Codec,
}

/// `POST /api/video/takes/develop`: `{ path, size, force, codec }`: the take developed beside its mosaic. `202` with the
/// job, whose progress is an export's (`/api/exports/{id}/events`); done, it names the film and its clip's `key`.
pub async fn develop(State(app): State<Arc<App>>, Json(body): Json<DevelopBody>) -> Response {
    let Some(root) = videos(&app) else {
        return no_videos();
    };
    let Some(dir) = take_dir(root, &body.path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    respond(start(
        &app,
        dir,
        body.size,
        body.force,
        body.codec,
        "/api/video/renders",
    ))
}

pub(crate) fn respond(started: Result<super::Started, (StatusCode, String)>) -> Response {
    match started {
        Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
        Err(refused) => refused.into_response(),
    }
}

pub(crate) fn no_videos() -> Response {
    (
        StatusCode::NOT_FOUND,
        "This server has no videos folder ([devices] videos).",
    )
        .into_response()
}

/// A take's develop started as a job; the film is `<files>/{id}/file` once done, as a render's is.
pub(crate) fn start(
    app: &Arc<App>,
    dir: PathBuf,
    size: Size,
    force: bool,
    codec: Codec,
    files: &str,
) -> Result<super::Started, (StatusCode, String)> {
    if !dir.join("mosaic.json").is_file() {
        return Err((StatusCode::NOT_FOUND, "No take there.".into()));
    }
    if let Some(refused) = super::unencodable(codec) {
        return Err(refused);
    }
    // The worker writes the film here: say so now, rather than when the encoder fails.
    if rustix::fs::access(&dir, rustix::fs::Access::WRITE_OK).is_err() {
        return Err((
            StatusCode::CONFLICT,
            "The take's folder can't be written to: a develop writes its film beside the mosaic."
                .into(),
        ));
    }
    if !DEVELOPING.lock().unwrap().insert(dir.clone()) {
        return Err((
            StatusCode::CONFLICT,
            "This take is being developed already.".into(),
        ));
    }
    let file = size.file(codec);
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let body = json!({
        "take": dir, "size": size.name(), "fileName": file, "force": force,
    });
    let download = format!("{files}/{}/file", job.id);
    let (app2, job2, file2) = (app.clone(), job.clone(), file.clone());
    crate::person::spawn(async move {
        let outcome = async {
            let resp = app2
                .http
                .post(app2.worker("/v1/video/develop"))
                .json(&body)
                .send()
                .await?;
            if !resp.status().is_success() {
                anyhow::bail!("{}", resp.text().await.unwrap_or_default());
            }
            let done = crate::export::relay_progress(resp, &job2).await?;
            // The film is a clip now: read it, so its key opens it in the editor.
            let film = dir.join(&file2);
            let key = tokio::task::spawn_blocking(move || tonality_video::media::key(&film)).await??;
            super::clips_of(&app2, vec![dir.join(&file2)]).await;
            job2.push(
                "done",
                json!({
                    "file": file2, "bytes": done["bytes"], "width": done["width"], "height": done["height"],
                    "download": download, "key": key,
                }),
            );
            anyhow::Ok(())
        }
        .await;
        DEVELOPING.lock().unwrap().remove(&dir);
        if let Err(e) = outcome {
            tracing::error!("take develop {}: {e:#}", job2.id);
            job2.push(
                "failed",
                json!({ "message": format!("{e:#}"), "retryable": true }),
            );
        }
    });
    Ok(super::Started {
        job_id: job.id.clone(),
        file,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_take_is_named_by_plain_folders() {
        let dir = tempfile::tempdir().unwrap();
        let take = dir.path().join("2026/2026-12-14/take-01");
        std::fs::create_dir_all(&take).unwrap();
        std::fs::write(take.join("mosaic.json"), "{}").unwrap();
        std::fs::create_dir_all(dir.path().join("2026/2026-12-14/take-02")).unwrap();
        assert_eq!(take_dir(dir.path(), "2026/2026-12-14/take-01"), Some(take));
        for bad in [
            "",
            "2026/2026-12-14/take-02",
            "2026/../2026/2026-12-14/take-01",
            "/2026/2026-12-14/take-01",
            "2026//2026-12-14/take-01",
            "2026/2026-12-14/take-01/",
            ".incoming/take-01",
        ] {
            assert_eq!(take_dir(dir.path(), bad), None, "{bad:?}");
        }
    }

    #[test]
    fn sizes_name_their_films() {
        let full: Size = serde_json::from_value(json!("full")).unwrap();
        let half: Size = serde_json::from_value(json!("half")).unwrap();
        assert_eq!(
            (full.file(Codec::Av1), half.file(Codec::Av1)),
            ("developed.mp4".into(), "developed-half.mp4".into())
        );
        assert_eq!(full.file(Codec::Hevc), "developed.mov");
        assert!(serde_json::from_value::<Size>(json!("quarter")).is_err());
    }
}
