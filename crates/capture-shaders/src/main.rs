// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality-capture-msl <dir>`: the iPhone's kernels in MSL, one `<name>.metal` each (the recorder's and the photo
//! develop's), `kernels.json`, the table the Swift runner reads (function, workgroup size, bindings, and each uniform
//! struct's fields), and `DevelopUniforms.swift`, the develop's uniform structs for Swift to fill.

use anyhow::{Result, bail};
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        bail!("usage: tonality-capture-msl <dir>")
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    for (name, text) in tonality_capture_shaders::outputs()? {
        std::fs::write(dir.join(name), text)?;
    }
    println!(
        "wrote {} kernels to {}",
        tonality_capture_shaders::kernels().len(),
        dir.display()
    );
    Ok(())
}
