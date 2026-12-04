# Portability — rendering without an NVIDIA card

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Tonalité renders on the GPU through wgpu: Vulkan, Metal or Direct3D 12 on the server, WebGPU in the browser. No
CUDA, no vendor runtime, no optional GPU feature. Mesa's software Vulkan (lavapipe) counts as an adapter, so a
machine with no GPU at all still renders the same pixels, more slowly. This page is what was measured, what the
code does about it, and what is left.

## What the code does

| Concern | Where | What it does |
|---|---|---|
| Backends | `crates/engine/src/lib.rs`, `Gpu::new_headless` | Vulkan, Metal, Direct3D 12. D3D12 is enabled but **untested** (no Windows machine in CI). |
| Adapter choice | same | `PowerPreference::HighPerformance`: a discrete GPU before an integrated one; lavapipe when nothing else exists. |
| Features | same, and `web/src/lib/gpu/develop.ts` | None requested. Every shader is core WGSL. |
| Limits | same | Asks for 16384-px textures, 8 storage textures per stage and a 4 GB buffer, each clamped to what the adapter offers. The browser asks for the adapter's own texture and buffer limits. |
| Telling the user | `crates/worker/src/lib.rs` `capabilities`, the editor | `/api/capabilities` reports `adapter: { name, backend, software }`; the server log warns on a software adapter, and the editor shows a dismissible note. |
| Without any adapter | worker start-up | The worker falls back to LibRaw on the CPU for decoding and the editor hides what needs the server's GPU (`gpu: false`). |

## Measured (2026-11-10)

Host: Intel Xeon E5-2697 v2 (12 threads, 2013, **no AVX2**), RTX-class NVIDIA card; lavapipe is Mesa's llvmpipe
(LLVM 19, 256-bit). Nikon D5, 20.8 MP, `tonality-dev ingest` (the server's GPU ingest + develop).

| | GPU | lavapipe | ratio |
|---|---|---|---|
| Proxy, 1600 px long edge | 0.15 s | 2.1 s | ×14 |
| Proxy, 4000 px | 0.50 s | 2.35 s | ×5 |
| Full resolution, 5584 px | 0.59 s | 2.4–3.3 s | ×4–6 |
| First open in the editor (server log, includes the file read) | — | 3.6 s | |
| Whole test suite (`TONALITY_GPU=none ./dev/run cargo test --workspace`) | passes | passes, no GPU test skipped | |

Run them again with `./dev/run sh dev/bench-ingest` and `TONALITY_GPU=none ./dev/run sh dev/bench-ingest`. The small
proxy is slower in proportion because lavapipe's fixed costs (dispatch, readback) dominate it.

## Measured (2026-12-02): an AMD integrated GPU

Host: a Beelink mini PC, AMD Ryzen "Lucienne" (Zen 2, 12 threads) with its Radeon Vega iGPU (RADV RENOIR), 12 GB
shared, Fedora Server 45 (kernel 7.3), rootless Podman. The image's Mesa is Debian 13's 25.0.7.

| | iGPU (RADV) | lavapipe | ratio |
|---|---|---|---|
| First proxy of a Nikon D5 NEF (server log, file read included) | 1.0 s | 3.5 s | ×3.5 |
| The same photo's thumbnail | identical | identical | |

The renderer needs nothing from the host but `/dev/dri` (`./install --set gpu=dri`). The model masks are another
matter: see "The model masks" below.

How the masks' failure was found, for the next GPU that misbehaves:
- `journalctl -k` names the guilty process: `amdgpu …: ring gfx timeout … Process tonality-ml`. The dying process
  says `The CS has been cancelled because the context is lost`, then wgpu panics on an invalid map buffer.
- Each attempt can reset the GPU, so run it in a throwaway container from the image (`--device /dev/dri
  --entrypoint sh`, `tonality-ml --cache /c run subject photo.jpg out.png`) with a loop beside it that kills the
  container as soon as `journalctl -k --since <start>` shows `ring .* timeout`; otherwise the process waits forever
  on a lost device.
- `CUBECL_DEBUG_LOG=/c/cubecl.log CUBECL_DEBUG_OPTION=profile-medium` times every kernel (with the CUBECL_*
  variables honoured: `keep_tuning_in` applies them). There, BiRefNet's convolutions all went to `conv_direct`,
  the only autotune candidate, at 0.4–0.6 s each at 1024² and longer further in. `--f32`,
  `CUBECL_WGPU_MAX_TASKS=1` (one dispatch per submission) and Mesa 26.2's RADV all reset at the same point:
  a single dispatch, not a batch, outlasts the watchdog.
- With `CUBECL_DEBUG_OPTION=debug-full`, `cubek-interpolate` 0.3.0-pre.4 (still in 0.3.1) also refused a
  shared-memory staged launch that asked for 6,303,750 bytes of a 65,536-byte limit: its own check
  (`stage_window_bytes`) undercounts what the compiled kernel allocates. It was not what reset the GPU (patched
  to read in place, the reset stayed), and it showed only under profiling; worth reporting upstream if it
  appears again.

## The model masks (module `masks`)

`tonality-ml` chooses where the models run (`--device`, or `TONALITY_ML_DEVICE`): `auto`, the default, takes a
**discrete GPU** and runs on the **CPU** anywhere else, through burn's portable Flex backend (SIMD on x86 and
ARM, all cores, no GPU driver involved). `gpu` and `cpu` force one or the other. On the CPU it runs in f32 and
skips the warm-up, which only tunes and compiles GPU kernels.

Why not every GPU: a model's single convolution can hold a GPU longer than the operating system allows one
dispatch. Measured on an AMD Renoir iGPU (Ryzen 7 5700U class, RADV, Mesa 25.0 and 26.2 alike): BiRefNet's
convolutions at 1024² take 0.4–0.6 s each there and some much longer, until one outlasts amdgpu's 10 s
gfx-ring timeout; the kernel resets the GPU, and every program using it (the renderer included) loses its work.
Windows' default watchdog (TDR) is 2 s. Raising the watchdog is a per-machine root setting, not a fix. Mesa's
lavapipe is no way out either: Mesa 25.0 segfaults in `libvulkan_lvp.so` on BiRefNet's first kernels, and Mesa
26.2 had not finished one subject mask after 15 minutes on 12 cores.

The same machine, on the CPU (Flex, 2026-12-02, a 2.7 MP JPEG, long edge 1024): faces under 1 s, subject 39 s,
parts 1 s, depth 3 s.

If `tonality-ml` crashes during a request (a signal, or a panic: not the clean exit of an idle process), the
worker writes `<cache>/ml/gpu-failed` and starts it with `--device cpu` from then on; deleting the file tries
the GPU again.

## What is left, in order

1. **Tile the full-resolution develop.** Export develops the whole frame at once: a 45 MP frame in RGBA32F is
   720 MB per texture, and the chain keeps several alive. A GPU with 2–4 GB of its own memory, or an integrated
   one in a small machine, can run out. The whole-frame maps (local contrast, dehaze, masks) are already built
   at a fixed small size (`tonality_color::maps`), so the develop pass itself can run in tiles that read them;
   the detail filters (sharpen, denoise) need an overlap of their largest radius. The loupe already develops a
   tile this way (`crates/worker/src/lib.rs`, loupe), so the pattern exists. Test: a tiled export matches the
   whole-frame one bit for bit, as `a_tile_from_a_crop_matches_the_whole_image` does for the lens.
2. **Keep compiled pipelines.** Each process compiles every pipeline at start-up; on lavapipe and on some
   mobile drivers that is seconds. wgpu's `PipelineCache` (Vulkan) can be written to the state directory and
   read back on the next start.
3. **Size the editing proxy from the device.** The proxy's long edge is a constant; a phone or a software
   adapter could get a smaller one, a fast GPU a larger one. Base it on the adapter's limits and a one-off
   timing at start-up, never on a vendor name.
4. **Measure on real non-NVIDIA hardware**: an Intel integrated GPU on Linux (Mesa's ANV), a Mac (Metal), and
   Windows (Vulkan, then D3D12). An AMD one is measured above; its test suite and parity gate are still to run. Run the test suite and the parity gate on each; add the results
   to the table above.
5. **The browser's WebGPU.** The editor needs WebGPU for its own develop; without it, it falls back to the
   server's renders (`editor-smoke.mjs --fallback`). Which browsers ship WebGPU on which systems changes
   release by release: check it at the time, and keep the fallback working.
