// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! HDR photos' gain maps: an SDR picture carrying a second, smaller image that says how much brighter each part of
//! it is in its HDR rendition, so that a screen with headroom above SDR white can show the highlights the camera
//! kept. Read here, from the published formats, and applied to the SDR picture `decoded` decodes:
//!
//! - **Ultra HDR** (Google's "Ultra HDR Image Format", v1.0/v1.1, whose metadata and maths are Adobe's Gain Map
//!   specification): a JPEG whose gain map is a second JPEG after it, found by the primary's Multi-Picture Format
//!   index (CIPA DC-007) or its XMP `Container:Directory`, its metadata in the gain map's XMP (`hdrgm:`, namespace
//!   `http://ns.adobe.com/hdr-gain-map/1.0/`). Module `jpeg`.
//! - **Apple's HDR gain map** (Apple's "Applying Apple HDR effect to your photos"): an iPhone HEIC's auxiliary image
//!   `urn:com:apple:photo:2020:aux:hdrgainmap` (module `heif`), or the same image as a JPEG's second picture, its
//!   XMP naming that type (module `jpeg`); the photo's headroom from Apple's maker note (tags 33 and 48), or else from
//!   the gain map's own XMP (`HDRGainMap:HDRGainMapHeadroom`, namespace `http://ns.apple.com/HDRGainMap/1.0/`, a
//!   linear headroom: on the photos checked it is what the maker note's formula gives).
//!
//! ISO 21496-1's binary metadata (an Ultra HDR v1.1 JPEG's APP2 segment, a HEIC's `tmap` item) is not read: its
//! syntax is in the ISO standard, which is not public. Its maths are Adobe's, so a file that also carries Ultra HDR's
//! XMP or Apple's gain map (every phone's checked so far: an iPhone HEIC's `tmap` takes Apple's gain map image as its
//! input) is read by those; one that carries ISO 21496-1's metadata alone is shown as its SDR picture.
//!
//! **The rendition chosen.** A gain map's HDR rendition is weighted for the display it is shown on: none of the map
//! for a display with no headroom, all of it for one with as much headroom as the photo reaches, in between by the
//! logarithm of the display's headroom (Adobe's weight; a phone rendering with Core Image's `expandToHDR` on a screen
//! with the photo's headroom shows all of it). The export's display is HLG's: a peak of 1000 cd/m² over a reference white of 203, 4.93 times SDR
//! white (`tonality_video::transfer::HLG_HEADROOM`), which the caller passes as `headroom`. Apple's formula has no
//! weight (it renders the photo's full headroom); for a photo whose headroom is beyond the display's, its gain is
//! weighted the same way, in stops: `(1 + (H − 1)·g)^w`, `w = log2(display) / log2(H)`, so its brightest highlight
//! lands on the display's peak rather than past it. That is a choice made here, not Apple's.

mod heif;
mod jpeg;

pub use jpeg::ultra_hdr;

use std::path::Path;

/// Why a gain map couldn't be read: the picture is then shown as its SDR picture, and the reason logged.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct Error(String);

impl Error {
    fn new(what: impl Into<String>) -> Self {
        Self(what.into())
    }
}

/// A gain map's pixels as stored: 0 to 1 (the file's code values over their full scale, no transfer undone), one
/// channel or three, rows top to bottom, oriented as the SDR picture it goes with is once decoded.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
}

impl Image {
    /// Three equal channels kept as one: a grey gain map comes out of most decoders as RGB.
    fn collapsed(self) -> Self {
        if self.channels != 3
            || !self
                .samples
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[0] == p[1] && p[1] == p[2])
        {
            return self;
        }
        Self {
            channels: 1,
            samples: self.samples.iter().step_by(3).copied().collect(),
            ..self
        }
    }

    /// Turned anticlockwise by `quarters` quarter turns (HEIF's `irot`).
    fn rotated(self, quarters: u8) -> Self {
        let (w, h, c) = (self.width as usize, self.height as usize, self.channels);
        let quarters = quarters % 4;
        if quarters == 0 {
            return self;
        }
        let (nw, nh) = if quarters % 2 == 1 { (h, w) } else { (w, h) };
        let mut out = vec![0.0; self.samples.len()];
        for y in 0..h {
            for x in 0..w {
                // Where (x, y) lands once turned anticlockwise.
                let (nx, ny) = match quarters {
                    1 => (y, w - 1 - x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (h - 1 - y, x),
                };
                let (from, to) = ((y * w + x) * c, (ny * nw + nx) * c);
                out[to..to + c].copy_from_slice(&self.samples[from..from + c]);
            }
        }
        Self {
            width: nw as u32,
            height: nh as u32,
            channels: c,
            samples: out,
        }
    }

    /// Mirrored: about the vertical axis (left and right swapped) for `axis` 0, about the horizontal one (top and
    /// bottom swapped) for 1 (HEIF's `imir`).
    fn mirrored(mut self, axis: u8) -> Self {
        let (w, h, c) = (self.width as usize, self.height as usize, self.channels);
        let row = w * c;
        if axis == 0 {
            for r in self.samples.chunks_exact_mut(row) {
                for x in 0..w / 2 {
                    for k in 0..c {
                        r.swap(x * c + k, (w - 1 - x) * c + k);
                    }
                }
            }
        } else {
            for y in 0..h / 2 {
                let (top, bottom) = self.samples.split_at_mut((h - 1 - y) * row);
                top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
            }
        }
        self
    }

    /// The stored value at `(x, y)` (in the gain map's own pixels, centres at whole numbers plus a half) read
    /// bilinearly, channel `k`.
    fn sample(&self, xs: &Taps, ys: &Taps, x: usize, y: usize, k: usize) -> f32 {
        let (w, c) = (self.width as usize, self.channels);
        let at = |xx: usize, yy: usize| self.samples[(yy * w + xx) * c + k];
        let (x0, x1, fx) = (xs.lo[x], xs.hi[x], xs.t[x]);
        let (y0, y1, fy) = (ys.lo[y], ys.hi[y], ys.t[y]);
        let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        top + (bottom - top) * fy
    }
}

/// For each pixel along one side of the picture, the two gain map pixels about it and how far between them it lies:
/// the gain map stretched over the picture, pixel centres on pixel centres (the formats' "bilinear or better").
struct Taps {
    lo: Vec<usize>,
    hi: Vec<usize>,
    t: Vec<f32>,
}

impl Taps {
    fn new(picture: u32, map: u32) -> Self {
        let scale = f64::from(map) / f64::from(picture);
        let last = map.max(1) as usize - 1;
        let mut taps = Self {
            lo: Vec::with_capacity(picture as usize),
            hi: Vec::with_capacity(picture as usize),
            t: Vec::with_capacity(picture as usize),
        };
        for i in 0..picture {
            let u = ((f64::from(i) + 0.5) * scale - 0.5).clamp(0.0, last as f64);
            let lo = u.floor() as usize;
            taps.lo.push(lo);
            taps.hi.push((lo + 1).min(last));
            taps.t.push((u - lo as f64) as f32);
        }
        taps
    }
}

/// Adobe's gain map metadata (the Gain Map specification, as Ultra HDR's `hdrgm:` XMP carries it): per channel,
/// red, green and blue (one value given stands for all three).
#[derive(Clone, Debug, PartialEq)]
pub struct Adobe {
    /// `GainMapMin`, `GainMapMax`: log2 of the least and greatest content boost, what the map's 0 and 1 stand for.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// `Gamma`: the map's values are the log boost's fraction raised to this.
    pub gamma: [f32; 3],
    /// `OffsetSDR`, `OffsetHDR`: added to the SDR picture before the boost, taken from the HDR one after it.
    pub offset_sdr: [f32; 3],
    pub offset_hdr: [f32; 3],
    /// `HDRCapacityMin`, `HDRCapacityMax`: log2 of the display headroom from which some, and at which all, of the map
    /// is applied.
    pub capacity_min: f32,
    pub capacity_max: f32,
    /// `BaseRenditionIsHDR`: the stored picture is the HDR one and the map takes it down.
    pub base_is_hdr: bool,
}

impl Adobe {
    /// The defaults the specification gives for the fields that may be left out, with `max` and `capacity_max`
    /// (which may not) as given.
    pub fn new(max: f32, capacity_max: f32) -> Self {
        Self {
            min: [0.0; 3],
            max: [max; 3],
            gamma: [1.0; 3],
            offset_sdr: [1.0 / 64.0; 3],
            offset_hdr: [1.0 / 64.0; 3],
            capacity_min: 0.0,
            capacity_max,
            base_is_hdr: false,
        }
    }

    /// The specification's constraints; metadata that breaks them means the map is ignored ("If invalid metadata
    /// is encountered, the gain map should be ignored").
    fn check(&self) -> Result<(), Error> {
        let finite = self
            .min
            .iter()
            .chain(&self.max)
            .chain(&self.gamma)
            .chain(&self.offset_sdr)
            .chain(&self.offset_hdr)
            .chain([&self.capacity_min, &self.capacity_max])
            .all(|v| v.is_finite());
        let ok = finite
            && (0..3).all(|c| {
                self.min[c] <= self.max[c]
                    && self.gamma[c] > 0.0
                    && self.offset_sdr[c] >= 0.0
                    && self.offset_hdr[c] >= 0.0
            })
            && self.capacity_min >= 0.0
            && self.capacity_max > self.capacity_min;
        if ok {
            Ok(())
        } else {
            Err(Error::new(format!("invalid gain map metadata: {self:?}")))
        }
    }

    /// The share of the map applied on a display holding `headroom` over SDR white (the specification's
    /// `weight_factor`, from log2 of the display's boost and the capacities).
    pub fn weight(&self, headroom: f64) -> f32 {
        let unclamped = (headroom.max(1.0).log2() as f32 - self.capacity_min)
            / (self.capacity_max - self.capacity_min);
        let w = unclamped.clamp(0.0, 1.0);
        if self.base_is_hdr { 1.0 - w } else { w }
    }

    /// The boost for a stored value `encoded` (0 to 1) of channel `c`, at weight `w`: `exp2(log_boost · w)`, the
    /// log boost lying between `min` and `max` by the value raised to 1 / `gamma`.
    pub fn boost(&self, encoded: f32, c: usize, w: f32) -> f32 {
        let recovery = encoded.clamp(0.0, 1.0).powf(1.0 / self.gamma[c]);
        let log_boost = self.min[c] * (1.0 - recovery) + self.max[c] * recovery;
        (log_boost * w).exp2()
    }
}

/// What a gain map's values mean, by format.
#[derive(Clone, Debug, PartialEq)]
pub enum Metadata {
    /// Adobe's (Ultra HDR's).
    Adobe(Adobe),
    /// Apple's: the photo's headroom, its peak over SDR white; the map's values are Rec. 709-encoded fractions of it.
    Apple { headroom: f32 },
}

/// Apple's headroom from its maker note's tags 33 and 48, as Apple's "Applying Apple HDR effect to your photos"
/// gives it: a number of stops by one of four lines, then 2 to that power (no less than 1).
pub fn apple_headroom(maker33: f32, maker48: f32) -> f32 {
    let stops = if maker33 < 1.0 {
        if maker48 <= 0.01 {
            -20.0 * maker48 + 1.8
        } else {
            -0.101 * maker48 + 1.601
        }
    } else if maker48 <= 0.01 {
        -70.0 * maker48 + 3.0
    } else {
        -0.303 * maker48 + 2.303
    };
    stops.max(0.0).exp2()
}

/// BT.709's OETF undone: how Apple's gain map is linearised ("encoded using the Rec.709 transfer function").
fn rec709_to_linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v < 0.081 {
        v / 4.5
    } else {
        ((v + 0.099) / 1.099).powf(1.0 / 0.45)
    }
}

/// How a pixel of the picture becomes its HDR rendition, a channel at a time: `(sdr + offset_sdr) · boost −
/// offset_hdr`, the boost from the gain map's value there.
struct Rendition<'a> {
    metadata: &'a Metadata,
    weight: f32,
    offset_sdr: [f32; 3],
    offset_hdr: [f32; 3],
}

impl Rendition<'_> {
    fn new(metadata: &Metadata, headroom: f64) -> Rendition<'_> {
        match metadata {
            Metadata::Adobe(a) => Rendition {
                metadata,
                weight: a.weight(headroom),
                offset_sdr: a.offset_sdr,
                offset_hdr: a.offset_hdr,
            },
            Metadata::Apple { headroom: h } => Rendition {
                metadata,
                weight: apple_weight(*h, headroom),
                offset_sdr: [0.0; 3],
                offset_hdr: [0.0; 3],
            },
        }
    }

    fn boost(&self, encoded: f32, c: usize) -> f32 {
        match self.metadata {
            Metadata::Adobe(a) => a.boost(encoded, c, self.weight),
            Metadata::Apple { headroom } => {
                (1.0 + (headroom - 1.0) * rec709_to_linear(encoded)).powf(self.weight)
            }
        }
    }

    fn apply(&self, sdr: f32, encoded: f32, c: usize) -> f32 {
        ((sdr + self.offset_sdr[c]) * self.boost(encoded, c) - self.offset_hdr[c]).max(0.0)
    }
}

/// The share of an Apple gain map applied on a display holding `display` over SDR white: all of it where the
/// display holds the photo's `headroom`, else the fraction of its stops the display holds (see the module's notes).
pub fn apple_weight(headroom: f32, display: f64) -> f32 {
    if headroom <= 1.0 {
        return 0.0;
    }
    (display.max(1.0).log2() as f32 / headroom.log2()).clamp(0.0, 1.0)
}

/// A photo's gain map, read: what its values mean and its pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct GainMap {
    pub metadata: Metadata,
    pub image: Image,
}

impl GainMap {
    /// Apply it to `rgba` (linear RGBA, `width` × `height`, SDR white at 1, as `decoded` decodes the picture it
    /// came with, in the picture's own primaries), for a display holding `headroom` over SDR white: each pixel
    /// becomes its HDR rendition, highlights above 1. Nothing changes where the weight is nought.
    pub fn apply(&self, rgba: &mut [f32], width: u32, height: u32, headroom: f64) {
        use rayon::prelude::*;
        let rendition = Rendition::new(&self.metadata, headroom);
        let map = &self.image;
        if rendition.weight <= 0.0
            || width == 0
            || height == 0
            || map.width == 0
            || map.height == 0
            || map.samples.len() < map.width as usize * map.height as usize * map.channels
        {
            return;
        }
        let xs = Taps::new(width, map.width);
        let ys = Taps::new(height, map.height);
        rgba.par_chunks_exact_mut(width as usize * 4)
            .take(height as usize)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let mut encoded = [0.0; 3];
                    for (k, e) in encoded.iter_mut().enumerate().take(map.channels) {
                        *e = map.sample(&xs, &ys, x, y, k);
                    }
                    for c in 0..3 {
                        let e = encoded[c.min(map.channels - 1)];
                        px[c] = rendition.apply(px[c], e, c);
                    }
                }
            });
    }
}

/// The gain map of the picture at `path`, where it has one this reads: `None` for a picture without one (or a
/// format that carries none here), an error where it has one that can't be read.
pub fn read(path: &Path) -> Result<Option<GainMap>, Error> {
    use crate::formats::Content;
    match crate::formats::sniff(path) {
        Some(Content::Jpeg) => {
            let bytes = std::fs::read(path).map_err(|e| Error::new(e.to_string()))?;
            jpeg::read(&bytes)
        }
        Some(Content::Heif) => {
            let bytes = std::fs::read(path).map_err(|e| Error::new(e.to_string()))?;
            heif::read(&bytes)
        }
        _ => Ok(None),
    }
}

/// An image file a decoder wrote (`"ppm"`, `"tif"` or `"png"`, `decoded::run_heif_decoder`), its code values over
/// their full scale, no transfer undone: how a gain map's values are stored.
fn plain(bytes: &[u8], kind: &str) -> Result<Image, Error> {
    let bad = |e: String| Error::new(format!("the decoded gain map: {e}"));
    let (width, height, channels, samples): (u32, u32, usize, Vec<f32>) = match kind {
        "ppm" => {
            let mut fields = Vec::new();
            let mut magic = None;
            let mut at = 0;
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
                        let token = String::from_utf8_lossy(&bytes[start..at]).to_string();
                        if magic.is_none() {
                            magic = Some(token);
                        } else {
                            fields.push(token.parse::<u32>().map_err(|e| bad(e.to_string()))?);
                        }
                    }
                }
            }
            let channels = match magic.as_deref() {
                Some("P6") => 3,
                Some("P5") => 1,
                m => return Err(bad(format!("PNM magic {m:?}"))),
            };
            let [w, h, max] = fields[..] else {
                return Err(bad("PNM header".into()));
            };
            if max == 0 || max > 65535 {
                return Err(bad(format!("PNM maximum {max}")));
            }
            let data = bytes.get(at + 1..).unwrap_or_default();
            let count = w as usize * h as usize * channels;
            let full = max as f32;
            let samples: Vec<f32> = if max > 255 {
                data.as_chunks::<2>()
                    .0
                    .iter()
                    .take(count)
                    .map(|b| f32::from(u16::from_be_bytes(*b)) / full)
                    .collect()
            } else {
                data.iter()
                    .take(count)
                    .map(|&b| f32::from(b) / full)
                    .collect()
            };
            (w, h, channels, samples)
        }
        "tif" => {
            use tiff::decoder::DecodingResult;
            let mut d = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes))
                .map_err(|e| bad(e.to_string()))?;
            let (w, h) = d.dimensions().map_err(|e| bad(e.to_string()))?;
            let stored = match d.colortype().map_err(|e| bad(e.to_string()))? {
                tiff::ColorType::Gray(_) => 1,
                tiff::ColorType::GrayA(_) => 2,
                tiff::ColorType::RGB(_) => 3,
                tiff::ColorType::RGBA(_) => 4,
                other => return Err(bad(format!("TIFF colour type {other:?}"))),
            };
            let all: Vec<f32> = match d.read_image().map_err(|e| bad(e.to_string()))? {
                DecodingResult::U8(v) => v.iter().map(|&s| f32::from(s) / 255.0).collect(),
                DecodingResult::U16(v) => v.iter().map(|&s| f32::from(s) / 65535.0).collect(),
                _ => return Err(bad("TIFF sample format".into())),
            };
            let (channels, samples) = drop_alpha(all, stored);
            (w, h, channels, samples)
        }
        _ => {
            let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
            d.set_transformations(png::Transformations::EXPAND);
            let mut reader = d.read_info().map_err(|e| bad(e.to_string()))?;
            let size = reader
                .output_buffer_size()
                .ok_or_else(|| bad("too large".into()))?;
            let mut buf = vec![0u8; size];
            let frame = reader
                .next_frame(&mut buf)
                .map_err(|e| bad(e.to_string()))?;
            let used = &buf[..frame.buffer_size()];
            let all: Vec<f32> = match frame.bit_depth {
                png::BitDepth::Sixteen => used
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| f32::from(u16::from_be_bytes(*b)) / 65535.0)
                    .collect(),
                _ => used.iter().map(|&b| f32::from(b) / 255.0).collect(),
            };
            let (channels, samples) = drop_alpha(all, frame.color_type.samples());
            (frame.width, frame.height, channels, samples)
        }
    };
    if samples.len() < width as usize * height as usize * channels {
        return Err(bad("short of samples".into()));
    }
    Ok(Image {
        width,
        height,
        channels,
        samples,
    }
    .collapsed())
}

/// Interleaved samples of `stored` channels (grey, grey and alpha, RGB, RGBA) without their alpha.
fn drop_alpha(all: Vec<f32>, stored: usize) -> (usize, Vec<f32>) {
    match stored {
        2 => (1, all.iter().step_by(2).copied().collect()),
        4 => (
            3,
            all.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect(),
        ),
        n => (n, all),
    }
}

/// Adobe's gain map namespace, Ultra HDR's `hdrgm:`.
const HDRGM: &str = "http://ns.adobe.com/hdr-gain-map/1.0/";
/// Apple's gain map namespace, `HDRGainMap:`.
const APPLE_GAIN_MAP: &str = "http://ns.apple.com/HDRGainMap/1.0/";
/// Apple's gain map's auxiliary image type.
const APPLE_AUX: &str = "urn:com:apple:photo:2020:aux:hdrgainmap";

/// An XMP property's values, as text: an attribute of a description, or an element holding text or an `rdf:Seq`
/// (or `Bag`, `Alt`) of `rdf:li`. `None` where the packet doesn't parse or doesn't hold it.
fn xmp_values(xmp: &str, ns: &str, name: &str) -> Option<Vec<String>> {
    // An XMP packet may run on past its root in padding, and a JPEG's may be followed by a NUL.
    let end = xmp
        .rfind("</x:xmpmeta>")
        .map(|i| i + "</x:xmpmeta>".len())
        .or_else(|| xmp.rfind("</rdf:RDF>").map(|i| i + "</rdf:RDF>".len()))?;
    let start = xmp.find("<x:xmpmeta").or_else(|| xmp.find("<rdf:RDF"))?;
    let doc = roxmltree::Document::parse(xmp.get(start..end)?).ok()?;
    for node in doc.descendants().filter(|n| n.is_element()) {
        if let Some(a) = node
            .attributes()
            .find(|a| a.namespace() == Some(ns) && a.name() == name)
        {
            return Some(vec![a.value().trim().to_string()]);
        }
        let tag = node.tag_name();
        if tag.namespace() == Some(ns) && tag.name() == name {
            let items: Vec<String> = node
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "li")
                .filter_map(|n| n.text().map(|t| t.trim().to_string()))
                .collect();
            if !items.is_empty() {
                return Some(items);
            }
            return node.text().map(|t| vec![t.trim().to_string()]);
        }
    }
    None
}

/// Adobe's metadata from an `hdrgm:` XMP packet: `None` where it has no `hdrgm:GainMapMax` (not a gain map's
/// packet), an error where it has one but the rest can't be read or breaks the specification's constraints.
fn adobe_from_xmp(xmp: &str) -> Result<Option<Adobe>, Error> {
    let Some(max) = xmp_values(xmp, HDRGM, "GainMapMax") else {
        return Ok(None);
    };
    let numbers = |values: Vec<String>, field: &str| -> Result<[f32; 3], Error> {
        let parsed: Vec<f32> = values
            .iter()
            .map(|v| v.parse::<f32>())
            .collect::<Result<_, _>>()
            .map_err(|_| Error::new(format!("hdrgm:{field} {values:?}")))?;
        match parsed[..] {
            [v] => Ok([v; 3]),
            [r, g, b] => Ok([r, g, b]),
            _ => Err(Error::new(format!("hdrgm:{field} {values:?}"))),
        }
    };
    let capacity_max = xmp_values(xmp, HDRGM, "HDRCapacityMax")
        .ok_or_else(|| Error::new("hdrgm:HDRCapacityMax is missing"))?;
    let mut a = Adobe::new(0.0, numbers(capacity_max, "HDRCapacityMax")?[0]);
    a.max = numbers(max, "GainMapMax")?;
    let optional = |field: &str, into: &mut [f32; 3]| -> Result<(), Error> {
        if let Some(v) = xmp_values(xmp, HDRGM, field) {
            *into = numbers(v, field)?;
        }
        Ok(())
    };
    optional("GainMapMin", &mut a.min)?;
    optional("Gamma", &mut a.gamma)?;
    optional("OffsetSDR", &mut a.offset_sdr)?;
    optional("OffsetHDR", &mut a.offset_hdr)?;
    let mut capacity_min = [a.capacity_min; 3];
    optional("HDRCapacityMin", &mut capacity_min)?;
    a.capacity_min = capacity_min[0];
    if let Some(v) = xmp_values(xmp, HDRGM, "BaseRenditionIsHDR") {
        a.base_is_hdr = v.first().is_some_and(|s| s.eq_ignore_ascii_case("true"));
    }
    a.check()?;
    Ok(Some(a))
}

/// Apple's headroom from the gain map's XMP (`HDRGainMap:HDRGainMapHeadroom`), where it says one.
fn apple_headroom_from_xmp(xmp: &str) -> Option<f32> {
    xmp_values(xmp, APPLE_GAIN_MAP, "HDRGainMapHeadroom")?
        .first()?
        .parse::<f32>()
        .ok()
        .filter(|h| h.is_finite() && *h >= 1.0)
}

/// Apple's headroom from a photo's EXIF (a TIFF structure: a JPEG's APP1 after `Exif\0\0`, a HEIC's `Exif` item
/// after its offset): the maker note's tags 33 and 48 (`apple_headroom`), where it is Apple's and holds both.
fn apple_headroom_from_exif(tiff: &[u8]) -> Option<f32> {
    let t = Tiff::new(tiff)?;
    let ifd0 = t.u32(4)? as usize;
    let exif = t.entry(ifd0, 0x8769)?.value_u32()? as usize;
    let note = t.entry(exif, 0x927c)?;
    let note = tiff.get(note.data_offset()?..note.data_offset()? + note.count as usize)?;
    // "Apple iOS\0", a version (two bytes), the byte order, then an IFD at 14 whose offsets count from the note's
    // start.
    if !note.starts_with(b"Apple iOS\0") {
        return None;
    }
    let m = Tiff {
        data: note,
        big: note.get(12..14)? == b"MM",
    };
    let value = |tag| m.entry(14, tag)?.number();
    Some(apple_headroom(value(33)? as f32, value(48)? as f32))
}

/// Just enough of TIFF to find a tag: the bytes, their order.
struct Tiff<'a> {
    data: &'a [u8],
    big: bool,
}

/// An IFD entry, where it was found.
struct Entry<'a, 'b> {
    tiff: &'b Tiff<'a>,
    kind: u16,
    count: u32,
    /// The entry's start in the TIFF.
    at: usize,
}

impl<'a> Tiff<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let big = match data.get(..2)? {
            b"MM" => true,
            b"II" => false,
            _ => return None,
        };
        Some(Self { data, big })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.data.get(at..at + 2)?.try_into().ok()?;
        Some(if self.big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.data.get(at..at + 4)?.try_into().ok()?;
        Some(if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }

    fn entry(&self, ifd: usize, tag: u16) -> Option<Entry<'a, '_>> {
        let n = self.u16(ifd)? as usize;
        (0..n.min(1024)).find_map(|i| {
            let at = ifd + 2 + i * 12;
            (self.u16(at)? == tag).then_some(())?;
            Some(Entry {
                tiff: self,
                kind: self.u16(at + 2)?,
                count: self.u32(at + 4)?,
                at,
            })
        })
    }
}

impl Entry<'_, '_> {
    /// Bytes of one value of the entry's type.
    fn size(&self) -> usize {
        match self.kind {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            _ => 8,
        }
    }

    /// Where its values lie: in the entry where they fit in four bytes, else where the entry points.
    fn data_offset(&self) -> Option<usize> {
        if self.size() * self.count as usize <= 4 {
            Some(self.at + 8)
        } else {
            Some(self.tiff.u32(self.at + 8)? as usize)
        }
    }

    fn value_u32(&self) -> Option<u32> {
        match self.kind {
            3 => self.tiff.u16(self.at + 8).map(u32::from),
            _ => self.tiff.u32(self.at + 8),
        }
    }

    /// Its first value as a number, whatever its numeric type.
    fn number(&self) -> Option<f64> {
        let t = self.tiff;
        let at = self.data_offset()?;
        Some(match self.kind {
            3 => f64::from(t.u16(at)?),
            4 => f64::from(t.u32(at)?),
            8 => f64::from(t.u16(at)? as i16),
            9 => f64::from(t.u32(at)? as i32),
            5 => f64::from(t.u32(at)?) / f64::from(t.u32(at + 4)?),
            10 => f64::from(t.u32(at)? as i32) / f64::from(t.u32(at + 4)? as i32),
            11 => f64::from(f32::from_bits(t.u32(at)?)),
            12 => {
                let (hi, lo) = (t.u32(at)?, t.u32(at + 4)?);
                let bits = if t.big {
                    (u64::from(hi) << 32) | u64::from(lo)
                } else {
                    (u64::from(lo) << 32) | u64::from(hi)
                };
                f64::from_bits(bits)
            }
            _ => return None,
        })
        .filter(|v| v.is_finite())
    }
}

#[cfg(test)]
mod tests;
