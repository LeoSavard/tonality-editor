// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! WGSL → MSL for one compute kernel, with the binding table the Swift runner needs: each `@binding` gets the
//! next Metal buffer, texture or sampler slot of its kind, in binding order. naga is set up as wgpu sets it up
//! for Metal (explicit bindings, `Restrict` bounds checks), so a kernel behaves on the iPhone as it does under
//! wgpu on a Mac.

use crate::Kernel;
use anyhow::{Context, Result, anyhow, bail};
use naga::back::msl;
use serde_json::{Value, json};

/// Metal Shading Language version the kernels are written for (iOS 16 and macOS 13 onwards).
pub const LANG_VERSION: (u8, u8) = (3, 0);

/// A kernel in MSL, and how to call it.
pub struct Translated {
    pub source: String,
    /// The `kernel` function's name in `source`.
    pub function: String,
    pub workgroup_size: [u32; 3],
    /// One entry per `@binding`, in order: its kind, slot and what it holds.
    pub bindings: Vec<Value>,
    /// Each uniform struct the kernel binds, by name, and its layout (`layout`).
    pub uniforms: Vec<(String, Value)>,
    /// The bytes of each `var<workgroup>` the kernel uses, in the order of its threadgroup arguments (naga's
    /// order of global variables), each rounded up to 16 as Metal asks: the runner sets each length with
    /// `setThreadgroupMemoryLength(_:index:)`, as wgpu does, or the arrays have no memory.
    pub threadgroup_memory: Vec<u32>,
}

fn validate(module: &naga::Module, entry: &str) -> Result<naga::valid::ModuleInfo> {
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(module)
    .map_err(|e| anyhow!("{entry}: {e:?}"))
}

pub fn translate(kernel: &Kernel) -> Result<Translated> {
    let (mut module, _) = crate::module(kernel.entry)?;
    if module.entry_points.len() != 1 {
        bail!("{}: one entry point expected", kernel.entry);
    }
    module.entry_points[0].name = kernel.name.to_string();
    let info = validate(&module, kernel.entry)?;
    // The bindings are those the entry declares, whatever its constants leave unused, so that every kernel made
    // from one entry is called alike.
    let declared = module.clone();
    let (module, info) = if module.overrides.is_empty() {
        if !kernel.constants.is_empty() {
            bail!("{}: has no overrides to set", kernel.entry);
        }
        (module, info)
    } else {
        let mut constants = naga::back::PipelineConstants::default();
        for (name, value) in kernel.constants {
            constants.insert(name.to_string(), *value);
        }
        let (module, _) = naga::back::pipeline_constants::process_overrides(
            &module,
            &info,
            Some((naga::ShaderStage::Compute, kernel.name)),
            &constants,
        )
        .map_err(|e| anyhow!("{} {:?}: {e}", kernel.entry, kernel.constants))?;
        let mut module = module.into_owned();
        prune(&mut module);
        naga::compact::compact(&mut module, naga::compact::KeepUnused::No);
        let info = validate(&module, kernel.entry)?;
        (module, info)
    };

    let mut resources = msl::BindingMap::default();
    let mut bindings = Vec::new();
    let mut uniforms = Vec::new();
    let (mut buffers, mut textures, mut samplers) = (0u8, 0u8, 0u8);
    let mut globals: Vec<_> = declared
        .global_variables
        .iter()
        .filter_map(|(_, g)| g.binding.map(|b| (b, g)))
        .collect();
    globals.sort_by_key(|(b, _)| (b.group, b.binding));
    for (binding, g) in globals {
        if binding.group != 0 {
            bail!("{}: only group 0 is bound", kernel.entry);
        }
        let ty = &declared.types[g.ty];
        let mut target = msl::BindTarget::default();
        let entry = match (&g.space, &ty.inner) {
            (naga::AddressSpace::Uniform, _) => {
                target.buffer = Some(buffers);
                buffers += 1;
                let name = ty.name.clone().context("an unnamed uniform struct")?;
                uniforms.push((name.clone(), layout(&declared, ty)?));
                json!({"kind": "uniform", "type": name, "size": ty.inner.size(declared.to_ctx())})
            }
            (naga::AddressSpace::Storage { access }, _) => {
                target.buffer = Some(buffers);
                target.mutable = access.contains(naga::StorageAccess::STORE);
                buffers += 1;
                json!({"kind": "storage", "writes": target.mutable})
            }
            (naga::AddressSpace::Handle, naga::TypeInner::Image { class, .. }) => {
                target.texture = Some(textures);
                textures += 1;
                match class {
                    naga::ImageClass::Storage { format, access } => json!({
                        "kind": "storage_texture",
                        "format": format!("{format:?}"),
                        "writes": access.contains(naga::StorageAccess::STORE),
                    }),
                    naga::ImageClass::Sampled { kind, .. } => {
                        json!({"kind": "texture", "sample": format!("{kind:?}")})
                    }
                    other => bail!("{}: {other:?} is not bound by the runner", kernel.entry),
                }
            }
            (naga::AddressSpace::Handle, naga::TypeInner::Sampler { .. }) => {
                target.sampler = Some(msl::BindSamplerTarget::Resource(samplers));
                samplers += 1;
                json!({"kind": "sampler"})
            }
            (space, inner) => bail!("{}: {space:?} {inner:?} is not bound", kernel.entry),
        };
        let slot = target
            .buffer
            .or(target.texture)
            .or(match target.sampler {
                Some(msl::BindSamplerTarget::Resource(s)) => Some(s),
                _ => None,
            })
            .context("no slot")?;
        let mut entry = entry;
        entry["binding"] = json!(binding.binding);
        entry["name"] = json!(g.name);
        entry["slot"] = json!(slot);
        bindings.push(entry);
        resources.insert(binding, target);
    }

    let used = info.get_entry_point(0);
    let threadgroup_memory = module
        .global_variables
        .iter()
        .filter(|(h, g)| g.space == naga::AddressSpace::WorkGroup && !used[*h].is_empty())
        .map(|(_, g)| module.types[g.ty].inner.size(module.to_ctx()).div_ceil(16) * 16)
        .collect();

    let checks = naga::proc::BoundsCheckPolicy::Restrict;
    let options = msl::Options {
        lang_version: LANG_VERSION,
        per_entry_point_map: msl::EntryPointResourceMap::from([(
            kernel.name.to_string(),
            msl::EntryPointResources {
                resources,
                ..Default::default()
            },
        )]),
        fake_missing_bindings: false,
        // Not zeroed: a kernel writes a workgroup array before it reads it (`ingest/rcd_tile.wgsl`), and naga zeroes
        // one from a single invocation through a temporary the size of the array, which made the tile six times
        // slower than the passes it replaces.
        zero_initialize_workgroup_memory: false,
        // wgpu's guards against hostile shaders, which these kernels are not: every loop has a fixed bound and every
        // integer division a constant divisor. The loop counter kept Apple's compiler from unrolling the
        // pyramid's 5 × 5 loops.
        force_loop_bounding: false,
        emit_int_div_checks: false,
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: checks,
            buffer: checks,
            image_load: checks,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        ..Default::default()
    };
    let pipeline = msl::PipelineOptions {
        entry_point: Some((naga::ShaderStage::Compute, kernel.name.to_string())),
        ..Default::default()
    };
    let (body, out) = msl::write_string(&module, &info, &options, &pipeline)
        .map_err(|e| anyhow!("{}: {e:?}", kernel.entry))?;
    let function = out
        .entry_point_names
        .into_iter()
        .next()
        .context("no entry point")?
        .map_err(|e| anyhow!("{}: {e:?}", kernel.entry))?;
    let source = header(kernel)? + &body;
    Ok(Translated {
        source,
        function,
        workgroup_size: module.entry_points[0].workgroup_size,
        bindings,
        uniforms,
        threadgroup_memory,
    })
}

/// A uniform struct's layout as naga reads it in the WGSL: its size, and each field's name, offset, size and scalar
/// type, in order. The Swift runner fills a uniform by field name from it, so that no offset is copied by hand.
fn layout(module: &naga::Module, ty: &naga::Type) -> Result<Value> {
    let naga::TypeInner::Struct { members, span } = &ty.inner else {
        bail!("{:?}: a uniform that is not a struct", ty.name)
    };
    let fields = members
        .iter()
        .map(|m| {
            let inner = &module.types[m.ty].inner;
            Ok(json!({
                "name": m.name.as_deref().context("an unnamed field")?,
                "offset": m.offset,
                "size": inner.size(module.to_ctx()),
                "scalar": scalar(module, inner)?,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"size": span, "fields": fields}))
}

/// The scalar a uniform field is made of: `f32`, `u32` or `i32`.
fn scalar(module: &naga::Module, inner: &naga::TypeInner) -> Result<&'static str> {
    use naga::{ScalarKind as K, TypeInner as T};
    let s = match inner {
        T::Scalar(s) | T::Vector { scalar: s, .. } | T::Matrix { scalar: s, .. } | T::Atomic(s) => {
            *s
        }
        T::Array { base, .. } => return scalar(module, &module.types[*base].inner),
        other => bail!("a uniform field of {other:?}"),
    };
    Ok(match (s.kind, s.width) {
        (K::Float, 4) => "f32",
        (K::Uint, 4) => "u32",
        (K::Sint, 4) => "i32",
        other => bail!("a uniform field of {other:?}"),
    })
}

/// Every file `tonality-capture-msl` writes for `kernels`, by name: each kernel's `<name>.metal`, and `kernels.json`, the table
/// the Swift runner reads (each kernel's function, workgroup size, bindings and workgroup memory, and each uniform
/// struct's layout).
pub fn outputs(kernels: &[Kernel]) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    let mut table = serde_json::Map::new();
    let mut uniforms = serde_json::Map::new();
    for kernel in kernels {
        let t = translate(kernel)?;
        for (name, layout) in t.uniforms {
            let seen = uniforms
                .entry(name.clone())
                .or_insert_with(|| layout.clone());
            if *seen != layout {
                bail!("{name} has two layouts");
            }
        }
        table.insert(
            kernel.name.to_string(),
            json!({
                "entry": kernel.entry,
                "function": t.function,
                "workgroupSize": t.workgroup_size,
                "bindings": t.bindings,
                "threadgroupMemory": t.threadgroup_memory,
            }),
        );
        files.push((format!("{}.metal", kernel.name), t.source));
    }
    let json = serde_json::to_string_pretty(&json!({
        "comment": "Part of Tonalité, by LeoSavard on GitHub. Generated by tonality-capture-msl (crates/capture-shaders) from the WGSL; do not edit. Each kernel's licence and notices are at the top of its .metal file.",
        "metalVersion": format!("{}.{}", LANG_VERSION.0, LANG_VERSION.1),
        "kernels": table,
        "uniforms": uniforms,
    }))?;
    files.push(("kernels.json".to_string(), json + "\n"));
    Ok(files)
}

/// Whether an expression is a boolean the pipeline constants fixed, and which.
type Known<'a> =
    dyn Fn(&naga::Arena<naga::Expression>, naga::Handle<naga::Expression>) -> Option<bool> + 'a;

/// Replaces each `if` whose condition the pipeline constants decided with the branch taken, so that what the
/// other branch alone uses (a workgroup array above all, whose memory a kernel is given whether it runs or not)
/// is left out by the compaction that follows.
fn prune(module: &mut naga::Module) {
    let (constants, globals) = (&module.constants, &module.global_expressions);
    let known = |exprs: &naga::Arena<naga::Expression>, h: naga::Handle<naga::Expression>| {
        let literal = match exprs[h] {
            naga::Expression::Constant(c) => &globals[constants[c].init],
            ref e => e,
        };
        match *literal {
            naga::Expression::Literal(naga::Literal::Bool(b)) => Some(b),
            _ => None,
        }
    };
    fn block(b: &mut naga::Block, exprs: &naga::Arena<naga::Expression>, known: &Known<'_>) {
        for (statement, span) in std::mem::take(b).span_into_iter() {
            let statement = match statement {
                naga::Statement::If {
                    condition,
                    mut accept,
                    mut reject,
                } => {
                    block(&mut accept, exprs, known);
                    block(&mut reject, exprs, known);
                    match known(exprs, condition) {
                        Some(true) => naga::Statement::Block(accept),
                        Some(false) => naga::Statement::Block(reject),
                        None => naga::Statement::If {
                            condition,
                            accept,
                            reject,
                        },
                    }
                }
                naga::Statement::Block(mut inner) => {
                    block(&mut inner, exprs, known);
                    naga::Statement::Block(inner)
                }
                naga::Statement::Loop {
                    mut body,
                    mut continuing,
                    break_if,
                } => {
                    block(&mut body, exprs, known);
                    block(&mut continuing, exprs, known);
                    naga::Statement::Loop {
                        body,
                        continuing,
                        break_if,
                    }
                }
                naga::Statement::Switch {
                    selector,
                    mut cases,
                } => {
                    for case in &mut cases {
                        block(&mut case.body, exprs, known);
                    }
                    naga::Statement::Switch { selector, cases }
                }
                other => other,
            };
            b.push(statement, span);
        }
    }
    for (_, f) in module.functions.iter_mut() {
        block(&mut f.body, &f.expressions, &known);
    }
    for e in &mut module.entry_points {
        block(&mut e.function.body, &e.function.expressions, &known);
    }
}

/// The MSL's opening comment: every licence of the files it was translated from, then each file's own notice,
/// which hold for the translation too (a translation of vkdt's BSD-2-Clause code keeps its copyright and
/// licence).
fn header(kernel: &Kernel) -> Result<String> {
    let files = crate::files(kernel.entry)?;
    let mut licences: Vec<String> = Vec::new();
    for f in &files {
        for id in crate::licence(f)?.split(" AND ") {
            if !licences.iter().any(|l| l == id) {
                licences.push(id.to_string());
            }
        }
    }
    let mut out = format!(
        "// SPDX-License-Identifier: {}\n\
         // Part of Tonalité, by LeoSavard on GitHub: translated by naga from `{}` and the files it requires\n\
         // (crates/capture-shaders, `tonality-capture-msl`){}; do not edit. Their notices follow, and hold for this translation.\n",
        licences.join(" AND "),
        kernel.entry,
        kernel
            .constants
            .iter()
            .map(|(name, value)| format!(", with {name} = {value}"))
            .collect::<String>()
    );
    for f in &files {
        out.push_str(&format!("//\n// ---- {f}\n"));
        for line in crate::notice(f)? {
            out.push_str(&line);
            out.push('\n');
        }
    }
    Ok(out)
}
