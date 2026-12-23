// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! The phone's capture WGSL (`wgsl/`, from tonality-nle) and Tonalité's, composed the way Tonalité composes
//! its own (`//! requires:`, this project's modules first), and translated by naga into the Metal Shading
//! Language for the iPhone. Every pixel operation is written once, in WGSL; nothing here
//! writes MSL by hand.

use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};
use tonality_uniform::Uniform;

pub mod msl;
pub mod swift;

/// What `shaders/ios/btp2_mosaic.wgsl` needs to unpack a 'btp2' frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct Btp2Params {
    /// Size of the mosaic written: the frame's, less the crop.
    pub out_size: [u32; 2],
    /// The first sensel read, so that the mosaic starts on red as Tonalité's ingest expects.
    pub origin: [u32; 2],
}

/// What `shaders/ios/hlg_p010.wgsl` needs to write HLG 4:2:0 from the developed frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct OutputParams {
    /// Size of the developed frame being read.
    pub in_size: [u32; 2],
    /// Size of the luma plane written: even, and no larger than `in_size` less `origin`.
    pub out_size: [u32; 2],
    /// The developed frame's pixel written first, at (0, 0): RCD's outermost two rows and columns are off
    /// colour (it has no neighbours there), so the output leaves them out.
    pub origin: [u32; 2],
    pub _pad: [u32; 2],
    /// White-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's scale folded in: E = 1 is
    /// HLG's peak, and diffuse white goes to 0.2647 (75 % signal, ITU-R BT.2408).
    #[uniform(wgsl = "mat3x3f")]
    pub to_output: [[f32; 4]; 3],
}

/// What `shaders/ios/preview.wgsl` needs to show the output small and count it into the waveforms.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct PreviewParams {
    /// Size of the output's luma plane.
    pub out_size: [u32; 2],
    /// Size of the preview written: the output's divided by `scale`, rounded down.
    pub preview_size: [u32; 2],
    /// Output pixels on a side of the block that each preview pixel averages.
    pub scale: u32,
    /// 1 to count each preview pixel into the waveforms, 0 for the picture alone.
    pub waves: u32,
    pub _pad: [u32; 2],
}

/// What `shaders/ios/waveform.wgsl` needs to draw the waveforms the preview or the monitor counted.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct WaveformParams {
    /// 0 luma, 1 R′G′B′ over one another, 2 R′G′B′ side by side (a parade).
    pub mode: u32,
    /// A trace's brightness for a count `n` in one cell is `1 - exp(-gain * n)`.
    pub gain: f32,
    /// The scale's lines: 0 HLG signal (`ios/preview.wgsl`'s), 1 stops under the sensor's clip
    /// (`ios/monitor.wgsl`'s): one at each stop, the clip at the top.
    pub lines: u32,
    /// With the stops: where middle grey lies, 0 at the bottom to 1 at the top, marked in green; below 0, unmarked.
    pub marker: f32,
}

/// What `shaders/ios/monitor.wgsl` needs to show a 'btp2' frame small, for exposing it while the mosaic records:
/// the picture in a look, zebras or false colour over it, its waveforms in stops under the sensor's clip, and how
/// many of its sensels are clipped, near the clip, or in the noise.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct MonitorParams {
    /// The frame's size in 2 × 2 blocks: half the sensor's (2112 × 1512 for 4224 × 3024).
    pub blocks: [u32; 2],
    /// Size of the picture written: `blocks` divided by `scale`, rounded down.
    pub size: [u32; 2],
    /// Blocks on a side of each pixel of the picture.
    pub scale: u32,
    /// 0 HLG, as the develop records it; 1 a standard-range picture (BT.709, its highlights rolled off to the
    /// sensor's clip), shown in HLG at reference white.
    pub look: u32,
    /// 0 the picture alone, 1 zebras, 2 false colour.
    pub overlay: u32,
    /// 1 to count each pixel into the waveforms (`video/waveform.wgsl`), 0 not to.
    pub waves: u32,
    /// Counts the frames, so that the zebras crawl.
    pub phase: u32,
    /// The set of counters this frame adds to (four a set).
    pub slot: u32,
    /// The sensels' black and white on their own scale (the camera's: 16 and 4095).
    pub black: f32,
    pub white: f32,
    /// Clipped at or above this, 0 at black and 1 at white (the develop's clip, 0.98).
    pub clip: f32,
    /// What `to_output` multiplies a sensel by, on top of the camera's matrix: 0.2647 times the camera's gain and
    /// the develop's exposure (`RawDeveloper`), so that the waveform's luma is on the sensels' scale.
    pub exposure_scale: f32,
    /// For the look: where the sensor's clip lands, in diffuse whites (the camera's gain and the exposure).
    pub clip_white: f32,
    pub _pad: u32,
    /// As `OutputParams::to_output`: white-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's
    /// scale folded in.
    #[uniform(wgsl = "mat3x3f")]
    pub to_output: [[f32; 4]; 3],
}

/// What `shaders/ios/mosaic_pack.wgsl` and `mosaic_unpack.wgsl` need: a 'btp2' frame's four Bayer planes packed
/// into a 4:2:2 10-bit biplanar frame for the hardware HEVC encoder, or the mosaic as a picture in a 4:2:0 one, and
/// back (capture now, develop later).
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct MosaicParams {
    /// Size of each Bayer plane: half the sensor's (2112 × 1512 for 4224 × 3024).
    pub plane_size: [u32; 2],
    /// Unpacking: the sensel written at (0, 0) of the mosaic out ((1, 1): Tonalité's ingest starts on red).
    pub origin: [u32; 2],
    /// Unpacking: size of the mosaic written (the developed frame's).
    pub out_size: [u32; 2],
    /// The sensels' full scale: 4095 for 12 bits.
    pub full_scale: f32,
    /// Unpacking: what the mosaic written multiplies the sensels by (16: black 256 and white 65520 for 16 and 4095,
    /// the clean decoder's scale, keeping the fractions the curve gives back).
    pub out_scale: f32,
    /// The codes for `curve_zero` and for full scale in the luma plane (64 and 940 in video range)…
    pub luma_range: [f32; 2],
    /// …and in the chroma plane (64 and 960).
    pub chroma_range: [f32; 2],
    /// Where the square root starts, in sensels: black less the sensor's read noise over its shot-noise gain (10 for
    /// the main camera's black of 16); 0 in a take written before it existed (`mosaic_curve.wgsl`).
    pub curve_zero: f32,
    /// 1: the chroma plane holds red and blue as differences from their four greens, code(red or blue) less the mean
    /// of its greens' codes, both on the luma plane's scale, from the middle of `chroma_range`; 0: red and blue
    /// themselves (`mosaic_pack.wgsl`).
    pub differences: u32,
    /// Holding differences: up to this many codes either way they are kept as they are; beyond it, squeezed so that
    /// the largest possible (the luma range's span) reaches `chroma_range`'s ends, and none is clipped.
    pub difference_knee: f32,
    /// 1: the mosaic as a picture, every sensel where the sensor has it on a luma plane the sensor's size, through
    /// the luma plane's curve, with a neutral 4:2:0 chroma plane (a grey picture any player shows); 0: its four
    /// Bayer planes (`plane_size` each) in 4:2:2.
    pub picture: u32,
}

/// What the half-size develop needs (`shaders/raw/half.wgsl` and its three entries, `ios/btp2_half_hlg.wgsl`,
/// `ios/mosaic_half_hlg.wgsl` and `ios/half_hlg_biplanar.wgsl`): one pixel of the picture for each 2 × 2 block of the
/// Bayer mosaic, so that nothing is demosaiced.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct HalfParams {
    /// Size of each Bayer plane, which is the picture's: half the sensor's (2112 × 1512 for 4224 × 3024), even.
    pub plane_size: [u32; 2],
    /// Reading Tonalité's mosaic (`half_hlg_biplanar.wgsl`): its size, the frame's cropped to the RGGB phase…
    pub in_size: [u32; 2],
    /// …and the frame's sensel at its (0, 0): (1, 1) for the iPhone's BGGR.
    pub origin: [u32; 2],
    /// 1: red and blue are brought to the middle of their block from the four nearest of their colour (9, 3, 3 and
    /// 1 over 16); 0: each is taken where it lies, a quarter of a pixel off (`raw/half.wgsl`).
    pub aligned: u32,
    pub _pad0: u32,
    /// The levels of the sensels read, on their own scale: the camera's for a 'btp2' frame (16 and 4095), `out_scale`
    /// times those for a take's mosaic (256 and 65520). Tonalité's mosaic is normalised already and needs neither.
    pub black: f32,
    pub white: f32,
    pub _pad1: u32,
    pub _pad2: u32,
    /// As `OutputParams::to_output`: white-balanced camera RGB → scene-linear BT.2020, with the exposure and HLG's
    /// scale folded in.
    #[uniform(wgsl = "mat3x3f")]
    pub to_output: [[f32; 4]; 3],
}

/// What the grey map and the combined picture need (`shaders/raw/grey.wgsl` and its entries, `ios/btp2_grey.wgsl`,
/// `ios/mosaic_grey.wgsl`, their `_stats` and `_combined_hlg`): every sensel read as grey, its value times its
/// colour's correction, at the sensor's full size; the half size's colour given to it to view.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable, Uniform)]
pub struct GreyParams {
    /// Size of each Bayer plane: the frame's in 2 × 2 blocks, half the sensor's (2112 × 1512 for 4224 × 3024).
    pub plane_size: [u32; 2],
    /// The combined picture: 1, the half size's red and blue brought to the middle of their block, as
    /// `HalfParams::aligned`.
    pub aligned: u32,
    /// The combined picture: 1 to give the grey the half size's colour; 0 for the grey alone, as a grey picture.
    pub colour: u32,
    /// The levels of the sensels read, on their own scale: the camera's for a 'btp2' frame (16 and 4095), `out_scale`
    /// times those for a take's mosaic (256 and 65520).
    pub black: f32,
    pub white: f32,
    /// The combined picture: added to the grey and to the colour before their ratio is taken, so that in the noise
    /// near black the colour holds still (normalised: 1 is the sensor's white).
    pub floor: f32,
    pub _pad0: u32,
    /// Each colour's correction, in the order a BGGR block's sensels lie: blue, the green of the even rows, the green
    /// of the odd rows, red.
    pub gains: [f32; 4],
    /// The corrections' statistics: a block counts when its four sensels are all within `low` and `high`
    /// (normalised)…
    pub low: f32,
    pub high: f32,
    /// …and its red and blue within `ratio` of its greens' mean, either way.
    pub ratio: f32,
    /// 1: each sensel also corrected by the half size's colour where it lies, so that a patch of colour reads as
    /// grey without the mosaic's pattern (`grey_pixels`); 0: by the corrections alone.
    pub local: u32,
    /// The combined picture: as `OutputParams::to_output`, white-balanced camera RGB → scene-linear BT.2020, with
    /// the exposure and HLG's scale folded in.
    #[uniform(wgsl = "mat3x3f")]
    pub to_output: [[f32; 4]; 3],
}

/// This crate's uniform structs, each generated into `shaders/uniforms/`.
pub fn uniforms() -> Vec<tonality_uniform::Requirement> {
    vec![
        tonality_uniform::Requirement::of::<Btp2Params>(),
        tonality_uniform::Requirement::of::<OutputParams>(),
        tonality_uniform::Requirement::of::<PreviewParams>(),
        tonality_uniform::Requirement::of::<WaveformParams>(),
        tonality_uniform::Requirement::of::<MonitorParams>(),
        tonality_uniform::Requirement::of::<MosaicParams>(),
        tonality_uniform::Requirement::of::<HalfParams>(),
        tonality_uniform::Requirement::of::<GreyParams>(),
    ]
}

/// The generated file for a uniform struct: Tonalité's declaration, under this project's header.
pub fn uniform_file(r: &tonality_uniform::Requirement) -> String {
    let mut out = String::from(
        "// SPDX-License-Identifier: Apache-2.0\n// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor\n",
    );
    out.push_str(&format!(
        "// Generated from `{}` by #[derive(Uniform)].\n\
         // Do not edit: change the Rust struct, then run `TONALITY_WRITE_UNIFORMS=1 cargo test -p tonality-capture-shaders`.\n",
        r.source
    ));
    for dep in (r.requires)() {
        out.push_str(&format!("//! requires: {}\n", dep.path()));
    }
    out.push('\n');
    out.push_str(&(r.declaration)());
    out
}

/// This crate's WGSL, `wgsl/`, where the uniforms' generated files are written.
pub fn shaders_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("wgsl")
}

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/files.rs"));
}

/// The source of a module, by its path under `wgsl/`: the phone's own, else Tonalité's. Both are embedded at build
/// time.
pub fn source(path: &str) -> Result<String> {
    if let Some((_, s)) = embedded::FILES.iter().find(|(p, _)| *p == path) {
        return Ok((*s).to_string());
    }
    Ok(tonality_shaders::source(path)
        .with_context(|| format!("{path}: neither the phone's nor Tonalité's"))?
        .to_string())
}

/// An entry point with every module it requires, dependencies first, each once.
pub fn compose(entry: &str) -> Result<String> {
    let mut out = String::new();
    let mut done = Vec::new();
    add(entry, &mut out, &mut done, &mut Vec::new())?;
    Ok(out)
}

/// The files `compose(entry)` puts together, in its order.
pub fn files(entry: &str) -> Result<Vec<String>> {
    let mut done = Vec::new();
    add(entry, &mut String::new(), &mut done, &mut Vec::new())?;
    Ok(done)
}

/// A file's notice: the comment lines it opens with (its licence, who wrote it, where it was ported from), up
/// to its first `//!` directive or line of code, less a generated file's instructions for regenerating it.
pub fn notice(path: &str) -> Result<Vec<String>> {
    Ok(source(path)?
        .lines()
        .take_while(|l| l.starts_with("//") && !l.starts_with("//!"))
        .filter(|l| !l.starts_with("// Generated from") && !l.starts_with("// Do not edit"))
        .map(str::to_string)
        .collect())
}

/// The licences in a file's `SPDX-License-Identifier` line.
pub fn licence(path: &str) -> Result<String> {
    notice(path)?
        .iter()
        .find_map(|l| l.strip_prefix("// SPDX-License-Identifier: "))
        .map(str::to_string)
        .with_context(|| format!("{path} has no SPDX-License-Identifier line"))
}

fn add(
    path: &str,
    out: &mut String,
    done: &mut Vec<String>,
    stack: &mut Vec<String>,
) -> Result<()> {
    if done.iter().any(|d| d == path) {
        return Ok(());
    }
    if stack.iter().any(|s| s == path) {
        bail!("{path} requires itself through {}", stack.join(" → "));
    }
    stack.push(path.to_string());
    let src = source(path)?;
    for line in src.lines() {
        // The phone's files separate their requirements by commas, Tonalité's by spaces.
        if let Some(dep) = line.trim().strip_prefix("//! requires:") {
            for dep in dep
                .split(|c: char| c == ',' || c.is_whitespace())
                .filter(|d| !d.is_empty())
            {
                add(dep, out, done, stack)?;
            }
        }
    }
    stack.pop();
    done.push(path.to_string());
    out.push_str(&format!("// ---- {path}\n"));
    out.push_str(&src);
    if !src.ends_with('\n') {
        out.push('\n');
    }
    Ok(())
}

/// A compute kernel the iPhone runs: its WGSL entry file, the name its MSL function gets, and the values of the
/// entry's pipeline-overridable constants (`override`) where they are not the entry's defaults. One entry gives
/// several kernels this way: the output in each chroma layout, and each of the tiled develop's optimisations
/// switched off, to measure what it saves (`ingest/rcd_conv_tile.wgsl`).
#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    pub entry: &'static str,
    pub name: &'static str,
    pub constants: &'static [(&'static str, f64)],
}

impl Kernel {
    const fn new(entry: &'static str, name: &'static str) -> Kernel {
        Kernel {
            entry,
            name,
            constants: &[],
        }
    }

    const fn with(
        entry: &'static str,
        name: &'static str,
        constants: &'static [(&'static str, f64)],
    ) -> Kernel {
        Kernel {
            entry,
            name,
            constants,
        }
    }
}

/// The open-gate recorder's kernels. Tonalité's passes, in the order a frame meets them: this project's unpacking,
/// Tonalité's ingest (normalisation, highlight reconstruction, RCD demosaic), this project's output in each chroma
/// layout (`hlg_p010` 4:2:0 for HEVC, `hlg_p210` 4:2:2 and `hlg_p410` 4:4:4 for ProRes). Then the tiles, which do
/// the same to the bit with less memory traffic, and their variants: `_wide` writes RCD's discriminator and low-pass
/// at every pixel (`RCD_PACKED` off), `_direct` computes each pixel's discriminators from its own samples
/// (`RCD_SHARED_TAPS` off). Last, what the camera screen shows: the output small, in each chroma layout, with its
/// waveforms counted (`preview_p010` …), the waveforms drawn, and the monitor of the sensor's frame while the
/// mosaic records (`monitor`); the mosaic packed and unpacked (capture now, develop
/// later); the half-size develop, one pixel for each 2 × 2 block with no demosaic, from a 'btp2' frame, from a
/// take's mosaic, and after Tonalité's highlight reconstruction, each in the three chroma layouts; and the grey map at
/// full size, every sensel read as grey, from either: the map itself in 16 bits, the half size's colour map beside it,
/// what the map's corrections are estimated from, and the map given the colour as a picture to view.
pub const RECORDER: &[Kernel] = &[
    Kernel::new("ios/btp2_mosaic.wgsl", "btp2_mosaic"),
    Kernel::new("ingest/normalize.wgsl", "ingest_normalize"),
    Kernel::new("ingest/hilite_half.wgsl", "hilite_half"),
    Kernel::new("ingest/hilite_reduce.wgsl", "hilite_reduce"),
    Kernel::new("ingest/hilite_assemble.wgsl", "hilite_assemble"),
    Kernel::new("ingest/hilite_doub.wgsl", "hilite_doub"),
    Kernel::new("ingest/rcd_conv.wgsl", "rcd_conv"),
    Kernel::new("ingest/rcd_green.wgsl", "rcd_green"),
    Kernel::new("ingest/rcd_rb_diag.wgsl", "rcd_rb_diag"),
    Kernel::new("ingest/rcd_rb_green.wgsl", "rcd_rb_green"),
    // For the phone's develop of a photo's own mosaic (PEER P-23): the proxy's 2× reductions and its last resample,
    // and an X-Trans mosaic's binning, as the server's ingest runs them.
    Kernel::new("ingest/downsample.wgsl", "ingest_downsample"),
    Kernel::new("ingest/resample.wgsl", "ingest_resample"),
    Kernel::new("ingest/xtrans_bin.wgsl", "xtrans_bin"),
    Kernel::new("ios/hlg_biplanar.wgsl", "hlg_p010"),
    Kernel::with("ios/hlg_biplanar.wgsl", "hlg_p210", &[("CHROMA", 1.0)]),
    Kernel::with("ios/hlg_biplanar.wgsl", "hlg_p410", &[("CHROMA", 2.0)]),
    Kernel::new("ingest/rcd_conv_tile.wgsl", "rcd_conv_tile"),
    Kernel::with(
        "ingest/rcd_conv_tile.wgsl",
        "rcd_conv_tile_wide",
        &[("RCD_PACKED", 0.0)],
    ),
    Kernel::with(
        "ingest/rcd_conv_tile.wgsl",
        "rcd_conv_tile_direct",
        &[("RCD_SHARED_TAPS", 0.0)],
    ),
    Kernel::with(
        "ingest/rcd_conv_tile.wgsl",
        "rcd_conv_tile_wide_direct",
        &[("RCD_PACKED", 0.0), ("RCD_SHARED_TAPS", 0.0)],
    ),
    Kernel::new("ingest/rcd_fill.wgsl", "rcd_fill"),
    Kernel::with(
        "ingest/rcd_fill.wgsl",
        "rcd_fill_wide",
        &[("RCD_PACKED", 0.0)],
    ),
    Kernel::new("ios/rcd_hlg_biplanar.wgsl", "rcd_hlg_p010"),
    Kernel::with(
        "ios/rcd_hlg_biplanar.wgsl",
        "rcd_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/rcd_hlg_biplanar.wgsl",
        "rcd_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
    Kernel::with(
        "ios/rcd_hlg_biplanar.wgsl",
        "rcd_hlg_p010_wide",
        &[("RCD_PACKED", 0.0)],
    ),
    Kernel::with(
        "ios/rcd_hlg_biplanar.wgsl",
        "rcd_hlg_p210_wide",
        &[("CHROMA", 1.0), ("RCD_PACKED", 0.0)],
    ),
    Kernel::with(
        "ios/rcd_hlg_biplanar.wgsl",
        "rcd_hlg_p410_wide",
        &[("CHROMA", 2.0), ("RCD_PACKED", 0.0)],
    ),
    Kernel::new("ingest/hilite_doub_assemble.wgsl", "hilite_doub_assemble"),
    Kernel::new("ingest/hilite_reduce_tile.wgsl", "hilite_reduce_tile"),
    Kernel::new("ingest/normalize_half.wgsl", "normalize_half"),
    Kernel::new("ios/btp2_normalize_half.wgsl", "btp2_normalize_half"),
    Kernel::new("ios/preview.wgsl", "preview_p010"),
    Kernel::with("ios/preview.wgsl", "preview_p210", &[("CHROMA", 1.0)]),
    Kernel::with("ios/preview.wgsl", "preview_p410", &[("CHROMA", 2.0)]),
    Kernel::new("ios/waveform.wgsl", "waveform"),
    Kernel::new("ios/monitor.wgsl", "monitor"),
    Kernel::new("ios/mosaic_pack.wgsl", "mosaic_pack"),
    Kernel::new("ios/mosaic_unpack.wgsl", "mosaic_unpack"),
    Kernel::new("ios/btp2_half_hlg.wgsl", "btp2_half_hlg_p010"),
    Kernel::with(
        "ios/btp2_half_hlg.wgsl",
        "btp2_half_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/btp2_half_hlg.wgsl",
        "btp2_half_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
    Kernel::new("ios/mosaic_half_hlg.wgsl", "mosaic_half_hlg_p010"),
    Kernel::with(
        "ios/mosaic_half_hlg.wgsl",
        "mosaic_half_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/mosaic_half_hlg.wgsl",
        "mosaic_half_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
    Kernel::new("ios/half_hlg_biplanar.wgsl", "half_hlg_p010"),
    Kernel::with(
        "ios/half_hlg_biplanar.wgsl",
        "half_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/half_hlg_biplanar.wgsl",
        "half_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
    Kernel::new("ios/btp2_grey.wgsl", "btp2_grey"),
    Kernel::new("ios/mosaic_grey.wgsl", "mosaic_grey"),
    Kernel::new("ios/btp2_colour.wgsl", "btp2_colour"),
    Kernel::new("ios/mosaic_colour.wgsl", "mosaic_colour"),
    Kernel::new("ios/btp2_grey_stats.wgsl", "btp2_grey_stats"),
    Kernel::new("ios/mosaic_grey_stats.wgsl", "mosaic_grey_stats"),
    Kernel::new("ios/btp2_combined_hlg.wgsl", "btp2_combined_hlg_p010"),
    Kernel::with(
        "ios/btp2_combined_hlg.wgsl",
        "btp2_combined_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/btp2_combined_hlg.wgsl",
        "btp2_combined_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
    Kernel::new("ios/mosaic_combined_hlg.wgsl", "mosaic_combined_hlg_p010"),
    Kernel::with(
        "ios/mosaic_combined_hlg.wgsl",
        "mosaic_combined_hlg_p210",
        &[("CHROMA", 1.0)],
    ),
    Kernel::with(
        "ios/mosaic_combined_hlg.wgsl",
        "mosaic_combined_hlg_p410",
        &[("CHROMA", 2.0)],
    ),
];

/// The photo develop, the web's `client/develop.wgsl` as its compute entry `cs` (the fragment entry `fs` is the
/// browser's and the server's; both call one `develop` function, so the maths is written once): the source pixel
/// through the whole chain to display-linear colour, one thread per pixel of the storage texture it writes.
/// Its bindings are the fragment pass's to the number, in three groups (the parameters and the tables, the masks,
/// the output); `tonality-capture-msl` writes its MSL as `develop.metal`, its table into `kernels.json` beside the
/// recorder's, and its uniform structs as Swift (`swift::uniforms`, `DevelopUniforms.swift`). The phone compares it
/// with its hand-written develop before any of its pixels move (tonalite-ios docs/SHADER-COMPARISON.md).
pub const DEVELOP: Kernel = Kernel::new("client/develop.wgsl", "develop");

/// Every kernel `tonality-capture-msl` writes: the recorder's, then the develop.
pub fn kernels() -> Vec<Kernel> {
    RECORDER.iter().copied().chain([DEVELOP]).collect()
}

/// Every file `tonality-capture-msl` writes, by name: each kernel's `.metal`, `kernels.json` (`msl::outputs`) and
/// `DevelopUniforms.swift`.
pub fn outputs() -> Result<Vec<(String, String)>> {
    let mut files = msl::outputs(&kernels())?;
    files.push((
        "DevelopUniforms.swift".to_string(),
        swift::uniforms(&DEVELOP)?,
    ));
    Ok(files)
}

/// Where the phone keeps a file `tonality-capture-msl` wrote, given its kernels folder
/// (`Packages/TonaliteKit/Sources/MetalKernels/Kernels`): the paths to look at, in order. A `.metal` and
/// `kernels.json` are in that folder. A `.swift` is there, or else in `Sources/DevelopUniforms/` beside
/// `MetalKernels/`, where the phone's `dev/sync-kernels` moves `DevelopUniforms.swift` (P-52): SwiftPM copies the
/// kernels folder as a resource, so the plain Swift that `Develop` and `Render` import has a target of its own.
pub fn committed_paths(kernels: &Path, name: &str) -> Vec<PathBuf> {
    let mut paths = vec![kernels.join(name)];
    if Path::new(name).extension().is_some_and(|e| e == "swift") {
        paths.push(kernels.join("../../DevelopUniforms").join(name));
    }
    paths
}

/// Parses and validates composed WGSL.
pub fn module(entry: &str) -> Result<(naga::Module, naga::valid::ModuleInfo)> {
    let src = compose(entry)?;
    let module = naga::front::wgsl::parse_str(&src)
        .map_err(|e| anyhow!("{entry}: {}", e.emit_to_string(&src)))?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|e| anyhow!("{entry}: {}", e.emit_to_string(&src)))?;
    Ok((module, info))
}
