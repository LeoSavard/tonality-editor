// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! What a photo's edit takes to render beyond the proxy, for a device in library mode (docs/DEVICES.md, "What an
//! edit needs to render"; docs/PEER.md, S-18). The phone renders an edit itself from the proxy; what it can't work
//! out from the proxy — the lens correction the server solves from its lensfun database, the camera profile the
//! file carries, the stock and LUT files the edit names, and which of the server's modules the edit uses — is
//! answered here, resolved for the photo, by a route the photo's `meta` names. The meta stays as light as it was.
//!
//! Nothing here renders, or changes what the server renders: it describes it.
//!
//! - `GET …/assets/{key}/meta`: the worker's metadata, with `render` naming the route below.
//! - `GET …/assets/{key}/render`: `{ assetKey, etag, needs, lens, lensProfile, cameraProfile, filmStock, lut,
//!   monochromeStock, cameraToneMap }`, each `null` where the edit doesn't use it (`lensProfile`: where the photo
//!   has none; `cameraToneMap`: where the file carries no tone map of its own).
//! - `GET …/assets/{key}/camera-profile`: the camera profile the photo's file carries, as the server renders it.

use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tonality_color::lens::{LensProfile, effective};
use tonality_color::lens_opcodes::opcodes;
use tonality_color::params::{FILE_PROFILE, Lens};
use tonality_color::{EditParams, SourceKind};
use tonality_raw::RawInfo;
use tonality_xmp::SidecarDoc;

use crate::App;

/// Library mode's routes (`devices::LIBRARY`), as the answers here name them.
pub(crate) const AT: &str = "/api/device/library";

/// The worker's metadata, of which only the photo is read here.
#[derive(Deserialize)]
struct Meta {
    info: RawInfo,
}

/// `GET /api/device/library/assets/{key}/meta`: the browser's `meta`, with `render`, the route of what the photo's
/// edit takes to render beyond the proxy.
pub async fn meta(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    let resp = crate::meta(State(app), Path(key.clone())).await;
    if !resp.status().is_success() {
        return resp;
    }
    let (parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(mut m)) => {
            m.insert("render".into(), json!(format!("{AT}/assets/{key}/render")));
            Json(Value::Object(m)).into_response()
        }
        _ => Response::from_parts(parts, Body::from(bytes)),
    }
}

/// The photo `key` names (a virtual copy's key names its photo), its metadata from the worker and the edit as it is
/// saved: `Err` with the answer to give when there is none (boxed: a response is large beside the photo).
async fn photo(app: &Arc<App>, key: &str) -> Result<(String, RawInfo, EditParams), Box<Response>> {
    let not_found = || StatusCode::NOT_FOUND.into_response();
    let (own, copy) = crate::split_key(key)
        .map(|(k, c)| (k.to_string(), c.map(String::from)))
        .ok_or_else(not_found)?;
    let rec = crate::asset_for(app, &own).await.ok_or_else(not_found)?;
    let info = match app.ingest(&rec.path).await {
        Ok(r) if r.status().is_success() => {
            r.json::<Meta>()
                .await
                .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()).into_response())?
                .info
        }
        Ok(r) => return Err(crate::relay(Ok(r)).await.into()),
        Err(e) => return Err(crate::relay(Err(e)).await.into()),
    };
    let path = rec.path.clone();
    let edit = tokio::task::spawn_blocking(move || {
        SidecarDoc::load(&path).and_then(|d| d.edit_for(copy.as_deref()))
    })
    .await
    .map_err(|e| crate::internal(e.into()))?
    .map_err(|e| {
        if matches!(
            e.downcast_ref(),
            Some(tonality_xmp::SidecarError::UnknownCopy { .. })
        ) {
            (StatusCode::NOT_FOUND, format!("{e}")).into_response()
        } else {
            crate::internal(e)
        }
    })?;
    Ok((own, info, edit))
}

/// `GET /api/device/library/assets/{key}/render`: what the edit takes to render beyond the proxy, resolved for this
/// photo (docs/DEVICES.md, "What an edit needs to render").
pub async fn render(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    match photo(&app, &key).await {
        Ok((own, info, edit)) => Json(describe(&key, &own, &info, &edit)).into_response(),
        Err(r) => *r,
    }
}

/// The answer of `render` for `edit` on a photo of `info`; `key` as it was asked for, `own` the photo's own.
pub(crate) fn describe(key: &str, own: &str, info: &RawInfo, edit: &EditParams) -> Value {
    let developed = info.source_kind == SourceKind::Developed;
    let profile = info.lens_profile.as_ref().filter(|_| !developed);
    let applied = profile
        .zip(edit.lens.as_ref())
        .and_then(|(p, l)| lens(p, l, info));
    let lens_profile = profile.and_then(|p| {
        let full = Lens {
            profile: p.id.clone(),
            ..Default::default()
        };
        lens(p, &full, info)
    });
    let camera_profile = (!developed && edit.camera_profile.as_deref() == Some(FILE_PROFILE))
        .then_some(info.color.profile.as_deref())
        .flatten()
        .map(|p| {
            json!({
                "id": FILE_PROFILE,
                "name": p.name,
                "route": format!("{AT}/assets/{own}/camera-profile"),
            })
        });
    let stock = |id: &str| {
        json!({
            "id": id,
            "route": format!("{AT}/stocks/{id}"),
            "file": format!("{AT}/stocks/{id}/file"),
        })
    };
    // Black and white, and a developed file, take precedence over a colour stock, as they do when it is rendered.
    let mono_stock = edit
        .monochrome
        .as_ref()
        .filter(|m| tonality_color::spectral::film_sensitivity(&m.film).is_none())
        .map(|m| stock(&m.film));
    let film_stock = edit
        .film
        .as_ref()
        .filter(|f| !f.stock.is_empty() && !developed && edit.monochrome.is_none())
        .map(|f| {
            let mut s = stock(&f.stock);
            s["profile"] = json!(format!("{AT}/stocks/{}/profile", f.stock));
            s
        });
    let lut = edit.lut.as_ref().map(|l| {
        json!({
            "id": l.id,
            "name": l.name,
            "amount": l.amount,
            "space": l.space,
            "file": format!("{AT}/luts/{}/file", l.id),
        })
    });
    // The tone map a ProRAW carries is part of its decode, so of the proxy: `false` is the proxy asked for with
    // `camera_tone_map=false`.
    let camera_tone_map = (info.camera_tone_map && !developed).then(|| edit.camera_tone_map());
    json!({
        "assetKey": key,
        "etag": tonality_xmp::etag_of(edit),
        "needs": edit.needs(),
        "lens": applied,
        "lensProfile": lens_profile,
        "cameraProfile": camera_profile,
        "filmStock": film_stock,
        "lut": lut,
        "monochromeStock": mono_stock,
        "cameraToneMap": camera_tone_map,
    })
}

/// The lens pass for `profile` at the strengths `strength` sets, as DNG opcodes over the photo as the proxy holds it
/// (the meta's width and height, oriented): `None` when every strength is zero.
fn lens(profile: &LensProfile, strength: &Lens, info: &RawInfo) -> Option<Value> {
    let [sw, sh] = info.sensor_size();
    let aspect = if sh > 0 {
        f64::from(sw) / f64::from(sh)
    } else {
        1.5
    };
    let e = effective(profile, strength, aspect);
    if e.flags == 0 {
        return None;
    }
    let o = opcodes(
        &e,
        profile.center,
        [info.width, info.height],
        info.orientation_flip,
    );
    let source = profile
        .id
        .split_once(':')
        .map_or(profile.id.as_str(), |(s, _)| s);
    let mut v = json!({
        "profile": profile.id,
        "label": profile.label,
        "source": source,
        "strength": {
            "distortion": strength.distortion,
            "lateralCa": strength.lateral_ca,
            "vignetting": strength.vignetting,
        },
        "zoom": e.zoom,
        "frame": [info.width, info.height],
    });
    if let (Value::Object(m), Ok(Value::Object(op))) = (&mut v, serde_json::to_value(&o)) {
        m.extend(op);
    }
    Some(v)
}

/// `GET /api/device/library/assets/{key}/camera-profile`: the camera profile the photo's file carries (a DNG's
/// `ProfileName`, `ForwardMatrix1/2`, `ProfileHueSatMapData1/2` and `ProfileLookTableData`, as
/// `tonality_color::dcp::Profile` reads them), which an edit renders with when its `cameraProfile` is `file`. `404`
/// when the file carries none.
pub async fn camera_profile(State(app): State<Arc<App>>, Path(key): Path<String>) -> Response {
    match photo(&app, &key).await {
        Ok((_, info, _)) => match info.color.profile {
            Some(p) => {
                ([(header::CACHE_CONTROL, "private, max-age=86400")], Json(p)).into_response()
            }
            None => StatusCode::NOT_FOUND.into_response(),
        },
        Err(r) => *r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DNG's metadata, as the worker answers it: a camera profile of its own and a lens correction from its opcodes,
    /// turned a quarter (`flip` 6).
    fn dng(kind: &str) -> RawInfo {
        serde_json::from_value(json!({
            "make": "Apple", "model": "iPhone", "lens": "", "width": 3000, "height": 4000, "orientationFlip": 6,
            "sensor": "other", "iso": 100.0, "shutterS": 0.01, "aperture": 1.8, "focalLengthMm": 6.0,
            "capturedUnix": 0, "sourceKind": kind,
            "color": { "asShotMul": [2.0, 1.0, 1.5], "calibrations": [],
                       "profile": { "name": "Apple Standard", "forward": [], "hueSat": [], "look": null } },
            "lensProfile": { "id": "dng", "label": "From the file", "center": [0.4, 0.5],
                             "distortion": [[0.0, 1.0], [1.5, 0.97]], "vignetting": [[0.0, 1.0], [1.5, 2.0]] },
        }))
        .unwrap()
    }

    fn edit(v: Value) -> EditParams {
        let mut e = serde_json::to_value(EditParams::default()).unwrap();
        for (k, x) in v.as_object().unwrap() {
            e[k] = x.clone();
        }
        serde_json::from_value(e).unwrap()
    }

    /// The file's camera profile when the edit names it; the lens's centre in the proxy's orientation; black and white
    /// over a colour stock; nothing for a developed file but its LUT.
    #[test]
    fn each_item_is_there_only_where_the_edit_uses_it() {
        let e = edit(json!({
            "cameraProfile": "file",
            "lens": { "profile": "dng", "distortion": 100.0, "lateralCa": 100.0, "vignetting": 0.0 },
            "film": { "amount": 100.0, "interlayer": 45.0, "stock": "slide" },
            "monochrome": { "film": "pan-stock", "filter": "none" },
        }));
        let d = describe("k~c000001", "k", &dng("raw"), &e);
        assert_eq!(d["assetKey"], "k~c000001");
        assert_eq!(d["cameraProfile"]["name"], "Apple Standard");
        assert_eq!(
            d["cameraProfile"]["route"],
            "/api/device/library/assets/k/camera-profile"
        );
        // The unoriented centre (0.4, 0.5), turned a quarter.
        assert_eq!(d["lens"]["center"], json!([0.5, 0.4]));
        assert_eq!(d["lens"]["frame"], json!([3000, 4000]));
        assert_eq!(d["lens"]["source"], "dng");
        assert!(
            d["lens"]["fixVignetteRadial"].is_null(),
            "its strength is 0"
        );
        assert_eq!(
            d["lens"]["warpRectilinear"]["planes"]
                .as_array()
                .unwrap()
                .len(),
            1,
            "no lateral CA in the file's correction: one plane for every channel"
        );
        assert!(d["lensProfile"]["fixVignetteRadial"].is_object());
        assert!(d["filmStock"].is_null(), "black and white takes its place");
        assert_eq!(d["monochromeStock"]["id"], "pan-stock");
        assert!(d["lut"].is_null());
        assert!(d["cameraToneMap"].is_null(), "the file carries no tone map");
        let without = edit(json!({ "monochrome": { "film": "panchromatic", "filter": "none" } }));
        let d = describe("k", "k", &dng("raw"), &without);
        assert!(d["lens"].is_null() && d["cameraProfile"].is_null());
        assert!(d["monochromeStock"].is_null(), "a film class is the core's");
        assert!(d["needs"].as_array().unwrap().is_empty());
        let developed = edit(json!({
            "cameraProfile": "file",
            "lens": { "profile": "dng", "distortion": 100.0, "lateralCa": 100.0, "vignetting": 100.0 },
            "film": { "amount": 100.0, "interlayer": 45.0, "stock": "slide" },
            "lut": { "id": "0123456789abcdef", "name": "Look", "amount": 100.0, "space": "srgb" },
        }));
        let d = describe("k", "k", &dng("developed"), &developed);
        assert!(d["lens"].is_null() && d["lensProfile"].is_null());
        assert!(d["cameraProfile"].is_null() && d["filmStock"].is_null());
        assert_eq!(
            d["lut"]["file"],
            "/api/device/library/luts/0123456789abcdef/file"
        );
    }

    /// A ProRAW's own tone map: on for a new edit, off for one saved before process version 13, as the edit says once
    /// it says; nothing in `needs`, which names modules and files, and the tone map is the core's.
    #[test]
    fn a_proraws_tone_map_follows_the_edit() {
        let mut info = dng("raw");
        info.camera_tone_map = true;
        let d = describe("k", "k", &info, &EditParams::default());
        assert_eq!(d["cameraToneMap"], true);
        assert!(d["needs"].as_array().unwrap().is_empty());
        let before = edit(json!({ "processVersion": 12 }));
        assert_eq!(describe("k", "k", &info, &before)["cameraToneMap"], false);
        let on = edit(json!({ "processVersion": 12, "cameraToneMap": true }));
        assert_eq!(describe("k", "k", &info, &on)["cameraToneMap"], true);
        let off = edit(json!({ "cameraToneMap": false }));
        assert_eq!(describe("k", "k", &info, &off)["cameraToneMap"], false);
    }
}
