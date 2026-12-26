// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! One frame of a take's mosaic → HLG planes, on wgpu. The passes, their sizes and their uniforms are the phone's
//! (`RawDeveloper.swift` with its tiles and every optimisation, after `MosaicCodec.swift`'s unpacking), which are
//! Tonalité's ingest: a change there is a change here. The pixels are all the WGSL's.
//!
//! The full size runs Tonalité's ingest as this server has it (`Ingest::demosaic_texture`, its passes), not the
//! phone's tiles: the tiles (`ios/rcd_hlg_biplanar.wgsl` after `ingest/rcd_conv_tile.wgsl`, as the phone's kernels
//! were built from Tonalité's `perf/rcd-fill-tile`) swap red and blue at green pixels, which a flat colour shows
//! (`the_full_size_of_one_colour_is_that_colour`). The passes are what the tiles were made to equal to the bit.
//!
//! | Size | Passes | Picture from 4224 × 3024 |
//! |---|---|---|
//! | full | unpack, Tonalité's ingest (normalise, highlight pyramid, RCD), HLG | 4216 × 3016 |
//! | half, highlights | unpack, normalise, highlight pyramid, `half_hlg` | 2112 × 1512 |
//! | half | `mosaic_half_hlg` alone | 2112 × 1512 |
//! | grey, combined | `mosaic_combined_hlg` alone (`shaders/raw/grey.wgsl`) | 4224 × 3024 |

use crate::gpu::{self, Kernels, Readback};
use crate::take::{MosaicFrame, MosaicLayout};
use anyhow::{Result, bail};
use bytemuck::bytes_of;
use std::cell::RefCell;
use tonality_capture_shaders::{Btp2Params, GreyParams, HalfParams, OutputParams};
use tonality_engine::Gpu;
use tonality_engine::ingest::{IngestParams, Scratch};
use wgpu::TextureFormat as F;

/// What the develop makes of the mosaic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Tonalité's RAW ingest in full: every sensel a pixel, demosaiced by RCD.
    Full,
    /// One pixel for each 2 × 2 block, with no demosaic (`shaders/raw/half.wgsl`). `highlights`: after Tonalité's
    /// normalisation, hot pixels and highlight reconstruction, else straight from the mosaic's planes in one
    /// pass. `aligned`: red and blue brought to the middle of their block.
    Half { highlights: bool, aligned: bool },
    /// Every sensel read as grey, times its colour's correction, at the sensor's whole size (`shaders/raw/grey.wgsl`):
    /// alone, or given the half size's colour (`colour`). `local`: each sensel also corrected by the half size's
    /// colour where it lies, so that a patch of colour reads as grey. `aligned`: the half size's red and blue brought
    /// to the middle of their block.
    Grey {
        colour: bool,
        local: bool,
        aligned: bool,
    },
}

impl Size {
    pub fn name(self) -> &'static str {
        match self {
            Size::Full => "full",
            Size::Half {
                highlights: true, ..
            } => "half, highlights reconstructed",
            Size::Half {
                highlights: false, ..
            } => "half",
            Size::Grey {
                colour: false,
                local: false,
                ..
            } => "grey",
            Size::Grey {
                colour: false,
                local: true,
                ..
            } => "grey, corrected locally",
            Size::Grey {
                colour: true,
                local: false,
                ..
            } => "combined",
            Size::Grey {
                colour: true,
                local: true,
                ..
            } => "combined, corrected locally",
        }
    }
}

/// The output's chroma layout, as `Biplanar.swift`'s: which kernel writes it, and what ffmpeg calls its planes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chroma {
    C420,
    C422,
    C444,
}

impl Chroma {
    /// The output kernels' names end in it: `rcd_hlg_p210`.
    pub fn suffix(self) -> &'static str {
        match self {
            Chroma::C420 => "p010",
            Chroma::C422 => "p210",
            Chroma::C444 => "p410",
        }
    }

    /// ffmpeg's name for a developed picture as this crate hands it over: three planes, luma, Cb, Cr, each code
    /// in the low ten bits of sixteen. It is what its software encoders take as it is.
    pub fn pix_fmt(self) -> &'static str {
        match self {
            Chroma::C420 => "yuv420p10le",
            Chroma::C422 => "yuv422p10le",
            Chroma::C444 => "yuv444p10le",
        }
    }

    /// The chroma plane's size, in pairs of samples, for a luma plane of `w` × `h`.
    pub fn plane(self, [w, h]: [u32; 2]) -> [u32; 2] {
        match self {
            Chroma::C420 => [w / 2, h / 2],
            Chroma::C422 => [w / 2, h],
            Chroma::C444 => [w, h],
        }
    }

    /// The bytes of a frame of `size`: the luma plane and the two chroma planes, or the chroma plane's pairs.
    pub fn frame_bytes(self, size: [u32; 2]) -> usize {
        let [cw, ch] = self.plane(size);
        2 * (size[0] * size[1]) as usize + 4 * (cw * ch) as usize
    }
}

/// XYZ (D65) → linear BT.2020 (ITU-R BT.2020's primaries and white).
const TO_BT2020: [f32; 9] = [
    1.7166512, -0.3556708, -0.2533663, -0.6666844, 1.6164812, 0.0157685, 0.0176399, -0.0427706,
    0.9421031,
];

/// `OutputParams::to_output`: white-balanced camera RGB → scene-linear BT.2020 at HLG's scale, diffuse white (1
/// after the camera's gain) at E = 0.2647, 75 % signal (ITU-R BT.2408), with `exposure` stops on top. Column by
/// column, as a `mat3x3f` lies.
pub fn to_output(matrix: &[f32; 9], gain: f32, exposure: f32) -> [[f32; 4]; 3] {
    let scale = tonality_color::params::CAPTURE_SCALE as f32 * gain * 2f32.powf(exposure);
    let mut m = [0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            for k in 0..3 {
                m[3 * r + c] += TO_BT2020[3 * r + k] * matrix[3 * k + c];
            }
        }
    }
    std::array::from_fn(|c| [m[c] * scale, m[3 + c] * scale, m[6 + c] * scale, 0.0])
}

/// The textures Tonalité's ingest passes between its kernels.
struct Ingest {
    sensels: wgpu::Texture,
    norm: wgpu::Texture,
    cfa: wgpu::Texture,
    levels: Vec<wgpu::Texture>,
    assembled: Vec<wgpu::Texture>,
}

/// The full size: the unpacked mosaic, and Tonalité's ingest that develops it.
struct Full {
    sensels: wgpu::Texture,
    ingest: tonality_engine::ingest::Ingest,
    /// The ingest's textures, kept from one frame to the next.
    scratch: RefCell<Scratch>,
}

fn view(t: &wgpu::Texture) -> wgpu::TextureView {
    t.create_view(&Default::default())
}

/// A take's develop: made once for a layout, a size and a chroma layout, then given each frame.
pub struct Developer<'g> {
    gpu: &'g Gpu,
    kernels: Kernels,
    pub layout: MosaicLayout,
    pub size: Size,
    pub chroma: Chroma,
    /// `IngestParams::clip`, the normalised level a sample counts as clipped from. Tonalité measures it for each
    /// photo; for video it must not move from frame to frame. 0.98, as on the phone, is what its rule gives a
    /// frame whose channels all reach the declared white.
    pub clip: f32,
    /// Stops of exposure on top of the camera's gain.
    pub exposure: f32,
    /// The grey: each colour's correction, blue, the green of the even rows, the green of the odd rows, red (the
    /// take's `grey.json`, `grey::Corrections`).
    pub gains: [f32; 4],
    /// The grey given colour: added to both sides of the colour's ratio (`GreyParams::floor`).
    pub floor: f32,
    /// The developed frame: the sensor's, less the crop to Tonalité's RGGB phase.
    developed: [u32; 2],
    /// The picture written.
    pub output: [u32; 2],
    src_luma: wgpu::Texture,
    src_chroma: wgpu::Texture,
    ingest: Option<Ingest>,
    full: Option<Full>,
    luma: wgpu::Texture,
    chroma_plane: wgpu::Texture,
    read: [Readback; 2],
}

/// RCD's outermost rows and columns are off colour (it has no neighbours there): the full-size picture leaves
/// three out on each side, as the phone's does.
const BORDER: u32 = 3;

impl<'g> Developer<'g> {
    /// The picture a take of that layout develops to.
    pub fn size_of(layout: &MosaicLayout, size: Size) -> [u32; 2] {
        let [w, h] = layout.developed_size();
        match size {
            Size::Full => [(w - 2 * BORDER) / 2 * 2, (h - 2 * BORDER) / 2 * 2],
            Size::Half { .. } => layout.plane_size(),
            Size::Grey { .. } => {
                let [pw, ph] = layout.plane_size();
                [2 * pw, 2 * ph]
            }
        }
    }

    pub fn new(gpu: &'g Gpu, layout: &MosaicLayout, size: Size, chroma: Chroma) -> Result<Self> {
        layout.check()?;
        let [w, h] = layout.developed_size();
        let output = Self::size_of(layout, size);
        if output[0] < 2 || output[1] < 2 || output[0] % 2 != 0 || output[1] % 2 != 0 {
            bail!(
                "a {} × {} picture is too small or odd",
                output[0],
                output[1]
            );
        }
        let sfx = chroma.suffix();
        let last = match size {
            Size::Full => format!("hlg_{sfx}"),
            Size::Half {
                highlights: true, ..
            } => format!("half_hlg_{sfx}"),
            Size::Half {
                highlights: false, ..
            } => format!("mosaic_half_hlg_{sfx}"),
            Size::Grey { .. } => format!("mosaic_combined_hlg_{sfx}"),
        };
        let mut names: Vec<&str> = vec![&last];
        let passes = matches!(
            size,
            Size::Half {
                highlights: true,
                ..
            }
        );
        if size == Size::Full {
            names.push("mosaic_unpack");
        }
        if passes {
            names.extend([
                "mosaic_unpack",
                "normalize_half",
                "hilite_reduce_tile",
                "hilite_assemble",
                "hilite_doub_assemble",
                "hilite_doub",
            ]);
        }
        let kernels = Kernels::new(gpu, &names)?;
        let full = match size {
            Size::Full => Some(Full {
                sensels: gpu::texture(gpu, w, h, F::R32Uint),
                ingest: tonality_engine::ingest::Ingest::new(gpu)?,
                scratch: RefCell::default(),
            }),
            _ => None,
        };

        let ingest = passes.then(|| {
            // The pyramid: half size, then halved (rounding up) while both sides exceed 1, fifteen levels at most.
            let (mut pw, mut ph) = (w / 2, h / 2);
            let mut levels = vec![gpu::texture(gpu, pw, ph, F::Rgba32Float)];
            while pw > 1 && ph > 1 && levels.len() < 15 {
                (pw, ph) = ((pw - 1) / 2 + 1, (ph - 1) / 2 + 1);
                levels.push(gpu::texture(gpu, pw, ph, F::Rgba32Float));
            }
            let assembled = levels[..levels.len() - 1]
                .iter()
                .map(|l| gpu::texture(gpu, l.width(), l.height(), F::Rgba32Float))
                .collect();
            Ingest {
                sensels: gpu::texture(gpu, w, h, F::R32Uint),
                norm: gpu::texture(gpu, w, h, F::R32Float),
                cfa: gpu::texture(gpu, w, h, F::R32Float),
                levels,
                assembled,
            }
        });

        let luma = gpu::texture(gpu, output[0], output[1], F::R32Uint);
        let [cw, ch] = chroma.plane(output);
        let chroma_plane = gpu::texture(gpu, cw, ch, F::Rg32Uint);
        Ok(Self {
            gpu,
            kernels,
            layout: layout.clone(),
            size,
            chroma,
            clip: 0.98,
            exposure: 0.0,
            gains: [1.0; 4],
            floor: GREY_FLOOR,
            developed: [w, h],
            output,
            src_luma: gpu::upload(gpu, layout.movie_width, layout.movie_height, F::R16Uint),
            src_chroma: {
                let [cw, ch] = layout
                    .movie_chroma()
                    .plane([layout.movie_width, layout.movie_height]);
                gpu::upload(gpu, cw, ch, F::Rg16Uint)
            },
            ingest,
            full,
            read: [Readback::new(gpu, &luma), Readback::new(gpu, &chroma_plane)],
            luma,
            chroma_plane,
        })
    }

    /// The bytes of a decoded frame of the mosaic: its luma plane, then its chroma plane's pairs.
    pub fn input_bytes(&self) -> usize {
        self.layout.movie_frame_bytes()
    }

    /// The bytes of a developed frame, in `chroma.pix_fmt()`.
    pub fn output_bytes(&self) -> usize {
        self.chroma.frame_bytes(self.output)
    }

    /// `IngestParams` as `RawDeveloper.ingestParams` fills it: the frames arrive white-balanced, on the RGGB
    /// phase after the crop.
    fn ingest_params(&self, in_size: [u32; 2], out_size: [u32; 2]) -> IngestParams {
        let (black, white) = self.layout.levels();
        let mut pattern = [[0u32; 4]; 9];
        for i in 0..36 {
            // 6 × 6 colour indices after the crop, row-major: R 0, G 1, B 2, G2 3.
            pattern[i / 4][i % 4] = [[0, 1], [3, 2]][(i / 6) % 2][(i % 6) % 2];
        }
        IngestParams {
            in_size,
            out_size,
            black: [black; 4],
            wb: [1.0; 4],
            white,
            clip: self.clip,
            desat: 0.3,
            _unused: 0.0,
            sensor: 0,
            _p: [0; 3],
            pattern,
        }
    }

    fn encode(&self, enc: &mut wgpu::CommandEncoder, frame: &MosaicFrame) {
        let (gpu, k, l) = (self.gpu, &self.kernels, &self.layout);
        let [w, h] = self.developed;
        let plane = l.plane_size();
        let sfx = self.chroma.suffix();
        let to_output = to_output(&frame.matrix, frame.gain, self.exposure);
        let (luma, chroma) = (view(&self.luma), view(&self.chroma_plane));
        let (src_luma, src_chroma) = (view(&self.src_luma), view(&self.src_chroma));
        let half_grid = [plane[0] / 2, plane[1] / 2];

        let Some(t) = &self.ingest else {
            let (black, white) = l.levels();
            if let Size::Grey {
                colour,
                local,
                aligned,
            } = self.size
            {
                // The grey straight from the mosaic's planes: a block of sensels → the same block of the picture.
                let mut p = grey_params(l, self.gains, aligned, local);
                p.colour = u32::from(colour);
                p.floor = self.floor;
                p.to_output = to_output;
                k.get(&format!("mosaic_combined_hlg_{sfx}")).dispatch(
                    gpu,
                    enc,
                    &[bytes_of(&l.params([0; 2], [0; 2])), bytes_of(&p)],
                    &[&src_luma, &src_chroma, &luma, &chroma],
                    plane,
                );
                return;
            }
            // The half size straight from the mosaic's planes.
            let Size::Half { aligned, .. } = self.size else {
                unreachable!()
            };
            let p = HalfParams {
                plane_size: plane,
                in_size: [0; 2],
                origin: [0; 2],
                aligned: u32::from(aligned),
                _pad0: 0,
                black,
                white,
                _pad1: 0,
                _pad2: 0,
                to_output,
            };
            k.get(&format!("mosaic_half_hlg_{sfx}")).dispatch(
                gpu,
                enc,
                &[bytes_of(&l.params([0; 2], [0; 2])), bytes_of(&p)],
                &[&src_luma, &src_chroma, &luma, &chroma],
                half_grid,
            );
            return;
        };

        let with = |i: [u32; 2], o: [u32; 2]| self.ingest_params(i, o);
        let size = |t: &wgpu::Texture| [t.width(), t.height()];
        let (hw, hh) = (w / 2, h / 2);
        // A tiled kernel runs 16 × 16 invocations for each tile: 32 × 32 pixels, or 32 × 16 for RCD's discriminators.
        let tiles = |w: u32, h: u32, tall: u32| [w.div_ceil(32) * 16, h.div_ceil(tall) * 16];
        let (sensels, norm, cfa) = (view(&t.sensels), view(&t.norm), view(&t.cfa));

        k.get("mosaic_unpack").dispatch(
            gpu,
            enc,
            &[bytes_of(&l.params(MosaicLayout::ORIGIN, [w, h]))],
            &[&src_luma, &src_chroma, &sensels],
            plane,
        );
        // The normalisation and the highlight pyramid's first level in one pass.
        k.get("normalize_half").dispatch(
            gpu,
            enc,
            &[bytes_of(&with([w, h], [hw, hh]))],
            &[&sensels, &norm, &view(&t.levels[0])],
            tiles(w, h, 32),
        );
        // Highlight reconstruction.
        for i in 1..t.levels.len() {
            let (p, c) = (&t.levels[i - 1], &t.levels[i]);
            k.get("hilite_reduce_tile").dispatch(
                gpu,
                enc,
                &[bytes_of(&with(size(p), size(c)))],
                &[&view(p), &view(c)],
                size(c),
            );
        }
        // The finest level is assembled where doub reads it (`hilite_doub_assemble`), and not written.
        let merged = t.levels.len() > 1;
        let mut coarse = t.levels.last().expect("a pyramid has a level");
        let mut i = t.levels.len() as isize - 2;
        while i >= isize::from(merged) {
            let (fine, next) = (&t.levels[i as usize], &t.assembled[i as usize]);
            k.get("hilite_assemble").dispatch(
                gpu,
                enc,
                &[bytes_of(&with(size(coarse), size(fine)))],
                &[&view(fine), &view(coarse), &view(next)],
                size(fine),
            );
            coarse = next;
            i -= 1;
        }
        let doub = with([w, h], [hw, hh]);
        if merged {
            k.get("hilite_doub_assemble").dispatch(
                gpu,
                enc,
                &[bytes_of(&doub)],
                &[&norm, &view(&t.levels[0]), &view(coarse), &cfa],
                [hw, hh],
            );
        } else {
            k.get("hilite_doub").dispatch(
                gpu,
                enc,
                &[bytes_of(&doub)],
                &[&norm, &view(coarse), &cfa],
                [hw, hh],
            );
        }

        match self.size {
            Size::Half { aligned, .. } => {
                let p = HalfParams {
                    plane_size: plane,
                    in_size: [w, h],
                    origin: MosaicLayout::ORIGIN,
                    aligned: u32::from(aligned),
                    _pad0: 0,
                    black: 0.0,
                    white: 1.0,
                    _pad1: 0,
                    _pad2: 0,
                    to_output,
                };
                k.get(&format!("half_hlg_{sfx}")).dispatch(
                    gpu,
                    enc,
                    &[bytes_of(&p)],
                    &[&cfa, &luma, &chroma],
                    half_grid,
                );
            }
            // The full size runs Tonalité's ingest (`develop_full`); the grey sizes run in one pass.
            Size::Full | Size::Grey { .. } => unreachable!(),
        }
    }

    /// The full size: the mosaic unpacked on the RGGB phase, Tonalité's ingest on it at the take's clip level
    /// (normalisation, highlight reconstruction, RCD), then the HLG output, encoded into `enc`.
    fn develop_full(
        &self,
        full: &Full,
        enc: &mut wgpu::CommandEncoder,
        frame: &MosaicFrame,
    ) -> Result<()> {
        let (gpu, k, l) = (self.gpu, &self.kernels, &self.layout);
        let [w, h] = self.developed;
        k.get("mosaic_unpack").dispatch(
            gpu,
            enc,
            &[bytes_of(&l.params(MosaicLayout::ORIGIN, [w, h]))],
            &[
                &view(&self.src_luma),
                &view(&self.src_chroma),
                &view(&full.sensels),
            ],
            l.plane_size(),
        );
        let (black, white) = l.levels();
        let rgb = full.ingest.encode_demosaic(
            gpu,
            enc,
            &mut full.scratch.borrow_mut(),
            &tonality_engine::ingest::MosaicTexture {
                texture: &full.sensels,
                black: [black; 4],
                white,
                // R G / G2 B: the unpacked mosaic starts on red (`MosaicLayout::ORIGIN`).
                pattern: std::array::from_fn(|y| {
                    std::array::from_fn(|x| [[0, 1], [3, 2]][y % 2][x % 2])
                }),
                period: 2,
            },
            [1.0; 3],
            self.clip,
        )?;
        let o = OutputParams {
            in_size: [rgb.width(), rgb.height()],
            out_size: self.output,
            origin: [BORDER; 2],
            _pad: [0; 2],
            to_output: to_output(&frame.matrix, frame.gain, self.exposure),
        };
        k.get(&format!("hlg_{}", self.chroma.suffix())).dispatch(
            gpu,
            enc,
            &[bytes_of(&o)],
            &[&view(&rgb), &view(&self.luma), &view(&self.chroma_plane)],
            [self.output[0] / 2, self.output[1] / 2],
        );
        Ok(())
    }

    /// Develops one frame: `planes` is the mosaic's decoded frame (`input_bytes()` in the phone's two planes, as
    /// `ffmpeg::Decoder` gives it), `frame` its gain
    /// and matrix; `out` receives the picture (`output_bytes()` of `chroma.pix_fmt()`). It waits for the GPU.
    pub fn develop(&self, planes: &[u8], frame: &MosaicFrame, out: &mut Vec<u8>) -> Result<()> {
        if planes.len() != self.input_bytes() {
            bail!(
                "a decoded frame of {} bytes, where the mosaic's has {}",
                planes.len(),
                self.input_bytes()
            );
        }
        let luma_bytes = 2 * (self.layout.movie_width * self.layout.movie_height) as usize;
        gpu::fill(self.gpu, &self.src_luma, &planes[..luma_bytes]);
        gpu::fill(self.gpu, &self.src_chroma, &planes[luma_bytes..]);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        match &self.full {
            Some(full) => self.develop_full(full, &mut enc, frame)?,
            None => self.encode(&mut enc, frame),
        }
        self.read[0].copy(&mut enc, &self.luma);
        self.read[1].copy(&mut enc, &self.chroma_plane);
        self.gpu.queue.submit([enc.finish()]);

        out.resize(self.output_bytes(), 0);
        picture(self.gpu, &self.read, None, self.output, self.chroma, out)
    }
}

/// A Bayer mosaic of the sensor's own values developed at full size: ProRes RAW's frames, as its decoder program gives
/// them (`crate::prores`). The same passes as a take's full size (`Developer`, `Size::Full`): the mosaic cropped to
/// start on red, Tonalité's ingest on it (normalisation, highlight reconstruction, RCD) at the frame's own levels, and
/// the HLG output through the frame's matrix and gain, RCD's border left out.
///
/// A frame is begun (`begin`: uploaded, its passes given to the GPU) and later finished (`finish`: its picture read
/// back). Beginning the next frame before finishing one keeps the GPU at work while the calling thread uploads and
/// reads back; `develop` does both for one frame.
pub struct SensorDeveloper<'g> {
    gpu: &'g Gpu,
    kernels: Kernels,
    pub chroma: Chroma,
    /// See `Developer::clip`.
    pub clip: f32,
    /// Stops of exposure on top of the camera's gain.
    pub exposure: f32,
    /// The sensor's frame, and where the first red sensel is in it (column, row).
    pub sensor: [u32; 2],
    pub red_at: [u32; 2],
    /// The picture written.
    pub output: [u32; 2],
    full: Full,
    luma: wgpu::Texture,
    chroma_plane: wgpu::Texture,
    /// The buffers of the frames finished, for the next ones begun: the luma plane's and the chroma plane's.
    spare: RefCell<Vec<[Readback; 2]>>,
}

/// A frame `SensorDeveloper::begin` gave the GPU, for `SensorDeveloper::finish` to read back.
pub struct Pending {
    submitted: wgpu::SubmissionIndex,
    read: [Readback; 2],
}

impl<'g> SensorDeveloper<'g> {
    /// The develop of a `sensor`-sized mosaic whose first red sensel is at `red_at` (column, row; each 0 or 1).
    pub fn new(gpu: &'g Gpu, sensor: [u32; 2], red_at: [u32; 2], chroma: Chroma) -> Result<Self> {
        if red_at.iter().any(|&v| v > 1) {
            bail!("red is at {red_at:?} of a 2 × 2 cell");
        }
        let developed = [
            sensor[0].saturating_sub(red_at[0]) / 2 * 2,
            sensor[1].saturating_sub(red_at[1]) / 2 * 2,
        ];
        let output = [
            developed[0].saturating_sub(2 * BORDER) / 2 * 2,
            developed[1].saturating_sub(2 * BORDER) / 2 * 2,
        ];
        if output[0] < 2 || output[1] < 2 {
            bail!("a {} × {} mosaic is too small", sensor[0], sensor[1]);
        }
        let last = format!("hlg_{}", chroma.suffix());
        let kernels = Kernels::new(gpu, &[last.as_str()])?;
        let luma = gpu::texture(gpu, output[0], output[1], F::R32Uint);
        let [cw, ch] = chroma.plane(output);
        let chroma_plane = gpu::texture(gpu, cw, ch, F::Rg32Uint);
        Ok(Self {
            gpu,
            kernels,
            chroma,
            clip: 0.98,
            exposure: 0.0,
            sensor,
            red_at,
            output,
            full: Full {
                // The sensels as they come, sixteen bits each: the ingest's normalisation reads the same numbers
                // from them as from thirty-two.
                sensels: gpu::upload(gpu, developed[0], developed[1], F::R16Uint),
                ingest: tonality_engine::ingest::Ingest::new(gpu)?,
                scratch: RefCell::default(),
            },
            luma,
            chroma_plane,
            spare: RefCell::default(),
        })
    }

    /// The bytes of a developed frame, in `chroma.pix_fmt()`.
    pub fn output_bytes(&self) -> usize {
        self.chroma.frame_bytes(self.output)
    }

    /// Develops one frame: `sensels` the sensor's values row by row (`sensor` in size), `black` and `white` their
    /// levels, `frame` its gain and matrix (camera RGB, white-balanced, → XYZ); `out` receives the picture
    /// (`output_bytes()` of `chroma.pix_fmt()`). It waits for the GPU.
    pub fn develop(
        &self,
        sensels: &[u16],
        black: f32,
        white: f32,
        frame: &MosaicFrame,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let pending = self.begin(sensels, black, white, frame)?;
        self.finish(pending, out)
    }

    /// Gives one frame to the GPU, as `develop` takes it, and returns without waiting: `sensels` is free again, and
    /// `finish` reads the picture. Frames are finished in the order they were begun.
    pub fn begin(
        &self,
        sensels: &[u16],
        black: f32,
        white: f32,
        frame: &MosaicFrame,
    ) -> Result<Pending> {
        let [sw, sh] = self.sensor;
        if sensels.len() != (sw * sh) as usize {
            bail!(
                "a frame of {} sensels, where the sensor has {} × {}",
                sensels.len(),
                sw,
                sh
            );
        }
        let gpu = self.gpu;
        // The crop to red is where the upload starts: the texture's rows are read from the sensor's where they lie.
        let first = (self.red_at[1] * sw + self.red_at[0]) as usize;
        gpu::fill_from(
            gpu,
            &self.full.sensels,
            bytemuck::cast_slice(&sensels[first..]),
            2 * sw,
        );
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let rgb = self.full.ingest.encode_demosaic(
            gpu,
            &mut enc,
            &mut self.full.scratch.borrow_mut(),
            &tonality_engine::ingest::MosaicTexture {
                texture: &self.full.sensels,
                black: [black; 4],
                white,
                // R G / G2 B: the crop starts on red.
                pattern: std::array::from_fn(|y| {
                    std::array::from_fn(|x| [[0, 1], [3, 2]][y % 2][x % 2])
                }),
                period: 2,
            },
            [1.0; 3],
            self.clip,
        )?;
        let o = OutputParams {
            in_size: [rgb.width(), rgb.height()],
            out_size: self.output,
            origin: [BORDER; 2],
            _pad: [0; 2],
            to_output: to_output(&frame.matrix, frame.gain, self.exposure),
        };
        self.kernels
            .get(&format!("hlg_{}", self.chroma.suffix()))
            .dispatch(
                gpu,
                &mut enc,
                &[bytes_of(&o)],
                &[&view(&rgb), &view(&self.luma), &view(&self.chroma_plane)],
                [self.output[0] / 2, self.output[1] / 2],
            );
        // The one set of textures serves every frame in flight, since the GPU runs the frames one after another;
        // only what the calling thread reads later is a frame's own.
        let read = self.spare.borrow_mut().pop().unwrap_or_else(|| {
            [
                Readback::new(gpu, &self.luma),
                Readback::new(gpu, &self.chroma_plane),
            ]
        });
        read[0].copy(&mut enc, &self.luma);
        read[1].copy(&mut enc, &self.chroma_plane);
        let submitted = gpu.queue.submit([enc.finish()]);
        Ok(Pending { submitted, read })
    }

    /// Waits for a frame `begin` gave the GPU and reads its picture into `out` (`output_bytes()` of
    /// `chroma.pix_fmt()`).
    pub fn finish(&self, pending: Pending, out: &mut Vec<u8>) -> Result<()> {
        out.resize(self.output_bytes(), 0);
        picture(
            self.gpu,
            &pending.read,
            Some(&pending.submitted),
            self.output,
            self.chroma,
            out,
        )?;
        self.spare.borrow_mut().push(pending.read);
        Ok(())
    }
}

/// A developed picture read back as ffmpeg's planar frame (`Chroma::pix_fmt`): the luma plane, Cb's, then Cr's.
/// The kernels write 32-bit texels (the only unsigned ones every WGSL target can write) holding each 10-bit code in
/// the top ten bits of sixteen, as the phone's buffers want it; here the code itself is kept.
fn picture(
    gpu: &Gpu,
    [read_luma, read_chroma]: &[Readback; 2],
    submitted: Option<&wgpu::SubmissionIndex>,
    size: [u32; 2],
    chroma: Chroma,
    out: &mut [u8],
) -> Result<()> {
    let [cw, ch] = chroma.plane(size);
    let (luma, rest) = out.split_at_mut(2 * (size[0] * size[1]) as usize);
    let (cb, cr) = rest.split_at_mut(2 * (cw * ch) as usize);
    // A texel's low 16 bits hold the code in their top ten.
    let code = |lo: u8, hi: u8| (u16::from_le_bytes([lo, hi]) >> 6).to_le_bytes();
    let mut at = 0;
    read_luma.rows_after(gpu, submitted, |row| {
        let texels = row.as_chunks::<4>().0;
        let dst = luma[at..at + 2 * texels.len()].as_chunks_mut::<2>().0;
        for (d, s) in dst.iter_mut().zip(texels) {
            *d = code(s[0], s[1]);
        }
        at += 2 * texels.len();
    })?;
    let mut at = 0;
    read_chroma.rows_after(gpu, submitted, |row| {
        let texels = row.as_chunks::<8>().0;
        let n = 2 * texels.len();
        let b = cb[at..at + n].as_chunks_mut::<2>().0;
        let r = cr[at..at + n].as_chunks_mut::<2>().0;
        for ((b, r), s) in b.iter_mut().zip(r.iter_mut()).zip(texels) {
            *b = code(s[0], s[1]);
            *r = code(s[4], s[5]);
        }
        at += n;
    })
}

/// The mosaic's own two kernels, either way: a 'btp2' frame packed as the phone's capture stage packs it, and a
/// decoded frame unpacked into the sensor's sensels, for reading a take's frames as numbers.
pub struct Mosaic<'g> {
    gpu: &'g Gpu,
    kernels: Kernels,
    pub layout: MosaicLayout,
}

impl<'g> Mosaic<'g> {
    pub fn new(gpu: &'g Gpu, layout: &MosaicLayout) -> Result<Self> {
        layout.check()?;
        if !layout.sensor_width.is_multiple_of(8) {
            bail!(
                "{} sensels a row are not whole groups of eight",
                layout.sensor_width
            );
        }
        Ok(Self {
            gpu,
            kernels: Kernels::new(gpu, &["mosaic_pack", "mosaic_unpack"])?,
            layout: layout.clone(),
        })
    }

    /// A 'btp2' frame's rows as a texture of 32-bit words, as the phone binds them.
    fn words(&self, btp2: &[u8]) -> Result<wgpu::Texture> {
        words(self.gpu, &self.layout, btp2)
    }

    /// `mosaic_pack.wgsl`: a 'btp2' frame (rows of `sensor_width * 3 / 2` bytes) → the mosaic's frame as the phone's
    /// encoder is given it: the luma plane, then the chroma plane's pairs, each code in the top ten bits of sixteen.
    pub fn pack(&self, btp2: &[u8]) -> Result<Vec<u8>> {
        let l = &self.layout;
        let words = self.words(btp2)?;
        let luma = gpu::texture(self.gpu, l.movie_width, l.movie_height, F::R32Uint);
        let [cw, ch] = l.movie_chroma().plane([l.movie_width, l.movie_height]);
        let chroma = gpu::texture(self.gpu, cw, ch, F::Rg32Uint);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.kernels.get("mosaic_pack").dispatch(
            self.gpu,
            &mut enc,
            &[bytes_of(&l.params([0; 2], [0; 2]))],
            &[&view(&words), &view(&luma), &view(&chroma)],
            l.plane_size(),
        );
        let (read_luma, read_chroma) = (
            Readback::new(self.gpu, &luma),
            Readback::new(self.gpu, &chroma),
        );
        read_luma.copy(&mut enc, &luma);
        read_chroma.copy(&mut enc, &chroma);
        self.gpu.queue.submit([enc.finish()]);
        let mut out = Vec::with_capacity(l.movie_frame_bytes());
        read_luma.rows(self.gpu, |row| {
            for s in row.as_chunks::<4>().0 {
                out.extend_from_slice(&s[..2]);
            }
        })?;
        read_chroma.rows(self.gpu, |row| {
            for s in row.as_chunks::<8>().0 {
                out.extend_from_slice(&s[..2]);
                out.extend_from_slice(&s[4..6]);
            }
        })?;
        Ok(out)
    }

    /// `mosaic_unpack.wgsl` over the whole sensor: a decoded frame of the mosaic (as `pack` writes it) → its sensels, row
    /// after row, `develop_scale` times the camera's (256 at black and 65520 at white for the main camera's 16 and
    /// 4095), keeping the fractions the curve gives back.
    pub fn sensels(&self, planes: &[u8]) -> Result<Vec<u16>> {
        let l = &self.layout;
        let luma_bytes = 2 * (l.movie_width * l.movie_height) as usize;
        if planes.len() != l.movie_frame_bytes() {
            bail!(
                "a decoded frame of {} bytes, where the mosaic's has {}",
                planes.len(),
                l.movie_frame_bytes()
            );
        }
        let src_luma = gpu::upload(self.gpu, l.movie_width, l.movie_height, F::R16Uint);
        let [cw, ch] = l.movie_chroma().plane([l.movie_width, l.movie_height]);
        let src_chroma = gpu::upload(self.gpu, cw, ch, F::Rg16Uint);
        gpu::fill(self.gpu, &src_luma, &planes[..luma_bytes]);
        gpu::fill(self.gpu, &src_chroma, &planes[luma_bytes..]);
        let size = [l.sensor_width, l.sensor_height];
        let dst = gpu::texture(self.gpu, size[0], size[1], F::R32Uint);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.kernels.get("mosaic_unpack").dispatch(
            self.gpu,
            &mut enc,
            &[bytes_of(&l.params([0; 2], size))],
            &[&view(&src_luma), &view(&src_chroma), &view(&dst)],
            l.plane_size(),
        );
        let read = Readback::new(self.gpu, &dst);
        read.copy(&mut enc, &dst);
        self.gpu.queue.submit([enc.finish()]);
        let mut out = Vec::with_capacity((size[0] * size[1]) as usize);
        read.rows(self.gpu, |row| {
            out.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]).min(65535) as u16),
            );
        })?;
        Ok(out)
    }
}

fn words(gpu: &Gpu, layout: &MosaicLayout, btp2: &[u8]) -> Result<wgpu::Texture> {
    let row = layout.sensor_width as usize * 3 / 2;
    if btp2.len() != row * layout.sensor_height as usize {
        bail!(
            "a 'btp2' frame of {} bytes, where {} × {} sensels take {}",
            btp2.len(),
            layout.sensor_width,
            layout.sensor_height,
            row * layout.sensor_height as usize
        );
    }
    let words = gpu::upload(gpu, row as u32 / 4, layout.sensor_height, F::R32Uint);
    gpu::fill(gpu, &words, btp2);
    Ok(words)
}

/// `btp2_half_hlg.wgsl`, the phone's live half-size develop, on this GPU: a 'btp2' frame at the camera's levels →
/// the picture, in `chroma.pix_fmt()`. For checking the kernel off the phone, and for developing a take's
/// reference frames (`ref/`) as the phone would have live.
pub fn btp2_half(
    gpu: &Gpu,
    layout: &MosaicLayout,
    btp2: &[u8],
    frame: &MosaicFrame,
    aligned: bool,
    chroma: Chroma,
) -> Result<Vec<u8>> {
    let name = format!("btp2_half_hlg_{}", chroma.suffix());
    let kernels = Kernels::new(gpu, &[&name])?;
    let words = words(gpu, layout, btp2)?;
    let plane = layout.plane_size();
    let luma = gpu::texture(gpu, plane[0], plane[1], F::R32Uint);
    let [cw, ch] = chroma.plane(plane);
    let chroma_plane = gpu::texture(gpu, cw, ch, F::Rg32Uint);
    let p = HalfParams {
        plane_size: plane,
        in_size: [0; 2],
        origin: [0; 2],
        aligned: u32::from(aligned),
        _pad0: 0,
        black: layout.black,
        white: layout.white,
        _pad1: 0,
        _pad2: 0,
        to_output: to_output(&frame.matrix, frame.gain, 0.0),
    };
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    kernels.get(&name).dispatch(
        gpu,
        &mut enc,
        &[bytes_of(&p)],
        &[&view(&words), &view(&luma), &view(&chroma_plane)],
        [plane[0] / 2, plane[1] / 2],
    );
    let read = [Readback::new(gpu, &luma), Readback::new(gpu, &chroma_plane)];
    read[0].copy(&mut enc, &luma);
    read[1].copy(&mut enc, &chroma_plane);
    gpu.queue.submit([enc.finish()]);
    let mut out = vec![0; chroma.frame_bytes(plane)];
    picture(gpu, &read, None, plane, chroma, &mut out)?;
    Ok(out)
}

/// The grey given colour: what is added to both sides of the colour's ratio, so that in the noise near black it holds
/// still (normalised: 1 is the sensor's white), as on the phone.
pub const GREY_FLOOR: f32 = 1.0 / 512.0;

/// `GreyParams` for a take's mosaic as the develop reads it (`RawDeveloper.greyParams` on the phone): its levels at
/// `develop_scale`, the blocks the corrections are estimated from as the phone counts them, no colour and no output.
pub fn grey_params(
    layout: &MosaicLayout,
    gains: [f32; 4],
    aligned: bool,
    local: bool,
) -> GreyParams {
    let (black, white) = layout.levels();
    GreyParams {
        plane_size: layout.plane_size(),
        aligned: u32::from(aligned),
        colour: 0,
        black,
        white,
        floor: GREY_FLOOR,
        _pad0: 0,
        gains,
        low: 0.02,
        high: 0.85,
        ratio: 1.5,
        local: u32::from(local),
        to_output: [[0.0; 4]; 3],
    }
}

/// What `btp2_mosaic.wgsl` needs, for a caller that unpacks a 'btp2' frame itself.
pub fn btp2_params(layout: &MosaicLayout) -> Btp2Params {
    Btp2Params {
        out_size: layout.developed_size(),
        origin: MosaicLayout::ORIGIN,
    }
}
