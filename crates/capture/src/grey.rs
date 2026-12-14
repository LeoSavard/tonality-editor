// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The grey map at full size and the colour beside it (tonality-nle's docs/research/OPEN-GATE.md, "A grey map at full size"), as the
//! phone and the Mac make them (`ios/NLEKit/Sources/NLECapture/GreyMaps.swift`): every sensel read as grey, its value
//! times its colour's correction (`shaders/raw/grey.wgsl`), and the half size's colour a pixel for each 2 × 2 block.
//! The corrections are estimated from the subject the phone's way, from the blocks that look grey in a frame a second
//! of the take's first ten, and kept beside the take as `grey.json`. The maps are written as 16-bit PNGs, by ffmpeg.

use crate::develop::grey_params;
use crate::ffmpeg::{Decoder, Tools};
use crate::gpu::{self, Kernels, Readback};
use crate::take::{MosaicLayout, Take};
use anyhow::{Context, Result, bail};
use bytemuck::bytes_of;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tonality_engine::Gpu;
use wgpu::TextureFormat as F;

/// Each colour's correction for the grey map: `grey.json` beside the take, in the phone's own fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Corrections {
    /// What a sensel is multiplied by, in the order a BGGR block's sensels lie: blue, the green of the even rows,
    /// the green of the odd rows, red. The greens' mean stays where it was.
    pub gains: [f32; 4],
    #[serde(default)]
    pub order: String,
    /// The frames they were estimated from (empty when written by hand).
    #[serde(default)]
    pub frames: Vec<u64>,
    /// Tiles of 16 × 16 blocks in each frame, and those with enough blocks that look grey to count.
    #[serde(default)]
    pub tiles: usize,
    #[serde(default)]
    pub tiles_used: usize,
    #[serde(default)]
    pub blocks_used: u64,
    /// The middle half of the tiles' ratios, colour by colour.
    #[serde(default)]
    pub spread: Vec<[f32; 2]>,
    #[serde(default)]
    pub note: String,
}

pub const FILE: &str = "grey.json";
/// A tile counts with at least this many blocks that look grey (a quarter of its 256)…
pub const TILE_MINIMUM: f32 = 64.0;
/// …and the estimate with at least this many tiles; else the corrections are 1.
pub const TILES_MINIMUM: usize = 16;

impl Corrections {
    pub fn none() -> Self {
        Self {
            gains: [1.0; 4],
            order: "blue, the green of the even rows, the green of the odd rows, red".into(),
            frames: Vec::new(),
            tiles: 0,
            tiles_used: 0,
            blocks_used: 0,
            spread: Vec::new(),
            note: String::new(),
        }
    }

    /// From the tiles' sums of their grey blocks' sensels (blue, even green, odd green, red) and their counts, added
    /// up over `frames`: for each colour, the median over the tiles of the greens' mean over its own, as
    /// `GreyCorrections.estimate` on the phone.
    pub fn estimate(sums: &[[f32; 4]], counts: &[f32], frames: Vec<u64>) -> Self {
        let mut ratios: [Vec<f32>; 4] = Default::default();
        let mut blocks = 0u64;
        for (s, &n) in sums.iter().zip(counts) {
            if n < TILE_MINIMUM {
                continue;
            }
            let m = s.map(|v| v / n);
            let green = 0.5 * (m[1] + m[2]);
            if m.iter().any(|&v| v <= 0.0) {
                continue;
            }
            for c in 0..4 {
                ratios[c].push(green / m[c]);
            }
            blocks += n as u64;
        }
        let mut out = Self::none();
        out.frames = frames;
        out.tiles = sums.len();
        out.tiles_used = ratios[0].len();
        out.blocks_used = blocks;
        if out.tiles_used < TILES_MINIMUM {
            out.note = format!(
                "too few tiles look grey ({}, {TILES_MINIMUM} wanted): no correction",
                out.tiles_used
            );
            return out;
        }
        let quantile = |v: &[f32], q: f64| {
            let mut s = v.to_vec();
            s.sort_by(f32::total_cmp);
            let x = q * (s.len() - 1) as f64;
            let i = x.floor() as usize;
            let f = (x - i as f64) as f32;
            if i + 1 < s.len() {
                s[i] * (1.0 - f) + s[i + 1] * f
            } else {
                s[i]
            }
        };
        out.gains = std::array::from_fn(|c| quantile(&ratios[c], 0.5));
        out.spread = (0..4)
            .map(|c| [quantile(&ratios[c], 0.25), quantile(&ratios[c], 0.75)])
            .collect();
        out.note = "estimated from the blocks that look grey: none near black or clipped, red and blue within 1.5 \
                    times their greens"
            .into();
        out
    }

    pub fn read(take: &Path) -> Option<Self> {
        let text = std::fs::read(take.join(FILE)).ok()?;
        serde_json::from_slice(&text).ok()
    }

    /// The take's corrections: its `grey.json`, else estimated from its mosaic and written there.
    pub fn of(gpu: &Gpu, tools: &Tools, take: &Path) -> Result<Self> {
        if let Some(c) = Self::read(take) {
            return Ok(c);
        }
        let c = Self::estimate_take(gpu, tools, take)?;
        std::fs::write(take.join(FILE), serde_json::to_vec_pretty(&c)?)
            .with_context(|| format!("{}", take.join(FILE).display()))?;
        Ok(c)
    }

    /// Estimated from a take's mosaic: a frame a second of its first ten.
    pub fn estimate_take(gpu: &Gpu, tools: &Tools, take: &Path) -> Result<Self> {
        let t = Take::open(take)?;
        let l = &t.layout;
        let maps = Maps::new(gpu, l, [1.0; 4], true, false)?;
        let every = u64::from(l.fps.max(1));
        let mut decoder = Decoder::open(tools, &t.movie(), l)?;
        let mut planes = Vec::new();
        let (mut sums, mut counts) = (
            vec![[0f32; 4]; maps.tile_count()],
            vec![0f32; maps.tile_count()],
        );
        let (mut n, mut used) = (0u64, Vec::new());
        let mut early = false;
        while decoder.read(&mut planes)? {
            if n >= 10 * every {
                early = true;
                break;
            }
            if n.is_multiple_of(every) {
                let (s, c) = maps.stats(&planes)?;
                for i in 0..s.len() {
                    for k in 0..4 {
                        sums[i][k] += s[i][k];
                    }
                    counts[i] += c[i];
                }
                used.push(n);
            }
            n += 1;
        }
        decoder.close(early)?;
        Ok(Self::estimate(&sums, &counts, used))
    }
}

/// The grey map's GPU work for a take of one layout: the map, the colour beside it, and the statistics its
/// corrections come from, each from a decoded frame of the mosaic.
pub struct Maps<'g> {
    gpu: &'g Gpu,
    kernels: Kernels,
    layout: MosaicLayout,
    params: tonality_capture_shaders::GreyParams,
    src_luma: wgpu::Texture,
    src_chroma: wgpu::Texture,
    grey: wgpu::Texture,
    colour: wgpu::Texture,
    sums: wgpu::Texture,
    counts: wgpu::Texture,
    tiles: [u32; 2],
}

impl<'g> Maps<'g> {
    pub fn new(
        gpu: &'g Gpu,
        layout: &MosaicLayout,
        gains: [f32; 4],
        aligned: bool,
        local: bool,
    ) -> Result<Self> {
        layout.check()?;
        let [pw, ph] = layout.plane_size();
        let tiles = [pw.div_ceil(16), ph.div_ceil(16)];
        Ok(Self {
            gpu,
            kernels: Kernels::new(gpu, &["mosaic_grey", "mosaic_colour", "mosaic_grey_stats"])?,
            layout: layout.clone(),
            params: grey_params(layout, gains, aligned, local),
            src_luma: gpu::upload(gpu, layout.movie_width, layout.movie_height, F::R16Uint),
            src_chroma: gpu::upload(
                gpu,
                layout.movie_width / 2,
                layout.movie_height,
                F::Rg16Uint,
            ),
            grey: gpu::texture(gpu, 2 * pw, 2 * ph, F::R32Uint),
            colour: gpu::texture(gpu, pw, ph, F::Rgba16Uint),
            sums: gpu::texture(gpu, tiles[0], tiles[1], F::Rgba32Float),
            counts: gpu::texture(gpu, tiles[0], tiles[1], F::R32Float),
            tiles,
        })
    }

    pub fn tile_count(&self) -> usize {
        (self.tiles[0] * self.tiles[1]) as usize
    }

    fn upload(&self, planes: &[u8]) -> Result<()> {
        let l = &self.layout;
        let luma_bytes = 2 * (l.movie_width * l.movie_height) as usize;
        if planes.len() != 2 * luma_bytes {
            bail!(
                "a decoded frame of {} bytes, where the mosaic's has {}",
                planes.len(),
                2 * luma_bytes
            );
        }
        gpu::fill(self.gpu, &self.src_luma, &planes[..luma_bytes]);
        gpu::fill(self.gpu, &self.src_chroma, &planes[luma_bytes..]);
        Ok(())
    }

    fn view(t: &wgpu::Texture) -> wgpu::TextureView {
        t.create_view(&Default::default())
    }

    /// Each tile's sums of the sensels of its blocks that look grey (blue, even green, odd green, red), and their
    /// counts, row by row.
    pub fn stats(&self, planes: &[u8]) -> Result<(Vec<[f32; 4]>, Vec<f32>)> {
        self.upload(planes)?;
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let v = Self::view;
        // One workgroup a tile.
        self.kernels.get("mosaic_grey_stats").dispatch(
            self.gpu,
            &mut enc,
            &[
                bytes_of(&self.layout.params([0; 2], [0; 2])),
                bytes_of(&self.params),
            ],
            &[
                &v(&self.src_luma),
                &v(&self.src_chroma),
                &v(&self.sums),
                &v(&self.counts),
            ],
            [16 * self.tiles[0], 16 * self.tiles[1]],
        );
        let (rs, rc) = (
            Readback::new(self.gpu, &self.sums),
            Readback::new(self.gpu, &self.counts),
        );
        rs.copy(&mut enc, &self.sums);
        rc.copy(&mut enc, &self.counts);
        self.gpu.queue.submit([enc.finish()]);
        let f = |b: &[u8; 4]| f32::from_le_bytes(*b);
        let mut sums = Vec::with_capacity(self.tile_count());
        rs.rows(self.gpu, |row| {
            sums.extend(row.as_chunks::<16>().0.iter().map(|t| {
                let c = t.as_chunks::<4>().0;
                [f(&c[0]), f(&c[1]), f(&c[2]), f(&c[3])]
            }));
        })?;
        let mut counts = Vec::with_capacity(self.tile_count());
        rc.rows(self.gpu, |row| {
            counts.extend(row.as_chunks::<4>().0.iter().map(f))
        })?;
        Ok((sums, counts))
    }

    /// The grey map (16-bit, the sensor's size, row after row) and the colour map (16-bit RGB, half its size).
    pub fn maps(&self, planes: &[u8]) -> Result<(Vec<u16>, Vec<u16>)> {
        self.upload(planes)?;
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let v = Self::view;
        let mosaic = self.layout.params([0; 2], [0; 2]);
        let plane = self.layout.plane_size();
        for (name, out) in [("mosaic_grey", &self.grey), ("mosaic_colour", &self.colour)] {
            self.kernels.get(name).dispatch(
                self.gpu,
                &mut enc,
                &[bytes_of(&mosaic), bytes_of(&self.params)],
                &[&v(&self.src_luma), &v(&self.src_chroma), &v(out)],
                plane,
            );
        }
        let (rg, rc) = (
            Readback::new(self.gpu, &self.grey),
            Readback::new(self.gpu, &self.colour),
        );
        rg.copy(&mut enc, &self.grey);
        rc.copy(&mut enc, &self.colour);
        self.gpu.queue.submit([enc.finish()]);
        let mut grey = Vec::with_capacity((4 * plane[0] * plane[1]) as usize);
        rg.rows(self.gpu, |row| {
            grey.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|t| u16::from_le_bytes([t[0], t[1]])),
            );
        })?;
        // The colour's alpha (always full) is left out: RGB.
        let mut colour = Vec::with_capacity((3 * plane[0] * plane[1]) as usize);
        rc.rows(self.gpu, |row| {
            for t in row.as_chunks::<8>().0 {
                colour.extend([0, 2, 4].map(|i| u16::from_le_bytes([t[i], t[i + 1]])));
            }
        })?;
        Ok((grey, colour))
    }
}

/// 16-bit values as a PNG, by ffmpeg: one channel (`gray16le`) or three (`rgb48le`).
pub fn write_png(
    tools: &Tools,
    values: &[u16],
    [w, h]: [u32; 2],
    channels: u32,
    path: &Path,
) -> Result<()> {
    if values.len() != (w * h * channels) as usize {
        bail!(
            "{} values for a {w} × {h} picture of {channels} channels",
            values.len()
        );
    }
    let pix_fmt = if channels == 1 { "gray16le" } else { "rgb48le" };
    let mut child = Command::new(&tools.ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            pix_fmt,
            "-s",
            &format!("{w}x{h}"),
            "-i",
            "-",
        ])
        .args(["-frames:v", "1", "-y"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .context("ffmpeg")?;
    let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    child
        .stdin
        .take()
        .context("ffmpeg's input")?
        .write_all(&bytes)?;
    let status = child.wait()?;
    if !status.success() {
        bail!("ffmpeg could not write {}: {status}", path.display());
    }
    Ok(())
}

/// Where a take's maps go, and which.
pub struct MapOptions {
    pub out: Option<PathBuf>,
    pub every: u64,
    pub limit: Option<u64>,
    pub aligned: bool,
    pub local: bool,
    pub progress: Option<fn(u64, u64)>,
}

/// A take's maps, for a program to measure: `grey/frameNNNNN.png` and `colour/frameNNNNN.png` and `maps.json`, as the
/// Mac's `opengate-develop grey-maps` writes them. Returns the frames written.
pub fn write_take(gpu: &Gpu, tools: &Tools, folder: &Path, o: &MapOptions) -> Result<u64> {
    let mut take = Take::open(folder)?;
    let l = take.layout.clone();
    let corrections = Corrections::of(gpu, tools, folder)?;
    let maps = Maps::new(gpu, &l, corrections.gains, o.aligned, o.local)?;
    let out = o.out.clone().unwrap_or_else(|| folder.to_path_buf());
    let (grey_dir, colour_dir) = (out.join("grey"), out.join("colour"));
    std::fs::create_dir_all(&grey_dir)?;
    std::fs::create_dir_all(&colour_dir)?;
    let times = tools.frame_times(&take.movie()).unwrap_or_default();
    let mut decoder = Decoder::open(tools, &take.movie(), &l)?;
    let mut planes = Vec::new();
    let (mut n, mut written, mut early) = (0u64, 0u64, false);
    let mut list = Vec::new();
    let [pw, ph] = l.plane_size();
    while decoder.read(&mut planes)? {
        let index = n;
        n += 1;
        if !index.is_multiple_of(o.every.max(1)) {
            continue;
        }
        if o.limit.is_some_and(|m| written >= m) {
            early = true;
            break;
        }
        let t = match (times.get(index as usize), times.first()) {
            (Some(t), Some(first)) => t - first,
            _ => index as f64 / f64::from(l.fps.max(1)),
        };
        let (grey, colour) = maps.maps(&planes)?;
        let name = format!("frame{index:05}.png");
        write_png(tools, &grey, [2 * pw, 2 * ph], 1, &grey_dir.join(&name))?;
        write_png(tools, &colour, [pw, ph], 3, &colour_dir.join(&name))?;
        let f = take.nearest(t);
        list.push(serde_json::json!({ "file": name, "n": index, "t": t, "gain": f.gain, "cameraToXYZ": f.matrix }));
        written += 1;
        if let Some(p) = o.progress {
            p(written, 0);
        }
    }
    decoder.close(early)?;
    let local = if o.local {
        " and the ratio of the half size's grey to its colour's where it lies"
    } else {
        ""
    };
    let about = serde_json::json!({
        "take": folder.file_name().map(|n| n.to_string_lossy().to_string()),
        "frames": list, "corrections": corrections.gains, "aligned": o.aligned, "local": o.local,
        "grey": { "size": [2 * pw, 2 * ph], "values": format!("16-bit linear: 0 at black, 65535 at the sensor's white; each sensel times its colour's correction (grey.json){local}; a corrected value past white is clipped there; the sensor's own pattern, BGGR, from (0, 0)") },
        "colour": { "size": [pw, ph], "values": format!("16-bit linear camera RGB, white-balanced as the camera gave it (black 0, the sensor's white 65535), one pixel for each 2 × 2 block of the grey map; to XYZ (D65) by each frame's cameraToXYZ, row-major, then its gain{}", if o.aligned { "; red and blue brought to the middle of their block" } else { "" }) },
    });
    std::fs::write(out.join("maps.json"), serde_json::to_vec_pretty(&about)?)?;
    Ok(written)
}
