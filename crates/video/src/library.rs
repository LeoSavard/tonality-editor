// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The footage this server knows: its folders (read only), each clip keyed and probed once (`media`), the probes
//! cached by key. From Tonalité NLE's prototype (`crates/nle`); the proxies it queued here are the worker's now,
//! which owns the machine's heavy work (docs/VIDEO.md).

use std::collections::{BTreeMap, HashMap};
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

pub struct Library {
    pub folders: Vec<PathBuf>,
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
}

impl Library {
    pub fn new(folders: Vec<PathBuf>, cache: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(cache.join("probe"))?;
        let known = std::fs::read(cache.join("index.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Ok(Library {
            folders,
            cache,
            entries: RwLock::new(BTreeMap::new()),
            known: Mutex::new(known),
            failed: Mutex::new(HashMap::new()),
            scanning: Mutex::new(()),
            progress: Mutex::new(None),
        })
    }

    pub fn source_path(&self, c: &Clip) -> PathBuf {
        self.folders[c.root].join(&c.rel)
    }

    /// Every clip, the latest first (by when it was recorded, else by name). While a scan runs, the clips it has
    /// found so far.
    pub fn list(&self) -> Vec<Clip> {
        let mut v: Vec<Clip> = self.entries.read().unwrap().values().cloned().collect();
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

    fn scan_now(&self) -> Result<usize> {
        let mut files = Vec::new();
        for (i, folder) in self.folders.iter().enumerate() {
            if let Err(e) = walk(folder, folder, i, &mut files) {
                tracing::warn!("{}: {e:#}", folder.display());
            }
        }
        let total = files.len();
        *self.progress.lock().unwrap() = Some(Scanning { done: 0, total });
        let result = self.look_at(&files);
        *self.progress.lock().unwrap() = None;
        result
    }

    /// Each film keyed (from the index where it hasn't changed) and probed (from the cache where it was before),
    /// `READERS` at a time. The clips found join the list as they come; at the end the list is exactly the films
    /// there, each film under the first place it was found.
    fn look_at(&self, files: &[(usize, String, PathBuf)]) -> Result<usize> {
        let known = Mutex::new(self.known.lock().unwrap().clone());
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
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((root, rel, path)) = files.get(i) else {
                            break;
                        };
                        if let Some(found) = self.look_at_one(*root, rel, path, &known, &changed) {
                            self.entries
                                .write()
                                .unwrap()
                                .entry(found.0.clone())
                                .or_insert_with(|| found.1.clone());
                            *results[i].lock().unwrap() = Some(found);
                        }
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if let Some(p) = self.progress.lock().unwrap().as_mut() {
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
        let mut known = known.into_inner().unwrap();
        let before = known.len();
        known.retain(|p, _| p.exists());
        if changed.into_inner() || known.len() != before {
            self.save_index(&known)?;
        }
        *self.known.lock().unwrap() = known;
        self.failed.lock().unwrap().retain(|p, _| p.exists());
        let n = found.len();
        *self.entries.write().unwrap() = found;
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
        let cache = self.cache.join("probe").join(format!("{key}.json"));
        // A film whose colour couldn't be told is probed again: the classifier may have learned it since (an
        // iPhone's SDR ProRes, once taken for unknown). The others keep their probe.
        let mut clip = match std::fs::read(&cache)
            .ok()
            .and_then(|b| serde_json::from_slice::<Clip>(&b).ok())
            .filter(|c| c.colour != media::Colour::Unknown)
        {
            Some(mut c) => {
                (c.root, c.rel) = (root, rel.to_string());
                c.name = rel.rsplit('/').next().unwrap_or(rel).to_string();
                c
            }
            None => match media::probe(path, root, rel, key.clone()) {
                Ok(c) => {
                    let written = serde_json::to_vec_pretty(&c)
                        .map_err(anyhow::Error::from)
                        .and_then(|b| Ok(std::fs::write(&cache, b)?));
                    if let Err(e) = written {
                        tracing::warn!("{}: {e:#}", cache.display());
                    }
                    c
                }
                Err(e) => return fail(e),
            },
        };
        // Worked out on every read, not kept with the probe: a cached probe from before it had none.
        clip.upright = clip.flag_turns();
        Some((key, clip))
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

/// The films in `dir` itself, not its folders, as a walk keeps them: a take's films, leaving out its packed mosaic.
pub fn films_in(dir: &Path) -> Result<Vec<PathBuf>> {
    let mosaic = mosaic_movie(dir);
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            !name.starts_with('.') && mosaic.as_deref() != Some(name.as_str()) && is_film(&name)
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    Ok(out)
}

fn is_film(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str())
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
        } else if ft.is_file() && is_film(&name) {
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
}
