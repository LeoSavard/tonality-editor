// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! An iPhone HEIC's gain map: the auxiliary image `urn:com:apple:photo:2020:aux:hdrgainmap` of the primary image,
//! found by reading the file's boxes (ISO/IEC 14496-12's box structure, HEIF's items: `pitm`, `iinf`, `iref`'s
//! `auxl`, `iprp`'s `auxC`, `iloc`), its headroom from the primary's EXIF item (Apple's maker note) or the gain map's
//! own XMP item.
//!
//! **Decoding it.** HEIC is decoded by an external program, never in this process (`decoded`), and those programs
//! decode a file's primary image. So the gain map is decoded from a copy of the file whose primary item is the gain
//! map: the copy differs in two places, of the same size, so every offset in it still holds: `pitm` names the gain
//! map's item, and the gain map's `infe` no longer marks it hidden (a decoder refuses a hidden primary). The
//! decoder turns it as its own `irot` and `imir` say (an iPhone gives its gain map the picture's); a gain map
//! without any is turned as the picture is.

use std::collections::HashMap;

use super::{
    APPLE_AUX, Error, GainMap, Metadata, apple_headroom_from_exif, apple_headroom_from_xmp,
};

/// A box: its type, where its body starts and where it ends.
#[derive(Clone, Copy, Debug)]
struct Bx {
    kind: [u8; 4],
    body: usize,
    end: usize,
}

/// The boxes between `from` and `to`.
fn boxes(data: &[u8], from: usize, to: usize) -> Vec<Bx> {
    let mut found = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[at + 4..at + 8].try_into().unwrap();
        let (size, header) = match size {
            0 => (to - at, 8),
            1 => {
                let Some(b) = data.get(at + 8..at + 16) else {
                    break;
                };
                (u64::from_be_bytes(b.try_into().unwrap()) as usize, 16)
            }
            n => (n, 8),
        };
        if size < header || at + size > to {
            break;
        }
        found.push(Bx {
            kind,
            body: at + header,
            end: at + size,
        });
        at += size;
    }
    found
}

/// Big-endian reads that fail rather than panic past the end.
fn be(data: &[u8], at: usize, n: usize) -> Result<u64, Error> {
    let b = data
        .get(at..at + n)
        .ok_or_else(|| Error::new("a HEIF box runs past the end of the file"))?;
    Ok(b.iter().fold(0u64, |v, &x| (v << 8) | u64::from(x)))
}

/// An item, from its `infe`: its type, and where its flags' last byte is (the hidden flag is its lowest bit).
#[derive(Clone, Debug)]
struct Item {
    kind: [u8; 4],
    flags_at: usize,
    content_type: String,
}

/// Where an item's data is (`iloc`): in the file (construction method 0) or in `idat` (1), as extents.
#[derive(Clone, Debug)]
struct Location {
    method: u8,
    extents: Vec<(u64, u64)>,
}

/// What a HEIF file's `meta` box says, as much as finding a gain map takes.
#[derive(Default, Debug)]
struct Meta {
    primary: u32,
    /// Where `pitm`'s item ID is, and its width in bytes.
    pitm_at: usize,
    pitm_width: usize,
    items: HashMap<u32, Item>,
    /// `iref`'s references: type, from, to.
    refs: Vec<([u8; 4], u32, Vec<u32>)>,
    /// `ipco`'s properties, in order (`ipma` counts them from 1).
    properties: Vec<Bx>,
    associations: HashMap<u32, Vec<usize>>,
    locations: HashMap<u32, Location>,
    idat: Option<(usize, usize)>,
}

fn parse(data: &[u8]) -> Result<Meta, Error> {
    let top = boxes(data, 0, data.len());
    let meta = top
        .iter()
        .find(|b| &b.kind == b"meta")
        .ok_or_else(|| Error::new("a HEIF file without a meta box"))?;
    let mut m = Meta::default();
    for b in boxes(data, meta.body + 4, meta.end) {
        let version = *data.get(b.body).unwrap_or(&0);
        match &b.kind {
            b"pitm" => {
                m.pitm_width = if version == 0 { 2 } else { 4 };
                m.pitm_at = b.body + 4;
                m.primary = be(data, m.pitm_at, m.pitm_width)? as u32;
            }
            b"iinf" => {
                let first = b.body + if version == 0 { 6 } else { 8 };
                for e in boxes(data, first, b.end)
                    .iter()
                    .filter(|e| &e.kind == b"infe")
                {
                    let v = *data.get(e.body).unwrap_or(&0);
                    if v < 2 {
                        continue;
                    }
                    let id_width = if v == 2 { 2 } else { 4 };
                    let id = be(data, e.body + 4, id_width)? as u32;
                    let kind_at = e.body + 4 + id_width + 2;
                    let kind: [u8; 4] = data
                        .get(kind_at..kind_at + 4)
                        .and_then(|k| k.try_into().ok())
                        .ok_or_else(|| Error::new("a short infe box"))?;
                    // The item's name, then for a `mime` item its content type, each ended by a NUL.
                    let strings = data.get(kind_at + 4..e.end).unwrap_or_default();
                    let mut parts = strings.split(|&c| c == 0);
                    let _name = parts.next();
                    let content_type = if &kind == b"mime" {
                        String::from_utf8_lossy(parts.next().unwrap_or_default()).to_string()
                    } else {
                        String::new()
                    };
                    m.items.insert(
                        id,
                        Item {
                            kind,
                            flags_at: e.body + 3,
                            content_type,
                        },
                    );
                }
            }
            b"iref" => {
                let width = if version == 0 { 2 } else { 4 };
                for r in boxes(data, b.body + 4, b.end) {
                    let from = be(data, r.body, width)? as u32;
                    let count = be(data, r.body + width, 2)? as usize;
                    let to = (0..count)
                        .map(|i| be(data, r.body + width + 2 + i * width, width).map(|v| v as u32))
                        .collect::<Result<_, _>>()?;
                    m.refs.push((r.kind, from, to));
                }
            }
            b"iprp" => {
                for p in boxes(data, b.body, b.end) {
                    match &p.kind {
                        b"ipco" => m.properties = boxes(data, p.body, p.end),
                        b"ipma" => {
                            let v = *data.get(p.body).unwrap_or(&0);
                            let f = be(data, p.body + 1, 3)?;
                            let count = be(data, p.body + 4, 4)? as usize;
                            let mut at = p.body + 8;
                            for _ in 0..count.min(1 << 20) {
                                let id_width = if v < 1 { 2 } else { 4 };
                                let id = be(data, at, id_width)? as u32;
                                at += id_width;
                                let n = be(data, at, 1)? as usize;
                                at += 1;
                                let mut list = Vec::with_capacity(n);
                                for _ in 0..n {
                                    if f & 1 != 0 {
                                        list.push(be(data, at, 2)? as usize & 0x7fff);
                                        at += 2;
                                    } else {
                                        list.push(be(data, at, 1)? as usize & 0x7f);
                                        at += 1;
                                    }
                                }
                                m.associations.insert(id, list);
                            }
                        }
                        _ => {}
                    }
                }
            }
            b"iloc" => {
                let sizes = be(data, b.body + 4, 1)?;
                let (offset_size, length_size) = ((sizes >> 4) as usize, (sizes & 15) as usize);
                let more = be(data, b.body + 5, 1)?;
                let base_size = (more >> 4) as usize;
                let index_size = if version >= 1 {
                    (more & 15) as usize
                } else {
                    0
                };
                let (count, mut at) = if version < 2 {
                    (be(data, b.body + 6, 2)? as usize, b.body + 8)
                } else {
                    (be(data, b.body + 6, 4)? as usize, b.body + 10)
                };
                for _ in 0..count.min(1 << 20) {
                    let id_width = if version < 2 { 2 } else { 4 };
                    let id = be(data, at, id_width)? as u32;
                    at += id_width;
                    let method = if version >= 1 {
                        let m = be(data, at, 2)? as u8 & 15;
                        at += 2;
                        m
                    } else {
                        0
                    };
                    at += 2; // data_reference_index
                    let base = be(data, at, base_size)?;
                    at += base_size;
                    let n = be(data, at, 2)? as usize;
                    at += 2;
                    let mut extents = Vec::with_capacity(n);
                    for _ in 0..n {
                        at += index_size;
                        let offset = be(data, at, offset_size)?;
                        at += offset_size;
                        let length = be(data, at, length_size)?;
                        at += length_size;
                        extents.push((base + offset, length));
                    }
                    m.locations.insert(id, Location { method, extents });
                }
            }
            b"idat" => m.idat = Some((b.body, b.end)),
            _ => {}
        }
    }
    if m.pitm_width == 0 {
        return Err(Error::new("a HEIF file without a primary item"));
    }
    Ok(m)
}

impl Meta {
    /// An item's properties, in the order `ipma` lists them.
    fn properties_of(&self, id: u32) -> impl Iterator<Item = &Bx> {
        self.associations
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|&i| i.checked_sub(1).and_then(|i| self.properties.get(i)))
    }

    /// An item's auxiliary type (its `auxC`), where it has one.
    fn aux_type(&self, data: &[u8], id: u32) -> Option<String> {
        let p = self.properties_of(id).find(|p| &p.kind == b"auxC")?;
        let s = data.get(p.body + 4..p.end)?;
        let s = s.split(|&c| c == 0).next()?;
        Some(String::from_utf8_lossy(s).to_string())
    }

    /// The items that refer to `to` by references of `kind`.
    fn referring(&self, kind: &[u8; 4], to: u32) -> impl Iterator<Item = u32> {
        self.refs
            .iter()
            .filter(move |(k, _, t)| k == kind && t.contains(&to))
            .map(|(_, from, _)| *from)
    }

    /// An item's data, its extents joined.
    fn data(&self, data: &[u8], id: u32) -> Option<Vec<u8>> {
        let loc = self.locations.get(&id)?;
        let (base, end) = match loc.method {
            0 => (0, data.len()),
            1 => self.idat?,
            _ => return None,
        };
        let mut out = Vec::new();
        for &(offset, length) in &loc.extents {
            let from = base + usize::try_from(offset).ok()?;
            let to = if length == 0 {
                end
            } else {
                from.checked_add(usize::try_from(length).ok()?)?
            };
            out.extend_from_slice(data.get(from..to.min(end))?);
        }
        Some(out)
    }

    /// An item's turns and mirrors (`irot`, `imir`), in the order they apply: a quarter-turn count anticlockwise, or
    /// a mirror's axis.
    fn transforms(&self, data: &[u8], id: u32) -> Vec<Transform> {
        self.properties_of(id)
            .filter_map(|p| {
                let v = *data.get(p.body)?;
                match &p.kind {
                    b"irot" => Some(Transform::Rotate(v & 3)),
                    b"imir" => Some(Transform::Mirror(v & 1)),
                    _ => None,
                }
            })
            .collect()
    }
}

/// A HEIF transformative property.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Transform {
    Rotate(u8),
    Mirror(u8),
}

/// Where a HEIC's Apple gain map is, and its headroom: the gain map's item, from the file's boxes alone.
#[derive(Debug, PartialEq)]
struct Found {
    item: u32,
    headroom: f32,
}

/// The Apple gain map of the primary image, where the file has one: `None` where it has none, an error where it
/// has one whose headroom can't be found.
fn find(data: &[u8], m: &Meta) -> Result<Option<Found>, Error> {
    let Some(item) = m
        .referring(b"auxl", m.primary)
        .find(|&id| m.aux_type(data, id).as_deref() == Some(APPLE_AUX))
    else {
        if m.items.values().any(|i| &i.kind == b"tmap") {
            tracing::debug!("a HEIC with an ISO 21496-1 gain map alone: not read (module notes)");
        }
        return Ok(None);
    };
    let from_exif = m
        .referring(b"cdsc", m.primary)
        .filter(|id| m.items.get(id).is_some_and(|i| &i.kind == b"Exif"))
        .find_map(|id| {
            let exif = m.data(data, id)?;
            // The TIFF header's offset after these four bytes, then the TIFF.
            let skip = u32::from_be_bytes(exif.get(..4)?.try_into().ok()?) as usize;
            apple_headroom_from_exif(exif.get(4 + skip..)?)
        });
    let from_xmp = || {
        m.referring(b"cdsc", item)
            .filter(|id| {
                m.items
                    .get(id)
                    .is_some_and(|i| &i.kind == b"mime" && i.content_type.contains("rdf+xml"))
            })
            .find_map(|id| apple_headroom_from_xmp(&String::from_utf8_lossy(&m.data(data, id)?)))
    };
    let headroom = from_exif
        .or_else(from_xmp)
        .ok_or_else(|| Error::new("an Apple gain map without its headroom (maker note or XMP)"))?;
    Ok(Some(Found { item, headroom }))
}

/// A copy of the file whose primary item is `item`, shown (module notes).
fn with_primary(data: &[u8], m: &Meta, item: u32) -> Result<Vec<u8>, Error> {
    if m.pitm_width == 2 && item > 0xffff {
        return Err(Error::new(
            "the gain map's item ID doesn't fit the primary's",
        ));
    }
    let flags_at = m
        .items
        .get(&item)
        .ok_or_else(|| Error::new("the gain map has no infe"))?
        .flags_at;
    let mut copy = data.to_vec();
    let id = u64::from(item).to_be_bytes();
    copy[m.pitm_at..m.pitm_at + m.pitm_width].copy_from_slice(&id[8 - m.pitm_width..]);
    copy[flags_at] &= !1;
    Ok(copy)
}

/// The gain map of a HEIC, where it has one this reads (module notes).
pub(super) fn read(data: &[u8]) -> Result<Option<GainMap>, Error> {
    let m = parse(data)?;
    let Some(found) = find(data, &m)? else {
        return Ok(None);
    };
    let dir = tempfile::tempdir().map_err(|e| Error::new(e.to_string()))?;
    let copy = dir.path().join("gainmap.heic");
    std::fs::write(&copy, with_primary(data, &m, found.item)?)
        .map_err(|e| Error::new(e.to_string()))?;
    let (bytes, kind) =
        crate::decoded::run_heif_decoder(&copy).map_err(|e| Error::new(e.to_string()))?;
    let mut image = super::plain(&bytes, kind)?;
    // A gain map without turns of its own is turned as the picture is.
    if m.transforms(data, found.item).is_empty() {
        for t in m.transforms(data, m.primary) {
            image = match t {
                Transform::Rotate(q) => image.rotated(q),
                Transform::Mirror(axis) => image.mirrored(axis),
            };
        }
    }
    Ok(Some(GainMap {
        metadata: Metadata::Apple {
            headroom: found.headroom,
        },
        image,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gainmap::tests::exif_with_maker_note;

    /// A box of `kind` around `body`.
    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        b.extend_from_slice(kind);
        b.extend_from_slice(body);
        b
    }

    /// A full box: version, flags, then `body`.
    fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut b = vec![version];
        b.extend_from_slice(&flags.to_be_bytes()[1..]);
        b.extend_from_slice(body);
        bx(kind, &b)
    }

    fn infe(id: u16, kind: &[u8; 4], hidden: bool, content_type: &str) -> Vec<u8> {
        let mut b = id.to_be_bytes().to_vec();
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(kind);
        b.push(0); // name
        if !content_type.is_empty() {
            b.extend_from_slice(content_type.as_bytes());
            b.push(0);
        }
        full(b"infe", 2, u32::from(hidden), &b)
    }

    fn reference(kind: &[u8; 4], from: u16, to: &[u16]) -> Vec<u8> {
        let mut b = from.to_be_bytes().to_vec();
        b.extend_from_slice(&(to.len() as u16).to_be_bytes());
        for t in to {
            b.extend_from_slice(&t.to_be_bytes());
        }
        bx(kind, &b)
    }

    /// A HEIC's boxes as an iPhone lays them out, without the coded images: a primary (1), its gain map (2) with
    /// the auxiliary type and turned as the primary is, a depth map (3) of another auxiliary type, the primary's
    /// EXIF (4) and the gain map's XMP (5), the last two in `idat`.
    fn iphone_like(exif: &[u8], xmp: &str, gain_map_turned: bool) -> Vec<u8> {
        let mut idat = Vec::new();
        let mut exif_item = 0u32.to_be_bytes().to_vec();
        exif_item.extend_from_slice(exif);
        let exif_at = idat.len();
        idat.extend_from_slice(&exif_item);
        let xmp_at = idat.len();
        idat.extend_from_slice(xmp.as_bytes());

        let mut iinf = 5u16.to_be_bytes().to_vec();
        iinf.extend(infe(1, b"hvc1", false, ""));
        iinf.extend(infe(2, b"hvc1", true, ""));
        iinf.extend(infe(3, b"hvc1", true, ""));
        iinf.extend(infe(4, b"Exif", true, ""));
        iinf.extend(infe(5, b"mime", true, "application/rdf+xml"));
        let mut iref = Vec::new();
        iref.extend(reference(b"auxl", 2, &[1]));
        iref.extend(reference(b"auxl", 3, &[1]));
        iref.extend(reference(b"cdsc", 4, &[1]));
        iref.extend(reference(b"cdsc", 5, &[2]));
        let aux = |t: &str| {
            let mut b = t.as_bytes().to_vec();
            b.push(0);
            full(b"auxC", 0, 0, &b)
        };
        let mut ipco = Vec::new();
        ipco.extend(bx(b"irot", &[3])); // 1
        ipco.extend(aux(APPLE_AUX)); // 2
        ipco.extend(aux("urn:mpeg:hevc:2015:auxid:2")); // 3
        ipco.extend(bx(b"imir", &[0])); // 4
        let mut ipma = 3u32.to_be_bytes().to_vec();
        for (id, props) in [
            (1u16, vec![0x81u8, 0x84]),
            (
                2,
                if gain_map_turned {
                    vec![0x82, 0x81, 0x84]
                } else {
                    vec![0x82]
                },
            ),
            (3, vec![0x83]),
        ] {
            ipma.extend_from_slice(&id.to_be_bytes());
            ipma.push(props.len() as u8);
            ipma.extend_from_slice(&props);
        }
        let mut iprp = bx(b"ipco", &ipco);
        iprp.extend(full(b"ipma", 0, 0, &ipma));
        // iloc v1: offsets and lengths of 4 bytes, no base; items 4 and 5 in idat.
        let mut iloc = vec![0x44, 0x00];
        iloc.extend_from_slice(&2u16.to_be_bytes());
        for (id, at, len) in [(4u16, exif_at, exif_item.len()), (5, xmp_at, xmp.len())] {
            iloc.extend_from_slice(&id.to_be_bytes());
            iloc.extend_from_slice(&1u16.to_be_bytes());
            iloc.extend_from_slice(&0u16.to_be_bytes());
            iloc.extend_from_slice(&1u16.to_be_bytes());
            iloc.extend_from_slice(&(at as u32).to_be_bytes());
            iloc.extend_from_slice(&(len as u32).to_be_bytes());
        }
        let mut meta = full(
            b"hdlr",
            0,
            0,
            &[
                0, 0, 0, 0, b'p', b'i', b'c', b't', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
        );
        meta.extend(full(b"pitm", 0, 0, &1u16.to_be_bytes()));
        meta.extend(full(b"iinf", 0, 0, &iinf));
        meta.extend(full(b"iref", 0, 0, &iref));
        meta.extend(bx(b"iprp", &iprp));
        meta.extend(bx(b"idat", &idat));
        meta.extend(full(b"iloc", 1, 0, &iloc));
        let mut file = bx(b"ftyp", b"heic\0\0\0\0mif1heic");
        file.extend(full(b"meta", 0, 0, &meta));
        file
    }

    const XMP: &str = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF \
        xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" \
        xmlns:HDRGainMap=\"http://ns.apple.com/HDRGainMap/1.0/\"><HDRGainMap:HDRGainMapVersion>131072\
        </HDRGainMap:HDRGainMapVersion><HDRGainMap:HDRGainMapHeadroom>4.078541</HDRGainMap:HDRGainMapHeadroom>\
        </rdf:Description></rdf:RDF></x:xmpmeta>";

    /// The gain map is the primary's auxiliary image of Apple's type, not another auxiliary image; its headroom is
    /// the maker note's (tags 33 1.01 and 48 0.9074: 2^(2.303 − 0.303 · 0.9074) = 4.0785, what the XMP says too).
    #[test]
    fn an_iphone_heics_gain_map_and_headroom_are_found_in_its_boxes() {
        let exif = exif_with_maker_note((1_058_986, 1_048_501), (18_065, 19_908));
        let file = iphone_like(&exif, XMP, true);
        let m = parse(&file).unwrap();
        assert_eq!(m.primary, 1);
        let found = find(&file, &m).unwrap().unwrap();
        assert_eq!(found.item, 2);
        assert!((found.headroom - 4.0785).abs() < 1e-3, "{}", found.headroom);
        assert_eq!(
            m.transforms(&file, 2),
            vec![Transform::Rotate(3), Transform::Mirror(0)]
        );

        // Without a maker note, the gain map's XMP says the headroom.
        let file = iphone_like(b"MM\0\x2a\0\0\0\x08\0\0\0\0\0\0", XMP, true);
        let m = parse(&file).unwrap();
        let found = find(&file, &m).unwrap().unwrap();
        assert!(
            (found.headroom - 4.078541).abs() < 1e-6,
            "{}",
            found.headroom
        );
    }

    /// The copy handed to the decoder differs in its primary item and the gain map's hidden flag, nothing else.
    #[test]
    fn the_copy_decoded_names_the_gain_map_its_primary_and_shows_it() {
        let exif = exif_with_maker_note((1, 1), (1, 2));
        let file = iphone_like(&exif, XMP, true);
        let m = parse(&file).unwrap();
        let copy = with_primary(&file, &m, 2).unwrap();
        assert_eq!(copy.len(), file.len());
        let changed: Vec<usize> = (0..file.len()).filter(|&i| copy[i] != file[i]).collect();
        assert_eq!(changed.len(), 2, "{changed:?}");
        let again = parse(&copy).unwrap();
        assert_eq!(again.primary, 2);
        assert_eq!(copy[again.items[&2].flags_at] & 1, 0);
        assert_eq!(
            copy[again.items[&3].flags_at] & 1,
            1,
            "another item stays hidden"
        );
    }

    /// A HEIC without Apple's gain map has none; one whose gain map has no headroom anywhere is an error (shown as
    /// its SDR picture, the reason logged).
    #[test]
    fn without_a_gain_map_or_its_headroom_none_is_read() {
        let mut file = iphone_like(&exif_with_maker_note((1, 1), (1, 2)), XMP, true);
        // The gain map's auxiliary type made another.
        let at = file
            .windows(APPLE_AUX.len())
            .position(|w| w == APPLE_AUX.as_bytes())
            .unwrap();
        file[at + APPLE_AUX.len() - 1] = b'x';
        let m = parse(&file).unwrap();
        assert_eq!(find(&file, &m).unwrap(), None);

        let file = iphone_like(b"MM\0\x2a\0\0\0\x08\0\0\0\0\0\0", "<x:xmpmeta/>", true);
        let m = parse(&file).unwrap();
        assert!(find(&file, &m).is_err());
    }

    /// The real thing, where the fixture is there (a copy under testdata/cache, the release check's): an iPhone
    /// HEIC's gain map item, its headroom by the maker note as its XMP gives it, and, with a HEIF decoder, the gain
    /// map decoded at half the picture's size, turned as it is.
    #[test]
    fn a_real_iphone_heics_gain_map_is_read() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/cache/library/crawl/2026/phone/IMG_2917.heic");
        let Ok(data) = std::fs::read(&path) else {
            return eprintln!("skipping: no {}", path.display());
        };
        let m = parse(&data).unwrap();
        let found = find(&data, &m).unwrap().unwrap();
        assert!((found.headroom - 4.0785).abs() < 1e-3, "{}", found.headroom);
        match read(&data) {
            Ok(Some(map)) => {
                assert_eq!((map.image.width, map.image.height), (2856, 2142));
                assert_eq!(map.image.channels, 1);
            }
            other => eprintln!("not decoded here (no HEIF decoder?): {other:?}"),
        }
    }
}
