// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality serve [FOLDER...]`: the whole program in one process. The api (HTTP, sidecars, the web app) and the
//! worker (decoding, rendering) are two routers; the worker's listens on a loopback port of its own choosing.
//!
//! `tonality` alone is `tonality serve ~/Pictures --open`: what a double-click on the downloaded binary should do.
use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use std::path::{Path, PathBuf};
use tonality_api::config::{Config, Root};

#[derive(Parser)]
#[command(
    version,
    about = "Tonalité — a RAW editor that keeps its edits in XMP sidecars"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the editor for the given folders.
    Serve(Serve),
    /// Print the modules this build has (docs/MODULES.md), one per line: what `GET /api/capabilities` reports,
    /// for when sign-in stands in front of it (`./install` checks an install with it).
    Modules,
    /// Film stocks (module `film`; docs/STOCKS.md).
    #[cfg(feature = "film")]
    #[command(subcommand)]
    Stock(Stock),
}

#[cfg(feature = "film")]
#[derive(Subcommand)]
enum Stock {
    /// Import stock files into the install's state, each checked as `POST /api/stocks` checks it. A folder
    /// imports every `.json` in it. A refused file is reported with the reason and the rest still go in; the
    /// exit status is 1 if any was refused. A running server hands the worker the new stocks when it restarts.
    Import {
        /// Stock files, or folders of them.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// The state directory, as `serve --state`.
        #[arg(long)]
        state: Option<PathBuf>,
        /// A configuration file, for its `state_dir`.
        #[arg(long)]
        config: Option<PathBuf>,
    },
}

#[derive(Args, Default)]
struct Serve {
    /// Folders to browse and edit in, added to any the configuration names. None and no configuration: the
    /// user's Pictures folder.
    folders: Vec<PathBuf>,
    /// A configuration file (see `deploy/tonality.toml.example`). Optional: the flags cover a plain run.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Address to listen on. Loopback unless told otherwise: there is no sign-in. Unset, the first free port
    /// from 127.0.0.1:8080.
    #[arg(long)]
    listen: Option<String>,
    /// The built web app. Unset: the one compiled in, if any, else /usr/share/tonality/web.
    #[arg(long)]
    web: Option<PathBuf>,
    /// Where recent photos, settings and presets are kept.
    #[arg(long)]
    state: Option<PathBuf>,
    /// Where decoded photos, proxies and finished exports are kept. Safe to delete.
    #[arg(long)]
    cache: Option<PathBuf>,
    /// Open the editor in the default browser once it is listening.
    #[arg(long)]
    open: bool,
}

/// A per-user directory by the platform's convention: `$var`, else `$HOME/fallback`, then `tonality` under it — or
/// `sidecar`, the name before Tonalité (2026-11-21), when only that one exists, so an older install keeps its state.
fn user_dir(var: &str, fallback: &str) -> PathBuf {
    let base = std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .unwrap_or_else(std::env::temp_dir);
    let (now, before) = (base.join("tonality"), base.join("sidecar"));
    if !now.exists() && before.exists() {
        before
    } else {
        now
    }
}

/// The user's Pictures folder, where one exists: `$XDG_PICTURES_DIR`, else `Pictures` in the home folder (Linux,
/// macOS and Windows all name it so).
fn pictures() -> Option<PathBuf> {
    std::env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|h| PathBuf::from(h).join("Pictures"))
        })
        .filter(|p| p.is_dir())
}

/// The web app the api serves: a folder when one is named, else the one compiled in, else the image's.
fn web_app(dir: Option<PathBuf>) -> axum::Router {
    if let Some(dir) = dir {
        return tonality_api::web_dir(&renamed_path(dir));
    }
    #[cfg(feature = "embed-web")]
    return embedded::router();
    #[cfg(not(feature = "embed-web"))]
    tonality_api::web_dir(std::path::Path::new("/usr/share/tonality/web"))
}

/// A configured path under the image's folders as named before Tonalité (`/usr/share/sidecar/…`, 2026-11-21):
/// when it is missing and the renamed one exists, the renamed one, so an older `tonality.toml` (or `sidecar.toml`)
/// still serves the web app. Anything else is left as configured.
fn renamed_path(dir: PathBuf) -> PathBuf {
    if dir.exists() {
        return dir;
    }
    let Some(rest) = dir.strip_prefix("/usr/share/sidecar").ok() else {
        return dir;
    };
    let now = Path::new("/usr/share/tonality").join(rest);
    if now.exists() {
        tracing::warn!(
            "{} doesn't exist; serving {} (the name before Tonalité)",
            dir.display(),
            now.display()
        );
        now
    } else {
        dir
    }
}

/// The web app compiled into the binary (`--features embed-web`).
#[cfg(feature = "embed-web")]
mod embedded {
    use axum::http::{StatusCode, Uri, header};
    use axum::response::{IntoResponse, Response};

    #[derive(rust_embed::Embed)]
    #[folder = "../../web/build"]
    struct Web;

    pub fn router() -> axum::Router {
        axum::Router::new().fallback(serve)
    }

    /// A file of the build by its path; any other path is the app's `index.html`, as a single-page app wants,
    /// except one under `_app/`: the build's own files, so one it lacks is a 404 (`tonality_api::web_dir`).
    /// SvelteKit's `_app/immutable/` files carry a hash in their names and may be kept for good.
    async fn serve(uri: Uri) -> Response {
        let path = uri.path().trim_start_matches('/');
        let (path, file) = match Web::get(path).filter(|_| !path.is_empty()) {
            Some(file) => (path, file),
            None if path.starts_with("_app/") => return StatusCode::NOT_FOUND.into_response(),
            None => match Web::get("index.html") {
                Some(file) => ("index.html", file),
                None => return StatusCode::NOT_FOUND.into_response(),
            },
        };
        let cache = if path.starts_with("_app/immutable/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        (
            [
                (header::CONTENT_TYPE, file.metadata.mimetype().to_string()),
                (header::CACHE_CONTROL, cache.to_string()),
            ],
            file.data,
        )
            .into_response()
    }
}

/// Bind `listen`, or with none the first free port from 8080 on loopback: a second copy, or anything else on
/// 8080, should not stop a double-clicked binary from starting.
async fn bind(listen: Option<&str>) -> Result<tokio::net::TcpListener> {
    if let Some(listen) = listen {
        return tokio::net::TcpListener::bind(listen)
            .await
            .with_context(|| format!("listening on {listen}"));
    }
    for port in 8080..8100 {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            return Ok(l);
        }
    }
    anyhow::bail!("no free port from 127.0.0.1:8080 to 8099: name one with --listen")
}

/// Open `url` in the default browser, by each platform's own command.
fn open_browser(url: &str) {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    if let Err(e) = command.spawn() {
        tracing::warn!("could not open a browser ({e}); open {url} yourself");
    }
}

async fn serve(listener: tokio::net::TcpListener, router: axum::Router) -> Result<()> {
    // The connection's address, for the devices module's count of failed attempts (crates/api/src/devices.rs).
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_target(false).init();
    let command = Cli::parse().command;
    if let Some(Command::Modules) = command {
        for m in tonality_api::MODULES {
            println!("{m}");
        }
        return Ok(());
    }
    #[cfg(feature = "film")]
    if let Some(Command::Stock(Stock::Import {
        files,
        state,
        config,
    })) = command
    {
        let state = match (state, config) {
            (Some(state), _) => state,
            (None, Some(config)) => Config::load(&config)?.server.state_dir,
            (None, None) => user_dir("XDG_STATE_HOME", ".local/state"),
        };
        let all = tonality_api::stocks::import_files(&state, &files, &mut std::io::stdout())?;
        std::process::exit(if all { 0 } else { 1 });
    }
    let Serve {
        mut folders,
        config,
        listen,
        web,
        state,
        cache,
        open,
    } = match command {
        Some(Command::Serve(serve)) => serve,
        Some(Command::Modules) => unreachable!("handled above"),
        #[cfg(feature = "film")]
        Some(Command::Stock(_)) => unreachable!("handled above"),
        None => Serve {
            open: true,
            ..Default::default()
        },
    };

    let mut config = match &config {
        Some(path) => Config::load(path)?,
        None => Config {
            server: tonality_api::config::Server {
                state_dir: user_dir("XDG_STATE_HOME", ".local/state"),
                ..Default::default()
            },
            ..Default::default()
        },
    };
    if let Some(listen) = &listen {
        config.server.listen = listen.clone();
    }
    if let Some(web) = web {
        config.server.web_root = Some(web);
    }
    if let Some(state) = state {
        config.server.state_dir = state;
    }
    // A plain run edits the pictures folder; a configuration of footage alone is served as it is.
    if folders.is_empty() && !config.has_folders() {
        folders.extend(pictures());
    }
    for folder in folders {
        let mount = folder
            .canonicalize()
            .with_context(|| format!("opening {}", folder.display()))?;
        let name = mount.file_name().map_or_else(
            || mount.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        config.roots.push(Root::new(name, mount));
    }
    anyhow::ensure!(
        config.has_folders(),
        "no folders to edit in: name one (`tonality serve ~/Pictures`), or list `[[roots]]` (or, with the video \
         module, `[video] folders`) in the configuration"
    );

    let cache = cache.unwrap_or_else(|| user_dir("XDG_CACHE_HOME", ".cache"));
    config.server.cache_dir = cache.clone();
    let worker = tonality_worker::Worker::new(cache)?;
    let worker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    config.server.worker_url = format!("http://{}", worker_listener.local_addr()?);

    // A configuration's own `listen` counts as named; the free-port search is for a plain run.
    let named =
        listen.is_some() || config.server.listen != tonality_api::config::Server::default().listen;
    let listener = bind(named.then_some(config.server.listen.as_str())).await?;
    let url = format!("http://{}", listener.local_addr()?);
    tracing::info!("Tonalité is at {url}");
    let web = web_app(config.server.web_root.clone());
    let app = tonality_api::App::new(config)?;
    if open {
        open_browser(&url);
    }
    tokio::try_join!(
        serve(worker_listener, tonality_worker::router(worker)),
        serve(listener, tonality_api::router(app, web))
    )?;
    Ok(())
}

#[cfg(test)]
mod renamed_path_tests {
    use super::renamed_path;
    use std::path::PathBuf;

    #[test]
    fn a_path_that_exists_or_isnt_the_old_one_is_kept() {
        let here = std::env::temp_dir();
        assert_eq!(renamed_path(here.clone()), here);
        let elsewhere = PathBuf::from("/nowhere/at/all/web");
        assert_eq!(renamed_path(elsewhere.clone()), elsewhere);
        // The old folder, missing, with no renamed one beside it on this machine: kept as configured.
        if !std::path::Path::new("/usr/share/tonality/web").exists() {
            let old = PathBuf::from("/usr/share/sidecar/web");
            assert_eq!(renamed_path(old.clone()), old);
        }
    }
}
