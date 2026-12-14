// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité NLE, by LeoSavard on GitHub.
//! `nle-msl <dir>`: the iPhone's kernels in MSL, one `<name>.metal` each, and `kernels.json`, the table the Swift
//! runner reads (function, workgroup size, bindings, and each uniform struct's fields).

use anyhow::{Result, bail};
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        bail!("usage: nle-msl <dir>")
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    for (name, text) in nle_shaders::msl::outputs(nle_shaders::RECORDER)? {
        std::fs::write(dir.join(name), text)?;
    }
    println!(
        "wrote {} kernels to {}",
        nle_shaders::RECORDER.len(),
        dir.display()
    );
    Ok(())
}
