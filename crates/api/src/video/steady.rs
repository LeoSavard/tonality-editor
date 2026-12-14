// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Steadying (module `video-steady`, docs/VIDEO.md, "Steadying"): a clip's shaking measured by the worker, by the
//! phone's motion where the take carries it, else by the picture. On the web the result is kept in the person's edit
//! of the clip, and every render, poster and timeline export of it is steadied from then on; for the phone it is
//! answered with the job, as the phone keeps it (`Steadying`), for the phone to keep in its own edit.

use super::*;
use tonality_video::edit::Steadying;

/// The measuring of `clip`, its film at `path`, started as a job: its progress an export's, its result the steadying,
/// kept in the person's edit when `keep`. The take's motion is looked for beside `path`.
pub(crate) fn start(
    app: &Arc<App>,
    clip: &Clip,
    path: PathBuf,
    keep: bool,
) -> Result<Started, (StatusCode, String)> {
    if !clip.colour.renderable() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            format!("{} footage can't be steadied yet", clip.colour.label()),
        ));
    }
    let file = "steady.json".to_string();
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let body = json!({ "jobId": job.id, "path": path, "clip": clip });
    let (app2, job2, clip2) = (app.clone(), job.clone(), clip.clone());
    crate::person::spawn(async move {
        let outcome = async {
            let resp = app2
                .http
                .post(app2.worker("/v1/video/steady"))
                .json(&body)
                .send()
                .await?;
            if !resp.status().is_success() {
                anyhow::bail!("{}", resp.text().await.unwrap_or_default());
            }
            let done = crate::export::relay_progress(resp, &job2).await?;
            let name = done["file"].as_str().unwrap_or("steady.json");
            let steady: Steadying = app2
                .http
                .get(app2.worker(&format!("/v1/video/outbox/{}/{name}", job2.id)))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            anyhow::ensure!(steady.is_whole(), "the worker's steadying is incomplete");
            if keep {
                let mut edit = edit_of(&app2, &clip2).await;
                edit.steady = Some(steady.clone());
                app2.store.put(EDITS, &edit_id(&clip2.key), &edit).await?;
            }
            job2.push(
                "done",
                json!({
                    "file": name, "key": clip2.key, "byMotion": steady.by_motion(), "zoom": steady.zoom,
                    "frames": steady.times.len(), "steady": steady,
                }),
            );
            anyhow::Ok(())
        }
        .await;
        if let Err(e) = outcome {
            tracing::error!("steadying {}: {e:#}", job2.id);
            job2.push(
                "failed",
                json!({ "message": format!("{e:#}"), "retryable": true }),
            );
        }
    });
    Ok(Started {
        job_id: job.id.clone(),
        file,
    })
}

fn respond(started: Result<Started, (StatusCode, String)>) -> Response {
    match started {
        Ok(started) => (StatusCode::ACCEPTED, Json(started)).into_response(),
        Err(refused) => refused.into_response(),
    }
}

/// `POST /api/video/clips/{key}/steady`: the clip's shaking measured and its steadying kept in the person's edit.
/// Answered with the job at once; its progress is an export's (`/api/exports/{id}/events`), and once done the
/// clip's edit has its `steady`.
pub async fn steady(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let path = app.video.source_path(&clip);
    respond(start(&app, &clip, path, true))
}

/// `POST /api/device/video/clips/steady`: `{ key } | { day, take, file }`: the clip's steadying measured here, for
/// the phone. `202` with the job; done, the job's poll has `steady`, as the phone keeps it.
#[cfg(feature = "devices")]
pub async fn device(
    State(app): State<Arc<App>>,
    Json(which): Json<super::device::Which>,
) -> Response {
    let Some(clip) = super::device::find(&app, &which).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // A take's film is measured where the take is, beside its motion: the same film filed elsewhere too (a take
    // copied into a footage folder) is one clip, kept under whichever path was read first.
    let path = match &which {
        super::device::Which::Take { day, take, file } => {
            crate::footage::filed(&app, day, take, file)
        }
        super::device::Which::Key { .. } => None,
    }
    .unwrap_or_else(|| app.video.source_path(&clip));
    respond(start(&app, &clip, path, false))
}
