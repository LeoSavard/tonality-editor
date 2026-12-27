// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! GPU ingest: raw mosaic → black level → highlight reconstruction (vkdt pyramid) → demosaic (RCD for Bayer,
//! 3×3 binning for X-Trans proxies) → clip coverage → downsampled RGBA16F proxy, camera-native linear RGB.

use anyhow::{Context, Result, bail, ensure};
use tonality_uniform::Uniform;
use wgpu::util::DeviceExt;

use crate::compute::{B, Kernel, Res, texture, view};
use crate::{Gpu, RgbaF32};

/// The ingest passes' uniform (224 bytes). Its WGSL declaration,
/// `shaders/uniforms/ingest_params.wgsl`, is generated from this struct (`tonality-uniform`); the
/// `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct IngestParams {
    /// Size of the texture being read.
    pub in_size: [u32; 2],
    /// Size of the texture being written.
    pub out_size: [u32; 2],
    /// Raw black level per CFA colour index (R, G, B, G2).
    pub black: [f32; 4],
    /// As-shot white balance multipliers, green = 1.
    pub wb: [f32; 4],
    /// Raw saturation level.
    pub white: f32,
    /// Normalized clipping threshold.
    pub clip: f32,
    /// Highlight desaturation.
    pub desat: f32,
    /// Was vkdt's `soft`; the fill no longer blends measured pixels.
    pub _unused: f32,
    /// 0 = Bayer cropped to RGGB, 1 = X-Trans cropped to the vkdt block phase.
    pub sensor: u32,
    pub _p: [u32; 3],
    /// 6×6 CFA colour indices, row-major.
    pub pattern: [[u32; 4]; 9],
}

/// A raw mosaic as the engine needs it (see `tonality_raw::Mosaic`).
pub struct MosaicInput<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u16],
    pub black: [f32; 4],
    pub white: f32,
    /// Colour index (0 R, 1 G, 2 B, 3 G2) of `(row % period, col % period)`.
    pub pattern: [[u8; 6]; 6],
    pub period: u32,
    /// The picture within the mosaic, `[x, y, width, height]` (a DNG's `DefaultCrop`, `tonality_raw::Mosaic::crop`):
    /// the demosaic runs on the whole mosaic, which gives the pixels at the crop's edge their neighbours, and keeps
    /// this. `None` keeps everything.
    pub crop: Option<[u32; 4]>,
}

/// A mosaic already on the GPU, as a video frame's is once unpacked there, cropped to the phase the shaders expect
/// (`phase` finds it at (0, 0)).
pub struct MosaicTexture<'a> {
    /// One sensel in each texel: `R16Uint` or `R32Uint`, with `TEXTURE_BINDING`.
    pub texture: &'a wgpu::Texture,
    pub black: [f32; 4],
    pub white: f32,
    /// Colour index (0 R, 1 G, 2 B, 3 G2) of `(row % period, col % period)`, from the texture's (0, 0).
    pub pattern: [[u8; 6]; 6],
    pub period: u32,
}

use wgpu::TextureFormat as F;

pub struct Ingest {
    normalize: Kernel,
    half: Kernel,
    reduce: Kernel,
    assemble: Kernel,
    doub: Kernel,
    rcd_conv: Kernel,
    rcd_green: Kernel,
    rcd_diag: Kernel,
    rcd_final: Kernel,
    xtrans_bin: Kernel,
    downsample: Kernel,
    resample: Kernel,
}

/// The textures `Ingest::encode_demosaic`'s passes write, kept from one frame to the next. A frame's passes ask
/// for the same textures in the same order as the frame before, and each pass writes every texel of its own, so
/// nothing of an earlier frame is read. Making them anew for each frame cost a 4224 × 2240 video frame more time
/// than its passes took on the GPU: some thirty textures, 600 MB, made, cleared and dropped.
#[derive(Default)]
pub struct Scratch {
    textures: Vec<wgpu::Texture>,
    next: usize,
}

impl Scratch {
    /// The next texture of a frame: the one the frame before had at this place, if it is of this size and format.
    fn texture(&mut self, gpu: &Gpu, w: u32, h: u32, format: F) -> wgpu::Texture {
        let kept = self
            .textures
            .get(self.next)
            .filter(|t| (t.width(), t.height(), t.format()) == (w, h, format));
        let t = match kept {
            Some(t) => t.clone(),
            None => {
                self.textures.truncate(self.next);
                self.textures.push(texture(gpu, w, h, format));
                self.textures[self.next].clone()
            }
        };
        self.next += 1;
        t
    }
}

/// Crop offsets that put the mosaic on the phase the shaders expect, and the resulting crop size.
/// `IngestParams::clip` for a mosaic: `tonality_color::levels::ingest_clip` from the brightest sample and each
/// CFA colour's top of range. `web/src/lib/gpu/levels.ts` is the browser's copy.
fn clip_level(m: &MosaicInput) -> f32 {
    tonality_color::levels::mosaic_clip(
        m.data,
        m.width as usize,
        &m.pattern,
        m.period,
        m.black,
        m.white,
    )
}

/// The part of the demosaic's output that is the crop, `[x, y, width, height]` in that output, or `None` for all of
/// it. The output starts at the mosaic's `offset` (the phase crop) and has one pixel per `scale` × `scale` block of
/// the mosaic (3 for an X-Trans proxy), so the crop keeps the output pixels whose block lies inside it.
fn crop_region(
    crop: Option<[u32; 4]>,
    offset: [u32; 2],
    scale: u32,
    out: [u32; 2],
) -> Option<[u32; 4]> {
    let [x, y, w, h] = crop?;
    let first = |c: u32, i: usize| c.saturating_sub(offset[i]).div_ceil(scale);
    let end = |c: u32, i: usize| (c.saturating_sub(offset[i]) / scale).min(out[i]);
    let (x0, y0, x1, y1) = (first(x, 0), first(y, 1), end(x + w, 0), end(y + h, 1));
    let region = [x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0)];
    (region[2] > 0 && region[3] > 0 && region != [0, 0, out[0], out[1]]).then_some(region)
}

fn phase(
    width: u32,
    height: u32,
    pattern: &[[u8; 6]; 6],
    period: u32,
) -> Result<(u32, u32, u32, u32, u32)> {
    let colour = |y: u32, x: u32| match pattern[(y % period) as usize][(x % period) as usize] {
        3 => 1,
        c => c,
    };
    if period == 2 {
        for (oy, ox) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            if colour(oy, ox) == 0
                && colour(oy, ox + 1) == 1
                && colour(oy + 1, ox) == 1
                && colour(oy + 1, ox + 1) == 2
            {
                let (w, h) = ((width - ox) / 2 * 2, (height - oy) / 2 * 2);
                return Ok((ox, oy, w, h, 0));
            }
        }
        bail!("unsupported Bayer layout");
    }
    // X-Trans: greens at the corners and centre of each 3×3 block, blue at (x 0, y 1) on even blocks.
    for oy in 0..6 {
        for ox in 0..6 {
            let g = |x: u32, y: u32| colour(oy + y, ox + x) == 1;
            let ok_block = |bx: u32, by: u32| {
                let (x0, y0) = (bx * 3, by * 3);
                let greens = g(x0, y0)
                    && g(x0 + 2, y0)
                    && g(x0 + 1, y0 + 1)
                    && g(x0, y0 + 2)
                    && g(x0 + 2, y0 + 2);
                let even = (bx + by).is_multiple_of(2);
                let (edge_v, edge_h) = if even { (2, 0) } else { (0, 2) };
                greens
                    && colour(oy + y0 + 1, ox + x0) == edge_v
                    && colour(oy + y0 + 1, ox + x0 + 2) == edge_v
                    && colour(oy + y0, ox + x0 + 1) == edge_h
                    && colour(oy + y0 + 2, ox + x0 + 1) == edge_h
            };
            if ok_block(0, 0) && ok_block(1, 0) && ok_block(0, 1) && ok_block(1, 1) {
                let (w, h) = ((width - ox) / 3 * 3, (height - oy) / 3 * 3);
                return Ok((ox, oy, w, h, 1));
            }
        }
    }
    bail!("unsupported X-Trans layout")
}

impl Ingest {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let k =
            |entry: &str, b: &[B]| Kernel::new(gpu, entry, b).with_context(|| entry.to_string());
        Ok(Self {
            normalize: k(
                "ingest/normalize.wgsl",
                &[B::Uniform, B::TexU, B::Store(F::R32Float)],
            )?,
            half: k(
                "ingest/hilite_half.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba32Float)],
            )?,
            reduce: k(
                "ingest/hilite_reduce.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba32Float)],
            )?,
            assemble: k(
                "ingest/hilite_assemble.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Store(F::Rgba32Float)],
            )?,
            doub: k(
                "ingest/hilite_doub.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Store(F::R32Float)],
            )?,
            rcd_conv: k(
                "ingest/rcd_conv.wgsl",
                &[
                    B::Uniform,
                    B::Tex,
                    B::Store(F::R32Float),
                    B::Store(F::R32Float),
                    B::Store(F::R32Float),
                ],
            )?,
            rcd_green: k(
                "ingest/rcd_green.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Tex, B::Store(F::R32Float)],
            )?,
            rcd_diag: k(
                "ingest/rcd_rb_diag.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Tex, B::Store(F::Rgba32Float)],
            )?,
            rcd_final: k(
                "ingest/rcd_rb_green.wgsl",
                &[
                    B::Uniform,
                    B::Tex,
                    B::Tex,
                    B::Tex,
                    B::Tex,
                    B::Store(F::Rgba16Float),
                ],
            )?,
            xtrans_bin: k(
                "ingest/xtrans_bin.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Store(F::Rgba16Float)],
            )?,
            downsample: k(
                "ingest/downsample.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba16Float)],
            )?,
            resample: k(
                "ingest/resample.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba16Float)],
            )?,
        })
    }

    /// Develop the mosaic to camera-native linear RGB and return a proxy whose long edge is at most `long_edge`
    /// (never upscaled). Orientation is not applied.
    pub fn proxy(
        &self,
        gpu: &Gpu,
        m: &MosaicInput,
        wb: [f32; 3],
        long_edge: u32,
    ) -> Result<RgbaF32> {
        let rgb = self.demosaic(gpu, m, wb, false)?;
        self.downsample_and_read(gpu, rgb, long_edge)
    }

    /// Full demosaic to an RGBA16F texture: camera-native linear RGB, alpha = clip coverage, at the clip level this
    /// photo's samples give (`clip_level`), cropped to `m.crop`.
    /// `full_xtrans` is reserved for the full-resolution X-Trans path; today X-Trans is binned 3×3.
    pub fn demosaic(
        &self,
        gpu: &Gpu,
        m: &MosaicInput,
        wb: [f32; 3],
        full_xtrans: bool,
    ) -> Result<wgpu::Texture> {
        let _ = full_xtrans;
        self.demosaic_at(gpu, m, wb, clip_level(m))
    }

    /// `demosaic` at the clip level `clip` (`IngestParams::clip`) and not the one this photo's samples give:
    /// frames merged into one picture share a level (a panorama's, `tonality_merge::stitch`), as a video's do.
    pub fn demosaic_at(
        &self,
        gpu: &Gpu,
        m: &MosaicInput,
        wb: [f32; 3],
        clip: f32,
    ) -> Result<wgpu::Texture> {
        let (ox, oy, w, h, sensor) = phase(m.width, m.height, &m.pattern, m.period)?;
        let p = m.period as usize;
        let pattern = std::array::from_fn(|y| {
            std::array::from_fn(|x| m.pattern[(y + oy as usize) % p][(x + ox as usize) % p])
        });

        // Upload the cropped mosaic.
        let mut cropped = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let row = ((y + oy) * m.width + ox) as usize;
            cropped.extend_from_slice(&m.data[row..row + w as usize]);
        }
        let raw = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("mosaic"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: F::R16Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&cropped),
        );
        drop(cropped);
        let mosaic = MosaicTexture {
            texture: &raw,
            black: m.black,
            white: m.white,
            pattern,
            period: m.period,
        };
        let rgb = self.demosaic_texture(gpu, &mosaic, wb, clip)?;
        // The crop, now that every pixel in it was demosaiced with its neighbours.
        let scale = if sensor == 1 { 3 } else { 1 };
        Ok(
            match crop_region(m.crop, [ox, oy], scale, [rgb.width(), rgb.height()]) {
                Some([x, y, w, h]) => {
                    let out = texture(gpu, w, h, F::Rgba16Float);
                    let mut enc = gpu.device.create_command_encoder(&Default::default());
                    enc.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            origin: wgpu::Origin3d { x, y, z: 0 },
                            ..rgb.as_image_copy()
                        },
                        out.as_image_copy(),
                        wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                    );
                    gpu.queue.submit([enc.finish()]);
                    out
                }
                None => rgb,
            },
        )
    }

    /// `demosaic` from a mosaic already on the GPU, at the clip level `clip` (`IngestParams::clip`). A video's
    /// frames share one clip level, where a photo's is measured from its own samples, and a video frame's mosaic is
    /// made on the GPU: this takes both from the caller. The same passes as `demosaic`, which runs through it.
    pub fn demosaic_texture(
        &self,
        gpu: &Gpu,
        m: &MosaicTexture,
        wb: [f32; 3],
        clip: f32,
    ) -> Result<wgpu::Texture> {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let rgb = self.encode_demosaic(gpu, &mut enc, &mut Scratch::default(), m, wb, clip)?;
        gpu.queue.submit([enc.finish()]);
        Ok(rgb)
    }

    /// `demosaic_texture`'s passes added to `enc`, for the caller to submit, with their textures taken from
    /// `scratch`. A video gives every frame the same `scratch`: its frames then write the textures the first one
    /// made. The texture returned is one of them, and holds this frame until the next call's passes run.
    pub fn encode_demosaic(
        &self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        scratch: &mut Scratch,
        m: &MosaicTexture,
        wb: [f32; 3],
        clip: f32,
    ) -> Result<wgpu::Texture> {
        scratch.next = 0;
        let mut texture = |gpu: &Gpu, w: u32, h: u32, format: F| scratch.texture(gpu, w, h, format);
        let (ox, oy, w, h, sensor) =
            phase(m.texture.width(), m.texture.height(), &m.pattern, m.period)?;
        ensure!(
            (ox, oy) == (0, 0),
            "the mosaic texture is not cropped to the shaders' phase"
        );
        let mut pattern = [[0u32; 4]; 9];
        for i in 0..36u32 {
            let c = m.pattern[((i / 6) % m.period) as usize][((i % 6) % m.period) as usize];
            pattern[(i / 4) as usize][(i % 4) as usize] = c as u32;
        }
        let base = IngestParams {
            in_size: [w, h],
            out_size: [w, h],
            black: m.black,
            wb: [wb[0], wb[1], wb[2], wb[1]],
            white: m.white,
            clip,
            desat: tonality_color::ingest::DESATURATION as f32,
            _unused: 0.0,
            sensor,
            _p: [0; 3],
            pattern,
        };
        let with = |in_size: [u32; 2], out_size: [u32; 2]| IngestParams {
            in_size,
            out_size,
            ..base
        };

        let norm = texture(gpu, w, h, F::R32Float);
        self.normalize.run(
            gpu,
            enc,
            &base,
            base.out_size,
            &[Res::View(&view(m.texture)), Res::View(&view(&norm))],
        );

        // Highlight reconstruction pyramid.
        let block = if sensor == 1 { 3 } else { 2 };
        let (hw, hh) = (w / block, h / block);
        let half = texture(gpu, hw, hh, F::Rgba32Float);
        self.half.run(
            gpu,
            enc,
            &with([w, h], [hw, hh]),
            [hw, hh],
            &[Res::View(&view(&norm)), Res::View(&view(&half))],
        );
        let mut levels = vec![half];
        loop {
            let prev = levels.last().unwrap();
            let (pw, ph) = (prev.width(), prev.height());
            if pw <= 1 || ph <= 1 || levels.len() >= 15 {
                break;
            }
            let (cw, ch) = ((pw - 1) / 2 + 1, (ph - 1) / 2 + 1);
            let t = texture(gpu, cw, ch, F::Rgba32Float);
            self.reduce.run(
                gpu,
                enc,
                &with([pw, ph], [cw, ch]),
                [cw, ch],
                &[Res::View(&view(prev)), Res::View(&view(&t))],
            );
            levels.push(t);
        }
        let mut coarse = levels.pop().unwrap();
        while let Some(fine) = levels.pop() {
            let out = texture(gpu, fine.width(), fine.height(), F::Rgba32Float);
            self.assemble.run(
                gpu,
                enc,
                &with(
                    [coarse.width(), coarse.height()],
                    [fine.width(), fine.height()],
                ),
                [fine.width(), fine.height()],
                &[
                    Res::View(&view(&fine)),
                    Res::View(&view(&coarse)),
                    Res::View(&view(&out)),
                ],
            );
            coarse = out;
        }
        let cfa = texture(gpu, w, h, F::R32Float);
        self.doub.run(
            gpu,
            enc,
            &with([w, h], [hw, hh]),
            [hw, hh],
            &[
                Res::View(&view(&norm)),
                Res::View(&view(&coarse)),
                Res::View(&view(&cfa)),
            ],
        );
        // Diagnostic only, for `tonality-dev hilite` (docs/history/ROADMAP.md, "Highlight reconstruction"): keep the clipped
        // mosaic instead of the reconstructed one, which is the A/B that says whether something in a blown
        // area was invented here or was already in the picture. Never set in a deployment.
        let cfa = if std::env::var_os("TONALITY_NO_HILITE").is_some() {
            norm.clone()
        } else {
            cfa
        };

        // Demosaic.
        let rgb = if sensor == 0 {
            let (vh, pq, lp) = (
                texture(gpu, w, h, F::R32Float),
                texture(gpu, w, h, F::R32Float),
                texture(gpu, w, h, F::R32Float),
            );
            self.rcd_conv.run(
                gpu,
                enc,
                &base,
                base.out_size,
                &[
                    Res::View(&view(&cfa)),
                    Res::View(&view(&vh)),
                    Res::View(&view(&pq)),
                    Res::View(&view(&lp)),
                ],
            );
            let g = texture(gpu, w, h, F::R32Float);
            self.rcd_green.run(
                gpu,
                enc,
                &base,
                base.out_size,
                &[
                    Res::View(&view(&cfa)),
                    Res::View(&view(&vh)),
                    Res::View(&view(&lp)),
                    Res::View(&view(&g)),
                ],
            );
            let rb = texture(gpu, w, h, F::Rgba32Float);
            self.rcd_diag.run(
                gpu,
                enc,
                &base,
                base.out_size,
                &[
                    Res::View(&view(&cfa)),
                    Res::View(&view(&pq)),
                    Res::View(&view(&g)),
                    Res::View(&view(&rb)),
                ],
            );
            let out = texture(gpu, w, h, F::Rgba16Float);
            self.rcd_final.run(
                gpu,
                enc,
                &base,
                base.out_size,
                &[
                    Res::View(&view(&vh)),
                    Res::View(&view(&g)),
                    Res::View(&view(&rb)),
                    Res::View(&view(&norm)),
                    Res::View(&view(&out)),
                ],
            );
            out
        } else {
            let out = texture(gpu, hw, hh, F::Rgba16Float);
            self.xtrans_bin.run(
                gpu,
                enc,
                &with([w, h], [hw, hh]),
                [hw, hh],
                &[
                    Res::View(&view(&cfa)),
                    Res::View(&view(&norm)),
                    Res::View(&view(&out)),
                ],
            );
            out
        };
        Ok(rgb)
    }

    /// Box-reduce then bilinear-resample an RGBA16F texture to `long_edge`, and read it back.
    pub fn downsample_and_read(
        &self,
        gpu: &Gpu,
        rgb: wgpu::Texture,
        long_edge: u32,
    ) -> Result<RgbaF32> {
        crate::read_rgba16(gpu, &self.downsample(gpu, rgb, long_edge))
    }

    /// Box-reduce then bilinear-resample an RGBA16F texture to `long_edge` (never larger), kept on the GPU.
    pub fn downsample(&self, gpu: &Gpu, rgb: wgpu::Texture, long_edge: u32) -> wgpu::Texture {
        let (sw, sh) = (rgb.width(), rgb.height());
        let scale = (long_edge as f64 / sw.max(sh) as f64).min(1.0);
        let size = [
            ((sw as f64 * scale).round() as u32).max(1),
            ((sh as f64 * scale).round() as u32).max(1),
        ];
        self.downsample_to(gpu, rgb, size)
    }

    /// `downsample` to `size` exactly (no larger than the texture): a proxy of the size another decode gives.
    pub fn downsample_to(&self, gpu: &Gpu, rgb: wgpu::Texture, size: [u32; 2]) -> wgpu::Texture {
        let with = |in_size: [u32; 2], out_size: [u32; 2]| IngestParams {
            in_size,
            out_size,
            ..bytemuck::Zeroable::zeroed()
        };
        let [tw, th] = [
            size[0].clamp(1, rgb.width()),
            size[1].clamp(1, rgb.height()),
        ];
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let mut cur = rgb;
        while cur.width() >= tw * 2 && cur.height() >= th * 2 {
            let (nw, nh) = (cur.width().div_ceil(2), cur.height().div_ceil(2));
            let t = texture(gpu, nw, nh, F::Rgba16Float);
            self.downsample.run(
                gpu,
                &mut enc,
                &with([cur.width(), cur.height()], [nw, nh]),
                [nw, nh],
                &[Res::View(&view(&cur)), Res::View(&view(&t))],
            );
            cur = t;
        }
        if cur.width() != tw || cur.height() != th {
            cur = self.resample_into(gpu, &mut enc, &cur, [tw, th]);
        }
        gpu.queue.submit([enc.finish()]);
        cur
    }

    /// The chain's last pass alone: `src` resampled bilinearly to `size` (`shaders/ingest/resample.wgsl`), as
    /// `downsample_to` runs it after its halvings. `RgbaF32::resampled` is its twin on the CPU, held to it by
    /// `the_resample_is_its_cpu_twin`.
    pub fn resample_to(&self, gpu: &Gpu, src: &wgpu::Texture, size: [u32; 2]) -> wgpu::Texture {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let out = self.resample_into(gpu, &mut enc, src, size);
        gpu.queue.submit([enc.finish()]);
        out
    }

    fn resample_into(
        &self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        src: &wgpu::Texture,
        size: [u32; 2],
    ) -> wgpu::Texture {
        let params = IngestParams {
            in_size: [src.width(), src.height()],
            out_size: size,
            ..bytemuck::Zeroable::zeroed()
        };
        let t = texture(gpu, size[0], size[1], F::Rgba16Float);
        self.resample.run(
            gpu,
            enc,
            &params,
            size,
            &[Res::View(&view(src)), Res::View(&view(&t))],
        );
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The vkdt block phase `phase` looks for: greens on each 3×3 block's corners and centre, blue left and right of
    /// the centre on even blocks and red above and below it, swapped on odd ones.
    fn xtrans() -> [[u8; 6]; 6] {
        std::array::from_fn(|y| {
            std::array::from_fn(|x| {
                let (bx, by, i, j) = (x / 3, y / 3, x % 3, y % 3);
                let (side, cap) = if (bx + by) % 2 == 0 { (2, 0) } else { (0, 2) };
                match (i, j) {
                    (1, 1) => 1,
                    (1, _) => cap,
                    (_, 1) => side,
                    _ => 1,
                }
            })
        })
    }

    /// A proxy is the full-resolution demosaic the loupe and the worker's sessions hold, downsampled: the worker makes
    /// a proxy of a new size from an open session this way (`derive_full`) and must get the decode's pixels, to the
    /// bit, whatever `demosaic`'s last argument.
    #[test]
    fn a_proxy_is_the_full_demosaic_downsampled() {
        let Ok(gpu) = crate::test_gpu() else {
            eprintln!("skipped: no GPU");
            return;
        };
        let ing = Ingest::new(gpu).unwrap();
        let rggb = std::array::from_fn(|y| std::array::from_fn(|x| [[0, 1], [3, 2]][y % 2][x % 2]));
        let (width, height) = (301u32, 203u32);
        let data: Vec<u16> = (0..width * height)
            .map(|i| (64 + (i.wrapping_mul(2654435761) % 3900)) as u16)
            .collect();
        let m = MosaicInput {
            width,
            height,
            data: &data,
            black: [64.0; 4],
            white: 4000.0,
            pattern: rggb,
            period: 2,
            crop: None,
        };
        let wb = [2.0, 1.0, 1.5];
        let full = ing.demosaic(gpu, &m, wb, true).unwrap();
        for edge in [150, 97, 64] {
            let proxy = ing.proxy(gpu, &m, wb, edge).unwrap();
            let derived = ing.downsample_and_read(gpu, full.clone(), edge).unwrap();
            assert_eq!((proxy.width, proxy.height), (derived.width, derived.height));
            assert!(proxy.data == derived.data, "at {edge}, the same pixels");
        }
    }

    /// The resample on the GPU is `RgbaF32::resampled` on the CPU: the same values, as the half floats the GPU stores
    /// (rounded toward zero, docs/PEER.md S-38), on whatever GPU runs this. The one thing left to a GPU is the last
    /// bit of a single-precision multiply-add (fused or not): where the CPU's result sits within a few of its last
    /// bits of a half's edge, that bit can take the GPU's store across it. Such a value may differ by one half step
    /// and no more, must be that close to the edge, and must be rare. At the picture's own size the fractions are
    /// all zero and the two agree to the bit.
    #[test]
    fn the_resample_is_its_cpu_twin() {
        let Ok(gpu) = crate::test_gpu() else {
            eprintln!("skipped: no GPU");
            return;
        };
        let ing = Ingest::new(gpu).unwrap();
        let (w, h) = (157u32, 103u32);
        // Values a half holds exactly, as the texture does, laid out as a picture is: light that falls smoothly
        // from 16× the clip to the dark over the frame, with a sensor's grain on it, a hard edge, and a strip
        // just below zero as the demosaic leaves beside an edge. (Values drawn at random, with neighbours of
        // opposite sign, would cancel in the blend and make a last bit of single precision look like hundreds.)
        let data: Vec<f32> = (0..w * h * 4)
            .map(|i| {
                let (p, c) = (i / 4, i % 4);
                let (x, y) = ((p % w) as f32 / w as f32, (p / w) as f32 / h as f32);
                let hash = i.wrapping_mul(2654435761);
                let grain = ((hash >> 8) % 1000) as f32 / 1000.0 - 0.5;
                let light = 16.0
                    * 2f32.powf(-17.0 * (0.6 * x + 0.4 * y))
                    * [1.0, 0.8, 0.6, 0.5][c as usize];
                let v = if y > 0.9 && x < 0.3 {
                    -0.01 * x * (1.0 + 0.1 * grain)
                } else if x > 0.7 && y < 0.5 {
                    light * 0.1 * (1.0 + 0.05 * grain)
                } else {
                    light * (1.0 + 0.05 * grain)
                };
                half::f16::from_f32(v).to_f32()
            })
            .collect();
        let src = RgbaF32 {
            width: w,
            height: h,
            data,
        };
        let tex = crate::upload_rgba16(gpu, &src);
        let toward_zero = |v: f32| -> f32 {
            let n = half::f16::from_f32(v);
            if n.to_f32().abs() > v.abs() {
                half::f16::from_bits(n.to_bits() - 1).to_f32()
            } else {
                n.to_f32()
            }
        };
        let ulp = |v: f32| f32::from_bits(v.abs().to_bits() + 1) - v.abs();
        for size in [[150, 98], [97, 64], [156, 103], [157, 103], [1, 1]] {
            let got = crate::read_rgba16(gpu, &ing.resample_to(gpu, &tex, size)).unwrap();
            let want = src.resampled(size[0], size[1]);
            assert_eq!((got.width, got.height), (size[0], size[1]));
            let mut on_an_edge = 0;
            for (i, (&g, &v)) in got.data.iter().zip(&want.data).enumerate() {
                let t = toward_zero(v);
                if g.to_bits() == t.to_bits() {
                    continue;
                }
                let (gh, th) = (half::f16::from_f32(g), half::f16::from_f32(t));
                let one_step = (gh.to_bits() as i32 - th.to_bits() as i32).abs() == 1
                    && g.is_sign_negative() == t.is_sign_negative();
                // The edge between them: `g` when the GPU went past it, `t` when it stopped short of it.
                let edge = if g.abs() > t.abs() { g } else { t };
                assert!(
                    one_step && (v - edge).abs() <= 8.0 * ulp(v),
                    "{size:?}, value {i}: the GPU stored {g} ({:#06x}), the CPU computed {v} (stored {t}, {:#06x})",
                    gh.to_bits(),
                    th.to_bits()
                );
                on_an_edge += 1;
            }
            eprintln!(
                "{size:?}: {on_an_edge} of {} values on a half's edge",
                got.data.len()
            );
            if size == [w, h] {
                assert_eq!(
                    on_an_edge, 0,
                    "at the picture's own size, every fraction is zero"
                );
            }
            assert!(
                on_an_edge * 1000 <= got.data.len(),
                "{size:?}: {on_an_edge} values of {} moved by a half step",
                got.data.len()
            );
        }
    }

    /// A mosaic already on the GPU, cropped by the caller, at the clip level `demosaic` measures, develops to the
    /// same pixels as `demosaic` gives, to the bit: from `R16Uint`, and from `R32Uint` as a mosaic unpacked on the GPU
    /// is. On layouts `demosaic` has to crop (GRBG at an odd size, and X-Trans off its block phase). A texture off the
    /// shaders' phase is refused.
    #[test]
    fn a_mosaic_on_the_gpu_develops_as_one_uploaded() {
        let Ok(gpu) = crate::test_gpu() else {
            eprintln!("skipped: no GPU");
            return;
        };
        let ing = Ingest::new(gpu).unwrap();
        let grbg = std::array::from_fn(|y| std::array::from_fn(|x| [[1, 0], [2, 3]][y % 2][x % 2]));
        let x = xtrans();
        let xtrans_off =
            std::array::from_fn(|y| std::array::from_fn(|c| x[(y + 2) % 6][(c + 1) % 6]));
        for (name, pattern, period) in [("Bayer", grbg, 2), ("X-Trans", xtrans_off, 6)] {
            let (width, height, black, white) = (133u32, 101u32, 64.0f32, 4000.0f32);
            // A ramp that blows out at one corner, with a little noise, so that the highlights are rebuilt.
            let data: Vec<u16> = (0..width * height)
                .map(|i| {
                    let (x, y) = (i % width, i / width);
                    let hash = (i.wrapping_mul(2654435761) % 1000) as f32 / 1000.0;
                    let level =
                        (1.3 * (x + y) as f32 / (width + height) as f32 + 0.05 * hash).min(1.0);
                    (black + (white - black) * level).round() as u16
                })
                .collect();
            let m = MosaicInput {
                width,
                height,
                data: &data,
                black: [black; 4],
                white,
                pattern,
                period,
                crop: None,
            };
            let wb = [2.0, 1.0, 1.5];
            let want = crate::read_rgba16(gpu, &ing.demosaic(gpu, &m, wb, false).unwrap()).unwrap();

            let (ox, oy, w, h, _) = phase(width, height, &pattern, period).unwrap();
            let p = period as usize;
            let cropped_pattern = std::array::from_fn(|y| {
                std::array::from_fn(|x| pattern[(y + oy as usize) % p][(x + ox as usize) % p])
            });
            let cropped: Vec<u16> = (0..h)
                .flat_map(|y| {
                    let row = ((y + oy) * width + ox) as usize;
                    data[row..row + w as usize].iter().copied()
                })
                .collect();
            let wide: Vec<u32> = cropped.iter().map(|&v| v as u32).collect();
            for (format, bytes) in [
                (F::R16Uint, bytemuck::cast_slice::<u16, u8>(&cropped)),
                (F::R32Uint, bytemuck::cast_slice::<u32, u8>(&wide)),
            ] {
                let texture = gpu.device.create_texture_with_data(
                    &gpu.queue,
                    &wgpu::TextureDescriptor {
                        label: Some("mosaic"),
                        size: wgpu::Extent3d {
                            width: w,
                            height: h,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    wgpu::util::TextureDataOrder::LayerMajor,
                    bytes,
                );
                let mut mosaic = MosaicTexture {
                    texture: &texture,
                    black: m.black,
                    white,
                    pattern: cropped_pattern,
                    period,
                };
                let out = ing
                    .demosaic_texture(gpu, &mosaic, wb, clip_level(&m))
                    .unwrap();
                let got = crate::read_rgba16(gpu, &out).unwrap();
                assert_eq!(
                    (got.width, got.height),
                    (want.width, want.height),
                    "{name} {format:?}"
                );
                assert!(
                    got.data
                        .iter()
                        .map(|v| v.to_bits())
                        .eq(want.data.iter().map(|v| v.to_bits())),
                    "{name} {format:?}: the pixels differ"
                );
                mosaic.pattern = pattern;
                assert!(
                    ing.demosaic_texture(gpu, &mosaic, wb, 0.98).is_err(),
                    "{name}: a texture off the phase was taken"
                );
            }
        }
    }

    /// D14: half a frame blown, beside a measured half with no blue in it at all. Before, the fill's ratios
    /// against the estimate's empty blue multiplied level by level until `exp` overflowed and NaN covered the
    /// frame. Every value must now be finite and bounded (16× clip on the mosaic, which the demosaic overshoots
    /// by up to half again on the step between the halves), the blown half no darker than what the sensor
    /// recorded there, and the measured half left exactly as it was. On Bayer and on X-Trans.
    #[test]
    fn highlight_fill_stays_bounded_beside_a_channel_the_estimate_lacks() {
        let Ok(gpu) = crate::test_gpu() else {
            eprintln!("skipped: no GPU");
            return;
        };
        let ing = Ingest::new(gpu).unwrap();
        let bayer = std::array::from_fn(|y| {
            std::array::from_fn(|x| match (y % 2, x % 2) {
                (0, 0) => 0,
                (1, 1) => 2,
                (0, _) => 1,
                _ => 3,
            })
        });
        for (name, pattern, period) in [("Bayer", bayer, 2), ("X-Trans", xtrans(), 6)] {
            let (w, h) = (288u32, 288u32);
            let white = 4000.0;
            let data: Vec<u16> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let c = pattern[(y % period) as usize][(x % period) as usize];
                    match (y < h / 2, c) {
                        (true, _) => white as u16,
                        (false, 2) => 0,
                        (false, _) => 1200,
                    }
                })
                .collect();
            let m = MosaicInput {
                width: w,
                height: h,
                data: &data,
                black: [0.0; 4],
                white,
                pattern,
                period,
                crop: None,
            };
            let out = ing.demosaic(gpu, &m, [2.0, 1.0, 1.5], false).unwrap();
            let img = crate::read_rgba16(gpu, &out).unwrap();
            let (ow, oh) = (img.width, img.height);
            let edge = ow / 32;
            for (i, p) in img.data.chunks(4).enumerate() {
                let (x, y) = (i as u32 % ow, i as u32 / ow);
                assert!(
                    p[..3].iter().all(|v| v.is_finite() && *v <= 32.0),
                    "{name} ({x}, {y}): {p:?}"
                );
                let inside = (edge..ow - edge).contains(&x);
                if inside && (edge..oh / 2 - edge).contains(&y) {
                    assert!(
                        p[..3].iter().all(|v| *v >= 0.99),
                        "{name} blown ({x}, {y}): {p:?}"
                    );
                }
                if inside && (oh / 2 + edge..oh - edge).contains(&y) {
                    let want = [0.3, 0.3, 0.0];
                    assert!(
                        (0..3).all(|c| (p[c] - want[c]).abs() < 1e-3),
                        "{name} measured ({x}, {y}): {p:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn finds_rggb_phase_for_every_bayer_layout() {
        // GRBG: R sits at row 0, column 1.
        let data = vec![0u16; 16];
        let m = MosaicInput {
            width: 4,
            height: 4,
            data: &data,
            black: [0.0; 4],
            white: 1.0,
            pattern: [
                [1, 0, 1, 0, 1, 0],
                [2, 3, 2, 3, 2, 3],
                [1, 0, 1, 0, 1, 0],
                [2, 3, 2, 3, 2, 3],
                [1, 0, 1, 0, 1, 0],
                [2, 3, 2, 3, 2, 3],
            ],
            period: 2,
            crop: None,
        };
        let (ox, oy, w, h, sensor) = phase(m.width, m.height, &m.pattern, m.period).unwrap();
        assert_eq!((ox, oy, w, h, sensor), (1, 0, 2, 4, 0));
    }

    /// The clip level of a synthetic RGGB frame whose greens stop short of declared, and of the same frame
    /// reaching declared everywhere. `web/scripts/levels-check.mjs` builds the same frames and asserts the
    /// same numbers for the browser's copy (`web/src/lib/gpu/levels.ts`).
    #[test]
    fn clip_level_matches_the_browser() {
        let mosaic = |green_ceiling: f32| {
            let (w, h, black, white) = (512u32, 512u32, 512.0f32, 16383.0f32);
            let data: Vec<u16> = (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let hash = (i.wrapping_mul(2654435761) % 1000) as f64 / 1000.0;
                    let level = black as f64
                        + (white - black) as f64
                            * (1.2 * ((x + y) as f64 / (w + h) as f64 + 0.1 * hash)).min(1.0);
                    let green = (x + y) % 2 == 1;
                    (if green {
                        level.min(green_ceiling as f64)
                    } else {
                        level
                    })
                    .round() as u16
                })
                .collect();
            (data, w, h, black, white)
        };
        let clip = |green_ceiling: f32| {
            let (data, width, height, black, white) = mosaic(green_ceiling);
            let mut pattern = [[0u8; 6]; 6];
            for (r, row) in pattern.iter_mut().enumerate() {
                for (c, v) in row.iter_mut().enumerate() {
                    *v = [[0, 1], [3, 2]][r % 2][c % 2];
                }
            }
            clip_level(&MosaicInput {
                width,
                height,
                data: &data,
                black: [black; 4],
                white,
                pattern,
                period: 2,
                crop: None,
            })
        };
        assert_eq!(clip(16383.0), 0.98);
        assert_eq!(clip(15800.0), 0.943_632_84);
    }

    /// A DNG's `DefaultCrop` in the demosaic's output: a P30's (8, 8, 7280 × 5456 of 7296 × 5472) on a BGGR
    /// mosaic, whose output starts one pixel in (the RGGB phase), keeps exactly 7280 × 5456 from (7, 7).
    #[test]
    fn the_crop_lands_on_the_demosaic_output() {
        let out = [7294, 5470];
        assert_eq!(
            crop_region(Some([8, 8, 7280, 5456]), [1, 1], 1, out),
            Some([7, 7, 7280, 5456])
        );
        // No crop, and a crop that is the whole output, keep everything.
        assert_eq!(crop_region(None, [1, 1], 1, out), None);
        assert_eq!(crop_region(Some([1, 1, 7294, 5470]), [1, 1], 1, out), None);
        // A crop from the mosaic's corner loses the column and row the phase dropped, and no more.
        assert_eq!(
            crop_region(Some([0, 0, 7000, 5000]), [1, 1], 1, out),
            Some([0, 0, 6999, 4999])
        );
        // X-Trans proxies bin 3 × 3: an X100F's (16, 21, 6000 × 4000) with the block phase at (2, 0) keeps the
        // blocks wholly inside, 1,999 × 1,333 of them.
        assert_eq!(
            crop_region(Some([16, 21, 6000, 4000]), [2, 0], 3, [2015, 1346]),
            Some([5, 7, 1999, 1333])
        );
    }
}
