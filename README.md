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

## Built on

[LibRaw](https://www.libraw.org) (CDDL-1.0, which builds on dcraw by Dave Coffin);
[vkdt](https://github.com/hanatos/vkdt) by Johannes Hanika (BSD-2-Clause) for the demosaic and highlight
reconstruction shaders; [wgpu and naga](https://wgpu.rs); [burn](https://burn.dev) for the model masks; the
[Adobe XMP Toolkit](https://github.com/adobe/xmp-toolkit-rs);
[ACES reference gamut compression](https://github.com/aces-aswf/aces-core); [OKLab](https://bottosson.github.io/posts/oklab/);
[Compact-ICC-Profiles](https://github.com/saucecontrol/Compact-ICC-Profiles) (CC0); SvelteKit, Tailwind CSS and
axum. Every other method is implemented from its published paper.

Licensed under Apache-2.0. See [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
