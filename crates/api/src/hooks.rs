// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! What the core asks or tells the modules that plug into it (docs/MODULES.md, "Hooks"): each one does nothing
//! without the module that answers it, so the core runs alone and a module comes and goes without the core knowing
//! its details. Who is asking, and which photos they may open, are `crate::person`'s.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::export::{ExportRequest, Job};
use crate::{App, AssetRecord};

/// A photo whose file is no longer where it was recorded: a module that knows where it went (Immich, whose
/// storage template may move originals) says where. `None`: it is gone.
pub(crate) async fn relocate(app: &App, key: &str, rec: &AssetRecord) -> Option<AssetRecord> {
    #[cfg(feature = "immich")]
    return crate::immich_source::relocate(app, key, rec).await;
    #[cfg(not(feature = "immich"))]
    {
        let _ = (app, key, rec);
        None
    }
}

/// A sidecar was written beside `original` for the first time.
pub(crate) fn sidecar_created(app: &Arc<App>, original: &Path) {
    #[cfg(feature = "immich")]
    crate::immich_source::sidecar_created(app, original);
    let _ = (app, original);
}

/// What became of a finished render besides the download (module `immich`: uploaded into the library).
#[derive(Default)]
pub(crate) struct Delivered {
    /// The library's id for the render, when it went into Immich.
    pub immich_asset_id: Option<String>,
    /// The browser still wants the file: the core always does.
    pub to_device: bool,
}

/// A render finished: a module may deliver it somewhere besides this device.
pub(crate) async fn deliver(
    app: &Arc<App>,
    job: &Job,
    rec: &AssetRecord,
    req: &ExportRequest,
    file_name: &str,
    recorded: Option<&Value>,
) -> anyhow::Result<Delivered> {
    #[cfg(feature = "immich")]
    return crate::immich_source::deliver(app, job, rec, req, file_name, recorded).await;
    #[cfg(not(feature = "immich"))]
    {
        let _ = (app, job, rec, req, file_name, recorded);
        Ok(Delivered {
            immich_asset_id: None,
            to_device: true,
        })
    }
}
