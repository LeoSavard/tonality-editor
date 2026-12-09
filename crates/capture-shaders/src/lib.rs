// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! This project's WGSL (`shaders/` at the repository's root) and Tonalité's, composed the way Tonalité composes
//! its own (`//! requires:`, this project's modules first), and translated by naga into the Metal Shading
//! Language for the iPhone (docs/PLAN.md §4.10). Every pixel operation is written once, in WGSL; nothing here
//! writes MSL by hand.

use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};
use tonality_uniform::Uniform;

pub mod msl;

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

/// This crate's uniform structs, each generated into `shaders/uniforms/`.
pub fn uniforms() -> Vec<tonality_uniform::Requirement> {
    vec![
        tonality_uniform::Requirement::of::<Btp2Params>(),
        tonality_uniform::Requirement::of::<OutputParams>(),
    ]
}

/// The generated file for a uniform struct: Tonalité's declaration, under this project's header.
pub fn uniform_file(r: &tonality_uniform::Requirement) -> String {
    let mut out = String::from(
        "// SPDX-License-Identifier: Apache-2.0\n// Part of Tonalité NLE, by LeoSavard on GitHub.\n",
    );
    out.push_str(&format!(
        "// Generated from `{}` by #[derive(Uniform)].\n\
         // Do not edit: change the Rust struct, then run `NLE_WRITE_UNIFORMS=1 cargo test -p nle-shaders`.\n",
        r.source
    ));
    for dep in (r.requires)() {
        out.push_str(&format!("//! requires: {}\n", dep.path()));
    }
    out.push('\n');
    out.push_str(&(r.declaration)());
    out
}

/// `shaders/` at the repository's root.
pub fn shaders_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders")
}

/// The source of a module, by its path under `shaders/`: this project's own, else Tonalité's.
pub fn source(path: &str) -> Result<String> {
    let own = shaders_dir().join(path);
    if own.is_file() {
        return std::fs::read_to_string(&own).with_context(|| own.display().to_string());
    }
    Ok(tonality_shaders::source(path)
        .with_context(|| format!("{path}: neither this project's nor Tonalité's"))?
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
        if let Some(dep) = line.trim().strip_prefix("//! requires:") {
            for dep in dep.split(',') {
                add(dep.trim(), out, done, stack)?;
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

/// A compute kernel the iPhone runs: its WGSL entry file and the name its MSL function gets.
#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    pub entry: &'static str,
    pub name: &'static str,
}

/// The open-gate recorder's kernels, in the order a frame meets them: this project's unpacking, Tonalité's
/// ingest (normalisation, highlight reconstruction, RCD demosaic), this project's output.
pub const RECORDER: &[Kernel] = &[
    Kernel {
        entry: "ios/btp2_mosaic.wgsl",
        name: "btp2_mosaic",
    },
    Kernel {
        entry: "ingest/normalize.wgsl",
        name: "ingest_normalize",
    },
    Kernel {
        entry: "ingest/hilite_half.wgsl",
        name: "hilite_half",
    },
    Kernel {
        entry: "ingest/hilite_reduce.wgsl",
        name: "hilite_reduce",
    },
    Kernel {
        entry: "ingest/hilite_assemble.wgsl",
        name: "hilite_assemble",
    },
    Kernel {
        entry: "ingest/hilite_doub.wgsl",
        name: "hilite_doub",
    },
    Kernel {
        entry: "ingest/rcd_conv.wgsl",
        name: "rcd_conv",
    },
    Kernel {
        entry: "ingest/rcd_green.wgsl",
        name: "rcd_green",
    },
    Kernel {
        entry: "ingest/rcd_rb_diag.wgsl",
        name: "rcd_rb_diag",
    },
    Kernel {
        entry: "ingest/rcd_rb_green.wgsl",
        name: "rcd_rb_green",
    },
    Kernel {
        entry: "ios/hlg_p010.wgsl",
        name: "hlg_p010",
    },
    Kernel {
        entry: "ingest/rcd_conv_tile.wgsl",
        name: "rcd_conv_tile",
    },
    Kernel {
        entry: "ingest/rcd_fill.wgsl",
        name: "rcd_fill",
    },
    Kernel {
        entry: "ios/rcd_hlg_p010.wgsl",
        name: "rcd_hlg_p010",
    },
    Kernel {
        entry: "ingest/hilite_doub_assemble.wgsl",
        name: "hilite_doub_assemble",
    },
    Kernel {
        entry: "ingest/hilite_reduce_tile.wgsl",
        name: "hilite_reduce_tile",
    },
    Kernel {
        entry: "ingest/normalize_half.wgsl",
        name: "normalize_half",
    },
    Kernel {
        entry: "ios/btp2_normalize_half.wgsl",
        name: "btp2_normalize_half",
    },
];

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
