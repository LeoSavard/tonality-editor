// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Module `video-editor` (docs/VIDEO.md, "Timelines"): a timeline's export. The api sends the timeline with each
//! item's clip (where it is, what it is, and its edit as the item cuts it); each item's frames go through the clip's
//! grade as a clip's render does (`video::render`), fitted into the timeline's frame with black around (or filling
//! it, or placed by the item's transform: `tonality_video::transform`), at the timeline's rate, one item after
//! another into one 10-bit HLG AV1 picture; an item that is a picture shows its still for its stretch, silent.
//! Overlays (`tonality_video::overlay`) lie over the storyline while they last, or under it on the lanes below it:
//! each of a video's frames graded with its clip's edit, or a picture decoded once, placed by its transform and laid
//! over the layers under it by lane, at its opacity, in linear light; a title's words drawn once (`crate::title`), at
//! their own size, and laid by their coverage. The storyline's layer is laid over the lanes under it by its coverage
//! and its fade, all over black. The timeline runs to its last frame, whatever holds it: past the storyline's end,
//! black but for what lies there. The sound follows its picture: each item's, at its clip's level, or silence,
//! exactly as long as its frames, joined and encoded once (AAC), with each separated sound and each video overlay's
//! mixed in where it is laid, to the timeline's end. An item plays at its speed (its frames the clip's at its own
//! time, its sound stretched keeping its pitch) and fades from and to black, as a video overlay plays at its own
//! (silent where its sound is apart, in the timeline's `audio`); an overlay fades in its opacity, a sound in its
//! level (docs/VIDEO.md, "Speed and fades", "Lane clips at their speed"). The film waits in the outbox, as a
//! render's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::mpsc::UnboundedSender as Sender;
use tonality_color::{DisplaySpace, mat};
use tonality_engine::video::{PlaceParams, VideoParams};
use tonality_video::edit::ClipEdit;
use tonality_video::ffmpeg::{Codec, FrameReader, FrameWriter};
use tonality_video::media::Clip;
use tonality_video::overlay::{self, Kind, Overlay};
use tonality_video::timeline::{self, Fades, Laid, SeparatedSound, Sound, Timeline};
use tonality_video::transfer;
use tonality_video::transform::{self, Transform};

use crate::Worker;
use crate::export::{Kit, Progress};
use crate::video::{ClipRequest, Developer, crop_even, params_for};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineRequest {
    pub job_id: String,
    pub file_name: String,
    /// AV1 unless asked for HEVC (module `video-formats`).
    #[serde(default)]
    pub codec: Codec,
    pub timeline: Timeline,
    /// Each item's clip, in the storyline's order, its edit as the item cuts it (`timeline::Item::edit`); a picture
    /// in the storyline (`timeline::Item::is_picture`) has none, but its file in `pictures`.
    pub clips: Vec<ClipRequest>,
    /// The storyline's pictures, each once: its key and its file. None for a timeline without.
    #[serde(default)]
    pub pictures: Vec<PictureRequest>,
    /// Each separated sound's clip (`Timeline::audio`, in its order), with the clip's own edit: its level and mute.
    #[serde(default)]
    pub audio: Vec<ClipRequest>,
    /// The overlays, each with its clip and the clip's own edit; none for a timeline without.
    #[serde(default)]
    pub overlays: Vec<OverlayRequest>,
}

/// A picture in the storyline as the api sends it: its key (the item's) and where its file is (brought in from the
/// phone: `footage::picture`).
#[derive(Debug, Deserialize)]
pub struct PictureRequest {
    pub key: String,
    pub path: PathBuf,
}

/// An overlay as the api sends it: the timeline's (`kind`, `key`, `in_s`, `out_s`, `at_s`, `lane`, `opacity`,
/// `transform`, and where it has them `fade_in`, `fade_out`, a video's `speed` and `sound_apart`), with a video's
/// clip (`path`, `clip`) and its edit: the clip's own (its turn, steadying, level and mute) with the overlay's own
/// grade where it has one, else the clip's (`overlay::Overlay::edit`, as a storyline item's `Item::edit`), which the
/// overlay cuts by its `in_s` and `out_s`; or a picture's file (`path`, no clip); or a title's words and look (`title`,
/// in the overlay's own fields; no path, no clip).
#[derive(Debug, Deserialize)]
pub struct OverlayRequest {
    /// A video's file, or a picture's; none for a title.
    #[serde(default)]
    pub path: PathBuf,
    /// A video's clip; none for a picture.
    #[serde(default)]
    pub clip: Option<Clip>,
    /// A video's edit, graded as the overlay is (its own grade, else its clip's); a picture's grade, where one comes
    /// (none yet: the picture is as it is).
    #[serde(default)]
    pub edit: ClipEdit,
    #[serde(flatten)]
    pub overlay: Overlay,
}

/// The size to read an item's frames at so that, once developed (the grade's crop and straighten change the size),
/// the picture fills as much of `frame` as its shape allows.
fn read_size(kit: &Kit, clip: &ClipRequest, frame: [u32; 2]) -> Result<[u32; 2]> {
    let c = &clip.clip;
    let turned = clip.edit.turned([c.width, c.height]);
    let first = timeline::fit_inside(turned, frame);
    let dev = Developer::new(
        kit,
        &clip.edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        first,
    )?;
    let out = dev.output_size(first);
    if out == first || out[0] == 0 || out[1] == 0 {
        return Ok(first);
    }
    let scale =
        (f64::from(frame[0]) / f64::from(out[0])).min(f64::from(frame[1]) / f64::from(out[1]));
    Ok(first.map(|v| (((f64::from(v) * scale).round() as u32) & !1).clamp(2, 16384)))
}

/// The size to read an item's frames at when its picture is placed (moved, scaled, turned or cropped by its
/// transform, or filling the frame): once developed, about as large as it shows in the frame, so that it is read
/// back pixel for pixel, but no larger than the footage holds (unless that is smaller than the fitted picture, as
/// `read_size` reads it) nor than the GPU's textures.
fn place_size(
    kit: &Kit,
    clip: &ClipRequest,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<[u32; 2]> {
    let c = &clip.clip;
    let turned = clip.edit.turned([c.width, c.height]);
    let first = timeline::fit_inside(turned, frame);
    let dev = Developer::new(
        kit,
        &clip.edit,
        DisplaySpace::Rec2020,
        transfer::HLG_HEADROOM,
        first,
    )?;
    let out = match dev.output_size(first) {
        [0, _] | [_, 0] => first,
        out => out,
    };
    // Frame pixels to one of the developed picture's, as it is placed.
    let shown = Transform::fit(out.map(f64::from), frame.map(f64::from), fill) * placed.scale.abs();
    let footage = (f64::from(turned[0]) / f64::from(first[0])).max(1.0);
    let texture = f64::from(kit.gpu.device.limits().max_texture_dimension_2d)
        / f64::from(first[0].max(first[1]));
    let scale = shown.min(footage).min(texture);
    Ok(first.map(|v| (((f64::from(v) * scale).round() as u32) & !1).max(2)))
}

/// Where a developed frame lands in the timeline's `frame` by a transform (and the timeline's `fill`), for the
/// placing passes; `None` where it is scaled to nothing, and nowhere.
fn place_params(
    developed: &wgpu::Texture,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Option<PlaceParams> {
    let source = [developed.width(), developed.height()].map(f64::from);
    let frame_f = frame.map(f64::from);
    let back = placed.matrix(source, frame_f, fill).inverted()?;
    let [x, y, w, h] = placed.kept(source);
    Some(PlaceParams::new(
        &back.rows(),
        [x, y, x + w, y + h],
        Transform::fit(source, frame_f, fill) * placed.scale.abs(),
        frame,
    ))
}

/// A developed frame placed in the timeline's `frame` by the item's transform (and the timeline's `fill`), black
/// around it, on the GPU: HLG R'G'B' at 16 bits, `rgba64le`, as `timeline::letterbox` gives a fitted one.
fn place(
    kit: &Kit,
    developed: &wgpu::Texture,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<Vec<u8>> {
    // A picture scaled to nothing is nowhere: black.
    let Some(params) = place_params(developed, frame, placed, fill) else {
        return Ok(vec![0; frame[0] as usize * frame[1] as usize * 8]);
    };
    let framed = kit.video.place(&kit.gpu, developed, &params);
    kit.video.to_hlg(&kit.gpu, &framed)
}

/// A picture overlay's still, as the export lays it (docs/VIDEO.md, "Overlays"): decoded once by the photos' decoder
/// (JPEG, HEIC, PNG or TIFF: `tonality_raw::decoded`), turned upright as the file says (a JPEG's EXIF orientation; a
/// HEIC's decoder turns it), to linear light in its own primaries, then to Rec. 2020, its white the reference white:
/// the light an SDR clip's frames hold once read (`VideoPass::to_linear`), so it goes to HLG as an SDR clip does.
/// Made about as large as it shows in the frame (never larger than the file, nor than the GPU's textures), and
/// developed with its edit where it has a grade. An HDR photo (a gain map's: `tonality_raw::gainmap`) comes as its
/// HDR rendition for HLG's headroom, its highlights above the reference white, which the HLG output keeps up to its
/// peak.
/// Its own transparency, where it has some (a PNG's alpha), is kept: multiplied into its colour (`premultiply`)
/// and carried in its alpha, to be laid by it (`Still`).
fn still(
    kit: &Kit,
    path: &Path,
    edit: &ClipEdit,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<Still> {
    still_for(kit, path, edit, Screen::HLG, frame, placed, fill)
}

/// What a still is developed for: the export's HLG (Rec. 2020, an HDR photo's highlights kept up to HLG's peak), or
/// an SDR screen in sRGB, as a clip's poster is (`picture_preview`).
#[derive(Clone, Copy)]
struct Screen {
    display: DisplaySpace,
    /// How far above the reference white it reaches (its peak over it); none for SDR.
    headroom: Option<f64>,
}

impl Screen {
    const HLG: Self = Self {
        display: DisplaySpace::Rec2020,
        headroom: Some(transfer::HLG_HEADROOM),
    };
    const SDR: Self = Self {
        display: DisplaySpace::Srgb,
        headroom: None,
    };
}

/// `still`, developed for `screen`.
fn still_for(
    kit: &Kit,
    path: &Path,
    edit: &ClipEdit,
    screen: Screen,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<Still> {
    use tonality_raw::decoded;
    if !decoded::is_supported(path) && tonality_raw::formats::is_raw(path) {
        return raw_still(kit, path, edit, screen, frame, placed, fill);
    }
    if !decoded::is_supported(path) {
        bail!("it isn't a picture this server opens (JPEG, HEIC, PNG, TIFF or a camera's RAW)");
    }
    let exif = decoded::exif(path);
    let d = match screen.headroom {
        Some(headroom) => decoded::decode_hdr(path, exif.orientation_flip, exif.space, headroom)?,
        None => decoded::decode(path, exif.orientation_flip, exif.space)?,
    };
    let space = d.space;
    let limit = kit.gpu.device.limits().max_texture_dimension_2d;
    let mut rgba = d.rgba;
    let transparent = premultiply(&mut rgba, d.alpha.as_deref());
    let mut picture = tonality_engine::RgbaF32 {
        width: d.width,
        height: d.height,
        data: rgba,
    }
    .downsampled(limit)
    .oriented(d.pending_flip);
    // Frame pixels to one of the picture's, as it is placed: no more of its pixels than show.
    let source = [picture.width, picture.height].map(f64::from);
    let shown = Transform::fit(source, frame.map(f64::from), fill) * placed.scale.abs();
    if shown < 1.0 {
        let long = f64::from(picture.width.max(picture.height));
        picture = picture.downsampled(((long * shown).ceil() as u32).max(2));
    }
    // Its primaries to Rec. 2020's (a film's still, already Rec. 2020, stays as it is).
    let to_work = mat::mul(&mat::XYZ_TO_REC2020, &mat::inverse(&space.xyz_to_rgb()));
    let m = to_work.map(|row| row.map(|v| v as f32));
    for px in picture.data.as_chunks_mut::<4>().0 {
        let [r, g, b] = [px[0], px[1], px[2]];
        for (k, row) in m.iter().enumerate() {
            px[k] = row[0] * r + row[1] * g + row[2] * b;
        }
        if !transparent {
            px[3] = 0.0;
        }
    }
    let size = [picture.width, picture.height];
    let developer = Developer::new(
        kit,
        edit,
        screen.display,
        screen.headroom.unwrap_or(0.0),
        size,
    )?;
    if transparent {
        return Ok(Still {
            texture: translucent(kit, &developer, edit.grade.is_some(), picture)?,
            transparent,
        });
    }
    let linear = tonality_engine::upload_rgba16(&kit.gpu, &picture);
    Ok(Still {
        texture: developer.develop(linear)?,
        transparent,
    })
}

/// A picture overlay's still on the GPU, developed: opaque, as a video's frame is (its alpha not coverage), or
/// with its own transparency.
struct Still {
    texture: wgpu::Texture,
    /// The picture has its own transparency (a PNG's alpha): `texture` carries it, its colour premultiplied by
    /// it, and is laid by `VideoPass::over_premultiplied`.
    transparent: bool,
}

/// A decoded picture's own alpha (straight, one a pixel: `Decoded::alpha`) multiplied into its colour (`rgba`,
/// linear light) and put in its pixels' alpha, before it is resized, turned and placed: in linear light, as
/// resizing and reading it bilinearly need, so that a transparent pixel's colour never mixes into its neighbours'
/// (no dark fringe). Whether it has any; without, `rgba` as it was.
fn premultiply(rgba: &mut [f32], alpha: Option<&[f32]>) -> bool {
    let Some(alpha) = alpha else {
        return false;
    };
    for (px, &a) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
        let a = a.clamp(0.0, 1.0);
        *px = [px[0] * a, px[1] * a, px[2] * a, a];
    }
    true
}

/// A picture with its own transparency developed (`picture`: linear Rec. 2020, its colour premultiplied by its
/// alpha, which it carries), premultiplied still. Without a grade, as it is. With one, its colour made straight
/// again for the develop (a grade works on light, not on light times coverage, and alpha means clipping there),
/// developed, then multiplied by its alpha again, the alpha cropped and straightened as the picture is.
fn translucent(
    kit: &Kit,
    developer: &Developer,
    graded: bool,
    picture: tonality_engine::RgbaF32,
) -> Result<wgpu::Texture> {
    use tonality_engine::{read_rgba16, upload_rgba16};
    if !graded {
        return Ok(upload_rgba16(&kit.gpu, &picture));
    }
    let mut straight = picture.clone();
    let mut matte = picture;
    for (s, m) in straight
        .data
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(matte.data.as_chunks_mut::<4>().0)
    {
        let a = s[3];
        let unweighted = |c: f32| if a > 0.0 { c / a } else { 0.0 };
        *s = [unweighted(s[0]), unweighted(s[1]), unweighted(s[2]), 0.0];
        *m = [a, a, a, 0.0];
    }
    let mut developed = read_rgba16(
        &kit.gpu,
        &developer.develop(upload_rgba16(&kit.gpu, &straight))?,
    )?;
    let matte = read_rgba16(&kit.gpu, &developer.warped(upload_rgba16(&kit.gpu, &matte)))?;
    if [matte.width, matte.height] != [developed.width, developed.height] {
        bail!("its alpha didn't follow its grade's crop");
    }
    for (d, m) in developed
        .data
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(matte.data.as_chunks::<4>().0)
    {
        let a = m[0].clamp(0.0, 1.0);
        *d = [d[0] * a, d[1] * a, d[2] * a, a];
    }
    Ok(upload_rgba16(&kit.gpu, &developed))
}

/// A RAW picture overlay's still (a DNG, an iPhone's ProRAW among them, or a camera's RAW; docs/VIDEO.md,
/// "Overlays"): developed as the photo editor shows the photo never edited, by the photo export's own develop
/// (`export::develop`: its decode and demosaic, white balance as shot, the default tone rendering, the lens
/// correction the file or lensfun provides and the exposure the camera intended, `Rendering::unedited`), for an SDR
/// screen in Rec. 2020: linear light, its white the reference white, as `still` gives a JPEG's. An edit of the same
/// photo on this server isn't used: a picture carries none yet. Kept on the GPU: box-reduced to about as large as it
/// shows in the frame, turned upright as the RAW says, then developed with `edit` where it has a grade, as `still`
/// develops a picture. Opaque (a RAW has no transparency), and no gain map: its SDR rendering.
fn raw_still(
    kit: &Kit,
    path: &Path,
    edit: &ClipEdit,
    screen: Screen,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> Result<Still> {
    use crate::export;
    // A photo never edited is a new edit, with the tone map its file carries (`EditParams::camera_tone_map`).
    let tone_map = tonality_color::params::EditParams::default().camera_tone_map();
    let (source, flip, rendering) = export::full_source_for(kit, path, tone_map)?;
    let unedited = rendering.unedited();
    let developed = export::develop(
        kit,
        &rendering,
        &unedited,
        &[],
        None,
        source,
        flip,
        DisplaySpace::Rec2020,
        |_, _| {},
    )?;
    // Frame pixels to one of the picture's, as it is placed: no more of its pixels than show.
    let upright = export::oriented_size([developed.width(), developed.height()], flip);
    let source = upright.map(f64::from);
    let shown = Transform::fit(source, frame.map(f64::from), fill) * placed.scale.abs();
    let long = upright[0].max(upright[1]);
    let developed = if shown < 1.0 {
        let edge = ((f64::from(long) * shown).ceil() as u32).max(2);
        kit.ingest.downsample(&kit.gpu, developed, edge)
    } else {
        developed
    };
    // Upright: the warp's identity geometry, turned and mirrored as the file says (each texel read where it lies).
    let picture = if flip == 0 {
        developed
    } else {
        let size = export::oriented_size([developed.width(), developed.height()], flip);
        let g = tonality_color::geometry::Geometry::default();
        let params =
            tonality_color::geometry::warp_params(&g, size, flip, size, [0.0; 2], size, [0.0; 2]);
        kit.warp.apply(&kit.gpu, &developed, &params)
    };
    let size = [picture.width(), picture.height()];
    let developer = Developer::new(
        kit,
        edit,
        screen.display,
        screen.headroom.unwrap_or(0.0),
        size,
    )?;
    Ok(Still {
        texture: developer.develop(picture)?,
        transparent: false,
    })
}

/// A picture's preview for the web's timeline page (docs/VIDEO.md, "The pages"): the still the export lays
/// (`still`: decoded, upright, a RAW developed as never edited), `width` pixels wide at most and never larger than
/// the file, shown as a clip's poster is: developed at the defaults for an SDR screen in sRGB, so it stands beside
/// the clips' posters as it stands beside their frames in the export. A JPEG; a picture with its own transparency
/// is a PNG that keeps it. Answers the bytes and their content type.
pub fn picture_preview(kit: &Kit, path: &Path, width: u32) -> Result<(Vec<u8>, &'static str)> {
    let width = width.clamp(64, 4096);
    // Developed at the defaults, which shows a developed picture as it is, for sRGB (as `video::poster`).
    let edit = ClipEdit {
        grade: Some(Default::default()),
        ..ClipEdit::default()
    };
    // A frame `width` wide and as high as can be: fitted, the picture is as wide as it.
    let still = still_for(
        kit,
        path,
        &edit,
        Screen::SDR,
        [width, u32::MAX],
        &Transform::default(),
        false,
    )?;
    let img = tonality_engine::read_rgba16(&kit.gpu, &still.texture)?;
    if !still.transparent {
        return Ok((
            crate::export::jpeg_bytes(&img, 85, DisplaySpace::Srgb)?,
            "image/jpeg",
        ));
    }
    // Its colour is premultiplied by its alpha, in linear light: made straight again, then encoded.
    let mut data = Vec::with_capacity(img.data.len());
    for px in img.data.as_chunks::<4>().0 {
        let a = px[3].clamp(0.0, 1.0);
        for &c in &px[..3] {
            let straight = if a > 0.0 { c / a } else { 0.0 };
            data.push((crate::export::srgb_encode(straight) * 255.0 + 0.5) as u8);
        }
        data.push((a * 255.0 + 0.5) as u8);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header()?;
        w.write_image_data(&data)?;
        w.finish()?;
    }
    Ok((out, "image/png"))
}

/// A frame of black, the bottom of a stack of layers: linear RGBA16F, nothing in it.
fn black(kit: &Kit, frame: [u32; 2]) -> wgpu::Texture {
    tonality_engine::compute::texture(
        &kit.gpu,
        frame[0],
        frame[1],
        wgpu::TextureFormat::Rgba16Float,
    )
}

/// The storyline's frame as the bottom layer of a stack: placed as `place` places it (a fitted item too), over
/// black, still linear on the GPU.
fn bottom(
    kit: &Kit,
    developed: &wgpu::Texture,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
) -> wgpu::Texture {
    match place_params(developed, frame, placed, fill) {
        Some(params) => kit.video.place(&kit.gpu, developed, &params),
        None => black(kit, frame),
    }
}

/// The storyline's frame as the bottom layer, through its fades (docs/VIDEO.md, "Speed and fades"): laid "source
/// over" black at `k` (0 to 1, how much of it shows at that frame), as the phone lays the storyline's layer over
/// black at its fade's opacity; linear light, so the frame times `k`. At 1, `bottom` as it is.
fn bottom_faded(
    kit: &Kit,
    developed: &wgpu::Texture,
    frame: [u32; 2],
    placed: &Transform,
    fill: bool,
    k: f64,
) -> wgpu::Texture {
    if k >= 1.0 {
        return bottom(kit, developed, frame, placed, fill);
    }
    match place_params(developed, frame, placed, fill) {
        Some(params) => {
            kit.video
                .over(&kit.gpu, developed, &black(kit, frame), &params.covering(k))
        }
        None => black(kit, frame),
    }
}

/// A title overlay's picture on the GPU (docs/VIDEO.md, "Overlays"): its words and box drawn once for the frame,
/// at their own size in its pixels (`crate::title::draw`: linear Rec. 2020, white at the reference white, as a
/// picture's still; premultiplied by its coverage, which it carries), to be laid by `VideoPass::over_premultiplied`.
fn title(kit: &Kit, t: &tonality_video::overlay::Title, frame: [u32; 2]) -> Result<wgpu::Texture> {
    let picture = crate::title::draw(t, frame);
    let limit = kit.gpu.device.limits().max_texture_dimension_2d;
    if picture.width.max(picture.height) > limit {
        bail!(
            "its words are too long to draw ({} lines)",
            crate::title::layout(t, frame).lines.len()
        );
    }
    Ok(tonality_engine::upload_rgba16(&kit.gpu, &picture))
}

/// Where a title's picture lands in the timeline's `frame` by its transform: as `place_params` places a picture,
/// but at its own size (`Transform::matrix_at` with a fit of 1, the phone's `natural`), never fitted to the frame
/// nor filling it.
fn title_params(drawn: &wgpu::Texture, frame: [u32; 2], placed: &Transform) -> Option<PlaceParams> {
    let source = [drawn.width(), drawn.height()].map(f64::from);
    let back = placed
        .matrix_at(source, frame.map(f64::from), 1.0)
        .inverted()?;
    let [x, y, w, h] = placed.kept(source);
    Some(PlaceParams::new(
        &back.rows(),
        [x, y, x + w, y + h],
        placed.scale.abs(),
        frame,
    ))
}

/// An overlay's frames over the export: which of the timeline's frames it lies over, and while it does, its clip
/// read, graded and steadied as an item's is, or its picture, or its title.
struct Layer<'a> {
    req: &'a OverlayRequest,
    /// The frames it lies over, `from` to `to` (not included): those whose time is within it (the timeline runs
    /// to the last of them).
    from: u64,
    to: u64,
    /// Its fades, kept within how long it lies on the timeline, and that length; none where it has none.
    fades: Fades,
    length: f64,
    open: Option<Open<'a>>,
}

/// An overlay while it lies over the export: a video's clip being read, or a picture, decoded once, or a title,
/// drawn once.
enum Open<'a> {
    /// A title's picture (`title`), laid at its own size by its coverage.
    Title(wgpu::Texture),
    Clip(Box<Reading<'a>>),
    Still(Still),
}

/// A video overlay's clip as it is read: opened at its first frame, closed after its last.
struct Reading<'a> {
    clip: ClipRequest,
    /// The overlay's speed: its clip's seconds to one of the timeline's.
    speed: f64,
    params: VideoParams,
    size: [u32; 2],
    developer: Developer<'a>,
    /// `None` once the clip has no more frames: its last is held.
    reader: Option<FrameReader>,
    read: u64,
    last: Option<wgpu::Texture>,
}

impl<'a> Layer<'a> {
    fn new(req: &'a OverlayRequest, fps: f64, frames: u64) -> Self {
        let o = &req.overlay;
        // The first frame whose time is at or after its start (a hair's leeway for a time written in decimals).
        let first = |s: f64| ((s * fps - 1e-6).ceil().max(0.0) as u64).min(frames);
        let length = o
            .duration()
            .min(frames as f64 / fps - o.at_s.max(0.0))
            .max(0.0);
        Self {
            req,
            from: first(o.at_s),
            to: first(o.end_s()),
            fades: o.fades().within(length),
            length,
            open: None,
        }
    }

    /// How much it covers `seconds` into the timeline: its opacity through its fades.
    fn covering(&self, seconds: f64) -> f64 {
        let opacity = self.req.overlay.opacity();
        if self.fades.is_none() {
            return opacity;
        }
        opacity * self.fades.at(seconds - self.req.overlay.at_s, self.length)
    }

    fn covers(&self, n: u64) -> bool {
        self.from <= n && n < self.to
    }

    /// Opened at frame `n`: a video's clip from the time `n` falls on (at its speed: `in_s` + (`t` − `at_s`) ×
    /// speed), cut at its out, read at its speed (`FrameReader::open_at_speed`, as an item's) at about the size it
    /// shows; a picture decoded, at about the size it shows, and kept on the GPU for every frame it lies over.
    fn open(
        &mut self,
        kit: &'a Kit,
        n: u64,
        frame: [u32; 2],
        fps: (u32, u32),
        fill: bool,
    ) -> Result<()> {
        let o = &self.req.overlay;
        let placed = o.transform();
        if let Some(t) = o.title() {
            let drawn = title(kit, &t, frame).with_context(|| format!("the title {:?}", t.text))?;
            self.open = Some(Open::Title(drawn));
            return Ok(());
        }
        if o.kind == Kind::Picture {
            let still = still(kit, &self.req.path, &self.req.edit, frame, &placed, fill)
                .with_context(|| format!("the picture {}", o.key))?;
            self.open = Some(Open::Still(still));
            return Ok(());
        }
        let Some(c) = &self.req.clip else {
            bail!("overlay {}: a video needs its clip", o.key);
        };
        let seconds = n as f64 * f64::from(fps.1) / f64::from(fps.0);
        let speed = o.speed();
        let clip = ClipRequest {
            path: self.req.path.clone(),
            clip: c.clone(),
            edit: ClipEdit {
                in_s: o.in_s + (seconds - o.at_s).max(0.0) * speed,
                out_s: Some(o.out_s),
                ..self.req.edit.clone()
            },
        };
        let size = place_size(kit, &clip, frame, &placed, fill)?;
        let developer = Developer::new(
            kit,
            &clip.edit,
            DisplaySpace::Rec2020,
            transfer::HLG_HEADROOM,
            size,
        )?;
        let reader = FrameReader::open_at_speed(&clip.path, c, &clip.edit, size, fps, speed)?;
        self.open = Some(Open::Clip(Box::new(Reading {
            params: params_for(c)?,
            clip,
            speed,
            size,
            developer,
            reader: Some(reader),
            read: 0,
            last: None,
        })));
        Ok(())
    }

    /// Its next frame, developed (a video's last held where the clip falls short of its cut; a picture, the same
    /// each frame).
    fn next(&mut self, kit: &Kit, fps: (u32, u32)) -> Result<wgpu::Texture> {
        let open = match self.open.as_mut().expect("opened before it is read") {
            Open::Still(still) => return Ok(still.texture.clone()),
            Open::Clip(open) => open,
            Open::Title(drawn) => return Ok(drawn.clone()),
        };
        if let Some(reader) = &mut open.reader {
            match reader.read_frame()? {
                Some(raw) => {
                    let linear = kit
                        .video
                        .to_linear(&kit.gpu, raw, open.size, &open.params)?;
                    let c = &open.clip;
                    // The clip's own time at this frame, at its speed, where its steadying is read.
                    let at = c.edit.in_s
                        + open.read as f64 * f64::from(fps.1) / f64::from(fps.0) * open.speed;
                    let linear =
                        crate::video::steadied(kit, &c.clip, &c.edit, open.size, at, linear);
                    open.last = Some(open.developer.develop(linear)?);
                    open.read += 1;
                }
                None => {
                    if let Some(r) = open.reader.take() {
                        r.stop();
                    }
                }
            }
        }
        match &open.last {
            Some(t) => Ok(t.clone()),
            None => bail!(
                "{}: no frames between its in and its out",
                open.clip.clip.name
            ),
        }
    }

    /// A picture with its own transparency, or a title, laid by its alpha (opened).
    fn transparent(&self) -> bool {
        match &self.open {
            Some(Open::Still(still)) => still.transparent,
            Some(Open::Title(_)) => true,
            _ => false,
        }
    }

    fn close(&mut self) {
        if let Some(Open::Clip(open)) = self.open.take()
            && let Some(r) = open.reader
        {
            r.stop();
        }
    }
}

/// The overlays over the timeline's frames, lane by lane: those on the lanes under the storyline beneath its layer,
/// the others over it.
struct Overlays<'a> {
    /// In the order they are drawn (`overlay::drawn`): low lane first, the lanes under the storyline before those
    /// over it; on a lane, in the order they start.
    layers: Vec<Layer<'a>>,
    frame: [u32; 2],
    fps: (u32, u32),
    fill: bool,
}

impl<'a> Overlays<'a> {
    fn new(t: &Timeline, overlays: &'a [OverlayRequest]) -> Self {
        let mut layers: Vec<Layer> = overlays
            .iter()
            .map(|o| Layer::new(o, t.fps(), t.length_frames()))
            .filter(|l| l.from < l.to)
            .collect();
        layers.sort_by(|a, b| overlay::drawn(&a.req.overlay, &b.req.overlay));
        Self {
            layers,
            frame: [t.width, t.height],
            fps: (t.fps_num, t.fps_den),
            fill: transform::fills(t),
        }
    }

    /// Whether any overlay lies over a frame from `from` to `to` (not included).
    fn within(&self, from: u64, to: u64) -> bool {
        self.layers.iter().any(|l| l.from < to && from < l.to)
    }

    /// Whether an overlay on a lane under the storyline lies over frame `n`.
    fn below_at(&self, n: u64) -> bool {
        self.layers
            .iter()
            .any(|l| l.req.overlay.below() && l.covers(n))
    }

    /// The overlays that ended before frame `n` closed: their readers stopped.
    fn retire(&mut self, n: u64) {
        for layer in self.layers.iter_mut().filter(|l| l.to <= n) {
            layer.close();
        }
    }

    /// Frame `n`'s overlays on the lanes under the storyline (`below`), or on those over it, laid over `stack`
    /// (linear), lane by lane, low to high. Overlays that have ended are closed, and one that starts here opened.
    fn lay(
        &mut self,
        kit: &'a Kit,
        n: u64,
        mut stack: wgpu::Texture,
        below: bool,
    ) -> Result<wgpu::Texture> {
        self.retire(n);
        let (frame, fps, fill) = (self.frame, self.fps, self.fill);
        for layer in &mut self.layers {
            if layer.req.overlay.below() != below || !layer.covers(n) {
                continue;
            }
            if layer.open.is_none() {
                layer.open(kit, n, frame, fps, fill)?;
            }
            let developed = layer.next(kit, fps)?;
            let o = &layer.req.overlay;
            // A title at its own size; anything else fitted or filling, then placed.
            let params = match layer.open {
                Some(Open::Title(_)) => title_params(&developed, frame, &o.transform()),
                _ => place_params(&developed, frame, &o.transform(), fill),
            };
            if let Some(params) = params {
                let seconds = n as f64 * f64::from(fps.1) / f64::from(fps.0);
                let params = params.covering(layer.covering(seconds));
                stack = if layer.transparent() {
                    kit.video
                        .over_premultiplied(&kit.gpu, &developed, &stack, &params)
                } else {
                    kit.video.over(&kit.gpu, &developed, &stack, &params)
                };
            }
        }
        Ok(stack)
    }

    /// What lies under the storyline at frame `n`: black, with the overlays on the lanes under it laid over it, the
    /// farthest first.
    fn under(&mut self, kit: &'a Kit, n: u64) -> Result<wgpu::Texture> {
        let frame = self.frame;
        self.lay(kit, n, black(kit, frame), true)
    }

    /// Frame `n`: each overlay over the storyline lying over it laid over `under` (the storyline's frame over what
    /// is under it, linear), lane by lane, low to high; then HLG R'G'B' at 16 bits, `rgba64le`, read back for the
    /// encoder.
    fn over(&mut self, kit: &'a Kit, n: u64, under: wgpu::Texture) -> Result<Vec<u8>> {
        let stack = self.lay(kit, n, under, false)?;
        kit.video.to_hlg(&kit.gpu, &stack)
    }

    fn close(&mut self) {
        for layer in &mut self.layers {
            layer.close();
        }
    }
}

/// The storyline's layer at frame `n` (a developed frame of its clip, or its picture's still) over what is under it
/// (docs/VIDEO.md, "Lanes under the storyline"), as the phone composes it: placed by its transform and
/// laid "source over" at `k` (its fade) by its coverage, so that what is under it shows wherever it doesn't cover
/// (around it where it is cropped or made smaller, through its fade); `transparent`, a picture with its own alpha,
/// laid by it too. Under it, the lanes under the storyline over black. Where no lane under it lies over that frame,
/// an opaque layer is laid over black as before (`bottom_faded`).
#[allow(clippy::too_many_arguments)]
fn storyline_over<'a>(
    kit: &'a Kit,
    overlays: &mut Overlays<'a>,
    n: u64,
    layer: &wgpu::Texture,
    transparent: bool,
    placed: &Transform,
    fill: bool,
    k: f64,
) -> Result<wgpu::Texture> {
    let frame = overlays.frame;
    if !transparent && !overlays.below_at(n) {
        return Ok(bottom_faded(kit, layer, frame, placed, fill, k));
    }
    let under = overlays.under(kit, n)?;
    Ok(match place_params(layer, frame, placed, fill) {
        Some(params) if transparent => {
            kit.video
                .over_premultiplied(&kit.gpu, layer, &under, &params.covering(k))
        }
        Some(params) => kit.video.over(&kit.gpu, layer, &under, &params.covering(k)),
        // Scaled to nothing: what is under it.
        None => under,
    })
}

/// What a stretch of the storyline shows: an item's clip, or a picture's file.
enum Source<'r> {
    Clip(&'r ClipRequest),
    Picture(&'r Path),
}

/// What an export given up says: the api cancelled it.
pub const CANCELLED: &str = "cancelled";

/// A timeline exported into the outbox.
pub fn export(
    kit: &Kit,
    req: &TimelineRequest,
    outbox: &Path,
    tx: &Sender<Progress>,
) -> Result<Progress> {
    let t = &req.timeline;
    // The timeline from its first frame to its last, whatever holds it: the storyline, or what lies past it.
    let total = t.length_frames();
    if total == 0 || (t.items.is_empty() && req.overlays.is_empty() && t.audio.is_empty()) {
        bail!("the timeline has nothing in it");
    }
    // Each stretch's clip, in order, or its picture's file, by its key.
    let mut clips = req.clips.iter();
    let mut sources = Vec::with_capacity(t.items.len());
    for item in &t.items {
        sources.push(if item.is_picture() {
            match req.pictures.iter().find(|p| p.key == item.key) {
                Some(p) => Source::Picture(&p.path),
                None => bail!("the picture {} needs its file", item.key),
            }
        } else {
            match clips.next() {
                Some(c) => Source::Clip(c),
                None => bail!("each item of the timeline needs its clip"),
            }
        });
    }
    if clips.next().is_some() {
        bail!("each item of the timeline needs its clip");
    }
    // The storyline's clips and the separated sounds' (a sound's clip need not be in the storyline).
    t.validate(|key| {
        req.clips
            .iter()
            .chain(&req.audio)
            .find(|c| c.clip.key == key)
            .map(|c| c.clip.duration)
    })?;
    for (i, o) in req.overlays.iter().enumerate() {
        o.overlay.check(i, o.clip.as_ref().map(|c| c.duration))?;
        if o.overlay.kind == Kind::Video && o.clip.is_none() {
            bail!("overlay {i}: a video needs its clip");
        }
    }
    let stage = |name: &str, overall: f64| {
        let _ = tx.send(Progress::Stage {
            stage: name.into(),
            overall: overall as f32,
        });
    };
    // Every twelfth frame written, how far the frames are; and the export given up once no one follows it any more
    // (the api cancelled it: its connection closed), so the GPU and ffmpeg are freed at once.
    let tick = |written: u64| -> Result<()> {
        if tx.is_closed() {
            bail!("{CANCELLED}");
        }
        if written.is_multiple_of(12) {
            stage(
                "frames",
                (0.01 + 0.9 * written as f64 / total as f64).min(0.91),
            );
        }
        Ok(())
    };
    let frame = [t.width, t.height];
    let fps = (t.fps_num, t.fps_den);
    let dir = outbox.join(&req.job_id);
    std::fs::create_dir_all(&dir)?;
    let picture = dir.join(format!(".picture.{}", req.codec.extension()));
    let sound = dir.join(".sound.m4a");
    let out = dir.join(&req.file_name);
    let fill = transform::fills(t);
    // Seconds `n` frames last.
    let seconds = |n: u64| n as f64 * f64::from(fps.1) / f64::from(fps.0);
    stage("frames", 0.01);
    let mut writer = FrameWriter::create_with(&picture, frame, fps, None, req.codec)?;
    let mut overlays = Overlays::new(t, &req.overlays);
    for (item, source) in t.items.iter().zip(&sources) {
        let placed = Transform::of(item);
        let wanted = t.frames_of(item);
        // Its fades over its frames: how much of it shows at its `n`th, from black.
        let fades = item.fades().within(seconds(wanted));
        let shows = |n: u64| fades.at(seconds(n), seconds(wanted));
        overlays.retire(writer.frames);
        let clip = match source {
            Source::Clip(clip) => *clip,
            // A picture (docs/VIDEO.md, "Pictures in the storyline"): its still decoded once, as a picture overlay's,
            // and laid as the storyline's layer of each of its frames, placed by its transform, through its fades.
            Source::Picture(path) => {
                let still = still(kit, path, &ClipEdit::default(), frame, &placed, fill)
                    .with_context(|| format!("the picture {}", item.key))?;
                for n in 0..wanted {
                    let at = writer.frames;
                    let under = storyline_over(
                        kit,
                        &mut overlays,
                        at,
                        &still.texture,
                        still.transparent,
                        &placed,
                        fill,
                        shows(n),
                    )?;
                    writer.write(&overlays.over(kit, at, under)?)?;
                    tick(writer.frames)?;
                }
                continue;
            }
        };
        let c = &clip.clip;
        let params = params_for(c)?;
        let speed = item.speed();
        // Under an overlay for any of its frames: each of its frames the bottom of a stack, placed (fitted too) and
        // kept on the GPU for the overlays to be laid over it (and over those under it). One that fades is laid over
        // black so too.
        let stacked = overlays.within(writer.frames, writer.frames + wanted);
        let layered = stacked || !fades.is_none();
        // Fitted in the middle, as most items are: letterboxed after the read back.
        let fitted = placed.is_identity() && !fill && !layered;
        let size = if fitted {
            read_size(kit, clip, frame)?
        } else {
            place_size(kit, clip, frame, &placed, fill)?
        };
        let developer = Developer::new(
            kit,
            &clip.edit,
            DisplaySpace::Rec2020,
            transfer::HLG_HEADROOM,
            size,
        )?;
        let developed_size = developer.output_size(size);
        let shown = [0, 1].map(|i| (developed_size[i] & !1).clamp(2, frame[i]));
        let mut reader = FrameReader::open_at_speed(&clip.path, c, &clip.edit, size, fps, speed)?;
        let mut written = 0;
        let mut last: Option<Vec<u8>> = None;
        let mut last_developed: Option<wgpu::Texture> = None;
        while written < wanted {
            let Some(raw) = reader.read_frame()? else {
                break;
            };
            let linear = kit.video.to_linear(&kit.gpu, raw, size, &params)?;
            // The clip's own time at this frame, at its speed, where its steadying is read.
            let at = clip.edit.in_s + written as f64 * f64::from(fps.1) / f64::from(fps.0) * speed;
            let linear = crate::video::steadied(kit, c, &clip.edit, size, at, linear);
            let developed = developer.develop(linear)?;
            let boxed = if layered {
                let n = writer.frames;
                let under = storyline_over(
                    kit,
                    &mut overlays,
                    n,
                    &developed,
                    false,
                    &placed,
                    fill,
                    shows(written),
                )?;
                last_developed = Some(developed);
                if stacked {
                    overlays.over(kit, n, under)?
                } else {
                    kit.video.to_hlg(&kit.gpu, &under)?
                }
            } else if fitted {
                let mut hlg = kit.video.to_hlg(&kit.gpu, &developed)?;
                let got = [developed.width(), developed.height()];
                if got != shown {
                    hlg = crop_even(&hlg, got, shown);
                }
                timeline::letterbox(&hlg, shown, frame)
            } else {
                place(kit, &developed, frame, &placed, fill)?
            };
            writer.write(&boxed)?;
            last = Some(boxed);
            written += 1;
            tick(writer.frames)?;
        }
        reader.stop();
        // A clip a frame or two short of its cut at this rate: its last frame held, so the sound stays with it.
        let Some(last) = last else {
            bail!("{}: no frames between its in and its out", c.name);
        };
        for n in written..wanted {
            match &last_developed {
                // The overlays go on over the frame held, and its fade.
                Some(developed) => {
                    let at = writer.frames;
                    let under = storyline_over(
                        kit,
                        &mut overlays,
                        at,
                        developed,
                        false,
                        &placed,
                        fill,
                        shows(n),
                    )?;
                    let boxed = if stacked {
                        overlays.over(kit, at, under)?
                    } else {
                        kit.video.to_hlg(&kit.gpu, &under)?
                    };
                    writer.write(&boxed)?;
                }
                None => writer.write(&last)?,
            }
        }
    }
    // Past the storyline's end, to the timeline's (the owner, 2026-12-17): black, with what lies there, on the lanes
    // under the storyline and over it.
    while writer.frames < total {
        let n = writer.frames;
        let under = overlays.under(kit, n)?;
        writer.write(&overlays.over(kit, n, under)?)?;
        tick(writer.frames)?;
    }
    overlays.close();
    if tx.is_closed() {
        bail!("{CANCELLED}");
    }
    stage("encode", 0.92);
    writer.finish()?;
    stage("sound", 0.95);
    // A picture's stretch is silence: no clip.
    let none = ClipEdit::default();
    let sounds: Vec<Sound> = t
        .items
        .iter()
        .zip(&sources)
        .map(|(item, source)| {
            let (path, clip, edit) = match source {
                Source::Clip(clip) => (clip.path.as_path(), Some(&clip.clip), &clip.edit),
                Source::Picture(_) => (Path::new(""), None, &none),
            };
            Sound {
                path,
                clip,
                edit,
                seconds: t.frames_of(item) as f64 / t.fps(),
                silent: item.sound_apart,
                speed: item.speed(),
                fades: item.fades(),
                gain: item.gain(),
            }
        })
        .collect();
    // A video overlay's sound is mixed in as a separated sound is: where it starts, at its clip's level and mute with
    // its own on top, at its speed. None where its sound is apart: that plays from the timeline's `audio`, laid there.
    let overlay_sounds: Vec<(SeparatedSound, &Path, &Clip, &ClipEdit)> = req
        .overlays
        .iter()
        .filter(|o| !o.overlay.sound_apart())
        .filter_map(|o| {
            Some((
                o.overlay.sound(),
                o.path.as_path(),
                o.clip.as_ref()?,
                &o.edit,
            ))
        })
        .collect();
    let laid: Vec<Laid> = t
        .audio
        .iter()
        .zip(&req.audio)
        .map(|(s, clip)| Laid {
            path: &clip.path,
            clip: &clip.clip,
            edit: &clip.edit,
            sound: s,
        })
        .chain(overlay_sounds.iter().map(|(s, path, clip, edit)| Laid {
            path,
            clip,
            edit,
            sound: s,
        }))
        .collect();
    // As long as the picture: the timeline's length.
    let length = total as f64 / t.fps();
    timeline::run(&timeline::sound_args(&sounds, &laid, length, &sound))?;
    stage("join", 0.98);
    let tmp = dir.join(format!(".{}.tmp", req.file_name));
    timeline::run(&timeline::mux_args(&picture, &sound, &tmp, req.codec))?;
    std::fs::rename(&tmp, &out)?;
    let _ = std::fs::remove_file(&picture);
    let _ = std::fs::remove_file(&sound);
    Ok(Progress::Done {
        file: req.file_name.clone(),
        sha1: tonality_xmp::sha1_file(&out)?,
        bytes: std::fs::metadata(&out)?.len(),
        width: frame[0],
        height: frame[1],
    })
}

/// A picture's preview asked for: the picture's key (what its preview is kept by), its file, and how wide.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub key: String,
    pub path: PathBuf,
    pub width: u32,
}

/// `POST /v1/video/picture`: a picture's preview (`picture_preview`), kept by its key and width.
pub async fn picture_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<PreviewRequest>,
) -> Response {
    if !tonality_video::media::is_key(&req.key) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(kit) = w.gpu.clone() else {
        return crate::video::no_gpu();
    };
    let width = req.width.clamp(64, 4096);
    let dir = w.cache.join("video").join("pictures");
    let kept = |kind: &str| dir.join(format!("{}-{width}.{kind}", req.key));
    for (kind, mime) in [("jpg", "image/jpeg"), ("png", "image/png")] {
        if let Ok(bytes) = tokio::fs::read(kept(kind)).await {
            return ([("content-type", mime)], bytes).into_response();
        }
    }
    let _slot = w.export_slot.acquire().await;
    let path = req.path.clone();
    let made = tokio::task::spawn_blocking(move || picture_preview(&kit, &path, width)).await;
    match made {
        Ok(Ok((bytes, mime))) => {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                kept(if mime == "image/png" { "png" } else { "jpg" }),
                &bytes,
            );
            ([("content-type", mime)], bytes).into_response()
        }
        Ok(Err(e)) => (StatusCode::UNPROCESSABLE_ENTITY, format!("{e:#}")).into_response(),
        Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, format!("{e}")).into_response(),
    }
}

/// `POST /v1/video/timeline`: a timeline exported, its progress streamed as an export's, the film in the outbox.
pub async fn export_handler(
    State(w): State<Arc<Worker>>,
    Json(req): Json<TimelineRequest>,
) -> Response {
    let edits = req.clips.iter().map(|c| &c.edit);
    for edit in edits.chain(req.overlays.iter().map(|o| &o.edit)) {
        if let Some(refused) = crate::video::refuse(edit) {
            return refused;
        }
    }
    if let Some(refused) = crate::video::refuse_codec(req.codec) {
        return refused;
    }
    let Some(kit) = w.gpu.clone() else {
        return crate::video::no_gpu();
    };
    let mut req = req;
    // An identity grade develops nothing, a storyline clip's or a video overlay's: as it came (PEER S-73).
    for edit in req
        .clips
        .iter_mut()
        .map(|c| &mut c.edit)
        .chain(req.overlays.iter_mut().map(|o| &mut o.edit))
    {
        *edit = std::mem::take(edit).settled();
    }
    for clip in &mut req.clips {
        if let Err(e) = crate::video::as_developed(&w, &mut clip.path, &mut clip.clip) {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{}: {e:#}", clip.clip.name),
            )
                .into_response();
        }
    }
    for o in &mut req.overlays {
        if let Some(clip) = &mut o.clip
            && let Err(e) = crate::video::as_developed(&w, &mut o.path, clip)
        {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                format!("{}: {e:#}", clip.name),
            )
                .into_response();
        }
    }
    if crate::outbox_dir(&w, &req.job_id).is_none()
        || req.file_name.contains('/')
        || req.file_name.starts_with('.')
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Progress>();
    let w2 = w.clone();
    tokio::spawn(async move {
        // The GPU is shared with photos: one export at a time.
        let _slot = w2.export_slot.acquire().await;
        // Given up while it waited for its turn: nothing to make.
        if tx.is_closed() {
            return;
        }
        let outbox: PathBuf = w2.cache.join("outbox");
        let job_dir = outbox.join(&req.job_id);
        let tx2 = tx.clone();
        let result = tokio::task::spawn_blocking(move || export(&kit, &req, &outbox, &tx2)).await;
        // Given up midway: its half-made film goes now, not with the outbox's daily sweep.
        if tx.is_closed() && !matches!(result, Ok(Ok(_))) {
            let _ = std::fs::remove_dir_all(&job_dir);
            tracing::info!("timeline export cancelled");
            return;
        }
        let last = match result {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => Progress::Failed {
                message: format!("{e:#}"),
            },
            Err(e) => Progress::Failed {
                message: format!("export crashed: {e}"),
            },
        };
        if let Progress::Failed { message } = &last {
            tracing::error!("timeline export failed: {message}");
        }
        let _ = tx.send(last);
    });
    use futures_util::StreamExt;
    let lines = tokio_stream::wrappers::UnboundedReceiverStream::new(rx)
        .map(|p| Ok::<_, std::convert::Infallible>(serde_json::to_string(&p).unwrap() + "\n"));
    (
        [("content-type", "application/x-ndjson")],
        axum::body::Body::from_stream(lines),
    )
        .into_response()
}
