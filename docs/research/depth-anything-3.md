# Depth Anything 3 Metric-Large in Tonalité: conversion and measurements (2026-12-01)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The plan is the Claude Doc "Model modules built on demand": Depth Anything V2 Small stays built in; DA3 comes as a
module that each server builds for itself when asked. This note records steps 1 and 2 of it: whether the model
converts with Tonalité's own toolchain, and what it costs and gives. Everything ran as a throwaway on the scratch
drive (`/mnt/scratch/da3`); nothing here is in the build.

## Licences

From the repository and the model cards (ByteDance-Seed/Depth-Anything-3 at `3d835ec`, 2026-07-27):

| | Licence |
|---|---|
| The code (`LICENSE`, "Copyright 2025 The Depth Anything 3 Team") | Apache-2.0 |
| DA3-Small, DA3-Base, DA3Metric-Large, DA3Mono-Large | Apache-2.0 |
| DA3-Large, DA3-Giant (and their 1.1), DA3Nested-Giant-Large | CC BY-NC 4.0 |

The owner chose DA3Metric-Large (0.35 B parameters): relative depth, metric depth and a sky mask.

## Step 1: the conversion

1. **Export.** The model is a DINOv2 ViT-L backbone and a DPT head (`configs/da3metric-large.yaml`): no camera
   encoder or decoder. Built from the config and the checkpoint (`depth-anything/DA3METRIC-LARGE`,
   `model.safetensors`, keys through the repository's own `convert_general_state_dict`): no missing or unexpected
   weights. A wrapper takes one picture, (1, 3, 504, 504), ImageNet-normalised, and returns the head's `depth`
   (after its `exp`) and `sky` (after its `relu`), both (1, 1, 504, 504). Exported by `torch.onnx.export` (opset
   17, the TorchScript exporter), torch 2.7.1 on the CPU. The sky post-processing the repository applies
   (`_process_mono_sky_estimation`: sky set to the 99th percentile of the rest) is left out of the graph, to be done
   in Tonalité.
2. **Simplified** by onnxsim 0.7.3 at the fixed input, as the Dockerfile does for V2: identical outputs to the raw
   export. 873 nodes, 20 operator types (Reshape, Mul, Gemm, Add, Transpose, Gather, LayerNormalization, MatMul,
   Conv, Softmax, Div, Erf, Relu, Resize, Slice, ConvTranspose, Squeeze, Unsqueeze, Concat, Exp). 1.34 GB.
3. **burn-onnx 0.22.0-pre.4** (the version `tonality-ml` pins) generated its Rust and weights without complaint;
   it compiled and ran on Vulkan.
4. **Burn against onnxruntime**, the same smooth synthetic input:

| | Depth: max difference / range | Depth: correlation | Sky: max difference / range |
|---|---|---|---|
| f32 | 0.001 % | 1.000000 | 0.005 % |
| f16, weights cast as `tonality-ml` does (all but LayerNorm) | 1.1 % (mean 0.6 % of the value) | 0.9906 | 6 % (mean ~0) |

## Step 2: cost on the RTX A4000

| | V2 Small (built in) | DA3Metric-Large |
|---|---|---|
| Weights | 99 MB | 1.34 GB |
| Load | — | 1.4 s (f16), 2.1 s (f32) |
| First run (burn compiles and tunes its kernels) | — | 57 s (f32), 64 s (f16) |
| Each run after | — | 1.95 s (f32), 0.59 s (f16) |
| GPU memory at peak, f16 | — | 3.2 GB above idle |

The first run's minute is what `tonality-ml`'s kernel cache keeps for the next start.

## Step 2: what it gives, on three of the owner's photos

Looked at locally only (the photos stay off the repository and off Claude Docs). Both models at their square
input, stretched; nearness shown white.

- **Waterfall and forest, Sony ZV-1, 24 mm equivalent.** DA3 separates the foliage much more finely; V2's layers
  are blotchy and its treeline jagged. DA3's sky mask follows the treeline cleanly (20 % of the frame). Depth from
  4.4 m (5th percentile) to 24.6 m (95th), median 11 m.
- **A child at a table, Nikon D5, 85 mm.** The same layout from both; DA3 a little crisper on the hand and spoon.
  Median 1.78 m (5th percentile 0.93 m), as an 85 mm portrait across a table would be. The sky mask speckles on a
  bright window: the one weak spot seen.
- **Wet rocks close up, Fujifilm X100F, 23 mm (35 mm equivalent).** Smooth layouts from both; 0.46 m to 1.53 m.

**Metres.** The repository's rule is metres = focal length in pixels × output / 300, the focal length the average
of fx and fy. At the 504² input of a 3:2 frame, from the 35 mm-equivalent focal length f: fx = f / 36 × 504,
fy = f / 24 × 504, so the average is about 17.5 f. The three photos' scales came out plausible from that alone.

## What this settles, and what it leaves

Settled: DA3Metric-Large runs in Tonalité's own toolchain, unchanged, at 0.6 s a photo on this GPU in f16, with
metric depth that looks right from the EXIF alone. Left for the module (steps 3-6): the build recipe and
`./install --module`, the module mechanism in the core, sky handling (mask threshold and the far value), the
lens blur and haze in metres, and an A/B for the owner. A picture's aspect ratio: the export is square (stretched,
as V2 is fed); DA3 itself takes any multiple of 14, so a 3:2 export (e.g. 672 × 448) may do better on geometry and
is worth a look when the recipe is written.
