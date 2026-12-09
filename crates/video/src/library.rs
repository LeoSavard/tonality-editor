// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! The footage the server knows: its roots (read only), each clip's probe (cached by key), and the queue that makes
//! proxies and thumbnails on the GPU, one at a time.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use anyhow::{Result, bail};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

use crate::media::{self, Clip};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Proxy {
    Missing,
    Queued,
    Making { progress: f64 },
    Ready,
    Failed { error: String },
    NotYet { reason: String },
}

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    #[serde(flatten)]
    pub clip: Clip,
    pub proxy: Proxy,
    pub colour_label: &'static str,
    pub exportable: bool,
}

pub struct Library {
    pub roots: Vec<PathBuf>,
    pub data: PathBuf,
    entries: RwLock<BTreeMap<String, Entry>>,
    queue: mpsc::UnboundedSender<String>,
}

const EXTENSIONS: [&str; 5] = ["mov", "mp4", "m4v", "mts", "m2ts"];

impl Library {
    pub fn new(roots: Vec<PathBuf>, data: PathBuf) -> Result<Arc<Self>> {
        for d in ["probe", "proxies", "thumbs", "projects", "exports"] {
            std::fs::create_dir_all(data.join(d))?;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let lib = Arc::new(Library {
            roots,
            data,
            entries: RwLock::new(BTreeMap::new()),
            queue: tx,
        });
        tokio::spawn(proxy_worker(lib.clone(), rx));
        Ok(lib)
    }

    pub fn proxy_path(&self, key: &str) -> PathBuf {
        self.data.join("proxies").join(format!("{key}.mp4"))
    }

    pub fn thumb_path(&self, key: &str) -> PathBuf {
        self.data.join("thumbs").join(format!("{key}.jpg"))
    }

    pub fn source_path(&self, c: &Clip) -> PathBuf {
        self.roots[c.root].join(&c.rel)
    }

    pub fn list(&self) -> Vec<Entry> {
        let mut v: Vec<Entry> = self.entries.read().unwrap().values().cloned().collect();
        v.sort_by(|a, b| a.clip.rel.cmp(&b.clip.rel));
        v
    }

    pub fn get(&self, key: &str) -> Option<Entry> {
        self.entries.read().unwrap().get(key).cloned()
    }

    fn set_proxy(&self, key: &str, p: Proxy) {
        if let Some(e) = self.entries.write().unwrap().get_mut(key) {
            e.proxy = p;
        }
    }

    /// Walk the roots, probe what is new (probes are cached by key), and queue the proxies that are missing.
    pub async fn scan(self: &Arc<Self>) -> Result<usize> {
        let lib = self.clone();
        let found = tokio::task::spawn_blocking(move || lib.scan_blocking()).await??;
        for (key, needs_proxy) in &found {
            if *needs_proxy {
                self.set_proxy(key, Proxy::Queued);
                let _ = self.queue.send(key.clone());
            }
        }
        Ok(found.len())
    }

    fn scan_blocking(&self) -> Result<Vec<(String, bool)>> {
        let mut files = Vec::new();
        for (i, root) in self.roots.iter().enumerate() {
            walk(root, root, i, &mut files)?;
        }
        let mut out = Vec::new();
        for (root, rel, path) in files {
            let key = match media::key(&path) {
                Ok(k) => k,
                Err(e) => {
                    tracing::warn!("{}: {e:#}", path.display());
                    continue;
                }
            };
            if self.entries.read().unwrap().contains_key(&key) {
                continue;
            }
            let cache = self.data.join("probe").join(format!("{key}.json"));
            let clip = match std::fs::read(&cache)
                .ok()
                .and_then(|b| serde_json::from_slice::<Clip>(&b).ok())
            {
                Some(mut c) => {
                    (c.root, c.rel) = (root, rel.clone());
                    c
                }
                None => match media::probe(&path, root, &rel, key.clone()) {
                    Ok(c) => {
                        std::fs::write(&cache, serde_json::to_vec_pretty(&c)?)?;
                        c
                    }
                    Err(e) => {
                        tracing::warn!("{rel}: {e:#}");
                        continue;
                    }
                },
            };
            let ready = self.proxy_path(&key).exists() && self.thumb_path(&key).exists();
            let proxy = if !clip.colour.proxyable() {
                Proxy::NotYet {
                    reason: format!("{}: previews come with the renderer", clip.colour.label()),
                }
            } else if ready {
                Proxy::Ready
            } else {
                Proxy::Missing
            };
            let needs = matches!(proxy, Proxy::Missing);
            let entry = Entry {
                colour_label: clip.colour.label(),
                exportable: clip.colour.exportable(),
                clip,
                proxy,
            };
            tracing::info!("{} {} {}", key, entry.colour_label, entry.clip.rel);
            self.entries.write().unwrap().insert(key.clone(), entry);
            out.push((key, needs));
        }
        Ok(out)
    }
}

fn walk(root: &Path, dir: &Path, i: usize, out: &mut Vec<(usize, String, PathBuf)>) -> Result<()> {
    let mut items: Vec<_> = std::fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    items.sort_by_key(|e| e.file_name());
    for e in items {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        let ft = e.file_type()?;
        if ft.is_dir() {
            walk(root, &path, i, out)?;
        } else if ft.is_file() {
            let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            if EXTENSIONS.contains(&ext.as_str()) {
                let rel = path
                    .strip_prefix(root)?
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((i, rel, path));
            }
        }
    }
    Ok(())
}

/// Makes proxies and thumbnails one at a time: the GPU's encoder is the shared resource.
async fn proxy_worker(lib: Arc<Library>, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(key) = rx.recv().await {
        let Some(entry) = lib.get(&key) else { continue };
        lib.set_proxy(&key, Proxy::Making { progress: 0.0 });
        let started = std::time::Instant::now();
        match make_proxy(&lib, &entry.clip).await {
            Ok(()) => {
                tracing::info!(
                    "proxy {} in {:.1} s",
                    entry.clip.rel,
                    started.elapsed().as_secs_f64()
                );
                lib.set_proxy(&key, Proxy::Ready);
            }
            Err(e) => {
                tracing::warn!("proxy {}: {e:#}", entry.clip.rel);
                lib.set_proxy(
                    &key,
                    Proxy::Failed {
                        error: format!("{e:#}"),
                    },
                );
            }
        }
    }
}

async fn make_proxy(lib: &Library, c: &Clip) -> Result<()> {
    let src = lib.source_path(c);
    let out = lib.proxy_path(&c.key);
    let tmp = out.with_extension("mp4.part");
    let key = c.key.clone();
    run_ffmpeg(media::proxy_args(c, &src, &tmp), c.duration, |p| {
        lib.set_proxy(&key, Proxy::Making { progress: p })
    })
    .await?;
    tokio::fs::rename(&tmp, &out).await?;
    run_ffmpeg(
        media::thumb_args(c, &out, &lib.thumb_path(&c.key)),
        0.0,
        |_| {},
    )
    .await
}

/// Run `ffmpeg`, reporting progress (0..1) from its `-progress` output when `duration` is known.
pub async fn run_ffmpeg(
    args: Vec<String>,
    duration: f64,
    mut progress: impl FnMut(f64),
) -> Result<()> {
    let mut child = tokio::process::Command::new("ffmpeg")
        .args(&args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut s).await;
        s
    });
    let mut lines = BufReader::new(stdout).lines();
    while let Some(line) = lines.next_line().await? {
        if let Some(us) = line.strip_prefix("out_time_us=")
            && let (Ok(us), true) = (us.parse::<f64>(), duration > 0.0)
        {
            progress((us / 1e6 / duration).clamp(0.0, 1.0));
        }
    }
    let status = child.wait().await?;
    let err = err_task.await.unwrap_or_default();
    if !status.success() {
        let last: Vec<&str> = err.lines().rev().take(4).collect();
        bail!(
            "ffmpeg failed: {}",
            last.into_iter().rev().collect::<Vec<_>>().join(" | ")
        );
    }
    Ok(())
}
