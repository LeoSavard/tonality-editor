// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! Film stocks the api hands over (DESIGN.md §7, "Stocks"; docs/STOCKS.md), kept in `<cache>/stocks/` by id as
//! the files were imported, and in memory as the model the renderer takes once read. The api holds the originals
//! and gives them again whenever it starts, so losing the cache loses nothing.
//!
//! A colour stock needs one thing more than its file: its *profile* (`tonality_color::slide::SlideProfile`), the
//! slide's colour over the three layers' log H read through ISO 5-3's Status A, and where ISO 7589's
//! sensitometric daylight puts each layer on its curve. Tonalité carries neither standard and neither is
//! redistributable, so the operator points at their own copies with `TONALITY_STATUS_A` and
//! `TONALITY_ISO_DAYLIGHT` and they are read here, at run time, and nowhere else. What is kept — in memory, and in
//! the cache directory between runs — is the profile: a table of the slide's colours and three numbers, from
//! which no standard can be recovered. Without both files this install renders no colour stock, and an edit
//! naming one is refused like any other it can't render completely (`crate::needs`).
//!
//! A profile costs a quarter of a million dye solves — about four seconds in release — so it is built once per
//! stock file and written to the cache; the first render through a stock pays for it.

use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tonality_color::EditParams;
use tonality_color::slide::{Densitometer, Slide, SlideModel, SlideProfile};
use tonality_color::spectral::SAMPLES;
use tonality_color::stock::{StockFile, StockModel, valid_id};

/// The environment variables naming the operator's copies of the two standards.
const STATUS_A: &str = "TONALITY_STATUS_A";
const ISO_DAYLIGHT: &str = "TONALITY_ISO_DAYLIGHT";

/// Bumped when anything in the chain would change a profile's numbers, so a stale cache file is ignored rather
/// than rendering something this code would not have produced.
const GENERATION: u32 = 1;

/// A colour stock as kept: its model, and what names its profile in the cache.
pub struct Colour {
    id: String,
    name: String,
    slide: Slide,
    /// Of the file's bytes: a corrected reading of the same sheet is another profile.
    digest: u64,
    profile: OnceLock<Option<Arc<SlideProfile>>>,
}

#[derive(Clone)]
enum Kept {
    BlackAndWhite(Arc<StockModel>),
    Colour(Arc<Colour>),
}

fn loaded() -> &'static Mutex<HashMap<String, Kept>> {
    static LOADED: OnceLock<Mutex<HashMap<String, Kept>>> = OnceLock::new();
    LOADED.get_or_init(Default::default)
}

fn dir() -> &'static Mutex<Option<PathBuf>> {
    static DIR: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    DIR.get_or_init(Default::default)
}

pub fn set_cache_dir(cache: &Path) -> Result<()> {
    let d = cache.join("stocks");
    std::fs::create_dir_all(&d).with_context(|| d.display().to_string())?;
    *dir().lock().unwrap() = Some(d);
    Ok(())
}

fn path(id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        bail!("not a stock id: {id:?}");
    }
    let d = dir()
        .lock()
        .unwrap()
        .clone()
        .context("no stock directory")?;
    Ok(d.join(format!("{id}.json")))
}

/// FNV-1a: names a cache file, nothing more.
fn digest(parts: &[&[u8]]) -> u64 {
    parts
        .iter()
        .flat_map(|p| p.iter())
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

fn kept_of(id: &str, bytes: &[u8]) -> Result<Kept> {
    let file = StockFile::parse(bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
    if file.id != id {
        bail!("the file is stock {:?}, not {id:?}", file.id);
    }
    if let Some(m) = file.model() {
        return Ok(Kept::BlackAndWhite(Arc::new(m)));
    }
    let slide = Slide::from_stock(&file).context("the file describes no film")?;
    Ok(Kept::Colour(Arc::new(Colour {
        id: file.id,
        name: file.name,
        slide,
        digest: digest(&[bytes]),
        profile: OnceLock::new(),
    })))
}

/// Keep `bytes` as stock `id`, after checking them.
pub fn put(id: &str, bytes: &[u8]) -> Result<()> {
    let p = path(id)?;
    let kept = kept_of(id, bytes)?;
    std::fs::write(&p, bytes)?;
    loaded().lock().unwrap().insert(id.to_string(), kept);
    Ok(())
}

pub fn remove(id: &str) -> Result<()> {
    loaded().lock().unwrap().remove(id);
    std::fs::remove_file(path(id)?)?;
    Ok(())
}

fn kept(id: &str) -> Result<Kept> {
    if let Some(k) = loaded().lock().unwrap().get(id) {
        return Ok(k.clone());
    }
    let p = path(id)?;
    let bytes = std::fs::read(&p).with_context(|| format!("stock {id} isn't on this worker"))?;
    let k = kept_of(id, &bytes)?;
    loaded().lock().unwrap().insert(id.to_string(), k.clone());
    Ok(k)
}

/// The black-and-white stock `id`.
pub fn get(id: &str) -> Result<Arc<StockModel>> {
    match kept(id)? {
        Kept::BlackAndWhite(m) => Ok(m),
        Kept::Colour(_) => bail!("{id} is a colour stock"),
    }
}

/// Whether this install renders through stock `id`: it has the file and, for a colour stock, the operator's
/// standards.
pub fn renders(id: &str) -> bool {
    match kept(id) {
        Ok(Kept::BlackAndWhite(_)) => true,
        Ok(Kept::Colour(_)) => standards().is_some(),
        Err(_) => false,
    }
}

/// The stock the edit's black and white names, when this install has it.
pub fn for_edit(edit: &EditParams) -> Option<Arc<StockModel>> {
    let film = &edit.monochrome.as_ref()?.film;
    if tonality_color::spectral::film_sensitivity(film).is_some() {
        return None;
    }
    get(film)
        .inspect_err(|e| tracing::warn!("rendering without the stock: {e:#}"))
        .ok()
}

/// The operator's two standards and what names them in the cache, read once. `None` when either is unset,
/// missing or unparsable — the ordinary case for an install that has no copies, not an error.
fn standards() -> Option<&'static (Densitometer, [f64; SAMPLES], u64)> {
    static STANDARDS: OnceLock<Option<(Densitometer, [f64; SAMPLES], u64)>> = OnceLock::new();
    STANDARDS
        .get_or_init(|| {
            let read = |var: &str| match std::env::var(var) {
                Ok(path) => std::fs::read_to_string(&path)
                    .map_err(|e| format!("{var}: {path}: {e}"))
                    .map(Some),
                Err(_) => Ok(None),
            };
            let (a, d) = match (read(STATUS_A), read(ISO_DAYLIGHT)) {
                (Ok(Some(a)), Ok(Some(d))) => (a, d),
                (Err(e), _) | (_, Err(e)) => {
                    tracing::warn!("colour stocks are off: {e}");
                    return None;
                }
                _ => {
                    tracing::info!(
                        "colour stocks are off: set {STATUS_A} and {ISO_DAYLIGHT} to render them"
                    );
                    return None;
                }
            };
            let meter = Densitometer::parse(&a)
                .inspect_err(|e| {
                    tracing::warn!("colour stocks are off: {STATUS_A} does not parse: {e}")
                })
                .ok()?;
            let daylight = tonality_color::slide::parse_spectrum(&d)
                .inspect_err(|e| {
                    tracing::warn!("colour stocks are off: {ISO_DAYLIGHT} does not parse: {e}")
                })
                .ok()?;
            tracing::info!("colour stocks are on: both standards read");
            Some((meter, daylight, digest(&[a.as_bytes(), d.as_bytes()])))
        })
        .as_ref()
}

impl Colour {
    /// This stock's profile: from memory, then the cache, then measured. `None` without the standards.
    fn profile(&self) -> Option<Arc<SlideProfile>> {
        self.profile
            .get_or_init(|| self.measure().map(Arc::new))
            .clone()
    }

    fn measure(&self) -> Option<SlideProfile> {
        let (meter, daylight, standards) = standards()?;
        let id = &self.id;
        let path = dir().lock().unwrap().as_ref().map(|d| {
            d.join(format!(
                "{id}-{:016x}-{standards:016x}-v{GENERATION}.profile",
                self.digest
            ))
        });
        if let Some(path) = &path {
            match std::fs::read(path) {
                Ok(bytes) => match SlideProfile::parse(&bytes) {
                    Some(p) => return Some(p),
                    None => tracing::warn!(
                        "stock {id}: {} is not a profile, measuring again",
                        path.display()
                    ),
                },
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!("stock {id}: {}: {e:#}", path.display())
                }
                Err(_) => {}
            }
        }
        let started = std::time::Instant::now();
        let profile = self.slide.profile(meter, daylight);
        tracing::info!("stock {id}: profile measured in {:?}", started.elapsed());
        if let Some(path) = &path
            && let Err(e) = std::fs::write(path, profile.to_bytes())
        {
            tracing::warn!(
                "stock {id}: could not cache its profile at {}: {e:#}",
                path.display()
            );
        }
        Some(profile)
    }
}

/// A colour stock ready to render: what the packer takes, and the profile whose response table the pass reads.
pub struct Ready {
    pub model: SlideModel,
    pub profile: Arc<SlideProfile>,
}

/// Colour stock `id` ready to render; `None` for a stock this install lacks, a black-and-white one, or an
/// install without the standards. The first call for a stock measures its profile: call it off the async
/// threads.
pub fn slide(id: &str) -> Option<Ready> {
    let Ok(Kept::Colour(c)) = kept(id) else {
        return None;
    };
    let profile = c.profile()?;
    Some(Ready {
        model: c.slide.model(&c.id, &c.name, &profile),
        profile,
    })
}

/// The colour stock the edit's film rendering names, ready to render.
pub fn slide_for_edit(edit: &EditParams) -> Option<Ready> {
    let film = edit.film.as_ref()?;
    (!film.stock.is_empty())
        .then(|| slide(&film.stock))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNTHETIC: &str = include_str!("../../color/testdata/synthetic-stock.json");

    /// A stock handed over is rendered from; one the worker never got is left out, not an error. (The cache
    /// directory is the process's, which other tests set too: this one goes through memory and `kept_of`.)
    #[test]
    fn a_stock_handed_over_is_found_by_the_edit_naming_it() {
        let edit = |film: &str| EditParams {
            monochrome: Some(tonality_color::params::Monochrome {
                film: film.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(for_edit(&edit("tonality-never-handed")).is_none());
        let m = kept_of("tonality-synthetic", SYNTHETIC.as_bytes()).unwrap();
        assert!(kept_of("other-id", SYNTHETIC.as_bytes()).is_err());
        loaded()
            .lock()
            .unwrap()
            .insert("tonality-synthetic".into(), m);
        assert_eq!(
            for_edit(&edit("tonality-synthetic")).unwrap().id,
            "tonality-synthetic"
        );
        assert!(
            for_edit(&edit("panchromatic")).is_none(),
            "a class is no stock"
        );
    }

    /// A colour stock's file is kept as one, and black and white never takes it for its own. (Rendering it takes
    /// the operator's standards, which the tests have none of: `tonality_color::slide` and the engine's tests go
    /// through stand-ins.)
    #[test]
    fn a_colour_stock_is_kept_as_colour() {
        const COLOUR: &str = include_str!("../../color/testdata/synthetic-colour-stock.json");
        let kept = kept_of("tonality-synthetic-colour", COLOUR.as_bytes()).unwrap();
        assert!(matches!(kept, Kept::Colour(_)));
        loaded()
            .lock()
            .unwrap()
            .insert("tonality-synthetic-colour".into(), kept);
        assert!(get("tonality-synthetic-colour").is_err());
        if standards().is_none() {
            assert!(!renders("tonality-synthetic-colour"));
            assert!(slide("tonality-synthetic-colour").is_none());
        }
    }
}
