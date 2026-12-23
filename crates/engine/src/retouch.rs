// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! Retouch (DESIGN.md §15, "Retouch"): heal, clone and red-eye spots on the photo's camera-native linear light,
//! before the lens pass, in order — a spot can take from what an earlier one healed. Each spot runs
//! `client/retouch.wgsl` over its own box and the box is copied back, so the cost is the spots' area, not the
//! photo's. The browser runs the same pass (`web/src/lib/gpu/retouch.ts`).

use anyhow::Result;
use tonality_color::params::{Spot, SpotKind};
use tonality_uniform::Uniform;
use wgpu::TextureFormat as F;

use crate::Gpu;
use crate::compute::{B, Kernel, Res, texture, view};

/// One spot's uniform (64 bytes). Its WGSL declaration, `shaders/uniforms/retouch_params.wgsl`, is generated from
/// this struct (`tonality-uniform`); the `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct RetouchParams {
    /// The white balance's camera multipliers, for red eye's test; w unused.
    pub wb: [f32; 4],
    /// The spot's centre and its source's, in pixels.
    pub centre: [f32; 2],
    pub take_from: [f32; 2],
    /// Pixels.
    pub radius: f32,
    /// 0…1: the share of the radius the edge fades over.
    pub feather: f32,
    /// 0…1.
    pub opacity: f32,
    /// 0 heal, 1 clone, 2 red eye.
    pub kind: u32,
    /// The box this dispatch covers: its corner and size, in pixels.
    pub origin: [u32; 2],
    pub size: [u32; 2],
}

pub struct RetouchPass {
    spot: Kernel,
    sampler: wgpu::Sampler,
}

/// A spot in a texture's pixels, oriented as that texture is.
#[derive(Clone, Copy, Debug)]
pub struct PixelSpot {
    pub kind: SpotKind,
    pub at: [f32; 2],
    pub from: [f32; 2],
    pub radius: f32,
    pub feather: f32,
    pub opacity: f32,
}

impl PixelSpot {
    /// `s` in a texture `size` pixels across, its positions mapped by `place` (0…1 in the edit's frame → 0…1 in
    /// the texture's; the identity for an oriented texture).
    pub fn new(s: &Spot, size: [u32; 2], place: impl Fn([f64; 2]) -> [f64; 2]) -> Self {
        let px = |p: [f64; 2]| {
            let q = place(p);
            [
                (q[0] * size[0] as f64) as f32,
                (q[1] * size[1] as f64) as f32,
            ]
        };
        Self {
            kind: s.kind,
            at: px(s.at),
            from: px(s.from),
            radius: (s.radius.max(0.0) * size[0].max(size[1]) as f64) as f32,
            feather: (s.feather.clamp(0.0, 100.0) / 100.0) as f32,
            opacity: (s.opacity.clamp(0.0, 100.0) / 100.0) as f32,
        }
    }
}

impl PixelSpot {
    /// How far from its centre a spot reads and writes, in pixels: the spot, and for heal its edge samples (they
    /// read outside it, but only read). The same about where it takes from.
    pub fn reach(&self) -> f32 {
        self.radius * 1.12 + 2.0
    }

    /// The pass's uniform for this spot written over the box at `origin`, `size` pixels big.
    fn params(&self, wb: [f32; 3], origin: [u32; 2], size: [u32; 2]) -> RetouchParams {
        RetouchParams {
            wb: [wb[0], wb[1], wb[2], 0.0],
            centre: self.at,
            take_from: self.from,
            radius: self.radius.max(0.5),
            feather: self.feather,
            opacity: self.opacity,
            kind: match self.kind {
                SpotKind::Heal => 0,
                SpotKind::Clone => 1,
                SpotKind::RedEye => 2,
            },
            origin,
            size,
        }
    }
}

impl RetouchPass {
    /// One spot over `window`, a texture holding less than the picture: `s` is placed in the window's own pixels,
    /// and the window holds what the spot reads about its centre and about where it takes from (`PixelSpot::reach`
    /// around each; the two need not lie as they do in the picture). The box at `origin`, `size` pixels big, is
    /// written, in a texture as large as the window whose other pixels are not: how a spot is applied to a picture
    /// too large for one texture, from the parts of it the spot touches.
    pub fn spot(
        &self,
        gpu: &Gpu,
        window: &wgpu::Texture,
        s: &PixelSpot,
        origin: [u32; 2],
        size: [u32; 2],
        wb: [f32; 3],
    ) -> wgpu::Texture {
        let scratch = texture(gpu, window.width(), window.height(), F::Rgba16Float);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.spot.run(
            gpu,
            &mut enc,
            &s.params(wb, origin, size),
            size,
            &[
                Res::View(&view(window)),
                Res::Sampler(&self.sampler),
                Res::View(&view(&scratch)),
            ],
        );
        gpu.queue.submit([enc.finish()]);
        scratch
    }

    pub fn new(gpu: &Gpu) -> Result<Self> {
        Ok(Self {
            spot: Kernel::new(
                gpu,
                "client/retouch.wgsl",
                &[B::Uniform, B::TexF, B::Samp, B::Store(F::Rgba16Float)],
            )?,
            sampler: gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        })
    }

    /// A copy of `src` (RGBA16F) with `spots` applied in order.
    pub fn apply(
        &self,
        gpu: &Gpu,
        src: &wgpu::Texture,
        spots: &[PixelSpot],
        wb: [f32; 3],
    ) -> wgpu::Texture {
        let (w, h) = (src.width(), src.height());
        // The image as it stands (copied back into after each spot) and the scratch each spot writes.
        let image = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("retouched"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: F::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let scratch = texture(gpu, w, h, F::Rgba16Float);
        let all = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_texture(src.as_image_copy(), image.as_image_copy(), all);
        let (iv, sv) = (view(&image), view(&scratch));
        for s in spots {
            // The box: the spot, and for heal its edge samples' reach (they read outside it, but only read).
            let reach = s.reach();
            let x0 = (s.at[0] - reach).floor().clamp(0.0, w as f32) as u32;
            let y0 = (s.at[1] - reach).floor().clamp(0.0, h as f32) as u32;
            let x1 = (s.at[0] + reach).ceil().clamp(0.0, w as f32) as u32;
            let y1 = (s.at[1] + reach).ceil().clamp(0.0, h as f32) as u32;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let p = s.params(wb, [x0, y0], [x1 - x0, y1 - y0]);
            self.spot.run(
                gpu,
                &mut enc,
                &p,
                p.size,
                &[Res::View(&iv), Res::Sampler(&self.sampler), Res::View(&sv)],
            );
            let corner = wgpu::Origin3d { x: x0, y: y0, z: 0 };
            enc.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &scratch,
                    mip_level: 0,
                    origin: corner,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &image,
                    mip_level: 0,
                    origin: corner,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: x1 - x0,
                    height: y1 - y0,
                    depth_or_array_layers: 1,
                },
            );
        }
        gpu.queue.submit([enc.finish()]);
        image
    }
}

/// The proxy's log luminance (log2 of the channels' mean, at least 2⁻¹⁶·⁶), box-averaged by the whole number of
/// pixels that brings its long side to at most `edge`, the remainder left out: where a heal or clone looks for its
/// source (`choose_source`). The browser's `DevelopPass.proxyLuminance`, step for step — the sums kept in f32 as its
/// `Float32Array` keeps them — so both choose the same source. `px` gives the proxy's RGBA at a pixel.
pub fn source_luminance(
    width: u32,
    height: u32,
    edge: u32,
    px: impl Fn(u32, u32) -> [f32; 4],
) -> (Vec<f32>, [usize; 2]) {
    let k = width.max(height).div_ceil(edge.max(1)).max(1) as usize;
    let (w, h) = (width as usize / k, height as usize / k);
    let mut lum = vec![0f32; w * h];
    for y in 0..h * k {
        for x in 0..w * k {
            let p = px(x as u32, y as u32);
            let i = (y / k) * w + x / k;
            lum[i] = (lum[i] as f64 + (p[0] as f64 + p[1] as f64 + p[2] as f64)) as f32;
        }
    }
    let n = (3 * k * k) as f64;
    for v in &mut lum {
        *v = (*v as f64 / n).max(1e-5).log2() as f32;
    }
    (lum, [w, h])
}

/// Where a heal or clone at `p` (0…1 of the picture) with radius `r` (a share of the long edge) takes its patch from:
/// of the places 2.2, 2.8 and 3.6 radii away in 24 directions, inside the picture, the one whose surroundings — three
/// rings of 24 samples of `lum` (`source_luminance`, `size` its width and height) — are most like the target's, so
/// the edge the patch blends into is the same kind of surface. The browser's `chooseSource`
/// (`web/src/lib/editor/retouch.ts`) in the same order of operations, so with WebGPU and without the same source is
/// chosen; `editor.test.mjs` and the test below hold both to the same answers.
pub fn choose_source(lum: &[f32], size: [usize; 2], p: [f64; 2], r: f64) -> [f64; 2] {
    use std::f64::consts::PI;
    let (w, h) = (size[0] as f64, size[1] as f64);
    let long = w.max(h);
    // JavaScript's Math.round: halves go up.
    let round = |v: f64| (v + 0.5).floor();
    let at = |x: f64, y: f64| {
        let yi = round(y).max(0.0).min(h - 1.0) as usize;
        let xi = round(x).max(0.0).min(w - 1.0) as usize;
        lum[yi * size[0] + xi] as f64
    };
    let rings = |cx: f64, cy: f64| {
        let mut v = Vec::with_capacity(72);
        for k in [1.2, 1.45, 1.7] {
            for a in 0..24 {
                let t = (a as f64 / 24.0) * 2.0 * PI;
                v.push(at(cx + t.cos() * k * r * long, cy + t.sin() * k * r * long));
            }
        }
        v
    };
    let (tx, ty) = (p[0] * w, p[1] * h);
    let target = rings(tx, ty);
    let mut best = [p[0] + 2.5 * r * (long / w), p[1]];
    let mut best_score = f64::INFINITY;
    for d in [2.2, 2.8, 3.6] {
        for a in 0..24 {
            let t = (a as f64 / 24.0) * 2.0 * PI;
            let (cx, cy) = (tx + t.cos() * d * r * long, ty + t.sin() * d * r * long);
            let reach = 1.8 * r * long;
            if cx < reach || cy < reach || cx > w - reach || cy > h - reach {
                continue;
            }
            let c = rings(cx, cy);
            let score = c
                .iter()
                .zip(&target)
                .fold(0.0, |s, (v, t)| s + (v - t).abs())
                / c.len() as f64;
            if score < best_score {
                best_score = score;
                best = [cx / w, cy / h];
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    /// A synthetic luminance (whole steps of a tenth, so f32 holds it exactly in both languages) and the sources the
    /// browser's `chooseSource` picks on it, from `editor.test.mjs`: the port must pick the very same, bit for bit.
    #[test]
    fn the_source_chosen_is_the_browsers() {
        let (w, h) = (96usize, 64usize);
        let lum: Vec<f32> = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                ((x * x * 31 + y * 17 + x * y * 7) % 101) as f32 / 10.0
            })
            .collect();
        let cases = [
            ([0.5, 0.5], 0.03, [0.5, 0.33799999999999997]),
            ([0.25, 0.6], 0.05, [0.22152990503872272, 0.7593777613376963]),
            ([0.8, 0.3], 0.02, [0.8695466594928131, 0.27204754312892776]),
            ([0.1, 0.1], 0.04, [0.10000000000000002, 0.31600000000000006]),
        ];
        for (p, r, want) in cases {
            assert_eq!(
                choose_source(&lum, [w, h], p, r),
                want,
                "at {p:?}, radius {r}"
            );
        }
    }

    /// The luminance is the log of the mean of whole squares, the rest of the picture left out, and never below 2⁻¹⁶·⁶.
    #[test]
    fn the_luminance_averages_whole_squares() {
        // 5 × 3 to at most 2 a side: one square of 3, the mean of its channels' sums.
        let (lum, size) = source_luminance(5, 3, 2, |x, y| [x as f32, y as f32, 1.0, 0.0]);
        assert_eq!(size, [1, 1]);
        assert_eq!(lum, vec![((9.0 + 9.0 + 9.0) / 27.0f64).log2() as f32]);
        let (dark, _) = source_luminance(2, 2, 4, |_, _| [0.0; 4]);
        assert_eq!(dark, vec![(1e-5f64).log2() as f32; 4]);
    }

    use super::*;
    use crate::{RgbaF32, read_rgba16, upload_rgba16};

    /// A textured surface under light falling off across it, with a dark blemish: healed from a patch lit two
    /// thirds of a stop differently, the spot is nearly the clean surface — far nearer than a clone of the same
    /// patch, whose light is wrong — and nothing outside the spot moves.
    #[test]
    fn heal_matches_the_light_clone_does_not() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = RetouchPass::new(gpu).unwrap();
        let (w, h) = (256u32, 128u32);
        let texture = |x: u32, y: u32| 1.0 + 0.15 * (((x * 7 + y * 13) % 11) as f32 / 11.0 - 0.5);
        let light = |x: u32| 0.4 * (-(x as f32) / 120.0).exp2();
        let clean = |x: u32, y: u32| light(x) * texture(x, y);
        let blemish =
            |x: u32, y: u32| ((x as f32 - 60.0).hypot(y as f32 - 64.0) < 9.0) as u32 as f32;
        let img = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let v = clean(x, y) * (1.0 - 0.8 * blemish(x, y));
                    [v * 1.1, v, v * 0.9, 0.0]
                })
                .collect(),
        };
        let spot = |kind| PixelSpot {
            kind,
            at: [60.0, 64.0],
            from: [140.0, 64.0],
            radius: 14.0,
            feather: 0.0,
            opacity: 1.0,
        };
        let run = |kind| {
            read_rgba16(
                gpu,
                &pass.apply(gpu, &upload_rgba16(gpu, &img), &[spot(kind)], [1.0; 3]),
            )
            .unwrap()
        };
        let err = |out: &RgbaF32| {
            let (mut e, mut n) = (0f64, 0f64);
            for y in 52..76 {
                for x in 48..72 {
                    let g = out.data[((y * w + x) * 4 + 1) as usize];
                    e += ((g / clean(x, y)) as f64).log2().abs();
                    n += 1.0;
                }
            }
            e / n
        };
        let (healed, cloned) = (run(SpotKind::Heal), run(SpotKind::Clone));
        eprintln!(
            "mean error in stops over the spot: blemish {:.3}, cloned {:.3}, healed {:.3}",
            err(&img),
            err(&cloned),
            err(&healed)
        );
        assert!(err(&healed) < 0.1, "healed {}", err(&healed));
        assert!(err(&healed) < 0.3 * err(&cloned));
        // Outside the spot, nothing moved (against the photo as uploaded, in half floats).
        let as_uploaded = read_rgba16(gpu, &upload_rgba16(gpu, &img)).unwrap();
        for (x, y) in [(10u32, 10u32), (100, 64), (200, 100)] {
            let i = ((y * w + x) * 4 + 1) as usize;
            assert_eq!(healed.data[i], as_uploaded.data[i]);
        }
    }

    /// Red eye takes a red pupil's red down to its green and blue, and leaves a neutral one alone.
    #[test]
    fn red_eye_takes_the_red_out() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = RetouchPass::new(gpu).unwrap();
        let (w, h) = (64u32, 32u32);
        let img = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    if i % w < 32 {
                        [0.6, 0.1, 0.1, 0.0]
                    } else {
                        [0.2, 0.2, 0.2, 0.0]
                    }
                })
                .collect(),
        };
        let spot = |x: f32| PixelSpot {
            kind: SpotKind::RedEye,
            at: [x, 16.0],
            from: [0.0; 2],
            radius: 8.0,
            feather: 0.0,
            opacity: 1.0,
        };
        let out = read_rgba16(
            gpu,
            &pass.apply(
                gpu,
                &upload_rgba16(gpu, &img),
                &[spot(16.0), spot(48.0)],
                [1.0; 3],
            ),
        )
        .unwrap();
        let px = |x: u32| &out.data[((16 * w + x) * 4) as usize..((16 * w + x) * 4 + 3) as usize];
        assert!((px(16)[0] - 0.1).abs() < 0.01, "red pupil {:?}", px(16));
        assert!(
            (px(48)[0] - 0.2).abs() < 0.01,
            "neutral left alone {:?}",
            px(48)
        );
    }
}
