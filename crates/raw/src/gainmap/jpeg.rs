// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A JPEG's gain map: a second JPEG after the picture, as Ultra HDR stores it (Google's "Ultra HDR Image Format") and
//! as an iPhone's JPEG stores Apple's. Where it is comes from the picture's Multi-Picture Format index (CIPA DC-007:
//! an APP2 `MPF\0` segment holding a TIFF-shaped IFD whose `MPEntry` lists each image's size and offset, the offsets
//! counted from that TIFF header, the first image's 0) or, failing that, its XMP `Container:Directory` (each item's
//! `Item:Length` and `Item:Padding` after the end of the picture). What the map means is in the map's own XMP:
//! `hdrgm:` fields (Ultra HDR, `Adobe`), or Apple's auxiliary type, whose headroom is in the picture's maker note.

use super::{
    APPLE_AUX, Adobe, Error, GainMap, Image, Metadata, adobe_from_xmp, apple_headroom_from_exif,
    apple_headroom_from_xmp,
};

/// The XMP segment's signature (APP1).
pub(super) const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
/// The EXIF segment's (APP1).
pub(super) const EXIF: &[u8] = b"Exif\0\0";
/// The Multi-Picture Format segment's (APP2).
const MPF: &[u8] = b"MPF\0";
/// The GContainer namespaces, Ultra HDR's directory of the file's images.
const CONTAINER: &str = "http://ns.google.com/photos/1.0/container/";
const ITEM: &str = "http://ns.google.com/photos/1.0/container/item/";

/// What a JPEG's header segments (those before its first scan) say: its XMP, its EXIF (the TIFF structure) and its
/// Multi-Picture Format index (the TIFF-shaped structure after `MPF\0`, and where it starts in the JPEG).
#[derive(Default)]
struct Header<'a> {
    xmp: Option<&'a [u8]>,
    exif: Option<&'a [u8]>,
    mpf: Option<(usize, &'a [u8])>,
}

/// The header segments of the JPEG at the start of `jpeg`; `None` where it isn't a JPEG.
fn header(jpeg: &[u8]) -> Option<Header<'_>> {
    if jpeg.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut h = Header::default();
    let mut at = 2;
    loop {
        // Fill bytes may come before a marker.
        while jpeg.get(at)? == &0xff && jpeg.get(at + 1)? == &0xff {
            at += 1;
        }
        if jpeg.get(at)? != &0xff {
            return Some(h);
        }
        let marker = *jpeg.get(at + 1)?;
        if marker == 0xda || marker == 0xd9 {
            return Some(h);
        }
        if (0xd0..=0xd7).contains(&marker) || marker == 0x01 {
            at += 2;
            continue;
        }
        let len = u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]) as usize;
        let body_at = at + 4;
        let body = jpeg.get(body_at..(at + 2 + len).max(body_at))?;
        match marker {
            0xe1 if body.starts_with(XMP) && h.xmp.is_none() => h.xmp = Some(&body[XMP.len()..]),
            0xe1 if body.starts_with(EXIF) && h.exif.is_none() => {
                h.exif = Some(&body[EXIF.len()..])
            }
            0xe2 if body.starts_with(MPF) && h.mpf.is_none() => {
                h.mpf = Some((body_at + MPF.len(), &body[MPF.len()..]))
            }
            _ => {}
        }
        at += 2 + len;
    }
}

/// The images after the first that a Multi-Picture Format index lists: where each starts in the file and its size.
fn mpf_images(start: usize, mpf: &[u8]) -> Vec<(usize, usize)> {
    let Some(t) = super::Tiff::new(mpf) else {
        return Vec::new();
    };
    let Some(entry) = t.u32(4).and_then(|ifd| t.entry(ifd as usize, 0xb002)) else {
        return Vec::new();
    };
    let Some(at) = entry.data_offset() else {
        return Vec::new();
    };
    (1..entry.count as usize / 16)
        .filter_map(|i| {
            let e = at + i * 16;
            let (size, offset) = (t.u32(e + 4)? as usize, t.u32(e + 8)? as usize);
            (offset > 0 && size > 0).then_some((start + offset, size))
        })
        .collect()
}

/// Where the JPEG at the start of `jpeg` ends: just past its end-of-image marker, its scans walked (a marker inside
/// entropy-coded data is a 0xFF not followed by 0x00 nor a restart).
fn end_of_image(jpeg: &[u8]) -> Option<usize> {
    let mut at = 2;
    loop {
        while jpeg.get(at)? == &0xff && jpeg.get(at + 1)? == &0xff {
            at += 1;
        }
        if jpeg.get(at)? != &0xff {
            return None;
        }
        let marker = *jpeg.get(at + 1)?;
        match marker {
            0xd9 => return Some(at + 2),
            0xd0..=0xd7 | 0x01 => at += 2,
            _ => {
                let len = u16::from_be_bytes([*jpeg.get(at + 2)?, *jpeg.get(at + 3)?]) as usize;
                at += 2 + len;
                if marker == 0xda {
                    // Entropy-coded data, up to the next marker.
                    loop {
                        if *jpeg.get(at)? == 0xff {
                            let next = *jpeg.get(at + 1)?;
                            if next != 0x00 && !(0xd0..=0xd7).contains(&next) && next != 0xff {
                                break;
                            }
                        }
                        at += 1;
                    }
                }
            }
        }
    }
}

/// The images after the first that the XMP's `Container:Directory` lists (Ultra HDR's): each after the picture,
/// the items' lengths and paddings summed.
fn container_images(jpeg: &[u8], xmp: &str) -> Vec<(usize, usize)> {
    let Some(mut at) = end_of_image(jpeg) else {
        return Vec::new();
    };
    let start = xmp.find("<x:xmpmeta").or_else(|| xmp.find("<rdf:RDF"));
    let end = xmp
        .rfind("</x:xmpmeta>")
        .map(|i| i + 12)
        .or_else(|| xmp.rfind("</rdf:RDF>").map(|i| i + 10));
    let Some(doc) = start
        .zip(end)
        .and_then(|(s, e)| xmp.get(s..e))
        .and_then(|x| roxmltree::Document::parse(x).ok())
    else {
        return Vec::new();
    };
    let number = |n: &roxmltree::Node, name: &str| -> usize {
        n.attribute((ITEM, name))
            .or_else(|| {
                n.children()
                    .find(|c| c.tag_name().namespace() == Some(ITEM) && c.tag_name().name() == name)
                    .and_then(|c| c.text())
            })
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0)
    };
    let items: Vec<roxmltree::Node> = doc
        .descendants()
        .filter(|n| n.tag_name().namespace() == Some(CONTAINER) && n.tag_name().name() == "Item")
        .collect();
    let mut found = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let padding = number(item, "Padding");
        if i == 0 {
            at += padding;
            continue;
        }
        let length = number(item, "Length");
        if length > 0 {
            found.push((at, length));
        }
        at += length + padding;
    }
    found
}

/// The gain map of a JPEG, where it has one this reads (module notes).
pub(super) fn read(bytes: &[u8]) -> Result<Option<GainMap>, Error> {
    let Some(h) = header(bytes) else {
        return Ok(None);
    };
    let mut candidates = h
        .mpf
        .map(|(start, mpf)| mpf_images(start, mpf))
        .unwrap_or_default();
    if candidates.is_empty()
        && let Some(xmp) = h.xmp
    {
        candidates = container_images(bytes, &String::from_utf8_lossy(xmp));
    }
    for (at, size) in candidates {
        let Some(image) = bytes.get(at..at.saturating_add(size).min(bytes.len())) else {
            continue;
        };
        let Some(xmp) = header(image).and_then(|g| g.xmp) else {
            continue;
        };
        let xmp = String::from_utf8_lossy(xmp);
        let metadata = if let Some(adobe) = adobe_from_xmp(&xmp)? {
            Metadata::Adobe(adobe)
        } else if xmp.contains(APPLE_AUX) {
            let headroom = h
                .exif
                .and_then(apple_headroom_from_exif)
                .or_else(|| apple_headroom_from_xmp(&xmp))
                .ok_or_else(|| {
                    Error::new("an Apple gain map without its headroom (maker note or XMP)")
                })?;
            Metadata::Apple { headroom }
        } else {
            continue;
        };
        return Ok(Some(GainMap {
            metadata,
            image: decode(image)?,
        }));
    }
    Ok(None)
}

/// A gain map JPEG's pixels as stored (no transfer undone).
fn decode(jpeg: &[u8]) -> Result<Image, Error> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    let bad = |e: String| Error::new(format!("the gain map's JPEG: {e}"));
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg));
    decoder.set_options(
        zune_jpeg::zune_core::options::DecoderOptions::default()
            .jpeg_set_out_colorspace(ColorSpace::RGB),
    );
    let pixels = decoder.decode().map_err(|e| bad(e.to_string()))?;
    let info = decoder
        .info()
        .ok_or_else(|| bad("no frame header".into()))?;
    let channels = match decoder.output_colorspace() {
        Some(ColorSpace::RGB) => 3,
        Some(ColorSpace::Luma) => 1,
        other => return Err(bad(format!("{other:?} isn't converted to RGB"))),
    };
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    if pixels.len() < width as usize * height as usize * channels {
        return Err(bad("short of samples".into()));
    }
    Ok(Image {
        width,
        height,
        channels,
        samples: pixels.iter().map(|&v| f32::from(v) / 255.0).collect(),
    }
    .collapsed())
}

/// An Ultra HDR JPEG put together from a picture's JPEG and its gain map's: the picture with an XMP
/// `Container:Directory` (and `hdrgm:Version`) and a Multi-Picture Format index naming the gain map, then the gain
/// map with `metadata` as its `hdrgm:` XMP (one value a field, the first channel's). Only the container: both JPEGs
/// come encoded. How the tests here and the worker's make an HDR photo, there being no Ultra HDR encoder in the image.
pub fn ultra_hdr(base: &[u8], gain_map: &[u8], metadata: &Adobe) -> Vec<u8> {
    let list = |v: &[f32; 3]| format!("{}", v[0]);
    let gain_xmp = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:hdrgm=\"{hdrgm}\" hdrgm:Version=\"1.0\" hdrgm:GainMapMin=\"{min}\" \
         hdrgm:GainMapMax=\"{max}\" hdrgm:Gamma=\"{gamma}\" hdrgm:OffsetSDR=\"{osdr}\" hdrgm:OffsetHDR=\"{ohdr}\" \
         hdrgm:HDRCapacityMin=\"{cmin}\" hdrgm:HDRCapacityMax=\"{cmax}\" hdrgm:BaseRenditionIsHDR=\"{hdr}\"/>\
         </rdf:RDF></x:xmpmeta>",
        hdrgm = super::HDRGM,
        min = list(&metadata.min),
        max = list(&metadata.max),
        gamma = list(&metadata.gamma),
        osdr = list(&metadata.offset_sdr),
        ohdr = list(&metadata.offset_hdr),
        cmin = metadata.capacity_min,
        cmax = metadata.capacity_max,
        hdr = if metadata.base_is_hdr {
            "True"
        } else {
            "False"
        },
    );
    let gain = with_segments(gain_map, &[app(0xe1, XMP, gain_xmp.as_bytes())]);
    let primary_xmp = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:Container=\"{CONTAINER}\" xmlns:Item=\"{ITEM}\" \
         xmlns:hdrgm=\"{hdrgm}\" hdrgm:Version=\"1.0\"><Container:Directory><rdf:Seq>\
         <rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Semantic=\"Primary\" Item:Mime=\"image/jpeg\"/></rdf:li>\
         <rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Semantic=\"GainMap\" Item:Mime=\"image/jpeg\" \
         Item:Length=\"{length}\"/></rdf:li></rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>",
        hdrgm = super::HDRGM,
        length = gain.len(),
    );
    two_pictures(base, vec![app(0xe1, XMP, primary_xmp.as_bytes())], &gain)
}

/// `base` with `segments` and a Multi-Picture Format index naming `second` as its second picture, then `second`.
pub(super) fn two_pictures(base: &[u8], segments: Vec<Vec<u8>>, second: &[u8]) -> Vec<u8> {
    // The MPF index is the same size whatever its numbers, so lay it out once to learn the picture's length.
    let mpf = |primary_len: u32, mpf_start: u32| {
        let mut t = Vec::new();
        t.extend_from_slice(b"MM\0\x2a");
        t.extend_from_slice(&8u32.to_be_bytes());
        t.extend_from_slice(&3u16.to_be_bytes());
        let entry = |t: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            t.extend_from_slice(&tag.to_be_bytes());
            t.extend_from_slice(&kind.to_be_bytes());
            t.extend_from_slice(&count.to_be_bytes());
            t.extend_from_slice(&value);
        };
        // MPFVersion "0100", NumberOfImages 2, MPEntry (two of 16 bytes, after the IFD's next-IFD offset).
        entry(&mut t, 0xb000, 7, 4, *b"0100");
        entry(&mut t, 0xb001, 4, 1, 2u32.to_be_bytes());
        entry(&mut t, 0xb002, 7, 32, (8u32 + 2 + 3 * 12 + 4).to_be_bytes());
        t.extend_from_slice(&0u32.to_be_bytes());
        // The picture (a baseline primary image, representative), then the second, counted from the TIFF header.
        t.extend_from_slice(&0x2003_0000u32.to_be_bytes());
        t.extend_from_slice(&primary_len.to_be_bytes());
        t.extend_from_slice(&0u32.to_be_bytes());
        t.extend_from_slice(&[0; 4]);
        t.extend_from_slice(&0u32.to_be_bytes());
        t.extend_from_slice(&(second.len() as u32).to_be_bytes());
        t.extend_from_slice(&primary_len.saturating_sub(mpf_start).to_be_bytes());
        t.extend_from_slice(&[0; 4]);
        app(0xe2, MPF, &t)
    };
    let before: usize = segments.iter().map(Vec::len).sum();
    let mut draft = segments.clone();
    draft.push(mpf(0, 0));
    let primary_len = with_segments(base, &draft).len() as u32;
    // The TIFF header starts after the other segments, the APP2 marker and length, and `MPF\0`.
    let mpf_start = (insertion_point(base) + before + 4 + MPF.len()) as u32;
    let mut all = segments;
    all.push(mpf(primary_len, mpf_start));
    let mut out = with_segments(base, &all);
    out.extend_from_slice(second);
    out
}

/// An APPn segment: marker, length, signature, body.
pub(super) fn app(marker: u8, signature: &[u8], body: &[u8]) -> Vec<u8> {
    let len = (2 + signature.len() + body.len()) as u16;
    let mut s = vec![0xff, marker];
    s.extend_from_slice(&len.to_be_bytes());
    s.extend_from_slice(signature);
    s.extend_from_slice(body);
    s
}

/// Where segments go in a JPEG: after its SOI, and after a JFIF APP0 there, which must come first.
fn insertion_point(jpeg: &[u8]) -> usize {
    if jpeg.get(2..4) == Some(&[0xff, 0xe0]) {
        let len = u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
        4 + len
    } else {
        2
    }
}

/// `jpeg` with `segments` inserted where they go.
pub(super) fn with_segments(jpeg: &[u8], segments: &[Vec<u8>]) -> Vec<u8> {
    let at = insertion_point(jpeg);
    let mut out = jpeg[..at].to_vec();
    for s in segments {
        out.extend_from_slice(s);
    }
    out.extend_from_slice(&jpeg[at..]);
    out
}
