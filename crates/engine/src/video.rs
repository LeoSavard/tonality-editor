// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! A video frame in and out of the develop (module `video`, docs/VIDEO.md, "The pipeline of a frame"): ffmpeg's
//! 16-bit R'G'B' to linear Rec. 2020 over reference white (`server/video_in.wgsl`), and the developed frame to HLG at
//! 16 bits (`server/video_out.wgsl`). Frames cross as `Rgba16Uint`, the bytes of ffmpeg's `rgba64le`.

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

pub struct VideoPass {
    input: Kernel,
    output: Kernel,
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
