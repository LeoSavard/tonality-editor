// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The GPU and the kernels on wgpu: what `TonalityMetal`'s `Kernels.swift` is on the phone. A kernel is named as
//! the phone names it (`tonality_capture_shaders::RECORDER`), composed from the same WGSL, and given its uniforms and textures
//! in binding order. Its bind group layout is read from the WGSL by naga, so nothing about a kernel is written
//! here twice.

use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use tonality_engine::Gpu;
use wgpu::util::DeviceExt;

/// Every GPU this machine offers, best first: a discrete card, an integrated one, a virtual one, then a software
/// renderer (Mesa's lavapipe).
pub fn adapters() -> Vec<wgpu::Adapter> {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::VULKAN | wgpu::Backends::METAL | wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let mut found = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    found.sort_by_key(|a| rank(a.get_info().device_type));
    found
}

fn rank(kind: wgpu::DeviceType) -> u8 {
    match kind {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    }
}

/// Opens the GPU whose name holds `wanted` (in any case; `cpu` or `software` for a software renderer), or the
/// best there is.
pub fn open(wanted: Option<&str>) -> Result<Gpu> {
    let all = adapters();
    let names: Vec<String> = all.iter().map(|a| a.get_info().name).collect();
    let adapter = match wanted.map(str::to_lowercase) {
        None => all.into_iter().next(),
        Some(w) => all.into_iter().find(|a| {
            let info = a.get_info();
            info.name.to_lowercase().contains(&w)
                || (info.device_type == wgpu::DeviceType::Cpu && (w == "cpu" || w == "software"))
        }),
    }
    .with_context(|| match wanted {
        Some(w) => format!("no GPU named {w:?} among {names:?}"),
        None => "no GPU, and no software renderer either (Mesa's lavapipe)".to_string(),
    })?;
    let adapter_info = adapter.get_info();
    // What full-size frames want, clamped to what this adapter offers, as Tonalité's engine asks.
    let have = adapter.limits();
    let limits = wgpu::Limits {
        max_texture_dimension_2d: have.max_texture_dimension_2d.min(16384),
        max_storage_textures_per_shader_stage: have.max_storage_textures_per_shader_stage.min(8),
        max_buffer_size: have.max_buffer_size.min(u32::MAX as u64),
        ..wgpu::Limits::default()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("tonality-capture"),
        required_limits: limits,
        ..Default::default()
    }))
    .context("requesting the GPU device")?;
    Ok(Gpu {
        adapter_info,
        device,
        queue,
    })
}

/// What a kernel's binding holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Binding {
    Uniform,
    Texture(wgpu::TextureSampleType),
    Storage(wgpu::TextureFormat),
}

/// One of the recorder's kernels, compiled for this GPU.
pub struct Kernel {
    name: &'static str,
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    workgroup: [u32; 2],
    bindings: Vec<Binding>,
}

fn storage_format(f: naga::StorageFormat) -> Result<wgpu::TextureFormat> {
    use naga::StorageFormat as S;
    use wgpu::TextureFormat as F;
    Ok(match f {
        S::R32Uint => F::R32Uint,
        S::Rg32Uint => F::Rg32Uint,
        S::Rgba32Uint => F::Rgba32Uint,
        S::Rgba16Uint => F::Rgba16Uint,
        S::R32Float => F::R32Float,
        S::Rg32Float => F::Rg32Float,
        S::Rgba16Float => F::Rgba16Float,
        S::Rgba32Float => F::Rgba32Float,
        other => bail!("a storage texture of {other:?} is not one the recorder's kernels write"),
    })
}

impl Kernel {
    /// The kernel of that name in `tonality_capture_shaders::RECORDER`.
    pub fn named(gpu: &Gpu, name: &str) -> Result<Self> {
        let kernel = tonality_capture_shaders::RECORDER
            .iter()
            .find(|k| k.name == name)
            .with_context(|| format!("no kernel {name} among the recorder's"))?;
        Self::new(gpu, kernel).with_context(|| name.to_string())
    }

    pub fn new(gpu: &Gpu, kernel: &tonality_capture_shaders::Kernel) -> Result<Self> {
        let source = tonality_capture_shaders::compose(kernel.entry)?;
        let (module, _) = tonality_capture_shaders::module(kernel.entry)?;
        let entry = module
            .entry_points
            .iter()
            .find(|e| e.name == "main" && e.stage == naga::ShaderStage::Compute)
            .context("no compute entry point `main`")?;
        let workgroup = [entry.workgroup_size[0], entry.workgroup_size[1]];

        let mut bound = Vec::new();
        for (_, g) in module.global_variables.iter() {
            let Some(b) = &g.binding else { continue };
            if b.group != 0 {
                bail!("binding group {} is not supported", b.group);
            }
            let what = match (g.space, &module.types[g.ty].inner) {
                (naga::AddressSpace::Uniform, _) => Binding::Uniform,
                (naga::AddressSpace::Handle, naga::TypeInner::Image { class, .. }) => match class {
                    naga::ImageClass::Storage { format, .. } => {
                        Binding::Storage(storage_format(*format)?)
                    }
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Uint,
                        ..
                    } => Binding::Texture(wgpu::TextureSampleType::Uint),
                    naga::ImageClass::Sampled {
                        kind: naga::ScalarKind::Sint,
                        ..
                    } => Binding::Texture(wgpu::TextureSampleType::Sint),
                    // Read with `textureLoad` only, never filtered: 32-bit float textures bind without a feature.
                    naga::ImageClass::Sampled { .. } => {
                        Binding::Texture(wgpu::TextureSampleType::Float { filterable: false })
                    }
                    other => bail!("binding {}: {other:?} is not supported", b.binding),
                },
                (space, _) => bail!("binding {}: {space:?} is not supported", b.binding),
            };
            bound.push((b.binding, what));
        }
        bound.sort_by_key(|b| b.0);
        for (i, b) in bound.iter().enumerate() {
            if b.0 != i as u32 {
                bail!("the bindings are not 0, 1, 2 …: {} follows {}", b.0, i);
            }
        }
        let bindings: Vec<Binding> = bound.into_iter().map(|b| b.1).collect();

        let entries: Vec<wgpu::BindGroupLayoutEntry> = bindings
            .iter()
            .enumerate()
            .map(|(i, b)| wgpu::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: wgpu::ShaderStages::COMPUTE,
                count: None,
                ty: match *b {
                    Binding::Uniform => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    Binding::Texture(sample_type) => wgpu::BindingType::Texture {
                        sample_type,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    Binding::Storage(format) => wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                },
            })
            .collect();
        let d = &gpu.device;
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(kernel.name),
            entries: &entries,
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(kernel.name),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(kernel.name),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(kernel.name),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: kernel.constants,
                ..Default::default()
            },
            cache: None,
        });
        Ok(Self {
            name: kernel.name,
            pipeline,
            layout,
            workgroup,
            bindings,
        })
    }

    /// The format of the kernel's `n`th texture (read or written, in binding order) if it writes it.
    pub fn written(&self, n: usize) -> Option<wgpu::TextureFormat> {
        self.bindings
            .iter()
            .filter(|b| !matches!(b, Binding::Uniform))
            .nth(n)
            .and_then(|b| match b {
                Binding::Storage(f) => Some(*f),
                _ => None,
            })
    }

    /// One pass: `uniforms` and `textures` go to the kernel's bindings of their kinds, in binding order, and
    /// invocations enough to cover `grid` are dispatched (rounded up to whole workgroups), as `Kernels.dispatch`
    /// does on the phone.
    pub fn dispatch(
        &self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        uniforms: &[&[u8]],
        textures: &[&wgpu::TextureView],
        grid: [u32; 2],
    ) {
        let (mut next_uniform, mut next_texture) = (0, 0);
        let buffers: Vec<wgpu::Buffer> = uniforms
            .iter()
            .map(|bytes| {
                gpu.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: None,
                        contents: bytes,
                        usage: wgpu::BufferUsages::UNIFORM,
                    })
            })
            .collect();
        let mut entries = Vec::with_capacity(self.bindings.len());
        for (i, b) in self.bindings.iter().enumerate() {
            let resource = match b {
                Binding::Uniform => {
                    let buffer = buffers.get(next_uniform).unwrap_or_else(|| {
                        panic!("{}: a uniform is missing for binding {i}", self.name)
                    });
                    next_uniform += 1;
                    buffer.as_entire_binding()
                }
                Binding::Texture(_) | Binding::Storage(_) => {
                    let view = textures.get(next_texture).unwrap_or_else(|| {
                        panic!("{}: a texture is missing for binding {i}", self.name)
                    });
                    next_texture += 1;
                    wgpu::BindingResource::TextureView(view)
                }
            };
            entries.push(wgpu::BindGroupEntry {
                binding: i as u32,
                resource,
            });
        }
        assert_eq!(
            next_uniform,
            uniforms.len(),
            "{}: too many uniforms",
            self.name
        );
        assert_eq!(
            next_texture,
            textures.len(),
            "{}: too many textures",
            self.name
        );
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(self.name),
            layout: &self.layout,
            entries: &entries,
        });
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(self.name),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.dispatch_workgroups(
            grid[0].div_ceil(self.workgroup[0]),
            grid[1].div_ceil(self.workgroup[1]),
            1,
        );
    }
}

/// The kernels a develop uses, each compiled once.
pub struct Kernels {
    compiled: HashMap<&'static str, Kernel>,
}

impl Kernels {
    pub fn new(gpu: &Gpu, names: &[&str]) -> Result<Self> {
        let mut compiled = HashMap::new();
        for name in names {
            let k = Kernel::named(gpu, name)?;
            compiled.insert(k.name, k);
        }
        Ok(Self { compiled })
    }

    pub fn get(&self, name: &str) -> &Kernel {
        self.compiled
            .get(name)
            .unwrap_or_else(|| panic!("kernel {name} was not prepared"))
    }
}

/// A texture a kernel reads and another writes.
pub fn texture(gpu: &Gpu, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    tonality_engine::compute::texture(gpu, w, h, format)
}

/// A texture filled from memory for a kernel to read: a decoded frame's plane, a 'btp2' frame's words.
pub fn upload(gpu: &Gpu, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Fills `texture` (made by `upload`) with `bytes`, its rows one after another without padding.
pub fn fill(gpu: &Gpu, texture: &wgpu::Texture, bytes: &[u8]) {
    let texel = texture
        .format()
        .block_copy_size(None)
        .expect("an uncompressed format");
    assert_eq!(
        bytes.len() as u64,
        u64::from(texture.width()) * u64::from(texture.height()) * u64::from(texel),
        "the plane is not the texture's size"
    );
    fill_from(gpu, texture, bytes, texture.width() * texel);
}

/// Fills `texture` (made by `upload`) with a window of a larger plane: `bytes` starts at the window's first texel,
/// and each row of the plane is `stride` bytes after the one before. Nothing is copied on the way: the texture's
/// rows are taken from the plane where they lie.
pub fn fill_from(gpu: &Gpu, texture: &wgpu::Texture, bytes: &[u8], stride: u32) {
    let texel = texture
        .format()
        .block_copy_size(None)
        .expect("an uncompressed format");
    let row = u64::from(texture.width()) * u64::from(texel);
    assert!(
        u64::from(stride) >= row
            && bytes.len() as u64
                >= u64::from(stride) * u64::from(texture.height().saturating_sub(1)) + row,
        "the plane does not hold the texture's rows"
    );
    gpu.queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride),
            rows_per_image: None,
        },
        texture.size(),
    );
}

/// A texture's contents read back, row after row without padding. It waits for the GPU.
pub struct Readback {
    buffer: wgpu::Buffer,
    row: u32,
    padded: u32,
    rows: u32,
}

impl Readback {
    pub fn new(gpu: &Gpu, texture: &wgpu::Texture) -> Self {
        let texel = texture
            .format()
            .block_copy_size(None)
            .expect("an uncompressed format");
        let row = texture.width() * texel;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(padded) * u64::from(texture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            row,
            padded,
            rows: texture.height(),
        }
    }

    /// Adds the copy to `enc`, after the passes that write `texture`.
    pub fn copy(&self, enc: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) {
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded),
                    rows_per_image: None,
                },
            },
            texture.size(),
        );
    }

    /// Once the commands are submitted: each row's bytes, in order. It waits for all the GPU was given.
    pub fn rows(&self, gpu: &Gpu, each: impl FnMut(&[u8])) -> Result<()> {
        self.rows_after(gpu, None, each)
    }

    /// `rows`, waiting only for `submission` (what `Queue::submit` returned for the commands that hold the copy)
    /// where one is given: the frames submitted after it stay on the GPU while this one is read.
    pub fn rows_after(
        &self,
        gpu: &Gpu,
        submission: Option<&wgpu::SubmissionIndex>,
        mut each: impl FnMut(&[u8]),
    ) -> Result<()> {
        let slice = self.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        gpu.device.poll(wgpu::PollType::Wait {
            submission_index: submission.cloned(),
            timeout: None,
        })?;
        {
            let mapped = slice
                .get_mapped_range()
                .map_err(|e| anyhow::anyhow!("{e:?}"))?;
            for y in 0..self.rows as usize {
                each(&mapped[y * self.padded as usize..][..self.row as usize]);
            }
        }
        self.buffer.unmap();
        Ok(())
    }
}
