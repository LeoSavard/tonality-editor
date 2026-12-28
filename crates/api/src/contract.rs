// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The contract with the phone (docs/PEER.md, "The rule"; contract/README.md), as tests.
//!
//! - `contract/phone/` holds the phone's examples, copied by `dev/peer --contract`. The timeline with every field
//!   the phone writes is read here, kept through a save and a read by the routes the phone calls, named by the
//!   summary's words and accepted by the export.
//! - `contract/server/` holds this server's examples: each answer of a device route the phone reads, as these tests
//!   get it. A difference from the stored file fails (ids, times and heads aside); `TONALITY_CONTRACT_WRITE=1` writes
//!   them again, the phone's convention (`TONALITE_CONTRACT_WRITE`), for a change the phone has been told about.

use crate::App;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;

fn contract_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")
}

/// A server with a videos folder, an editing folder and a photo folder holding one subfolder, its routes as
/// `crate::router` mounts them, and a phone paired with its library open.
struct Server {
    tmp: tempfile::TempDir,
    routes: Router,
    app: Arc<App>,
    token: String,
}

async fn server() -> Server {
    server_with(None).await
}

/// `server`, its worker at `worker` where one is given.
async fn server_with(worker: Option<String>) -> Server {
    let tmp = tempfile::tempdir().unwrap();
    let (photos, editing, videos, web) = (
        tmp.path().join("photos"),
        tmp.path().join("editing"),
        tmp.path().join("videos"),
        tmp.path().join("web"),
    );
    for d in [&photos.join("2026"), &editing, &videos, &web] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(web.join("index.html"), "<!doctype html>").unwrap();
    let mut config = crate::config::Config::default();
    config.server.state_dir = tmp.path().join("state");
    if let Some(url) = worker {
        config.server.worker_url = url;
        config.server.cache_dir = tmp.path().join("cache");
    }
    config.devices.videos = Some(videos);
    config.devices.videos_reserve = 0;
    config
        .roots
        .push(crate::config::Root::new("Photos", &photos));
    config.roots.push(crate::config::Root {
        intake: true,
        intake_limit: 0,
        template: "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into(),
        ..crate::config::Root::new("Editing", &editing)
    });
    let app = App::new(config).unwrap();
    let routes = crate::router(app.clone(), crate::web_dir(&web));
    let mut s = Server {
        tmp,
        routes,
        app,
        token: String::new(),
    };
    let (_, pairing) = s.call("POST", "/api/devices/pairings", None, false).await;
    let (status, paired) = s
        .call(
            "POST",
            crate::devices::PAIR,
            Some(json!({ "code": pairing["code"], "name": "Contract phone" })),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{paired}");
    s.token = paired["token"].as_str().unwrap().to_string();
    let id = paired["deviceId"].as_str().unwrap().to_string();
    let (status, _) = s
        .call(
            "PUT",
            &format!("/api/devices/{id}/grants"),
            Some(json!({ "library": true })),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    s
}

impl Server {
    /// A request as the phone sends it (`device`: with its token, through a proxy that says https) or as the
    /// browser does; its status and JSON answer (`null` where it has none).
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        device: bool,
    ) -> (StatusCode, Value) {
        self.send(
            method,
            path,
            body.map(|b| ("application/json", b.to_string().into_bytes())),
            &[],
            device,
        )
        .await
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, Vec<u8>)>,
        headers: &[(&str, &str)],
        device: bool,
    ) -> (StatusCode, Value) {
        let mut r = Request::builder()
            .method(method)
            .uri(path)
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", "203.0.113.7");
        if device {
            r = r.header(header::AUTHORIZATION, format!("Bearer {}", self.token));
        }
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        let req = match body {
            Some((kind, bytes)) => r
                .header(header::CONTENT_TYPE, kind)
                .header(header::CONTENT_LENGTH, bytes.len())
                .body(Body::from(bytes)),
            None => r.body(Body::empty()),
        }
        .unwrap();
        let resp = self.routes.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                if bytes.is_empty() {
                    Value::Null
                } else {
                    json!({ "text": String::from_utf8_lossy(&bytes) })
                }
            }),
        )
    }

    /// The phone's event stream, open: what it hears is read frame by frame.
    async fn stream(&self) -> crate::events::testing::Frames {
        let req = Request::builder()
            .method("GET")
            .uri("/api/device/library/events")
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-for", "203.0.113.7")
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .body(Body::empty())
            .unwrap();
        crate::events::testing::Frames::of(self.routes.clone().oneshot(req).await.unwrap())
    }

    /// A photo in the photo folder, opened: its key, as the routes name it.
    async fn photo(&self, name: &str) -> String {
        let path = self.tmp.path().join("photos/2026").join(name);
        std::fs::write(&path, b"raw").unwrap();
        let key = "0123456789abcdef0123456789abcdef01234567".to_string();
        self.app
            .store
            .put(
                "assets",
                &key,
                &crate::AssetRecord {
                    path,
                    file_name: name.into(),
                },
            )
            .await
            .unwrap();
        key
    }

    /// A timeline made by the phone and saved as `t` (its own id given it): the answer to the save, and the
    /// timeline's id.
    async fn save_timeline(&self, t: &Value) -> (Value, String) {
        let at = "/api/device/library/video/timelines";
        let (status, made) = self
            .call("POST", at, Some(json!({ "name": "Contract" })), true)
            .await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        let id = made["id"].as_str().unwrap().to_string();
        let one = format!("{at}/{id}");
        let (_, got) = self.call("GET", &one, None, true).await;
        let head = got["head"].as_str().unwrap().to_string();
        let mut t = t.clone();
        t["id"] = json!(id);
        let (status, saved) = self
            .send(
                "PUT",
                &one,
                Some(("application/json", t.to_string().into_bytes())),
                &[("if-match", &format!("\"{head}\""))],
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        (saved, id)
    }
}

// ---------- the phone's examples

/// Every field of `want` is in `got` with the same value, `skip` aside; `got` may have more. Numbers are compared
/// as numbers (1 and 1.0 alike). The differences, each with its path.
fn kept(want: &Value, got: &Value, at: &str, skip: &[&str], out: &mut Vec<String>) {
    match (want, got) {
        (Value::Object(w), Value::Object(g)) => {
            for (k, v) in w {
                if skip.contains(&k.as_str()) {
                    continue;
                }
                match g.get(k) {
                    Some(gv) => kept(v, gv, &format!("{at}.{k}"), skip, out),
                    None => out.push(format!("{at}.{k}: gone")),
                }
            }
        }
        (Value::Array(w), Value::Array(g)) => {
            if w.len() != g.len() {
                out.push(format!("{at}: {} items, now {}", w.len(), g.len()));
                return;
            }
            for (i, (a, b)) in w.iter().zip(g).enumerate() {
                kept(a, b, &format!("{at}[{i}]"), skip, out);
            }
        }
        (Value::Number(a), Value::Number(b)) => {
            if (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() > 1e-9 {
                out.push(format!("{at}: {a}, now {b}"));
            }
        }
        (a, b) if a != b => out.push(format!("{at}: {a}, now {b}")),
        _ => {}
    }
}

/// The clips and pictures `t` names, made up as a server holding them would know them: long enough for every cut,
/// in a colour the export renders.
fn held(
    t: &tonality_video::timeline::Timeline,
) -> (
    BTreeMap<String, tonality_video::media::Clip>,
    BTreeMap<String, PathBuf>,
) {
    let (mut clips, mut pictures) = (BTreeMap::new(), BTreeMap::new());
    for key in t.picture_keys() {
        pictures.insert(key.clone(), PathBuf::from(format!("/pictures/{key}.heic")));
    }
    let overlays = tonality_video::overlay::of(t);
    let keys = t
        .items
        .iter()
        .filter(|i| !i.is_picture())
        .map(|i| i.key.clone())
        .chain(t.audio.iter().map(|s| s.key.clone()))
        .chain(
            overlays
                .iter()
                .filter(|o| o.kind == tonality_video::overlay::Kind::Video)
                .map(|o| o.key.clone()),
        );
    for key in keys {
        let clip: tonality_video::media::Clip = serde_json::from_value(json!({
            "key": key, "rel": format!("day/{key}.mov"), "root": 0, "name": format!("{key}.mov"), "size": 1,
            "duration": 3600.0, "width": 1920, "height": 1080, "fpsNum": 30, "fpsDen": 1, "codec": "hevc",
            "codecTag": "hvc1", "bits": 10, "fullRange": false, "colour": "hlg", "rotation": 0, "upright": 0,
            "hasAudio": true, "probed": 1,
            "tags": { "orientation": "landscape", "resolution": "1080p", "rate": "30", "length": "long", "colour": "HLG" }
        }))
        .unwrap();
        clips.insert(key, clip);
    }
    (clips, pictures)
}

/// The phone's timeline with every field it writes (`contract/phone/timeline-everything.json`): read by the
/// server's timeline and overlay readers, kept field for field through the phone's save and read, named by the
/// summary's words, and accepted by the export. Skipped, saying so, until the phone's examples are copied here.
#[tokio::test]
async fn the_phones_timeline_is_read_kept_named_and_exported() {
    let path = contract_dir().join("phone/timeline-everything.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!(
            "skipped: no {} yet (dev/peer --contract copies the phone's examples)",
            path.display()
        );
        return;
    };
    let phone: Value = serde_json::from_str(&text).unwrap();
    // The phone's file may hold the timeline alone or as the phone sends it.
    let phone = phone.get("timeline").cloned().unwrap_or(phone);
    let t: tonality_video::timeline::Timeline = serde_json::from_value(phone.clone())
        .unwrap_or_else(|e| panic!("the server can't read the phone's timeline: {e}"));
    let overlays = tonality_video::overlay::of(&t);
    if let Some(listed) = phone.get("overlays").and_then(Value::as_array) {
        assert_eq!(
            overlays.len(),
            listed.len(),
            "every overlay of the phone's is read"
        );
    }
    for o in &overlays {
        if o.kind == tonality_video::overlay::Kind::Title {
            assert!(o.title().is_some());
        }
    }

    // Kept: saved and read back by the phone's own routes, every field it wrote as it wrote it.
    let s = server().await;
    let (_, id) = s.save_timeline(&phone).await;
    let (status, got) = s
        .call(
            "GET",
            &format!("/api/device/library/video/timelines/{id}"),
            None,
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let mut lost = Vec::new();
    // A grade is compared as the edit it reads as: the server writes a zero it reads back as zero as nothing
    // (`saturation`, `vibrance`, `tone.gamutMap`), so the phone reads an absent field there as 0.
    kept(
        &phone,
        &got["timeline"],
        "timeline",
        &["id", "updated", "grade"],
        &mut lost,
    );
    let grades = |t: &Value| -> Vec<Option<tonality_color::EditParams>> {
        let mut out = Vec::new();
        for list in ["items", "overlays"] {
            for x in t[list].as_array().into_iter().flatten() {
                out.push(
                    x.get("grade")
                        .map(|g| serde_json::from_value(g.clone()).unwrap()),
                );
            }
        }
        out
    };
    if grades(&phone) != grades(&got["timeline"]) {
        lost.push("a grade reads differently".into());
    }
    assert!(
        lost.is_empty(),
        "the save lost or changed the phone's fields:\n{}",
        lost.join("\n")
    );

    // Named: the summary's words for the phone's timeline made from an empty one, and back.
    let empty = tonality_video::timeline::Timeline {
        items: Vec::new(),
        audio: Vec::new(),
        other: serde_json::Map::new(),
        ..t.clone()
    };
    for words in [
        tonality_video::timeline::summary(&empty, &t),
        tonality_video::timeline::summary(&t, &empty),
    ] {
        assert!(!words.trim().is_empty());
    }

    // Exported: everything it names held here, the export takes it as it is.
    let (clips, pictures) = held(&t);
    let body = crate::video::timelines::prepare(
        &s.app,
        &t,
        &clips,
        &BTreeMap::new(),
        &pictures,
        tonality_video::ffmpeg::Codec::Av1,
    )
    .unwrap_or_else(|(status, why)| panic!("the export refused it ({status}): {why}"));
    assert_eq!(
        body["overlays"].as_array().map_or(0, Vec::len),
        overlays.len(),
        "every overlay goes to the worker"
    );
}

// ---------- the server's examples

/// Keys whose values change from run to run: tokens, times, heads and the disk's room. An `id` varies only where the
/// server made it (a timeline's, a job's, a device's): the phone's ids for its items are kept as they are.
const VOLATILE: &[&str] = &[
    "deviceId",
    "token",
    "code",
    "head",
    "node",
    "parent",
    "parents",
    "plan",
    "jobId",
    // Who sent a panorama: the device's id.
    "owner",
    "created",
    "updated",
    "pairedAt",
    "lastUsed",
    "expires",
    "free",
    "left",
    // What a build has: its version and modules, which differ between the builds the tests run in.
    "version",
    "revision",
    "modules",
    // The encoders this machine's ffmpeg has: HEVC where a GPU encodes it, AV1 everywhere.
    "codecs",
    "freeGb",
    "available",
    "room",
];

/// `v` with what changes from run to run put aside: volatile keys' values, the test's own folder in a path, and a
/// timeline's id where it names a file.
fn steady(v: &Value, tmp: &str) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| {
                    let made_here = k == "id"
                        && x.as_str().is_some_and(|s| {
                            (s.len() >= 12 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                                || (s.len() > 8
                                    && s.starts_with('p')
                                    && s[1..].bytes().all(|b| b.is_ascii_digit()))
                        });
                    let x = if made_here || VOLATILE.contains(&k.as_str()) && !x.is_null() {
                        json!("<varies>")
                    } else {
                        steady(x, tmp)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| steady(x, tmp)).collect()),
        Value::String(s) if s.contains(tmp) => json!(s.replace(tmp, "<tmp>")),
        Value::String(s)
            if s.starts_with('p') && s[1..].bytes().all(|b| b.is_ascii_digit()) && s.len() > 8 =>
        {
            json!("<timeline id>")
        }
        Value::String(s) if s.contains("/timelines/p") => {
            let re = s
                .split('/')
                .map(|p| {
                    if p.starts_with('p')
                        && p.len() > 8
                        && p[1..].bytes().all(|b| b.is_ascii_digit())
                    {
                        "<timeline id>"
                    } else {
                        p
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            json!(re)
        }
        _ => v.clone(),
    }
}

/// The stored example `name` is `answer`, run-to-run values aside; written instead with
/// `TONALITY_CONTRACT_WRITE=1`. The differences, or nothing.
fn example(name: &str, answer: &Value, tmp: &Path, out: &mut Vec<String>) {
    let path = contract_dir().join("server").join(format!("{name}.json"));
    let now = steady(answer, &tmp.to_string_lossy());
    if std::env::var_os("TONALITY_CONTRACT_WRITE").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
        return;
    }
    let Ok(text) = std::fs::read_to_string(&path) else {
        out.push(format!(
            "{name}: no {} (TONALITY_CONTRACT_WRITE=1 writes it)",
            path.display()
        ));
        return;
    };
    let stored: Value = serde_json::from_str(&text).unwrap();
    if stored != now {
        let mut d = Vec::new();
        kept(&stored, &now, name, &[], &mut d);
        kept(&now, &stored, &format!("{name} (new)"), &[], &mut d);
        out.push(format!(
            "{name} differs from contract/server/{name}.json:\n  {}",
            d.join("\n  ")
        ));
    }
}

/// A timeline with every field this server writes and reads: storyline clips with a grade, a speed, fades, a
/// transform, a sound apart, a level of its own (`gain_db`, `muted`) and a picture; a separated sound; a video with a
/// grade of its own, a picture and a title over the storyline;
/// the phone's export settings.
fn server_timeline() -> Value {
    let (a, b, p) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
    json!({
        "name": "Everything", "width": 1920, "height": 1080, "fps_num": 30, "fps_den": 1,
        "fill": true, "video_codec": "hevc", "video_mbps": 50, "audio_codec": "aac", "audio_kbps": 256,
        "audio_sample_rate": 48000, "colour_space": "rec2100-hlg",
        "items": [
            { "id": "i1", "key": a, "in_s": 0.5, "out_s": 4.0, "speed": 2.0, "fade_in": 0.5,
              "grade": { "processVersion": 12, "exposure": { "ev": 0.5 } },
              "transform": { "x": 0.1, "y": -0.05, "scale": 1.2, "rotation": 3.0 } },
            { "id": "i2", "key": b, "in_s": 0.0, "out_s": 3.0, "fade_out": 1.0, "sound_apart": true, "gain_db": -6.0 },
            { "id": "i3", "kind": "picture", "key": p, "in_s": 0.0, "out_s": 2.0 }
        ],
        "audio": [ { "id": "s1", "key": b, "in_s": 0.0, "out_s": 3.0, "at_s": 1.75, "gain_db": -6.0, "muted": true } ],
        "overlays": [
            { "id": "o1", "kind": "video", "key": a, "in_s": 1.0, "out_s": 2.5, "at_s": 0.5, "lane": 1,
              "speed": 0.5, "opacity": 0.8, "fade_in": 0.25, "gain_db": 3.5,
              "grade": { "processVersion": 14, "exposure": { "ev": -0.3 }, "saturation": -40 },
              "transform": { "x": 0.3, "y": 0.2, "scale": 0.4 } },
            { "id": "o2", "kind": "picture", "key": p, "in_s": 0.0, "out_s": 2.0, "at_s": 1.0, "lane": -1 },
            { "id": "o3", "kind": "title", "key": "title", "in_s": 0.0, "out_s": 2.0, "at_s": 0.0, "lane": 2,
              "title": { "text": "Everything", "style": "lower-third", "size": 0.07, "colour": "#ffe08a",
                         "box": true, "bold": true, "align": "leading" } }
        ]
    })
}

/// The answers the phone reads, as `contract/server/` keeps them: a timeline with every field the server writes,
/// its history and exports, the device's capabilities, where each kind goes (the storage settings), a photo's save as the event stream tells it, Recent with each
/// photo's last edit, the library's folders and a folder's list, a computer's folder planned, and a picture imported.
#[tokio::test]
async fn the_servers_answers_are_its_examples() {
    let s = server().await;
    let tmp = s.tmp.path().to_path_buf();
    let mut out = Vec::new();
    let (saved, id) = s.save_timeline(&server_timeline()).await;
    example("timeline-save", &saved, &tmp, &mut out);
    let at = format!("/api/device/library/video/timelines/{id}");
    let (_, got) = s.call("GET", &at, None, true).await;
    example("timeline-everything", &got, &tmp, &mut out);
    let (_, list) = s
        .call("GET", "/api/device/library/video/timelines", None, true)
        .await;
    example("timelines", &list, &tmp, &mut out);
    let (_, history) = s.call("GET", &format!("{at}/history"), None, true).await;
    example("timeline-history", &history, &tmp, &mut out);
    let (_, exports) = s.call("GET", &format!("{at}/exports"), None, true).await;
    example("timeline-exports", &exports, &tmp, &mut out);
    let (_, caps) = s.call("GET", "/api/device/capabilities", None, true).await;
    example("capabilities", &caps, &tmp, &mut out);
    // Where each kind goes on this server, as the phone shows it before it sends (docs/DEVICES.md, "Where files
    // go"): the configuration's, for a day of its own so the example holds.
    let (status, storage) = s
        .call("GET", "/api/device/storage?day=2026-12-26", None, true)
        .await;
    assert_eq!(status, StatusCode::OK, "{storage}");
    example("device-storage", &storage, &tmp, &mut out);
    // A photo saved, as the stream tells the phone of it (docs/DEVICES.md, "The event stream"): the `edit` event.
    let key = s.photo("DSC_0001.NEF").await;
    let mut heard = s.stream().await;
    let ready = heard.next(std::time::Duration::from_secs(5)).await.unwrap();
    assert_eq!(ready.event, "ready");
    let mut edit = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
    edit["exposure"]["ev"] = json!(0.5);
    let (status, saved) = s
        .call(
            "PUT",
            &format!("/api/device/library/assets/{key}/edit"),
            Some(json!({ "edit": edit, "base": "original" })),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let event = heard.next(std::time::Duration::from_secs(5)).await.unwrap();
    assert_eq!(event.event, "edit");
    assert_eq!(event.data["head"], saved["head"]);
    let mut data = event.data.clone();
    data["at"] = json!("<varies>");
    example("event-edit", &data, &tmp, &mut out);
    // Recent as the phone reads it (docs/DEVICES.md, "Recent"): that photo, saved by this phone; one saved in the
    // browser; one never edited.
    let (web_key, plain_key) = ("1".repeat(40), "2".repeat(40));
    for (k, name) in [(&web_key, "DSC_0002.NEF"), (&plain_key, "DSC_0003.NEF")] {
        let path = tmp.join("photos/2026").join(name);
        std::fs::write(&path, b"raw").unwrap();
        let rec = crate::AssetRecord {
            path,
            file_name: name.into(),
        };
        s.app.store.put("assets", k, &rec).await.unwrap();
    }
    let (status, saved) = s
        .call(
            "PUT",
            &format!("/api/assets/{web_key}/edit"),
            Some(json!({ "edit": edit, "base": "original" })),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let recent: Vec<crate::RecentItem> = [
        (&key, "DSC_0001.NEF"),
        (&web_key, "DSC_0002.NEF"),
        (&plain_key, "DSC_0003.NEF"),
    ]
    .into_iter()
    .map(|(k, n)| crate::RecentItem {
        asset_key: k.clone(),
        file_name: n.into(),
        opened_at: tonality_xmp::utc_now(),
    })
    .collect();
    s.app
        .store
        .update(
            "desk",
            &crate::person::id(),
            |found: Option<crate::Desk>| crate::Desk {
                recent: recent.clone(),
                ..found.unwrap_or_default()
            },
        )
        .await
        .unwrap();
    let (_, mut recent) = s
        .call("GET", "/api/device/library/recent", None, true)
        .await;
    for e in recent.as_array_mut().unwrap() {
        e["openedAt"] = json!("<varies>");
        if let Some(l) = e.get_mut("lastEdit") {
            l["at"] = json!("<varies>");
        }
    }
    example("device-recent", &recent, &tmp, &mut out);
    let (_, folders) = s
        .call("GET", "/api/device/library/folders", None, true)
        .await;
    example("library-folders", &folders, &tmp, &mut out);
    let (_, listed) = s
        .call("GET", "/api/device/library/folders/0/list", None, true)
        .await;
    example("library-folder-list", &listed, &tmp, &mut out);
    let (status, plan) = s
        .call(
            "POST",
            "/api/push/plan",
            Some(json!({ "files": [
                { "path": "CARD/DCIM/100TEST/DSC_0001.NEF", "size": 4096, "modified": 1_796_000_000_000i64, "day": "2026-12-01" },
                { "path": "CARD/PRIVATE/M4ROOT/CLIP/C0001.MP4", "size": 8192, "modified": 1_796_000_000_000i64, "day": "2026-12-01" }
            ] })),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    example("push-plan", &plan, &tmp, &mut out);
    let picture: Vec<u8> = (0..40_000u32).map(|i| (i * 13 % 251) as u8).collect();
    let (status, imported) = s
        .send(
            "POST",
            "/api/video/imports?name=contract.jpg&day=2026-12-01",
            Some(("image/jpeg", picture)),
            &[],
            false,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    example("import", &imported, &tmp, &mut out);
    let (sent, panorama) = s.send_panorama().await;
    example("push-plan-panorama", &sent, &tmp, &mut out);
    example("panorama", &panorama, &tmp, &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// The ranges the server keeps a saved edit's values to (DESIGN.md §4, "Values kept to their range";
/// `tonality_color::ranges::RANGES`), for the phone to keep its own to (docs/PEER.md S-75): `edit-ranges.json`. Then a
/// device's save of an edit with values outside them — a saturation of 1e308, a turn of 90, a layer's exposure of 9 —
/// and inside them to the bit: the answer names each one kept in `clamped`, its `edit` holding what was kept, and a
/// save with none outside has no `clamped` and its numbers as sent: `edit-clamped.json`.
#[tokio::test]
async fn the_edit_ranges_and_a_clamped_save_are_their_examples() {
    let s = server().await;
    let tmp = s.tmp.path().to_path_buf();
    let mut out = Vec::new();
    example(
        "edit-ranges",
        &json!({ "ranges": tonality_color::ranges::as_json() }),
        &tmp,
        &mut out,
    );
    let key = s.photo("DSC_0001.NEF").await;
    let mut edit = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
    edit["saturation"] = json!(1e308);
    edit["exposure"]["ev"] = json!(0.123_456_789_012_345_67);
    edit["geometry"] = json!({ "rotate": 90, "flip": false, "angle": 2.5, "vertical": 0.0, "horizontal": 0.0,
        "aspect": 0.0, "crop": { "left": 0.0, "top": 0.0, "right": 1.0, "bottom": 1.0 }, "ratio": 0.0 });
    edit["masks"] = json!([{ "mask": "brush", "exposure": 9.0, "contrast": -12.5 }]);
    let at = format!("/api/device/library/assets/{key}/edit");
    let (status, saved) = s
        .call(
            "PUT",
            &at,
            Some(json!({ "edit": edit, "base": "original" })),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        saved["clamped"],
        json!(["saturation", "geometry.rotate", "masks[0].exposure"])
    );
    let kept = &saved["edit"];
    assert_eq!(
        (
            &kept["saturation"],
            &kept["geometry"]["rotate"],
            &kept["masks"][0]["exposure"]
        ),
        (&json!(100.0), &json!(2), &json!(4.0))
    );
    // Inside its range, a number is the one sent, to the bit.
    assert_eq!(kept["exposure"]["ev"], edit["exposure"]["ev"]);
    assert_eq!(kept["masks"][0]["contrast"], json!(-12.5));
    example("edit-clamped", &saved, &tmp, &mut out);
    let (status, again) = s
        .call(
            "PUT",
            &at,
            Some(json!({ "edit": kept, "base": saved["head"] })),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert!(again.get("clamped").is_none(), "{again}");
    assert_eq!(again["edit"], *kept);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A camera's card as the Send footage tool lists it (`tonality-send`, docs/SEND.md): two photos, one with its `.XMP`,
/// a clip with Sony's `M01.XML`, the card's index and a thumbnail, a hidden file and a note. Planned through the
/// device's route, by a token with the library open, it is the browser's plan of the same card, file for file; the
/// answer is its example.
#[tokio::test]
async fn the_tools_plan_is_the_browsers() {
    let s = server().await;
    let tmp = s.tmp.path().to_path_buf();
    let at = |path: &str, size: u64| json!({ "path": format!("NIKON D850/{path}"), "size": size, "modified": 1_796_000_000_000i64, "day": "2026-12-01" });
    let card = json!({ "files": [
        at("DCIM/100NIKON/DSC_0001.NEF", 4096),
        at("DCIM/100NIKON/DSC_0001.XMP", 200),
        at("DCIM/100NIKON/DSC_0002.JPG", 2048),
        at("DCIM/100NIKON/._DSC_0001.NEF", 4096),
        at("PRIVATE/M4ROOT/CLIP/C0001.MP4", 8192),
        at("PRIVATE/M4ROOT/CLIP/C0001M01.XML", 300),
        at("PRIVATE/M4ROOT/MEDIAPRO.XML", 500),
        at("PRIVATE/M4ROOT/THMBNL/C0001T01.JPG", 100),
        at("notes.txt", 12),
    ] });
    let (status, browser) = s
        .call("POST", "/api/push/plan", Some(card.clone()), false)
        .await;
    assert_eq!(status, StatusCode::OK, "{browser}");
    let (status, tool) = s
        .call("POST", "/api/device/push/plan", Some(card), true)
        .await;
    assert_eq!(status, StatusCode::OK, "{tool}");
    for k in ["files", "counts", "bytes", "piece"] {
        assert_eq!(browser[k], tool[k], "{k}");
    }
    assert_ne!(browser["plan"], tool["plan"]);
    assert_eq!(tool["counts"]["photos"], 2);
    assert_eq!(tool["counts"]["videos"], 1);
    assert_eq!(tool["counts"]["sidecars"], 2);
    assert_eq!(tool["counts"]["skipped"], 3);
    assert_eq!(tool["counts"]["unreadable"], 1);
    // A plan is its maker's: the browser's isn't the device's to send from.
    let (status, _) = s
        .call(
            "POST",
            "/api/device/push/uploads",
            Some(
                json!({ "plan": browser["plan"], "path": "NIKON D850/DCIM/100NIKON/DSC_0001.NEF" }),
            ),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut out = vec![];
    example("push-plan-card", &tool, &tmp, &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A package merged on arrival by a worker (a stand-in: `panoramas::tests::worker`), then asked for larger: the
/// package as library mode gives it, with every way where it stands (the first and the larger made, each a photo
/// with its key; this server's own on offer, with what it needs), and what the capabilities say of panoramas where
/// the worker merges them.
#[tokio::test]
async fn a_panoramas_ways_are_their_example() {
    use crate::panoramas::tests::{Does, offered, worker};
    let does = Arc::new(std::sync::Mutex::new(Does::Writes));
    let offers = Arc::new(std::sync::Mutex::new(offered()));
    let s = server_with(Some(worker(does, offers).await)).await;
    let tmp = s.tmp.path().to_path_buf();
    let pano = "pano-20261220-161616";
    let at = format!("/api/device/library/panoramas/{pano}");
    let way = |v: &Value, name: &str| {
        v["ways"]
            .as_array()
            .and_then(|w| w.iter().find(|w| w["way"] == name))
            .cloned()
            .unwrap_or(Value::Null)
    };
    s.send_package(pano, "arrival").await;
    let mut got = Value::Null;
    for step in ["phone", "larger"] {
        if step != "phone" {
            let (status, asked) = s
                .call(
                    "POST",
                    &format!("{at}/merge"),
                    Some(json!({ "way": step })),
                    true,
                )
                .await;
            assert_eq!(status, StatusCode::ACCEPTED, "{asked}");
        }
        for _ in 0..400 {
            let (status, v) = s.call("GET", &at, None, true).await;
            assert_eq!(status, StatusCode::OK, "{v}");
            got = v;
            if way(&got, step)["state"] == "merged" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(way(&got, step)["state"], "merged", "{got}");
    }
    assert_eq!(got["state"], "merged", "{got}");
    assert_eq!(way(&got, "server")["state"], "offered", "{got}");
    let (status, caps) = s.call("GET", "/api/device/capabilities", None, true).await;
    assert_eq!(status, StatusCode::OK, "{caps}");
    let mut out = vec![];
    example("panorama-ways", &got, &tmp, &mut out);
    example("capabilities-panoramas", &caps["panoramas"], &tmp, &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A `merge.json`: what the first case of `contract/phone/panorama-merge.json` decided.
fn decided() -> Vec<u8> {
    let text = std::fs::read(contract_dir().join("phone/panorama-merge.json")).unwrap();
    let c: Value = serde_json::from_slice(&text).unwrap();
    json!({ "version": 1, "method": c["method"], "notes": [], "solution": c["cases"][0]["solution"] })
        .to_string()
        .into_bytes()
}

/// A package the phone merged, sent as its own picture with what it decided and its record: filed as it is, the
/// frames a merge here would need named as not sent.
#[tokio::test]
async fn a_finished_panorama_is_its_example() {
    use crate::panoramas::tests::{Does, offered, worker};
    let does = Arc::new(std::sync::Mutex::new(Does::Fails));
    let offers = Arc::new(std::sync::Mutex::new(offered()));
    let s = server_with(Some(worker(does, offers).await)).await;
    let tmp = s.tmp.path().to_path_buf();
    let pano = "pano-20261220-171717";
    s.send_names(pano, "arrival", |_| {
        vec![
            format!("merged_{pano}.dng"),
            tonality_merge::stitch::DECIDED_NAME.into(),
            tonality_merge::package::FILE.into(),
        ]
    })
    .await;
    let mut got = Value::Null;
    for _ in 0..400 {
        let (status, v) = s
            .call(
                "GET",
                &format!("/api/device/library/panoramas/{pano}"),
                None,
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{v}");
        got = v;
        if got["state"] == "merged" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(got["state"], "merged", "{got}");
    let mut out = vec![];
    example("panorama-finished", &got, &tmp, &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

impl Server {
    /// The phone's package (`contract/phone/panorama.json`, every file it names made up beside it) sent through the
    /// device's Send footage routes to be merged later: the plan's answer, and the package as library mode gives it.
    async fn send_panorama(&self) -> (Value, Value) {
        let pano = "pano-20261220-101010";
        let plan = self.send_package(pano, "later").await;
        let (status, got) = self
            .call(
                "GET",
                &format!("/api/device/library/panoramas/{pano}"),
                None,
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{got}");
        assert_eq!(got["state"], "ready", "{got}");
        (plan, got)
    }

    /// That package sent whole as `pano`, to be merged on `arrival` or `later`: the plan's answer.
    async fn send_package(&self, pano: &str, merge: &str) -> Value {
        self.send_names(pano, merge, |p| p.files()).await
    }

    /// The files `names` of that package, `merge.json` as the phone's contract has it, the others made up.
    async fn send_names(
        &self,
        pano: &str,
        merge: &str,
        names: impl Fn(&tonality_merge::package::Package) -> Vec<String>,
    ) -> Value {
        let record = std::fs::read(contract_dir().join("phone/panorama.json")).unwrap();
        let package =
            tonality_merge::package::Package::parse(std::str::from_utf8(&record).unwrap()).unwrap();
        let files: Vec<(String, Vec<u8>)> = names(&package)
            .into_iter()
            .map(|f| {
                let bytes = if f == tonality_merge::package::FILE {
                    record.clone()
                } else if f == tonality_merge::stitch::DECIDED_NAME {
                    decided()
                } else {
                    f.as_bytes().to_vec()
                };
                (format!("Tonalité/Shots/{pano}/{f}"), bytes)
            })
            .collect();
        let listed: Vec<Value> = files
            .iter()
            .map(|(p, b)| json!({ "path": p, "size": b.len(), "modified": 1_796_000_000_000i64, "day": "2026-12-20" }))
            .collect();
        let (status, plan) = self
            .call(
                "POST",
                "/api/device/push/plan",
                Some(json!({ "files": listed, "panoramaMerge": merge })),
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{plan}");
        for (path, bytes) in &files {
            let (status, up) = self
                .call(
                    "POST",
                    "/api/device/push/uploads",
                    Some(json!({ "plan": plan["plan"], "path": path })),
                    true,
                )
                .await;
            assert_eq!(status, StatusCode::CREATED, "{path}: {up}");
            let (status, done) = self
                .send(
                    "PATCH",
                    &format!("/api/device/push/uploads/{}", up["id"].as_str().unwrap()),
                    Some(("application/octet-stream", bytes.clone())),
                    &[(crate::footage::OFFSET, "0")],
                    true,
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{path}: {done}");
        }
        plan
    }
}

// ---------- what an edit needs to render (docs/DEVICES.md, "What an edit needs to render")

/// The fixture the render examples are of: a NIKON D5's NEF taken with the AF-S Nikkor 85mm f/1.8G at f/2.8, 1.19 m
/// (`dev/release/fixtures.tsv`), under `TONALITY_FIXTURES`, else `testdata/cache`.
const D5_85: &str = "library/2026/10.October/2026-10-27/cm_5639.NEF";

/// That lens as lensfun's database (CC BY-SA 3.0) publishes it in `slr-nikon.xml`: its distortion, lateral CA and its
/// vignetting at f/2.8. The examples are made from these lines, not from whichever database a machine has fetched,
/// so a newer database doesn't change them.
const NIKKOR_85: &str = r#"<lensdatabase version="2">
    <lens>
        <maker>Nikon</maker>
        <model>Nikon AF-S Nikkor 85mm f/1.8G 179</model>
        <mount>Nikon F AF</mount>
        <cropfactor>1</cropfactor>
        <calibration>
            <distortion model="ptlens" focal="85" a="-0.00079" b="0.00341" c="-0.00179"/>
            <tca model="poly3" focal="85" br="-0.0000076" vr="0.9999780" bb="0.0000002" vb="0.9999216"/>
            <vignetting model="pa" focal="85" aperture="2.8" distance="0.8" k1="-0.2071" k2="0.1819" k3="-0.1763"/>
            <vignetting model="pa" focal="85" aperture="2.8" distance="1.4" k1="-0.2485" k2="0.2698" k3="-0.2543"/>
            <vignetting model="pa" focal="85" aperture="2.8" distance="5" k1="-0.1673" k2="-0.0136" k3="-0.1770"/>
            <vignetting model="pa" focal="85" aperture="2.8" distance="1000" k1="-0.1414" k2="-0.5232" k3="0.1574"/>
        </calibration>
    </lens>
</lensdatabase>"#;

/// The fixture's metadata as the worker reads it (LibRaw, then ExifTool, then lensfun for a file that carries no
/// correction of its own), with the lens above as the whole database. `None`, saying why, without the fixture or
/// ExifTool.
fn d5_85() -> Option<(PathBuf, tonality_raw::RawInfo)> {
    let root = std::env::var_os("TONALITY_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache"));
    let path = root.join(D5_85);
    if !path.is_file() {
        eprintln!("skipped: no {} among the fixtures", path.display());
        return None;
    }
    let mut info = tonality_raw::RawFile::metadata(&path).unwrap();
    tonality_raw::read_extras(&path, &mut info);
    let Some(id) = info.lens_identity.clone() else {
        eprintln!("skipped: no ExifTool, so no lens to correct");
        return None;
    };
    if info.lens_profile.is_none() {
        let mut db = tonality_raw::lensfun::Database::default();
        db.add(NIKKOR_85).unwrap();
        info.lens_profile = db.profile(&info, &id);
    }
    assert!(
        info.lens_profile
            .as_ref()
            .is_some_and(|p| p.id.starts_with("lensfun:")),
        "the D5's NEF carries no correction, and lensfun knows its lens"
    );
    Some((path, info))
}

/// A worker that knows the one photo, `info`, by any path it is given.
async fn worker_of(key: String, info: tonality_raw::RawInfo) -> String {
    let meta = json!({
        "assetKey": key, "fileName": "cm_5639.NEF", "processVersion": tonality_color::params::PROCESS_VERSION,
        "info": info,
    });
    let answer = move || {
        let meta = meta.clone();
        async move { axum::Json(meta) }
    };
    let r = Router::new()
        .route("/v1/ingest", axum::routing::post(answer.clone()))
        .route("/v1/assets/{key}/meta", axum::routing::get(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, r).await });
    url
}

/// A small `.cube`: the identity, two points a side.
const CUBE: &str = "TITLE \"Contract look\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";

/// What an edit needs to render, as `contract/server/` keeps it (docs/DEVICES.md, "What an edit needs to render"): the
/// D5's NEF with the 85 mm, its edit correcting the lens and taking a LUT (`device-render.json`); the same photo in
/// black and white through a stock, its lens correction turned off (`device-render-monochrome.json`); through a
/// colour stock (`device-render-film.json`). The meta names the route; the LUT's `.cube` is served as it was
/// uploaded where the build has the module. Skipped, saying so, without the fixture or ExifTool.
#[tokio::test]
async fn what_an_edit_needs_to_render_is_its_example() {
    let Some((fixture, info)) = d5_85() else {
        return;
    };
    let key = tonality_xmp::sha1_file(&fixture).unwrap();
    let s = server_with(Some(worker_of(key.clone(), info).await)).await;
    let tmp = s.tmp.path().to_path_buf();
    std::fs::copy(&fixture, tmp.join("photos/2026/cm_5639.NEF")).unwrap();
    let luts = tmp.join("state/luts");
    std::fs::create_dir_all(&luts).unwrap();
    let lut_id = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(CUBE))[..16].to_string();
    std::fs::write(luts.join(format!("{lut_id}.cube")), CUBE).unwrap();
    std::fs::write(
        luts.join(format!("{lut_id}.json")),
        json!({ "id": lut_id, "name": "Contract look", "title": "Contract look", "size": 2 })
            .to_string(),
    )
    .unwrap();
    let at = "/api/device/library";
    let (status, opened) = s
        .call(
            "POST",
            &format!("{at}/folders/0/open"),
            Some(json!({ "path": "2026/cm_5639.NEF" })),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    assert_eq!(opened["key"], json!(key));
    let (status, meta) = s
        .call("GET", &format!("{at}/assets/{key}/meta"), None, true)
        .await;
    assert_eq!(status, StatusCode::OK, "{meta}");
    let render = format!("{at}/assets/{key}/render");
    assert_eq!(meta["render"], json!(render), "the meta names the route");
    let mut out = Vec::new();
    let profile = meta["info"]["lensProfile"]["id"].clone();
    let edits = [
        (
            "device-render",
            json!({ "lens": { "profile": profile, "distortion": 100.0, "lateralCa": 100.0, "vignetting": 100.0 },
                    "lut": { "id": lut_id, "name": "Contract look", "amount": 80.0, "space": "srgb" } }),
        ),
        (
            "device-render-monochrome",
            json!({ "lens": { "profile": profile, "distortion": 0.0, "lateralCa": 0.0, "vignetting": 0.0 },
                    "monochrome": { "film": "contract-pan-400", "filter": "none" } }),
        ),
        (
            "device-render-film",
            json!({ "lens": { "profile": profile, "distortion": 50.0, "lateralCa": 100.0, "vignetting": 0.0 },
                    "film": { "amount": 100.0, "interlayer": 45.0, "stock": "contract-slide-100" } }),
        ),
    ];
    for (name, fields) in edits {
        let (_, state) = s
            .call("GET", &format!("{at}/assets/{key}/edit"), None, true)
            .await;
        let mut edit = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
        for (k, v) in fields.as_object().unwrap() {
            edit[k] = v.clone();
        }
        let (status, saved) = s
            .call(
                "PUT",
                &format!("{at}/assets/{key}/edit"),
                Some(json!({ "edit": edit, "base": state["head"] })),
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{name}: {saved}");
        let (status, got) = s.call("GET", &render, None, true).await;
        assert_eq!(status, StatusCode::OK, "{name}: {got}");
        assert_eq!(got["etag"], saved["etag"], "{name}: the edit just saved");
        example(name, &got, &tmp, &mut out);
    }
    // A NEF carries no camera profile of its own.
    let (status, _) = s
        .call(
            "GET",
            &format!("{at}/assets/{key}/camera-profile"),
            None,
            true,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    #[cfg(feature = "luts")]
    {
        let (status, cube) = s
            .call("GET", &format!("{at}/luts/{lut_id}/file"), None, true)
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cube["text"], json!(CUBE), "the .cube as it was uploaded");
        let (status, _) = s
            .call("GET", &format!("{at}/luts/{lut_id}/file"), None, false)
            .await;
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "behind the device's token"
        );
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// An iPhone's ProRAW, which carries its own tone map (`ProfileGainTableMap`), as the golden renders' photo of trees.
const PRORAW: &str = "library/audit34/07/IMG_3129.dng";

/// A ProRAW's own tone map, as `contract/server/device-render-proraw.json` keeps it: the meta says the file carries
/// one (`info.cameraToneMap`), and `…/render` says whether the edit has it on (`cameraToneMap`): on for a new edit,
/// off for one saved before process version 13, as the edit says once it says. Nothing in `needs`: the tone map is
/// the core's. Skipped, saying so, without the fixture.
#[tokio::test]
async fn a_proraws_tone_map_is_its_example() {
    let root = std::env::var_os("TONALITY_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache"));
    let fixture = root.join(PRORAW);
    if !fixture.is_file() {
        return eprintln!("skipped: no {} among the fixtures", fixture.display());
    }
    let info =
        tonality_raw::linear_dng::info(&fixture, &tonality_raw::decoded::exif(&fixture)).unwrap();
    assert!(
        info.camera_tone_map,
        "an iPhone's ProRAW carries a tone map"
    );
    let key = tonality_xmp::sha1_file(&fixture).unwrap();
    let s = server_with(Some(worker_of(key.clone(), info).await)).await;
    let tmp = s.tmp.path().to_path_buf();
    std::fs::copy(&fixture, tmp.join("photos/2026/IMG_3129.dng")).unwrap();
    let at = "/api/device/library";
    let (status, opened) = s
        .call(
            "POST",
            &format!("{at}/folders/0/open"),
            Some(json!({ "path": "2026/IMG_3129.dng" })),
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let (_, meta) = s
        .call("GET", &format!("{at}/assets/{key}/meta"), None, true)
        .await;
    assert_eq!(meta["info"]["cameraToneMap"], true, "{meta}");
    let render = format!("{at}/assets/{key}/render");
    let mut out = Vec::new();
    let new = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
    let mut before = new.clone();
    before["processVersion"] = json!(tonality_color::params::CAMERA_TONE_MAP_VERSION - 1);
    let mut turned_on = before.clone();
    turned_on["cameraToneMap"] = json!(true);
    for (name, edit, on) in [
        (Some("device-render-proraw"), new, true),
        (None, before, false),
        (None, turned_on, true),
    ] {
        let (_, state) = s
            .call("GET", &format!("{at}/assets/{key}/edit"), None, true)
            .await;
        let (status, saved) = s
            .call(
                "PUT",
                &format!("{at}/assets/{key}/edit"),
                Some(json!({ "edit": edit, "base": state["head"] })),
                true,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, got) = s.call("GET", &render, None, true).await;
        assert_eq!(status, StatusCode::OK, "{got}");
        assert_eq!(got["cameraToneMap"], json!(on), "{edit}");
        assert_eq!(got["needs"], json!([]));
        if let Some(name) = name {
            example(name, &got, &tmp, &mut out);
        }
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

// ---------- what LibRaw unpacked (docs/DEVICES.md, "A photo's original and its mosaic")

/// The mosaic's description as `contract/server/device-mosaic.json` keeps it: the D5's NEF above, unpacked by LibRaw
/// for the phone's own ingest. The deflated size and the samples' `ETag` are the compressor's, which a newer one can
/// change: `"<varies>"`. Skipped, saying so, without the fixture.
#[tokio::test]
async fn the_mosaic_description_is_its_example() {
    let root = std::env::var_os("TONALITY_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache"));
    let fixture = root.join(D5_85);
    if !fixture.is_file() {
        return eprintln!("skipped: no {} among the fixtures", fixture.display());
    }
    // A worker that is never asked: the photo is recorded here as opening it would record it, and the cache is the
    // test's own.
    let s = server_with(Some("http://127.0.0.1:9".into())).await;
    let tmp = s.tmp.path().to_path_buf();
    let path = tmp.join("photos/2026/cm_5639.NEF");
    std::fs::copy(&fixture, &path).unwrap();
    let key = tonality_xmp::sha1_file(&path).unwrap();
    let rec = crate::AssetRecord {
        path,
        file_name: "cm_5639.NEF".into(),
    };
    s.app.store.put("assets", &key, &rec).await.unwrap();
    let (status, mut got) = s
        .call(
            "GET",
            &format!("/api/device/library/assets/{key}/mosaic"),
            None,
            true,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{got}");
    for k in ["bytes", "etag"] {
        assert!(!got["samples"][k].is_null(), "{k}");
        got["samples"][k] = json!("<varies>");
    }
    let mut out = Vec::new();
    example("device-mosaic", &got, &tmp, &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}

// ---------- the credits (docs/PEER.md, S-29)

/// The credits as `contract/server/credits.json` keeps them: `GET /api/device/credits`, the same list as the
/// browser's `GET /api/credits` (asked without a session), cut to a few entries of each kind so a dependency's update
/// doesn't change the example. The hash, and as in every example the versions and modules, are `"<varies>"`.
#[tokio::test]
async fn the_credits_are_their_example() {
    let s = server().await;
    let (status, phone) = s.call("GET", "/api/device/credits", None, true).await;
    assert_eq!(status, StatusCode::OK, "{phone}");
    let (status, browser) = s.call("GET", "/api/credits", None, false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(phone, browser);
    let keep = |kind: &str, field: &str, names: &[&str]| -> Value {
        let kept: Vec<Value> = phone[kind]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| names.contains(&e[field].as_str().unwrap()))
            .cloned()
            .collect();
        assert_eq!(
            kept.len(),
            names.len(),
            "{kind}: {names:?} are each in the credits once"
        );
        Value::Array(kept)
    };
    let mut example_list = phone.clone();
    example_list["hash"] = json!("<varies>");
    example_list["projects"] = keep(
        "projects",
        "id",
        &["libraw", "wgpu", "depth-da3", "svelte", "vite"],
    );
    example_list["rust"] = keep("rust", "name", &["wgpu", "burn", "lcms2"]);
    example_list["npm"] = keep("npm", "name", &["svelte", "vite"]);
    let mut out = Vec::new();
    example("credits", &example_list, s.tmp.path(), &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
}
