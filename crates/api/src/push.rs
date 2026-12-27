// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Send footage (modules `devices` and `video`, with `intake` for photos; docs/VIDEO.md, "Send footage"): a folder
//! from a computer — a camera's card, the phone's library drive, any folder — sent into the folders this server
//! already reads, each file where its kind goes:
//!
//! - **photos** (what the editor opens, and their `.xmp`) into the photos' folder, filed by its scheme on the day the
//!   photo was taken, as `intake` files an upload;
//! - **a camera's clips** (and Sony's `…M01.XML` beside them) into the videos folder, in the day's folder itself, by
//!   the clips' scheme, under their own names;
//! - **the phone's takes** (a folder with a `mosaic.json`, its `ref/` and every other file of it) as the phone's own
//!   take uploads file them (`footage::place`);
//! - **the phone's panoramas** (a folder with a `panorama.json`: its package, every file of it) whole into this
//!   server's own storage, outside what Immich scans (`panoramas`), merged there into one DNG filed as a photo;
//! - **the phone's films and pictures** (its library's `Videos/` and `Pictures/`) as the phone's imports are, in the
//!   day's `imported` folder, or in the person's Immich where footage goes there; its `Exports/` as a camera's clips,
//!   offered unticked.
//!
//! Each kind's folder and scheme are the storage settings' (`storage`, Settings → Storage), read as each file is
//! planned and filed: the configuration's (`[push] photos` or the editing folder, by that root's template;
//! `[devices] videos_template`) until one is saved. A plan names the photo folder it sends each photo to, and its
//! upload keeps it, so what a plan said is where the file goes; what was filed before stays where it is.
//!
//! A plan comes first (`POST /api/push/plan`): the list of files (path, size, when modified), answered per file with
//! its kind, where it would go, and whether it is already there, so nothing is sent twice. Then each file is sent in
//! pieces as the phone's footage is (`footage.rs`): an upload made from the plan, each piece appended where the file
//! stands, the last one filing it. A partial file waits on the disk it is going to, so an interrupted file resumes
//! where it stopped, even after the page was closed, and filing it is a rename. Nothing is held whole in memory.
//!
//! The browser's routes are under `/api/push`, behind whatever guards the editor. A paired device (the command-line
//! tool to come) is to call the same handlers under `/api/device/push`, by its token: they take the device when there
//! is one.

use std::collections::HashMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::App;
use crate::devices::Device;
use crate::footage::{self, INCOMING, OFFSET, PIECE, refuse};

/// `[push]`: Send footage's settings.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PushConfig {
    /// The name of the root (`[[roots]] name`) photos sent from a computer are filed in, by that root's storage
    /// template: a library Immich scans, say. Unset: the editing folder (module `intake`), where there is one. New
    /// files are only ever added there, never one there moved, renamed or replaced. Settings → Storage may choose
    /// another (`storage`).
    #[serde(default)]
    pub photos: Option<String>,
}

/// The root photos are sent into: the one named (a plan's), else the photos' folder now (`storage`).
#[cfg(feature = "intake")]
fn photo_root<'a>(app: &'a App, folder: Option<&str>) -> Option<&'a crate::config::Root> {
    crate::storage::photos_in(app, folder).map(|(r, _)| r)
}

/// The photo folder a record made before plans named theirs went to: the configuration's.
#[cfg(feature = "intake")]
fn kept_folder(app: &App, folder: Option<&str>) -> Option<String> {
    folder
        .map(str::to_string)
        .or_else(|| crate::storage::configured(app, crate::storage::Kind::Photos).map(|s| s.folder))
}

/// How many photos the photo root may hold, 0 for no limit: only the editing folder has a limit.
#[cfg(feature = "intake")]
fn photo_limit(root: &crate::config::Root) -> usize {
    if root.intake { root.intake_limit } else { 0 }
}

/// Bytes free on the disk `path` is on, or would be on once made: its nearest folder that exists is asked.
fn free_near(path: &FsPath) -> u64 {
    path.ancestors()
        .find(|p| p.exists())
        .and_then(footage::free_bytes)
        .unwrap_or(0)
}

/// The end of a partial file's name (`Upload::part`).
pub(crate) const PART: &str = ".push.part";

/// The store's kind: uploads under way, by id.
const UPLOADS: &str = "push-uploads";
/// The store's kind: where each file sent landed, by `filed_key`, so a file sent before is known again even where
/// its own date put it in another day's folder than its modified time says.
const FILED: &str = "push-filed";
/// How long a plan is kept: an upload is made from one.
const PLAN_KEPT: Duration = Duration::from_secs(24 * 3600);
/// The most files one plan may list.
const PLAN_FILES: usize = 50_000;
/// The largest sidecar (an `.xmp`, a clip's `.XML`, a take's `ref/` frame is not one): a sidecar is small text.
const SIDECAR_LIMIT: u64 = 64 << 20;

/// The folders of the phone's library drive, as the phone names them, at the top of what was chosen (or one folder
/// down): what tells it from a camera's card. `Videos` alone is too common a name to tell anything.
const PHONE_MARKS: [&str; 4] = ["Takes", "Shots", "Pictures", "Exports"];

/// One file as the page or the tool lists it.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    /// Its path inside what was chosen, the chosen folder's own name first (`NIKON/DCIM/100NIKON/DSC_1234.NEF`).
    pub path: String,
    pub size: u64,
    /// When it was last modified, in milliseconds since 1970.
    #[serde(default)]
    pub modified: i64,
    /// That day where the file is, `yyyy-mm-dd` (the browser's own clock); read from `modified` where absent.
    #[serde(default)]
    pub day: Option<String>,
}

/// What a file is, for where it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A photo the editor opens.
    Photo,
    /// A film: a camera's clip, or the phone's (`imported`).
    Video,
    /// A still of the phone's library (`Pictures/`), placed on its timelines.
    Picture,
    /// A film the phone rendered (`Exports/`): offered, not ticked.
    Export,
    /// A file of one of the phone's takes.
    Take,
    /// A file of one of the phone's panoramas: its package, a folder holding `panorama.json` (`panoramas`).
    Panorama,
    /// A photo's `.xmp`, a clip's `.XML`: it goes where its photo or clip goes.
    Sidecar,
    /// Not something this server reads: never sent.
    Unknown,
    /// Left out on purpose: hidden files, the camera's thumbnails and its card's index.
    Skipped,
}

/// Where a file stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// To be sent.
    Send,
    /// Already here: the same name and size where it would go.
    Here,
    /// Readable, but this server can't take it now (`why`): no room, no folder for its kind, a name it can't keep.
    Refused,
    /// Not something this server reads.
    Unreadable,
    /// Left out on purpose.
    Skipped,
}

/// Which of this server's folders a file goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum To {
    /// The editing folder (module `intake`).
    Photos,
    /// The videos folder, `[devices] videos`.
    Videos,
    /// The person's Immich, where footage goes there (`immich_footage`).
    Immich,
    /// This server's own storage for panoramas' packages, `<state_dir>/panoramas` (`panoramas`).
    Panoramas,
}

/// One file of a plan, as answered, and as kept for its upload.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Planned {
    pub path: String,
    pub size: u64,
    pub modified: i64,
    pub kind: Kind,
    pub state: Standing,
    /// Ticked to be sent unless the person says otherwise: everything to send but the phone's exports.
    pub ticked: bool,
    /// The day it is filed under, `yyyy-mm-dd`: for a take, the day its run began; for anything else, the day its
    /// modified time says. A photo's or a clip's own date, read once it has arrived, wins over it.
    pub day: String,
    /// The name it is kept by here: its own, cleaned as the browser's imports are (`footage::kept_name`).
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<To>,
    /// Where it goes, or is, inside `to`'s folder (for Immich, the name it is sent as).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<String>,
    /// That folder, by the name this server gives it (a photo folder's `name`, `Videos`): where a photo goes is the
    /// plan's, kept with its upload, whatever Settings → Storage says by then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// For a take's file: the take, as the phone names it (`run-20261212-114726-camera/take-01`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<String>,
    /// For a take's file: the folder it is in inside the take (`ref`), empty for the take's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub within: String,
    /// For a panorama's file: its package, as the phone names its folder (`pano-…`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// For a panorama's file: whether its package is merged as soon as it is whole, or when asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<crate::panoramas::Merge>,
    /// For a sidecar: the path of the photo or clip it goes with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// Filed as the phone's imports are, in the day's `imported` folder (the phone's `Videos/` and `Pictures/`).
    #[serde(default)]
    pub imported: bool,
    /// Why it isn't sent, in a sentence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

impl Planned {
    fn new(l: &Listed, kind: Kind, name: String, day: String) -> Self {
        let state = match kind {
            Kind::Unknown => Standing::Unreadable,
            Kind::Skipped => Standing::Skipped,
            _ => Standing::Send,
        };
        Self {
            path: l.path.clone(),
            size: l.size,
            modified: l.modified,
            kind,
            state,
            ticked: state == Standing::Send && kind != Kind::Export,
            day,
            name,
            to: None,
            dest: None,
            folder: None,
            take: None,
            package: None,
            merge: None,
            within: String::new(),
            of: None,
            imported: false,
            why: None,
        }
    }

    fn not(mut self, state: Standing, why: &str) -> Self {
        self.state = state;
        self.ticked = false;
        self.why = Some(why.to_string());
        self
    }

    fn refused(&mut self, why: String) {
        self.state = Standing::Refused;
        self.ticked = false;
        self.why = Some(why);
    }

    /// A take's file, or a phone's film or picture: footage of the phone's, counted in its allowance.
    fn phone(&self) -> bool {
        self.kind == Kind::Take || self.imported
    }

    /// The take's folder as `footage::place` takes it: the take, then the folder inside it.
    fn take_path(&self) -> String {
        match (&self.take, self.within.as_str()) {
            (Some(t), "") => t.clone(),
            (Some(t), w) => format!("{t}/{w}"),
            (None, _) => String::new(),
        }
    }

    /// The phone sends a take's developed film to Immich where footage goes there, never its mosaic or sidecars.
    fn developed(&self) -> bool {
        self.kind == Kind::Take
            && self.within.is_empty()
            && self.name.starts_with("developed")
            && tonality_video::library::is_film(&self.name)
    }
}

/// The path's folders and name, or `None` for one that climbs (`..`).
fn segments(path: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = path
        .split(['/', '\\'])
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    (!parts.is_empty() && !parts.contains(&"..")).then_some(parts)
}

/// The day of `l`, `yyyy-mm-dd`: as the browser says it, else its modified time's (UTC), else today's.
fn day_of(l: &Listed) -> String {
    if let Some(d) = l.day.as_deref().filter(|d| footage::day_ok(d)) {
        return d.to_string();
    }
    let secs = if l.modified > 0 {
        l.modified / 1000
    } else {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    };
    let d = tonality_template::Date::from_unix(secs);
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

/// The day a run began, from the phone's name for it: `run-20261212-114726-…`.
fn run_day(run: &str) -> Option<String> {
    named_day(run, "run-")
}

/// The day in a name the phone gives: `<prefix>20261212…`.
fn named_day(name: &str, prefix: &str) -> Option<String> {
    let digits = name.strip_prefix(prefix)?.get(..8)?;
    let day = format!("{}-{}-{}", &digits[..4], &digits[4..6], &digits[6..]);
    footage::day_ok(&day).then_some(day)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn ext(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// What each listed file is, and the take or sidecar it belongs to, from the list alone: no file is read. Every
/// file is `send` but the unreadable and the skipped; where each goes is `settle`'s. Sidecars come after the rest,
/// so a photo or a clip is sent before what goes with it.
pub fn classify(list: &[Listed]) -> Vec<Planned> {
    let split: Vec<Option<Vec<&str>>> = list.iter().map(|l| segments(&l.path)).collect();
    // The phone's library: the folder holding `Takes`, `Shots`, `Pictures` or `Exports`, at the top or one down.
    let phone: Option<usize> = split
        .iter()
        .flatten()
        .find_map(|s| (0..s.len().saturating_sub(1).min(2)).find(|&i| PHONE_MARKS.contains(&s[i])));
    let phone_root: Option<Vec<&str>> = phone.and_then(|i| {
        split
            .iter()
            .flatten()
            .find(|s| s.len() > i + 1 && PHONE_MARKS.contains(&s[i]))
            .map(|s| s[..i].to_vec())
    });
    // The phone's takes: every folder holding a `mosaic.json`.
    let takes: Vec<Vec<&str>> = split
        .iter()
        .flatten()
        .filter(|s| s.last() == Some(&"mosaic.json"))
        .map(|s| s[..s.len() - 1].to_vec())
        .collect();
    // The phone's panoramas: every folder holding a `panorama.json`.
    let packages: Vec<Vec<&str>> = split
        .iter()
        .flatten()
        .filter(|s| s.last() == Some(&tonality_merge::package::FILE))
        .map(|s| s[..s.len() - 1].to_vec())
        .collect();
    let record_day = |folder: &[&str], record: &str| -> Option<String> {
        list.iter()
            .zip(&split)
            .find(|(_, s)| {
                s.as_ref()
                    .is_some_and(|s| s.len() == folder.len() + 1 && s[..folder.len()] == *folder)
                    && s.as_ref().and_then(|s| s.last().copied()) == Some(record)
            })
            .map(|(l, _)| day_of(l))
    };
    let mosaic_day = |take: &[&str]| record_day(take, "mosaic.json");
    // The files in each folder, by their names in lower case, for a sidecar to find its photo or clip.
    let mut by_dir: HashMap<String, Vec<(String, usize)>> = HashMap::new();
    for (i, s) in split.iter().enumerate() {
        if let Some(s) = s {
            by_dir
                .entry(s[..s.len() - 1].join("/"))
                .or_default()
                .push((s[s.len() - 1].to_ascii_lowercase(), i));
        }
    }

    let mut out: Vec<Planned> = Vec::with_capacity(list.len());
    let mut sidecars: Vec<Planned> = Vec::new();
    for (i, (l, s)) in list.iter().zip(&split).enumerate() {
        let day = day_of(l);
        let Some(s) = s else {
            out.push(
                Planned::new(l, Kind::Unknown, String::new(), day)
                    .not(Standing::Refused, "Its path leads out of the folder."),
            );
            continue;
        };
        let file = s[s.len() - 1];
        let dirs = &s[..s.len() - 1];
        if s.iter().any(|p| p.starts_with('.')) {
            out.push(
                Planned::new(l, Kind::Skipped, file.into(), day)
                    .not(Standing::Skipped, "A hidden file."),
            );
            continue;
        }
        let inside = |f: &&Vec<&str>| dirs.len() >= f.len() && dirs[..f.len()] == f[..];
        let take = takes.iter().filter(inside).max_by_key(|t| t.len());
        // A panorama's file: the deepest package folder it is in (deeper than any take it is also in). All of the
        // package goes, whatever its files are.
        if let Some(package) = packages
            .iter()
            .filter(inside)
            .max_by_key(|p| p.len())
            .filter(|p| take.is_none_or(|t| p.len() >= t.len()))
        {
            let name = package.last().copied().unwrap_or("");
            let within = dirs[package.len()..].join("/");
            let day = named_day(name, "pano-")
                .or_else(|| record_day(package, tonality_merge::package::FILE))
                .unwrap_or(day);
            let mut p = Planned::new(l, Kind::Panorama, file.into(), day);
            p.package = Some(name.to_string());
            p.within = within;
            if package.len() < 2 {
                p.refused(
                    "A panorama is sent with its own folder: choose the folder that holds it."
                        .into(),
                );
            } else if !crate::panoramas::plain(name) {
                p.refused(format!(
                    "The panorama {name} has a folder name this server can't keep (letters, digits, '.', '_' and \
                     '-')."
                ));
            } else if !footage::segment(file)
                || !p
                    .within
                    .split('/')
                    .filter(|w| !w.is_empty())
                    .all(footage::segment)
            {
                p.refused(format!(
                    "{} has a name this server can't keep in a panorama (letters, digits, '.', '_' and '-').",
                    l.path
                ));
            }
            out.push(p);
            continue;
        }
        // A take's file: the deepest take folder it is in. All of the take goes, whatever its files are.
        if let Some(take) = take {
            let name_of_take = take[take.len().saturating_sub(2)..].join("/");
            let within = dirs[take.len()..].join("/");
            let day = take
                .len()
                .checked_sub(2)
                .and_then(|r| run_day(take[r]))
                .or_else(|| take.last().and_then(|t| run_day(t)))
                .or_else(|| mosaic_day(take))
                .unwrap_or(day);
            let mut p = Planned::new(l, Kind::Take, file.into(), day);
            p.take = Some(name_of_take);
            p.within = within;
            if p.take.as_deref() == Some("") {
                p.refused(
                    "A take is sent with its own folder: choose the folder that holds it.".into(),
                );
            } else if !footage::take_ok(&p.take_path()) || !footage::segment(file) {
                p.refused(format!(
                    "{} has a name this server can't keep in a take (letters, digits, '.', '_' and '-').",
                    l.path
                ));
            }
            out.push(p);
            continue;
        }
        if dirs.iter().any(|d| d.eq_ignore_ascii_case("THMBNL")) {
            out.push(
                Planned::new(l, Kind::Skipped, file.into(), day)
                    .not(Standing::Skipped, "A thumbnail the camera made."),
            );
            continue;
        }
        if file.eq_ignore_ascii_case("MEDIAPRO.XML") {
            out.push(
                Planned::new(l, Kind::Skipped, file.into(), day)
                    .not(Standing::Skipped, "The card's own index of its clips."),
            );
            continue;
        }
        // Where in the phone's library it is: `Videos`, `Pictures`, `Shots`, `Exports`, or nowhere.
        let area = phone_root
            .as_ref()
            .filter(|r| dirs.len() > r.len() && dirs[..r.len()] == r[..])
            .map(|r| dirs[r.len()]);
        let Some(name) = footage::kept_name(file) else {
            out.push(
                Planned::new(l, Kind::Unknown, file.into(), day)
                    .not(Standing::Refused, "It has no name this server can keep."),
            );
            continue;
        };
        let path = FsPath::new(&name);
        let film = tonality_video::library::is_film(&name);
        let mut p = match area {
            Some("Pictures") if footage::is_picture(path) => {
                let mut p = Planned::new(l, Kind::Picture, name, day);
                p.imported = true;
                p
            }
            Some("Exports") if film => Planned::new(l, Kind::Export, name, day),
            Some("Videos" | "Pictures") if film => {
                let mut p = Planned::new(l, Kind::Video, name, day);
                p.imported = true;
                p
            }
            _ if tonality_raw::formats::is_editable(path) => {
                Planned::new(l, Kind::Photo, name, day)
            }
            _ if film => Planned::new(l, Kind::Video, name, day),
            _ => {
                let e = ext(&name);
                // A photo's `.xmp` (`DSC_1234.xmp`, `DSC_1234.NEF.xmp`), or a clip's `.XML` (Sony's
                // `C0001M01.XML` beside `C0001.MP4`): the file in the same folder whose name it starts with.
                let lower = file.to_ascii_lowercase();
                let companion = (e == "xmp" || e == "xml")
                    .then(|| by_dir.get(&dirs.join("/")))
                    .flatten()
                    .and_then(|files| {
                        files
                            .iter()
                            .filter(|(n, j)| {
                                *j != i
                                    && if e == "xmp" {
                                        tonality_raw::formats::is_editable(FsPath::new(n))
                                            && (stem(n) == stem(&lower)
                                                || lower == format!("{n}.xmp"))
                                    } else {
                                        tonality_video::library::is_film(n)
                                            && lower.starts_with(stem(n))
                                            && stem(&lower).len() > stem(n).len()
                                    }
                            })
                            .max_by_key(|(n, _)| n.len())
                            .map(|(_, j)| *j)
                    });
                match companion {
                    Some(j) => {
                        let mut p = Planned::new(l, Kind::Sidecar, name, day);
                        p.of = Some(list[j].path.clone());
                        if l.size > SIDECAR_LIMIT {
                            p.refused("A sidecar this large isn't one.".into());
                        }
                        sidecars.push(p);
                        continue;
                    }
                    None => Planned::new(l, Kind::Unknown, name, day).not(
                        Standing::Unreadable,
                        "Not a photo or a film this server reads.",
                    ),
                }
            }
        };
        if p.kind == Kind::Export {
            p.ticked = false;
        }
        out.push(p);
    }
    out.extend(sidecars);
    out
}

/// `dir/name`, or the same name with `-1`, `-2` … before its extension where a file of another size has it: the
/// path, and whether a file of that size is there already (the same file, as rsync took it).
pub(crate) fn free_place(dir: &FsPath, name: &str, size: u64) -> (PathBuf, bool) {
    let (s, e) = name
        .rsplit_once('.')
        .map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    for n in 0..1000 {
        let candidate = dir.join(if n == 0 {
            name.to_string()
        } else {
            format!("{s}-{n}{e}")
        });
        match std::fs::metadata(&candidate) {
            Err(_) => return (candidate, false),
            Ok(m) if m.len() == size => return (candidate, true),
            Ok(_) => {}
        }
    }
    (dir.join(name), true)
}

/// Where a file filed before landed, by its own name, size and modified time.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Filed {
    to: To,
    /// Inside `to`'s folder; for Immich, the asset.
    path: String,
    /// For a photo, the photo folder by its name: absent in a record made before plans named theirs, which went to
    /// the configuration's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
}

fn filed_key(p: &Planned) -> String {
    let file = p.path.rsplit(['/', '\\']).next().unwrap_or(&p.path);
    // A panorama's files have the same names in every package (`panorama.json`, `motion.csv`, `001-main.dng`),
    // often the same sizes and, copied to a computer together, the same second: its package, and the folder in it,
    // are part of what the file is, or a second package's would be taken for the first's and never sent.
    let of = match p.kind {
        Kind::Panorama => format!("{}/{}\n", p.package.as_deref().unwrap_or(""), p.within),
        _ => String::new(),
    };
    hex::encode(
        &Sha256::digest(format!(
            "{:?}\n{of}{file}\n{}\n{}",
            p.kind,
            p.size,
            p.modified / 1000
        ))[..16],
    )
}

/// The folder `to` names, as this server sees it: for photos, the photo folder `folder` names, else the one photos
/// go to now.
fn folder_of(app: &App, to: To, folder: Option<&str>) -> Option<PathBuf> {
    let _ = folder;
    match to {
        To::Videos => footage::videos(app).map(FsPath::to_path_buf),
        To::Panoramas => Some(crate::panoramas::root(app)),
        #[cfg(feature = "intake")]
        To::Photos => photo_root(app, folder).map(|r| r.mount.clone()),
        _ => None,
    }
}

/// Where a file landed before, if it is still there with its size, its folder named.
async fn landed(app: &App, p: &Planned) -> Option<Filed> {
    let mut f = app.store.get::<Filed>(FILED, &filed_key(p)).await?;
    match f.to {
        To::Immich => return Some(f),
        #[cfg(feature = "intake")]
        To::Photos => f.folder = kept_folder(app, f.folder.as_deref()),
        To::Videos => f.folder = Some(crate::storage::VIDEOS.into()),
        _ => {}
    }
    let at = folder_of(app, f.to, f.folder.as_deref())?.join(&f.path);
    (std::fs::metadata(at).ok()?.len() == p.size).then_some(f)
}

/// Whether films and pictures from a phone go to the person's Immich here (`immich_footage`).
async fn in_immich(app: &App) -> bool {
    #[cfg(feature = "immich")]
    return crate::immich_footage::target(app).await.is_some();
    #[cfg(not(feature = "immich"))]
    {
        let _ = app;
        false
    }
}

/// The folder a photo is filed in for `day`, by the scheme of the photo folder `folder` names (a plan's; else the one
/// photos go to now: `storage`), that folder, and its name.
#[cfg(feature = "intake")]
pub(crate) fn photo_dir(
    app: &App,
    folder: Option<&str>,
    day: &str,
) -> Result<(PathBuf, PathBuf, String), String> {
    let Some((root, scheme)) = crate::storage::photos_in(app, folder) else {
        return Err(match (folder, &app.config.push.photos) {
            (Some(name), _) => {
                format!("The photo folder {name} is no longer one of this server's folders.")
            }
            (None, Some(name)) => format!(
                "The folder for photos sent here ([push] photos = \"{name}\") isn't one of this server's folders: \
                 choose one in Settings → Storage."
            ),
            (None, None) => {
                "This server has no folder for photos sent here: choose one in Settings → Storage."
                    .into()
            }
        });
    };
    crate::storage::dir_for(&scheme, day)
        .map(|rel| (root.mount.join(rel), root.mount.clone(), root.name.clone()))
        .ok_or_else(|| {
            format!(
                "The scheme of {} leads outside it, or its day isn't a date.",
                root.name
            )
        })
}

/// The folder a film or a picture (not a take's) is filed in for `day`: the day's own by the clips' scheme (a
/// camera's), or the `imported` folder by the imports' (the phone's), and the videos folder.
fn video_dir(app: &App, p: &Planned, day: &str) -> Result<(PathBuf, PathBuf), String> {
    let Some(videos) = footage::videos(app) else {
        return Err("This server has no videos folder ([devices] videos).".into());
    };
    let dir = if p.imported {
        footage::place(app, videos, day, "imported")
    } else {
        footage::day_dir(app, crate::storage::Kind::Clips, videos, day)
    };
    dir.map(|d| (d, videos.to_path_buf()))
        .ok_or_else(|| "The videos folder's scheme (Settings → Storage) leads outside it.".into())
}

pub(crate) fn relative(path: &FsPath, root: &FsPath) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// Where each file to send goes, whether it is already there, and whether there is room for it: the plan's answer.
pub async fn settle(app: &App, plan: &mut [Planned]) {
    let immich = in_immich(app).await;
    for slot in plan.iter_mut() {
        if slot.state != Standing::Send || slot.kind == Kind::Sidecar {
            continue;
        }
        let mut p = slot.clone();
        if let Some(f) = landed(app, &p).await {
            p.state = Standing::Here;
            p.ticked = false;
            p.to = Some(f.to);
            p.dest = Some(f.path);
            p.folder = f.folder;
            *slot = p;
            continue;
        }
        let at: Result<(To, String, bool), String> = match p.kind {
            #[cfg(feature = "intake")]
            Kind::Photo => photo_dir(app, None, &p.day).map(|(dir, root, name)| {
                let (at, here) = free_place(&dir, &p.name, p.size);
                p.folder = Some(name);
                (To::Photos, relative(&at, &root), here)
            }),
            #[cfg(not(feature = "intake"))]
            Kind::Photo => Err("This server takes no photos (module intake).".into()),
            Kind::Video | Kind::Picture | Kind::Export if immich && p.imported => {
                Ok((To::Immich, p.name.clone(), false))
            }
            Kind::Video | Kind::Picture | Kind::Export => {
                video_dir(app, &p, &p.day).map(|(dir, videos)| {
                    let (at, here) = free_place(&dir, &p.name, p.size);
                    (To::Videos, relative(&at, &videos), here)
                })
            }
            Kind::Take => match footage::videos(app) {
                None => Err("This server has no videos folder ([devices] videos).".into()),
                Some(videos) => {
                    match footage::place(app, videos, &p.day, &p.take_path())
                        .map(|d| d.join(&p.name))
                    {
                        None => Err(
                            "The videos folder's scheme (Settings → Storage) leads outside it."
                                .into(),
                        ),
                        Some(at) => match std::fs::metadata(&at) {
                            Ok(m) if m.len() == p.size => {
                                Ok((To::Videos, relative(&at, videos), true))
                            }
                            Ok(_) => Err(format!(
                                "A different {} is already in this take here: it is never replaced.",
                                p.name
                            )),
                            Err(_) if immich && p.developed() => {
                                Ok((To::Immich, p.name.clone(), false))
                            }
                            Err(_) => Ok((To::Videos, relative(&at, videos), false)),
                        },
                    }
                }
            },
            Kind::Panorama => {
                let root = crate::panoramas::root(app);
                match crate::panoramas::place(
                    app,
                    p.package.as_deref().unwrap_or(""),
                    &p.within,
                    &p.name,
                ) {
                    None => Err("Its name can't be kept in a panorama here.".into()),
                    Some(at) => match std::fs::metadata(&at) {
                        Ok(m) if m.len() == p.size => {
                            Ok((To::Panoramas, relative(&at, &root), true))
                        }
                        Ok(_) => Err(format!(
                            "A different {} is already in this panorama here: it is never replaced.",
                            p.name
                        )),
                        Err(_) => Ok((To::Panoramas, relative(&at, &root), false)),
                    },
                }
            }
            _ => continue,
        };
        match at {
            Ok((to, dest, here)) => {
                p.to = Some(to);
                p.dest = Some(dest);
                if to == To::Videos {
                    p.folder = Some(crate::storage::VIDEOS.into());
                }
                if here {
                    p.state = Standing::Here;
                    p.ticked = false;
                }
            }
            Err(why) => p.refused(why),
        }
        *slot = p;
    }
    // A sidecar goes beside its photo or clip, named as it is (`DSC_1234-1.NEF` → `DSC_1234-1.xmp`).
    let index: HashMap<String, usize> = plan
        .iter()
        .enumerate()
        .map(|(i, p)| (p.path.clone(), i))
        .collect();
    for i in 0..plan.len() {
        if plan[i].kind != Kind::Sidecar || plan[i].state != Standing::Send {
            continue;
        }
        let Some(&j) = plan[i].of.as_ref().and_then(|o| index.get(o)) else {
            continue;
        };
        let companion = plan[j].clone();
        let mut p = plan[i].clone();
        match sidecar_place(app, &companion, &p) {
            Ok((to, at, root)) => match std::fs::metadata(&at) {
                Ok(m) if m.len() == p.size => {
                    p.state = Standing::Here;
                    p.ticked = false;
                    p.to = Some(to);
                    p.dest = Some(relative(&at, &root));
                    p.folder = folder_name(&companion, to);
                }
                Ok(_) => p.refused(format!(
                    "A different {} is already beside it: it is never replaced.",
                    p.name
                )),
                Err(_) => {
                    p.to = Some(to);
                    p.dest = Some(relative(&at, &root));
                    p.folder = folder_name(&companion, to);
                    p.ticked = companion.ticked || companion.state == Standing::Here;
                }
            },
            Err(why) => p.refused(why),
        }
        plan[i] = p;
    }
    room(app, plan).await;
}

/// The folder a sidecar going to `to` beside `companion` is in, by its name.
fn folder_name(companion: &Planned, to: To) -> Option<String> {
    match to {
        To::Videos => Some(crate::storage::VIDEOS.into()),
        _ => companion.folder.clone(),
    }
}

/// Where sidecar `p` goes: beside `companion` where it went or goes, named after it. The folder it goes to, the
/// path, and that folder.
fn sidecar_place(
    app: &App,
    companion: &Planned,
    p: &Planned,
) -> Result<(To, PathBuf, PathBuf), String> {
    if !matches!(companion.state, Standing::Send | Standing::Here) {
        return Err(format!(
            "It goes with {}, which isn't sent.",
            companion.name
        ));
    }
    let (to, dir, root, name) = match (companion.to, &companion.dest) {
        // A clip sent to Immich: its sidecar stays in the videos folder, in the folder the clip would have gone to.
        (Some(To::Immich), _) | (None, _) => {
            let (dir, videos) = video_dir(app, companion, &companion.day)?;
            (To::Videos, dir, videos, companion.name.clone())
        }
        (Some(to), Some(dest)) => {
            let root = folder_of(app, to, companion.folder.as_deref())
                .ok_or("Its folder is gone from this server.")?;
            let at = root.join(dest);
            let dir = at.parent().map(FsPath::to_path_buf).unwrap_or(root.clone());
            let name = at
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (to, dir, root, name)
        }
        (Some(_), None) => return Err("Its photo or clip has nowhere to go.".into()),
    };
    // The companion's own name's stem, then what the sidecar adds (`M01.XML`, `.xmp`, `.NEF.xmp`).
    let own = stem(&companion.name);
    let rest = if p.name.len() >= own.len() && p.name[..own.len()].eq_ignore_ascii_case(own) {
        &p.name[own.len()..]
    } else {
        return Ok((to, dir.join(&p.name), root));
    };
    Ok((to, dir.join(format!("{}{rest}", stem(&name))), root))
}

/// Room for what is to be sent, in the plan's order, the ticked first: a file there is no room for is refused with
/// a sentence. The videos folder keeps `[devices] videos_reserve` free, and the phone's footage stays within its
/// allowance (`footage::space`); a file is at most `[devices] footage_limit`; the editing folder holds at most its
/// `intake_limit` photos.
async fn room(app: &App, plan: &mut [Planned]) {
    let space = footage::space(app).await;
    let open = footage::still_to_come("");
    let (mut free, mut left) = space.map_or((0, 0), |s| {
        (s.free.saturating_sub(open), s.left.saturating_sub(open))
    });
    let limit = app.config.devices.footage_limit << 30;
    #[cfg(feature = "intake")]
    let (mut photos_left, mut photo_bytes) = match photo_root(app, None) {
        Some(r) => (
            (photo_limit(r) > 0)
                .then(|| photo_limit(r).saturating_sub(crate::intake::photos_held(r))),
            free_near(&r.mount),
        ),
        None => (None, 0),
    };
    let mut panorama_bytes = free_near(&crate::panoramas::root(app));
    let order: Vec<usize> = (0..plan.len())
        .filter(|&i| plan[i].ticked)
        .chain((0..plan.len()).filter(|&i| !plan[i].ticked))
        .collect();
    for i in order {
        let p = &mut plan[i];
        if p.state != Standing::Send {
            continue;
        }
        match p.to {
            Some(To::Videos | To::Immich) => {
                if p.size > limit {
                    p.refused(format!(
                        "It is larger than the {} GB a file sent here may be ([devices] footage_limit).",
                        app.config.devices.footage_limit
                    ));
                } else if p.size > free {
                    p.refused(format!(
                        "There isn't room for it in the videos folder: it needs {}, and {} is left there, with {} GB \
                         kept free.",
                        footage::gb(p.size),
                        footage::gb(free),
                        app.config.devices.videos_reserve
                    ));
                } else if p.phone() && p.size > left {
                    p.refused(format!(
                        "The phone's footage may take only {} more here, and this needs {}: free some, or raise the \
                         allowance (Settings → Devices).",
                        footage::gb(left),
                        footage::gb(p.size)
                    ));
                } else {
                    free -= p.size;
                    left = left.saturating_sub(p.size);
                }
            }
            #[cfg(feature = "intake")]
            Some(To::Photos) => {
                if p.kind == Kind::Photo && photos_left == Some(0) {
                    let r = photo_root(app, None).map_or(0, photo_limit);
                    p.refused(format!(
                        "The editing folder holds at most {r} photos and has no room for more: export and remove \
                         some, or raise its limit (./install)."
                    ));
                } else if p.size > photo_bytes {
                    p.refused(format!(
                        "There isn't room for it in the editing folder: it needs {}, and its disk has {}.",
                        footage::gb(p.size),
                        footage::gb(photo_bytes)
                    ));
                } else {
                    photo_bytes -= p.size;
                    if p.kind == Kind::Photo {
                        photos_left = photos_left.map(|n| n - 1);
                    }
                }
            }
            Some(To::Panoramas) => {
                if p.size > panorama_bytes {
                    p.refused(format!(
                        "There isn't room for it in this server's storage: it needs {}, and its disk has {}.",
                        footage::gb(p.size),
                        footage::gb(panorama_bytes)
                    ));
                } else {
                    panorama_bytes -= p.size;
                }
            }
            _ => {}
        }
    }
}

// ---------- the plan

/// Plans made, by id: whose, when, and the files.
struct Kept {
    at: Instant,
    owner: String,
    files: Vec<Planned>,
}

static PLANS: LazyLock<Mutex<HashMap<String, Kept>>> = LazyLock::new(Default::default);

/// Whose uploads these are: the device's (the tool, by its token), else the signed-in person's in a browser.
pub(crate) fn owner(device: &Option<Extension<Device>>) -> String {
    match device {
        Some(Extension(d)) => format!("device:{}", d.id),
        None => format!("web:{}", crate::person::id()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanBody {
    pub files: Vec<Listed>,
    /// For the panoramas sent: merged as soon as each is whole (`arrival`, the default), or when asked (`later`).
    #[serde(default)]
    pub panorama_merge: crate::panoramas::Merge,
}

/// `POST /api/push/plan { files: [{ path, size, modified, day? }], panoramaMerge? }` — what each file is and where
/// it would go: `{ plan, files: [Planned], counts, bytes, space, piece }`. `plan` names it for the uploads.
pub async fn plan(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Json(body): Json<PlanBody>,
) -> Response {
    if body.files.len() > PLAN_FILES {
        return refuse(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!("At most {PLAN_FILES} files at once: choose a smaller folder."),
        );
    }
    let mut files = classify(&body.files);
    settle(&app, &mut files).await;
    let who = owner(&device);
    let person = crate::person::id();
    for p in files.iter_mut().filter(|p| p.kind == Kind::Panorama) {
        p.merge = Some(body.panorama_merge);
        if matches!(p.state, Standing::Send | Standing::Here)
            && let Some(pkg) = &p.package
            && !crate::panoramas::belongs(&app, pkg, &who, &person).await
        {
            p.refused("A panorama of that name sent by someone else is here already.".into());
        }
    }
    crate::panoramas::announce(&app, &files).await;
    let count = |k: &[Kind]| {
        files
            .iter()
            .filter(|p| p.state == Standing::Send && k.contains(&p.kind))
            .count()
    };
    let panoramas: std::collections::BTreeSet<&str> = files
        .iter()
        .filter(|p| p.kind == Kind::Panorama && p.state == Standing::Send)
        .filter_map(|p| p.package.as_deref())
        .collect();
    let takes: std::collections::BTreeSet<(&str, &str)> = files
        .iter()
        .filter(|p| p.kind == Kind::Take && p.state == Standing::Send)
        .filter_map(|p| Some((p.day.as_str(), p.take.as_deref()?)))
        .collect();
    let state = |s: Standing| files.iter().filter(|p| p.state == s).count();
    let counts = json!({
        "photos": count(&[Kind::Photo]),
        "videos": count(&[Kind::Video]),
        "pictures": count(&[Kind::Picture]),
        "exports": count(&[Kind::Export]),
        "takes": takes.len(),
        "panoramas": panoramas.len(),
        "sidecars": count(&[Kind::Sidecar]),
        "here": state(Standing::Here),
        "refused": state(Standing::Refused),
        "unreadable": state(Standing::Unreadable),
        "skipped": state(Standing::Skipped),
    });
    let bytes: u64 = files.iter().filter(|p| p.ticked).map(|p| p.size).sum();
    let space = footage::space(&app).await;
    let id = crate::store::random_hex(16);
    let answer = json!({
        "plan": id, "files": files, "counts": counts, "bytes": bytes, "space": space, "piece": PIECE,
    });
    let mut plans = PLANS.lock().unwrap();
    plans.retain(|_, k| k.at.elapsed() < PLAN_KEPT);
    plans.insert(
        id,
        Kept {
            at: Instant::now(),
            owner: who,
            files,
        },
    );
    Json(answer).into_response()
}

// ---------- the uploads

/// An upload under way, as kept: the file as planned, and its companion for a sidecar.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Upload {
    id: String,
    owner: String,
    file: Planned,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    companion: Option<Planned>,
    /// The whole file's SHA-256, where the client gave it (the tool will; the page doesn't read a file twice).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

impl Upload {
    /// Where the file waits while it arrives: on the disk it is going to, so filing it is a rename. Named
    /// `<id>.push.part`, with no extension a library's scan reads: Immich, scanning a library root, would take a
    /// half-sent `.NEF` or `.mp4` for an asset, hidden folder or not. What the file is stays in the upload's record;
    /// ExifTool tells its kind by its content when its date is read.
    fn part(&self, app: &App) -> Option<PathBuf> {
        let dir = match self.file.to? {
            To::Photos => staging(app, self.file.folder.as_deref())?,
            To::Videos | To::Immich => folder_of(app, To::Videos, None)?.join(INCOMING),
            To::Panoramas => crate::panoramas::root(app).join(crate::panoramas::INCOMING),
        };
        Some(dir.join(format!("{}{PART}", self.id)))
    }
}

/// Where a photo waits while it arrives: the staging folder of the photo folder it goes to (`intake`'s), the one
/// `folder` names (an upload's plan), else the configuration's (an upload from before plans named theirs).
fn staging(app: &App, folder: Option<&str>) -> Option<PathBuf> {
    #[cfg(feature = "intake")]
    return folder_of(app, To::Photos, kept_folder(app, folder).as_deref())
        .map(|p| p.join(crate::intake::STAGING));
    #[cfg(not(feature = "intake"))]
    {
        let _ = (app, folder);
        None
    }
}

/// Every photo folder's staging folder: where a partial photo may wait.
fn stagings(app: &App) -> Vec<PathBuf> {
    #[cfg(feature = "intake")]
    return crate::storage::folders(app, crate::storage::Kind::Photos)
        .into_iter()
        .filter_map(|f| app.config.roots.iter().find(|r| r.name == f.name))
        .map(|r| r.mount.join(crate::intake::STAGING))
        .collect();
    #[cfg(not(feature = "intake"))]
    {
        let _ = app;
        Vec::new()
    }
}

/// Uploads being written to now: a second piece for the same file is refused while one arrives.
static WRITING: LazyLock<Mutex<std::collections::HashSet<String>>> =
    LazyLock::new(Default::default);

struct Writing(String);

impl Drop for Writing {
    fn drop(&mut self) {
        WRITING.lock().unwrap().remove(&self.0);
    }
}

fn standing(offset: u64, size: u64, extra: serde_json::Value) -> serde_json::Value {
    let mut v = json!({ "offset": offset, "size": size, "done": offset == size });
    if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    v
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewUpload {
    /// The plan's id.
    pub plan: String,
    /// The file's path, as listed in the plan.
    pub path: String,
    /// The whole file's SHA-256, in hex: checked before it is filed where given.
    #[serde(default)]
    pub sha256: Option<String>,
    /// For a panorama's file: when its package is merged, in place of the plan's choice (`panoramaMerge`). The
    /// package keeps the choice its first file arrived with.
    #[serde(default)]
    pub panorama_merge: Option<crate::panoramas::Merge>,
}

/// Partial files no upload names any more, removed, and records older than `[devices] keep_days`.
async fn sweep(app: &App) {
    let keep = Duration::from_secs(app.config.devices.keep_days * 86_400);
    app.store.sweep(UPLOADS, keep).await;
    let dirs = [
        folder_of(app, To::Videos, None).map(|v| v.join(INCOMING)),
        Some(crate::panoramas::root(app).join(crate::panoramas::INCOMING)),
    ];
    for dir in dirs.into_iter().flatten().chain(stagings(app)) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(PART) else {
                continue;
            };
            if app.store.get::<Upload>(UPLOADS, id).await.is_none() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// `POST /api/push/uploads { plan, path, sha256?, panoramaMerge? }` — a file of a plan about to be sent: `{ id, offset, size, done,
/// piece }`, `201` new, `200` resumed (where it stands) or already here (`done`, `here`, `to`, `path`). A file the plan
/// doesn't send is refused with its reason; one there is no room for now, `507`.
pub async fn start(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Json(n): Json<NewUpload>,
) -> Response {
    let who = owner(&device);
    let (file, companion) = {
        let plans = PLANS.lock().unwrap();
        let Some(kept) = plans.get(&n.plan).filter(|k| k.owner == who) else {
            return refuse(
                StatusCode::NOT_FOUND,
                "That plan is no longer here: make it again.",
            );
        };
        let Some(mut file) = kept.files.iter().find(|p| p.path == n.path).cloned() else {
            return refuse(StatusCode::NOT_FOUND, "That file isn't in the plan.");
        };
        if file.kind == Kind::Panorama
            && let Some(m) = n.panorama_merge
        {
            file.merge = Some(m);
        }
        let companion = file
            .of
            .as_ref()
            .and_then(|o| kept.files.iter().find(|p| &p.path == o).cloned());
        (file, companion)
    };
    if let Some(s) = &n.sha256
        && !footage::hex_ok(s)
    {
        return refuse(StatusCode::BAD_REQUEST, "Bad SHA-256.");
    }
    match file.state {
        Standing::Send => {}
        Standing::Here => {
            return Json(standing(
                file.size,
                file.size,
                json!({ "here": true, "to": file.to, "path": file.dest }),
            ))
            .into_response();
        }
        Standing::Unreadable => {
            return refuse(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                file.why
                    .as_deref()
                    .unwrap_or("Not something this server reads."),
            );
        }
        Standing::Refused | Standing::Skipped => {
            return refuse(
                StatusCode::UNPROCESSABLE_ENTITY,
                file.why.as_deref().unwrap_or("Not sent."),
            );
        }
    }
    let id = hex::encode(
        &Sha256::digest(format!(
            "{who}\n{:?}\n{}\n{}\n{}",
            file.kind, file.path, file.size, file.modified
        ))[..16],
    );
    let upload = Upload {
        id: id.clone(),
        owner: who,
        file,
        companion,
        sha256: n.sha256.map(|s| s.to_ascii_lowercase()),
    };
    let Some(part) = upload.part(&app) else {
        return refuse(
            StatusCode::NOT_FOUND,
            "This server has no folder for it any more.",
        );
    };
    let offset = match app.store.get::<Upload>(UPLOADS, &id).await {
        Some(_) => std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0),
        None => 0,
    };
    let size = upload.file.size;
    let needed = size - offset.min(size);
    {
        // Under the lock: a sweep never meets another upload's part before its record is kept.
        let _admitting = footage::ADMITTING.lock().await;
        sweep(&app).await;
        if let Some(why) = no_room(&app, &upload, needed).await {
            return refuse(StatusCode::INSUFFICIENT_STORAGE, &why);
        }
        let made = part
            .parent()
            .map(std::fs::create_dir_all)
            .unwrap_or(Ok(()))
            .and_then(|_| {
                if offset == 0 {
                    std::fs::File::create(&part).map(drop)
                } else {
                    Ok(())
                }
            });
        if let Err(e) = made {
            tracing::warn!("push: making {}: {e}", part.display());
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The folder it goes to cannot be written to.",
            );
        }
        if let Err(e) = app.store.put(UPLOADS, &id, &upload).await {
            tracing::warn!("push: recording upload {id}: {e:#}");
            return refuse(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The upload could not be recorded.",
            );
        }
        if matches!(upload.file.to, Some(To::Videos | To::Immich)) {
            footage::OPEN
                .lock()
                .unwrap()
                .insert(id.clone(), (part.clone(), size));
        }
    }
    let status = if offset == 0 {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    (
        status,
        Json(standing(offset, size, json!({ "id": id, "piece": PIECE }))),
    )
        .into_response()
}

/// Why there is no room now for `needed` more bytes of upload `u`, if there isn't.
async fn no_room(app: &App, u: &Upload, needed: u64) -> Option<String> {
    let p = &u.file;
    match p.to? {
        To::Videos | To::Immich => {
            let limit = app.config.devices.footage_limit << 30;
            if p.size > limit {
                return Some(format!(
                    "{} is larger than the {} GB a file sent here may be ([devices] footage_limit).",
                    p.name, app.config.devices.footage_limit
                ));
            }
            let s = footage::space(app).await?;
            let open = footage::still_to_come(&u.id);
            let (free, left) = (s.free.saturating_sub(open), s.left.saturating_sub(open));
            if needed > free {
                return Some(format!(
                    "There isn't room for {} in the videos folder: it needs {}, and {} is left there, with {} GB kept \
                     free.",
                    p.name,
                    footage::gb(needed),
                    footage::gb(free),
                    app.config.devices.videos_reserve
                ));
            }
            if p.phone() && needed > left {
                return Some(format!(
                    "The phone's footage may take only {} more here, and {} needs {}: free some, or raise the \
                     allowance (Settings → Devices).",
                    footage::gb(left),
                    p.name,
                    footage::gb(needed)
                ));
            }
            None
        }
        #[cfg(feature = "intake")]
        To::Photos => {
            let root = photo_root(app, kept_folder(app, p.folder.as_deref()).as_deref())?;
            if p.kind == Kind::Photo
                && photo_limit(root) > 0
                && crate::intake::photos_held(root) >= photo_limit(root)
            {
                return Some(format!(
                    "The editing folder holds at most {} photos and has no room for {}: export and remove some, or \
                     raise its limit (./install).",
                    photo_limit(root),
                    p.name
                ));
            }
            let free = free_near(&root.mount);
            (needed > free).then(|| {
                format!(
                    "There isn't room for {} in the editing folder: it needs {}, and its disk has {}.",
                    p.name,
                    footage::gb(needed),
                    footage::gb(free)
                )
            })
        }
        #[cfg(not(feature = "intake"))]
        To::Photos => None,
        To::Panoramas => {
            let free = free_near(&crate::panoramas::root(app));
            (needed > free).then(|| {
                format!(
                    "There isn't room for {} in this server's storage: it needs {}, and its disk has {}.",
                    p.name,
                    footage::gb(needed),
                    footage::gb(free)
                )
            })
        }
    }
}

async fn upload_of(app: &App, device: &Option<Extension<Device>>, id: &str) -> Option<Upload> {
    if !footage::segment(id) {
        return None;
    }
    let who = owner(device);
    app.store
        .get::<Upload>(UPLOADS, id)
        .await
        .filter(|u| u.owner == who)
}

/// `GET /api/push/uploads/{id}` — how much of an upload is here: `{ id, offset, size, done }`.
pub async fn status(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
) -> Response {
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    let offset = u
        .part(&app)
        .and_then(|p| std::fs::metadata(p).ok())
        .map_or(0, |m| m.len());
    Json(standing(offset, u.file.size, json!({ "id": u.id }))).into_response()
}

/// `DELETE /api/push/uploads/{id}` — an upload given up: what arrived of it is removed.
pub async fn cancel(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
) -> Response {
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    if let Some(p) = u.part(&app) {
        let _ = std::fs::remove_file(p);
    }
    app.store.delete(UPLOADS, &u.id).await;
    footage::closed(&u.id);
    StatusCode::NO_CONTENT.into_response()
}

/// `PATCH /api/push/uploads/{id}` — a piece of the file, appended at `Upload-Offset`, which must be where the file
/// stands (else `409` with where it does). A piece cut short keeps what arrived. The last piece files the file:
/// `{ id, offset, size, done: true, to, path, here?, key?, immich? }`.
pub async fn append(
    State(app): State<Arc<App>>,
    device: Option<Extension<Device>>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let Some(u) = upload_of(&app, &device, &id).await else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    let Some(part) = u.part(&app) else {
        return refuse(StatusCode::NOT_FOUND, "No such upload.");
    };
    if !WRITING.lock().unwrap().insert(id.clone()) {
        return refuse(
            StatusCode::CONFLICT,
            "A piece of this file is arriving already.",
        );
    }
    let _writing = Writing(id.clone());
    let size = u.file.size;
    let here = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let at = headers
        .get(OFFSET)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if at != Some(here) {
        return (
            StatusCode::CONFLICT,
            [(OFFSET, here.to_string())],
            Json(standing(here, size, json!({ "id": u.id }))),
        )
            .into_response();
    }
    let mut file = match tokio::fs::OpenOptions::new().append(true).open(&part).await {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("push: opening {}: {e}", part.display());
            return refuse(
                StatusCode::NOT_FOUND,
                "The upload's file is gone; start it again.",
            );
        }
    };
    let mut written = here;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(bytes) = chunk else {
            break;
        };
        if written + bytes.len() as u64 > size {
            drop(file);
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .open(&part)
                .and_then(|f| f.set_len(here));
            return refuse(
                StatusCode::PAYLOAD_TOO_LARGE,
                "More than the file's size was sent.",
            );
        }
        if let Err(e) = file.write_all(&bytes).await {
            tracing::warn!("push: writing {}: {e}", part.display());
            return refuse(
                StatusCode::INSUFFICIENT_STORAGE,
                "The disk could not take the piece.",
            );
        }
        written += bytes.len() as u64;
    }
    if let Err(e) = file.flush().await {
        tracing::warn!("push: writing {}: {e}", part.display());
    }
    drop(file);
    if written < size {
        return (
            StatusCode::OK,
            [(OFFSET, written.to_string())],
            Json(standing(written, size, json!({ "id": u.id }))),
        )
            .into_response();
    }
    let outcome = file_it(&app, &u, &part).await;
    // However it ended, the upload is over: what is left of its part goes.
    let _ = std::fs::remove_file(&part);
    app.store.delete(UPLOADS, &u.id).await;
    footage::closed(&u.id);
    if let Some(videos) = footage::videos(&app) {
        footage::USED.lock().unwrap().remove(videos);
    }
    match outcome {
        Ok(extra) => {
            let mut extra = extra;
            extra["id"] = json!(u.id);
            (
                StatusCode::OK,
                [(OFFSET, size.to_string())],
                Json(standing(size, size, extra)),
            )
                .into_response()
        }
        Err((status, why)) => refuse(status, &why),
    }
}

/// The day `path` was taken, as its own metadata says: a photo's DateTimeOriginal, else its or a clip's CreateDate
/// (ExifTool, which the image has). `None` where neither is there or ExifTool isn't.
async fn taken_day(path: &FsPath) -> Option<String> {
    let at = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let out = std::process::Command::new("exiftool")
            .args(["-j", "-d", "%Y-%m-%d", "-DateTimeOriginal", "-CreateDate"])
            .arg(&at)
            .output()
            .ok()?;
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let tags = v.as_array()?.first()?.clone();
        ["DateTimeOriginal", "CreateDate"]
            .iter()
            .filter_map(|t| tags[*t].as_str())
            .find(|d| footage::day_ok(d))
            .map(str::to_string)
    })
    .await
    .ok()
    .flatten()
}

/// A refusal as `file_it` answers it: the status and the sentence.
fn no(status: StatusCode, why: &str) -> (StatusCode, String) {
    (status, why.to_string())
}

/// Move the whole file at `part` where it goes, or send it on to Immich. Answers what the last piece says.
async fn file_it(
    app: &Arc<App>,
    u: &Upload,
    part: &FsPath,
) -> Result<serde_json::Value, (StatusCode, String)> {
    let p = &u.file;
    if let Some(sha) = &u.sha256 {
        let at = part.to_path_buf();
        let hash = tokio::task::spawn_blocking(move || footage::sha256_file(&at)).await;
        if !matches!(&hash, Ok(Ok(h)) if h == sha) {
            return Err(no(
                StatusCode::UNPROCESSABLE_ENTITY,
                "The file did not match its SHA-256 and was thrown away: send it again.",
            ));
        }
    }
    // A photo's or a clip's own date, where it says one; a take's is its run's.
    let day = match p.kind {
        Kind::Take | Kind::Sidecar | Kind::Panorama => p.day.clone(),
        _ => taken_day(part).await.unwrap_or_else(|| p.day.clone()),
    };
    let (to, at, root) = match p.kind {
        Kind::Sidecar => {
            // Beside its photo or clip, where that landed.
            let mut companion = u
                .companion
                .clone()
                .ok_or_else(|| no(StatusCode::CONFLICT, "Its photo or clip isn't in the plan."))?;
            if let Some(f) = app.store.get::<Filed>(FILED, &filed_key(&companion)).await {
                companion.to = Some(f.to);
                companion.dest = Some(f.path);
                companion.state = Standing::Here;
                #[cfg(feature = "intake")]
                if f.to == To::Photos {
                    companion.folder = kept_folder(app, f.folder.as_deref());
                }
            }
            let (to, at, root) =
                sidecar_place(app, &companion, p).map_err(|why| no(StatusCode::CONFLICT, &why))?;
            (to, at, root)
        }
        #[cfg(feature = "intake")]
        Kind::Photo => {
            let (dir, root, _) =
                photo_dir(app, kept_folder(app, p.folder.as_deref()).as_deref(), &day)
                    .map_err(|why| no(StatusCode::CONFLICT, &why))?;
            let (at, _) = free_place(&dir, &p.name, p.size);
            (To::Photos, at, root)
        }
        Kind::Take => {
            let videos = footage::videos(app)
                .ok_or_else(|| no(StatusCode::NOT_FOUND, "This server has no videos folder."))?;
            let at = footage::place(app, videos, &day, &p.take_path())
                .map(|d| d.join(&p.name))
                .ok_or_else(|| {
                    no(
                        StatusCode::CONFLICT,
                        "The videos folder's scheme leads outside it.",
                    )
                })?;
            if let Ok(m) = std::fs::metadata(&at)
                && m.len() != p.size
            {
                return Err(no(
                    StatusCode::CONFLICT,
                    &format!(
                        "A different {} is already in this take here: it is never replaced.",
                        p.name
                    ),
                ));
            }
            (To::Videos, at, videos.to_path_buf())
        }
        Kind::Panorama => {
            let package = p.package.as_deref().unwrap_or("");
            let root = crate::panoramas::root(app);
            let at =
                crate::panoramas::place(app, package, &p.within, &p.name).ok_or_else(|| {
                    no(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "Its name can't be kept in a panorama here.",
                    )
                })?;
            if !crate::panoramas::belongs(app, package, &u.owner, &crate::person::id()).await {
                return Err(no(
                    StatusCode::CONFLICT,
                    "A panorama of that name sent by someone else is here already.",
                ));
            }
            if let Ok(m) = std::fs::metadata(&at)
                && m.len() != p.size
            {
                return Err(no(
                    StatusCode::CONFLICT,
                    &format!(
                        "A different {} is already in this panorama here: it is never replaced.",
                        p.name
                    ),
                ));
            }
            (To::Panoramas, at, root)
        }
        _ => {
            let (dir, videos) =
                video_dir(app, p, &day).map_err(|why| no(StatusCode::CONFLICT, &why))?;
            let (at, _) = free_place(&dir, &p.name, p.size);
            (To::Videos, at, videos)
        }
    };
    // Footage in Immich: the phone's films and pictures, and a take's developed film, as the phone's uploads go.
    #[cfg(feature = "immich")]
    if (p.imported || p.developed())
        && let Some((immich, person)) = crate::immich_footage::target(app).await
    {
        let (name, take) = if p.developed() {
            let take = footage::take_path(app, &p.day, &p.take_path()).unwrap_or_default();
            (
                crate::immich_footage::name_for_take(&take, &p.name),
                Some(take),
            )
        } else {
            (p.name.clone(), None)
        };
        let captured = format!("{day}T12:00:00.000Z");
        let sent = crate::immich_footage::send(
            app,
            &immich,
            &person,
            part,
            &name,
            &captured,
            take.as_deref().map(|t| (t, p.name.as_str())),
        )
        .await;
        return match sent {
            Ok((key, asset, _)) => {
                record(app, p, To::Immich, &asset).await;
                if tonality_video::library::is_film(&p.name) {
                    let (app2, key2) = (app.clone(), key.clone());
                    crate::person::spawn(async move {
                        crate::immich_footage::settle(&app2, &key2, Duration::from_secs(600)).await;
                    });
                }
                tracing::info!("push: {} sent to Immich as {asset}", p.name);
                Ok(json!({ "to": To::Immich, "path": name, "immich": asset, "key": key }))
            }
            Err(e) => {
                tracing::warn!("push: sending {} to Immich: {e:#}", p.name);
                Err(no(
                    StatusCode::BAD_GATEWAY,
                    &format!("{} arrived but Immich didn't take it: {e:#}", p.name),
                ))
            }
        };
    }
    // A place chosen by a free name (`free_place`) may have been taken since by another file of that name arriving at
    // the same time: chosen again, and moved there in one step with the check (`footage::move_new`), so neither
    // replaces the other.
    let numbered = matches!(
        p.kind,
        Kind::Photo | Kind::Video | Kind::Picture | Kind::Export
    );
    let mut at = at;
    let mut moved = Ok(());
    for _ in 0..8 {
        if std::fs::metadata(&at).is_ok_and(|m| m.len() == p.size) {
            // Filed meanwhile (another page, another day's date): the same name and size, so the same file.
            let rel = relative(&at, &root);
            record(app, p, to, &rel).await;
            let mut out = json!({ "to": to, "path": rel, "here": true });
            panorama_arrived(app, u, &mut out).await;
            return Ok(out);
        }
        if let Some(why) = no_room_left(app, p) {
            return Err(no(StatusCode::INSUFFICIENT_STORAGE, &why));
        }
        moved = if numbered {
            footage::move_new(part, &at)
        } else {
            at.parent()
                .map(std::fs::create_dir_all)
                .unwrap_or(Ok(()))
                .and_then(|_| std::fs::rename(part, &at))
        };
        match &moved {
            Err(e) if numbered && e.kind() == std::io::ErrorKind::AlreadyExists => {
                let dir = at.parent().map(FsPath::to_path_buf).unwrap_or_default();
                at = free_place(&dir, &p.name, p.size).0;
            }
            _ => break,
        }
    }
    let rel = relative(&at, &root);
    if let Err(e) = moved {
        tracing::warn!("push: filing {}: {e}", at.display());
        return Err(no(
            StatusCode::INTERNAL_SERVER_ERROR,
            "The file arrived but could not be filed.",
        ));
    }
    record(app, p, to, &rel).await;
    let mut out = json!({ "to": to, "path": rel });
    panorama_arrived(app, u, &mut out).await;
    if to == To::Videos {
        let videos = root.clone();
        if p.phone() {
            footage::counted(app, &videos, &at).await;
        }
        // A film joins the video library at once, a picture of the phone's is known by its key, as the phone's are.
        if tonality_video::library::is_film(&p.name)
            && !(p.kind == Kind::Take && !p.within.is_empty())
        {
            let dir = at.parent().map(FsPath::to_path_buf).unwrap_or_default();
            let filed = at.clone();
            let films =
                tokio::task::spawn_blocking(move || tonality_video::library::films_in(&dir))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default();
            if films.contains(&filed)
                && let Some((_, c)) = crate::video::clips_of(app, vec![filed])
                    .await
                    .into_iter()
                    .next()
            {
                out["key"] = json!(c.key);
            }
        } else if p.kind == Kind::Picture {
            footage::know_picture(app, &at).await;
        }
    }
    tracing::info!("push: {} filed at {rel} ({} bytes)", p.path, p.size);
    Ok(out)
}

/// A panorama's file filed: its package told (`panoramas::arrived`), and where the package stands answered as
/// `panorama`.
async fn panorama_arrived(app: &Arc<App>, u: &Upload, out: &mut serde_json::Value) {
    let p = &u.file;
    if p.kind != Kind::Panorama {
        return;
    }
    let Some(package) = &p.package else {
        return;
    };
    let from = crate::panoramas::Sender {
        owner: u.owner.clone(),
        person: crate::person::id(),
        merge: p.merge.unwrap_or_default(),
        day: p.day.clone(),
    };
    if let Some(v) = crate::panoramas::arrived(app, package, &from).await {
        out["panorama"] = v;
    }
}

/// The editing folder's limit, met at the last moment (another page may have filled it meanwhile).
fn no_room_left(app: &App, p: &Planned) -> Option<String> {
    #[cfg(feature = "intake")]
    if p.kind == Kind::Photo
        && let Some(root) = photo_root(app, kept_folder(app, p.folder.as_deref()).as_deref())
        && photo_limit(root) > 0
        && crate::intake::photos_held(root) >= photo_limit(root)
    {
        return Some(format!(
            "The editing folder holds at most {} photos and has no room for {}: it wasn't kept.",
            photo_limit(root),
            p.name
        ));
    }
    let _ = (app, p);
    None
}

async fn record(app: &App, p: &Planned, to: To, path: &str) {
    #[cfg(feature = "intake")]
    let folder = (to == To::Photos)
        .then(|| kept_folder(app, p.folder.as_deref()))
        .flatten();
    #[cfg(not(feature = "intake"))]
    let folder = None;
    let f = Filed {
        to,
        path: path.to_string(),
        folder,
    };
    if let Err(e) = app.store.put(FILED, &filed_key(p), &f).await {
        tracing::warn!("push: recording where {} went: {e:#}", p.path);
    }
}

/// What `/api/capabilities` says of sending footage: whether this server takes any (a videos folder, or an editing
/// folder for photos).
pub fn offered(app: &App) -> bool {
    #[cfg(feature = "intake")]
    let photos = photo_root(app, None).is_some();
    #[cfg(not(feature = "intake"))]
    let photos = false;
    footage::videos(app).is_some() || photos
}

/// The plan and the uploads against a server with an editing folder (module `intake`) and a videos folder.
#[cfg(all(test, feature = "intake"))]
mod tests {
    use super::*;
    use axum::{Router, http::Request, routing::post};
    use tower::ServiceExt;

    fn listed(path: &str, size: u64, day: &str) -> Listed {
        Listed {
            path: path.into(),
            size,
            modified: 1_766_000_000_000,
            day: Some(day.into()),
        }
    }

    fn find<'a>(plan: &'a [Planned], path: &str) -> &'a Planned {
        plan.iter()
            .find(|p| p.path == path)
            .unwrap_or_else(|| panic!("{path} not in the plan"))
    }

    /// A camera's card and the phone's library drive, told apart by the list alone: photos with their `.xmp`, a
    /// Sony clip with its `M01.XML`, the card's index and thumbnails left out, the phone's take with its `ref/` as
    /// one take on its run's day, its films, pictures, shots and exports each as they go.
    #[test]
    fn a_list_is_told_apart() {
        let day = "2026-12-17";
        let list = [
            listed("NIKON/DCIM/100NIKON/DSC_1234.NEF", 30, day),
            listed("NIKON/DCIM/100NIKON/DSC_1234.XMP", 3, day),
            listed("NIKON/DCIM/100NIKON/notes.txt", 3, day),
            listed("NIKON/DCIM/100NIKON/._DSC_1234.NEF", 3, day),
            listed("SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4", 50, day),
            listed("SONY/PRIVATE/M4ROOT/CLIP/C0001M01.XML", 2, day),
            listed("SONY/PRIVATE/M4ROOT/MEDIAPRO.XML", 2, day),
            listed("SONY/PRIVATE/M4ROOT/THMBNL/C0001T01.JPG", 2, day),
            listed(
                "Tonalité/Takes/run-20261212-114726-camera/take-01/20261212-114726.mosaic",
                90,
                day,
            ),
            listed(
                "Tonalité/Takes/run-20261212-114726-camera/take-01/mosaic.json",
                1,
                day,
            ),
            listed(
                "Tonalité/Takes/run-20261212-114726-camera/take-01/ref/frame00001.bin",
                4,
                day,
            ),
            listed("Tonalité/Videos/walk.mov", 40, day),
            listed("Tonalité/Pictures/0a1b2c.jpg", 5, day),
            listed("Tonalité/Shots/hdr-20261215-101010/merged.dng", 20, day),
            listed("Tonalité/Exports/film.mp4", 60, day),
        ];
        let plan = classify(&list);
        let kind = |p: &str| (find(&plan, p).kind, find(&plan, p).state);
        assert_eq!(
            kind("NIKON/DCIM/100NIKON/DSC_1234.NEF"),
            (Kind::Photo, Standing::Send)
        );
        let xmp = find(&plan, "NIKON/DCIM/100NIKON/DSC_1234.XMP");
        assert_eq!(xmp.kind, Kind::Sidecar);
        assert_eq!(xmp.of.as_deref(), Some("NIKON/DCIM/100NIKON/DSC_1234.NEF"));
        assert_eq!(
            kind("NIKON/DCIM/100NIKON/notes.txt"),
            (Kind::Unknown, Standing::Unreadable)
        );
        assert_eq!(
            kind("NIKON/DCIM/100NIKON/._DSC_1234.NEF"),
            (Kind::Skipped, Standing::Skipped)
        );
        assert_eq!(
            kind("SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4"),
            (Kind::Video, Standing::Send)
        );
        let xml = find(&plan, "SONY/PRIVATE/M4ROOT/CLIP/C0001M01.XML");
        assert_eq!(
            (xml.kind, xml.of.as_deref()),
            (Kind::Sidecar, Some("SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4"))
        );
        assert_eq!(
            kind("SONY/PRIVATE/M4ROOT/MEDIAPRO.XML"),
            (Kind::Skipped, Standing::Skipped)
        );
        assert_eq!(
            kind("SONY/PRIVATE/M4ROOT/THMBNL/C0001T01.JPG"),
            (Kind::Skipped, Standing::Skipped)
        );
        for f in [
            "20261212-114726.mosaic",
            "mosaic.json",
            "ref/frame00001.bin",
        ] {
            let p = find(
                &plan,
                &format!("Tonalité/Takes/run-20261212-114726-camera/take-01/{f}"),
            );
            assert_eq!((p.kind, p.state), (Kind::Take, Standing::Send), "{f}");
            assert_eq!(
                p.take.as_deref(),
                Some("run-20261212-114726-camera/take-01")
            );
            assert_eq!(p.day, "2026-12-12", "the run's day, not the file's");
        }
        assert_eq!(
            find(
                &plan,
                "Tonalité/Takes/run-20261212-114726-camera/take-01/ref/frame00001.bin"
            )
            .take_path(),
            "run-20261212-114726-camera/take-01/ref"
        );
        let walk = find(&plan, "Tonalité/Videos/walk.mov");
        assert!(walk.kind == Kind::Video && walk.imported);
        let pic = find(&plan, "Tonalité/Pictures/0a1b2c.jpg");
        assert!(pic.kind == Kind::Picture && pic.imported);
        assert_eq!(
            kind("Tonalité/Shots/hdr-20261215-101010/merged.dng"),
            (Kind::Photo, Standing::Send)
        );
        let export = find(&plan, "Tonalité/Exports/film.mp4");
        assert!(export.kind == Kind::Export && export.state == Standing::Send && !export.ticked);
        // A camera's card has no phone folders: its pictures are photos, its films a camera's clips.
        assert!(!find(&plan, "SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4").imported);
        // Sidecars come after their photos and clips.
        let first_sidecar = plan.iter().position(|p| p.kind == Kind::Sidecar).unwrap();
        assert!(
            plan[first_sidecar..]
                .iter()
                .all(|p| p.kind == Kind::Sidecar)
        );
        assert_eq!(
            classify(&[listed("../etc/passwd.jpg", 1, day)])[0].state,
            Standing::Refused
        );
    }

    /// A server with an editing folder and a videos folder, both filed by day folders with the month's name.
    struct Server {
        _tmp: tempfile::TempDir,
        photos: PathBuf,
        videos: PathBuf,
        app: Arc<App>,
        routes: Router,
    }

    fn server(edit: impl FnOnce(&mut crate::config::Config)) -> Server {
        let tmp = tempfile::tempdir().unwrap();
        let photos = tmp.path().join("photos");
        let videos = tmp.path().join("videos");
        std::fs::create_dir_all(&photos).unwrap();
        std::fs::create_dir_all(&videos).unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().join("state");
        config.devices.videos = Some(videos.clone());
        config.devices.videos_reserve = 0;
        let by_month = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}";
        config.devices.videos_template = by_month.into();
        config.roots.push(crate::config::Root {
            intake: true,
            template: by_month.into(),
            intake_limit: 0,
            ..crate::config::Root::new("Editing", &photos)
        });
        edit(&mut config);
        let app = App::new(config).unwrap();
        let routes = Router::new()
            .route("/api/push/plan", post(plan))
            .route("/api/push/uploads", post(start))
            .route(
                "/api/push/uploads/{id}",
                axum::routing::get(status).patch(append).delete(cancel),
            )
            .with_state(app.clone());
        Server {
            _tmp: tmp,
            photos,
            videos,
            app,
            routes,
        }
    }

    async fn call(
        r: &Router,
        method: &str,
        uri: &str,
        offset: Option<u64>,
        body: Body,
        json_body: bool,
    ) -> (StatusCode, serde_json::Value) {
        let mut b = Request::builder().method(method).uri(uri);
        if json_body {
            b = b.header("content-type", "application/json");
        }
        if let Some(o) = offset {
            b = b.header(OFFSET, o.to_string());
        }
        let resp = r.clone().oneshot(b.body(body).unwrap()).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let v = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| json!({ "text": String::from_utf8_lossy(&bytes) }));
        (status, v)
    }

    async fn plan_of(s: &Server, files: &[(&str, &[u8], &str)]) -> serde_json::Value {
        let files: Vec<serde_json::Value> = files
            .iter()
            .map(|(p, b, d)| json!({ "path": p, "size": b.len(), "modified": 1_766_000_000_000i64, "day": d }))
            .collect();
        let (st, v) = call(
            &s.routes,
            "POST",
            "/api/push/plan",
            None,
            Body::from(json!({ "files": files }).to_string()),
            true,
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        v
    }

    fn entry<'a>(plan: &'a serde_json::Value, path: &str) -> &'a serde_json::Value {
        plan["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == path)
            .unwrap_or_else(|| panic!("{path} not in {plan}"))
    }

    /// Send one file of a plan whole, in pieces of `piece` bytes: the last answer.
    async fn send(
        s: &Server,
        plan: &serde_json::Value,
        path: &str,
        bytes: &[u8],
        piece: usize,
    ) -> serde_json::Value {
        let (st, up) = call(
            &s.routes,
            "POST",
            "/api/push/uploads",
            None,
            Body::from(json!({ "plan": plan["plan"], "path": path }).to_string()),
            true,
        )
        .await;
        assert!(st.is_success(), "{path}: {st} {up}");
        if up["done"] == true {
            return up;
        }
        let id = up["id"].as_str().unwrap().to_string();
        let mut at = up["offset"].as_u64().unwrap() as usize;
        let mut last = up;
        while at < bytes.len() {
            let end = (at + piece).min(bytes.len());
            let (st, v) = call(
                &s.routes,
                "PATCH",
                &format!("/api/push/uploads/{id}"),
                Some(at as u64),
                Body::from(bytes[at..end].to_vec()),
                false,
            )
            .await;
            assert_eq!(st, StatusCode::OK, "{path}: {v}");
            at = end;
            last = v;
        }
        last
    }

    fn bytes(n: usize, seed: u32) -> Vec<u8> {
        (0..n as u32)
            .map(|i| ((i * 7 + seed) % 251) as u8)
            .collect()
    }

    /// A NEF and its `.XMP` land together in the editing folder, filed by its template on the day with the month's
    /// name; sent again, both are already here. A file this server doesn't read is never sent.
    #[tokio::test]
    async fn a_photo_and_its_xmp_land_together_by_the_template() {
        let s = server(|_| {});
        let nef = bytes(5000, 1);
        let xmp = b"<x:xmpmeta/>".to_vec();
        let files: [(&str, &[u8], &str); 3] = [
            ("NIKON/DCIM/100NIKON/DSC_1234.NEF", &nef, "2026-12-17"),
            ("NIKON/DCIM/100NIKON/DSC_1234.XMP", &xmp, "2026-12-17"),
            ("NIKON/DCIM/100NIKON/notes.txt", b"hello", "2026-12-17"),
        ];
        let plan = plan_of(&s, &files).await;
        let p = entry(&plan, "NIKON/DCIM/100NIKON/DSC_1234.NEF");
        assert_eq!(
            (p["kind"].as_str(), p["state"].as_str(), p["to"].as_str()),
            (Some("photo"), Some("send"), Some("photos"))
        );
        assert_eq!(p["dest"], "2026/12.December/2026-12-17/DSC_1234.NEF");
        assert_eq!(
            entry(&plan, "NIKON/DCIM/100NIKON/DSC_1234.XMP")["dest"],
            "2026/12.December/2026-12-17/DSC_1234.XMP"
        );
        assert_eq!(
            entry(&plan, "NIKON/DCIM/100NIKON/notes.txt")["state"],
            "unreadable"
        );
        assert_eq!(plan["counts"]["photos"], 1);
        assert_eq!(plan["counts"]["unreadable"], 1);
        // A kind this server doesn't read is refused, before a byte is sent.
        let (st, _) = call(
            &s.routes,
            "POST",
            "/api/push/uploads",
            None,
            Body::from(
                json!({ "plan": plan["plan"], "path": "NIKON/DCIM/100NIKON/notes.txt" })
                    .to_string(),
            ),
            true,
        )
        .await;
        assert_eq!(st, StatusCode::UNSUPPORTED_MEDIA_TYPE);

        let done = send(&s, &plan, "NIKON/DCIM/100NIKON/DSC_1234.NEF", &nef, 1500).await;
        assert_eq!(
            done["path"], "2026/12.December/2026-12-17/DSC_1234.NEF",
            "{done}"
        );
        send(&s, &plan, "NIKON/DCIM/100NIKON/DSC_1234.XMP", &xmp, 1500).await;
        let day = s.photos.join("2026/12.December/2026-12-17");
        assert_eq!(std::fs::read(day.join("DSC_1234.NEF")).unwrap(), nef);
        assert_eq!(std::fs::read(day.join("DSC_1234.XMP")).unwrap(), xmp);
        assert!(!s.photos.join("notes.txt").exists());
        // Nothing left waiting.
        let staging = s.photos.join(crate::intake::STAGING);
        assert!(
            std::fs::read_dir(&staging)
                .map(|d| d.count() == 0)
                .unwrap_or(true)
        );

        // Sent again: already here, both.
        let again = plan_of(&s, &files).await;
        assert_eq!(
            entry(&again, "NIKON/DCIM/100NIKON/DSC_1234.NEF")["state"],
            "here"
        );
        assert_eq!(
            entry(&again, "NIKON/DCIM/100NIKON/DSC_1234.XMP")["state"],
            "here"
        );
        assert_eq!(again["counts"]["here"], 2);

        // Another photo of that name but another size: kept beside it under a name of its own, its sidecar too.
        let other = bytes(6000, 2);
        let files: [(&str, &[u8], &str); 2] = [
            ("CARD2/DSC_1234.NEF", &other, "2026-12-17"),
            ("CARD2/DSC_1234.XMP", b"<x:xmpmeta other/>", "2026-12-17"),
        ];
        let plan = plan_of(&s, &files).await;
        assert_eq!(
            entry(&plan, "CARD2/DSC_1234.NEF")["dest"],
            "2026/12.December/2026-12-17/DSC_1234-1.NEF"
        );
        assert_eq!(
            entry(&plan, "CARD2/DSC_1234.XMP")["dest"],
            "2026/12.December/2026-12-17/DSC_1234-1.XMP"
        );
        send(&s, &plan, "CARD2/DSC_1234.NEF", &other, 4096).await;
        send(&s, &plan, "CARD2/DSC_1234.XMP", b"<x:xmpmeta other/>", 4096).await;
        assert_eq!(std::fs::read(day.join("DSC_1234-1.NEF")).unwrap(), other);
        assert_eq!(
            std::fs::read(day.join("DSC_1234.NEF")).unwrap(),
            nef,
            "never replaced"
        );
        assert!(day.join("DSC_1234-1.XMP").is_file());
    }

    /// A photo's own date wins over its modified time: a JPEG whose DateTimeOriginal is 2026-11-03 sent as modified
    /// on the 17th is filed under the 3rd (where ExifTool and ffmpeg are, as in the image).
    #[tokio::test]
    async fn a_photo_is_filed_by_its_own_date() {
        let s = server(|_| {});
        let jpg = s.photos.parent().unwrap().join("made.jpg");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=64x48",
                "-frames:v",
                "1",
            ])
            .arg(&jpg)
            .status()
            .is_ok_and(|s| s.success())
            && std::process::Command::new("exiftool")
                .args([
                    "-q",
                    "-overwrite_original",
                    "-DateTimeOriginal=2026:11:03 10:00:00",
                ])
                .arg(&jpg)
                .status()
                .is_ok_and(|s| s.success());
        if !made {
            return eprintln!("skipping: no ffmpeg or ExifTool");
        }
        let b = std::fs::read(&jpg).unwrap();
        let plan = plan_of(&s, &[("Phone/IMG_0001.JPG", &b, "2026-12-17")]).await;
        assert_eq!(
            entry(&plan, "Phone/IMG_0001.JPG")["dest"],
            "2026/12.December/2026-12-17/IMG_0001.JPG"
        );
        let done = send(&s, &plan, "Phone/IMG_0001.JPG", &b, 1 << 20).await;
        assert_eq!(
            done["path"], "2026/11.November/2026-11-03/IMG_0001.JPG",
            "{done}"
        );
        // Asked again, it is known where it went.
        let again = plan_of(&s, &[("Phone/IMG_0001.JPG", &b, "2026-12-17")]).await;
        let e = entry(&again, "Phone/IMG_0001.JPG");
        assert_eq!(
            (e["state"].as_str(), e["dest"].as_str()),
            (
                Some("here"),
                Some("2026/11.November/2026-11-03/IMG_0001.JPG")
            )
        );
    }

    /// A Sony clip and its `M01.XML` land together in the day's own folder of the videos folder, by their own names;
    /// the card's index and its thumbnails are never sent. The upload is interrupted and resumes where it stopped.
    #[tokio::test]
    async fn a_camera_clip_lands_by_day_with_its_xml_and_resumes() {
        let s = server(|_| {});
        let clip = bytes(10_000, 3);
        let xml = b"<NonRealTimeMeta/>".to_vec();
        let files: [(&str, &[u8], &str); 4] = [
            ("SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4", &clip, "2026-12-17"),
            ("SONY/PRIVATE/M4ROOT/CLIP/C0001M01.XML", &xml, "2026-12-17"),
            ("SONY/PRIVATE/M4ROOT/MEDIAPRO.XML", b"<x/>", "2026-12-17"),
            (
                "SONY/PRIVATE/M4ROOT/THMBNL/C0001T01.JPG",
                b"jpg",
                "2026-12-17",
            ),
        ];
        let plan = plan_of(&s, &files).await;
        let c = entry(&plan, "SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4");
        assert_eq!(
            (c["kind"].as_str(), c["to"].as_str()),
            (Some("video"), Some("videos"))
        );
        assert_eq!(c["dest"], "2026/12.December/2026-12-17/C0001.MP4");
        assert_eq!(
            entry(&plan, "SONY/PRIVATE/M4ROOT/MEDIAPRO.XML")["state"],
            "skipped"
        );
        assert_eq!(
            entry(&plan, "SONY/PRIVATE/M4ROOT/THMBNL/C0001T01.JPG")["state"],
            "skipped"
        );
        assert_eq!(plan["counts"]["skipped"], 2);
        assert_eq!(plan["counts"]["videos"], 1);

        // The first 4000 bytes, then the connection drops.
        let (st, up) = call(
            &s.routes,
            "POST",
            "/api/push/uploads",
            None,
            Body::from(
                json!({ "plan": plan["plan"], "path": "SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4" })
                    .to_string(),
            ),
            true,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{up}");
        let id = up["id"].as_str().unwrap().to_string();
        let (st, v) = call(
            &s.routes,
            "PATCH",
            &format!("/api/push/uploads/{id}"),
            Some(0),
            Body::from(clip[..4000].to_vec()),
            false,
        )
        .await;
        assert_eq!((st, v["offset"].as_u64()), (StatusCode::OK, Some(4000)));
        // What has arrived waits under a name no library's scan reads: no `.MP4`.
        let waiting: Vec<String> = std::fs::read_dir(s.videos.join(INCOMING))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(waiting, vec![format!("{id}.push.part")]);
        // A piece at the wrong place is refused with where the file stands.
        let (st, v) = call(
            &s.routes,
            "PATCH",
            &format!("/api/push/uploads/{id}"),
            Some(0),
            Body::from(clip[..10].to_vec()),
            false,
        )
        .await;
        assert_eq!(
            (st, v["offset"].as_u64()),
            (StatusCode::CONFLICT, Some(4000))
        );
        // The page is closed and opened again: a new plan, and the same file resumes at 4000.
        let plan = plan_of(&s, &files).await;
        let (st, up) = call(
            &s.routes,
            "POST",
            "/api/push/uploads",
            None,
            Body::from(
                json!({ "plan": plan["plan"], "path": "SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4" })
                    .to_string(),
            ),
            true,
        )
        .await;
        assert_eq!(
            (st, up["offset"].as_u64(), up["id"].as_str()),
            (StatusCode::OK, Some(4000), Some(id.as_str()))
        );
        let (st, v) = call(
            &s.routes,
            "GET",
            &format!("/api/push/uploads/{id}"),
            None,
            Body::empty(),
            false,
        )
        .await;
        assert_eq!((st, v["offset"].as_u64()), (StatusCode::OK, Some(4000)));
        let done = send(&s, &plan, "SONY/PRIVATE/M4ROOT/CLIP/C0001.MP4", &clip, 3000).await;
        assert_eq!(
            done["path"], "2026/12.December/2026-12-17/C0001.MP4",
            "{done}"
        );
        send(
            &s,
            &plan,
            "SONY/PRIVATE/M4ROOT/CLIP/C0001M01.XML",
            &xml,
            3000,
        )
        .await;
        let day = s.videos.join("2026/12.December/2026-12-17");
        assert_eq!(std::fs::read(day.join("C0001.MP4")).unwrap(), clip);
        assert_eq!(std::fs::read(day.join("C0001M01.XML")).unwrap(), xml);
        assert!(!day.join("MEDIAPRO.XML").exists() && !day.join("C0001T01.JPG").exists());
        let incoming = s.videos.join(INCOMING);
        assert!(
            std::fs::read_dir(&incoming)
                .map(|d| d.count() == 0)
                .unwrap_or(true),
            "nothing left waiting"
        );
        let again = plan_of(&s, &files).await;
        assert_eq!(again["counts"]["here"], 2);
    }

    /// A take from the phone's library drive arrives as one take, `ref/` and all, filed as the phone's own take
    /// uploads file it, on its run's day; the phone's films and pictures go to the day's `imported` folder.
    #[tokio::test]
    async fn a_phone_take_arrives_as_one_take() {
        let s = server(|_| {});
        let take = "Tonalité/Takes/run-20261212-114726-camera-60-mosaic-400/take-01";
        let mosaic = bytes(7000, 4);
        let files: Vec<(String, Vec<u8>)> = vec![
            (format!("{take}/20261212-114726.mosaic"), mosaic.clone()),
            (
                format!("{take}/mosaic.json"),
                b"{\"movie\":\"20261212-114726.mosaic\"}".to_vec(),
            ),
            (format!("{take}/mosaic-frames.jsonl"), b"{}\n".to_vec()),
            (format!("{take}/motion.csv"), b"t,x\n".to_vec()),
            (format!("{take}/depth.bin"), bytes(100, 5)),
            (format!("{take}/ref/frame00001.json"), b"{}".to_vec()),
            (format!("{take}/ref/frame00001.bin"), bytes(300, 6)),
            ("Tonalité/Pictures/0a1b2c3d.jpg".into(), bytes(200, 7)),
        ];
        let listed: Vec<(&str, &[u8], &str)> = files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice(), "2026-12-17"))
            .collect();
        let plan = plan_of(&s, &listed).await;
        assert_eq!(plan["counts"]["takes"], 1, "{plan}");
        assert_eq!(plan["counts"]["pictures"], 1);
        let run = "2026/12.December/2026-12-12/run-20261212-114726-camera-60-mosaic-400/take-01";
        assert_eq!(
            entry(&plan, &format!("{take}/ref/frame00001.bin"))["dest"],
            format!("{run}/ref/frame00001.bin")
        );
        for (p, b) in &files {
            send(&s, &plan, p, b, 2500).await;
        }
        let dir = s.videos.join(run);
        assert_eq!(
            std::fs::read(dir.join("20261212-114726.mosaic")).unwrap(),
            mosaic
        );
        for f in [
            "mosaic.json",
            "mosaic-frames.jsonl",
            "motion.csv",
            "depth.bin",
            "ref/frame00001.json",
            "ref/frame00001.bin",
        ] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        assert!(
            s.videos
                .join("2026/12.December/2026-12-17/imported/0a1b2c3d.jpg")
                .is_file()
        );
        // The take is found as the phone's are (the Takes page), and counts in the phone's allowance.
        let found = tonality_video::library::takes_in(&s.videos).unwrap();
        assert_eq!(found, vec![run.to_string()]);
        let takes = s
            .app
            .store
            .get::<serde_json::Value>("device-takes", "all")
            .await
            .unwrap();
        assert!(
            takes["dirs"].as_array().unwrap().iter().any(|d| d == run),
            "{takes}"
        );
        let again = plan_of(&s, &listed).await;
        assert_eq!(again["counts"]["here"], files.len());
    }

    /// `[push] photos` names the root photos go to: a library (no editing folder's limit, its own template), whose
    /// folder doesn't exist yet when the plan is made, and the editing folder is left alone. A name that is no root
    /// refuses photos with a sentence.
    #[tokio::test]
    async fn photos_go_to_the_root_push_names() {
        let s = server(|c| {
            let library = c.server.state_dir.parent().unwrap().join("library");
            c.roots.push(crate::config::Root {
                template: "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}".into(),
                ..crate::config::Root::new("Library", &library)
            });
            c.roots[0].intake_limit = 1;
            c.push.photos = Some("Library".into());
        });
        std::fs::write(s.photos.join("held.NEF"), b"x").unwrap();
        let library = s.photos.parent().unwrap().join("library");
        assert!(!library.exists());
        let nef = bytes(3000, 9);
        let plan = plan_of(&s, &[("CARD/DSC_0002.NEF", &nef, "2026-12-17")]).await;
        let e = entry(&plan, "CARD/DSC_0002.NEF");
        assert_eq!(
            (e["state"].as_str(), e["to"].as_str()),
            (Some("send"), Some("photos")),
            "{e}"
        );
        assert_eq!(e["dest"], "2026/2026-12-17/DSC_0002.NEF");
        let done = send(&s, &plan, "CARD/DSC_0002.NEF", &nef, 1000).await;
        assert_eq!(done["path"], "2026/2026-12-17/DSC_0002.NEF", "{done}");
        assert_eq!(
            std::fs::read(library.join("2026/2026-12-17/DSC_0002.NEF")).unwrap(),
            nef
        );
        assert!(
            !s.photos.join("2026").exists(),
            "the editing folder left alone"
        );

        let s = server(|c| c.push.photos = Some("Nowhere".into()));
        let plan = plan_of(&s, &[("CARD/DSC_0003.NEF", b"abc", "2026-12-17")]).await;
        let e = entry(&plan, "CARD/DSC_0003.NEF");
        assert_eq!(e["state"], "refused");
        assert!(
            e["why"]
                .as_str()
                .unwrap()
                .contains("[push] photos = \"Nowhere\""),
            "{e}"
        );
    }

    /// No room: the videos folder keeps more free than the disk has, so a clip is refused in the plan and at the
    /// start, with a sentence, and nothing is written.
    #[tokio::test]
    async fn no_room_is_said_plainly() {
        let s = server(|c| c.devices.videos_reserve = 1 << 30);
        let clip = bytes(1000, 8);
        let plan = plan_of(&s, &[("CARD/C0002.MP4", &clip, "2026-12-17")]).await;
        let e = entry(&plan, "CARD/C0002.MP4");
        assert_eq!(e["state"], "refused");
        assert!(
            e["why"]
                .as_str()
                .unwrap()
                .contains("There isn't room for it in the videos folder"),
            "{e}"
        );
        let (st, v) = call(
            &s.routes,
            "POST",
            "/api/push/uploads",
            None,
            Body::from(json!({ "plan": plan["plan"], "path": "CARD/C0002.MP4" }).to_string()),
            true,
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
        assert!(!s.videos.join("2026").exists());
        // The editing folder's limit: one photo held, a limit of one, a second refused.
        let s = server(|c| c.roots[0].intake_limit = 1);
        std::fs::write(s.photos.join("held.NEF"), b"x").unwrap();
        let plan = plan_of(&s, &[("CARD/DSC_0001.NEF", b"abc", "2026-12-17")]).await;
        let e = entry(&plan, "CARD/DSC_0001.NEF");
        assert_eq!(e["state"], "refused");
        assert!(
            e["why"]
                .as_str()
                .unwrap()
                .contains("holds at most 1 photos"),
            "{e}"
        );
        let _ = &s.app;
    }
}
