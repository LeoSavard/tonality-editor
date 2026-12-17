// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The gain map maths against the specifications' numbers, and HDR photos made here read back.

use super::*;
use crate::decoded::{self, SourceSpace};

/// The export's display: HLG's 1000 cd/m² peak over its 203 cd/m² reference white.
const HLG: f64 = 1000.0 / 203.0;

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

/// An Apple maker note holding tags 33 and 48 as signed rationals, in a TIFF with an EXIF IFD pointing at it.
pub(super) fn exif_with_maker_note(maker33: (i32, i32), maker48: (i32, i32)) -> Vec<u8> {
    let mut note = b"Apple iOS\0\0\x01MM".to_vec();
    note.extend_from_slice(&2u16.to_be_bytes());
    let values_at = 14 + 2 + 2 * 12 + 4;
    for (i, tag) in [33u16, 48].into_iter().enumerate() {
        note.extend_from_slice(&tag.to_be_bytes());
        note.extend_from_slice(&10u16.to_be_bytes());
        note.extend_from_slice(&1u32.to_be_bytes());
        note.extend_from_slice(&((values_at + i * 8) as u32).to_be_bytes());
    }
    note.extend_from_slice(&0u32.to_be_bytes());
    for (n, d) in [maker33, maker48] {
        note.extend_from_slice(&n.to_be_bytes());
        note.extend_from_slice(&d.to_be_bytes());
    }
    // TIFF: header, IFD0 with one entry (the EXIF IFD at 26), the EXIF IFD with one (the maker note at 44).
    let mut t = b"MM\0\x2a".to_vec();
    t.extend_from_slice(&8u32.to_be_bytes());
    t.extend_from_slice(&1u16.to_be_bytes());
    t.extend_from_slice(&0x8769u16.to_be_bytes());
    t.extend_from_slice(&4u16.to_be_bytes());
    t.extend_from_slice(&1u32.to_be_bytes());
    t.extend_from_slice(&26u32.to_be_bytes());
    t.extend_from_slice(&0u32.to_be_bytes());
    assert_eq!(t.len(), 26);
    t.extend_from_slice(&1u16.to_be_bytes());
    t.extend_from_slice(&0x927cu16.to_be_bytes());
    t.extend_from_slice(&7u16.to_be_bytes());
    t.extend_from_slice(&(note.len() as u32).to_be_bytes());
    t.extend_from_slice(&44u32.to_be_bytes());
    t.extend_from_slice(&0u32.to_be_bytes());
    assert_eq!(t.len(), 44);
    t.extend_from_slice(&note);
    t
}

/// Adobe's weight: none of the map on a display without headroom, all of it from `HDRCapacityMax` up, in between by
/// log2 of the display's headroom; the other way round where the stored picture is the HDR one.
#[test]
fn the_weight_follows_the_displays_headroom_in_stops() {
    let mut a = Adobe::new(2.0, 2.0);
    assert_eq!(a.weight(1.0), 0.0);
    assert!(close(a.weight(2.0), 0.5, 1e-6));
    assert_eq!(a.weight(4.0), 1.0);
    assert_eq!(a.weight(16.0), 1.0);
    // HLG's 4.93 holds 2.30 stops: a map reaching 4.7 stops (the format's own example) is applied by 0.49.
    a.capacity_max = 4.709_1;
    assert!(
        close(a.weight(HLG), 2.300_37 / 4.709_1, 1e-4),
        "{}",
        a.weight(HLG)
    );
    a.capacity_min = 1.0;
    a.capacity_max = 3.0;
    assert!(close(a.weight(4.0), 0.5, 1e-6));
    a.base_is_hdr = true;
    assert!(close(a.weight(2.0), 1.0, 1e-6));
    assert!(close(a.weight(8.0), 0.0, 1e-6));
}

/// The boost and the rendition by the specification's formulas: `log_boost = min · (1 − r) + max · r`, `r` the
/// stored value to the power 1 / gamma, then `HDR = (SDR + offset_sdr) · exp2(log_boost · weight) − offset_hdr`.
#[test]
fn the_boost_is_the_specifications() {
    // The Ultra HDR format's example metadata: min −0.5761, max 4.7091 (log2), gamma 1.
    let mut a = Adobe::new(4.709_1, 4.709_1);
    a.min = [-0.576_099_93; 3];
    assert!(
        close(a.boost(0.0, 0, 1.0), 0.670_77, 1e-4),
        "{}",
        a.boost(0.0, 0, 1.0)
    );
    assert!(
        close(a.boost(1.0, 0, 1.0), 26.157, 1e-2),
        "{}",
        a.boost(1.0, 0, 1.0)
    );
    // Half the weight: the square root of the boost.
    assert!(close(a.boost(1.0, 0, 0.5), 26.157f32.sqrt(), 1e-3));
    // Gamma 2: a stored 0.25 is half way in log2, 2^2.0665 = 4.189.
    a.gamma = [2.0; 3];
    assert!(
        close(a.boost(0.25, 0, 1.0), 4.1889, 1e-3),
        "{}",
        a.boost(0.25, 0, 1.0)
    );

    // A whole rendition: SDR 0.5, a stored 1 for a 2-stop map at full weight: (0.5 + 1/64) · 4 − 1/64.
    let gain = GainMap {
        metadata: Metadata::Adobe(Adobe::new(2.0, 2.0)),
        image: Image {
            width: 1,
            height: 1,
            channels: 1,
            samples: vec![1.0],
        },
    };
    let mut px = vec![0.5, 0.25, 0.0, 0.0];
    gain.apply(&mut px, 1, 1, HLG);
    assert!(close(px[0], 2.046_875, 1e-6), "{px:?}");
    assert!(close(px[1], (0.25 + 1.0 / 64.0) * 4.0 - 1.0 / 64.0, 1e-6));
    // Black stays black: (0 + 1/64) · 4 − 1/64 is 3/64; the offsets are the specification's, nothing clamps it but at 0.
    assert!(close(px[2], 3.0 / 64.0, 1e-6));
}

/// Encoding by the specification's own formulas and decoding gets the HDR pixel back: the two are inverses.
#[test]
fn decoding_undoes_the_specifications_encoding() {
    let mut a = Adobe::new(3.0, 3.0);
    a.min = [-1.0; 3];
    a.gamma = [1.5; 3];
    let (o_sdr, o_hdr) = (a.offset_sdr[0], a.offset_hdr[0]);
    for (sdr, hdr) in [(0.2f32, 0.9f32), (0.8, 5.0), (0.05, 0.03), (1.0, 1.0)] {
        let gain = (hdr + o_hdr) / (sdr + o_sdr);
        let log_recovery = ((gain.log2() - a.min[0]) / (a.max[0] - a.min[0])).clamp(0.0, 1.0);
        let recovery = log_recovery.powf(a.gamma[0]);
        let back = (sdr + o_sdr) * a.boost(recovery, 0, 1.0) - o_hdr;
        assert!(close(back, hdr, 1e-4), "{sdr} → {hdr}: {back}");
    }
}

/// Apple's headroom by its four lines (tags 33 and 48), and its rendition `SDR · (1 + (H − 1) · g)`, `g` the map
/// linearised by BT.709's curve.
#[test]
fn apples_headroom_and_rendition_are_apples() {
    // 33 ≥ 1, 48 > 0.01: 2.303 − 0.303 · 0.9074 = 2.028 stops (a real iPhone's, whose XMP says 4.078541).
    assert!(close(apple_headroom(1.01, 0.907_424_15), 4.0785, 1e-3));
    // 33 < 1, 48 ≤ 0.01: 1.8 − 20 · 0.005 = 1.7 stops.
    assert!(close(apple_headroom(0.5, 0.005), 1.7f32.exp2(), 1e-4));
    // 33 < 1, 48 > 0.01: 1.601 − 0.101 · 0.5.
    assert!(close(apple_headroom(0.5, 0.5), 1.5505f32.exp2(), 1e-4));
    // 33 ≥ 1, 48 ≤ 0.01: 3 − 70 · 0.005 = 2.65 stops.
    assert!(close(apple_headroom(1.2, 0.005), 2.65f32.exp2(), 1e-4));
    // Fewer than no stops is no headroom.
    assert_eq!(apple_headroom(1.0, 100.0), 1.0);

    assert!(close(rec709_to_linear(1.0), 1.0, 1e-6));
    assert!(
        close(rec709_to_linear(0.5), 0.259_59, 1e-4),
        "{}",
        rec709_to_linear(0.5)
    );
    assert!(close(rec709_to_linear(0.045), 0.01, 1e-6));

    let map = |headroom: f32, v: f32| GainMap {
        metadata: Metadata::Apple { headroom },
        image: Image {
            width: 1,
            height: 1,
            channels: 1,
            samples: vec![v],
        },
    };
    // A photo of 4× on HLG's 4.93: all of it. SDR 0.5 under a full map: 2; under half (BT.709 0.5): 0.5 · 1.779.
    let mut px = vec![0.5, 0.5, 0.5, 0.0];
    map(4.0, 1.0).apply(&mut px, 1, 1, HLG);
    assert!(close(px[0], 2.0, 1e-5), "{px:?}");
    let mut px = vec![0.5, 0.5, 0.5, 0.0];
    map(4.0, 0.5).apply(&mut px, 1, 1, HLG);
    assert!(close(px[0], 0.5 * (1.0 + 3.0 * 0.259_59), 1e-4), "{px:?}");
    // A photo of 8× (3 stops) on HLG's 2.30: its brightest lands on the display's peak, 4.93 × SDR white.
    assert!(close(apple_weight(8.0, HLG), 2.300_37 / 3.0, 1e-4));
    let mut px = vec![1.0, 1.0, 1.0, 0.0];
    map(8.0, 1.0).apply(&mut px, 1, 1, HLG);
    assert!(close(px[0], HLG as f32, 1e-3), "{px:?}");
}

/// The map is stretched over the picture bilinearly, pixel centres on pixel centres, each channel by its own value
/// where the map has three; a weight of nought changes nothing, to the bit.
#[test]
fn the_map_is_stretched_over_the_picture_and_a_nought_weight_changes_nothing() {
    let gain = GainMap {
        metadata: Metadata::Adobe(Adobe {
            offset_sdr: [0.0; 3],
            offset_hdr: [0.0; 3],
            ..Adobe::new(1.0, 1.0)
        }),
        image: Image {
            width: 2,
            height: 1,
            channels: 1,
            samples: vec![0.0, 1.0],
        },
    };
    let mut row: Vec<f32> = [1.0f32, 1.0, 1.0, 0.0].repeat(4);
    gain.apply(&mut row, 4, 1, HLG);
    // Stored values 0, 0.25, 0.75, 1 under the four pixels: boosts 2^0, 2^0.25, 2^0.75, 2^1.
    for (x, e) in [0.0f32, 0.25, 0.75, 1.0].into_iter().enumerate() {
        assert!(close(row[x * 4], e.exp2(), 1e-5), "x {x}: {row:?}");
    }

    let rgb = GainMap {
        image: Image {
            width: 1,
            height: 1,
            channels: 3,
            samples: vec![0.0, 0.5, 1.0],
        },
        ..gain.clone()
    };
    let mut px = vec![1.0, 1.0, 1.0, 0.0];
    rgb.apply(&mut px, 1, 1, HLG);
    assert!(
        close(px[0], 1.0, 1e-6) && close(px[1], 0.5f32.exp2(), 1e-5) && close(px[2], 2.0, 1e-6)
    );

    let before: Vec<f32> = (0..16).map(|i| i as f32 / 7.0).collect();
    let mut after = before.clone();
    gain.apply(&mut after, 4, 1, 1.0);
    assert_eq!(after, before);
}

/// Metadata the specification forbids means the map is ignored: the picture is its SDR one.
#[test]
fn invalid_metadata_is_refused() {
    let mut a = Adobe::new(2.0, 2.0);
    assert!(a.check().is_ok());
    a.capacity_min = 2.0;
    assert!(a.check().is_err());
    let mut a = Adobe::new(2.0, 2.0);
    a.gamma = [0.0; 3];
    assert!(a.check().is_err());
    let mut a = Adobe::new(2.0, 2.0);
    a.min = [3.0; 3];
    assert!(a.check().is_err());
}

/// `hdrgm:` read as attributes (the Ultra HDR format's own example, verbatim) and as elements, one value or three.
#[test]
fn hdrgm_metadata_is_read_from_either_form_of_xmp() {
    let example = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 5.5.0">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about=""
     xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/"
     hdrgm:Version="1.0"
     hdrgm:GainMapMin="-0.57609993"
     hdrgm:GainMapMax="4.7090998"
     hdrgm:Gamma="1"
     hdrgm:OffsetSDR="0.015625"
     hdrgm:OffsetHDR="0.015625"
     hdrgm:HDRCapacityMin="0"
     hdrgm:HDRCapacityMax="4.7090998"
     hdrgm:BaseRenditionIsHDR="False"/>
  </rdf:RDF>
</x:xmpmeta>"#;
    let a = adobe_from_xmp(example).unwrap().unwrap();
    assert_eq!(a.min, [-0.576_099_93; 3]);
    assert_eq!(a.max, [4.709_1; 3]);
    assert_eq!(a.capacity_max, 4.709_1);
    assert!(!a.base_is_hdr);

    let elements = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about="" xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/">
      <hdrgm:Version>1.0</hdrgm:Version>
      <hdrgm:GainMapMax><rdf:Seq><rdf:li>1.5</rdf:li><rdf:li>2</rdf:li><rdf:li>2.5</rdf:li></rdf:Seq></hdrgm:GainMapMax>
      <hdrgm:HDRCapacityMax>2.5</hdrgm:HDRCapacityMax>
      <hdrgm:BaseRenditionIsHDR>True</hdrgm:BaseRenditionIsHDR>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta><?xpacket end="w"?>"#;
    let a = adobe_from_xmp(elements).unwrap().unwrap();
    assert_eq!(a.max, [1.5, 2.0, 2.5]);
    assert_eq!(a.min, [0.0; 3]);
    assert_eq!(a.offset_sdr, [1.0 / 64.0; 3]);
    assert!(a.base_is_hdr);

    // A packet without a gain map's metadata is none; one with GainMapMax but no capacity is an error.
    assert!(
        adobe_from_xmp("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"/>")
            .unwrap()
            .is_none()
    );
    assert!(adobe_from_xmp(&example.replace("hdrgm:HDRCapacityMax=\"4.7090998\"", "")).is_err());
}

/// A JPEG, 8-bit RGB (or grey), at the best quality, no chroma subsampling.
fn jpeg(width: u16, height: u16, pixels: &[u8], grey: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = jpeg_encoder::Encoder::new(&mut out, 100);
    enc.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_4_4);
    let kind = if grey {
        jpeg_encoder::ColorType::Luma
    } else {
        jpeg_encoder::ColorType::Rgb
    };
    enc.encode(pixels, width, height, kind).unwrap();
    out
}

/// A picture, 32 × 16: mid grey on its left, white on its right; and its gain map, 8 × 4: 0 on its left, 1 on its
/// right.
fn halves() -> (Vec<u8>, Vec<u8>) {
    let (w, h) = (32usize, 16usize);
    let mut base = Vec::with_capacity(w * h * 3);
    for _ in 0..h {
        for x in 0..w {
            base.extend_from_slice(if x < w / 2 { &[128; 3] } else { &[255; 3] });
        }
    }
    let mut map = Vec::with_capacity(8 * 4);
    for _ in 0..4 {
        for x in 0..8 {
            map.push(if x < 4 { 0 } else { 255 });
        }
    }
    (jpeg(32, 16, &base, false), jpeg(8, 4, &map, true))
}

/// An Ultra HDR JPEG made here (the picture's JPEG, the gain map's, the Multi-Picture Format index and the XMP
/// directory), decoded for HLG: white under a full 2-stop map is 4.05 × SDR white, `(1 + 1/64) · 4 − 1/64`, and mid
/// grey under a nought stays as it is. The same picture without its gain map decodes to the bit as before; and the
/// gain map is still found by the XMP directory alone where the MPF index is gone.
#[test]
fn an_ultra_hdr_jpeg_decodes_to_its_hdr_rendition() {
    let (base, map) = halves();
    let mut metadata = Adobe::new(2.0, 2.0);
    metadata.min = [0.0; 3];
    let file = ultra_hdr(&base, &map, &metadata);
    let tmp = tempfile::tempdir().unwrap();
    let hdr_path = tmp.path().join("hdr.jpg");
    let sdr_path = tmp.path().join("sdr.jpg");
    std::fs::write(&hdr_path, &file).unwrap();
    std::fs::write(&sdr_path, &base).unwrap();

    let read = read(&hdr_path).unwrap().unwrap();
    assert_eq!(
        (read.image.width, read.image.height, read.image.channels),
        (8, 4, 1)
    );
    assert_eq!(read.metadata, Metadata::Adobe(metadata.clone()));

    let sdr = decoded::decode(&hdr_path, 0, SourceSpace::Srgb).unwrap();
    let hdr = decoded::decode_hdr(&hdr_path, 0, SourceSpace::Srgb, HLG).unwrap();
    let at = |d: &decoded::Decoded, x: usize, y: usize| d.rgba[(y * d.width as usize + x) * 4];
    let white = at(&sdr, 28, 8);
    assert!(close(white, 1.0, 1e-6), "the picture's white: {white}");
    let expected = (1.0 + 1.0 / 64.0) * 4.0 - 1.0 / 64.0;
    assert!(
        close(at(&hdr, 28, 8), expected, 1e-3),
        "white under the map: {}",
        at(&hdr, 28, 8)
    );
    let grey = at(&sdr, 4, 8);
    assert!(close(grey, 0.2158, 2e-3), "mid grey: {grey}");
    assert!(
        close(at(&hdr, 4, 8), grey, 1e-6),
        "mid grey under a nought: {}",
        at(&hdr, 4, 8)
    );

    // Without a gain map: exactly `decode`'s.
    let plain = decoded::decode(&sdr_path, 0, SourceSpace::Srgb).unwrap();
    let plain_hdr = decoded::decode_hdr(&sdr_path, 0, SourceSpace::Srgb, HLG).unwrap();
    assert_eq!(plain.rgba, plain_hdr.rgba);
    assert_eq!(plain.rgba, sdr.rgba, "the HDR file's picture is the base's");

    // The MPF segment cut out: found by the XMP directory, the picture's end and the items' lengths.
    let start = file
        .windows(6)
        .position(|w| w[0] == 0xff && w[1] == 0xe2 && &w[4..6] == b"MP")
        .unwrap();
    let len = u16::from_be_bytes([file[start + 2], file[start + 3]]) as usize;
    let mut without = file[..start].to_vec();
    without.extend_from_slice(&file[start + 2 + len..]);
    assert!(jpeg::read(&without).unwrap().is_some());
}

/// An iPhone's JPEG with its gain map: the second picture's XMP names Apple's auxiliary type, the headroom is in the
/// first's maker note.
#[test]
fn an_iphone_jpegs_gain_map_is_read_with_its_maker_notes_headroom() {
    let (base, map) = halves();
    let xmp = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
         <rdf:Description rdf:about=\"\" xmlns:apdi=\"http://ns.apple.com/pixeldatainfo/1.0/\" \
         apdi:AuxiliaryImageType=\"{APPLE_AUX}\"/></rdf:RDF></x:xmpmeta>"
    );
    let second = jpeg::with_segments(&map, &[jpeg::app(0xe1, jpeg::XMP, xmp.as_bytes())]);
    let exif = exif_with_maker_note((1_058_986, 1_048_501), (18_065, 19_908));
    let file = jpeg::two_pictures(&base, vec![jpeg::app(0xe1, jpeg::EXIF, &exif)], &second);
    let read = jpeg::read(&file).unwrap().unwrap();
    let Metadata::Apple { headroom } = read.metadata else {
        panic!("{:?}", read.metadata);
    };
    assert!(close(headroom, 4.0785, 1e-3), "{headroom}");
    assert_eq!((read.image.width, read.image.height), (8, 4));
}

/// Turns and mirrors as HEIF's `irot` (anticlockwise) and `imir` say.
#[test]
fn a_gain_map_is_turned_and_mirrored_as_heif_says() {
    // 2 × 1: a, b.
    let image = Image {
        width: 2,
        height: 1,
        channels: 1,
        samples: vec![1.0, 2.0],
    };
    // A quarter turn anticlockwise: b above a.
    let turned = image.clone().rotated(1);
    assert_eq!((turned.width, turned.height), (1, 2));
    assert_eq!(turned.samples, vec![2.0, 1.0]);
    assert_eq!(image.clone().rotated(3).samples, vec![1.0, 2.0]);
    assert_eq!(image.clone().rotated(2).samples, vec![2.0, 1.0]);
    assert_eq!(image.clone().mirrored(0).samples, vec![2.0, 1.0]);
    assert_eq!(turned.mirrored(1).samples, vec![1.0, 2.0]);
}
