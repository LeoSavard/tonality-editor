# Portability: rendering without an NVIDIA card

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Tonalité renders on the GPU through wgpu: with Vulkan, Metal or Direct3D 12 on the server, and with WebGPU in the
browser. It needs no CUDA, no vendor runtime and no optional GPU feature. Mesa's software Vulkan driver, lavapipe,
counts as an adapter, so a machine with no GPU at all still renders the same pixels, only more slowly. This page
covers what was measured, what the code does about it, and what is left.

## What the code does

| Concern | Where | What it does |
|---|---|---|
| Backends | `crates/engine/src/lib.rs`, `Gpu::new_headless` | Vulkan, Metal and Direct3D 12. Direct3D 12 is enabled but **untested**: CI has no Windows machine. |
| Adapter choice | The same | `PowerPreference::HighPerformance`: a discrete GPU before an integrated one, and lavapipe when nothing else exists. |
| Features | The same, and `web/src/lib/gpu/develop.ts` | None requested: every shader is core WGSL. |
| Limits | The same | Asks for 16384-pixel textures, 8 storage textures per stage and a 4 GB buffer, each clamped to what the adapter offers. The browser asks for the adapter's own texture and buffer limits. |
| Telling the user | `crates/worker/src/lib.rs`, `capabilities`; the editor | `/api/capabilities` reports `adapter: { name, backend, software }`. The server's log warns on a software adapter, and the editor shows a note the user can dismiss. |
| Without any adapter | The worker's start-up | The worker decodes with LibRaw on the CPU, and the editor hides what needs the server's GPU (`gpu: false`). |
| The same proxy on every GPU | `shaders/ingest/resample.wgsl`, `RgbaF32::resampled` | The proxy's final resample is explicit arithmetic (`textureLoad`, the blend written out), not a hardware sampler, whose fixed-point weights are the vendor's: before, an NVIDIA GPU and lavapipe disagreed on two proxy values in five (mean ΔE2000 0.012 to 0.018) while their full-size pictures agreed (`tonality-dev proxy-drift`; `INGEST_GENERATION` 9; DESIGN.md, "Explicit bilinear in the proxy's resample"). |

## Measured: a CPU without AVX2, against its NVIDIA GPU (2026-11-10)

The host had an Intel Xeon E5-2697 v2 (12 threads, from 2013, **without AVX2**) and an RTX-class NVIDIA card.
lavapipe there is Mesa's llvmpipe (LLVM 19, 256-bit). Each figure is for a Nikon D5 file of 20.8 MP, through
`tonality-dev ingest`, the server's GPU ingest and develop.

| | GPU | lavapipe | Ratio |
|---|---|---|---|
| Proxy, 1600 px long edge | 0.15 s | 2.1 s | ×14 |
| Proxy, 4000 px | 0.50 s | 2.35 s | ×5 |
| Full resolution, 5584 px | 0.59 s | 2.4–3.3 s | ×4–6 |
| First open in the editor (server log, file read included) | — | 3.6 s | |
| Whole test suite (`TONALITY_GPU=none ./dev/run cargo test --workspace`) | Passes | Passes, with no GPU test skipped | |

To run them again: `./dev/run sh dev/bench-ingest`, and `TONALITY_GPU=none ./dev/run sh dev/bench-ingest`. The small
proxy is slower in proportion, because lavapipe's fixed costs (dispatch and readback) dominate it.

## Measured: an AMD integrated GPU (2026-12-02)

The host was a Beelink mini PC with an AMD Ryzen "Lucienne" (Zen 2, 12 threads) and its Radeon Vega integrated GPU
(RADV RENOIR), with 12 GB of shared memory, running Fedora Server 45 (kernel 7.3) and rootless Podman. The image's
Mesa is Debian 13's, 25.0.7.

| | Integrated GPU (RADV) | lavapipe | Ratio |
|---|---|---|---|
| First proxy of a Nikon D5 NEF (server log, file read included) | 1.0 s | 3.5 s | ×3.5 |
| The same photo's thumbnail | Identical | Identical | |

The renderer needs nothing from the host but `/dev/dri` (`./install --set gpu=dri`). The model masks are another
matter: see "The model masks", below.

How the masks' failure on this GPU was found, for the next GPU that misbehaves:

- **`journalctl -k` names the process at fault**: `amdgpu …: ring gfx timeout … Process tonality-ml`. The dying
  process says `The CS has been cancelled because the context is lost`, and then wgpu panics on an invalid map
  buffer.
- **Each attempt can reset the GPU**, so run it in a throwaway container from the image (`--device /dev/dri
  --entrypoint sh`, then `tonality-ml --cache /c run subject photo.jpg out.png`). Beside it, run a loop that kills
  the container as soon as `journalctl -k --since <start>` shows `ring .* timeout`; otherwise the process waits
  forever on a lost device.
- **`CUBECL_DEBUG_LOG=/c/cubecl.log CUBECL_DEBUG_OPTION=profile-medium` times every kernel.** The `CUBECL_*`
  variables are honoured because `keep_tuning_in` applies them. There, all of BiRefNet's convolutions went to
  `conv_direct`, the only autotune candidate, at 0.4–0.6 s each at 1024², and longer further in. `--f32`,
  `CUBECL_WGPU_MAX_TASKS=1` (one dispatch per submission) and Mesa 26.2's RADV all reset at the same point: a single
  dispatch, not a batch, outlasts the watchdog.
- **A second problem showed only under profiling.** With `CUBECL_DEBUG_OPTION=debug-full`, `cubek-interpolate`
  0.3.0-pre.4 (still in 0.3.1) refused a shared-memory staged launch that asked for 6,303,750 bytes against a limit
  of 65,536. Its own check (`stage_window_bytes`) undercounts what the compiled kernel allocates. It wasn't what
  reset the GPU: patched to read in place, the reset stayed. It's worth reporting upstream if it appears again.

## The model masks (module `masks`)

`tonality-ml` chooses where the models run, with `--device` or `TONALITY_ML_DEVICE`. The default, `auto`, takes a
**discrete GPU**, and runs on the **CPU** anywhere else, through burn's portable Flex backend: SIMD on x86 and ARM,
on all cores, with no GPU driver involved. `gpu` and `cpu` force one or the other. On the CPU, it runs in f32 and
skips the warm-up, which only tunes and compiles GPU kernels.

Not every GPU is used, because a model's single convolution can hold a GPU longer than the operating system allows
one dispatch. On an AMD Renoir integrated GPU (Ryzen 7 5700U class, RADV, with Mesa 25.0 and 26.2 alike), BiRefNet's
convolutions at 1024² take 0.4–0.6 s each, and some much longer, until one outlasts amdgpu's 10 s gfx-ring timeout.
The kernel then resets the GPU, and every program using it, the renderer included, loses its work. Windows' default
watchdog (TDR) is 2 s. Raising the watchdog is a per-machine root setting, not a fix. lavapipe is no way out either:
Mesa 25.0 crashes in `libvulkan_lvp.so` on BiRefNet's first kernels, and Mesa 26.2 hadn't finished one subject mask
after 15 minutes on 12 cores.

The same machine on the CPU, with Flex, for a 2.7 MP JPEG with a long edge of 1024 (2026-12-02): faces under 1 s,
the subject in 39 s, parts in 1 s and depth in 3 s.

If `tonality-ml` crashes during a request (a signal or a panic, not the clean exit of an idle process), the worker
writes `<cache>/ml/gpu-failed` and starts it with `--device cpu` from then on. Deleting the file tries the GPU again.

## What is left, in order

1. **Tile the full-resolution develop.** Export develops the whole frame at once. A 45 MP frame in RGBA32F is 720 MB
   per texture, and the chain keeps several alive, so a GPU with 2–4 GB of its own memory, or an integrated one in a
   small machine, can run out. The whole-frame maps (local contrast, dehaze, masks) are already built at a fixed
   small size (`tonality_color::maps`), so the develop pass itself can run in tiles that read them. The detail
   filters (sharpening, noise reduction) need an overlap of their largest radius. The loupe already develops a tile
   this way (`crates/worker/src/lib.rs`, loupe), so the pattern exists. Test: a tiled export matches the whole-frame
   one bit for bit, as `a_tile_from_a_crop_matches_the_whole_image` checks for the lens.
2. **Keep compiled pipelines.** Each process compiles every pipeline at start-up, which takes seconds on lavapipe
   and on some mobile drivers. wgpu's `PipelineCache` (Vulkan) can be written to the state directory and read back
   on the next start.
3. **Size the editing proxy from the device.** The proxy's long edge is a constant. A phone or a software adapter
   could get a smaller one, and a fast GPU a larger one. Base it on the adapter's limits and a one-off timing at
   start-up, never on a vendor's name.
4. **Measure on real non-NVIDIA hardware**: an Intel integrated GPU on Linux (Mesa's ANV), a Mac (Metal), and
   Windows (Vulkan, then Direct3D 12). An AMD one is measured above, but its test suite and parity gate are still to
   run. On each, run the test suite and the parity gate, and add the results to the tables above.
5. **The browser's WebGPU.** The editor needs WebGPU for its own develop; without it, the editor falls back to the
   server's renders (`editor-smoke.mjs --fallback`). Which browsers ship WebGPU on which systems changes from release
   to release, so check it at the time, and keep the fallback working.
