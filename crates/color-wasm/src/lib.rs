// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Browser entry point for the colour maths. No bindings generator: the page allocates a buffer, writes
//! JSON `{ edit, camera, source, display }`, and reads back a packed result. See web/src/lib/color/pack.ts.
//!
//! Result layout: `[u32 len][`sc_develop_uniform_bytes` uniform bytes][4096 × f32 tone LUT][f64 temperature][f64 tint][1,568 mask
//! uniform bytes][8 × 4096 × f32 layer curves][f32 × n black and white table, n = 0 in colour]…`, each further part
//! preceded by its length (see `sc_pack`), or len 0 with the error message available from `sc_last_error`.
//! Geometry calls take and return JSON.

use serde::Deserialize;
use std::cell::RefCell;
use tonality_color::camera::CameraColor;
use tonality_color::{DisplaySpace, EditParams, SourceKind};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    edit: EditParams,
    camera: CameraColor,
    #[serde(default)]
    source: SourceKind,
    #[serde(default)]
    display: DisplaySpace,
    /// What the browser provides beyond the core (`Provided`): the model masks' textures with module `masks`, the
    /// stock the edit's black and white or its film rendering names with module `film`.
    #[serde(default)]
    provided: tonality_color::params::Provided,
}

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ERROR: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// The develop uniform's size (`DevelopParams`): the browser checks its own copy of it against this on load.
#[unsafe(no_mangle)]
pub extern "C" fn sc_develop_uniform_bytes() -> u32 {
    std::mem::size_of::<tonality_color::params::DevelopParams>() as u32
}

/// From which process version a file's own tone map is on when the edit doesn't say (`EditParams::camera_tone_map`):
/// the browser decides with this which proxy to fetch.
#[unsafe(no_mangle)]
pub extern "C" fn sc_camera_tone_map_version() -> u32 {
    tonality_color::params::CAMERA_TONE_MAP_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn sc_alloc(len: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr` must come from `sc_alloc(len)` and not have been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_free(ptr: *mut u8, len: usize) {
    drop(unsafe { Vec::from_raw_parts(ptr, 0, len) });
}

/// Hands `body` to the page as `[u32 len][body]`, valid until the next call.
fn framed(body: &[u8]) -> *const u8 {
    RESULT.with(|r| {
        let mut r = r.borrow_mut();
        r.clear();
        r.extend_from_slice(&(body.len() as u32).to_le_bytes());
        r.extend_from_slice(body);
        r.as_ptr()
    })
}

/// An empty result, with `msg` waiting in `sc_last_error`.
fn failed(msg: &str) -> *const u8 {
    ERROR.with(|e| {
        let mut e = e.borrow_mut();
        e.clear();
        e.extend_from_slice(&(msg.len() as u32).to_le_bytes());
        e.extend_from_slice(msg.as_bytes());
    });
    framed(&[])
}

fn respond(result: Result<Vec<u8>, String>) -> *const u8 {
    match result {
        Ok(body) => framed(&body),
        Err(msg) => failed(&msg),
    }
}

/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_pack(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<Request>(input)
            .map_err(|e| e.to_string())
            .map(|req| {
                let p = tonality_color::params::pack_with(
                    &req.edit,
                    &req.camera,
                    req.source,
                    req.display,
                    &req.provided,
                );
                let mut out = Vec::with_capacity(p.uniform.len() + p.lut.len() * 4 + 16);
                out.extend_from_slice(&p.uniform);
                p.lut
                    .iter()
                    .for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
                out.extend_from_slice(&p.temperature_k.to_le_bytes());
                out.extend_from_slice(&p.tint.to_le_bytes());
                out.extend_from_slice(bytemuck::bytes_of(&p.masks));
                out.extend_from_slice(bytemuck::cast_slice(&p.mask_curves));
                // Black and white's table over the colour cube, preceded by its length in floats (0 for colour).
                out.extend_from_slice(&(p.mono_lut.len() as u32).to_le_bytes());
                out.extend_from_slice(bytemuck::cast_slice(&p.mono_lut));
                // The camera profile pass, when the edit renders with one: its uniform's length in bytes (0 for
                // none), the uniform, then its two tables, each preceded by its length in floats.
                match &p.profile {
                    Some(pp) => {
                        out.extend_from_slice(&(pp.uniform.len() as u32).to_le_bytes());
                        out.extend_from_slice(&pp.uniform);
                        for t in [&pp.hue_sat, &pp.look] {
                            out.extend_from_slice(&(t.len() as u32).to_le_bytes());
                            out.extend_from_slice(bytemuck::cast_slice(t));
                        }
                    }
                    None => out.extend_from_slice(&0u32.to_le_bytes()),
                }
                // The defringe pass's uniform, preceded by its length in bytes (0 for none).
                let defringe = p.defringe.as_deref().unwrap_or(&[]);
                out.extend_from_slice(&(defringe.len() as u32).to_le_bytes());
                out.extend_from_slice(defringe);
                // A colour stock's layer responses over the colour cube, preceded by their length in floats (0
                // without one).
                out.extend_from_slice(&(p.slide_exposure.len() as u32).to_le_bytes());
                out.extend_from_slice(bytemuck::cast_slice(&p.slide_exposure));
                // The channels' pass's uniform, preceded by its length in bytes (0 for none).
                let channels = p.channels.as_deref().unwrap_or(&[]);
                out.extend_from_slice(&(channels.len() as u32).to_le_bytes());
                out.extend_from_slice(channels);
                out
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GeometryRequest {
    geometry: tonality_color::geometry::Geometry,
    /// The picture's size in pixels (its proportions are what matter).
    size: [u32; 2],
    /// For `sc_geometry_fit`: the geometry before the change.
    #[serde(default)]
    before: Option<tonality_color::geometry::Geometry>,
}

/// `{ geometry, size }` → `geometry::Frame` as JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_geometry(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<GeometryRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|req| {
                serde_json::to_vec(&tonality_color::geometry::frame(&req.geometry, req.size))
                    .map_err(|e| e.to_string())
            }),
    )
}

/// `{ geometry, before, size }` → the geometry with its crop fitted after the change (`geometry::fit`), as JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_geometry_fit(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<GeometryRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|req| {
                let a = req.size[0] as f64 / req.size[1].max(1) as f64;
                let before = req.before.unwrap_or_default();
                serde_json::to_vec(&tonality_color::geometry::fit(&req.geometry, &before, a))
                    .map_err(|e| e.to_string())
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UprightRequest {
    geometry: tonality_color::geometry::Geometry,
    /// The picture's size in pixels (its proportions are what matter).
    size: [u32; 2],
    /// The picture's luminance, row-major, at `lum_size` (any scale).
    lum: Vec<f32>,
    lum_size: [u32; 2],
    mode: tonality_color::upright::Mode,
    /// The lens's focal length in picture diagonals, when the photo says it: for Aspect.
    #[serde(default)]
    focal: Option<f64>,
}

/// `{ geometry, size, lum, lumSize, mode, focal }` → the geometry stood up (`tonality_color::upright::stand_up`), as
/// JSON; an error when the picture hasn't the lines the mode needs.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_upright(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<UprightRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|req| {
                let [lw, lh] = req.lum_size.map(|v| v as usize);
                if req.lum.len() != lw * lh {
                    return Err("lum is not lumSize".into());
                }
                // The worker runs the same for an editor without WebGPU (`POST /v1/upright`).
                let g = tonality_color::upright::stand_up(
                    &req.geometry,
                    req.size,
                    &req.lum,
                    [lw, lh],
                    req.mode,
                    req.focal,
                )
                .ok_or("not enough straight lines in this photo")?;
                serde_json::to_vec(&g).map_err(|e| e.to_string())
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LensRequest {
    profile: tonality_color::lens::LensProfile,
    lens: tonality_color::params::Lens,
    /// Width ÷ height before orientation.
    sensor_aspect: f64,
    /// The proxy's size, and the orientation it already has.
    frame: [u32; 2],
    flip: i32,
}

/// Lens-pass uniforms for the proxy: `[u32 len][1,072 bytes]`, len 0 when nothing is to be corrected (no
/// profile curve survives the strengths), or len 0 with an error from `sc_last_error`.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_pack_lens(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<LensRequest>(input)
            .map_err(|e| e.to_string())
            .map(|req| {
                let e = tonality_color::lens::effective(&req.profile, &req.lens, req.sensor_aspect);
                if e.flags == 0 {
                    return Vec::new();
                }
                let p = tonality_color::lens::pack(
                    &e,
                    req.profile.center,
                    req.frame,
                    req.flip,
                    [0.0; 2],
                    [0.0; 2],
                );
                bytemuck::bytes_of(&p).to_vec()
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NeutralRequest {
    camera: CameraColor,
    /// The camera RGB of the patch to make grey.
    neutral: [f64; 3],
}

/// `{ camera, neutral }` → `{ temperatureK, tint }` under which that patch is grey: the white balance
/// eyedropper (`CameraColor::neutral_xy`).
///
/// # Safety
/// The noise model of a luminance image (`tonality_color::noise::estimate`): input `[u32 w][u32 h]` then `w·h`
/// little-endian f32, row by row; output `{"gain","read"}` as JSON, or empty with the reason in `sc_last_error`
/// when the image has too few flat levels to fit one. The browser's preview denoise measures with it, as the
/// worker does (`Detail::noise`).
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_noise_model(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond((|| {
        if input.len() < 8 {
            return Err("no size".to_string());
        }
        let w = u32::from_le_bytes(input[0..4].try_into().unwrap()) as usize;
        let h = u32::from_le_bytes(input[4..8].try_into().unwrap()) as usize;
        let body = &input[8..];
        if body.len() != w * h * 4 {
            return Err(format!(
                "{w}×{h} wants {} bytes, got {}",
                w * h * 4,
                body.len()
            ));
        }
        let lum: Vec<f32> = body
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        let (m, _) = tonality_color::noise::estimate(&lum, w, h)
            .ok_or_else(|| "too few flat levels for a noise model".to_string())?;
        serde_json::to_vec(&serde_json::json!({ "gain": m.gain, "read": m.read }))
            .map_err(|e| e.to_string())
    })())
}

/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_white_from_neutral(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<NeutralRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|req| {
                if !req.neutral.iter().all(|v| v.is_finite() && *v > 0.0) {
                    return Err("the patch has a channel at zero".into());
                }
                let (t, tint) =
                    tonality_color::cct::xy_to_temp_tint(req.camera.neutral_xy(req.neutral));
                serde_json::to_vec(&serde_json::json!({ "temperatureK": t, "tint": tint }))
                    .map_err(|e| e.to_string())
            }),
    )
}

/// `"srgb"`, `"display-p3"` or `"adobe-rgb"` → the `CameraColor` a developed photo in that space renders through
/// (`SourceSpace::camera_color`): what the worker puts in a JPEG's metadata, for a photo the browser decoded
/// itself and the server has never seen.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_source_color(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<tonality_color::camera::SourceSpace>(input)
            .map_err(|e| e.to_string())
            .and_then(|space| serde_json::to_vec(&space.camera_color()).map_err(|e| e.to_string())),
    )
}

/// `LibrawColor` (what the browser's LibRaw build read from a RAW) → the `CameraColor` the server would give the
/// same file: one mapping for both (`LibrawColor::camera_color`).
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_camera_color(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<tonality_color::camera::LibrawColor>(input)
            .map_err(|e| e.to_string())
            .and_then(|c| serde_json::to_vec(&c.camera_color()).map_err(|e| e.to_string())),
    )
}

/// How many of a DNG's first bytes `sc_dng_color` is given first (`tonality_color::dng::HEAD`).
#[unsafe(no_mangle)]
pub extern "C" fn sc_dng_head_bytes() -> u32 {
    tonality_color::dng::HEAD as u32
}

/// Parts of a mosaic DNG → what its own tags add to the colour model LibRaw reads from it, each as the server reads
/// it (`tonality_color::dng::stated`): `{ profile?, baselineExposure? }` as JSON, or `{ "needs": [[offset, length],
/// …] }`, the byte ranges of the file it needs beside the parts: ask again with them too. Given first the file's first
/// `sc_dng_head_bytes()`, it asks only for the fields it reads that lie past them. The browser's LibRaw reads the
/// matrices, not these.
///
/// Input: `[u32 the file's length][u32 parts][(u32 offset, u32 length) for each][the parts' bytes, in that order]`,
/// little-endian (a TIFF's offsets are 32 bits).
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_dng_color(ptr: *const u8, len: usize) -> *const u8 {
    use tonality_color::dng::{Reading, stated};
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        dng_parts(input)
            .ok_or_else(|| "the parts of the file are not as their index says".to_string())
            .and_then(|(file, parts)| match stated(&parts, file) {
                Reading::Read(s) => serde_json::to_vec(&s).map_err(|e| e.to_string()),
                Reading::Needs(n) => serde_json::to_vec(&serde_json::json!({ "needs": n }))
                    .map_err(|e| e.to_string()),
            }),
    )
}

/// `sc_dng_color`'s input read: the file's length, and its parts at their offsets.
fn dng_parts(input: &[u8]) -> Option<(usize, Vec<tonality_color::dng::Part<'_>>)> {
    let word = |k: usize| -> Option<usize> {
        let b: [u8; 4] = input.get(4 * k..4 * k + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b) as usize)
    };
    let (file, n) = (word(0)?, word(1)?);
    let mut at = n.checked_mul(8)?.checked_add(8)?;
    let mut parts = Vec::new();
    for k in 0..n {
        let (offset, length) = (word(2 + 2 * k)?, word(3 + 2 * k)?);
        let end = at.checked_add(length)?;
        parts.push((offset, input.get(at..end)?));
        at = end;
    }
    Some((file, parts))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LookRequest {
    lut: tonality_color::lut::LookLut,
    display: DisplaySpace,
    header: tonality_color::lut::CubeHeader,
}

/// `{ lut, display, header }` → the LUT pass's uniform (`LookLut::uniform`, 128 bytes), or no bytes when the
/// amount leaves nothing to do.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_pack_look(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<LookRequest>(input)
            .map_err(|e| e.to_string())
            .map(|req| {
                req.lut
                    .uniform(req.display, &req.header)
                    .unwrap_or_default()
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProofRequest {
    display: DisplaySpace,
    header: tonality_color::lut::CubeHeader,
    warn: bool,
}

/// `{ display, header, warn }` → a soft proof's uniform for the LUT pass (`lut::proof_uniform`, 128 bytes).
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_pack_proof(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<ProofRequest>(input)
            .map_err(|e| e.to_string())
            .map(|req| tonality_color::lut::proof_uniform(req.display, &req.header, req.warn)),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EdgeRequest {
    edge: tonality_color::params::MaskEdge,
    size: [u32; 2],
}

/// `{ edge, size }` → the edge passes' plan as JSON (`MaskEdge::plan`), `null` when the edge is too narrow to show.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_mask_edge(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<EdgeRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|req| {
                serde_json::to_vec(&req.edge.plan(req.size)).map_err(|e| e.to_string())
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GradientRequest {
    gradient: tonality_color::params::Gradient,
    size: [u32; 2],
}

/// `{ gradient, size }` → the gradient pass's uniform (`GradientParams`, 48 bytes) for a mask `size` pixels big
/// in the photo's shown frame, which is the proxy's.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_gradient(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<GradientRequest>(input)
            .map_err(|e| e.to_string())
            .map(|req| {
                bytemuck::bytes_of(&req.gradient.uniform(req.size, req.size, |p| p)).to_vec()
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WithoutRequest {
    edit: EditParams,
    missing: Vec<tonality_color::needs::Need>,
}

/// `EditParams` → what it needs beyond the core (`EditParams::needs`), as JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_needs(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<EditParams>(input)
            .map_err(|e| e.to_string())
            .and_then(|e| serde_json::to_vec(&e.needs()).map_err(|e| e.to_string())),
    )
}

/// `{ edit, missing }` → the edit without what is missing (`EditParams::without`), as JSON.
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_without(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<WithoutRequest>(input)
            .map_err(|e| e.to_string())
            .and_then(|r| {
                serde_json::to_vec(&r.edit.without(&r.missing)).map_err(|e| e.to_string())
            }),
    )
}

/// Default edit parameters as length-prefixed JSON, so the web app never duplicates them.
#[unsafe(no_mangle)]
pub extern "C" fn sc_default_edit() -> *const u8 {
    framed(&serde_json::to_vec(&EditParams::default()).expect("edit params serialize"))
}

#[unsafe(no_mangle)]
pub extern "C" fn sc_last_error() -> *const u8 {
    ERROR.with(|e| e.borrow().as_ptr())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DepthRequest {
    edit: EditParams,
    /// The photo's airlight, camera RGB (from the mask set).
    airlight: [f32; 3],
    /// The texture's size: the whole proxy, which is the frame the depth map covers.
    frame: [u32; 2],
}

/// `{ edit, airlight, frame }` → the depth passes' uniform (`tonality_color::depth::pack`, 64 bytes), or nothing
/// when the edit neither blurs nor hazes by distance (module `depth`).
///
/// # Safety
/// `ptr` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sc_pack_depth(ptr: *const u8, len: usize) -> *const u8 {
    let input = unsafe { std::slice::from_raw_parts(ptr, len) };
    respond(
        serde_json::from_slice::<DepthRequest>(input)
            .map_err(|e| e.to_string())
            .map(|req| {
                tonality_color::depth::pack(&req.edit, req.airlight, req.frame, [0.0; 2])
                    .map(|p| bytemuck::bytes_of(&p).to_vec())
                    .unwrap_or_default()
            }),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectRequest {
    range: tonality_color::color_range::ColorRange,
    width: u32,
    height: u32,
    #[serde(default)]
    mask_width: u32,
    #[serde(default)]
    mask_height: u32,
}

/// A colour-range layer's mask (`color_range::select`), one byte a pixel at `width` × `height`: the request as
/// JSON, the develop uniform the edit packs to (`DevelopParams`), the proxy's camera RGB as little-endian f32 RGBA,
/// and the `within` model mask's bytes (`mask_width` × `mask_height`), or none.
///
/// # Safety
/// Each pointer must point to its length's readable bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn sc_color_select(
    req: *const u8,
    req_len: usize,
    uniform: *const u8,
    uniform_len: usize,
    pixels: *const u8,
    pixels_len: usize,
    mask: *const u8,
    mask_len: usize,
) -> *const u8 {
    let req = unsafe { std::slice::from_raw_parts(req, req_len) };
    let uniform = unsafe { std::slice::from_raw_parts(uniform, uniform_len) };
    let pixels = unsafe { std::slice::from_raw_parts(pixels, pixels_len) };
    let mask = (mask_len > 0).then(|| unsafe { std::slice::from_raw_parts(mask, mask_len) });
    respond(
        serde_json::from_slice::<SelectRequest>(req)
            .map_err(|e| e.to_string())
            .and_then(|r| {
                if uniform.len() != std::mem::size_of::<tonality_color::DevelopParams>() {
                    return Err("the develop uniform is the wrong size".into());
                }
                if pixels.len() != (r.width * r.height * 16) as usize {
                    return Err("the pixels are not width × height RGBA floats".into());
                }
                let develop: tonality_color::DevelopParams = bytemuck::pod_read_unaligned(uniform);
                let rgba: Vec<f32> = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect();
                let within = mask
                    .filter(|m| m.len() == (r.mask_width * r.mask_height) as usize && !m.is_empty())
                    .map(|m| (m, r.mask_width, r.mask_height));
                Ok(tonality_color::color_range::select(
                    &r.range, &develop, &rgba, r.width, r.height, within,
                ))
            }),
    )
}

#[cfg(test)]
mod tests {
    /// The browser sends camelCase. A request struct without the rename reads a two-word field as absent, and
    /// without `deny_unknown_fields` that is a quiet default rather than an error, so the feature does nothing
    /// with no message anywhere. Every struct the browser's JSON lands in carries both.
    #[test]
    fn every_request_struct_is_camel_case_and_strict() {
        let src = include_str!("lib.rs");
        let lines: Vec<&str> = src.lines().collect();
        let mut seen = 0;
        for (i, line) in lines.iter().enumerate() {
            if line.starts_with("#[derive(") && line.contains("Deserialize") {
                seen += 1;
                assert_eq!(
                    lines[i + 1],
                    r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]"#,
                    "the struct after line {} needs camelCase and deny_unknown_fields",
                    i + 1
                );
            }
        }
        assert!(
            seen >= 8,
            "found {seen} request structs; has the source layout changed?"
        );
    }

    /// A little-endian TIFF of IFD 0 alone: `fields` (tag, TIFF type, count, little-endian value bytes), the values
    /// longer than four bytes from `values_at` on (zeros up to there).
    fn tiff(fields: &[(u16, u16, u32, Vec<u8>)], values_at: usize) -> Vec<u8> {
        let mut out = b"II*\0".to_vec();
        out.extend(8u32.to_le_bytes());
        out.extend((fields.len() as u16).to_le_bytes());
        let mut values: Vec<u8> = Vec::new();
        for (tag, kind, count, bytes) in fields {
            out.extend(tag.to_le_bytes());
            out.extend(kind.to_le_bytes());
            out.extend(count.to_le_bytes());
            if bytes.len() <= 4 {
                let mut v = bytes.clone();
                v.resize(4, 0);
                out.extend(v);
            } else {
                out.extend(((values_at + values.len()) as u32).to_le_bytes());
                values.extend(bytes);
            }
        }
        out.extend(0u32.to_le_bytes());
        assert!(out.len() <= values_at);
        out.resize(values_at, 0);
        out.extend(values);
        out
    }

    /// `sc_dng_color` on `parts` of `file`, as the page frames them, its JSON read back.
    fn dng_color(file: &[u8], parts: &[[usize; 2]]) -> serde_json::Value {
        let mut input = Vec::new();
        input.extend((file.len() as u32).to_le_bytes());
        input.extend((parts.len() as u32).to_le_bytes());
        for [at, n] in parts {
            input.extend((*at as u32).to_le_bytes());
            input.extend((*n as u32).to_le_bytes());
        }
        for [at, n] in parts {
            input.extend(&file[*at..at + n]);
        }
        let out = unsafe { super::sc_dng_color(input.as_ptr(), input.len()) };
        let len = u32::from_le_bytes(unsafe { *(out as *const [u8; 4]) }) as usize;
        serde_json::from_slice(unsafe { std::slice::from_raw_parts(out.add(4), len) }).unwrap()
    }

    /// What the page reads back from a DNG's own tags (web/src/lib/color/pack.ts, `dngColor`): the profile and the
    /// gain in the colour model's camelCase names, nothing for a file that states neither, and, where the head it was
    /// given ends before the tags' values do, the ranges they are at, which with the head answer as all of the file.
    #[test]
    fn a_dngs_own_tags_come_back_as_the_page_reads_them() {
        let srational = |v: &[f64]| -> Vec<u8> {
            v.iter()
                .flat_map(|x| {
                    let mut b = ((x * 10000.0).round() as i32).to_le_bytes().to_vec();
                    b.extend(10000i32.to_le_bytes());
                    b
                })
                .collect()
        };
        let software = b"Tonalit\xc3\xa9 1.0\0".to_vec();
        let fields = vec![
            (305, 2, software.len() as u32, software),
            (50730, 10, 1, srational(&[0.75])),
            (
                50964,
                10,
                9,
                srational(&[0.6, 0.2, 0.15, 0.25, 0.7, 0.05, 0.02, 0.1, 0.7]),
            ),
        ];
        let near = tiff(&fields, 64);
        let stated = dng_color(&near, &[[0, near.len()]]);
        assert_eq!(stated["baselineExposure"], 0.75);
        assert_eq!(stated["profile"]["name"], "Embedded profile");
        assert_eq!(stated["profile"]["forward"][0][1][1][1], 0.7);
        let empty = tiff(&[], 64);
        assert_eq!(
            dng_color(&empty, &[[0, empty.len()]]),
            serde_json::json!({})
        );
        // The values past the head: the head says where they are, and with them it says what all of the file does.
        let head = tonality_color::dng::HEAD;
        assert_eq!(super::sc_dng_head_bytes() as usize, head);
        let far = tiff(&fields, head + 16);
        let asked = dng_color(&far, &[[0, head]]);
        let needs: Vec<[usize; 2]> = serde_json::from_value(asked["needs"].clone()).unwrap();
        assert_eq!(needs.len(), 3, "{asked}");
        assert!(needs.iter().all(|[at, _]| *at >= head), "{asked}");
        assert_eq!(
            dng_color(&far, &[&[[0, head]][..], &needs[..]].concat()),
            stated
        );
        assert_eq!(dng_color(&far, &[[0, far.len()]]), stated);
    }
}
