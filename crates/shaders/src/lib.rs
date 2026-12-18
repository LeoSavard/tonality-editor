// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! WGSL composition. A file declares its dependencies with `//! requires: a.wgsl b.wgsl` lines; composing an
//! entry file emits every dependency once, depth-first, before the file that needs it. The browser loads the
//! composed output written by `tonality-dev shaders`, so both sides compile byte-identical WGSL.

use anyhow::{Context, Result, bail};

include!(concat!(env!("OUT_DIR"), "/files.rs"));

/// The ingest passes the browser runs too, for decoding a RAW there (docs/SERVERLESS.md): the same files
/// the worker runs, so a proxy the browser made is the server's. Every `client/` file is an entry without being listed.
const WEB_INGEST: &[&str] = &[
    "ingest/normalize.wgsl",
    "ingest/hilite_half.wgsl",
    "ingest/hilite_reduce.wgsl",
    "ingest/hilite_assemble.wgsl",
    "ingest/hilite_doub.wgsl",
    "ingest/rcd_conv.wgsl",
    "ingest/rcd_green.wgsl",
    "ingest/rcd_rb_diag.wgsl",
    "ingest/rcd_rb_green.wgsl",
    "ingest/xtrans_bin.wgsl",
    "ingest/downsample.wgsl",
    "ingest/resample.wgsl",
];

/// The denoise passes the browser runs over the proxy (`web/src/lib/gpu/denoise.ts`): the worker's own, so the
/// preview's noise reduction is the export's method at the preview's scale.
pub const WEB_DENOISE: &[&str] = &[
    "detail/to_opponent.wgsl",
    "detail/from_opponent.wgsl",
    "detail/atrous_blur.wgsl",
    "detail/shrink.wgsl",
    "detail/detail_band.wgsl",
];

/// Entry points that the browser needs, composed into `web/src/lib/gpu/wgsl/`: all of `client/`, then
/// [`WEB_INGEST`] and [`WEB_DENOISE`].
pub fn web_entries() -> impl Iterator<Item = &'static str> {
    CLIENT_ENTRIES
        .iter()
        .chain(WEB_INGEST)
        .chain(WEB_DENOISE)
        .copied()
}

pub fn source(path: &str) -> Result<&'static str> {
    FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, s)| *s)
        .with_context(|| format!("unknown shader {path}"))
}

fn requires(src: &str) -> impl Iterator<Item = &str> {
    src.lines()
        .filter_map(|l| l.trim().strip_prefix("//! requires:"))
        .flat_map(|rest| rest.split_whitespace())
}

pub fn compose(entry: &str) -> Result<String> {
    fn visit(
        path: &str,
        stack: &mut Vec<String>,
        done: &mut Vec<String>,
        out: &mut String,
    ) -> Result<()> {
        if done.iter().any(|d| d == path) {
            return Ok(());
        }
        if stack.iter().any(|s| s == path) {
            bail!("shader dependency cycle through {path}");
        }
        stack.push(path.to_string());
        let src = source(path)?;
        for dep in requires(src) {
            visit(dep, stack, done, out)?;
        }
        stack.pop();
        out.push_str(&format!("// ---- {path}\n"));
        out.push_str(src);
        if !src.ends_with('\n') {
            out.push('\n');
        }
        done.push(path.to_string());
        Ok(())
    }
    let mut out = String::new();
    visit(entry, &mut Vec::new(), &mut Vec::new(), &mut out)?;
    Ok(out)
}

/// Server-only entry points (compiled by the worker with wgpu).
pub const SERVER_ENTRIES: &[&str] = &[
    "ingest/normalize.wgsl",
    "ingest/hilite_half.wgsl",
    "ingest/hilite_reduce.wgsl",
    "ingest/hilite_assemble.wgsl",
    "ingest/hilite_doub.wgsl",
    "ingest/rcd_conv.wgsl",
    "ingest/rcd_green.wgsl",
    "ingest/rcd_rb_diag.wgsl",
    "ingest/rcd_rb_green.wgsl",
    "ingest/xtrans_bin.wgsl",
    "ingest/downsample.wgsl",
    "ingest/resample.wgsl",
    "detail/to_opponent.wgsl",
    "detail/from_opponent.wgsl",
    "detail/atrous_blur.wgsl",
    "detail/shrink.wgsl",
    "detail/detail_band.wgsl",
    "detail/gauss.wgsl",
    "detail/rl_luma.wgsl",
    "detail/rl_ratio.wgsl",
    "detail/rl_update.wgsl",
    "detail/rl_apply.wgsl",
    "detail/crop.wgsl",
    "server/warp.wgsl",
    "server/video_in.wgsl",
    "server/video_out.wgsl",
];

/// File name used for a composed entry, e.g. `client/develop.wgsl` -> `client_develop.wgsl`.
pub fn composed_name(entry: &str) -> String {
    entry.replace('/', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn develop_composes_each_module_once() {
        let s = compose("client/develop.wgsl").unwrap();
        assert_eq!(s.matches("// ---- common/color.wgsl").count(), 1);
        assert!(
            s.find("// ---- uniforms/develop_params.wgsl").unwrap()
                < s.find("// ---- client/develop.wgsl").unwrap()
        );
    }

    #[test]
    fn web_entries_parse_and_validate() {
        for entry in web_entries().chain(SERVER_ENTRIES.iter().copied()) {
            let src = compose(entry).unwrap();
            let module = naga::front::wgsl::parse_str(&src)
                .unwrap_or_else(|e| panic!("{entry}: {}", e.emit_to_string(&src)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{entry}: {}", e.emit_to_string(&src)));
        }
    }

    #[test]
    fn every_shader_has_an_spdx_header() {
        for (path, src) in FILES {
            assert!(
                src.starts_with("// SPDX-License-Identifier: "),
                "{path} lacks an SPDX header"
            );
            let id = src.lines().next().unwrap();
            assert!(!id.contains("GPL"), "{path} carries a GPL-family licence");
            if id.contains("BSD-2-Clause") {
                assert!(
                    src.contains("Ported from vkdt") || src.contains("vkdt src/pipe"),
                    "{path} is BSD-2-Clause but doesn't name its origin"
                );
            }
        }
    }

    /// No shader stores into one component of a vector by an index computed as it runs (`v[k] = …` on a `vec2f`):
    /// valid WGSL, but a desktop Vulkan driver compiled it to a store to the other component in the phone's ingest
    /// kernels (tonality-capture-shaders), red and blue swapped at every green pixel (48f900a; docs/REGRESSIONS.md).
    /// The same check here, on every entry the browser and the server run.
    #[test]
    fn no_store_into_a_vector_by_a_computed_index() {
        use naga::{Block, Expression, Statement, TypeInner};
        fn stores(
            module: &naga::Module,
            f: &naga::Function,
            block: &Block,
            found: &mut Vec<String>,
        ) {
            for s in block.iter() {
                match s {
                    Statement::Store { pointer, .. } => {
                        if let Expression::Access { base, .. } = f.expressions[*pointer] {
                            let ty = match f.expressions[base] {
                                Expression::LocalVariable(v) => Some(f.local_variables[v].ty),
                                Expression::GlobalVariable(v) => {
                                    Some(module.global_variables[v].ty)
                                }
                                _ => None,
                            };
                            if let Some(ty) = ty
                                && matches!(module.types[ty].inner, TypeInner::Vector { .. })
                            {
                                found.push(f.name.clone().unwrap_or_default());
                            }
                        }
                    }
                    Statement::Block(b) => stores(module, f, b, found),
                    Statement::If { accept, reject, .. } => {
                        stores(module, f, accept, found);
                        stores(module, f, reject, found);
                    }
                    Statement::Loop {
                        body, continuing, ..
                    } => {
                        stores(module, f, body, found);
                        stores(module, f, continuing, found);
                    }
                    Statement::Switch { cases, .. } => {
                        for c in cases {
                            stores(module, f, &c.body, found);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut found = Vec::new();
        for entry in web_entries().chain(SERVER_ENTRIES.iter().copied()) {
            let module = naga::front::wgsl::parse_str(&compose(entry).unwrap()).unwrap();
            let mut here = Vec::new();
            for (_, f) in module.functions.iter() {
                stores(&module, f, &f.body, &mut here);
            }
            for e in &module.entry_points {
                stores(&module, &e.function, &e.function.body, &mut here);
            }
            found.extend(here.into_iter().map(|f| format!("{entry}: in {f}")));
        }
        assert!(
            found.is_empty(),
            "a vector stored into by a computed index:\n{}",
            found.join("\n")
        );
    }
}
