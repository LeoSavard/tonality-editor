// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The files Tonalité opens, by extension. `web/src/lib/formats.ts` keeps a copy for file pickers, checked here.

use std::path::Path;

pub const RAW_EXTENSIONS: &[&str] = &[
    "nef", "nrw", "arw", "srf", "sr2", "raf", "cr2", "cr3", "crw", "dng", "orf", "rw2", "pef",
    "srw", "x3f", "3fr", "iiq", "erf", "mef", "mos", "rwl",
];

pub fn is_raw(path: &Path) -> bool {
    has_extension(path, RAW_EXTENSIONS)
}

/// Already-developed formats Tonalité can also open, decoded by `crate::decoded` rather than LibRaw. HEIC is
/// listed although the published image ships no HEIF decoder: whether a given build can decode one is the
/// decoder's business, and it explains itself better than a refusal by extension.
pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "tif", "tiff", "heic", "heif"];

pub fn is_image(path: &Path) -> bool {
    has_extension(path, IMAGE_EXTENSIONS)
}

/// Anything Tonalité will try to open, RAW or not.
pub fn is_editable(path: &Path) -> bool {
    is_raw(path) || is_image(path)
}

/// What a file's first bytes say it is, as far as choosing a decoder goes. The extension says what a file was
/// called, which a phone's share sheet or a rename can get wrong: an iPhone saved a Nikon D5's NEF as
/// `IMG_3888.jpeg`. The cache is keyed by the bytes (their SHA-1), so the same bytes must always be read the same
/// way whatever their name, or the first name read decides for every later one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    Jpeg,
    Png,
    /// HEIC, HEIF or AVIF: an ISO base media file whose brand is not Canon's CR3 (`crx `).
    Heif,
    /// The TIFF header, which most RAW formats share (NEF, CR2, ARW, DNG, PEF…): only the extension tells a plain
    /// TIFF from them.
    Tiff,
    /// Anything else: another RAW container (RAF, ORF, RW2, CR3, X3F…), or a file that isn't a photo.
    Other,
}

/// Read the first bytes of `path`; `None` when it can't be read, so the caller can fall back on the extension and
/// let the decoder report the error.
pub fn sniff(path: &Path) -> Option<Content> {
    use std::io::Read;
    let mut head = [0u8; 16];
    let mut file = std::fs::File::open(path).ok()?;
    let mut n = 0;
    while n < head.len() {
        match file.read(&mut head[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(_) => return None,
        }
    }
    Some(sniff_bytes(&head[..n]))
}

pub fn sniff_bytes(head: &[u8]) -> Content {
    match head {
        [0xFF, 0xD8, 0xFF, ..] => Content::Jpeg,
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Content::Png,
        [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] if brand.len() >= 4 => {
            if &brand[..4] == b"crx " {
                Content::Other
            } else {
                Content::Heif
            }
        }
        [b'I', b'I', 0x2A, 0x00, ..] | [b'M', b'M', 0x00, 0x2A, ..] => Content::Tiff,
        _ => Content::Other,
    }
}

/// Whether `path` is an already-developed image, decoded by `crate::decoded` rather than LibRaw: by its content
/// where that is unambiguous, so a RAW called `.jpeg` goes to LibRaw and a JPEG called `.NEF` doesn't. A TIFF
/// header is a plain TIFF only under a TIFF's name; under any other it is taken for the RAW most such files are.
pub fn is_developed(path: &Path) -> bool {
    match sniff(path) {
        Some(Content::Jpeg | Content::Png | Content::Heif) => true,
        Some(Content::Tiff) => has_extension(path, &["tif", "tiff"]),
        Some(Content::Other) => false,
        None => is_image(path),
    }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_is_told_by_its_first_bytes() {
        assert_eq!(sniff_bytes(&[0xFF, 0xD8, 0xFF, 0xE1, 0, 0]), Content::Jpeg);
        assert_eq!(
            sniff_bytes(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR"),
            Content::Png
        );
        assert_eq!(sniff_bytes(b"\0\0\0\x18ftypheic\0\0\0\0"), Content::Heif);
        assert_eq!(
            sniff_bytes(b"\0\0\0\x18ftypcrx \0\0\0\x01"),
            Content::Other,
            "CR3 is Canon's, for LibRaw"
        );
        assert_eq!(sniff_bytes(b"II*\0\x08\0\0\0"), Content::Tiff);
        assert_eq!(sniff_bytes(b"MM\0*\0\0\0\x08"), Content::Tiff);
        assert_eq!(sniff_bytes(b"FUJIFILMCCD-RAW "), Content::Other);
        assert_eq!(sniff_bytes(b"IIU\0\x08\0\0\0"), Content::Other, "RW2");
        assert_eq!(sniff_bytes(b""), Content::Other);
    }

    /// The bytes decide, not the name: the cache is keyed by the bytes, so a name must not change how they are
    /// read. The case that found it: a Nikon D5 NEF an iPhone had saved as `IMG_3888.jpeg`.
    #[test]
    fn a_raw_called_jpeg_is_a_raw_and_a_jpeg_called_nef_is_a_jpeg() {
        let dir = std::env::temp_dir().join(format!("tonality-sniff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tiff_header = b"II*\0\x08\0\0\0\0\0\0\0\0\0\0\0";
        let jpeg_header = [
            0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1,
        ];
        let write = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        assert!(
            !is_developed(&write("IMG_3888.jpeg", tiff_header)),
            "a TIFF-shaped RAW under a JPEG's name"
        );
        assert!(
            is_developed(&write("scan.tif", tiff_header)),
            "a TIFF under a TIFF's name"
        );
        assert!(!is_developed(&write("_D5N5776.NEF", tiff_header)));
        assert!(
            is_developed(&write("misnamed.NEF", &jpeg_header)),
            "a JPEG under a RAW's name"
        );
        assert!(is_developed(&write("photo.jpg", &jpeg_header)));
        assert!(
            is_developed(&dir.join("missing.jpg")),
            "unreadable: the extension, and the decoder says why"
        );
        assert!(!is_developed(&dir.join("missing.nef")));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The web app's copy of the extension lists is hand-kept; it had drifted before this test.
    #[test]
    fn the_web_app_offers_every_extension() {
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let formats = std::fs::read_to_string(web.join("src/lib/formats.ts")).unwrap();
        let listed = |name: &str| -> Vec<String> {
            let start = formats.find(&format!("export const {name} = [")).unwrap();
            let list = &formats[start..];
            let list = &list[list.find('[').unwrap() + 1..list.find(']').unwrap()];
            list.split(',')
                .map(|s| s.trim().trim_matches('\'').to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        assert_eq!(listed("RAW_EXTENSIONS"), RAW_EXTENSIONS, "formats.ts");
        assert_eq!(listed("IMAGE_EXTENSIONS"), IMAGE_EXTENSIONS, "formats.ts");
    }
}
