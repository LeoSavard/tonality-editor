// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The event stream (docs/DEVICES.md, "The event stream"): what changed of a person's things, as Server-Sent
//! Events, so a phone or a browser tab hears another device's change instead of fetching to find it. A photo's new
//! head (`edit`: every write to its sidecar's history), in every build, and a timeline's (`timeline`, module
//! `video-editor`, pushed from `video/timelines.rs`). The server keeps the last
//! events in memory, each with its person and time, so a stream that dropped picks up where it was (`?since=` or
//! `Last-Event-ID`). An id is the server's start (`epoch`, random each start) and a number counting up from it: an
//! id from before a restart, or one whose events are no longer held, gets `reset`, and the client fetches
//! everything again.
//!
//! A handler that changes something calls one function here (`timeline`, `edit`); the streams are `web` (a
//! signed-in browser, `/api/events`) and `device` (a phone in library mode, `/api/device/library/events`).

use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{App, person};

/// Events held for a stream to pick up again, across all persons.
const HELD: usize = 1000;
/// And for how long at most.
const HELD_FOR: Duration = Duration::from_secs(24 * 60 * 60);
/// A comment line this often, so proxies keep a quiet stream open.
const KEEP_ALIVE: Duration = Duration::from_secs(25);
/// How often a device's quiet stream checks the device may still listen (not removed, the library still open).
const RECHECK: Duration = Duration::from_secs(30);

/// One event, as held.
#[derive(Clone)]
struct Held {
    seq: u64,
    person: String,
    /// Milliseconds since 1970.
    at: u64,
    kind: &'static str,
    data: Value,
}

#[derive(Default)]
struct Ring {
    /// The number the next event gets; the first is 1.
    next: u64,
    held: VecDeque<Held>,
    /// The number of each person's last event no longer held: a stream of theirs from before it has missed one.
    dropped: HashMap<String, u64>,
}

impl Ring {
    fn drop_front(&mut self) {
        if let Some(e) = self.held.pop_front() {
            self.dropped.insert(e.person, e.seq);
        }
    }

    fn prune(&mut self, now: u64) {
        let oldest = now.saturating_sub(HELD_FOR.as_millis() as u64);
        while self.held.front().is_some_and(|e| e.at < oldest) {
            self.drop_front();
        }
    }
}

/// The server's events, in memory (`App::events`).
pub struct Events {
    /// This start of the server: the first part of every id.
    epoch: String,
    ring: Mutex<Ring>,
    /// Woken for each new event.
    notify: tokio::sync::Notify,
}

impl Default for Events {
    fn default() -> Self {
        Self {
            epoch: crate::store::random_hex(4),
            ring: Mutex::new(Ring {
                next: 1,
                ..Ring::default()
            }),
            notify: tokio::sync::Notify::new(),
        }
    }
}

/// Where a stream begins.
#[derive(Debug, PartialEq)]
enum Start {
    /// After this event: the ones after it of the person's that are held are sent first.
    After(u64),
    /// Its `since` can't be followed on from (`restarted`, `too-old`, `unknown`): `reset`, then from now.
    Reset(&'static str),
    /// No `since`: from now.
    Now,
}

/// What comes after event `seq` for a person.
enum Next {
    Event(Held),
    /// One of theirs is no longer held.
    Lost,
    /// Nothing yet: the last event of anyone's, which the stream has now passed.
    Nothing(u64),
}

impl Events {
    /// Add an event of `kind` for `person`.
    pub(crate) fn push(&self, person: String, kind: &'static str, data: Value) {
        {
            let mut ring = self.ring.lock().unwrap();
            let at = now_ms();
            ring.prune(at);
            let seq = ring.next;
            ring.next += 1;
            ring.held.push_back(Held {
                seq,
                person,
                at,
                kind,
                data,
            });
            while ring.held.len() > HELD {
                ring.drop_front();
            }
        }
        self.notify.notify_waiters();
    }

    fn id(&self, seq: u64) -> String {
        format!("{}-{seq}", self.epoch)
    }

    /// The last event's number (0 before any).
    fn last(&self) -> u64 {
        self.ring.lock().unwrap().next - 1
    }

    /// Where a stream for `person` that last heard `since` begins.
    fn start(&self, person: &str, since: Option<&str>) -> Start {
        let Some(since) = since.map(str::trim).filter(|s| !s.is_empty()) else {
            return Start::Now;
        };
        let Some((epoch, seq)) = since.rsplit_once('-') else {
            return Start::Reset("unknown");
        };
        let Ok(seq) = seq.parse::<u64>() else {
            return Start::Reset("unknown");
        };
        if epoch != self.epoch {
            return Start::Reset("restarted");
        }
        let mut ring = self.ring.lock().unwrap();
        ring.prune(now_ms());
        if seq >= ring.next {
            return Start::Reset("unknown");
        }
        if ring.dropped.get(person).is_some_and(|&d| d > seq) {
            return Start::Reset("too-old");
        }
        Start::After(seq)
    }

    fn after(&self, person: &str, seq: u64) -> Next {
        let ring = self.ring.lock().unwrap();
        if ring.dropped.get(person).is_some_and(|&d| d > seq) {
            return Next::Lost;
        }
        match ring.held.iter().find(|e| e.seq > seq && e.person == person) {
            Some(e) => Next::Event(e.clone()),
            None => Next::Nothing(ring.next - 1),
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Timeline `id` of whoever is asking now is at version `head`, kept at `updated` (its own field, milliseconds since
/// 1970): made, saved (a merge and a fork too), a version made current again, or deleted (`deleted`, `head` the last
/// it was, `updated` when). A tab's saves within minutes amend one version, its id unchanged: `updated` tells them
/// apart.
#[cfg(feature = "video-editor")]
pub fn timeline(app: &App, id: &str, head: &str, updated: u64, deleted: bool) {
    app.events.push(
        person::id(),
        "timeline",
        json!({ "id": id, "head": head, "updated": updated, "deleted": deleted }),
    );
}

/// Photo `key` of whoever is asking now has edit `etag` at history head `head`: saved (a merge and a fork too), a
/// version made current again, the versions after one deleted, a version named, a virtual copy made, renamed or
/// removed — every write to its sidecar's history (`write_sidecar`). `key` is the full key the client's route
/// names, `<photo key>` or `<photo key>~<copy id>` for a save to a virtual copy, and `head` that entry's head: the
/// photo's or the copy's. A client showing `key` at another head, with nothing unsaved, reads the edit again; one
/// with unsaved changes leaves it to its next save's merge.
pub fn edit(app: &App, key: &str, head: &str, etag: &str) {
    app.events.push(
        person::id(),
        "edit",
        json!({ "key": key, "head": head, "etag": etag }),
    );
}

/// `?since=`: the last event's id the client heard.
#[derive(Deserialize)]
pub struct Since {
    since: Option<String>,
}

/// The id a stream follows on from: `Last-Event-ID` (an `EventSource` reconnecting sends its latest), else `since`.
fn since_of(headers: &HeaderMap, q: Since) -> Option<String> {
    headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
        .or(q.since)
}

/// `GET /api/events[?since=]`: the stream for the signed-in person's browser (the core's one person without sign-in).
pub async fn web(
    State(app): State<Arc<App>>,
    headers: HeaderMap,
    Query(q): Query<Since>,
) -> Response {
    let since = since_of(&headers, q);
    stream(app, person::id(), since, None)
}

/// `GET /api/device/library/events[?since=]`: the stream for a device in library mode, its person's events. Ends once
/// the device is removed or its library closed.
#[cfg(feature = "devices")]
pub async fn device(
    State(app): State<Arc<App>>,
    axum::Extension(device): axum::Extension<crate::devices::Device>,
    headers: HeaderMap,
    Query(q): Query<Since>,
) -> Response {
    let since = since_of(&headers, q);
    stream(app, person::id(), since, Some(device.id))
}

/// A stream's state between its events.
struct Listening {
    app: Arc<App>,
    person: String,
    /// The last event it has passed.
    sent: u64,
    /// What it sends before any event: `ready` or `reset`.
    first: Option<Event>,
    /// The device it is for, checked while quiet.
    device: Option<String>,
}

/// The stream itself: `first`, then each of the person's events as it comes; `reset` where it fell behind what is
/// held. `person` is taken here: the stream runs outside the request's person.
fn stream(
    app: Arc<App>,
    person: String,
    since: Option<String>,
    device: Option<String>,
) -> Response {
    let events = &app.events;
    let start = events.start(&person, since.as_deref());
    let now = events.last();
    let (sent, first) = match start {
        Start::After(seq) => (seq, None),
        Start::Now => (
            now,
            Some(
                Event::default()
                    .id(events.id(now))
                    .event("ready")
                    .data("{}"),
            ),
        ),
        Start::Reset(why) => (now, Some(reset(events, now, why))),
    };
    let state = Listening {
        app: app.clone(),
        person,
        sent,
        first,
        device,
    };
    let body = futures_util::stream::unfold(state, |mut s| async move {
        if let Some(e) = s.first.take() {
            return Some((Ok::<_, Infallible>(e), s));
        }
        loop {
            let app = s.app.clone();
            let notified = app.events.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            match app.events.after(&s.person, s.sent) {
                Next::Event(e) => {
                    s.sent = e.seq;
                    let mut data = e.data;
                    data["at"] = json!(e.at);
                    let event = Event::default()
                        .id(app.events.id(e.seq))
                        .event(e.kind)
                        .json_data(data)
                        .unwrap_or_default();
                    return Some((Ok(event), s));
                }
                Next::Lost => {
                    s.sent = app.events.last();
                    return Some((Ok(reset(&app.events, s.sent, "too-old")), s));
                }
                Next::Nothing(last) => s.sent = last,
            }
            if tokio::time::timeout(RECHECK, notified).await.is_err()
                && let Some(id) = &s.device
                && !still_listening(&app, id).await
            {
                return None;
            }
        }
    });
    (
        // Nginx would otherwise hold the stream back to fill its buffer.
        [("x-accel-buffering", "no")],
        Sse::new(body).keep_alive(KeepAlive::new().interval(KEEP_ALIVE).text("keep-alive")),
    )
        .into_response()
}

fn reset(events: &Events, seq: u64, why: &str) -> Event {
    Event::default()
        .id(events.id(seq))
        .event("reset")
        .json_data(json!({ "reason": why }))
        .unwrap_or_default()
}

#[cfg(feature = "devices")]
async fn still_listening(app: &App, device: &str) -> bool {
    crate::devices::library_open(app, device).await
}

#[cfg(not(feature = "devices"))]
async fn still_listening(_app: &App, _device: &str) -> bool {
    true
}

/// The browser's stream (`/api/capabilities` names it).
pub const WEB_PATH: &str = "/api/events";
/// The phone's (`/api/device/capabilities`).
pub const DEVICE_PATH: &str = "/api/device/library/events";

/// What a capabilities answer says of the stream: where it is (`path`, the asker's) and the events it sends. `kinds`
/// names what this build sends: `timeline` only with module `video-editor`.
pub fn capabilities(path: &str) -> Value {
    let kinds: &[&str] = if cfg!(feature = "video-editor") {
        &["timeline", "edit"]
    } else {
        &["edit"]
    };
    json!({ "path": path, "kinds": kinds, "resume": true })
}

/// Reading a stream in tests, here and in `contract`.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// One event as read off a stream.
    #[derive(Debug, Default)]
    pub(crate) struct Frame {
        pub(crate) id: String,
        pub(crate) event: String,
        pub(crate) data: Value,
    }

    /// A stream's body, read event by event.
    pub(crate) struct Frames {
        body: axum::body::BodyDataStream,
        buf: String,
    }

    impl Frames {
        pub(crate) fn of(resp: Response) -> Self {
            assert_eq!(resp.status(), axum::http::StatusCode::OK);
            let kind = resp.headers()[axum::http::header::CONTENT_TYPE].clone();
            assert_eq!(kind, "text/event-stream");
            Self {
                body: resp.into_body().into_data_stream(),
                buf: String::new(),
            }
        }

        /// The next event within `wait`, comments passed over; `None` when none came.
        pub(crate) async fn next(&mut self, wait: Duration) -> Option<Frame> {
            use futures_util::StreamExt;
            let until = tokio::time::Instant::now() + wait;
            loop {
                while let Some(end) = self.buf.find("\n\n") {
                    let block: String = self.buf.drain(..end + 2).collect();
                    let mut f = Frame::default();
                    for line in block.lines() {
                        match line.split_once(": ") {
                            Some(("id", v)) => f.id = v.into(),
                            Some(("event", v)) => f.event = v.into(),
                            Some(("data", v)) => f.data = serde_json::from_str(v).unwrap(),
                            _ => {}
                        }
                    }
                    if !f.event.is_empty() {
                        return Some(f);
                    }
                }
                let chunk = tokio::time::timeout_at(until, self.body.next())
                    .await
                    .ok()??;
                self.buf
                    .push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{testing::*, *};

    /// An id follows on from where it was, for its own person; one from another start, a number not reached or
    /// past what is held for its person is a reset.
    #[test]
    fn a_since_follows_on_or_resets() {
        let e = Events::default();
        assert_eq!(e.start("ann", None), Start::Now);
        e.push("ann".into(), "timeline", json!({}));
        e.push("bob".into(), "timeline", json!({}));
        assert_eq!(e.start("ann", Some(&e.id(0))), Start::After(0));
        assert_eq!(e.start("ann", Some(&e.id(2))), Start::After(2));
        assert_eq!(e.start("ann", Some(&e.id(3))), Start::Reset("unknown"));
        assert_eq!(e.start("ann", Some("0000-1")), Start::Reset("restarted"));
        assert_eq!(e.start("ann", Some("nonsense")), Start::Reset("unknown"));
        assert!(matches!(e.after("ann", 0), Next::Event(h) if h.seq == 1));
        assert!(matches!(e.after("ann", 1), Next::Nothing(2)));
        // Bob's events push Ann's first out: Ann, from before it, is reset; Bob is not.
        for _ in 0..HELD {
            e.push("bob".into(), "timeline", json!({}));
        }
        assert_eq!(e.start("ann", Some(&e.id(0))), Start::Reset("too-old"));
        assert!(matches!(e.after("ann", 0), Next::Lost));
        assert_eq!(e.start("ann", Some(&e.id(1))), Start::After(1));
        assert_eq!(e.start("bob", Some(&e.id(1))), Start::Reset("too-old"));
        assert_eq!(e.start("bob", Some(&e.id(2))), Start::After(2));
    }

    /// A phone in library mode hears its person's timelines change, and only theirs; dropped, it picks up where it
    /// was, by `?since=` or `Last-Event-ID`; an id it can't follow on from is a `reset`. A browser hears its person's.
    /// Timelines are module `video-editor`'s; the photo test below covers the stream in the core build.
    #[cfg(all(feature = "devices", feature = "immich", feature = "video-editor"))]
    #[tokio::test]
    async fn a_device_hears_its_person_s_timelines_change_and_picks_up_where_it_was() {
        use crate::devices::{PAIR, layer, make_pairing, pair, set_grants};
        use axum::{
            Router,
            body::Body,
            extract::Request,
            http::{StatusCode, header},
            routing::{get, post, put},
        };
        use tower::ServiceExt;

        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        config.immich.url = "http://127.0.0.1:9".into();
        let app = App::new(config).unwrap();
        let s = app.signin.as_ref().unwrap();
        for (sid, user) in [("sa", "ann"), ("sb", "bob")] {
            let rec = json!({
                "userId": user, "name": user, "email": "", "isAdmin": false,
                "apiKeySealed": s.seal_key(&format!("key-{user}")), "createdAt": "",
            });
            app.store.put("sessions", sid, &rec).await.unwrap();
        }
        use crate::video::timelines as tl;
        let routes = Router::new()
            .route("/api/devices/pairings", post(make_pairing))
            .route("/api/devices/{id}/grants", put(set_grants))
            .route(PAIR, post(pair))
            .route("/api/video/timelines", get(tl::list).post(tl::create))
            .route("/api/video/timelines/{id}", get(tl::one).put(tl::put))
            .route("/api/events", get(web))
            .merge(crate::device_library())
            .layer(axum::middleware::from_fn_with_state(
                app.clone(),
                crate::signin::layer,
            ))
            .layer(axum::middleware::from_fn_with_state(app.clone(), layer))
            .with_state(app.clone());
        let ask = |method: &str, path: &str, who: Who, body: Option<Value>| {
            let mut r = Request::builder()
                .method(method)
                .uri(path)
                .header("x-forwarded-proto", "https")
                .header("x-forwarded-for", "203.0.113.7");
            match who {
                Who::Session(sid) => {
                    r = r.header(header::COOKIE, format!("tonality_session={sid}"));
                }
                Who::Token(t, since) => {
                    r = r.header(header::AUTHORIZATION, format!("Bearer {t}"));
                    if let Some(id) = since {
                        r = r.header("last-event-id", id);
                    }
                }
                Who::Nobody => {}
            }
            // A timeline's `head`, as it was answered, is the version a save names (`If-Match`), not sent.
            let r = match body {
                Some(mut b) => {
                    if let Some(head) = b.as_object_mut().and_then(|o| o.remove("head")) {
                        r = r.header(header::IF_MATCH, head.as_str().unwrap());
                    }
                    r.header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(b.to_string()))
                }
                None => r.body(Body::empty()),
            };
            routes.clone().oneshot(r.unwrap())
        };
        let json_of = |r: Response| async move {
            let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            serde_json::from_slice::<Value>(&b).unwrap()
        };
        // Ann pairs a phone and opens the library to it.
        let made = ask("POST", "/api/devices/pairings", Who::Session("sa"), None);
        let code = json_of(made.await.unwrap()).await["code"]
            .as_str()
            .unwrap()
            .to_string();
        let paired = ask(
            "POST",
            PAIR,
            Who::Nobody,
            Some(json!({ "code": code, "name": "Test phone" })),
        );
        let v = json_of(paired.await.unwrap()).await;
        let token = v["token"].as_str().unwrap().to_string();
        let device = v["deviceId"].as_str().unwrap().to_string();
        let at = "/api/device/library/events";
        let r = ask("GET", at, Who::Token(&token, None), None)
            .await
            .unwrap();
        assert_eq!(
            r.status(),
            StatusCode::FORBIDDEN,
            "not before the library is open"
        );
        let open = ask(
            "PUT",
            &format!("/api/devices/{device}/grants"),
            Who::Session("sa"),
            Some(json!({ "library": true })),
        );
        assert_eq!(open.await.unwrap().status(), StatusCode::OK);

        let wait = Duration::from_secs(5);
        let quiet = Duration::from_millis(300);
        let mut phone = Frames::of(
            ask("GET", at, Who::Token(&token, None), None)
                .await
                .unwrap(),
        );
        let ready = phone.next(wait).await.expect("ready");
        assert_eq!(ready.event, "ready");
        // Bob's browser listens too.
        let mut bobs = Frames::of(
            ask("GET", "/api/events", Who::Session("sb"), None)
                .await
                .unwrap(),
        );
        assert_eq!(bobs.next(wait).await.unwrap().event, "ready");

        // Ann makes a timeline in her browser, and saves it: the phone hears both, with the head each made.
        let made = ask(
            "POST",
            "/api/video/timelines",
            Who::Session("sa"),
            Some(json!({ "name": "Cut" })),
        );
        let mut t = json_of(made.await.unwrap()).await;
        let id = t["id"].as_str().unwrap().to_string();
        let e = phone.next(wait).await.expect("made");
        assert_eq!(e.event, "timeline");
        assert_eq!(
            (&e.data["id"], &e.data["head"], &e.data["deleted"]),
            (&json!(id), &json!("original"), &json!(false))
        );
        assert_eq!(e.data["updated"], t["updated"]);
        let one = format!("/api/video/timelines/{id}");
        t["name"] = json!("Cut, longer");
        let saved = json_of(
            ask("PUT", &one, Who::Session("sa"), Some(t.clone()))
                .await
                .unwrap(),
        )
        .await;
        let head = saved["head"].as_str().unwrap().to_string();
        assert_ne!(head, "original");
        let e = phone.next(wait).await.expect("saved");
        assert_eq!((&e.data["id"], &e.data["head"]), (&json!(id), &json!(head)));
        let seq = |id: &str| id.rsplit_once('-').unwrap().1.parse::<u64>().unwrap();
        assert_eq!(
            e.id.rsplit_once('-').unwrap().0,
            ready.id.rsplit_once('-').unwrap().0
        );
        assert!(seq(&e.id) > seq(&ready.id));

        // Bob's timeline: Bob's browser hears it; Ann's phone hears nothing, and Bob's browser never heard Ann's.
        let bob_made = ask(
            "POST",
            "/api/video/timelines",
            Who::Session("sb"),
            Some(json!({ "name": "Bob's" })),
        );
        let bob_t = json_of(bob_made.await.unwrap()).await;
        let heard = bobs.next(wait).await.expect("Bob's own");
        assert_eq!(heard.data["id"], bob_t["id"]);
        assert!(bobs.next(quiet).await.is_none());
        assert!(phone.next(quiet).await.is_none(), "another person's change");

        // The phone drops; Ann saves twice meanwhile; back with `since`, it hears both, in order.
        let last = e.id.clone();
        drop(phone);
        let mut heads = Vec::new();
        for name in ["Cut, again", "Cut, last"] {
            let mut next = t.clone();
            next["name"] = json!(name);
            next["head"] = json!(heads.last().unwrap_or(&head));
            let saved = json_of(
                ask("PUT", &one, Who::Session("sa"), Some(next))
                    .await
                    .unwrap(),
            )
            .await;
            heads.push(saved["head"].as_str().unwrap().to_string());
        }
        let mut phone = Frames::of(
            ask(
                "GET",
                &format!("{at}?since={last}"),
                Who::Token(&token, None),
                None,
            )
            .await
            .unwrap(),
        );
        for h in &heads {
            assert_eq!(
                phone.next(wait).await.expect("replayed").data["head"],
                json!(h)
            );
        }
        assert!(phone.next(quiet).await.is_none());
        // `Last-Event-ID` (an `EventSource` reconnecting) wins over a stale `since` in the address.
        let resumed = ask(
            "GET",
            &format!("{at}?since={}", ready.id),
            Who::Token(&token, Some(&last)),
            None,
        );
        let mut again = Frames::of(resumed.await.unwrap());
        assert_eq!(
            again.next(wait).await.unwrap().data["head"],
            json!(heads[0])
        );

        // An id from another start, or one past what is held: `reset`, then the stream goes on from now.
        let other = ask(
            "GET",
            &format!("{at}?since=00000000-3"),
            Who::Token(&token, None),
            None,
        );
        let mut other = Frames::of(other.await.unwrap());
        let r = other.next(wait).await.unwrap();
        assert_eq!(
            (r.event.as_str(), &r.data["reason"]),
            ("reset", &json!("restarted"))
        );
        for _ in 0..=HELD {
            app.events.push("ann".into(), "timeline", json!({}));
        }
        let old = ask(
            "GET",
            &format!("{at}?since={last}"),
            Who::Token(&token, None),
            None,
        );
        let mut old = Frames::of(old.await.unwrap());
        let r = old.next(wait).await.unwrap();
        assert_eq!(
            (r.event.as_str(), &r.data["reason"]),
            ("reset", &json!("too-old"))
        );
        // A stream that fell behind meanwhile (the phone's, still open) is reset too.
        assert_eq!(phone.next(wait).await.unwrap().event, "reset");
        t["name"] = json!("Cut, after");
        t["head"] = json!(heads[1]);
        let saved = json_of(ask("PUT", &one, Who::Session("sa"), Some(t)).await.unwrap()).await;
        assert_eq!(old.next(wait).await.unwrap().data["head"], saved["head"]);
    }

    /// Every write to a photo's history is heard as `edit`, with the key the client's route names and the head and
    /// etag the write left: a save, a version made current again; and a virtual copy's save with the copy's key and
    /// head (module `copies`). The photo's own edit is read as the stream says.
    #[tokio::test]
    async fn a_photo_s_history_write_is_heard_with_its_key_and_head() {
        use axum::{
            Router,
            body::Body,
            extract::Request,
            http::{StatusCode, header},
            routing::get,
        };
        use tower::ServiceExt;

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let photos = dir.join("photos");
        std::fs::create_dir_all(&photos).unwrap();
        let original = photos.join("DSC_1.NEF");
        std::fs::write(&original, b"raw").unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = dir.join("state");
        config
            .roots
            .push(crate::config::Root::new("Photos", &photos));
        let app = App::new(config).unwrap();
        let key = "a".repeat(40);
        app.store
            .put(
                "assets",
                &key,
                &crate::AssetRecord {
                    path: original.clone(),
                    file_name: "DSC_1.NEF".into(),
                },
            )
            .await
            .unwrap();
        let routes = Router::new()
            .route(
                "/api/assets/{key}/edit",
                get(crate::get_edit).put(crate::put_edit),
            )
            .route(
                "/api/assets/{key}/history/checkout",
                axum::routing::post(crate::checkout),
            )
            .route("/api/events", get(web));
        #[cfg(feature = "copies")]
        let routes = routes.route(
            "/api/assets/{key}/copies",
            axum::routing::post(crate::copies::create),
        );
        let routes = routes.with_state(app.clone());
        let ask = |method: &str, path: &str, body: Option<Value>| {
            let r = Request::builder().method(method).uri(path);
            let r = match body {
                Some(b) => r
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(b.to_string())),
                None => r.body(Body::empty()),
            };
            routes.clone().oneshot(r.unwrap())
        };
        let json_of = |r: Response| async move {
            assert_eq!(r.status(), StatusCode::OK);
            let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
            serde_json::from_slice::<Value>(&b).unwrap()
        };
        let wait = Duration::from_secs(5);
        let quiet = Duration::from_millis(300);
        let mut heard = Frames::of(ask("GET", "/api/events", None).await.unwrap());
        assert_eq!(heard.next(wait).await.expect("ready").event, "ready");

        // A save: the key, and the head and etag the save answered.
        let mut edit = serde_json::to_value(tonality_color::EditParams::default()).unwrap();
        edit["exposure"]["ev"] = json!(0.7);
        let at = format!("/api/assets/{key}/edit");
        let saved = json_of(
            ask(
                "PUT",
                &at,
                Some(json!({ "edit": edit, "base": "original" })),
            )
            .await
            .unwrap(),
        )
        .await;
        assert_ne!(saved["head"], json!("original"));
        let e = heard.next(wait).await.expect("the save");
        assert_eq!(e.event, "edit");
        assert_eq!(
            (&e.data["key"], &e.data["head"], &e.data["etag"]),
            (&json!(key), &saved["head"], &saved["etag"])
        );
        assert!(e.data["at"].is_u64());
        // What the stream says is what a read gives.
        let read = json_of(ask("GET", &at, None).await.unwrap()).await;
        assert_eq!(
            (&read["head"], &read["etag"]),
            (&saved["head"], &saved["etag"])
        );

        // The original made current again: heard at `original`.
        let back = json_of(
            ask(
                "POST",
                &format!("/api/assets/{key}/history/checkout"),
                Some(json!({ "node": "original" })),
            )
            .await
            .unwrap(),
        )
        .await;
        assert_eq!(back["head"], json!("original"));
        let e = heard.next(wait).await.expect("the checkout");
        assert_eq!(
            (&e.data["key"], &e.data["head"]),
            (&json!(key), &json!("original"))
        );
        assert_eq!(e.data["etag"], back["etag"]);

        // A virtual copy made (the photo's own key, its head unchanged), then saved: the copy's key and head.
        #[cfg(feature = "copies")]
        {
            let made = json_of(
                ask(
                    "POST",
                    &format!("/api/assets/{key}/copies"),
                    Some(json!({ "name": "Mono" })),
                )
                .await
                .unwrap(),
            )
            .await;
            let copy = made["copies"][0]["id"].as_str().unwrap().to_string();
            let e = heard.next(wait).await.expect("the copy made");
            assert_eq!(
                (&e.data["key"], &e.data["head"]),
                (&json!(key), &json!("original"))
            );
            let copy_key = format!("{key}~{copy}");
            edit["exposure"]["ev"] = json!(-0.3);
            let saved = json_of(
                ask(
                    "PUT",
                    &format!("/api/assets/{copy_key}/edit"),
                    Some(json!({ "edit": edit, "base": made["copies"][0]["head"] })),
                )
                .await
                .unwrap(),
            )
            .await;
            let e = heard.next(wait).await.expect("the copy's save");
            assert_eq!(
                (&e.data["key"], &e.data["head"], &e.data["etag"]),
                (&json!(copy_key), &saved["head"], &saved["etag"])
            );
        }
        assert!(heard.next(quiet).await.is_none());
    }

    #[cfg(all(feature = "devices", feature = "immich", feature = "video-editor"))]
    #[derive(Clone, Copy)]
    enum Who<'a> {
        Session(&'a str),
        Token(&'a str, Option<&'a str>),
        Nobody,
    }
}
