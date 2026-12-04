# Tonalité against Lightroom Classic — where it stands (2026-11-10)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The question: how close is Tonalité to being a free, open alternative to Lightroom for editing and rendering raw
files, on features and on how it gets them. Every row below was checked against this copy's code; "smoke"
means an end-to-end browser test in `web/scripts/` exercised it against a running server this week.

## How Tonalité does it — where the method is sounder

- **Scene-referred light end to end.** The working space is linear Rec.2020; exposure is a gain in stops; the
  tone map comes last. Nothing clamps before the tone map, so a highlight pushed past white is still there to
  bring back (DESIGN.md §7). Lightroom's process is also scene-referred internally, but closed; here every
  stage is documented and testable.
- **Controls defined physically.** Highlights, Shadows and Contrast act on luminance in stops from middle grey
  and keep colour ratios, as dimming real light does (§7, "Light, per pixel"). Bringing Highlights down separates
  illumination from reflectance (Retinex; Durand & Dorsey), so a region is darkened without being flattened.
  White balance runs in camera space from the camera's own matrices; DNG camera profiles are applied from the
  public specification when the file carries one (`crates/color/src/dcp.rs`).
- **One renderer, two places.** The same WGSL runs in the browser (WebGPU) and on the server (wgpu), and a
  gate holds them to mean ΔE2000 ≤ 0.5, p99 ≤ 2 (`tonality-dev parity`; 25 cases pass). What you see while
  editing is what exports.
- **Open edit storage.** Edits live in XMP sidecars beside the photos, with the full branching history
  (`crates/xmp`). No catalogue file to lose or migrate.
- **Methods from papers, not from other programs.** RCD-style demosaic and highlight reconstruction ported
  from vkdt (BSD-2); guided filter (He et al.), dehaze (dark channel), LSD line detection for Upright, auto white
  balance (grey-world, shades-of-grey, grey-edge) — each implemented from the published paper (`NOTICE`).
- **No vendor lock-in at any level**: no CUDA, no proprietary runtime; runs on any Vulkan/Metal/D3D12 GPU or on
  the CPU through lavapipe (PORTABILITY.md).

## At parity or close

| Lightroom | Tonalité | Checked |
|---|---|---|
| Basic: WB, exposure, contrast, highlights, shadows, whites, blacks | Yes; Highlights down keeps a region's detail | smoke |
| Presence: texture, clarity, dehaze, saturation | Yes (vibrance: no separate control) | code; parity cases `local`, `dehaze` |
| Tone curve | Point curve | smoke |
| HSL / colour mixer | 8 bands × hue, saturation, luminance | smoke |
| Colour grading | Shadows / midtones / highlights / global wheels, blending, balance | parity `grading` |
| Black & white | Spectral film responses and colour filters, light source | smoke |
| Grain | Yes, mono and colour | parity |
| Detail: sharpening, noise reduction | Wavelet denoise, Richardson–Lucy sharpening | smoke |
| Lens corrections | Profile from the file, else lensfun; distortion, CA, vignetting; defringe | smoke, `defringe-smoke` |
| Crop, straighten, Upright | Yes, Upright from detected lines | smoke (crop); code (Upright) |
| Masks | Linear and radial gradients, colour range, brush (add/subtract), feathered edges; per mask: exposure, WB, contrast, saturation, curve, mixer | code; `gradient`/`color-range` smokes need suitable photos |
| Healing, clone, red eye | Yes | `retouch-smoke` |
| History, snapshots, virtual copies | Branching history, snapshots; no virtual copies (dropped from the core) | smoke |
| Presets, copy/paste, sync | Yes | `presets-smoke` |
| Auto | Auto WB and tone from the picture's statistics | code |
| Export | JPEG, 16-bit TIFF; sRGB, Display P3, Rec.2020 | `export-smoke` |
| Camera profiles | DNG/DCP profiles from the file; no shipped camera-matching profiles | code |

## Missing for a Lightroom user

1. **A library.** Lightroom's catalogue: keywords, ratings and flags, collections, search, filters, map, faces.
   Tonalité browses folders and lists recent photos. The original project delegated this to Immich; the core has
   nothing. The XMP sidecars are the natural place for ratings and keywords (`xmp:Rating`, `dc:subject`), which
   other programs read too.
2. **AI masks** (subject, sky, people, objects) and **AI denoise**. The original had model masks through burn on
   Vulkan; the core dropped them (docs/MODULES.md). Any return must stay on Vulkan/wgpu, with openly licensed
   weights.
3. **HDR and panorama merge.** In the original, not the core.
4. **Camera-matching profiles** ("Camera Standard", "Camera Portrait"…). Adobe's profiles cannot be shipped;
   building them means measuring each camera against its own JPEGs — possible from scratch, and in keeping with
   the project's data-first approach, but a project of its own.
5. **Print, soft proofing, slideshow, book, web modules.** Soft proofing was in the original, not the core.
6. **Tethered capture, mobile sync.** Not present. The single binary and the browser-alone design
   (SERVERLESS.md) cover the "no install" half; sync between devices is not designed.
7. **Vibrance**, **lens blur**, **point colour**, **content-aware remove** — not present.

## The two hard problems

- **Licensing.** Everything here must stay publishable under Apache-2.0. Allowed sources are listed in
  CLAUDE.md; the GPL/AGPL raw editors (darktable, RawTherapee) are off limits even as references for code.
  This is why so much is built from papers and from public specifications — slower, but clean. LibRaw is used
  under CDDL-1.0 and stays in its own crate.
- **Highlights: what the eye wants against what the arithmetic gives.** Traced on real photos (HANDOFF.md,
  "Waiting on the owner"): (1) bringing Highlights down quartered a bright region's own texture — it now works by
  region; (2) a clipped area turned flat light grey, because the reconstruction's colour was faded to neutral
  and the fill gave up while one channel was still measured — the fade is gone and the fill models a clip as its
  rim's colour plus source light (DESIGN.md §7, "Clipped highlights keep their colour"); what is inside a clip
  remains an estimate; (3) a blown sun came out magenta on a Nikon D7000 because a channel saturating early
  went undetected — fixed.

## Verdict

As a raw *developer* — the Develop module — Tonalité is close: the controls a Lightroom user reaches for are
there, mostly built on more transparent and physically defined methods, with a measurable guarantee that the
preview is the export. As a Lightroom *replacement* it is not: there is no library, no AI masking or denoise in
the core, and no merges. The shortest path to "a Lightroom user could switch" is, in order: ratings, flags and
keywords in the XMP plus a filterable grid; the clipped-highlight decision; AI masks on wgpu; then the merges.
