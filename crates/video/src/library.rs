// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The footage this server knows: its folders (read only), each clip keyed and probed once (`media`), the probes
//! cached by key. From Tonalité NLE's prototype (`crates/nle`); the proxies it queued here are the worker's now,
//! which owns the machine's heavy work (docs/VIDEO.md).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::media::{self, Clip};

/// The files a folder's clips are, by extension. A phone's take keeps its packed mosaic as `.mosaic`, which is not
/// a film until it is developed (docs/VIDEO.md, step 4).
const EXTENSIONS: [&str; 6] = ["mov", "mp4", "m4v", "mts", "m2ts", "mkv"];

/// The files that are a clip of sound alone (docs/VIDEO.md, "Sounds in the library"; the owner, 2026-12-23: a
/// recorder's file, to sync with a camera's clip): a recorder's WAV or Broadcast Wave file, and the other files a
/// sound comes in. A clip of these has no picture (`Clip::sound_only`).
const SOUNDS: [&str; 7] = ["wav", "bwf", "flac", "aif", "aiff", "m4a", "mp3"];

/// What a file was keyed as, with the size and time it had then: a file that has neither changed is not read
/// again.
#[derive(Clone, Serialize, Deserialize)]
struct Known {
    size: u64,
    modified: SystemTime,
    key: String,
}

/// How far a scan has gone: films looked at, of how many.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct Scanning {
    pub done: usize,
    pub total: usize,
}

/// Films read at once while keying and probing: a first look at a large folder reads a few MB of each.
const READERS: usize = 4;
/// How often a scan keeps the keys it has made, so that a server stopped halfway doesn't read them again.
const SAVE_EVERY: Duration = Duration::from_secs(10);
/// The most a folder's listing holds, folders and films together.
const MAX_ENTRIES: usize = 5000;

pub struct Library {
    pub folders: Vec<PathBuf>,
    /// How many of `folders` are walked and listed; those after are held: a film there is read only when it is named
    /// (`clips_of`), is never listed nor queried, and stays known across a scan (films a person keeps in Immich).
    scanned: usize,
    /// Where probes and the index are kept (the worker's cache directory is the worker's; this is the api's).
    cache: PathBuf,
    entries: RwLock<BTreeMap<String, Clip>>,
    known: Mutex<HashMap<PathBuf, Known>>,
    /// Films that couldn't be keyed or probed, with the size and time they had: not tried again until they change.
    failed: Mutex<HashMap<PathBuf, (u64, SystemTime)>>,
    /// One scan at a time: two pages opened together would key the same new films twice.
    scanning: Mutex<()>,
    /// Where the scan under way stands; `None` between scans.
    progress: Mutex<Option<Scanning>>,
    /// The scan under way is asked to stop (the library's scan turned off).
    stop: AtomicBool,
    /// When the last scan ended, so the page asking again doesn't walk the library each time.
    last_scan: Mutex<Option<Instant>>,
    /// The clips known from before are being restored (`begin_restore`, then `restore`): a clip not known yet may be
    /// one of them.
    restoring: AtomicBool,
    /// The folders being looked through on their own (`look_at_dir`), one look each at a time.
    looking: Mutex<HashSet<PathBuf>>,
}

/// One folder of footage, one level of it: its folders and its films, each film's clip where it is known.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub folders: Vec<Folder>,
    pub films: Vec<Film>,
    /// Films here not yet looked at (no clip yet): `look_at_dir` reads them.
    pub pending: usize,
    /// More than `MAX_ENTRIES`: the first are listed.
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub name: String,
    /// A phone's take (a `mosaic.json` in it).
    pub take: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Film {
    pub name: String,
    pub size: u64,
    /// Its clip, once the film has been looked at; a film that can't be read has none.
    pub clip: Option<Clip>,
    /// Looked at and not a film that can be read.
    pub unreadable: bool,
}

/// A page of the clips known, those with every tag asked for (`Library::query`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub clips: Vec<Clip>,
    /// How many have the tags asked for, of which `clips` is a page.
    pub total: usize,
    /// For each tag (`media::TAG_NAMES`), its values and how many clips have each, among those with the other tags
    /// asked for: what choosing one would leave. The most first.
    pub facets: BTreeMap<String, Vec<(String, usize)>>,
}

impl Library {
    pub fn new(folders: Vec<PathBuf>, cache: PathBuf) -> Result<Self> {
        Self::with_held(folders, Vec::new(), cache)
    }

    /// As `new`, with folders `held` after them: never walked nor listed, a film there read only when named.
    pub fn with_held(
        mut folders: Vec<PathBuf>,
        held: Vec<PathBuf>,
        cache: PathBuf,
    ) -> Result<Self> {
        let scanned = folders.len();
        for h in held {
            if !folders.contains(&h) {
                folders.push(h);
            }
        }
        std::fs::create_dir_all(cache.join("probe"))?;
        let known = std::fs::read(cache.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Ok(Library {
            folders,
            scanned,
            cache,
            entries: RwLock::new(BTreeMap::new()),
            known: Mutex::new(known),
            failed: Mutex::new(HashMap::new()),
            scanning: Mutex::new(()),
            progress: Mutex::new(None),
            stop: AtomicBool::new(false),
            last_scan: Mutex::new(None),
            restoring: AtomicBool::new(false),
            looking: Mutex::new(HashSet::new()),
        })
    }

    /// Say that `restore` is coming, before it runs in the background: until it ends, `restoring` is true.
    pub fn begin_restore(&self) {
        self.restoring.store(true, Ordering::Relaxed);
    }

    /// Whether the clips known from before are still being restored.
    pub fn restoring(&self) -> bool {
        self.restoring.load(Ordering::Relaxed)
    }

    /// The clips known from before, without reading a film: each film in the index whose size and time haven't
    /// changed, with its kept probe. A server started again knows them at once; a film is read again only when
    /// asked (its folder opened, a scan). Returns how many clips there are.
    pub fn restore(&self) -> usize {
        let mut known: Vec<(PathBuf, Known)> = self
            .known
            .lock()
            .unwrap()
            .iter()
            .map(|(p, k)| (p.clone(), k.clone()))
            .collect();
        // The first place a film was found, as a scan takes it: folder by folder, by path.
        known.sort_by_key(|(p, _)| (self.place_of(p).map(|(i, _)| i), p.clone()));
        let mut found = BTreeMap::new();
        for (path, k) in known {
            let Some((root, rel)) = self.place_of(&path) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if (
                meta.len(),
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            ) != (k.size, k.modified)
            {
                continue;
            }
            if found.contains_key(&k.key) {
                continue;
            }
            let Some(c) = self.kept_probe(&k.key, root, &rel, Want::Any) else {
                continue;
            };
            found.insert(k.key, c);
        }
        let mut entries = self.entries.write().unwrap();
        for (key, c) in found {
            entries.entry(key).or_insert(c);
        }
        let n = entries.len();
        drop(entries);
        self.restoring.store(false, Ordering::Relaxed);
        n
    }

    /// How many clips are known.
    pub fn known(&self) -> usize {
        self.entries.read().unwrap().len()
    }

    /// The folder `dir` (a path inside folder `root`, `/`-separated, empty for the folder itself), if it is one and
    /// is inside it.
    fn dir_of(&self, root: usize, dir: &str) -> Option<PathBuf> {
        if root >= self.scanned {
            return None;
        }
        let base = self.folders.get(root)?.canonicalize().ok()?;
        let rel = dir.trim_matches('/');
        if rel
            .split('/')
            .any(|p| p == ".." || p.starts_with('.') && !p.is_empty())
        {
            return None;
        }
        let real = base.join(rel).canonicalize().ok()?;
        (real.starts_with(&base) && real.is_dir()).then_some(real)
    }

    /// Which folder a path is in, and the path inside it.
    fn place_of(&self, path: &Path) -> Option<(usize, String)> {
        self.folders.iter().enumerate().find_map(|(i, f)| {
            let rel = path.strip_prefix(f).ok()?;
            Some((i, rel.to_string_lossy().replace('\\', "/")))
        })
    }

    /// The clip a film is, if it is known and hasn't changed since.
    fn clip_at(&self, path: &Path, size: u64, modified: SystemTime) -> Option<Clip> {
        let key = {
            let known = self.known.lock().unwrap();
            let k = known.get(path)?;
            ((k.size, k.modified) == (size, modified)).then(|| k.key.clone())?
        };
        self.entries.read().unwrap().get(&key).cloned()
    }

    /// One level of folder `root` at `dir`: its folders (dated ones newest first, as a library is filed, then the
    /// others by name) and its films by name, each with its clip where it is known. Nothing is read but the folder.
    pub fn list_dir(&self, root: usize, dir: &str) -> Option<Listing> {
        let at = self.dir_of(root, dir)?;
        let mosaic = mosaic_movie(&at);
        let (mut folders, mut films, mut truncated) = (Vec::new(), Vec::new(), false);
        for e in std::fs::read_dir(&at).ok()?.flatten() {
            if folders.len() + films.len() >= MAX_ENTRIES {
                truncated = true;
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || mosaic.as_deref() == Some(name.as_str()) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let take = e.path().join("mosaic.json").is_file();
                folders.push(Folder { name, take });
            } else if is_file(&e) && is_clip(&name) {
                let Ok(meta) = std::fs::metadata(e.path()) else {
                    continue;
                };
                let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let path = e.path();
                let clip = self.clip_at(&path, meta.len(), modified);
                let unreadable = clip.is_none()
                    && self.failed.lock().unwrap().get(&path) == Some(&(meta.len(), modified));
                films.push(Film {
                    name,
                    size: meta.len(),
                    clip,
                    unreadable,
                });
            }
        }
        let dated = |f: &str| f.starts_with(|c: char| c.is_ascii_digit());
        folders.sort_by(|a, b| match (dated(&a.name), dated(&b.name)) {
            (true, true) => b.name.cmp(&a.name),
            (false, false) => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
        });
        films.sort_by_key(|f| f.name.to_lowercase());
        let pending = films
            .iter()
            .filter(|f| f.clip.is_none() && !f.unreadable)
            .count();
        Some(Listing {
            folders,
            films,
            pending,
            truncated,
        })
    }

    /// The films of folder `root` at `dir` itself (not its folders) looked at: keyed and probed where they are new,
    /// joining the clips known. One look per folder at a time: `None` at once while one is under way. Blocking.
    pub fn look_at_dir(&self, root: usize, dir: &str) -> Option<Result<usize>> {
        let at = self.dir_of(root, dir)?;
        if !self.looking.lock().unwrap().insert(at.clone()) {
            return None;
        }
        let files: Vec<(usize, String, PathBuf)> = films_in(&at)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| {
                let (i, rel) = self.place_of(&p).or_else(|| {
                    // A folder given by a link: the path as listed under the folder.
                    let rel = p.strip_prefix(&at).ok()?.to_string_lossy().into_owned();
                    let d = dir.trim_matches('/');
                    Some((
                        root,
                        if d.is_empty() {
                            rel
                        } else {
                            format!("{d}/{rel}")
                        },
                    ))
                })?;
                Some((i, rel, p))
            })
            .collect();
        let result = self.look_at(&files, false);
        self.looking.lock().unwrap().remove(&at);
        Some(result)
    }

    /// The clips of these files (each in one of the folders), looked at where they are new: the phone's take, its
    /// films named. A film filed twice is one clip, under the first place it was found. Blocking.
    pub fn clips_of(&self, paths: &[PathBuf]) -> Vec<(PathBuf, Clip)> {
        let files: Vec<(usize, String, PathBuf)> = paths
            .iter()
            .filter_map(|p| {
                let (i, rel) = self.place_of(p)?;
                Some((i, rel, p.clone()))
            })
            .collect();
        if let Err(e) = self.look_at(&files, false) {
            tracing::warn!("the videos' index: {e:#}");
        }
        paths
            .iter()
            .filter_map(|p| {
                let meta = std::fs::metadata(p).ok()?;
                let clip = self.clip_at(
                    p,
                    meta.len(),
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                )?;
                Some((p.clone(), clip))
            })
            .collect()
    }

    /// The clips known with every tag in `asked` (a tag's name, `media::TAG_NAMES`, and its value) and, where
    /// `text` is given, with it in their path or camera (any case): the latest first, `limit` from `offset`.
    pub fn query(
        &self,
        asked: &[(String, String)],
        text: &str,
        offset: usize,
        limit: usize,
    ) -> Page {
        let text = text.trim().to_lowercase();
        let entries = self.entries.read().unwrap();
        let has = |c: &Clip, skip: Option<&str>| {
            !self.is_held(c)
                && asked
                    .iter()
                    .filter(|(n, _)| Some(n.as_str()) != skip)
                    .all(|(n, v)| c.tags.get(n) == Some(v.as_str()))
                && (text.is_empty()
                    || c.rel.to_lowercase().contains(&text)
                    || c.camera
                        .as_deref()
                        .is_some_and(|m| m.to_lowercase().contains(&text)))
        };
        let mut facets = BTreeMap::new();
        for name in media::TAG_NAMES {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            for c in entries.values().filter(|c| has(c, Some(name))) {
                if let Some(v) = c.tags.get(name) {
                    *counts.entry(v).or_default() += 1;
                }
            }
            let mut counts: Vec<(String, usize)> = counts
                .into_iter()
                .map(|(v, n)| (v.to_string(), n))
                .collect();
            counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            facets.insert(name.to_string(), counts);
        }
        let mut clips: Vec<&Clip> = entries.values().filter(|c| has(c, None)).collect();
        clips.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.rel.cmp(&b.rel)));
        Page {
            total: clips.len(),
            clips: clips
                .into_iter()
                .skip(offset)
                .take(limit)
                .cloned()
                .collect(),
            facets,
        }
    }

    /// Whether a clip's film is in a held folder (`with_held`): known by its key only, never listed.
    pub fn is_held(&self, c: &Clip) -> bool {
        c.root >= self.scanned
    }

    pub fn source_path(&self, c: &Clip) -> PathBuf {
        self.folders[c.root].join(&c.rel)
    }

    /// Every clip, the latest first (by when it was recorded, else by name). While a scan runs, the clips it has
    /// found so far.
    pub fn list(&self) -> Vec<Clip> {
        let mut v: Vec<Clip> = self
            .entries
            .read()
            .unwrap()
            .values()
            .filter(|c| !self.is_held(c))
            .cloned()
            .collect();
        v.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.rel.cmp(&b.rel)));
        v
    }

    pub fn get(&self, key: &str) -> Option<Clip> {
        self.entries.read().unwrap().get(key).cloned()
    }

    /// Where the scan under way stands, or `None` when none is.
    pub fn scanning(&self) -> Option<Scanning> {
        *self.progress.lock().unwrap()
    }

    /// Walk the folders, key and probe what is new, and forget what is gone. Blocking: a new film is read in part to
    /// be keyed. Waits for a scan under way to end first. Returns how many clips there are.
    pub fn scan(&self) -> Result<usize> {
        let _one = self.scanning.lock().unwrap();
        self.scan_now()
    }

    /// As `scan`, unless one is under way: then `None` at once.
    pub fn scan_if_idle(&self) -> Option<Result<usize>> {
        let _one = self.scanning.try_lock().ok()?;
        Some(self.scan_now())
    }

    /// Stop the scan under way, and any about to begin, until `keep_scanning`: the films looked at stay known, nothing
    /// is forgotten.
    pub fn stop_scan(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Scans may run again: taken back, a `stop_scan` the scan under way hasn't acted on yet (turned off and on again
    /// quickly) is as if it never was.
    pub fn keep_scanning(&self) {
        self.stop.store(false, Ordering::Relaxed);
    }

    /// How long ago the last whole scan ended; `None` before the first.
    pub fn since_scan(&self) -> Option<Duration> {
        self.last_scan.lock().unwrap().map(|t| t.elapsed())
    }

    fn scan_now(&self) -> Result<usize> {
        // `stop` is left as it is: turned off just before this began, the scan must stop at once. Turning the scan on
        // takes it back (`keep_scanning`).
        let mut files = Vec::new();
        for (i, folder) in self.folders.iter().enumerate().take(self.scanned) {
            if let Err(e) = walk(folder, folder, i, &mut files) {
                tracing::warn!("{}: {e:#}", folder.display());
            }
        }
        let total = files.len();
        *self.progress.lock().unwrap() = Some(Scanning { done: 0, total });
        let result = self.look_at(&files, true);
        *self.progress.lock().unwrap() = None;
        if !self.stop.load(Ordering::Relaxed) {
            *self.last_scan.lock().unwrap() = Some(Instant::now());
        }
        result
    }

    /// Each film keyed (from the index where it hasn't changed) and probed (from the cache where it was before),
    /// `READERS` at a time. The clips found join the list as they come. After a `whole` look (every film of every
    /// folder) the list is exactly the films there, each under the first place it was found; after another, the
    /// films looked at have joined it. A whole look takes a film's kept probe whatever version made it: only a
    /// folder opened reads its films again for what a newer probe tells (`Want`). A whole look stopped halfway
    /// (`stop_scan`) is as another: what it found has joined, and nothing is forgotten.
    fn look_at(&self, files: &[(usize, String, PathBuf)], whole: bool) -> Result<usize> {
        let want = if whole { Want::Known } else { Want::Current };
        let known = &self.known;
        let changed = AtomicBool::new(false);
        let next = AtomicUsize::new(0);
        let done = AtomicUsize::new(0);
        let saved = Mutex::new(Instant::now());
        let results: Vec<Mutex<Option<(String, Clip)>>> =
            files.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|s| {
            for _ in 0..READERS.min(files.len()) {
                s.spawn(|| {
                    loop {
                        if whole && self.stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((root, rel, path)) = files.get(i) else {
                            break;
                        };
                        if let Some(found) =
                            self.look_at_one(*root, rel, path, known, &changed, want)
                        {
                            // A film filed twice stays under the first place it was found; one probed
                            // again at its place takes the new probe.
                            let mut entries = self.entries.write().unwrap();
                            // A film no longer where it was found (moved) takes its new place.
                            match entries.get(&found.0) {
                                Some(c)
                                    if (c.root, &c.rel) != (found.1.root, &found.1.rel)
                                        && self.source_path(c).exists() => {}
                                _ => {
                                    entries.insert(found.0.clone(), found.1.clone());
                                }
                            }
                            *results[i].lock().unwrap() = Some(found);
                        }
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if whole && let Some(p) = self.progress.lock().unwrap().as_mut() {
                            p.done = p.done.max(n);
                        }
                        let mut at = saved.lock().unwrap();
                        if at.elapsed() >= SAVE_EVERY && changed.load(Ordering::Relaxed) {
                            *at = Instant::now();
                            if let Err(e) = self.save_index(&known.lock().unwrap()) {
                                tracing::warn!("the videos' index: {e:#}");
                            }
                        }
                    }
                });
            }
        });
        let mut found = BTreeMap::new();
        for r in results {
            if let Some((key, clip)) = r.into_inner().unwrap() {
                // The same film twice: the first place it was found.
                found.entry(key).or_insert(clip);
            }
        }
        let n = found.len();
        let whole = whole && !self.stop.load(Ordering::Relaxed);
        let mut known = self.known.lock().unwrap();
        let before = known.len();
        if whole {
            known.retain(|p, _| p.exists());
        }
        if changed.into_inner() || known.len() != before {
            self.save_index(&known)?;
        }
        drop(known);
        if whole {
            self.failed.lock().unwrap().retain(|p, _| p.exists());
            let mut entries = self.entries.write().unwrap();
            // The held folders' films are not walked: they stay as they were.
            for (k, c) in entries.iter().filter(|(_, c)| c.root >= self.scanned) {
                found.entry(k.clone()).or_insert_with(|| c.clone());
            }
            *entries = found;
        }
        Ok(n)
    }

    /// One film's key and clip, or `None` where it can't be read (said once, until it changes).
    fn look_at_one(
        &self,
        root: usize,
        rel: &str,
        path: &Path,
        known: &Mutex<HashMap<PathBuf, Known>>,
        changed: &AtomicBool,
        want: Want,
    ) -> Option<(String, Clip)> {
        let meta = std::fs::metadata(path).ok()?;
        let stamp = (
            meta.len(),
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        );
        if self.failed.lock().unwrap().get(path) == Some(&stamp) {
            return None;
        }
        let fail = |e: anyhow::Error| {
            tracing::warn!("{rel}: {e:#}");
            self.failed
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), stamp);
            None
        };
        let was = known.lock().unwrap().get(path).cloned();
        let key = match was {
            Some(k) if (k.size, k.modified) == stamp => k.key,
            _ => match media::key(path) {
                Ok(key) => {
                    let (size, modified) = stamp;
                    known.lock().unwrap().insert(
                        path.to_path_buf(),
                        Known {
                            size,
                            modified,
                            key: key.clone(),
                        },
                    );
                    changed.store(true, Ordering::Relaxed);
                    key
                }
                Err(e) => return fail(e),
            },
        };
        let clip = match self.kept_probe(&key, root, rel, want) {
            Some(c) => c,
            None => match media::probe(path, root, rel, key.clone()) {
                Ok(c) => {
                    let cache = self.cache.join("probe").join(format!("{key}.json"));
                    let written = serde_json::to_vec_pretty(&c)
                        .map_err(anyhow::Error::from)
                        .and_then(|b| Ok(std::fs::write(&cache, b)?));
                    if let Err(e) = written {
                        tracing::warn!("{}: {e:#}", cache.display());
                    }
                    ready(c)
                }
                Err(e) => return fail(e),
            },
        };
        Some((key, clip))
    }

    /// The probe kept for `key`, as the clip at `rel` in folder `root`, if it is one `want` takes.
    fn kept_probe(&self, key: &str, root: usize, rel: &str, want: Want) -> Option<Clip> {
        let cache = self.cache.join("probe").join(format!("{key}.json"));
        let mut c = std::fs::read(&cache)
            .ok()
            .and_then(|b| serde_json::from_slice::<Clip>(&b).ok())
            .filter(|c| match want {
                Want::Any => true,
                Want::Known => c.colour != media::Colour::Unknown,
                Want::Current => c.colour != media::Colour::Unknown && c.probed == media::PROBE,
            })?;
        (c.root, c.rel) = (root, rel.to_string());
        c.name = rel.rsplit('/').next().unwrap_or(rel).to_string();
        Some(ready(c))
    }

    /// The keys made so far, written whole and then put in place.
    fn save_index(&self, known: &HashMap<PathBuf, Known>) -> Result<()> {
        let to = self.cache.join("index.json");
        let tmp = self.cache.join(".index.json.part");
        std::fs::write(&tmp, serde_json::to_vec(known)?)?;
        std::fs::rename(&tmp, &to)?;
        Ok(())
    }
}

/// Which kept probes a look takes instead of reading the film again.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    /// Any: a clip known before its film is looked at again (a server started).
    Any,
    /// Any version, but not one whose colour couldn't be told (the classifier may have learned it since, as an
    /// iPhone's SDR ProRes, once taken for unknown): a scan, which must not read every film again because a
    /// newer probe would tell a little more.
    Known,
    /// Only one as this server probes (`media::PROBE`), colour told: a folder opened, a few films read for all
    /// there is to know.
    Current,
}

/// A clip as it is read: what is worked out each time, not kept with its probe (one kept from before had none).
fn ready(mut c: Clip) -> Clip {
    if c.make.is_none() && c.probed < media::PROBE {
        // A probe from before the make was read: what the camera's model tells, until the film is read again.
        c.make = media::make_of_model(c.camera.as_deref());
    }
    c.upright = c.flag_turns();
    c.tags = c.tags();
    c
}

/// The takes under `dir`: every folder with a `mosaic.json`, hidden folders left out, as paths inside `dir`, in
/// order. A take's own folders are not looked in.
pub fn takes_in(dir: &Path) -> Result<Vec<String>> {
    fn look(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
        if dir.join("mosaic.json").is_file() {
            let rel = dir.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
            out.push(rel);
            return Ok(());
        }
        let mut items: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
        items.sort_by_key(|e| e.file_name());
        for e in items {
            let hidden = e.file_name().to_string_lossy().starts_with('.');
            if !hidden && e.file_type().is_ok_and(|t| t.is_dir()) {
                look(root, &e.path(), out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if dir.is_dir() {
        look(dir, dir, &mut out)?;
    }
    Ok(out)
}

/// The clips in `dir` itself, not its folders, as a walk keeps them: a take's films, leaving out its packed mosaic,
/// and a folder's sounds (`is_clip`).
pub fn films_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mosaic = mosaic_movie(dir);
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(is_file)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            !name.starts_with('.') && mosaic.as_deref() != Some(name.as_str()) && is_clip(&name)
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    Ok(out)
}

/// A file, or a link to one: a film linked into a folder is one of its films. A linked folder is not followed.
fn is_file(e: &std::fs::DirEntry) -> bool {
    e.file_type()
        .is_ok_and(|t| t.is_file() || t.is_symlink() && e.path().is_file())
}

/// Whether a file is a film, by its name.
pub fn is_film(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str())
}

/// Whether a file is a sound alone, by its name (`SOUNDS`).
pub fn is_sound(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    SOUNDS.contains(&ext.as_str())
}

/// Whether a file is one of a folder's clips: a film, or a sound alone.
pub fn is_clip(name: &str) -> bool {
    is_film(name) || is_sound(name)
}

/// The films under `dir`, as (folder, path inside it, path). Hidden files and folders are left out (a videos
/// folder's `.incoming`, among them), and so is a take's packed mosaic, whatever it is named: a folder with a
/// `mosaic.json` names its movie there (`movie`), `mosaic.mov` before it did.
fn walk(root: &Path, dir: &Path, i: usize, out: &mut Vec<(usize, String, PathBuf)>) -> Result<()> {
    let mut items: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());
    let mosaic = mosaic_movie(dir);
    for e in items {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || mosaic.as_deref() == Some(name.as_str()) {
            continue;
        }
        let path = e.path();
        let ft = e.file_type()?;
        if ft.is_dir() {
            walk(root, &path, i, out)?;
        } else if is_file(&e) && is_clip(&name) {
            let rel = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((i, rel, path));
        }
    }
    Ok(())
}

/// The packed mosaic's file name in a take's folder, if it is one.
fn mosaic_movie(dir: &Path) -> Option<String> {
    let layout: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("mosaic.json")).ok()?).ok()?;
    Some(layout["movie"].as_str().unwrap_or("mosaic.mov").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A take's packed mosaic is not a clip, whatever it is named; the film developed beside it is.
    #[test]
    fn a_takes_mosaic_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let take = dir.path().join("2026/2026-12-12/take-01");
        std::fs::create_dir_all(&take).unwrap();
        std::fs::write(take.join("mosaic.json"), r#"{"version":4}"#).unwrap();
        for name in ["mosaic.mov", "developed.mov", "notes.txt"] {
            std::fs::write(take.join(name), b"x").unwrap();
        }
        let older = dir.path().join("older");
        std::fs::create_dir_all(&older).unwrap();
        std::fs::write(
            older.join("mosaic.json"),
            r#"{"version":4,"movie":"20261212-114726.mosaic"}"#,
        )
        .unwrap();
        std::fs::write(older.join("mosaic.mov"), b"x").unwrap();
        std::fs::create_dir_all(dir.path().join(".incoming")).unwrap();
        std::fs::write(dir.path().join(".incoming/part.mov"), b"x").unwrap();
        let mut out = Vec::new();
        walk(dir.path(), dir.path(), 0, &mut out).unwrap();
        let rels: Vec<_> = out.iter().map(|(_, r, _)| r.as_str()).collect();
        assert_eq!(
            rels,
            ["2026/2026-12-12/take-01/developed.mov", "older/mosaic.mov"]
        );
    }

    /// A recorder's file is one of a folder's clips, beside the films; other files are not.
    #[test]
    fn a_folders_sounds_are_its_clips_too() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "A001.mov",
            "ZOOM0001.WAV",
            "room.flac",
            "notes.txt",
            "cover.jpg",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let mut out = Vec::new();
        walk(dir.path(), dir.path(), 0, &mut out).unwrap();
        let rels: Vec<_> = out.iter().map(|(_, r, _)| r.as_str()).collect();
        assert_eq!(rels, ["A001.mov", "ZOOM0001.WAV", "room.flac"]);
        assert!(is_sound("ZOOM0001.WAV") && !is_film("ZOOM0001.WAV") && is_clip("a.m4a"));
        // Read with the folder's films when it is opened, or when one arrives from a phone.
        let names: Vec<_> = films_in(dir.path())
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, ["A001.mov", "ZOOM0001.WAV", "room.flac"]);
        assert!(!is_sound("A001.mov") && !is_clip("notes.txt"));
    }

    /// The takes of a videos folder: the folders with a layout, wherever they are filed, hidden ones left out.
    #[test]
    fn takes_are_the_folders_with_a_layout() {
        let dir = tempfile::tempdir().unwrap();
        for (folder, layout) in [
            ("2026/2026-12-14/take-02", true),
            ("2026/2026-12-14/take-01", true),
            ("2026/2026-12-14/take-01/ref", true),
            ("2026/12.December/2026-12-15/run-1/take-01", true),
            ("2026/2026-12-14/stills", false),
            (".incoming/take-09", true),
        ] {
            let d = dir.path().join(folder);
            std::fs::create_dir_all(&d).unwrap();
            if layout {
                std::fs::write(d.join("mosaic.json"), "{}").unwrap();
            }
        }
        assert_eq!(
            takes_in(dir.path()).unwrap(),
            [
                "2026/12.December/2026-12-15/run-1/take-01",
                "2026/2026-12-14/take-01",
                "2026/2026-12-14/take-02"
            ]
        );
        assert!(takes_in(&dir.path().join("absent")).unwrap().is_empty());
    }

    /// A take's own films, as the phone asks for them: the same rules, without its folders.
    #[test]
    fn a_takes_films_are_its_own() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mosaic.json"), r#"{"version":4}"#).unwrap();
        for name in [
            "mosaic.mov",
            "developed.mov",
            "B.MP4",
            ".part.mov",
            "notes.txt",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        std::fs::create_dir_all(dir.path().join("inner")).unwrap();
        std::fs::write(dir.path().join("inner/other.mov"), b"x").unwrap();
        let names: Vec<_> = films_in(dir.path())
            .unwrap()
            .into_iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["B.MP4", "developed.mov"]);
    }

    /// A folder looked through: each film a clip once, its copy under the first place it was found, a broken film
    /// left out and not read again; the keys kept for the next start; no scan while one is under way.
    #[test]
    fn a_film_cached_as_unknown_is_probed_again() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("films");
        std::fs::create_dir_all(&films).unwrap();
        let Some(made) =
            crate::ffmpeg::tests::make_clip(dir.path(), "made.mp4", media::Colour::Sdr, 1)
        else {
            return;
        };
        std::fs::rename(made, films.join("one.mp4")).unwrap();
        let cache = dir.path().join("cache");
        let lib = Library::new(vec![films.clone()], cache.clone()).unwrap();
        lib.scan().unwrap();
        let clip = lib.list().remove(0);
        assert_eq!(clip.colour, media::Colour::Sdr);
        // As an older classifier left it.
        let probe = cache.join("probe").join(format!("{}.json", clip.key));
        let mut cached: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&probe).unwrap()).unwrap();
        cached["colour"] = "unknown".into();
        std::fs::write(&probe, serde_json::to_vec(&cached).unwrap()).unwrap();
        let again = Library::new(vec![films], cache).unwrap();
        again.scan().unwrap();
        assert_eq!(again.list()[0].colour, media::Colour::Sdr);
    }

    /// A scan doesn't read a film again because a newer probe would tell more (here, the make): it takes the
    /// probe it has, the make told by the model. Opening the film's folder reads it again for all of it. A scan
    /// turned off stops, and forgets nothing.
    #[test]
    fn a_scan_keeps_older_probes_and_stops_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("films");
        std::fs::create_dir_all(&films).unwrap();
        let Some(made) =
            crate::ffmpeg::tests::make_clip(dir.path(), "made.mp4", media::Colour::Sdr, 1)
        else {
            return;
        };
        std::fs::rename(made, films.join("one.mp4")).unwrap();
        let cache = dir.path().join("cache");
        let lib = Library::new(vec![films.clone()], cache.clone()).unwrap();
        lib.scan().unwrap();
        let key = lib.list()[0].key.clone();
        // As the first probe left it: no make, no version.
        let probe = cache.join("probe").join(format!("{key}.json"));
        let mut cached: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&probe).unwrap()).unwrap();
        cached["camera"] = "iPhone 12".into();
        cached.as_object_mut().unwrap().remove("make");
        cached.as_object_mut().unwrap().remove("probed");
        let old = serde_json::to_vec(&cached).unwrap();
        std::fs::write(&probe, &old).unwrap();

        let again = Library::new(vec![films.clone()], cache).unwrap();
        again.scan().unwrap();
        let clip = again.get(&key).unwrap();
        assert_eq!((clip.probed, clip.make.as_deref()), (0, Some("Apple")));
        assert_eq!(std::fs::read(&probe).unwrap(), old, "not read again");
        assert!(again.since_scan().is_some());

        again.look_at_dir(0, "").unwrap().unwrap();
        assert_eq!(again.get(&key).unwrap().probed, media::PROBE);

        // Stopped before it began: nothing looked at, and nothing forgotten.
        let files = vec![(0, "one.mp4".to_string(), films.join("one.mp4"))];
        again.stop_scan();
        assert_eq!(again.look_at(&files, true).unwrap(), 0);
        assert_eq!(again.known(), 1);
        again.keep_scanning();
        assert_eq!(again.look_at(&files, true).unwrap(), 1);
    }

    #[test]
    fn a_scan_finds_each_film_once() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("films");
        std::fs::create_dir_all(films.join("b")).unwrap();
        for (name, seconds) in [("a/one.mp4", 1), ("b/two.mp4", 2), ("c/three.mp4", 3)] {
            std::fs::create_dir_all(films.join(name).parent().unwrap()).unwrap();
            let Some(made) = crate::ffmpeg::tests::make_clip(
                dir.path(),
                "made.mp4",
                media::Colour::Sdr,
                seconds,
            ) else {
                return;
            };
            std::fs::rename(made, films.join(name)).unwrap();
        }
        std::fs::copy(films.join("a/one.mp4"), films.join("b/one-again.mp4")).unwrap();
        std::fs::write(films.join("b/broken.mov"), b"not a film").unwrap();
        let cache = dir.path().join("cache");
        let lib = Library::new(vec![films.clone()], cache.clone()).unwrap();
        assert_eq!(lib.scan().unwrap(), 3);
        assert_eq!(lib.scanning(), None);
        let mut rels: Vec<_> = lib.list().into_iter().map(|c| c.rel).collect();
        rels.sort();
        assert_eq!(rels, ["a/one.mp4", "b/two.mp4", "c/three.mp4"]);
        assert!(
            lib.failed
                .lock()
                .unwrap()
                .contains_key(&films.join("b/broken.mov"))
        );
        // Kept for the next start: every film keyed, the broken one too.
        let index: HashMap<PathBuf, Known> =
            serde_json::from_slice(&std::fs::read(cache.join("index.json")).unwrap()).unwrap();
        assert_eq!(index.len(), 5);
        let again = Library::new(vec![films.clone()], cache).unwrap();
        assert_eq!(again.scan().unwrap(), 3);
        // A scan under way: another isn't started, and the list is what it has so far.
        let _under_way = lib.scanning.lock().unwrap();
        assert!(lib.scan_if_idle().is_none());
        assert_eq!(lib.list().len(), 3);
    }

    /// A held folder (films a person keeps in Immich) is never walked nor listed: a film there is known only once
    /// named, stays known across a scan and a start, and, moved (Immich files it again), takes its new place.
    #[test]
    fn a_held_folders_films_are_known_only_when_named() {
        let dir = tempfile::tempdir().unwrap();
        let (films, held) = (dir.path().join("films"), dir.path().join("held"));
        std::fs::create_dir_all(&films).unwrap();
        std::fs::create_dir_all(held.join("ann")).unwrap();
        let Some(made) =
            crate::ffmpeg::tests::make_clip(dir.path(), "made.mp4", media::Colour::Sdr, 1)
        else {
            return;
        };
        std::fs::rename(made, held.join("ann/kept.mp4")).unwrap();
        let cache = dir.path().join("cache");
        let lib =
            Library::with_held(vec![films.clone()], vec![held.clone()], cache.clone()).unwrap();
        assert_eq!(lib.scan().unwrap(), 0, "not walked");
        let found = lib.clips_of(&[held.join("ann/kept.mp4")]);
        let clip = found[0].1.clone();
        assert!(lib.is_held(&clip));
        assert_eq!(lib.get(&clip.key).unwrap().rel, "ann/kept.mp4");
        assert!(
            lib.list().is_empty() && lib.query(&[], "", 0, 10).total == 0,
            "never listed"
        );
        assert!(lib.list_dir(1, "").is_none(), "nor browsed");
        lib.scan().unwrap();
        assert!(lib.get(&clip.key).is_some(), "kept across a scan");
        let again = Library::with_held(vec![films], vec![held.clone()], cache).unwrap();
        again.restore();
        assert!(again.get(&clip.key).is_some(), "and a start");
        std::fs::create_dir_all(held.join("ann/2026")).unwrap();
        std::fs::rename(held.join("ann/kept.mp4"), held.join("ann/2026/kept.mp4")).unwrap();
        again.clips_of(&[held.join("ann/2026/kept.mp4")]);
        assert_eq!(again.get(&clip.key).unwrap().rel, "ann/2026/kept.mp4");
    }

    /// Browsing reads one folder at a time: a listing reads nothing but the folder, its films are looked at on
    /// their own, the rest stay unread; a server started again knows them without reading a film; the clips known
    /// are filtered by their tags.
    #[test]
    fn a_folder_is_browsed_without_a_scan() {
        let dir = tempfile::tempdir().unwrap();
        let films = dir.path().join("films");
        for (name, seconds) in [
            ("2025/a.mp4", 1),
            ("2026/12/b.mp4", 2),
            ("2026/12/c.mp4", 12),
        ] {
            std::fs::create_dir_all(films.join(name).parent().unwrap()).unwrap();
            let Some(made) = crate::ffmpeg::tests::make_clip(
                dir.path(),
                "made.mp4",
                media::Colour::Sdr,
                seconds,
            ) else {
                return;
            };
            std::fs::rename(made, films.join(name)).unwrap();
        }
        std::fs::write(films.join("2026/12/broken.mov"), b"not a film").unwrap();
        std::fs::create_dir_all(films.join("2026/12/take-01")).unwrap();
        std::fs::write(films.join("2026/12/take-01/mosaic.json"), "{}").unwrap();
        std::fs::create_dir_all(films.join("Other")).unwrap();
        let cache = dir.path().join("cache");
        let lib = Library::new(vec![films.clone()], cache.clone()).unwrap();

        let top = lib.list_dir(0, "").unwrap();
        let names: Vec<_> = top.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            ["2026", "2025", "Other"],
            "dated folders newest first"
        );
        assert!(top.films.is_empty());
        assert!(lib.list_dir(0, "../").is_none() && lib.list_dir(0, "nowhere").is_none());
        assert!(lib.list_dir(1, "").is_none());

        let month = lib.list_dir(0, "2026/12").unwrap();
        assert_eq!((month.pending, month.films.len()), (3, 3));
        assert!(month.folders[0].take);
        assert_eq!(lib.known(), 0, "listing reads no film");

        assert_eq!(lib.look_at_dir(0, "2026/12").unwrap().unwrap(), 2);
        let month = lib.list_dir(0, "2026/12").unwrap();
        assert_eq!(month.pending, 0);
        let broken = month.films.iter().find(|f| f.name == "broken.mov").unwrap();
        assert!(broken.unreadable && broken.clip.is_none());
        let b = month
            .films
            .iter()
            .find(|f| f.name == "b.mp4")
            .unwrap()
            .clip
            .clone()
            .unwrap();
        assert_eq!(
            (b.rel.as_str(), b.tags.orientation.as_str()),
            ("2026/12/b.mp4", "landscape")
        );
        assert_eq!(lib.known(), 2, "the other folders stay unread");

        // Started again: known at once, no film read.
        let again = Library::new(vec![films.clone()], cache).unwrap();
        assert_eq!(again.restore(), 2);
        assert!(again.get(&b.key).is_some());
        assert_eq!(
            again.list_dir(0, "2026/12").unwrap().pending,
            1,
            "only the broken film, said again"
        );

        // A film named by path (a phone's take): looked at on its own.
        let a = films.join("2025/a.mp4");
        let named = again.clips_of(std::slice::from_ref(&a));
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].1.rel, "2025/a.mp4");

        // Filtered by tags, with what each choice would leave.
        let all = again.query(&[], "", 0, 10);
        assert_eq!(all.total, 3);
        let long = again.query(&[("length".into(), "10 s – 1 min".into())], "", 0, 10);
        assert_eq!(long.total, 1);
        assert_eq!(long.clips[0].name, "c.mp4");
        let lengths = &long.facets["length"];
        assert_eq!(
            lengths.iter().map(|(_, n)| n).sum::<usize>(),
            3,
            "a tag's own choice doesn't narrow it"
        );
        assert_eq!(long.facets["orientation"], [("landscape".to_string(), 1)]);
        assert_eq!(again.query(&[], "2025/", 0, 10).total, 1);
        let paged = again.query(&[], "", 2, 10);
        assert_eq!((paged.total, paged.clips.len()), (3, 1));
    }
}
