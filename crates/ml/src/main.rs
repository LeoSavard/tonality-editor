// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
//! `tonality-ml`: the models, as a program the worker starts when a task needs one.
//!
//!     tonality-ml serve --models DIR --cache DIR [--idle 120] [--rest-after 3] [--gpu-share 0.8]
//!     tonality-ml run --models DIR faces|subject|refine|parts|depth PICTURE [OUT.png]
//!     tonality-ml run --models DIR segment PICTURE OUT.png --prompts PROMPTS.json     OUT-1.png, OUT-2.png…
//!     tonality-ml check --models DIR --cache DIR [REFERENCES] [--model ID]...
//!
//! **serve** answers requests on stdin, which the worker makes one end of a Unix socket pair, so replies go back
//! on the same descriptor and stdout and stderr stay free for logs. It exits when stdin closes or after
//! `--idle` seconds without a request: burn keeps GPU memory until its process ends. With `--rest-after`, what it
//! keeps beyond the models' weights is given back after that many seconds without a request, and asked for again
//! by the next one.
//!
//! **check** says whether the kernels kept in the cache are what compiling them now gives. Each model runs on a
//! fixed input twice, a process each: as the server runs it, then with every kernel compiled anew and the cache's
//! tuning. The two outputs are to be the same to the bit, which they are on a sound cache; a kept kernel served
//! where it doesn't fit, which has been seen once, shows as a model whose two outputs differ, and by how much.
//! With REFERENCES (a folder of `<name>.parity.json`, addons/reference.py) the inputs are the recorded ones and
//! the outputs are also held to ONNX Runtime's. It fails when a model's outputs differ, and says how to have the
//! kernels compiled again. A model the GPU has no room for is named and left out.
//!
//! A frame is a little-endian u32 length, that many bytes of JSON, then the pixels the JSON describes.
//!
//!     → {"task": "faces" | "subject" | "refine" | "parts" | "depth", "width": W, "height": H, "longEdge": N}   W × H × 3 bytes, sRGB
//!     → {"task": "segment", "width": W, "height": H, "longEdge": N, "prompts": [{"points": [[x, y]], "box": [l, t, r, b]}]}
//!                                                                                        W × H × 3 bytes, sRGB
//!     → {"task": "warm"}                                                                 no pixels
//!     ← {"ok": true, "faces": [...]}                                                     no pixels
//!     ← {"ok": true, "width": W, "height": H, "channels": C, "madeBy": "..."}             W × H × C bytes
//!     ← {"ok": true, "width": W, "height": H, "channels": C, "madeBy": "...", "scores": [...]}   the same, for segment
//!     ← {"ok": false, "error": "..."}                                                    no pixels
//!
//! `longEdge` bounds a mask's size (default 1024); masks are never larger than the picture. `segment` (the add-on
//! `segment-sam21`) answers a channel a prompt, in their order, and each one's score; positions are fractions of the
//! picture. The picture is encoded once however many prompts there are, and again only for another picture.
//!
//! `madeBy` names the models that made a mask (`subject-hr`, `birefnet+matte-vitmatte`, `birefnet`,
//! `depth-da3`, `depth`, `multiclass`): which ones answer a task depends on the room the GPU has
//! when it is asked (`tonality_ml::memory`). `--gpu-memory GB` puts a ceiling on what the models may take; without
//! it, it is what the GPU has free.

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use tonality_ml::{Compute, Face, Ml, PARTS, Picture, Planes, Precision};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Where the weights are (`dev/ml-models` writes them).
    #[arg(long, global = true, default_value = "/usr/share/tonality/models")]
    models: PathBuf,
    /// Writable directory for what is learnt about this GPU: tuned kernels and the driver's shader cache.
    #[arg(long, global = true)]
    cache: Option<PathBuf>,
    /// f32 everywhere, even where the GPU has f16.
    #[arg(long, global = true)]
    f32: bool,
    /// Where the models run: `auto` takes a discrete GPU and the CPU anywhere else (an integrated GPU's long
    /// convolutions trip the operating system's GPU watchdog); `gpu` or `cpu` to choose.
    #[arg(long, global = true, env = "TONALITY_ML_DEVICE", value_enum, default_value_t = Device::Auto)]
    device: Device,
    /// The most GPU memory the models may take, in GB. Without it: what the GPU has free, asked before each
    /// task. Whichever is less applies. With less than a task's best model needs, a smaller one answers.
    #[arg(long, global = true)]
    gpu_memory: Option<f64>,
    /// The share of what the driver reports free that the models may take, from 0.05 to 1: the rest is left to
    /// the renderer and anything else on the GPU. The worker passes 0.8 (the owner, 2026-12-04).
    #[arg(long, global = true, default_value_t = 1.0)]
    gpu_share: f64,
    /// Compile every kernel in this process and keep none: the second half of `check`.
    #[arg(long, global = true, hide = true)]
    kernels_anew: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Serve {
        /// Seconds without a request before exiting. 120 since a cold mask set costs 3.5 s more than a warm one
        /// (RTX A4000, 2026-12-03; the owner, 2026-12-04).
        #[arg(long, default_value_t = 120)]
        idle: u64,
        /// Seconds without a request before giving back the GPU memory kept from the tasks run, the models' weights
        /// apart. Not given back when absent.
        #[arg(long)]
        rest_after: Option<u64>,
    },
    Run {
        task: Task,
        picture: PathBuf,
        /// Where to write a mask (PNG); faces go to stdout as JSON.
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 1024)]
        long_edge: u32,
        /// For `segment`: a JSON list of prompts, as a request's `prompts`.
        #[arg(long)]
        prompts: Option<PathBuf>,
    },
    /// Whether the kernels kept in the cache are what compiling them now gives: each model run both ways on one
    /// input, and the two outputs compared.
    Check {
        /// A folder of `<name>.parity.json` (addons/reference.py): the recorded inputs are used, and the outputs
        /// are held to ONNX Runtime's too. Without it: a fixed input a model.
        references: Option<PathBuf>,
        /// Only these models, by id.
        #[arg(long)]
        model: Vec<String>,
        /// One half: run the models and write their outputs there.
        #[arg(long, hide = true)]
        write: Option<PathBuf>,
    },
    /// The graphs built in from TONALITY_PROBE_ONNX, each on the inputs recorded for it, against ONNX Runtime's
    /// recorded answers: in f16 as models run here, and in f32 as one kept in full precision does.
    #[cfg(feature = "probe")]
    Probe {
        /// Where the `<name>.parity.json` files are (addons/reference.py writes them).
        references: PathBuf,
        /// Only these, by name.
        names: Vec<String>,
        /// Write burn's outputs there too, as `<name>.<f16|f32>.out<n>.f32`.
        #[arg(long)]
        save: Option<PathBuf>,
        /// Only this precision, `f16` or `f32`: for a graph too large for the GPU in one of them, since burn
        /// doesn't recover from running out of memory and the runs after it would fail too.
        #[arg(long)]
        only: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Device {
    Auto,
    Gpu,
    Cpu,
}

#[derive(Clone, Copy, Debug, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
enum Task {
    Faces,
    Subject,
    /// The subject's edge refined by ViTMatte (the add-on `matte-vitmatte`).
    Refine,
    Parts,
    Depth,
    /// A mask for each prompt (the add-on `segment-sam21`).
    Segment,
    Warm,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    task: Task,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default = "default_long_edge")]
    long_edge: u32,
    #[serde(default)]
    prompts: Vec<tonality_ml::Prompt>,
}

fn default_long_edge() -> u32 {
    1024
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Reply {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces: Option<Vec<Face>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channels: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    made_by: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scores: Option<Vec<f32>>,
}

enum Answer {
    Faces(Vec<Face>),
    Planes(Planes),
    Segments(tonality_ml::Segments),
    Done,
}

fn main() -> Result<()> {
    let started = std::time::Instant::now();
    let cli = Cli::parse();
    // The half that compares starts the two that compute, and opens no GPU itself.
    if let Command::Check {
        references,
        model,
        write: None,
    } = &cli.command
    {
        return check(&cli, references.as_deref(), model);
    }
    if cli.kernels_anew {
        tonality_ml::compile_kernels_anew();
    }
    if let Some(cache) = &cli.cache {
        keep_caches_in(cache)?;
    }
    // BiRefNet's forward pass is one very long generated function; the main thread's stack isn't enough.
    std::thread::Builder::new()
        .stack_size(tonality_ml::STACK)
        .spawn(move || {
            let result = (|| {
                let precision = if cli.f32 {
                    Precision::F32
                } else {
                    Precision::Auto
                };
                let (compute, why) = match cli.device {
                    Device::Auto => Compute::Auto,
                    Device::Gpu => Compute::Gpu,
                    Device::Cpu => Compute::Cpu,
                }
                .resolve();
                let mut ml = Ml::new(&cli.models, precision, compute)?;
                ml.set_gpu_memory(cli.gpu_memory.map(|gb| (gb * (1u64 << 30) as f64) as u64));
                ml.set_gpu_share(cli.gpu_share);
                tonality_ml::profile::report("start: main to device ready", started.elapsed());
                eprintln!(
                    "tonality-ml: {} ready ({why}), {}; GPU memory: {}",
                    if ml.on_cpu() { "CPU" } else { "GPU" },
                    if ml.half() { "f16" } else { "f32" },
                    ml.gpu_memory()
                );
                match cli.command {
                    Command::Serve { idle, rest_after } => serve(
                        &mut ml,
                        Duration::from_secs(idle),
                        rest_after.map(Duration::from_secs),
                    ),
                    Command::Run {
                        task,
                        picture,
                        out,
                        long_edge,
                        prompts,
                    } => run(
                        &mut ml,
                        task,
                        &picture,
                        out.as_deref(),
                        long_edge,
                        prompts.as_deref(),
                    ),
                    Command::Check {
                        references,
                        model,
                        write,
                    } => write_outputs(
                        &mut ml,
                        references.as_deref(),
                        &model,
                        &write.expect("the half that compares returned before the GPU was opened"),
                    ),
                    #[cfg(feature = "probe")]
                    Command::Probe {
                        references,
                        names,
                        save,
                        only,
                    } => probe(&ml, &references, &names, save.as_deref(), only.as_deref()),
                }
            })();
            leave(result)
        })?
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
    unreachable!("the model thread ends the process")
}

/// One input of `check` and what a half made of it: the model's outputs in files beside this list, or why not.
#[derive(Serialize, Deserialize)]
struct Checked {
    /// The model's id, or the reference's name.
    name: String,
    model: String,
    outputs: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    skipped: Option<String>,
}

fn output_file(dir: &Path, name: &str, n: usize) -> PathBuf {
    dir.join(format!("{name}.out{n}.f32"))
}

/// One half of `check`: each model of this build (or of `only`) on its fixed input, or on every input recorded
/// for it in `references`, its outputs written to `dir` as little-endian f32 with the list of what was run.
fn write_outputs(
    ml: &mut Ml,
    references: Option<&Path>,
    only: &[String],
    dir: &Path,
) -> Result<()> {
    use tonality_ml::parity::Reference;
    std::fs::create_dir_all(dir)?;
    let wanted = |model: &str| only.is_empty() || only.iter().any(|o| o == model);
    let mut inputs = Vec::new();
    match references {
        Some(folder) => {
            for json in Reference::all(folder)? {
                let reference = Reference::read(&json)?;
                let model = Ml::models().into_iter().find(|m| *m == reference.graph);
                if let Some(model) = model.filter(|m| wanted(m)) {
                    inputs.push((reference.name, model, reference.inputs));
                }
            }
        }
        None => {
            for model in Ml::models().into_iter().filter(|m| wanted(m)) {
                inputs.push((model.to_string(), model, Ml::fixed_inputs(model)));
            }
        }
    }
    let mut list = Vec::new();
    for (name, model, input) in inputs {
        // A model that doesn't fit, or whose weights are missing, is said and left out: the others are checked.
        let (outputs, skipped) = match ml.graph(model, &input) {
            Ok(outputs) => (outputs, None),
            Err(e) => (Vec::new(), Some(format!("{e:#}"))),
        };
        for (n, output) in outputs.iter().enumerate() {
            let bytes: Vec<u8> = output.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(output_file(dir, &name, n), bytes)?;
        }
        list.push(Checked {
            name,
            model: model.to_string(),
            outputs: outputs.len(),
            skipped,
        });
    }
    std::fs::write(dir.join("checked.json"), serde_json::to_vec(&list)?)?;
    Ok(())
}

/// `check`: the two halves run, a process each (a process has one way of getting its kernels), and their outputs
/// compared. See the top of this file.
fn check(cli: &Cli, references: Option<&Path>, only: &[String]) -> Result<()> {
    use tonality_ml::parity::{Agreement, Difference, Reference};
    let cache = cli
        .cache
        .as_ref()
        .context("check compares the kernels kept in a cache: say which with --cache")?;
    if !tonality_ml::kept_kernels_are_this_programs(&cache.join("tuning")) {
        eprintln!(
            "tonality-ml: check: the kernels kept in {} aren't this program's, which compiles its own at its \
             first start: both halves then run on kernels compiled now, and only a second check says more",
            cache.display()
        );
    }
    let dir = std::env::temp_dir().join(format!("tonality-ml-check-{}", std::process::id()));
    let half = |name: &str, anew: bool| -> Result<(PathBuf, Vec<Checked>)> {
        let out = dir.join(name);
        let mut command = std::process::Command::new(std::env::current_exe()?);
        command.arg("--models").arg(&cli.models);
        command.arg("--cache").arg(cache);
        if cli.f32 {
            command.arg("--f32");
        }
        // Both halves where this check runs: `auto` would otherwise be decided again in each, and `cpu` lost.
        command.arg("--device").arg(match cli.device {
            Device::Auto => "auto",
            Device::Gpu => "gpu",
            Device::Cpu => "cpu",
        });
        if let Some(gb) = cli.gpu_memory {
            command.arg("--gpu-memory").arg(gb.to_string());
        }
        command.arg("--gpu-share").arg(cli.gpu_share.to_string());
        if anew {
            command.arg("--kernels-anew");
        }
        command.arg("check").arg("--write").arg(&out);
        for model in only {
            command.arg("--model").arg(model);
        }
        if let Some(folder) = references {
            command.arg(folder);
        }
        let status = command.status().context("starting a half of the check")?;
        ensure!(
            status.success(),
            "the half of the check with {name} kernels failed"
        );
        let list = serde_json::from_slice(&std::fs::read(out.join("checked.json"))?)?;
        Ok((out, list))
    };
    let (kept_dir, kept) = half("kept", false)?;
    let (anew_dir, anew) = half("anew", true)?;
    let values = |path: PathBuf| -> Result<Vec<f32>> {
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect())
    };
    let (mut right, mut wrong, mut imprecise) = (0, Vec::new(), Vec::new());
    for case in &kept {
        let other = anew.iter().find(|c| c.name == case.name);
        let skipped = case
            .skipped
            .as_ref()
            .or(other.and_then(|o| o.skipped.as_ref()));
        if let Some(why) = skipped {
            println!("{}: not checked: {why}", case.name);
            continue;
        }
        let limits = tonality_ml::policy(&case.model).limits;
        let recorded = match references {
            Some(folder) => Some(Reference::read(
                &folder.join(format!("{}.parity.json", case.name)),
            )?),
            None => None,
        };
        // Two different findings: a kept kernel that isn't what compiling it now gives (the cache is at fault), and
        // an output past its limits of ONNX Runtime's with kernels that agree (the model's precision on this GPU).
        let (mut said, mut kept_differs, mut past_reference) = (Vec::new(), false, false);
        for n in 0..case.outputs {
            let here = values(output_file(&kept_dir, &case.name, n))?;
            let limit = limits.get(n).context("an output without limits")?;
            // How alike two outputs are in shape says nothing of one that is nearly flat, as a fixed input's
            // can be: the two runs are held to the distances alone, and to being the same.
            let distances = tonality_ml::parity::Limits::new(limit.mean, limit.p99, 0.0);
            let there = values(output_file(&anew_dir, &case.name, n))?;
            match Agreement::of(&here, &there, &distances)? {
                Agreement::ToTheBit => {}
                Agreement::Within(d) => {
                    kept_differs = true;
                    said.push(format!(
                        "output {n} is NOT what kernels compiled now give, though within its limits: {d}"
                    ));
                }
                Agreement::Past(d, what) => {
                    kept_differs = true;
                    said.push(format!(
                        "output {n} is NOT what kernels compiled now give, past its limits: {d} ({what})"
                    ));
                }
            }
            if let Some(reference) = &recorded {
                let theirs = &reference
                    .outputs
                    .get(n)
                    .context("an output not recorded")?
                    .values;
                let d = Difference::between(&here, theirs)?;
                if let Some(what) = d.past(limit) {
                    past_reference = true;
                    said.push(format!(
                        "output {n} is past its limits of ONNX Runtime's: {what}"
                    ));
                }
            }
        }
        if said.is_empty() {
            let also = if recorded.is_some() {
                ", and within its limits of ONNX Runtime's"
            } else {
                ""
            };
            println!(
                "{}: what kernels compiled now give, to the bit{also}",
                case.name
            );
        } else {
            println!("{}: {}", case.name, said.join("; "));
        }
        if kept_differs {
            wrong.push(case.name.clone());
        } else if past_reference {
            imprecise.push(case.name.clone());
        } else {
            right += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let checked = wrong.len() + imprecise.len() + right;
    ensure!(
        wrong.is_empty(),
        "{} of {checked} wrong: {}. The kernels kept in {} aren't to be trusted: remove {} and the next start compiles \
         them again; the tuning stays",
        wrong.len(),
        wrong.join(", "),
        cache.display(),
        cache.join("tuning/compiled-by.txt").display()
    );
    ensure!(
        imprecise.is_empty(),
        "{} of {checked} past their limits of ONNX Runtime's: {}. The kernels kept in {} are sound (the same to the \
         bit as compiled now): this is the model's precision on this GPU, not the cache",
        imprecise.len(),
        imprecise.join(", "),
        cache.display()
    );
    ensure!(right > 0, "nothing was checked");
    println!("tonality-ml: check: {right} right, none wrong");
    Ok(())
}

/// Ends the process without dropping the models or running exit handlers. At exit, the GPU driver's
/// handlers ran while burn's device threads were still alive, and about every other process then died with
/// glibc's "corrupted double-linked list" after its last reply had already gone out. Nothing is left that
/// the kernel doesn't reclaim.
fn leave(result: Result<()>) -> ! {
    let code = match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e:?}");
            1
        }
    };
    let _ = std::io::stdout().flush();
    // SAFETY: `_exit` only ends the process; stdout is flushed above and replies are written unbuffered.
    unsafe { libc::_exit(code) }
}

/// What burn learnt about this GPU (its tuning and the kernels it compiled) and the GPU driver's compiled shaders
/// both live under `dir`. Without the driver's, every start recompiles every kernel: 30–90 s before the first mask
/// instead of 1–6 s.
fn keep_caches_in(dir: &Path) -> Result<()> {
    let shaders = dir.join("shaders");
    std::fs::create_dir_all(&shaders).with_context(|| format!("creating {}", shaders.display()))?;
    tonality_ml::keep_tuning_in(&dir.join("tuning"));
    // SAFETY: single-threaded here, before the GPU driver is loaded and reads them.
    unsafe {
        std::env::set_var("__GL_SHADER_DISK_CACHE_PATH", &shaders); // NVIDIA
        std::env::set_var("__GL_SHADER_DISK_CACHE_SIZE", "1073741824");
        std::env::set_var("MESA_SHADER_CACHE_DIR", &shaders); // AMD, Intel
    }
    Ok(())
}

/// Each reference in `references` (all, or those in `names`) through the graph it names, and how far burn's outputs
/// are from the recorded ones. A line an output and a precision; fails when a graph couldn't be run at all, since
/// what distance is acceptable is the model's own limit, not known here.
#[cfg(feature = "probe")]
fn probe(
    ml: &Ml,
    references: &Path,
    names: &[String],
    save: Option<&Path>,
    only: Option<&str>,
) -> Result<()> {
    use tonality_ml::parity::{Difference, Reference};
    // As models run here, then as one kept in full precision does; without f16 on the GPU they are the same.
    let precisions: &[(&str, bool)] = if ml.half() {
        &[("f16", false), ("f32", true)]
    } else {
        &[("f32", false)]
    };
    let precisions: Vec<(&str, bool)> = precisions
        .iter()
        .copied()
        .filter(|(precision, _)| only.is_none_or(|o| o == *precision))
        .collect();
    ensure!(
        !precisions.is_empty(),
        "--only {}: this GPU runs {}",
        only.unwrap_or_default(),
        if ml.half() { "f16 and f32" } else { "f32" }
    );
    let (mut ran, mut failed) = (0, 0);
    for json in Reference::all(references)? {
        let reference = Reference::read(&json)?;
        let name = &reference.name;
        if !names.is_empty() && !names.contains(name) {
            continue;
        }
        if !Ml::probed().contains(&reference.graph.as_str()) {
            println!("{name}: its graph, {}, isn't built in", reference.graph);
            continue;
        }
        for (precision, full) in &precisions {
            ran += 1;
            let timed = || {
                let started = std::time::Instant::now();
                // A panic inside burn is the answer for this graph, not the end of the others'.
                let outputs = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ml.probe(&reference.graph, *full, &reference.inputs)
                }));
                (outputs, started.elapsed().as_secs_f64() * 1e3)
            };
            let (outputs, first) = timed();
            let outputs = match outputs {
                Ok(Ok(outputs)) => outputs,
                Ok(Err(e)) => {
                    failed += 1;
                    println!("{name} {precision}: failed: {e:#}");
                    continue;
                }
                Err(_) => {
                    failed += 1;
                    println!("{name} {precision}: burn panicked (its message is above)");
                    continue;
                }
            };
            let (_, again) = timed();
            if outputs.len() != reference.outputs.len() {
                failed += 1;
                println!(
                    "{name} {precision}: {} outputs here, {} recorded",
                    outputs.len(),
                    reference.outputs.len()
                );
                continue;
            }
            for (n, (ours, theirs)) in outputs.iter().zip(&reference.outputs).enumerate() {
                match Difference::between(ours, &theirs.values) {
                    Ok(d) => println!(
                        "{name} {precision} output {n}: {d} ({first:.0} ms, then {again:.0} ms)"
                    ),
                    Err(e) => {
                        failed += 1;
                        println!("{name} {precision} output {n}: {e:#}");
                    }
                }
                if let Some(dir) = save {
                    let bytes: Vec<u8> = ours.iter().flat_map(|v| v.to_le_bytes()).collect();
                    std::fs::write(dir.join(format!("{name}.{precision}.out{n}.f32")), bytes)?;
                }
            }
        }
    }
    ensure!(ran > 0, "no reference in {} to run", references.display());
    ensure!(failed == 0, "{failed} of {ran} couldn't be run or compared");
    Ok(())
}

fn answer(ml: &mut Ml, request: &Request, pixels: &[u8]) -> Result<Answer> {
    let picture = Picture {
        width: request.width,
        height: request.height,
        rgb: pixels,
    };
    Ok(match request.task {
        Task::Faces => Answer::Faces(ml.faces(picture)?),
        Task::Subject => Answer::Planes(ml.subject(picture, request.long_edge)?),
        Task::Refine => Answer::Planes(ml.refine(picture, request.long_edge)?),
        Task::Parts => Answer::Planes(ml.parts(picture, request.long_edge)?),
        Task::Depth => Answer::Planes(ml.depth(picture, request.long_edge)?),
        Task::Segment => {
            Answer::Segments(ml.segment(picture, &request.prompts, request.long_edge)?)
        }
        Task::Warm => {
            ml.warm()?;
            Answer::Done
        }
    })
}

fn serve(ml: &mut Ml, idle: Duration, rest_after: Option<Duration>) -> Result<()> {
    let socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let mut replies = socket.try_clone()?;
    // Requests are read on their own thread so waiting for one can time out.
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut socket = socket;
        while let Ok(frame) = read_request(&mut socket) {
            if tx.send(frame).is_err() {
                break;
            }
        }
    });
    // Whether the memory kept from the tasks run was given back since the last request.
    let mut rested = false;
    loop {
        // Waits in two parts when there is memory to give back in between: until then, and from then to the exit.
        let rest = rest_after.filter(|after| !rested && *after < idle);
        let wait = match (rest, rested) {
            (Some(after), _) => after,
            (None, true) => idle.saturating_sub(rest_after.unwrap_or_default()),
            (None, false) => idle,
        };
        let (request, pixels) = match rx.recv_timeout(wait) {
            Ok(Ok(frame)) => {
                rested = false;
                frame
            }
            Ok(Err(e)) => {
                write_frame(
                    &mut replies,
                    &Reply {
                        error: Some(format!("{e:#}")),
                        ..Reply::default()
                    },
                    &[],
                )?;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) if rest.is_some() => {
                ml.rest();
                rested = true;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                eprintln!("tonality-ml: idle for {} s, exiting", idle.as_secs());
                return Ok(());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // A panic inside burn leaves the GPU in an unknown state: report it, then exit and let the worker
        // start a fresh process for the next request.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            answer(ml, &request, &pixels)
        }));
        let (reply, payload) = match result {
            Ok(Ok(Answer::Faces(faces))) => (
                Reply {
                    ok: true,
                    faces: Some(faces),
                    ..Reply::default()
                },
                Vec::new(),
            ),
            Ok(Ok(Answer::Planes(p))) => (
                Reply {
                    ok: true,
                    width: Some(p.width),
                    height: Some(p.height),
                    channels: Some(p.channels),
                    made_by: Some(p.made_by),
                    ..Reply::default()
                },
                p.data,
            ),
            Ok(Ok(Answer::Segments(s))) => (
                Reply {
                    ok: true,
                    width: Some(s.planes.width),
                    height: Some(s.planes.height),
                    channels: Some(s.planes.channels),
                    made_by: Some(s.planes.made_by),
                    scores: Some(s.scores),
                    ..Reply::default()
                },
                s.planes.data,
            ),
            Ok(Ok(Answer::Done)) => (
                Reply {
                    ok: true,
                    ..Reply::default()
                },
                Vec::new(),
            ),
            Ok(Err(e)) => (
                Reply {
                    error: Some(format!("{e:#}")),
                    ..Reply::default()
                },
                Vec::new(),
            ),
            Err(_) => {
                write_frame(
                    &mut replies,
                    &Reply {
                        error: Some("the model crashed".into()),
                        ..Reply::default()
                    },
                    &[],
                )?;
                bail!("a model panicked");
            }
        };
        write_frame(&mut replies, &reply, &payload)?;
    }
}

/// Largest picture accepted: a 64 MP photo. Requests are expected at proxy size, far below it.
const MAX_PIXELS: u64 = 64 << 20;

/// One request, or an error naming what was wrong with it. An `Err` from reading the stream itself ends the loop.
fn read_request(socket: &mut UnixStream) -> std::io::Result<Result<(Request, Vec<u8>)>> {
    let mut len = [0u8; 4];
    socket.read_exact(&mut len)?;
    let mut header = vec![0u8; u32::from_le_bytes(len) as usize];
    socket.read_exact(&mut header)?;
    let request: Request = match serde_json::from_slice(&header) {
        Ok(r) => r,
        Err(e) => return Ok(Err(e).context("reading a request")),
    };
    let size = request.width as u64 * request.height as u64;
    if !matches!(request.task, Task::Warm) && (size == 0 || size > MAX_PIXELS) {
        // The pixels can't be skipped without trusting the size, so the stream is out of step: end it.
        return Err(std::io::Error::other(format!(
            "a {} × {} picture",
            request.width, request.height
        )));
    }
    let mut pixels = vec![
        0u8;
        if matches!(request.task, Task::Warm) {
            0
        } else {
            size as usize * 3
        }
    ];
    socket.read_exact(&mut pixels)?;
    Ok(Ok((request, pixels)))
}

fn write_frame(socket: &mut UnixStream, reply: &Reply, payload: &[u8]) -> Result<()> {
    let header = serde_json::to_vec(reply)?;
    socket.write_all(&(header.len() as u32).to_le_bytes())?;
    socket.write_all(&header)?;
    socket.write_all(payload)?;
    Ok(())
}

fn run(
    ml: &mut Ml,
    task: Task,
    path: &Path,
    out: Option<&Path>,
    long_edge: u32,
    prompts: Option<&Path>,
) -> Result<()> {
    let (width, height, rgb) = decode(path)?;
    let prompts = match prompts {
        Some(p) => serde_json::from_slice(&std::fs::read(p)?).context("reading the prompts")?,
        None => Vec::new(),
    };
    let request = Request {
        task,
        width,
        height,
        long_edge,
        prompts,
    };
    let started = std::time::Instant::now();
    let answer = answer(ml, &request, &rgb)?;
    eprintln!(
        "tonality-ml: {task:?} in {:.0} ms",
        started.elapsed().as_secs_f64() * 1e3
    );
    // The same task once more in this process: what it costs with nothing left to load or compile.
    if tonality_ml::profile::on() {
        let again = std::time::Instant::now();
        self::answer(ml, &request, &rgb)?;
        tonality_ml::profile::report(&format!("{task:?}: again"), again.elapsed());
    }
    match answer {
        Answer::Faces(faces) => println!("{}", serde_json::to_string_pretty(&faces)?),
        Answer::Planes(planes) => {
            let out = out.context("give a path for the mask")?;
            write_png(out, &planes)?;
            eprintln!("tonality-ml: made by {}", planes.made_by);
        }
        Answer::Segments(segments) => {
            let out = out.context("give a path for the masks")?;
            let planes = &segments.planes;
            let n = planes.channels as usize;
            for c in 0..n {
                let one = Planes {
                    channels: 1,
                    data: planes.data.iter().skip(c).step_by(n).copied().collect(),
                    ..planes.clone()
                };
                let stem = out.with_extension("");
                write_png(
                    &stem.with_file_name(format!(
                        "{}-{}.png",
                        stem.file_name().and_then(|f| f.to_str()).unwrap_or("mask"),
                        c + 1
                    )),
                    &one,
                )?;
            }
            println!("{}", serde_json::to_string(&segments.scores)?);
        }
        Answer::Done => {}
    }
    Ok(())
}

/// Parts as colours (background black, hair brown, body skin tan, face skin pink, clothes blue, other green);
/// a subject or depth mask as grey.
fn write_png(path: &Path, planes: &Planes) -> Result<()> {
    const COLOURS: [[f32; 3]; 6] = [
        [0.0, 0.0, 0.0],
        [200.0, 120.0, 40.0],
        [240.0, 200.0, 170.0],
        [255.0, 150.0, 150.0],
        [60.0, 90.0, 220.0],
        [120.0, 220.0, 120.0],
    ];
    let (colour, data) = if planes.channels as usize == PARTS.len() {
        let rgb = planes
            .data
            .as_chunks::<{ PARTS.len() }>()
            .0
            .iter()
            .flat_map(|p| {
                let mix = |c: usize| {
                    p.iter()
                        .zip(&COLOURS)
                        .map(|(w, col)| *w as f32 / 255.0 * col[c])
                        .sum::<f32>()
                        .round() as u8
                };
                [mix(0), mix(1), mix(2)]
            })
            .collect();
        (png::ColorType::Rgb, rgb)
    } else {
        (png::ColorType::Grayscale, planes.data.clone())
    };
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(path)?),
        planes.width,
        planes.height,
    );
    encoder.set_color(colour);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&data)?;
    Ok(())
}

/// A PNG or JPEG as 8-bit RGB.
fn decode(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    if bytes.starts_with(b"\x89PNG") {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0; reader.output_buffer_size().context("PNG too large")?];
        let info = reader.next_frame(&mut buf)?;
        let channels = info.color_type.samples();
        let rgb = buf[..info.buffer_size()]
            .chunks_exact(channels)
            .flat_map(|p| {
                if channels < 3 {
                    [p[0]; 3]
                } else {
                    [p[0], p[1], p[2]]
                }
            })
            .collect();
        return Ok((info.width, info.height, rgb));
    }
    let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
    let pixels = decoder.decode().context("decoding the JPEG")?;
    let info = decoder.info().context("JPEG has no frame header")?;
    let channels = decoder
        .output_colorspace()
        .map(|c| c.num_components())
        .unwrap_or(3);
    let (w, h) = (info.width as usize, info.height as usize);
    ensure!(pixels.len() == w * h * channels, "unexpected JPEG layout");
    let rgb = pixels
        .chunks_exact(channels)
        .flat_map(|p| {
            if channels < 3 {
                [p[0]; 3]
            } else {
                [p[0], p[1], p[2]]
            }
        })
        .collect();
    Ok((w as u32, h as u32, rgb))
}
