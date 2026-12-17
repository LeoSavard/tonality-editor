// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A video frame in and out of the develop (module `video`, docs/VIDEO.md, "The pipeline of a frame"): ffmpeg's
//! 16-bit R'G'B' to linear Rec. 2020 over reference white (`server/video_in.wgsl`), and the developed frame to HLG at
//! 16 bits (`server/video_out.wgsl`). Frames cross as `Rgba16Uint`, the bytes of ffmpeg's `rgba64le`. A timeline's
//! picture is placed in its frame on the way out (`server/video_place.wgsl`, module `video-editor`), and an overlay's
//! laid over the layers under it (`server/video_over.wgsl`; a picture with its own transparency,
//! `server/video_over_premultiplied.wgsl`).

use anyhow::{Result, ensure};
use tonality_uniform::Uniform;
use wgpu::TextureFormat as F;
use wgpu::util::DeviceExt;

use crate::Gpu;
use crate::compute::{B, Kernel, Res, texture, view};

/// The video passes' uniform (64 bytes). Its WGSL declaration, `shaders/uniforms/video_params.wgsl`, is generated
/// from this struct (`tonality-uniform`); the `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct VideoParams {
    /// The footage's primaries → Rec. 2020: BT.709's for SDR, Apple Wide Gamut's for Apple Log 2, else the identity.
    #[uniform(wgsl = "mat3x3f")]
    pub to_work: [[f32; 4]; 3],
    /// The footage's transfer: 1 SDR (BT.1886), 2 HLG, 3 PQ, 4 Apple Log (`tonality_video::transfer::code`).
    pub transfer: u32,
    pub _pad: [u32; 3],
}

/// Row-major 3×3 → WGSL `mat3x3f` columns.
fn columns(m: &[[f64; 3]; 3]) -> [[f32; 4]; 3] {
    [0, 1, 2].map(|j| [m[0][j] as f32, m[1][j] as f32, m[2][j] as f32, 0.0])
}

impl VideoParams {
    /// For footage of `transfer` (`tonality_video::transfer::code`) whose primaries go to Rec. 2020 by `to_work`.
    pub fn new(transfer: u32, to_work: &[[f64; 3]; 3]) -> Self {
        Self {
            to_work: columns(to_work),
            transfer,
            _pad: [0; 3],
        }
    }
}

/// The placing pass's uniform (80 bytes): where a developed picture lands in a timeline's frame, moved, scaled,
/// turned and cropped (`tonality_video::transform`), and how much it covers what is under it. Its WGSL declaration, `shaders/uniforms/place_params.wgsl`, is
/// generated from this struct (`tonality-uniform`); the `uniforms` test checks the file and every offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct PlaceParams {
    /// A frame pixel (its centre) → the picture's pixels, from its top left, as WGSL `mat3x3f` columns.
    #[uniform(wgsl = "mat3x3f")]
    pub m: [[f32; 4]; 3],
    /// The part of the picture kept, in its pixels: left, top, right, bottom. Black outside.
    pub kept: [f32; 4],
    /// The frame's size.
    pub out_size: [u32; 2],
    /// Frame pixels to one of the picture's (its fit times the transform's scale), for its edge, softened over one
    /// frame pixel.
    pub scale: f32,
    /// How much the picture covers the layers under it, 0 to 1 (the overlaying pass's; placing reads none).
    pub opacity: f32,
}

impl PlaceParams {
    /// For a frame of `out_size` whose pixels go to the picture's by `to_picture` (row-major, the last row
    /// `0 0 1`), the picture scaled by `scale` into the frame, `kept` of it shown (left, top, right, bottom).
    pub fn new(to_picture: &[[f64; 3]; 3], kept: [f64; 4], scale: f64, out_size: [u32; 2]) -> Self {
        Self {
            m: columns(to_picture),
            kept: kept.map(|v| v as f32),
            out_size,
            scale: scale as f32,
            opacity: 1.0,
        }
    }

    /// The same, covering what is under it by `opacity` (0 to 1).
    pub fn covering(self, opacity: f64) -> Self {
        Self {
            opacity: opacity.clamp(0.0, 1.0) as f32,
            ..self
        }
    }
}

pub struct VideoPass {
    input: Kernel,
    output: Kernel,
    place: Kernel,
    over: Kernel,
    over_premultiplied: Kernel,
}

impl VideoPass {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        Ok(Self {
            input: Kernel::new(
                gpu,
                "server/video_in.wgsl",
                &[B::Uniform, B::TexU, B::Store(F::Rgba16Float)],
            )?,
            output: Kernel::new(
                gpu,
                "server/video_out.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba16Uint)],
            )?,
            place: Kernel::new(
                gpu,
                "server/video_place.wgsl",
                &[B::Uniform, B::Tex, B::Store(F::Rgba16Float)],
            )?,
            over: Kernel::new(
                gpu,
                "server/video_over.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Store(F::Rgba16Float)],
            )?,
            over_premultiplied: Kernel::new(
                gpu,
                "server/video_over_premultiplied.wgsl",
                &[B::Uniform, B::Tex, B::Tex, B::Store(F::Rgba16Float)],
            )?,
        })
    }

    /// A frame of `size` from ffmpeg (`rgba64le`) → linear Rec. 2020 over reference white, RGBA16F: what the
    /// develop takes, as it takes a developed photo.
    pub fn to_linear(
        &self,
        gpu: &Gpu,
        frame: &[u8],
        size: [u32; 2],
        params: &VideoParams,
    ) -> Result<wgpu::Texture> {
        ensure!(
            frame.len() == size[0] as usize * size[1] as usize * 8,
            "a {}×{} frame is {} bytes, not {}",
            size[0],
            size[1],
            size[0] as usize * size[1] as usize * 8,
            frame.len()
        );
        let src = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("video frame"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: F::Rgba16Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            frame,
        );
        let out = texture(gpu, size[0], size[1], F::Rgba16Float);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.input.run(
            gpu,
            &mut enc,
            params,
            size,
            &[Res::View(&view(&src)), Res::View(&view(&out))],
        );
        gpu.queue.submit([enc.finish()]);
        Ok(out)
    }

    /// A developed frame (RGBA16F, display light over reference white, as rendered for an HLG screen's headroom) →
    /// HLG R'G'B' at 16 bits, `rgba64le`, read back for ffmpeg.
    pub fn to_hlg(&self, gpu: &Gpu, developed: &wgpu::Texture) -> Result<Vec<u8>> {
        let size = [developed.width(), developed.height()];
        let out = texture(gpu, size[0], size[1], F::Rgba16Uint);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.output.run(
            gpu,
            &mut enc,
            &VideoParams::default(),
            size,
            &[Res::View(&view(developed)), Res::View(&view(&out))],
        );
        gpu.queue.submit([enc.finish()]);
        crate::read_rgba16_uint(gpu, &out)
    }

    /// A developed frame placed in a timeline's frame as `params` says (RGBA16F, `params.out_size`): read
    /// bilinearly, in linear light, black around it, its edge softened over a frame pixel.
    pub fn place(
        &self,
        gpu: &Gpu,
        developed: &wgpu::Texture,
        params: &PlaceParams,
    ) -> wgpu::Texture {
        let out = texture(gpu, params.out_size[0], params.out_size[1], F::Rgba16Float);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.place.run(
            gpu,
            &mut enc,
            params,
            params.out_size,
            &[Res::View(&view(developed)), Res::View(&view(&out))],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }

    /// A developed frame placed as `params` says and laid over `under` (a frame of the timeline's, RGBA16F, linear),
    /// "source over" at `params.opacity`, in linear light: an overlay over the layers under it (RGBA16F, the frame's
    /// size). Where the picture isn't, `under` as it was.
    pub fn over(
        &self,
        gpu: &Gpu,
        developed: &wgpu::Texture,
        under: &wgpu::Texture,
        params: &PlaceParams,
    ) -> wgpu::Texture {
        Self::lay(&self.over, gpu, developed, under, params)
    }

    /// As `over`, for a picture with its own transparency: `picture` carries its alpha (0 transparent to 1 opaque)
    /// and its colour premultiplied by it, read bilinearly as it is (so no dark fringe about what is opaque), and
    /// covers `under` by its alpha times `params.opacity`.
    pub fn over_premultiplied(
        &self,
        gpu: &Gpu,
        picture: &wgpu::Texture,
        under: &wgpu::Texture,
        params: &PlaceParams,
    ) -> wgpu::Texture {
        Self::lay(&self.over_premultiplied, gpu, picture, under, params)
    }

    /// `picture` laid over `under` by `kernel`, one of the overlaying passes.
    fn lay(
        kernel: &Kernel,
        gpu: &Gpu,
        picture: &wgpu::Texture,
        under: &wgpu::Texture,
        params: &PlaceParams,
    ) -> wgpu::Texture {
        let out = texture(gpu, params.out_size[0], params.out_size[1], F::Rgba16Float);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        kernel.run(
            gpu,
            &mut enc,
            params,
            params.out_size,
            &[
                Res::View(&view(picture)),
                Res::View(&view(under)),
                Res::View(&view(&out)),
            ],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Placed: each frame pixel reads the picture's pixel the matrix takes it to, black outside the part kept, and
    /// a picture turned a quarter lands texel for texel.
    #[test]
    fn a_picture_is_placed_texel_for_texel_with_black_around() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        // 4 × 2, each texel its own x and y.
        let (w, h) = (4u32, 2u32);
        let picture = crate::RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| [(i % w) as f32 + 1.0, (i / w) as f32 + 1.0, 0.5, 1.0])
                .collect(),
        };
        let src = crate::upload_rgba16(gpu, &picture);
        let read = |to_picture: [[f64; 3]; 3], kept: [f64; 4]| {
            let out = crate::read_rgba16(
                gpu,
                &pass.place(gpu, &src, &PlaceParams::new(&to_picture, kept, 1.0, [8, 8])),
            )
            .unwrap();
            move |x: u32, y: u32| {
                let at = ((y * 8 + x) * 4) as usize;
                [out.data[at], out.data[at + 1]]
            }
        };
        // Moved 2 right and 3 down, the left column cut off.
        let at = read(
            [[1.0, 0.0, -2.0], [0.0, 1.0, -3.0], [0.0, 0.0, 1.0]],
            [1.0, 0.0, 4.0, 2.0],
        );
        assert_eq!(at(3, 3), [2.0, 1.0]);
        assert_eq!(at(5, 4), [4.0, 2.0]);
        assert_eq!(at(2, 3), [0.0, 0.0], "the column cut off");
        assert_eq!(at(6, 3), [0.0, 0.0], "right of it");
        assert_eq!(at(3, 5), [0.0, 0.0], "below it");
        // Turned a quarter clockwise into the top left: frame (x, y) reads picture (y, 1 − x).
        let at = read(
            [[0.0, 1.0, 0.0], [-1.0, 0.0, 2.0], [0.0, 0.0, 1.0]],
            [0.0, 0.0, 4.0, 2.0],
        );
        assert_eq!(
            at(1, 0),
            [1.0, 1.0],
            "the picture's top left, at the top right"
        );
        assert_eq!(at(0, 3), [4.0, 2.0]);
        assert_eq!(at(2, 0), [0.0, 0.0]);
    }

    /// Laid over: where the picture is, it covers what is under it by its opacity ("source over", in linear
    /// light); around it, what is under it as it was.
    #[test]
    fn an_overlay_covers_what_is_under_it_by_its_opacity() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        let flat = |w: u32, h: u32, c: [f32; 4]| {
            crate::upload_rgba16(
                gpu,
                &crate::RgbaF32 {
                    width: w,
                    height: h,
                    data: (0..w * h).flat_map(|_| c).collect(),
                },
            )
        };
        let under = flat(8, 8, [1.0, 0.0, 0.0, 1.0]);
        let picture = flat(4, 4, [0.0, 2.0, 0.0, 1.0]);
        // The picture 2 right and 2 down, a quarter of it showing through.
        let to_picture = [[1.0, 0.0, -2.0], [0.0, 1.0, -2.0], [0.0, 0.0, 1.0]];
        let params =
            PlaceParams::new(&to_picture, [0.0, 0.0, 4.0, 4.0], 1.0, [8, 8]).covering(0.75);
        let out = crate::read_rgba16(gpu, &pass.over(gpu, &picture, &under, &params)).unwrap();
        let at = |x: u32, y: u32| {
            let i = ((y * 8 + x) * 4) as usize;
            [
                out.data[i],
                out.data[i + 1],
                out.data[i + 2],
                out.data[i + 3],
            ]
        };
        assert_eq!(at(3, 3), [0.25, 1.5, 0.0, 1.0], "three quarters over");
        assert_eq!(at(0, 0), [1.0, 0.0, 0.0, 1.0], "around it, as it was");
        assert_eq!(at(6, 6), [1.0, 0.0, 0.0, 1.0]);
    }

    /// A picture with its own transparency (premultiplied): it covers what is under it by its alpha times the
    /// overlay's opacity, not at all where it is transparent, and read between a transparent texel and an opaque
    /// one it is a mix of the two layers, never darker (no fringe).
    #[test]
    fn a_picture_covers_by_its_own_alpha() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        let under = crate::upload_rgba16(
            gpu,
            &crate::RgbaF32 {
                width: 8,
                height: 1,
                data: (0..8).flat_map(|_| [1.0, 0.0, 0.0, 1.0]).collect(),
            },
        );
        // Four texels: transparent (black), opaque green, half transparent green (premultiplied), transparent.
        let picture = crate::upload_rgba16(
            gpu,
            &crate::RgbaF32 {
                width: 4,
                height: 1,
                data: [
                    [0.0, 0.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0, 1.0],
                    [0.0, 0.5, 0.0, 0.5],
                    [0.0, 0.0, 0.0, 0.0],
                ]
                .concat(),
            },
        );
        let read = |to_picture: [[f64; 3]; 3], opacity: f64| {
            let params =
                PlaceParams::new(&to_picture, [0.0, 0.0, 4.0, 1.0], 1.0, [8, 1]).covering(opacity);
            let out = crate::read_rgba16(
                gpu,
                &pass.over_premultiplied(gpu, &picture, &under, &params),
            )
            .unwrap();
            move |x: usize| [out.data[x * 4], out.data[x * 4 + 1], out.data[x * 4 + 2]]
        };
        // Texel for texel, 2 right.
        let at = read([[1.0, 0.0, -2.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 1.0);
        assert_eq!(at(2), [1.0, 0.0, 0.0], "transparent: what is under it");
        assert_eq!(at(3), [0.0, 1.0, 0.0], "opaque");
        assert_eq!(at(4), [0.5, 0.5, 0.0], "half transparent: half over");
        assert_eq!(at(5), [1.0, 0.0, 0.0]);
        assert_eq!(at(0), [1.0, 0.0, 0.0], "around it, as it was");
        let at = read([[1.0, 0.0, -2.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 0.5);
        assert_eq!(at(3), [0.5, 0.5, 0.0], "opaque at half opacity");
        assert_eq!(at(4), [0.75, 0.25, 0.0], "half transparent at half opacity");
        // Half a texel along: between the transparent texel and the opaque one, half of each layer.
        let at = read([[1.0, 0.0, -1.5], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 1.0);
        assert_eq!(at(2), [0.5, 0.5, 0.0], "between transparent and opaque");
    }

    const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn frame(texels: &[[u16; 3]]) -> Vec<u8> {
        texels
            .iter()
            .flat_map(|t| [t[0], t[1], t[2], 65535])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    /// HLG's 75 % is reference white; out and back in, a frame keeps its values to within a code or two.
    #[test]
    fn hlg_in_and_out() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        let texels = [
            [49151u16, 49151, 49151],
            [65535, 65535, 65535],
            [30000, 20000, 10000],
            [0, 0, 0],
            [52000, 40000, 61000],
            [1000, 1200, 900],
        ];
        let input = frame(&texels);
        let linear = pass
            .to_linear(
                gpu,
                &input,
                [texels.len() as u32, 1],
                &VideoParams::new(2, &IDENTITY),
            )
            .unwrap();
        let l = crate::read_rgba16(gpu, &linear).unwrap();
        assert!(
            (l.data[0] - 1.0).abs() < 4e-3,
            "reference white {:?}",
            &l.data[..3]
        );
        assert!(
            (l.data[4] - 1000.0 / 203.0).abs() < 1e-2,
            "peak {:?}",
            &l.data[4..7]
        );
        let back = pass.to_hlg(gpu, &linear).unwrap();
        let back: Vec<u16> = back
            .chunks(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        for (i, t) in texels.iter().enumerate() {
            for k in 0..3 {
                let d = (i32::from(back[i * 4 + k]) - i32::from(t[k])).abs();
                // RGBA16F between the passes holds 11 bits of mantissa: a few codes of 65 535.
                assert!(
                    d <= 40,
                    "texel {i} channel {k}: {} → {}",
                    t[k],
                    back[i * 4 + k]
                );
            }
        }
    }

    /// Apple Log: a grey card is 0.18 of reference white, a 90 % white 0.9, and the top of the signal twelve times it.
    #[test]
    fn apple_log_is_scene_light() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        // Apple Log of 0.18 (grey) and 0.9 (white), and 1.0, of 65 535.
        let input = frame(&[
            [31999, 31999, 31999],
            [44674, 44674, 44674],
            [65535, 65535, 65535],
        ]);
        let l = crate::read_rgba16(
            gpu,
            &pass
                .to_linear(gpu, &input, [3, 1], &VideoParams::new(4, &IDENTITY))
                .unwrap(),
        )
        .unwrap();
        assert!((l.data[0] - 0.18).abs() < 2e-3, "grey {:?}", &l.data[..3]);
        assert!((l.data[4] - 0.90).abs() < 4e-3, "white {:?}", &l.data[4..7]);
        assert!((l.data[8] - 12.0).abs() < 0.1, "top {:?}", &l.data[8..11]);
    }

    /// SDR: BT.1886's white is reference white, and BT.709's primaries are taken to Rec. 2020 (white stays white).
    #[test]
    fn sdr_white_is_reference_white() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = VideoPass::new(gpu).unwrap();
        let to2020 = [
            [0.627_404, 0.329_283, 0.043_313],
            [0.069_097, 0.919_541, 0.011_362],
            [0.016_391, 0.088_013, 0.895_595],
        ];
        let input = frame(&[[65535, 65535, 65535], [65535, 0, 0]]);
        let l = crate::read_rgba16(
            gpu,
            &pass
                .to_linear(gpu, &input, [2, 1], &VideoParams::new(1, &to2020))
                .unwrap(),
        )
        .unwrap();
        for k in 0..3 {
            assert!((l.data[k] - 1.0).abs() < 2e-3, "{:?}", &l.data[..3]);
        }
        assert!(
            (l.data[4] - 0.6274).abs() < 2e-3 && (l.data[5] - 0.0691).abs() < 2e-3,
            "{:?}",
            &l.data[4..7]
        );
    }
}
