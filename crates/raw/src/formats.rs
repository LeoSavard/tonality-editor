// SPDX-License-Identifier: Apache-2.0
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

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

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
