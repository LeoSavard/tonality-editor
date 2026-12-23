// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A photo's own file, and what LibRaw unpacked of it, for a device in library mode (docs/DEVICES.md, "A photo's
//! original and its mosaic"; docs/PEER.md, S-23, answering the phone's P-28).
//!
//! The phone unpacks some RAW formats itself and runs the server's ingest on them. For a file it can't unpack (a
//! compressed NEF, a CR2, a RAF…) it asks for the mosaic LibRaw unpacked here, with every number the server's ingest
//! takes from LibRaw and the shim, so that it runs the same kernels on the same samples and an edit looks the same
//! on both. Only LibRaw's outputs go: nothing of its source.
//!
//! - `GET …/assets/{key}/original`: the photo's file as it is on disk, with ranges and an `ETag` (the file's SHA-1,
//!   which is its key).
//! - `GET …/assets/{key}/mosaic`: the description (JSON), naming the samples' route.
//! - `GET …/assets/{key}/mosaic/data`: the samples, 16-bit little-endian, deflated (zlib).
//!
//! Each is open to the photos `…/meta` answers for: the same key, the same checks. The samples and their description
//! are made once per photo and kept in the worker's cache (`mosaic/`), which the housekeeping empties of what no one
//! read for `[devices] keep_days`.

use std::io::{SeekFrom, Write};
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::edit_info::AT;
use crate::{App, AssetRecord};

/// What the cached samples and description were made by: raise it when they would now be made differently (the
/// shim's black levels, the description's fields), so the cache stops answering with the old ones.
pub const MOSAIC_GENERATION: u32 = 1;

/// zlib's level for the samples. They are made once and kept, so the smaller answer is worth the time: on a Nikon
/// D5's NEF, 64 % of the samples' size at 6 in 3.3 s, 68 % at 1 in 0.5 s.
const LEVEL: u32 = 6;

/// At most two mosaics made at once: a 100-megapixel file's samples are 200 MB before they are deflated.
static MAKING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

/// The photo `key` names, if the device may open it: as `…/meta` finds it (a virtual copy's key names its photo's
/// file, and a copy the photo doesn't have is unknown). The photo's own key and its record, or the answer to give
/// (boxed: a response is large beside them).
async fn photo(app: &Arc<App>, key: &str) -> Result<(String, AssetRecord), Box<Response>> {
    let not_found = || Box::new(StatusCode::NOT_FOUND.into_response());
    let (own, copy) = crate::split_key(key).ok_or_else(not_found)?;
    let rec = crate::asset_for(app, own).await.ok_or_else(not_found)?;
    if let Some(copy) = copy {
        let (path, copy) = (rec.path.clone(), copy.to_string());
        let found = tokio::task::spawn_blocking(move || {
            tonality_xmp::SidecarDoc::load(&path).and_then(|d| d.edit_for(Some(&copy)))
        })
        .await
        .map_err(|e| Box::new(crate::internal(e.into())))?;
        match found {
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.downcast_ref(),
                    Some(tonality_xmp::SidecarError::UnknownCopy { .. })
                ) =>
            {
                return Err(not_found());
            }
            Err(e) => return Err(Box::new(crate::internal(e))),
        }
    }
    Ok((own.to_string(), rec))
}

/// Whether the request's `If-None-Match` names `etag` (or is `*`).
pub(crate) fn not_modified(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().trim_start_matches("W/"))
        .any(|t| t == etag || t == "*")
}

pub(crate) fn unchanged(etag: &str) -> Response {
    (StatusCode::NOT_MODIFIED, [(header::ETAG, etag.to_string())]).into_response()
}

/// The `Content-Type` of a photo's file, by its extension.
pub(crate) fn content_type(name: &str) -> &'static str {
    let ext = FsPath::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "dng" => "image/x-adobe-dng",
        "nef" => "image/x-nikon-nef",
        "nrw" => "image/x-nikon-nrw",
        "arw" => "image/x-sony-arw",
        "srf" => "image/x-sony-srf",
        "sr2" => "image/x-sony-sr2",
        "raf" => "image/x-fuji-raf",
        "cr2" => "image/x-canon-cr2",
        "cr3" => "image/x-canon-cr3",
        "crw" => "image/x-canon-crw",
        "orf" => "image/x-olympus-orf",
        "rw2" => "image/x-panasonic-rw2",
        "pef" => "image/x-pentax-pef",
        "srw" => "image/x-samsung-srw",
        "x3f" => "image/x-sigma-x3f",
        "3fr" => "image/x-hasselblad-3fr",
        "iiq" => "image/x-phaseone-iiq",
        "erf" => "image/x-epson-erf",
        "mef" => "image/x-mamiya-mef",
        "mos" => "image/x-leaf-mos",
        "rwl" => "image/x-leica-rwl",
        _ => "application/octet-stream",
    }
}

/// What a `Range` header asks of a file of `len` bytes.
#[derive(Debug, PartialEq, Eq)]
enum Ranged {
    /// The whole file: no range, or one this route doesn't serve (several, or not in bytes), which HTTP lets it
    /// answer with the whole.
    Whole,
    /// Bytes `start..end`.
    Part(u64, u64),
    /// Nothing of the file: `416`.
    Outside,
}

/// One range of bytes (`bytes=a-b`, `bytes=a-`, `bytes=-n`), as RFC 9110 reads it.
fn ranged(range: Option<&str>, len: u64) -> Ranged {
    let Some(spec) = range.and_then(|r| r.trim().strip_prefix("bytes=")) else {
        return Ranged::Whole;
    };
    if spec.contains(',') {
        return Ranged::Whole;
    }
    let Some((a, b)) = spec.trim().split_once('-') else {
        return Ranged::Whole;
    };
    let (a, b) = (a.trim(), b.trim());
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(start), _) if start >= len => Ranged::Outside,
        (Ok(start), Ok(last)) if last >= start => Ranged::Part(start, (last + 1).min(len)),
        (Ok(start), Err(_)) if b.is_empty() => Ranged::Part(start, len),
        (Err(_), Ok(0)) if a.is_empty() => Ranged::Outside,
        (Err(_), Ok(n)) if a.is_empty() => Ranged::Part(len.saturating_sub(n), len),
        _ => Ranged::Whole,
    }
}

/// `n` bytes of `file` from where it stands, as a body, read a piece at a time.
fn body_of(file: tokio::fs::File, n: u64) -> Body {
    let stream = futures_util::stream::unfold(Some(file.take(n)), |r| async move {
        let mut r = r?;
        let mut buf = vec![0u8; 256 << 10];
        match r.read(&mut buf).await {
            Ok(0) => None,
            Ok(k) => {
                buf.truncate(k);
                Some((Ok::<_, std::io::Error>(Bytes::from(buf)), Some(r)))
            }
            Err(e) => Some((Err(e), None)),
        }
    });
    Body::from_stream(stream)
}

/// `GET /api/device/library/assets/{key}/original`: the photo's file as it is on disk (a virtual copy's key, its
/// photo's), with one range where it is asked for (`206`, `416` past the end; `If-Range` honoured), `ETag` the
/// file's SHA-1, its type by extension, and `Content-Disposition` with its name.
pub async fn original(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (own, rec) = match photo(&app, &key).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    let etag = format!("\"{own}\"");
    if not_modified(&headers, &etag) {
        return unchanged(&etag);
    }
    ranged_file(&rec.path, &rec.file_name, &etag, &headers).await
}

/// The file at `path`, sent as `file_name`, with one range where it is asked for (`206`, `416` past the end;
/// `If-Range` naming another `etag` asks for the whole): what `original` answers, and a panorama's file
/// (`panoramas`).
pub(crate) async fn ranged_file(
    path: &FsPath,
    file_name: &str,
    etag: &str,
    headers: &HeaderMap,
) -> Response {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(e) => return crate::internal(e.into()),
    };
    let len = match file.metadata().await {
        Ok(m) => m.len(),
        Err(e) => return crate::internal(e.into()),
    };
    // A range is for the file the client holds part of: an `If-Range` naming another asks for the whole.
    let same = headers
        .get(header::IF_RANGE)
        .and_then(|v| v.to_str().ok())
        .is_none_or(|v| v.trim() == etag);
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .filter(|_| same);
    let mut out = Response::builder()
        .header(header::ETAG, etag)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::CONTENT_TYPE, content_type(file_name))
        .header(
            header::CONTENT_DISPOSITION,
            crate::export::attachment(file_name),
        );
    let (start, end) = match ranged(range, len) {
        Ranged::Whole => (0, len),
        Ranged::Part(start, end) => {
            out = out.status(StatusCode::PARTIAL_CONTENT).header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{}/{len}", end - 1),
            );
            (start, end)
        }
        Ranged::Outside => {
            return out
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap();
        }
    };
    if let Err(e) = file.seek(SeekFrom::Start(start)).await {
        return crate::internal(e.into());
    }
    out.header(header::CONTENT_LENGTH, end - start)
        .body(body_of(file, end - start))
        .unwrap()
}

/// The description as it is kept in the cache, without what depends on the key asked for.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    libraw: String,
    width: u32,
    height: u32,
    /// The deflated samples' size, and their `ETag`.
    bytes: u64,
    etag: String,
    /// Whether the samples are LibRaw's as it unpacked them (`tonality_raw::Mosaic::adjusted`, turned round).
    as_unpacked: bool,
    ingest: Value,
    readings: Value,
}

/// Where the photo `own`'s mosaic is kept: its description, its samples, or why it has none.
fn kept_at(app: &App, own: &str, what: &str) -> PathBuf {
    app.config
        .server
        .cache_dir
        .join("mosaic")
        .join(format!("{own}.m{MOSAIC_GENERATION}.{what}"))
}

/// What reading the photo's mosaic came to: kept, or refused with a sentence for the phone.
enum Made {
    Kept(Box<Kept>),
    Refused(String),
}

/// The photo's mosaic from the cache, made first if it isn't there. A read marks it used, for the housekeeping.
async fn made(app: &Arc<App>, own: &str, rec: &AssetRecord) -> anyhow::Result<Made> {
    let (json, refused) = (kept_at(app, own, "json"), kept_at(app, own, "refused"));
    let read = || async {
        if let Ok(text) = tokio::fs::read(&json).await
            && let Ok(k) = serde_json::from_slice::<Kept>(&text)
            && tokio::fs::try_exists(kept_at(app, own, "deflate"))
                .await
                .unwrap_or(false)
        {
            touch(&json);
            touch(&kept_at(app, own, "deflate"));
            return Some(Made::Kept(Box::new(k)));
        }
        let why = tokio::fs::read_to_string(&refused).await.ok()?;
        touch(&refused);
        Some(Made::Refused(why))
    };
    if let Some(m) = read().await {
        return Ok(m);
    }
    let _slot = MAKING.acquire().await?;
    // Made meanwhile by another request for it.
    if let Some(m) = read().await {
        return Ok(m);
    }
    let (path, name, at) = (
        rec.path.clone(),
        rec.file_name.clone(),
        [json, kept_at(app, own, "deflate"), refused],
    );
    tokio::task::spawn_blocking(move || make(&path, &name, &at)).await?
}

/// Mark a cached file used now: the housekeeping removes what no one read for `keep_days`.
fn touch(path: &FsPath) {
    if let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// `path` written whole or not at all, beside where it goes then moved there (under a name of its own: two requests
/// for one photo may make it at once).
fn write_whole(path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    std::fs::create_dir_all(path.parent().unwrap_or(FsPath::new(".")))?;
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("part{}-{n}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Unpack the photo at `path` (named `name`) with LibRaw, and keep its description, its deflated samples, or why it
/// has none, at `at` (`[json, deflate, refused]`).
fn make(path: &FsPath, name: &str, at: &[PathBuf; 3]) -> anyhow::Result<Made> {
    let [json_at, data_at, refused_at] = at;
    let refuse = |why: String| -> anyhow::Result<Made> {
        write_whole(refused_at, why.as_bytes())?;
        Ok(Made::Refused(why))
    };
    if tonality_raw::decoded::is_supported(path) {
        return refuse(format!(
            "{name} is a developed picture, not a RAW file: it has no sensor mosaic. The proxy is the picture."
        ));
    }
    if tonality_raw::linear_dng::is_supported(path) {
        return refuse(format!(
            "LibRaw can't unpack {name}: this server reads it without LibRaw (a JPEG XL or linear DNG), and it has \
             no mosaic to send. The proxy is the picture."
        ));
    }
    let raw = match tonality_raw::RawFile::open(path) {
        Ok(r) => r,
        Err(e) => return refuse(format!("LibRaw can't unpack {name} ({}).", e.0)),
    };
    let m = match raw.mosaic() {
        Ok(m) => m,
        Err(e) => {
            return refuse(format!(
                "{name} has no mosaic of one colour per pixel for the ingest ({}): the server develops it with \
                 LibRaw's own demosaic, and the proxy is the picture.",
                e.0
            ));
        }
    };
    let info = raw.info();
    let readings = raw.readings();
    let clip = tonality_color::levels::mosaic_clip(
        &m.data,
        m.width as usize,
        &m.pattern,
        m.period,
        m.black,
        m.white,
    );
    let mut color = serde_json::to_value(&info.color)?;
    if let Value::Object(c) = &mut color {
        c.remove("profile");
    }
    let mul = info.color.as_shot_mul;
    let ingest = json!({
        "black": m.black,
        "white": m.white,
        "pattern": m.pattern,
        "period": m.period,
        "crop": m.crop,
        "flip": m.flip,
        "wb": [mul[0], 1.0, mul[2]],
        "clip": clip,
        "color": color,
    });
    let mut z = flate2::write::ZlibEncoder::new(
        Vec::with_capacity(m.data.len()),
        flate2::Compression::new(LEVEL),
    );
    for piece in m.data.chunks(1 << 16) {
        let bytes: Vec<u8> = piece.iter().flat_map(|v| v.to_le_bytes()).collect();
        z.write_all(&bytes)?;
    }
    let deflated = z.finish()?;
    let etag = format!(
        "\"m{MOSAIC_GENERATION}-{}\"",
        &hex::encode(Sha256::digest(&deflated))[..32]
    );
    let kept = Kept {
        libraw: tonality_raw::readings::libraw_version(),
        width: m.width,
        height: m.height,
        bytes: deflated.len() as u64,
        etag,
        as_unpacked: !m.adjusted,
        ingest,
        readings: serde_json::to_value(&readings)?,
    };
    write_whole(data_at, &deflated)?;
    let text = serde_json::to_vec(&kept)?;
    write_whole(json_at, &text)?;
    // As it reads back from the cache: a number's text reads back an ulp off, and every answer is to be the same.
    Ok(Made::Kept(Box::new(serde_json::from_slice(&text)?)))
}

/// The answer of `…/mosaic` for `key`, from what is kept.
fn describe(key: &str, k: &Kept) -> Value {
    json!({
        "assetKey": key,
        "libraw": k.libraw,
        "samples": {
            "route": format!("{AT}/assets/{key}/mosaic/data"),
            "width": k.width,
            "height": k.height,
            "format": "u16le",
            "length": k.width as u64 * k.height as u64 * 2,
            "encoding": "deflate",
            "bytes": k.bytes,
            "etag": k.etag,
            "asUnpacked": k.as_unpacked,
        },
        "ingest": k.ingest,
        "readings": k.readings,
    })
}

/// The photo `key` names and its mosaic, or the answer to give: `404` for a photo the device can't open, `422` with
/// a sentence for one LibRaw can't unpack into a mosaic.
async fn mosaic_of(app: &Arc<App>, key: &str) -> Result<(String, Box<Kept>), Box<Response>> {
    let (own, rec) = photo(app, key).await?;
    match made(app, &own, &rec).await {
        Ok(Made::Kept(k)) => Ok((own, k)),
        Ok(Made::Refused(why)) => Err(Box::new(
            (StatusCode::UNPROCESSABLE_ENTITY, why).into_response(),
        )),
        Err(e) => Err(Box::new(crate::internal(e))),
    }
}

/// `GET /api/device/library/assets/{key}/mosaic`: what LibRaw unpacked of the photo, described (docs/DEVICES.md, "A
/// photo's original and its mosaic"), with the route of its samples. Made on the first request, kept after.
pub async fn mosaic(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    let k = match mosaic_of(&app, &key).await {
        Ok((_, k)) => k,
        Err(r) => return *r,
    };
    let answer = describe(&key, &k);
    let etag = format!(
        "\"{}\"",
        &hex::encode(Sha256::digest(answer.to_string()))[..32]
    );
    if not_modified(&headers, &etag) {
        return unchanged(&etag);
    }
    (
        [
            (header::ETAG, etag),
            (header::CACHE_CONTROL, "private, no-cache".into()),
        ],
        Json(answer),
    )
        .into_response()
}

/// `GET /api/device/library/assets/{key}/mosaic/data`: the samples, `width × height` 16-bit little-endian, row-major,
/// as a zlib stream (RFC 1950). Sent as `Content-Encoding: deflate` to a client that accepts it (URLSession
/// undoes it itself), else as `application/zlib`: the same bytes either way.
pub async fn mosaic_data(
    State(app): State<Arc<App>>,
    Path(key): Path<String>,
    headers: HeaderMap,
) -> Response {
    let (own, k) = match mosaic_of(&app, &key).await {
        Ok(m) => m,
        Err(r) => return *r,
    };
    if not_modified(&headers, &k.etag) {
        return unchanged(&k.etag);
    }
    let file = match tokio::fs::File::open(kept_at(&app, &own, "deflate")).await {
        Ok(f) => f,
        Err(e) => return crate::internal(e.into()),
    };
    let accepts = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|t| {
            let mut parts = t.split(';');
            let name = parts.next()?.trim().to_ascii_lowercase();
            let refused = parts.any(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
                    == Some(0.0)
            });
            (!refused).then_some(name)
        })
        .any(|name| name == "deflate" || name == "*");
    let mut out = Response::builder()
        .header(header::ETAG, &k.etag)
        .header(header::CACHE_CONTROL, "private, no-cache")
        .header(header::VARY, "accept-encoding")
        .header(header::CONTENT_LENGTH, k.bytes);
    out = if accepts {
        out.header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_ENCODING, "deflate")
    } else {
        out.header(header::CONTENT_TYPE, "application/zlib")
    };
    out.body(body_of(file, k.bytes)).unwrap()
}

/// Hourly: the mosaics no one read for `[devices] keep_days`, and those an earlier generation made.
pub(crate) async fn sweep(app: &App) {
    let dir = app.config.server.cache_dir.join("mosaic");
    let keep = Duration::from_secs(app.config.devices.keep_days.max(1) * 24 * 3600);
    let current = format!(".m{MOSAIC_GENERATION}.");
    let _ = tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let now = SystemTime::now();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| now.duration_since(t).unwrap_or_default() > keep);
            if old || !name.contains(&current) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        http::{HeaderValue, Request},
    };
    use std::io::Read;
    use tower::ServiceExt;

    /// A header's value as text, empty where there is none.
    fn text(v: Option<&HeaderValue>) -> &str {
        v.and_then(|v| v.to_str().ok()).unwrap_or("")
    }

    #[test]
    fn a_range_is_read_as_http_reads_it() {
        assert_eq!(ranged(None, 100), Ranged::Whole);
        assert_eq!(ranged(Some("bytes=0-9"), 100), Ranged::Part(0, 10));
        assert_eq!(ranged(Some("bytes=90-"), 100), Ranged::Part(90, 100));
        assert_eq!(ranged(Some("bytes=-10"), 100), Ranged::Part(90, 100));
        assert_eq!(ranged(Some("bytes=-500"), 100), Ranged::Part(0, 100));
        assert_eq!(ranged(Some("bytes=50-500"), 100), Ranged::Part(50, 100));
        assert_eq!(ranged(Some("bytes=100-"), 100), Ranged::Outside);
        assert_eq!(ranged(Some("bytes=-0"), 100), Ranged::Outside);
        assert_eq!(ranged(Some("bytes=0-1,5-6"), 100), Ranged::Whole);
        assert_eq!(ranged(Some("bytes=9-3"), 100), Ranged::Whole);
        assert_eq!(ranged(Some("items=0-1"), 100), Ranged::Whole);
    }

    /// A server with one photo folder, mounted as `crate::router` mounts it (its compression too), and a phone paired
    /// with it; the library opened to it where `library`.
    struct Phone {
        tmp: tempfile::TempDir,
        app: Arc<App>,
        routes: Router,
        token: String,
    }

    impl Phone {
        async fn new(library: bool) -> Phone {
            let tmp = tempfile::tempdir().unwrap();
            let (photos, web) = (tmp.path().join("photos"), tmp.path().join("web"));
            std::fs::create_dir_all(&photos).unwrap();
            std::fs::create_dir_all(&web).unwrap();
            std::fs::write(web.join("index.html"), "<!doctype html>").unwrap();
            let mut config = crate::config::Config::default();
            config.server.state_dir = tmp.path().join("state");
            config.server.cache_dir = tmp.path().join("cache");
            config
                .roots
                .push(crate::config::Root::new("Photos", &photos));
            let app = App::new(config).unwrap();
            let routes = crate::router(app.clone(), crate::web_dir(&web));
            let mut p = Phone {
                tmp,
                app,
                routes,
                token: String::new(),
            };
            let (_, pairing) = p.get_json("POST", "/api/devices/pairings", None).await;
            let pair = Request::builder()
                .method("POST")
                .uri(crate::devices::PAIR)
                .header("x-forwarded-proto", "https")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "code": pairing["code"], "name": "Test phone" }).to_string(),
                ))
                .unwrap();
            let paired: Value = serde_json::from_slice(
                &axum::body::to_bytes(
                    p.routes.clone().oneshot(pair).await.unwrap().into_body(),
                    usize::MAX,
                )
                .await
                .unwrap(),
            )
            .unwrap();
            p.token = paired["token"].as_str().unwrap().to_string();
            if library {
                let id = paired["deviceId"].as_str().unwrap();
                let (status, _) = p
                    .get_json(
                        "PUT",
                        &format!("/api/devices/{id}/grants"),
                        Some(json!({ "library": true })),
                    )
                    .await;
                assert_eq!(status, StatusCode::OK);
            }
            p
        }

        /// The browser's request (no token), its status and JSON.
        async fn get_json(
            &self,
            method: &str,
            uri: &str,
            body: Option<Value>,
        ) -> (StatusCode, Value) {
            let r = Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
                .unwrap();
            let resp = self.routes.clone().oneshot(r).await.unwrap();
            let status = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            (
                status,
                serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            )
        }

        /// The phone's `GET`, with `headers`: the answer's status, headers and body.
        async fn get(&self, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Bytes) {
            let mut r = Request::builder()
                .uri(uri)
                .header("x-forwarded-proto", "https")
                .header(header::AUTHORIZATION, format!("Bearer {}", self.token));
            for (k, v) in headers {
                r = r.header(*k, *v);
            }
            let resp = self
                .routes
                .clone()
                .oneshot(r.body(Body::empty()).unwrap())
                .await
                .unwrap();
            let (parts, body) = resp.into_parts();
            let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            (parts.status, parts.headers, bytes)
        }

        /// `from` copied into the photo folder as `name`, and opened as the browser opens it (its key recorded, as
        /// the worker would give it): its key.
        async fn photo(&self, from: &FsPath, name: &str) -> String {
            let path = self.tmp.path().join("photos").join(name);
            std::fs::copy(from, &path).unwrap();
            let key = tonality_xmp::sha1_file(&path).unwrap();
            let rec = AssetRecord {
                path,
                file_name: name.into(),
            };
            self.app.store.put("assets", &key, &rec).await.unwrap();
            key
        }
    }

    /// `a` and `b` the same, their numbers as LibRaw's `float`s: JSON's text of an `f32` reads back an ulp off as
    /// an `f64`.
    fn same_in_f32(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                x.as_f64().map(|v| v as f32) == y.as_f64().map(|v| v as f32)
            }
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_in_f32(x, y))
            }
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len()
                    && x.iter()
                        .all(|(k, v)| y.get(k).is_some_and(|w| same_in_f32(v, w)))
            }
            _ => a == b,
        }
    }

    /// A fixture under `testdata/cache` (git-ignored: the owner's photos), or `None`, saying so.
    fn fixture(name: &str) -> Option<PathBuf> {
        let root = std::env::var_os("TONALITY_FIXTURES")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/cache")
            });
        let path = root.join(name);
        if path.is_file() {
            Some(path)
        } else {
            eprintln!("skipped: no {} among the fixtures", path.display());
            None
        }
    }

    /// The photo's file and its mosaic are the library's: refused without the grant, and a photo the server doesn't
    /// know (or a copy it doesn't have) is unknown.
    #[tokio::test]
    async fn the_original_and_the_mosaic_are_the_librarys() {
        let key = "0".repeat(40);
        let asks = |key: &str| {
            [
                format!("{AT}/assets/{key}/original"),
                format!("{AT}/assets/{key}/mosaic"),
                format!("{AT}/assets/{key}/mosaic/data"),
            ]
        };
        let closed = Phone::new(false).await;
        let made = closed.tmp.path().join("a.NEF");
        std::fs::write(&made, b"not a photo").unwrap();
        let known = closed.photo(&made, "a.NEF").await;
        for uri in asks(&known) {
            let (status, _, _) = closed.get(&uri, &[]).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{uri} without the library");
        }
        let open = Phone::new(true).await;
        for uri in asks(&key)
            .into_iter()
            .chain(asks("not-a-key"))
            .chain(asks(&format!("{key}~c0000000")))
        {
            let (status, _, _) = open.get(&uri, &[]).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{uri}: nothing this server has"
            );
        }
    }

    /// The original as it is on disk, whole and by ranges, with its key as its `ETag`, its type and its name, and
    /// never compressed on the way.
    #[tokio::test]
    async fn the_original_is_served_with_ranges() {
        let phone = Phone::new(true).await;
        let made = phone.tmp.path().join("made.bin");
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&made, &bytes).unwrap();
        let key = phone.photo(&made, "Été 1.NEF").await;
        let uri = format!("{AT}/assets/{key}/original");
        let (status, h, body) = phone.get(&uri, &[("accept-encoding", "br, gzip")]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(&body[..], &bytes[..]);
        let etag = format!("\"{key}\"");
        assert_eq!(text(h.get(header::ETAG)), etag);
        assert_eq!(text(h.get(header::CONTENT_TYPE)), "image/x-nikon-nef");
        assert_eq!(text(h.get(header::ACCEPT_RANGES)), "bytes");
        assert!(
            h.get(header::CONTENT_ENCODING).is_none(),
            "a RAW file isn't compressed again"
        );
        assert_eq!(text(h.get(header::CONTENT_LENGTH)), bytes.len().to_string());
        assert_eq!(
            text(h.get(header::CONTENT_DISPOSITION)),
            "attachment; filename=\"_t_ 1.NEF\"; filename*=UTF-8''%C3%89t%C3%A9%201.NEF"
        );
        let (status, h, body) = phone.get(&uri, &[("range", "bytes=1000-1999")]).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], &bytes[1000..2000]);
        assert_eq!(text(h.get(header::CONTENT_RANGE)), "bytes 1000-1999/300000");
        let (status, _, body) = phone.get(&uri, &[("range", "bytes=-16")]).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(&body[..], &bytes[bytes.len() - 16..]);
        let (status, h, _) = phone.get(&uri, &[("range", "bytes=300000-")]).await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(text(h.get(header::CONTENT_RANGE)), "bytes */300000");
        // A range of a file the client no longer holds is the whole of this one.
        let (status, _, body) = phone
            .get(&uri, &[("range", "bytes=0-9"), ("if-range", "\"other\"")])
            .await;
        assert_eq!((status, body.len()), (StatusCode::OK, bytes.len()));
        let (status, _, body) = phone.get(&uri, &[("if-none-match", &etag)]).await;
        assert_eq!((status, body.len()), (StatusCode::NOT_MODIFIED, 0));
    }

    /// The fixture the mosaic tests read: a NIKON D5's NEF (`dev/release/fixtures.tsv`).
    const D5: &str = "library/2026/10.October/2026-10-27/cm_5639.NEF";

    /// What LibRaw unpacked of a NEF: the description says its size and LibRaw's numbers, the samples come back
    /// deflated and inflate to exactly LibRaw's, and the second request is answered from the cache.
    #[tokio::test]
    async fn the_mosaic_is_libraws_and_kept() {
        let Some(nef) = fixture(D5) else {
            return;
        };
        let phone = Phone::new(true).await;
        let key = phone.photo(&nef, "cm_5639.NEF").await;
        let uri = format!("{AT}/assets/{key}/mosaic");
        let started = std::time::Instant::now();
        let (status, h, body) = phone.get(&uri, &[]).await;
        let first = started.elapsed();
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let d: Value = serde_json::from_slice(&body).unwrap();
        let raw = tonality_raw::RawFile::open(&nef).unwrap();
        let m = raw.mosaic().unwrap();
        let r = raw.readings();
        let s = &d["samples"];
        assert_eq!(d["assetKey"], json!(key));
        assert_eq!(
            (s["width"].as_u64(), s["height"].as_u64()),
            (Some(m.width as u64), Some(m.height as u64))
        );
        assert_eq!((m.width, m.height), (r.width, r.height), "the visible area");
        assert_eq!(s["length"], json!(m.data.len() * 2));
        assert_eq!(s["route"], json!(format!("{uri}/data")));
        assert_eq!(
            s["asUnpacked"],
            json!(true),
            "a NEF's samples are LibRaw's own"
        );
        assert!(
            same_in_f32(&d["readings"], &serde_json::to_value(&r).unwrap()),
            "the readings are LibRaw's: {}",
            d["readings"]
        );
        assert_eq!(d["readings"]["make"], json!("Nikon"));
        let i = &d["ingest"];
        assert!(same_in_f32(&i["black"], &json!(m.black)));
        assert!(same_in_f32(&i["white"], &json!(m.white)));
        assert_eq!(i["pattern"], json!(m.pattern));
        assert_eq!(
            (i["period"].clone(), i["crop"].clone()),
            (json!(2), Value::Null)
        );
        assert_eq!(i["wb"][1], json!(1.0));
        assert!(i["clip"].as_f64().is_some_and(|c| c > 0.5 && c <= 0.985));
        assert!(i["color"]["calibrations"][0]["xyzToCamera"].is_array());
        let etag = text(h.get(header::ETAG)).to_string();
        assert!(etag.starts_with('"'));

        // The samples, inflated by a client that undoes the encoding itself and by one that is given the stream.
        let (status, h, deflated) = phone
            .get(
                &format!("{uri}/data"),
                &[("accept-encoding", "gzip, deflate, br")],
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text(h.get(header::CONTENT_ENCODING)), "deflate");
        assert_eq!(text(h.get(header::ETAG)), s["etag"].as_str().unwrap());
        assert_eq!(deflated.len() as u64, s["bytes"].as_u64().unwrap());
        let mut inflated = Vec::new();
        flate2::read::ZlibDecoder::new(&deflated[..])
            .read_to_end(&mut inflated)
            .unwrap();
        let samples: Vec<u16> = inflated
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        assert!(samples == m.data, "the inflated samples are LibRaw's");
        // Apple's COMPRESSION_ZLIB reads raw DEFLATE: the stream past zlib's two-byte header inflates the same.
        let mut raw_deflate = Vec::new();
        flate2::read::DeflateDecoder::new(&deflated[2..])
            .read_to_end(&mut raw_deflate)
            .unwrap();
        assert!(raw_deflate == inflated);
        eprintln!(
            "{}x{}: {} MB of samples, {} MB deflated ({:.1} %), made in {first:.2?}",
            m.width,
            m.height,
            inflated.len() >> 20,
            deflated.len() >> 20,
            100.0 * deflated.len() as f64 / inflated.len() as f64
        );
        let (status, h, same) = phone.get(&format!("{uri}/data"), &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text(h.get(header::CONTENT_TYPE)), "application/zlib");
        assert!(
            h.get(header::CONTENT_ENCODING).is_none(),
            "not compressed again"
        );
        assert!(same == deflated);

        // The second time, from the cache: as fast as reading a file, and the same answer.
        let started = std::time::Instant::now();
        let (status, _, again) = phone.get(&uri, &[]).await;
        let second = started.elapsed();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(again, body);
        assert!(second < first / 4, "kept: {second:?} after {first:?}");
        let (status, _, _) = phone.get(&uri, &[("if-none-match", &etag)]).await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
        let (status, _, _) = phone
            .get(
                &format!("{uri}/data"),
                &[("if-none-match", s["etag"].as_str().unwrap())],
            )
            .await;
        assert_eq!(status, StatusCode::NOT_MODIFIED);
        let kept = phone.tmp.path().join("cache/mosaic");
        assert_eq!(
            std::fs::read_dir(&kept).unwrap().count(),
            2,
            "its description and samples"
        );

        // What no one read for the days kept goes.
        let old = SystemTime::now()
            - Duration::from_secs(phone.app.config.devices.keep_days * 24 * 3600 + 60);
        for e in std::fs::read_dir(&kept).unwrap().flatten() {
            std::fs::File::options()
                .write(true)
                .open(e.path())
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
        sweep(&phone.app).await;
        assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 0);
    }

    /// A file LibRaw refuses is answered `422` with a sentence, and the refusal is kept; so is a developed picture.
    #[tokio::test]
    async fn a_file_libraw_refuses_has_no_mosaic() {
        let phone = Phone::new(true).await;
        let made = phone.tmp.path().join("broken.NEF");
        std::fs::write(&made, vec![0x5au8; 4096]).unwrap();
        let key = phone.photo(&made, "broken.NEF").await;
        for uri in [
            format!("{AT}/assets/{key}/mosaic"),
            format!("{AT}/assets/{key}/mosaic/data"),
        ] {
            let (status, _, body) = phone.get(&uri, &[]).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            let why = String::from_utf8_lossy(&body);
            assert!(why.starts_with("LibRaw can't unpack broken.NEF ("), "{why}");
        }
        assert!(
            phone
                .tmp
                .path()
                .join(format!("cache/mosaic/{key}.m{MOSAIC_GENERATION}.refused"))
                .is_file()
        );
        // Its file is still the phone's to fetch.
        let (status, _, body) = phone.get(&format!("{AT}/assets/{key}/original"), &[]).await;
        assert_eq!((status, body.len()), (StatusCode::OK, 4096));
        // A JPEG XL DNG, which LibRaw parses but can't unpack (an iPhone 17 Pro's), where the fixture is here.
        if let Some(dng) = fixture("subj/IMG_3752.dng") {
            let key = phone.photo(&dng, "IMG_3752.dng").await;
            let (status, _, body) = phone.get(&format!("{AT}/assets/{key}/mosaic"), &[]).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            eprintln!("{}", String::from_utf8_lossy(&body));
        }
    }
}
