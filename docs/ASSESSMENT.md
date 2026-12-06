# Tonalité against Lightroom Classic — where it stands (2026-12-05)

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

How close is Tonalité to being a free, open alternative to Lightroom for developing RAW files, both in what it can
do and in how it does it? Each row below names how it was checked. "Smoke" means an end-to-end browser test in
`web/scripts/` that the release check runs against a fresh server. A module named in a row is one you choose when
installing (INSTALL.md, "The modules").

## Where Tonalité's method is sounder

- **Scene-referred light from start to finish.** The working space is linear Rec.2020, exposure is a gain in
  stops, and the tone map comes last. Nothing is clipped before the tone map, so a highlight pushed past white can
  still be brought back (DESIGN.md §7). Lightroom's process is also scene-referred inside, but closed; here every
  stage is documented and tested.
- **Controls defined physically.** Highlights, Shadows and Contrast change luminance in stops from middle grey and
  keep the colour ratios, as dimming real light does (§7, "Light, per pixel"). Bringing Highlights down separates
  the light falling on a scene from its surfaces (Retinex; Durand and Dorsey), so a region is darkened without
  being flattened. White balance works in the camera's own space, from its own matrices, and a DNG camera profile
  in the file is applied from the public specification (`crates/color/src/dcp.rs`).
- **One renderer, two places.** The same WGSL runs in the browser (WebGPU) and on the server (wgpu). A test holds
  the two to a mean ΔE2000 of 0.5 at most and a 99th percentile of 2 (`tonality-dev parity`; 43 cases at the last
  full run, 2026-11-30). What you see while editing is what you export.
- **Edits stored in the open.** Each edit lives in an XMP sidecar beside its photo, with its whole branching
  history (`crates/xmp`). There is no catalogue file to lose or migrate.
- **Methods from papers, not from other programs.** The RCD demosaic and the highlight reconstruction are ported
  from vkdt (BSD-2-Clause). The guided filter (He et al.), dehaze (dark channel), the line detection behind
  Upright (LSD) and auto white balance (grey-world, shades-of-grey, grey-edge) are each built from the published
  paper (README.md, "Who made what").
- **No vendor lock-in.** No CUDA and no proprietary runtime: it runs on any Vulkan, Metal or Direct3D 12 GPU, or on
  the CPU through Mesa's software Vulkan driver (PORTABILITY.md). The model masks run on the GPU, or on the CPU
  where the GPU has no room.

## At parity or close

| Lightroom | Tonalité | Checked by |
|---|---|---|
| Basic: white balance, exposure, contrast, highlights, shadows, whites, blacks | Yes; bringing Highlights down keeps a region's detail | smoke |
| Presence: texture, clarity, dehaze, vibrance, saturation | Yes | code; parity cases `local`, `dehaze` |
| Tone curve | Point curve | smoke |
| HSL / colour mixer | 8 bands × hue, saturation and luminance | smoke |
| Colour grading | Shadow, midtone, highlight and global wheels, with blending and balance | parity case `grading` |
| Black and white | Spectral film responses, colour filters and the light source | smoke |
| Grain | Mono and colour | parity |
| Detail: sharpening, noise reduction | Wavelet denoise, Richardson–Lucy sharpening | smoke |
| Lens corrections | The file's own profile, else lensfun's; distortion, chromatic aberration, vignetting; defringe | smoke, `defringe-smoke` |
| Crop, straighten, Upright | Yes, Upright from detected lines | smoke (crop), `upright-smoke` |
| Masks | Linear and radial gradients, colour range, brush (add and subtract), feathered edges. Each mask has its own exposure, white balance, contrast, saturation, curve and mixer | `gradient-smoke`, `color-range-smoke` |
| AI masks: subject, sky, people | Subject, sky, skin, hair, clothes and depth, from four openly licensed models (module `masks`) | `models-smoke`, `mask-edges-smoke` |
| Lens blur | Lens blur and haze by distance, from the depth model (module `depth`) | `depth-edges` |
| Healing, clone, red eye | Yes | `retouch-smoke` |
| History, snapshots, virtual copies | Branching history and snapshots; virtual copies with the module `copies` | `snapshots-smoke`, `copies-smoke` |
| Presets, copy and paste, sync | Yes | `presets-smoke` |
| Auto | White balance and tone from the picture's statistics | code |
| Camera profiles | DNG and DCP profiles from the file. **Match the camera** fits a photo's look to the JPEG its camera embedded | code; `docs/research/match-camera.md` |
| Creative profiles | `.cube` LUTs as a look after develop (module `luts`) | `lut-smoke` |
| Soft proofing | A printer profile's proof with a gamut warning (module `proof`) | `proof-smoke` |
| Export | JPEG and 16-bit TIFF, in sRGB, Display P3 or Rec.2020 | `export-smoke` |

Beyond Lightroom: the module `film` converts negatives, renders black-and-white and colour film stocks imported
from their datasheets, and imitates cyanotype and tintype (`negative-smoke`, `stocks-smoke`, `film-smoke`).

## Missing for a Lightroom user

1. **A library.** Lightroom's catalogue has keywords, ratings and flags, collections, search, filters, a map and
   faces. Tonalité browses folders and lists recent photos; with the module `immich`, Immich serves as the
   library. Ratings and keywords belong in the XMP sidecars (`xmp:Rating`, `dc:subject`), where other programs
   read them too (ROADMAP.md).
2. **AI denoise.** Not present. A model for it would have to run on wgpu, like the masks, with openly licensed
   weights.
3. **HDR and panorama merges in the editor.** `crates/merge` builds HDRs, panoramas, HDRIs and focus stacks as
   developer tools (`tonality-dev hdr`, `pano`, `hdri`, `stack`); the editor doesn't offer them yet.
4. **Named camera profiles** ("Camera Standard", "Camera Portrait" and so on). Adobe's can't be shipped. Match the
   camera covers one photo at a time; `crates/camfit` measures a camera's own rendering from many photos, but no
   named profile is built from it yet.
5. **Print, slideshow, book and web modules.** Not present.
6. **Tethered capture and mobile sync.** Not present. The single file and the browser-alone design (SERVERLESS.md)
   cover running without an install; syncing between devices isn't designed.
7. **Point colour and content-aware remove.** Not present.

## The two hard problems

- **Licensing.** Everything must stay publishable under Apache-2.0. The allowed sources are listed in CLAUDE.md;
  the GPL and AGPL RAW editors (darktable, RawTherapee) are off limits, even as references for code. That is why so
  much is built from papers and public specifications: slower, but clean. LibRaw is used under CDDL-1.0 and stays
  in its own crate.
- **Highlights: what the eye wants against what the arithmetic gives.** Three problems were traced on real photos
  (HANDOFF.md, "Waiting on the owner"). Bringing Highlights down quartered a bright region's own texture; it now
  works by region. A clipped area turned flat light grey, because the reconstruction faded to neutral and the fill
  gave up while one channel was still measured; the fade is gone, and the fill now gives a clip its rim's colour
  plus the source light (DESIGN.md §7, "Clipped highlights keep their colour"). What lies inside a clip is still an
  estimate. A blown sun came out magenta on a Nikon D7000, because a channel saturating early went undetected;
  that is fixed.

## Verdict

As a RAW *developer*, Lightroom's Develop module, Tonalité is close. The controls a Lightroom user reaches for are
there, with AI masks and lens blur as modules, mostly built on clearer, physically defined methods, and with a
measured guarantee that the preview is the export. As a Lightroom *replacement* it is not there yet: it has no
library of its own (Immich can be one), no AI denoise, and merges only as developer tools. The shortest path to "a
Lightroom user could switch" is, in order: ratings, flags and keywords in the XMP with a grid that filters on them;
the clipped-highlight decision; then the merges in the editor.
