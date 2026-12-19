// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A shared timeline's clips that wait on a develop (module `devices`, docs/VIDEO.md, "Timelines"): an item, a
//! separated sound or a video overlay whose clip this server doesn't hold, where the device says the clip is its own film of a take it
//! has sent here (`from.take`, a folder of the videos folder with its `mosaic.json`). `GET` names them as `pending`;
//! an export develops each such take here first, or takes the film of it developed here before, then exports with the
//! server's film in place of the device's, all in one job. The timeline kept is not changed.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::json;
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::Codec;
use tonality_video::media::Clip;
use tonality_video::overlay::{self, Kind, Overlay};
use tonality_video::timeline::Timeline;

use super::super::takes::{self, Size};
use super::Started;
use crate::App;

/// The share of the job its develops take, where there are any: the export has the rest.
const DEVELOPS: f64 = 0.5;

/// How long an export waits for another develop of a take to end before it develops it.
const WAIT_FOR_OTHER: Duration = Duration::from_secs(2 * 3600);

/// Where a device says an item's clip is from: one of its takes, as footage files it (`day`, `take`), developed at
/// `size`.
#[derive(Clone, Debug, Deserialize)]
struct FromTake {
    day: String,
    take: String,
    #[serde(default)]
    size: Size,
}

/// A clip a timeline names that waits on a develop here.
pub(crate) struct Pending {
    /// The key of the device's film, as the timeline names it.
    pub key: String,
    day: String,
    take: String,
    size: Size,
    /// The take's folder here.
    dir: PathBuf,
}

impl Pending {
    /// The clip in words, for a sentence saying what befell it.
    fn named(&self) -> String {
        format!("The clip of take {} ({})", self.take, self.day)
    }
}

fn from_take(other: &serde_json::Map<String, serde_json::Value>) -> Option<FromTake> {
    serde_json::from_value(other.get("from")?.get("take")?.clone()).ok()
}

/// Of the clips `missing` names, those whose item, sound or video overlay says they are films of a take filed here,
/// each once, in the timeline's order. A picture is never pending: it is no film.
pub(crate) fn find(app: &App, t: &Timeline, missing: &[String]) -> Vec<Pending> {
    let overlays = overlay::of(t);
    let named = t
        .items
        .iter()
        .filter(|i| !i.is_picture())
        .map(|i| (&i.key, &i.other))
        .chain(t.audio.iter().map(|s| (&s.key, &s.other)))
        .chain(
            overlays
                .iter()
                .filter(|o| o.kind == Kind::Video)
                .map(|o| (&o.key, &o.other)),
        );
    let mut out: Vec<Pending> = Vec::new();
    for (key, other) in named {
        if !missing.contains(key) || out.iter().any(|p| &p.key == key) {
            continue;
        }
        let Some(from) = from_take(other) else {
            continue;
        };
        let Some(dir) = crate::footage::filed(app, &from.day, &from.take, "") else {
            continue;
        };
        if dir.join("mosaic.json").is_file() {
            out.push(Pending {
                key: key.clone(),
                day: from.day,
                take: from.take,
                size: from.size,
                dir,
            });
        }
    }
    out
}

/// The export of `t`, whose `pending` clips are developed first, as one job: refused at once where `super::start`
/// would be (a clip neither here nor pending, an encoder this server hasn't, no items), else `202`; a develop that
/// fails, or a film developed here too short for its cut, fails the job saying which clip and why.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start(
    app: &Arc<App>,
    t: Timeline,
    mut clips: BTreeMap<String, Clip>,
    mut edits: BTreeMap<String, ClipEdit>,
    pictures: BTreeMap<String, PathBuf>,
    codec: Codec,
    files: &str,
    pending: Vec<Pending>,
) -> Result<Started, (StatusCode, String)> {
    if let Some(refused) = super::super::unencodable(codec) {
        return Err(refused);
    }
    if super::is_empty(&t) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            "The timeline has no clips.".into(),
        ));
    }
    let missing = t.missing(|k| {
        clips.contains_key(k) || pictures.contains_key(k) || pending.iter().any(|p| p.key == k)
    });
    if !missing.is_empty() {
        return Err(super::not_here(&missing));
    }
    // The clips here are checked now, the pending ones once developed.
    if let Err(e) = t.validate_held(|k| clips.get(k).map(|c| c.duration)) {
        return Err((StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")));
    }
    let file = super::file_name(&t, codec);
    let job = app.jobs.start();
    job.push("queued", json!({ "file": file }));
    let download = format!("{files}/{}/file", job.id);
    let (app2, job2, files) = (app.clone(), job.clone(), files.to_string());
    crate::person::spawn(async move {
        let work = async {
            let (films, from) = developed(&app2, &job2, &pending, &files)
                .await
                .map_err(|why| (why, true))?;
            let mut t = t;
            put_in(&mut t, &films, &pending).map_err(|why| (why, false))?;
            for (device_key, film) in &films {
                // The device's own edit of its film, where it sent one, else the edit kept here of this film.
                let edit = match edits.get(device_key) {
                    Some(given) => given.clone(),
                    None => {
                        super::super::resolved(&app2, super::super::edit_of(&app2, film).await)
                            .await
                    }
                };
                edits.insert(film.key.clone(), edit);
                clips.insert(film.key.clone(), film.clone());
            }
            let body = super::prepare(&app2, &t, &clips, &edits, &pictures, codec)
                .map_err(|(_, why)| (why, false))?;
            super::export_in(&app2, &job2, body, &download, from)
                .await
                .map_err(|e| (format!("{e:#}"), true))
        };
        // Raced against a cancel, the develop or the export dropped wherever it stands.
        let outcome = tokio::select! {
            r = work => r,
            _ = job2.stopped() => return super::cancelled(&job2),
        };
        if let Err((why, retryable)) = outcome {
            super::fail(&job2, &why, retryable);
        }
    });
    Ok(Started {
        job_id: job.id.clone(),
        file,
    })
}

/// Each pending clip's film here, by the device's key: the take's film of its size developed here before, else
/// developed now. Answers the films and the share of the job their develops took; or a sentence saying which clip
/// couldn't be developed, and why.
async fn developed(
    app: &Arc<App>,
    job: &crate::export::Job,
    pending: &[Pending],
    files: &str,
) -> Result<(BTreeMap<String, Clip>, f64), String> {
    let mut films = BTreeMap::new();
    let mut to_develop = Vec::new();
    for p in pending {
        match existing(app, p).await {
            Some(c) if !takes::developing(&p.dir) => {
                films.insert(p.key.clone(), c);
            }
            _ => to_develop.push(p),
        }
    }
    if to_develop.is_empty() {
        return Ok((films, 0.0));
    }
    let part = DEVELOPS / to_develop.len() as f64;
    for (i, p) in to_develop.into_iter().enumerate() {
        let from = part * i as f64;
        job.push(
            "progress",
            json!({ "stage": "develop", "overall": from, "clip": p.key }),
        );
        let film = develop(app, job, p, files, from, part)
            .await
            .map_err(|e| format!("{} couldn't be developed here: {e:#}", p.named()))?;
        films.insert(p.key.clone(), film);
    }
    Ok((films, DEVELOPS))
}

/// The take's film of `p`'s size developed here before (in AV1 or in HEVC), in the take's folder or, with footage in
/// Immich, in the person's Immich.
async fn existing(app: &Arc<App>, p: &Pending) -> Option<Clip> {
    for codec in [Codec::Av1, Codec::Hevc] {
        let file = p.size.file(codec);
        let path = p.dir.join(&file);
        if path.is_file()
            && let Some((_, c)) = super::super::clips_of(app, vec![path])
                .await
                .into_iter()
                .next()
        {
            return Some(c);
        }
        #[cfg(feature = "immich")]
        if let Some(take) = crate::footage::take_path(app, &p.day, &p.take)
            && let Some(f) = crate::immich_footage::take_films(app, &take)
                .await
                .into_iter()
                .find(|f| f.file == file)
            && let Some(c) = super::super::clip_for(app, &f.key).await
        {
            return Some(c);
        }
    }
    None
}

/// `p`'s take developed here at its size, in AV1, as `takes::start` develops one (into the take, or with footage in
/// Immich, into the person's Immich), its progress placed in `job`'s from `from`, over `part` of it. Another develop
/// of the take is waited for, its film then taken.
async fn develop(
    app: &Arc<App>,
    job: &crate::export::Job,
    p: &Pending,
    files: &str,
    from: f64,
    part: f64,
) -> anyhow::Result<Clip> {
    let began = Instant::now();
    let id = loop {
        if takes::developing(&p.dir) {
            if began.elapsed() > WAIT_FOR_OTHER {
                bail!("another develop of the take hasn't ended");
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }
        if let Some(c) = existing(app, p).await {
            return Ok(c);
        }
        match takes::start(app, p.dir.clone(), p.size, false, Codec::Av1, files) {
            Ok(started) => break started.job_id,
            // Begun elsewhere just now: waited for.
            Err((StatusCode::CONFLICT, _)) if takes::developing(&p.dir) => continue,
            Err((_, why)) => bail!("{why}"),
        }
    };
    let sub = crate::export::job_for(app, &id).context("the develop's job is gone")?;
    let (mut read, mut said) = (0, from);
    let key = 'follow: loop {
        let new = sub.since(read);
        read += new.len();
        for (kind, data) in new {
            match kind.as_str() {
                "done" => {
                    break 'follow data["key"]
                        .as_str()
                        .map(str::to_string)
                        .context("the develop named no film")?;
                }
                "failed" => bail!(
                    "{}",
                    data["message"].as_str().unwrap_or("the develop failed")
                ),
                "progress" => {
                    let now = from + part * data["overall"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
                    if now > said + 0.001 {
                        said = now;
                        job.push(
                            "progress",
                            json!({ "stage": "develop", "overall": now, "clip": p.key }),
                        );
                    }
                }
                _ => {}
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    super::super::clip_for(app, &key)
        .await
        .context("the film developed can't be read")
}

/// Each pending clip's key in `t` made its film's here, each cut checked against the film: the same mosaic developed
/// here is as many frames as the device's film, but its length may round otherwise, so a cut past its end by a
/// frame or two is brought to its end; one further is refused, saying so.
fn put_in(
    t: &mut Timeline,
    films: &BTreeMap<String, Clip>,
    pending: &[Pending],
) -> Result<(), String> {
    let cuts = t
        .items
        .iter_mut()
        .filter(|i| !i.is_picture())
        .map(|i| (&mut i.key, i.in_s, &mut i.out_s))
        .chain(
            t.audio
                .iter_mut()
                .map(|s| (&mut s.key, s.in_s, &mut s.out_s)),
        );
    for (key, in_s, out_s) in cuts {
        let Some(film) = films.get(key.as_str()) else {
            continue;
        };
        *out_s = refit(key, in_s, *out_s, film, pending)?;
        *key = film.key.clone();
    }
    // The video overlays, kept as the device wrote them in the timeline's `overlays`.
    if let Some(list) = t
        .other
        .get_mut("overlays")
        .and_then(serde_json::Value::as_array_mut)
    {
        for v in list {
            let Ok(o) = serde_json::from_value::<Overlay>(v.clone()) else {
                continue;
            };
            let Some(film) = films.get(&o.key).filter(|_| o.kind == Kind::Video) else {
                continue;
            };
            v["out_s"] = json!(refit(&o.key, o.in_s, o.out_s, film, pending)?);
            v["key"] = json!(film.key);
        }
    }
    Ok(())
}

/// A cut of the device's `key` from `in_s` to `out_s`, its out on `film` (`fit`); or the sentence saying it lies
/// past the film.
fn refit(
    key: &str,
    in_s: f64,
    out_s: f64,
    film: &Clip,
    pending: &[Pending],
) -> Result<f64, String> {
    fit(in_s, out_s, film).ok_or_else(|| {
        let named = pending
            .iter()
            .find(|p| p.key == key)
            .map_or_else(|| format!("The clip {key}"), Pending::named);
        format!(
            "{named}, developed here, is {:.3} s long: the timeline cuts it from {in_s:.3} s to {out_s:.3} s.",
            film.duration
        )
    })
}

/// A cut's out on `film`: as it is within the film, its end where it passes it by up to two frames (or the 0.05 s a
/// save allows); `None` further.
fn fit(in_s: f64, out_s: f64, film: &Clip) -> Option<f64> {
    if out_s <= film.duration {
        return Some(out_s);
    }
    let frame = f64::from(film.fps_den.max(1)) / f64::from(film.fps_num.max(1));
    (out_s - film.duration <= (2.0 * frame).max(0.05) + 1e-9 && in_s < film.duration)
        .then_some(film.duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(duration: f64) -> Clip {
        let mut c: Clip = serde_json::from_value(json!({
            "key": "a".repeat(40), "rel": "developed.mp4", "root": 0, "name": "developed.mp4", "size": 1,
            "duration": duration, "width": 16, "height": 16, "fpsNum": 30, "fpsDen": 1, "codec": "av1",
            "codecTag": "", "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "hasAudio": false,
            "timecode": null, "created": null, "camera": null,
        }))
        .unwrap();
        c.duration = duration;
        c
    }

    #[test]
    fn a_cut_past_the_film_by_a_frame_or_two_is_brought_to_its_end() {
        let f = film(0.8);
        assert_eq!(fit(0.0, 0.5, &f), Some(0.5));
        assert_eq!(fit(0.0, 0.8, &f), Some(0.8));
        assert_eq!(
            fit(0.0, 0.8 + 1.5 / 30.0, &f),
            Some(0.8),
            "a frame and a half"
        );
        assert_eq!(fit(0.0, 0.8 + 3.0 / 30.0, &f), None, "three frames");
        assert_eq!(fit(0.82, 0.83, &f), None, "a cut beyond its end");
    }

    #[test]
    fn pending_keys_are_put_in_with_their_cuts_checked() {
        let mut t = Timeline::create("Shared", 1);
        let phone = "e".repeat(40);
        t.items = serde_json::from_value(json!([
            { "key": phone, "in_s": 0.0, "out_s": 0.81 },
            { "key": "b".repeat(40), "in_s": 0.0, "out_s": 1.0 },
        ]))
        .unwrap();
        t.audio = serde_json::from_value(
            json!([{ "key": phone, "in_s": 0.1, "out_s": 0.5, "at_s": 0.0 }]),
        )
        .unwrap();
        let films = BTreeMap::from([(phone.clone(), film(0.8))]);
        let mut ok = t.clone();
        put_in(&mut ok, &films, &[]).unwrap();
        assert_eq!(
            (ok.items[0].key.as_str(), ok.items[0].out_s),
            (&*"a".repeat(40), 0.8)
        );
        assert_eq!(
            ok.items[1].key,
            "b".repeat(40),
            "a clip here is left as it is"
        );
        assert_eq!(ok.audio[0].key, "a".repeat(40));
        // A video overlay of the device's film too, as it lies in the timeline's own field; a picture never.
        let mut over = t.clone();
        over.other.insert(
            "overlays".into(),
            json!([
                { "id": "o1", "key": phone, "in_s": 0.2, "out_s": 0.82, "at_s": 0.5, "lane": 0,
                  "transform": { "scale": 0.5 } },
                { "id": "o2", "kind": "picture", "key": phone, "out_s": 2.0 },
            ]),
        );
        let mut past = over.clone();
        put_in(&mut over, &films, &[]).unwrap();
        let o = overlay::of(&over);
        assert_eq!((o[0].key.as_str(), o[0].out_s), (&*"a".repeat(40), 0.8));
        assert_eq!(o[0].transform().scale, 0.5, "the rest kept as it came");
        assert_eq!((o[1].key.as_str(), o[1].out_s), (phone.as_str(), 2.0));
        past.other.get_mut("overlays").unwrap()[0]["out_s"] = json!(3.0);
        let why = put_in(&mut past, &films, &[]).unwrap_err();
        assert!(why.contains("3.000 s"), "{why}");
        let mut long = t.clone();
        long.items[0].out_s = 2.0;
        let why = put_in(&mut long, &films, &[]).unwrap_err();
        assert!(
            why.contains("0.800 s long") && why.contains("2.000 s"),
            "{why}"
        );
    }

    /// `GET` names a clip of a take filed here as pending, and one of nowhere here as missing; an export refuses the
    /// missing one alone, and with only the pending one it is one job, whose develop fails here (no worker) saying
    /// which clip; with the take's film developed before, it is taken, a cut past it by a frame brought to its end, one
    /// further refused, and the timeline kept is never changed.
    #[tokio::test]
    async fn a_clip_of_a_take_here_is_pending_and_developed_for_its_export() {
        use axum::Router;
        use axum::body::Body;
        use axum::http::{Request, header};
        use axum::routing::{get, post};
        use tower::ServiceExt;

        let tmp = tempfile::tempdir().unwrap();
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        // A stand-in worker: what an export sends it is kept, and every ask refused, saying where it went.
        let sent: Arc<std::sync::Mutex<Vec<serde_json::Value>>> = Arc::default();
        let worker = {
            let sent = sent.clone();
            Router::new().fallback(move |uri: axum::http::Uri, body: axum::body::Bytes| {
                let sent = sent.clone();
                async move {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) {
                        sent.lock().unwrap().push(v);
                    }
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        format!("stand-in worker: {}", uri.path()),
                    )
                }
            })
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        config.server.worker_url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, worker).await.unwrap() });
        let app = App::new(config).unwrap();
        let (day, take) = ("2026-12-14", "run-1/take-02");
        let dir = crate::footage::filed(&app, day, take, "").unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mosaic.json"), "{}").unwrap();
        let r = Router::new()
            .route("/t", post(super::super::create))
            .route("/t/{id}", get(super::super::one).put(super::super::put))
            .route("/t/{id}/export", post(super::super::export))
            .with_state(app.clone());
        let call = |method: &str, uri: &str, body: Option<serde_json::Value>| {
            let req = Request::builder().method(method).uri(uri);
            let req = match body {
                Some(b) => req
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(b.to_string())),
                None => req.body(Body::empty()),
            }
            .unwrap();
            let r = r.clone();
            async move {
                let resp = r.oneshot(req).await.unwrap();
                let status = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let v = serde_json::from_slice(&bytes)
                    .unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)));
                (status, v)
            }
        };
        let (_, t) = call("POST", "/t", Some(json!({ "name": "Shared" }))).await;
        let at = format!("/t/{}", t["id"].as_str().unwrap());
        let (phone, other) = ("e".repeat(40), "f".repeat(40));
        let from = json!({ "take": { "day": day, "take": take, "size": "half" } });
        let mut shared = t.clone();
        shared["items"] = json!([
            { "key": phone, "in_s": 0.0, "out_s": 1.0, "from": from },
            { "key": other, "in_s": 0.0, "out_s": 1.0, "from": { "device": "iPhone" } },
        ]);
        shared["audio"] = json!([{ "key": phone, "in_s": 0.0, "out_s": 0.5, "at_s": 0.0 }]);
        let (s, kept) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK, "{kept}");
        let (_, got) = call("GET", &at, None).await;
        assert_eq!(got["pending"], json!([phone]));
        assert_eq!(got["missing"], json!([other]));
        let (s, why) = call("POST", &format!("{at}/export"), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let why = why.as_str().unwrap().to_string();
        assert!(why.contains(&other) && !why.contains(&phone), "{why}");

        // Only the pending clip: one job, whose develop can't be made here (no worker), saying which clip.
        shared["items"].as_array_mut().unwrap().pop();
        let (s, kept) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK, "{kept}");
        let ended = |id: String| {
            let app = app.clone();
            async move {
                let job = crate::export::job_for(&app, &id).unwrap();
                for _ in 0..400 {
                    if let Some((kind, data)) = job.last()
                        && (kind == "done" || kind == "failed")
                    {
                        return (kind, data);
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                panic!("the job didn't end");
            }
        };
        let (s, started) = call("POST", &format!("{at}/export"), None).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{started}");
        let (kind, data) = ended(started["jobId"].as_str().unwrap().into()).await;
        assert_eq!(kind, "failed");
        let why = data["message"].as_str().unwrap();
        assert!(
            why.starts_with(
                "The clip of take run-1/take-02 (2026-12-14) couldn't be developed here: "
            ),
            "{why}"
        );
        assert!(!takes::developing(&dir), "the take is free again");

        // The take's half-size film developed before: taken, the cut a frame past it brought to its end, so the
        // export goes on to the worker (none here); a cut further refused, saying so.
        let film = dir.join("developed-half.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=160x90:rate=10:duration=1"])
            .args(["-c:v", "libsvtav1", "-preset", "12", "-pix_fmt", "yuv420p"])
            .args([
                "-color_primaries",
                "bt709",
                "-color_trc",
                "bt709",
                "-colorspace",
                "bt709",
            ])
            .arg(&film)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            return eprintln!("skipping the rest: no ffmpeg with SVT-AV1");
        }
        shared["items"][0]["out_s"] = json!(1.05);
        let (s, _) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK);
        let (_, started) = call("POST", &format!("{at}/export"), None).await;
        let id = started["jobId"].as_str().unwrap().to_string();
        let (kind, data) = ended(id.clone()).await;
        assert_eq!(kind, "failed");
        let why = data["message"].as_str().unwrap();
        assert!(
            why.contains("/v1/video/timeline") && !why.contains("developed here"),
            "it reached the worker's export: {why}"
        );
        // The device's own edit of its film, given with the export: the server's film is exported with it.
        let (_, started) = call(
            "POST",
            &format!("{at}/export"),
            Some(json!({ "edits": { phone.clone(): { "muted": true } } })),
        )
        .await;
        let (kind, _) = ended(started["jobId"].as_str().unwrap().into()).await;
        assert_eq!(kind, "failed");
        let last = sent.lock().unwrap().last().cloned().unwrap();
        assert_eq!(last["clips"][0]["edit"]["muted"], true, "{last}");
        let (s, why) = call(
            "POST",
            &format!("{at}/export"),
            Some(json!({ "edits": { phone.clone(): { "steady": "shaky" } } })),
        )
        .await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{why}");
        shared["items"][0]["out_s"] = json!(1.5);
        let (s, _) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK);
        let (_, started) = call("POST", &format!("{at}/export"), None).await;
        let (kind, data) = ended(started["jobId"].as_str().unwrap().into()).await;
        assert_eq!(kind, "failed");
        assert_eq!(
            data["message"],
            "The clip of take run-1/take-02 (2026-12-14), developed here, is 1.000 s long: the timeline cuts it \
             from 0.000 s to 1.500 s."
        );
        assert_eq!(data["retryable"], false);
        let (_, got) = call("GET", &at, None).await;
        assert_eq!(
            got["timeline"]["items"][0]["key"], phone,
            "the timeline kept is the device's"
        );
        assert_eq!(got["pending"], json!([phone]));

        // A video overlay of the device's film: pending as an item is, and sent to the worker with the server's film,
        // the clip's edit, and where and how it lies.
        shared["items"][0]["out_s"] = json!(1.0);
        shared["overlays"] = json!([{ "id": "o1", "key": phone, "in_s": 0.25, "out_s": 0.75, "at_s": 0.5, "lane": 0,
            "opacity": 0.5, "transform": { "scale": 0.5 }, "from": from }]);
        let (s, _) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK);
        let (_, started) = call(
            "POST",
            &format!("{at}/export"),
            Some(json!({ "edits": { phone.clone(): { "volumeDb": -6.0 } } })),
        )
        .await;
        let (kind, data) = ended(started["jobId"].as_str().unwrap().into()).await;
        assert_eq!(kind, "failed");
        assert!(
            data["message"]
                .as_str()
                .unwrap()
                .contains("/v1/video/timeline")
        );
        let last = sent.lock().unwrap().last().cloned().unwrap();
        let o = &last["overlays"][0];
        let film_key = &last["clips"][0]["clip"]["key"];
        assert_ne!(film_key, &json!(phone));
        assert_eq!((&o["key"], &o["clip"]["key"]), (film_key, film_key), "{o}");
        assert_eq!(
            (
                &o["kind"],
                &o["in_s"],
                &o["at_s"],
                &o["lane"],
                &o["opacity"]
            ),
            (
                &json!("video"),
                &json!(0.25),
                &json!(0.5),
                &json!(0),
                &json!(0.5)
            )
        );
        assert_eq!(o["transform"]["scale"], 0.5);
        assert_eq!(
            o["edit"]["volumeDb"], -6.0,
            "the device's own edit of its film"
        );
        assert!(
            o["path"].as_str().unwrap().ends_with("developed-half.mp4"),
            "{o}"
        );

        // A picture over it: never here yet, so missing, and the export refused naming it.
        let picture = "c".repeat(40);
        shared["overlays"].as_array_mut().unwrap().push(
            json!({ "id": "o2", "kind": "picture", "key": picture, "out_s": 2.0, "lane": 1 }),
        );
        let (s, _) = call("PUT", &at, Some(shared.clone())).await;
        assert_eq!(s, StatusCode::OK);
        let (_, got) = call("GET", &at, None).await;
        assert_eq!(got["missing"], json!([picture]));
        assert_eq!(got["pending"], json!([phone]));
        let (s, why) = call("POST", &format!("{at}/export"), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        assert_eq!(
            why,
            json!(format!(
                "This server hasn't the clips {picture}: send them from the device that holds them."
            ))
        );
    }
}
