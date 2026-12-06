# Prompt: the models' cold start, their caches, and the ONNX → burn integration

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Written 2026-12-02 for a fresh session in this repository. Hand it over whole; it assumes nothing else from the
conversation that produced it.*

---

You are working on **Tonalité**, a RAW photo editor (Rust workspace + SvelteKit). Its machine-learning masks run in
`tonality-ml`, a separate program the server starts on demand. Your job has two halves:

1. **Find out where a cold start of the models spends its time, and make it cheaper** — through the caches burn,
   CubeCL, wgpu and the GPU driver offer, and through how the models are built and loaded.
2. **Turn the ONNX → burn conversion into a dependable pipeline**, so that a new model (an add-on) goes from the
   publisher's weights to a checked, correctly-precise `tonality-ml` without the hand fixes it takes today.

Work like a researcher first and an engineer second: measure, read the source of the exact crate versions in use,
form a hypothesis, test one change at a time, and write down what you found — including what didn't work.

## Read first

- `CLAUDE.md` (working rules, licensing, safety), then `docs/HANDOFF.md` (the section "Add-ons: one program, DA3 and
  ViTMatte" and the note after it), `docs/ARCHITECTURE.md` ("Machine learning"), `addons/README.md`,
  `docs/MODULES.md` ("Add-ons"), `docs/research/matting.md`, `docs/research/depth-anything-3.md`.
- Build and run **only** in the dev container: `./dev/run <command>`. Run `./dev/bootstrap` first in a fresh worktree.
- The code you will touch:
  - `crates/ml/src/lib.rs` — `Ml` (the device, `load_file` / `load_file_as`, the `HalfExceptLayerNorm` adapter,
    `keep_tuning_in`, `warm`, `subject` and `matte_vitmatte`, `depth`, `parts`, `faces`).
  - `crates/ml/src/main.rs` — `serve` / `run`, `keep_caches_in` (the tuning cache and the driver's shader cache
    under `--cache`), the idle exit (`--idle 300`).
  - `crates/ml-models/<model>/` — one crate per model graph. Shipped models have their generated `src/model.rs`
    committed (`dev/ml-models` regenerates it); add-ons (`da3`, `vitmatte`) generate theirs in `build.rs` from
    `$TONALITY_ADD_ON_ONNX/<id>.onnx`, a stub otherwise.
  - `addons/<id>/Dockerfile` + `export.py` (export to ONNX), `addons/simplify.py` (onnxsim through its Python API),
    `addons/Dockerfile` (one `tonality-ml` with every chosen add-on), `install --add-on`, `dev/release-check`
    (stage `addons`).
  - `crates/worker/src/ml.rs` — the server's client: starts `tonality-ml`, `call`, `Stage` (what `/api/activity`
    reports), `warm_in_background`, `made_by`. `crates/worker/src/model_masks.rs` — the mask set.

## What is already known (measured 2026-12-01/02 on the server: RTX A4000 16 GB, Vulkan, 62 GB RAM)

Stack: burn **0.22.0-pre.4** (features `std`, `vulkan`, `store`, `autotune`; **no `fusion`**), burn-onnx
0.22.0-pre.4 (code generation at build time), CubeCL **0.11.0-pre.4**, wgpu **30.0.1**. The device runs f16 where
the GPU has it (`device.configure(FloatDType::F16)`); weights are cast to f16 on load except LayerNorm's.

Cold start, one fresh `tonality-ml` process per task, live's add-ons program, live's cache (a copy):

| Task | Models | Cold (process start → answer) |
|---|---|---|
| faces | YuNet | 1.5 s |
| parts | MediaPipe multi-class | 2.4 s |
| depth | Depth Anything 3 Metric-Large (add-on) | 4.9 s |
| subject | BiRefNet (stock program) | 8 s |
| subject | BiRefNet + ViTMatte (add-on, ViTMatte in **f32**) | **21 s** — the same on every cold start |

- A full mask set cold ≈ 30 s; warm (same process) 3.6–4.6 s. The warm-up of every model takes 24–27 s.
- `tonality-ml` exits after 300 s idle (the owner wants models **not** kept in memory all the time); every new
  process pays the cold cost again. The persistent caches exist and are written: `--cache` holds `tuning/` (CubeCL
  autotune, ~4 MB) and `shaders/` (NVIDIA's driver cache via `__GL_SHADER_DISK_CACHE_PATH`, ~57 MB). So **what is
  re-paid each start is not covered by them** — most likely kernel compilation inside CubeCL (WGSL/SPIR-V
  generation, naga, pipeline creation) and weight loading/casting, but this is unproven: prove it.
- ViTMatte runs in f32 on the f16 device (weights loaded with `load_file_as(.., half = false)`, input cast to F32)
  because in f16 its soft edges drifted (p99 0.07 vs ONNX Runtime; f32 p99 0.0004). Its f32 kernels add ~13 s to
  every cold start.
- **BiRefNet HR-matting (2048²)**, an add-on candidate, converts and runs: 43 s first run, 2.2 s after; but in f16
  its alpha is off (mean |Δ| 0.067, p99 0.92, correlation 0.92) and f32 did not fit in 16 GB with an earlier export.
  Parked. Scratch work (throwaway, not in the repo) is on the scratch drive, in `matte/`: `export_hr_lowmem.py`,
  `clipfix.py`, `probe-hr/` (+ `probe-hr.sh`), `realinput.py`, `compare.py`, `coldstart.sh`, `hr2/`, `out/`.

What the conversion needed by hand so far (each is a candidate for the pipeline):

- `torch.onnx.export(dynamo=False)` (TorchScript) runs the network for real while tracing: ~60 GB of RAM at 2048².
  `dynamo=True` traces with fake tensors (fits), but its optimiser dropped a constant (`floor_min_1`), so
  `optimize=False` was needed.
- onnxsim's **command** crashes in its summary table with the newest sympy; its Python function works
  (`addons/simplify.py`).
- burn-onnx's `Min`/`Max` accept only two on-device tensors: 160 `Min/Max(x, scalar const)` were rewritten as `Clip`.
- A `Conv` whose bias comes from a node (`Expand(CastLike(0, x), shape)`) is declared as a weight but never written
  to the `.bpk`: "Missing tensors". Folding those constants to initializers fixed it.
- ViTMatte's `get_rel_pos` had to be re-implemented as plain Python (the library's `script_if_tracing` left an `If`
  onnxsim couldn't resolve). torchvision's `deform_conv2d` (BiRefNet) has no ONNX op: replaced by bilinear gathers +
  one matmul, with **integer** indices (in f16, a float index past 2048 loses precision).
- Cargo's build output layout changed (`build/<crate>/<hash>/out`): find weights by a pattern matching both.

## Part 1 — the search: where does a cold start go, and what can be kept

Follow this order. Do not skip to fixes before step 2 is done.

1. **Reproduce the numbers.** Build `tonality-ml` with the add-ons (`addons/Dockerfile`, or `./install --add-on
   depth-da3,matte-vitmatte` into a scratch `--dir`), copy a warm cache, and time cold starts per task with a script
   like `matte/coldstart.sh` on the scratch drive (one process per task, `run --cache`). Use test photos only
   (`testdata/cache/`), never the owner's libraries.
2. **Profile one cold start by phase.** Add timing (behind an env var or `--verbose`) to `tonality-ml` around:
   process start → GPU device ready; reading each `.bpk`; the dtype adapter; building the model struct; the first
   forward (split: until the first kernel launches, kernel compilation, autotune, execution); the second forward.
   Then find out what CubeCL itself can report: read `cubecl-runtime`'s config (`CubeClRuntimeConfig`: its
   `profiling`, `compilation`, `autotune` sections and their log levels) in the **pinned** source
   (`/cache/cargo/registry/src/index.crates.io-*/cubecl-*-0.11.0-pre.4/` inside the dev container). Count kernels
   compiled per model and the time spent compiling them.
3. **Inventory every cache in the stack, from the source of the versions in use, not from memory or docs of other
   versions.** For each, answer: does it exist in this version, is it on, where does it live, is it hit on the
   second start, and what does a miss cost.
   - CubeCL autotune cache (on: `keep_tuning_in`). Are its keys stable across processes, devices and dtypes? Is the
     f32 path (ViTMatte) tuned and cached like the f16 one?
   - CubeCL **compilation** cache: is there a persistent cache of compiled kernels for the wgpu/SPIR-V backend
     (a feature flag, a config `compilation.cache` setting, or only for CUDA/HIP)? If only in a newer release,
     what would upgrading cost (burn and burn-onnx move with it)?
   - wgpu's **`PipelineCache`** (Vulkan `VkPipelineCache`, `Features::PIPELINE_CACHE`): does `cubecl-wgpu` create
     one, and can its data be saved and restored across processes? If not, how big a patch would it be?
   - The NVIDIA driver's own shader cache: verify it is hit (file mtimes, `__GL_SHADER_DISK_CACHE_SKIP_CLEANUP`,
     size limit) and what it saves; it caches the driver's compile of SPIR-V, not CubeCL's generation of it.
   - Weight loading: `BurnpackStore` read speed, the f16 cast on load, whether memory-mapping or pre-casting the
     `.bpk` to the device dtype at build time would help.
4. **Rank the options by measured gain, cost and risk**, for example:
   - persist compiled kernels / pipelines across processes (the real fix, if the stack allows it);
   - reduce the number of distinct kernels (fixed shapes already; check whether a model's graph generates many
     near-identical kernels — e.g. ViTMatte's windowed attention — and whether burn's `fusion` feature would cut or
     add work: it is off today);
   - run ViTMatte in f16 where it is safe and f32 only where it drifts (find the layers: attention softmax,
     LayerNorm, the matmul accumulation) — fewer f32 kernels to compile and faster runs;
   - how long `tonality-ml` stays alive: the owner's rule is "warm the models, don't keep them in memory all the
     time". A different idle time or a per-model unload is **the owner's decision**: measure the trade-off (GPU
     memory held, seconds saved) and propose it, don't change it.
5. **Implement the winners one at a time**, measuring before and after with the same script. Keep `warm` running
   every model (it now includes ViTMatte on a mask with an edge).

**Target:** a full mask set from a cold `tonality-ml` with all add-ons in **≤ 10 s** (today ~30 s), warm speed and
accuracy unchanged. If the stack can't get there, say why, with numbers, and what would.

## Part 2 — the ONNX → burn integration

Make adding a model a pipeline, not an investigation:

1. **One graph-fixing step** after export and simplification (grow `addons/simplify.py`, or an `addons/onnxfix.py`
   beside it), each fix general, idempotent, logged and unit-tested on a tiny synthetic graph:
   `Min`/`Max` with a constant scalar → `Clip`; constant subgraphs feeding parameters (`CastLike`/`Expand`/`Cast` of
   constants) folded to initializers; dangling inputs reported with the node that uses them; and a final
   **burn-onnx compatibility check** that lists ops/attribute combinations the pinned burn-onnx doesn't import,
   before a 10-minute Rust build discovers it. Get the list from burn-onnx's source (`src/import/burn/node/*.rs`,
   `onnx-ir`), not from guesses.
2. **The exporter recipe.** Document and template the export: `dynamo=True` with `optimize=False`, fixed input
   shape, onnxsim's Python API, a hard container memory cap (`--memory=45g`) — the machine must keep ≥ 10 GB free
   (stop the job otherwise). Patterns for unsupported PyTorch ops (deformable convolution as gathers + matmul with
   integer indices; tracing-unfriendly helpers re-implemented plainly), each checked against the original op on the
   model's own layers before export.
3. **A precision policy per model, in code.** Today ViTMatte is f32 by a special case in `crates/ml/src/lib.rs`.
   Make precision a property of each model (f16 / f32 / mixed with named f32 layers), decided by measurement, read
   by `load_file_as`, and reported by `made_by` if useful.
4. **Parity as a gate.** For every model (shipped and add-on): ONNX Runtime's output on fixed inputs (a synthetic one
   and a test photo from `testdata/cache/`) recorded at export time; burn's output at the model's precision compared
   in the release check (`dev/release-check`, stage `addons` and the ML tests), failing past thresholds — e.g.
   mean |Δ| ≤ 0.005, p99 ≤ 0.02, correlation ≥ 0.999 for masks; set them per model from what f32 achieves.
5. **Upstream.** For each burn-onnx gap you work around (scalar `Min`/`Max`, a bias produced by a node, anything new),
   write a minimal reproducing ONNX graph and a clear issue text in `docs/research/` so the owner can file it;
   prefer a fix-up on our side to a fork of burn.
6. **BiRefNet HR**, last: with the pipeline and the precision tools, find whether it can be accurate in 16 GB —
   mixed precision (which layers drift?), burn's memory-management settings, tiling the 2048² input, or giving the
   HR decoder f32 only. If it can, make it the add-on `subject-hr` (recipe, crate `crates/ml-models/birefnet-hr`,
   feature, worker registry, `made_by`, docs, NOTICE); if not, record why.

## Rules (from CLAUDE.md and the owner)

- **Licensing:** Tonalité is Apache-2.0. Read but never copy GPL/LGPL/AGPL code. New crates must pass `cargo deny check
  licenses`; new Python tools in recipes are fine if permissive; add every new third-party project to `NOTICE` and
  `THIRD_PARTY_NOTICES.md`. Add-on models stay add-ons: built per server, never published.
- **Safety:** the owner's photo libraries are read-only for you; tests use copies under `testdata/cache/`. Don't touch the Immich
  containers or `sidecar-*` dev servers. Big exports run with a memory cap and a watcher that stops them below 10 GB
  free. The owner's photos never go into a document, an issue or anything online.
- **Live** (the production install; where it is: `CLAUDE.local.md`) may be rebuilt after a change, always with every
  module and every add-on: `./install --yes --all --add-on depth-da3,matte-vitmatte` in its folder (plus any new
  add-on).
- **Mask quality is judged by the owner, by eye:** when a change alters a mask (precision, a model, ViTMatte's band),
  build a side-by-side on test photos, keep it local, and wait for the owner's choice.
- Commit as you go on the working branch and push; GitHub Actions only for major releases.

## What to hand back

1. `docs/research/ml-cold-start.md`: the phase profile (before/after), the cache inventory (each cache: exists? on?
   hit? cost of a miss?), the options considered with measurements, what was done and what was rejected, and the
   upstream issue drafts.
2. The code: the cold-start improvements, the graph-fixing step with its tests, the per-model precision policy, the
   parity gate in the release check — each in its own commit, with the release check's `addons` stage, the worker
   and ML tests, `cargo clippy` and `cargo deny` passing.
3. A short summary for the owner (who reads on a phone): the cold start before and after, what still costs time and
   why, and any decision that is theirs (idle time, a precision change that alters masks, BiRefNet HR).
