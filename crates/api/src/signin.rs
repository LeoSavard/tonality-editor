// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Sign-in with an Immich API key (module `immich`; DESIGN.md §10). The key is kept server-side, encrypted with
//! ChaCha20-Poly1305 under a per-install secret; the browser holds only an opaque session id in an HttpOnly,
//! SameSite=Lax cookie.
//!
//! Nothing in the core takes a user. `layer` signs each request in and runs its handler as that person
//! (`crate::person::run_as`): what the core keeps per person is keyed by them, and the photos a person may open
//! are the ones they opened themselves (`may_open`, `admitted`). Without `[immich] url` there is no sign-in and
//! the build is the core's one person.

use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Redirect, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, aead::AeadInPlace};
use serde::{Deserialize, Serialize};

use crate::App;
use crate::immich::{Immich, ImmichConfig};
use crate::person::Person;

pub const COOKIE: &str = "tonality_session";
/// The cookie's name before Tonalité (2026-11-21): still read, so nobody is signed out by the rename; a new
/// sign-in sets `COOKIE`.
const COOKIE_BEFORE: &str = "sidecar_session";

/// What sign-in needs: the Immich it signs in to, the install's secret, and whether the cookie is `Secure`.
pub struct SignIn {
    pub immich: Immich,
    secret: [u8; 32],
    secure_cookies: bool,
    /// An admin key, for the one call that needs one (sidecar discovery; `crate::immich_source`).
    pub admin_key: Option<String>,
    pub discovery: std::sync::Mutex<crate::immich_source::Discovery>,
}

impl SignIn {
    /// Sign-in for this configuration: `None` without `[immich] url`.
    pub fn new(config: &ImmichConfig, state_dir: &std::path::Path) -> Result<Option<Self>> {
        // The module's own records. A pick is kept without sign-in too: a share can match several photos in
        // the folders alone.
        for sub in ["sessions", "access", "immich-assets", "picks"] {
            std::fs::create_dir_all(state_dir.join(sub))?;
        }
        if config.url.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            immich: Immich {
                base: config.url.trim().to_string(),
                http: reqwest::Client::new(),
            },
            secret: load_secret(state_dir)?,
            secure_cookies: config.secure_cookies,
            admin_key: match &config.admin_api_key_file {
                Some(f) => Some(
                    std::fs::read_to_string(f)
                        .with_context(|| format!("reading {}", f.display()))?
                        .trim()
                        .to_string(),
                ),
                None => None,
            },
            discovery: Default::default(),
        }))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionRecord {
    user_id: String,
    name: String,
    email: String,
    is_admin: bool,
    #[serde(default)]
    storage_label: Option<String>,
    api_key_sealed: String,
    created_at: String,
}

fn load_secret(state_dir: &std::path::Path) -> Result<[u8; 32]> {
    let path = state_dir.join("secret.key");
    if let Ok(bytes) = std::fs::read(&path) {
        return bytes
            .try_into()
            .map_err(|_| anyhow!("{} is not 32 bytes", path.display()));
    }
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| anyhow!("{e}"))?;
    std::fs::write(&path, key).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(key)
}

/// A paired device keeps its person's Immich API key sealed as a session keeps it (module `devices`).
#[cfg(feature = "devices")]
impl SignIn {
    pub(crate) fn seal_key(&self, key: &str) -> String {
        seal(&self.secret, key)
    }

    pub(crate) fn open_key(&self, sealed: &str) -> Option<String> {
        open(&self.secret, sealed)
    }
}

fn seal(secret: &[u8; 32], plain: &str) -> String {
    let cipher = ChaCha20Poly1305::new(secret.into());
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).expect("system randomness");
    let mut buf = plain.as_bytes().to_vec();
    cipher
        .encrypt_in_place(&nonce.into(), b"tonality-api-key", &mut buf)
        .expect("encryption");
    let mut out = nonce.to_vec();
    out.extend(buf);
    B64.encode(out)
}

fn open(secret: &[u8; 32], sealed: &str) -> Option<String> {
    let bytes = B64.decode(sealed).ok()?;
    let (nonce, ct) = bytes.split_at_checked(12)?;
    let cipher = ChaCha20Poly1305::new(secret.into());
    let mut buf = ct.to_vec();
    cipher
        .decrypt_in_place(nonce.into(), b"tonality-api-key", &mut buf)
        .ok()?;
    String::from_utf8(buf).ok()
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("system randomness");
    hex::encode(buf)
}

fn cookie_value<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    parts
        .headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|kv| {
            let (k, v) = kv.trim().split_once('=')?;
            (k == name).then_some(v)
        })
}

async fn person_from(parts: &Parts, app: &App, s: &SignIn) -> Option<Person> {
    let sid = cookie_value(parts, COOKIE).or_else(|| cookie_value(parts, COOKIE_BEFORE))?;
    let rec: SessionRecord = app.store.get("sessions", sid).await?;
    Some(Person {
        id: rec.user_id,
        name: rec.name,
        email: rec.email,
        api_key: open(&s.secret, &rec.api_key_sealed)?,
        storage_label: rec.storage_label,
        admin: rec.is_admin,
    })
}

/// What answers without a session: liveness, sign-in itself, the credits, and the web app's own files (its pages ask
/// the api, which then says to sign in).
fn public(path: &str) -> bool {
    path == "/api/health"
        || path == "/api/session"
        || crate::credits::public(path)
        || !(path.starts_with("/api/") || path == "/open")
}

/// Every request, signed in: `/api/…` answers 401 without a session, `/open` sends to the sign-in page and back,
/// and a signed-in request runs as its person. Without sign-in configured, everything passes as the core's one
/// person.
pub async fn layer(State(app): State<Arc<App>>, req: Request, next: Next) -> Response {
    let Some(s) = app.signin.as_ref() else {
        return next.run(req).await;
    };
    // A device's routes (module `devices`): its token, checked by `devices::layer` before this, says who it runs
    // as. A session cookie never admits a request there, nor changes whose it is.
    #[cfg(feature = "devices")]
    if req.uri().path().starts_with(crate::devices::PREFIX) {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    let person = person_from(&parts, &app, s).await;
    let path = parts.uri.path().to_string();
    let req = Request::from_parts(parts, body);
    match person {
        Some(p) => crate::person::run_as(p, next.run(req)).await,
        None if public(&path) => next.run(req).await,
        None if path == "/open" => {
            let next = req
                .uri()
                .path_and_query()
                .map(|p| p.as_str())
                .unwrap_or("/");
            let encoded: String = next
                .bytes()
                .map(|b| {
                    if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
                        (b as char).to_string()
                    } else {
                        format!("%{b:02X}")
                    }
                })
                .collect();
            Redirect::to(&format!("/signin?next={encoded}")).into_response()
        }
        None => (StatusCode::UNAUTHORIZED, "Sign in to Tonalité first.").into_response(),
    }
}

/// The photos a person may open: those they opened (`admitted`). Kept per photo, in the module's own records.
#[derive(Default, Serialize, Deserialize)]
struct Access {
    users: Vec<String>,
}

pub(crate) async fn may_open(app: &App, p: &Person, key: &str) -> bool {
    app.store
        .get::<Access>("access", key)
        .await
        .is_some_and(|a| a.users.contains(&p.id))
}

pub(crate) async fn admitted(app: &App, p: &Person, key: &str) {
    let r = app
        .store
        .update("access", key, |found: Option<Access>| {
            let mut a = found.unwrap_or_default();
            if !a.users.contains(&p.id) {
                a.users.push(p.id.clone());
            }
            a
        })
        .await;
    if let Err(e) = r {
        tracing::warn!("recording who opened {key}: {e:#}");
    }
}

/// The part of `root` a signed-in person may browse, and open photos in by path: none of a folder Immich holds
/// (its photos are opened through Immich, which says who may see each), their own subfolder of a per-person one
/// (storage label, or id), the whole of any other.
pub(crate) fn browsable_folder(
    root: &crate::config::Root,
    p: &Person,
) -> Option<std::path::PathBuf> {
    if root.immich_prefix.is_some() {
        return None;
    }
    Some(if root.per_user {
        root.mount.join(p.storage_label.as_deref().unwrap_or(&p.id))
    } else {
        root.mount.clone()
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInBody {
    api_key: String,
}

/// What `GET /api/session` tells the web app.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    name: String,
    email: String,
    /// Whether this Tonalité has sign-in at all.
    auth_required: bool,
}

/// `POST /api/session { apiKey }` — sign in with an Immich API key.
pub async fn sign_in(State(app): State<Arc<App>>, Json(body): Json<SignInBody>) -> Response {
    let key = body.api_key.trim();
    let Some(s) = app.signin.as_ref() else {
        return (StatusCode::NOT_FOUND, "This Tonalité has no sign-in.").into_response();
    };
    let me = match s.immich.me(key).await {
        Ok(me) => me,
        Err(e) => return (StatusCode::UNAUTHORIZED, format!("{e:#}")).into_response(),
    };
    let sid = random_hex(32);
    let rec = SessionRecord {
        user_id: me.id,
        name: me.name.clone(),
        email: me.email.clone(),
        is_admin: me.is_admin,
        storage_label: me.storage_label,
        api_key_sealed: seal(&s.secret, key),
        created_at: tonality_xmp::utc_now(),
    };
    if let Err(e) = app.store.put("sessions", &sid, &rec).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response();
    }
    let cookie = format!(
        "{COOKIE}={sid}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000{}",
        if s.secure_cookies { "; Secure" } else { "" }
    );
    (
        [(header::SET_COOKIE, cookie)],
        Json(SessionInfo {
            name: me.name,
            email: me.email,
            auth_required: true,
        }),
    )
        .into_response()
}

/// `GET /api/session` — who is signed in; the core's one person where there is no sign-in.
pub async fn session(State(app): State<Arc<App>>, parts: Parts) -> Response {
    let Some(s) = app.signin.as_ref() else {
        return Json(SessionInfo {
            name: String::new(),
            email: String::new(),
            auth_required: false,
        })
        .into_response();
    };
    match person_from(&parts, &app, s).await {
        Some(p) => Json(SessionInfo {
            name: p.name,
            email: p.email,
            auth_required: true,
        })
        .into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

/// `DELETE /api/session` — sign out.
pub async fn sign_out(State(app): State<Arc<App>>, parts: Parts) -> Response {
    if let Some(sid) = cookie_value(&parts, COOKIE).or_else(|| cookie_value(&parts, COOKIE_BEFORE))
    {
        app.store.delete("sessions", sid).await;
    }
    (
        [(
            header::SET_COOKIE,
            format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"),
        )],
        StatusCode::NO_CONTENT,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_round_trips_and_rejects_tampering() {
        let secret = [7u8; 32];
        let sealed = seal(&secret, "immich-key");
        assert_eq!(open(&secret, &sealed).as_deref(), Some("immich-key"));
        assert!(open(&[8u8; 32], &sealed).is_none());
    }

    /// The module without `[immich] url` is the core's one person: no sign-in, no secret written.
    #[test]
    fn no_immich_no_sign_in() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(
            SignIn::new(&ImmichConfig::default(), tmp.path())
                .unwrap()
                .is_none()
        );
        assert!(!tmp.path().join("secret.key").exists());
    }

    #[test]
    fn only_liveness_sign_in_the_credits_and_the_web_app_answer_without_a_session() {
        assert!(
            public("/api/health") && public("/api/session") && public("/") && public("/edit/abc")
        );
        assert!(public("/api/credits") && public("/api/credits/notice"));
        assert!(!public("/api/recent") && !public("/api/assets/abc/edit") && !public("/open"));
    }

    /// A folder Immich holds is no one's to browse; a per-person one is each person's own subfolder.
    #[test]
    fn the_folders_a_person_browses() {
        let p = |label: Option<&str>| Person {
            id: "u-1".into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: label.map(String::from),
            admin: false,
        };
        let plain = crate::config::Root::new("Plain", "/photos");
        assert_eq!(browsable_folder(&plain, &p(None)), Some("/photos".into()));
        let mut held = crate::config::Root::new("Immich", "/data/library");
        held.immich_prefix = Some("/data/library".into());
        assert_eq!(browsable_folder(&held, &p(None)), None);
        let mut per = crate::config::Root::new("People", "/people");
        per.per_user = true;
        assert_eq!(
            browsable_folder(&per, &p(Some("ann"))),
            Some("/people/ann".into())
        );
        assert_eq!(browsable_folder(&per, &p(None)), Some("/people/u-1".into()));
    }
}
