# Tonalité ML: where a cold start goes, what is kept now, and how a model is added

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

> Handed back from the ML lab with its patches on 2026-12-02, and kept as it was written. The lab was the ML core
> outside this repository (`crates/ml`, `crates/ml-models`, `addons/`), with the same paths. Paths under
> `exports/`, `/cache/`, `photos/`, `patches/` and `reference/` are the lab machine's and the hand-back's, not this
> repository's: `reference/worker` there is `crates/worker/src` here. The pictures it names were made from CC0
> photos, were given to the owner, and are not published. Nothing in it was measured on the owner's server.

Lab report, 2026-12-02. Both parts of the task (README §4) are done and measured on one machine. Nothing here
was measured on the owner's server. Part 1 is §1 to §9, Part 2 §10 to §20. Part 3 (§21 to §29) was asked for
after them: GPU memory that fits the GPU the program finds. §30 is two things asked for after that: a check for
a wrongly served kernel, and the worker crediting the models that answered.

## For the owner

**Part 3: memory that fits the GPU**

- **Every task now answers under a 1.5 GB ceiling, by the best model that fits.** With every add-on built in:
  BiRefNet HR with 7.1 GB free, BiRefNet lite and ViTMatte with 3.4 GB, BiRefNet lite at 768² below that (a
  new add-on, `subject-small`); depth goes from Depth Anything 3 to V2 under 1.5 GB free. Nothing to set. Each
  reply says which models made it. Measured with a ceiling on the lab's 20 GB GPU, not on a small GPU.
- **The same models hold about half the memory.** A mask set with BiRefNet HR took 11.9 GB of the GPU and now
  takes 7.2 GB. The stock program held about 6 GB and takes 3.3 GB. Same speed. On the same cache the masks are
  the same bytes: 27 of 27 compared, with no add-on, with two and with three.
- **A wrong mask, found on the way.** One arrangement gave a wrong parts mask with no error: a cache tuned at
  one of CubeCL's tuning levels, then used by a program tuning at another. The compiled kernels kept since
  Part 1 (patch 0002) are part of it: with them dropped, the mask is right. The cause wasn't found. No patch
  here puts a cache in that state, and an existing cache keeps its level, so your server's masks don't change
  (§25).
- **There is now a check for it.** `tonality-ml --models <weights> --cache <cache> check` runs every model with
  the kernels kept in the cache and with kernels compiled anew, and the two are to be the same to the bit. Half
  a minute on a cache in use. It passes on a sound cache and fails on the wrong one, where it shows more than
  the masks had: BiRefNet lite, YuNet and the parts model wrong, not the parts alone (§30). Worth running on your
  server once, and after an update of burn, of the driver or of a model.
- **Yours to decide**
  1. *`subject-small`: an add-on, or shipped?* It is the shipped model's own network at 768² (MIT), in 1.2 GB
     where the shipped graph needs 3.3 GB free. As an add-on it costs nothing until installed, and a GPU with
     less than 3.3 GB free gets no subject mask until someone installs it (the error names it). Shipping it
     means a PyTorch export in the image's build and 195 MB more weights.
  2. *How a new cache is tuned.* On a cache this build makes, burn times every candidate (CubeCL's level
     "full"). First runs then take what any run takes, where they took 2 GB more at moments nobody chooses.
     Here the first start takes no longer (138 s against 145 s with every add-on) and sets run at the same
     speed. Not measured on your server. A cache that exists keeps the level it has.
  3. *A ceiling for a shared GPU.* `--gpu-memory GB` is there and the worker doesn't pass it. Without it the
     program takes what the driver says is free, which already counts the renderer.
  4. *Where the driver can't say what is free,* the program takes three quarters of the GPU's memory as its
     limit. That is a guess: the lab's driver says, so this path ran only in a unit test.
  5. *The worker's credits: a patch to read before applying.* `patches/worker/` changes two of the worker's
     files so a photo's masks are credited to the models that made them (the reply's `madeBy`). The worker
     doesn't build here: one of the two files was compiled and run against real programs, the other was changed
     by one expression and not compiled (§30). The words for the two new models are mine: change them.

**Part 2: adding a model**

- **BiRefNet HR works, in plain f16, and is the add-on `subject-hr`.** At 2048² its alpha is within 0.034 of
  ONNX Runtime's at worst on the test photos, and 99 % of pixels are within 0.0012. It was never the precision:
  its export multiplied by a mask cast to float, burn-onnx makes such a float f32 by name, and f32 then met f16.
  One pattern in the export changed.
- **A mask set with it is faster than today's:** 3.5 s warm and 5.0 s cold, where BiRefNet lite and ViTMatte
  take 4.0 s and 5.2 s. It follows whiskers to their tips (`exports/sheets/cat-whiskers.png`).
- **It takes 12.2 GB of GPU memory while it runs** and gives it back after: 1.8 GB held once a set is done.
  In f32 it doesn't fit in 16 GB. (Since Part 3: 7.2 GB, held between sets, and where that doesn't fit the
  built-in model answers.)
- **Adding a model is now six steps with a tool each,** and each stops the build when it fails
  (`addons/README.md`, "Adding a model"). The check knows what burn-onnx imports from its source. A test compares
  every model with ONNX Runtime: the seven pass.
- **Yours to decide**
  1. *What the process holds while idle.* It kept 4 to 7 GB, of which 1.2 GB are the weights.
     `serve --rest-after 3` gives the rest back after 3 s without a request, for 0.1 s on the next set. Off
     unless the worker asks for it. With it, a longer idle time costs 1.2 GB.
  2. *ViTMatte in f16:* 0.93 s instead of 2.1 s. In the band it is kept for, 99 % of pixels stay within 0.026 of
     f32's and 3 % move by more than 4/255. Pictures in `exports/sheets/`. The difference builds up from the
     first block on, so there is no small part to keep in f32. Left in f32.
  3. *`subject-hr` in place of ViTMatte.* With both installed, ViTMatte isn't run on top of it. The worker has
     to send 2048 pixels and ask for 2048 (it sends 1024), credit the model and list the add-on (§17).
  4. *Masks differ a little between two installs.* Same program, two caches tuned separately: the parts differ
     by up to 4/255 on 1.5 to 4.5 % of values, the subject by more at a few pixels of ViTMatte's band (§16).
     Known now; nothing changed.

**Part 1: the cold start**

- **A full mask set from a cold `tonality-ml`, every add-on, on the lab machine: 12.1 s → 4.9 s.** Warm speed
  (3.8 s) and the masks (byte-identical) are unchanged. The stock program: 6.0 s → 1.7 s.
- **Cause:** every start regenerated all 384 GPU kernels. CubeCL can keep them, but that was off twice over: a
  setting that defaults to off, and a build feature burn doesn't switch on. Three small patches in `patches/`.
- **What a cold set still costs over a warm one (1.1 s here):** opening the GPU 0.35 s, reading weights 0.7 s.
  The rest of a set is the models running, warm or cold: ViTMatte 2.1 s, BiRefNet 1.1 s, Depth Anything 3 0.6 s.
- **Not confirmed: your 10 s target.** The lab machine has a faster CPU than your server (its cold set was 12 s
  where yours is 30 s; warm is about the same on both). The part removed here was 7.2 of the 8.3 s a cold set
  cost over a warm one. If the same share goes on your server, a cold set lands near 8 s. Measure it there:
  `maskset` (below) does it in one command.
- **Yours to decide**
  1. *Idle time.* A cold set now costs about 1 s more than a warm one here, where it cost 8 s; the process holds
     about 7 GB of GPU memory while it lives (6 GB without add-ons). The 300 s could be shortened a lot for
     little waiting, or, with `--rest-after` (above), lengthened for little memory. Not changed.
  2. *After an update of burn, CubeCL or the Rust compiler*, the first start takes about 40 s here instead of
     12 s, once (the GPU driver compiles everything again). That was already so before these patches; the
     worker's warm-up covers it. An update of Tonalité's own code costs one 12 s start.

## 1. What was run

| | |
|---|---|
| Machine | AMD Threadripper 9960X (24 cores), 125 GB RAM, NVIDIA RTX 4000 Ada 20 GB, driver 580.178.04, Linux 7.0, Docker 29.10 with CDI |
| Also on it | a desktop session (about 6 GB of GPU memory, graphics only) and an idle production service; no other GPU compute during any timed run (checked before each) |
| Toolchain | `rust:1-trixie` as built 2026-12-02: rustc 1.100.1 |
| Stack | burn and burn-onnx 0.22.0-pre.4, cubecl 0.11.0-pre.4, wgpu and naga 30.0.1, turso 0.8.0-pre.13 (CubeCL's cache database) |
| Programs | stock (`./run cargo build`), add-ons (`addons/Dockerfile`, `depth-da3,matte-vitmatte`) |
| Picture | `tools/synthetic.py`'s 1024 × 683 disc. BiRefNet takes the disc as the subject, so ViTMatte runs. No real photo was used: the mask tests in `cargo test` skip, and faces is only "none found" |

The README's table was measured on an RTX A4000. Here every cold figure is about half of it and every warm figure
about equal, so seconds from this report don't transfer; ratios mostly do.

## 2. The table reproduced (step 1)

Add-ons program as received, warm caches, one fresh process per task (`tools/coldstart.sh`, two timed passes,
within 1 % of each other):

| Task | README, A4000 | Here | First run, empty cache |
|---|---|---|---|
| faces (YuNet) | 1.5 s | 0.96 s | 35 s |
| parts (MediaPipe) | 2.4 s | 1.3 s | 15 s |
| depth (Depth Anything 3) | 4.9 s | 2.7 s | 16 s |
| subject (BiRefNet + ViTMatte f32) | 21 s | 9.4 s | 116 s |

The worker doesn't start one process per task: it starts one `tonality-ml serve` and asks for subject (1024),
parts (512), depth (518) and faces in turn (`reference/worker/model_masks.rs`). `crates/ml/examples/maskset.rs`
times exactly that, the clock started before the process, then a second set in the same process:

    ./run /cache/target/release/examples/maskset --program PROGRAM --models /src/weights --cache CACHE --runs 5 PHOTO

It reports the median over the fresh processes, and runs one first that it doesn't count (§6 says why).

## 3. One cold start by phase (step 2)

`TONALITY_ML_PROFILE=1 tonality-ml run …` (patch 1). Add-ons program, warm caches:

| | GPU ready | Weights | First forward | Same forward again | Kernels compiled |
|---|---|---|---|---|---|
| YuNet | 0.38 s | 1 ms | 0.53 s | 4 ms | 36 |
| MediaPipe multi-class | 0.35 s | 10 ms | 0.76 s | 9 ms | 52 |
| Depth Anything 3 | 0.35 s | 0.56 s | 1.62 s | 0.56 s | 72 |
| BiRefNet | 0.36 s | 0.12 s | 3.66 s | 1.09 s | 224, both models |
| ViTMatte (f32) | | 0.08 s | 5.01 s | 2.09 s | |

- First forward minus second forward: 7.8 s over 384 compilations, a steady 15 ms a kernel for three models,
  25 ms for the subject's two. That is 94 % of what a cold set costs over a warm one.
- Building a model (`Model::new`) is 1 to 5 ms. Weights are 0.8 s in all, 0.56 s of it Depth Anything 3's
  1.3 GB. The f16 adapter itself returns at once (0.0 ms): the cast is done when the tensor is read, inside
  "weights". ViTMatte, not cast, loads at 0.18 ms/MB; the cast ones at 0.4 to 0.5 ms/MB.
- The files were in the page cache for every run. A first start after a reboot reads 1.7 GB from disk on top.

After the patches, same command:

| | GPU ready | Weights | First forward | Same forward again | Kernels compiled |
|---|---|---|---|---|---|
| YuNet | 0.36 s | 1 ms | 25 ms | 3 ms | 0 |
| MediaPipe multi-class | 0.34 s | 8 ms | 37 ms | 8 ms | 0 |
| Depth Anything 3 | 0.35 s | 0.50 s | 0.60 s | 0.58 s | 0 |
| BiRefNet | 0.34 s | 0.11 s | 1.17 s | 1.10 s | 0 |
| ViTMatte (f32) | | 0.07 s | 2.06 s | 2.08 s | |

## 4. The caches (step 3)

From the pinned source (`cubecl-*-0.11.0-pre.4`, `burn-*-0.22.0-pre.4`, `wgpu-30.0.1`), then measured. Costs are
for one full mask set, add-ons program.

| Cache | In this version | On, as received | Where | Hit on a second start | A miss costs |
|---|---|---|---|---|---|
| CubeCL autotune | yes | yes | `--cache/tuning/default.db`, namespaces `autotune/<version>/<device>/<operation>` | yes, every key, ViTMatte's f32 path too (no tuning line on a warm start; 669 to 2343 lines per task with the cache off) | +34.7 s (`CUBECL_AUTOTUNE_CACHE=0`) |
| CubeCL compiled kernels (SPIR-V) | yes, for the Vulkan backend only (`cubecl-wgpu` feature `spirv`); WGSL and Metal have none | **no** | same database, namespace `vulkan/<version>/spirv_<vendor>_<device>`, 304 kernels, 3.5 MB | yes once on (0 kernels compiled) | +7.2 s: this was the cold start |
| wgpu `PipelineCache` | wgpu has it; `cubecl-wgpu` passes `cache: None` to every `create_compute_pipeline` | no | | | nothing left to gain: with the kernel store on, a first forward is within 20 to 70 ms of a second |
| NVIDIA driver cache | driver | yes (`__GL_SHADER_DISK_CACHE_PATH`) | `--cache/shaders/GLCache`, one 17 MB file | yes (no file rewritten by a warm start) | +28.7 s (cache emptied, tuning kept); refilled by that one start |
| Weights | burn-pack reads file-backed and lazily, aligned for mmap | | | | 0.8 s in all, page cache warm |

Why the kernel store was off, both needed:

1. `CubeClRuntimeConfig.compilation.cache` defaults to `false`, and `keep_tuning_in` starts from the default.
2. The store lives in `cubecl-server` behind its `persistence` feature. burn's `vulkan` asks for `cubecl` without
   default features and never names `persistence`, so `cubecl-server` is built with `std, storage-bytes` only and
   `compilation_store()` returns `None` whatever the setting says. `cubecl-runtime` did have the feature (through
   `tonality-ml`'s own dependency on it), so the setting compiles and is ignored without a word. Setting it alone
   changed nothing (11.9 s, database unchanged); that is how this was found.

Also from the source:

- The store is an embedded Turso database (SQLite's file format) written at each insert, so the program's
  `_exit` without destructors loses nothing.
- A configuration installed with `try_set`, as `keep_tuning_in` does, skips CubeCL's environment switches
  (`CUBECL_DEBUG_LOG` and the others are read only when CubeCL loads its own). Profile mode applies them.

## 5. The options, ranked (step 4)

| Option | Gain measured here | Cost | Risk | |
|---|---|---|---|---|
| Keep compiled kernels | cold set −7.2 s (−60 %) | two lines and a feature | low: CubeCL's own mechanism, masks byte-identical | **done**, patch 2 |
| Old builds' kernels, CubeCL's notes | bounded cache instead of +3.9 MB per update | 40 lines | low | **done**, patch 3 |
| Weights cast to f16 when built, not when loaded | at most 0.3 to 0.4 s (weights are 0.7 s; the cast is about half) and files half the size | `import.rs`, the add-ons' build, the adapter | medium: LayerNorm's must stay f32 | not done; worth it only if your server's disk is slow, so measure there first |
| Opening the GPU | at most 0.35 s | unknown | | not looked into |
| Fewer distinct kernels; burn's `fusion` | none for a cold start now: kernels are compiled once per build | fusion changes which kernels run, so masks need checking again | medium | not done |
| ViTMatte in f16 where safe | none for a cold start now (first forward 2.06 s, second 2.08 s); up to about 1 s of the warm set | finding the layers, parity runs | changes masks | measured in Part 2 (§13): yours to decide |
| wgpu `PipelineCache` | none left | a fork of `cubecl-wgpu` | | rejected |
| Idle time | a cold set is 1.1 s over a warm one here, was 8.3 s; 7.1 GB of GPU memory held while alive (6.2 GB stock) | | | proposal only: yours; and what is held can be given back (§15) |

## 6. What was done (step 5)

`patches/`, in order, each `git format-patch` from the lab as received; the message of each has its measurement.

1. **Profile a start by phase; time a full mask set.** `crates/ml/src/profile.rs`, hooks in `lib.rs` and `main.rs`,
   `crates/ml/examples/maskset.rs`. No change of behaviour without `TONALITY_ML_PROFILE`.
2. **Keep the kernels CubeCL compiles across starts.** `cubecl = { features = ["persistence"] }` in
   `crates/ml/Cargo.toml`; `config.compilation.cache = true` in `keep_tuning_in`.
3. **Drop another build's compiled kernels; bound CubeCL's notes; the timer's first start isn't counted.**

Full mask set, medians of 5 fresh processes, programs built from the final tree:

| | Cold set before | Cold set after | Warm set before | Warm set after |
|---|---|---|---|---|
| Add-ons program | 12.1 s | 4.9 s | 3.8 s | 3.8 s |
| Stock program | 6.0 s | 1.7 s | 1.3 s | 1.2 s |

Per task, add-ons, after: subject 3.7 s (warm 3.1), depth 1.1 s (0.6), parts 0.03 s, faces 0.02 s.

Masks: subject, parts and depth PNGs byte-identical to the as-received program's, both programs.
`cargo test --release -p tonality-ml`: 9 pass, of which the four model tests and the serve test return early for
want of `testdata/cache/img1024.rgb`. `cargo clippy --all-targets` and `cargo fmt --check`: clean.

`Cargo.lock` gains two lines (`cubecl`, `cubecl-environment` under `tonality-ml`); no new crate. In the
repository, a build without `--locked` writes them.

### The store and the program's build

CubeCL files each compiled kernel under the ELF build id of the program that compiled it, so a new build never
reads an older one's. Three things follow, all measured.

| The program was rebuilt because | First mask set after | Then |
|---|---|---|
| only Tonalité's code changed | 12.3 s: its kernels are regenerated once; all 304 come out byte-identical to the previous build's, so the driver's cache is hit | 4.9 s |
| burn, CubeCL, their features or the compiler changed | 37 to 40 s: every kernel is renamed, so the driver compiles them all again | 4.9 s |

- The second row isn't new. A kernel's entry point is named after `KernelId::stable_hash()`, which hashes a
  Rust `TypeId`, and a `TypeId` changes whenever the crate defining the type is compiled differently. Two builds
  that differ in a dependency share no kernel id (0 of 304); two that differ only in `tonality-ml` share all of
  them. The as-received program is exposed the same way: it showed when switching the feature on (38 s once).
- Old builds' kernels were never removed: the database went 5.9 → 9.8 MB with a second build's. Patch 3 writes
  `<cache>/tuning/compiled-by.txt` (the program's size and modification time, which is how the worker's
  `warm_key` tells programs apart) and purges the compiled-kernel namespaces when it names another program:
  15 ms, the tuning kept, the database 6.9 → 7.3 MB over the next build instead. Switching between the stock
  and the add-ons program on one cache therefore costs one 12 s start each way, when the worker warms anyway.
- CubeCL also notes each start that changed the cache (`records`: 2029 rows, 1.7 MB after eight). Patch 3
  keeps the last 8 (checked with a bound of 1: 2029 rows → 72).
- For measuring: a program's first start on a cache is its fill. `maskset` runs one start it doesn't count,
  and two programs being compared need a cache folder each, or they purge each other.

### Other states of the cache

| | As received | With the patches |
|---|---|---|
| Cache on a read-only mount | answers; faces 2.7 s, subject 27.8 s (the driver can't use its cache either) | answers; 2.1 s and 20.8 s with kernels in it, 2.6 s and 26.5 s without; nothing dropped or written |
| `default.db` cut to its first 1 MB | answers after tuning again (faces 50 s, subject 317 s), **and again at every start: the file is never repaired** | the same (68 s, 366 s; other work was running, the difference means nothing) |
| No `--cache` | | answers after tuning (34 s); CubeCL then writes to `./target`, as before; the store stays off |
| Empty cache | | first start compiles and tunes (faces 35 s), the second compiles nothing |

## 7. Upstream issue drafts

**burn: `vulkan` builds can't persist compiled kernels.** burn 0.22.0-pre.4, features `std, vulkan, autotune`.
`burn-wgpu` and `burn-cubecl` depend on `cubecl` with `default-features = false` and no burn feature enables
`cubecl/persistence`, so `cubecl-server` is built without `persistence` and `compilation_store()` returns `None`.
A program that sets `CubeClRuntimeConfig.compilation.cache = true` (the field exists as soon as any crate turns
on `cubecl-runtime/persistence`) gets no store and no warning. Measured effect on four ONNX-imported models:
384 kernels regenerated at every process start, 7 s of a 12 s start. Asked for: a burn feature that forwards
`cubecl/persistence` (or on by default with `std`), and a warning when `compilation.cache` is set and the store
is compiled out. Workaround: depend on `cubecl` directly with `features = ["persistence"]`.

**CubeCL: `KernelId::stable_hash()` isn't stable across builds.** cubecl-runtime 0.11.0-pre.4, `src/id.rs`.
`impl Hash for Info` hashes `self.value.dyn_type_id()`, a `TypeId`, and `stable_hash()` ("can be used between
runs… as a persistent kernel cache key") hashes `info`. `entrypoint_name()` puts that hash in each kernel's
entry point, so the SPIR-V of every kernel changes whenever a dependency crate is rebuilt differently (a
feature, a version, the compiler). Effect: the GPU driver's shader cache misses for all kernels after such a
rebuild (28.7 s here for 384 kernels), with or without the compilation store. Two builds differing in a
dependency's features shared 0 of 304 kernel ids; two differing only in the application shared 304, all
byte-identical. Asked for: hash `type_name` (already in `KernelId`) or the value's own hash only.

**CubeCL: a damaged cache database is never repaired.** cubecl-environment 0.11.0-pre.4. With `default.db`
truncated, every process tunes everything again and writes nothing back (the file keeps its size and date), so
every start costs what a first run does (minutes here), silently. Asked for: recreate the database when it can't
be read, or at least warn.

Smaller: `RuntimeConfig::try_set` skips `override_from_env`, so `CUBECL_DEBUG_LOG` and the others do nothing in a
program that configures CubeCL in code; a line in its documentation would do.

## 8. Notes on the lab

- `tools/coldstart.sh`'s header sets `PROGRAM=…` in front of `./run`, which doesn't pass the environment into
  the container: that form times the stock program. `./run env PROGRAM=… tools/coldstart.sh` works.
- `addons/Dockerfile`'s `COPY . .` took `exports/` and `weights/` (2 GB) into every build. Here a root
  `.dockerignore` keeps them out and the ONNX files are in `exports/onnx/`; neither is in the patches.
- `buildid` 1.0.5, which CubeCL uses for the build id, is MPL-2.0. It was already in `Cargo.lock` as received,
  through `cubecl-server`. No patch adds a crate.
- Left behind: experiment caches in the Docker volume `tonality-ml-lab-cache` (`/cache/exp-*`, `stock-*`,
  `final-*`), a root-owned `target/` in the lab from the no-`--cache` run, extra programs in `exports/program-*`.

## 9. Not done in Part 1

- The same measurement on the owner's server, and with real photos (a face, hair, skin).
- Weights cast when built; the 0.35 s to open the GPU.

---

# Part 2: the ONNX → burn pipeline

## 10. What was run

| | |
|---|---|
| Machine, stack | as §1; 13.8 GB of the GPU's 20 free (the desktop holds 6.7) |
| Python side | `python:3.12-slim`; torch 2.7.1 and torchvision 0.22.1 (CPU), onnx 1.23.0, onnxsim 0.7.3, onnxruntime 1.23.2, onnxscript 0.7.2, transformers 4.46.3; for BiRefNet HR also timm 1.0.31, kornia 0.9.2, einops 0.8.2 |
| Reference | ONNX Runtime 1.23.2 on the CPU, its outputs recorded as files (`addons/reference.py`) |
| Pictures | a synthetic one made at each model's size, and two CC0 photos from Wikimedia Commons, in `photos/` with their sources (`SOURCES.txt`), not in any patch: a long-haired cat on a plain background, an alpaca in front of a fence and leaves |
| Models | the four shipped, the two add-ons, and BiRefNet HR-matting at revision `5d6b6f8` |

## 11. The pipeline

Six steps, a tool each, each stopping the build when it fails. `addons/README.md` ("Adding a model") is the
manual; this is what each is and what it found here.

| Step | Tool | Found here |
|---|---|---|
| Export | `addons/patterns.py` (`export`: dynamo, `optimize=False`, one fixed input), under `addons/capped.py` | BiRefNet HR at 2048² exports in about a minute holding 2 GB (the TorchScript exporter: 60 GB, by the README) |
| Simplify | `addons/simplify.py`, as before | 4 minutes and 9 GB for that model |
| Reference | `addons/reference.py` | ONNX Runtime passed 44 GB on that model with its arena on; 20 GB with it off |
| Fix and check | `addons/onnxfix.py`, `addons/burn-onnx-support.json` | §12 |
| Import | the model's crate; `tonality-ml-import check` to try | 36 tiny graphs answered in 0.1 s; two BiRefNet HR graphs compile in 1.5 minutes |
| Parity | `cargo test -p tonality-ml parity`, limits in `POLICIES` | §13 |

To try a graph before it has a crate: the probe (`crates/ml-models/probe`, `tonality-ml probe`), `addons/taps.py`
to see where a precision loses a model's digits, `addons/sidebyside.py` and `addons/crops.py` for the pictures.

The two existing recipes now record their reference and run the check; their graphs come out the same bytes as
before. The recipe for BiRefNet HR builds by `docker build` in 4 minutes and gives the same bytes as the export
made by hand.

## 12. What burn-onnx 0.22.0-pre.4 does with a graph

`addons/burn-onnx-support.json` is read from the pinned source by `dev/ml/burn_onnx_support.py`: 203 operators,
38 with no import, the opsets and input counts each accepts, the 8 layers whose inputs become stored weights,
the 20 operators whose generated code names a float type. What the source can't say is what happens at run
time, so each rule of the check was tried: tiny graphs (`addons/onnxfix_test.py --graphs`), imported, compiled
and run on the GPU against ONNX Runtime.

| Graph | As it is | After `onnxfix.py` |
|---|---|---|
| `CastLike(int or double constant, x)` feeding arithmetic | f16: wrong (mean \|Δ\| 4.3; or every value off by the constant). f32: right | right (fix `casts`) |
| `Conv` whose bias is `Expand(CastLike(0, x), shape)` | imports and compiles; "Missing tensors: conv2d1.bias" when it loads | right (fix `parameters`) |
| `LayerNormalization`, `InstanceNormalization` whose scale is `c × 1` | the import stops | right (`parameters`) |
| `Cast(bool → float)` then `Mul`; `Cast(float → int → float)` | f16: wrong (correlation 0.48, 0.60). f32: right | no fix: the check reports it, the export changes |
| `ConstantOfShape` of a float, `Range` of floats, added to x | f16: wrong (off by the constant; correlation 0.76). f32: right | no fix: reported |
| The same mask by `Where` | right | |
| `Min`/`Max` against a scalar (initializer, `Constant` node, `CastLike`), either order, chained | right in f16 and f32 | the same as `Clip` |
| `Max` of three inputs; `GlobalMaxPool`; `CenterCropPad` | the import stops | reported |
| An input nothing provides | imports, as if the input were left out | reported |

One cause is behind every "f16: wrong". For a cast between types, `ConstantOfShape` and `Range`, the generated
code names the graph's float type: `greater1_out1.float().cast(burn::tensor::DType::F32)`. The rest of an f32
graph run on a device set to f16 has no type named and follows the device. The f32 tensor then meets f16 ones,
and burn computes something rather than refusing (§18, first draft).

Two things in the README's list (§3 there) are not as it says for this version:

- *"burn-onnx's Min/Max take only two on-device tensors."* A scalar bound imports, compiles and computes right
  here, from an initializer, a `Constant` or a `CastLike`. The rewrite to `Clip` is kept because the brief asks
  for it and one node does what two did (BiRefNet HR's first export: 160 `Min`/`Max` become 80 `Clip`), not
  because anything fails without it. What doesn't import is `Max` of one or three inputs: the raw dynamo export
  has 48 of one input, and onnxsim removes them.
- *The conv bias "declared as a weight but never written":* confirmed, and it is what `parameters` fixes.

## 13. Each model's precision

Against ONNX Runtime, over the three pictures (the largest figure), on this GPU. Time is one run, warm.

| Model | f16: mean \|Δ\| | 99 % under | Time | f32: largest \|Δ\| | Time | Runs in |
|---|---|---|---|---|---|---|
| YuNet (landmarks, the widest of its 12 outputs) | 0.016 | 0.088 | | | | f16 |
| BiRefNet lite (logits, −24 to 66) | 0.027 | 0.46 | | | | f16 |
| MediaPipe multi-class (scores) | 0.0059 | 0.067 | | | | f16 |
| Depth Anything V2 Small (disparity) | 0.012 | 0.040 | | | | f16 |
| Depth Anything 3 (depth, 0.5 to 2.4) | 0.0042 | 0.013 | 1.1 s | 0.00004 | 2.3 s | f16 |
| ViTMatte (alpha) | 0.00017 | 0.0037 | 0.93 s | 0.000009 | 2.1 s | **f32** |
| ViTMatte, over the band it is kept for | 0.0027 | 0.026 | | | | |
| BiRefNet HR at 2048² (alpha) | 0.000065 | 0.0012 | 2.6 s | doesn't fit | | f16 |

`crates/ml/src/lib.rs`, `POLICIES`: one entry a model, its precision (`Floats::Half` or `Floats::Full`) and the
limits of each output, about twice what the table shows. The loader and the model's input follow it. The test
passes for the seven models (73 s), and fails as it should with ViTMatte set to f16: on all three pictures
(the cat: mean 0.00017 > 0.0001, 99th percentile 0.0036 > 0.001).

**ViTMatte: f16 or f32 is a trade, not a bug.** No float is made at run time in its graph. In the band it is
kept for, f16 moves 16 % of the cat's pixels by more than 1/255 and 3.2 % by more than 4/255 (0.05 at worst;
0.12 on the alpaca). `exports/sheets/matte-vitmatte-*.png`: the reference, f16, the difference × 8, f32, the
difference × 8.

- *Where it goes* (`addons/taps.py`, 44 inner values): 0.6 % of the values' size after the patch embedding,
  2.3 % after the first block, 3.5 to 4.2 % from the third block to the last, 0.5 % on the final logits. No
  step where it jumps: it builds up along the transformer's main path from the start.
- *Tried: its twelve written-out layer normalisations as `LayerNormalization`,* which burn-onnx runs in f32
  (`onnxfix.py --also layernorm`). In ONNX Runtime the graph computes the same (within 0.000001). In f16 nothing
  moves: the band's 99th percentile is 0.0257 before and after. Kept as an option, off.
- *Mixed precision ("f32 for named layers") is not built.* It would take casts placed in the graph around a
  region and the region's weights left in f32. ViTMatte has no region small enough to be worth it (the whole
  encoder would be in it), and BiRefNet HR doesn't need it. `Floats` has two values until a model needs a third.

**ViTMatte's input** was made in the device's f16 and cast to f32, so already rounded: its f32 output was
0.00035 from ONNX Runtime's at worst on the synthetic picture and is 0.000001 now that the input is made in
f32. In the masks: 1/255 on under 0.1 % of pixels.

## 14. BiRefNet HR

In f16 its alpha was wrong on the owner's server (correlation 0.92), and here with the same export (0.97). The
check names the cause in the first export: 80 `Cast` from bool to float, the four taps of each of the 20
deformable convolutions, where `valid.to(x.dtype)` masked what falls outside the picture. Three exports, the
same weights, f16 against ONNX Runtime on the cat:

| Export | Mean \|Δ\| | 99 % under | Largest | Correlation |
|---|---|---|---|---|
| the first: mask cast and multiplied in, positions as floats | 0.030 | 0.67 | 0.998 | 0.968 |
| mask by `torch.where`, positions as floats | 0.00018 | 0.0049 | 0.082 | 0.999996 |
| mask by `torch.where`, positions as integers and a fraction (the recipe) | 0.000065 | 0.0012 | 0.034 | 0.999999 |

The alpaca: 0.000028, 0.0006, 0.015. The synthetic picture: 0.000043, 0.0005, 0.005. In ONNX Runtime the first
and the last export agree within 0.000009, and the pattern agrees with torchvision's `deform_conv2d` on the
model's own 20 layers before each export (within 0.000002 of the largest value).

- **f32 doesn't fit:** single buffers of 3.3 to 4.0 GB are refused, then the device is out of memory.
- **Memory in f16**, by burn's own count (now in the profile): 0.55 GB of weights, and 11.4 GB held after one
  forward. burn keeps that; the next models came on top and Depth Anything 3 ran out with 13.8 GB free. Given
  back after the forward (`memory_cleanup`), 1.1 GB is held after this model and 1.8 GB after a set. The peak
  on the GPU is 12.2 GB. It costs the next task 0.18 s. burn's other pool layouts (`Direct`, `ExclusivePages`)
  need more and run out during the forward.
- **Time.** 2.6 s a picture warm. First run on an empty cache: 90 s.

| A full mask set, 5 fresh processes | Cold | Warm | Subject, warm |
|---|---|---|---|
| depth-da3 + matte-vitmatte (the Part 1 program, the same day) | 5.17 s | 4.04 s | 3.38 s |
| the same + subject-hr | 4.97 s | 3.50 s | 2.65 s |

- **Tiling and a decoder in f32** were on the list and aren't needed: untiled f16 is accurate and fits.
- **By eye:** `exports/sheets/cat-whiskers.png` is the photo, BiRefNet lite, lite refined by ViTMatte, and this
  model, on the cat's whiskers. ViTMatte's stop where its 10-pixel band ends; this model's reach their tips.
- **The publisher stores the weights in half precision** (444 MB); the export is made in f32.

## 15. What the process holds on the GPU

With `TONALITY_ML_PROFILE`, each phase now also says what burn has in use and what it holds. The add-ons
program (depth-da3 + matte-vitmatte): 1.15 GB in use once every model is loaded, 3.9 to 7.0 GB held after a
set. What is held beyond the weights is what each task's worst moment asked for.

`tonality-ml serve --rest-after N` gives it back after N seconds without a request:

| The second set, 8 s after the first | Time | Held during the pause |
|---|---|---|
| as it is | 4.31 s | 3.9 to 7.0 GB |
| `--rest-after 3` | 4.40 s | 1.2 GB |

Off unless asked for. It moves the idle-time trade (§5): alive costs 1.2 GB instead of 7.

## 16. What isn't the same twice

- **Masks, between two caches.** The same program on the same cache gives the same bytes. On a cache tuned
  another time it doesn't: the Part 1 program, two caches, three pictures: parts differ on 1.5 to 4.5 % of
  values, by 4/255 at most; the subject on up to 0.9 %, by 100/255 at a few pixels of the cat, where BiRefNet's
  rounding moves a pixel in or out of ViTMatte's band. burn's autotune picks a kernel by timing, and two
  kernels don't sum in the same order. So a comparison of two programs' masks is made on a copy of one cache
  (the patches' are), and two servers won't agree to the last digit.
- **onnxsim and ONNX Runtime.** With the `onnxruntime` package in the image, onnxsim folds constants with it:
  ViTMatte's graph came out with 9 tables changed by 0.0000018 at most. The two existing recipes install it
  after simplifying, so their graphs are the bytes they were. The original recipe, built again from nothing,
  gives this morning's bytes: an export is reproducible when its image is.

## 17. What was done

`patches/` 0004 to 0010, each `git format-patch` from the lab, each message with its measurement.

4. **`tonality-ml-import check`:** a graph through burn-onnx's import without the build.
5. **A probe:** any ONNX graph run by burn and compared with ONNX Runtime's recorded answers
   (`crates/ml-models/probe`, `crates/ml/src/parity.rs`, `tonality-ml probe`, `addons/reference.py`,
   `taps.py`, `sidebyside.py`).
6. **`onnxfix`:** the fixes, the check, the table read from burn-onnx's source, the tests.
7. **A precision policy for each model, and parity as a test.**
8. **The export recipe:** `patterns.py`, `capped.py`, `addons/template/`, the two existing recipes, the manual.
9. **The add-on `subject-hr`.**
10. **`serve --rest-after`.**

`cargo test --release -p tonality-ml` with the three add-ons and the references: 11 pass, the parity test among
them (the four model tests and the serve test still return early without the owner's test photo).
`cargo clippy --all-targets` is clean with no add-on, with `subject-hr` alone and with all three;
`cargo fmt --check` is clean. `python -m unittest onnxfix_test`: 7 tests over 23 graphs pass.
`addons/Dockerfile` with `ADD_ONS=depth-da3,matte-vitmatte,subject-hr` builds and its stamp names the three.

No new Rust crate from outside: `Cargo.lock` gains the two workspace crates (`tonality-ml-probe`,
`tonality-ml-hr`). New third-party projects, all in recipes' images and none shipped: ONNX Runtime (MIT),
onnxscript (MIT), timm (Apache-2.0), kornia (Apache-2.0), einops (MIT); and the model, BiRefNet HR-matting
(MIT by its card, which doesn't state its training data).

**For the worker, which isn't in this lab** (`reference/worker`):

- `models.rs`, `ADD_ONS`: an entry for `subject-hr` (MIT; a 0.44 GB download; about 2.6 s a photo and 12 GB of
  GPU memory while it runs on a recent GPU).
- `ml.rs`, `made_by`: the subject is "BiRefNet HR-matting" when `subject-hr` is among the add-ons, whether or
  not `matte-vitmatte` is.
- `model_masks.rs`: `INPUT_EDGE` and `SUBJECT_EDGE` are 1024. This model reads 2048 and gives 2048: with 1024
  sent it sees an enlarged picture and adds nothing.
- `ml.rs`, where `serve` is started: `--rest-after 3`, if you take it.
- The release check: `TONALITY_ML_PARITY=<the recipes' outputs> cargo test -p tonality-ml parity`, and
  `python -m unittest onnxfix_test` in an export image.

## 18. Upstream issue drafts, Part 2

Each graph is a few lines of Python (`onnx.helper`), and is also written by
`python addons/onnxfix_test.py --graphs DIR` under the name given.

**burn-onnx: a float made at run time is given the graph's float type by name, and breaks a model run in
another one.** burn-onnx 0.22.0-pre.4, burn's wgpu backend, `device.configure(FloatDType::F16)`. Graph
`cast_bool_mul`: `m = Greater(x, 0)`, `f = Cast(m, to=FLOAT)`, `y = Mul(x, f)`, x a float [1, 4, 8, 8]. Generated:
`let cast1_out1 = greater1_out1.float().cast(burn::tensor::DType::F32); let mul1_out1 = x.mul(cast1_out1);`.
With weights and inputs in f16, as an f32 graph otherwise runs unchanged, `cast1_out1` is f32 and `x` f16: the
output's correlation with ONNX Runtime's is 0.48, with no error. The same from `CastLike` of a constant
(`castlike_int`), `ConstantOfShape` (`constant_of_shape_add`: `(&self.device, burn::tensor::DType::F32)`) and
`Range` (`range_add`: `.cast(burn::tensor::FloatDType::F32)`). In f32 all are right. Asked for: where the
target is the graph's own float type, follow the operand it will meet (`.float()`, or the dtype of the node's
float input), as the rest of the generated code does. Effect here: BiRefNet HR's alpha at correlation 0.97 with
ONNX Runtime's, which read as f16 not being precise enough for the model.

**burn (wgpu): an operation on an f16 and an f32 tensor computes garbage instead of failing.** The same graph.
`x.mul(y)` with `x` F16 and `y` F32 returns wrong numbers (the graph's output at correlation 0.48 with the
right one) and no error. Asked for: an error, or a promotion.

**burn-onnx: a `Conv` bias computed by constants is declared and never written.** Graph `conv_bias_expand`:
`b = Expand(CastLike(c, x), [4])`, `y = Conv(x, W, b)`, `c` a scalar initializer. It imports and compiles
(`Conv2dConfig… .with_bias(true)`), the `.bpk` has no `conv2d1.bias`, and loading fails: `Missing tensors:
[("conv2d1.bias", "Struct:Model.Struct:Conv2d")]`. `node_traits.rs`, `create_deferred_tensor`, returns `None`
for an input that isn't static, and nothing says so. Asked for: fold `Expand` and `CastLike` of constants
before weights are collected, or stop the import with the node's name. The dynamo exporter writes ten such
biases in BiRefNet HR.

**burn-onnx: `LayerNormalization` and `InstanceNormalization` refuse a scale that is a product of constants.**
Graphs `layernorm_scale_node`, `instancenorm_scale_node`: scale = `Mul(s, 1)`. The import stops ("LayerNorm:
weight tensor must be present"; "codegen referenced a graph value with an empty name; an optional input was
read without an is_optional() guard"). The same subgraph feeding `BatchNormalization`, `PRelu` or
`ConvTranspose` is folded and works.

**burn-onnx, smaller.** `Max` and `Min` take exactly two inputs (the source says so in a TODO): one input, which
the dynamo exporter writes, and three stop the import. `GlobalMaxPool`'s placeholder fails with "Unsupported
node type for inputs" or a message about a rank-0 tensor, where "unsupported operator" would do. An input no
node provides is imported as if it were optional.

**burn-onnx: a value that is both read by a later node and an output of the graph is moved, then used.** Seen
with ViTMatte and 44 inner values made outputs: `error[E0382]: use of moved value` in the generated `forward`
of a part of the graph. Not reduced: two- and three-node graphs and a 240-node chain with an inner output all
compile. To reproduce: `taps.py` without its `Neg` on any graph of several hundred nodes.

## 19. Tried and not kept

- **Layer normalisation written out → `LayerNormalization`:** 2.6 times closer in f16 on a tiny graph, nothing
  measurable on ViTMatte. In `onnxfix.py`, off (`--also layernorm`).
- **`Min`/`Max` → `Clip` as a needed fix:** this burn-onnx doesn't need it (§12). Kept as a tidy-up.
- **burn's `Direct` and `ExclusivePages` memory layouts** for BiRefNet HR: both need more than the default.
- **ONNX Runtime's Python package installed before the simplification** in the existing recipes: changes their
  graphs' last digits (§16).
- **Mixed precision, tiling, a decoder in f32:** not needed by any model here (§13, §14).
- **A reduced graph for the moved-value error:** not found (§18).
- **`tools/`' throwaway scripts** are replaced: `clipfix.py` by `onnxfix.py`; `check.py`, `realinput.py` and
  `compare.py` by `reference.py` and the probe; `probe/` by `crates/ml-models/probe`; the three export scripts
  by the recipes. They are left as they were.

## 20. Not done

- Anything on the owner's server: the 10 s target, `subject-hr`'s 12.2 GB beside the renderer on 16 GB (7.2 GB
  since Part 3), the parity limits on an A4000 (they are twice what this GPU gave).
- The worker's side of `subject-hr` and of `--rest-after` (§17).
- The four shipped models' recipes (the repository's `Dockerfile`, stage `ml-onnx`) don't record references:
  theirs were made by hand here (`addons/reference.py` on `weights/src/*.onnx`).
- A person in a test photo: the two photos are animals, so YuNet and the parts model were compared with ONNX
  Runtime on pictures without a face or clothes.
- Left behind, beyond §8's: `exports/` (graphs, references, programs, pictures; 20 GB), Docker images
  `tonality-ml-lab-onnx` and `tonality-ml-lab-export`, cache folders `/cache/p2-*`, `/cache/probe-*`,
  `/cache/target-probe`, `/cache/target-tiny`.

# Part 3: memory that fits the GPU

## 21. What was asked, and what was run

"Enable adaptive memory usage so that different setups can still use all the features, albeit at a scale that
is appropriate for their system." Read as: `tonality-ml` finds what the GPU has, each task is answered by the
best model there is room for, and none fails for want of memory while a smaller model could answer.

The machine is §1's: one GPU, 20 GB, of which 12.8 GB are free beside the desktop. A smaller GPU was imitated
with `--gpu-memory GB`, the ceiling this part adds. A ceiling limits what the program plans to take; it doesn't
make an allocation fail, which is what a small GPU does. So every figure below for a small GPU is "the most the
process took, and it was under the ceiling", not "it ran on such a GPU".

A GB here is 1024 MB, as the program prints it. Parts 1 and 2 counted in thousands of MB: §14's 12.2 GB is
11.9 GB here.

"Most taken" is everything on the GPU less what was there before the program started, sampled every 50 ms
(`nvidia-smi`), over a whole `maskset` run. Each ceiling was run on a new cache first (a first start tunes every
kernel), then three times on that cache tuned. The production service was idle and no other GPU compute ran
(checked before each).

## 22. What the models hold

burn keeps the GPU memory it has asked for, in pools, to use again. Its own layout gives every allocation over
256 MB a page of exactly its size, and keeps each: a model ends up holding a page for every large size it ever
asked for. With those allocations sharing pages of the largest size the device allows (2 GB here), the ladder
below them unchanged (`memory::pools`):

| Held by burn after one run, alone | burn's pools | shared pages |
|---|---|---|
| BiRefNet HR, 2048² | 11.1 GB | 6.4 GB |
| BiRefNet lite | 6.0 GB | 3.1 GB |
| BiRefNet lite, then ViTMatte | 6.1 GB | 3.4 GB |

| A mask set, the most taken | before | now |
|---|---|---|
| three add-ons (BiRefNet HR answers) | 11.9 GB | 7.2 GB |
| the stock program | about 6 GB held | 3.3 GB |

The time is the same or less: a warm set with BiRefNet HR 3.4 to 3.5 s (3.5 s in §14); the stock program 1.21 s,
where the one received takes 1.36 s on the same cache.

**The masks are the same bytes.** Each pair on two copies of one tuned cache (§16 says why), the subject, the
depth and the parts of three pictures: the stock program against the one received; two add-ons against Part 2's
build (BiRefNet lite with ViTMatte, Depth Anything 3); three add-ons against the installer's build of Part 2
(BiRefNet HR). 27 of 27 identical.

The `memory_cleanup` after BiRefNet HR (§14) is gone: the plan gives memory back when something needs it.

## 23. The plan

Before a model runs, what it needs is compared with what is free (`memory::fit`, `Ml::room`).

- **What a model needs** is in its policy (`POLICIES`), beside its precision: its weights, and the most burn
  holds for a run beyond them. Measured, and held by a test (§27).

  | Model | Needs, alone | With the process's own 0.26 GB |
  |---|---|---|
  | `subject-hr` | 6.9 GB | 7.1 GB |
  | `matte-vitmatte` | 3.2 GB | 3.4 GB |
  | BiRefNet lite | 3.1 GB | 3.3 GB |
  | `depth-da3` | 1.3 GB | 1.5 GB |
  | `subject-small` | 0.9 GB | 1.2 GB |
  | Depth Anything V2 Small | 0.2 GB | 0.4 GB |
  | MediaPipe multi-class | 0.2 GB | 0.4 GB |
  | YuNet | 0.04 GB | 0.3 GB |

- **What is free** is asked of the driver before each model: Vulkan's `VK_EXT_memory_budget`, which says what
  this process may still take with other programs counted. burn and CubeCL don't pass it on, so the program
  asks through `ash`, which was already in the tree. Where the driver doesn't say: three quarters of the GPU's
  memory, less what is held. `--gpu-memory GB` is a ceiling on top of either.
- **When it doesn't fit as things are,** what earlier tasks left in the pools is given back; when that isn't
  enough, the other models are unloaded, and load again when asked for; when it doesn't fit alone, the next
  model answers. The subject: BiRefNet HR, then BiRefNet lite (refined by ViTMatte when that fits after it),
  then BiRefNet lite at 768². Depth: Depth Anything 3, then V2. A task is refused only when its last model
  doesn't fit: `subject-small needs 0.9 GB of GPU memory, more than there is free`.
- **A reply says who made it:** `"madeBy": "birefnet+matte-vitmatte"`. The log says what was passed over:
  `tonality-ml: memory: subject-hr needs 6.9 GB, 5.8 GB is free and 0.2 GB held: it doesn't fit`.

The rule is cautious: it assumes nothing held can serve the next model, because burn doesn't recover from an
allocation that fails. So it gives back a little early. With BiRefNet HR and less than about 14 GB free, that is
before each of its runs, 0.1 s on a 3.4 s set.

**A full mask set with the four add-ons, under ceilings:**

| Ceiling | Subject by | Depth by | Most taken, new cache | Tuned | Cold set | Warm set |
|---|---|---|---|---|---|---|
| none | `subject-hr` | `depth-da3` | 7.4 GB | 7.2 GB | 4.9 s | 3.4 s |
| 8 GB | `subject-hr` | `depth-da3` | 7.3 GB | 7.2 GB | 4.9 s | 3.4 s |
| 6 GB | BiRefNet lite, ViTMatte | `depth-da3` | 4.3 GB | 4.3 GB | 5.3 s | 4.3 s |
| 4 GB | BiRefNet lite, ViTMatte | `depth-da3` | 3.5 GB | 3.4 GB | 5.4 s | 5.0 s |
| 3 GB | `subject-small` | `depth-da3` | 1.7 GB | 1.7 GB | 2.0 s | 0.85 s |
| 2 GB | `subject-small` | `depth-da3` | 1.7 GB | 1.7 GB | 2.0 s | 0.98 s |
| 1.5 GB | `subject-small` | Depth Anything V2 | 1.2 GB | 1.1 GB | 0.8 s | 0.32 s |
| 1 GB | refused | | | | | |

At 4 GB BiRefNet lite and ViTMatte don't fit together and take turns: the 0.7 s more a warm set. At 1 GB the
parts and the faces still answer.

**The stock program:**

| Ceiling | Subject by | Most taken, new cache | Tuned | Cold set | Warm set |
|---|---|---|---|---|---|
| none | BiRefNet lite | 3.3 GB | 3.3 GB | 1.8 s | 1.2 s |
| 4 GB | BiRefNet lite | 3.3 GB | 3.3 GB | 1.8 s | 1.4 s |
| 3 GB | refused: `birefnet needs 3.1 GB of GPU memory, more than there is free; the add-on subject-small does it at 768 x 768 in 1 GB` | | | | |

## 24. First runs

Under an 8 GB ceiling the tuned sets took 7.2 GB, and the first one, on a new cache, 9.0 GB. Under 4 GB:
5.4 GB. Under 1.5 GB: 3.1 GB. A real GPU of that size would have run out on its first start.

The 2 GB aren't the models'. When burn first tunes an operation, CubeCL measures the device, to stop at the
first candidate that comes near what the device can do: a memory-bandwidth probe over two buffers of 1 GB,
reserved outside burn's pools each time a tuned operation meets a working-set size it hasn't measured, and given
back (`cubecl-std`, `throughput/runners/memory_probe.rs`). Its code says it gives up quietly when the device has
no room. That wasn't exercised here: the lab's GPU always had the room, which is how it went past the ceilings.

Without that short cut (CubeCL's tuning level `Full`: every candidate is timed) the probe never runs:

| A first start with every add-on (new cache) | CubeCL's own level | `Full` |
|---|---|---|
| The first set, which tunes everything | 145 s | 138 s |
| Most taken | 9.0 GB | 7.4 GB |
| The sets after: cold, warm | 4.8 s, 3.3 s | 4.7 s, 3.3 s |

(With `TONALITY_ML_PROFILE` on, which logs every kernel; the same for both.) Each model alone then takes on
its first run what it takes on its second, by the driver's own count of the process: BiRefNet lite 3242 and
3247 MB, `subject-small` 1032 and 1026 MB. One exception: BiRefNet HR, 7112 then 6601 MB. Its policy counts
the first.

So a cache this build makes is tuned at `Full`, and the first-run column of §23's tables is under every ceiling.
A cache made before keeps CubeCL's own level, for the reason in §25; its tuning is done, so it has no first
runs left except a new model's.

## 25. A wrong mask from the kept kernels

Checking that the masks hadn't changed, one program gave another parts mask: on the cat, 44 % of the values
differ from every other program's, 30 % by more than 4/255, up to 185. Not rounding: the fur is another class.
No error, no warning.

What gives it, each step a process of its own, on a copy of a cache tuned by Part 2's build:

    the new program, tuning at Full:  subject x 3 pictures, depth x 3, then parts   ->  the parts are wrong

What doesn't:

- the same program on the same cache, with CubeCL's level forced back (`CUBECL_AUTOTUNE_LEVEL=balanced`):
  right;
- the same cache with its compiled kernels dropped and its tuning kept: right, with nothing tuned again;
- the same program on a new cache, in that order or with the parts first: right;
- the parts alone on a copy of the old cache: right;
- the parts model through the probe program (§11), which compiles its own kernels, with the wrong cache's
  tuning: as near ONNX Runtime as ever (mean 0.0059 on the cat).

So the tuning is sound and the wrong thing is a compiled kernel: one kept by an earlier process (patch 0002
turned that on) and loaded by a later one for something it doesn't fit, when the cache holds tuning made at two
levels. Which kernel, and why, wasn't found. It is CubeCL's, and a pre-release.

What was done about it: a cache has one tuning level for life, noted in it (`tuning-level.txt`,
`tunes_every_candidate`). A new cache is made at `Full`; one without the note keeps CubeCL's own. On a copy of
the old cache the sequence above then gives the right parts, and the 27 masks of §22 are identical.

What it means for you:

- Your server's cache has no note, so nothing changes for it.
- Don't set `CUBECL_AUTOTUNE_LEVEL` on a cache that has tuning, and after going back to a build from before
  this patch, delete a cache this build made (it would be tuned at `Full` and then read at the other level).
- The kept kernels have now been seen to serve a wrong one once. Every other comparison in this lab, in three
  parts, was identical with them. A check that catches it wherever it comes from is in §30. It shows the wrong
  kernel reaches further than the parts: BiRefNet lite and YuNet too. This section's comparison ran BiRefNet HR
  for the subject and never ran the faces.

## 26. The add-on `subject-small`

Under 3.3 GB free the subject had no smaller model: the task failed. The built-in graph can't be made smaller:
the download is called dynamic but declares 1024² and has that size folded into its constants (at 512² ONNX
Runtime refuses it: a `Split` of 1024). So this is an export from the publisher's PyTorch
(`ZhengPeng7/BiRefNet_lite` at `aa62cd8`, MIT), by `subject-hr`'s export script: the same code with another
backbone. Exported at 1024² it gives the built-in graph's mask (IoU 0.998 to 0.999 on three pictures).

**Why 768².** What a graph takes steps up where one of its tensors passes 256 MB, which then needs a 2 GB page:

| Size | Most taken, alone | A run | Against the 1024² alpha: IoU | in the edge band, mean difference |
|---|---|---|---|---|
| 512² | 0.9 GB | 155 ms | 0.979 to 0.988 | 0.055 to 0.087 |
| 768² | 1.1 GB | 250 ms | 0.989 to 0.995 | 0.022 to 0.063 |
| 896² | 3.2 GB | 325 ms | 0.989 to 0.997 | 0.016 to 0.062 |
| 1024² | 3.2 GB | 390 ms | | |

(ONNX Runtime's alphas brought to 1024², three pictures; the band is 8 pixels either side of the 1024² mask's
edge.) 768² is the largest under the step, for 0.2 GB more than 512².

In f16 against ONNX Runtime: mean 0.00002 to 0.00005, 99 % of values within 0.0015, correlation 0.999999. No
graph fix was needed. The recipe gives the same bytes twice.

It answers only where BiRefNet lite at 1024² doesn't fit. **By eye:**
`exports/sheets/subject-small-against-lite.png` is, for the two photos, the picture, BiRefNet lite's mask, this
model's, and where they differ, whole and at the place they differ most. As `tonality-ml` writes the masks, 1.7
and 2.8 % of the values differ by more than 4/255, and 0.7 % by more than 32/255: the cat's fringe of fur, the
alpaca's ear. `exports/sheets/subject-small-cat.png` and `-alpaca.png` are this model against ONNX Runtime. The
two photos are animals, and all of this is against the 1024² model, not against the truth.

## 27. What was done

`patches/` 0011 and 0012.

11. **GPU memory that fits the GPU:** the pools, the plan, `--gpu-memory`, `madeBy`, a new cache tuned at
    `Full`, one level a cache. `crates/ml/src/memory.rs` is new.
12. **The add-on `subject-small`:** `addons/subject-small/`, `crates/ml-models/birefnet-small`.

Tests: `needs_the_gpu_memory_its_policy_says` runs each model alone on a new cache and holds what burn keeps to
its policy (no more than a tenth above, no less than three quarters), and what the process takes by the
driver's count to the policy and 0.26 GB, first run included: the 2 GB probe fails it. With the plan's rules,
the pools' ladder and the cache's level, which need no GPU. `cargo test --release -p tonality-ml` with the four
add-ons and the references: 16 and 1 pass, the eight models at parity and within what they are said to need
(at patch 0011, with its three add-ons: 16 and 1). `cargo clippy --all-targets -D warnings` is clean with no
add-on, with `subject-small` alone, with the four, and with `probe` and `import`; at patch 0011 also with
`subject-hr`, with `depth-da3` and `matte-vitmatte`, and with the three. `cargo fmt --check` is clean. The twelve
patches apply in order to the lab as received and give its tree.

`addons/Dockerfile` with `ADD_ONS=depth-da3,matte-vitmatte,subject-hr,subject-small` builds, and its stamp names
the four. That program on a new cache: `subject-small` answers under a 2 GB ceiling and `subject-hr` without
one, and the cache is noted `full`. The recipe `addons/subject-small/Dockerfile` built twice gives the same
bytes.

Patch 0011's message has its own table, measured with its three add-ons: the same models and memory as the
four-add-on table above from 4 GB up, and the subject refused at 3 GB.

No new Rust crate from outside: `ash` 0.38 (MIT or Apache-2.0) becomes a direct dependency and was already in
the tree through wgpu; `Cargo.lock` gains that line and the workspace crate `tonality-ml-small`. No new
third-party project in the recipes' images: `subject-small`'s is `subject-hr`'s. The model is the shipped one's
publisher's (BiRefNet lite, MIT).

**For the worker, which isn't in this lab** (`reference/worker`):

- `ml.rs`, `made_by`: it credits by the add-ons installed. Which model answers now depends on the room, so
  the reply's `madeBy` is the truth: `subject-hr`, `birefnet+matte-vitmatte`, `birefnet`, `subject-small`;
  `depth-da3`, `depth`. The worker reads replies as loose JSON, so the new field breaks nothing meanwhile.
- `models.rs`, `ADD_ONS`: an entry for `subject-small` (MIT; a 178 MB download; about 0.25 s a photo; 1.2 GB
  of GPU memory), and `subject-hr`'s cost is 7 GB, not 12.
- `model_masks.rs` keeps `models.json` beside a photo's masks: a mask made by a smaller model for want of room
  stays until something makes it again. Whether to make it again when there is room is yours.
- `ml.rs`, where `serve` is started: `--gpu-memory`, if you want a ceiling.

## 28. Tried and not kept

- **A figure for each model's first run, and a list of the models that have run** (kept beside the cache, by
  build and GPU). Written, then taken out: measured without the probe, a first run takes what a later one
  does, and the one exception (BiRefNet HR, 0.5 GB) fits in its policy.
- **`Full` on every cache.** It is what gave the wrong mask on a cache tuned before (§25).
- **Other pool layouts.** Smaller top pages (512, 768, 1024 MB) and pools in between: more held or the same,
  for the large models. CubeCL's `Direct` layout with early reclaim: the pool's count follows, the GPU's
  doesn't (wgpu frees late), and BiRefNet HR runs out. None changes what the probe takes: it isn't in the pools.
- **BiRefNet HR at 1536² and 1024²** as steps under 2048²: at 1536² it holds what it holds at 2048², and at
  1024² more than BiRefNet lite with ViTMatte.
- **A smaller size by overwriting the built-in graph's input:** not a valid graph (§26).
- **896² for `subject-small`:** over the step, 3.2 GB.

## 29. Not done

- **A GPU of 8 GB or less.** Everything small was a ceiling on a 20 GB GPU. What only a small GPU shows: an
  allocation that fails; the largest single allocation its driver allows, from which the pools' pages are
  sized (2 GB here; what the models hold was measured with those); and the probe giving up quietly on a cache
  made before this patch.
- **The cause of §25.** The check for it is done (§30); it says that a kept kernel is wrong, not which or why.
- **An upstream note** for the probe (2 GB reserved outside the pools, at moments the caller can't choose)
  and for §25. Neither is reduced to something its maintainers could run.
- **Your server:** how long a first start takes at `Full` on an A4000, and what its driver says is free
  beside the renderer.
- **The worker's side** (§27), but for its credits (§30).
- Left behind, beyond §20's: `exports/program-m*` and `exports/lite-*`, `exports/subject-small*`, cache
  folders `/cache/m*`, `/cache/same*`, `/cache/sq-*`, `/cache/tw-*`, `/cache/mix-*`, `/cache/lv-*`.

## 30. Asked for after: the check, and the worker's credits

### `tonality-ml check` (patch 0013)

Whether the kernels kept in a cache are what compiling them now gives:

    tonality-ml --models <weights> --cache <cache> check [<references>] [--model <id>]...

Each model runs on a fixed input twice, a process each (a process has one way of getting its kernels): with the
kernels kept in the cache, as the server runs it, then with every kernel compiled anew and the cache's tuning.
The two outputs are to be the same to the bit, which they are on a sound cache. When they aren't, it fails, says
by how much and whether that is past the model's limits, and how to have the kernels compiled again. With a
folder of references the inputs are the recorded ones, and the outputs are also held to ONNX Runtime's. It needs
nothing an install doesn't have: the fixed input is made in the program.

| On the lab's GPU, the four add-ons built in | Time | Result |
|---|---|---|
| A sound cache, new (both halves compile, the first tunes) | 278 s | 8 of 8 the same to the bit |
| A sound cache, in use | 27 to 38 s | 8 of 8 |
| The same, with the references | 60 s | 24 of 24, and within their limits of ONNX Runtime's |
| §25's cache, made again with this build | 51 s | fails: 4 of 8 |
| The same, with the references | 62 s | fails: 12 of 24 |
| After the remedy it prints (twice) | 35 s, 27 s | 8 of 8 |

On §25's cache it names BiRefNet lite (0.75 of its logits on average), YuNet and the parts model as past their
limits, and `subject-small` as differing within its own. The depth models, ViTMatte and BiRefNet HR are the same
to the bit. With the references, every picture of those four models is wrong, and 10 of the 12 are also past
their limits of ONNX Runtime's (BiRefNet lite on the cat: 0.68 from it on average, where its limit is 0.06).

The remedy it prints: remove `<cache>/tuning/compiled-by.txt`. The next start then drops the kept kernels and
compiles them again, and the tuning stays.

Run it with the program the server runs: another build's kernels are dropped at its start, the check says so,
and only a second check then compares anything kept. A model the GPU has no room for is named and left out, so
on a busy GPU it checks less. It takes the GPU for its half minute. The worker doesn't call it.

Tests: the two halves' verdict and the fixed inputs, without a GPU; and the command from start to end on a cache
of its own, three small models, twice (a minute). `cargo test --release -p tonality-ml` with the four add-ons
and the references: 18, 1 and 1 pass. `clippy` is clean in the four configurations of §27, `fmt` too.

### The worker's credits (`patches/worker/0001-…`)

The worker isn't in this lab. This is a patch against the lab's copies of two of its files
(`reference/worker`), at their paths in the repository: `crates/worker/src/ml.rs` and `model_masks.rs`.
`git am` takes it there if the files are still the ones the lab was given. It is not among `patches/0001` to
`0013`, which apply to the lab, and `reference/` is as received.

- `Planes` carries the reply's `madeBy`. `Ml::credits` makes a photo's credits from the replies for its
  subject, its parts and its depth; the sky is credited to the depth's model, as before. `model_masks` writes
  those to `models.json`, where it wrote `Ml::made_by`'s.
- `Ml::made_by` stays: it is the credit for a program that names nothing, so with one nothing changes.
- Words for two models the worker had none for: `subject-hr` is "BiRefNet HR-matting" and `subject-small` is
  "BiRefNet at 768 × 768, for want of GPU memory". An id the list doesn't know is shown as it is.

How it was tested without the worker: `ml.rs` and `models.rs` need nothing else of it, so they were compiled in
a crate of their own (`exports/worker-check`). Their tests pass there, 5 with the new one. And through
`Ml::discover`, against real programs:

| Program | Its replies named | Credited |
|---|---|---|
| The add-ons' program, four add-ons | `subject-hr`, `multiclass`, `depth-da3` | BiRefNet HR-matting; Depth Anything 3 Metric-Large |
| The same behind a 2 GB ceiling | `subject-small`, `multiclass`, `depth-da3` | BiRefNet at 768 × 768, for want of GPU memory |
| Part 2's add-ons program, which names nothing | nothing | BiRefNet, its edges refined by ViTMatte: as before the patch, though BiRefNet HR made that mask |
| The stock program | `birefnet`, `multiclass`, `depth` | BiRefNet; Depth Anything V2 Small |

**Not compiled: `model_masks.rs`.** It needs the rest of the worker. One expression changes there
(`ml.made_by()` becomes `ml.credits(&subject, &parts, &depth)`), where those three are the replies in scope. If
anything else in the worker builds a `Planes` by hand, it needs the new field: nothing in the three files does.

Left as it was: masks already cached keep the credits written with them; a mask a smaller model made for want
of room stays until the cache is made again; the note of what is running still names the model by the add-ons,
since it is written before the reply; and `ADD_ONS` has no entry for `subject-hr` or `subject-small`, so
Settings doesn't list them, though the worker runs a program that has them (the first two rows above).

### Where it stands

`patches/0001` to `0013` apply in order to the lab as received and give its tree. The worker patch applies to
the lab's copies of the worker's files and gives the two files that were tested. `addons/Dockerfile` wasn't
built again for 0013: nothing it reads changed but the program's source, which builds with and without the
add-ons. The check came to 260 lines in `main.rs`, not the 40 guessed in §29: two processes and the references
are most of it.
