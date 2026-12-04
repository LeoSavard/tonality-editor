<p align="center">
  <img src="docs/readme/banner.svg" alt="Tonalité, a free, open-source raw developer" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence: Apache-2.0" src="https://img.shields.io/badge/licence-Apache--2.0-8fb3e8?labelColor=444444"></a>
  <img alt="Version 0.1.1" src="https://img.shields.io/badge/version-0.1.1-8fb3e8?labelColor=444444">
  <img alt="Renders with WebGPU and wgpu" src="https://img.shields.io/badge/renders%20with-WebGPU%20%C2%B7%20wgpu-c8c8c8?labelColor=444444">
  <img alt="Rust and Svelte" src="https://img.shields.io/badge/built%20in-Rust%20%C2%B7%20Svelte-c8c8c8?labelColor=444444">
</p>

<p align="center">
  <a href="docs/INSTALL.md"><b>Install</b></a> ·
  <a href="docs/ASSESSMENT.md"><b>What it can do</b></a> ·
  <a href="docs/DESIGN.md"><b>Design</b></a> ·
  <a href="docs/STYLE.md"><b>Style guide</b></a> ·
  <a href="docs/HANDOFF.md"><b>Where the work stands</b></a>
</p>

---

Physically based rendering on the GPU, edits kept as XMP sidecars beside your photos, and the same shaders for the
preview and the export.

|   |   |
|---|---|
| **Raw first, not raw only** | Every format LibRaw reads, plus JPEG, PNG and TIFF (HEIC in a locally built image). A file is read by its content, not its name. |
| **Scene-referred, physically defined** | Linear Rec.2020 throughout; exposure in stops; Highlights, Shadows and Contrast act on light and keep its colour; nothing clamps before the tone map. |
| **One renderer, two places** | WGSL shaders run in your browser (WebGPU) and on the machine (wgpu on Vulkan, Metal or Direct3D 12); a parity gate keeps them within ΔE2000 0.5 of each other. |
| **Edits beside your photos** | `DSC_1234.NEF.xmp`, with a branching history, snapshots and presets. No catalogue. |
| **No vendor lock-in** | No CUDA, no proprietary runtime: any GPU, or the CPU when there is none. The model masks run on a discrete GPU, or on the CPU anywhere else. |

What it can and cannot do yet, against Lightroom: [docs/ASSESSMENT.md](docs/ASSESSMENT.md).

## Run it

One file, nothing to install:

```sh
./tonality                          # edits ~/Pictures and opens the browser
./tonality serve ~/Photos --open    # any folders
```

Or in a container, with the modules you choose (look LUTs, soft proofing, virtual copies, film, uploads, Immich, model masks,
depth effects):

```sh
git clone --recurse-submodules https://github.com/LeoSavard/tonality-editor.git
cd tonality-editor && ./install
```

Building the file yourself, the installer's questions, rootless Podman, and serving other devices:
[docs/INSTALL.md](docs/INSTALL.md).

## Develop

Everything builds and runs in a container: `./dev/bootstrap` once, then `./dev/run <command>`, and `./dev/serve`
for a local server (it prints its port). Start with [docs/HANDOFF.md](docs/HANDOFF.md); the code map is
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), the specification [docs/DESIGN.md](docs/DESIGN.md), and every screen
follows [docs/STYLE.md](docs/STYLE.md).

Clone with the LibRaw submodule (`git clone --recurse-submodules …`, or `git submodule update --init`).

## Who made what

Tonalité was originally published by GitHub user [LeoSavard](https://github.com/LeoSavard), in
[LeoSavard/tonality-editor](https://github.com/LeoSavard/tonality-editor). Every file in this repository says so in
a line near its top; a file that holds someone else's work also names the GitHub account that originally published
that work. `npm test` (`web/scripts/attribution.test.mjs`) fails on a file without the line.

### Original to this project

Published by GitHub user LeoSavard; nothing in these was copied from another project.

- **The design**: the scene-referred develop pipeline, its order and its controls, as specified in
  [docs/DESIGN.md](docs/DESIGN.md), and every other document in `docs/`, including the research notes, the style
  guide, the banner and the icons.
- **The program**: `crates/tonality` (the one binary), `crates/api` (HTTP, folders, XMP sidecars, export jobs),
  `crates/worker` (decoding, proxies, GPU rendering, export), `crates/engine` (the headless wgpu device, ingest,
  detail and develop passes).
- **RAW reading**: `crates/raw` (the safe API over LibRaw: metadata, camera colour, linear proxies, lens corrections
  from lensfun's documented models and Adobe's DNG specification) and `crates/libraw-sys`'s C shim, FFI and build
  script. LibRaw itself is not ours (below).
- **Colour**: `crates/color` (white balance, camera matrices, Krystek's Planckian locus, tone curves, Jakob and
  Hanika's spectral upsampling, film stocks, uniform packing) and `crates/color-wasm`, all implemented from the
  published papers; `crates/camfit` (fitting each camera's own rendering from the JPEG it embeds).
- **The sidecar format**: `crates/xmp`, the `sc:Sidecar` schema, its branching history, snapshots and presets.
- **The shaders**: every WGSL file in `shaders/` except the seven vkdt ports named below: develop, tone, gamut
  compression (from the ACES formulas), detail (à-trous denoise and Richardson–Lucy, from the papers), lens, guided
  filter, haze, depth, pyramids, the entry points, and the uniform declarations `crates/uniform` and
  `crates/uniform-derive` generate; `crates/shaders` composes them.
- **Multi-frame work**: `crates/merge` (alignment, HDR merge, panoramas, HDRIs, focus stacks, from the papers).
- **Model masks**: `crates/ml` (`tonality-ml`: the runtime, the masks, the GPU memory plan), the `crates/ml-models`
  crates and build scripts around each graph, and the add-on system in `addons/` (recipes, export and checking
  scripts). The models themselves are not ours (below).
- **Storage templates**: `crates/template`, which reads Immich's storage-template *format*; none of Immich's code.
- **The web app**: everything in `web/` (the editor, the design kit, the modules, developing in the browser alone with
  WebGPU, the glossary, the smoke, parity and crawl scripts), and the TypeScript ts-rs generates from our own types.
- **Tools and delivery**: `crates/devtools` (the parity harness), `tools/stocks` (tracing film datasheets; no maker's
  data is included), `./install`, `dev/`, `deploy/`, the Dockerfiles and the CI workflows.

### From others

Each of these files names its original publisher in its header, beside the line for this project.

| What | Originally published by (GitHub) | Licence | Where, and how it is used |
|---|---|---|---|
| RCD demosaic and highlight reconstruction shaders | [hanatos](https://github.com/hanatos/vkdt) (Johannes Hanika), vkdt | BSD-2-Clause | Ported GLSL → WGSL: `shaders/ingest/rcd_*.wgsl`, `hilite_*.wgsl`. The RCD method is Luis Sanz Rodríguez's ([LuisSR](https://github.com/LuisSR)); none of his GPL code is used |
| LibRaw | [LibRaw](https://github.com/LibRaw/LibRaw) (LibRaw LLC; builds on dcraw by Dave Coffin) | CDDL-1.0 | Unmodified, as the submodule `third_party/libraw`; also its own Markesteijn X-Trans demosaic for exports |
| CIE colour-matching functions, D65, daylight basis | [colour-science](https://github.com/colour-science/colour) (the CIE's standard data) | BSD-3-Clause | Tables in `crates/color/src/spectral_data.rs` |
| ICC profiles | [saucecontrol](https://github.com/saucecontrol/Compact-ICC-Profiles) (Clinton Ingram), Compact-ICC-Profiles | CC0-1.0 | `assets/icc/*.icc`, unmodified |
| Gamut compression formulas and constants | [aces-aswf](https://github.com/aces-aswf/aces-core), aces-core | Apache-2.0 | Implemented in `shaders/develop/gamut.wgsl` |
| OKLab constants | [bottosson](https://bottosson.github.io/posts/oklab/) (Björn Ottosson) | Published method | `shaders/common/color.wgsl` |
| YuNet face detector | [ShiqiYu](https://github.com/ShiqiYu), via [opencv/opencv_zoo](https://github.com/opencv/opencv_zoo) | MIT | Graph generated into `crates/ml-models/yunet/src/model.rs` |
| BiRefNet (lite, HR-matting) | [ZhengPeng7](https://github.com/ZhengPeng7/BiRefNet) (Peng Zheng) | MIT | Graph generated into `crates/ml-models/birefnet/src/model.rs`; add-ons `subject-hr`, `subject-small` |
| MediaPipe multi-class selfie segmentation | [google-ai-edge](https://github.com/google-ai-edge/mediapipe) (Google) | Apache-2.0 | Graph generated into `crates/ml-models/multiclass/src/model.rs` |
| Depth Anything V2 Small | [DepthAnything](https://github.com/DepthAnything/Depth-Anything-V2) | Apache-2.0 | Graph generated into `crates/ml-models/depth/src/model.rs` |
| Depth Anything 3 Metric-Large | [ByteDance-Seed](https://github.com/ByteDance-Seed/Depth-Anything-3) | Apache-2.0 | Add-on `depth-da3`, fetched by the server that builds it; not distributed |
| ViTMatte | [hustvl](https://github.com/hustvl/ViTMatte) (Hust Vision Lab) | MIT (code) | Add-on `matte-vitmatte`, fetched by the server that builds it; not distributed |
| Lens calibrations | [lensfun](https://github.com/lensfun/lensfun) | CC BY-SA 3.0 | Downloaded at run time; never shipped |

Used unmodified as libraries or programs, not copied: [wgpu and naga](https://github.com/gfx-rs/wgpu),
[burn and CubeCL](https://github.com/tracel-ai/burn), the [Adobe XMP Toolkit](https://github.com/adobe/xmp-toolkit-rs),
ExifTool, SvelteKit, Tailwind CSS, axum, ts-rs, Temml and every other crate and npm package; their credits and
licences are in [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Every other method is
implemented from its published paper.

**Files without the line**, because they can't hold a comment or aren't ours to change: the ICC profiles and their
`LICENSE`, `LICENSE` (the Apache-2.0 text), the compiled `web/src/lib/color/sidecar_color.wasm`, the lock files
`Cargo.lock` and `web/package-lock.json`, JSON data (`web/package.json` names its author instead), and the LibRaw
submodule.

Licensed under Apache-2.0. See [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in
[tonality-editor](https://github.com/LeoSavard/tonality-editor).*
