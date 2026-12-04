// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
//! The worker renders an edit completely or not at all (DESIGN.md §4, "What an edit needs"): an edit needing a
//! module this build lacks, or a stock or LUT this install doesn't have, is refused with what is missing, never
//! rendered as something it isn't.

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use tonality_color::EditParams;
use tonality_color::needs::Need;

/// The modules this worker renders through, by feature name.
pub const MODULES: &[&str] = &[
    #[cfg(feature = "luts")]
    "luts",
    #[cfg(feature = "film")]
    "film",
    #[cfg(feature = "masks")]
    "masks",
    #[cfg(feature = "depth")]
    "depth",
];

/// Whether this install renders through stock `id` (module `film`): it has the file and, for a colour stock,
/// the operator's standards.
fn has_stock(id: &str) -> bool {
    #[cfg(feature = "film")]
    {
        crate::stocks::renders(id)
    }
    #[cfg(not(feature = "film"))]
    {
        let _ = id;
        false
    }
}

fn has_lut(id: &str) -> bool {
    #[cfg(feature = "luts")]
    {
        crate::luts::get(id).is_ok()
    }
    #[cfg(not(feature = "luts"))]
    {
        let _ = id;
        false
    }
}

/// What `edit` needs that this worker can't give it.
pub fn missing(edit: &EditParams) -> Vec<Need> {
    edit.needs()
        .into_iter()
        .filter(|n| match n {
            Need::Module { name } => !MODULES.contains(&name.as_str()),
            Need::Stock { id } => !has_stock(id),
            Need::Lut { id, .. } => !has_lut(id),
        })
        .collect()
}

/// `409 Conflict` with what is missing, for a render the edit can't have here; `None` when it can.
pub fn refuse(edit: &EditParams) -> Option<Response> {
    let missing = missing(edit);
    (!missing.is_empty()).then(|| {
        (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "message": "This edit needs what this install doesn't have, so it isn't rendered.",
                "missing": missing,
            })),
        )
            .into_response()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The core renders what is its own and refuses a negative, which is the film module's.
    #[test]
    fn a_module_this_build_lacks_is_missing() {
        assert!(missing(&EditParams::default()).is_empty());
        let negative = EditParams {
            negative: Some(Default::default()),
            ..Default::default()
        };
        let film = Need::Module {
            name: "film".into(),
        };
        assert_eq!(missing(&negative).contains(&film), !cfg!(feature = "film"));
        let lut = EditParams {
            lut: Some(tonality_color::lut::LookLut {
                id: "0123456789abcdef".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(
            missing(&lut).iter().any(|n| matches!(n, Need::Lut { .. })),
            "a LUT this worker was never given"
        );
    }
}
