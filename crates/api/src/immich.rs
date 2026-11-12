// SPDX-License-Identifier: Apache-2.0
//! The Immich endpoints Sidecar calls (module `immich`), through its HTTP API only: Immich's source is AGPL-3.0
//! and nothing of it is copied here. Checked against Immich 3.2.0's OpenAPI spec.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// `[immich]` in the configuration (module `immich`). No `url`, no Immich: the build behaves as the core, one
/// person, no sign-in.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct ImmichConfig {
    pub url: String,
    pub admin_api_key_file: Option<std::path::PathBuf>,
    /// Mark the session cookie `Secure`. On behind HTTPS (the normal deployment); off only for plain-HTTP
    /// development.
    pub secure_cookies: bool,
}

impl Default for ImmichConfig {
    fn default() -> Self {
        Self {
            url: String::new(),
            admin_api_key_file: None,
            secure_cookies: true,
        }
    }
}

/// The Immich library behind this Sidecar.
#[derive(Clone)]
pub struct Immich {
    pub base: String,
    pub http: reqwest::Client,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImmichUser {
    pub id: String,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub is_admin: bool,
    #[serde(default)]
    pub storage_label: Option<String>,
}

impl Immich {
    fn url(&self, path: &str) -> String {
        format!("{}/api{}", self.base.trim_end_matches('/'), path)
    }

    async fn check(resp: reqwest::Response) -> Result<reqwest::Response> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        let body = resp.text().await.unwrap_or_default();
        match status.as_u16() {
            401 => bail!("Immich rejected the API key"),
            403 => bail!("the API key is missing a permission Sidecar needs: {body}"),
            _ => bail!("Immich answered {status}: {body}"),
        }
    }

    /// `GET /api/users/me` — needs `user.read`.
    pub async fn me(&self, key: &str) -> Result<ImmichUser> {
        let r = self
            .http
            .get(self.url("/users/me"))
            .header("x-api-key", key)
            .send()
            .await
            .context("reaching Immich")?;
        Ok(Self::check(r).await?.json().await?)
    }
}
