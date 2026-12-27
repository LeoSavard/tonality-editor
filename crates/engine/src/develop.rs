// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The develop pass: source (camera-native linear RGBA16F) + uniforms + tone LUT → display-linear RGBA16F.
//! Bind group layout mirrors web/src/lib/gpu/develop.ts. The same shader's compute entry (`cs`, the kernel the phone
//! runs as Metal through `tonality-capture-msl`) takes the same two bind groups and writes a storage texture in a
//! third (`render_kernel`); a test holds its picture to the fragment pass's.

use anyhow::{Result, bail};
use wgpu::util::DeviceExt;

use crate::compute::{B, Kernel, Res, texture, view};
use crate::{Gpu, RgbaF32};
use tonality_color::params::{DevelopParams, MAX_MASKS};
use tonality_color::spline::LUT_SIZE;

/// Layers of develop's whole-frame maps: local contrast, Dehaze's transmission, the airlight, Clarity's wide band.
pub const MAP_LAYERS: u32 = 4;

pub struct DevelopPass {
    pipeline: wgpu::RenderPipeline,
    /// The develop for an HDR screen (`client/develop.wgsl`'s `HDR`), built the first time a uniform asks for
    /// headroom (`DevelopParams::pipeline` w): a video's render. Every photo takes `pipeline`.
    hdr_pipeline: std::sync::OnceLock<wgpu::RenderPipeline>,
    /// The develop as a compute kernel (`client/develop.wgsl`'s `cs`), built the first time `render_kernel` asks:
    /// the same two bind groups, and the output as a storage texture in group 2 (`out_layout`).
    kernel_pipeline: std::sync::OnceLock<wgpu::ComputePipeline>,
    out_layout: wgpu::BindGroupLayout,
    module: wgpu::ShaderModule,
    pipeline_layout: wgpu::PipelineLayout,
    layout: wgpu::BindGroupLayout,
    mask_layout: wgpu::BindGroupLayout,
    mask_sampler: wgpu::Sampler,
    /// What an unused mask slot binds: 1×1, zero. Also the adjacency map's binding when there is none.
    no_mask: wgpu::Texture,
    /// The adjacency map's blur (`client/density_blur.wgsl`); its other passes are `map_down` and develop itself.
    density_blur: Kernel,
    /// The whole frame averaged down to the maps' size (`client/map_down.wgsl`).
    map_down: Kernel,
    /// Every layer's curve the identity, for a develop whose layers have none.
    identity_curves: wgpu::Texture,
    /// Texture and Clarity's map: the guided filter's coefficients, packed (`client/local_pack.wgsl`), and
    /// what binds when there is none (1×1, RGBA32F).
    guided: crate::guided::GuidedFilter,
    local_pack: Kernel,
    /// What the maps' binding holds when none is needed: 1×1, `MAP_LAYERS` layers of zero.
    no_maps: wgpu::Texture,
    /// Dehaze's passes (`crate::haze`).
    haze: crate::haze::Haze,
    /// The camera profile pass (`client/profile.wgsl`).
    profile: Kernel,
    /// The defringe pass (`client/defringe.wgsl`).
    defringe: Kernel,
    /// A 3D LUT as a look, after develop (`client/look.wgsl`).
    look: Kernel,
    /// The channels' tool on the finished picture, and its background (`client/channels.wgsl`).
    channels: Kernel,
}

/// A 3D LUT to apply after develop: the pass's uniform (`LookLut::uniform`) and the table, RGBA floats
/// `size` on a side (`CubeLut::rgba`).
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub uniform: &'a [u8],
    pub size: u32,
    pub table: &'a [f32],
}

/// What one develop takes beside its uniform and tone curve: the masks' uniforms, a texture per layer in the
/// frame `params.frame` describes — `None` for a slot whose mask isn't there (it then weighs nothing) — the
/// layers' curves (`Packed::mask_curves`; empty for none) and black and white's table (`Packed::mono_lut`; empty
/// in colour).
pub struct Masks<'a> {
    pub params: tonality_color::params::MaskParams,
    pub textures: Vec<Option<&'a wgpu::Texture>>,
    pub curves: &'a [f32],
    pub mono: &'a [f32],
    /// Texture and Clarity's map over the whole frame (`DevelopPass::local_map`): a develop of the whole frame
    /// makes its own and a tile has to be given it.
    pub local: Option<&'a wgpu::Texture>,
    /// Dehaze's map and airlight over the whole frame (`DevelopPass::haze_map`); the same rule.
    pub haze: Option<(&'a wgpu::Texture, &'a wgpu::Texture)>,
    /// Black and white's adjacency map over the whole frame (`DevelopPass::density_map`); the same rule.
    pub density: Option<&'a wgpu::Texture>,
    /// A colour stock's two tables (module `film`; `Packed::slide_exposure` and the stock profile's response
    /// table); both empty unless one is being rendered.
    pub slide_exposure: &'a [f32],
    pub slide_response: &'a [f32],
    /// The camera profile pass (`Packed::profile`), run over the source first: per pixel, so a tile needs nothing
    /// of the whole frame for it.
    pub profile: Option<&'a tonality_color::params::ProfilePass>,
    /// The defringe pass's uniform (`Packed::defringe`), run over the source first.
    pub defringe: Option<&'a [u8]>,
    /// A 3D LUT, run over develop's output.
    pub look: Option<Look<'a>>,
    /// The channels' pass (`Packed::channels`), run last.
    pub channels: Option<&'a [u8]>,
}

impl Masks<'_> {
    pub fn none() -> Self {
        Self {
            params: bytemuck::Zeroable::zeroed(),
            textures: Vec::new(),
            curves: &[],
            mono: &[],
            local: None,
            haze: None,
            density: None,
            slide_exposure: &[],
            slide_response: &[],
            profile: None,
            defringe: None,
            look: None,
            channels: None,
        }
    }
}

/// Whether a develop with this uniform reads the haze map: Dehaze is not 0.
pub fn needs_haze_map(uniform: &[u8]) -> bool {
    let p: &DevelopParams = bytemuck::from_bytes(uniform);
    p.local[3] != 0.0
}

/// Whether a develop with this uniform reads the local-contrast map: Texture or Clarity is on.
pub fn needs_local_map(uniform: &[u8]) -> bool {
    let p: &DevelopParams = bytemuck::from_bytes(uniform);
    p.local[2] > 0.5
}

/// Whether a develop with this uniform reads the map of the film's exposure around each place: black and white
/// with a developer that has adjacency, or colour film's halation (module `film`), and not the map's own pass.
pub fn needs_density_map(uniform: &[u8]) -> bool {
    let p: &DevelopParams = bytemuck::from_bytes(uniform);
    p.mono[2] < 0.5
        && ((p.mono[0] > 0.5 && p.developer[0] != 0.0) || (p.mono[0] < 0.5 && p.film[2] > 0.0))
}

/// Black and white's table as a 3D texture, `side`³; a single zero in colour.
fn mono_texture(gpu: &Gpu, data: &[f32]) -> wgpu::Texture {
    let side = (data.len() as f64).cbrt().round() as u32;
    let (side, data) = if side > 0 && (side as usize).pow(3) == data.len() {
        (side, data)
    } else {
        (1, &[0.0f32][..])
    };
    cube_texture(gpu, "mono table", wgpu::TextureFormat::R32Float, side, data)
}

/// One of a colour stock's tables as a 3D texture of four-float entries, `side`³; a single zero entry when
/// there is no stock, so the binding is always there.
fn slide_texture(gpu: &Gpu, label: &str, data: &[f32]) -> wgpu::Texture {
    let side = (data.len() as f64 / 4.0).cbrt().round() as u32;
    let (side, data) = if side > 0 && (side as usize).pow(3) * 4 == data.len() {
        (side, data)
    } else {
        (1, &[0.0f32; 4][..])
    };
    cube_texture(gpu, label, wgpu::TextureFormat::Rgba32Float, side, data)
}

fn cube_texture(
    gpu: &Gpu,
    label: &str,
    format: wgpu::TextureFormat,
    side: u32,
    data: &[f32],
) -> wgpu::Texture {
    gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: side,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(data),
    )
}

fn curves_texture(gpu: &Gpu, data: &[f32]) -> wgpu::Texture {
    gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("layer curves"),
            size: wgpu::Extent3d {
                width: LUT_SIZE as u32,
                height: MAX_MASKS as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        bytemuck::cast_slice(data),
    )
}

impl DevelopPass {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let source = tonality_shaders::compose("client/develop.wgsl")?;
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("develop"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        // The fragment pass's bindings, and the kernel's: the same bind groups serve both.
        const STAGES: wgpu::ShaderStages =
            wgpu::ShaderStages::FRAGMENT.union(wgpu::ShaderStages::COMPUTE);
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("develop"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D1,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // The whole-frame maps (`MAP_LAYERS`): Texture and Clarity's, Dehaze's, the airlight.
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // Black and white's adjacency map, sampled with the masks' linear sampler.
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // A colour stock's two tables (module `film`).
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: STAGES,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        // Mirrors web/src/lib/gpu/develop.ts: the mask uniforms, a linear sampler, and a texture per slot.
        let texture = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: STAGES,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut mask_entries = vec![
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: STAGES,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: STAGES,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ];
        mask_entries.extend((0..MAX_MASKS as u32).map(|i| texture(2 + i)));
        mask_entries.push(wgpu::BindGroupLayoutEntry {
            binding: 2 + MAX_MASKS as u32,
            visibility: STAGES,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
        let mask_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("develop masks"),
                entries: &mask_entries,
            });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("develop"),
                bind_group_layouts: &[Some(&layout), Some(&mask_layout)],
                ..Default::default()
            });
        // The kernel's output, `developed_tex`: group 2 of `client/develop.wgsl`.
        let out_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("develop kernel output"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: wgpu::TextureFormat::Rgba16Float,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                }],
            });
        let pipeline = develop_pipeline(gpu, &module, &pipeline_layout, false);
        let mask_sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("masks"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let no_mask = crate::upload_rgba16(
            gpu,
            &RgbaF32 {
                width: 1,
                height: 1,
                data: vec![0.0; 4],
            },
        );
        let identity: Vec<f32> = (0..MAX_MASKS)
            .flat_map(|_| (0..LUT_SIZE).map(|i| i as f32 / (LUT_SIZE - 1) as f32))
            .collect();
        let identity_curves = curves_texture(gpu, &identity);
        let store = B::Store(wgpu::TextureFormat::Rgba16Float);
        let map_down = Kernel::new(gpu, "client/map_down.wgsl", &[B::Uniform, B::Tex, store])?;
        let density_blur = Kernel::new(
            gpu,
            "client/density_blur.wgsl",
            &[B::Uniform, B::Tex, store],
        )?;
        let local_pack = Kernel::new(
            gpu,
            "client/local_pack.wgsl",
            &[
                B::Uniform,
                B::Tex,
                B::Tex,
                B::Store(wgpu::TextureFormat::Rgba32Float),
            ],
        )?;
        let no_maps = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("no maps"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: MAP_LAYERS,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&[0.0f32; 4 * MAP_LAYERS as usize]),
        );
        let profile = Kernel::new(
            gpu,
            "client/profile.wgsl",
            &[
                B::Uniform,
                B::Tex,
                B::Tex3,
                B::Tex3,
                B::Store(wgpu::TextureFormat::Rgba16Float),
            ],
        )?;
        let defringe = Kernel::new(
            gpu,
            "client/defringe.wgsl",
            &[
                B::Uniform,
                B::Tex,
                B::Store(wgpu::TextureFormat::Rgba16Float),
            ],
        )?;
        let look = Kernel::new(
            gpu,
            "client/look.wgsl",
            &[
                B::Uniform,
                B::Tex,
                B::Store(wgpu::TextureFormat::Rgba16Float),
                B::Tex3,
            ],
        )?;
        let channels = Kernel::new(
            gpu,
            "client/channels.wgsl",
            &[
                B::Uniform,
                B::Tex,
                B::Store(wgpu::TextureFormat::Rgba16Float),
            ],
        )?;
        Ok(Self {
            pipeline,
            hdr_pipeline: std::sync::OnceLock::new(),
            kernel_pipeline: std::sync::OnceLock::new(),
            out_layout,
            module,
            pipeline_layout,
            layout,
            mask_layout,
            mask_sampler,
            no_mask,
            density_blur,
            map_down,
            identity_curves,
            guided: crate::guided::GuidedFilter::new(gpu)?,
            local_pack,
            no_maps,
            haze: crate::haze::Haze::new(gpu)?,
            profile,
            defringe,
            look,
            channels,
        })
    }

    /// Run the develop pass once, without masks, and read the result back.
    pub fn run(&self, gpu: &Gpu, source: &RgbaF32, uniform: &[u8], lut: &[f32]) -> Result<RgbaF32> {
        let src_tex = crate::upload_rgba16(gpu, source);
        let out = self.render(gpu, &src_tex, uniform, lut, &Masks::none())?;
        crate::read_rgba16(gpu, &out)
    }

    /// The whole frame `whole` averaged down to the maps' size (`tonality_color::maps::map_size`): what `local_map`
    /// and `haze_map` are made from. The loupe lens-corrects it before.
    pub fn map_source(&self, gpu: &Gpu, whole: &wgpu::Texture) -> wgpu::Texture {
        let frame = [whole.width(), whole.height()];
        let [w, h] = tonality_color::maps::map_size(frame);
        let small = texture(gpu, w, h, wgpu::TextureFormat::Rgba16Float);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let k = tonality_color::maps::map_scale(frame) as f32;
        self.map_down.run(
            gpu,
            &mut enc,
            &[k, 0.0, 0.0, 0.0],
            [w, h],
            &[Res::View(&view(whole)), Res::View(&view(&small))],
        );
        gpu.queue.submit([enc.finish()]);
        small
    }

    /// The adjacency map for a frame `frame` pixels across, from `small` (`map_source`'s, at the maps' size): the
    /// film's log exposure, as this develop sees it through the whole frame's masks, blurred over the developer's
    /// reach.
    pub fn density_map(
        &self,
        gpu: &Gpu,
        small: &wgpu::Texture,
        frame: [u32; 2],
        uniform: &[u8],
        lut: &[f32],
        masks: &Masks,
    ) -> Result<wgpu::Texture> {
        let mut own: DevelopParams = *bytemuck::from_bytes(uniform);
        own.mono[2] = 1.0;
        // The film's exposure, without Texture, Clarity or Dehaze: the browser's map is made the same way.
        own.local = [0.0; 4];
        let mut whole = masks.params;
        whole.frame = [0.0; 4];
        let whole = Masks {
            params: whole,
            textures: masks.textures.clone(),
            curves: masks.curves,
            mono: masks.mono,
            ..Masks::none()
        };
        let exposure = self.render(gpu, small, bytemuck::bytes_of(&own), lut, &whole)?;
        let (w, h) = (small.width(), small.height());
        let (across, map) = (
            texture(gpu, w, h, wgpu::TextureFormat::Rgba16Float),
            texture(gpu, w, h, wgpu::TextureFormat::Rgba16Float),
        );
        let sigma = tonality_color::developer::map_sigma(own.developer[1], frame);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.density_blur.run(
            gpu,
            &mut enc,
            &[sigma, 1.0, 0.0, 0.0],
            [w, h],
            &[Res::View(&view(&exposure)), Res::View(&view(&across))],
        );
        self.density_blur.run(
            gpu,
            &mut enc,
            &[sigma, 0.0, 1.0, 0.0],
            [w, h],
            &[Res::View(&view(&across)), Res::View(&view(&map))],
        );
        gpu.queue.submit([enc.finish()]);
        Ok(map)
    }

    /// Texture and Clarity's map for a frame `frame` pixels across, from `small` (`map_source`'s: the whole
    /// frame averaged down to at most 1,024 on the long edge): three self-guided filters of its log luminance, the
    /// texture band's, the edge-preserving middle band's and Clarity's wide band's
    /// (`tonality_color::params::TEXTURE_RADIUS` and the rest, shares of the long edge). Two RGBA32F layers: the
    /// first two's coefficients side by side, then the wide band's (a, b). It depends on the photo alone, not on
    /// the edit, so a caller may keep it while the sliders move.
    pub fn local_map(&self, gpu: &Gpu, small: &wgpu::Texture, frame: [u32; 2]) -> wgpu::Texture {
        use crate::guided::{GUIDE, Guided};
        use tonality_color::params::{
            CLARITY_EPS, CLARITY_RADIUS, CLARITY_WIDE_EPS, CLARITY_WIDE_RADIUS, TEXTURE_EPS,
            TEXTURE_RADIUS,
        };
        let size = [small.width(), small.height()];
        // Radii in the map's own texels.
        let texels = frame[0].max(frame[1]) as f64 / tonality_color::maps::map_scale(frame) as f64;
        let band = |radius: f64, eps: f64| {
            self.guided
                .coefficients(
                    gpu,
                    small,
                    small,
                    size,
                    Guided {
                        radius: (radius * texels).max(1.0) as f32,
                        eps: eps as f32,
                        subsample: 1,
                        channel: GUIDE,
                        log_guide: true,
                    },
                )
                .0
        };
        let (fine, mid, wide) = (
            band(TEXTURE_RADIUS, TEXTURE_EPS),
            band(CLARITY_RADIUS, CLARITY_EPS),
            band(CLARITY_WIDE_RADIUS, CLARITY_WIDE_EPS),
        );
        let packed = texture(gpu, size[0], size[1], wgpu::TextureFormat::Rgba32Float);
        let map = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("local map"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.local_pack.run(
            gpu,
            &mut enc,
            &[0.0f32; 4],
            size,
            &[
                Res::View(&view(&fine)),
                Res::View(&view(&mid)),
                Res::View(&view(&packed)),
            ],
        );
        for (from, layer) in [(&packed, 0), (&wide, 1)] {
            enc.copy_texture_to_texture(
                from.as_image_copy(),
                wgpu::TexelCopyTextureInfo {
                    texture: &map,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
            );
        }
        gpu.queue.submit([enc.finish()]);
        map
    }

    /// Dehaze's map for a frame `frame` pixels across from `small` (`map_source`'s), under this uniform's
    /// white balance and camera matrix: the transmission's guided coefficients and the airlight (`crate::haze`).
    pub fn haze_map(
        &self,
        gpu: &Gpu,
        small: &wgpu::Texture,
        frame: [u32; 2],
        uniform: &[u8],
    ) -> (wgpu::Texture, wgpu::Texture) {
        let p: &DevelopParams = bytemuck::from_bytes(uniform);
        self.haze
            .map(gpu, &self.guided, small, frame, p.cam_to_work, p.wb_mul)
    }

    /// The whole-frame maps as develop binds them: one array of `MAP_LAYERS` (the fragment stage allows sixteen
    /// sampled textures, and develop is at that), layer 0 the local-contrast map's first layer, 1 Dehaze's, the
    /// airlight in texel (0, 0) of layer 2, and 3 the local-contrast map's second (Clarity's wide band). `None`
    /// when neither is wanted.
    fn maps(
        gpu: &Gpu,
        local: Option<&wgpu::Texture>,
        haze: Option<(&wgpu::Texture, &wgpu::Texture)>,
    ) -> Option<wgpu::Texture> {
        let any = local.or(haze.map(|h| h.0))?;
        let array = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("develop maps"),
            size: wgpu::Extent3d {
                width: any.width(),
                height: any.height(),
                depth_or_array_layers: MAP_LAYERS,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let mut copy = |from: &wgpu::Texture, from_layer: u32, layer: u32| {
            enc.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: from,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: from_layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &array,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: from.width().min(any.width()),
                    height: from.height().min(any.height()),
                    depth_or_array_layers: 1,
                },
            );
        };
        if let Some(l) = local {
            copy(l, 0, 0);
            copy(l, 1, 3);
        }
        if let Some((m, a)) = haze {
            copy(m, 0, 1);
            copy(a, 0, 2);
        }
        gpu.queue.submit([enc.finish()]);
        Some(array)
    }

    /// `src` through the camera profile pass: its HueSatMap and LookTable, as a new texture.
    pub fn apply_profile(
        &self,
        gpu: &Gpu,
        src: &wgpu::Texture,
        p: &tonality_color::params::ProfilePass,
    ) -> wgpu::Texture {
        let u: &tonality_color::params::ProfileParams = bytemuck::from_bytes(&p.uniform);
        // A table as a 3D texture: saturation across, hue down, value deep; a single zero texel when absent.
        let table = |dims: [u32; 4], data: &[f32]| {
            let (size, data) =
                if dims[0] > 0 && data.len() == (dims[0] * dims[1] * dims[2] * 4) as usize {
                    ([dims[1], dims[0], dims[2]], data)
                } else {
                    ([1, 1, 1], &[0.0f32; 4][..])
                };
            gpu.device.create_texture_with_data(
                &gpu.queue,
                &wgpu::TextureDescriptor {
                    label: Some("profile table"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: size[2],
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D3,
                    format: wgpu::TextureFormat::Rgba32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bytemuck::cast_slice(data),
            )
        };
        let (hs, lt) = (table(u.hue_sat, &p.hue_sat), table(u.look, &p.look));
        let out = texture(
            gpu,
            src.width(),
            src.height(),
            wgpu::TextureFormat::Rgba16Float,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.profile.run(
            gpu,
            &mut enc,
            u,
            [src.width(), src.height()],
            &[
                Res::View(&view(src)),
                Res::View(&view(&hs)),
                Res::View(&view(&lt)),
                Res::View(&view(&out)),
            ],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }

    /// `src`, developed, through a 3D LUT (`client/look.wgsl`), as a new texture.
    pub fn apply_look(&self, gpu: &Gpu, src: &wgpu::Texture, look: &Look) -> wgpu::Texture {
        let u: tonality_color::lut::LookParams = bytemuck::pod_read_unaligned(look.uniform);
        let n = look.size;
        let table = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("look lut"),
                size: wgpu::Extent3d {
                    width: n,
                    height: n,
                    depth_or_array_layers: n,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(look.table),
        );
        let out = texture(
            gpu,
            src.width(),
            src.height(),
            wgpu::TextureFormat::Rgba16Float,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.look.run(
            gpu,
            &mut enc,
            &u,
            [src.width(), src.height()],
            &[
                Res::View(&view(src)),
                Res::View(&view(&out)),
                Res::View(&view(&table)),
            ],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }

    /// `src`, the finished picture, through the channels' tool (`client/channels.wgsl`), as a new texture whose alpha
    /// is the picture's opacity.
    pub fn apply_channels(&self, gpu: &Gpu, src: &wgpu::Texture, uniform: &[u8]) -> wgpu::Texture {
        let u: tonality_color::channels::ChannelParams = bytemuck::pod_read_unaligned(uniform);
        let out = texture(
            gpu,
            src.width(),
            src.height(),
            wgpu::TextureFormat::Rgba16Float,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.channels.run(
            gpu,
            &mut enc,
            &u,
            [src.width(), src.height()],
            &[Res::View(&view(src)), Res::View(&view(&out))],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }

    /// `src` with its fringes taken out (`client/defringe.wgsl`), as a new texture. `frame_long` is the whole frame's
    /// long edge in pixels when `src` is a tile of it, so the reach is the whole frame's; 0 for a whole frame.
    pub fn apply_defringe(
        &self,
        gpu: &Gpu,
        src: &wgpu::Texture,
        uniform: &[u8],
        frame_long: f32,
    ) -> wgpu::Texture {
        let mut u: tonality_color::params::DefringeParams = bytemuck::pod_read_unaligned(uniform);
        u.reach[3] = frame_long;
        let out = texture(
            gpu,
            src.width(),
            src.height(),
            wgpu::TextureFormat::Rgba16Float,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.defringe.run(
            gpu,
            &mut enc,
            &u,
            [src.width(), src.height()],
            &[Res::View(&view(src)), Res::View(&view(&out))],
        );
        gpu.queue.submit([enc.finish()]);
        out
    }

    /// Develop a source texture into a new RGBA16F texture (display-linear).
    pub fn render(
        &self,
        gpu: &Gpu,
        src_tex: &wgpu::Texture,
        uniform: &[u8],
        lut: &[f32],
        masks: &Masks,
    ) -> Result<wgpu::Texture> {
        self.render_by(gpu, src_tex, uniform, lut, masks, false)
    }

    /// `render`, through the develop's compute entry (`client/develop.wgsl`'s `cs`, the kernel the phone runs as
    /// Metal) in place of the fragment pass: the same bind groups, the output written as a storage texture. The
    /// maths is one function in the shader, so the picture is the fragment pass's; the test
    /// `the_kernel_renders_the_fragment_passs_picture` holds it there. SDR only: the kernel has no HDR variant, as
    /// no video is rendered through it.
    pub fn render_kernel(
        &self,
        gpu: &Gpu,
        src_tex: &wgpu::Texture,
        uniform: &[u8],
        lut: &[f32],
        masks: &Masks,
    ) -> Result<wgpu::Texture> {
        if headroom(uniform) > 1.0 {
            bail!("the develop kernel renders SDR only");
        }
        self.render_by(gpu, src_tex, uniform, lut, masks, true)
    }

    fn render_by(
        &self,
        gpu: &Gpu,
        src_tex: &wgpu::Texture,
        uniform: &[u8],
        lut: &[f32],
        masks: &Masks,
        kernel: bool,
    ) -> Result<wgpu::Texture> {
        let expected = std::mem::size_of::<DevelopParams>();
        if uniform.len() != expected {
            bail!(
                "develop uniform must be {expected} bytes, got {}",
                uniform.len()
            );
        }
        // Fringes first, as the camera recorded them, then the camera profile: develop reads the result, as the
        // browser's does.
        let frame_long = if masks.params.frame[2] > 0.0 {
            masks.params.frame[2].max(masks.params.frame[3])
        } else {
            0.0
        };
        let defringed = masks
            .defringe
            .map(|u| self.apply_defringe(gpu, src_tex, u, frame_long));
        let src_tex = defringed.as_ref().unwrap_or(src_tex);
        let profiled = masks.profile.map(|p| self.apply_profile(gpu, src_tex, p));
        let src_tex = profiled.as_ref().unwrap_or(src_tex);
        // The whole frame makes its own adjacency map; a tile is given the whole frame's.
        let own_density = match (
            masks.density,
            needs_density_map(uniform) && masks.params.frame[2] == 0.0,
        ) {
            (None, true) => {
                let small = self.map_source(gpu, src_tex);
                Some(self.density_map(
                    gpu,
                    &small,
                    [src_tex.width(), src_tex.height()],
                    uniform,
                    lut,
                    masks,
                )?)
            }
            _ => None,
        };
        let density = masks
            .density
            .or(own_density.as_ref())
            .unwrap_or(&self.no_mask);
        let own_local =
            (masks.local.is_none() && needs_local_map(uniform) && masks.params.frame[2] == 0.0)
                .then(|| {
                    let small = self.map_source(gpu, src_tex);
                    self.local_map(gpu, &small, [src_tex.width(), src_tex.height()])
                });
        let own_haze = (masks.haze.is_none()
            && needs_haze_map(uniform)
            && masks.params.frame[2] == 0.0)
            .then(|| {
                let small = self.map_source(gpu, src_tex);
                self.haze_map(gpu, &small, [src_tex.width(), src_tex.height()], uniform)
            });
        let own_maps = Self::maps(
            gpu,
            masks.local.or(own_local.as_ref()),
            masks.haze.or(own_haze.as_ref().map(|(m, a)| (m, a))),
        );
        let maps = own_maps.as_ref().unwrap_or(&self.no_maps);
        let (w, h) = (src_tex.width(), src_tex.height());
        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let d = &gpu.device;
        let lut_tex = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("tone lut"),
                size: wgpu::Extent3d {
                    width: lut.len() as u32,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D1,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(lut),
        );
        let ubo = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("develop params"),
            contents: uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let out = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("developed"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: if kernel {
                wgpu::TextureUsages::STORAGE_BINDING
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            } | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mono_tex = mono_texture(gpu, masks.mono);
        let slide_exposures = slide_texture(gpu, "slide exposures", masks.slide_exposure);
        let slide_responses = slide_texture(gpu, "slide responses", masks.slide_response);
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("develop"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubo.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &src_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &lut_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &mono_tex.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&maps.create_view(
                        &wgpu::TextureViewDescriptor {
                            dimension: Some(wgpu::TextureViewDimension::D2Array),
                            ..Default::default()
                        },
                    )),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(
                        &density.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(
                        &slide_exposures.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(
                        &slide_responses.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let mask_ubo = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("develop masks"),
            contents: bytemuck::bytes_of(&masks.params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let views: Vec<wgpu::TextureView> = (0..MAX_MASKS)
            .map(|i| {
                masks
                    .textures
                    .get(i)
                    .copied()
                    .flatten()
                    .unwrap_or(&self.no_mask)
                    .create_view(&Default::default())
            })
            .collect();
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: mask_ubo.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&self.mask_sampler),
            },
        ];
        entries.extend(views.iter().enumerate().map(|(i, v)| wgpu::BindGroupEntry {
            binding: 2 + i as u32,
            resource: wgpu::BindingResource::TextureView(v),
        }));
        let own_curves =
            (masks.curves.len() == MAX_MASKS * LUT_SIZE).then(|| curves_texture(gpu, masks.curves));
        let curves_view = own_curves
            .as_ref()
            .unwrap_or(&self.identity_curves)
            .create_view(&Default::default());
        entries.push(wgpu::BindGroupEntry {
            binding: 2 + MAX_MASKS as u32,
            resource: wgpu::BindingResource::TextureView(&curves_view),
        });
        let mask_bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("develop masks"),
            layout: &self.mask_layout,
            entries: &entries,
        });
        let mut enc = d.create_command_encoder(&Default::default());
        if kernel {
            let out_view = out.create_view(&Default::default());
            let out_bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("develop kernel output"),
                layout: &self.out_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&out_view),
                }],
            });
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(self.kernel_pipeline.get_or_init(|| {
                let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("develop kernel"),
                    bind_group_layouts: &[
                        Some(&self.layout),
                        Some(&self.mask_layout),
                        Some(&self.out_layout),
                    ],
                    ..Default::default()
                });
                d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("develop kernel"),
                    layout: Some(&layout),
                    module: &self.module,
                    entry_point: Some("cs"),
                    compilation_options: Default::default(),
                    cache: None,
                })
            }));
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &mask_bind, &[]);
            pass.set_bind_group(2, &out_bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
        } else {
            let out_view = out.create_view(&Default::default());
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("develop"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &out_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(if headroom(uniform) > 1.0 {
                self.hdr_pipeline.get_or_init(|| {
                    develop_pipeline(gpu, &self.module, &self.pipeline_layout, true)
                })
            } else {
                &self.pipeline
            });
            pass.set_bind_group(0, &bind, &[]);
            pass.set_bind_group(1, &mask_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        // The look, then the channels, over the developed picture, as the browser applies them.
        let out = match &masks.look {
            Some(look) => self.apply_look(gpu, &out, look),
            None => out,
        };
        Ok(match masks.channels {
            Some(u) => self.apply_channels(gpu, &out, u),
            None => out,
        })
    }
}

/// The develop's render pipeline, for an HDR screen or not (`client/develop.wgsl`'s `HDR`).
fn develop_pipeline(
    gpu: &Gpu,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    hdr: bool,
) -> wgpu::RenderPipeline {
    let constants: &[(&str, f64)] = if hdr { &[("HDR", 1.0)] } else { &[] };
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if hdr { "develop, HDR" } else { "develop" }),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants,
                    ..Default::default()
                },
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
}

/// The headroom a develop uniform asks for (`DevelopParams::pipeline` w; 0 for SDR).
fn headroom(uniform: &[u8]) -> f32 {
    let at = std::mem::offset_of!(DevelopParams, pipeline) + 12;
    f32::from_le_bytes(uniform[at..at + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default tone uniform of a RAW, as `tonality_color::params::pack` writes it.
    fn default_tone() -> [f32; 4] {
        use tonality_color::params::CONTRAST_SCALE;
        let pivot = tonality_color::tone::pivot_for(-10.0, 6.5, CONTRAST_SCALE);
        [-10.0, 6.5, CONTRAST_SCALE as f32, pivot as f32]
    }

    /// Identity colour, default tone, black and white on panchromatic film with a developer of the given effects.
    fn mono_uniform(developer: [f32; 4]) -> Vec<u8> {
        let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
        p.wb_mul = [1.0; 3];
        p.exposure = 1.0;
        p.cam_to_work = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        p.work_to_disp = p.cam_to_work;
        p.tone = default_tone();
        p.mono = [1.0, tonality_color::spectral::GRID as f32, 0.0, 0.0];
        p.developer = developer;
        bytemuck::bytes_of(&p).to_vec()
    }

    /// A developer with adjacency lightens the bright side of an edge and darkens the dark side against their
    /// interiors; the standard one leaves both sides flat. A tile given the whole frame's map develops as the
    /// same part of the whole does.
    #[test]
    fn adjacency_sharpens_edges_and_a_tile_matches_the_whole() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (2048u32, 64u32);
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let v = if i % w < w / 2 { 0.03 } else { 0.4 };
                    [v, v, v, 0.0]
                })
                .collect(),
        };
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let table = tonality_color::spectral::mono_lut(
            "panchromatic",
            "none",
            &tonality_color::spectral::light("daylight", 6500.0).unwrap(),
        )
        .unwrap();
        let tex = crate::upload_rgba16(gpu, &src);
        let masks = Masks {
            mono: &table,
            ..Masks::none()
        };
        let at = |img: &RgbaF32, x: u32| img.data[((32 * img.width + x) * 4) as usize];
        // Reach: 0.1 mm on 36 mm, so about 5.7 pixels here; the edge at 1024.
        let standard = mono_uniform([0.0, 0.1 / 36.0, 1.0, 0.0]);
        let flat = crate::read_rgba16(
            gpu,
            &pass.render(gpu, &tex, &standard, &lut, &masks).unwrap(),
        )
        .unwrap();
        assert_eq!(at(&flat, 1030), at(&flat, 1900));
        assert_eq!(at(&flat, 1018), at(&flat, 100));
        let sharp = mono_uniform([0.35, 0.1 / 36.0, 1.0, 0.0]);
        let whole = crate::read_rgba16(gpu, &pass.render(gpu, &tex, &sharp, &lut, &masks).unwrap())
            .unwrap();
        assert!(
            at(&whole, 1027) > at(&whole, 1900) * 1.02,
            "bright side {} interior {}",
            at(&whole, 1027),
            at(&whole, 1900)
        );
        assert!(
            at(&whole, 1021) < at(&whole, 100) * 0.98,
            "dark side {} interior {}",
            at(&whole, 1021),
            at(&whole, 100)
        );
        eprintln!(
            "edge: bright {:.4} → {:.4}, dark {:.4} → {:.4}",
            at(&whole, 1900),
            at(&whole, 1027),
            at(&whole, 100),
            at(&whole, 1021)
        );
        assert!(
            (at(&whole, 1900) - at(&flat, 1900)).abs() < 2e-3,
            "interiors as they were"
        );
        // A tile at 960, 128 wide, its place in the frame and the whole frame's map given.
        let map = pass
            .density_map(
                gpu,
                &pass.map_source(gpu, &tex),
                [w, h],
                &sharp,
                &lut,
                &masks,
            )
            .unwrap();
        let cut = RgbaF32 {
            width: 128,
            height: h,
            data: (0..h)
                .flat_map(|y| {
                    src.data[((y * w + 960) * 4) as usize..((y * w + 1088) * 4) as usize].to_vec()
                })
                .collect(),
        };
        let mut placed = masks.params;
        placed.frame = [960.0, 0.0, w as f32, h as f32];
        let tile_masks = Masks {
            params: placed,
            density: Some(&map),
            ..Masks {
                mono: &table,
                ..Masks::none()
            }
        };
        let tile = crate::read_rgba16(
            gpu,
            &pass
                .render(
                    gpu,
                    &crate::upload_rgba16(gpu, &cut),
                    &sharp,
                    &lut,
                    &tile_masks,
                )
                .unwrap(),
        )
        .unwrap();
        let worst = (0..128)
            .map(|x| (at(&tile, x) - at(&whole, 960 + x)).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-3, "worst difference {worst}");
    }

    #[test]
    fn develops_on_the_gpu() {
        let gpu = match crate::test_gpu() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("skipping: {e}");
                return;
            }
        };
        eprintln!(
            "adapter: {} ({:?})",
            gpu.adapter_info.name, gpu.adapter_info.backend
        );
        let pass = DevelopPass::new(gpu).unwrap();
        // Identity-ish uniforms: unit WB, unit matrices, default tone.
        let mut u = vec![0u8; std::mem::size_of::<tonality_color::params::DevelopParams>()];
        let put = |u: &mut Vec<u8>, off: usize, v: &[f32]| {
            u[off..off + v.len() * 4].copy_from_slice(bytemuck::cast_slice(v))
        };
        put(&mut u, 0, &[1.0, 1.0, 1.0, 1.0]);
        put(
            &mut u,
            16,
            &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        );
        put(
            &mut u,
            64,
            &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
        );
        put(&mut u, 112, &default_tone());
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let src = RgbaF32 {
            width: 4,
            height: 2,
            data: [0.18f32, 0.18, 0.18, 0.0].repeat(8),
        };
        let out = pass.run(gpu, &src, &u, &lut).unwrap();
        assert_eq!(out.data.len(), 32);
        assert!(
            out.data[0] > 0.01 && out.data[0] < 1.0,
            "{:?}",
            &out.data[..4]
        );
    }

    /// The develop's compute entry (`cs`, the kernel the phone runs as Metal through `tonality-capture-msl`) renders
    /// the fragment pass's picture: both call the shader's one `develop` function, so on one device the bits are the
    /// same (a half-float ulp is allowed, should a driver contract the two stages' arithmetic apart). A synthetic
    /// frame through recipes that reach every table and map: the defaults; a RAW with exposure, a curve, the gamut
    /// map, the light controls, Texture, Clarity and Dehaze (the whole-frame maps), saturation and Vibrance; black
    /// and white on a developer with adjacency (the density map) and grain; a mask layer over a colour range with
    /// its own curve; a developed file.
    #[test]
    fn the_kernel_renders_the_fragment_passs_picture() {
        use tonality_color::color_range::{COLOR, ColorRange};
        use tonality_color::params::{EditParams, Grain, MaskAdjustment, Monochrome, Presence};
        use tonality_color::{DisplaySpace, SourceKind};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let cam = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let (w, h) = (48u32, 32u32);
        // A gradient of hue and light, a bright square and a dark one, so the edges give the maps work.
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (px, py) = (i % w, i / w);
                    let (x, y) = (px as f32 / (w - 1) as f32, py as f32 / (h - 1) as f32);
                    let light = 0.02 + 1.5 * y * y;
                    let mut c = [
                        light * (0.4 + 0.6 * x),
                        light * (0.5 + 0.5 * (1.0 - x)),
                        light * (0.3 + 0.7 * x * y),
                    ];
                    if (12..20).contains(&px) && (8..16).contains(&py) {
                        c = [3.0, 2.8, 2.5];
                    }
                    if (30..38).contains(&px) && (18..26).contains(&py) {
                        c = [0.01, 0.012, 0.015];
                    }
                    [c[0], c[1], c[2], 0.0]
                })
                .collect(),
        };
        let src_tex = crate::upload_rgba16(gpu, &src);
        // A mask that fades in from left to right.
        let mask_tex = crate::upload_rgba16(
            gpu,
            &RgbaF32 {
                width: w,
                height: h,
                data: (0..w * h)
                    .flat_map(|i| [(i % w) as f32 / (w - 1) as f32, 0.0, 0.0, 1.0])
                    .collect(),
            },
        );
        let mut light = EditParams::default();
        light.exposure.ev = 0.7;
        light.tone.curve = vec![[0.0, 0.0], [0.4, 0.45], [1.0, 1.0]];
        light.tone.gamut_map = 100.0;
        light.tone.highlights = -40.0;
        light.tone.shadows = 30.0;
        light.tone.contrast = 15.0;
        light.presence = Some(Presence {
            texture: 40.0,
            clarity: 50.0,
            dehaze: 30.0,
        });
        light.saturation = 20.0;
        light.vibrance = 25.0;
        let mono = EditParams {
            monochrome: Some(Monochrome {
                developer: "acutance".into(),
                development: 0.3,
                ..Default::default()
            }),
            grain: Some(Grain::default()),
            ..Default::default()
        };
        let masked = EditParams {
            masks: vec![MaskAdjustment {
                mask: COLOR.into(),
                amount: 100.0,
                exposure: 0.5,
                contrast: 20.0,
                saturation: 15.0,
                curve: vec![[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]],
                color: Some(ColorRange {
                    hue: 45.0,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut developed = EditParams::default();
        developed.exposure.ev = 0.3;
        developed.tone.curve = vec![[0.0, 0.0], [0.5, 0.45], [1.0, 1.0]];
        let recipes = [
            ("defaults", EditParams::default(), SourceKind::Raw),
            ("light, maps and colour", light, SourceKind::Raw),
            ("black and white, adjacency, grain", mono, SourceKind::Raw),
            ("a mask layer with a curve", masked, SourceKind::Raw),
            ("a developed file", developed, SourceKind::Developed),
        ];
        for (name, edit, kind) in recipes {
            let p = tonality_color::pack(&edit, &cam, kind, DisplaySpace::Srgb);
            let masks = Masks {
                params: p.masks,
                textures: vec![Some(&mask_tex)],
                curves: &p.mask_curves,
                mono: &p.mono_lut,
                ..Masks::none()
            };
            let fragment = crate::read_rgba16(
                gpu,
                &pass
                    .render(gpu, &src_tex, &p.uniform, &p.lut, &masks)
                    .unwrap(),
            )
            .unwrap();
            let kernel = crate::read_rgba16(
                gpu,
                &pass
                    .render_kernel(gpu, &src_tex, &p.uniform, &p.lut, &masks)
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(kernel.data.len(), fragment.data.len(), "{name}");
            // Something was rendered: not black, not flat.
            let (lo, hi) = fragment
                .data
                .iter()
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            assert!(hi > lo + 0.1, "{name}: a flat picture, {lo}…{hi}");
            let mut worst = (0.0f32, 0usize);
            let mut same = 0usize;
            for (i, (a, b)) in fragment.data.iter().zip(&kernel.data).enumerate() {
                let d = (a - b).abs();
                if d == 0.0 {
                    same += 1;
                }
                // A half float's ulp at this value: 2^(exponent − 10), at least the subnormal step.
                let ulp = (a.abs().max(b.abs()).log2().floor() - 10.0)
                    .exp2()
                    .max(2f32.powi(-24));
                assert!(
                    d <= ulp,
                    "{name}: component {i} differs, {a} against {b} (an ulp is {ulp})"
                );
                if d > worst.0 {
                    worst = (d, i);
                }
            }
            eprintln!(
                "{name}: {same} of {} components the same bits, the worst difference {} at {}",
                fragment.data.len(),
                worst.0,
                worst.1
            );
        }
    }

    /// An HDR develop (`Provided::headroom`): at headroom 1 every pixel is the SDR develop's, to the bit; at 4 the
    /// light past white is shown instead of rolled off, up to the headroom and no further, and grey stays where it
    /// was. For a RAW and for a developed file (a video frame is one), each with exposure raised so the shoulder
    /// acts, the gamut map on and a curve.
    #[test]
    fn headroom_shows_light_past_white_and_is_sdr_at_one() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let camera = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let levels = [0.0f32, 0.02, 0.18, 0.5, 1.0, 2.0, 4.0, 16.0];
        let src = RgbaF32 {
            width: levels.len() as u32 + 1,
            height: 1,
            data: levels
                .iter()
                .flat_map(|v| [*v, *v, *v, 0.0])
                .chain([1.6, 0.4, 0.1, 0.0])
                .collect(),
        };
        let lum = |img: &RgbaF32, i: usize| {
            let d = &img.data[i * 4..i * 4 + 3];
            0.2627 * d[0] + 0.678 * d[1] + 0.0593 * d[2]
        };
        for source in [
            tonality_color::SourceKind::Raw,
            tonality_color::SourceKind::Developed,
        ] {
            let mut edit = tonality_color::params::EditParams::default();
            edit.exposure.ev = 1.0;
            edit.tone.gamut_map = 100.0;
            edit.tone.curve = vec![[0.0, 0.0], [0.5, 0.55], [1.0, 1.0]];
            let develop = |headroom: f64| {
                let p = tonality_color::params::pack_with(
                    &edit,
                    &camera,
                    source,
                    tonality_color::DisplaySpace::Rec2020,
                    &tonality_color::params::Provided {
                        headroom,
                        ..Default::default()
                    },
                );
                pass.run(gpu, &src, &p.uniform, &p.lut).unwrap()
            };
            let (sdr, one, hdr) = (develop(0.0), develop(1.0), develop(4.0));
            assert_eq!(sdr.data, one.data, "{source:?}: headroom 1 is SDR");
            let top = (0..src.width as usize)
                .map(|i| lum(&sdr, i))
                .fold(0.0, f32::max);
            assert!(
                top <= 1.0 + 1e-3,
                "{source:?}: SDR tops out at white, {top}"
            );
            let bright = (0..src.width as usize)
                .map(|i| lum(&hdr, i))
                .fold(0.0, f32::max);
            assert!(
                bright > 2.0 && bright <= 4.0 + 1e-2,
                "{source:?}: HDR reaches past white, {bright}"
            );
            assert!(
                hdr.data.iter().all(|v| *v <= 4.0 + 1e-2),
                "{source:?}: clamped to the headroom"
            );
            // Rising with the light, as the SDR one does.
            for i in 1..levels.len() {
                assert!(
                    lum(&hdr, i) + 1e-4 >= lum(&hdr, i - 1),
                    "{source:?}: monotone at {i}"
                );
            }
            eprintln!(
                "{source:?}: grey {:.4} → {:.4}, brightest {top:.3} → {bright:.3}",
                lum(&sdr, 2),
                lum(&hdr, 2)
            );
        }
    }

    /// The pad's Y on the GPU is `tonality_color::jmh::to_white`: the colours at Y 100 are those at Y 0 taken toward
    /// white in J, M, h, the dark ones untouched.
    #[test]
    fn to_white_matches_the_cpu_in_jmh() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let camera = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let colours: [[f32; 3]; 6] = [
            [0.30, 0.22, 0.12],
            [0.12, 0.25, 0.30],
            [0.32, 0.30, 0.20],
            [0.28, 0.12, 0.26],
            [0.02, 0.01, 0.01],
            [0.18, 0.18, 0.18],
        ];
        let src = RgbaF32 {
            width: colours.len() as u32,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let develop = |to_white: f64| {
            let mut edit = tonality_color::params::EditParams::default();
            edit.tone.to_white = to_white;
            let p = tonality_color::params::pack(
                &edit,
                &camera,
                tonality_color::SourceKind::Raw,
                tonality_color::DisplaySpace::Srgb,
            );
            pass.run(gpu, &src, &p.uniform, &p.lut).unwrap()
        };
        let (off, on) = (develop(0.0), develop(100.0));
        let to_2020 = tonality_color::mat::inverse(&tonality_color::mat::REC2020_TO_SRGB);
        let mut bleached = 0;
        for i in 0..colours.len() {
            let o: [f64; 3] = std::array::from_fn(|k| off.data[i * 4 + k] as f64);
            if o.iter().any(|v| *v <= 1e-3 || *v >= 0.97) {
                continue; // clipped at the output: not comparable through the matrix
            }
            let want = tonality_color::mat::apply(
                &tonality_color::mat::REC2020_TO_SRGB,
                &tonality_color::jmh::to_white(tonality_color::mat::apply(&to_2020, &o), 1.0),
            );
            let got: [f64; 3] = std::array::from_fn(|k| on.data[i * 4 + k] as f64);
            for k in 0..3 {
                assert!(
                    (got[k] - want[k]).abs() < 3e-3,
                    "colour {i}: {got:?} against {want:?}"
                );
            }
            if (got[0] - o[0]).abs() + (got[2] - o[2]).abs() > 0.01 {
                bleached += 1;
            }
        }
        assert!(
            bleached >= 2,
            "only {bleached} colours were bright enough to bleach"
        );
    }

    /// The look stage on the GPU (`develop/look.wgsl`'s `scene_look`) is `tonality_color::jmh::scene_look`: the
    /// mixer's bands in J, M, h and Vibrance, on scene-referred colours dark to bright.
    #[test]
    fn the_look_stage_matches_the_cpu() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let colours: Vec<[f32; 4]> = [
            [0.30, 0.10, 0.05],
            [0.04, 0.08, 0.35],
            [0.20, 0.18, 0.16],
            [0.05, 0.25, 0.06],
            [1.60, 0.90, 0.30],
            [0.02, 0.015, 0.03],
            [0.18, 0.18, 0.18],
            [0.25, 0.22, 0.02],
        ]
        .map(|c| [c[0], c[1], c[2], 0.0])
        .to_vec();
        let mut bands = [[0.0f64; 4]; 8];
        bands[0] = [0.1, 0.3, -0.05, 0.0];
        bands[5] = [0.3, -0.4, 0.08, 0.0];
        bands[3] = [-0.2, 0.2, 0.0, 0.0];
        let wgsl_bands = bands
            .iter()
            .map(|b| format!("vec4f({}, {}, {}, 0.0)", b[0], b[1], b[2]))
            .collect::<Vec<_>>()
            .join(", ");
        for (on, vibrance) in [(true, 0.0), (false, 0.7), (true, -0.5)] {
            let body = format!(
                "let mixer = array<vec4f, 8>({wgsl_bands});\n  out = vec4f(scene_look(v.xyz, mixer, {on}, {vibrance:.3}), 1.0);"
            );
            let got = crate::run_function(gpu, "develop/look.wgsl", &body, &colours).unwrap();
            for (c, g) in colours.iter().zip(&got) {
                let want = tonality_color::jmh::scene_look(
                    [c[0] as f64, c[1] as f64, c[2] as f64],
                    &bands,
                    on,
                    vibrance,
                );
                for k in 0..3 {
                    assert!(
                        (g[k] as f64 - want[k]).abs() < 2e-3 * want[k].abs().max(0.05),
                        "{c:?} ({on}, {vibrance}): {g:?} against {want:?}"
                    );
                }
            }
        }
    }

    /// Gamut mapping on the GPU is `tonality_color::jmh::gamut_map`: Display P3 colours beyond sRGB, developed for an
    /// sRGB display, land where the reference puts them; at 0 the output is the per-channel clip, bit for bit as before.
    #[test]
    fn gamut_mapping_matches_the_cpu_in_jmh() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let camera = tonality_color::camera::SourceSpace::DisplayP3.camera_color();
        let colours: [[f32; 3]; 5] = [
            [0.03, 0.30, 0.03],
            [0.30, 0.005, 0.01],
            [0.25, 0.22, 0.008],
            [0.02, 0.25, 0.20],
            [0.10, 0.10, 0.10],
        ];
        let src = RgbaF32 {
            width: colours.len() as u32,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let develop = |gamut: f64, display| {
            let mut edit = tonality_color::params::EditParams::default();
            edit.tone.gamut_map = gamut;
            let p = tonality_color::params::pack(
                &edit,
                &camera,
                tonality_color::SourceKind::Raw,
                display,
            );
            pass.run(gpu, &src, &p.uniform, &p.lut).unwrap()
        };
        // The working colours, read back through a display wide enough to hold them.
        let wide = develop(0.0, tonality_color::DisplaySpace::DisplayP3);
        let mapped = develop(100.0, tonality_color::DisplaySpace::Srgb);
        let p3_to_2020 = tonality_color::mat::inverse(&tonality_color::mat::REC2020_TO_P3);
        let mut moved = 0;
        for i in 0..colours.len() {
            let w: [f64; 3] = std::array::from_fn(|k| wide.data[i * 4 + k] as f64);
            if w.iter().any(|v| *v <= 1e-3 || *v >= 0.97) {
                eprintln!("colour {i} skipped: {w:?} in P3");
                continue; // clipped in P3 already: the working colour is not recoverable
            }
            let c = tonality_color::mat::apply(&p3_to_2020, &w);
            let want =
                tonality_color::jmh::gamut_map(c, &tonality_color::mat::REC2020_TO_SRGB, 1.0)
                    .map(|v| v.clamp(0.0, 1.0));
            let got: [f64; 3] = std::array::from_fn(|k| mapped.data[i * 4 + k] as f64);
            for k in 0..3 {
                assert!(
                    (got[k] - want[k]).abs() < 4e-3,
                    "colour {i}: {got:?} against {want:?}"
                );
            }
            let plain = tonality_color::mat::apply(&tonality_color::mat::REC2020_TO_SRGB, &c);
            if plain.iter().any(|v| *v < -0.01) {
                moved += 1;
            }
        }
        assert!(moved >= 2, "only {moved} colours were beyond sRGB");
        // At 0, the per-channel clip as before.
        let clipped = develop(0.0, tonality_color::DisplaySpace::Srgb);
        assert!(clipped.data.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    /// `local_contrast` in `develop/local.wgsl` is what `tonality_color::params::local_contrast_stops` says, pixel
    /// for pixel, at either Clarity: a map of known coefficients, a grey ramp, and develop's halation pass, which
    /// hands back the light as Texture and Clarity leave it.
    #[test]
    fn local_contrast_is_its_mirror() {
        use tonality_color::params::{CLARITY_VERSION, Presence, local_contrast_stops};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (64u32, 4u32);
        // Grey from 11 stops under grey to 4.5 over, along the row.
        let level = |x: u32| 0.18 * (-11.0 + 15.5 * x as f32 / (w - 1) as f32).exp2();
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let v = level(i % w);
                    [v, v, v, 0.0]
                })
                .collect(),
        };
        let (coef, wide) = ([0.9f32, -0.2, 0.7, -0.8], [0.4f32, -1.5]);
        let map = gpu.device.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 2,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(
                &[
                    vec![coef; (w * h) as usize].concat(),
                    vec![[wide[0], wide[1], 0.0, 0.0]; (w * h) as usize].concat(),
                ]
                .concat(),
            ),
        );
        let exposure = 1.5f32;
        let tone = [-5.8f32, 4.65];
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let tex = crate::upload_rgba16(gpu, &src);
        let mut worst = 0.0f64;
        let mut rest = None;
        for (texture, clarity, version) in [
            (0.0, 0.0, CLARITY_VERSION),
            (0.0, 100.0, CLARITY_VERSION),
            (0.0, 30.0, CLARITY_VERSION),
            (40.0, -70.0, CLARITY_VERSION),
            (-20.0, 60.0, CLARITY_VERSION - 1),
        ] {
            let local = Presence::uniform(
                Some(&Presence {
                    texture,
                    clarity,
                    dehaze: 0.0,
                }),
                version,
            );
            let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
            p.wb_mul = [1.0; 3];
            p.exposure = exposure;
            p.cam_to_work = [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ];
            p.work_to_disp = p.cam_to_work;
            p.tone = [tone[0], tone[1], 1.0, 0.0];
            p.local = local;
            // The halation map's pass: the light as it stands before film, red channel.
            p.film[2] = 1.0;
            p.mono[2] = 1.0;
            let out = crate::read_rgba16(
                gpu,
                &pass
                    .render(
                        gpu,
                        &tex,
                        bytemuck::bytes_of(&p),
                        &lut,
                        &Masks {
                            local: Some(&map),
                            ..Masks::none()
                        },
                    )
                    .unwrap(),
            )
            .unwrap();
            // The ramp as the source holds it (half floats), developed with neither: what the others are against.
            if rest.is_none() {
                rest = Some(out);
                continue;
            }
            let at_rest = rest.as_ref().unwrap();
            for x in 0..w {
                let i = ((w + x) * 4) as usize;
                let v = at_rest.data[i] as f64 / exposure as f64;
                let got = (out.data[i] as f64 / at_rest.data[i] as f64).log2();
                let l = v.max(2f64.powi(-12)).log2();
                let want = local_contrast_stops(
                    l,
                    (exposure as f64 * v).max(2f64.powi(-12)).log2(),
                    coef.map(f64::from),
                    [wide[0] as f64, wide[1] as f64],
                    local,
                    [tone[0] as f64, tone[1] as f64],
                );
                worst = worst.max((got - want).abs());
                assert!(
                    (got - want).abs() < 4e-3,
                    "Texture {texture}, Clarity {clarity} at version {version}, x {x}: {got} against {want}"
                );
            }
        }
        eprintln!("worst {worst:.5} stops");
    }

    /// Clarity raises middle-scale detail in stops and leaves a hard edge with little halo (before process version
    /// 14, and from it at +30); at rest the pass is the one before, bit for bit; a tile given the whole frame's map
    /// develops as that part of the whole does.
    #[test]
    fn clarity_raises_middle_detail_without_halos() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (2048u32, 128u32);
        // Left: a ripple of ±0.15 stop, 60 px across, round mid grey. Right: two flats meeting at a 3.3-stop edge.
        let level = |x: u32| -> f32 {
            if x < 700 {
                0.18 * (0.15 * (x as f32 * std::f32::consts::TAU / 60.0).sin()).exp2()
            } else if x < 1400 {
                0.05
            } else {
                0.5
            }
        };
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let v = level(i % w);
                    [1.3 * v, v, 0.8 * v, 0.0]
                })
                .collect(),
        };
        let uniform = |local: [f32; 4]| {
            let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
            p.wb_mul = [1.0; 3];
            p.exposure = 1.0;
            p.cam_to_work = [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ];
            p.work_to_disp = p.cam_to_work;
            p.tone = default_tone();
            p.local = local;
            bytemuck::bytes_of(&p).to_vec()
        };
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let tex = crate::upload_rgba16(gpu, &src);
        let develop = |u: &[u8]| {
            crate::read_rgba16(
                gpu,
                &pass.render(gpu, &tex, u, &lut, &Masks::none()).unwrap(),
            )
            .unwrap()
        };
        let at = |img: &RgbaF32, x: u32| img.data[((64 * img.width + x) * 4 + 1) as usize];
        let rest = develop(&uniform([0.0, 0.0, 0.0, 0.0]));
        let off = develop(&uniform([0.0, 0.0, 1.0, 0.0]));
        assert!(
            (0..w).all(|x| at(&rest, x) == at(&off, x)),
            "both bands at 0 change nothing"
        );
        let clear = develop(&uniform([0.0, 1.0, 1.0, 0.0]));
        // The ripple's swing, in stops of the output, over two periods away from the ends.
        let swing = |img: &RgbaF32| {
            let v: Vec<f32> = (300..420).map(|x| at(img, x).log2()).collect();
            v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
        };
        let (before, after) = (swing(&rest), swing(&clear));
        // Each side of the edge, 8 px from it, against its own interior.
        let halo = |img: &RgbaF32| {
            (
                at(img, 1392) / at(img, 1000) - 1.0,
                at(img, 1408) / at(img, 1800) - 1.0,
            )
        };
        eprintln!(
            "ripple {before:.3} → {after:.3} stops; edge {:?} → {:?}",
            halo(&rest),
            halo(&clear)
        );
        assert!(
            after > 1.6 * before,
            "clarity raised the ripple {before} → {after}"
        );
        // A 3.3-stop edge at full Clarity: the guided filter's windows that straddle it leave about a tenth of a
        // stop on each side, 8 px out — measured through the tone map, whose straight segment above grey shows
        // the bright side's stop for stop — and bounded here so it can't grow unnoticed.
        let (d, b) = halo(&clear);
        assert!(d.abs() < 0.12 && b.abs() < 0.09, "halo {d} {b}");
        // From process version 14 (`CLARITY_VERSION`): +30 raises the ripple less than the old +100 and leaves the
        // edge as clean; +100 raises it about twice as far, and its halo, which a strong Clarity is expected to
        // show, stays bounded.
        let calibrated = |clarity: f64| {
            develop(&uniform(tonality_color::params::Presence::uniform(
                Some(&tonality_color::params::Presence {
                    clarity,
                    ..Default::default()
                }),
                tonality_color::params::CLARITY_VERSION,
            )))
        };
        let (gentle, strong) = (calibrated(30.0), calibrated(100.0));
        eprintln!(
            "version 14: +30 ripple {:.3}, edge {:?}; +100 ripple {:.3}, edge {:?}",
            swing(&gentle),
            halo(&gentle),
            swing(&strong),
            halo(&strong)
        );
        // Measured 0.393 and 0.823 stops against 0.287 at rest and 0.494 at the old +100; edges, 8 px out, about
        // a tenth of a stop at +30 (as the old +100) and a third at +100.
        assert!(swing(&gentle) > 1.2 * before && swing(&gentle) < after);
        assert!(swing(&strong) > 1.5 * after, "+100 {}", swing(&strong));
        let (d, b) = halo(&gentle);
        assert!(d.abs() < 0.12 && b.abs() < 0.09, "+30 halo {d} {b}");
        let (d, b) = halo(&strong);
        assert!(d.abs() < 0.45 && b.abs() < 0.4, "+100 halo {d} {b}");
        let fine = develop(&uniform([1.0, 0.0, 1.0, 0.0]));
        eprintln!(
            "texture: ripple {:.3} stops, edge {:?}",
            swing(&fine),
            halo(&fine)
        );
        let (d, b) = halo(&fine);
        assert!(d.abs() < 0.05 && b.abs() < 0.05, "texture halo {d} {b}");
        // A tile at 1300, 256 wide, given the whole frame's map.
        let small = pass.map_source(gpu, &tex);
        let map = pass.local_map(gpu, &small, [w, h]);
        let cut = RgbaF32 {
            width: 256,
            height: h,
            data: (0..h)
                .flat_map(|y| {
                    src.data[((y * w + 1300) * 4) as usize..((y * w + 1556) * 4) as usize].to_vec()
                })
                .collect(),
        };
        let mut params: tonality_color::params::MaskParams = bytemuck::Zeroable::zeroed();
        params.frame = [1300.0, 0.0, w as f32, h as f32];
        // Both Clarities: before process version 14, and from it, which reads the map's second layer.
        let wide = tonality_color::params::Presence::uniform(
            Some(&tonality_color::params::Presence {
                clarity: 100.0,
                ..Default::default()
            }),
            tonality_color::params::CLARITY_VERSION,
        );
        for (local, whole) in [([0.0, 1.0, 1.0, 0.0], &clear), (wide, &strong)] {
            let tile = crate::read_rgba16(
                gpu,
                &pass
                    .render(
                        gpu,
                        &crate::upload_rgba16(gpu, &cut),
                        &uniform(local),
                        &lut,
                        &Masks {
                            params,
                            local: Some(&map),
                            ..Masks::none()
                        },
                    )
                    .unwrap(),
            )
            .unwrap();
            let worst = (0..256)
                .map(|x| (at(&tile, x) - at(whole, 1300 + x)).abs())
                .fold(0.0, f32::max);
            assert!(worst < 1e-3, "worst difference {worst}");
        }
    }

    /// Highlights at −100 on a bright region with a ripple in it, next to a dark one: toned per pixel the ripple
    /// loses contrast with the level; with the detail kept the level moves the same and the ripple keeps most of
    /// its swing; nothing crosses the edge; and at 0 the pass is the per-pixel one bit for bit.
    #[test]
    fn light_by_region_keeps_a_regions_texture() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (2048u32, 128u32);
        // Left: a ripple of ±0.15 stop, 60 px across, 2½ stops over grey. Right: a flat 1½ stops under it.
        let level = |x: u32| -> f32 {
            if x < 1024 {
                0.18 * (2.5 + 0.15 * (x as f32 * std::f32::consts::TAU / 60.0).sin()).exp2()
            } else {
                0.18 * (-1.5f32).exp2()
            }
        };
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let v = level(i % w);
                    [v, v, v, 0.0]
                })
                .collect(),
        };
        let uniform = |light: [f32; 4]| {
            let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
            p.wb_mul = [1.0; 3];
            p.exposure = 1.0;
            p.cam_to_work = [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ];
            p.work_to_disp = p.cam_to_work;
            p.tone = default_tone();
            p.local = [0.0, 0.0, if light[3] > 0.0 { 1.0 } else { 0.0 }, 0.0];
            p.light = light;
            bytemuck::bytes_of(&p).to_vec()
        };
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let tex = crate::upload_rgba16(gpu, &src);
        let develop = |u: &[u8]| {
            crate::read_rgba16(
                gpu,
                &pass.render(gpu, &tex, u, &lut, &Masks::none()).unwrap(),
            )
            .unwrap()
        };
        let at = |img: &RgbaF32, x: u32| img.data[((64 * img.width + x) * 4 + 1) as usize];
        // The ripple's swing and its middle, in stops of the output, over two periods away from the ends.
        let ripple = |img: &RgbaF32| {
            let v: Vec<f32> = (420..540).map(|x| at(img, x).log2()).collect();
            let (hi, lo) = (
                v.iter().cloned().fold(f32::MIN, f32::max),
                v.iter().cloned().fold(f32::MAX, f32::min),
            );
            (hi - lo, (hi + lo) / 2.0)
        };
        let rest = develop(&uniform([0.0; 4]));
        let pixel = develop(&uniform([-0.75, 0.0, 0.0, 0.0]));
        let region = develop(&uniform([-0.75, 0.0, 0.0, 1.0]));
        let ((s0, m0), (s1, m1), (s2, m2)) = (ripple(&rest), ripple(&pixel), ripple(&region));
        eprintln!(
            "ripple at rest {s0:.3} @ {m0:.3}; per pixel {s1:.3} @ {m1:.3}; by region {s2:.3} @ {m2:.3}"
        );
        assert!(m1 < m0 - 0.3, "Highlights brought the region down");
        assert!((m2 - m1).abs() < 0.05, "by region, as far: {m1} {m2}");
        assert!(s1 < 0.5 * s0, "per pixel, the ripple flattens: {s0} → {s1}");
        assert!(s2 > 0.75 * s0, "by region, it keeps its swing: {s0} → {s2}");
        // The dark side, well below the ramp, is left alone right up to the edge.
        let spill = (1032..1100)
            .map(|x| (at(&region, x) / at(&rest, x)).log2().abs())
            .fold(0.0, f32::max);
        assert!(
            spill < 0.02,
            "the bright side's change crossed the edge: {spill}"
        );
        // Keeping nothing is the per-pixel pass, with or without the map.
        let mut none = uniform([-0.75, 0.0, 0.0, 0.0]);
        let p: &mut DevelopParams = bytemuck::from_bytes_mut(&mut none);
        p.local[2] = 1.0;
        let none = develop(&none);
        assert!((0..w).all(|x| at(&none, x) == at(&pixel, x)));
    }

    /// A scene hazed by Koschmieder's model over a depth ramp under a sky, with a known airlight: Dehaze finds the airlight,
    /// and its develop is much nearer the haze-free scene's than the hazy one's is; −100 takes it further away; a
    /// tile given the whole frame's map develops as that part of the whole does.
    #[test]
    fn dehaze_recovers_a_hazed_scene() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (1024u32, 512u32);
        let air = [0.55f32, 0.6, 0.65];
        let hash = |mut s: u64| {
            s = s.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 10_000) as f32 / 10_000.0
        };
        // Coloured cells 32 px square, each with one channel near black, as outdoor scenes have (the prior).
        let clear = |x: u32, y: u32| -> [f32; 3] {
            let k = ((y / 32) * 64 + x / 32) as u64;
            let mut c = [
                0.05 + 0.4 * hash(k * 3),
                0.05 + 0.4 * hash(k * 3 + 1),
                0.05 + 0.4 * hash(k * 3 + 2),
            ];
            c[(hash(k * 7) * 3.0) as usize % 3] = 0.01;
            c
        };
        // Depth grows left to right: transmission from 0.95 to 0.25.
        let t_at = |x: u32| (-(0.05 + 1.33 * x as f32 / w as f32)).exp();
        let image = |hazy: bool| RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    // The top eighth is sky: nothing but air, hazy or not.
                    let t = if y < h / 8 {
                        0.0
                    } else if hazy {
                        t_at(x)
                    } else {
                        1.0
                    };
                    let j = clear(x, y);
                    [0, 1, 2]
                        .map(|c| j[c] * t + air[c] * (1.0 - t))
                        .into_iter()
                        .chain([0.0])
                        .collect::<Vec<_>>()
                })
                .collect(),
        };
        let uniform = |dehaze: f32| {
            let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
            p.wb_mul = [1.0; 3];
            p.exposure = 1.0;
            p.cam_to_work = [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ];
            p.work_to_disp = p.cam_to_work;
            p.tone = default_tone();
            p.local = [0.0, 0.0, 0.0, dehaze];
            bytemuck::bytes_of(&p).to_vec()
        };
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let (hazy, truth) = (
            crate::upload_rgba16(gpu, &image(true)),
            crate::upload_rgba16(gpu, &image(false)),
        );
        let develop = |tex: &wgpu::Texture, u: &[u8]| {
            crate::read_rgba16(
                gpu,
                &pass.render(gpu, tex, u, &lut, &Masks::none()).unwrap(),
            )
            .unwrap()
        };
        let reference = develop(&truth, &uniform(0.0));
        // Mean absolute difference from the haze-free render, away from the frame's edges.
        let err = |img: &RgbaF32| {
            let mut e = 0.0;
            let mut n = 0.0;
            for y in (40..h - 40).step_by(4) {
                for x in (40..w - 40).step_by(4) {
                    for c in 0..3 {
                        let i = ((y * w + x) * 4 + c) as usize;
                        e += (img.data[i] - reference.data[i]).abs() as f64;
                        n += 1.0;
                    }
                }
            }
            e / n
        };
        let as_is = err(&develop(&hazy, &uniform(0.0)));
        let removed = err(&develop(&hazy, &uniform(1.0)));
        let added = err(&develop(&hazy, &uniform(-1.0)));
        let small = pass.map_source(gpu, &hazy);
        let (map, found) = pass.haze_map(gpu, &small, [w, h], &uniform(1.0));
        let found = crate::read_rgba32(gpu, &found).unwrap();
        eprintln!(
            "airlight {:?} (truth {air:?}); error from the clear scene: hazy {as_is:.4}, dehazed {removed:.4}, doubled {added:.4}",
            &found.data[..3]
        );
        for (got, want) in found.data.iter().zip(air) {
            assert!(
                (got / want - 1.0).abs() < 0.1,
                "airlight {:?}",
                &found.data[..3]
            );
        }
        assert!(
            removed < 0.5 * as_is,
            "dehazed {removed} against hazy {as_is}"
        );
        assert!(added > 1.2 * as_is, "doubled {added} against hazy {as_is}");
        // A tile at 600, 200 wide, given the whole frame's map.
        let whole = develop(&hazy, &uniform(1.0));
        let src = image(true);
        let cut = RgbaF32 {
            width: 200,
            height: h,
            data: (0..h)
                .flat_map(|y| {
                    src.data[((y * w + 600) * 4) as usize..((y * w + 800) * 4) as usize].to_vec()
                })
                .collect(),
        };
        let mut params: tonality_color::params::MaskParams = bytemuck::Zeroable::zeroed();
        params.frame = [600.0, 0.0, w as f32, h as f32];
        let found_tex =
            crate::haze::one_texel(gpu, [found.data[0], found.data[1], found.data[2], 1.0]);
        let tile = crate::read_rgba16(
            gpu,
            &pass
                .render(
                    gpu,
                    &crate::upload_rgba16(gpu, &cut),
                    &uniform(1.0),
                    &lut,
                    &Masks {
                        params,
                        haze: Some((&map, &found_tex)),
                        ..Masks::none()
                    },
                )
                .unwrap(),
        )
        .unwrap();
        let at = |img: &RgbaF32, x: u32| img.data[((256 * img.width + x) * 4 + 1) as usize];
        let worst = (0..200)
            .map(|x| (at(&tile, x) - at(&whole, 600 + x)).abs())
            .fold(0.0, f32::max);
        assert!(worst < 1e-3, "worst difference {worst}");
    }

    /// The camera profile pass does what `tonality_color::dcp::apply` does on the CPU: a table that turns hues 30°
    /// and halves saturation, through the matrices `pack` makes from a forward matrix, on a few camera colours.
    #[test]
    fn the_profile_pass_matches_the_cpu() {
        use tonality_color::dcp::{HsvTable, Profile};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let dims = [12u32, 6, 1];
        let table = HsvTable {
            dims,
            data: (0..dims[0] * dims[1])
                .flat_map(|_| [30.0, 0.5, 1.0])
                .collect(),
            srgb: false,
        };
        let mut camera = tonality_color::camera::SourceSpace::Srgb.camera_color();
        camera.as_shot_mul = [2.0, 1.0, 1.5];
        camera.profile = Some(Box::new(Profile {
            name: "test".into(),
            forward: vec![(
                6504.0,
                [[0.6, 0.25, 0.11], [0.25, 0.73, 0.02], [0.02, 0.1, 0.70]],
            )],
            hue_sat: vec![(6504.0, table.clone())],
            look: None,
        }));
        let edit = tonality_color::params::EditParams {
            camera_profile: Some(tonality_color::params::FILE_PROFILE.into()),
            ..Default::default()
        };
        let packed = tonality_color::params::pack(
            &edit,
            &camera,
            tonality_color::SourceKind::Raw,
            tonality_color::DisplaySpace::Srgb,
        );
        let p = packed.profile.expect("a profile pass");
        let u: &tonality_color::params::ProfileParams = bytemuck::from_bytes(&p.uniform);
        // The last is neutral once white-balanced by [2, 1, 1.5].
        let colours = [
            [0.2f32, 0.3, 0.1],
            [0.05, 0.1, 0.3],
            [0.3, 0.3, 0.2],
            [0.05, 0.1, 0.1 / 1.5],
        ];
        let src = RgbaF32 {
            width: 4,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let out = crate::read_rgba16(
            gpu,
            &pass.apply_profile(gpu, &crate::upload_rgba16(gpu, &src), &p),
        )
        .unwrap();
        let m = |a: &[[f32; 4]; 3]| -> [[f64; 3]; 3] {
            std::array::from_fn(|r| std::array::from_fn(|c| a[c][r] as f64))
        };
        let (to, from) = (m(&u.to_prophoto), m(&u.from_prophoto));
        for (i, c) in colours.iter().enumerate() {
            let w = [0, 1, 2].map(|k| c[k] as f64 * u.wb[k] as f64);
            let pp = tonality_color::mat::apply(&to, &w);
            let back = tonality_color::mat::apply(&from, &tonality_color::dcp::apply(&table, pp));
            let want = [0, 1, 2].map(|k| back[k] / u.wb[k] as f64);
            for (k, want) in want.iter().enumerate() {
                let got = out.data[i * 4 + k] as f64;
                assert!(
                    (got - want).abs() < 2e-3 * want.abs().max(0.05),
                    "{c:?}: {got} against {want}"
                );
            }
        }
        // A neutral stays neutral (no hue to turn, no saturation to halve).
        let grey = &out.data[12..15];
        assert!(
            (grey[0] - 0.05).abs() < 1e-3
                && (grey[1] - 0.1).abs() < 1e-3
                && (grey[2] - 0.1 / 1.5).abs() < 1e-3,
            "{grey:?}"
        );
    }

    /// Defringe takes a purple fringe beside a black-to-white edge to neutral at its own luminance, and leaves a
    /// large purple patch, with no edge within reach of its middle, as it was.
    #[test]
    fn defringe_takes_fringes_and_leaves_purple_things() {
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (512u32, 256u32);
        let purple = [0.45f32, 0.25, 0.65];
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let c = if y < 128 {
                        // An edge at x = 256, a fringe in the two pixels beside it on the bright side.
                        if x < 256 {
                            [0.02, 0.02, 0.02]
                        } else if x < 258 {
                            purple
                        } else {
                            [0.8, 0.8, 0.8]
                        }
                    } else {
                        // A purple thing, 200 px wide, on mid grey.
                        if (156..356).contains(&x) {
                            purple
                        } else {
                            [0.2, 0.2, 0.2]
                        }
                    };
                    [c[0], c[1], c[2], 0.0]
                })
                .collect(),
        };
        let mut d: DevelopParams = bytemuck::Zeroable::zeroed();
        d.wb_mul = [1.0; 3];
        d.cam_to_work = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        let u = tonality_color::params::Defringe::uniform(
            Some(&tonality_color::params::Defringe {
                purple: 100.0,
                ..Default::default()
            }),
            &d,
        )
        .unwrap();
        let out = crate::read_rgba16(
            gpu,
            &pass.apply_defringe(gpu, &crate::upload_rgba16(gpu, &src), &u, 0.0),
        )
        .unwrap();
        let at =
            |x: u32, y: u32| &out.data[((y * w + x) * 4) as usize..((y * w + x) * 4 + 3) as usize];
        let spread = |c: &[f32]| {
            c.iter().cloned().fold(f32::MIN, f32::max) - c.iter().cloned().fold(f32::MAX, f32::min)
        };
        let fringe = at(256, 64);
        eprintln!("fringe {fringe:?}, purple thing {:?}", at(256, 192));
        assert!(spread(fringe) < 0.02, "the fringe is neutral: {fringe:?}");
        let y = 0.2627 * purple[0] + 0.678 * purple[1] + 0.0593 * purple[2];
        assert!((fringe[1] - y).abs() < 0.01, "at its own luminance");
        let thing = at(256, 192);
        assert!(
            (thing[0] - 0.45).abs() < 1e-3 && (thing[2] - 0.65).abs() < 1e-3,
            "the purple thing keeps its colour: {thing:?}"
        );
    }

    /// A colour range's uniformity at full strength, through a mask covering everything: patches of different
    /// hues all come out at the range's centre hue, their saturations closer together, their lightness kept.
    #[test]
    fn uniformity_pulls_hue_and_saturation_to_the_centre() {
        use tonality_color::color_range::{COLOR, ColorRange, oklch};
        use tonality_color::params::MaskAdjustment;
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let patches = [
            [0.30f32, 0.15, 0.10],
            [0.30, 0.20, 0.08],
            [0.25, 0.12, 0.14],
            [0.20, 0.16, 0.10],
        ];
        let (w, h) = (patches.len() as u32 * 8, 8u32);
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let c = patches[((i % w) / 8) as usize];
                    [c[0], c[1], c[2], 0.0]
                })
                .collect(),
        };
        let cam = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let render = |uniform: f64| {
            let layer = MaskAdjustment {
                mask: COLOR.into(),
                amount: 100.0,
                color: Some(ColorRange {
                    hue: 45.0,
                    uniformity_hue: uniform,
                    uniformity_saturation: uniform,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let edit = tonality_color::EditParams {
                masks: vec![layer],
                ..Default::default()
            };
            let p = tonality_color::pack(
                &edit,
                &cam,
                tonality_color::SourceKind::Raw,
                tonality_color::DisplaySpace::Srgb,
            );
            let white = crate::upload_rgba16(
                gpu,
                &RgbaF32 {
                    width: 4,
                    height: 4,
                    data: vec![1.0; 64],
                },
            );
            let masks = Masks {
                params: p.masks,
                textures: vec![Some(&white)],
                curves: &p.mask_curves,
                ..Masks::none()
            };
            let out = crate::read_rgba16(
                gpu,
                &pass
                    .render(
                        gpu,
                        &crate::upload_rgba16(gpu, &src),
                        &p.uniform,
                        &p.lut,
                        &masks,
                    )
                    .unwrap(),
            )
            .unwrap();
            (0..patches.len())
                .map(|k| {
                    let i = ((4 * w + k as u32 * 8 + 4) * 4) as usize;
                    oklch([out.data[i], out.data[i + 1], out.data[i + 2]])
                })
                .collect::<Vec<_>>()
        };
        let (before, after) = (render(0.0), render(100.0));
        println!("before {before:?}\nafter  {after:?}");
        let spread = |v: &[[f32; 3]], k: usize| {
            v.iter().map(|c| c[k]).fold(f32::MIN, f32::max)
                - v.iter().map(|c| c[k]).fold(f32::MAX, f32::min)
        };
        for c in &after {
            let d = ((c[2] - 45.0 + 540.0).rem_euclid(360.0) - 180.0).abs();
            assert!(d < 1.5, "hue {} isn't the centre's", c[2]);
        }
        let sat = |v: &[[f32; 3]]| v.iter().map(|c| c[1] / c[0]).collect::<Vec<_>>();
        let (sb, sa) = (sat(&before), sat(&after));
        let range = |v: &[f32]| {
            v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
        };
        assert!(
            range(&sa) < range(&sb) * 0.2,
            "saturations closer: {sb:?} → {sa:?}"
        );
        for (b, a) in before.iter().zip(&after) {
            assert!(
                (a[0] - b[0]).abs() < 0.01,
                "lightness kept: {} → {}",
                b[0],
                a[0]
            );
        }
        assert!(spread(&before, 2) > 10.0, "the patches did differ in hue");
    }

    /// The look pass is `tonality_color::lut::sample` on the GPU: a graded table through the sRGB curve matches
    /// the CPU's tetrahedral sample, half the amount sits between, and none leaves even out-of-gamut colour be.
    #[test]
    fn look_matches_the_cpu_lut() {
        use tonality_color::lut::{CubeLut, LookLut, LutSpace, sample};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let n = 17u32;
        let m = (n - 1) as f32;
        let lut = CubeLut {
            title: None,
            size: n,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
            table: (0..n * n * n)
                .map(|i| {
                    let c = [i % n, (i / n) % n, i / (n * n)].map(|v| v as f32 / m);
                    // A warm, contrasty grade, not separable by channel.
                    [
                        (c[0] * 0.9 + c[1] * 0.15).powf(1.2).min(1.0),
                        (c[1] * 0.95 + 0.03 * c[2]).powf(1.1),
                        (c[2] * 0.8 + 0.1 * c[0]).powf(0.9),
                    ]
                })
                .collect(),
        };
        let colours: Vec<[f32; 3]> = vec![
            [0.0, 0.0, 0.0],
            [0.18, 0.18, 0.18],
            [0.7, 0.2, 0.05],
            [0.03, 0.4, 0.9],
            [1.0, 1.0, 1.0],
            [1.3, -0.05, 0.2],
        ];
        let src = RgbaF32 {
            width: colours.len() as u32,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let tex = crate::upload_rgba16(gpu, &src);
        let table = lut.rgba();
        let run = |amount: f64| {
            let look = LookLut {
                amount,
                space: LutSpace::Srgb,
                ..Default::default()
            };
            let u = look
                .uniform(tonality_color::DisplaySpace::Srgb, &lut.header())
                .unwrap_or_else(|| vec![0; 1]);
            if u.len() == 1 {
                return src.clone();
            }
            let out = pass.apply_look(
                gpu,
                &tex,
                &Look {
                    uniform: &u,
                    size: n,
                    table: &table,
                },
            );
            crate::read_rgba16(gpu, &out).unwrap()
        };
        let (enc, dec) = (
            tonality_color::lut::srgb_encode,
            tonality_color::lut::srgb_decode,
        );
        let full = run(100.0);
        let half = run(50.0);
        for (i, c) in colours.iter().enumerate() {
            let e = c.map(enc);
            let want = sample(&lut, e).map(dec);
            let got = &full.data[i * 4..i * 4 + 3];
            for k in 0..3 {
                // f16 storage of the input and output: a few thousandths at most.
                assert!(
                    (got[k] - want[k]).abs() < 4e-3,
                    "{c:?}: {got:?} vs {want:?}"
                );
            }
            let g = sample(&lut, e);
            let mid: [f32; 3] = std::array::from_fn(|k| dec(0.5 * (e[k] + g[k])));
            let held: [f32; 3] = std::array::from_fn(|k| 0.5 * (c[k] - c[k].clamp(0.0, 1.0)));
            for k in 0..3 {
                let h = half.data[i * 4 + k];
                assert!(
                    (h - (mid[k] + held[k])).abs() < 4e-3,
                    "{c:?} at 50: {h} vs {}",
                    mid[k] + held[k]
                );
            }
        }
        // An amount just above zero is all but the input, out of gamut too: nothing is clipped on the way.
        let faint = run(0.01);
        for (a, b) in faint.data.chunks(4).zip(src.data.chunks(4)) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() < 4e-3, "{a:?} vs {b:?}");
            }
        }
    }

    /// A soft proof's gamut warning: where the table's alpha marks a colour, the warning paints it mid grey, and
    /// with the warning off the proof is the table's colour alone.
    #[test]
    fn proof_warning_paints_what_the_table_marks() {
        use tonality_color::lut::{CubeHeader, proof_uniform, srgb_decode};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let n = 9u32;
        let m = (n - 1) as f32;
        // An identity, its alpha marking every node with red over three quarters.
        let table: Vec<f32> = (0..n * n * n)
            .flat_map(|i| {
                let c = [i % n, (i / n) % n, i / (n * n)].map(|v| v as f32 / m);
                [c[0], c[1], c[2], if c[0] > 0.75 { 1.0 } else { 0.0 }]
            })
            .collect();
        let header = CubeHeader {
            size: n,
            domain_min: [0.0; 3],
            domain_max: [1.0; 3],
        };
        let colours = [[0.9f32, 0.1, 0.1], [0.2, 0.3, 0.4]];
        let src = RgbaF32 {
            width: 2,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let tex = crate::upload_rgba16(gpu, &src);
        let run = |warn: bool| {
            let u = proof_uniform(tonality_color::DisplaySpace::Srgb, &header, warn);
            let look = Look {
                uniform: &u,
                size: n,
                table: &table,
            };
            crate::read_rgba16(gpu, &pass.apply_look(gpu, &tex, &look)).unwrap()
        };
        let (on, off) = (run(true), run(false));
        let grey = srgb_decode(0.5);
        for (k, (&marked, &kept)) in colours[0].iter().zip(&colours[1]).enumerate() {
            assert!((on.data[k] - grey).abs() < 2e-3, "{:?}", &on.data[..3]);
            assert!((off.data[k] - marked).abs() < 4e-3, "{:?}", &off.data[..3]);
            assert!((on.data[4 + k] - kept).abs() < 4e-3, "{:?}", &on.data[4..7]);
        }
    }
    /// The develop pass renders a colour stock as `slide::Slide` does on the CPU: the same two tables, read the
    /// same way. A made-up stock through stand-in standards — the chain is what is being checked. At amount 0
    /// the pass is the neutral rendering, bit for bit.
    #[test]
    fn a_spectral_stock_develops_as_its_chain_does() {
        use tonality_color::params::DevelopParams;
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let file = tonality_color::stock::StockFile::parse(include_bytes!(
            "../../color/testdata/synthetic-colour-stock.json"
        ))
        .unwrap();
        let stock = tonality_color::slide::Slide::from_stock(&file).unwrap();
        let (meter, light) = tonality_color::slide::stand_in_standards();
        // 33³ rather than the full 65³, which costs a debug build most of a minute: the coarser lattice is most of
        // the margin below (at 65³ every colour here is within 0.06 stop).
        let profile = stock.profile_sized(&meter, &light, 33);
        let exposures = stock.exposure_lut(&light);
        let colours: [[f32; 3]; 5] = [
            [0.18, 0.18, 0.18],
            [0.04, 0.04, 0.04],
            [0.6, 0.6, 0.6],
            [0.45, 0.12, 0.1],
            [0.1, 0.2, 0.5],
        ];
        let src = RgbaF32 {
            width: colours.len() as u32,
            height: 1,
            data: colours
                .iter()
                .flat_map(|c| [c[0], c[1], c[2], 0.0])
                .collect(),
        };
        let mut p: DevelopParams = bytemuck::Zeroable::zeroed();
        p.wb_mul = [1.0; 3];
        p.exposure = 1.0;
        p.cam_to_work = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        p.work_to_disp = p.cam_to_work;
        p.tone = [-10.0, 6.5, 7.0, 0.5];
        p.slide = [
            1.0,
            tonality_color::spectral::GRID as f32,
            profile.side as f32,
            0.0,
        ];
        p.slide_log_h = [
            profile.offsets[0],
            profile.offsets[1],
            profile.offsets[2],
            profile.scale,
        ];
        // The tone controls at their defaults, in a developed file's terms: the identity, so what comes out is
        // the chain's own colour.
        p.slide_tone = [0.0, 0.0, 0.0, 1.0];
        let lut: Vec<f32> = (0..4096).map(|i| i as f32 / 4095.0).collect();
        let tex = crate::upload_rgba16(gpu, &src);
        let masks = Masks {
            slide_exposure: &exposures,
            slide_response: &profile.response,
            ..Masks::none()
        };
        let on = bytemuck::bytes_of(&p).to_vec();
        let out =
            crate::read_rgba16(gpu, &pass.render(gpu, &tex, &on, &lut, &masks).unwrap()).unwrap();
        for (i, c) in colours.iter().enumerate() {
            let want = stock.render(c.map(|v| v as f64), &light, &meter, &light);
            let got = [out.data[i * 4], out.data[i * 4 + 1], out.data[i * 4 + 2]];
            eprintln!("{c:?} → gpu {got:?}, chain {want:?}");
            for k in 0..3 {
                // In stops, so a dark slide is held to the same relative accuracy as a bright one. rgba16float
                // output and the table's 33³ lattice are what the margin is for.
                let off = (got[k].max(1e-6) as f64 / want[k].max(1e-6)).log2().abs();
                assert!(
                    off < 0.08,
                    "{c:?} channel {k}: gpu {} chain {} ({off:+.3} stop)",
                    got[k],
                    want[k]
                );
            }
        }
        // A stock's output is a rendered picture, so Blacks and Whites grade it — the identity at their
        // defaults (asserted above, against the chain), and they must bite when moved.
        let dark = |img: &RgbaF32| img.data[4 + 1]; // the near-black patch's green
        let mut lifted = p;
        lifted.slide_tone = [0.6, 0.0, 0.0, 1.0]; // Blacks up
        let raised = crate::read_rgba16(
            gpu,
            &pass
                .render(gpu, &tex, bytemuck::bytes_of(&lifted), &lut, &masks)
                .unwrap(),
        )
        .unwrap();
        assert!(
            dark(&raised) > dark(&out) + 1e-4,
            "Blacks must lift the shadows: {} against {}",
            dark(&raised),
            dark(&out)
        );

        // Amount 0 is the neutral rendering, untouched.
        let mut off_params = p;
        off_params.slide = [0.0; 4];
        let off = crate::read_rgba16(
            gpu,
            &pass
                .render(gpu, &tex, bytemuck::bytes_of(&off_params), &lut, &masks)
                .unwrap(),
        )
        .unwrap();
        let plain = crate::read_rgba16(
            gpu,
            &pass
                .render(
                    gpu,
                    &tex,
                    bytemuck::bytes_of(&off_params),
                    &lut,
                    &Masks::none(),
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            off.data, plain.data,
            "a stock at amount 0 renders as if it were not there"
        );
    }

    /// Colour film's grain per dye layer: on flat grey, one grain moves red, green and blue together (their
    /// correlation near 1), a grain per layer moves them apart — independent in the working space where the
    /// layers are, and on screen negatively correlated by the Rec.2020 → sRGB matrix's negative terms, film's own
    /// interlayer coupling left out — and the picture's level is what one grain leaves it at (grain
    /// keeps the mean exposure; the tone curve then bends it the same way for both).
    #[test]
    fn grain_per_dye_layer_decorrelates_the_channels() {
        use tonality_color::params::{Film, Grain};
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (256u32, 256u32);
        let src = RgbaF32 {
            width: w,
            height: h,
            data: [0.12f32, 0.12, 0.12, 0.0].repeat((w * h) as usize),
        };
        let cam = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let render = |layered: bool, amount: f64| {
            let edit = tonality_color::EditParams {
                film: Some(Film {
                    interlayer: 0.0,
                    ..Film::default()
                }),
                grain: Some(Grain {
                    amount,
                    size: 0.0,
                    layered,
                }),
                ..Default::default()
            };
            let p = tonality_color::pack(
                &edit,
                &cam,
                tonality_color::SourceKind::Raw,
                tonality_color::DisplaySpace::Srgb,
            );
            pass.run(gpu, &src, &p.uniform, &p.lut).unwrap()
        };
        let stats = |img: &RgbaF32| {
            let n = (w * h) as f64;
            let mean: [f64; 3] =
                std::array::from_fn(|k| img.data.chunks(4).map(|p| p[k] as f64).sum::<f64>() / n);
            let cov = |a: usize, b: usize| {
                img.data
                    .chunks(4)
                    .map(|p| (p[a] as f64 - mean[a]) * (p[b] as f64 - mean[b]))
                    .sum::<f64>()
                    / n
            };
            (mean, cov(0, 1) / (cov(0, 0) * cov(1, 1)).sqrt())
        };
        let (flat, _) = stats(&render(false, 0.0));
        let (m1, r1) = stats(&render(false, 100.0));
        let (m3, r3) = stats(&render(true, 100.0));
        println!(
            "one grain: mean {m1:?} corr {r1:.3}; per layer: mean {m3:?} corr {r3:.3}; no grain {flat:?}"
        );
        assert!(r1 > 0.9, "one grain moves the channels together: {r1}");
        assert!(r3 < 0.0, "a grain per layer moves them apart: {r3}");
        assert!(flat[0] > m1[0], "grain against no grain: {flat:?}");
        for k in 0..3 {
            assert!(
                (m3[k] / m1[k] - 1.0).abs() < 0.01,
                "channel {k}: {} against one grain's {}",
                m3[k],
                m1[k]
            );
        }
    }

    /// Halation: around a bright square on a dark field, film with halation glows red just outside the square —
    /// a little green, no blue — while far from it the picture is what it was without.
    #[test]
    fn halation_glows_red_beside_bright_things() {
        use tonality_color::params::Film;
        let Ok(gpu) = crate::test_gpu() else {
            return eprintln!("skipping: no GPU");
        };
        let pass = DevelopPass::new(gpu).unwrap();
        let (w, h) = (512u32, 512u32);
        let src = RgbaF32 {
            width: w,
            height: h,
            data: (0..w * h)
                .flat_map(|i| {
                    let (x, y) = (i % w, i / w);
                    let v = if (248..264).contains(&x) && (248..264).contains(&y) {
                        40.0
                    } else {
                        0.01
                    };
                    [v, v, v, 0.0]
                })
                .collect(),
        };
        let cam = tonality_color::camera::SourceSpace::Srgb.camera_color();
        let tex = crate::upload_rgba16(gpu, &src);
        let render = |halation: f64| {
            let edit = tonality_color::EditParams {
                film: Some(Film {
                    interlayer: 0.0,
                    halation,
                    ..Film::default()
                }),
                // The glow as the film puts it, through the rendering that keeps each pixel's colour: a new
                // edit's compresses a red beyond the display at its lightness, which lifts green with it.
                tone: tonality_color::params::Tone {
                    per_channel: 0.0,
                    to_white: 0.0,
                    gamut_map: 0.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let p = tonality_color::pack(
                &edit,
                &cam,
                tonality_color::SourceKind::Raw,
                tonality_color::DisplaySpace::Srgb,
            );
            let out = pass
                .render(gpu, &tex, &p.uniform, &p.lut, &Masks::none())
                .unwrap();
            crate::read_rgba16(gpu, &out).unwrap()
        };
        let (off, on) = (render(0.0), render(100.0));
        let at = |img: &RgbaF32, x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [img.data[i], img.data[i + 1], img.data[i + 2]]
        };
        let (near_off, near_on) = (at(&off, 265, 256), at(&on, 265, 256));
        let (far_off, far_on) = (at(&off, 40, 40), at(&on, 40, 40));
        println!("beside: {near_off:?} → {near_on:?}; far: {far_off:?} → {far_on:?}");
        assert!(
            near_on[0] > near_off[0] * 1.5,
            "red glows beside the square"
        );
        assert!(
            near_on[0] - near_off[0] > 3.0 * (near_on[1] - near_off[1]).max(0.0),
            "red far more than green"
        );
        assert!(
            (near_on[2] - near_off[2]).abs() < (near_on[0] - near_off[0]) * 0.2,
            "little blue"
        );
        for k in 0..3 {
            assert!(
                (far_on[k] - far_off[k]).abs() < 0.01 * far_off[k].max(1e-3) + 1e-4,
                "far away, as it was"
            );
        }
    }
}
