// SPDX-License-Identifier: Apache-2.0
//! Film stocks the api hands over (DESIGN.md §7, "Stocks"; docs/STOCKS.md), kept in `<cache>/stocks/` by id as
//! the files were imported, and in memory as the model the renderer takes once read. The api holds the originals
//! and gives them again whenever it starts, so losing the cache loses nothing.

use anyhow::{Context, Result, bail};
use sidecar_color::EditParams;
use sidecar_color::stock::{StockFile, StockModel, valid_id};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

fn loaded() -> &'static Mutex<HashMap<String, Arc<StockModel>>> {
    static LOADED: OnceLock<Mutex<HashMap<String, Arc<StockModel>>>> = OnceLock::new();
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

fn model_of(id: &str, bytes: &[u8]) -> Result<Arc<StockModel>> {
    let file = StockFile::parse(bytes).map_err(|e| anyhow::anyhow!("{e}"))?;
    if file.id != id {
        bail!("the file is stock {:?}, not {id:?}", file.id);
    }
    // A colour stock is checked and kept; it renders from phase 5c on.
    let model = file
        .model()
        .with_context(|| format!("{id} is a colour stock, which this build doesn't render"))?;
    Ok(Arc::new(model))
}

/// Keep `bytes` as stock `id`, after checking them.
pub fn put(id: &str, bytes: &[u8]) -> Result<()> {
    let p = path(id)?;
    let model = StockFile::parse(bytes)
        .map_err(|e| anyhow::anyhow!("{e}"))
        .and_then(|f| {
            anyhow::ensure!(f.id == id, "the file is stock {:?}, not {id:?}", f.id);
            Ok(f.model().map(Arc::new))
        })?;
    std::fs::write(&p, bytes)?;
    let mut l = loaded().lock().unwrap();
    match model {
        Some(m) => l.insert(id.to_string(), m),
        None => l.remove(id),
    };
    Ok(())
}

pub fn remove(id: &str) -> Result<()> {
    loaded().lock().unwrap().remove(id);
    std::fs::remove_file(path(id)?)?;
    Ok(())
}

pub fn get(id: &str) -> Result<Arc<StockModel>> {
    if let Some(m) = loaded().lock().unwrap().get(id) {
        return Ok(m.clone());
    }
    let p = path(id)?;
    let bytes = std::fs::read(&p).with_context(|| format!("stock {id} isn't on this worker"))?;
    let m = model_of(id, &bytes)?;
    loaded().lock().unwrap().insert(id.to_string(), m.clone());
    Ok(m)
}

/// The stock the edit's black and white names, when this install has it. An edit naming one it lacks keeps the
/// name and renders without it — black and white as the generic class — as the editor says.
pub fn for_edit(edit: &EditParams) -> Option<Arc<StockModel>> {
    let film = &edit.monochrome.as_ref()?.film;
    if sidecar_color::spectral::film_sensitivity(film).is_some() {
        return None;
    }
    get(film)
        .inspect_err(|e| tracing::warn!("rendering without the stock: {e:#}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYNTHETIC: &str = include_str!("../../color/testdata/synthetic-stock.json");

    /// A stock handed over is rendered from; one the worker never got is left out, not an error. (The cache
    /// directory is the process's, which other tests set too: this one goes through memory and `model_of`.)
    #[test]
    fn a_stock_handed_over_is_found_by_the_edit_naming_it() {
        let edit = |film: &str| EditParams {
            monochrome: Some(sidecar_color::params::Monochrome {
                film: film.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(for_edit(&edit("sidecar-never-handed")).is_none());
        let m = model_of("sidecar-synthetic", SYNTHETIC.as_bytes()).unwrap();
        assert!(model_of("other-id", SYNTHETIC.as_bytes()).is_err());
        loaded()
            .lock()
            .unwrap()
            .insert("sidecar-synthetic".into(), m);
        assert_eq!(
            for_edit(&edit("sidecar-synthetic")).unwrap().id,
            "sidecar-synthetic"
        );
        assert!(
            for_edit(&edit("panchromatic")).is_none(),
            "a class is no stock"
        );
    }
}
