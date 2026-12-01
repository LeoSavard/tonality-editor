# Tonalité

A free, open-source raw developer. Physically based rendering on the GPU, edits kept as XMP sidecars beside your
photos, and the same shaders for the preview and the export.

- **Raw first, not raw only.** Every format LibRaw reads, plus JPEG, PNG and TIFF (HEIC in a locally built image).
- **Scene-referred and physically defined.** Linear Rec.2020 throughout; exposure in stops; Highlights, Shadows
  and Contrast act on light and keep its colour; nothing clamps before the tone map.
- **One renderer, two places.** WGSL shaders run in your browser (WebGPU) and on the machine (wgpu on Vulkan, Metal
  or Direct3D 12); a parity gate keeps them within ΔE2000 0.5 of each other.
- **Edits beside your photos** (`DSC_1234.NEF.xmp`), with a branching history, snapshots and presets. No catalogue.
- **No vendor lock-in.** No CUDA, no proprietary runtime: any GPU, or the CPU when there is none.

What it can and cannot do yet, against Lightroom: [docs/ASSESSMENT.md](docs/ASSESSMENT.md).

## Run it

One file, nothing to install:

```sh
./sidecar                          # edits ~/Pictures and opens the browser
./tonality serve ~/Photos --open    # any folders
```

Build that file, run it in a container, or serve it to other devices: [docs/INSTALL.md](docs/INSTALL.md).

## Develop

Everything builds and runs in a container: `./dev/bootstrap` once, then `./dev/run <command>`, and `./dev/serve`
for a local server (it prints its port). Start with [docs/HANDOFF.md](docs/HANDOFF.md); the code map is
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), the specification [docs/DESIGN.md](docs/DESIGN.md).

Clone with the LibRaw submodule (`git clone --recurse-submodules …`, or `git submodule update --init`).

## Built on

[LibRaw](https://www.libraw.org) (CDDL-1.0, which builds on dcraw by Dave Coffin);
[vkdt](https://github.com/hanatos/vkdt) by Johannes Hanika (BSD-2-Clause) for the demosaic and highlight
reconstruction shaders; [wgpu and naga](https://wgpu.rs); the [Adobe XMP Toolkit](https://github.com/adobe/xmp-toolkit-rs);
[ACES reference gamut compression](https://github.com/aces-aswf/aces-core); [OKLab](https://bottosson.github.io/posts/oklab/);
[Compact-ICC-Profiles](https://github.com/saucecontrol/Compact-ICC-Profiles) (CC0); SvelteKit, Tailwind CSS and
axum. Every other method is implemented from its published paper.

Licensed under Apache-2.0. See [NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
