// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The open-gate recorder's Metal path against the server's, on one OpenGateLab dump:
//!
//! 1. the 'btp2' unpacking: this project's WGSL kernel under wgpu against the layout written out on the CPU;
//! 2. the developed frame: Tonalité's own ingest (`Ingest::demosaic`, wgpu) against what `opengate-develop rgb`
//!    wrote from the same dump through the MSL naga made (`--clip` as printed here, so both clip alike).
//!
//! `cargo run --release -p tonality-capture-shaders --example parity -- <frame.data.bin> <frame.json> [<metal.f32>]`

use anyhow::{Context, Result, bail};
use tonality_engine::{Gpu, Ingest, MosaicInput};

/// The layout measured on the phone (tonality-nle's docs/research/OPEN-GATE.md), written out plainly: two sensels in three
/// bytes, high bytes first, then both low nibbles, the first sensel's in the low half.
fn unpack_cpu(bytes: &[u8], width: usize, height: usize, bytes_per_row: usize) -> Vec<u16> {
    let mut out = vec![0u16; width * height];
    for y in 0..height {
        let row = &bytes[y * bytes_per_row..][..width * 3 / 2];
        for (k, c) in row.as_chunks::<3>().0.iter().enumerate() {
            out[y * width + 2 * k] = (u16::from(c[0]) << 4) | u16::from(c[2] & 15);
            out[y * width + 2 * k + 1] = (u16::from(c[1]) << 4) | u16::from(c[2] >> 4);
        }
    }
    out
}

/// This project's `ios/btp2_mosaic.wgsl` on wgpu: the mosaic it writes, from (`ox`, `oy`), `w` × `h`.
fn unpack_gpu(
    gpu: &Gpu,
    bytes: &[u8],
    bpr: usize,
    height: u32,
    origin: [u32; 2],
    size: [u32; 2],
) -> Result<Vec<u32>> {
    use wgpu::util::DeviceExt;
    let d = &gpu.device;
    let src = tonality_capture_shaders::compose("ios/btp2_mosaic.wgsl")?;
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("btp2_mosaic"),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let words_per_row = (bpr / 4) as u32;
    let mut rows = Vec::with_capacity(bpr * height as usize);
    rows.extend_from_slice(&bytes[..bpr * height as usize]);
    let words = d.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: words_per_row,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &rows,
    );
    let out =
        tonality_engine::compute::texture(gpu, size[0], size[1], wgpu::TextureFormat::R32Uint);
    let params = tonality_capture_shaders::Btp2Params {
        out_size: size,
        origin,
    };
    let uniform = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::bytes_of(&params),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &words.create_view(&Default::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&out.create_view(&Default::default())),
            },
        ],
    });
    let row_bytes = (size[0] * 4).div_ceil(256) * 256;
    let readback = d.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row_bytes * size[1]),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = d.create_command_encoder(&Default::default());
    {
        let mut pass = enc.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(size[0].div_ceil(16), size[1].div_ceil(16), 1);
    }
    enc.copy_texture_to_buffer(
        out.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: None,
            },
        },
        out.size(),
    );
    gpu.queue.submit([enc.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    d.poll(wgpu::PollType::wait_indefinitely())?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut texels = Vec::with_capacity((size[0] * size[1]) as usize);
    for y in 0..size[1] as usize {
        let row: &[u32] =
            bytemuck::cast_slice(&mapped[y * row_bytes as usize..][..size[0] as usize * 4]);
        texels.extend_from_slice(row);
    }
    Ok(texels)
}

/// `IngestParams::clip` as Tonalité's ingest chooses it for this mosaic (`ingest.rs`'s `clip_level`, in one pass).
fn tonality_clip(data: &[u16], width: usize, black: f32, white: f32) -> f32 {
    use tonality_color::levels::{TopOfRange, clip_threshold, ingest_clip};
    let mut tops: [TopOfRange; 4] = std::array::from_fn(|_| TopOfRange::new(white, black));
    let mut max = 0u16;
    for (y, row) in data.chunks_exact(width).enumerate() {
        for (x, &v) in row.iter().enumerate() {
            max = max.max(v);
            // BGGR: blue (2), green on the blue row (3), green on the red row (1), red (0).
            tops[[[2, 3], [1, 0]][y % 2][x % 2]].add(f32::from(v));
        }
    }
    ingest_clip(
        ((f32::from(max) - black) / (white - black)).min(1.0),
        clip_threshold(&tops),
    )
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (bin, json) = match args.as_slice() {
        [b, j] | [b, j, _] => (b, j),
        _ => bail!("usage: parity <frame.data.bin> <frame.json> [<metal.f32>]"),
    };
    let desc: serde_json::Value = serde_json::from_slice(&std::fs::read(json)?)?;
    let (width, height, bpr) = (
        desc["width"].as_u64().context("width")? as usize,
        desc["height"].as_u64().context("height")? as usize,
        desc["bytesPerRow"].as_u64().context("bytesPerRow")? as usize,
    );
    let att = &desc["attachments"]["propagate"];
    let black = att["ProResRAW_BlackLevel"].as_f64().context("black")? as f32;
    let white = att["ProResRAW_WhiteLevel"].as_f64().context("white")? as f32;
    let bytes = std::fs::read(bin)?;
    let mosaic = unpack_cpu(&bytes, width, height, bpr);
    let gpu = Gpu::new_headless()?;
    println!(
        "adapter: {} ({:?})",
        gpu.adapter_info.name, gpu.adapter_info.backend
    );

    // 1. The unpacking kernel, cropped to the RGGB phase from (1, 1) as Tonalité's ingest crops BGGR.
    let (w, h) = ((width - 1) / 2 * 2, (height - 1) / 2 * 2);
    let gpu_mosaic = unpack_gpu(
        &gpu,
        &bytes,
        bpr,
        height as u32,
        [1, 1],
        [w as u32, h as u32],
    )?;
    let mut wrong = 0usize;
    for y in 0..h {
        for x in 0..w {
            if gpu_mosaic[y * w + x] != u32::from(mosaic[(y + 1) * width + x + 1]) {
                wrong += 1;
            }
        }
    }
    println!("btp2_mosaic.wgsl on wgpu: {w}×{h}, {wrong} sensels differ from the CPU's unpacking");

    // 2. Tonalité's ingest, as the server runs it.
    let clip = tonality_clip(&mosaic, width, black, white);
    let m = MosaicInput {
        width: width as u32,
        height: height as u32,
        data: &mosaic,
        black: [black; 4],
        white,
        pattern: std::array::from_fn(|y| std::array::from_fn(|x| [[2, 3], [1, 0]][y % 2][x % 2])),
        period: 2,
        crop: None,
    };
    let ingest = Ingest::new(&gpu)?;
    let t0 = std::time::Instant::now();
    let rgb = ingest.demosaic(&gpu, &m, [1.0; 3], false)?;
    let reference = tonality_engine::read_rgba16(&gpu, &rgb)?;
    println!(
        "Tonalité's ingest: {}×{}, clip {clip}, {:.0} ms with the upload and readback",
        reference.width,
        reference.height,
        t0.elapsed().as_secs_f64() * 1000.0
    );

    if let Some(path) = args.get(2) {
        let metal: Vec<f32> = bytemuck::pod_collect_to_vec(&std::fs::read(path)?);
        if metal.len() != reference.data.len() {
            bail!(
                "{path}: {} values, {} expected",
                metal.len(),
                reference.data.len()
            );
        }
        let (mut max, mut sum, mut over, mut n) = (0f32, 0f64, 0usize, 0usize);
        for (k, (a, b)) in metal.iter().zip(&reference.data).enumerate() {
            if k % 4 == 3 {
                continue; // alpha: clip coverage
            }
            let d = (a - b).abs() / b.abs().max(1e-3);
            max = max.max(d);
            sum += f64::from(d);
            over += usize::from(d > 1e-3);
            n += 1;
        }
        println!(
            "Metal (naga MSL) against wgpu: relative difference mean {:.2e}, max {:.2e}; {} of {n} values differ by over 0.1 %",
            sum / n as f64,
            max,
            over
        );
    }
    Ok(())
}
