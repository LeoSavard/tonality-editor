// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Where what is sent here is filed (modules `intake` and `devices`; docs/VIDEO.md, "Storage settings";
//! docs/DEVICES.md, "Where files go"): for each kind — photos, a camera's clips, the phone's takes, the phone's films
//! and pictures — its **folder**, one of this server's that takes that kind, named as the server names it (a root's
//! `name`; *Videos* for `[devices] videos`, never a path); its **scheme**, the folders under it, as a storage
//! template (`tonality_template`); and the language its months' names are written in.
//!
//! The configuration gives each kind's: photos go to `[push] photos`, else the editing folder, by that root's
//! `template` and `month_locale`; the videos folder's three kinds by `[devices] videos_template` and
//! `videos_month_locale`. What Settings → Storage saves (`PUT /api/settings/storage`, the administrator's) is kept in
//! `<state_dir>/settings/storage.json`, written whole and renamed into place, and wins over them. Every place that
//! decides where an arrival goes asks [`scheme`], never the configuration, so a change applies to the next file that
//! arrives, and nothing already filed moves. A take keeps its folder: one begun under an earlier scheme is found, and
//! goes on filling, where it is ([`schemes`]).
//!
//! A folder Immich files itself (`moves_files`, its internal library) keeps Immich's template: shown, never changed
//! here. The phone's films and pictures that go to Immich (`immich_footage`) are Immich's to file. Panoramas'
//! packages stay in this server's own storage (`panoramas`), not set here; their merged DNG is a photo.
//!
//! A paired phone reads the same (`GET /api/device/storage`) to show where each kind will land before it sends. It
//! never renders a template, nor files by one: the server decides every path, and the phone shows what it says.

use std::collections::BTreeMap;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::{Arc, RwLock};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::App;

/// A kind of footage, as each is filed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A photo the editor opens: sent from a computer (`push`), uploaded from the browser (`intake`), merged from
    /// a panorama.
    Photos,
    /// A camera's clip sent from a computer, in the day's own folder.
    Clips,
    /// A take the phone recorded: the day's folders, then the take's own.
    Takes,
    /// A film or a picture the phone brought in (its library's `Videos/` and `Pictures/`): the day's folders, then
    /// `imported`.
    Imports,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Photos, Kind::Clips, Kind::Takes, Kind::Imports];

    /// How the pages and the phone name it (docs/UI.md, "Storage").
    pub fn label(self) -> &'static str {
        match self {
            Kind::Photos => "Photos",
            Kind::Clips => "A camera's clips",
            Kind::Takes => "The phone's takes",
            Kind::Imports => "The phone's films and pictures",
        }
    }

    /// What an example of it adds under the day's folders: a file such a kind sends (a take its run's and take's
    /// folders, an import the `imported` folder).
    fn example_file(self, day: &str) -> String {
        match self {
            Kind::Photos => "IMG_0001.DNG".into(),
            Kind::Clips => "C0001.MP4".into(),
            Kind::Takes => format!(
                "run-{}-101500-camera/take-01/mosaic.mov",
                day.replace('-', "")
            ),
            Kind::Imports => "imported/IMG_0002.MOV".into(),
        }
    }
}

/// Where a kind goes: its folder, as the server names it, and the folders under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scheme {
    pub folder: String,
    /// A storage template: `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}`.
    pub template: String,
    /// The language of `{{MMMM}}` and `{{MMM}}` (`en`, `fr`, …; `tonality_template::MONTH_LOCALES`).
    #[serde(default = "english")]
    pub month_locale: String,
}

fn english() -> String {
    "en".into()
}

/// The schemes offered by name, each with what it files a day in.
pub const PRESETS: [(&str, &str); 4] = [
    (
        "By day",
        "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}",
    ),
    ("By month", "{{y}}/{{MM}}.{{MMMM}}/{{filename}}"),
    ("By year", "{{y}}/{{filename}}"),
    ("All in one folder", "{{filename}}"),
];

/// The languages months can be named in, as the page offers them.
const LANGUAGES: [(&str, &str); 7] = [
    ("en", "English"),
    ("fr", "French"),
    ("de", "German"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
];

/// How many schemes a kind had before are remembered (`Saved::earlier`).
const EARLIER: usize = 16;

/// What Settings → Storage saved, as `storage.json` keeps it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    /// One more at every save: 0 while nothing was ever saved.
    #[serde(default)]
    revision: u64,
    /// The kinds saved here, over the configuration's.
    #[serde(default)]
    kinds: BTreeMap<Kind, Scheme>,
    /// The schemes each kind had before, the latest first: a take begun under one is still found there.
    #[serde(default)]
    earlier: BTreeMap<Kind, Vec<Scheme>>,
}

/// The storage settings in memory: read once as the server starts, replaced whole at every save. Filing reads them
/// without waiting on the disk.
pub struct Storage {
    path: PathBuf,
    saved: RwLock<Saved>,
    /// Held across a save: two saves at once would each start from what the other replaces.
    saving: tokio::sync::Mutex<()>,
}

impl Storage {
    /// The settings saved in `state_dir`, or none. A file that doesn't read is said in the log and set aside: the
    /// configuration's settings stand until the next save.
    pub fn load(state_dir: &FsPath) -> Self {
        let path = state_dir.join("settings").join("storage.json");
        let saved = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!(
                    "storage: {} doesn't read, so the configuration's settings stand: {e}",
                    path.display()
                );
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        Self {
            path,
            saved: RwLock::new(saved),
            saving: tokio::sync::Mutex::const_new(()),
        }
    }

    fn saved(&self) -> Saved {
        self.saved.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// How many times the settings were saved.
    pub fn revision(&self) -> u64 {
        self.saved
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .revision
    }
}

/// One of this server's folders a kind can be filed in.
#[derive(Clone, Debug)]
pub(crate) struct Folder {
    pub name: String,
    /// Immich files what is there itself (`moves_files`): its template, which can't be changed here.
    pub immich: Option<Scheme>,
}

/// The name the videos folder, `[devices] videos`, goes by, as the Videos page lists it.
pub const VIDEOS: &str = "Videos";

/// The folders `kind` can be filed in here: for photos, every photo folder with Send footage (a folder Immich files
/// itself only where the configuration sends photos there already), the editing folder alone without it; for the
/// rest, the videos folder.
pub(crate) fn folders(app: &App, kind: Kind) -> Vec<Folder> {
    match kind {
        Kind::Photos => photo_folders(app),
        _ => video_folder(app).into_iter().collect(),
    }
}

#[cfg(feature = "intake")]
fn photo_folders(app: &App) -> Vec<Folder> {
    let configured = configured(app, Kind::Photos).map(|s| s.folder);
    #[cfg(feature = "video")]
    let stills = crate::video::stills_root(&app.config).mount;
    app.config
        .roots
        .iter()
        .filter(|r| {
            #[cfg(feature = "video")]
            if r.mount == stills {
                return false;
            }
            // Without Send footage, photos arrive only through the editing folder's uploads.
            if !cfg!(all(feature = "devices", feature = "video")) && !r.intake {
                return false;
            }
            !immich_files(r) || configured.as_deref() == Some(r.name.as_str())
        })
        .map(|r| Folder {
            name: r.name.clone(),
            immich: immich_files(r).then(|| own(r)),
        })
        .collect()
}

#[cfg(not(feature = "intake"))]
fn photo_folders(_app: &App) -> Vec<Folder> {
    Vec::new()
}

/// Whether Immich files what is in this root itself (its internal library).
#[cfg(feature = "intake")]
fn immich_files(r: &crate::config::Root) -> bool {
    #[cfg(feature = "immich")]
    return r.moves_files;
    #[cfg(not(feature = "immich"))]
    {
        let _ = r;
        false
    }
}

/// A root's own scheme, as the configuration writes it: no template is the folder itself.
#[cfg(feature = "intake")]
fn own(r: &crate::config::Root) -> Scheme {
    Scheme {
        folder: r.name.clone(),
        template: if r.template.trim().is_empty() {
            "{{filename}}".into()
        } else {
            r.template.clone()
        },
        month_locale: r.month_locale.clone(),
    }
}

#[cfg(feature = "devices")]
fn video_folder(app: &App) -> Option<Folder> {
    app.config.devices.videos.as_ref()?;
    Some(Folder {
        name: VIDEOS.into(),
        immich: None,
    })
}

#[cfg(not(feature = "devices"))]
fn video_folder(_app: &App) -> Option<Folder> {
    None
}

/// The kinds this server files: those with a folder to go to.
pub fn offered(app: &App) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|k| {
            if *k == Kind::Clips && !cfg!(all(feature = "devices", feature = "video")) {
                return false;
            }
            !folders(app, *k).is_empty()
        })
        .collect()
}

/// The configuration's scheme for `kind`: what is in force while nothing is saved, exactly as before there were
/// storage settings.
pub(crate) fn configured(app: &App, kind: Kind) -> Option<Scheme> {
    match kind {
        Kind::Photos => configured_photos(app),
        _ => configured_videos(app),
    }
}

#[cfg(feature = "intake")]
fn configured_photos(app: &App) -> Option<Scheme> {
    #[cfg(all(feature = "devices", feature = "video"))]
    if let Some(name) = &app.config.push.photos {
        return app.config.roots.iter().find(|r| &r.name == name).map(own);
    }
    app.config.intake_root().map(own)
}

#[cfg(not(feature = "intake"))]
fn configured_photos(_app: &App) -> Option<Scheme> {
    None
}

#[cfg(feature = "devices")]
fn configured_videos(app: &App) -> Option<Scheme> {
    let c = &app.config.devices;
    c.videos.as_ref()?;
    Some(Scheme {
        folder: VIDEOS.into(),
        template: c.videos_template.clone(),
        month_locale: c.videos_month_locale.clone(),
    })
}

#[cfg(not(feature = "devices"))]
fn configured_videos(_app: &App) -> Option<Scheme> {
    None
}

/// The scheme `kind` is filed by now: the one saved here while its folder is still one of this server's, else the
/// configuration's. A folder Immich files keeps Immich's template. `None`: this server has nowhere for that kind.
pub(crate) fn scheme(app: &App, kind: Kind) -> Option<Scheme> {
    scheme_in(app, kind, &app.storage.saved())
}

/// `scheme`, by the settings `saved`.
fn scheme_in(app: &App, kind: Kind, saved: &Saved) -> Option<Scheme> {
    let Some(s) = saved.kinds.get(&kind) else {
        return configured(app, kind);
    };
    match folder(app, kind, &s.folder) {
        Some(Folder {
            immich: Some(own), ..
        }) => Some(own),
        Some(_) => Some(s.clone()),
        None => {
            tracing::warn!(
                "storage: {} saved for {kind:?} is no longer one of this server's folders: the configuration's stands",
                s.folder
            );
            configured(app, kind)
        }
    }
}

/// Every scheme `kind` has been filed by, the one in force first, then the earlier ones and the configuration's:
/// where something filed before is looked for.
#[cfg(feature = "devices")]
pub(crate) fn schemes(app: &App, kind: Kind) -> Vec<Scheme> {
    let mut out: Vec<Scheme> = scheme(app, kind).into_iter().collect();
    let earlier = app
        .storage
        .saved()
        .earlier
        .remove(&kind)
        .unwrap_or_default();
    for s in earlier.into_iter().chain(configured(app, kind)) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// The folder named `name` that `kind` can be filed in, where it is.
pub(crate) fn folder(app: &App, kind: Kind, name: &str) -> Option<Folder> {
    folders(app, kind).into_iter().find(|f| f.name == name)
}

/// The folders under its folder `scheme` files an arrival of `day` (`yyyy-mm-dd`) in. `None` for a day that is not a
/// date, or a scheme whose folders would lead outside its folder.
pub(crate) fn dir_for(scheme: &Scheme, day: &str) -> Option<PathBuf> {
    let date = tonality_template::parse_capture_date(day)?;
    let dir = PathBuf::from(tonality_template::render_dir(
        &scheme.template,
        date,
        &scheme.month_locale,
    ));
    dir.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then_some(dir)
}

/// The scheme photos are filed by in the photo folder `name` (a plan's, kept with its upload), else in the one photos
/// go to now: the setting's where it names that folder, else the folder's own. With the root.
#[cfg(feature = "intake")]
pub(crate) fn photos_in<'a>(
    app: &'a App,
    name: Option<&str>,
) -> Option<(&'a crate::config::Root, Scheme)> {
    let now = scheme(app, Kind::Photos);
    let name = name.or(now.as_ref().map(|s| s.folder.as_str()))?;
    let root = app.config.roots.iter().find(|r| r.name == name)?;
    let s = match now {
        Some(s) if s.folder == name && !immich_files(root) => s,
        _ => own(root),
    };
    Some((root, s))
}

/// Today, `yyyy-mm-dd`, as this server's clock has it (UTC).
fn today() -> String {
    tonality_xmp::utc_now()[..10].to_string()
}

/// Where `kind` goes by `scheme` for `day`, inside its folder: the day's folders and a file such a kind sends.
fn example_path(kind: Kind, scheme: &Scheme, day: &str) -> Option<String> {
    let dir = dir_for(scheme, day)?;
    Some(
        dir.join(kind.example_file(day))
            .to_string_lossy()
            .into_owned(),
    )
}

/// The folder and the path shown as one: `Library › 2026/12.December/2026-12-26/IMG_0001.DNG`.
fn joined(folder: &str, path: &str) -> String {
    format!("{folder} › {path}")
}

/// The name the person's Immich goes by where a kind is sent there.
const IMMICH: &str = "Your Immich library";

/// Whether the phone's films and pictures go to the asking person's Immich here (`immich_footage`).
async fn imports_in_immich(app: &App) -> bool {
    #[cfg(all(feature = "devices", feature = "immich", feature = "video"))]
    return crate::immich_footage::target(app).await.is_some();
    #[cfg(not(all(feature = "devices", feature = "immich", feature = "video")))]
    {
        let _ = app;
        false
    }
}

/// Where one kind goes, as both routes answer it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Where {
    pub kind: Kind,
    pub label: &'static str,
    /// The folder by its name here (`Library`, `Videos`), or `Your Immich library`.
    pub folder: String,
    /// `None` where Immich files it with a template of its own this server doesn't know.
    pub template: Option<String>,
    pub month_locale: Option<String>,
    /// An example inside the folder, for the day asked about: `2026/12.December/2026-12-26/IMG_0001.DNG`.
    pub path: Option<String>,
    /// The folder and the path as one line, to show as it is.
    pub example: String,
    /// Immich decides where it goes: Immich's own library, or a folder Immich files.
    pub immich: bool,
}

/// Where each kind this server takes goes, for `day`: only the kinds that have somewhere to go now.
async fn answer(app: &App, day: &str) -> Vec<Where> {
    answer_all(app, day)
        .await
        .into_iter()
        .filter(|w| !w.folder.is_empty())
        .collect()
}

/// `answer`, with each kind this server could take but has no folder for yet (`folder` empty): the page offers its
/// folders.
async fn answer_all(app: &App, day: &str) -> Vec<Where> {
    let immich_imports = imports_in_immich(app).await;
    let mut out = Vec::new();
    for kind in offered(app) {
        if kind == Kind::Imports && immich_imports {
            out.push(Where {
                kind,
                label: kind.label(),
                folder: IMMICH.into(),
                template: None,
                month_locale: None,
                path: None,
                example: format!("{IMMICH}, filed by Immich's storage template"),
                immich: true,
            });
            continue;
        }
        let Some(s) = scheme(app, kind) else {
            out.push(Where {
                kind,
                label: kind.label(),
                folder: String::new(),
                template: None,
                month_locale: None,
                path: None,
                example: "Not taken here yet: choose a folder for them.".into(),
                immich: false,
            });
            continue;
        };
        let immich = folder(app, kind, &s.folder).is_some_and(|f| f.immich.is_some());
        let path = example_path(kind, &s, day);
        out.push(Where {
            kind,
            label: kind.label(),
            example: path.as_deref().map_or_else(
                || format!("{}: its scheme leads outside it", s.folder),
                |p| joined(&s.folder, p),
            ),
            folder: s.folder,
            template: Some(s.template),
            month_locale: Some(s.month_locale),
            path,
            immich,
        });
    }
    out
}

/// Why `scheme` can't be saved for `kind`, in a sentence, if it can't.
fn refusal(app: &App, kind: Kind, scheme: &Scheme) -> Option<String> {
    let folders = folders(app, kind);
    if folders.is_empty() || !offered(app).contains(&kind) {
        return Some(format!(
            "This server has no folder for {}.",
            kind.label().to_lowercase()
        ));
    }
    let Some(f) = folders.iter().find(|f| f.name == scheme.folder) else {
        let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
        return Some(if names.len() == 1 {
            format!("{} go into {} only.", kind.label(), names[0])
        } else {
            format!(
                "{} isn't one of this server's folders for {}: choose {}.",
                scheme.folder,
                kind.label().to_lowercase(),
                names.join(" or ")
            )
        });
    };
    if let Some(own) = &f.immich {
        if own.template != scheme.template || own.month_locale != scheme.month_locale {
            return Some(format!(
                "Immich files what is in {} by its own scheme, which can't be changed here.",
                f.name
            ));
        }
        return None;
    }
    if let Err(why) = tonality_template::check(&scheme.template) {
        return Some(why);
    }
    if !tonality_template::MONTH_LOCALES.contains(&scheme.month_locale.as_str()) {
        return Some(
            "Months can be named in English, French, German, Spanish, Italian, Portuguese or Dutch.".into(),
        );
    }
    None
}

/// The answer of `GET /api/settings/storage`, for the page.
async fn page(app: &App) -> Value {
    let day = today();
    let saved = app.storage.saved();
    let kinds: Vec<Value> = answer_all(app, &day)
        .await
        .into_iter()
        .map(|w| {
            let kind = w.kind;
            let locale = w.month_locale.clone().unwrap_or_else(english);
            let folders = folders(app, kind);
            // A kind with no folder yet: its presets as they would be in the first it may go to.
            let shown = match w.folder.as_str() {
                "" => folders.first().map(|f| f.name.clone()).unwrap_or_default(),
                f => f.to_string(),
            };
            let presets: Vec<Value> = PRESETS
                .iter()
                .map(|(name, template)| {
                    let s = Scheme {
                        folder: shown.clone(),
                        template: (*template).into(),
                        month_locale: locale.clone(),
                    };
                    let path = example_path(kind, &s, &day);
                    json!({
                        "name": name, "template": template,
                        "example": path.as_deref().map(|p| joined(&shown, p)), "path": path,
                    })
                })
                .collect();
            let folders: Vec<Value> = folders
                .into_iter()
                .map(|f| json!({ "name": f.name, "immich": f.immich.is_some(), "own": f.immich }))
                .collect();
            let mut v = serde_json::to_value(&w).unwrap_or_default();
            v["setHere"] = json!(saved.kinds.contains_key(&kind));
            v["configured"] = json!(configured(app, kind));
            v["folders"] = json!(folders);
            v["presets"] = json!(presets);
            v
        })
        .collect();
    let may_change = crate::person::administers(app);
    json!({
        "revision": saved.revision,
        "day": day,
        "kinds": kinds,
        "languages": LANGUAGES.iter().map(|(code, name)| json!({ "code": code, "name": name })).collect::<Vec<_>>(),
        "mayChange": may_change,
        "who": who(app),
    })
}

/// Who may change the settings, in a sentence for those who may not.
fn who(app: &App) -> &'static str {
    #[cfg(feature = "immich")]
    if app.signin.is_some() {
        return "Only this server's administrator, an Immich administrator, changes where files go.";
    }
    let _ = app;
    "Anyone using this server changes where files go: it has no sign-in."
}

/// `GET /api/settings/storage` — where each kind this server takes goes (`kinds`: each with its folder, scheme,
/// language, an example for today, whether Immich decides it, whether it was set here rather than in the
/// configuration and the configuration's, the folders it may go to and the presets with their examples), the
/// languages months can be named in, and whether whoever asks may change them (`mayChange`, else `who` may).
pub async fn get(State(app): State<Arc<App>>) -> Response {
    Json(page(&app).await).into_response()
}

/// `PUT /api/settings/storage { kinds: { photos: { folder, template, monthLocale } | null, … } }`: the kinds named
/// are set, `null` back to the configuration's; the others stay. Each is checked first, and nothing is saved if one
/// is refused (`422`, why in a sentence). The server's administrator's alone (`403`). Answered as `GET`.
pub async fn put(State(app): State<Arc<App>>, Json(change): Json<Change>) -> Response {
    if !crate::person::administers(&app) {
        return refuse(
            StatusCode::FORBIDDEN,
            "Only this server's administrator changes where files go.",
        );
    }
    let immich_imports = imports_in_immich(&app).await;
    for (kind, s) in &change.kinds {
        let Some(s) = s else { continue };
        if *kind == Kind::Imports && immich_imports {
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The phone's films and pictures go to Immich, which files them itself.",
            );
        }
        if let Some(why) = refusal(&app, *kind, s) {
            return refuse(StatusCode::UNPROCESSABLE_ENTITY, &why);
        }
    }
    if let Err(e) = save(&app, &change).await {
        return crate::internal(e);
    }
    get(State(app)).await
}

/// What `PUT` changes.
#[derive(Debug, Deserialize)]
pub struct Change {
    #[serde(default)]
    pub kinds: BTreeMap<Kind, Option<Scheme>>,
}

/// `change` saved: in the state directory, written whole and renamed into place, then in memory. Each kind whose
/// scheme in force changes keeps the one it had among its earlier ones.
async fn save(app: &App, change: &Change) -> anyhow::Result<()> {
    let _saving = app.storage.saving.lock().await;
    let now = app.storage.saved();
    let mut next = now.clone();
    for (kind, s) in &change.kinds {
        match s {
            Some(s) => next.kinds.insert(*kind, s.clone()),
            None => next.kinds.remove(kind),
        };
    }
    next.revision += 1;
    for kind in Kind::ALL {
        if let Some(old) = scheme_in(app, kind, &now)
            && scheme_in(app, kind, &next).as_ref() != Some(&old)
        {
            let list = next.earlier.entry(kind).or_default();
            list.retain(|s| s != &old);
            list.insert(0, old);
            list.truncate(EARLIER);
        }
    }
    let bytes = serde_json::to_vec_pretty(&next)?;
    if let Some(dir) = app.storage.path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    crate::store::write_atomic(&app.storage.path, &bytes)
        .await
        .map_err(|e| e.context("saving the storage settings"))?;
    tracing::info!("storage: settings saved (revision {})", next.revision);
    *app.storage.saved.write().unwrap_or_else(|e| e.into_inner()) = next;
    Ok(())
}

/// `POST /api/settings/storage/example { kind, folder, template, monthLocale }` — where `kind` would go by that
/// scheme today, as the page shows it while it is written: `{ path, example }`, or why it can't be saved (`422`, a
/// sentence).
pub async fn example(State(app): State<Arc<App>>, Json(body): Json<Tried>) -> Response {
    if let Some(why) = refusal(&app, body.kind, &body.scheme) {
        return refuse(StatusCode::UNPROCESSABLE_ENTITY, &why);
    }
    let day = today();
    let path = example_path(body.kind, &body.scheme, &day);
    Json(json!({
        "example": path.as_deref().map(|p| joined(&body.scheme.folder, p)),
        "path": path,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
pub struct Tried {
    pub kind: Kind,
    #[serde(flatten)]
    pub scheme: Scheme,
}

fn refuse(status: StatusCode, why: &str) -> Response {
    (status, why.to_string()).into_response()
}

/// `GET /api/device/storage?day=yyyy-mm-dd` — where each kind goes on this server, for a paired device to show
/// before it sends (docs/DEVICES.md, "Where files go"): `{ revision, day, kinds: [Where] }`, the examples for `day`
/// (today, by this server's clock, where absent). A kind missing is one this server doesn't take. Its `ETag` is the
/// answer's own; `If-None-Match` with it is answered `304`, nothing else.
#[cfg(feature = "devices")]
pub async fn device(
    State(app): State<Arc<App>>,
    axum::extract::Query(q): axum::extract::Query<DayQuery>,
    headers: axum::http::HeaderMap,
) -> Response {
    use axum::http::header;
    use sha2::{Digest, Sha256};
    let day = match q.day {
        Some(d) if crate::footage::day_ok(&d) => d,
        Some(_) => {
            return refuse(
                StatusCode::BAD_REQUEST,
                "The day isn't a date (yyyy-mm-dd).",
            );
        }
        None => today(),
    };
    let body = json!({
        "revision": app.storage.revision(),
        "day": day,
        "kinds": answer(&app, &day).await,
    });
    let bytes = serde_json::to_vec(&body).unwrap_or_default();
    let tag = format!("\"{}\"", hex::encode(&Sha256::digest(&bytes)[..12]));
    let cache = [
        (header::ETAG, tag.clone()),
        (header::CACHE_CONTROL, "no-cache".to_string()),
    ];
    let matches = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == tag || t.trim() == "*"));
    if matches {
        return (StatusCode::NOT_MODIFIED, cache).into_response();
    }
    (
        cache,
        [(header::CONTENT_TYPE, "application/json".to_string())],
        bytes,
    )
        .into_response()
}

#[cfg(feature = "devices")]
#[derive(Debug, Deserialize)]
pub struct DayQuery {
    #[serde(default)]
    day: Option<String>,
}

/// What `GET /api/device/capabilities` says of the storage settings: where to read them, and their revision, so the
/// phone asks again only when it moved (or a day passed).
#[cfg(feature = "devices")]
pub fn capabilities(app: &App) -> Value {
    json!({ "path": "/api/device/storage", "revision": app.storage.revision() })
}

/// The storage settings against a server set as the owner's is: photos sent to a library by month, the editing folder
/// by day, the videos folder by month.
#[cfg(all(test, feature = "devices", feature = "video", feature = "intake"))]
mod tests {
    use super::*;
    use crate::footage;
    use axum::{Router, body::Body, http::HeaderMap, http::Request, http::header};
    use tower::ServiceExt;

    const BY_MONTH: &str = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}";
    const DAY: &str = "2026-12-17";

    struct Server {
        tmp: tempfile::TempDir,
        app: Arc<App>,
        routes: Router,
        token: String,
    }

    async fn server() -> Server {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        for d in ["editing", "library", "videos", "web"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        std::fs::write(t.join("web/index.html"), "<!doctype html>").unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = t.join("state");
        config.devices.videos = Some(t.join("videos"));
        config.devices.videos_reserve = 0;
        config.devices.videos_template = BY_MONTH.into();
        config.roots.push(crate::config::Root {
            intake: true,
            intake_limit: 0,
            template: "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into(),
            ..crate::config::Root::new("Editing", t.join("editing"))
        });
        config.roots.push(crate::config::Root {
            template: BY_MONTH.into(),
            ..crate::config::Root::new("Library", t.join("library"))
        });
        config.push.photos = Some("Library".into());
        let app = App::new(config).unwrap();
        let routes = crate::router(app.clone(), crate::web_dir(&t.join("web")));
        let mut s = Server {
            tmp,
            app,
            routes,
            token: String::new(),
        };
        let (_, pairing) = s
            .call("POST", "/api/devices/pairings", None, false, &[])
            .await;
        let (_, paired) = s
            .call(
                "POST",
                crate::devices::PAIR,
                Some(json!({ "code": pairing["code"], "name": "Storage phone" })),
                false,
                &[],
            )
            .await;
        s.token = paired["token"].as_str().unwrap().to_string();
        s
    }

    impl Server {
        fn at(&self, folder: &str) -> PathBuf {
            self.tmp.path().join(folder)
        }

        async fn send(
            &self,
            method: &str,
            path: &str,
            body: Option<Body>,
            json_body: bool,
            device: bool,
            headers: &[(&str, &str)],
        ) -> (StatusCode, HeaderMap, Value) {
            let mut r = Request::builder()
                .method(method)
                .uri(path)
                .header("x-forwarded-proto", "https")
                .header("x-forwarded-for", "203.0.113.7");
            if device {
                r = r.header(header::AUTHORIZATION, format!("Bearer {}", self.token));
            }
            if json_body {
                r = r.header(header::CONTENT_TYPE, "application/json");
            }
            for (k, v) in headers {
                r = r.header(*k, *v);
            }
            let resp = self
                .routes
                .clone()
                .oneshot(r.body(body.unwrap_or_default()).unwrap())
                .await
                .unwrap();
            let (status, headers) = (resp.status(), resp.headers().clone());
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            let v = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
            (status, headers, v)
        }

        async fn call(
            &self,
            method: &str,
            path: &str,
            body: Option<Value>,
            device: bool,
            headers: &[(&str, &str)],
        ) -> (StatusCode, Value) {
            let json_body = body.is_some();
            let (status, _, v) = self
                .send(
                    method,
                    path,
                    body.map(|b| Body::from(b.to_string())),
                    json_body,
                    device,
                    headers,
                )
                .await;
            (status, v)
        }

        async fn put(&self, kinds: Value) -> (StatusCode, Value) {
            self.call(
                "PUT",
                "/api/settings/storage",
                Some(json!({ "kinds": kinds })),
                false,
                &[],
            )
            .await
        }

        /// A computer's file planned: its entry in the plan, and the plan's id.
        async fn plan(&self, path: &str, bytes: &[u8]) -> (Value, Value) {
            let (status, plan) = self
                .call(
                    "POST",
                    "/api/push/plan",
                    Some(json!({ "files": [
                        { "path": path, "size": bytes.len(), "modified": 1_766_000_000_000i64, "day": DAY }
                    ] })),
                    false,
                    &[],
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{plan}");
            (plan["files"][0].clone(), plan["plan"].clone())
        }

        /// A computer's file planned and sent whole: the last piece's answer.
        async fn sent(&self, path: &str, bytes: &[u8]) -> Value {
            let (_, plan) = self.plan(path, bytes).await;
            let (status, up) = self
                .call(
                    "POST",
                    "/api/push/uploads",
                    Some(json!({ "plan": plan, "path": path })),
                    false,
                    &[],
                )
                .await;
            assert!(status.is_success(), "{up}");
            let id = up["id"].as_str().unwrap();
            let (status, _, done) = self
                .send(
                    "PATCH",
                    &format!("/api/push/uploads/{id}"),
                    Some(Body::from(bytes.to_vec())),
                    false,
                    false,
                    &[(footage::OFFSET, "0")],
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{done}");
            done
        }
    }

    fn inside(path: &FsPath, root: &FsPath) -> String {
        path.strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    /// With nothing saved, every kind is filed exactly as the configuration filed it before there were storage
    /// settings: photos to `[push] photos` by its template, the videos folder's kinds by `videos_template`.
    #[tokio::test]
    async fn nothing_saved_files_as_the_configuration_says() {
        let s = server().await;
        for kind in Kind::ALL {
            assert_eq!(scheme(&s.app, kind), configured(&s.app, kind), "{kind:?}");
        }
        let (dir, root, name) = crate::push::photo_dir(&s.app, None, DAY).unwrap();
        assert_eq!(
            (name.as_str(), inside(&dir, &root)),
            ("Library", "2026/12.December/2026-12-17".into())
        );
        let videos = s.at("videos");
        let clips = footage::day_dir(&s.app, Kind::Clips, &videos, DAY).unwrap();
        assert_eq!(inside(&clips, &videos), "2026/12.December/2026-12-17");
        let take = footage::place(&s.app, &videos, DAY, "run-1/take-01").unwrap();
        assert_eq!(
            inside(&take, &videos),
            "2026/12.December/2026-12-17/run-1/take-01"
        );
        let imports = footage::place(&s.app, &videos, DAY, "imported").unwrap();
        assert_eq!(
            inside(&imports, &videos),
            "2026/12.December/2026-12-17/imported"
        );
        // The editing folder's uploads keep its own template: photos are sent to the library.
        let (_, own) = photos_in(&s.app, Some("Editing")).unwrap();
        assert_eq!(own.template, "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}");
        let (status, page) = s
            .call("GET", "/api/settings/storage", None, false, &[])
            .await;
        assert_eq!(status, StatusCode::OK);
        let kinds = page["kinds"].as_array().unwrap();
        assert_eq!(kinds.len(), 4, "{page}");
        assert!(kinds.iter().all(|k| k["setHere"] == false), "{page}");
        assert_eq!(page["mayChange"], true);
        assert_eq!(page["revision"], 0);
        let photos = &kinds[0];
        assert_eq!(photos["folders"].as_array().unwrap().len(), 2, "{photos}");
        assert_eq!(photos["presets"][0]["name"], "By day");
        assert!(
            photos["presets"][3]["example"]
                .as_str()
                .unwrap()
                .starts_with("Library › IMG_0001.DNG"),
            "{photos}"
        );
    }

    /// A scheme saved files the next arrival by it: a photo into the folder now chosen, a camera's clip and a new
    /// take by theirs. What was filed before stays where it is and is still known as here; a take begun under the
    /// configuration's scheme goes on filling where it began. `null` goes back to the configuration's.
    #[tokio::test]
    async fn a_saved_scheme_files_what_arrives_next_and_moves_nothing() {
        let s = server().await;
        let first: Vec<u8> = (0..2000u32).map(|i| (i % 251) as u8).collect();
        let done = s.sent("CARD/DSC_0001.NEF", &first).await;
        assert_eq!(done["path"], "2026/12.December/2026-12-17/DSC_0001.NEF");
        let before = s.at("library/2026/12.December/2026-12-17/DSC_0001.NEF");
        assert!(before.is_file());
        let videos = s.at("videos");
        let begun = videos.join("2026/12.December/2026-12-17/run-20261217-101500-a/take-01");
        std::fs::create_dir_all(&begun).unwrap();
        std::fs::write(begun.join("mosaic.json"), "{}").unwrap();

        let (status, page) = s
            .put(json!({
                "photos": { "folder": "Editing", "template": "{{y}}/{{filename}}", "monthLocale": "en" },
                "clips": { "folder": "Videos", "template": "{{filename}}" },
                "takes": { "folder": "Videos", "template": "{{y}}/{{y}}-{{MM}}/{{filename}}", "monthLocale": "fr" },
            }))
            .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["revision"], 1);
        assert_eq!(page["kinds"][0]["folder"], "Editing");
        assert_eq!(page["kinds"][0]["setHere"], true);
        assert!(s.at("state/settings/storage.json").is_file());

        // Filed before: where it was, already here.
        let (again, _) = s.plan("CARD/DSC_0001.NEF", &first).await;
        assert_eq!(
            (&again["state"], &again["folder"], &again["dest"]),
            (
                &json!("here"),
                &json!("Library"),
                &json!("2026/12.December/2026-12-17/DSC_0001.NEF")
            ),
            "{again}"
        );
        // The next photo, by the scheme saved.
        let second: Vec<u8> = (0..3000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (planned, _) = s.plan("CARD/DSC_0002.NEF", &second).await;
        assert_eq!(
            (&planned["folder"], &planned["dest"]),
            (&json!("Editing"), &json!("2026/DSC_0002.NEF"))
        );
        let done = s.sent("CARD/DSC_0002.NEF", &second).await;
        assert_eq!(done["path"], "2026/DSC_0002.NEF", "{done}");
        assert_eq!(
            std::fs::read(s.at("editing/2026/DSC_0002.NEF")).unwrap(),
            second
        );
        assert_eq!(std::fs::read(&before).unwrap(), first, "nothing moved");
        // A camera's clip in the videos folder itself.
        let (clip, _) = s.plan("CARD/PRIVATE/M4ROOT/CLIP/C0001.MP4", b"clip").await;
        assert_eq!(clip["dest"], "C0001.MP4", "{clip}");
        // The take begun goes on where it began; a new one by the scheme saved.
        let more =
            footage::place(&s.app, &videos, DAY, "run-20261217-101500-a/take-01/ref").unwrap();
        assert_eq!(more, begun.join("ref"));
        let fresh = footage::place(&s.app, &videos, DAY, "run-20261217-120000-b/take-01").unwrap();
        assert_eq!(
            inside(&fresh, &videos),
            "2026/2026-12/run-20261217-120000-b/take-01"
        );
        assert_eq!(
            footage::filed(&s.app, DAY, "run-20261217-101500-a/take-01", "mosaic.json"),
            Some(begun.join("mosaic.json")),
            "found where it is"
        );

        // Back to the configuration's: the next photo goes to the library again.
        let (status, page) = s.put(json!({ "photos": null })).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(
            (
                &page["revision"],
                &page["kinds"][0]["folder"],
                &page["kinds"][0]["setHere"]
            ),
            (&json!(2), &json!("Library"), &json!(false))
        );
        let (planned, _) = s.plan("CARD/DSC_0003.NEF", b"third").await;
        assert_eq!(planned["dest"], "2026/12.December/2026-12-17/DSC_0003.NEF");
        // Read again as the server starts: the same.
        let reread = Storage::load(&s.app.config.server.state_dir);
        assert_eq!(reread.revision(), 2);
        assert_eq!(
            reread.saved().kinds.get(&Kind::Clips).unwrap().template,
            "{{filename}}"
        );
        assert_eq!(
            reread.saved().earlier.get(&Kind::Takes).unwrap()[0].template,
            BY_MONTH,
            "the takes' scheme before is kept, to find a take begun under it"
        );
    }

    /// A scheme is refused, with a sentence, where its folder doesn't take its kind, where it would lead outside the
    /// folder, or name the months in a language there is none for; one refused saves nothing of the rest.
    #[tokio::test]
    async fn a_scheme_that_cant_file_is_refused() {
        let s = server().await;
        for (kinds, says) in [
            (
                json!({ "photos": { "folder": "Videos", "template": BY_MONTH } }),
                "Videos isn't one of this server's folders for photos: choose Editing or Library.",
            ),
            (
                json!({ "clips": { "folder": "Library", "template": BY_MONTH } }),
                "A camera's clips go into Videos only.",
            ),
            (
                json!({ "takes": { "folder": "Videos", "template": "{{y}}/../../{{filename}}" } }),
                "The scheme leads outside its folder.",
            ),
            (
                json!({ "imports": { "folder": "Videos", "template": BY_MONTH, "monthLocale": "xx" } }),
                "Months can be named in English, French, German, Spanish, Italian, Portuguese or Dutch.",
            ),
            (
                json!({
                    "photos": { "folder": "Editing", "template": "{{y}}/{{filename}}" },
                    "takes": { "folder": "Videos", "template": "{{album}}/{{filename}}" },
                }),
                "{{album}} has no value when a file arrives",
            ),
        ] {
            let (status, why) = s.put(kinds.clone()).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{kinds}");
            assert!(why.as_str().unwrap().starts_with(says), "{kinds}: {why}");
        }
        assert_eq!(s.app.storage.revision(), 0, "nothing saved");
        assert_eq!(scheme(&s.app, Kind::Photos).unwrap().folder, "Library");
        let (status, why) = s
            .call(
                "POST",
                "/api/settings/storage/example",
                Some(json!({ "kind": "takes", "folder": "Videos", "template": "{{y}}/.hidden/{{filename}}" })),
                false,
                &[],
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(why.as_str().unwrap().contains("starts with a dot"), "{why}");
        let (status, shown) = s
            .call(
                "POST",
                "/api/settings/storage/example",
                Some(json!({ "kind": "takes", "folder": "Videos", "template": "{{y}}/{{filename}}" })),
                false,
                &[],
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        let path = shown["path"].as_str().unwrap();
        assert!(
            path.ends_with("-101500-camera/take-01/mosaic.mov"),
            "{shown}"
        );
        assert_eq!(shown["example"], format!("Videos › {path}"));
    }

    /// The phone reads where each kind goes, by its token: each kind's folder, scheme and example for the day it
    /// asks about, whether Immich decides it, and the settings' revision; asked again with the answer's `ETag`, `304`
    /// until something changes.
    #[tokio::test]
    async fn the_phone_reads_where_each_kind_goes() {
        let s = server().await;
        let at = "/api/device/storage?day=2026-12-26";
        let (status, headers, v) = s.send("GET", at, None, false, true, &[]).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        assert_eq!(v["revision"], 0);
        assert_eq!(v["day"], "2026-12-26");
        let kinds = v["kinds"].as_array().unwrap();
        let of = |k: &str| kinds.iter().find(|w| w["kind"] == k).unwrap().clone();
        assert_eq!(
            of("photos"),
            json!({
                "kind": "photos", "label": "Photos", "folder": "Library", "template": BY_MONTH,
                "monthLocale": "en", "path": "2026/12.December/2026-12-26/IMG_0001.DNG",
                "example": "Library › 2026/12.December/2026-12-26/IMG_0001.DNG", "immich": false,
            })
        );
        assert_eq!(of("clips")["path"], "2026/12.December/2026-12-26/C0001.MP4");
        assert_eq!(
            of("takes")["example"],
            "Videos › 2026/12.December/2026-12-26/run-20261226-101500-camera/take-01/mosaic.mov"
        );
        assert_eq!(
            of("imports")["path"],
            "2026/12.December/2026-12-26/imported/IMG_0002.MOV"
        );
        let tag = headers[header::ETAG].to_str().unwrap().to_string();
        let (status, _, v) = s
            .send("GET", at, None, false, true, &[("if-none-match", &tag)])
            .await;
        assert_eq!((status, v), (StatusCode::NOT_MODIFIED, json!("")));
        let (status, _) = s.call("GET", at, None, false, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "a device's alone");
        let (status, _) = s
            .call("GET", "/api/device/storage?day=26-12-2026", None, true, &[])
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (_, caps) = s
            .call("GET", "/api/device/capabilities", None, true, &[])
            .await;
        assert_eq!(
            caps["storage"],
            json!({ "path": "/api/device/storage", "revision": 0 })
        );
        // Changed: the same tag is answered with the new settings.
        s.put(json!({ "clips": { "folder": "Videos", "template": "{{filename}}" } }))
            .await;
        let (status, headers, v) = s
            .send("GET", at, None, false, true, &[("if-none-match", &tag)])
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_ne!(headers[header::ETAG].to_str().unwrap(), tag);
        assert_eq!(v["revision"], 1);
        assert_eq!(
            v["kinds"].as_array().unwrap()[1]["example"],
            "Videos › C0001.MP4"
        );
        // A device never sets them: there is no such route for it.
        let (status, _) = s
            .call(
                "PUT",
                "/api/device/storage",
                Some(json!({ "kinds": {} })),
                true,
                &[],
            )
            .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }

    /// A server whose photos had nowhere to go (no editing folder, no `[push] photos`) offers its photo folders on
    /// the page, tells the phone nothing of photos, and files them once a folder is chosen.
    #[tokio::test]
    async fn photos_with_nowhere_to_go_are_given_a_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let library = tmp.path().join("library");
        std::fs::create_dir_all(&library).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config
            .roots
            .push(crate::config::Root::new("Library", &library));
        let app = App::new(config).unwrap();
        assert_eq!(scheme(&app, Kind::Photos), None);
        let page = page(&app).await;
        let photos = &page["kinds"][0];
        assert_eq!(
            (&photos["kind"], &photos["folder"]),
            (&json!("photos"), &json!("")),
            "{page}"
        );
        assert_eq!(photos["folders"][0]["name"], "Library");
        assert_eq!(
            photos["presets"][2]["example"],
            format!("Library › {}/IMG_0001.DNG", &today()[..4])
        );
        assert!(
            answer(&app, DAY).await.is_empty(),
            "the phone is told of no photos"
        );
        assert!(crate::push::photo_dir(&app, None, DAY).is_err());
        let change: Change = serde_json::from_value(json!({
            "kinds": { "photos": { "folder": "Library", "template": "{{y}}/{{filename}}" } }
        }))
        .unwrap();
        assert_eq!(
            refusal(
                &app,
                Kind::Photos,
                change.kinds[&Kind::Photos].as_ref().unwrap()
            ),
            None
        );
        save(&app, &change).await.unwrap();
        let (dir, _, name) = crate::push::photo_dir(&app, None, DAY).unwrap();
        assert_eq!((name.as_str(), dir), ("Library", library.join("2026")));
    }

    /// With sign-in, only an Immich administrator saves them; anyone signed in reads them, told who may.
    #[cfg(feature = "immich")]
    #[tokio::test]
    async fn only_the_administrator_saves_them() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("videos")).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.immich.url = "http://127.0.0.1:9".into();
        config.devices.videos = Some(tmp.path().join("videos"));
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/settings/storage", axum::routing::get(get).put(put))
            .with_state(app.clone());
        let person = |admin: bool| crate::person::Person {
            id: "u1".into(),
            name: String::new(),
            email: String::new(),
            api_key: String::new(),
            storage_label: None,
            admin,
        };
        let ask = |method: &str, body: Option<Value>| {
            let r = Request::builder()
                .method(method)
                .uri("/api/settings/storage");
            match body {
                Some(b) => r
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(b.to_string()))
                    .unwrap(),
                None => r.body(Body::empty()).unwrap(),
            }
        };
        let change = json!({ "kinds": { "takes": { "folder": "Videos", "template": "{{y}}/{{filename}}" } } });
        let (r, c) = (routes.clone(), change.clone());
        let resp = crate::person::run_as(person(false), async move {
            r.oneshot(ask("PUT", Some(c))).await.unwrap()
        })
        .await;
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        let why = axum::body::to_bytes(resp.into_body(), 1 << 16)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&why),
            "Only this server's administrator changes where files go."
        );
        let r = routes.clone();
        let resp = crate::person::run_as(person(false), async move {
            r.oneshot(ask("GET", None)).await.unwrap()
        })
        .await;
        let page: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(page["mayChange"], false);
        assert!(
            page["who"]
                .as_str()
                .unwrap()
                .contains("Immich administrator"),
            "{page}"
        );
        let r = routes.clone();
        let resp = crate::person::run_as(person(true), async move {
            r.oneshot(ask("PUT", Some(change))).await.unwrap()
        })
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(app.storage.revision(), 1);
    }
}
