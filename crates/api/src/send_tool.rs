// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The Send footage command-line tool, handed out by this server (modules `devices` and `video`; docs/SEND.md):
//! `tonality-send`, a POSIX shell script that sends a folder through the device's Send footage routes
//! (`/api/device/push`, `crate::push`), and the script that installs it and pairs the computer. Both are served under
//! the device prefix, which the proxy in front already lets through without its login (INSTALL.md, "The phone app"),
//! without a token: a computer has none before it pairs, and neither file holds anything but this server's address,
//! written into each as it is served. Everything else under the prefix still needs a paired device's token
//! (`devices::layer`).

use std::sync::Arc;

use axum::{
    extract::State,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};

use crate::App;

/// `GET` — the tool itself, `tonality-send`.
pub const SCRIPT_PATH: &str = "/api/device/send/tonality-send";
/// `GET` — the installer: `curl -fsSL <server>/api/device/send/install | sh -s -- <code>`.
pub const INSTALL_PATH: &str = "/api/device/send/install";

const SCRIPT: &str = include_str!("../../../tools/send/tonality-send");
const INSTALL: &str = include_str!("../../../tools/send/install");

/// The line each script holds once, where the server's address is written in.
const BAKED: &str = "baked_server=''";

/// Whether `path` is one of the tool's files: served under the device prefix without a token.
pub(crate) fn open(path: &str) -> bool {
    path == SCRIPT_PATH || path == INSTALL_PATH
}

/// The line that installs the tool and pairs the computer with `code`, for the Send footage page.
pub(crate) fn install_line(server: &str, code: &str) -> String {
    format!("curl -fsSL {server}{INSTALL_PATH} | sh -s -- {code}")
}

/// `url` where it is an address a shell can hold in single quotes as it is: `http(s)://` and the characters of a
/// URL's scheme, host, port and path, nothing a shell reads (a request's `Host` is the asker's to write).
fn plain(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    (!rest.is_empty()
        && url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~:/[]%@".contains(&b)))
    .then_some(url)
}

/// `script` with this server's address written in: the one the request came to, or `[devices] public_url`; left
/// empty where it isn't a plain address, and the tool then asks for one.
fn baked(script: &str, app: &App, headers: &HeaderMap) -> String {
    let server = crate::devices::server_url(app, headers);
    match plain(&server) {
        Some(url) => script.replacen(BAKED, &format!("baked_server='{url}'"), 1),
        None => script.to_string(),
    }
}

fn served(body: String, name: &str) -> Response {
    let mut resp = body.into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/x-shellscript; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{name}\"")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    resp
}

/// `GET /api/device/send/tonality-send` — the tool, this server's address in it.
pub async fn script(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    served(baked(SCRIPT, &app, &headers), "tonality-send")
}

/// `GET /api/device/send/install` — the installer, this server's address in it.
pub async fn install(State(app): State<Arc<App>>, headers: HeaderMap) -> Response {
    served(baked(INSTALL, &app, &headers), "install-tonality-send")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_script_has_one_place_for_the_address() {
        for (name, s) in [("tonality-send", SCRIPT), ("install", INSTALL)] {
            assert_eq!(s.matches(BAKED).count(), 1, "{name}");
            assert!(s.starts_with("#!/bin/sh\n"), "{name}");
            assert!(s.contains("Part of Tonalité, by LeoSavard"), "{name}");
        }
    }

    #[test]
    fn only_a_plain_address_is_written_in() {
        assert_eq!(
            plain("https://photos.example.com"),
            Some("https://photos.example.com")
        );
        assert_eq!(
            plain("http://127.0.0.1:8080/base"),
            Some("http://127.0.0.1:8080/base")
        );
        assert_eq!(
            plain("https://[fd7a::1]:443"),
            Some("https://[fd7a::1]:443")
        );
        for bad in [
            "",
            "https://",
            "ftp://x",
            "https://x'; rm -rf ~; '",
            "https://x$(id)",
            "https://x`id`",
            "https://a b",
            "https://x\\",
        ] {
            assert_eq!(plain(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_address_is_the_one_asked_at() {
        let tmp = tempfile::tempdir().unwrap();
        let mut config = crate::config::Config::default();
        config.server.state_dir = tmp.path().to_path_buf();
        let app = App::new(config).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        headers.insert(header::HOST, HeaderValue::from_static("photos.example.com"));
        let s = baked(SCRIPT, &app, &headers);
        assert!(s.contains("\nbaked_server='https://photos.example.com'\n"));
        assert!(!s.contains(BAKED));
        // A host a shell would read is left out: the tool asks for the server instead.
        headers.insert(header::HOST, HeaderValue::from_static("x'$(id)"));
        let s = baked(INSTALL, &app, &headers);
        assert!(s.contains(BAKED));
    }
}
