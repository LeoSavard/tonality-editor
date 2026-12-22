<p align="center">
  <img src="docs/readme/banner.svg" alt="Tonalité, a free, open-source raw developer" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence: Apache-2.0" src="https://img.shields.io/badge/licence-Apache--2.0-8fb3e8?labelColor=444444"></a>
  <img alt="Version 0.1.2" src="https://img.shields.io/badge/version-0.1.2-8fb3e8?labelColor=444444">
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

Tonalité is a RAW photo editor that runs on your own computer or server and is used from a web browser. It
renders on the GPU, keeps your edits in small `.xmp` files beside your photos, and uses the same shaders for the
preview and the export, so what you see is what you get.

|   |   |
|---|---|
| **RAW first, not RAW only** | It opens every format LibRaw reads, plus JPEG, PNG and TIFF (and HEIC, if you build it in). It recognises a file by its content, not by its name. |
| **Physically based** | It works in linear light (Rec.2020) from start to finish. Exposure is in stops; Highlights, Shadows and Contrast change the light and keep its colour; nothing is clipped before the final tone map. |
| **One renderer, two places** | The same WGSL shaders run in your browser (WebGPU) and on the machine (wgpu, on Vulkan, Metal or Direct3D 12). A test keeps the two within ΔE2000 0.5 of each other. |
| **Edits beside your photos** | `DSC_1234.NEF.xmp` holds the edit, its branching history, snapshots and presets. There is no catalogue to keep. |
| **Any GPU, or none** | No CUDA and no proprietary runtime: it runs on any GPU, or on the CPU when there is none. |

How it compares with Lightroom, and what it can't do yet: [docs/ASSESSMENT.md](docs/ASSESSMENT.md).

## How it works

```mermaid
flowchart LR
  photos["Your photo folders<br/>RAW, JPEG, PNG, TIFF"] --> tonality
  browser["A web browser<br/>on any device"] <-->|"edits, previews"| tonality
  tonality["Tonalité<br/>reads, renders on the GPU"] --> xmp[".xmp sidecar<br/>beside each photo"]
  tonality --> exports["Exports<br/>JPEG or TIFF"]
```

Optional modules add look LUTs, soft proofing, virtual copies, film, uploads, Immich, model masks and depth
effects. Each one's inputs and outputs are shown in [docs/INSTALL.md](docs/INSTALL.md#the-modules).

## Install

To try it, download the single file from the [latest release](https://github.com/LeoSavard/tonality-editor/releases/latest)
and run it; there is nothing to install. It runs on Linux x86-64
([docs/INSTALL.md](docs/INSTALL.md#1-one-file) has the details):

```sh
./tonality                          # edits ~/Pictures and opens your browser
./tonality serve ~/Photos --open    # edits the folders you name
```

To keep it on a server, with the modules you want, use the installer. It needs Docker, and downloads a published
image where one matches your choices:

```sh
git clone --recurse-submodules https://github.com/LeoSavard/tonality-editor.git
cd tonality-editor
./install
```

[docs/INSTALL.md](docs/INSTALL.md) explains every way to install it, the installer's questions and options, what
each way needs, and how to reach it safely from other devices.

## Develop

Everything builds and runs in a container. Run `./dev/bootstrap` once, then `./dev/run <command>` for any command,
or `./dev/serve` for a local server (it prints its address). Start with [docs/HANDOFF.md](docs/HANDOFF.md), which
says where the work stands. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) maps the code,
[docs/DESIGN.md](docs/DESIGN.md) is the specification, and [docs/STYLE.md](docs/STYLE.md) is the style guide every
screen follows; [docs/UI.md](docs/UI.md) keeps what the web and the iPhone app share.

## Who made what

Tonalité is written and published by [LeoSavard](https://github.com/LeoSavard) on GitHub, at
[LeoSavard/tonality-editor](https://github.com/LeoSavard/tonality-editor). Every file says so in a line near its
top. The few files that hold someone else's work also name who first published it.

### Written for Tonalité

All of the following was written for this project; none of it was copied from another.

- **The design and the documents**: the develop pipeline, its order and its controls
  ([docs/DESIGN.md](docs/DESIGN.md)), and everything else in `docs/`, including the research notes, the style
  guide, the banner and the icons, with the icon's Munsell solid (`docs/icon/`: its Blender script, scene and first
  render).
- **The program**: the binary (`crates/tonality`), the web server (`crates/api`), the renderer and exporter
  (`crates/worker`, `crates/engine`).
- **RAW reading**: `crates/raw`, the layer over LibRaw, with lens corrections built from lensfun's published models
  and Adobe's DNG specification; and `crates/libraw-sys`, the bridge to LibRaw's C++.
- **Colour**: `crates/color` (white balance, camera matrices, tone curves, spectral upsampling, film stocks),
  `crates/color-wasm`, and `crates/camfit`, which measures each camera's own rendering from the JPEG inside its RAW
  files. The methods come from their published papers.
- **The sidecar format**: `crates/xmp`, with its branching history, snapshots and presets.
- **The shaders**: every WGSL file in `shaders/` except the seven ported from vkdt (below), with the tools that
  assemble them (`crates/shaders`) and generate their uniforms (`crates/uniform`, `crates/uniform-derive`).
- **Multi-frame tools**: `crates/merge` (alignment, HDR, panoramas, HDRIs, focus stacking), from the papers.
- **Model masks**: `crates/ml` (`tonality-ml`), the crates around each model in `crates/ml-models`, and the
  add-on system in `addons/`. The models themselves come from others (below).
- **Immich storage templates**: `crates/template` reads the format Immich uses to name its folders. None of
  Immich's code is used.
- **The web app**: everything in `web/`.
- **Tools and delivery**: `crates/devtools`, `tools/stocks`, the installer, `dev/`, `deploy/`, the Dockerfiles and
  the CI workflows.

### From others

| What | First published by, on GitHub | Licence | How Tonalité uses it |
|---|---|---|---|
| RCD demosaic and highlight reconstruction | [hanatos](https://github.com/hanatos/vkdt) (Johannes Hanika), in vkdt | BSD-2-Clause | Seven shaders ported to WGSL: `shaders/ingest/rcd_*.wgsl` and `hilite_*.wgsl`. The RCD method itself is by Luis Sanz Rodríguez ([LuisSR](https://github.com/LuisSR)); none of his code is used |
| LibRaw | [LibRaw](https://github.com/LibRaw/LibRaw) (LibRaw LLC, building on Dave Coffin's dcraw) | CDDL-1.0 | Included unchanged, in `third_party/libraw` |
| CIE colour-matching functions and illuminants | [colour-science](https://github.com/colour-science/colour) (the CIE's standard data) | BSD-3-Clause | Tables in `crates/color/src/spectral_data.rs` |
| ICC profiles | [saucecontrol](https://github.com/saucecontrol/Compact-ICC-Profiles) (Clinton Ingram) | CC0-1.0 | `assets/icc/`, unchanged |
| Inter typeface | [rsms](https://github.com/rsms/inter) (the Inter Project Authors) | OFL-1.1 | Inter Display Regular and Bold, `assets/fonts/`, unchanged: the titles a timeline's export draws |
| Gamut compression | [aces-aswf](https://github.com/aces-aswf/aces-core), in aces-core | Apache-2.0 | Its formulas, in `shaders/develop/gamut.wgsl` |
| OKLab | [Björn Ottosson](https://bottosson.github.io/posts/oklab/) | Published method | Its constants, in `shaders/common/color.wgsl` |
| YuNet face detector | [ShiqiYu](https://github.com/ShiqiYu), via [opencv/opencv_zoo](https://github.com/opencv/opencv_zoo) | MIT | Converted to Rust in `crates/ml-models/yunet` |
| BiRefNet (lite and HR-matting) | [ZhengPeng7](https://github.com/ZhengPeng7/BiRefNet) (Peng Zheng) | MIT | Converted to Rust in `crates/ml-models/birefnet`; the add-ons `subject-hr` and `subject-small` |
| MediaPipe selfie segmentation | [google-ai-edge](https://github.com/google-ai-edge/mediapipe) (Google) | Apache-2.0 | Converted to Rust in `crates/ml-models/multiclass` |
| Depth Anything V2 Small | [DepthAnything](https://github.com/DepthAnything/Depth-Anything-V2) | Apache-2.0 | Converted to Rust in `crates/ml-models/depth` |
| Depth Anything 3 Metric-Large | [ByteDance-Seed](https://github.com/ByteDance-Seed/Depth-Anything-3) | Apache-2.0 | The add-on `depth-da3`, downloaded by the server that builds it; not distributed |
| ViTMatte | [hustvl](https://github.com/hustvl/ViTMatte) (Hust Vision Lab) | MIT (code) | The add-on `matte-vitmatte`, downloaded by the server that builds it; not distributed |
| SAM 2.1 | [facebookresearch](https://github.com/facebookresearch/sam2) (Meta) | Apache-2.0 | The add-on `segment-sam21`, downloaded by the server that builds it; not distributed |
| Lens calibrations | [lensfun](https://github.com/lensfun/lensfun) | CC BY-SA 3.0 | Downloaded while running; never shipped |

Tonalité also uses many libraries and programs as they are, without copying their code: among them
[wgpu and naga](https://github.com/gfx-rs/wgpu), [burn and CubeCL](https://github.com/tracel-ai/burn), the
[Adobe XMP Toolkit](https://github.com/adobe/xmp-toolkit-rs), ExifTool, SvelteKit, Tailwind CSS and axum. They are
credited, with their licences, in [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Every
other method is implemented from its published paper.

A few files can't hold a line of text, or aren't Tonalité's to change: the ICC profiles and their licence, the
Inter typeface's licence, the Apache-2.0 licence text, `contract/phone/SOURCE` (one line `dev/peer` writes) and the phone's motion example beside it (`panorama-motion.csv`, copied as the phone writes it), the compiled `web/src/lib/color/sidecar_color.wasm`, the lock files, the JSON data files
(`web/package.json` names its author instead) and the LibRaw submodule.

## Licence

Apache-2.0. See [LICENSE](LICENSE), [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
