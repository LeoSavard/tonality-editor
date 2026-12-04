// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The photos to study: a library's RAW files in chosen years, listed, then copied to a scratch disk. The library
//! is only ever read. A copy is written under a temporary name and renamed when whole, and one already there with
//! the original's size and modification time is kept, so a copy interrupted part-way resumes where it stopped.

use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// RAW formats LibRaw (and so Tonalité) opens, by extension.
pub const RAW_EXTENSIONS: &[&str] = &[
    "nef", "nrw", "arw", "raf", "cr2", "cr3", "dng", "rw2", "orf", "pef", "srw",
];

#[derive(Clone, Debug)]
pub struct Entry {
    /// Path under the library's root.
    pub rel: PathBuf,
    pub size: u64,
    pub modified: u64,
}

pub fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Every RAW under `root/<year>` for the years given, sorted by path.
pub fn scan(root: &Path, years: std::ops::RangeInclusive<u32>) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    for year in years {
        let dir = root.join(year.to_string());
        if dir.is_dir() {
            walk(root, &dir, &mut out)?;
        }
    }
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Entry>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(root, &path, out)?;
        } else if kind.is_file() && is_raw(&path) {
            let meta = entry.metadata()?;
            out.push(Entry {
                rel: path.strip_prefix(root)?.to_path_buf(),
                size: meta.len(),
                modified: meta
                    .modified()?
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            });
        }
    }
    Ok(())
}

pub fn write_manifest(entries: &[Entry], path: &Path) -> Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    for e in entries {
        writeln!(f, "{}\t{}\t{}", e.rel.display(), e.size, e.modified)?;
    }
    Ok(())
}

pub fn read_manifest(path: &Path) -> Result<Vec<Entry>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut p = l.split('\t');
            let rel = PathBuf::from(p.next().context("no path")?);
            let size = p.next().context("no size")?.parse()?;
            let modified = p.next().context("no time")?.parse()?;
            Ok(Entry {
                rel,
                size,
                modified,
            })
        })
        .collect()
}

/// Copy every entry from `from` to `to`, keeping the tree. Returns (copied, kept, failed).
pub fn copy(entries: &[Entry], from: &Path, to: &Path) -> Result<(usize, usize, usize)> {
    let (mut copied, mut kept, mut failed) = (0, 0, 0);
    let (start, total) = (Instant::now(), entries.iter().map(|e| e.size).sum::<u64>());
    let mut done_bytes = 0u64;
    let mut last = Instant::now();
    for (i, e) in entries.iter().enumerate() {
        let src = from.join(&e.rel);
        let dst = to.join(&e.rel);
        done_bytes += e.size;
        let same = std::fs::metadata(&dst).ok().is_some_and(|m| {
            m.len() == e.size
                && m.modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    == Some(e.modified)
        });
        if same {
            kept += 1;
        } else {
            match copy_one(&src, &dst, e.modified) {
                Ok(()) => copied += 1,
                Err(err) => {
                    failed += 1;
                    eprintln!("copy failed: {}: {err:#}", e.rel.display());
                }
            }
        }
        if last.elapsed() > Duration::from_secs(30) || i + 1 == entries.len() {
            last = Instant::now();
            let s = start.elapsed().as_secs_f64().max(1e-3);
            println!(
                "copy: {}/{} files, {:.1}/{:.1} GB, {:.0} MB/s, {copied} copied, {kept} already there, {failed} failed",
                i + 1,
                entries.len(),
                done_bytes as f64 / 1e9,
                total as f64 / 1e9,
                done_bytes as f64 / 1e6 / s
            );
        }
    }
    Ok((copied, kept, failed))
}

fn copy_one(src: &Path, dst: &Path, modified: u64) -> Result<()> {
    let dir = dst.parent().context("no parent")?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.part",
        dst.file_name().unwrap().to_string_lossy()
    ));
    std::fs::copy(src, &tmp).with_context(|| format!("copying {}", src.display()))?;
    let f = std::fs::File::options().write(true).open(&tmp)?;
    f.set_modified(UNIX_EPOCH + Duration::from_secs(modified))?;
    drop(f);
    std::fs::rename(&tmp, dst)?;
    Ok(())
}
