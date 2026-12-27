// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Worker HTTP interface (internal network only; the api is its only client).
//!
//! `POST /v1/ingest { path }`                 hash, read metadata, cache it, pre-build proxies
//! `GET  /v1/assets/{key}/meta`               cached metadata
//! `GET  /v1/assets/{key}/proxy?long_edge=N`  RGBA16F proxy bytes; `X-Width`, `X-Height` headers
//! `POST /v1/panorama/merge { dir, out }`     a panorama's package merged into one DNG (`panorama`)

pub mod camera;
pub mod depth;
pub mod export;
pub mod lensfun;
#[cfg(feature = "luts")]
pub mod luts;
/// Without the `luts` module there is no LUT to load: an edit naming one keeps it and renders without it
/// (docs/MODULES.md).
#[cfg(not(feature = "luts"))]
pub mod luts {
    use tonality_color::{DisplaySpace, EditParams};

    pub enum Loaded {}

    impl Loaded {
        pub fn look(&self) -> tonality_engine::develop::Look<'_> {
            match *self {}
        }
    }

    pub fn for_edit(_: &EditParams, _: DisplaySpace) -> anyhow::Result<Option<Loaded>> {
        Ok(None)
    }
}
pub mod masks;
#[cfg(feature = "masks")]
pub mod ml;
#[cfg(feature = "masks")]
pub mod model_masks;
#[cfg(feature = "masks")]
pub mod models;
pub mod needs;
pub mod overlays;
pub mod panorama;
#[cfg(feature = "masks")]
pub mod people;
pub mod regions;
pub mod sample;
#[cfg(feature = "video-steady")]
pub mod steady;
#[cfg(feature = "film")]
pub mod stocks;
#[cfg(feature = "video-editor")]
pub mod timeline;
#[cfg(feature = "video-editor")]
pub mod title;
#[cfg(feature = "video")]
pub mod video;
/// Without the `film` module there is no stock to load: an edit naming one keeps it and renders without it
/// (docs/MODULES.md).
#[cfg(not(feature = "film"))]
pub mod stocks {
    pub fn for_edit(
        _: &tonality_color::EditParams,
    ) -> Option<std::sync::Arc<tonality_color::stock::StockModel>> {
        None
    }
    pub struct Ready {
        pub model: tonality_color::slide::SlideModel,
        pub profile: std::sync::Arc<tonality_color::slide::SlideProfile>,
    }
    pub fn slide_for_edit(_: &tonality_color::EditParams) -> Option<Ready> {
        None
    }
}

use anyhow::{Context, Result};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use tonality_color::params::PROCESS_VERSION;
use tonality_raw::{RawFile, RawInfo};

/// Proxy sizes built together from one decode: a quick first paint, and the phone-sized proxy.
pub const PREVIEW_EDGE: u32 = 768;
pub const DEFAULT_EDGE: u32 = 2560;
/// A folder's tile (`GET …/folders/{root}/thumb`): its proxy is built alone, without the preview size.
pub const TILE_EDGE: u32 = 256;

/// What the cached proxy and focus mask were *decoded* by. Bump this whenever a change alters the pixels
/// ingest produces from the same original — demosaic, hot pixels, highlight reconstruction, orientation,
/// the downsample — so the cache stops answering with output the current code would not have made.
///
/// `ProcessVersion` alone used to key these files, and it can't do this job: it versions the develop
/// parameters written into a sidecar, and raising it marks every sidecar as read-only to an older Tonalité.
/// The two move for unrelated reasons. 0.2.1 fixed a HEIC at EXIF orientation 3 being rotated 180° twice —
/// libheif had already applied the file's own `irot` — and left every proxy decoded before it in place and
/// upside down, because nothing in the file name had changed. Generation 2 is that fix; 3 orients the
/// mirrored EXIF orientations (2, 4, 5, 7), which every earlier generation left upright. 4 is the bounded
/// highlight fill (D14 in docs/research/pipeline-review-2026-10.md): measured channels kept, clipped ones
/// filled to agree with them, and no NaN from a damaged file. 5 decodes a camera's Adobe RGB JPEG, marked only in
/// its EXIF, in Adobe RGB's primaries and curve instead of as sRGB (the review's D11). 6 is the highlight fill
/// that keeps colour (DESIGN.md §7, "Clipped highlights keep their colour"): the estimate weighted toward the
/// brightest measured pixels, and a clipped pixel the estimate's surface plus light of the source's colour. 7 crops a
/// DNG to its `DefaultCrop` after the demosaic (a new frame size, so its metadata is read again too), and takes a
/// DNG's black level as the file states it: per CFA position, fractional, and per row and column. 8 applies the
/// local tone map a linear DNG carries (`ProfileGainTableMap`: Apple's ProRAW), which every earlier generation left
/// out, and a backlit ProRAW was far darker than the iPhone shows it; a proxy without it is named `-plain`. 9 makes
/// the proxy's final resample explicit arithmetic (`shaders/ingest/resample.wgsl`) in place of a hardware sampler,
/// whose fixed-point weights differed from one GPU to the next: the same proxy on every GPU, and the phone's
/// (DESIGN.md, "Explicit bilinear in the proxy's resample"); a photo's export reads the demosaic and is untouched.
pub const INGEST_GENERATION: u32 = 9;

/// What cached metadata was *read* by, apart from the pixels: bump when `Meta` gains something a re-read of
/// the same file would now fill in, so it is read again without rebuilding a single proxy. 1 adds the lens
/// correction the file carries and the lens's identity; 2 the Adobe RGB source space, read from EXIF; 3 a DNG's
/// colour composed with its `AnalogBalance` and `CameraCalibration`, which is where Apple's ProRAW keeps its white;
/// 4 the camera's exposure intent (Fujifilm's dynamic-range modes, `tonality_raw::intent`). 5 tells a RAW from a
/// developed image by its content, not its name: a NEF first seen as `IMG_3888.jpeg` was cached as a developed
/// image with no white balance, and every later name of the same bytes was developed green from it. 6 says whether
/// the file carries its own tone map (`RawInfo::camera_tone_map`), which the editor offers to turn off. 7 the crop
/// a linear DNG asks an editor to start with (`RawInfo::user_crop`: where a merged panorama's picture is whole).
/// 8 the gain a mosaic DNG of Tonalité's phone states (`linear_dng::stated_by_tonalite`; PEER P-74).
pub const META_REVISION: u32 = 8;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub asset_key: String,
    pub file_name: String,
    pub process_version: u32,
    /// `INGEST_GENERATION` when this was read. Metadata carries orientation-derived fields — the flip, the
    /// oriented size, the AF point — so a generation that changes orientation has to re-read it too; files
    /// cached before this field existed read as 0 and are re-read once.
    #[serde(default)]
    pub generation: u32,
    /// `META_REVISION` when this was read; 0 in metadata cached before it existed.
    #[serde(default)]
    pub revision: u32,
    /// When the lensfun database this was matched against arrived (`Lensfun::updated`); `None` if there was
    /// none. A newer database re-matches a photo whose file carries no correction.
    #[serde(default)]
    pub lensfun: Option<u64>,
    pub info: RawInfo,
}

#[derive(Deserialize)]
pub struct IngestRequest {
    pub path: PathBuf,
    /// Build the editor's proxy ahead, as a photo opened will want it (the default). Off for a photo only
    /// shown as a tile: a folder of them would fill the cache with proxies no one edits from.
    #[serde(default = "yes")]
    pub warm: bool,
}

fn yes() -> bool {
    true
}

pub struct Worker {
    cache: PathBuf,
    paths: Mutex<HashMap<String, PathBuf>>,
    /// Asset key of each path already hashed, with the size and mtime it had then. The api re-ingests on every
    /// `meta` request and after a worker restart; hashing the whole original each time was most of what an
    /// open cost after the first.
    hashed: Mutex<HashMap<PathBuf, (u64, std::time::SystemTime, String)>>,
    decode_slots: Semaphore,
    /// One decode at a time per asset — see `decode_guard`.
    decoding: Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
    /// GPU ingest and develop (Vulkan). `None` when no usable GPU: proxies then come from LibRaw on the CPU,
    /// and exports are refused.
    gpu: Option<Arc<export::Kit>>,
    /// One full-resolution render at a time.
    export_slot: Semaphore,
    /// Full-resolution linear buffers of recently opened photos (most recent first): what loupe tiles are cut from,
    /// and what a proxy of a new size is made from without decoding the file again (`Worker::proxy`,
    /// `Worker::preview_proxy`). At most `SESSION_LIMIT` of them and `SESSION_BYTES` together.
    sessions: Mutex<Vec<Session>>,
    /// Photos whose session is being opened in the background (`warm_session`).
    warming: Mutex<std::collections::HashSet<String>>,
    /// How often each photo was decoded whole since the worker started (`GET /v1/assets/{key}/sessions`).
    decodes: Mutex<HashMap<String, Decodes>>,
    lensfun: Arc<lensfun::Lensfun>,
    /// `tonality-ml` (module `masks`), where the program and its weights are installed; masks are unavailable
    /// without it.
    #[cfg(feature = "masks")]
    ml: Option<Arc<ml::Ml>>,
    /// Clips' proxies being made (module `video`).
    #[cfg(feature = "video")]
    proxies: video::Proxies,
    /// Clips' graded previews being made, by key and version (module `video`).
    #[cfg(feature = "video")]
    graded: video::Proxies,
    /// Panoramas' packages being merged (`panorama`).
    panoramas: Arc<panorama::Merges>,
}

/// What this worker provides beyond the core when it packs an edit (`tonality_color::params::Provided`).
pub const PROVIDED: tonality_color::params::Provided = tonality_color::params::Provided {
    model_masks: cfg!(feature = "masks"),
    stock: None,
    slide: None,
    headroom: 0.0,
    opaque: false,
};

/// The camera's own rendering is cached under its own marker, because what invalidates it is how the JPEG
/// is labelled rather than how a RAW decodes: it has no reason to be thrown away when `INGEST_GENERATION`
/// moves, and every reason to be when this does.
///
/// 2: the Adobe RGB profile a camera set to that space never wrote into the preview (`camera.rs`).
pub const CAMERA_GENERATION: u32 = 2;

/// The marker every cached proxy and focus mask carries in its name. Both numbers are in it because they
/// invalidate for different reasons: `ProcessVersion` decides whether a cached file still means what the
/// client will ask for, and `INGEST_GENERATION` whether this code would have decoded it that way.
fn cache_generation() -> String {
    format!("pv{PROCESS_VERSION}-g{INGEST_GENERATION}")
}

/// What a cached file's name adds for a photo decoded without the tone map its file carries.
fn plain(tone_map: bool) -> &'static str {
    if tone_map { "" } else { "-plain" }
}

/// Drop proxies and focus masks from an earlier generation. Nothing will ever ask for those file names
/// again, so they are unreadable rather than stale — without this, a bump would leave them on disk for good.
/// Cached metadata is left alone: it comes from EXIF, which no ingest change rewrites.
fn sweep_stale_cache(cache: &std::path::Path) {
    let generation = format!("-{}-", cache_generation());
    let camera = format!("-c{CAMERA_GENERATION}.");
    let (mut removed, mut bytes) = (0u64, 0u64);
    for (dir, marker) in [
        ("proxies", &generation),
        ("focus", &generation),
        ("masks", &generation),
        ("camera", &camera),
    ] {
        let Ok(entries) = std::fs::read_dir(cache.join(dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_str().is_some_and(|n| n.contains(marker.as_str())) {
                continue;
            }
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(entry.path()).is_ok() {
                removed += 1;
                bytes += size;
            }
        }
    }
    if removed > 0 {
        tracing::info!(
            "dropped {removed} cached files from an earlier ingest generation ({} MB); they rebuild on demand",
            bytes >> 20
        );
    }
}

fn internal(e: anyhow::Error) -> Response {
    // A photo LibRaw can't read is the file's doing, not the server's: a damaged one, or one cut short, was answered
    // 500 with LibRaw's own words ("LibRaw: Input/output error"; the stress test's broken photos). Short of memory
    // stays the server's.
    if let Some(raw) = e
        .chain()
        .find_map(|c| c.downcast_ref::<tonality_raw::RawError>())
        .filter(|r| !r.0.to_ascii_lowercase().contains("memory"))
    {
        tracing::warn!("{e:#}");
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            format!(
                "This photo can't be read: the file is damaged, cut short, or of a kind this server doesn't read \
                 (LibRaw: {}).",
                raw.0
            ),
        )
            .into_response();
    }
    tracing::error!("{e:#}");
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")).into_response()
}

impl Worker {
    pub fn new(cache: PathBuf) -> Result<Arc<Self>> {
        std::fs::create_dir_all(cache.join("meta"))?;
        std::fs::create_dir_all(cache.join("proxies"))?;
        std::fs::create_dir_all(cache.join("focus"))?;
        std::fs::create_dir_all(cache.join("outbox"))?;
        #[cfg(feature = "masks")]
        std::fs::create_dir_all(cache.join("masks"))?;
        #[cfg(feature = "luts")]
        luts::set_cache_dir(&cache)?;
        #[cfg(feature = "film")]
        stocks::set_cache_dir(&cache)?;
        sweep_stale_cache(&cache);
        let lensfun = Arc::new(lensfun::Lensfun::open(cache.join("lensfun")));
        let kit = tonality_engine::Gpu::new_headless().and_then(|gpu| {
            let ingest = tonality_engine::Ingest::new(&gpu)?;
            let develop = tonality_engine::DevelopPass::new(&gpu)?;
            let detail = tonality_engine::detail::Detail::new(&gpu)?;
            let lens = tonality_engine::lens::LensPass::new(&gpu)?;
            let warp = tonality_engine::warp::WarpPass::new(&gpu)?;
            let brush = tonality_engine::brush::Brush::new(&gpu)?;
            let retouch = tonality_engine::retouch::RetouchPass::new(&gpu)?;
            #[cfg(feature = "depth")]
            let depth = tonality_engine::depth::DepthPass::new(&gpu)?;
            #[cfg(feature = "video")]
            let video = tonality_engine::video::VideoPass::new(&gpu)?;
            // Module `video-formats`: which GPU encoder makes HEVC is found by a short film, once, before it's asked.
            #[cfg(feature = "video-formats")]
            std::thread::spawn(tonality_video::ffmpeg::hevc);
            Ok(export::Kit {
                gpu,
                ingest,
                develop,
                detail,
                lens,
                warp,
                brush,
                retouch,
                #[cfg(feature = "depth")]
                depth,
                #[cfg(feature = "video")]
                video,
                lensfun: lensfun.clone(),
            })
        });
        let gpu = match kit {
            Ok(k) => {
                let a = &k.gpu.adapter_info;
                if a.device_type == wgpu::DeviceType::Cpu {
                    tracing::warn!(
                        "GPU ingest on {} ({:?}), a software renderer: correct, but several times slower",
                        a.name,
                        a.backend
                    );
                } else {
                    tracing::info!("GPU ingest on {} ({:?})", a.name, a.backend);
                }
                Some(Arc::new(k))
            }
            Err(e) => {
                tracing::warn!("no GPU ingest, using LibRaw on the CPU: {e:#}");
                None
            }
        };
        #[cfg(feature = "masks")]
        let cache_for_ml = cache.join("ml");
        Ok(Arc::new(Self {
            cache,
            paths: Mutex::new(HashMap::new()),
            hashed: Mutex::new(HashMap::new()),
            decode_slots: Semaphore::new(2),
            decoding: Mutex::new(HashMap::new()),
            gpu,
            export_slot: Semaphore::new(1),
            sessions: Mutex::new(Vec::new()),
            warming: Default::default(),
            decodes: Default::default(),
            lensfun,
            #[cfg(feature = "masks")]
            // Warmed in the background when the models changed since the last start (`Ml::warm_in_background`).
            ml: ml::Ml::discover(&cache_for_ml).map(Arc::new).inspect(|ml| ml.warm_in_background()),
            #[cfg(feature = "video")]
            proxies: Default::default(),
            #[cfg(feature = "video")]
            graded: Default::default(),
            panoramas: Default::default(),
        }))
    }

    fn meta_path(&self, key: &str) -> PathBuf {
        self.cache.join("meta").join(format!("{key}.json"))
    }

    /// `tone_map`: with the tone map the file carries; false only for a file that carries one
    /// (`camera_tone_map`), whose proxy without it is a decode of its own.
    fn proxy_path(&self, key: &str, edge: u32, tone_map: bool) -> PathBuf {
        self.cache.join("proxies").join(format!(
            "{key}{}-{}-{edge}.f16",
            plain(tone_map),
            cache_generation()
        ))
    }

    /// Focus-peaking mask at `edge`: max-pooled from a full-resolution measure, so it caches (and expires)
    /// alongside the proxy it overlays, keyed the same way. See docs/history/ROADMAP.md, "Focus peaking...".
    fn focus_path(&self, key: &str, edge: u32, tone_map: bool) -> PathBuf {
        self.cache.join("focus").join(format!(
            "{key}{}-{}-{edge}.png",
            plain(tone_map),
            cache_generation()
        ))
    }

    /// A proxy (`png`: its focus mask) made from the photo's session for the preview of an editor without WebGPU,
    /// where the session's arithmetic isn't the decode's to the last bit (`preview_proxy`): kept apart from the
    /// decode's own, which the editor with WebGPU reads.
    fn session_proxy_path(&self, key: &str, edge: u32, tone_map: bool, png: bool) -> PathBuf {
        let (dir, ext) = if png {
            ("focus", "png")
        } else {
            ("proxies", "f16")
        };
        self.cache.join(dir).join(format!(
            "{key}{}-{}-{edge}-session.{ext}",
            plain(tone_map),
            cache_generation()
        ))
    }

    /// The proxy the preview of an editor without WebGPU develops at `edge`, and where its focus mask is. The cached
    /// one if there is one; else made from the photo's session if it is open (`derive_full`) — a mosaic's through
    /// `proxy`, the same pixels a decode gives, and another's (a linear DNG, a JPEG) kept apart
    /// (`session_proxy_path`), its half-float arithmetic a few parts in ten thousand from the decode's; else decoded.
    /// A session being opened (`warm_session`) is waited for: it is the photo's decode, done once.
    async fn preview_proxy(
        self: &Arc<Self>,
        key: &str,
        edge: u32,
        tone_map: bool,
    ) -> Result<((u32, u32, Bytes), PathBuf)> {
        let tone_map = self.camera_tone_map(key, tone_map).await;
        let (out, focus) = (
            self.session_proxy_path(key, edge, tone_map, false),
            self.session_proxy_path(key, edge, tone_map, true),
        );
        if self.cached_proxy(key, edge, tone_map).await.is_none() {
            if let Some(found) = read_proxy(&out).await {
                return Ok((found, focus));
            }
            if let (Some(held), Some(kit)) = (self.session(key, tone_map), self.gpu.clone())
                && matches!(
                    held.decode,
                    export::SourceDecode::LinearDng | export::SourceDecode::Decoded
                )
            {
                let o = out.clone();
                let started = std::time::Instant::now();
                tokio::task::spawn_blocking(move || -> Result<()> {
                    let (full, _) = derive_full(&kit, &held, edge)?.context("not derivable")?;
                    // The focus mask when peaking asks for it (`session_focus`).
                    write_proxies(&full, &[(edge, o, None)])
                })
                .await??;
                tracing::info!(
                    "preview proxy at {edge} from its session in {:.0} ms",
                    started.elapsed().as_secs_f64() * 1e3
                );
                let found = read_proxy(&out).await.context("proxy was not written")?;
                return Ok((found, focus));
            }
        }
        let found = self.proxy(key, edge, tone_map).await?;
        Ok((found, self.focus_path(key, edge, tone_map)))
    }

    /// The focus mask at `at` (`preview_proxy`'s), made from the proxy beside it if it is a session's, as a decode
    /// makes one: the focus measure of the picture at that size, max-pooled to it.
    async fn session_focus(&self, at: &std::path::Path) -> Option<Vec<u8>> {
        if let Ok(png) = tokio::fs::read(at).await {
            return Some(png);
        }
        let name = at.file_name()?.to_str()?;
        let (stem, edge) = name.strip_suffix("-session.png")?.rsplit_once('-')?;
        let edge: u32 = edge.parse().ok()?;
        let proxy = self
            .cache
            .join("proxies")
            .join(format!("{stem}-{edge}-session.f16"));
        let (w, h, bytes) = read_proxy(&proxy).await?;
        let at = at.to_path_buf();
        tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
            let img = tonality_engine::RgbaF32::from_f16_bytes(w, h, &bytes);
            write_focus_png(&at, &tonality_engine::focus_energy(&img).max_pooled(edge))?;
            Ok(std::fs::read(&at)?)
        })
        .await
        .ok()?
        .ok()
    }

    /// Whether a photo is decoded with its file's own tone map, asked `wanted`: always for a file that carries
    /// none, so it has one proxy, not two of the same pixels.
    async fn camera_tone_map(&self, key: &str, wanted: bool) -> bool {
        wanted
            || !self
                .cached_meta(key)
                .await
                .is_ok_and(|m| m.info.camera_tone_map)
    }

    pub async fn ingest(self: &Arc<Self>, path: PathBuf) -> Result<Meta> {
        let stamp = tokio::fs::metadata(&path)
            .await
            .ok()
            .and_then(|m| Some((m.len(), m.modified().ok()?)));
        let known = stamp.and_then(|s| {
            self.hashed
                .lock()
                .unwrap()
                .get(&path)
                .filter(|(len, at, _)| (*len, *at) == s)
                .map(|(_, _, key)| key.clone())
        });
        let key = match known {
            Some(key) => key,
            None => {
                let p = path.clone();
                let key =
                    tokio::task::spawn_blocking(move || tonality_xmp::sha1_file(&p)).await??;
                if let Some((len, at)) = stamp {
                    self.hashed
                        .lock()
                        .unwrap()
                        .insert(path.clone(), (len, at, key.clone()));
                }
                key
            }
        };
        self.paths.lock().unwrap().insert(key.clone(), path.clone());
        let meta_path = self.meta_path(&key);
        if let Ok(bytes) = tokio::fs::read(&meta_path).await
            && let Ok(mut meta) = serde_json::from_slice::<Meta>(&bytes)
            && meta.generation == INGEST_GENERATION
            && meta.revision == META_REVISION
        {
            // A lensfun database that arrived since, for a photo whose file carries no correction: match again.
            // No ExifTool run needed — the lens's identity is already here.
            let from_lensfun = meta
                .info
                .lens_profile
                .as_ref()
                .is_none_or(|p| p.id.starts_with("lensfun:"));
            let raw = meta.info.source_kind == tonality_raw::SourceKind::Raw;
            let relens = raw && from_lensfun && meta.lensfun != self.lensfun.updated();
            if relens {
                meta.info.lens_profile = None;
                meta.info.lens_profile = self.lensfun.profile_for(&meta.info);
                meta.lensfun = self.lensfun.updated();
            }
            // The same bytes under another name: the name is the path's, not whichever path read them first. An
            // import is read once from its staging copy (`<random>-IMG_1.jpg`) and then from where it was filed,
            // and the editor showed the staging name for as long as the cache held it.
            let name = file_name_of(&path);
            let renamed = meta.file_name != name;
            if renamed {
                meta.file_name = name;
            }
            if relens || renamed {
                let tmp = unique_tmp(&meta_path);
                tokio::fs::write(&tmp, serde_json::to_vec_pretty(&meta)?).await?;
                tokio::fs::rename(&tmp, &meta_path).await?;
            }
            return Ok(meta);
        }
        let _slot = self.decode_slots.acquire().await?;
        let (k, p, lf) = (key.clone(), path.clone(), self.lensfun.clone());
        let meta = tokio::task::spawn_blocking(move || -> Result<Meta> {
            let info = if tonality_raw::decoded::is_supported(&p) {
                // Non-RAW: EXIF alone, without decoding the pixels — see `decoded::info`.
                tonality_raw::decoded::info(&tonality_raw::decoded::exif(&p))
            } else if tonality_raw::linear_dng::is_supported(&p) {
                // A JPEG XL linear DNG LibRaw can't open: colour from its own tags, the rest from ExifTool.
                lf.described(
                    &p,
                    tonality_raw::linear_dng::info(&p, &tonality_raw::decoded::exif(&p))?,
                )
            } else {
                lf.described(&p, RawFile::metadata(&p)?)
            };
            Ok(Meta {
                asset_key: k,
                file_name: file_name_of(&p),
                process_version: PROCESS_VERSION,
                generation: INGEST_GENERATION,
                revision: META_REVISION,
                lensfun: lf.updated(),
                info,
            })
        })
        .await??;
        // Temp-then-rename: `GET …/meta` reads this file directly, and a concurrent ingest of the same photo
        // must not let it see half a JSON document.
        let tmp = unique_tmp(&meta_path);
        tokio::fs::write(&tmp, serde_json::to_vec_pretty(&meta)?).await?;
        tokio::fs::rename(&tmp, &meta_path).await?;
        Ok(meta)
    }

    /// Serialize decodes of one asset. Opening a photo fans out into four requests that all want the same
    /// decode: `/open`'s pre-build, the `meta` route's re-ingest pre-build, and the client's own proxy and
    /// focus fetches. Each used to decode the file itself, and `decode_slots` let two of them run at once —
    /// every photo in this server's logs was decoded exactly twice, ~5 s apiece for a 12 Mpx HEIC. Holding
    /// this first means the later callers re-check the cache and find what the first one wrote.
    ///
    /// Keyed on the asset, not on `key + edge`, because one decode writes every edge it was asked for: a
    /// caller waiting on a different edge of the same photo still wants that decode to happen only once.
    async fn decode_guard(&self, key: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut map = self.decoding.lock().unwrap();
            match map.get(key).and_then(std::sync::Weak::upgrade) {
                Some(l) => l,
                None => {
                    // Nobody is decoding this asset, so every remaining weak entry with no owner is a
                    // finished decode: drop them rather than grow one entry per photo ever opened.
                    map.retain(|_, l| l.strong_count() > 0);
                    let l = Arc::new(tokio::sync::Mutex::new(()));
                    map.insert(key.to_string(), Arc::downgrade(&l));
                    l
                }
            }
        };
        lock.lock_owned().await
    }

    /// The proxy at `edge`, if it and its focus mask are both cached. Both must exist: a proxy built before
    /// focus masks existed (or raced ahead of a concurrent focus request for the same edge) must not
    /// short-circuit past building the mask.
    async fn cached_proxy(
        &self,
        key: &str,
        edge: u32,
        tone_map: bool,
    ) -> Option<(u32, u32, Bytes)> {
        let found = read_proxy(&self.proxy_path(key, edge, tone_map)).await?;
        tokio::fs::try_exists(self.focus_path(key, edge, tone_map))
            .await
            .unwrap_or(false)
            .then_some(found)
    }

    /// Build (or reuse) the proxy at `edge`, building the preview size from the same decode. `tone_map`: with
    /// the tone map the file carries, if it carries one (`EditParams::camera_tone_map`).
    pub async fn proxy(
        self: &Arc<Self>,
        key: &str,
        edge: u32,
        tone_map: bool,
    ) -> Result<(u32, u32, Bytes)> {
        let tone_map = self.camera_tone_map(key, tone_map).await;
        if let Some(found) = self.cached_proxy(key, edge, tone_map).await {
            return Ok(found);
        }
        // Before the global slot, so waiting for this photo's turn never occupies one of the two decoders.
        let _decoding = self.decode_guard(key).await;
        if let Some(found) = self.cached_proxy(key, edge, tone_map).await {
            return Ok(found);
        }
        let _slot = self.decode_slots.acquire().await?;
        let path = self
            .paths
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .context("unknown asset; ingest it first")?;
        // Orientation and colour space for a developed file, as ingest already read them — rather than
        // running ExifTool again for every proxy.
        let info = self.cached_meta(key).await.ok().map(|m| m.info);
        // `edge` is the preview size when the client asks for the first paint: build it once, not twice. A
        // tile's is built alone: a folder of them shown is not a folder of photos opened.
        let mut wanted = vec![edge];
        if edge != PREVIEW_EDGE && edge > TILE_EDGE {
            wanted.push(PREVIEW_EDGE);
        }
        let edges: Vec<(u32, PathBuf, PathBuf)> = wanted
            .into_iter()
            .map(|e| {
                (
                    e,
                    self.proxy_path(key, e, tone_map),
                    self.focus_path(key, e, tone_map),
                )
            })
            .collect();
        let gpu = self.gpu.clone();
        // An open session of a mosaic makes the proxy without the file: the same pixels a decode would give.
        let held = gpu
            .as_ref()
            .and_then(|_| self.session(key, tone_map))
            .filter(|h| h.decode == export::SourceDecode::Mosaic);
        let from_file = tokio::task::spawn_blocking(move || -> Result<bool> {
            let started = std::time::Instant::now();
            let largest = edges.iter().map(|(e, _, _)| *e).max().unwrap_or(edge);
            let derived = match (&held, gpu.as_deref()) {
                (Some(held), Some(kit)) => derive_full(kit, held, largest)?.map(|(full, _)| full),
                _ => None,
            };
            let from_file = derived.is_none();
            let from = if from_file { "the file" } else { "its session" };
            let full = match derived {
                Some(full) => full,
                None => decode_full(&path, info.as_ref(), gpu.as_deref(), largest, tone_map)?,
            };
            let edges: Vec<_> = edges.into_iter().map(|(e, p, f)| (e, p, Some(f))).collect();
            write_proxies(&full, &edges)?;
            tracing::info!(
                "proxy for {} from {from} in {:.0} ms",
                path.display(),
                started.elapsed().as_secs_f64() * 1e3
            );
            Ok(from_file)
        })
        .await??;
        if from_file {
            self.count(key, |d| d.proxies += 1);
        }
        read_proxy(&self.proxy_path(key, edge, tone_map))
            .await
            .context("proxy was not written")
    }

    async fn cached_meta(&self, key: &str) -> Result<Meta> {
        let bytes = tokio::fs::read(self.meta_path(key))
            .await
            .context("no cached metadata; ingest it first")?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// The focus-peaking mask at `edge`: PNG bytes, built (and cached) alongside the proxy at the same edge.
    pub async fn focus(self: &Arc<Self>, key: &str, edge: u32, tone_map: bool) -> Result<Vec<u8>> {
        let tone_map = self.camera_tone_map(key, tone_map).await;
        let target = self.focus_path(key, edge, tone_map);
        if let Ok(bytes) = tokio::fs::read(&target).await {
            return Ok(bytes);
        }
        self.proxy(key, edge, tone_map).await?;
        tokio::fs::read(&target)
            .await
            .context("focus mask was not written")
    }
}

/// Full-resolution linear RGBA, orientation applied, from whichever decoder this file's format needs. `info`
/// is the photo's cached metadata, when there is some.
///
/// RAW goes through LibRaw and the GPU ingest pass (normalize, hot pixels, demosaic, highlight
/// reconstruction). A JPEG, HEIC or TIFF has had all of that done to it already by whatever wrote it, so it
/// is decoded straight to linear light in its own primaries — the same shape, joining the pipeline at the
/// same point. `largest` bounds every path's work, same as the RAW GPU path's own downsample: without it, a
/// 48-megapixel HEIC would pay full-resolution cost in `focus_energy` and the downsample loop for a proxy
/// that only ever needs at most 2,560 pixels on the long edge — measured at several seconds on this server's
/// CPU for a single 12-megapixel photo, against a sub-second HEIC decode itself.
fn decode_full(
    path: &std::path::Path,
    info: Option<&RawInfo>,
    gpu: Option<&export::Kit>,
    largest: u32,
    tone_map: bool,
) -> Result<tonality_engine::RgbaF32> {
    if tonality_raw::decoded::is_supported(path) {
        let (flip, space) = match info.and_then(|i| Some((i.orientation_flip, i.source_space?))) {
            Some(known) => known,
            None => {
                let exif = tonality_raw::decoded::exif(path);
                (exif.orientation_flip, exif.space)
            }
        };
        let d = tonality_raw::decoded::decode(path, flip, space)?;
        let full = tonality_engine::RgbaF32 {
            width: d.width,
            height: d.height,
            data: d.rgba,
        };
        return Ok(full.downsampled(largest).oriented(d.pending_flip));
    }
    if tonality_raw::linear_dng::is_supported(path) {
        let flip = match info {
            Some(i) => i.orientation_flip,
            None => {
                tonality_raw::linear_dng::info(path, &tonality_raw::decoded::exif(path))?
                    .orientation_flip
            }
        };
        let d = tonality_raw::linear_dng::decode_with(path, largest, tone_map)?;
        return Ok(tonality_engine::RgbaF32 {
            width: d.width,
            height: d.height,
            data: d.rgba,
        }
        .downsampled(largest)
        .oriented(flip));
    }
    let mut raw = RawFile::open(path)?;
    Ok(match (gpu, raw.mosaic()) {
        (Some(export::Kit { gpu: g, ingest, .. }), Ok(m)) => {
            let mul = raw.info().color.as_shot_mul;
            let input = tonality_engine::MosaicInput {
                width: m.width,
                height: m.height,
                data: &m.data,
                black: m.black,
                white: m.white,
                pattern: m.pattern,
                period: m.period,
                crop: m.crop,
            };
            ingest
                .proxy(g, &input, [mul[0] as f32, 1.0, mul[2] as f32], largest)?
                .oriented(m.flip)
        }
        _ => {
            let linear = raw.develop_linear(true)?;
            tonality_engine::RgbaF32 {
                width: linear.width,
                height: linear.height,
                data: linear.rgba(),
            }
            .downsampled(largest)
        }
    })
}

/// The cached proxy's size and pixels. The pixels are a view into the file's bytes past the 8-byte header,
/// not a copy of them — 35 MB at 2,560 px, on every request.
async fn read_proxy(path: &std::path::Path) -> Option<(u32, u32, Bytes)> {
    let bytes = Bytes::from(tokio::fs::read(path).await.ok()?);
    let w = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?);
    let h = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    Some((w, h, bytes.slice(8..)))
}

/// What `Meta::file_name` holds: the last component of the path the photo was read from.
fn file_name_of(path: &std::path::Path) -> String {
    path.file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A tmp path next to `target` that won't collide with a concurrent writer of the same target: `/open`'s
/// background pre-build and the client's own immediate request race on identical key+edge cache entries
/// often enough to hit this in practice, and a shared `.tmp` name meant the second writer's rename found the
/// first writer's tmp file already gone. The process id and a counter make every name distinct.
fn unique_tmp(target: &std::path::Path) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    target.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
}

/// Atomic write, mirroring the proxy cache's temp-then-rename pattern.
fn write_focus_png(path: &std::path::Path, mono: &tonality_engine::Mono) -> Result<()> {
    let mut out = Vec::new();
    {
        let mut info = png::Info::with_size(mono.width, mono.height);
        info.color_type = png::ColorType::Grayscale;
        info.bit_depth = png::BitDepth::Eight;
        png::Encoder::with_info(&mut out, info)?
            .write_header()?
            .write_image_data(&mono.to_r8_bytes())?;
    }
    let tmp = unique_tmp(path);
    std::fs::write(&tmp, &out)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub struct Session {
    key: String,
    /// Decoded with the tone map the file carries (`EditParams::camera_tone_map`).
    tone_map: bool,
    held: Held,
}

/// What a session holds of its photo: the full-resolution source on the GPU, the orientation it still has to have
/// applied, its noise, how it develops, and how it was decoded (which says how a proxy is made from it). A picture
/// larger than one of the GPU's textures is held averaged down, with where its own pixels are read from (`full`).
#[derive(Clone)]
struct Held {
    source: Arc<wgpu::Texture>,
    flip: i32,
    noise: tonality_engine::detail::Noise,
    rendering: export::Rendering,
    decode: export::SourceDecode,
    full: Option<Arc<regions::Full>>,
}

impl Held {
    /// The photo at `path` decoded for textures of at most `edge` pixels a side (`export::full_source_within`),
    /// and its noise measured.
    fn open(kit: &export::Kit, path: &std::path::Path, tone_map: bool, edge: u32) -> Result<Self> {
        let source = export::full_source_within(kit, path, tone_map, edge)?;
        let noise = match &source.full {
            Some(full) => full.noise(kit)?,
            None => kit.detail.noise(&kit.gpu, &source.texture)?,
        };
        Ok(Self {
            source: Arc::new(source.texture),
            flip: source.flip,
            noise,
            rendering: source.rendering,
            decode: source.decode,
            full: source.full,
        })
    }

    /// The GPU memory its source takes.
    fn bytes(&self) -> u64 {
        self.source.width() as u64 * self.source.height() as u64 * 8
    }

    /// As a render takes it.
    fn photo(&self) -> regions::Photo<'_> {
        regions::Photo {
            source: &self.source,
            full: self.full.as_ref(),
            flip: self.flip,
            noise: self.noise,
            rendering: &self.rendering,
        }
    }
}

/// How often a photo was decoded whole since the worker started: a session opened for it (`open_session`, its
/// full resolution on the GPU), and a proxy decoded from its file rather than made from a session (`Worker::proxy`).
/// What `GET /v1/assets/{key}/sessions` says, beside the sessions held, for a test or a person looking into the
/// server's memory to count by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decodes {
    pub sessions: u32,
    pub proxies: u32,
}

/// The photos whose decodes are counted: past this many, the counts start again (they are a diagnostic, not a record).
const DECODES_KEPT: usize = 1024;

const SESSION_LIMIT: usize = 2;
/// The most the sessions' sources may take of the GPU's memory together: two photos of 60 megapixels. The most
/// recently used is kept even alone above it.
const SESSION_BYTES: u64 = 1 << 30;

impl Worker {
    /// Count a decode of `key` (`Decodes`).
    fn count(&self, key: &str, add: impl FnOnce(&mut Decodes)) {
        let mut all = self.decodes.lock().unwrap();
        if all.len() >= DECODES_KEPT && !all.contains_key(key) {
            all.clear();
        }
        add(all.entry(key.to_string()).or_default());
    }

    /// What the worker holds of `key` and how often it decoded it (`GET /v1/assets/{key}/sessions`): each session
    /// held, with or without the file's tone map and its size on the GPU in MB; whether one is being opened in the
    /// background (`warm_session`); and the `Decodes` counted.
    fn sessions_of(&self, key: &str) -> serde_json::Value {
        let held: Vec<serde_json::Value> = self
            .sessions
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.key == key)
            .map(
                |s| serde_json::json!({ "toneMap": s.tone_map, "megabytes": s.held.bytes() >> 20 }),
            )
            .collect();
        let decodes = self
            .decodes
            .lock()
            .unwrap()
            .get(key)
            .copied()
            .unwrap_or_default();
        let opening = self.warming.lock().unwrap().contains(key);
        serde_json::json!({ "held": held, "opening": opening, "decodes": decodes })
    }

    /// The session of `key` decoded with or without its tone map, made the most recently used.
    fn session(&self, key: &str, tone_map: bool) -> Option<Held> {
        let mut sessions = self.sessions.lock().unwrap();
        let i = sessions
            .iter()
            .position(|s| s.key == key && s.tone_map == tone_map)?;
        let s = sessions.remove(i);
        let held = s.held.clone();
        sessions.insert(0, s);
        Some(held)
    }

    /// The session of `key`, decoded from `path` if there is none (on the calling thread: a blocking one), and kept
    /// as the most recently used, the least recently used given up beyond `SESSION_LIMIT` or `SESSION_BYTES`.
    fn open_session(
        &self,
        kit: &export::Kit,
        key: &str,
        path: &std::path::Path,
        tone_map: bool,
    ) -> Result<Held> {
        if let Some(held) = self.session(key, tone_map) {
            return Ok(held);
        }
        let started = std::time::Instant::now();
        let edge = kit.gpu.device.limits().max_texture_dimension_2d;
        let held = Held::open(kit, path, tone_map, edge)?;
        self.count(key, |d| d.sessions += 1);
        tracing::info!(
            "session for {}{}{} in {:.0} ms ({} MB on the GPU)",
            path.display(),
            if tone_map {
                ""
            } else {
                " without its tone map"
            },
            match &held.full {
                Some(full) => format!(
                    ", {} × {} read from its file by parts",
                    full.size[0], full.size[1]
                ),
                None => String::new(),
            },
            started.elapsed().as_secs_f64() * 1e3,
            held.bytes() >> 20
        );
        let mut sessions = self.sessions.lock().unwrap();
        // Two requests on a cold photo both decode it; keep one, or the pair fills every slot.
        sessions.retain(|s| s.key != key);
        sessions.insert(
            0,
            Session {
                key: key.to_string(),
                tone_map,
                held: held.clone(),
            },
        );
        sessions.truncate(SESSION_LIMIT);
        let mut total = 0;
        sessions.retain(|s| {
            total += s.held.bytes();
            total == s.held.bytes() || total <= SESSION_BYTES
        });
        Ok(held)
    }

    /// Open the photo's session in the background, if it has none and isn't being opened, so that the first zoom or
    /// crop of an editor without WebGPU finds it (`preview_proxy`). A proxy asked for before it is open is decoded as
    /// ever, not kept waiting for it.
    fn warm_session(self: &Arc<Self>, key: String, path: PathBuf, tone_map: bool) {
        let Some(kit) = self.gpu.clone() else {
            return;
        };
        if self.session(&key, tone_map).is_some()
            || !self.warming.lock().unwrap().insert(key.clone())
        {
            return;
        }
        let w = self.clone();
        tokio::spawn(async move {
            let _slot = w.decode_slots.acquire().await;
            let (w2, k) = (w.clone(), key.clone());
            let opened = tokio::task::spawn_blocking(move || {
                w2.open_session(&kit, &k, &path, tone_map).map(|_| ())
            })
            .await;
            w.warming.lock().unwrap().remove(&key);
            if let Ok(Err(e)) = opened {
                tracing::warn!("{e:#}");
            }
        });
    }
}

/// The picture `decode_full` would make at `largest`, made from a session instead of the file by the ingest's own
/// downsample on the GPU (`Ingest::downsample`). For a mosaic that is what a decode does to its demosaic: the same
/// passes, so the same pixels (`exact`). A linear DNG's decode bins its pixels by a whole factor and a JPEG's averages
/// them on the CPU: the session's picture is made the same size, by the downsample, the same light a little
/// differently resampled. `None` for a source decoded otherwise for its proxies (LibRaw's).
fn derive_full(
    kit: &export::Kit,
    held: &Held,
    largest: u32,
) -> Result<Option<(tonality_engine::RgbaF32, bool)>> {
    use export::SourceDecode;
    let source = (*held.source).clone();
    let (small, exact) = match held.decode {
        SourceDecode::Mosaic => (kit.ingest.downsample(&kit.gpu, source, largest), true),
        // `linear_dng::decode_with`'s size: each side divided by a whole factor, rounded up.
        SourceDecode::LinearDng => {
            let (w, h) = (source.width(), source.height());
            let factor = w.max(h).div_ceil(largest.max(1)).max(1);
            let size = [w.div_ceil(factor), h.div_ceil(factor)];
            (kit.ingest.downsample_to(&kit.gpu, source, size), false)
        }
        SourceDecode::Decoded => (kit.ingest.downsample(&kit.gpu, source, largest), false),
        SourceDecode::LibRaw => return Ok(None),
    };
    let img = tonality_engine::read_rgba16(&kit.gpu, &small)?;
    Ok(Some((img.oriented(held.flip), exact)))
}

/// Write the proxy and focus mask at each of `edges` (its edge, the proxy's path, the focus mask's: `None` to leave
/// it for later) from `full`, the photo at the largest of them: the proxy area-averaged from it, the focus mask
/// max-pooled from its focus measure.
fn write_proxies(
    full: &tonality_engine::RgbaF32,
    edges: &[(u32, PathBuf, Option<PathBuf>)],
) -> Result<()> {
    // Full-resolution, on the demosaiced image, before any develop setting applies (§ ingest, not § develop) — so
    // it caches like the proxy and never has to be recomputed when a slider moves.
    let focus = edges
        .iter()
        .any(|(_, _, f)| f.is_some())
        .then(|| tonality_engine::focus_energy(full));
    for (e, out, focus_out) in edges {
        let p = full.downsampled(*e);
        let mut bytes = Vec::with_capacity(8 + p.data.len() * 2);
        bytes.extend_from_slice(&p.width.to_le_bytes());
        bytes.extend_from_slice(&p.height.to_le_bytes());
        bytes.extend_from_slice(&p.to_f16_bytes());
        let tmp = unique_tmp(out);
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, out)?;

        if let (Some(focus), Some(focus_out)) = (&focus, focus_out) {
            write_focus_png(focus_out, &focus.max_pooled(*e))?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub key: String,
    pub path: PathBuf,
    pub edit: tonality_color::EditParams,
    #[serde(default)]
    pub color_space: tonality_color::DisplaySpace,
    /// Long edge of the returned JPEG. The cached proxy at this size is developed — not the original — so
    /// this costs a develop pass over a small image, not a decode.
    pub long_edge: Option<u32>,
    /// The overlays to paint in (`overlays::CLIP_HIGHS`, `CLIP_LOWS`, `PEAKING`), as the view would draw them.
    #[serde(default)]
    pub overlays: u32,
    /// Only this part of the developed picture (left, top, right, bottom, fractions of the output): what a zoomed-in
    /// editor shows, sharper than the whole picture at the screen's size. No histogram comes with it; the whole
    /// picture's is the one to show.
    #[serde(default)]
    pub region: Option<[f32; 4]>,
    /// The layer of `edit.masks` whose mask `overlays::SHOW_MASK` shows over the picture.
    #[serde(default)]
    pub mask: Option<usize>,
    /// A soft proof over the picture, as the browser's develop applies it after the look.
    #[serde(default)]
    pub proof: Option<ProofTable>,
    /// The photo was never edited, and `edit` is nobody's choice: it is drawn as the editor opens it where its
    /// file asks for a crop (`export::Rendering::starting`). A library's tile.
    #[serde(default)]
    pub unedited: bool,
}

/// A soft proof (module `proof`) as the api composes it for an editor without WebGPU (`proof::for_worker`): the table
/// over the display's encoded colour, `size` on a side, RGBA floats little-endian in base64, alpha the gamut warning;
/// and whether the warning is shown.
#[derive(Deserialize)]
pub struct ProofTable {
    pub size: u32,
    pub table: String,
    #[serde(default)]
    pub warn: bool,
}

impl ProofTable {
    /// The proof over `developed`, as the browser's develop applies it after the look (`lut::proof_uniform`).
    fn apply(
        &self,
        kit: &export::Kit,
        developed: &wgpu::Texture,
        display: tonality_color::DisplaySpace,
    ) -> Result<wgpu::Texture> {
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD.decode(&self.table)?;
        let table: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let n = self.size as usize;
        anyhow::ensure!(n >= 2 && table.len() == n * n * n * 4, "not a proof table");
        let header = tonality_color::lut::CubeHeader {
            size: self.size,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
        };
        let uniform = tonality_color::lut::proof_uniform(display, &header, self.warn);
        Ok(kit.develop.apply_look(
            &kit.gpu,
            developed,
            &tonality_engine::develop::Look {
                uniform: &uniform,
                size: self.size,
                table: &table,
            },
        ))
    }
}

/// A mask texture (one of `Rendering::mask_textures`, `r8unorm` or RGBA16F) read back, its value in the first channel.
fn read_mask_texture(
    gpu: &tonality_engine::Gpu,
    tex: &wgpu::Texture,
) -> Result<tonality_engine::RgbaF32> {
    if tex.format() == wgpu::TextureFormat::R8Unorm {
        let values = tonality_engine::brush::read_mask(gpu, tex)?;
        return Ok(tonality_engine::RgbaF32 {
            width: tex.width(),
            height: tex.height(),
            data: values.into_iter().flat_map(|v| [v; 4]).collect(),
        });
    }
    tonality_engine::read_rgba16(gpu, tex)
}

/// The develop pass the browser would have run, run here over the cached proxy (`width` × `height`, RGBA16F
/// `bytes`) with the same parameters and shaders: the developed picture before the geometry, as the browser's
/// `develop.output` holds it, and the layers' mask textures it was developed with.
#[allow(clippy::too_many_arguments)]
fn develop_proxy(
    kit: &export::Kit,
    rendering: &export::Rendering,
    edit: &tonality_color::EditParams,
    color_space: tonality_color::DisplaySpace,
    (width, height, bytes): (u32, u32, &[u8]),
    masks: &[Option<tonality_engine::RgbaF32>],
    depth: Option<&depth::DepthMap>,
    proof: Option<&ProofTable>,
) -> Result<(wgpu::Texture, Vec<Option<wgpu::Texture>>)> {
    let source = tonality_engine::upload_rgba16(
        &kit.gpu,
        &tonality_engine::RgbaF32::from_f16_bytes(width, height, bytes),
    );
    // The proxy is oriented already, as the spots are.
    let source = export::retouch(kit, rendering, edit, &source, 0).unwrap_or(source);
    let source = rendering.correct(kit, edit, source);
    let depth = depth::in_frame(kit, rendering, edit, depth, &source, 0);
    let source = depth::effects(kit, edit, depth.as_ref(), source, [width, height], [0, 0]);
    let packed = rendering.pack(edit, color_space);
    // The proxy is oriented already, as the masks are.
    let mask_textures = rendering.mask_textures(kit, edit, masks, 0, [width, height]);
    let look = luts::for_edit(edit, color_space)?;
    let slide = stocks::slide_for_edit(edit);
    let developed = kit.develop.render(
        &kit.gpu,
        &source,
        &packed.uniform,
        &packed.lut,
        &export::masks_for(
            &packed,
            &mask_textures,
            [0.0; 4],
            look.as_ref(),
            slide.as_ref(),
        ),
    )?;
    // The soft proof last, as the browser's develop applies it after the look.
    let developed = match proof {
        Some(p) => p.apply(kit, &developed, color_space)?,
        None => developed,
    };
    Ok((developed, mask_textures))
}

/// The develop pass the browser would have run, run here instead, over the same cached proxy and with the
/// same parameters and shaders — so a browser without WebGPU sees the same picture, just later. See
/// docs/history/ROADMAP.md, "Browsers without WebGPU".
fn preview_jpeg(
    kit: &export::Kit,
    rendering: &export::Rendering,
    req: &PreviewRequest,
    proxy: (u32, u32, Bytes),
    masks: &[Option<tonality_engine::RgbaF32>],
    depth: Option<&depth::DepthMap>,
    focus: Option<tonality_engine::RgbaF32>,
) -> Result<(Vec<u8>, Vec<u32>)> {
    let (width, height, bytes) = proxy;
    let (developed, mask_textures) = develop_proxy(
        kit,
        rendering,
        &req.edit,
        req.color_space,
        (width, height, &bytes),
        masks,
        depth,
        req.proof.as_ref(),
    )?;
    let developed = rendering
        .warp(kit, &req.edit, &developed, 0)
        .unwrap_or(developed);
    let mut img = tonality_engine::read_rgba16(&kit.gpu, &developed)?;
    // The mask shown, through the geometry as the picture went (`view.wgsl` samples it in the developed frame).
    let mut flags = req.overlays;
    let shown = req
        .mask
        .filter(|_| flags & overlays::SHOW_MASK != 0)
        .and_then(|i| {
            Some((
                mask_textures.get(i)?.as_ref()?,
                req.edit.masks.get(i)?.invert,
            ))
        });
    let shown = match shown {
        Some((tex, invert)) => {
            if invert {
                flags |= overlays::MASK_INVERTED;
            }
            let warped = rendering.warp(kit, &req.edit, tex, 0);
            let mask = read_mask_texture(&kit.gpu, warped.as_ref().unwrap_or(tex))?;
            Some(match req.region {
                Some(r) => overlays::region(&mask, r),
                None => mask,
            })
        }
        None => None,
    };
    // Where the picture is transparent, the board the browser draws behind it (`view.wgsl`), on this picture's pixels.
    let transparent = export::transparent(&req.edit);
    // The histogram before any overlay is painted in, as the browser counts the developed picture.
    let histogram = match req.region {
        Some(r) => {
            img = overlays::region(&img, r);
            Vec::new()
        }
        None => overlays::histogram(&img),
    };
    if transparent {
        overlays::board(&mut img);
    }
    // The focus mask goes where the picture went: through the lens correction and the geometry.
    let focus = focus.map(|mask| -> Result<tonality_engine::RgbaF32> {
        let tex = rendering.correct(
            kit,
            &req.edit,
            tonality_engine::upload_rgba16(&kit.gpu, &mask),
        );
        let tex = rendering.warp(kit, &req.edit, &tex, 0).unwrap_or(tex);
        let mask = tonality_engine::read_rgba16(&kit.gpu, &tex)?;
        Ok(match req.region {
            Some(r) => overlays::region(&mask, r),
            None => mask,
        })
    });
    let focus = focus.transpose()?;
    overlays::paint(&mut img, flags, focus.as_ref(), shown.as_ref());
    Ok((export::jpeg_bytes(&img, 88, req.color_space)?, histogram))
}

async fn preview(State(w): State<Arc<Worker>>, Json(mut req): Json<PreviewRequest>) -> Response {
    if let Some(refused) = needs::refuse(&req.edit) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; the fallback preview needs one.",
        )
            .into_response();
    };
    w.paths
        .lock()
        .unwrap()
        .insert(req.key.clone(), req.path.clone());
    let rendering = match w.cached_meta(&req.key).await {
        Ok(m) => export::Rendering::of(&m.info),
        Err(e) => return internal(e),
    };
    // A photo never edited is drawn as the editor opens it, where its file asks for a crop.
    if let Some(started) = rendering.starting(&req.edit, req.unedited) {
        req.edit = started;
    }
    let mut edge = req.long_edge.unwrap_or(1600).clamp(256, 4096);
    // A crop keeps part of the proxy: develop a larger one so what is kept still fills the screen. Rounded up
    // to a few sizes, since each new size is a decode of its own.
    if let Some(g) = req.edit.geometry.as_ref().filter(|g| !g.is_identity()) {
        let kept = (g.crop.right - g.crop.left)
            .max(g.crop.bottom - g.crop.top)
            .clamp(0.1, 1.0);
        let wanted = (edge as f64 / kept) as u32;
        edge = [edge, 2048, 2560, 3072, 4096]
            .into_iter()
            .find(|&e| e >= wanted)
            .unwrap_or(4096);
    }
    let tone_map = req.edit.camera_tone_map();
    let (proxy, focus_at) = match w.preview_proxy(&req.key, edge, tone_map).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    // Zooming in or cropping asks for a larger proxy next: the photo's session makes it without the file.
    w.warm_session(req.key.clone(), req.path.clone(), tone_map);
    let masks = w.mask_images(&req.key, &req.edit).await;
    let depth = w.depth_map(&req.key, &req.edit).await;
    // Focus peaking reads the focus mask made with this proxy.
    let focus = match req.overlays & overlays::PEAKING {
        0 => None,
        _ => w
            .session_focus(&focus_at)
            .await
            .and_then(|png| overlays::decode_grey(&png).ok()),
    };
    // On the subject alone, weighed by its mask (module `masks`), as the editor's Subject is with WebGPU.
    #[cfg(feature = "masks")]
    let focus = match focus {
        Some(f) if req.overlays & overlays::PEAK_SUBJECT != 0 => {
            match w.mask(&req.key, "subject").await {
                Ok(Some(png)) => match overlays::decode_grey(&png) {
                    Ok(subject) => Some(overlays::weigh_by_mask(&f, &subject)),
                    Err(_) => Some(f),
                },
                _ => Some(f),
            }
        }
        f => f,
    };
    match tokio::task::spawn_blocking(move || {
        preview_jpeg(&kit, &rendering, &req, proxy, &masks, depth.as_ref(), focus)
    })
    .await
    {
        Ok(Ok((jpeg, histogram))) => {
            use base64::Engine;
            let bytes: Vec<u8> = histogram.iter().flat_map(|v| v.to_le_bytes()).collect();
            (
                [
                    ("content-type", "image/jpeg".to_string()),
                    ("cache-control", "no-store".to_string()),
                    // `histogram.wgsl`'s 1,026 counts, little-endian u32s, base64.
                    (
                        "x-histogram",
                        base64::engine::general_purpose::STANDARD.encode(bytes),
                    ),
                ],
                jpeg,
            )
                .into_response()
        }
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleRequest {
    pub key: String,
    pub path: PathBuf,
    pub edit: tonality_color::EditParams,
    #[serde(default)]
    pub color_space: tonality_color::DisplaySpace,
    /// The long edge of the proxy read: the one the editor with WebGPU would have on this screen.
    pub long_edge: u32,
    /// Where, 0…1: of the proxy as decoded (`from: source`, before lens correction and geometry), or of the developed
    /// picture before the geometry (`developed`).
    pub at: [f64; 2],
    /// The square's reach either side of the pixel at `at`, in the proxy's pixels; for `from: blocks`, the long side
    /// the proxy is averaged down to.
    pub radius: u32,
    pub from: sample::From,
    /// A soft proof, for Measure's probe of the picture as shown.
    #[serde(default)]
    pub proof: Option<ProofTable>,
}

/// `POST /v1/sample`: the mean colour of a small square of the photo, as an eyedropper or the Measure probe of the
/// editor with WebGPU reads it (`sample.rs`).
async fn sample_handler(State(w): State<Arc<Worker>>, Json(req): Json<SampleRequest>) -> Response {
    if let Some(refused) = needs::refuse(&req.edit) {
        return refused;
    }
    w.paths
        .lock()
        .unwrap()
        .insert(req.key.clone(), req.path.clone());
    let edge = req.long_edge.clamp(256, 4096);
    let radius = req.radius.min(64);
    // `Blocks` takes `radius` as the long side to average down to.
    let (width, height, bytes) = match w.proxy(&req.key, edge, req.edit.camera_tone_map()).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    if req.from == sample::From::Blocks {
        let pixels = sample::blocks(width, height, req.radius.clamp(1, 1024), |x, y| {
            sample::f16_pixel(&bytes, width, x, y)
        });
        return Json(serde_json::json!({ "blocks": pixels })).into_response();
    }
    if req.from == sample::From::Source {
        let found = sample::patch(width, height, req.at, radius, true, |x, y| {
            sample::f16_pixel(&bytes, width, x, y)
        });
        return Json(found).into_response();
    }
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; the developed picture needs one.",
        )
            .into_response();
    };
    let rendering = match w.cached_meta(&req.key).await {
        Ok(m) => export::Rendering::of(&m.info),
        Err(e) => return internal(e),
    };
    let masks = w.mask_images(&req.key, &req.edit).await;
    let depth = w.depth_map(&req.key, &req.edit).await;
    let read = tokio::task::spawn_blocking(move || -> Result<sample::Sample> {
        let (developed, _) = develop_proxy(
            &kit,
            &rendering,
            &req.edit,
            req.color_space,
            (width, height, &bytes),
            &masks,
            depth.as_ref(),
            req.proof.as_ref(),
        )?;
        let img = tonality_engine::read_rgba16(&kit.gpu, &developed)?;
        // A point outside the picture reads nothing, as the browser's probe; the clipping is counted all the same.
        let mut found = if req.at.iter().all(|v| (0.0..=1.0).contains(v)) {
            sample::patch(img.width, img.height, req.at, radius, false, |x, y| {
                let i = (y as usize * img.width as usize + x as usize) * 4;
                [
                    img.data[i],
                    img.data[i + 1],
                    img.data[i + 2],
                    img.data[i + 3],
                ]
            })
        } else {
            sample::Sample::default()
        };
        // Over the output, cropped and turned, as the histogram Measure reads counts it.
        let histogram = match rendering.warp(&kit, &req.edit, &developed, 0) {
            Some(out) => overlays::histogram(&tonality_engine::read_rgba16(&kit.gpu, &out)?),
            None => overlays::histogram(&img),
        };
        found.clipping = Some(sample::Clipping::of(&histogram));
        Ok(found)
    })
    .await;
    match read {
        Ok(Ok(found)) => Json(found).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotSourceRequest {
    pub key: String,
    pub path: PathBuf,
    /// The edit as it is: its spots are applied first, as the browser looks in the proxy it shows.
    pub edit: tonality_color::EditParams,
    /// The long edge of the proxy looked in: the one the editor with WebGPU would have on this screen.
    pub long_edge: u32,
    /// The new spot's centre (0…1, before lens correction) and radius (a share of the long edge).
    pub at: [f64; 2],
    pub radius: f64,
}

/// `POST /v1/spot-source`: where a heal or clone at a place takes its patch from, chosen as the browser chooses it
/// (`tonality_engine::retouch::choose_source`) in the same proxy, the edit's spots applied: `{ "from": [x, y] }`.
async fn spot_source_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<SpotSourceRequest>,
) -> Response {
    w.paths
        .lock()
        .unwrap()
        .insert(req.key.clone(), req.path.clone());
    let edge = req.long_edge.clamp(256, 4096);
    let (width, height, bytes) = match w.proxy(&req.key, edge, req.edit.camera_tone_map()).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    let rendering = match w.cached_meta(&req.key).await {
        Ok(m) => export::Rendering::of(&m.info),
        Err(e) => return internal(e),
    };
    let kit = w.gpu.clone();
    let chosen = tokio::task::spawn_blocking(move || -> Result<[f64; 2]> {
        use tonality_engine::retouch::{choose_source, source_luminance};
        let retouched = match kit.as_deref() {
            Some(kit) if !req.edit.spots.is_empty() => {
                let source = tonality_engine::upload_rgba16(
                    &kit.gpu,
                    &tonality_engine::RgbaF32::from_f16_bytes(width, height, &bytes),
                );
                export::retouch(kit, &rendering, &req.edit, &source, 0)
                    .map(|t| tonality_engine::read_rgba16(&kit.gpu, &t))
                    .transpose()?
            }
            _ => None,
        };
        let (lum, size) = match &retouched {
            Some(img) => source_luminance(width, height, 512, |x, y| {
                let i = (y as usize * img.width as usize + x as usize) * 4;
                [
                    img.data[i],
                    img.data[i + 1],
                    img.data[i + 2],
                    img.data[i + 3],
                ]
            }),
            None => source_luminance(width, height, 512, |x, y| {
                sample::f16_pixel(&bytes, width, x, y)
            }),
        };
        Ok(choose_source(&lum, size, req.at, req.radius))
    })
    .await;
    match chosen {
        Ok(Ok(from)) => Json(serde_json::json!({ "from": from })).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UprightRequest {
    pub key: String,
    pub path: PathBuf,
    /// The edit as it is: developed as the browser develops it, its geometry the one stood up.
    pub edit: tonality_color::EditParams,
    #[serde(default)]
    pub color_space: tonality_color::DisplaySpace,
    /// The long edge of the proxy developed: the one the editor with WebGPU would have on this screen.
    pub long_edge: u32,
    pub mode: tonality_color::upright::Mode,
    /// The lens's focal length in picture diagonals, when the photo says it: for Aspect.
    #[serde(default)]
    pub focal: Option<f64>,
    /// A soft proof, as the browser's develop applies it after the look (its picture is what the lines are found in).
    #[serde(default)]
    pub proof: Option<ProofTable>,
}

/// `POST /v1/upright`: Upright for an editor without WebGPU, as the editor with WebGPU runs it — the proxy it would
/// have on this screen developed with the edit (`develop_proxy`, the browser's `develop.output`), its luminance taken
/// as the browser takes it (`upright::luminance`) and the geometry stood up by the same code the browser's wasm runs
/// (`upright::stand_up`), the picture's size the proxy's: `{ "geometry": … }`, null when the photo hasn't the lines
/// the mode needs.
async fn upright_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<UprightRequest>,
) -> Response {
    if let Some(refused) = needs::refuse(&req.edit) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; the developed picture needs one.",
        )
            .into_response();
    };
    w.paths
        .lock()
        .unwrap()
        .insert(req.key.clone(), req.path.clone());
    let edge = req.long_edge.clamp(256, 4096);
    let (width, height, bytes) = match w.proxy(&req.key, edge, req.edit.camera_tone_map()).await {
        Ok(p) => p,
        Err(e) => return internal(e),
    };
    let rendering = match w.cached_meta(&req.key).await {
        Ok(m) => export::Rendering::of(&m.info),
        Err(e) => return internal(e),
    };
    let masks = w.mask_images(&req.key, &req.edit).await;
    let depth = w.depth_map(&req.key, &req.edit).await;
    let solved = tokio::task::spawn_blocking(
        move || -> Result<Option<tonality_color::geometry::Geometry>> {
            let img = upright_picture(
                &kit,
                &rendering,
                &req,
                (width, height, &bytes),
                &masks,
                depth.as_ref(),
            )?;
            Ok(upright_of(&req, &img))
        },
    )
    .await;
    match solved {
        Ok(Ok(geometry)) => Json(serde_json::json!({ "geometry": geometry })).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

/// The picture Upright finds lines in: the proxy developed with the edit, before the geometry, as the browser's
/// `develop.output` holds it.
fn upright_picture(
    kit: &export::Kit,
    rendering: &export::Rendering,
    req: &UprightRequest,
    proxy: (u32, u32, &[u8]),
    masks: &[Option<tonality_engine::RgbaF32>],
    depth: Option<&depth::DepthMap>,
) -> Result<tonality_engine::RgbaF32> {
    let (developed, _) = develop_proxy(
        kit,
        rendering,
        &req.edit,
        req.color_space,
        proxy,
        masks,
        depth,
        req.proof.as_ref(),
    )?;
    tonality_engine::read_rgba16(&kit.gpu, &developed)
}

/// Upright over the developed picture `img`, as the browser runs it over its own (`DevelopPass.luminance`,
/// `ColorPacker.upright`): the edit's geometry, or none, stood up; the picture's size is the proxy's, as the
/// browser's `pictureSize` is.
fn upright_of(
    req: &UprightRequest,
    img: &tonality_engine::RgbaF32,
) -> Option<tonality_color::geometry::Geometry> {
    use tonality_color::upright;
    let (lum, lum_size) = upright::luminance(
        img.width as usize,
        img.height as usize,
        upright::LUMINANCE_EDGE,
        |x, y| {
            let i = (y * img.width as usize + x) * 4;
            [img.data[i], img.data[i + 1], img.data[i + 2]]
        },
    );
    upright::stand_up(
        &req.edit.geometry.clone().unwrap_or_default(),
        [img.width, img.height],
        &lum,
        lum_size,
        req.mode,
        req.focal,
    )
}

/// `GET /v1/assets/{key}/sessions`: what the worker holds of a photo and how often it decoded it (`sessions_of`).
async fn sessions_handler(State(w): State<Arc<Worker>>, Path(key): Path<String>) -> Response {
    Json(w.sessions_of(&key)).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoupeRequest {
    pub key: String,
    pub path: PathBuf,
    /// Centre in the oriented image, 0–1 — in the output, cropped and turned, when the edit has geometry.
    pub center: [f32; 2],
    pub size: [u32; 2],
    pub edit: tonality_color::EditParams,
    #[serde(default)]
    pub color_space: tonality_color::DisplaySpace,
}

fn loupe_png(
    w: &Worker,
    kit: &export::Kit,
    req: &LoupeRequest,
    masks: &[Option<tonality_engine::RgbaF32>],
    depth: Option<&depth::DepthMap>,
) -> Result<Vec<u8>> {
    let held = w.open_session(kit, &req.key, &req.path, req.edit.camera_tone_map())?;
    let img = loupe_tile(kit, &held, req, masks, depth)?;
    let transparent = export::transparent(&req.edit);
    let mut bytes = Vec::with_capacity(img.data.len());
    for p in img.data.as_chunks::<4>().0 {
        bytes.extend([0, 1, 2].map(|c| (export::srgb_encode(p[c]) * 255.0 + 0.5) as u8));
        if transparent {
            bytes.push((p[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        }
    }
    let mut out = Vec::new();
    {
        let mut info = png::Info::with_size(img.width, img.height);
        info.color_type = match transparent {
            true => png::ColorType::Rgba,
            false => png::ColorType::Rgb,
        };
        info.bit_depth = png::BitDepth::Eight;
        if req.color_space != tonality_color::DisplaySpace::Srgb {
            info.icc_profile = Some(std::borrow::Cow::Borrowed(export::icc_for(req.color_space)));
        }
        png::Encoder::with_info(&mut out, info)?
            .write_header()?
            .write_image_data(&bytes)?;
    }
    Ok(out)
}

/// The loupe's tile of a photo held in a session: `req.size` of the output's own pixels about `req.center`,
/// developed as export develops them (`regions`). The output's own pixels are the file's, also for a picture
/// larger than a texture, whose session holds it averaged down.
fn loupe_tile(
    kit: &export::Kit,
    held: &Held,
    req: &LoupeRequest,
    masks: &[Option<tonality_engine::RgbaF32>],
    depth: Option<&depth::DepthMap>,
) -> Result<tonality_engine::RgbaF32> {
    let regions =
        regions::Regions::new(kit, held.photo(), &req.edit, masks, depth, req.color_space)?;
    // A tile `size` big about `center` (0…1) in the output — cropped and turned, when the edit has geometry, as
    // the editor shows it — kept inside it.
    let frame = regions.output_size();
    let (tw, th) = (
        req.size[0].clamp(64, 1024).min(frame[0]),
        req.size[1].clamp(64, 1024).min(frame[1]),
    );
    let x = ((req.center[0].clamp(0.0, 1.0) * frame[0] as f32) as i64 - tw as i64 / 2)
        .clamp(0, (frame[0] - tw) as i64) as u32;
    let y = ((req.center[1].clamp(0.0, 1.0) * frame[1] as f32) as i64 - th as i64 / 2)
        .clamp(0, (frame[1] - th) as i64) as u32;
    regions.output(x, y, tw, th)
}

async fn loupe(State(w): State<Arc<Worker>>, Json(req): Json<LoupeRequest>) -> Response {
    if let Some(refused) = needs::refuse(&req.edit) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; the loupe needs one.",
        )
            .into_response();
    };
    let w2 = w.clone();
    let masks = w.mask_images(&req.key, &req.edit).await;
    let depth = w.depth_map(&req.key, &req.edit).await;
    match tokio::task::spawn_blocking(move || loupe_png(&w2, &kit, &req, &masks, depth.as_ref()))
        .await
    {
        Ok(Ok(png)) => (
            [("content-type", "image/png"), ("cache-control", "no-store")],
            png,
        )
            .into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

pub(crate) fn outbox_dir(w: &Worker, job: &str) -> Option<PathBuf> {
    (job.len() == 32 && job.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| w.cache.join("outbox").join(job))
}

/// `POST /v1/render` — streams NDJSON `Progress` lines; the last is `done` or `failed`.
async fn render(State(w): State<Arc<Worker>>, Json(req): Json<export::RenderRequest>) -> Response {
    if let Some(refused) = needs::refuse(&req.edit) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "This worker has no GPU; exports need one.",
        )
            .into_response();
    };
    if outbox_dir(&w, &req.job_id).is_none() || req.file_name.contains('/') {
        return StatusCode::BAD_REQUEST.into_response();
    }
    // The render is blocking code; an unbounded tokio sender is safe to call from it, so progress goes
    // straight onto the response with no thread in between.
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<export::Progress>();
    let w2 = w.clone();
    tokio::spawn(async move {
        let _slot = w2.export_slot.acquire().await;
        let outbox = w2.cache.join("outbox");
        let tx2 = tx.clone();
        w2.paths
            .lock()
            .unwrap()
            .insert(req.key.clone(), req.path.clone());
        let masks = w2.mask_images(&req.key, &req.edit).await;
        let depth = w2.depth_map(&req.key, &req.edit).await;
        let result = tokio::task::spawn_blocking(move || {
            export::render(&kit, &req, &masks, depth.as_ref(), &outbox, &tx2)
        })
        .await;
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => export::Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => export::Progress::Failed {
                message: format!("render crashed: {e}"),
            },
        };
        if let export::Progress::Failed { message } = &last {
            tracing::error!("export failed: {message}");
        }
        let _ = tx.send(last);
    });
    use futures_util::StreamExt;
    let lines = tokio_stream::wrappers::UnboundedReceiverStream::new(rx)
        .map(|p| Ok::<_, std::convert::Infallible>(serde_json::to_string(&p).unwrap() + "\n"));
    (
        [("content-type", "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
        .into_response()
}

/// How long a rendered file stays fetchable after its job finishes: an export the browser is going to download
/// has to outlive the job, and a device that locks mid-download gets to come back to it.
const OUTBOX_TTL: Duration = Duration::from_secs(24 * 3600);

/// Delete outbox entries older than `OUTBOX_TTL`, hourly. Without this, keeping a copy for the device to
/// download would grow the cache by one full-resolution file per export, forever.
fn sweep_outbox(cache: PathBuf) {
    tokio::spawn(async move {
        let outbox = cache.join("outbox");
        loop {
            let mut swept = 0usize;
            if let Ok(mut entries) = tokio::fs::read_dir(&outbox).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let old = match entry.metadata().await.and_then(|m| m.modified()) {
                        Ok(t) => t.elapsed().map(|age| age > OUTBOX_TTL).unwrap_or(false),
                        Err(_) => false,
                    };
                    if old && tokio::fs::remove_dir_all(entry.path()).await.is_ok() {
                        swept += 1;
                    }
                }
            }
            if swept > 0 {
                tracing::info!(
                    "swept {swept} finished export{} from the outbox",
                    if swept == 1 { "" } else { "s" }
                );
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

async fn outbox_file(
    State(w): State<Arc<Worker>>,
    Path((job, file)): Path<(String, String)>,
) -> Response {
    let Some(dir) = outbox_dir(&w, &job) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if file.contains('/') || file.starts_with('.') {
        return StatusCode::NOT_FOUND.into_response();
    }
    match tokio::fs::File::open(dir.join(&file)).await {
        Ok(f) => (
            [("content-type", "application/octet-stream")],
            axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(f)),
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn outbox_delete(State(w): State<Arc<Worker>>, Path(job): Path<String>) -> Response {
    let Some(dir) = outbox_dir(&w, &job) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let _ = tokio::fs::remove_dir_all(dir).await;
    StatusCode::NO_CONTENT.into_response()
}

pub fn router(worker: Arc<Worker>) -> Router {
    sweep_outbox(worker.cache.clone());
    let routes = Router::new()
        .route("/v1/health", get(|| async { "ok" }))
        .route("/v1/capabilities", get(capabilities))
        .route("/v1/render", post(render))
        .route("/v1/loupe", post(loupe))
        .route("/v1/preview", post(preview))
        .route("/v1/sample", post(sample_handler))
        .route("/v1/spot-source", post(spot_source_handler))
        .route("/v1/upright", post(upright_handler))
        .route("/v1/outbox/{job}/{file}", get(outbox_file))
        .route("/v1/outbox/{job}", axum::routing::delete(outbox_delete))
        .route("/v1/ingest", post(ingest))
        .route("/v1/assets/{key}/meta", get(meta))
        .route("/v1/assets/{key}/proxy", get(proxy_handler))
        .route("/v1/assets/{key}/focus", get(focus_handler))
        .route("/v1/assets/{key}/camera", get(camera_handler))
        .route("/v1/assets/{key}/sessions", get(sessions_handler))
        .route("/v1/lensfun", get(lensfun_status))
        .route("/v1/lensfun/done", post(lensfun_done))
        .route("/v1/lensfun/{name}", axum::routing::put(lensfun_put))
        .route("/v1/panorama/merge", post(panorama::start_handler))
        .route("/v1/panorama/ways", post(panorama::ways_handler))
        .route(
            "/v1/panorama/merge/{id}",
            get(panorama::status_handler).delete(panorama::cancel_handler),
        );
    #[cfg(feature = "masks")]
    let routes = routes
        .route("/v1/models", get(models_status))
        .route("/v1/activity", get(activity_handler))
        .route("/v1/assets/{key}/masks", get(masks_handler))
        .route("/v1/assets/{key}/masks/refine", post(refine_handler))
        .route("/v1/assets/{key}/masks/{name}", get(mask_handler));
    #[cfg(feature = "film")]
    let routes = routes
        .route(
            "/v1/stocks/{id}",
            axum::routing::put(stock_put).delete(stock_delete),
        )
        .route("/v1/stocks/{id}/slide", get(stock_slide))
        .route("/v1/stocks/{id}/profile", get(stock_profile));
    #[cfg(feature = "luts")]
    let routes = routes.route(
        "/v1/luts/{id}",
        axum::routing::put(lut_put)
            .delete(lut_delete)
            .layer(axum::extract::DefaultBodyLimit::max(64 << 20)),
    );
    #[cfg(feature = "video")]
    let routes = routes
        .route("/v1/video/poster", post(video::poster_handler))
        .route("/v1/video/proxy", post(video::proxy_handler))
        .route("/v1/video/proxy/{key}", get(video::proxy_file))
        .route("/v1/video/graded", post(video::graded_handler))
        .route("/v1/video/graded/{key}/{version}", get(video::graded_file))
        .route("/v1/video/render", post(video::render_handler))
        .route("/v1/video/still", post(video::still_handler))
        .route("/v1/video/develop", post(video::develop_handler))
        .route("/v1/video/outbox/{job}/{file}", get(video::outbox_file));
    #[cfg(feature = "video-editor")]
    let routes = routes
        .route("/v1/video/timeline", post(timeline::export_handler))
        .route("/v1/video/picture", post(timeline::picture_handler));
    #[cfg(feature = "video-steady")]
    let routes = routes.route("/v1/video/steady", post(steady::handler));
    routes.with_state(worker)
}

#[cfg(feature = "luts")]
async fn lut_put(Path(id): Path<String>, body: String) -> Response {
    match tokio::task::spawn_blocking(move || luts::put(&id, &body)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
        Err(e) => internal(e.into()),
    }
}

#[cfg(feature = "film")]
async fn stock_put(Path(id): Path<String>, body: Bytes) -> Response {
    match tokio::task::spawn_blocking(move || stocks::put(&id, &body)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
        Err(e) => internal(e.into()),
    }
}

/// A colour stock as the packer takes it (`tonality_color::slide::SlideModel`): 404 for a stock this install
/// can't render — not here, black and white, or no standards. The first request for a stock measures its
/// profile, which takes seconds.
#[cfg(feature = "film")]
async fn stock_slide(Path(id): Path<String>) -> Response {
    match tokio::task::spawn_blocking(move || stocks::slide(&id)).await {
        Ok(Some(s)) => Json(s.model).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => internal(e.into()),
    }
}

/// A colour stock's profile as bytes (`SlideProfile::to_bytes`): the response table the browser's pass reads.
#[cfg(feature = "film")]
async fn stock_profile(Path(id): Path<String>) -> Response {
    match tokio::task::spawn_blocking(move || stocks::slide(&id).map(|s| s.profile.to_bytes()))
        .await
    {
        Ok(Some(bytes)) => (
            [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
            bytes,
        )
            .into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => internal(e.into()),
    }
}

#[cfg(feature = "film")]
async fn stock_delete(Path(id): Path<String>) -> Response {
    match stocks::remove(&id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(feature = "luts")]
async fn lut_delete(Path(id): Path<String>) -> Response {
    match luts::remove(&id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// What this worker can do beyond decoding: the loupe and full-resolution renders need a GPU.
/// `gpu`: whether the GPU ingest and server-side develop run at all. `adapter`: which device they run on, and
/// `software` when that is a CPU rasterizer (Mesa's lavapipe, about seven times slower here than a GPU), so a
/// slow machine can be told apart from a broken one (docs/PORTABILITY.md).
async fn capabilities(State(w): State<Arc<Worker>>) -> Response {
    let adapter = w.gpu.as_ref().map(|k| {
        let a = &k.gpu.adapter_info;
        serde_json::json!({
            "name": a.name,
            "backend": format!("{:?}", a.backend),
            "software": a.device_type == wgpu::DeviceType::Cpu,
        })
    });
    // `models`: the model masks can be made here (module `masks`: `tonality-ml`, its weights, and a GPU).
    #[cfg(feature = "masks")]
    let models = w.gpu.is_some() && w.ml.is_some();
    #[cfg(not(feature = "masks"))]
    let models = false;
    #[allow(unused_mut)]
    let mut caps =
        serde_json::json!({ "gpu": w.gpu.is_some(), "adapter": adapter, "models": models });
    // `panoramaMerge`: a panorama's package can be merged here (`panorama::merge_package` built, and a GPU).
    caps["panoramaMerge"] = serde_json::json!(panorama::BUILT && w.gpu.is_some());
    // `panoramaWays`: the ways it can be merged (`tonality_merge::ways::Way`): the phone's picture, the same larger,
    // this server's own; `/v1/panorama/ways` says what each would make of one package and whether its memory is free.
    if panorama::BUILT && w.gpu.is_some() {
        caps["panoramaWays"] = serde_json::json!(panorama::way_names());
    }
    // `maskNames`: the masks the models can make, in the editor's order, offered as buttons before any is made
    // (a photo's own set, once made, leaves out what isn't in it).
    #[cfg(feature = "masks")]
    if models {
        caps["maskNames"] = serde_json::json!(model_masks::NAMES);
    }
    // `video`: ffmpeg is here, with the AV1 encoder a render needs (module `video`).
    #[cfg(feature = "video")]
    {
        caps["video"] = video::capabilities();
    }
    Json(caps).into_response()
}

/// Each model Tonalité can run and where this server stands with it (`models::status`; module `masks`).
#[cfg(feature = "masks")]
async fn models_status(State(w): State<Arc<Worker>>) -> Response {
    let image = w.ml.as_ref().map(|m| m.models_dir().to_path_buf());
    let user = models::user_dir(&w.cache);
    Json(models::status(
        image.as_deref(),
        &user,
        &models::add_ons_dir(),
    ))
    .into_response()
}

/// What the models are running now (`ml::Stage::json`), or `null`: the photo's processing note names it.
#[cfg(feature = "masks")]
async fn activity_handler(State(w): State<Arc<Worker>>) -> Response {
    Json(w.ml.as_ref().and_then(|m| m.stage()).map(|s| s.json())).into_response()
}

/// `?refine=1`: the subject's edge refined in the same go, where the person chose both steps at once.
#[cfg(feature = "masks")]
#[derive(serde::Deserialize)]
struct MasksQuery {
    #[serde(default)]
    refine: u8,
}

#[cfg(feature = "masks")]
async fn masks_handler(
    State(w): State<Arc<Worker>>,
    Path(key): Path<String>,
    Query(q): Query<MasksQuery>,
) -> Response {
    match w.masks_with(&key, q.refine == 1).await {
        Ok(set) => Json(set).into_response(),
        Err(e) => internal(e),
    }
}

/// "Refine edges": the subject mask's edge refined by ViTMatte; the mask set as it then is.
#[cfg(feature = "masks")]
async fn refine_handler(State(w): State<Arc<Worker>>, Path(key): Path<String>) -> Response {
    match w.refine_subject(&key).await {
        Ok(set) => Json(set).into_response(),
        Err(e) => internal(e),
    }
}

#[cfg(feature = "masks")]
async fn mask_handler(
    State(w): State<Arc<Worker>>,
    Path((key, name)): Path<(String, String)>,
) -> Response {
    match w.mask(&key, &name).await {
        Ok(Some(png)) => ([("content-type", "image/png")], png).into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "no such mask here").into_response(),
        Err(e) => internal(e),
    }
}

async fn lensfun_status(State(w): State<Arc<Worker>>) -> Response {
    Json(w.lensfun.status()).into_response()
}

async fn lensfun_put(
    State(w): State<Arc<Worker>>,
    Path(name): Path<String>,
    body: String,
) -> Response {
    let lf = w.lensfun.clone();
    match tokio::task::spawn_blocking(move || lf.put(&name, &body)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => (StatusCode::BAD_REQUEST, format!("{e:#}")).into_response(),
        Err(e) => internal(e.into()),
    }
}

async fn lensfun_done(State(w): State<Arc<Worker>>) -> Response {
    let lf = w.lensfun.clone();
    match tokio::task::spawn_blocking(move || lf.finish()).await {
        Ok(Ok(())) => Json(w.lensfun.status()).into_response(),
        Ok(Err(e)) => internal(e),
        Err(e) => internal(e.into()),
    }
}

async fn ingest(State(w): State<Arc<Worker>>, Json(req): Json<IngestRequest>) -> Response {
    match w.ingest(req.path).await {
        Ok(meta) => {
            let (w2, key) = (w.clone(), meta.asset_key.clone());
            if req.warm {
                tokio::spawn(async move {
                    if let Err(e) = w2.proxy(&key, DEFAULT_EDGE, true).await {
                        tracing::warn!("pre-building proxy for {key}: {e:#}");
                    }
                });
            }
            Json(meta).into_response()
        }
        Err(e) => internal(e),
    }
}

async fn meta(State(w): State<Arc<Worker>>, Path(key): Path<String>) -> Response {
    match tokio::fs::read(w.meta_path(&key)).await {
        Ok(bytes) => ([("content-type", "application/json")], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct ProxyQuery {
    long_edge: Option<u32>,
    /// `false` for the photo without the tone map its file carries (`EditParams::camera_tone_map`).
    camera_tone_map: Option<bool>,
}

async fn proxy_handler(
    State(w): State<Arc<Worker>>,
    Path(key): Path<String>,
    Query(q): Query<ProxyQuery>,
    headers: HeaderMap,
) -> Response {
    let edge = q.long_edge.unwrap_or(DEFAULT_EDGE).clamp(256, 8192);
    let tone_map = q.camera_tone_map.unwrap_or(true);
    let tag = validator("proxy", &key, edge, tone_map, &cache_generation());
    if holds(&headers, &tag) {
        return not_modified(&tag);
    }
    match w.proxy(&key, edge, tone_map).await {
        Ok((width, height, bytes)) => {
            let mut h = HeaderMap::new();
            h.insert("etag", HeaderValue::from_str(&tag).unwrap());
            h.insert(
                "content-type",
                HeaderValue::from_static("application/x-tonality-rgba16f"),
            );
            h.insert("x-width", width.into());
            h.insert("x-height", height.into());
            h.insert("x-process-version", PROCESS_VERSION.into());
            (h, bytes).into_response()
        }
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
struct FocusQuery {
    edge: Option<u32>,
    camera_tone_map: Option<bool>,
}

async fn camera_handler(
    State(w): State<Arc<Worker>>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    let tag = validator("camera", &key, 0, true, &format!("c{CAMERA_GENERATION}"));
    if holds(&headers, &tag) {
        return not_modified(&tag);
    }
    match w.camera_jpeg(&key).await {
        Ok(Some(jpeg)) => (
            [("content-type", "image/jpeg"), ("etag", tag.as_str())],
            jpeg,
        )
            .into_response(),
        Ok(None) => (StatusCode::NOT_FOUND, "this photo has no camera rendering").into_response(),
        Err(e) => internal(e),
    }
}

async fn focus_handler(
    State(w): State<Arc<Worker>>,
    Path(key): Path<String>,
    Query(q): Query<FocusQuery>,
    headers: HeaderMap,
) -> Response {
    let edge = q.edge.unwrap_or(DEFAULT_EDGE).clamp(256, 8192);
    let tone_map = q.camera_tone_map.unwrap_or(true);
    let tag = validator("focus", &key, edge, tone_map, &cache_generation());
    if holds(&headers, &tag) {
        return not_modified(&tag);
    }
    match w.focus(&key, edge, tone_map).await {
        Ok(bytes) => (
            [("content-type", "image/png"), ("etag", tag.as_str())],
            bytes,
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

/// What a proxy, a focus mask or a camera's JPEG is, as a validator (an `ETag`): the photo's content hash, what was asked
/// of it, and the generation of the code that made it (`cache_generation`, `CAMERA_GENERATION`), which is also what its
/// cached file's name holds. A client keeps its copy and asks again each time it shows the photo (the API's
/// `Cache-Control: no-cache`): the same validator is answered 304 at once, nothing built or sent, and a generation moved
/// is the new picture at the next look rather than a day later, as a copy held for a day by its address alone was.
fn validator(kind: &str, key: &str, edge: u32, tone_map: bool, generation: &str) -> String {
    format!("\"{key}-{kind}-{edge}{}-{generation}\"", plain(tone_map))
}

/// The client's `If-None-Match` names `tag` (or `*`).
fn holds(headers: &HeaderMap, tag: &str) -> bool {
    headers
        .get_all("if-none-match")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().trim_start_matches("W/"))
        .any(|t| t == tag || t == "*")
}

fn not_modified(tag: &str) -> Response {
    (StatusCode::NOT_MODIFIED, [("etag", tag)]).into_response()
}

/// The pipeline's contract with the phone: `contract/server/pipeline.json`, written from the constants.
#[cfg(test)]
mod contract;

#[cfg(test)]
mod tests {
    use super::*;

    /// A proxy's validator names what made it, so a generation moved is another validator; `If-None-Match` is read as
    /// a client sends it (several, weak, or `*`).
    #[test]
    fn a_proxys_validator_moves_with_the_generation() {
        let now = validator("proxy", "abc", 2560, true, &cache_generation());
        let before = validator("proxy", "abc", 2560, true, "pv0-g0");
        assert_ne!(now, before);
        assert_ne!(
            now,
            validator("proxy", "abc", 768, true, &cache_generation())
        );
        assert_ne!(
            now,
            validator("proxy", "abc", 2560, false, &cache_generation())
        );
        assert_ne!(
            now,
            validator("focus", "abc", 2560, true, &cache_generation())
        );
        let asked = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert("if-none-match", HeaderValue::from_str(v).unwrap());
            h
        };
        assert!(holds(&asked(&now), &now));
        assert!(holds(&asked(&format!("\"x\", W/{now}")), &now));
        assert!(holds(&asked("*"), &now));
        assert!(!holds(&asked(&before), &now));
        assert!(!holds(&HeaderMap::new(), &now));
    }

    /// A photo LibRaw can't read (damaged, cut short) is refused with 422 and a sentence; short of memory, and anything
    /// else, is still the server's 500.
    #[tokio::test]
    async fn a_damaged_photo_is_refused_plainly() {
        let damaged = anyhow::Error::from(tonality_raw::RawError("Input/output error".into()))
            .context("decoding cut-short.NEF");
        let r = internal(damaged);
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(
            String::from_utf8_lossy(&body)
                .starts_with("This photo can't be read: the file is damaged"),
            "{body:?}"
        );
        let memory = anyhow::Error::from(tonality_raw::RawError("Out of memory".into()));
        assert_eq!(internal(memory).status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// A LUT in an edit outlives a build without the `luts` module: saved and loaded back, it is still there,
    /// and that build renders without it rather than failing.
    #[test]
    fn a_lut_is_kept_and_skipped_without_the_module() {
        let tmp = tempfile::tempdir().unwrap();
        let roots = [tmp.path().canonicalize().unwrap()];
        let original = tmp.path().join("DSC_1.NEF");
        std::fs::write(&original, b"raw bytes").unwrap();
        let edit = tonality_color::EditParams {
            lut: Some(tonality_color::lut::LookLut {
                id: "0123456789abcdef".into(),
                name: "Warm".into(),
                amount: 60.0,
                space: tonality_color::lut::LutSpace::Rec709,
            }),
            ..Default::default()
        };
        tonality_xmp::update(&original, &roots, |d| d.set_edit(&edit, "x")).unwrap();
        let loaded = tonality_xmp::SidecarDoc::load(&original).unwrap().edit();
        assert_eq!(loaded.lut, edit.lut);
        #[cfg(not(feature = "luts"))]
        assert!(
            luts::for_edit(&loaded, tonality_color::DisplaySpace::Srgb)
                .unwrap()
                .is_none()
        );
        // With the module, a LUT this worker hasn't been given fails the render and names it.
        #[cfg(feature = "luts")]
        {
            luts::set_cache_dir(tmp.path()).unwrap();
            let err = luts::for_edit(&loaded, tonality_color::DisplaySpace::Srgb)
                .err()
                .unwrap();
            assert!(format!("{err:#}").contains("Warm"), "{err:#}");
        }
    }

    /// Develop a display-linear Display P3 test card as a developed file, in Display P3.
    /// One test at a time holds a GPU device. Creating and destroying several at once in one process
    /// crashes NVIDIA's Vulkan driver now and then (a segfault in about a third of parallel runs, none in
    /// serial ones); the worker itself only ever makes one.
    static GPU_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn develop_developed(
        edit: &tonality_color::EditParams,
        card: &tonality_engine::RgbaF32,
    ) -> Option<tonality_engine::RgbaF32> {
        let _turn = GPU_TURN.blocking_lock();
        let gpu = tonality_engine::Gpu::new_headless().ok()?;
        let pass = tonality_engine::DevelopPass::new(&gpu).unwrap();
        let rendering =
            export::Rendering::developed(tonality_raw::SourceSpace::DisplayP3.camera_color());
        let packed = rendering.pack(edit, tonality_color::DisplaySpace::DisplayP3);
        Some(pass.run(&gpu, card, &packed.uniform, &packed.lut).unwrap())
    }

    /// Greys from black to white, then saturated and muted colours, all inside the file's own gamut.
    fn test_card() -> tonality_engine::RgbaF32 {
        let mut data = Vec::new();
        for i in 0..64 {
            let v = i as f32 / 63.0;
            data.extend([v, v, v, 0.0]);
        }
        for p in [
            [1.0, 0.0, 0.0],
            [0.9, 0.1, 0.05],
            [0.2, 0.6, 0.9],
            [0.05, 0.05, 0.9],
            [0.5, 0.45, 0.4],
            [1.0, 1.0, 0.0],
            [0.02, 0.3, 0.02],
            [0.95, 0.6, 0.5],
        ] {
            data.extend([p[0], p[1], p[2], 0.0]);
        }
        tonality_engine::RgbaF32 {
            width: 72,
            height: 1,
            data,
        }
    }

    fn encode(v: f32) -> f32 {
        export::srgb_encode(v)
    }

    /// A HEIC or JPEG at default settings is shown as the file holds it: no second tone curve, no gamut
    /// compression. The RAW path rendered its white at 82 % and desaturated its reds.
    #[test]
    fn a_developed_file_is_shown_as_it_is_at_default_settings() {
        let card = test_card();
        let Some(out) = develop_developed(&tonality_color::EditParams::default(), &card) else {
            return eprintln!("skipping: no GPU");
        };
        for (i, (a, b)) in card.data.chunks(4).zip(out.data.chunks(4)).enumerate() {
            for c in 0..3 {
                let d = (encode(a[c]) - encode(b[c])).abs() * 255.0;
                assert!(
                    d < 0.6,
                    "pixel {i} channel {c}: {} → {} ({d:.2}/255)",
                    a[c],
                    b[c]
                );
            }
        }
    }

    /// Each tone control does what it says on a developed file, and none of them breaks monotonicity.
    #[test]
    fn developed_tone_controls_behave() {
        let card = test_card();
        let grey = |img: &tonality_engine::RgbaF32| -> Vec<f32> {
            img.data.chunks(4).take(64).map(|p| encode(p[1])).collect()
        };
        let run = |f: &dyn Fn(&mut tonality_color::EditParams)| {
            let mut e = tonality_color::EditParams::default();
            f(&mut e);
            develop_developed(&e, &card).map(|o| grey(&o))
        };
        let Some(base) = run(&|_| {}) else {
            return eprintln!("skipping: no GPU");
        };
        let monotone = |g: &[f32]| g.windows(2).all(|w| w[1] >= w[0] - 1e-3);

        let brighter = run(&|e| e.exposure.ev = 1.0).unwrap();
        assert!(
            monotone(&brighter) && brighter[32] > base[32] + 0.1,
            "exposure +1 brightens mid grey"
        );
        assert!(
            brighter[63] <= 1.0 && brighter[62] < brighter[63],
            "and rolls off rather than clipping flat"
        );

        let whites = run(&|e| e.tone.white_ev = 2.5).unwrap();
        assert!(
            monotone(&whites) && (whites[55] - 1.0).abs() < 2e-3,
            "Whites +100 takes the top fifth to white"
        );
        let dim = run(&|e| e.tone.white_ev = 6.5).unwrap();
        assert!(
            (dim[63] - 0.8).abs() < 2e-3,
            "Whites −100 dims white to 80 %"
        );

        let lifted = run(&|e| e.tone.black_ev = -11.0).unwrap();
        assert!(
            (lifted[0] - 0.1).abs() < 2e-3,
            "Blacks +100 lifts black to 10 %"
        );
        let crushed = run(&|e| e.tone.black_ev = -5.0).unwrap();
        for (b, c) in base.iter().zip(&crushed) {
            assert!(
                if *b <= 0.1 { *c < 1e-3 } else { *c > 0.0 },
                "Blacks −100 crushes the bottom tenth, and only it: {b} → {c}"
            );
        }

        let contrast = run(&|e| e.tone.contrast = 1.5).unwrap();
        assert!(
            monotone(&contrast) && contrast[10] < base[10] && contrast[55] > base[55],
            "Contrast + is an S around grey"
        );
        assert!(
            (contrast[0] - base[0]).abs() < 2e-3 && (contrast[63] - base[63]).abs() < 2e-3,
            "with its ends fixed"
        );
    }

    /// Module `video-steady`: a still film shaken by a crop that jumps about, measured by its picture, and rendered through
    /// the steadying: measured again, the render shakes a twentieth as much or less (0.4 pixels a frame against 47).
    #[cfg(feature = "video-steady")]
    #[tokio::test]
    async fn a_shaken_film_is_measured_and_rendered_steady() {
        use tonality_video::edit::ClipEdit;
        use tonality_video::media::{self, Colour};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("shaken.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=640x360:rate=30:duration=3")
            .args([
                "-vf",
                // One frame held (testsrc2's own picture moves), cut out where it jumps about, to the pixel.
                &format!(
                    "loop=loop=-1:size=1,format=yuv444p,crop=480:270:x='80+24*sin(n*2.1)':y='45+12*cos(n*1.7)',\
                     format=yuv420p10le,setparams={}",
                    Colour::Hlg.tags(false).unwrap()
                ),
            ])
            .args(["-c:v", "libsvtav1", "-preset", "12", "-crf", "20", "-t", "3"])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, "shaken.mp4", media::key(&src).unwrap()).unwrap();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let measure = |path: std::path::PathBuf, clip: media::Clip| {
            let tx = tx.clone();
            steady::measure(
                &steady::SteadyRequest {
                    job_id: String::new(),
                    path,
                    clip,
                    budget: Some(0.16),
                    previous: None,
                    motion: None,
                },
                &tx,
            )
            .unwrap()
        };
        let s = measure(src.clone(), clip.clone());
        assert!(
            !s.by_motion() && s.is_whole() && s.times.len() >= 89,
            "{}",
            s.times.len()
        );
        assert!(s.zoom > 1.05 && s.zoom <= 1.2, "zoom {}", s.zoom);
        // How much a film shakes: its frames' shifts' jumps, in pixels of its width, on average.
        let shaking = |s: &tonality_video::edit::Steadying| {
            let n = s.dx.len();
            (11..n - 10)
                .map(|k| {
                    480.0 * ((s.dx[k] - s.dx[k - 1]).abs() + (s.dy[k] - s.dy[k - 1]).abs()) as f64
                })
                .sum::<f64>()
                / (n - 21) as f64
        };
        let before = shaking(&s);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let req = video::RenderRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "steady.mp4".into(),
            codec: Default::default(),
            clip: video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit: ClipEdit {
                    steady: Some(s),
                    ..Default::default()
                },
            },
        };
        let outbox = tmp.path().join("cache/outbox");
        let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
        let o2 = outbox.clone();
        let done = tokio::task::spawn_blocking(move || video::render(&kit, &req, &o2, &tx2))
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(
                done,
                export::Progress::Done {
                    width: 480,
                    height: 270,
                    ..
                }
            ),
            "{done:?}"
        );
        let film = outbox.join("0123456789abcdef0123456789abcdef/steady.mp4");
        let out = media::probe(&film, 0, "steady.mp4", media::key(&film).unwrap()).unwrap();
        let after = shaking(&measure(film, out));
        assert!(
            after < before / 20.0,
            "steadied, it shakes {after} px a frame, against {before}"
        );
    }

    /// Module `video-editor`: a timeline of two cuts of one clip, the second turned and graded and muted, exported at
    /// the timeline's frame and rate: frame for frame as long as its items, with a sound track as long.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_timeline_exports_its_items_in_its_frame() {
        use tonality_video::edit::ClipEdit;
        use tonality_video::media::{self, Colour};
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("clip.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=2")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args([
                "-vf",
                &format!(
                    "format=yuv420p10le,setparams={}",
                    Colour::Hlg.tags(false).unwrap()
                ),
            ])
            .args([
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, "clip.mp4", media::key(&src).unwrap()).unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let mut t = Timeline::create("Two cuts", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        let item = |in_s, out_s| Item {
            id: None,
            key: clip.key.clone(),
            in_s,
            out_s,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        };
        t.items = vec![item(0.0, 1.0), item(1.0, 1.5)];
        let own = ClipEdit {
            volume_db: -6.0,
            ..Default::default()
        };
        let turned = ClipEdit {
            turns: 1,
            muted: true,
            grade: Some(tonality_color::EditParams {
                saturation: 30.0,
                ..Default::default()
            }),
            ..own.clone()
        };
        let clips = [&own, &turned]
            .iter()
            .zip(&t.items)
            .map(|(e, it)| video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit: it.edit(e),
            })
            .collect();
        let req = timeline::TimelineRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "two-cuts.mp4".into(),
            codec: Default::default(),
            timeline: t,
            clips,
            audio: Vec::new(),
            pictures: Vec::new(),
            overlays: Vec::new(),
        };
        let outbox = tmp.path().join("cache/outbox");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let o2 = outbox.clone();
        let done = tokio::task::spawn_blocking(move || timeline::export(&kit, &req, &o2, &tx))
            .await
            .unwrap()
            .unwrap();
        let export::Progress::Done { width, height, .. } = done else {
            panic!("{done:?}")
        };
        assert_eq!([width, height], [256, 144]);
        let film = outbox.join("0123456789abcdef0123456789abcdef/two-cuts.mp4");
        let out = media::probe(&film, 0, "two-cuts.mp4", media::key(&film).unwrap()).unwrap();
        assert_eq!(
            (out.codec.as_str(), out.colour, out.bits),
            ("av1", Colour::Hlg, 10)
        );
        assert_eq!(
            [out.width, out.height, out.fps_num / out.fps_den.max(1)],
            [256, 144, 24]
        );
        assert!(
            out.has_audio,
            "the sound track is there, silence where muted"
        );
        assert!((out.duration - 1.5).abs() < 0.08, "{} s", out.duration);
        let leftovers: Vec<_> = std::fs::read_dir(film.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, ["two-cuts.mp4"]);
    }

    /// Module `video-editor`: each item's picture placed as its transform says (moved, scaled, cropped, turned) and
    /// filling the frame where the timeline fills it, black around it; an item without one letterboxed as before.
    /// Pixels read back from the film: red on the picture's left, green on its right.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_timeline_places_each_picture_as_its_transform_says() {
        use tonality_video::edit::ClipEdit;
        use tonality_video::media::{self, Colour};
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let ffmpeg = tonality_video::ffmpeg::program();
        // A second of `graph`'s picture, 10-bit HLG AV1.
        let make = |name: &str, graph: &str| {
            let src = tmp.path().join(name);
            let made = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-v", "error", "-y", "-filter_complex"])
                .arg(format!(
                    "{graph},format=yuv420p10le,setparams={}",
                    Colour::Hlg.tags(false).unwrap()
                ))
                .args(["-c:v", "libsvtav1", "-preset", "12", "-crf", "20"])
                .arg(&src)
                .env("SVT_LOG", "1")
                .status()
                .unwrap();
            assert!(made.success());
            let clip = media::probe(&src, 0, name, media::key(&src).unwrap()).unwrap();
            (src, clip)
        };
        let halves = make(
            "halves.mp4",
            "color=c=red:s=160x180:r=24:d=1[a];color=c=lime:s=160x180:r=24:d=1[b];[a][b]hstack",
        );
        let white = make("white.mp4", "color=c=white:s=512x256:r=24:d=1");
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let outbox = tmp.path().join("cache/outbox");
        // `t` (a quarter of a second, six frames, an item) exported, and each item's fourth frame as RGB.
        let export = |t: Timeline, (src, clip): &(std::path::PathBuf, media::Clip)| {
            let clips = t
                .items
                .iter()
                .map(|it| video::ClipRequest {
                    path: src.clone(),
                    clip: clip.clone(),
                    edit: it.edit(&ClipEdit::default()),
                })
                .collect();
            let [width, height] = [t.width as usize, t.height as usize];
            let n = t.items.len();
            let req = timeline::TimelineRequest {
                job_id: "0123456789abcdef0123456789abcdef".into(),
                file_name: "placed.mp4".into(),
                codec: Default::default(),
                timeline: t,
                clips,
                audio: Vec::new(),
                pictures: Vec::new(),
                overlays: Vec::new(),
            };
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            timeline::export(&kit, &req, &outbox, &tx).unwrap();
            let film = outbox.join("0123456789abcdef0123456789abcdef/placed.mp4");
            let raw = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-v", "error", "-i"])
                .arg(&film)
                .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap();
            assert!(raw.status.success());
            let frame = width * height * 3;
            assert_eq!(raw.stdout.len(), frame * 6 * n);
            (0..n)
                .map(|i| raw.stdout[(6 * i + 3) * frame..(6 * i + 4) * frame].to_vec())
                .map(move |f| {
                    move |x: usize, y: usize| {
                        let at = (y * width + x) * 3;
                        [f[at], f[at + 1], f[at + 2]]
                    }
                })
                .collect::<Vec<_>>()
        };
        let timeline = |size: [u32; 2], transforms: &[serde_json::Value], key: &str| {
            let mut t = Timeline::create("Placed", 1);
            (t.width, t.height, t.fps_num) = (size[0], size[1], 24);
            t.items = transforms
                .iter()
                .enumerate()
                .map(|(i, transform)| Item {
                    id: None,
                    key: key.into(),
                    in_s: i as f64 * 0.25,
                    out_s: (i + 1) as f64 * 0.25,
                    grade: None,
                    sound_apart: false,
                    other: match transform {
                        serde_json::Value::Null => Default::default(),
                        t => [("transform".to_string(), t.clone())].into_iter().collect(),
                    },
                })
                .collect();
            t
        };
        let black = |p: [u8; 3]| p.iter().all(|&v| v < 40);
        let red = |p: [u8; 3]| p[0] > 100 && p[1] < 60;
        let green = |p: [u8; 3]| p[1] > 100 && p[0] < 60;
        let is = |what: &str, ok: bool, p: [u8; 3], at: (usize, usize)| {
            assert!(ok, "{what} at {at:?}: {p:?}");
        };

        // 320 × 180 in 256 × 144: fitted, the whole frame.
        use serde_json::json;
        let frames = export(
            timeline(
                [256, 144],
                &[
                    // Half its size, a quarter of the frame right: x 128 to 256, y 36 to 108.
                    json!({"x": 0.25, "scale": 0.5}),
                    // And its left half and top quarter cut off: the green half, from y 54.
                    json!({"x": 0.25, "scale": 0.5, "crop": {"left": 0.5, "top": 0.25}}),
                    // A quarter turn clockwise: 144 wide in the middle, its left (red) at the top.
                    json!({"rotation": 90}),
                    serde_json::Value::Null,
                ],
                &halves.1.key,
            ),
            &halves,
        );
        let checks: [&[(&str, (usize, usize))]; 4] = [
            &[
                ("black", (64, 72)),
                ("red", (160, 72)),
                ("green", (224, 72)),
                ("black", (192, 20)),
                ("black", (192, 124)),
            ],
            &[
                ("black", (160, 72)),
                ("green", (224, 80)),
                ("black", (224, 44)),
                ("black", (64, 72)),
            ],
            &[
                ("red", (128, 30)),
                ("green", (128, 114)),
                ("black", (20, 72)),
                ("black", (236, 72)),
            ],
            &[("red", (20, 72)), ("green", (236, 72))],
        ];
        for (at, checks) in frames.iter().zip(checks) {
            for &(what, (x, y)) in checks {
                let p = at(x, y);
                let ok = match what {
                    "black" => black(p),
                    "red" => red(p),
                    _ => green(p),
                };
                is(what, ok, p, (x, y));
            }
        }
        // Where the picture begins along the middle row, to a pixel: x 128 moved and scaled, 56 turned.
        let begins = |at: &dyn Fn(usize, usize) -> [u8; 3]| (0..256).find(|&x| !black(at(x, 72)));
        assert!(
            matches!(begins(&frames[0]), Some(127..=129)),
            "{:?}",
            begins(&frames[0])
        );
        assert!(
            matches!(begins(&frames[1]), Some(191..=193)),
            "{:?}",
            begins(&frames[1])
        );
        assert!(
            matches!(begins(&frames[2]), Some(55..=57)),
            "{:?}",
            begins(&frames[2])
        );

        // The phone's own case (`aMovedScaledAndCroppedPictureLandsWhereItsCornersSay`), four times the size: white
        // 512 × 256 in 256 × 256, half its size, a quarter right, its top half cropped: x 128 to 256, y 128 to 160.
        let frames = export(
            timeline(
                [256, 256],
                &[json!({"x": 0.25, "scale": 0.5, "crop": {"top": 0.5}})],
                &white.1.key,
            ),
            &white,
        );
        let at = &frames[0];
        is(
            "white",
            at(192, 144).iter().all(|&v| v > 150),
            at(192, 144),
            (192, 144),
        );
        for (x, y) in [(192, 112), (64, 144), (192, 176)] {
            is("black", black(at(x, y)), at(x, y), (x, y));
        }

        // Filling a square frame: 256 × 144 about the middle, red to x 72, green after; then half that size,
        // x 8 to 136 and y 36 to 108, black above.
        let mut t = timeline(
            [144, 144],
            &[serde_json::Value::Null, json!({"scale": 0.5})],
            &halves.1.key,
        );
        t.other.insert("fill".into(), true.into());
        let frames = export(t, &halves);
        for (what, (x, y)) in [
            ("red", (10, 72)),
            ("green", (134, 72)),
            ("red", (36, 6)),
            ("green", (108, 138)),
        ] {
            let p = frames[0](x, y);
            is(
                what,
                if what == "red" { red(p) } else { green(p) },
                p,
                (x, y),
            );
        }
        for (what, (x, y)) in [("black", (72, 20)), ("red", (40, 72)), ("green", (104, 72))] {
            let p = frames[1](x, y);
            let ok = match what {
                "black" => black(p),
                "red" => red(p),
                _ => green(p),
            };
            is(what, ok, p, (x, y));
        }
    }

    /// A second (or `seconds`) of `graph`'s picture, 10-bit HLG AV1, with a tone where `tone`: a clip for the
    /// timeline tests, and what it is.
    #[cfg(feature = "video-editor")]
    fn hlg_clip(
        dir: &std::path::Path,
        name: &str,
        graph: &str,
        tone: bool,
    ) -> (std::path::PathBuf, tonality_video::media::Clip) {
        use tonality_video::media::{self, Colour};
        let src = dir.join(name);
        let mut graph = format!(
            "{graph},format=yuv420p10le,setparams={}[v]",
            Colour::Hlg.tags(false).unwrap()
        );
        if tone {
            graph.push_str(";sine=frequency=440:duration=1[a]");
        }
        let mut cmd = std::process::Command::new(tonality_video::ffmpeg::program());
        cmd.args(["-hide_banner", "-v", "error", "-y", "-filter_complex"])
            .arg(graph)
            .args([
                "-map",
                "[v]",
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-crf",
                "20",
            ]);
        if tone {
            cmd.args(["-map", "[a]", "-c:a", "aac"]);
        }
        let made = cmd.arg(&src).env("SVT_LOG", "1").status().unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, name, media::key(&src).unwrap()).unwrap();
        (src, clip)
    }

    /// A storyline of `story` and `overlays` (`(clip, in_s, out_s, at_s, lane, opacity, transform)`) exported at
    /// 256 × 144, 24 fps, from `outbox`: the film.
    #[cfg(feature = "video-editor")]
    #[allow(clippy::type_complexity)]
    fn export_with_overlays(
        kit: &export::Kit,
        outbox: &std::path::Path,
        story: &(std::path::PathBuf, tonality_video::media::Clip),
        seconds: f64,
        overlays: &[(
            &(std::path::PathBuf, tonality_video::media::Clip),
            f64,
            f64,
            f64,
            i32,
            f64,
            serde_json::Value,
        )],
    ) -> std::path::PathBuf {
        use serde_json::json;
        use tonality_video::edit::ClipEdit;
        use tonality_video::timeline::{Item, Timeline};
        let mut t = Timeline::create("Over", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        t.items = vec![Item {
            id: None,
            key: story.1.key.clone(),
            in_s: 0.0,
            out_s: seconds,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        }];
        let written: Vec<serde_json::Value> = overlays
            .iter()
            .map(|(c, in_s, out_s, at_s, lane, opacity, transform)| {
                json!({ "id": format!("o{at_s}"), "key": c.1.key, "in_s": in_s, "out_s": out_s, "at_s": at_s,
                        "lane": lane, "opacity": opacity, "transform": transform })
            })
            .collect();
        t.other.insert("overlays".into(), json!(written));
        // As the api sends them: the timeline's overlay, its clip and the clip's own edit.
        let sent = tonality_video::overlay::of(&t)
            .into_iter()
            .zip(overlays)
            .map(|(o, (c, ..))| {
                serde_json::from_value::<timeline::OverlayRequest>(json!({
                    "path": c.0, "clip": c.1, "edit": ClipEdit::default(), "kind": o.kind, "key": o.key,
                    "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s, "lane": o.lane, "opacity": o.opacity,
                    "transform": o.transform(),
                }))
                .unwrap()
            })
            .collect();
        export_timeline(kit, outbox, story, t, sent)
    }

    /// `t` (its one item `story`'s clip) exported with the overlays `sent` as the api sends them, from `outbox`: the
    /// film.
    #[cfg(feature = "video-editor")]
    fn export_timeline(
        kit: &export::Kit,
        outbox: &std::path::Path,
        story: &(std::path::PathBuf, tonality_video::media::Clip),
        t: tonality_video::timeline::Timeline,
        sent: Vec<timeline::OverlayRequest>,
    ) -> std::path::PathBuf {
        use tonality_video::edit::ClipEdit;
        let req = timeline::TimelineRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "over.mp4".into(),
            codec: Default::default(),
            clips: vec![video::ClipRequest {
                path: story.0.clone(),
                clip: story.1.clone(),
                edit: t.items[0].edit(&ClipEdit::default()),
            }],
            timeline: t,
            audio: Vec::new(),
            pictures: Vec::new(),
            overlays: sent,
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        timeline::export(kit, &req, outbox, &tx).unwrap();
        outbox.join("0123456789abcdef0123456789abcdef/over.mp4")
    }

    /// Module `video-editor`: overlays lie over the storyline while they last, as the phone composes them. A red
    /// storyline of two seconds; a green overlay at half its size on lane 0 from 0.5 s for 0.5 s; a blue one at half
    /// its size a quarter right on lane 1, half covering, from 0.75 s for 0.5 s; another green from 1.75 s for a
    /// second, past the storyline's end, where it lies over black (the owner, 2026-12-17: nothing is cut at the
    /// storyline's end; the timeline lasts until it ends). Pixels read back from the film.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn overlays_lie_over_the_storyline_while_they_last() {
        use serde_json::json;
        use tonality_video::media;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=2",
            false,
        );
        let green = hlg_clip(
            tmp.path(),
            "green.mp4",
            "color=c=lime:s=320x180:r=24:d=1",
            false,
        );
        let blue = hlg_clip(
            tmp.path(),
            "blue.mp4",
            "color=c=blue:s=320x180:r=24:d=1",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let outbox = tmp.path().join("cache/outbox");
        let half = json!({ "scale": 0.5 });
        let film = export_with_overlays(
            &kit,
            &outbox,
            &red,
            2.0,
            &[
                // x 64 to 192, y 36 to 108, frames 12 to 23.
                (&green, 0.0, 0.5, 0.5, 0, 1.0, half.clone()),
                // x 128 to 256, y 36 to 108, frames 18 to 29.
                (
                    &blue,
                    0.0,
                    0.5,
                    0.75,
                    1,
                    0.5,
                    json!({ "x": 0.25, "scale": 0.5 }),
                ),
                // Frames 42 to 65, past the storyline's 47.
                (&green, 0.0, 1.0, 1.75, 0, 1.0, half),
            ],
        );
        let out = media::probe(&film, 0, "over.mp4", media::key(&film).unwrap()).unwrap();
        assert!(
            (out.duration - 2.75).abs() < 0.06,
            "to the last overlay's end: {} s",
            out.duration
        );
        let raw = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-i"])
            .arg(&film)
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        assert!(raw.status.success());
        let size = 256 * 144 * 3;
        assert_eq!(
            raw.stdout.len(),
            size * 66,
            "the storyline's 48 frames, then the last overlay's to its end"
        );
        let at = |n: usize, x: usize, y: usize| {
            let i = n * size + (y * 256 + x) * 3;
            [raw.stdout[i], raw.stdout[i + 1], raw.stdout[i + 2]]
        };
        let red = |p: [u8; 3]| p[0] > 100 && p[1] < 60 && p[2] < 60;
        let green = |p: [u8; 3]| p[1] > 100 && p[0] < 60 && p[2] < 60;
        let black = |p: [u8; 3]| p.iter().all(|&v| v < 12);
        // Half blue over green, half blue over red: both of each.
        let green_blue = |p: [u8; 3]| p[1] > 90 && p[2] > 90 && p[0] < 60;
        let red_blue = |p: [u8; 3]| p[0] > 90 && p[2] > 90 && p[1] < 60;
        // Each frame's points: what is there, and where.
        type Points<'a> = &'a [(&'a str, (usize, usize))];
        let checks: [(usize, Points); 8] = [
            (
                6,
                &[("red", (128, 72)), ("red", (20, 72)), ("red", (224, 72))],
            ),
            (
                15,
                &[
                    ("green", (96, 72)),
                    ("green", (160, 72)),
                    ("red", (20, 72)),
                    ("red", (224, 72)),
                    ("red", (128, 10)),
                ],
            ),
            (
                21,
                &[
                    ("green", (96, 72)),
                    ("green+blue", (160, 72)),
                    ("red+blue", (224, 72)),
                    ("red", (20, 72)),
                    ("red", (160, 10)),
                ],
            ),
            (
                27,
                &[
                    ("red", (96, 72)),
                    ("red+blue", (160, 72)),
                    ("red", (20, 72)),
                ],
            ),
            (
                36,
                &[("red", (96, 72)), ("red", (160, 72)), ("red", (224, 72))],
            ),
            (
                45,
                &[("green", (128, 72)), ("red", (20, 72)), ("red", (128, 10))],
            ),
            // Past the storyline's end: the overlay over black.
            (
                48,
                &[
                    ("green", (128, 72)),
                    ("black", (20, 72)),
                    ("black", (128, 10)),
                ],
            ),
            (65, &[("green", (128, 72)), ("black", (224, 72))]),
        ];
        for (n, points) in checks {
            for &(what, (x, y)) in points {
                let p = at(n, x, y);
                let ok = match what {
                    "red" => red(p),
                    "green" => green(p),
                    "black" => black(p),
                    "green+blue" => green_blue(p),
                    _ => red_blue(p),
                };
                assert!(ok, "frame {n}: {what} at ({x}, {y}): {p:?}");
            }
        }
        // The mix is of the two: less green than the green alone, less red than the red alone.
        assert!(
            at(21, 160, 72)[1] < at(21, 96, 72)[1],
            "{:?} {:?}",
            at(21, 160, 72),
            at(21, 96, 72)
        );
        assert!(
            at(21, 224, 72)[0] < at(21, 20, 72)[0],
            "{:?} {:?}",
            at(21, 224, 72),
            at(21, 20, 72)
        );
    }

    /// Module `video-editor`: titles drawn as the phone draws them (docs/VIDEO.md, "Overlays"). A red storyline of
    /// a second at 1280 × 720, with a centred bold white title without a box for its first half, then the lower
    /// third as it comes (its box, at its preset's place) for its second. Read back from the film: the words white,
    /// at their own size where the layout puts them, nothing around them but red; the box black at 55 % over the red
    /// (as a black clip at 0.55 opacity over it), where and as large as the phone's layout makes it.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn titles_are_drawn_over_the_storyline_as_the_phone_draws_them() {
        use serde_json::json;
        use tonality_video::overlay::Title;
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=1280x720:r=24:d=1",
            false,
        );
        let black = hlg_clip(
            tmp.path(),
            "black.mp4",
            "color=c=black:s=320x180:r=24:d=1",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let (fw, fh) = (1280usize, 720usize);
        let centred = json!({ "text": "Title", "style": "centred", "size": 0.1, "bold": true });
        let lower = json!({ "text": "Name\nWhat they do", "style": "lower-third", "size": 0.045, "box": true,
                            "bold": true, "align": "leading" });
        let mut t = Timeline::create("Titled", 1);
        (t.width, t.height, t.fps_num) = (fw as u32, fh as u32, 24);
        t.items = vec![Item {
            id: None,
            key: red.1.key.clone(),
            in_s: 0.0,
            out_s: 1.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        }];
        t.other.insert(
            "overlays".into(),
            json!([
                { "id": "a", "kind": "title", "key": "title", "in_s": 0, "out_s": 0.5, "at_s": 0, "lane": 0,
                  "title": centred },
                { "id": "b", "kind": "title", "key": "title", "in_s": 0, "out_s": 0.5, "at_s": 0.5, "lane": 0,
                  "transform": { "x": -0.22, "y": 0.3 }, "title": lower },
            ]),
        );
        // As the api sends them: no path, no clip; the title in the overlay's own fields.
        let sent = tonality_video::overlay::of(&t)
            .iter()
            .map(|o| {
                serde_json::from_value::<timeline::OverlayRequest>(json!({
                    "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
                    "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(), "title": o.title(),
                }))
                .unwrap()
            })
            .collect();
        let film = export_timeline(&kit, &tmp.path().join("cache/outbox"), &red, t, sent);
        let frames = rgb_frames(&film);
        let size = fw * fh * 3;
        assert_eq!(frames.len(), size * 24, "the storyline's 24 frames");
        let at = |n: usize, x: usize, y: usize| {
            let i = n * size + (y * fw + x) * 3;
            [0, 1, 2].map(|k| f64::from(frames[i + k]))
        };
        // The mean of the 7 × 7 pixels about a point.
        let patch = |n: usize, x: usize, y: usize| {
            let mut sum = [0.0; 3];
            for dy in 0..7 {
                for dx in 0..7 {
                    let p = at(n, x + dx - 3, y + dy - 3);
                    (0..3).for_each(|k| sum[k] += p[k]);
                }
            }
            sum.map(|s| s / 49.0)
        };
        let red_px = |p: [f64; 3]| p[0] > 100.0 && p[1] < 60.0 && p[2] < 60.0;
        let white = |p: [f64; 3]| p.iter().all(|&v| v > 150.0) && (p[0] - p[1]).abs() < 30.0;
        // Where a title's picture lies: its layout's size, centred on the frame's centre moved by its transform.
        let rect = |title: &serde_json::Value, x: f64, y: f64| {
            let title: Title = serde_json::from_value(title.clone()).unwrap();
            let l = crate::title::layout(&title, [fw as u32, fh as u32]);
            let (cx, cy) = (fw as f64 * (0.5 + x), fh as f64 * (0.5 + y));
            let (w, h) = (f64::from(l.width), f64::from(l.height));
            (
                [cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0],
                l.pad,
            )
        };

        // (a) The centred title, frame 6: white words within its picture, red all around and between them.
        let ([left, top, right, bottom], pad) = rect(&centred, 0.0, 0.0);
        let (mut inside, mut outside) = (0, 0);
        for y in 0..fh {
            for x in 0..fw {
                if white(at(6, x, y)) {
                    let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
                    if xf > left - 3.0 && xf < right + 3.0 && yf > top - 3.0 && yf < bottom + 3.0 {
                        inside += 1;
                    } else {
                        outside += 1;
                    }
                }
            }
        }
        assert!(inside > 1500, "{inside} white pixels of words");
        assert_eq!(outside, 0, "white outside the title's picture");
        // Its words fill its block: white near each side of it, inside the padding.
        let any_white = |x0: f64, x1: f64, y0: f64, y1: f64| {
            (y0 as usize..y1 as usize)
                .any(|y| (x0 as usize..x1 as usize).any(|x| white(at(6, x, y))))
        };
        assert!(
            any_white(left + pad, left + pad + 12.0, top, bottom),
            "words at its left"
        );
        assert!(
            any_white(right - pad - 12.0, right - pad, top, bottom),
            "words at its right"
        );
        // No box: in its padding, the red as it was.
        for (x, y) in [
            (left + pad / 2.0, (top + bottom) / 2.0),
            ((left + right) / 2.0, bottom - 4.0),
            (100.0, 100.0),
        ] {
            let p = patch(6, x as usize, y as usize);
            assert!(red_px(p), "frame 6: red at ({x}, {y}): {p:?}");
        }

        // (b) The lower third, frame 18: its box black at 55 % over red, as a black clip at that opacity lays it.
        let reference = export_with_overlays(
            &kit,
            &tmp.path().join("cache/outbox-black"),
            &red,
            1.0,
            &[(&black, 0.0, 1.0, 0.0, 0, 0.55, json!({}))],
        );
        let reference = rgb_frames(&reference);
        let dark = {
            let i = (12 * 256 * 144 + 72 * 256 + 128) * 3;
            [0, 1, 2].map(|k| f64::from(reference[i + k]))
        };
        let outside_red = patch(18, 100, 100);
        assert!(
            red_px(outside_red) && dark[0] < outside_red[0] - 20.0,
            "{dark:?} {outside_red:?}"
        );
        let ([left, top, right, bottom], pad) = rect(&lower, -0.22, 0.3);
        let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
        // In its padding (no words): the box.
        for (x, y) in [
            (left + pad / 2.0, cy),
            (cx, top + pad / 2.0),
            (cx, bottom - pad / 2.0),
            (right - pad / 2.0, cy),
        ] {
            let p = patch(18, x as usize, y as usize);
            assert!(
                (0..3).all(|k| (p[k] - dark[k]).abs() <= 8.0),
                "frame 18: the box at ({x:.0}, {y:.0}): {p:?}, black at 55 % over red {dark:?}"
            );
        }
        // Just outside it: red.
        for (x, y) in [
            (left - 8.0, cy),
            (right + 8.0, cy),
            (cx, top - 8.0),
            (cx, bottom + 8.0),
        ] {
            let p = patch(18, x as usize, y as usize);
            assert!(red_px(p), "frame 18: red at ({x:.0}, {y:.0}): {p:?}");
        }
        // Its edges where the layout puts them: along a row and a column through its padding, where it turns from
        // red to the box's dark.
        let half = (outside_red[0] + dark[0]) / 2.0;
        let dark_at = |(x, y): &(usize, usize)| at(18, *x, *y)[0] < half;
        let row = (top + pad / 2.0) as usize;
        let column = (left + pad / 2.0) as usize;
        let first =
            |mut points: Box<dyn Iterator<Item = (usize, usize)>>| points.find(dark_at).unwrap();
        let found = [
            first(Box::new((0..fw).map(|x| (x, row)))).0 as f64,
            first(Box::new((0..fw).rev().map(|x| (x, row)))).0 as f64 + 1.0,
            first(Box::new((0..fh).map(|y| (column, y)))).1 as f64,
            first(Box::new((0..fh).rev().map(|y| (column, y)))).1 as f64 + 1.0,
        ];
        for (got, want) in found.iter().zip([left, right, top, bottom]) {
            assert!(
                (got - want).abs() <= 3.0,
                "the box's edges {found:?}, the layout's {:?}",
                [left, right, top, bottom]
            );
        }
        // Its words white, inside the box.
        let mut words = 0;
        for y in top as usize..bottom as usize {
            for x in left as usize..right as usize {
                words += usize::from(white(at(18, x, y)));
            }
        }
        assert!(words > 300, "{words} white pixels of words in the box");
        // The first title has gone.
        assert!(red_px(patch(18, fw / 2, fh / 2)));
    }

    /// The film's frames, decoded to 8-bit RGB (`width` × `height`), as the tests read them back.
    #[cfg(feature = "video-editor")]
    fn rgb_frames(film: &std::path::Path) -> Vec<u8> {
        let raw = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-i"])
            .arg(film)
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        assert!(raw.status.success());
        raw.stdout
    }

    /// A red storyline of a second at 256 × 144, 24 fps, with a picture over it (a PNG, 320 × 180, green on its
    /// left, white on its right) on lane 0 at half its size from 0.25 s for 0.5 s, covering by `opacity`; and the
    /// same with an SDR clip of that picture in its place, as a video overlay. The two films, decoded.
    #[cfg(feature = "video-editor")]
    async fn picture_and_its_clip_over_red(opacity: f64) -> Option<(Vec<u8>, Vec<u8>)> {
        use serde_json::json;
        use tonality_video::media::{self, Colour};
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            eprintln!("skipping: no ffmpeg with SVT-AV1");
            return None;
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=1",
            false,
        );
        let picture = tmp.path().join("picture.png");
        {
            let (w, h) = (320u32, 180u32);
            let mut pixels = Vec::with_capacity((w * h * 3) as usize);
            for _ in 0..h {
                for x in 0..w {
                    pixels.extend_from_slice(if x < w / 2 { &[0, 255, 0] } else { &[255; 3] });
                }
            }
            let mut enc = png::Encoder::new(std::fs::File::create(&picture).unwrap(), w, h);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        // The same picture as an SDR clip (BT.709), its code values as the file's.
        let sdr_film = tmp.path().join("picture.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-y",
                "-loop",
                "1",
                "-framerate",
                "24",
                "-i",
            ])
            .arg(&picture)
            .args(["-t", "1", "-vf"])
            .arg(format!(
                "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p10le,setparams={}",
                Colour::Sdr.tags(false).unwrap()
            ))
            .args(["-c:v", "libsvtav1", "-preset", "12", "-crf", "10"])
            .arg(&sdr_film)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let sdr = (
            sdr_film.clone(),
            media::probe(&sdr_film, 0, "picture.mp4", media::key(&sdr_film).unwrap()).unwrap(),
        );
        assert_eq!(sdr.1.colour, Colour::Sdr);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            eprintln!("skipping: no GPU");
            return None;
        };
        let half = json!({ "scale": 0.5 });
        // The picture, as the api sends it: its file, no clip.
        let key = media::key(&picture).unwrap();
        let mut t = Timeline::create("Over", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        t.items = vec![Item {
            id: None,
            key: red.1.key.clone(),
            in_s: 0.0,
            out_s: 1.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        }];
        let laid = json!({ "id": "p", "kind": "picture", "key": key, "in_s": 0.0, "out_s": 0.5, "at_s": 0.25,
                           "lane": 0, "opacity": opacity, "transform": half });
        t.other.insert("overlays".into(), json!([laid]));
        let o = &tonality_video::overlay::of(&t)[0];
        let sent: timeline::OverlayRequest = serde_json::from_value(json!({
            "path": picture, "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
            "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(),
        }))
        .unwrap();
        let outbox = tmp.path().join("cache/outbox");
        let film = export_timeline(&kit, &outbox, &red, t, vec![sent]);
        let with_picture = rgb_frames(&film);
        let outbox = tmp.path().join("cache/outbox-clip");
        let film = export_with_overlays(
            &kit,
            &outbox,
            &red,
            1.0,
            &[(&sdr, 0.0, 0.5, 0.25, 0, opacity, half)],
        );
        Some((with_picture, rgb_frames(&film)))
    }

    /// Module `video-editor`: a picture's preview for the web's viewer. A PNG (320 × 180, green on its left, white
    /// on its right) asked for 160 wide is a JPEG of 160 × 90 with its colours where they were; asked for wider than
    /// it is, it comes at its own size; with its own transparency (its left half clear), it is a PNG that keeps it.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_pictures_preview_is_its_still_at_the_width_asked() {
        use tonality_raw::decoded;
        let tmp = tempfile::tempdir().unwrap();
        let (w, h) = (320u32, 180u32);
        let write = |name: &str, alpha: bool| {
            let path = tmp.path().join(name);
            let mut pixels = Vec::new();
            for _ in 0..h {
                for x in 0..w {
                    let left = x < w / 2;
                    pixels.extend_from_slice(if left { &[0, 255, 0] } else { &[255; 3] });
                    if alpha {
                        pixels.push(if left { 0 } else { 255 });
                    }
                }
            }
            let mut enc = png::Encoder::new(std::fs::File::create(&path).unwrap(), w, h);
            enc.set_color(if alpha {
                png::ColorType::Rgba
            } else {
                png::ColorType::Rgb
            });
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
            path
        };
        let opaque = write("picture.png", false);
        let clear = write("clear.png", true);
        let _turn = GPU_TURN.lock().await;
        let worker = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = worker.gpu.clone() else {
            eprintln!("skipping: no GPU");
            return;
        };
        let (bytes, kind) = timeline::picture_preview(&kit, &opaque, 160).unwrap();
        assert_eq!(kind, "image/jpeg");
        let out = tmp.path().join("preview.jpg");
        std::fs::write(&out, &bytes).unwrap();
        let exif = decoded::exif(&out);
        let d = decoded::decode(&out, exif.orientation_flip, exif.space).unwrap();
        assert_eq!([d.width, d.height], [160, 90]);
        let at = |x: usize, y: usize| {
            let i = (y * 160 + x) * 4;
            [d.rgba[i], d.rgba[i + 1], d.rgba[i + 2]]
        };
        let (left, right) = (at(40, 45), at(120, 45));
        assert!(
            left[1] > 0.8 && left[0] < 0.1 && left[2] < 0.1,
            "green on its left: {left:?}"
        );
        assert!(
            right.iter().all(|v| *v > 0.9),
            "white on its right: {right:?}"
        );

        // Never larger than the file.
        let (bytes, _) = timeline::picture_preview(&kit, &opaque, 4096).unwrap();
        std::fs::write(&out, &bytes).unwrap();
        let d = decoded::decode(&out, 0, exif.space).unwrap();
        assert_eq!([d.width, d.height], [320, 180]);

        // Its own transparency kept: a PNG, clear on its left, white and opaque on its right.
        let (bytes, kind) = timeline::picture_preview(&kit, &clear, 160).unwrap();
        assert_eq!(kind, "image/png");
        let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(
            (info.width, info.height, info.color_type),
            (160, 90, png::ColorType::Rgba)
        );
        let at = |x: usize, y: usize| &pixels[(y * 160 + x) * 4..][..4];
        assert_eq!(at(40, 45)[3], 0, "clear on its left");
        assert_eq!(at(120, 45), &[255; 4], "white and opaque on its right");
    }

    /// The mean colour of the 7 × 7 pixels about (`x`, `y`) of frame `n` of 256 × 144 RGB frames.
    #[cfg(feature = "video-editor")]
    fn patch(frames: &[u8], n: usize, x: usize, y: usize) -> [f64; 3] {
        let size = 256 * 144 * 3;
        let mut sum = [0.0; 3];
        for dy in 0..7 {
            for dx in 0..7 {
                let i = n * size + ((y + dy - 3) * 256 + x + dx - 3) * 3;
                for (k, s) in sum.iter_mut().enumerate() {
                    *s += f64::from(frames[i + k]);
                }
            }
        }
        sum.map(|s| s / 49.0)
    }

    /// What two points of a frame should show, each named, as a test asks.
    #[cfg(feature = "video-editor")]
    type Looks<'a> = [(&'a str, fn([f64; 3]) -> bool); 2];

    /// The two films of `picture_and_its_clip_over_red` alike: red before and after the picture's time; while it
    /// lies there, the picture where it lies (`during` says what each point shows) and red around it; and wherever,
    /// the picture's colours as its SDR clip's are, through the same tone mapping.
    #[cfg(feature = "video-editor")]
    fn picture_lies_as_its_clip(picture: &[u8], clip: &[u8], during: Looks) {
        let size = 256 * 144 * 3;
        assert_eq!(picture.len(), size * 24, "the storyline's 24 frames");
        assert_eq!(clip.len(), picture.len());
        let red = |p: [f64; 3]| p[0] > 100.0 && p[1] < 60.0 && p[2] < 60.0;
        // Before (frame 3) and after (frame 21): red everywhere; during (frame 12): the picture at x 64 to 192,
        // y 36 to 108, its green half then its white half.
        for n in [3, 21] {
            for (x, y) in [(96, 72), (160, 72), (20, 72)] {
                let p = patch(picture, n, x, y);
                assert!(red(p), "frame {n}: red at ({x}, {y}): {p:?}");
            }
        }
        for ((what, ok), x) in during.into_iter().zip([96, 160]) {
            let p = patch(picture, 12, x, 72);
            assert!(ok(p), "frame 12: {what} at ({x}, 72): {p:?}");
        }
        for (x, y) in [(20, 72), (128, 10), (224, 72)] {
            let p = patch(picture, 12, x, y);
            assert!(red(p), "frame 12: red at ({x}, {y}): {p:?}");
        }
        for n in [3, 8, 12, 16, 21] {
            for (x, y) in [(96, 72), (160, 72), (80, 50), (176, 96), (20, 72)] {
                let (a, b) = (patch(picture, n, x, y), patch(clip, n, x, y));
                assert!(
                    (0..3).all(|k| (a[k] - b[k]).abs() <= 6.0),
                    "frame {n} at ({x}, {y}): the picture {a:?}, its clip {b:?}"
                );
            }
        }
    }

    /// Module `video-editor`: a picture overlay lies over the storyline while it lasts, placed as a video's is, its
    /// colours those of an SDR clip of the same picture through the same export (docs/VIDEO.md, "Overlays").
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_picture_lies_over_the_storyline_as_an_sdr_clip_of_it_would() {
        let Some((picture, clip)) = picture_and_its_clip_over_red(1.0).await else {
            return;
        };
        picture_lies_as_its_clip(
            &picture,
            &clip,
            [
                // sRGB's green, inside Rec. 2020's: some red and blue in the film's R'G'B'.
                ("green", |p| {
                    p[1] > 150.0 && p[1] > p[0] + 40.0 && p[1] > p[2] + 80.0
                }),
                ("white", |p| {
                    p.iter().all(|&v| v > 150.0) && (p[0] - p[1]).abs() < 12.0
                }),
            ],
        );
    }

    /// Module `video-editor`: a picture overlay at half its opacity is half over the red under it.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_picture_at_half_opacity_is_half_over_what_is_under_it() {
        let Some((picture, clip)) = picture_and_its_clip_over_red(0.5).await else {
            return;
        };
        picture_lies_as_its_clip(
            &picture,
            &clip,
            [
                ("green and red", |p| {
                    p[0] > 90.0 && p[1] > 90.0 && p[2] < 60.0
                }),
                ("white and red", |p| {
                    p[0] > 150.0 && p[1] > 90.0 && p[2] > 90.0 && p[0] > p[1] + 20.0
                }),
            ],
        );
    }

    /// `pixels` (`width` × `height`, RGB or RGBA as `colour` says, 8 bits) written as a PNG at `path`.
    #[cfg(feature = "video-editor")]
    fn write_png(
        path: &std::path::Path,
        (width, height): (u32, u32),
        colour: png::ColorType,
        pixels: &[u8],
    ) {
        let mut enc = png::Encoder::new(std::fs::File::create(path).unwrap(), width, height);
        enc.set_color(colour);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(pixels)
            .unwrap();
    }

    /// Module `video-editor`: an HDR photo's highlights go into HLG's headroom (docs/VIDEO.md, "Overlays", HDR
    /// stills). A picture, white, with a gain map (an Ultra HDR JPEG made here: 0 on its left half, a full 2-stop
    /// boost on its right) over a red storyline, and the same picture without its gain map: its left half is SDR
    /// white in both films (HLG's 75 % signal, about 191 in 255), its right half is SDR white without the map and about
    /// 4 × that with it, near HLG's peak (a signal of about 97 %).
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_pictures_gain_map_lifts_its_highlights_into_hlgs_headroom() {
        use serde_json::json;
        use tonality_video::media;
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=1",
            false,
        );
        let encode = |w: u16, h: u16, pixels: &[u8], kind| {
            let mut out = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut out, 100);
            enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
            enc.encode(pixels, w, h, kind).unwrap();
            out
        };
        let base = encode(
            320,
            180,
            &[255; 320 * 180 * 3],
            jpeg_encoder::ColorType::Rgb,
        );
        let map: Vec<u8> = (0..45 * 80)
            .map(|i| if i % 80 < 40 { 0 } else { 255 })
            .collect();
        let map = encode(80, 45, &map, jpeg_encoder::ColorType::Luma);
        let metadata = tonality_raw::gainmap::Adobe::new(2.0, 2.0);
        let hdr = tmp.path().join("hdr.jpg");
        std::fs::write(
            &hdr,
            tonality_raw::gainmap::ultra_hdr(&base, &map, &metadata),
        )
        .unwrap();
        let sdr = tmp.path().join("sdr.jpg");
        std::fs::write(&sdr, &base).unwrap();

        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let film_of = |picture: &std::path::Path, outbox: &str| {
            let mut t = Timeline::create("Over", 1);
            (t.width, t.height, t.fps_num) = (256, 144, 24);
            t.items = vec![Item {
                id: None,
                key: red.1.key.clone(),
                in_s: 0.0,
                out_s: 1.0,
                grade: None,
                sound_apart: false,
                other: Default::default(),
            }];
            let key = media::key(picture).unwrap();
            let laid = json!({ "id": "p", "kind": "picture", "key": key, "in_s": 0.0, "out_s": 0.5, "at_s": 0.25,
                               "lane": 0, "transform": { "scale": 0.5 } });
            t.other.insert("overlays".into(), json!([laid]));
            let o = &tonality_video::overlay::of(&t)[0];
            let sent: timeline::OverlayRequest = serde_json::from_value(json!({
                "path": picture, "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
                "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(),
            }))
            .unwrap();
            rgb_frames(&export_timeline(
                &kit,
                &tmp.path().join(outbox),
                &red,
                t,
                vec![sent],
            ))
        };
        let with_map = film_of(&hdr, "cache/outbox");
        let without = film_of(&sdr, "cache/outbox-sdr");
        // Frame 12: the picture at x 64 to 192, y 36 to 108; its left half about x 96, its right about x 160.
        let (left, right) = (patch(&with_map, 12, 96, 72), patch(&with_map, 12, 160, 72));
        let (left_sdr, right_sdr) = (patch(&without, 12, 96, 72), patch(&without, 12, 160, 72));
        let white = |p: [f64; 3]| p.iter().all(|&v| (180.0..=200.0).contains(&v));
        assert!(
            white(left) && white(left_sdr),
            "SDR white: {left:?}, {left_sdr:?}"
        );
        assert!(white(right_sdr), "SDR white without the map: {right_sdr:?}");
        assert!(
            (0..3).all(|k| (left[k] - left_sdr[k]).abs() <= 2.0),
            "where the map is nought, the picture as it is: {left:?}, {left_sdr:?}"
        );
        assert!(
            right.iter().all(|&v| v > 235.0),
            "under the map, about 4 × SDR white: {right:?}"
        );
        // Before and after its time, the storyline's red in both.
        assert_eq!(patch(&with_map, 3, 160, 72), patch(&without, 3, 160, 72));
    }

    /// Module `video-editor`: a picture with its own transparency (a PNG's alpha) is laid by it, as the phone lays
    /// one: a red storyline of a second, under a PNG a quarter of the frame's size at scale 1 from 0.25 s for 0.5 s,
    /// a green disc on nothing (transparent black) with a band of blue at 128 of 255 down its right. Where the picture is transparent the red shows as it was; the disc is green; the band is the same mix
    /// of blue and red as an opaque blue picture at an opacity of 128/255 gives (the mix in linear light, then HLG);
    /// and across the disc's edge each pixel is between the red and the green, never darker than both (no
    /// fringe, which straight colour read bilinearly with its alpha would leave). The same with a grade (its colour
    /// developed straight, its alpha put back). Pixels read back from the films.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_picture_with_transparency_is_laid_by_its_alpha() {
        use serde_json::json;
        use tonality_video::edit::ClipEdit;
        use tonality_video::media;
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=1",
            false,
        );
        // 64 × 36, a quarter of the frame's size, so that at scale 1 each of its pixels is 4 × 4 of the frame's and
        // the disc's edge is read bilinearly across 4 of them: the disc about (20, 18), 10 across its radius, its
        // pixels wholly in or out; the band from x 42 to 58. In the frame (256 × 144) the disc about (80, 72), its
        // right edge from x 118 to 122 on row 72, and the band from x 168 to 232.
        let (w, h) = (64u32, 36u32);
        let picture = tmp.path().join("logo.png");
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let d = (f64::from(x) + 0.5 - 20.0).hypot(f64::from(y) + 0.5 - 18.0);
                pixels.extend_from_slice(&if (42..58).contains(&x) {
                    [0, 0, 255, 128]
                } else if d < 10.0 {
                    [0, 255, 0, 255]
                } else {
                    [0, 0, 0, 0]
                });
            }
        }
        write_png(&picture, (w, h), png::ColorType::Rgba, &pixels);
        let blue = tmp.path().join("blue.png");
        let opaque: Vec<u8> = (0..w * h).flat_map(|_| [0, 0, 255]).collect();
        write_png(&blue, (w, h), png::ColorType::Rgb, &opaque);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        // Each picture over the red, as the api sends it: its file, no clip.
        let over_red = |path: &std::path::Path, opacity: f64, edit: ClipEdit, outbox: &str| {
            let key = media::key(path).unwrap();
            let mut t = Timeline::create("Over", 1);
            (t.width, t.height, t.fps_num) = (256, 144, 24);
            t.items = vec![Item {
                id: None,
                key: red.1.key.clone(),
                in_s: 0.0,
                out_s: 1.0,
                grade: None,
                sound_apart: false,
                other: Default::default(),
            }];
            let laid = json!({ "id": "p", "kind": "picture", "key": key, "in_s": 0.0, "out_s": 0.5,
                               "at_s": 0.25, "lane": 0, "opacity": opacity });
            t.other.insert("overlays".into(), json!([laid]));
            let o = &tonality_video::overlay::of(&t)[0];
            let sent: timeline::OverlayRequest = serde_json::from_value(json!({
                "path": path, "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
                "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(), "edit": edit,
            }))
            .unwrap();
            let film = export_timeline(&kit, &tmp.path().join(outbox), &red, t, vec![sent]);
            rgb_frames(&film)
        };
        let laid = over_red(&picture, 1.0, ClipEdit::default(), "cache/outbox");
        let mixed = over_red(
            &blue,
            128.0 / 255.0,
            ClipEdit::default(),
            "cache/outbox-blue",
        );
        // With a grade (at its defaults, which leave a developed picture as it is), its colour developed straight
        // and its alpha put back.
        let graded = ClipEdit {
            grade: Some(tonality_color::EditParams::default()),
            ..ClipEdit::default()
        };
        let developed = over_red(&picture, 1.0, graded, "cache/outbox-graded");
        let size = 256 * 144 * 3;
        assert_eq!(laid.len(), size * 24, "the storyline's 24 frames");
        let near = |a: [f64; 3], b: [f64; 3], by: f64| (0..3).all(|k| (a[k] - b[k]).abs() <= by);
        for (film, what) in [(&laid, "as it is"), (&developed, "graded")] {
            // Where it is transparent, the red as it was before the picture (frame 3).
            for (x, y) in [(20, 20), (128, 72), (128, 130), (80, 20), (245, 72)] {
                let (now, before) = (patch(film, 12, x, y), patch(film, 3, x, y));
                assert!(
                    near(now, before, 3.0),
                    "{what}: transparent at ({x}, {y}): {now:?}, the red {before:?}"
                );
            }
            // The disc, green.
            let green = patch(film, 12, 80, 72);
            assert!(
                green[1] > 150.0 && green[1] > green[0] + 40.0 && green[1] > green[2] + 80.0,
                "{what}: the disc: {green:?}"
            );
            // The band, as the opaque blue at 128/255 over the red.
            for (x, y) in [(200, 20), (200, 72), (200, 124)] {
                let (band, blue) = (patch(film, 12, x, y), patch(&mixed, 12, x, y));
                assert!(
                    near(band, blue, 4.0),
                    "{what}: the band at ({x}, {y}): {band:?}, blue at 128/255 {blue:?}"
                );
            }
        }
        let green = patch(&laid, 12, 80, 72);
        // Across the disc's right edge (x 118 to 122), each 2 × 2 block of the film's pixels (those that share their
        // colour in its 4:2:0, which moves colour between the two pixels of a pair) a mix of the red and the green
        // in linear light: its luminance never under both, each channel between theirs.
        let red_there = patch(&laid, 12, 140, 72);
        let linear = |p: [f64; 3]| tonality_video::transfer::hlg_to_linear(p.map(|v| v / 255.0));
        let luminance = |p: [f64; 3]| {
            let l = linear(p);
            0.2627 * l[0] + 0.6780 * l[1] + 0.0593 * l[2]
        };
        let (r, g) = (linear(red_there), linear(green));
        let darkest = luminance(red_there).min(luminance(green));
        for x in (112..130).step_by(2) {
            let mut p = [0.0; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = 12 * size + ((72 + dy) * 256 + x + dx) * 3;
                for (k, v) in p.iter_mut().enumerate() {
                    *v += f64::from(laid[i + k]) / 4.0;
                }
            }
            let (y, l) = (luminance(p), linear(p));
            assert!(
                y >= darkest * 0.98,
                "the edge at ({x}, 72): {p:?}, luminance {y:.3}, darker than the red and the green ({darkest:.3})"
            );
            for k in 0..3 {
                let reach = 0.1 * (r[k] - g[k]).abs() + 0.02;
                assert!(
                    l[k] >= r[k].min(g[k]) - reach && l[k] <= r[k].max(g[k]) + reach,
                    "the edge at ({x}, 72), channel {k}: {l:?}, not between {r:?} and {g:?}"
                );
            }
        }
    }

    /// A RAW from the fixtures (`TONALITY_FIXTURES`, else `testdata/cache`, as the release check finds them): `None`,
    /// and the test skips, without it.
    #[cfg(feature = "video-editor")]
    fn raw_fixture(rel: &str) -> Option<std::path::PathBuf> {
        let root = std::env::var_os("TONALITY_FIXTURES")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache")
            });
        let path = root.join(rel);
        path.is_file().then_some(path)
    }

    /// A red storyline of a second at 256 × 144, 24 fps, with `picture` over all of it on lane 0, fitted: the film's
    /// frames, decoded.
    #[cfg(feature = "video-editor")]
    fn picture_over_red(
        kit: &export::Kit,
        outbox: &std::path::Path,
        red: &(std::path::PathBuf, tonality_video::media::Clip),
        picture: &std::path::Path,
    ) -> Vec<u8> {
        use serde_json::json;
        use tonality_video::timeline::{Item, Timeline};
        let key = tonality_video::media::key(picture).unwrap();
        let mut t = Timeline::create("Over", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        t.items = vec![Item {
            id: None,
            key: red.1.key.clone(),
            in_s: 0.0,
            out_s: 1.0,
            grade: None,
            sound_apart: false,
            other: Default::default(),
        }];
        let laid = json!({ "id": "p", "kind": "picture", "key": key, "in_s": 0.0, "out_s": 1.0, "at_s": 0.0,
                           "lane": 0 });
        t.other.insert("overlays".into(), json!([laid]));
        let o = &tonality_video::overlay::of(&t)[0];
        let sent: timeline::OverlayRequest = serde_json::from_value(json!({
            "path": picture, "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s,
            "lane": o.lane, "opacity": o.opacity(), "transform": o.transform(),
        }))
        .unwrap();
        rgb_frames(&export_timeline(kit, outbox, red, t, vec![sent]))
    }

    /// Module `video-editor`: a RAW picture overlay is developed as the photo editor shows the photo unedited
    /// (docs/VIDEO.md, "Overlays"): the film's picture is not black, and block by block it is the photo export's own
    /// of that RAW (the edit a photo never edited opens with, a 16-bit sRGB TIFF) laid over the same storyline as a
    /// picture: the same colours, the same way up. From the fixtures, each skipped where it is absent: a camera's CR2;
    /// a Nikon's NEF turned a quarter (its orientation 8, turned on the GPU); and a small linear DNG as an iPhone's
    /// ProRAW is, whose saturated magentas lie outside sRGB, where the TIFF holds them in, so it is let differ more.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_raw_picture_lies_as_the_photo_export_of_it() {
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=1",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let mut checked = 0;
        for (n, (rel, within)) in [
            ("library/2019/03.March/2019-03-12/IMG_1768.CR2", 4.0),
            ("library/audit34/10/_D5N5327.nef", 4.0),
            ("library/crawl/2026/raw/interop.dng", 10.0),
        ]
        .into_iter()
        .enumerate()
        {
            let Some(raw) = raw_fixture(rel) else {
                eprintln!("skipping {rel}: not among the fixtures");
                continue;
            };
            let dir = tmp.path().join(format!("cache/{n}"));
            raw_lies_as_its_photo_export(&kit, &dir, &red, &raw, within);
            checked += 1;
        }
        eprintln!("checked {checked} RAW pictures");
    }

    /// `raw` laid over `red` as a picture, and its photo export (as the editor shows it unedited) laid the same way:
    /// the overlay's 4 × 4 blocks within `within` of each other (of 255) on the first, middle and last frames, and the
    /// RAW's picture not black. Both films made under `dir`.
    #[cfg(feature = "video-editor")]
    fn raw_lies_as_its_photo_export(
        kit: &export::Kit,
        dir: &std::path::Path,
        red: &(std::path::PathBuf, tonality_video::media::Clip),
        raw: &std::path::Path,
        within: f64,
    ) {
        let name = raw.file_name().unwrap().to_string_lossy();
        let info = kit
            .lensfun
            .described(raw, tonality_raw::RawFile::metadata(raw).unwrap());
        let req = export::RenderRequest {
            job_id: "fedcba9876543210fedcba9876543210".into(),
            path: raw.to_path_buf(),
            file_name: "photo.tif".into(),
            edit: export::Rendering::of(&info).unedited(),
            format: export::Format::Tiff,
            color_space: tonality_color::DisplaySpace::Srgb,
            quality: 95,
            long_edge: Some(1024),
            sidecar: serde_json::json!({}),
            key: String::new(),
            unedited: false,
        };
        let outbox = dir.join("outbox-photo");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let export::Progress::Done { width, height, .. } =
            export::render(kit, &req, &[], None, &outbox, &tx).unwrap()
        else {
            panic!("{name}: the photo isn't exported");
        };
        let photo = outbox.join(&req.job_id).join("photo.tif");
        let from_raw = picture_over_red(kit, &dir.join("outbox-raw"), red, raw);
        let from_photo = picture_over_red(kit, &dir.join("outbox-tif"), red, &photo);
        assert_eq!(
            from_raw.len(),
            256 * 144 * 3 * 24,
            "the storyline's 24 frames"
        );
        assert_eq!(from_photo.len(), from_raw.len());
        // Where the picture lies, fitted into the frame; read a little inside its edges, in a 4 × 4 grid of blocks.
        let fit = (256.0 / f64::from(width)).min(144.0 / f64::from(height));
        let (w, h) = (f64::from(width) * fit, f64::from(height) * fit);
        let (x0, y0) = ((256.0 - w) / 2.0 + 3.0, (144.0 - h) / 2.0 + 3.0);
        let (bw, bh) = ((w - 6.0) / 4.0, (h - 6.0) / 4.0);
        let block = |frames: &[u8], n: usize, i: usize, j: usize| {
            let (xa, ya) = (x0 + bw * i as f64, y0 + bh * j as f64);
            let mut sum = [0.0; 3];
            let mut count = 0.0;
            for y in ya.ceil() as usize..(ya + bh).floor() as usize {
                for x in xa.ceil() as usize..(xa + bw).floor() as usize {
                    let at = n * 256 * 144 * 3 + (y * 256 + x) * 3;
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += f64::from(frames[at + k]);
                    }
                    count += 1.0;
                }
            }
            sum.map(|s| s / count)
        };
        for n in [0, 12, 23] {
            let mut mean = [0.0; 3];
            for j in 0..4 {
                for i in 0..4 {
                    let (a, b) = (block(&from_raw, n, i, j), block(&from_photo, n, i, j));
                    assert!(
                        (0..3).all(|k| (a[k] - b[k]).abs() <= within),
                        "{name}, frame {n}, block ({i}, {j}): from the RAW {a:?}, from its photo export {b:?}"
                    );
                    for (m, v) in mean.iter_mut().zip(a) {
                        *m += v / 16.0;
                    }
                }
            }
            assert!(
                mean.iter().sum::<f64>() > 60.0,
                "{name}, frame {n}: the RAW's picture is all but black: {mean:?}"
            );
        }
    }

    /// Module `video-editor`: a video overlay's sound is heard while it lasts, mixed in as a separated sound is,
    /// over a storyline without sound, and on past the storyline's end to its own, where the film ends.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn an_overlays_sound_is_heard_while_it_lasts() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let grey = hlg_clip(
            tmp.path(),
            "grey.mp4",
            "color=c=gray:s=320x180:r=24:d=2",
            false,
        );
        let tone = hlg_clip(
            tmp.path(),
            "tone.mp4",
            "color=c=white:s=320x180:r=24:d=1",
            true,
        );
        assert!(!grey.1.has_audio && tone.1.has_audio);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let outbox = tmp.path().join("cache/outbox");
        let film = export_with_overlays(
            &kit,
            &outbox,
            &grey,
            2.0,
            &[
                (&tone, 0.0, 0.5, 0.5, 0, 1.0, json!({ "scale": 0.5 })),
                (&tone, 0.0, 1.0, 1.75, 0, 1.0, json!({ "scale": 0.5 })),
            ],
        );
        // The mean level of a stretch of the film, in dB.
        let level = |from: f64, to: f64| -> f64 {
            let o = std::process::Command::new(tonality_video::ffmpeg::program())
                .args([
                    "-hide_banner",
                    "-nostdin",
                    "-ss",
                    &from.to_string(),
                    "-t",
                    &(to - from).to_string(),
                    "-i",
                ])
                .arg(&film)
                .args(["-af", "volumedetect", "-f", "null", "-"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stderr)
                .lines()
                .find_map(|l| l.split("mean_volume:").nth(1))
                .and_then(|v| v.trim().trim_end_matches(" dB").parse().ok())
                .unwrap_or(-200.0)
        };
        let (before, during, after, last) = (
            level(0.05, 0.4),
            level(0.6, 0.95),
            level(1.1, 1.65),
            level(1.8, 2.7),
        );
        assert!(before < -80.0, "silence before it: {before} dB");
        assert!(during > -50.0, "heard while it lasts: {during} dB");
        assert!(after < -80.0, "silence after it: {after} dB");
        assert!(
            last > -50.0,
            "the last one heard past the storyline's end: {last} dB"
        );
        let length: f64 = String::from_utf8_lossy(
            &std::process::Command::new(tonality_video::ffmpeg::probe_program())
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&film)
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .parse()
        .unwrap();
        assert!(
            (length - 2.75).abs() < 0.06,
            "to the last sound's end: {length} s"
        );
    }

    /// A clip whose every frame says its number (docs/VIDEO.md, "Speed and fades"): eight blocks across, each white
    /// where its bit of the frame's number is set (the lowest on the left), black where not; 320 × 180 at 24 fps,
    /// `seconds` long, HLG, with a tone of 440 Hz for its first half and 880 Hz for its second.
    #[cfg(feature = "video-editor")]
    fn counting_clip(
        dir: &std::path::Path,
        seconds: u32,
    ) -> (std::path::PathBuf, tonality_video::media::Clip) {
        use tonality_video::media::{self, Colour};
        let src = dir.join("counting.mp4");
        let half = f64::from(seconds) / 2.0;
        let graph = format!(
            "color=c=black:s=320x180:r=24:d={seconds},format=gray,\
             geq=lum='if(mod(floor(N/pow(2,floor(X/40))),2),235,16)',format=yuv420p10le,setparams={}[v];\
             sine=f=440:d={half}[a1];sine=f=880:d={half}[a2];[a1][a2]concat=n=2:v=0:a=1[a]",
            Colour::Hlg.tags(false).unwrap()
        );
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-filter_complex"])
            .arg(graph)
            // SVT-AV1's fastest preset sometimes carries a block over from another frame: 8 doesn't.
            .args([
                "-map",
                "[v]",
                "-c:v",
                "libsvtav1",
                "-preset",
                "8",
                "-crf",
                "20",
            ])
            .args(["-map", "[a]", "-c:a", "aac", "-b:a", "192k"])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, "counting.mp4", media::key(&src).unwrap()).unwrap();
        // Each frame says its own number, read as the tests read a film.
        let grey = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-i"])
            .arg(&src)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        let size = 320 * 180;
        for (n, f) in grey.chunks_exact(size).enumerate() {
            let said: usize = (0..8)
                .filter(|&b| f[90 * 320 + b * 40 + 20] > 100)
                .map(|b| 1 << b)
                .sum();
            assert_eq!(said, n, "the clip made");
        }
        assert_eq!(grey.len(), size * 24 * seconds as usize);
        (src, clip)
    }

    /// A film's sound, mono 48 kHz, as numbers.
    #[cfg(feature = "video-editor")]
    fn film_pcm(film: &std::path::Path) -> Vec<f32> {
        let o = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-i"])
            .arg(film)
            .args([
                "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "-",
            ])
            .output()
            .unwrap();
        assert!(o.status.success());
        o.stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }

    /// Module `video-editor`: a clip at its speed, and a clip's fade, as the phone plays them (its
    /// `aClipAtTwiceItsSpeedIsHalfAsLongAndAFadeStartsFromBlack`). A clip whose frames say their numbers, 4 s of it
    /// at twice its speed, 1.5 s from its second at 1.5 times, and its first second at half its speed fading in
    /// over a second; at 24 fps, as the clip is. The film is 2 + 1 + 2 s, frame for frame; each of its frames is the
    /// clip's at the time it falls on, or the nearest before (every other frame at 2×; at 1.5×, 0, 1, 3, 4, 6, …;
    /// each twice at 0.5×); the fade's first frame is black and its middle the clip as it is, half way between at a
    /// quarter. Its sound keeps its pitch: the clip's 440 Hz then 880 Hz where they fall at 2×, 440 Hz at 0.5×,
    /// coming in from silence over the fade.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_clip_at_its_speed_skips_or_holds_frames_and_a_fade_starts_from_black() {
        use serde_json::json;
        use tonality_video::edit::ClipEdit;
        use tonality_video::media;
        use tonality_video::timeline::{Item, Timeline};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let counting = counting_clip(tmp.path(), 4);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let mut t = Timeline::create("Speed", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        let item = |in_s, out_s, extra: serde_json::Value| Item {
            id: None,
            key: counting.1.key.clone(),
            in_s,
            out_s,
            grade: None,
            sound_apart: false,
            other: extra.as_object().unwrap().clone(),
        };
        t.items = vec![
            item(0.0, 4.0, json!({ "speed": 2 })),
            item(1.0, 2.5, json!({ "speed": 1.5 })),
            item(0.0, 1.0, json!({ "speed": 0.5, "fade_in": 1 })),
        ];
        assert_eq!(t.frames(), 48 + 24 + 48);
        let req = timeline::TimelineRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "speed.mp4".into(),
            codec: Default::default(),
            clips: t
                .items
                .iter()
                .map(|it| video::ClipRequest {
                    path: counting.0.clone(),
                    clip: counting.1.clone(),
                    edit: it.edit(&ClipEdit::default()),
                })
                .collect(),
            timeline: t,
            audio: Vec::new(),
            pictures: Vec::new(),
            overlays: Vec::new(),
        };
        let outbox = tmp.path().join("cache/outbox");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        timeline::export(&kit, &req, &outbox, &tx).unwrap();
        let film = outbox.join("0123456789abcdef0123456789abcdef/speed.mp4");
        let out = media::probe(&film, 0, "speed.mp4", media::key(&film).unwrap()).unwrap();
        assert!((out.duration - 5.0).abs() < 0.06, "{} s", out.duration);
        let frames = rgb_frames(&film);
        let size = 256 * 144 * 3;
        assert_eq!(
            frames.len(),
            size * 120,
            "2 + 1 + 2 s at 24 fps, frame for frame"
        );
        // A block's green, in the middle of its height.
        let block = |n: usize, b: usize| frames[n * size + (72 * 256 + b * 32 + 16) * 3 + 1];
        // The number a frame says.
        let number =
            |n: usize| -> usize { (0..8).filter(|&b| block(n, b) > 100).map(|b| 1 << b).sum() };
        let mut said = Vec::new();
        for n in 0..48 {
            said.push((n, number(n), 2 * n));
        }
        for n in 0..24 {
            said.push((48 + n, number(48 + n), 24 + 3 * n / 2));
        }
        // The slow clip's, once its fade is over.
        for n in 24..48 {
            said.push((72 + n, number(72 + n), n / 2));
        }
        let wrong: Vec<_> = said.iter().filter(|(_, got, want)| got != want).collect();
        assert!(
            wrong.is_empty(),
            "(film frame, clip frame shown, expected): {wrong:?}"
        );
        // The fade: from black, a quarter of the way at a quarter (in light; HLG between), all of it from its end.
        let brightest = |n: usize| {
            frames[n * size..(n + 1) * size]
                .iter()
                .copied()
                .max()
                .unwrap()
        };
        let (start, quarter, full) = (brightest(72), block(72 + 12, 2), block(72 + 24, 2));
        assert!(start < 8, "the fade's first frame is black: {start}");
        assert!(
            f64::from(quarter) > f64::from(full) * 0.2
                && f64::from(quarter) < f64::from(full) * 0.9,
            "half way in: {quarter} against {full}"
        );
        assert!(
            (i32::from(full) - i32::from(block(2, 2))).abs() <= 3,
            "the fade over, as an unfaded frame: {full} against {}",
            block(2, 2)
        );
        // The sound at its speed, its pitch kept, and the fade's.
        let pcm = film_pcm(&film);
        let at = |s: f64| (s * 48000.0) as usize;
        let pitch = |from: f64, to: f64| {
            let s = &pcm[at(from)..at(to)];
            s.windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count() as f64
                / 2.0
                / (to - from)
        };
        let level = |from: f64, to: f64| {
            let s = &pcm[at(from)..at(to)];
            10.0 * (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64)
                .max(1e-20)
                .log10()
        };
        let (low, high, slow) = (pitch(0.1, 0.9), pitch(1.1, 1.9), pitch(4.1, 4.9));
        assert!(
            (low - 440.0).abs() < 13.0,
            "the clip's first half at 2×: {low} Hz"
        );
        assert!(
            (high - 880.0).abs() < 26.0,
            "its second half at 2×: {high} Hz"
        );
        assert!((slow - 440.0).abs() < 13.0, "at 0.5×: {slow} Hz");
        let (quiet, loud) = (level(3.0, 3.05), level(4.2, 4.9));
        assert!(
            quiet < loud - 25.0,
            "the fade from silence: {quiet} dB against {loud} dB"
        );
    }

    /// Module `video-editor`: an overlay fades in and out in its opacity, as the phone's `Layer.covering`. A green
    /// clip over all of a red storyline of two seconds, fading in over its first second and out over its last half:
    /// red at its first frame, half over the red at 0.5 s as the same overlay at half opacity is, green once in,
    /// nearly red again at its last frame.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn an_overlay_fades_in_its_opacity() {
        use serde_json::json;
        use tonality_video::edit::ClipEdit;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=2",
            false,
        );
        let green = hlg_clip(
            tmp.path(),
            "green.mp4",
            "color=c=lime:s=320x180:r=24:d=2",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let export = |outbox: &str, extra: serde_json::Value| {
            let mut t = tonality_video::timeline::Timeline::create("Fade", 1);
            (t.width, t.height, t.fps_num) = (256, 144, 24);
            t.items = vec![tonality_video::timeline::Item {
                id: None,
                key: red.1.key.clone(),
                in_s: 0.0,
                out_s: 2.0,
                grade: None,
                sound_apart: false,
                other: Default::default(),
            }];
            let mut o = json!({ "id": "o", "key": green.1.key, "in_s": 0, "out_s": 2, "at_s": 0, "lane": 0 });
            o.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            t.other.insert("overlays".into(), json!([o]));
            let mut sent = o.clone();
            sent["path"] = json!(green.0);
            sent["clip"] = json!(green.1);
            sent["edit"] = json!(ClipEdit::default());
            let sent = serde_json::from_value::<timeline::OverlayRequest>(sent).unwrap();
            rgb_frames(&export_timeline(
                &kit,
                &tmp.path().join(outbox),
                &red,
                t,
                vec![sent],
            ))
        };
        let faded = export("outbox-fade", json!({ "fade_in": 1, "fade_out": 0.5 }));
        let half = export("outbox-half", json!({ "opacity": 0.5 }));
        let size = 256 * 144 * 3;
        assert_eq!(faded.len(), size * 48);
        let px = |f: &[u8], n: usize| {
            let i = n * size + (72 * 256 + 128) * 3;
            [f[i], f[i + 1], f[i + 2]]
        };
        let (first, mid, held, last) = (
            px(&faded, 0),
            px(&faded, 12),
            px(&faded, 30),
            px(&faded, 47),
        );
        assert!(
            first[0] > 100 && first[1] < 40,
            "red at its first frame: {first:?}"
        );
        assert!(held[1] > 100 && held[0] < 40, "green once in: {held:?}");
        // A twelfth of the green (HLG's curve lifts it to more than a twelfth of its signal).
        assert!(
            last[0] > 200 && last[1] < held[1] / 2,
            "nearly red at its last frame: {last:?}"
        );
        let at_half = px(&half, 12);
        for c in 0..3 {
            assert!(
                (i32::from(mid[c]) - i32::from(at_half[c])).abs() <= 3,
                "half way in, as at half opacity: {mid:?} against {at_half:?}"
            );
        }
    }

    /// `t` exported from `outbox` with what the api sends for it: each clip of the storyline with the item's cut of
    /// it, each picture of the storyline's file, each separated sound's clip and each overlay with its clip or its
    /// file, found by key in `clips` and `pictures`, every edit the clip's default. The film.
    #[cfg(feature = "video-editor")]
    fn export_whole(
        kit: &export::Kit,
        outbox: &std::path::Path,
        t: tonality_video::timeline::Timeline,
        clips: &[&(std::path::PathBuf, tonality_video::media::Clip)],
        pictures: &[(&str, &std::path::Path)],
    ) -> std::path::PathBuf {
        let req = request_of(t, clips, pictures);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        timeline::export(kit, &req, outbox, &tx).unwrap();
        outbox.join("0123456789abcdef0123456789abcdef/whole.mp4")
    }

    /// What the api sends the worker to export `t`, each clip and picture from those given, every edit the default.
    #[cfg(feature = "video-editor")]
    fn request_of(
        t: tonality_video::timeline::Timeline,
        clips: &[&(std::path::PathBuf, tonality_video::media::Clip)],
        pictures: &[(&str, &std::path::Path)],
    ) -> timeline::TimelineRequest {
        use serde_json::json;
        use tonality_video::edit::ClipEdit;
        let clip = |key: &str| *clips.iter().find(|c| c.1.key == key).unwrap();
        let file = |key: &str| pictures.iter().find(|p| p.0 == key).unwrap().1;
        let overlays = tonality_video::overlay::of(&t)
            .into_iter()
            .map(|o| {
                let mut sent = json!({
                    "kind": o.kind, "key": o.key, "in_s": o.in_s, "out_s": o.out_s, "at_s": o.at_s, "lane": o.lane,
                    "opacity": o.opacity(), "transform": o.transform(),
                });
                if o.kind == tonality_video::overlay::Kind::Picture {
                    sent["path"] = json!(file(&o.key));
                } else {
                    let c = clip(&o.key);
                    (sent["path"], sent["clip"]) = (json!(c.0), json!(c.1));
                    sent["edit"] = json!(ClipEdit::default());
                }
                for k in ["fade_in", "fade_out", "speed", "sound_apart"] {
                    if let Some(v) = o.other.get(k) {
                        sent[k] = v.clone();
                    }
                }
                serde_json::from_value::<timeline::OverlayRequest>(sent).unwrap()
            })
            .collect();
        timeline::TimelineRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "whole.mp4".into(),
            codec: Default::default(),
            clips: t
                .items
                .iter()
                .filter(|i| !i.is_picture())
                .map(|i| {
                    let c = clip(&i.key);
                    video::ClipRequest {
                        path: c.0.clone(),
                        clip: c.1.clone(),
                        edit: i.edit(&ClipEdit::default()),
                    }
                })
                .collect(),
            pictures: t
                .items
                .iter()
                .filter(|i| i.is_picture())
                .map(|i| timeline::PictureRequest {
                    key: i.key.clone(),
                    path: file(&i.key).to_path_buf(),
                })
                .collect(),
            audio: t
                .audio
                .iter()
                .map(|s| {
                    let c = clip(&s.key);
                    video::ClipRequest {
                        path: c.0.clone(),
                        clip: c.1.clone(),
                        edit: ClipEdit::default(),
                    }
                })
                .collect(),
            timeline: t,
            overlays,
        }
    }

    /// An export no one follows any more (the api cancelled it, closing its connection) stops at its next frames
    /// rather than running to the end: the GPU and ffmpeg freed at once.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn an_export_given_up_stops() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=3",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let t = timeline_of(
            json!([{ "key": red.1.key, "in_s": 0, "out_s": 3 }]),
            json!([]),
        );
        let req = request_of(t, &[&red], &[]);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        drop(rx);
        let outbox = tmp.path().join("outbox");
        let err = timeline::export(&kit, &req, &outbox, &tx).unwrap_err();
        assert_eq!(format!("{err:#}"), timeline::CANCELLED);
        assert!(
            !outbox
                .join("0123456789abcdef0123456789abcdef/whole.mp4")
                .exists()
        );
    }

    /// A timeline of 256 × 144 at 24 fps, its storyline `items` and its `overlays` as the phone writes them.
    #[cfg(feature = "video-editor")]
    fn timeline_of(
        items: serde_json::Value,
        overlays: serde_json::Value,
    ) -> tonality_video::timeline::Timeline {
        let mut t = tonality_video::timeline::Timeline::create("Lanes", 1);
        (t.width, t.height, t.fps_num) = (256, 144, 24);
        t.items = serde_json::from_value(items).unwrap();
        if overlays.as_array().is_some_and(|o| !o.is_empty()) {
            t.other.insert("overlays".into(), overlays);
        }
        t
    }

    /// A film's length, in seconds, as ffprobe gives it.
    #[cfg(feature = "video-editor")]
    fn film_length(film: &std::path::Path) -> f64 {
        String::from_utf8_lossy(
            &std::process::Command::new(tonality_video::ffmpeg::probe_program())
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "csv=p=0",
                ])
                .arg(film)
                .output()
                .unwrap()
                .stdout,
        )
        .trim()
        .parse()
        .unwrap()
    }

    /// A white PNG of 64 × 36 at `path`: a picture of the frame's shape.
    #[cfg(feature = "video-editor")]
    fn white_png(path: &std::path::Path) {
        write_png(path, (64, 36), png::ColorType::Rgb, &[255; 64 * 36 * 3]);
    }

    /// The pixel at (`x`, `y`) of frame `n` of 256 × 144 RGB frames.
    #[cfg(feature = "video-editor")]
    fn pixel(frames: &[u8], n: usize, x: usize, y: usize) -> [u8; 3] {
        let i = n * 256 * 144 * 3 + (y * 256 + x) * 3;
        [frames[i], frames[i + 1], frames[i + 2]]
    }

    /// Module `video-editor`: a lane clip at its own speed, and with its sound apart (the owner, 2026-12-17: a clip
    /// keeps both when it moves onto a lane; the phone's `aSpedClipWithItsSoundApartMovesOntoALaneAndBack`). Over a
    /// silent red storyline of 3 s, the clip whose frames say their numbers, 4 s of it at 2× on lane 0 from 0.5 s,
    /// over the whole frame: it covers 2 s, frames 12 to 59, each the clip's frame at its time (every other one),
    /// the red before and after; its sound at its pitch and half as long, the clip's 440 Hz from 0.5 s, its 880 Hz
    /// from 1.5 s, silence from 2.5 s. With `sound_apart`, the same picture, silent, while its sound laid in the
    /// timeline's `audio` (moved to 1.5 s) is heard there, at its speed.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_lane_clip_plays_at_its_speed_and_its_sound_apart_from_the_audio() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=3",
            false,
        );
        let counting = counting_clip(tmp.path(), 4);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let items = json!([{ "key": red.1.key, "in_s": 0, "out_s": 3 }]);
        let lane = |extra: serde_json::Value| {
            let mut o = json!({ "id": "o", "key": counting.1.key, "in_s": 0, "out_s": 4, "at_s": 0.5, "lane": 0,
                                "speed": 2 });
            o.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!([o])
        };
        let sped = timeline_of(items.clone(), lane(json!({})));
        assert_eq!(
            sped.length_frames(),
            72,
            "the storyline's 3 s: the clip ends at 2.5 s"
        );
        let film = export_whole(
            &kit,
            &tmp.path().join("outbox-sped"),
            sped,
            &[&red, &counting],
            &[],
        );
        assert!((film_length(&film) - 3.0).abs() < 0.06);
        let frames = rgb_frames(&film);
        assert_eq!(frames.len(), 256 * 144 * 3 * 72);
        // The number a frame says (its blocks' green, in the middle of their height), and the storyline's red.
        let number = |f: &[u8], n: usize| -> usize {
            (0..8)
                .filter(|&b| pixel(f, n, b * 32 + 16, 72)[1] > 100)
                .map(|b| 1 << b)
                .sum()
        };
        let red_at = |f: &[u8], n: usize| {
            let p = pixel(f, n, 128, 72);
            p[0] > 100 && p[1] < 40
        };
        let wrong: Vec<(usize, usize, usize)> = (12..60)
            .map(|n| (n, number(&frames, n), 2 * (n - 12)))
            .filter(|(_, got, want)| got != want)
            .collect();
        assert!(
            wrong.is_empty(),
            "(film frame, clip frame shown, expected): {wrong:?}"
        );
        for n in [0, 11, 60, 71] {
            assert!(
                red_at(&frames, n),
                "the storyline at frame {n}: {:?}",
                pixel(&frames, n, 128, 72)
            );
        }
        // Its sound at its speed: the clip's two halves where they fall, at their pitch; silence before and after.
        let pcm = film_pcm(&film);
        let at = |s: f64| (s * 48000.0) as usize;
        let pitch = |pcm: &[f32], from: f64, to: f64| {
            pcm[at(from)..at(to)]
                .windows(2)
                .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
                .count() as f64
                / 2.0
                / (to - from)
        };
        let level = |pcm: &[f32], from: f64, to: f64| {
            let s = &pcm[at(from)..at(to)];
            10.0 * (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64)
                .max(1e-20)
                .log10()
        };
        let (low, high) = (pitch(&pcm, 0.6, 1.4), pitch(&pcm, 1.6, 2.4));
        assert!((low - 440.0).abs() < 13.0, "its first half at 2×: {low} Hz");
        assert!(
            (high - 880.0).abs() < 26.0,
            "its second half at 2×: {high} Hz"
        );
        let (before, during, after) = (
            level(&pcm, 0.05, 0.45),
            level(&pcm, 0.6, 2.4),
            level(&pcm, 2.6, 2.95),
        );
        assert!(during > -40.0, "heard while it lies there: {during} dB");
        assert!(
            before < -80.0 && after < -80.0,
            "silence before it and after its 2 s: {before} dB, {after} dB"
        );

        // Its sound apart: the overlay silent, its sound from the timeline's `audio`, moved to 1.5 s.
        let mut apart = timeline_of(items, lane(json!({ "sound_apart": true })));
        apart.audio = serde_json::from_value(json!([
            { "key": counting.1.key, "in_s": 0, "out_s": 3, "at_s": 1.5, "speed": 2 }
        ]))
        .unwrap();
        let film = export_whole(
            &kit,
            &tmp.path().join("outbox-apart"),
            apart,
            &[&red, &counting],
            &[],
        );
        assert!(rgb_frames(&film) == frames, "the same picture");
        let pcm = film_pcm(&film);
        let (silent, heard) = (level(&pcm, 0.55, 1.45), level(&pcm, 1.6, 2.9));
        assert!(
            silent < -80.0,
            "the lane clip silent where its sound is apart: {silent} dB"
        );
        assert!(
            heard > -40.0,
            "its sound heard from the audio row: {heard} dB"
        );
        let (low, high) = (pitch(&pcm, 1.6, 2.4), pitch(&pcm, 2.55, 2.95));
        assert!(
            (low - 440.0).abs() < 13.0,
            "the row's first half at 2×: {low} Hz"
        );
        assert!(
            (high - 880.0).abs() < 30.0,
            "its second half at 2×: {high} Hz"
        );
    }

    /// Module `video-editor`: the timeline runs to its last frame, whatever holds it (the owner, 2026-12-17; the
    /// phone's `aPictureAfterTheStorylinesEndIsPartOfTheTimeline`). A grey storyline of 2 s and a white picture
    /// overlay from 2.5 s for a second: the film is 3.5 s long, black between the storyline's end and the picture,
    /// the picture showing for its second.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_picture_after_the_storylines_end_is_part_of_the_timeline() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let grey = hlg_clip(
            tmp.path(),
            "grey.mp4",
            "color=c=gray:s=320x180:r=24:d=2",
            false,
        );
        let png = tmp.path().join("white.png");
        white_png(&png);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let t = timeline_of(
            json!([{ "key": grey.1.key, "in_s": 0, "out_s": 2 }]),
            json!([{ "id": "p", "kind": "picture", "key": "white", "in_s": 0, "out_s": 1, "at_s": 2.5,
                     "lane": 0 }]),
        );
        assert_eq!(t.length(), 3.5);
        let film = export_whole(
            &kit,
            &tmp.path().join("cache/outbox"),
            t,
            &[&grey],
            &[("white", &png)],
        );
        let length = film_length(&film);
        assert!((length - 3.5).abs() < 0.06, "the export lasts {length} s");
        let frames = rgb_frames(&film);
        assert_eq!(frames.len(), 256 * 144 * 3 * 84, "3.5 s at 24 fps");
        let grey_px = pixel(&frames, 24, 128, 72);
        assert!(
            grey_px.iter().all(|&v| (60..200).contains(&v)),
            "the storyline: {grey_px:?}"
        );
        for (x, y) in [(128, 72), (20, 20), (240, 130)] {
            let between = pixel(&frames, 53, x, y);
            assert!(
                between.iter().all(|&v| v < 12),
                "after the storyline, before the picture, black: {between:?}"
            );
            let picture = pixel(&frames, 72, x, y);
            assert!(picture.iter().all(|&v| v > 150), "the picture: {picture:?}");
        }
    }

    /// Module `video-editor`: a lane under the storyline and a picture in it (the owner, 2026-12-17; the phone's
    /// `aLaneUnderTheStorylineAndAPictureInIt`). A red storyline clip of 2 s at half its size, with its sound, then a
    /// white picture in the storyline for a second; a green clip on lane −1 from the start for 2 s. The green shows
    /// around the smaller red clip, the red over it in the middle; the picture shows for its stretch, filling the
    /// frame (its shape), and is silent.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_lane_under_the_storyline_and_a_picture_in_it() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=2",
            true,
        );
        let green = hlg_clip(
            tmp.path(),
            "green.mp4",
            "color=c=lime:s=320x180:r=24:d=2",
            false,
        );
        let png = tmp.path().join("white.png");
        white_png(&png);
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let t = timeline_of(
            json!([
                { "key": red.1.key, "in_s": 0, "out_s": 2, "transform": { "scale": 0.5 } },
                { "kind": "picture", "key": "white", "in_s": 0, "out_s": 1 }
            ]),
            json!([{ "id": "under", "key": green.1.key, "in_s": 0, "out_s": 2, "at_s": 0, "lane": -1 }]),
        );
        assert_eq!(t.length(), 3.0);
        let film = export_whole(
            &kit,
            &tmp.path().join("cache/outbox"),
            t,
            &[&red, &green],
            &[("white", &png)],
        );
        let frames = rgb_frames(&film);
        assert_eq!(
            frames.len(),
            256 * 144 * 3 * 72,
            "2 s of the clip, 1 of the picture"
        );
        let red_px = |p: [u8; 3]| p[0] > 100 && p[1] < 60 && p[2] < 60;
        let green_px = |p: [u8; 3]| p[1] > 100 && p[0] < 60 && p[2] < 60;
        // The red clip at half its size: x 64 to 192, y 36 to 108; the green around it.
        for n in [0, 24, 47] {
            for (x, y) in [(128, 72), (80, 50), (176, 96)] {
                let p = pixel(&frames, n, x, y);
                assert!(red_px(p), "frame {n}: the storyline at ({x}, {y}): {p:?}");
            }
            for (x, y) in [(20, 72), (128, 10), (240, 130), (40, 72)] {
                let p = pixel(&frames, n, x, y);
                assert!(
                    green_px(p),
                    "frame {n}: the lane under it at ({x}, {y}): {p:?}"
                );
            }
        }
        for n in [48, 60, 71] {
            for (x, y) in [(128, 72), (10, 10), (245, 135)] {
                let p = pixel(&frames, n, x, y);
                assert!(
                    p.iter().all(|&v| v > 150),
                    "frame {n}: the picture in the storyline at ({x}, {y}): {p:?}"
                );
            }
        }
        // The clip's sound while it plays (its tone's first second); none while the picture shows.
        let pcm = film_pcm(&film);
        let level = |from: f64, to: f64| {
            let s = &pcm[(from * 48000.0) as usize..(to * 48000.0) as usize];
            10.0 * (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64)
                .max(1e-20)
                .log10()
        };
        let (heard, picture) = (level(0.1, 0.9), level(2.1, 2.9));
        assert!(heard > -40.0, "the clip's sound: {heard} dB");
        assert!(picture < -80.0, "the picture is silent: {picture} dB");
    }

    /// Module `video-editor`: the layers of a stretch are stacked as the phone stacks them, bottom first over black:
    /// lane −2, lane −1, the storyline, lane 0. A blue clip over all the frame on lane −2; a green one at three
    /// quarters of its size on lane −1; the red storyline at half its size; a white one at a quarter of its size on
    /// lane 0. From the middle out: white, red, green, blue.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn the_lanes_under_the_storyline_lie_beneath_it_the_farthest_first() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let clip = |name: &str, colour: &str| {
            hlg_clip(
                tmp.path(),
                name,
                &format!("color=c={colour}:s=320x180:r=24:d=1"),
                false,
            )
        };
        let (red, green, blue, white) = (
            clip("red.mp4", "red"),
            clip("green.mp4", "lime"),
            clip("blue.mp4", "blue"),
            clip("white.mp4", "white"),
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        // Written out of order: drawn by lane.
        let t = timeline_of(
            json!([{ "key": red.1.key, "in_s": 0, "out_s": 1, "transform": { "scale": 0.5 } }]),
            json!([
                { "id": "w", "key": white.1.key, "out_s": 1, "lane": 0, "transform": { "scale": 0.25 } },
                { "id": "g", "key": green.1.key, "out_s": 1, "lane": -1, "transform": { "scale": 0.75 } },
                { "id": "b", "key": blue.1.key, "out_s": 1, "lane": -2 }
            ]),
        );
        let film = export_whole(
            &kit,
            &tmp.path().join("cache/outbox"),
            t,
            &[&red, &green, &blue, &white],
            &[],
        );
        let frames = rgb_frames(&film);
        assert_eq!(frames.len(), 256 * 144 * 3 * 24);
        type Look = fn([u8; 3]) -> bool;
        let looks: [(&str, (usize, usize), Look); 5] = [
            // White: x 96 to 160, y 54 to 90.
            ("white", (128, 72), |p| p.iter().all(|&v| v > 150)),
            // Red: x 64 to 192, y 36 to 108.
            ("red", (80, 72), |p| p[0] > 100 && p[1] < 60 && p[2] < 60),
            // Green: x 32 to 224, y 18 to 126.
            ("green", (44, 72), |p| p[1] > 100 && p[0] < 60 && p[2] < 60),
            ("blue", (12, 72), |p| p[2] > 100 && p[0] < 60 && p[1] < 60),
            ("blue", (128, 8), |p| p[2] > 100 && p[0] < 60 && p[1] < 60),
        ];
        for n in [0, 12, 23] {
            for (what, (x, y), ok) in looks {
                let p = pixel(&frames, n, x, y);
                assert!(ok(p), "frame {n}: {what} at ({x}, {y}): {p:?}");
            }
        }
    }

    /// Module `video-editor`: a clip on a lane under the storyline shows through the storyline's fade, as the phone
    /// lays the storyline's layer at its fade's opacity over what is under it. A red storyline clip of 2 s fading in
    /// over its first second over a green one on lane −1: green at the first frame, both half way in, red once in.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_lane_under_the_storyline_shows_through_its_fade() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let red = hlg_clip(
            tmp.path(),
            "red.mp4",
            "color=c=red:s=320x180:r=24:d=2",
            false,
        );
        let green = hlg_clip(
            tmp.path(),
            "green.mp4",
            "color=c=lime:s=320x180:r=24:d=2",
            false,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let t = timeline_of(
            json!([{ "key": red.1.key, "in_s": 0, "out_s": 2, "fade_in": 1 }]),
            json!([{ "id": "under", "key": green.1.key, "out_s": 2, "lane": -1 }]),
        );
        let film = export_whole(
            &kit,
            &tmp.path().join("cache/outbox"),
            t,
            &[&red, &green],
            &[],
        );
        let frames = rgb_frames(&film);
        assert_eq!(frames.len(), 256 * 144 * 3 * 48);
        let (first, half, full) = (
            pixel(&frames, 0, 128, 72),
            pixel(&frames, 12, 128, 72),
            pixel(&frames, 36, 128, 72),
        );
        assert!(
            first[1] > 100 && first[0] < 40,
            "the lane under it at the fade's first frame: {first:?}"
        );
        assert!(
            half[0] > 90 && half[1] > 90 && half[2] < 60,
            "half way in, both: {half:?}"
        );
        assert!(full[0] > 100 && full[1] < 40, "red once in: {full:?}");
    }

    /// Module `video-editor`: a separated sound past the storyline's end is heard there (the owner, 2026-12-17),
    /// the timeline lasting until it ends: a silent grey storyline of a second, a tone's sound laid from 0.5 s for
    /// its second. Silence first, the tone from 0.5 s to 1.5 s, past the storyline; the film 1.5 s long, its picture
    /// black after the storyline.
    #[cfg(feature = "video-editor")]
    #[tokio::test]
    async fn a_sound_past_the_storylines_end_is_heard_there() {
        use serde_json::json;
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let grey = hlg_clip(
            tmp.path(),
            "grey.mp4",
            "color=c=gray:s=320x180:r=24:d=1",
            false,
        );
        let tone = hlg_clip(
            tmp.path(),
            "tone.mp4",
            "color=c=white:s=320x180:r=24:d=1",
            true,
        );
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let mut t = timeline_of(
            json!([{ "key": grey.1.key, "in_s": 0, "out_s": 1 }]),
            json!([]),
        );
        t.audio = serde_json::from_value(
            json!([{ "id": "s", "key": tone.1.key, "in_s": 0, "out_s": 1, "at_s": 0.5 }]),
        )
        .unwrap();
        assert_eq!(t.length_frames(), 36);
        let film = export_whole(
            &kit,
            &tmp.path().join("cache/outbox"),
            t,
            &[&grey, &tone],
            &[],
        );
        let length = film_length(&film);
        assert!(
            (length - 1.5).abs() < 0.06,
            "to the sound's end: {length} s"
        );
        let frames = rgb_frames(&film);
        assert_eq!(frames.len(), 256 * 144 * 3 * 36);
        let past = pixel(&frames, 30, 128, 72);
        assert!(
            past.iter().all(|&v| v < 12),
            "black past the storyline: {past:?}"
        );
        let pcm = film_pcm(&film);
        let level = |from: f64, to: f64| {
            let s = &pcm[(from * 48000.0) as usize..(to * 48000.0) as usize];
            10.0 * (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64)
                .max(1e-20)
                .log10()
        };
        let (before, within, past) = (level(0.05, 0.45), level(0.6, 0.95), level(1.05, 1.45));
        assert!(before < -80.0, "silence before it: {before} dB");
        assert!(within > -40.0, "heard within the storyline: {within} dB");
        assert!(past > -40.0, "heard past the storyline's end: {past} dB");
    }

    /// Module `video`, a take from the phone: its mosaic (named `.mosaic`, as the phone names it) developed at full
    /// and at half size into 10-bit HLG AV1 films beside it, of the develop's sizes and the take's length.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn a_take_from_the_phone_develops_beside_its_mosaic() {
        use tonality_capture::{ffmpeg::Tools, synth, take};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        // The mosaic is HEVC, as the phone's: x265 makes it here, where ffmpeg has it (the dev image's).
        let encoders = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-encoders"])
            .output()
            .unwrap();
        if !String::from_utf8_lossy(&encoders.stdout).contains("libx265") {
            return eprintln!("skipping: no x265 to make a take with");
        }
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("2026/2026-12-14/take-01");
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let tools = Tools::find(None).unwrap();
        let scene = synth::Scene::new(256, 192);
        let layout = scene.layout(30, false);
        synth::write_take(
            &kit.gpu,
            &tools,
            &folder,
            &scene,
            &layout,
            12,
            synth::Rate::Mbit(20.0),
            0,
        )
        .unwrap();
        let mosaic = "20261214-120000.mosaic";
        std::fs::rename(folder.join(take::MOVIE_NAME), folder.join(mosaic)).unwrap();
        let mut written = take::MosaicLayout::read(&folder).unwrap();
        written.movie = Some(mosaic.into());
        std::fs::write(
            folder.join(take::LAYOUT_NAME),
            serde_json::to_vec(&written).unwrap(),
        )
        .unwrap();

        let mut cases = vec![
            ("full", "developed.mp4", [248, 184], "av1"),
            ("half", "developed-half.mp4", [128, 96], "av1"),
        ];
        // With module `video-formats` and a GPU encoder: HEVC in a QuickTime movie, as the phone writes.
        if tonality_video::ffmpeg::hevc().is_some() {
            cases.push(("full", "developed.mov", [248, 184], "hevc"));
        } else {
            eprintln!("not developing to HEVC: no GPU encoder or no module video-formats");
        }
        for (size, file, want, codec) in cases {
            let req = video::DevelopRequest {
                take: folder.clone(),
                size: size.into(),
                file_name: file.into(),
                force: false,
                out: None,
            };
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let k2 = kit.clone();
            let done = tokio::task::spawn_blocking(move || video::develop(&k2, &req, &tx))
                .await
                .unwrap()
                .unwrap();
            let export::Progress::Done {
                width,
                height,
                bytes,
                ..
            } = done
            else {
                panic!("{size}: {done:?}")
            };
            assert_eq!([width, height], want, "{size}");
            let film = folder.join(file);
            assert_eq!(std::fs::metadata(&film).unwrap().len(), bytes);
            let clip = tonality_video::media::probe(
                &film,
                0,
                file,
                tonality_video::media::key(&film).unwrap(),
            )
            .unwrap();
            assert_eq!(
                (clip.codec.as_str(), clip.bits, clip.colour),
                (codec, 10, tonality_video::media::Colour::Hlg),
                "{file}"
            );
            assert_eq!([clip.width, clip.height], want, "{size}");
            assert!(
                (clip.duration - 12.0 / 30.0).abs() < 0.05,
                "{size}: {} s",
                clip.duration
            );
        }
        // A develop doesn't write over a film already there, unless asked.
        let again = video::DevelopRequest {
            take: folder.clone(),
            size: "half".into(),
            file_name: "developed-half.mp4".into(),
            force: false,
            out: None,
        };
        let kit2 = kit.clone();
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let before = std::fs::metadata(folder.join("developed-half.mp4"))
            .unwrap()
            .modified()
            .unwrap();
        let done = tokio::task::spawn_blocking(move || video::develop(&kit, &again, &tx))
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(
                done,
                export::Progress::Done {
                    width: 128,
                    height: 96,
                    ..
                }
            ),
            "{done:?}"
        );
        let after = std::fs::metadata(folder.join("developed-half.mp4"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(before, after);
        // Written elsewhere (a film sent on to Immich): there, and nothing new in the take.
        let elsewhere = tmp.path().join("staged/developed-half.mp4");
        std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
        let listed = |d: &std::path::Path| {
            let mut v: Vec<_> = std::fs::read_dir(d)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            v.sort();
            v
        };
        let in_take = listed(&folder);
        let out = video::DevelopRequest {
            take: folder.clone(),
            size: "half".into(),
            file_name: "developed-half.mp4".into(),
            force: true,
            out: Some(elsewhere.clone()),
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let done = tokio::task::spawn_blocking(move || video::develop(&kit2, &out, &tx))
            .await
            .unwrap()
            .unwrap();
        assert!(
            matches!(done, export::Progress::Done { width: 128, .. }),
            "{done:?}"
        );
        assert!(std::fs::metadata(&elsewhere).unwrap().len() > 0);
        assert_eq!(listed(&folder), in_take);
    }

    /// Module `video-formats`: Apple Log 2 footage (Apple Wide Gamut) renders, into HEVC on the GPU in a QuickTime
    /// movie, HLG BT.2020 and tagged `hvc1`, with its sound; without a GPU encoder, HEVC is refused, not made AV1.
    #[cfg(feature = "video-formats")]
    #[tokio::test]
    async fn apple_log_renders_into_hevc() {
        use tonality_video::ffmpeg::{Codec, hevc};
        use tonality_video::media::{self, Colour};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("log.mp4");
        // Apple Log's grey card (0.488 of the signal), and a tone: the clip is taken for Apple Log 2 below, as the
        // `logs` atom a phone writes would have it.
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("color=c=0x7d7d7d:size=320x180:rate=30:duration=1")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
            .args(["-vf", "format=yuv420p10le"])
            .args([
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let mut clip = media::probe(&src, 0, "log.mp4", media::key(&src).unwrap()).unwrap();
        clip.colour = Colour::AppleLog2;
        assert!(clip.colour.renderable());
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let req = video::RenderRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "log-edit.mov".into(),
            codec: Codec::Hevc,
            clip: video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit: Default::default(),
            },
        };
        if hevc().is_none() {
            assert!(video::refuse_codec(Codec::Hevc).is_some());
            return eprintln!("skipping the HEVC render: no GPU encoder here");
        }
        let outbox = tmp.path().join("cache/outbox");
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let (k2, o2) = (kit.clone(), outbox.clone());
        let done = tokio::task::spawn_blocking(move || video::render(&k2, &req, &o2, &tx))
            .await
            .unwrap()
            .unwrap();
        let export::Progress::Done { width, height, .. } = done else {
            panic!("{done:?}")
        };
        assert_eq!((width, height), (320, 180));
        let film = outbox.join("0123456789abcdef0123456789abcdef/log-edit.mov");
        let probed = media::probe(&film, 0, "f", "k".into()).unwrap();
        assert_eq!(
            (
                probed.codec.as_str(),
                probed.codec_tag.as_str(),
                probed.bits,
                probed.colour,
                probed.has_audio
            ),
            ("hevc", "hvc1", 10, Colour::Hlg, true)
        );
        assert!((probed.duration - 1.0).abs() < 0.1, "{}", probed.duration);
    }

    /// Module `video`: a clip's graded preview is the whole film, turned and graded as its render, an HLG AV1 film at
    /// the proxy's size with its sound; its name changes with the grade and the turn, not with the in and out or the
    /// level, which the page applies as it plays.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn a_graded_preview_is_the_whole_clip_through_its_grade() {
        use tonality_video::edit::ClipEdit;
        use tonality_video::media::{self, Colour};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("clip.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=2")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args([
                "-vf",
                &format!(
                    "format=yuv420p10le,setparams={}",
                    Colour::Hlg.tags(false).unwrap()
                ),
            ])
            .args([
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, "clip.mp4", media::key(&src).unwrap()).unwrap();
        let mut grade = tonality_color::EditParams::default();
        grade.exposure.ev = 0.5;
        let edit = ClipEdit {
            in_s: 0.5,
            out_s: Some(1.5),
            turns: 1,
            volume_db: -6.0,
            grade: Some(grade.clone()),
            ..Default::default()
        };
        let named = video::graded_version(&clip.key, &edit);
        let cut = ClipEdit {
            in_s: 0.0,
            out_s: None,
            volume_db: 0.0,
            muted: true,
            ..edit.clone()
        };
        assert_eq!(
            video::graded_version(&clip.key, &cut),
            named,
            "the in and out, level and mute make no new one"
        );
        let mut brighter = edit.clone();
        brighter.grade.as_mut().unwrap().exposure.ev = 1.0;
        assert_ne!(
            video::graded_version(&clip.key, &brighter),
            named,
            "a new grade does"
        );
        let turned = ClipEdit {
            turns: 2,
            ..edit.clone()
        };
        assert_ne!(
            video::graded_version(&clip.key, &turned),
            named,
            "so does a turn"
        );
        // An identity grade is none (PEER S-73): named as the edit without it, which the api answers has none.
        let plain = ClipEdit {
            grade: None,
            ..turned.clone()
        };
        let identity = ClipEdit {
            grade: Some(tonality_color::EditParams {
                process_version: 12,
                ..Default::default()
            }),
            ..turned.clone()
        };
        assert_eq!(
            video::graded_version(&clip.key, &identity),
            video::graded_version(&clip.key, &plain),
            "an identity grade is as it came"
        );

        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let req = video::ClipRequest {
            path: src.clone(),
            clip: clip.clone(),
            edit,
        };
        let out = tmp.path().join("graded.mp4");
        let o2 = out.clone();
        let gpu = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
        let told = std::sync::Arc::new(std::sync::Mutex::new(0.0f64));
        let t2 = told.clone();
        tokio::task::spawn_blocking(move || {
            video::graded(&kit, &req, &o2, &gpu, |p| *t2.lock().unwrap() = p)
        })
        .await
        .unwrap()
        .unwrap();
        assert!(*told.lock().unwrap() > 0.5, "its progress was told");
        let probed = media::probe(&out, 0, "f", "k".into()).unwrap();
        assert_eq!(
            (
                probed.codec.as_str(),
                probed.colour,
                probed.width,
                probed.height,
                probed.has_audio
            ),
            ("av1", Colour::Hlg, 180, 320, true)
        );
        assert!(
            (probed.duration - 2.0).abs() < 0.1,
            "the whole film: {}",
            probed.duration
        );
    }

    /// Module `video`, end to end on a clip ffmpeg makes: a graded render, turned and cut, is an HLG film of the
    /// turned size and the cut's length with its sound; its poster is a JPEG; a grade with depth effects is refused.
    #[cfg(feature = "video")]
    #[tokio::test]
    async fn a_clip_renders_through_its_grade() {
        use tonality_video::edit::ClipEdit;
        use tonality_video::media::{self, Colour};
        if !tonality_video::ffmpeg::available() {
            return eprintln!("skipping: no ffmpeg with SVT-AV1");
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("clip.mp4");
        let made = std::process::Command::new(tonality_video::ffmpeg::program())
            .args(["-hide_banner", "-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=2")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args([
                "-vf",
                &format!(
                    "format=yuv420p10le,setparams={}",
                    Colour::Hlg.tags(false).unwrap()
                ),
            ])
            .args([
                "-c:v",
                "libsvtav1",
                "-preset",
                "12",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .env("SVT_LOG", "1")
            .status()
            .unwrap();
        assert!(made.success());
        let clip = media::probe(&src, 0, "clip.mp4", media::key(&src).unwrap()).unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let mut grade = tonality_color::EditParams::default();
        grade.exposure.ev = 0.5;
        grade.saturation = 30.0;
        let edit = ClipEdit {
            in_s: 0.5,
            out_s: Some(1.5),
            turns: 1,
            grade: Some(grade.clone()),
            ..Default::default()
        };
        let req = video::RenderRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            file_name: "clip-graded.mp4".into(),
            codec: Default::default(),
            clip: video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit: edit.clone(),
            },
        };
        let outbox = tmp.path().join("cache/outbox");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (k2, o2) = (kit.clone(), outbox.clone());
        let done = tokio::task::spawn_blocking(move || video::render(&k2, &req, &o2, &tx))
            .await
            .unwrap()
            .unwrap();
        let mut stages = 0;
        while rx.try_recv().is_ok() {
            stages += 1;
        }
        assert!(stages >= 3, "progress was reported ({stages})");
        let export::Progress::Done { width, height, .. } = done else {
            panic!("{done:?}")
        };
        assert_eq!((width, height), (180, 320));
        let film = outbox.join("0123456789abcdef0123456789abcdef/clip-graded.mp4");
        let probed = media::probe(&film, 0, "f", "k".into()).unwrap();
        assert_eq!(
            (probed.colour, probed.width, probed.height, probed.has_audio),
            (Colour::Hlg, 180, 320, true)
        );
        assert!((probed.duration - 1.0).abs() < 0.1, "{}", probed.duration);

        // The grade's still: the frame turned, not graded, the light a render develops, as a PQ PNG that decodes
        // back to that light.
        let out = tmp.path().join("still.png");
        let still = video::StillRequest {
            clip: video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit: edit.clone(),
            },
            at: 0.5,
            out: out.clone(),
        };
        let k3 = kit.clone();
        let size = tokio::task::spawn_blocking(move || video::still(&k3, &still))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(size, [180, 320]);
        let space = tonality_raw::decoded::png_cicp_space(&out);
        assert_eq!(space, Some(tonality_raw::SourceSpace::Rec2100Pq));
        let kept = tonality_raw::decoded::decode(&out, 0, space.unwrap()).unwrap();
        let turned = ClipEdit {
            turns: 1,
            ..Default::default()
        };
        let frame =
            tonality_video::ffmpeg::FrameReader::frame_at(&src, &clip, &turned, 0.5, size).unwrap();
        let params = video::params_for(&clip).unwrap();
        let seen = kit
            .video
            .to_linear(&kit.gpu, &frame, size, &params)
            .unwrap();
        let seen = tonality_engine::read_rgba16(&kit.gpu, &seen).unwrap();
        let (mut worst, mut sum) = (0f32, 0f32);
        for (a, b) in kept
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(seen.data.as_chunks::<4>().0)
        {
            for i in 0..3 {
                let d = (a[i] - b[i]).abs() / (b[i].abs() + 0.01);
                worst = worst.max(d);
                sum += d;
            }
        }
        let mean = sum / (kept.rgba.len() / 4 * 3) as f32;
        assert!(
            mean < 2e-3 && worst < 2e-2,
            "the still is the render's light: mean {mean}, worst {worst}"
        );

        let poster = video::PosterRequest {
            clip: video::ClipRequest {
                path: src.clone(),
                clip: clip.clone(),
                edit,
            },
            at: None,
            long_edge: 160,
        };
        let jpeg = tokio::task::spawn_blocking(move || video::poster(&kit, &poster))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&jpeg[..2], &[0xff, 0xd8]);

        grade.haze = 20.0;
        assert!(
            video::missing(&grade).contains(&tonality_color::needs::Need::Module {
                name: "depth".into()
            }),
            "depth effects are not in a video grade, whatever the build"
        );
    }

    /// The waste this was written for: opening one photo fans out into four requests that all want the same
    /// decode, and two of them used to run it at once — every photo in this server's logs was decoded twice,
    /// ~5 s apiece for a 12 Mpx HEIC. Different photos still decode in parallel.
    #[tokio::test]
    async fn one_decode_per_asset_at_a_time() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().to_path_buf()).unwrap();
        let wait = Duration::from_millis(100);

        let held = w.decode_guard("aaa").await;
        assert!(
            tokio::time::timeout(wait, w.decode_guard("bbb"))
                .await
                .is_ok(),
            "a different photo shouldn't wait"
        );
        assert!(
            tokio::time::timeout(wait, w.decode_guard("aaa"))
                .await
                .is_err(),
            "the same photo should wait"
        );
        drop(held);
        assert!(
            tokio::time::timeout(wait, w.decode_guard("aaa"))
                .await
                .is_ok(),
            "and go ahead once the first decode is done"
        );
    }

    /// What went wrong on the real server: 0.2.1 stopped rotating a HEIC twice, and every proxy decoded
    /// before it stayed on disk and upside down, because the file name only carried `ProcessVersion` — which
    /// that fix had no reason to change. A cached file from an earlier generation must be unreachable, and
    /// then swept, rather than answering for pixels this code would not have produced.
    #[test]
    fn an_earlier_ingest_generation_is_unreachable_and_swept() {
        let tmp = tempfile::tempdir().unwrap();
        let key = "a".repeat(40);
        let (proxies, focus) = (tmp.path().join("proxies"), tmp.path().join("focus"));
        std::fs::create_dir_all(&proxies).unwrap();
        std::fs::create_dir_all(&focus).unwrap();
        // How the files were named before ingest had a generation of its own.
        let old = proxies.join(format!("{key}-pv{PROCESS_VERSION}-2560.f16"));
        let older = focus.join(format!("{key}-pv{PROCESS_VERSION}-g1-768.png"));
        // A proxy without the file's tone map, from the generation before.
        let plain = proxies.join(format!(
            "{key}-plain-pv{PROCESS_VERSION}-g{}-2560.f16",
            INGEST_GENERATION - 1
        ));
        std::fs::write(&old, b"upside down").unwrap();
        std::fs::write(&older, b"upside down").unwrap();
        std::fs::write(&plain, b"stale").unwrap();

        let _turn = GPU_TURN.blocking_lock();
        let w = Worker::new(tmp.path().to_path_buf()).unwrap();
        assert_ne!(
            w.proxy_path(&key, 2560, true),
            old,
            "the current code must not look at the old name"
        );
        assert_ne!(w.focus_path(&key, 768, true), older);
        assert_ne!(w.proxy_path(&key, 2560, false), plain);
        assert_ne!(
            w.proxy_path(&key, 2560, true),
            w.proxy_path(&key, 2560, false),
            "with and without the file's tone map are two proxies"
        );
        assert!(
            !old.exists() && !older.exists() && !plain.exists(),
            "and Worker::new should have swept them"
        );
    }

    /// Re-ingesting an unchanged file must not hash it again, and a changed one must. Proved by swapping in
    /// different bytes of the same length with the old mtime put back: the cached key still answers, which
    /// only happens if the file wasn't read. Touching the mtime then brings the new key.
    #[tokio::test]
    async fn an_unchanged_file_is_not_hashed_again() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let photo = tmp.path().join("a.png");
        let png = |grey: u8| {
            let mut out = Vec::new();
            let mut enc = png::Encoder::new(&mut out, 1, 1);
            enc.set_color(png::ColorType::Grayscale);
            enc.write_header()
                .unwrap()
                .write_image_data(&[grey])
                .unwrap();
            out
        };
        std::fs::write(&photo, png(10)).unwrap();
        let first = w.ingest(photo.clone()).await.unwrap().asset_key;
        assert_eq!(first, tonality_xmp::sha1_file(&photo).unwrap());

        let modified = std::fs::metadata(&photo).unwrap().modified().unwrap();
        std::fs::write(&photo, png(200)).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&photo)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_eq!(
            w.ingest(photo.clone()).await.unwrap().asset_key,
            first,
            "same size and mtime: not re-hashed"
        );

        std::fs::File::options()
            .write(true)
            .open(&photo)
            .unwrap()
            .set_modified(modified + Duration::from_secs(1))
            .unwrap();
        let second = w.ingest(photo.clone()).await.unwrap().asset_key;
        assert_ne!(second, first, "a new mtime is a new file");
        assert_eq!(second, tonality_xmp::sha1_file(&photo).unwrap());
    }

    /// An import is read from its staging copy before it is filed, and the same bytes then arrive under their
    /// own name: the metadata takes the name of the path it was last read from, cached or not, rather than
    /// keeping the staging name the editor used to show.
    #[tokio::test]
    async fn the_same_bytes_under_another_name_take_that_name() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let mut png = Vec::new();
        let mut enc = png::Encoder::new(&mut png, 1, 1);
        enc.set_color(png::ColorType::Grayscale);
        enc.write_header().unwrap().write_image_data(&[10]).unwrap();
        let staged = tmp.path().join("138b8c5d1f1ed5a3-IMG_1.png");
        let filed = tmp.path().join("IMG_1.png");
        std::fs::write(&staged, &png).unwrap();
        std::fs::write(&filed, &png).unwrap();

        let first = w.ingest(staged).await.unwrap();
        assert_eq!(first.file_name, "138b8c5d1f1ed5a3-IMG_1.png");
        let again = w.ingest(filed).await.unwrap();
        assert_eq!(again.asset_key, first.asset_key, "the same photo");
        assert_eq!(again.file_name, "IMG_1.png");
        assert_eq!(
            w.cached_meta(&first.asset_key).await.unwrap().file_name,
            "IMG_1.png",
            "and the cached copy says so too"
        );
    }

    /// A proxy of a new size for the preview of an editor without WebGPU comes from the photo's open session, not the
    /// file: for a linear DNG, the size its decode would have and the same light within the half floats' rounding
    /// and a resampling's, kept apart from the decode's own proxies. The sessions are given up beyond their limit,
    /// the least recently used first.
    #[tokio::test]
    async fn a_new_size_is_made_from_the_photos_session() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        // A smooth gradient with a soft ripple: what resampling leaves alone.
        let (pw, ph) = (600u32, 400u32);
        let rgb: Vec<f32> = (0..pw * ph)
            .flat_map(|i| {
                let (x, y) = ((i % pw) as f32 / pw as f32, (i / pw) as f32 / ph as f32);
                let ripple = 0.05 * (x * 20.0).sin() * (y * 14.0).cos();
                [0.1 + 0.6 * x + ripple, 0.2 + 0.3 * y, 0.5 - 0.3 * x * y]
            })
            .collect();
        let color = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let path = tmp.path().join("gradient.dng");
        tonality_raw::dng_write::write(
            &path,
            pw,
            ph,
            &rgb,
            &tonality_raw::dng_write::DngMeta {
                make: "Test",
                model: "Gradient",
                software: "test",
                color: &color,
                orientation: 1,
                noise: None,
                linear_response_limit: Some(1.0),
            },
        )
        .unwrap();
        let key = w.ingest(path.clone()).await.unwrap().asset_key;
        let (w2, k, p) = (w.clone(), key.clone(), path.clone());
        let held = tokio::task::spawn_blocking(move || w2.open_session(&kit, &k, &p, true))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(held.decode, export::SourceDecode::LinearDng);
        for edge in [300, 256] {
            let ((sw, sh, made), focus) = w.preview_proxy(&key, edge, true).await.unwrap();
            assert!(
                focus.to_string_lossy().ends_with("-session.png"),
                "kept apart"
            );
            assert!(
                w.session_focus(&focus).await.is_some(),
                "its focus mask made when asked"
            );
            let (dw, dh, decoded) = w.proxy(&key, edge, true).await.unwrap();
            assert_eq!((sw, sh), (dw, dh), "at {edge}, the decode's size");
            let (a, b) = (
                tonality_engine::RgbaF32::from_f16_bytes(sw, sh, &made),
                tonality_engine::RgbaF32::from_f16_bytes(dw, dh, &decoded),
            );
            let worst = a
                .data
                .iter()
                .zip(&b.data)
                .map(|(x, y)| (x - y).abs())
                .fold(0f32, f32::max);
            assert!(worst < 0.01, "at {edge}, {worst} apart at most");
        }
        // What the worker says it holds and did: the one session, and the decode's own proxies from the file (a linear
        // DNG's are the decode's, not the session's).
        let said = w.sessions_of(&key);
        assert_eq!(said["held"].as_array().unwrap().len(), 1, "{said}");
        assert_eq!(said["held"][0]["toneMap"], true, "{said}");
        assert_eq!(said["decodes"]["sessions"], 1, "{said}");
        assert_eq!(said["decodes"]["proxies"], 2, "{said}");
        // Another two photos' sessions: the first is given up.
        for name in ["b", "c"] {
            let other = tmp.path().join(format!("{name}.dng"));
            std::fs::copy(&path, &other).unwrap();
            let k = format!("{key}{name}");
            let kit = w.gpu.clone().unwrap();
            let w2 = w.clone();
            tokio::task::spawn_blocking(move || w2.open_session(&kit, &k, &other, true))
                .await
                .unwrap()
                .unwrap();
        }
        assert!(
            w.session(&key, true).is_none(),
            "the least recently used goes"
        );
        assert!(w.sessions_of(&key)["held"].as_array().unwrap().is_empty());
        assert_eq!(w.sessions.lock().unwrap().len(), SESSION_LIMIT);
    }

    /// Upright as the editor with WebGPU runs it over its developed picture `img`, written out step by step as the
    /// browser takes them: `DevelopPass.luminance` (a `Float32Array` added to in its order, then divided),
    /// `ColorPacker.upright`'s JSON (each value rounded to four decimals as `Math.round` rounds, written as a number),
    /// that JSON read as the wasm reads its request, and `sc_upright`'s call.
    fn upright_as_the_browser(
        img: &tonality_engine::RgbaF32,
        geometry: &tonality_color::geometry::Geometry,
        mode: &str,
        focal: Option<f64>,
    ) -> Option<tonality_color::geometry::Geometry> {
        let (w, h) = (img.width as usize, img.height as usize);
        let k = ((w.max(h) as f64 / 800.0).ceil() as usize).max(1);
        let (lw, lh) = (w / k, h / k);
        let mut lum = vec![0f32; lw * lh];
        for y in 0..lh * k {
            for x in 0..lw * k {
                let i = (y * w + x) * 4;
                let (r, g, b) = (
                    img.data[i] as f64,
                    img.data[i + 1] as f64,
                    img.data[i + 2] as f64,
                );
                let at = (y / k) * lw + x / k;
                lum[at] = (lum[at] as f64 + (0.2126 * r + 0.7152 * g + 0.0722 * b)) as f32;
            }
        }
        for v in &mut lum {
            *v = (*v as f64 / (k * k) as f64) as f32;
        }
        let sent: Vec<f64> = lum
            .iter()
            .map(|&v| ((v as f64 * 1e4) + 0.5).floor() / 1e4)
            .collect();
        let json = serde_json::json!({
            "geometry": geometry,
            "size": [w, h],
            "lum": sent,
            "lumSize": [lw, lh],
            "mode": mode,
            "focal": focal,
        })
        .to_string();
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Asked {
            geometry: tonality_color::geometry::Geometry,
            size: [u32; 2],
            lum: Vec<f32>,
            lum_size: [u32; 2],
            mode: tonality_color::upright::Mode,
            focal: Option<f64>,
        }
        let asked: Asked = serde_json::from_str(&json).unwrap();
        tonality_color::upright::stand_up(
            &asked.geometry,
            asked.size,
            &asked.lum,
            asked.lum_size.map(|v| v as usize),
            asked.mode,
            asked.focal,
        )
    }

    /// Upright without WebGPU (`POST /v1/upright`) gives what the browser's Upright gives for the same developed
    /// picture, to the last digit: the same proxy developed with the same edit, its luminance taken and rounded as the
    /// browser takes it, and the same solve. The photo is a facade whose verticals lean together toward its top, as a
    /// camera tilted up sees one; Vertical stands them up.
    #[tokio::test]
    async fn upright_without_webgpu_is_the_browsers() {
        use tonality_color::geometry::Geometry;
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        // Windows on a wall, the facade's width shrinking toward the top of the picture, supersampled 4 × 4.
        let (pw, ph) = (1200u32, 800u32);
        let shade = |u: f64, v: f64| {
            let x = 0.5 + (u - 0.5) / (0.85 + 0.15 * v);
            let (a, b) = ((x * 9.0).rem_euclid(1.0), (v * 6.0).rem_euclid(1.0));
            if (0.2..0.8).contains(&a) && (0.25..0.75).contains(&b) {
                0.55
            } else {
                0.07
            }
        };
        let rgb: Vec<f32> = (0..pw * ph)
            .flat_map(|i| {
                let (x, y) = ((i % pw) as f64, (i / pw) as f64);
                let mut s = 0.0;
                for j in 0..4 {
                    for k in 0..4 {
                        s += shade(
                            (x + (k as f64 + 0.5) / 4.0) / pw as f64,
                            (y + (j as f64 + 0.5) / 4.0) / ph as f64,
                        );
                    }
                }
                [(s / 16.0) as f32; 3]
            })
            .collect();
        let color = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let path = tmp.path().join("facade.dng");
        tonality_raw::dng_write::write(
            &path,
            pw,
            ph,
            &rgb,
            &tonality_raw::dng_write::DngMeta {
                make: "Test",
                model: "Facade",
                software: "test",
                color: &color,
                orientation: 1,
                noise: None,
                linear_response_limit: Some(1.0),
            },
        )
        .unwrap();
        let key = w.ingest(path.clone()).await.unwrap().asset_key;
        let edit = tonality_color::EditParams::default();
        let req = UprightRequest {
            key: key.clone(),
            path: path.clone(),
            edit: edit.clone(),
            color_space: tonality_color::DisplaySpace::Srgb,
            long_edge: 1200,
            mode: tonality_color::upright::Mode::Vertical,
            focal: None,
            proof: None,
        };
        // The route, as the api relays it.
        let resp = upright_handler(
            State(w.clone()),
            Json(serde_json::from_value(serde_json::json!({
                "key": key, "path": path, "edit": edit, "colorSpace": "srgb", "longEdge": 1200, "mode": "vertical",
            }))
            .unwrap()),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        let answered: Option<Geometry> = serde_json::from_slice::<serde_json::Value>(&body)
            .unwrap()
            .get("geometry")
            .map(|g| serde_json::from_value(g.clone()).unwrap())
            .unwrap();
        // The browser's way over the picture the route developed: the proxy, the edit's develop.
        let proxy = w.proxy(&key, 1200, true).await.unwrap();
        let size = (proxy.0, proxy.1);
        let rendering = export::Rendering::of(&w.cached_meta(&key).await.unwrap().info);
        let img = tokio::task::spawn_blocking(move || {
            upright_picture(
                &kit,
                &rendering,
                &req,
                (proxy.0, proxy.1, &proxy.2),
                &[],
                None,
            )
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!((img.width, img.height), size, "the proxy's size");
        let browsers = upright_as_the_browser(&img, &Geometry::default(), "vertical", None);
        eprintln!("server {answered:?}\nbrowser {browsers:?}");
        let g = answered.expect("a facade has the lines Vertical needs");
        assert_eq!(
            Some(&g),
            browsers.as_ref(),
            "the same answer, to the last digit"
        );
        assert!(
            (5.0..95.0).contains(&g.vertical.abs()),
            "the verticals stood up, within the slider: {g:?}"
        );
        assert!(
            g.angle.abs() < 0.5,
            "and the facade was level already: {g:?}"
        );
    }

    /// A linear DNG `w × h` (before `orientation`) of what a seam, a filter's margin or a map out of place would
    /// show in: smooth light, a fine wave, hard edges and a little noise.
    fn textured_dng(dir: &std::path::Path, w: u32, h: u32, orientation: u16) -> PathBuf {
        textured_dng_with(dir, w, h, orientation, false)
    }

    /// `textured_dng`, with noise that grows with the light as a sensor's does, or, `flat`, the same at every level
    /// (a picture developed already, or merged from many): that one measures with no gain.
    fn textured_dng_with(
        dir: &std::path::Path,
        w: u32,
        h: u32,
        orientation: u16,
        flat: bool,
    ) -> PathBuf {
        let rgb: Vec<f32> = (0..w * h)
            .flat_map(|i| {
                let (x, y) = ((i % w) as f32, (i / w) as f32);
                let (u, v) = (x / w as f32, y / h as f32);
                let wave = 0.5 + 0.5 * (x * 0.37).sin() * (y * 0.23).cos();
                let bars = if ((x / 97.0) as u32 + (y / 131.0) as u32).is_multiple_of(2) {
                    1.0
                } else {
                    0.55
                };
                let noise = ((i.wrapping_mul(2_654_435_761) >> 12) % 1000) as f32 / 1000.0 - 0.5;
                let clean = (0.04 + 0.5 * u * u + 0.2 * v) * bars * (0.8 + 0.25 * wave);
                let light = clean + noise * if flat { 0.01 } else { 0.04 * clean.sqrt() };
                [light, light * (0.7 + 0.3 * v), light * (1.1 - 0.4 * u)]
            })
            .collect();
        let color = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let path = dir.join(format!("textured-{w}x{h}-{orientation}-{flat}.dng"));
        tonality_raw::dng_write::write(
            &path,
            w,
            h,
            &rgb,
            &tonality_raw::dng_write::DngMeta {
                make: "Test",
                model: "Textured",
                software: "test",
                color: &color,
                orientation,
                noise: None,
                linear_response_limit: Some(1.0),
            },
        )
        .unwrap();
        path
    }

    /// A photo's 16-bit TIFF export under `edit`, for textures of at most `edge` a side and tiles of `tile`: its
    /// width, height and samples.
    fn tiff_export(
        kit: &export::Kit,
        dir: &std::path::Path,
        photo: &std::path::Path,
        edit: &tonality_color::EditParams,
        long_edge: Option<u32>,
        limits: (u32, u32),
    ) -> (u32, u32, Vec<u16>) {
        tiff_export_of(kit, dir, photo, edit, false, long_edge, limits)
    }

    /// `tiff_export`, `unedited` saying whether the photo was never edited (`RenderRequest::unedited`).
    fn tiff_export_of(
        kit: &export::Kit,
        dir: &std::path::Path,
        photo: &std::path::Path,
        edit: &tonality_color::EditParams,
        unedited: bool,
        long_edge: Option<u32>,
        (edge, tile): (u32, u32),
    ) -> (u32, u32, Vec<u16>) {
        let req = export::RenderRequest {
            job_id: "0123456789abcdef0123456789abcdef".into(),
            path: photo.to_path_buf(),
            file_name: "out.tif".into(),
            edit: edit.clone(),
            format: export::Format::Tiff,
            color_space: tonality_color::DisplaySpace::Srgb,
            quality: 95,
            long_edge,
            sidecar: serde_json::json!({}),
            key: String::new(),
            unedited,
        };
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let export::Progress::Done { width, height, .. } =
            export::render_within(kit, &req, &[], None, dir, &tx, edge, tile).unwrap()
        else {
            panic!("not exported");
        };
        let file = std::fs::File::open(dir.join(&req.job_id).join("out.tif")).unwrap();
        let mut decoder = tiff::decoder::Decoder::new(std::io::BufReader::new(file)).unwrap();
        let tiff::decoder::DecodingResult::U16(samples) = decoder.read_image().unwrap() else {
            panic!("not 16 bits");
        };
        assert_eq!(samples.len(), (width * height * 3) as usize);
        (width, height, samples)
    }

    /// How far two pictures of 16-bit samples are from each other, as shares of the full scale: at most, and on
    /// average.
    fn apart(a: &[u16], b: &[u16]) -> (f64, f64) {
        let (mut worst, mut sum) = (0f64, 0f64);
        for (x, y) in a.iter().zip(b) {
            let d = (*x as f64 - *y as f64).abs() / 65535.0;
            worst = worst.max(d);
            sum += d;
        }
        (worst, sum / a.len().max(1) as f64)
    }

    /// An edit of what reads beyond its own pixel: Texture, Clarity and Dehaze (maps of the whole frame), and three
    /// spots, the second over the first (applied in order, from elsewhere in the picture) and the third over the
    /// picture's corner. With `detail`, noise reduction and sharpening too (a margin about each tile).
    fn reaching_edit(detail: bool) -> tonality_color::EditParams {
        let mut edit: tonality_color::EditParams = serde_json::from_value(serde_json::json!({
            "exposure": { "ev": 0.3 },
            "presence": { "texture": 30, "clarity": 40, "dehaze": 20 },
            "spots": [
                { "kind": "heal", "at": [0.3, 0.4], "from": [0.5, 0.45], "radius": 0.02, "feather": 30, "opacity": 100 },
                { "kind": "clone", "at": [0.31, 0.42], "from": [0.72, 0.7], "radius": 0.015, "feather": 50, "opacity": 80 },
                { "kind": "heal", "at": [0.995, 0.01], "from": [0.9, 0.2], "radius": 0.02, "feather": 0, "opacity": 100 }
            ]
        }))
        .unwrap();
        if detail {
            edit.detail = serde_json::from_value(serde_json::json!({
                "sharpenAmount": 40, "sharpenRadius": 1.0, "sharpenIterations": 10,
                "denoiseLuminance": 30, "denoiseChroma": 20
            }))
            .unwrap();
        }
        edit
    }

    /// A picture larger than one of the GPU's textures is exported in tiles, each from the part of the file it reads
    /// (`regions`), and comes out as the picture developed whole on the GPU does: here a picture small enough for both,
    /// exported whole and then as one too large for a texture would be (textures held to 1,024 pixels, tiles of a
    /// few hundred): unedited, with noise reduction and sharpening, through two gradient masks, under an edit that
    /// reads beyond each pixel,
    /// cropped and straightened (with tiles whose part of the picture is larger than a texture and made in
    /// halves, too), and to a long edge.
    ///
    /// Noise reduction or sharpening together with Texture, Clarity or Dehaze is held to the loupe's picture
    /// (the same rectangles' develop over the picture held whole) as closely as the rest, and to the whole export
    /// less closely: the whole export makes those maps from the picture after noise reduction and sharpening, the
    /// loupe and the tiles from the picture before them (docs/HANDOFF.md), which moves a sample by 0.2 % of the
    /// full scale at most here.
    #[tokio::test]
    async fn a_picture_larger_than_a_texture_is_exported_as_it_would_be_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let whole_edge = kit.gpu.device.limits().max_texture_dimension_2d;
        // Turned a quarter: 1,400 × 2,200 upright.
        let photo = textured_dng(tmp.path(), 2200, 1400, 6);
        let plain = tonality_color::EditParams::default();
        let mut detail = plain.clone();
        detail.detail = reaching_edit(true).detail;
        // Two gradients: one that darkens and sharpens where it is (the detail pass reads it, and the develop),
        // one that brightens inside an ellipse.
        let mut masked = detail.clone();
        masked.masks = serde_json::from_value(serde_json::json!([
            { "mask": "gradient", "amount": 100, "exposure": -1.0, "sharpness": 60,
              "gradient": { "kind": "linear", "from": [0.2, 0.25], "to": [0.8, 0.7] } },
            { "mask": "gradient", "amount": 80, "exposure": 0.7, "noise": 50,
              "gradient": { "kind": "radial", "centre": [0.6, 0.55], "axes": [0.2, 0.12], "angle": 30.0,
                            "feather": 60.0 } }
        ]))
        .unwrap();
        let reaching = reaching_edit(false);
        let mut turned = reaching.clone();
        turned.geometry = Some(
            serde_json::from_value(serde_json::json!({
                "angle": 3.0, "vertical": 12.0,
                "crop": { "left": 0.1, "top": 0.08, "right": 0.92, "bottom": 0.9 }
            }))
            .unwrap(),
        );
        // The picture without the gradients, to see that they are in the one with them.
        let (mut untouched, mut unmasked) = (Vec::new(), Vec::new());
        for (name, edit, long_edge, tile, within) in [
            ("unedited", &plain, None, 500, (0.0, 0.0)),
            (
                "noise reduction and sharpening",
                &detail,
                None,
                500,
                (1e-4, 1e-6),
            ),
            ("through two gradients", &masked, None, 500, (4e-3, 1e-4)),
            ("an edit that reaches", &reaching, None, 500, (4e-3, 1e-4)),
            ("cropped and straightened", &turned, None, 400, (4e-3, 1e-4)),
            (
                "its parts made in halves",
                &turned,
                None,
                1000,
                (4e-3, 1e-4),
            ),
            ("to a long edge", &reaching, Some(900), 700, (4e-3, 1e-4)),
        ] {
            let dir = tmp.path().join("whole");
            let (ww, wh, whole) = tiff_export(
                &kit,
                &dir,
                &photo,
                edit,
                long_edge,
                (whole_edge, export::TILE),
            );
            let dir = tmp.path().join("tiles");
            let (tw, th, tiles) = tiff_export(&kit, &dir, &photo, edit, long_edge, (1024, tile));
            assert_eq!((tw, th), (ww, wh), "{name}: the size");
            if edit.geometry.is_none() && long_edge.is_none() {
                assert_eq!((ww, wh), (1400, 2200), "{name}: upright");
            }
            let (worst, mean) = apart(&whole, &tiles);
            eprintln!("{name}: {worst:.5} apart at most, {mean:.7} on average, of the full scale");
            assert!(
                worst <= within.0 && mean <= within.1,
                "{name}: {worst} apart at most, {mean} on average"
            );
            if std::ptr::eq(edit, &masked) {
                let (most, moved) = apart(&unmasked, &whole);
                eprintln!(
                    "{name}: {most:.5} at most and {moved:.5} on average from the picture without them"
                );
                assert!(most > 0.2 && moved > 0.02, "the gradients moved it {moved}");
            } else if std::ptr::eq(edit, &detail) {
                // Noise reduction and sharpening leave it the picture it was, on average.
                let (_, moved) = apart(&untouched, &whole);
                eprintln!("{name}: {moved:.5} on average from the picture without them");
                assert!((1e-4..0.02).contains(&moved), "the detail moved it {moved}");
                unmasked = whole;
            } else if std::ptr::eq(edit, &plain) {
                untouched = whole;
            }
        }
        // With noise reduction and sharpening too, against the loupe's picture of the whole: without the spots,
        // then with them.
        let mut spotless = reaching_edit(true);
        spotless.spots.clear();
        // Everything at once, the whole export against the tiles: the maps are the only part not made alike (above).
        {
            let edit = reaching_edit(true);
            let dir = tmp.path().join("whole");
            let (_, _, whole) =
                tiff_export(&kit, &dir, &photo, &edit, None, (whole_edge, export::TILE));
            let dir = tmp.path().join("tiles");
            let (_, _, tiles) = tiff_export(&kit, &dir, &photo, &edit, None, (1024, 500));
            let (worst, mean) = apart(&whole, &tiles);
            eprintln!(
                "with everything, the whole export against the tiles: {worst:.5} apart at most, {mean:.7} on average"
            );
            assert!(
                worst <= 6e-3 && mean <= 1e-3,
                "{worst} apart at most, {mean} on average"
            );
        }
        let held = Held::open(&kit, &photo, true, whole_edge).unwrap();
        for (name, edit, within, far) in [
            ("with its detail", &spotless, (4e-3, 1e-4), 0.0),
            (
                "with its detail and its spots",
                &reaching_edit(true),
                (4e-3, 1e-4),
                0.0,
            ),
        ] {
            let regions = regions::Regions::new(
                &kit,
                held.photo(),
                edit,
                &[],
                None,
                tonality_color::DisplaySpace::Srgb,
            )
            .unwrap();
            assert_eq!(regions.output_size(), [1400, 2200]);
            let whole: Vec<u16> = regions
                .output(0, 0, 1400, 2200)
                .unwrap()
                .data
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [0, 1, 2].map(|c| (export::srgb_encode(p[c]) * 65535.0 + 0.5) as u16))
                .collect();
            let dir = tmp.path().join("tiles");
            let (_, _, tiles) = tiff_export(&kit, &dir, &photo, edit, None, (1024, 500));
            let (worst, mean) = apart(&whole, &tiles);
            // The share of the samples more than 0.4 % apart.
            let share = whole
                .iter()
                .zip(&tiles)
                .filter(|(a, b)| (**a as i64 - **b as i64).abs() > 262)
                .count() as f64
                / whole.len() as f64;
            eprintln!(
                "{name}, against the loupe's: {worst:.5} apart at most, {mean:.7} on average, {share:.6} of it over 0.4 %"
            );
            assert!(
                worst <= within.0 && mean <= within.1 && share <= far,
                "{name}: {worst} apart at most, {mean} on average, {share} of it far"
            );
        }
    }

    /// A picture whose noise is the same at every level measures with no gain (`tonality_color::noise::fit`), and
    /// is still the picture with its noise reduced: the transform the noise reduction runs under holds there
    /// (`detail/to_opponent.wgsl`). It came out black, the luminance slider alone or the colour one.
    #[tokio::test]
    async fn noise_reduction_keeps_a_picture_whose_noise_does_not_grow_with_the_light() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let edge = kit.gpu.device.limits().max_texture_dimension_2d;
        let photo = textured_dng_with(tmp.path(), 2200, 1400, 6, true);
        let held = Held::open(&kit, &photo, true, edge).unwrap();
        let (model, _) = held.noise.model.expect("a model is measured");
        eprintln!("measured {model:?}");
        assert!(model.gain < 1e-7 && model.read > 1e-6, "{model:?}");
        let plain = tonality_color::EditParams::default();
        let dir = tmp.path().join("out");
        let (_, _, before) = tiff_export(&kit, &dir, &photo, &plain, None, (edge, export::TILE));
        for detail in [
            serde_json::json!({ "denoiseLuminance": 30 }),
            serde_json::json!({ "denoiseChroma": 20 }),
            serde_json::json!({ "denoiseLuminance": 60, "denoiseChroma": 40 }),
        ] {
            let mut edit = plain.clone();
            edit.detail = serde_json::from_value(detail.clone()).unwrap();
            let (_, _, after) = tiff_export(&kit, &dir, &photo, &edit, None, (edge, export::TILE));
            let (worst, mean) = apart(&before, &after);
            eprintln!("{detail}: {worst:.4} from the picture at most, {mean:.5} on average");
            assert!(
                mean > 1e-5 && mean < 0.01 && worst < 0.2,
                "{detail}: {worst}, {mean}"
            );
        }
    }

    /// A file that says where its picture is whole (a merged panorama's, as DNG's `DefaultUserCrop`) is read with
    /// that crop turned upright, the edit a photo never edited opens with crops to it, and the export of that edit
    /// is that part of the whole picture's export, pixel for pixel: nothing was cut from the file, and the crop
    /// lies where the stored pixels are once the picture is turned.
    #[tokio::test]
    async fn a_file_that_says_where_it_is_whole_starts_cropped_to_it() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let edge = kit.gpu.device.limits().max_texture_dimension_2d;
        // Stored 600 × 400 and shown a quarter turn clockwise; whole but for its stored left tenth and top tenth.
        let (sw, sh) = (600u32, 400u32);
        let rgb: Vec<f32> = (0..sw * sh)
            .flat_map(|i| {
                let (x, y) = ((i % sw) as f32, (i / sw) as f32);
                let light = 0.05 + 0.6 * (x / sw as f32) + 0.1 * (0.5 + 0.5 * (y * 0.2).sin());
                [light, light * (0.5 + 0.5 * y / sh as f32), light * 0.8]
            })
            .collect();
        let color = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let photo = tmp.path().join("whole.dng");
        tonality_raw::dng_write::write_with(
            &photo,
            sw,
            sh,
            &rgb,
            &tonality_raw::dng_write::DngMeta {
                make: "Test",
                model: "Whole",
                software: "test",
                color: &color,
                orientation: 6,
                noise: None,
                linear_response_limit: Some(1.0),
            },
            &tonality_raw::dng_write::DngNotes {
                default_user_crop: Some([60, 40, 600, 400]),
                ..Default::default()
            },
        )
        .unwrap();
        let info = tonality_raw::linear_dng::info(&photo, &Default::default()).unwrap();
        assert_eq!((info.width, info.height), (400, 600));
        // Upright, the stored left is the top and the stored top the right.
        let crop = info.user_crop.expect("the file's crop is read");
        assert_eq!(
            crop,
            tonality_raw::UserCrop {
                left: 0.0,
                top: 0.1,
                right: 0.9,
                bottom: 1.0
            }
        );
        let unedited = export::Rendering::of(&info).unedited();
        let g = unedited.geometry.as_ref().expect("it starts cropped");
        assert_eq!(
            (g.crop.left, g.crop.top, g.crop.right, g.crop.bottom),
            (0.0, 0.1, 0.9, 1.0)
        );
        assert!(g.rotate == 0 && !g.flip && g.angle == 0.0);
        let dir = tmp.path().join("out");
        let plain = tonality_color::EditParams::default();
        let (ww, wh, whole) = tiff_export(&kit, &dir, &photo, &plain, None, (edge, export::TILE));
        assert_eq!((ww, wh), (400, 600));
        let (cw, ch, cropped) =
            tiff_export(&kit, &dir, &photo, &unedited, None, (edge, export::TILE));
        assert_eq!((cw, ch), (360, 540));
        let part: Vec<u16> = (60..600usize)
            .flat_map(|y| {
                let row = &whole[y * 400 * 3..(y + 1) * 400 * 3];
                row[..360 * 3].to_vec()
            })
            .collect();
        let (worst, mean) = apart(&part, &cropped);
        eprintln!(
            "the crop against that part of the whole: {worst:.5} at most, {mean:.6} on average"
        );
        assert!(worst < 2e-3, "{worst}, {mean}");
        // And all of the picture, said outright, is the whole picture: what the crop tool's Reset saves.
        let mut reset = unedited.clone();
        reset.geometry = Some(Default::default());
        let (rw, rh, all) = tiff_export(&kit, &dir, &photo, &reset, None, (edge, export::TILE));
        assert_eq!((rw, rh), (400, 600));
        assert_eq!(apart(&whole, &all).0, 0.0);
        // Never opened: a tile or an export of the default edit, said to be nobody's, is the cropped picture; of
        // one that says all of the picture outright, all of it.
        assert!(tonality_raw::linear_dng::asks_for_a_crop(&photo));
        let rendering = export::Rendering::of(&info);
        assert_eq!(
            rendering.starting(&plain, true).and_then(|e| e.geometry),
            unedited.geometry
        );
        assert!(rendering.starting(&plain, false).is_none());
        assert!(rendering.starting(&reset, true).is_none());
        let limits = (edge, export::TILE);
        let (nw, nh, never) = tiff_export_of(&kit, &dir, &photo, &plain, true, None, limits);
        assert_eq!((nw, nh), (360, 540));
        let just_cropped = tonality_color::EditParams {
            geometry: unedited.geometry.clone(),
            ..Default::default()
        };
        let (_, _, same) = tiff_export(&kit, &dir, &photo, &just_cropped, None, limits);
        assert_eq!(apart(&never, &same).0, 0.0);
        let (aw, ah, _) = tiff_export_of(&kit, &dir, &photo, &reset, true, None, limits);
        assert_eq!((aw, ah), (400, 600));
    }

    /// A spot too large for a texture to hold what it reads at the picture's own size is taken from the picture
    /// averaged down, and only its disc: the picture is close to the whole's on average, a little softer inside
    /// the spot, and outside it the file's own pixels.
    #[tokio::test]
    async fn a_spot_too_large_for_a_texture_is_made_from_the_overview() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let whole_edge = kit.gpu.device.limits().max_texture_dimension_2d;
        let photo = textured_dng(tmp.path(), 2200, 1400, 1);
        // 550 pixels of radius: twice its reach, twice over, is more than 1,024.
        let edit: tonality_color::EditParams = serde_json::from_value(serde_json::json!({
            "spots": [{ "kind": "clone", "at": [0.5, 0.5], "from": [0.2, 0.5], "radius": 0.25,
                        "feather": 20, "opacity": 100 }]
        }))
        .unwrap();
        let (_, _, whole) = tiff_export(
            &kit,
            &tmp.path().join("whole"),
            &photo,
            &edit,
            None,
            (whole_edge, export::TILE),
        );
        let (tw, th, tiles) = tiff_export(
            &kit,
            &tmp.path().join("tiles"),
            &photo,
            &edit,
            None,
            (1024, 600),
        );
        assert_eq!((tw, th), (2200, 1400));
        let (worst, mean) = apart(&whole, &tiles);
        eprintln!("a large spot: {worst:.5} apart at most, {mean:.6} on average");
        assert!(mean < 0.01, "{mean} apart on average");
        // Above the spot's box the two are the same picture: the first eighty rows.
        let rows = 80 * 2200 * 3;
        assert!(whole[..rows] == tiles[..rows], "the same above the spot");
    }

    /// The loupe of a picture larger than a texture shows the file's own pixels, as the loupe of the picture held
    /// whole does, not those of the picture averaged down that its session holds: a tile of the size asked for,
    /// at the picture's middle, in its corners and over a retouch spot.
    #[tokio::test]
    async fn the_loupe_of_a_picture_larger_than_a_texture_shows_its_own_pixels() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let Some(kit) = w.gpu.clone() else {
            return eprintln!("skipping: no GPU");
        };
        let whole_edge = kit.gpu.device.limits().max_texture_dimension_2d;
        let photo = textured_dng(tmp.path(), 2200, 1400, 6);
        let whole = Held::open(&kit, &photo, true, whole_edge).unwrap();
        let parts = Held::open(&kit, &photo, true, 1024).unwrap();
        assert!(whole.full.is_none());
        assert_eq!((whole.source.width(), whole.source.height()), (2200, 1400));
        let full = parts.full.as_ref().expect("read from its file by parts");
        assert_eq!((full.size, full.factor), ([2200, 1400], 3));
        assert_eq!((parts.source.width(), parts.source.height()), (734, 467));
        for (name, edit) in [
            ("unedited", tonality_color::EditParams::default()),
            ("an edit that reaches", reaching_edit(true)),
        ] {
            for center in [[0.5, 0.5], [0.0, 0.0], [1.0, 1.0], [0.31, 0.41]] {
                let req = LoupeRequest {
                    key: String::new(),
                    path: photo.clone(),
                    center,
                    size: [512, 384],
                    edit: edit.clone(),
                    color_space: tonality_color::DisplaySpace::Srgb,
                };
                let a = loupe_tile(&kit, &whole, &req, &[], None).unwrap();
                let b = loupe_tile(&kit, &parts, &req, &[], None).unwrap();
                assert_eq!((b.width, b.height), (512, 384));
                assert_eq!((a.width, a.height), (b.width, b.height));
                let worst = a
                    .data
                    .iter()
                    .zip(&b.data)
                    .map(|(x, y)| (x - y).abs())
                    .fold(0f32, f32::max);
                eprintln!("{name} at {center:?}: {worst:.5} apart at most");
                assert!(worst < 0.02, "{name} at {center:?}: {worst} apart at most");
            }
        }
    }

    /// A real picture larger than a texture, opened, looked at and exported, for a person to look at and time:
    /// `TONALITY_LARGE_DNG` names it and `TONALITY_LARGE_OUT` a folder for what is made (the loupe's tiles as PNGs,
    /// a 16-bit TIFF and a JPEG at its own size, a JPEG at 8,000 pixels), unedited and under `reaching_edit`.
    /// Run in release, on a GPU (docs/HANDOFF.md, "Pictures larger than a texture"):
    /// `cargo test --release -p tonality-worker --all-features --lib -- --ignored a_large_picture --nocapture`.
    #[tokio::test]
    #[ignore = "needs TONALITY_LARGE_DNG and TONALITY_LARGE_OUT"]
    async fn a_large_picture_is_opened_looked_at_and_exported() {
        let (Ok(photo), Ok(out)) = (
            std::env::var("TONALITY_LARGE_DNG"),
            std::env::var("TONALITY_LARGE_OUT"),
        ) else {
            return eprintln!("skipping: TONALITY_LARGE_DNG and TONALITY_LARGE_OUT are not set");
        };
        let (photo, out) = (PathBuf::from(photo), PathBuf::from(out));
        std::fs::create_dir_all(&out).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().join("cache")).unwrap();
        let kit = w.gpu.clone().expect("a GPU");
        let edge = kit.gpu.device.limits().max_texture_dimension_2d;
        let t = std::time::Instant::now();
        let held = Held::open(&kit, &photo, true, edge).unwrap();
        let full = held.full.as_ref().expect("larger than a texture");
        eprintln!(
            "opened in {:.1} s: {} × {} read by parts, held at {} × {} ({} to one), noise {:?}",
            t.elapsed().as_secs_f64(),
            full.size[0],
            full.size[1],
            held.source.width(),
            held.source.height(),
            full.factor,
            held.noise
        );
        let edits = [
            ("plain", tonality_color::EditParams::default()),
            ("edited", reaching_edit(true)),
        ];
        for (name, edit) in &edits {
            for (place, center) in [
                ("middle", [0.5, 0.5]),
                ("third", [0.31, 0.41]),
                ("corner", [1.0, 1.0]),
            ] {
                let req = LoupeRequest {
                    key: String::new(),
                    path: photo.clone(),
                    center,
                    size: [1024, 1024],
                    edit: edit.clone(),
                    color_space: tonality_color::DisplaySpace::Srgb,
                };
                let t = std::time::Instant::now();
                let tile = loupe_tile(&kit, &held, &req, &[], None).unwrap();
                eprintln!(
                    "loupe {name} at the {place}: {} × {} in {:.2} s",
                    tile.width,
                    tile.height,
                    t.elapsed().as_secs_f64()
                );
                let rgb: Vec<u8> = tile
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| {
                        [0, 1, 2].map(|c| (export::srgb_encode(p[c]) * 255.0 + 0.5) as u8)
                    })
                    .collect();
                let file =
                    std::fs::File::create(out.join(format!("loupe-{name}-{place}.png"))).unwrap();
                let mut png =
                    png::Encoder::new(std::io::BufWriter::new(file), tile.width, tile.height);
                png.set_color(png::ColorType::Rgb);
                png.set_depth(png::BitDepth::Eight);
                png.write_header().unwrap().write_image_data(&rgb).unwrap();
            }
        }
        drop(held);
        for (name, edit, format, long_edge) in [
            ("plain", &edits[0].1, export::Format::Tiff, None),
            ("plain", &edits[0].1, export::Format::Jpeg, None),
            ("edited", &edits[1].1, export::Format::Jpeg, None),
            ("edited-8000", &edits[1].1, export::Format::Jpeg, Some(8000)),
        ] {
            let req = export::RenderRequest {
                job_id: "0123456789abcdef0123456789abcdef".into(),
                path: photo.clone(),
                file_name: format!("{name}.{}", format.extension()),
                edit: edit.clone(),
                format,
                color_space: tonality_color::DisplaySpace::Srgb,
                quality: 92,
                long_edge,
                sidecar: serde_json::json!({}),
                key: String::new(),
                unedited: false,
            };
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let t = std::time::Instant::now();
            let export::Progress::Done {
                width,
                height,
                bytes,
                ..
            } = export::render(&kit, &req, &[], None, &out, &tx).unwrap()
            else {
                panic!("not exported");
            };
            eprintln!(
                "export {}: {width} × {height}, {} MB in {:.1} s",
                req.file_name,
                bytes >> 20,
                t.elapsed().as_secs_f64()
            );
        }
    }

    /// The map is keyed by asset, so it would otherwise hold one entry per photo ever opened.
    #[tokio::test]
    async fn finished_decodes_leave_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let _turn = GPU_TURN.lock().await;
        let w = Worker::new(tmp.path().to_path_buf()).unwrap();
        for i in 0..32 {
            drop(w.decode_guard(&format!("key{i}")).await);
        }
        assert!(
            w.decoding.lock().unwrap().len() <= 1,
            "dead entries should be swept as new ones are made"
        );
    }

    #[test]
    fn focus_png_round_trips_and_leaves_no_temp_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("f.png");
        let mono = tonality_engine::Mono {
            width: 3,
            height: 2,
            data: vec![0.0, 0.5, 1.0, 1.0, 0.5, 0.0],
        };
        write_focus_png(&path, &mono).unwrap();
        assert_eq!(
            std::fs::read_dir(tmp.path()).unwrap().count(),
            1,
            "only f.png should remain, no leftover tmp file"
        );

        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        assert_eq!((reader.info().width, reader.info().height), (3, 2));
        assert_eq!(reader.info().color_type, png::ColorType::Grayscale);
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut buf).unwrap();
        assert_eq!(buf, mono.to_r8_bytes());
    }

    /// Caught live: `/open`'s background pre-build and the client's own immediate request race on the same
    /// key+edge often enough to hit this in practice. A shared `.tmp` name meant the second writer's rename
    /// found the first writer's tmp file already gone — "No such file or directory" on real photos.
    #[test]
    fn concurrent_writes_to_the_same_target_never_collide_on_the_tmp_path() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("shared.png");
        let mono = tonality_engine::Mono {
            width: 2,
            height: 2,
            data: vec![0.0, 0.5, 1.0, 0.25],
        };
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let target = target.clone();
                let mono = mono.clone();
                std::thread::spawn(move || write_focus_png(&target, &mono))
            })
            .collect();
        for h in handles {
            h.join().unwrap().unwrap();
        }
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "only the final target should remain"
        );
    }
}
