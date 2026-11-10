// SPDX-License-Identifier: Apache-2.0
//! `sidecar serve [FOLDER...]`: the whole program in one process. The api (HTTP, sidecars, the web app) and the
//! worker (decoding, rendering) are two routers; the worker's listens on a loopback port of its own choosing.
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use sidecar_api::config::{Config, Root};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Sidecar — a RAW editor that keeps its edits in XMP sidecars"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Serve the editor for the given folders.
    Serve {
        /// Folders to browse and edit in, added to any the configuration names.
        folders: Vec<PathBuf>,
        /// A configuration file (see `deploy/sidecar.toml.example`). Optional: the flags cover a plain run.
        #[arg(long)]
        config: Option<PathBuf>,
        /// Address to listen on. Loopback unless told otherwise: there is no sign-in.
        #[arg(long)]
        listen: Option<String>,
        /// The built web app.
        #[arg(long)]
        web: Option<PathBuf>,
        /// Where recent photos, settings and presets are kept.
        #[arg(long)]
        state: Option<PathBuf>,
        /// Where decoded photos, proxies and finished exports are kept. Safe to delete.
        #[arg(long)]
        cache: Option<PathBuf>,
    },
}

/// A per-user directory by the platform's convention: `$var`, else `$HOME/fallback`, then `sidecar` under it.
fn user_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .unwrap_or_else(std::env::temp_dir)
        .join("sidecar")
}

async fn serve(listener: tokio::net::TcpListener, router: axum::Router) -> Result<()> {
    axum::serve(listener, router).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_target(false).init();
    let Command::Serve {
        folders,
        config,
        listen,
        web,
        state,
        cache,
    } = Cli::parse().command;

    let mut config = match &config {
        Some(path) => Config::load(path)?,
        None => Config {
            server: sidecar_api::config::Server {
                state_dir: user_dir("XDG_STATE_HOME", ".local/state"),
                ..Default::default()
            },
            ..Default::default()
        },
    };
    if let Some(listen) = listen {
        config.server.listen = listen;
    }
    if let Some(web) = web {
        config.server.web_root = web;
    }
    if let Some(state) = state {
        config.server.state_dir = state;
    }
    for folder in folders {
        let mount = folder
            .canonicalize()
            .with_context(|| format!("opening {}", folder.display()))?;
        let name = mount.file_name().map_or_else(
            || mount.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        config.roots.push(Root { name, mount });
    }
    anyhow::ensure!(
        !config.roots.is_empty(),
        "no folders to edit in: name one (`sidecar serve ~/Pictures`) or list `[[roots]]` in the configuration"
    );

    let cache = cache.unwrap_or_else(|| user_dir("XDG_CACHE_HOME", ".cache"));
    let worker = sidecar_worker::Worker::new(cache)?;
    let worker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    config.server.worker_url = format!("http://{}", worker_listener.local_addr()?);

    let listener = tokio::net::TcpListener::bind(&config.server.listen)
        .await
        .with_context(|| format!("listening on {}", config.server.listen))?;
    tracing::info!("Sidecar is at http://{}", listener.local_addr()?);
    let app = sidecar_api::App::new(config)?;
    tokio::try_join!(
        serve(worker_listener, sidecar_worker::router(worker)),
        serve(listener, sidecar_api::router(app))
    )?;
    Ok(())
}
