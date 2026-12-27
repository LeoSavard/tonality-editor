// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Steadying (module `video-steady`, docs/VIDEO.md, "Steadying"): a clip's shaking measured by the worker, by the
//! phone's motion where the take carries it, else by the picture. On the web the result is kept in the person's edit
//! of the clip, and every render, poster and timeline export of it is steadied from then on; for the phone it is
//! answered with the job, as the phone keeps it (`Steadying`), for the phone to keep in its own edit.

use super::*;
use tonality_video::edit::Steadying;

/// What a steadying is asked with: the clip's film (its take's motion is looked for beside it), the most the picture
/// may be enlarged (the clip page's slider; the default where none), and the steadying as it stands, which, made by
/// the picture here, is fitted to the budget again from what it measured, without reading the film.
pub(crate) struct Ask {
    pub path: PathBuf,
    pub budget: Option<f32>,
    pub previous: Option<Steadying>,
    /// The take's folder, where its motion is, for a film kept elsewhere (in the person's Immich).
    pub motion: Option<PathBuf>,
}

/// Where the take of a film kept in the person's Immich is, so its motion is found though the film isn't beside it.
pub(crate) async fn motion_of(app: &Arc<App>, clip: &Clip) -> Option<PathBuf> {
    #[cfg(all(feature = "devices", feature = "immich"))]
    if app.video.is_held(clip) {
        return crate::immich_footage::take_dir(app, &clip.key).await;
    }
    let _ = (app, clip);
    None
}

/// The measuring of `clip` started as a job: its progress an export's, its result the steadying, kept in the
/// person's edit when `keep`.
pub(crate) fn start(
    app: &Arc<App>,
    clip: &Clip,
    ask: Ask,
    keep: bool,
) -> Result<Started, (StatusCode, String)> {
    if !super::renderable(clip) {
        return Err(super::unrenderable(clip));
    }
    let file = "steady.json".to_string();
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let body = json!({
        "jobId": job.id, "path": ask.path, "clip": clip, "budget": ask.budget, "previous": ask.previous,
        "motion": ask.motion,
    });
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

/// What the clip page asks with: `budget`, the most the picture may be enlarged (a share, 0.02…0.2); `refit`, fit
/// the clip's steadying to it again from what was measured rather than measure the film again (the slider).
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SteadyBody {
    budget: Option<f32>,
    refit: bool,
}

/// `POST /api/video/clips/{key}/steady`, with `{ budget, refit }` or nothing (the budget then the clip page's Most
/// enlargement, `ClipEdit::budget`): the clip's shaking measured (or, with
/// `refit`, fitted again) and its steadying kept in the person's edit. Answered with the job at once; its progress is
/// an export's (`/api/exports/{id}/events`), and once done the clip's edit has its `steady`.
pub async fn steady(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    let body: SteadyBody = if body.is_empty() {
        SteadyBody::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(b) => b,
            Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
        }
    };
    let Some(clip) = clip_for(&app, &key).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let edit = edit_of(&app, &clip).await;
    let ask = Ask {
        path: app.video.source_path(&clip),
        // Asked without one: the clip page's Most enlargement, as it was left.
        budget: body.budget.or(Some(edit.budget())),
        previous: if body.refit { edit.steady } else { None },
        motion: motion_of(&app, &clip).await,
    };
    respond(start(&app, &clip, ask, true))
}

/// The phone's ask: which clip, and optionally `budget`, and `steady`, a steadying this server made before (it keeps
/// what it measured), to fit to the budget again without reading the film.
#[cfg(feature = "devices")]
#[derive(Deserialize)]
pub struct DeviceBody {
    #[serde(flatten)]
    which: super::device::Which,
    #[serde(default)]
    budget: Option<f32>,
    #[serde(default)]
    steady: Option<Steadying>,
}

/// `POST /api/device/video/clips/steady`: `{ key } | { day, take, file }`, with `budget` and `steady` if it likes: the
/// clip's steadying measured here, for the phone. `202` with the job; done, the job's poll has `steady`, as the phone
/// keeps it.
#[cfg(feature = "devices")]
pub async fn device(State(app): State<Arc<App>>, Json(body): Json<DeviceBody>) -> Response {
    let which = body.which;
    let Some(clip) = super::device::find(&app, &which).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // A take's film is measured where the take is, beside its motion: the same film filed elsewhere too (a take
    // copied into a footage folder) is one clip, kept under whichever path was read first.
    let path = match &which {
        super::device::Which::Take { day, take, file } => {
            crate::footage::filed(&app, day, take, file).filter(|p| p.is_file())
        }
        super::device::Which::Key { .. } => None,
    }
    .unwrap_or_else(|| app.video.source_path(&clip));
    let ask = Ask {
        path,
        budget: body.budget,
        previous: body.steady,
        motion: motion_of(&app, &clip).await,
    };
    respond(start(&app, &clip, ask, false))
}
