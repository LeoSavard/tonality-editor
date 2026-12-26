// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A DNG's own tags, read from its bytes: TIFF's structure of directories (TIFF 6.0, which DNG keeps), the camera
//! profile IFD 0 carries (`crate::dcp`, from the DNG specification's tags) and the gain a mosaic made by Tonalité's
//! phone states. LibRaw reads a DNG's matrices but neither of these.
//!
//! In the colour crate rather than `tonality-raw` so that the browser reads a file it develops itself as the server
//! reads it: one parser, which the worker runs through `tonality_raw::linear_dng` and the page through its colour wasm
//! (`sc_dng_color`), where `tonality-raw`, linked to LibRaw, can't go.
//!
//! The page holds the file in memory and copies what it reads into the wasm's, which never gives memory back, so a
//! reader there is given parts of the file rather than all of it: the first `HEAD` bytes, then the byte ranges it
//! asks for (`Reading::Needs`), each part at its place in the file. A reader knows which fields it reads, and asks
//! for those alone. Adobe's converter keeps IFD 0's values at the start of the file, but writes the original RAW it
//! embeds among them, before the profile's tables: of a 47 MB DNG, the first megabyte and some 120 KB further on are
//! then read, not all 47.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use serde::Serialize;

use crate::camera::illuminant_temperature;
use crate::dcp::{HsvTable, Profile};
use crate::mat::M3;

/// How many of a file's first bytes a reader is given first: where every DNG seen keeps IFD 0, and what the server
/// reads before deciding whether it needs all of the file for the stated gain.
pub const HEAD: usize = 1 << 20;

/// TIFF's header magic: 42 for a TIFF, so for a DNG; a DCP file is the same structure with "RC" in its place.
const TIFF: u16 = 42;
const DCP: u16 = 0x4352;

/// The tags `stated_by_tonalite` reads: `Software` and `BaselineExposure`.
const STATED: [u16; 2] = [305, 50730];

/// Every tag `profile` reads, and the only ones it can: what lets a reader given parts of a file know that it holds
/// all the profile needs.
const PROFILE: [u16; 12] = [
    50778, 50779, // CalibrationIlluminant1, 2
    50936, // ProfileName
    50937, 50938, 50939, // ProfileHueSatMapDims, ProfileHueSatMapData1, 2
    50964, 50965, // ForwardMatrix1, 2
    50981, 50982, // ProfileLookTableDims, ProfileLookTableData
    51107, 51108, // ProfileHueSatMapEncoding, ProfileLookTableEncoding
];

/// A TIFF value, widened: integers and rationals both read as f64 lists.
#[derive(Clone, Debug)]
pub struct Field {
    pub values: Vec<f64>,
    /// An ASCII field's text (`ProfileName`, `Software`); empty for numbers.
    pub text: String,
    /// An UNDEFINED field's bytes, as stored (`ProfileGainTableMap`); its `values` are empty.
    pub bytes: Vec<u8>,
}

/// One directory's fields, by tag.
pub type Tags = HashMap<u16, Field>;

/// Where a field's values are in the file: `[offset, length]` in bytes.
pub type Range = [usize; 2];

/// Some of a file's bytes, and their offset in it.
pub type Part<'a> = (usize, &'a [u8]);

/// The bytes of a TIFF structure a reader holds: all of a file, or parts of it, each at its place in the file.
pub struct Tiff<'a> {
    parts: Vec<Part<'a>>,
    le: bool,
    /// A field was left out: its values lay outside the bytes held (and the bytes are not the whole file, or the
    /// file is cut short), or there were too many of them to read.
    missed: Cell<bool>,
    /// The fields left out for want of their bytes, each one's tag and where its values are.
    left_out: RefCell<Vec<(u16, Range)>>,
}

impl<'a> Tiff<'a> {
    /// The structure `d` begins with, `d` the start of a file or all of it: `None` unless it begins with a byte
    /// order (`II`, `MM`).
    pub fn new(d: &'a [u8]) -> Option<Self> {
        Self::in_parts(&[(0, d)])
    }

    /// The structure of a file of which `parts` are held, each at its offset in the file: `None` unless the part at
    /// its start begins with a byte order.
    pub fn in_parts(parts: &[Part<'a>]) -> Option<Self> {
        let le = match parts.iter().find(|p| p.0 == 0)?.1.get(0..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Self {
            parts: parts.to_vec(),
            le,
            missed: Cell::default(),
            left_out: RefCell::default(),
        })
    }

    /// The file's byte order is little-endian (`II`).
    pub fn little_endian(&self) -> bool {
        self.le
    }

    /// The header's second field: 42 for a TIFF, and so a DNG; 0x4352 ("RC") for a DCP file.
    pub fn magic(&self) -> Option<u16> {
        self.u16(2)
    }

    /// Where IFD 0 is.
    pub fn first_ifd(&self) -> Option<usize> {
        self.u32(4).map(|o| o as usize)
    }

    /// Some field read so far was left out: its values lay outside the bytes held, or there were too many of them.
    pub fn missed(&self) -> bool {
        self.missed.get()
    }

    /// The fields read so far that were left out for want of their bytes: each one's tag and where its values are.
    pub fn left_out(&self) -> Vec<(u16, Range)> {
        self.left_out.borrow().clone()
    }

    /// The `len` bytes at `at`, where one part holds all of them. The arithmetic is checked: in the browser's wasm
    /// an address is 32 bits, and an offset near the top of the range must leave a field out there, as it does on
    /// the server, rather than wrap round to the start of the file.
    fn bytes(&self, at: usize, len: usize) -> Option<&'a [u8]> {
        let end = at.checked_add(len)?;
        self.parts
            .iter()
            .find_map(|&(o, p)| (o <= at && end - o <= p.len()).then(|| &p[at - o..end - o]))
    }

    fn u16_from(&self, b: [u8; 2]) -> u16 {
        if self.le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        }
    }

    fn u32_from(&self, b: [u8; 4]) -> u32 {
        if self.le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    }

    fn u16(&self, o: usize) -> Option<u16> {
        Some(self.u16_from(self.bytes(o, 2)?.try_into().ok()?))
    }

    fn u32(&self, o: usize) -> Option<u32> {
        Some(self.u32_from(self.bytes(o, 4)?.try_into().ok()?))
    }

    /// One IFD's tags, and the offset of the next IFD. A field whose values are not in the bytes held is left out
    /// (`left_out` says where they are); `None` where the directory itself is not.
    pub fn ifd(&self, off: usize) -> Option<(Tags, usize)> {
        let n = self.u16(off)? as usize;
        let mut tags = HashMap::new();
        for i in 0..n.min(4096) {
            let e = off.checked_add(2 + 12 * i)?;
            let (tag, typ, count) = (self.u16(e)?, self.u16(e + 2)?, self.u32(e + 4)? as usize);
            let size = match typ {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => continue,
            };
            if count > 1 << 24 {
                self.missed.set(true);
                continue;
            }
            let total = size * count;
            let at = if total <= 4 {
                e + 8
            } else {
                self.u32(e + 8)? as usize
            };
            let Some(d) = self.bytes(at, total) else {
                self.missed.set(true);
                self.left_out.borrow_mut().push((tag, [at, total]));
                continue;
            };
            let u16_at = |o: usize| self.u16_from([d[o], d[o + 1]]);
            let u32_at = |o: usize| self.u32_from([d[o], d[o + 1], d[o + 2], d[o + 3]]);
            let value = |k: usize| -> f64 {
                let o = k * size;
                match typ {
                    1 | 7 => d[o] as f64,
                    6 => d[o] as i8 as f64,
                    3 => u16_at(o) as f64,
                    8 => u16_at(o) as i16 as f64,
                    4 | 13 => u32_at(o) as f64,
                    9 => u32_at(o) as i32 as f64,
                    5 => u32_at(o) as f64 / u32_at(o + 4).max(1) as f64,
                    10 => u32_at(o) as i32 as f64 / (u32_at(o + 4) as i32).max(1) as f64,
                    11 => f32::from_bits(u32_at(o)) as f64,
                    _ => 0.0,
                }
            };
            let (values, text, bytes) = match typ {
                2 => {
                    let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
                    (
                        Vec::new(),
                        String::from_utf8_lossy(&d[..end]).into_owned(),
                        Vec::new(),
                    )
                }
                7 => (Vec::new(), String::new(), d.to_vec()),
                _ => ((0..count).map(value).collect(), String::new(), Vec::new()),
            };
            tags.insert(
                tag,
                Field {
                    values,
                    text,
                    bytes,
                },
            );
        }
        Some((tags, self.u32(off.checked_add(2 + 12 * n)?)? as usize))
    }
}

/// A field's first value.
pub fn first(tags: &Tags, tag: u16) -> Option<f64> {
    tags.get(&tag)?.values.first().copied()
}

/// Nine values read as a 3 × 3 matrix, rows first.
fn rows(v: &[f64]) -> Option<M3> {
    (v.len() >= 9).then(|| [[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]])
}

/// A field of nine values read as a 3 × 3 matrix, rows first.
pub fn matrix(tags: &Tags, tag: u16) -> Option<M3> {
    rows(&tags.get(&tag)?.values)
}

/// The camera profile a DNG's (or a DCP file's) IFD 0 carries: its name, forward matrices and hue/saturation tables,
/// each with its calibration's temperature. `None` without any of them. Read through `PROFILE` alone.
pub fn profile(ifd0: &Tags) -> Option<Profile> {
    let field = |tag: u16| PROFILE.contains(&tag).then(|| ifd0.get(&tag)).flatten();
    let values = |tag: u16| field(tag).map(|f| f.values.as_slice());
    let first = |tag: u16| values(tag)?.first().copied();
    let temperature = |tag: u16| {
        first(tag)
            .and_then(|code| illuminant_temperature(code as u16))
            .unwrap_or(6504.0)
    };
    let mut forward = vec![];
    for (m, i) in [(50964, 50778), (50965, 50779)] {
        if let Some(m) = values(m).and_then(rows) {
            forward.push((temperature(i), m));
        }
    }
    let table = |dims: u16, data: u16, encoding: u16| -> Option<HsvTable> {
        let dims = match values(dims)? {
            [h, s] => [*h as u32, *s as u32, 1],
            [h, s, v, ..] => [*h as u32, *s as u32, *v as u32],
            _ => return None,
        };
        let t = HsvTable {
            dims,
            data: values(data)?.iter().map(|&v| v as f32).collect(),
            srgb: first(encoding) == Some(1.0),
        };
        t.is_valid().then_some(t)
    };
    let mut hue_sat = vec![];
    for (data, i) in [(50938, 50778), (50939, 50779)] {
        if let Some(t) = table(50937, data, 51107) {
            hue_sat.push((temperature(i), t));
        }
    }
    let look = table(50981, 50982, 51108);
    if forward.is_empty() && hue_sat.is_empty() && look.is_none() {
        return None;
    }
    Some(Profile {
        name: field(50936)
            .map(|f| f.text.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Embedded profile".into()),
        forward,
        hue_sat,
        look,
    })
}

/// The `BaselineExposure` (50730) a DNG's IFD 0 states, in stops, where Tonalité's phone app made the file: its
/// `Software` (305) begins `Tonalit` and the value is finite and within ±8. A photo of the phone's own camera then
/// opens at the gain it states, as the phone shows it, in the place of the stand-in `BASELINE_EV` (the owner,
/// 2026-12-25; PEER P-74). `None` for any other file: other makers' mosaics keep the stand-in. For a mosaic only: a
/// linear DNG's gain is read from every maker's (`tonality_raw::linear_dng`). Reads `STATED` alone.
pub fn stated_by_tonalite(ifd0: &Tags) -> Option<f64> {
    let ours = ifd0
        .get(&305)
        .is_some_and(|f| f.text.starts_with("Tonalit"));
    first(ifd0, 50730)
        .filter(|v| v.is_finite() && v.abs() <= 8.0)
        .filter(|_| ours)
}

/// What a reader makes of the parts of a file it was given: the answer, or the byte ranges of the file it needs
/// beside them. Given them as well, it answers.
#[derive(Clone, Debug, PartialEq)]
pub enum Reading<T> {
    Read(T),
    Needs(Vec<Range>),
}

impl<T> Reading<T> {
    fn needs(&self) -> &[Range] {
        match self {
            Reading::Read(_) => &[],
            Reading::Needs(n) => n,
        }
    }
}

/// How a reading of IFD 0 went.
enum Ifd0 {
    /// The file is no TIFF of the kind asked for: no more of it would say otherwise.
    Not,
    /// IFD 0's directory is not in the parts held.
    Outside,
    /// Its tags, and the fields left out for want of their bytes.
    Read(Tags, Vec<(u16, Range)>),
}

/// IFD 0 of the file of which `parts` are held (the part at 0 its start, at least its first 8 bytes), when its
/// header's magic is one of `magics`.
fn ifd0(parts: &[Part], magics: &[u16]) -> Ifd0 {
    let Some(t) = Tiff::in_parts(parts) else {
        return Ifd0::Not;
    };
    let (Some(magic), Some(off)) = (t.magic(), t.first_ifd()) else {
        return Ifd0::Not;
    };
    if !magics.contains(&magic) {
        return Ifd0::Not;
    }
    match t.ifd(off) {
        Some((tags, _)) => Ifd0::Read(tags, t.left_out()),
        None => Ifd0::Outside,
    }
}

/// Where the fields of `tags` that were left out are, those inside a file `len` bytes long: one whose values run
/// past its end is left out of all of the file too.
fn wanted(left_out: &[(u16, Range)], tags: &[u16], len: usize) -> Vec<Range> {
    left_out
        .iter()
        .filter(|(tag, [at, n])| tags.contains(tag) && at.checked_add(*n).is_some_and(|e| e <= len))
        .map(|(_, r)| *r)
        .collect()
}

/// The camera profile in a DNG or a DCP file `len` bytes long, from the `parts` of it held: the one all of the file
/// gives, since every field the profile reads (`PROFILE`) is either in the parts or asked for.
pub fn profile_from(parts: &[Part], len: usize) -> Reading<Option<Profile>> {
    match ifd0(parts, &[TIFF, DCP]) {
        Ifd0::Not => Reading::Read(None),
        Ifd0::Outside if parts.iter().any(|&(o, p)| o == 0 && p.len() >= len) => {
            Reading::Read(None)
        }
        Ifd0::Outside => Reading::Needs(vec![[0, len]]),
        Ifd0::Read(tags, left_out) => match wanted(&left_out, &PROFILE, len) {
            needs if needs.is_empty() => Reading::Read(profile(&tags)),
            needs => Reading::Needs(needs),
        },
    }
}

/// The camera profile in a DNG or a DCP file, from all of its bytes (a profile's tables can sit anywhere in it).
pub fn profile_in(d: &[u8]) -> Option<Profile> {
    match profile_from(&[(0, d)], d.len()) {
        Reading::Read(p) => p,
        Reading::Needs(_) => None,
    }
}

/// `stated_by_tonalite` for a DNG `len` bytes long, from the `parts` of it held, as the server reads it: IFD 0 from
/// the file's first `HEAD` bytes, then from all of the file only where the head holds no gain because a field of IFD 0
/// lay past it, and `None` where the head holds no IFD 0.
pub fn stated_gain(parts: &[Part], len: usize) -> Reading<Option<f64>> {
    let head: Vec<Part> = parts
        .iter()
        .filter(|p| p.0 == 0)
        .map(|&(_, p)| (0, &p[..p.len().min(HEAD)]))
        .collect();
    let Ifd0::Read(tags, left_out) = ifd0(&head, &[TIFF]) else {
        return Reading::Read(None);
    };
    let stated = stated_by_tonalite(&tags);
    if stated.is_some() || left_out.is_empty() {
        return Reading::Read(stated);
    }
    // All of the file, then, of which the rule reads two fields.
    match ifd0(parts, &[TIFF]) {
        Ifd0::Read(tags, left_out) => match wanted(&left_out, &STATED, len) {
            needs if needs.is_empty() => Reading::Read(stated_by_tonalite(&tags)),
            needs => Reading::Needs(needs),
        },
        // Not after the head was read: the parts hold it.
        Ifd0::Not | Ifd0::Outside => Reading::Read(None),
    }
}

/// What a mosaic DNG's own tags add to the colour model LibRaw reads from it, each as the server takes it: the
/// camera profile it carries (`tonality_raw::read_extras`) and the gain it states if Tonalité's phone made it
/// (`RawFile::info`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stated {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baseline_exposure: Option<f64>,
}

/// `Stated` for a mosaic DNG `len` bytes long, from the `parts` of it held (`profile_from`, `stated_gain`), or what
/// either needs beside them.
pub fn stated(parts: &[Part], len: usize) -> Reading<Stated> {
    match (profile_from(parts, len), stated_gain(parts, len)) {
        (Reading::Read(profile), Reading::Read(baseline_exposure)) => Reading::Read(Stated {
            profile,
            baseline_exposure,
        }),
        (p, g) => Reading::Needs([p.needs(), g.needs()].concat()),
    }
}
