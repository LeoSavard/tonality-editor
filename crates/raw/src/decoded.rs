// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Non-RAW sources: JPEG, PNG and TIFF decoded in-process, HEIC through an external decoder.
//!
//! These arrive already demosaiced, white-balanced, tone-mapped and gamma-encoded, so they skip the ingest
//! stages that assume a mosaic (hot pixels, demosaic, highlight reconstruction) and join the pipeline where
//! the RAW path does: linear light, in the source's own primaries, orientation not yet applied.
//!
//! The colour model needs no special case downstream. `SourceSpace::camera_color` hands the develop pass a
//! `CameraColor` whose "camera" space *is* sRGB, Display P3 or Adobe RGB, with unity as-shot multipliers — so
//! `camera::resolve` returns unity multipliers and the correct primaries matrix, and temperature and tint
//! become relative shifts around D65 rather than an illuminant estimate. That is what they can mean here:
//! the white balance was baked in by whatever wrote the file, and there is no sensor data to re-derive it
//! from. See docs/history/ROADMAP.md, "Editing non-RAW images". Which space, and so which transfer curve, comes from
//! the file's ICC profile description or, for a camera's Adobe RGB JPEG that carries none, its EXIF
//! (`SourceSpace::from_tags`); any other profile is still read as sRGB (the review's D10).
//!
//! **HEIC decoding is deliberately not built in.** libheif is LGPL-3.0-or-later, which this Apache-2.0 image
//! cannot link (CLAUDE.md), and HEVC carries patent-pool exposure separate from any copyright licence. So
//! HEIC is decoded by running a separate program, if the operator installed one — the same boundary the
//! image already documents for ExifTool. The published image ships no HEIF decoder and reports HEIC as
//! unsupported; a deployment opts in by installing one.

use crate::{RawInfo, SensorKind, SourceKind};
use std::path::Path;

/// Environment override for the HEIC decode command, with `%i` and `%o` standing for the input and output
/// paths, e.g. `magick %i png48:%o`. Unset means "look for a decoder we know how to drive".
pub const HEIF_DECODER_ENV: &str = "TONALITY_HEIF_DECODER";

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("{0} is not an image Tonalité can open")]
    Unsupported(String),
    #[error(
        "HEIC needs an external decoder, and none is installed. Set {HEIF_DECODER_ENV}, or install one \
             (for example libheif-examples or ImageMagick) — the published image ships none, because the \
             HEIF decoders available are LGPL and HEVC is patent-encumbered."
    )]
    NoHeifDecoder,
    #[error("the HEIC decoder failed: {0}")]
    HeifDecoder(String),
    #[error("{0}")]
    Decode(String),
}

/// The colour space a decoded non-RAW image already lives in. Defined in `tonality_color`, beside the camera
/// model it stands in for, so the browser's wasm can build the same colour model for a photo it decoded itself.
pub use tonality_color::camera::SourceSpace;

/// Linear RGBA in the source's own primaries, orientation not yet applied — the same shape the RAW path
/// hands the worker, so downsampling, the focus measure and the develop pass are all unchanged.
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<f32>,
    /// Rotation *still owed* to these pixels, in LibRaw's numbering — zero when the decoder already applied
    /// it. Distinct from `Exif::orientation_flip`, which describes the source however it was decoded; mixing
    /// the two is how an image ends up rotated twice or not at all.
    pub pending_flip: i32,
    pub space: SourceSpace,
    /// The image's own transparency, where it has some (a PNG's or a TIFF's alpha, a palette's transparent
    /// colours): one value a pixel, in `rgba`'s order, straight (not multiplied into the colour), 0 transparent to
    /// 1 opaque. `None` where the file has no alpha or every pixel is opaque. `rgba`'s alpha stays zero (see
    /// `to_linear_rgba`): a picture laid over a film reads this one (docs/VIDEO.md, "Overlays").
    pub alpha: Option<Vec<f32>>,
}

/// Files handled here rather than by LibRaw: an already-developed image, told by its content
/// (`formats::is_developed`), whatever it is called. The extension lists live in `formats` so the api can answer
/// "will this open?" without depending on LibRaw.
pub fn is_supported(path: &Path) -> bool {
    crate::formats::is_developed(path)
}

/// The decoder for `path`: by its content, then by its extension where the content says nothing more (a file
/// that can't be read: the decoder then reports why).
fn kind(path: &Path) -> String {
    use crate::formats::Content;
    match crate::formats::sniff(path) {
        Some(Content::Jpeg) => "jpeg".into(),
        Some(Content::Png) => "png".into(),
        Some(Content::Heif) => "heif".into(),
        Some(Content::Tiff) => "tiff".into(),
        _ => extension(path),
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// The source's transfer function (`SourceSpace::decode`) over a lookup table — exact for integer input, and
/// much faster than a `powf` per sample on a 36-megapixel frame.
fn linear_lut(levels: usize, space: SourceSpace) -> Vec<f32> {
    (0..levels)
        .map(|i| space.decode(i as f32 / (levels - 1) as f32))
        .collect()
}

/// Decoded samples, kept in their own width so an 8-bit frame doesn't pay for a widening copy — at 36
/// megapixels that copy alone is a couple of hundred megabytes.
enum Samples {
    Eight(Vec<u8>),
    Sixteen(Vec<u16>),
}

/// Interleaved integer samples → linear RGBA f32. `channels` is 1 (grey), 2 (grey + alpha), 3 or 4; the
/// fourth value of each pixel is the source's own alpha for now, straight, 1 where it has none.
///
/// `decode` takes that alpha out (`Decoded::alpha`) and leaves **zero** in its place. Downstream, alpha is not
/// opacity: it is the fraction of the pixel clipped at the sensor, which only a RAW has. (The develop pass also
/// turns highlight blending off for developed files, so this is the honest value rather than a load-bearing one.)
fn to_linear_rgba(samples: &Samples, channels: usize, space: SourceSpace) -> Vec<f32> {
    let full = match samples {
        Samples::Eight(_) => 255,
        Samples::Sixteen(_) => 65535,
    };
    to_linear_rgba_scaled(samples, channels, space, full)
}

/// `to_linear_rgba` where full scale is `maxval` rather than the width of the sample type — PNM's header names
/// its own maximum, and anything other than 255 or 65535 was being read against the full width of the type
/// instead, which renders a 10-bit PGM 64× dark (D12). Samples above `maxval` are clamped: a malformed file
/// would otherwise index past the table.
fn to_linear_rgba_scaled(
    samples: &Samples,
    channels: usize,
    space: SourceSpace,
    maxval: usize,
) -> Vec<f32> {
    fn convert<T: Copy>(
        samples: &[T],
        channels: usize,
        levels: usize,
        space: SourceSpace,
        index: impl Fn(T) -> usize,
    ) -> Vec<f32> {
        let lut = linear_lut(levels, space);
        let index = |s: T| index(s).min(levels - 1);
        let full = (levels - 1) as f32;
        let mut out = Vec::with_capacity(samples.len() / channels * 4);
        for p in samples.chunks_exact(channels) {
            let (r, g, b) = if channels < 3 {
                (p[0], p[0], p[0])
            } else {
                (p[0], p[1], p[2])
            };
            out.push(lut[index(r)]);
            out.push(lut[index(g)]);
            out.push(lut[index(b)]);
            // Alpha is linear already: coverage, not light.
            out.push(match channels {
                2 | 4 => index(p[channels - 1]) as f32 / full,
                _ => 1.0,
            });
        }
        out
    }
    let levels = maxval.clamp(1, 65535) + 1;
    match samples {
        Samples::Eight(v) => convert(v, channels, levels, space, |s| s as usize),
        Samples::Sixteen(v) => convert(v, channels, levels, space, |s| s as usize),
    }
}

/// Binary PPM/PGM (P5, P6). This is the fast road out of an external decoder: compressing a 36-megapixel
/// frame to PNG costs about twenty seconds of deflate, and writing it raw costs two.
fn decode_pnm(bytes: &[u8], space: SourceSpace) -> Result<(u32, u32, Vec<f32>), DecodeError> {
    let bad = |what: &str| DecodeError::Decode(format!("PNM: {what}"));
    let mut fields: Vec<u64> = Vec::new();
    let mut magic = None;
    let mut at = 0usize;
    // Header tokens are whitespace-separated, and `#` comments may appear wherever whitespace may.
    while at < bytes.len() && fields.len() < 3 {
        match bytes[at] {
            b'#' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            c if c.is_ascii_whitespace() => at += 1,
            _ => {
                let start = at;
                while at < bytes.len() && !bytes[at].is_ascii_whitespace() {
                    at += 1;
                }
                let token =
                    std::str::from_utf8(&bytes[start..at]).map_err(|_| bad("unreadable header"))?;
                match magic {
                    None => magic = Some(token.to_string()),
                    Some(_) => {
                        fields.push(token.parse().map_err(|_| bad("non-numeric header field"))?)
                    }
                }
            }
        }
    }
    let channels = match magic.as_deref() {
        Some("P6") => 3,
        Some("P5") => 1,
        other => {
            return Err(bad(&format!(
                "unsupported magic {other:?}; only binary P5 and P6 are read"
            )));
        }
    };
    let [width, height, maxval] = fields[..] else {
        return Err(bad("truncated header"));
    };
    // The header's own maximum, which the samples are scaled against. 255 and 65535 are what Tonalité's own
    // HEIF conversion writes; anything else was read against the full width of the sample type instead, so a
    // 10-bit PGM came out 64× dark with no error (D12).
    if maxval == 0 || maxval > 65535 {
        return Err(bad(&format!(
            "maximum value {maxval} is out of range (1…65535)"
        )));
    }
    if width == 0 || height == 0 {
        return Err(bad(&format!("empty image ({width}x{height})")));
    }
    // Exactly one whitespace byte separates the header from the samples.
    let data = bytes.get(at + 1..).ok_or_else(|| bad("no sample data"))?;
    let count = (width as usize) * (height as usize) * channels;
    let samples = if maxval > 255 {
        let wanted = count * 2;
        if data.len() < wanted {
            return Err(bad("sample data is short"));
        }
        Samples::Sixteen(
            data[..wanted]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_be_bytes(*b))
                .collect(),
        )
    } else {
        if data.len() < count {
            return Err(bad("sample data is short"));
        }
        Samples::Eight(data[..count].to_vec())
    };
    Ok((
        width as u32,
        height as u32,
        to_linear_rgba_scaled(&samples, channels, space, maxval as usize),
    ))
}

fn decode_jpeg(bytes: &[u8], space: SourceSpace) -> Result<(u32, u32, Vec<f32>), DecodeError> {
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    // Pinned, not inherited. `output_colorspace()` reports this option rather than anything about the file, and
    // a four-component JPEG — CMYK, or Adobe's YCCK — would otherwise reach `to_linear_rgba` as three colours
    // plus an alpha, which reads cyan, magenta and yellow as red, green and blue (D12). zune converts both to
    // RGB when RGB is asked for; asking is what makes that true rather than a default that may move.
    decoder.set_options(
        zune_jpeg::zune_core::options::DecoderOptions::default()
            .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGB),
    );
    let pixels = decoder
        .decode()
        .map_err(|e| DecodeError::Decode(format!("JPEG: {e}")))?;
    let info = decoder
        .info()
        .ok_or_else(|| DecodeError::Decode("JPEG has no frame header".into()))?;
    let out = decoder
        .output_colorspace()
        .ok_or_else(|| DecodeError::Decode("JPEG has no colour space".into()))?;
    let channels = out.num_components();
    // Having asked for RGB, anything else means a conversion zune declined to make. Say so rather than
    // rendering whatever the channels happen to hold.
    if !matches!(
        out,
        zune_jpeg::zune_core::colorspace::ColorSpace::RGB
            | zune_jpeg::zune_core::colorspace::ColorSpace::Luma
    ) {
        return Err(DecodeError::Decode(format!(
            "JPEG: {out:?} isn't converted to RGB"
        )));
    }
    let wanted = (info.width as usize) * (info.height as usize) * channels;
    if pixels.len() < wanted {
        return Err(DecodeError::Decode(format!(
            "JPEG: {} samples for a {}x{} image in {channels} channels",
            pixels.len(),
            info.width,
            info.height
        )));
    }
    Ok((
        info.width as u32,
        info.height as u32,
        to_linear_rgba(&Samples::Eight(pixels), channels, space),
    ))
}

fn decode_png(bytes: &[u8], space: SourceSpace) -> Result<(u32, u32, Vec<f32>), DecodeError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Palette and 1/2/4-bit files arrive as indices or packed bits otherwise: a palette PNG read as grey
    // indices, and grey + alpha as two channels the converter indexed three deep and panicked on.
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder
        .read_info()
        .map_err(|e| DecodeError::Decode(format!("PNG: {e}")))?;
    let mut buf = vec![
        0u8;
        reader
            .output_buffer_size()
            .ok_or_else(|| DecodeError::Decode("PNG too large".into()))?
    ];
    let frame = reader
        .next_frame(&mut buf)
        .map_err(|e| DecodeError::Decode(format!("PNG: {e}")))?;
    let info = reader.info();
    let channels = frame.color_type.samples();
    let used = &buf[..frame.buffer_size()];
    let samples = match frame.bit_depth {
        png::BitDepth::Sixteen => Samples::Sixteen(
            used.as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_be_bytes(*b))
                .collect(),
        ),
        _ => Samples::Eight(used.to_vec()),
    };
    Ok((
        info.width,
        info.height,
        to_linear_rgba(&samples, channels, space),
    ))
}

/// The alpha `rgba` carries (`to_linear_rgba`'s, straight), taken out and zero left in its place: `None` where
/// every pixel is opaque, so an image without transparency costs nothing more than this one pass.
fn take_alpha(rgba: &mut [f32]) -> Option<Vec<f32>> {
    let pixels = rgba.len() / 4;
    let mut alpha: Option<Vec<f32>> = None;
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = std::mem::take(&mut px[3]);
        match &mut alpha {
            Some(kept) => kept.push(a),
            None if a < 1.0 => {
                let mut kept = Vec::with_capacity(pixels);
                kept.resize(i, 1.0);
                kept.push(a);
                alpha = Some(kept);
            }
            None => {}
        }
    }
    alpha
}

fn decode_tiff(bytes: &[u8], space: SourceSpace) -> Result<(u32, u32, Vec<f32>), DecodeError> {
    use tiff::decoder::DecodingResult;
    let mut decoder = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes))
        .map_err(|e| DecodeError::Decode(format!("TIFF: {e}")))?;
    let (width, height) = decoder
        .dimensions()
        .map_err(|e| DecodeError::Decode(format!("TIFF: {e}")))?;
    let colour = decoder
        .colortype()
        .map_err(|e| DecodeError::Decode(format!("TIFF: {e}")))?;
    let channels = match colour {
        tiff::ColorType::Gray(_) => 1,
        tiff::ColorType::RGB(_) => 3,
        tiff::ColorType::RGBA(_) => 4,
        other => {
            return Err(DecodeError::Decode(format!(
                "TIFF colour type {other:?} isn't supported"
            )));
        }
    };
    // Associated alpha (`ExtraSamples` 1): the colour is stored multiplied by it, and divided back out here so
    // that the alpha is straight, as every other file's. Unassociated (2), or none said: straight already.
    let associated = channels == 4
        && decoder
            .find_tag_unsigned_vec::<u16>(tiff::tags::Tag::ExtraSamples)
            .ok()
            .flatten()
            .is_some_and(|e| e.first() == Some(&1));
    let samples = match decoder
        .read_image()
        .map_err(|e| DecodeError::Decode(format!("TIFF: {e}")))?
    {
        DecodingResult::U8(mut v) => {
            if associated {
                straighten(&mut v, |c| c as u8);
            }
            Samples::Eight(v)
        }
        DecodingResult::U16(mut v) => {
            if associated {
                straighten(&mut v, |c| c as u16);
            }
            Samples::Sixteen(v)
        }
        _ => {
            return Err(DecodeError::Decode(
                "TIFF sample format isn't supported".into(),
            ));
        }
    };
    Ok((width, height, to_linear_rgba(&samples, channels, space)))
}

/// RGBA samples whose colour was multiplied by their alpha (as stored) made straight: each colour divided by its
/// alpha, rounded, none past full scale; a transparent pixel's colour black.
fn straighten<T: Copy + Into<u64>>(samples: &mut [T], back: impl Fn(u64) -> T) {
    let full = (1u64 << (8 * std::mem::size_of::<T>())) - 1;
    for p in samples.as_chunks_mut::<4>().0 {
        let a: u64 = p[3].into();
        for c in &mut p[..3] {
            let v: u64 = (*c).into();
            *c = back((v * full + a / 2).checked_div(a).map_or(0, |q| q.min(full)));
        }
    }
}

/// Commands we know how to drive, tried in order when the environment doesn't name one.
///
/// ImageMagick is asked for 16-bit PPM: uncompressed, so a 36-megapixel frame costs about two seconds
/// instead of the twenty PNG's deflate would, and 16 bits keeps whatever precision a 10-bit HDR HEIC had.
/// This is the fallback, not the default: it's not what `--build-arg HEIF=1` actually installs.
///
/// `heif-convert` (from `libheif-examples`, what the Dockerfile really installs) is asked for TIFF, not PNG —
/// checked, not assumed, after finding this exact spot was the whole reason a HEIC "decode" was taking
/// several seconds despite the underlying HEVC decode measuring well under half a second on its own: PNG's
/// default compression on a 12-megapixel frame measured 3.6 s here, `--png-compression-level 0` measured
/// 895 ms, and TIFF (heif-convert's other lossless option, and the one with no compression flag to reach
/// for) measured 340 ms — an order of magnitude faster than what was actually shipping, because `decode()`'s
/// extension detection matched the *template string* for "tif" and found none in `heif-convert %i %o`, so it
/// silently fell through to PNG.
const HEIF_COMMANDS: &[&str] = &[
    "magick %i -depth 16 ppm:%o",
    "convert %i -depth 16 ppm:%o",
    "heif-convert %i %o",
];

fn heif_command() -> Option<String> {
    if let Ok(configured) = std::env::var(HEIF_DECODER_ENV)
        && !configured.trim().is_empty()
    {
        return Some(configured);
    }
    HEIF_COMMANDS
        .iter()
        .find(|c| which(c.split_whitespace().next().unwrap_or_default()))
        .map(|c| c.to_string())
}

/// What the command will write, read back off the template so a custom `TONALITY_HEIF_DECODER` naming `ppm:`
/// or `.tif` is handled without a second setting to keep in step. `heif-convert` picks its output format
/// from the output filename's extension with no format flag to grep for in the template text, so it's
/// matched on the program name explicitly rather than joining the fall-through "else" this got wrong before.
fn heif_output_extension(template: &str) -> &'static str {
    let t = template.to_ascii_lowercase();
    if t.contains("ppm") || t.contains("pnm") {
        "ppm"
    } else if t.contains("tif") || t.trim_start().starts_with("heif-convert") {
        "tif"
    } else {
        "png"
    }
}

fn which(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

/// Run an external decoder over `path` and read back what it wrote. Nothing licensed runs in this process:
/// this is a `Command`, not a link.
fn decode_heif(path: &Path, space: SourceSpace) -> Result<(u32, u32, Vec<f32>), DecodeError> {
    let (bytes, written) = run_heif_decoder(path)?;
    match written {
        "ppm" => decode_pnm(&bytes, space),
        "tif" => decode_tiff(&bytes, space),
        _ => decode_png(&bytes, space),
    }
}

/// The external decoder run over `path`, decoding its primary image: the file it wrote, and what kind of file
/// that is (`"ppm"`, `"tif"` or `"png"`, `heif_output_extension`). Also how a gain map is decoded (`gainmap`).
pub(crate) fn run_heif_decoder(path: &Path) -> Result<(Vec<u8>, &'static str), DecodeError> {
    let template = heif_command().ok_or(DecodeError::NoHeifDecoder)?;
    let dir = tempfile::tempdir().map_err(|e| DecodeError::HeifDecoder(e.to_string()))?;
    let out = dir
        .path()
        .join(format!("decoded.{}", heif_output_extension(&template)));

    let mut parts = template.split_whitespace().map(|part| {
        part.replace("%i", &path.to_string_lossy())
            .replace("%o", &out.to_string_lossy())
    });
    let program = parts
        .next()
        .ok_or_else(|| DecodeError::HeifDecoder("empty decoder command".into()))?;
    let result = std::process::Command::new(&program)
        .args(parts)
        .output()
        .map_err(|e| DecodeError::HeifDecoder(format!("running {program}: {e}")))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        return Err(DecodeError::HeifDecoder(format!(
            "{program} exited {}: {}",
            result.status,
            stderr.trim()
        )));
    }
    let bytes = std::fs::read(&out)
        .map_err(|e| DecodeError::HeifDecoder(format!("reading {}: {e}", out.display())))?;
    Ok((bytes, heif_output_extension(&template)))
}

/// Rotation still owed to a decoder's output, given the file's EXIF Orientation and the decoder that will
/// have run for its extension.
///
/// HEIC's rotation is spent before we ever see the pixels: HEIF specifies "irot"/"imir" as transform
/// properties of the coded image itself, and libheif applies them unconditionally while decoding —
/// independent of, and not necessarily consistent with, the separate legacy EXIF Orientation tag
/// `orientation_flip` came from. Confirmed empirically, not assumed: forcing a HEIC's EXIF Orientation to
/// different values with exiftool and decoding through ImageMagick produced byte-identical pixels every
/// time. An earlier version of this function tried to detect an already-rotated decode from a width/height
/// swap, which happens to work for 90°/270° but has no signal at all for 180° — an orientation-3 HEIC came
/// out upside down, decoded correctly by libheif and then flipped again downstream. JPEG, PNG and TIFF
/// decoders are "dumb": they hand back exactly the stored pixel grid, so those still need the EXIF rotation
/// applied.
fn pending_flip_for(extension: &str, orientation_flip: i32) -> i32 {
    match extension {
        "heic" | "heif" => 0,
        _ => orientation_flip,
    }
}

/// Decode a non-RAW image, given what its EXIF says — the orientation (in `RgbaF32::oriented`'s numbering)
/// and the colour space its ICC profile claims; `RawInfo` carries both once ingest has read them. When the decoder has already applied the
/// rotation, the returned `flip` is zero so the worker doesn't rotate twice.
pub fn decode(
    path: &Path,
    orientation_flip: i32,
    space: SourceSpace,
) -> Result<Decoded, DecodeError> {
    let ext = kind(path);
    let (width, height, rgba) = match ext.as_str() {
        "heic" | "heif" => decode_heif(path, space)?,
        _ => {
            let bytes = std::fs::read(path)
                .map_err(|e| DecodeError::Decode(format!("reading {}: {e}", path.display())))?;
            match ext.as_str() {
                "jpg" | "jpeg" => decode_jpeg(&bytes, space)?,
                "png" => decode_png(&bytes, space)?,
                "tif" | "tiff" => decode_tiff(&bytes, space)?,
                _ => return Err(DecodeError::Unsupported(path.display().to_string())),
            }
        }
    };

    let mut rgba = rgba;
    let alpha = take_alpha(&mut rgba);
    Ok(Decoded {
        width,
        height,
        rgba,
        pending_flip: pending_flip_for(&ext, orientation_flip),
        space,
        alpha,
    })
}

/// `decode`, with an HDR photo's highlights: where the picture carries a gain map (an iPhone HEIC's or JPEG's, or an
/// Ultra HDR JPEG's: `crate::gainmap`), the gain map is applied for a display that holds `headroom` above SDR white
/// (its peak over its SDR white: the HLG export's 1000 / 203), so the pixels hold the HDR rendition, linear, SDR white
/// still at 1, its highlights above 1 as far as the photo and the display reach. A picture without a gain map, or
/// whose gain map can't be read (said in the log), is `decode`'s, unchanged.
pub fn decode_hdr(
    path: &Path,
    orientation_flip: i32,
    space: SourceSpace,
    headroom: f64,
) -> Result<Decoded, DecodeError> {
    let mut decoded = decode(path, orientation_flip, space)?;
    match crate::gainmap::read(path) {
        Ok(Some(map)) => map.apply(&mut decoded.rgba, decoded.width, decoded.height, headroom),
        Ok(None) => {}
        Err(e) => tracing::warn!("{}: its gain map isn't applied: {e}", path.display()),
    }
    Ok(decoded)
}

/// Metadata for a non-RAW source, shaped like the RAW path's so the api and the editor need no special case.
/// Read from EXIF alone — decoding a 36-megapixel HEIC just to learn its dimensions would cost seconds on
/// every open. `width` and `height` are the visible size *after* orientation, matching `RawFile::info`.
pub fn info(exif: &Exif) -> RawInfo {
    let rotated = exif.orientation_flip & 4 != 0;
    let (w, h) = (exif.width, exif.height);
    RawInfo {
        make: exif.make.clone(),
        model: exif.model.clone(),
        lens: exif.lens.clone(),
        width: if rotated { h } else { w },
        height: if rotated { w } else { h },
        orientation_flip: exif.orientation_flip,
        sensor: SensorKind::Other,
        iso: exif.iso,
        shutter_s: exif.shutter_s,
        aperture: exif.aperture,
        focal_length_mm: exif.focal_length_mm,
        captured_unix: exif.captured_unix,
        color: exif.space.camera_color(),
        af_point: exif.af_point,
        lens_profile: None,
        lens_identity: None,
        exposure_intent: None,
        source_kind: SourceKind::Developed,
        source_space: Some(exif.space),
        crop: None,
        camera_tone_map: false,
        user_crop: None,
    }
}

/// The EXIF a non-RAW file carries, read with ExifTool — LibRaw won't open these, and ExifTool is already in
/// the image for metadata copying.
#[derive(Clone, Debug, Default)]
pub struct Exif {
    pub make: String,
    pub model: String,
    pub lens: String,
    /// Stored size, before orientation.
    pub width: u32,
    pub height: u32,
    pub iso: f32,
    pub shutter_s: f32,
    pub aperture: f32,
    pub focal_length_mm: f32,
    pub captured_unix: i64,
    /// How the source says it should be displayed, whoever ends up doing the rotating.
    pub orientation_flip: i32,
    pub space: SourceSpace,
    pub af_point: Option<crate::AfPoint>,
}

/// EXIF orientation (1…8) → LibRaw's flip bits, the numbering `RgbaF32::oriented` expects. The mirrored
/// orientations (2, 4, 5, 7) used to fall through to "upright"; some front cameras and scanners write them.
/// The TIFF orientation for a LibRaw `flip`: the inverse of `flip_from_orientation`.
pub fn orientation_from_flip(flip: i32) -> u16 {
    (1..=8u16)
        .find(|&o| flip_from_orientation(o as i64) == flip)
        .unwrap_or(1)
}

pub fn flip_from_orientation(orientation: i64) -> i32 {
    match orientation {
        2 => 1,
        3 => 3,
        4 => 2,
        5 => 4,
        6 => 6,
        7 => 7,
        8 => 5,
        _ => 0,
    }
}

pub fn exif(path: &Path) -> Exif {
    let Ok(output) = std::process::Command::new("exiftool")
        .args([
            "-j",
            "-n",
            "-Make",
            "-Model",
            "-LensModel",
            "-ImageWidth",
            "-ImageHeight",
            "-ISO",
            "-ExposureTime",
            "-FNumber",
            "-FocalLength",
            "-DateTimeOriginal",
            "-Orientation",
            "-ProfileDescription",
            "-ColorSpace",
            "-InteropIndex",
        ])
        // The AF point's tags too: one ExifTool run per photo rather than two, each paying Perl's startup.
        .args(crate::af::TAGS)
        .arg(path)
        .output()
    else {
        return Exif::default();
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Exif::default();
    };
    let Some(tags) = json.as_array().and_then(|a| a.first()) else {
        return Exif::default();
    };
    let text = |key: &str| {
        tags.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    };
    let number = |key: &str| tags.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0);

    let orientation_flip = flip_from_orientation(number("Orientation") as i64);
    Exif {
        make: text("Make"),
        model: text("Model"),
        lens: text("LensModel"),
        width: number("ImageWidth") as u32,
        height: number("ImageHeight") as u32,
        iso: number("ISO") as f32,
        shutter_s: number("ExposureTime") as f32,
        aperture: number("FNumber") as f32,
        focal_length_mm: number("FocalLength") as f32,
        captured_unix: captured_unix(&text("DateTimeOriginal")),
        orientation_flip,
        // A PNG's `cICP` says more than any profile: a film's still is PQ (module `video`).
        space: png_cicp_space(path).unwrap_or_else(|| {
            SourceSpace::from_tags(
                &text("ProfileDescription"),
                number("ColorSpace") as u32,
                &text("InteropIndex"),
            )
        }),
        af_point: crate::af::from_tags(tags, orientation_flip),
    }
}

/// The space a PNG's `cICP` chunk names, where it names one this reads: BT.2020 with PQ (9, 16, full range), a film's
/// still (`SourceSpace::Rec2100Pq`). The chunk comes before the pixels, so only the header is read.
pub fn png_cicp_space(path: &Path) -> Option<SourceSpace> {
    if kind(path) != "png" {
        return None;
    }
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let reader = png::Decoder::new(file).read_info().ok()?;
    let c = reader.info().coding_independent_code_points.as_ref()?;
    (c.color_primaries == 9 && c.transfer_function == 16 && c.matrix_coefficients == 0)
        .then_some(SourceSpace::Rec2100Pq)
}

/// `YYYY:MM:DD HH:MM:SS` in the camera's own local time, which is all EXIF records — read as if it were UTC,
/// matching what LibRaw hands back for a RAW so the two paths sort together.
fn captured_unix(stamp: &str) -> i64 {
    let n: Vec<i64> = stamp
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    let Some([year, month, day, hour, minute, second]) =
        n.get(..6).and_then(|s| <[i64; 6]>::try_from(s).ok())
    else {
        return 0;
    };
    // Days from civil (H. Hinnant), the inverse of the formatting in tonality_xmp::utc_now.
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hour * 3600 + minute * 60 + second
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonality_color::mat;

    /// The whole point of the colour model: unity multipliers, and a matrix that lands the source's own
    /// white on Rec.2020 neutral. If this holds, temperature and tint behave as relative shifts and nothing
    /// downstream needs a non-RAW special case.
    #[test]
    fn a_source_space_resolves_to_neutral_at_d65() {
        for space in [SourceSpace::Srgb, SourceSpace::DisplayP3] {
            let camera = space.camera_color();
            let xy = camera.as_shot_xy();
            let wb = tonality_color::camera::resolve(&camera, xy);
            assert!(
                wb.mul.iter().all(|m| (m - 1.0).abs() < 1e-3),
                "{space:?} multipliers {:?}",
                wb.mul
            );
            let white = mat::apply(&wb.cam_to_rec2020, &[1.0, 1.0, 1.0]);
            assert!(
                white.iter().all(|v| (v - 1.0).abs() < 1e-9),
                "{space:?} white {white:?}"
            );
            assert!(
                (wb.temperature_k - 6504.0).abs() < 200.0,
                "{space:?} temperature {}",
                wb.temperature_k
            );
        }
    }

    /// Display P3 is wider, so the same encoded triplet has to reach further once expressed in Rec.2020.
    #[test]
    fn display_p3_is_wider_than_srgb() {
        let red = |space: SourceSpace| {
            let camera = space.camera_color();
            let wb = tonality_color::camera::resolve(&camera, camera.as_shot_xy());
            mat::apply(&wb.cam_to_rec2020, &[1.0, 0.0, 0.0])
        };
        assert!(red(SourceSpace::DisplayP3)[0] > red(SourceSpace::Srgb)[0]);
    }

    #[test]
    fn the_srgb_curve_is_inverted_exactly_at_the_ends() {
        let lut = linear_lut(256, SourceSpace::Srgb);
        assert_eq!(lut[0], 0.0);
        assert!((lut[255] - 1.0).abs() < 1e-6);
        // Mid grey, 128/255 encoded, is about 21.6 % of linear light.
        assert!((lut[128] - 0.2158).abs() < 1e-3, "{}", lut[128]);
    }

    #[test]
    fn orientation_maps_onto_libraws_numbering() {
        assert_eq!(flip_from_orientation(1), 0);
        assert_eq!(flip_from_orientation(3), 3);
        assert_eq!(flip_from_orientation(6), 6);
        assert_eq!(flip_from_orientation(8), 5);
        assert_eq!(flip_from_orientation(2), 1);
        assert_eq!(flip_from_orientation(4), 2);
        assert_eq!(flip_from_orientation(5), 4);
        assert_eq!(flip_from_orientation(7), 7);
    }

    /// Alpha is the sensor-clip fraction downstream, and nothing in a developed file was clipped at a sensor:
    /// the file's own alpha (1 where it has none) is taken out, and zero left in its place.
    #[test]
    fn alpha_is_zero_because_nothing_here_is_sensor_clipped() {
        let mut rgba = to_linear_rgba(
            &Samples::Eight(vec![255, 128, 0, 10, 20, 30]),
            3,
            SourceSpace::Srgb,
        );
        assert_eq!(rgba.len(), 8);
        assert_eq!((rgba[3], rgba[7]), (1.0, 1.0));
        assert_eq!(take_alpha(&mut rgba), None, "opaque: no alpha kept");
        assert_eq!(rgba[3], 0.0);
        assert_eq!(rgba[7], 0.0);
    }

    /// A picture's transparency is kept (`Decoded::alpha`, straight, linear: 128 of 255 is about a half), its
    /// colour as it is, and the pixels' own alpha zero as every developed file's: an RGBA PNG, grey + alpha, a
    /// palette with a transparent colour, and RGBA TIFFs straight and associated (divided back out). An RGBA file
    /// whose every pixel is opaque keeps none.
    #[test]
    fn the_decode_keeps_a_pictures_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let decoded = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            let d = decode(&path, 0, SourceSpace::Srgb).unwrap();
            assert!(d.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0.0));
            d
        };
        let close = |a: &[f32], b: &[f32]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
        };
        // Green, half transparent; red, opaque; black, transparent.
        let rgba = png_bytes(
            3,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            None,
            &[0, 255, 0, 128, 255, 0, 0, 255, 0, 0, 0, 0],
        );
        let d = decoded("a.png", &rgba);
        let alpha = d.alpha.expect("its alpha");
        assert!(close(&alpha, &[128.0 / 255.0, 1.0, 0.0]), "{alpha:?}");
        assert_eq!(&d.rgba[..3], &[0.0, 1.0, 0.0], "its colour straight");
        assert_eq!(&d.rgba[4..7], &[1.0, 0.0, 0.0]);

        let grey_alpha = png_bytes(
            2,
            1,
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Sixteen,
            None,
            &[255, 255, 0, 0, 255, 255, 255, 255],
        );
        let d = decoded("b.png", &grey_alpha);
        assert_eq!(d.alpha, Some(vec![0.0, 1.0]));

        // A palette whose second colour is transparent (tRNS).
        let mut palette = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut palette, 2, 1);
            enc.set_color(png::ColorType::Indexed);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_palette(vec![255, 0, 0, 0, 0, 255]);
            enc.set_trns(vec![255, 0]);
            enc.write_header()
                .unwrap()
                .write_image_data(&[0, 1])
                .unwrap();
        }
        assert_eq!(decoded("c.png", &palette).alpha, Some(vec![1.0, 0.0]));

        let opaque = png_bytes(
            2,
            1,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            None,
            &[10, 20, 30, 255, 40, 50, 60, 255],
        );
        assert_eq!(decoded("d.png", &opaque).alpha, None);

        // TIFF: as stored (straight), then with its colour multiplied by its alpha and said so.
        let tiff = |associated: bool, pixels: &[u8]| {
            use tiff::encoder::{TiffEncoder, colortype::RGBA8};
            let mut out = std::io::Cursor::new(Vec::new());
            let mut enc = TiffEncoder::new(&mut out).unwrap();
            let mut image = enc.new_image::<RGBA8>(2, 1).unwrap();
            if associated {
                image
                    .encoder()
                    .write_tag(tiff::tags::Tag::ExtraSamples, &[1u16][..])
                    .unwrap();
            }
            image.write_data(pixels).unwrap();
            out.into_inner()
        };
        let d = decoded("e.tif", &tiff(false, &[0, 255, 0, 51, 255, 255, 255, 255]));
        assert!(close(d.alpha.as_deref().unwrap(), &[0.2, 1.0]));
        assert_eq!(&d.rgba[..3], &[0.0, 1.0, 0.0]);
        let d = decoded("f.tif", &tiff(true, &[0, 51, 0, 51, 255, 255, 255, 255]));
        assert!(close(d.alpha.as_deref().unwrap(), &[0.2, 1.0]));
        assert_eq!(&d.rgba[..3], &[0.0, 1.0, 0.0], "divided back out");
        assert_eq!(&d.rgba[4..7], &[1.0, 1.0, 1.0]);
    }
    /// D12: PNM's header names full scale, and it is not always the width of the sample type. A 10-bit PGM
    /// (maxval 1023) read against 65535 came out 64× dark with no error; the same file read against its own
    /// maximum is white where it says white.
    #[test]
    fn a_pnm_is_scaled_by_the_maximum_its_header_states() {
        // maxval 1023: the top sample is white, the middle is mid grey.
        let ten_bit = to_linear_rgba_scaled(
            &Samples::Sixteen(vec![0, 0, 0, 1023, 1023, 1023]),
            3,
            SourceSpace::Srgb,
            1023,
        );
        assert_eq!(ten_bit[0], 0.0);
        assert!((ten_bit[4] - 1.0).abs() < 1e-6);
        // What it used to do: the same samples against the full width of a u16.
        let against_full_width = to_linear_rgba(
            &Samples::Sixteen(vec![1023, 1023, 1023]),
            3,
            SourceSpace::Srgb,
        );
        assert!(against_full_width[0] < 0.002);

        // 255 and 65535 are unchanged, which is what Tonalité's own HEIF conversion writes.
        for (max, samples) in [
            (255usize, vec![128u16, 128, 128]),
            (65535, vec![32896, 32896, 32896]),
        ] {
            let scaled = to_linear_rgba_scaled(
                &Samples::Sixteen(samples.clone()),
                3,
                SourceSpace::Srgb,
                max,
            );
            let plain = to_linear_rgba(&Samples::Sixteen(samples), 3, SourceSpace::Srgb);
            if max == 65535 {
                assert_eq!(scaled[0], plain[0]);
            }
            assert!((scaled[0] - 0.2158).abs() < 1e-3);
        }
    }

    /// A sample above the stated maximum is clamped rather than indexing past the table. A malformed file is a
    /// wrong picture at worst, never a panic in the worker.
    #[test]
    fn a_sample_above_the_stated_maximum_is_clamped() {
        let out = to_linear_rgba_scaled(
            &Samples::Sixteen(vec![4095, 4095, 4095]),
            3,
            SourceSpace::Srgb,
            1023,
        );
        assert!((out[0] - 1.0).abs() < 1e-6);
    }

    /// A PNM header that cannot describe an image is refused, not guessed at.
    #[test]
    fn a_pnm_with_an_impossible_header_is_refused() {
        let header = |max: &str| format!("P6 2 2 {max}\n").into_bytes();
        for bad in ["0", "70000"] {
            let mut bytes = header(bad);
            bytes.extend(std::iter::repeat_n(0u8, 64));
            assert!(
                decode_pnm(&bytes, SourceSpace::Srgb).is_err(),
                "maxval {bad} should be refused"
            );
        }
        // A good one still decodes, so the guard isn't refusing everything.
        let mut good = header("255");
        good.extend(std::iter::repeat_n(0u8, 12));
        assert!(decode_pnm(&good, SourceSpace::Srgb).is_ok());
    }

    #[test]
    fn a_grey_ramp_round_trips_through_the_transfer_function() {
        // Encoded mid grey stays mid grey in linear light, and white stays white.
        let rgba = to_linear_rgba(
            &Samples::Eight(vec![0, 0, 0, 128, 128, 128, 255, 255, 255]),
            3,
            SourceSpace::Srgb,
        );
        assert_eq!(rgba[0], 0.0);
        assert!((rgba[4] - 0.2158).abs() < 1e-3);
        assert!((rgba[8] - 1.0).abs() < 1e-6);
    }

    /// Caught live: a real HEIC with Orientation=3 (180°) came out upside down. libheif already applies the
    /// HEIF container's own rotation regardless of orientation_flip's value, so HEIC must always report zero
    /// pending rotation — including 180°, where the old width/height-swap heuristic had no signal to detect
    /// that the decode was already correct and re-applied the flip on top of it.
    /// Caught live: the published HEIF=1 image only installs libheif-examples, which is `heif-convert`, not
    /// ImageMagick — this was the actual decoder in production the whole time, and its command template has
    /// no "tif" substring for the old generic contains() check to find, so it silently fell through to PNG
    /// and paid PNG's default deflate on every single HEIC decode: measured 3.6s against TIFF's 340ms on the
    /// same file. `heif-convert` has no raw/PPM output at all (checked against its own --help), so this
    /// program-name match is load-bearing, not a style preference.
    #[test]
    fn heif_convert_is_asked_for_tiff_not_png() {
        assert_eq!(heif_output_extension("heif-convert %i %o"), "tif");
        assert_eq!(heif_output_extension("magick %i -depth 16 ppm:%o"), "ppm");
        assert_eq!(heif_output_extension("convert %i -depth 16 ppm:%o"), "ppm");
        assert_eq!(heif_output_extension("some-custom-tool %i %o"), "png");
    }

    #[test]
    fn heic_never_owes_a_rotation_jpeg_always_does() {
        for flip in [0, 3, 5, 6] {
            assert_eq!(pending_flip_for("heic", flip), 0, "heic, exif flip {flip}");
            assert_eq!(pending_flip_for("heif", flip), 0, "heif, exif flip {flip}");
            assert_eq!(pending_flip_for("jpg", flip), flip, "jpg, exif flip {flip}");
            assert_eq!(pending_flip_for("png", flip), flip, "png, exif flip {flip}");
            assert_eq!(
                pending_flip_for("tiff", flip),
                flip,
                "tiff, exif flip {flip}"
            );
        }
    }

    #[test]
    fn exif_timestamps_convert_to_unix_seconds() {
        // 1970-01-01 00:00:00 is the epoch, and 2026-07-29 18:30:00 is a date this library actually holds.
        assert_eq!(captured_unix("1970:01:01 00:00:00"), 0);
        assert_eq!(captured_unix("2000:03:01 00:00:00"), 951868800);
        assert_eq!(captured_unix("2026:07:29 18:30:00"), 1785349800);
        assert_eq!(captured_unix(""), 0);
        assert_eq!(captured_unix("nonsense"), 0);
    }

    fn png_bytes(
        w: u32,
        h: u32,
        color: png::ColorType,
        depth: png::BitDepth,
        palette: Option<Vec<u8>>,
        data: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(color);
        enc.set_depth(depth);
        if let Some(p) = palette {
            enc.set_palette(p);
        }
        enc.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    /// A palette PNG used to come back as its grey indices, and grey + alpha panicked the decode outright.
    #[test]
    fn palette_and_grey_alpha_pngs_decode_to_their_colours() {
        let red_blue = png_bytes(
            2,
            1,
            png::ColorType::Indexed,
            png::BitDepth::Eight,
            Some(vec![255, 0, 0, 0, 0, 255]),
            &[0, 1],
        );
        let (w, h, rgba) = decode_png(&red_blue, SourceSpace::Srgb).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(&rgba[..3], &[1.0, 0.0, 0.0]);
        assert_eq!(&rgba[4..7], &[0.0, 0.0, 1.0]);

        let grey_alpha = png_bytes(
            1,
            1,
            png::ColorType::GrayscaleAlpha,
            png::BitDepth::Eight,
            None,
            &[255, 7],
        );
        let (_, _, rgba) = decode_png(&grey_alpha, SourceSpace::Srgb).unwrap();
        assert_eq!(rgba.len(), 4);
        assert!(
            rgba[..3].iter().all(|&v| (v - 1.0).abs() < 1e-6),
            "{rgba:?}"
        );
        assert!(
            (rgba[3] - 7.0 / 255.0).abs() < 1e-6,
            "its alpha, until `decode` takes it out"
        );

        let one_bit = png_bytes(
            8,
            1,
            png::ColorType::Grayscale,
            png::BitDepth::One,
            None,
            &[0b1000_0000],
        );
        let (_, _, rgba) = decode_png(&one_bit, SourceSpace::Srgb).unwrap();
        assert_eq!(rgba.len(), 32);
        assert!(
            (rgba[0] - 1.0).abs() < 1e-6 && rgba[4] == 0.0,
            "{:?}",
            &rgba[..8]
        );
    }

    #[test]
    fn supported_extensions_are_recognised_case_insensitively() {
        assert!(is_supported(Path::new("a.HEIC")));
        assert!(is_supported(Path::new("a.jpg")));
        assert!(!is_supported(Path::new("a.NEF")));
    }
}
