// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A photo developed a rectangle at a time, as the export develops the whole (DESIGN.md §15, "Pictures larger than
//! a texture"): the loupe's tile, and the export of a picture too large for one of the graphics card's textures,
//! which is made in tiles and never held whole on the card.
//!
//! What a pixel reads beyond itself is given to each rectangle so that it comes out as it would in the whole
//! picture: the detail filters' margin, the part of the source the lens correction reads, the blur's reach, and
//! what is made from the whole frame once and then read by its place in it (the masks, Texture, Clarity and
//! Dehaze's maps, black and white's adjacency map, the depth map).
//!
//! The source is one texture where the picture fits one (`Pixels::Whole`). A larger picture (`Full`: a linear DNG,
//! what a panorama merge writes) is read from its file a rectangle at a time at its own size, and the session's
//! texture is the whole of it averaged down (the overview), from which the whole-frame maps are made. Its retouch
//! spots are applied to the parts of the picture they touch, in order, and laid over what the file gives
//! (`Patched`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Result;
use tonality_color::params::SpotKind;
use tonality_color::{DisplaySpace, EditParams, Packed};
use tonality_engine::RgbaF32;
use tonality_engine::detail::{DetailSettings, Noise};
use tonality_engine::retouch::PixelSpot;

use crate::depth;
use crate::export::{self, Kit, Rendering};

/// A picture larger than one of the graphics card's textures, read from its file a rectangle at a time.
pub struct Full {
    reader: tonality_raw::linear_dng::Reader,
    /// Its own size, unoriented.
    pub size: [u32; 2],
    /// How many of its pixels across one of the overview's averages (`linear_dng::Reader::averaged`).
    pub factor: u32,
    /// The longest side a texture may have: what the overview was held to.
    pub edge: u32,
}

impl Full {
    /// `reader`'s picture, whose overview is the whole averaged down to at most `edge` on its longer side.
    pub fn new(reader: tonality_raw::linear_dng::Reader, edge: u32) -> Self {
        let size = reader.size();
        Self {
            reader,
            size,
            factor: size[0].max(size[1]).div_ceil(edge.max(1)).max(1),
            edge,
        }
    }

    /// The picture's noise, from its central 1024² at its own size: what `Detail::noise` reads of a picture held
    /// whole. The overview's would be the noise of an average.
    pub fn noise(&self, kit: &Kit) -> Result<Noise> {
        let [w, h] = self.size;
        let (cw, ch) = (w.min(1024), h.min(1024));
        let data = self.reader.region((w - cw) / 2, (h - ch) / 2, cw, ch)?;
        let centre = tonality_engine::upload_rgba16(
            &kit.gpu,
            &RgbaF32 {
                width: cw,
                height: ch,
                data,
            },
        );
        kit.detail.noise(&kit.gpu, &centre)
    }
}

/// What a session holds of a photo, as a render takes it.
pub struct Photo<'a> {
    /// The picture on the card: all of it, or with `full` its overview.
    pub source: &'a Arc<wgpu::Texture>,
    pub full: Option<&'a Arc<Full>>,
    /// The orientation the source still has to have applied.
    pub flip: i32,
    pub noise: Noise,
    pub rendering: &'a Rendering,
}

/// A rectangle of a picture: x, y, width, height, in pixels.
type Rect = (u32, u32, u32, u32);

fn touch(a: Rect, b: Rect) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// What one retouch spot wrote of a picture read from its file.
struct Patch {
    /// The rectangle of the picture it writes.
    at: Rect,
    /// What is there now: `at`'s pixels, or with `soft` the overview's.
    pixels: RgbaF32,
    soft: Option<Soft>,
}

/// A patch made on the overview (a spot too large for a texture to hold what it reads at the picture's own size):
/// its pixels are the overview's from `origin`, each `factor` of the picture's across, and only the spot's disc is
/// written, so that what the spot left alone stays as sharp as the file has it.
struct Soft {
    factor: f32,
    origin: [u32; 2],
    centre: [f32; 2],
    radius: f32,
}

impl Patch {
    /// Laid over `data`, the picture's pixels in `rect`.
    fn lay(&self, rect: Rect, data: &mut [f32]) {
        let (px, py, pw, ph) = self.at;
        let (rx, ry, rw, rh) = rect;
        let (x0, x1) = (px.max(rx), (px + pw).min(rx + rw));
        let (y0, y1) = (py.max(ry), (py + ph).min(ry + rh));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let Some(soft) = &self.soft else {
            let n = (x1 - x0) as usize * 4;
            for y in y0..y1 {
                let from = ((y - py) * pw + (x0 - px)) as usize * 4;
                let to = ((y - ry) * rw + (x0 - rx)) as usize * 4;
                data[to..to + n].copy_from_slice(&self.pixels.data[from..from + n]);
            }
            return;
        };
        let (sw, sh) = (self.pixels.width as usize, self.pixels.height as usize);
        let texel = |x: usize, y: usize, c: usize| self.pixels.data[(y * sw + x) * 4 + c];
        for y in y0..y1 {
            for x in x0..x1 {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                if (cx - soft.centre[0]).hypot(cy - soft.centre[1]) >= soft.radius {
                    continue;
                }
                // The overview's texel centres, between which the picture's pixel lies.
                let u =
                    (cx / soft.factor - 0.5 - soft.origin[0] as f32).clamp(0.0, sw as f32 - 1.0);
                let v =
                    (cy / soft.factor - 0.5 - soft.origin[1] as f32).clamp(0.0, sh as f32 - 1.0);
                let (ix, iy) = (u.floor() as usize, v.floor() as usize);
                let (jx, jy) = ((ix + 1).min(sw - 1), (iy + 1).min(sh - 1));
                let (fx, fy) = (u - ix as f32, v - iy as f32);
                let to = ((y - ry) * rw + (x - rx)) as usize * 4;
                for c in 0..3 {
                    let top = texel(ix, iy, c) + (texel(jx, iy, c) - texel(ix, iy, c)) * fx;
                    let low = texel(ix, jy, c) + (texel(jx, jy, c) - texel(ix, jy, c)) * fx;
                    data[to + c] = top + (low - top) * fy;
                }
            }
        }
    }
}

/// A picture read from its file, the edit's retouch spots laid over it: each spot applied to the parts of the
/// picture it reads, as the spots before it left them, when something first asks for pixels it wrote. A spot
/// nothing asked for is never made: a loupe's tile makes those that touch it, and those they took from.
struct Patched {
    full: Arc<Full>,
    /// The edit's spots in the picture's own pixels, and in the overview's.
    spots: Vec<PixelSpot>,
    small: Vec<PixelSpot>,
    /// The overview as the file gives it, before any spot.
    overview: Arc<wgpu::Texture>,
    wb: [f32; 3],
    /// Each spot's patch once made; `None` within for a spot that writes nothing.
    made: RefCell<Vec<Option<Option<Rc<Patch>>>>>,
}

impl Patched {
    /// The rectangle of the picture spot `k` writes: its box, inside the picture (`RetouchPass::apply`'s).
    fn written(&self, k: usize) -> Option<Rect> {
        let (s, [w, h]) = (&self.spots[k], self.full.size);
        let reach = s.reach();
        let x0 = (s.at[0] - reach).floor().clamp(0.0, w as f32) as u32;
        let y0 = (s.at[1] - reach).floor().clamp(0.0, h as f32) as u32;
        let x1 = (s.at[0] + reach).ceil().clamp(0.0, w as f32) as u32;
        let y1 = (s.at[1] + reach).ceil().clamp(0.0, h as f32) as u32;
        (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
    }

    /// The picture's pixels in `rect` as the spots before `upto` left them.
    fn read(&self, kit: &Kit, rect: Rect, upto: usize) -> Result<Vec<f32>> {
        let mut data = self.full.reader.region(rect.0, rect.1, rect.2, rect.3)?;
        for k in 0..upto {
            if self.written(k).is_some_and(|w| touch(w, rect))
                && let Some(patch) = self.patch(kit, k)?
            {
                patch.lay(rect, &mut data);
            }
        }
        Ok(data)
    }

    fn patch(&self, kit: &Kit, k: usize) -> Result<Option<Rc<Patch>>> {
        if let Some(made) = &self.made.borrow()[k] {
            return Ok(made.clone());
        }
        let made = self.make(kit, k)?.map(Rc::new);
        self.made.borrow_mut()[k] = Some(made.clone());
        Ok(made)
    }

    /// Spot `k` applied: a window holding what it reads about its place and about where it takes from, side by
    /// side, each with the picture's edge repeated beyond it as a texture's sampler repeats it, then the spot's
    /// own pass over that (`RetouchPass::spot`).
    fn make(&self, kit: &Kit, k: usize) -> Result<Option<Patch>> {
        let s = self.spots[k];
        let Some(at) = self.written(k) else {
            return Ok(None);
        };
        let reach = s.reach();
        // What is read about a centre, not held to the picture: left, top, width, height.
        let around = |c: [f32; 2]| {
            let (x0, y0) = ((c[0] - reach).floor() as i64, (c[1] - reach).floor() as i64);
            let (x1, y1) = ((c[0] + reach).ceil() as i64, (c[1] + reach).ceil() as i64);
            (x0, y0, x1 - x0, y1 - y0)
        };
        let here = around(s.at);
        let there = (s.kind != SpotKind::RedEye).then(|| around(s.from));
        let (ww, wh) = (
            here.2 + there.map_or(0, |t| t.2),
            here.3.max(there.map_or(0, |t| t.3)),
        );
        let most = self.full.edge as i64;
        if ww > most || wh > most {
            return self.soft(kit, k, at);
        }
        let mut window = vec![0f32; (ww * wh * 4) as usize];
        self.fill(kit, k, &mut window, ww, 0, here)?;
        if let Some(there) = there {
            self.fill(kit, k, &mut window, ww, here.2, there)?;
        }
        let window = tonality_engine::upload_rgba16(
            &kit.gpu,
            &RgbaF32 {
                width: ww as u32,
                height: wh as u32,
                data: window,
            },
        );
        let placed = PixelSpot {
            at: [s.at[0] - here.0 as f32, s.at[1] - here.1 as f32],
            from: match there {
                Some(t) => [
                    s.from[0] - t.0 as f32 + here.2 as f32,
                    s.from[1] - t.1 as f32,
                ],
                None => s.from,
            },
            ..s
        };
        let origin = [(at.0 as i64 - here.0) as u32, (at.1 as i64 - here.1) as u32];
        let out = kit
            .retouch
            .spot(&kit.gpu, &window, &placed, origin, [at.2, at.3], self.wb);
        let cut = kit
            .detail
            .crop(&kit.gpu, &out, origin[0], origin[1], at.2, at.3);
        Ok(Some(Patch {
            at,
            pixels: tonality_engine::read_rgba16(&kit.gpu, &cut)?,
            soft: None,
        }))
    }

    /// The picture's pixels in the box `(left, top, width, height)`, which may reach beyond the picture, written
    /// into `window` (`across` pixels wide) from column `column`: as the spots before `k` left them, the picture's
    /// edge repeated beyond it.
    fn fill(
        &self,
        kit: &Kit,
        k: usize,
        window: &mut [f32],
        across: i64,
        column: i64,
        (left, top, width, height): (i64, i64, i64, i64),
    ) -> Result<()> {
        let [w, h] = self.full.size.map(|v| v as i64);
        let (x0, x1) = (left.clamp(0, w - 1), (left + width - 1).clamp(0, w - 1));
        let (y0, y1) = (top.clamp(0, h - 1), (top + height - 1).clamp(0, h - 1));
        let (rw, rh) = (x1 - x0 + 1, y1 - y0 + 1);
        let data = self.read(kit, (x0 as u32, y0 as u32, rw as u32, rh as u32), k)?;
        for y in 0..height {
            let sy = (top + y).clamp(0, h - 1) - y0;
            for x in 0..width {
                let sx = (left + x).clamp(0, w - 1) - x0;
                let (from, to) = (
                    ((sy * rw + sx) * 4) as usize,
                    ((y * across + column + x) * 4) as usize,
                );
                window[to..to + 4].copy_from_slice(&data[from..from + 4]);
            }
        }
        Ok(())
    }

    /// Spot `k` from the overview, with the spots before it there: for one too large to be applied at the
    /// picture's own size (`Soft`).
    fn soft(&self, kit: &Kit, k: usize, at: Rect) -> Result<Option<Patch>> {
        let s = &self.small[k];
        let (w, h) = (self.overview.width(), self.overview.height());
        let reach = s.reach();
        let x0 = (s.at[0] - reach).floor().clamp(0.0, w as f32) as u32;
        let y0 = (s.at[1] - reach).floor().clamp(0.0, h as f32) as u32;
        let x1 = (s.at[0] + reach).ceil().clamp(0.0, w as f32) as u32;
        let y1 = (s.at[1] + reach).ceil().clamp(0.0, h as f32) as u32;
        if x1 <= x0 || y1 <= y0 {
            return Ok(None);
        }
        let done = kit
            .retouch
            .apply(&kit.gpu, &self.overview, &self.small[..=k], self.wb);
        let cut = kit.detail.crop(&kit.gpu, &done, x0, y0, x1 - x0, y1 - y0);
        Ok(Some(Patch {
            at,
            pixels: tonality_engine::read_rgba16(&kit.gpu, &cut)?,
            soft: Some(Soft {
                factor: self.full.factor as f32,
                origin: [x0, y0],
                centre: self.spots[k].at,
                radius: self.spots[k].radius.max(0.5),
            }),
        }))
    }
}

/// Where a render's source pixels come from.
enum Pixels {
    /// The whole picture in one texture, its spots applied.
    Whole(Arc<wgpu::Texture>),
    /// Read from the file a rectangle at a time, its spots laid over.
    Full(Patched),
}

impl Pixels {
    /// `w × h` of the source's pixels from `(x, y)`, as a texture.
    fn crop(&self, kit: &Kit, x: u32, y: u32, w: u32, h: u32) -> Result<wgpu::Texture> {
        match self {
            Pixels::Whole(source) => Ok(kit.detail.crop(&kit.gpu, source, x, y, w, h)),
            Pixels::Full(p) => {
                let data = p.read(kit, (x, y, w, h), p.spots.len())?;
                Ok(tonality_engine::upload_rgba16(
                    &kit.gpu,
                    &RgbaF32 {
                        width: w,
                        height: h,
                        data,
                    },
                ))
            }
        }
    }
}

/// The most of the picture a part of the output is made from at once, on its longer side: a part that reads more
/// (a keystone's far side) is made in halves.
const MOST: u32 = 8192;

/// A photo and an edit, ready to be developed a rectangle at a time: what depends on the whole frame is made here,
/// once, and each rectangle then reads it by its place.
pub struct Regions<'a> {
    kit: &'a Kit,
    edit: &'a EditParams,
    rendering: &'a Rendering,
    pixels: Pixels,
    flip: i32,
    /// The source's frame, unoriented.
    frame: [u32; 2],
    noise: Noise,
    settings: DetailSettings,
    packed: Packed,
    mask_textures: Vec<Option<wgpu::Texture>>,
    look: Option<crate::luts::Loaded>,
    slide: Option<crate::stocks::Ready>,
    density: Option<wgpu::Texture>,
    local: Option<wgpu::Texture>,
    haze: Option<(wgpu::Texture, wgpu::Texture)>,
    depth: Option<depth::InFrame<'a>>,
    /// The most of the picture a part of the output is made from at once, on its longer side.
    most: u32,
}

impl<'a> Regions<'a> {
    /// `photo` under `edit` for a screen in `display`. `masks` are the edit's masks made from the photo, in the
    /// order it names them (`Worker::mask_images`); `depth` its depth map where the edit reads one.
    pub fn new(
        kit: &'a Kit,
        photo: Photo<'a>,
        edit: &'a EditParams,
        masks: &[Option<RgbaF32>],
        depth: Option<&'a depth::DepthMap>,
        display: DisplaySpace,
    ) -> Result<Self> {
        let (rendering, flip) = (photo.rendering, photo.flip);
        // The spots on the whole frame, before any tile is cut: a heal takes from wherever its source is. For a
        // picture read from its file, the overview's are applied here, for the maps made from it below.
        let whole = match export::retouch(kit, rendering, edit, photo.source, flip) {
            Some(t) => Arc::new(t),
            None => photo.source.clone(),
        };
        let (pixels, frame) = match photo.full {
            None => (
                Pixels::Whole(whole.clone()),
                [whole.width(), whole.height()],
            ),
            Some(full) => {
                let to_source = tonality_color::geometry::sensor_from_oriented(flip);
                let spots = |size: [u32; 2]| -> Vec<PixelSpot> {
                    edit.spots
                        .iter()
                        .map(|s| {
                            PixelSpot::new(s, size, |p| {
                                tonality_color::geometry::map(&to_source, p)
                            })
                        })
                        .collect()
                };
                let m = rendering.color.as_shot_mul;
                (
                    Pixels::Full(Patched {
                        full: full.clone(),
                        spots: spots(full.size),
                        small: spots([photo.source.width(), photo.source.height()]),
                        overview: photo.source.clone(),
                        wb: [m[0] as f32, m[1] as f32, m[2] as f32],
                        made: RefCell::new(vec![None; edit.spots.len()]),
                    }),
                    full.size,
                )
            }
        };
        let packed = rendering.pack(edit, display);
        // Masks cover the whole frame; each develop below says where its tile sits in it.
        let mask_textures = rendering.mask_textures(kit, edit, masks, flip, frame);
        let look = crate::luts::for_edit(edit, display)?;
        let slide = crate::stocks::slide_for_edit(edit);
        // The whole frame averaged down and lens-corrected at that size, as export corrects the whole: what the
        // frame-wide maps below are made from. A picture read from its file gives its overview, brought to the
        // size the maps have for the picture's own frame.
        let small_whole = || {
            let small = match photo.full {
                None => kit.develop.map_source(&kit.gpu, &whole),
                Some(_) => kit.ingest.downsample_to(
                    &kit.gpu,
                    (*whole).clone(),
                    tonality_color::maps::map_size(frame),
                ),
            };
            let size = [small.width(), small.height()];
            match rendering.lens_params(edit, size, [0.0; 2], [0.0; 2]) {
                Some(p) => kit.lens.apply(&kit.gpu, &small, &p, size),
                None => small,
            }
        };
        // Black and white's adjacency map covers the whole frame, as Texture and Clarity's and Dehaze's do.
        let density = match tonality_engine::needs_density_map(&packed.uniform) {
            true => Some(kit.develop.density_map(
                &kit.gpu,
                &small_whole(),
                frame,
                &packed.uniform,
                &packed.lut,
                &export::masks_for(&packed, &mask_textures, [0.0; 4], None, None),
            )?),
            false => None,
        };
        let local = tonality_engine::needs_local_map(&packed.uniform)
            .then(|| kit.develop.local_map(&kit.gpu, &small_whole(), frame));
        let haze = tonality_engine::needs_haze_map(&packed.uniform).then(|| {
            kit.develop
                .haze_map(&kit.gpu, &small_whole(), frame, &packed.uniform)
        });
        // The depth map across the whole frame's source, before any tile is cut from it.
        let depth = depth::in_frame(kit, rendering, edit, depth, &whole, flip);
        Ok(Self {
            kit,
            edit,
            rendering,
            pixels,
            flip,
            frame,
            noise: photo.noise,
            settings: export::detail_settings(edit),
            packed,
            mask_textures,
            look,
            slide,
            density,
            local,
            haze,
            depth,
            most: MOST.min(photo.full.map_or(u32::MAX, |f| f.edge)),
        })
    }

    /// The picture's size, upright, before the edit's crop and geometry.
    pub fn picture_size(&self) -> [u32; 2] {
        export::oriented_size(self.frame, self.flip)
    }

    fn geometry(&self) -> Option<&tonality_color::geometry::Geometry> {
        self.edit.geometry.as_ref().filter(|g| !g.is_identity())
    }

    /// The output's size: the picture's, or what the edit's crop and geometry make of it.
    pub fn output_size(&self) -> [u32; 2] {
        match self.geometry() {
            Some(g) => tonality_color::geometry::output_size(g, self.picture_size()),
            None => self.picture_size(),
        }
    }

    /// A rectangle of the source's pixels (unoriented), developed as export develops it: denoised, sharpened,
    /// lens-corrected, hazed and blurred by distance where the edit does, through the masks.
    fn develop_rect(&self, ux: u32, uy: u32, uw: u32, uh: u32) -> Result<Vec<f32>> {
        let (kit, edit, rendering) = (self.kit, self.edit, self.rendering);
        let [sw, sh] = self.frame;
        let m = self.settings.margin();
        // The detail pass's mask layers, for a region of the source starting at `(x, y)`.
        let layer_masks = |x: u32, y: u32| tonality_engine::detail::DetailMasks {
            textures: self.mask_textures.iter().map(Option::as_ref).collect(),
            frame: [x as f32, y as f32, sw as f32, sh as f32],
        };
        let tile = match rendering.lens_params(edit, [sw, sh], [ux as f64, uy as f64], [0.0; 2]) {
            // The tile reads a region of the source the lens decides: find it, cut it with the detail filters'
            // margin and the bicubic read's reach around it, denoise and sharpen that, then correct it into the
            // tile — the order export uses, on less of the image.
            Some(frame) => {
                let (x0, y0, x1, y1) =
                    tonality_color::lens::source_bounds(&frame, (ux, uy, uw, uh));
                let reach = m as f64 + 3.0;
                let cx = (x0.floor() - reach).clamp(0.0, (sw - 1) as f64) as u32;
                let cy = (y0.floor() - reach).clamp(0.0, (sh - 1) as f64) as u32;
                let cw = ((x1.ceil() + reach).clamp(1.0, sw as f64) as u32).max(cx + 1) - cx;
                let ch = ((y1.ceil() + reach).clamp(1.0, sh as f64) as u32).max(cy + 1) - cy;
                let region = self.pixels.crop(kit, cx, cy, cw, ch)?;
                let region = kit.detail.apply(
                    &kit.gpu,
                    region,
                    &self.noise,
                    &self.settings,
                    Some(&layer_masks(cx, cy)),
                );
                let params = rendering
                    .lens_params(
                        edit,
                        [sw, sh],
                        [ux as f64, uy as f64],
                        [cx as f64, cy as f64],
                    )
                    .unwrap_or(frame);
                kit.lens.apply(&kit.gpu, &region, &params, [uw, uh])
            }
            // Denoised and sharpened with the filters' margin, which is then cut.
            None => {
                let (cx, cy) = (ux.saturating_sub(m), uy.saturating_sub(m));
                let (cw, ch) = ((ux + uw + m).min(sw) - cx, (uy + uh + m).min(sh) - cy);
                let tile = self.pixels.crop(kit, cx, cy, cw, ch)?;
                let tile = kit.detail.apply(
                    &kit.gpu,
                    tile,
                    &self.noise,
                    &self.settings,
                    Some(&layer_masks(cx, cy)),
                );
                kit.detail.crop(&kit.gpu, &tile, ux - cx, uy - cy, uw, uh)
            }
        };
        let tile = depth::effects(kit, edit, self.depth.as_ref(), tile, [sw, sh], [ux, uy]);
        let masks = tonality_engine::Masks {
            density: self.density.as_ref(),
            local: self.local.as_ref(),
            haze: self.haze.as_ref().map(|(m, a)| (m, a)),
            ..export::masks_for(
                &self.packed,
                &self.mask_textures,
                [ux as f32, uy as f32, sw as f32, sh as f32],
                self.look.as_ref(),
                self.slide.as_ref(),
            )
        };
        let developed = kit.develop.render(
            &kit.gpu,
            &tile,
            &self.packed.uniform,
            &self.packed.lut,
            &masks,
        )?;
        Ok(tonality_engine::read_rgba16(&kit.gpu, &developed)?.data)
    }

    /// A rectangle of the picture (upright pixels, before the edit's crop and geometry), developed.
    pub fn region(&self, ox: u32, oy: u32, tw: u32, th: u32) -> Result<RgbaF32> {
        let [sw, sh] = self.frame;
        // Same rectangle in the source's (unoriented) pixels.
        let (ux, uy, uw, uh) = tonality_engine::source_rect(self.flip, sw, sh, (ox, oy, tw, th));
        let data = depth::with_reach(
            self.edit,
            self.depth.as_ref(),
            [sw, sh],
            (ux, uy, uw, uh),
            |x, y, w, h| self.develop_rect(x, y, w, h),
        )?;
        Ok(RgbaF32 {
            width: uw,
            height: uh,
            data,
        }
        .oriented(self.flip))
    }

    /// A rectangle of the output, developed: of the picture, or with a crop or geometry of what they make of it,
    /// the part of the picture the rectangle reads developed and then warped into it as export warps the whole.
    pub fn output(&self, x: u32, y: u32, w: u32, h: u32) -> Result<RgbaF32> {
        let Some(g) = self.geometry() else {
            return self.region(x, y, w, h);
        };
        let kit = self.kit;
        let [ow, oh] = self.picture_size();
        let frame_out = tonality_color::geometry::output_size(g, [ow, oh]);
        let (x0, y0, x1, y1) =
            tonality_color::geometry::warp_bounds(g, [ow, oh], 0, frame_out, (x, y, w, h));
        let rx = (x0.floor() - 2.0).clamp(0.0, (ow - 1) as f64) as u32;
        let ry = (y0.floor() - 2.0).clamp(0.0, (oh - 1) as f64) as u32;
        let rw = ((x1.ceil() + 2.0).clamp(1.0, ow as f64) as u32).max(rx + 1) - rx;
        let rh = ((y1.ceil() + 2.0).clamp(1.0, oh as f64) as u32).max(ry + 1) - ry;
        if rw.max(rh) > self.most && w.max(h) > 1 {
            let mut whole = RgbaF32 {
                width: w,
                height: h,
                data: vec![0.0; w as usize * h as usize * 4],
            };
            let halves = if w >= h {
                [(0, 0, w / 2, h), (w / 2, 0, w - w / 2, h)]
            } else {
                [(0, 0, w, h / 2), (0, h / 2, w, h - h / 2)]
            };
            for (hx, hy, hw, hh) in halves {
                let half = self.output(x + hx, y + hy, hw, hh)?;
                for row in 0..hh as usize {
                    let to = ((hy as usize + row) * w as usize + hx as usize) * 4;
                    let from = row * hw as usize * 4;
                    whole.data[to..to + hw as usize * 4]
                        .copy_from_slice(&half.data[from..from + hw as usize * 4]);
                }
            }
            return Ok(whole);
        }
        let picture = tonality_engine::upload_rgba16(&kit.gpu, &self.region(rx, ry, rw, rh)?);
        let params = tonality_color::geometry::warp_params(
            g,
            [ow, oh],
            0,
            frame_out,
            [x as f64, y as f64],
            [w, h],
            [rx as f64, ry as f64],
        );
        tonality_engine::read_rgba16(&kit.gpu, &kit.warp.apply(&kit.gpu, &picture, &params))
    }
}
