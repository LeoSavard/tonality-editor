# Build log of the original project

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Moved here from DESIGN.md when the core was cut (2026-11-10). It records how the original Tonalité — with Immich,
models, film and merges — was built, entry by entry. Where it describes code the core still has, it is accurate
history; where it describes modules the core left out, see MODULES.md.

## Implementation notes (build log)

Where the code differs from the text below, the code and these notes win.

- **Immich, part 8b: Immich as a source of photos** (2026-11-12). The plan's "timeline and albums on the home page"
  isn't what the full build has: its home page opens a pasted Immich link, and photos come from shares. Brought:
  opening by link, checksum or name (the full build's resolver without the storage-template walk, whose crate the
  core left out), following a photo Immich moved, export into the library stacked with its original, sidecar
  discovery. Key forms written down first: both sources open a photo under the worker's SHA-1 of the original, so
  they coexist with no change to the core's keys. The core gained `hooks.rs` — relocate, sidecar created, deliver,
  each a no-op without the module — and `person::spawn`, so an export acts for whoever started it.
  `immich-source-smoke.mjs` 14/14 against the stand-in.
- **Immich, part 8a: sign-in** (2026-11-12; feature `immich`). The plan asked for one seam rather than two copies of each
  handler. It is `tonality_api::person`: the core is one person and no handler takes a user; the module's layer runs
  each signed-in request as its person, the core's per-person records are keyed by `person::id()` (the old `LOCAL`
  call sites), and two hooks, `may_open` and `admitted`, let the module keep who opened what in its own records
  (the full build kept a `users` list in every asset record). Sign-in itself is the full build's (an Immich API key
  sealed with ChaCha20-Poly1305, an HttpOnly session cookie). `signin-smoke.mjs` 13/13 against `immich-stub.mjs`, a
  stand-in for the few Immich endpoints, on a fresh state directory; without `[immich] url` the full build is the one
  person and `editor-smoke.mjs` passes.
- **Model masks, part 6a** (2026-11-12; docs/INTEGRATION-PLAN-2.md, phase 6; feature `masks`). From the full build:
  `crates/ml` (`tonality-ml`, its own program on burn and Vulkan; a workspace member the gate and CI build apart,
  `--exclude tonality-ml`), the worker's `ml.rs`, `models.rs` and its masks code as `model_masks.rs` (subject, skin,
  face and body skin, hair, clothes, depth, sky; parts refined against the photo by `tonality_color::mask_refine`;
  sky from depth by `tonality_engine::sky`), `/api/models` and `/api/assets/{key}/masks`, Settings → Models, model
  masks offered in Masks with On skin and the depth band. Weights: `dev/ml-models` (into `testdata/cache/ml-models`)
  and the Dockerfile's `ml` target; `./dev/serve` builds `tonality-ml` when they are there. The core stays as it
  was: the packer weighs a model-mask layer only where the caller provides the masks (`Provided::model_masks`,
  which the core never does), so the core's parity renders are byte-identical, and two small hooks in the core's
  `masks.rs`. Burn's dependencies were locked at the full build's versions without moving the core's. Fixed on the
  way: a mask request given up on (the first run tunes the models for minutes) released the photo's lock while
  its computation went on, so the next request started the same masks beside it.
  Part 6b: subject-weighted focus peaking and each face's eyes rated for sharpness (`modules/masks/peaking.ts`),
  shown only where the model masks are; `peaking-smoke.mjs` passes on a portrait.
- **What an edit needs** (2026-11-12; the owner's decision: an edit missing something is not rendered at all).
  `tonality_color::needs` lists, once, which fields belong to which module; the worker refuses (`409`) to preview,
  export or loupe an edit missing a module, stock or LUT, and its thumbnail is a grey tile; the editor draws
  nothing and shows `IncompleteEdit` over the viewport, with each module's own loader (the LUT one here) and *Edit
  without it* (`EditParams::without`, saved as a new version). This replaces "kept and skipped": a negative in the
  core build, a LUT the server lacks and a model mask's layer are now refused rather than rendered without.
  `incomplete-smoke.mjs` 6/6 on the core (a negative), 7/7 on the full build (a missing LUT).
- **Film, part 5b: stocks as data, developers** (2026-11-11; docs/INTEGRATION-PLAN-2.md). A stock is a file, never
  code: `tonality_color::stock` defines the format (versioned JSON: the sheet's spectral sensitivity sampled at
  380–730 nm and its characteristic curve's points, with what each graph covers), refuses a file that does not cover
  what the model needs, and derives the model (the full build's `fit.py` ported to Rust). `/api/stocks` imports,
  lists, exports as imported, removes; the worker is handed each file as LUTs are. The developers, the adjacency map
  (on the core's `map_down`; the full build's `density_down.wgsl` was the same shader) and the stock's curve came
  across; `DevelopParams` 432 → 480 bytes. No named stock in the repository: the full build's four tables were
  converted to files under `testdata/cache/stocks/` by the tracing scripts, now `tools/stocks/` with emitters that
  write stock files. Tri-X 400 and 320 fit to the full build's constants exactly; SFX 200 nearly (no fog points
  added); HP5 Plus and Provia are refused, their graphs not reaching 730 nm. Through the stock file Tri-X 400
  renders as the full build's compiled-in one (ΔE2000 mean 0.002 on three photos). Parity 32/32.
- **Film, part 5a: negatives** (2026-11-11; docs/INTEGRATION-PLAN-2.md). From the full build's pull request #80
  (`23767d2` on its `main`): `EditParams.negative`, the inversion as a stage of its own
  (`shaders/develop/negative.wgsl`, called first in `client/develop.wgsl`, the one shader the worker also
  runs), `DevelopParams` 416 → 432 bytes. The controls are a new Colour → Film section in
  `web/src/lib/modules/film/`, shown with the `film` feature. With the field absent, all 26 existing cases'
  native renders are byte-identical to `main`; parity 27/27 on the full build (`negative` ΔE 0).
- **Deleting history from a node** (2026-11-11; docs/INTEGRATION-PLAN-2.md, phase H; DESIGN.md §4, "Deleting
  history"). `History::delete_after` removes a node's descendants on every branch and makes it current; on the
  original it is the reset. Copies whose head goes are removed in every build (the history carries copies with
  or without the `copies` module), labels go with their nodes, `sc:Exports` stays. `DELETE
  …/history/{node}/after`; in the editor, *Delete later versions* on a version, confirmed by name.
  `history-delete-smoke.mjs` 10 of 10 on the full build, 9 of 9 on the core (no copy step).
- **The modules come back onto the core** (2026-11-11; docs/INTEGRATION-PLAN.md). Phase 0: two builds from one
  codebase — the core (default features) and `full` — with `modules` in `/api/capabilities` and `hasModule` in
  the editor; CI tests both and runs on `ubuntu-24.04` (26.04's runners could not reach Ubuntu's mirror).
  Phase 1, look LUTs (feature `luts`), from the full build's pull request #82 as it stood on its `main`: parser,
  look pass and its engine test, `/api/luts`, the worker's store, the `look` parity case (ΔE 0) and
  `lut-smoke.mjs` (7 of 7). The controls moved from Film (not in the core) to their own Colour → LUT section; a
  LUT copied from a version comes with Colour grading. Without the feature an edit keeps its LUT and renders
  without it. Pixels of the core unchanged; no version bump.
  Phase 2, soft proofing (feature `proof`), from #83: LittleCMS through `lcms2`/`lcms2-sys` (static), behind the
  feature; the proof joins the look pass as a second post pass in the browser; Proof sits beside Loupe on both
  layouts behind `hasModule`. `proof-smoke.mjs` 8 of 8 with ghostscript's SWOP on `cm_5639.NEF`. CI's
  `cargo deny` now checks all features.
  Phase 3, virtual copies (feature `copies`), from #86: the xmp half had stayed in the core, so what came back
  is the api's — `split_key` on the edit routes, thumbnails and exports, `/api/assets/{key}/copies`, Recent —
  and the editor's History → Virtual copies. The core's keys (SHA-1 of the bytes) take the `~c……` suffix as
  the full build's did; no key format changed. `copies-smoke.mjs` 10 of 10.
  Phase 4, multi-frame merges (feature `merge`, devtools only), from #67–#71: `crates/merge` unchanged, the five
  commands in `crates/devtools/src/merge.rs`, `exr` back in the notices, the research document they cite back
  in docs/research/. The DNG writer and reader were already identical. `align` and `pano` rerun on the D3
  panorama with the full build's numbers; HDRI and focus stacks still never tested end to end.

- **Highlights by region, and clipped highlights in colour** (2026-11-11; `PROCESS_VERSION` 11,
  `INGEST_GENERATION` 6): the owner's verdict on the two open questions. Keep detail became part of Highlights
  (w = −Highlights / 100, on the Highlights ramp only) and its slider and field went. The grey patch a blown
  sky became under Highlights −100 had two causes, both removed: the develop pass's fade to neutral by clip
  coverage, and a fill that did nothing while one channel was measured. The new fill (`hilite_fill`) fits the
  dichromatic model a·u + b (Shafer 1985) per pixel. Fills tried on the way, and what each showed: pinning a
  clipped channel at its recorded value (pink halo round a blown pane); a uniform lift to meet a floor (cyan
  contour in a window frame); fading near-clip measurements (yellow-green ring round the sun on a D7000
  frame); no cap on a (a sky one saturated blue up to the sun). Checked: workspace tests, parity 25 of 25,
  `light-region-smoke.mjs`, `editor-smoke.mjs`, and the six frames of DESIGN.md §7 rendered through
  `tonality-dev ingest`.
- **The guided filter, as a primitive** (`tonality_engine::guided`; `client/guided_stats`, `_box`, `_coef`,
  `_apply.wgsl`, so the browser composes the same passes): He, Sun and Tang's filter in He and Sun's fast
  subsampled form. Statistics on a grid `subsample` times coarser than the output, each texel the mean of its
  footprint (products averaged, not multiplied after averaging, since the covariance needs E[I·p]); box means
  normalised by the taps inside the image; coefficients and their box means on that grid in rgba32float —
  the variance is a difference of means and half precision cancels it — then q = mean(a)·I + mean(b) at full
  resolution against the full-resolution guide. The guide is linear luminance, or log₂ luminance so that ε
  is relative to the level (a doubling of light counts the same in the shadows as in the highlights). Checked
  against an f64 implementation of the paper's equations (largest difference 9.4e-4, half-float output), and
  for its defining behaviour: a noisy step keeps the guide's edge while each flat side is smoothed, at
  subsample 1 and 4, linear and log guide; a constant input is returned unchanged. No feature uses it yet.

- **Gaussian and Laplacian pyramids on the GPU** (`tonality_engine::pyramid`; `client/pyr_reduce.wgsl`,
  `client/pyr_expand.wgsl`, composed by the browser too): Burt and Adelson's 5-tap binomial kernel, levels of
  ceil(n/2), a clamped border, and an expansion that renormalises its weights per parity so a flat level
  expands to itself. One expand pass serves three uses (`mode`): the expansion, a Laplacian level (fine −
  expansion), and collapse (band + expansion) — the same arithmetic both ways, so collapsing a pyramid
  returns the image to half-float rounding (1.7e-3 over six levels at 203×117, an odd size, in the test).
  The shared primitive under local Laplacian filtering, multi-band blending, exposure fusion and focus
  stacking; no feature uses it yet.

- **Gamut compression in ACEScg** (`PROCESS_VERSION` 9, `Tone::gamut_ap1`, `develop/gamut.wgsl`): the ACES
  Reference Gamut Compression was already in the pipeline, but it ran in the working Rec.2020, while its
  thresholds and limits were derived in ACEScg (AP1). The working colour now goes to AP1 for it and comes back,
  with a Bradford adaptation from D65 to the ACES white, so a neutral stays exactly on the achromatic axis
  (`mat::rec2020_to_ap1`; a test checks the shader's constants against it). Edits from before version 9 keep
  compressing in Rec.2020, and "take up today's rendering" moves them; the editor's reference list now also
  carries `noiseModel`, which version 8 had left off.
  Measured: monochromatic lights from 400 to 700 nm, the extreme LEDs and neon approach, shift hue 6.17° on
  average in OKLab, against 6.33° before. Greens and yellows improve; violet and deep red worsen by a few
  tenths of a degree. The two spaces are close, so the change is small: mean ΔE76 0.6 on the parity source,
  13 % of pixels above 1, and the largest moves in the most saturated red-orange transitions. Parity cases
  `graded-p3` (new) and `gamut-legacy` (old) are both ΔE 0.0000 between renderers. It wants the owner's A/B on
  LED and neon frames.

- **Detail per layer** (§15, `MaskAdjustment::{sharpness, noise}`, `detail/strength.wgsl`): a mask layer adds
  sharpening and luminance noise reduction to the Detail section's own, −100…100 each, where its mask is.
  The detail pass reads a strength map: noise reduction in red, sharpening in green, 0…1 per pixel. It is
  the global settings plus each layer's offset weighted by its mask as develop weighs it (inverted, times
  its amount). The wavelet shrink's luminance threshold and the Richardson–Lucy blend take their strength
  from it. With no layers it is one texel of the global values, so nothing else changed. Chroma noise
  reduction and the sharpening radius stay global.
  - Masks are in develop's frame and detail runs on the sensor's pixels before the lens pass, so a layer's
    mask is read at the same place in the frame: a distorting lens's few pixels off near the corners, under
    an edge that is usually feathered.
  - Like the global Detail, it is the server's: the 1:1 loupe and export. The editor's preview doesn't run
    detail, and the panel says so.
  Checked:
  - Engine: a layer over half a noisy frame, with no global noise reduction, takes its half's noise from
    0.0050 to 0.0001 and leaves the other half as it was. Inverted, it does the other half; at half its
    amount it lands in between.
  - `web/scripts/detail-layer-smoke.mjs` on the worker's loupe: a brush layer over the left half denoises
    that half of a 1:1 tile (0.54 → 0.24) and leaves the right half identical.

- **Noise reduction against each photo's measured noise** (`PROCESS_VERSION` 8, `Detail::noise_model`):
  `tonality_engine::noise` fits σ² = a·y + b to the luminance of a central 1024² crop — 5×5 local mean as the
  level, a 4-neighbour high-pass (noise gain √1.25) as the noise, the flattest 40 % of each of 24 log-spaced
  level bins, a robust MAD per bin, weighted least squares with a and b held non-negative (Foi, Trimeche,
  Katkovnik and Egiazarian 2008). `to_opponent.wgsl` then applies the generalized Anscombe transform for
  that model, chroma scaled by its derivative as before, and `from_opponent.wgsl` inverts luminance with
  Mäkitalo and Foi's closed-form exact unbiased inverse (2013), falling back to the algebraic one below D = 1.
  The noise level after the transform is still measured, so a model that is a little off changes only the
  balance across levels, never the overall strength. Checked: a known model is recovered from synthetic
  Poisson-Gaussian patches (gain within 0.3 %, read within 2 %); the transform gives unit variance at every
  level and the inverse returns the mean; on eight bands a stop apart, 6 to 800 photo-electrons, the model
  denoises every band by the same factor (0.06–0.10 of its noise) where the fixed transform kept 59 % of the
  deepest band's noise and 6.5 % of the brightest's; every band's mean moves by under a tenth of its noise (the
  deepest by +14 % of its level at about six photo-electrons, where soft thresholding of skewed noise is not
  quite unbiased; the fixed transform moved it −7 %). `tonality-dev noise` and `denoise-truth` are the tools.
  An edit saved before version 8 that denoised keeps the fixed transform (`migrate`); one that never did gets
  the model if it starts to; "take up today's rendering" switches it on.

- **Writing a linear DNG** (`tonality_raw::dng_write`; read back by `linear_dng`): what every merge will
  produce, so its result is an original like any other (docs/research/multi-frame-and-denoise.md).
  Camera-native linear RGB as 16-bit IEEE floats — `PhotometricInterpretation` LinearRaw, `SampleFormat` 3 —
  in 256² tiles, Deflate with TIFF Technical Note 3's floating-point predictor, the directory first so readers
  that look for it near the start find it. The source camera's `ColorMatrix1/2` with their illuminants and
  `AsShotNeutral`, `BaselineExposure`, the measured noise in DNG's own `NoiseProfile`, and `WhiteLevel` 1 —
  the specification's default for floats, stated because LibRaw otherwise assumes 65535 and scales every
  sample to zero. `LinearResponseLimit` says where a sample stops being a measurement (1.0 for a single
  frame; absent for a merge with nothing saturated, whose every value is light), and the reader flags clipping
  there and nowhere else for a float file. Checked: written and read back to half-float precision at an odd
  size with light up to 5× white; LibRaw — an independent decoder — opens it and reads the same picture
  (bright/dark ratio 21.95 against 21.91 after its integer conversion; LibRaw only takes a file as tiled when
  a tile fits inside the image both ways, so nothing smaller than 256 px an edge); ExifTool validates it.
  `tonality-dev to-dng <raw> <out.dng> [png]` writes one from a raw's full-resolution demosaic, and the DNG
  develops identically to that demosaic (ΔE2000 mean 0.000, p99 0.000, max 1.1). `tonality-dev compare-png`
  is the measure. A 20.8 MP frame is 69 MB and takes 9–17 s to write.

- **Gradients** (§15): a layer whose `mask` is `gradient` carries a `Gradient` — `linear` (full at `from`, none
  at `to`) or `radial` (full inside an ellipse's inner `1 − feather` of its radius, none at its edge) — in the
  photo as shown before lens correction, the frame strokes are stored in. Its mask is drawn analytically by
  `client/gradient.wgsl` and becomes the layer's *base*, exactly as a model's mask is for other layers, so
  range, strokes, edge, invert and amount apply unchanged. The weight is linear in position: a layer adds stops
  weighted by its mask, so that is a density linear in position — a soft graduated ND filter. The uniform is
  packed in Rust (`Gradient::uniform`, through the wasm in the browser), mapping the shape as *points* into
  the target frame, so the worker's unoriented textures and any turn or mirror come out right without a
  special case (tested: a quarter turn gives every point the same weight). The editor's handles are placed
  by solving `screenToSource` with a few Newton steps, since lens correction, crop and straighten have no
  closed-form inverse. Checked: the shader against `Gradient::weight` to one 8-bit step; and
  `web/scripts/gradient-smoke.mjs` end to end — added in the editor, two stops down, its handle dragged, saved —
  with the browser's canvas and the worker's `/preview` both darker at the top and unchanged at the bottom.

- **Dehaze without depth** (§7, `Presence::dehaze`, `tonality_engine::haze`, `client/haze_*.wgsl`,
  `develop/haze.wgsl`; a slider under Clarity): Koschmieder's I = J·t + A·(1 − t) on the scene's light, where it
  holds. This works without the depth model; the Depth section's Haze is the same air, with distance from the
  model.
  - **Transmission:** the dark channel prior (He, Sun and Tang), computed on the white-balanced working space at
    the adjacency map's grid: a patch of 1.2 % of the long edge, ω 0.95.
  - **Airlight:** the colour where the patch-minimum dark channel is greatest. One workgroup reduces it on the
    GPU, so the browser reads nothing back.
  - **Refinement:** the guided filter's coefficients against log luminance (radius 4 %, ε 0.01), applied inside
    develop at each pixel's own value.
  - **The amount** changes the air's extinction: t → t^e, e = 1 − amount. +100 removes the haze the prior
    finds, −100 doubles the optical depth, and removing and adding are the same physics. It is written
    without division: I' = A + (I − A)·t^(e−1), with t ≥ 0.1.
  - **Per-pixel boundary constraint** (Meng et al., ICCV 2013): the scene's radiance can't be negative, so
    t ≥ 1 − min(I/A). It never exceeds the true transmission. It removed an orange tint that the guided map's
    too-low transmission put into lit hair against a blown sky, by over-inverting it past zero.
  - **Bindings:** develop was at the fragment stage's sixteen sampled textures, so the whole-frame maps (local
    contrast, Dehaze's, the airlight) now travel as one three-layer array (`MAP_LAYERS`) in both renderers.
  Checked:
  - A synthetic scene hazed over a depth ramp under a sky: the airlight is found to within 0.1 %, and the
    dehazed render's error from the clear scene falls from 0.200 to 0.027. Doubling the haze raises the error
    1.28×. A tile matches the whole frame.
  - Parity case `dehaze`: ΔE 0.0000.
  - `local-smoke.mjs`: Dehaze +80 raises local contrast in the canvas (+27 %) and in the worker's preview
    (+30 %), and the saved edit holds it.
  - On a real overcast frame, +60 restores distant colour and contrast. It also deepens near subjects, since
    the prior removes airlight wherever it thinks it sees some. That is a look for the owner's A/B.

- **Texture and Clarity — local contrast** (§7, `EditParams::presence`, `develop/local.wgsl`, sliders at the
  foot of Light): detail in log luminance at two scales, raised or lowered. Each band is the difference
  between edge-preserving bases: self-guided filters of the source's log luminance (the guided filter, #59,
  with a new "filter the guide itself" channel). Texture's base is a radius of 0.3 % of the long edge with
  ε = 0.04 (detail under about ⅕ stop); Clarity's is 2.5 % with ε = 0.25 (detail under about ½ stop). The
  coefficients are computed once per frame on the adjacency map's grid (≤ 1,024 on the long edge, the whole
  frame, lens-corrected like it), packed into one RGBA32F texture (`client/local_pack.wgsl`), and applied
  inside develop against each pixel's own luminance. That is the fast guided filter's point: edges come
  from the full-resolution pixel, so preview and export agree and a loupe tile given the whole frame's map
  matches the whole. The change is one gain on all three channels, so hue and saturation stay, and it is
  limited smoothly to ±1.5 stops. Exposure, white balance and masks don't move the bands, because they come
  from the source. The browser builds the same map with the same passes (`web/src/lib/gpu/local.ts`); the
  adjacency map's own render leaves local contrast out on both sides. At 0 the pass doesn't run: no
  `PROCESS_VERSION` bump.
  Checked:
  - Engine: a ±0.15-stop ripple 60 px across rises 1.78× at Clarity +100.
  - Halos: a 3.3-stop edge shows −0.11 stop on its dark side 8 px out at Clarity +100 (the guided filter's
    windows that straddle an edge; bounded in the test). Texture shows none.
  - Both bands at 0 change nothing, bit for bit, and a tile matches the whole frame to 1e-3.
  - Parity case `local`: ΔE 0.0000.
  - `web/scripts/local-smoke.mjs` in Chromium on the GPU: Clarity +80 raises local contrast 11 % in the
    canvas and in the worker's preview at the same brightness; −80 on both lowers it 21 %; the saved edit
    holds it; both back at 0 leaves nothing in the edit. The constants are a look and want the owner's A/B.

- **Colour grading** (§7, `develop/grading.wgsl`, `EditParams::color_grading`): four wheels — shadows,
  midtones, highlights, global — each a hue, a saturation and a luminance, plus Blending and Balance. It runs
  after the tone map and the mixer, on the picture as it will be seen, in OKLab: a wheel adds a fixed (a, b)
  toward its hue — chroma only, up to 0.06 — and its luminance shifts L only, up to ±0.15, so a colour can't
  change brightness by accident and lightness can't tint. The ranges are smooth weights over OKLab L that sum to
  one: shadows fall from black to a crossover at L = 0.5 (Balance moves it from 0.25 to 0.75), highlights rise
  from it to white, midtones are the rest; Blending sets the exponent that widens or narrows them. Lightness
  is applied before colour, so a darkened shadow is tinted as the tone it becomes. Absent, the edit carries no
  field and the pass doesn't run, so no `PROCESS_VERSION` bump. The uniform grew to 512 bytes, the new fields at
  its end so the browser's float offsets are unchanged. The wheel draws its ring in CSS `oklch()`, so the colour
  under a point is the hue it pushes toward. Checked: packing (at rest is off; a wheel moves only chroma),
  a `grading` parity case (ΔE 0.0000 against native), and in Chromium on the GPU — dragging the shadows wheel
  to upper left gives hue 153°, saturation 67, changes the picture and saves.

- **Rec.2020 export** (§9): `DisplaySpace::Rec2020`, export only — no screen shows it and no WebGPU canvas
  takes it, so the editor's viewing choice stays sRGB or P3. The working space already is linear Rec.2020, so
  its matrix is the identity and the encoding is the sRGB curve every export uses. The file carries an ICC v4
  profile *synthesised* from the primaries (`tonality_color::icc::rgb_profile`, written from ICC.1:2022):
  colorants adapted to D50 by Bradford, `chad`, D50 `wtpt`, and the sRGB function as a parametric type-3
  curve. Checked: built from sRGB's primaries it matches the bundled Compact-ICC-Profiles `sRGB-v4.icc` tag by
  tag (within 6e-4); Rec.2020's unadapted luminance row is BT.2020's 0.2627, 0.6780, 0.0593; and an export
  through the server, read back by ExifTool, states R (0.6735, 0.2790, −0.0019), G (0.1657, 0.6753, 0.0300),
  B (0.1251, 0.0456, 0.7968) — the published D50 Rec.2020 colorants. Names end `-rec2020`.

- **Aligning frames** (`tonality_merge::align`, a new crate for the multi-frame work): FAST-9 corners scored and
  spread over a grid, oriented by intensity centroid, described by steered BRIEF with BRIEF's Gaussian sampling
  pattern from a fixed seed, matched by Hamming distance with the ratio test and a cross-check, and a
  homography by RANSAC over normalised four-point DLTs refined on its inliers — all from the papers. It runs on
  log luminance, so a bracket's exposure difference is an offset both FAST and BRIEF ignore: one aligner for
  brackets and panoramas, and a homography is the exact model for a camera turning about its lens. Checked: a
  known homography (pan, turn, perspective) recovered from a copy two stops darker to under 0.75 px at the
  corners; unrelated frames don't align (the same frame turned half round does, as it should). On the library,
  `tonality-dev align` aligns a 9-frame ZV-1 bracket across 8 EV with 366–528 inliers and sub-pixel error — and
  shows a 2 px handheld drift per frame — and finds a four-frame D3 panorama by its overlaps.

- **HDRIs** (`tonality_merge::hdri`, `tonality-dev hdri <out.exr|.hdr> <raw>… [--brackets n] [--space
  rec709|rec2020|acescg] [--half] [--absolute] …`): merge first, stitch second, as the research says —
  each direction's bracket through the HDR merge (`merge_bracket`, now shared with `hdr`), then the merged
  frames through the panorama solve onto a 2 : 1 equirectangular canvas of the whole sphere (`layout(…,
  sphere: true)`). The bracket size is found from the EXIF exposures' repeating pattern unless given. Output is
  scene-linear and white-balanced (the reference's as-shot white), in linear Rec.709 (the default; what most
  renderers assume), Rec.2020 or ACEScg, with no tone curve. The absolute scale is ISO 12232's saturation
  speed — a value of 1 is 78·N²/(0.65·S·t) cd/m² — written as OpenEXR's `whiteLuminance` and Radiance's
  `EXPOSURE` (or applied to the pixels with `--absolute`); makers' ISO ratings make it good to about a third
  of a stop, and the tool says so. OpenEXR through the `exr` crate (BSD-3-Clause, ZIP scanlines, f32 or half);
  Radiance RGBE with run-length scanlines written here. Checked: both files round-trip (RGBE to its 8-bit
  mantissa, EXR exactly, with `chromaticities` and `whiteLuminance` read back), bracket periods found, a
  sphere layout 2 : 1 and wrapping, and the D3 panorama placed on the sphere (3 % of it) with the right colour.
  No 360° set exists in the library to test the whole path; the owner may shoot one.

- **Focus stacking** (`tonality_merge::focus`, `tonality-dev stack <out.dng> <raw>… [--depth <png>]`):
  defocus is a low-pass filter, so a point is sharpest in the frame focused on it. Instead of picking the
  sharpest sample per pixel (which follows noise where there's no detail, and leaves halos where it switches),
  a **depth map** is built: the index of the frame with the highest sum-modified Laplacian (Nayar and Nakagawa,
  PAMI 1994) of log luminance. Each index is trusted by how far that frame stands out from the mean, then
  spread by normalised push–pull into the flat regions that carry no focus information. A point between two
  focus planes takes from both, linearly, and the frames are joined by the multi-band blend — now
  `tonality_merge::blend`, shared with the panorama. Alignment is a chain of homographies (neighbours differ
  least in focus) composed onto the middle frame, so focus breathing's scale is included, and the output keeps
  what every frame saw. It runs in two streaming passes, one full frame at a time. Checked on a synthetic stack
  (five focus planes over a depth ramp with a near square): the depth map finds both, and the stack's error
  is 0.026 against 0.075 for the best single frame and 0.025 for a nearest-focus oracle. The tool refuses
  what isn't a stack: an alignment must pass Brown–Lowe's inlier test, its scale must stay within focus
  breathing (±10 %), and the aligned neighbours' coarse pictures — box-blurred past any defocus — must agree
  within 0.15 stops (`focus::MOVED`); `--force` overrides. No focus stack was found in the library: a scan of
  every burst whose EXIF focus distance changes monotonically turned up refocusing on moving subjects, which
  the guards reject (the first one tried failed at the third pair).

- **Panoramas** (`tonality_merge::pano`, `tonality-dev pano <out.dng> <raw>… [--projection …] [--scale s]
  [--no-crop] [--lensfun <dir>] [--png <out>]`): frames turned about one point, stitched into one linear DNG,
  after Brown and Lowe (IJCV 2007), from the papers. Every pair is matched on proxies and kept when its inliers
  pass Brown–Lowe's test; each inlier is then **refined by Lucas–Kanade** on its 15 × 15 patch (translation and
  a log-luminance offset), because FAST's corner positions slide along curved edges as the view changes —
  that alone took the synthetic rig's residual from 0.60 to 0.10 px and its focal-length error from 2 % to
  0.05 %. The camera only turns: focal length starts from the homographies (Shum–Szeliski's orthogonality
  conditions), rotations from a spanning tree by Horn's absolute orientation, then Levenberg–Marquardt over
  every rotation and the focal length (Huber loss, outliers dropped, adjusted again). Distortion, lateral CA
  and vignetting are the file's or lensfun's profile; without one the adjustment fits k₁ and the exposure
  solve fits vignetting. **Wave correction** levels the horizon from the plane of the cameras' horizontal axes
  (each frame's EXIF orientation says which sensor axis that is). **Exposure** is one gain per frame — exact
  in linear raw — solved by robust least squares on log luminance sampled over every overlap, EXIF as a weak
  prior. Seams follow the nearest optical axis; **multi-band blending** (Burt–Adelson, push–pull fill outside
  each frame, bands up to 2⁷) runs in linear light, so noise stays unbiased. Projections: rectilinear,
  cylindrical, spherical (equirectangular, wrapping a full turn), chosen by coverage when not given; the
  output is cropped to the largest covered rectangle; one full frame is held at a time. Checked on synthetic
  rigs rendered from a scene on the sphere, with barrel distortion, 25 % vignetting and 2 EV of exposure:
  focal to 0.05 %, k₁ to 0.0001, rotations to 0.05°, gains to 0.01 %, a level horizon, and the canvas matching
  the scene's radiance to a median 0.00 %, p95 1.2 % — and 2.9 % across the join of an eight-frame full
  turn. On the library's D3 panorama (2024-08-16, 60 mm Micro-Nikkor, portrait frames): the solved focal
  length is 60.8 mm against EXIF's 60, gains within 0.06 EV, no visible seam, 6880 × 4152 in 11 s — and
  LSP_1020 is left out, rightly: 9 % overlap of defocused grass gives 10 agreeing matches of 54.

- **HDR merge** (`tonality_merge::hdr`, `tonality-dev hdr <out.dng> <raw>…`): a bracket merged into one linear
  DNG. Raw is linear, so no response curve is estimated; each frame is scaled into the reference's radiance and
  the frames are averaged with inverse-variance weights from each frame's *measured* noise model (Granados et
  al., CVPR 2010) — a sample at or near saturation weighs nothing. A second pass drops samples further than
  4σ from the first estimate, so something that moved is taken from fewer frames instead of smeared (after
  Granados et al. 2013). The reference is the median exposure; frames are aligned to it on proxies
  (`tonality_merge::align`) and the homography carried to full resolution; the exposure steps are *measured*
  as a chain outward from the reference, each frame against its neighbour (far apart, too few pixels are well
  exposed in both), with EXIF as the fallback when a measurement strays more than half a stop. It streams —
  frames demosaiced one at a time into running sums, twice — so memory is two accumulators, not nine frames.
  A pixel no frame measured takes the darkest frame's saturated value, and the DNG's `LinearResponseLimit`
  then says where that is. Checked on a synthetic bracket (14 → 11.5 stops of scene, Poisson–Gaussian noise,
  clipping): highlights two frames clipped come back within 3 %, shadows less noisy than the best single frame,
  a moving patch in one frame removed by the second pass. On a 9-frame, 8 EV ZV-1 bracket from the library:
  every frame aligned (174–504 inliers, rms ≤ 1.06 px), steps measured at 1.00 ± 0.04 EV where EXIF said
  0.97–1.09, 35 s for 9 × 20 MP, and the DNG develops clean.





- **The sky mask** (§15, `tonality_engine::sky`, mask name `sky`, `MASK_REVISION` 6): found in the depth
  map, drawn by the photo.
  - **Coarse:** the far plane, by hysteresis. Seeds are within 6 % of the depth range from the farthest,
    connected to the top edge and brighter than most of the frame; the flood reaches out to 25 %, across the
    model's blurred skyline.
  - **Like sky, pixel by pixel:** smooth (log-luminance σ under 0.2 stop over 5 × 5 at the depth map's size,
    which brick and foliage aren't); not green once white-balanced (green under 38 % of r + g + b, which
    excludes blurred foliage); not the subject; and within 1.5 stops of the seeds' level. A diffuse wall lit
    by an overcast sky returns at most its albedo times half the sky, so a pale far facade is left out.
  - **The edge:** the compositing equation in linear light, I = α·S + (1 − α)·G. A trimap comes from the
    coarse mask, widened 2 % either way; S and G are the nearby certain colours' means (normalised
    convolution over 4 %); α is solved per pixel by least squares in RGB. This is the known-colour case of
    alpha matting, in place of the guided filter the plan named: the guided filter, fed a mask the model had
    already shifted, could only compromise (skyline error 0.34 → 0.25 against 0.34 → 0.07 here).
  Checked:
  - A synthetic landscape with a ragged tree against a gradient sky: skyline error 0.37 → 0.10, pixels on the
    wrong side 8,043 → 1,791. A far region that is dark, green or textured is not sky.
  - On four library frames (`web/scripts/mask-dump.mjs`): the treeline of an overcast street follows the
    photo, and its brick building is left out (it was taken before the level bound). Blurred backyard foliage
    is left out, and only the sky between its branches kept. A blown window behind a cat is partly taken —
    far, white and above, so genuinely ambiguous. A blown window behind a portrait is barely touched.

- **Upright** (§15, `tonality_color::upright`, Crop → Upright: Level · Vertical · Full): straighten and keystone
  from the photo's own lines.
  - **Segments:** found by gradient-orientation region growing, as LSD does (written from the paper; its
    reference code is AGPL), each region's principal axis.
  - **The two families:** near-vertical segments (20°) and near-horizontal ones (15°). Only the segments that
    share their family's vanishing point are kept: RANSAC over pairs, a segment pointing at the candidate within
    1°, scored by length. A photo's fur, hair and car flanks lean without converging.
  - **The solve:** the editor's own sliders (Straighten; Vertical and Horizontal, its K·R·K⁻¹ virtual camera) by
    Nelder–Mead through `geometry`'s own map, so the mapped lines stand true with no sign convention to get
    wrong. The cost weights each segment by its length in the picture: by its mapped length, keystone could
    lower the cost by shrinking lines, and it did.
  - **Aspect:** when EXIF gives the focal length and the crop factor, the real lens's own correction sets it.
    A rotation stretches the centre vertically by 1/cos(tilt), and the real camera needed a different tilt for
    the same vanishing point than the fixed virtual one does.
  - The crop is refitted. In the browser, it runs on the developed picture's luminance, through wasm.
  Checked:
  - A synthetic facade rendered through a known geometry, supersampled (aliased edges pulled every angle toward
    the pixel grid and under-corrected): Full recovers 3.01°, 34.6, −15.1 against 3.00°, 35, −15.
  - Among 60 random stray segments, the consensus keeps 126 of 130 facade lines and 2 strays; the strays
    alone give no answer.
  - `web/scripts/upright-smoke.mjs` in Chromium: Vertical on an overcast street stands its building up. On a
    cat at a window, it makes the blurred window posts vertical (vertical 40, a heavy crop). On a night
    portrait it says there aren't enough straight lines and leaves the geometry alone.

- **Retouch: heal, clone, red eye** (§15, `EditParams::spots`, `client/retouch.wgsl`, `tonality_engine::retouch`,
  `web/src/lib/gpu/retouch.ts`, Processing → Retouch): spots on the photo's camera-native linear light, before
  everything else, in order — a spot can take from what an earlier one healed. Positions are in the masks' frame
  (oriented, before lens correction); the radius is a share of the long edge.
  - **Heal** is gradient-domain cloning (Pérez, Gangnet and Blake 2003): the source's texture, its edge made to
    meet the target's surroundings by a harmonic function — on a disc, exactly the Poisson integral of the edge
    mismatch, so one pass with no iteration. The mismatch is taken in log light, so a source lit differently is
    corrected by a ratio, as light differs.
  - **Clone** copies; **red eye** takes red down to the mean of green and blue where, white-balanced by the
    camera's as-shot multipliers, it stands well above them.
  - Each spot runs over its own box and is copied back: the cost is the spots' area. In the browser the pass sits
    inside `DevelopPass`, whose `proxy` is then the retouched source the lens pass, depth effects and develop all
    read. The worker applies it first in export, the server preview and the loupe (to the whole frame, before
    tiles are cut), mapping spots to the sensor's orientation (`geometry::sensor_from_oriented`).
  - A tap with a tool armed adds a spot. Heal and clone choose their own source: of the places 2.2–3.6 radii
    away and inside the photo, the one whose surroundings (rings of log luminance) best match the target's.
    Both centres can be dragged.
  Checked:
  - Engine: a blemish on a textured surface whose light falls off across it, healed from a patch lit two thirds
    of a stop differently, ends 0.037 stops from the clean surface, against 0.62 for a clone of the same patch;
    nothing outside the spot moves. Red eye fixes a red pupil and leaves a neutral one alone.
  - Parity case `retouch` (a heal, a feathered clone and a red eye): ΔE 0.0000.
  - `web/scripts/retouch-smoke.mjs` in Chromium: a tap with Heal makes one spot with its source found away from
    it, drawn on the photo. It changes the canvas at the spot (54) and nowhere else (0.04), and the worker's
    preview likewise (18 against 0.00); removing it leaves no spots in the edit.

- **Camera profiles from the file** (§7, `tonality_color::dcp`, `EditParams::camera_profile`, `client/profile.wgsl`;
  White balance → Profile): a DNG carries the profile it was made with ("Adobe Standard" from Adobe's converter),
  and it is now read and can be rendered — from the DNG specification (1.6, chapter 6), which is public. No
  profile is shipped.
  - **Parsing:** `ForwardMatrix1/2`, `ProfileHueSatMapDims/Data1/2/Encoding` and `ProfileLookTableDims/Data/Encoding`,
    from a DNG's first IFD or a `.dcp` file (`linear_dng::profile_in`; `tonality-dev profile <file>…`).
  - **With the file's profile:** develop's matrix comes from the forward matrices (white-balanced camera →
    XYZ D50, Bradford to D65, normalised as `resolve` does). A pre-pass then applies the HueSatMap and LookTable in
    linear ProPhoto RGB, as the specification orders them: the HueSatMap before exposure, the LookTable at the file's
    own BaselineExposure plus the person's exposure. Then it returns to the camera RGB develop expects. It's a
    pre-pass because develop is at the fragment stage's sixteen textures, and the HueSatMap is a characterisation of
    the camera. It is the same WGSL in both renderers (inside `DevelopPass`), and `pack` hands both the uniform and
    the tables, interpolated by the white balance's temperature as the matrices are.
  - **Not used:** the profile's tone curve is the maker's contrast look, and Tonalité's own tone curve stays in charge.
  - **Edits:** an edit that doesn't ask renders as before, so there is no `PROCESS_VERSION` bump.
  Checked:
  - The pass matches the CPU reference (`dcp::apply`) on GPU colours; an identity table changes nothing and a
    neutral stays neutral.
  - Parity case `profile` (forward matrices, a HueSatMap, a LookTable with value divisions): ΔE 0.0000.
  - Against the files' own Adobe-rendered previews (`tonality-dev profile-check`), comparing the chroma-weighted
    hue histograms of the coloured midtones (the preview may be cropped, so not pixel by pixel): Canon EOS M3
    0.186 → 0.128 with the profile, Nikon D7000 0.195 → 0.185. With the LookTable read at Tonalité's own grey
    placement instead of the file's baseline, the D7000 went the other way (0.276), which is how the right
    exposure was settled. An X100F's preview matched neither (0.94), so it isn't a usable reference.

- **Film negatives** (§7, `EditParams::negative`, Film → Negative): a negative photographed or scanned is
  inverted by its density, at the start of develop, before anything else.
  - **The model:** transmittance is 10^−D, and above the base a negative's density is γ·log₁₀ of the
    exposure. So the scene's light per channel is (T_base / T)^(1/γ). Dividing by the base removes the orange
    mask and the light it was lit by exactly, and γ (about 0.6 for colour negative) undoes the film's contrast.
    The base's own level is subtracted so unexposed film is black, and grey is scaled into place
    (`NEGATIVE_SCALE`).
  - **Turning it on:** the base starts at the clearest film in the frame (each channel's 99.5th percentile; the
    rebate if it shows), and the white balance starts so the inverted picture's mean is grey: with the mask
    divided out, only the light's and the stock's balance is left. "Pick the film base" takes it from the rebate
    instead.
  - **White-balance eyedropper:** on a negative, it inverts what it samples first.
  - **Copied with the Film settings:** a roll's base and γ are the same frame to frame.
  Checked:
  - A scene exposed onto film of γ 0.6 through two different masks inverts to the same light, in proportion to
    the exposure above the threshold, to 1e-9.
  - Parity case `negative`: ΔE 0.0000.
  - `web/scripts/negative-smoke.mjs` in Chromium: Film negative saves a base, γ 0.6 and a custom white
    balance. It inverts the canvas (luminance correlation with before −0.97) and the worker's preview (−0.95),
    and turning it off leaves a positive as shot.

- **D1 and D5 are both closed, neither merged** (pull request #46, closed 2026-10-29). The owner's rule,
  2026-10-27: what is merged and deployed should be what has been tested. Both were written, and neither
  earned its way in.
  - **D5** would have gated highlight reconstruction off for X-Trans proxies, so the preview clipped where
    `export::full_source` already clips. The discrepancy was measured across seven frames spanning 4 % to
    23 % raw clipping: identical as shot (20 pixels of 1,710,400), then 7 % to 37 % of the frame once
    Exposure or Highlights comes down. Left as it is because gating the proxy fixes that at the worse end —
    Fuji would lose recovery that Bayer keeps — while the Markesteijn port can fix it at the better end by
    letting the export share the pass. See `docs/research/pipeline-review-2026-10.md`, "D5, measured and
    left as is".
  - **D1** maps the black level's repeat pattern per CFA position instead of averaging it, which is what
    DNG's `BlackLevelRepeatDim` means and what LibRaw's own `adjust_bl` does for a 2×2. Closed unverifiable:
    all 8,149 DNGs in the library were inventoried and every camera writes a uniform raw-IFD black, so the
    evidence it was waiting for has no end condition here. One file with an uneven pattern reopens it.

  Because neither landed, this line's `INGEST_GENERATION` stays at **5** — not one cached proxy or focus
  mask is invalidated by anything in it.

- **The decode review's stage 1: three guards and a recovery, no pixel changed**
  (docs/research/pipeline-review-2026-10.md §9). **D4:** `RawFile::mosaic()` refuses levels that cannot
  normalize — an empty mosaic, a maximum that is not a number, or a maximum at or below black for a colour the
  CFA pattern actually names. `normalize.wgsl` divides by `white - black[c]`, so those produced a black frame
  and no error at all; an `Err` is useful because both callers already fall back to LibRaw's own demosaic on
  one. The check is a free function so it is tested without a camera file, and only the colours the pattern
  names are checked (a Bayer file leaves `black[3]` at whatever LibRaw left there). **D12, two halves:** the
  JPEG decoder's output colour space is now pinned to RGB rather than inherited from a default, and anything
  that comes back as something else is refused — a four-component CMYK or Adobe YCCK JPEG would otherwise
  reach `to_linear_rgba` as three colours plus an alpha, reading cyan, magenta and yellow as red, green and
  blue; and PNM is scaled by the maximum its own header states instead of by the width of the sample type,
  which rendered a 10-bit PGM 64× dark. A maxval of 0 or above 65535 is refused, and a sample above the stated
  maximum is clamped rather than indexing past the table. **`device.lost` recovery:** the editor rebuilds its
  passes and re-uploads the proxy it kept (`useSource`) instead of asking for a reload, which is what iOS cost
  every time Safari was backgrounded. The subtle half is `forgetGpuCaches`: the lens, depth, mask and layer
  textures all belong to the device that went away, and `correctLens` and `depthEffects` memoise, so without
  dropping both the rebuilt device is handed views it rejects — a frame that never arrives and no error
  anywhere. Checked by `web/scripts/gpu-recovery-smoke.mjs`, which destroys the device through `?inspect` and
  compares the photo pane before and after: identical, 99.9 % lit, no validation complaint. Removing the cache
  reset makes it fail, so the test is not vacuous.

- **Six more from the UI review, after the owner's answers of 2026-10-27**
  (docs/research/ui-review-2026-10.md has the table). The button that hides the tools wears a panel glyph, not an
  ⓘ, which people read as "details about this photo"; White balance's picker is a pipette, not a pencil; "Reset to
  as shot" takes the normal text colour while it can do something and stays muted when it can't. A zoom readout
  sits in the photo's bottom-right corner, shown only while zoomed and carrying the device pixels per output pixel
  the double tap's 100 % means: on a desktop it is the button that fits, on a phone the number alone, since a
  pinch back is easy (owner's call). A **Loupe** toggle sits beside Focus in both quick-access rows and puts the
  loupe over the photo's bottom-left corner, where it was three taps deep under Processing → Detail; a tap on the
  photo moves it, as it does for Detail's own, which is unchanged. The "developed on this device" note now shows
  only in the installed app (`display-mode: standalone`, or iOS's `navigator.standalone`), because in a browser
  tab it was noise on every photo. Checked in Chromium at 1440 × 900 and 390 × 844 against a real server: the
  readout reads "Fit · 207 %" zoomed and nothing at fit, "123 %" on the phone; the Loupe toggle renders its tile
  at both sizes; the reset button measures rgb(198,198,198) with nothing to reset and rgb(244,244,244) with
  something. Not yet on a phone. Item 17 the owner left as it is; item 7 (the phone header truncated to nothing,
  and "Saved" as a disabled button) reproduces on the current build and is still open.

- **The interface, after the owner's answers to the UI review** (docs/research/ui-review-2026-10.md has the table).
  "Color" is **Mixer**; the phone's Histogram toggle sits with the photo's toggles; tools the worker can't run are
  hidden (`GET /api/capabilities`: no Depth without the models, no Detail without a GPU, no model-mask sentence);
  the phone's panel is resized by holding its handle, then dragging, and remembers its height; a before/after hint
  shows once, after the first change; the home page is the phone's way in (the editing folder by default there, a
  RAW's preview while it uploads) and `/m` only sends the installed app to it, under a manifest whose scope is the
  whole app; on a desktop the sidebar folds one level and remembers each section, sRGB / P3 is labelled Output, and
  `?` lists the shortcuts. Checked in Chromium at phone and desktop sizes against a real server, every item by a
  scripted check; not yet on a phone.

- **Zoom, on the page and on the photo** (docs/research/ui-review-2026-10.md has the rest of that review). The page
  itself no longer zooms on a phone — `touch-action: pan-x pan-y`, Safari's gesture events cancelled, and
  `maximum-scale=1` against iOS zooming a focused field (`$lib/page-zoom.ts`) — so a pinch on the panels or a
  double tap can't leave the interface zoomed. The camera's own rendering beside the edit (`placeCamera`) is placed
  at the edit's zoom and position, crop and straighten included, by the affine map three canvas points give
  through the edit's frame; its pane takes the canvas's gestures in the canvas's coordinates (`px` reads the
  `data-view` the pointer is over), so either side pans and zooms both. The loupe shows 100, 150 or 200 %: the
  server renders a smaller full-resolution tile and it is shown pixel for pixel; a double tap or double click
  steps through them, three buttons pick one, and the choice is remembered. Checked in Chromium against a real
  server; not yet on a phone.

- **The phone runs the one editor** (owner's call, 2026-10-26; docs/MOBILE.md). The mobile module's own editor is
  gone. `/m` chooses a photo, shows a RAW's embedded preview while it uploads, imports it the way the home page
  does (`importPhoto`: the editing folder, or the library where there is none) and opens `/edit/<key>`. An import
  made on a phone keeps the original there (`$lib/local/originals.ts`, Cache Storage under the asset key), and the
  editor, finding it, makes the proxy on the device (`developHere`, `$lib/local/develop.ts`: LibRaw in a worker and
  the ingest shaders for a RAW, the browser's decoder for a developed photo) instead of downloading it, and says
  "Developed on this device, so some advanced features might be missing", with a link that develops it on the
  server (`?server`). It uses the server's proxy, as before, wherever the device can't: no copy, a linear DNG or
  sRAW, too large, no module, any failure. A developed photo the browser decoded into Display P3 packs with that
  space's colour model (`cameraColor()`); a RAW packs with the server's, which the device's equals. LibRaw is now
  loaded at run time from `/m/libraw/`, so the main app builds without Emscripten and a deployment without the
  module just doesn't decode RAW on the device. Checked, in Chromium as a phone against a real `sidecar dev`:
  `mobile/scripts/mobile-smoke.mjs` (import by SHA-1, developed on the device, the notice, the full editor's
  groups, an edit the server keeps; `--raw`: the preview, then the RAW developed on the device), `raw-parity.mjs`
  through the same way in, and the fallbacks — Apple's JPEG XL ProRAW and `?server` go to the server's proxy with
  no notice.

- **Apple's ProRAW white balance reads as what it is** (the review's D2; `META_REVISION` 3). ProRAW writes
  `AsShotNeutral` as 1 1 1 and keeps the shot's white balance in `AnalogBalance`, which the DNG specification
  composes into XYZ → camera as `AnalogBalance · CameraCalibration · ColorMatrix`. Both DNG paths took the bare
  `ColorMatrix`, so the as-shot white of an iPhone 17 Pro frame read 2,786 K and tint −158 (the slider pinned at
  −150) on a photo whose white is daylight. `camera::dng_xyz_to_camera` composes it for `linear_dng` (JPEG XL
  ProRAW) and for LibRaw's DNGs, whose two tags the shim and the phone's LibRaw build now pass through. Checked:
  the editor shows that frame at 6880 K +32; its as-shot rendering moves by 2.4 / 255 (the colour matrix is
  taken at the right temperature, white was already white); phone/server RAW parity still holds, colour model
  identical. An edit that set its own Temperature or Tint on a ProRAW set them on the wrong scale and will
  render differently; one left at As shot keeps its picture to within that 2.4 / 255.

- **A camera's Adobe RGB JPEG is read as Adobe RGB** (the review's D11; `INGEST_GENERATION` 5, `META_REVISION` 2).
  A camera set to Adobe RGB embeds no profile and marks the file in EXIF only — `ColorSpace` 0xFFFF with
  `InteropIndex` "R03" (the DCF rule), or `ColorSpace` 2 on some bodies — so it was decoded as sRGB and came out
  desaturated. `SourceSpace::AdobeRgb` carries Adobe's primaries and its 563/256 power curve, and the decoders
  linearise through the source's own curve; `SourceSpace::from_tags` reads a profile's name first ("Adobe RGB"
  now counts), then those tags. The phone reads the same tags itself (`web/src/lib/local/exif-space.ts`): a browser
  takes such a file for sRGB, so the page draws it onto an sRGB canvas, which converts nothing, and linearises it
  as Adobe RGB. Checked: on JPEGs marked each way with ExifTool, the server's metadata says `adobe-rgb` and the
  phone's colour model equals it to the last digit (proxies within the two JPEG decoders' 0.9 %); an sRGB
  `R98` file, a file with an ICC profile and an unmarked one stay as they were.

- **Highlight recovery is retired as a control** (2026-10-30). `Exposure::highlight_blend` had defaulted to 0
  for a new edit; now nothing in the interface can set it. It existed to hide the magenta cast a clipped
  highlight leaves, and the highlight pyramid prevents that cast rather than covering it: swept across the
  Highlights slider on a 23 %-clipped frame the green deficit stays within one 8-bit level, where gating the
  pyramid off reaches eleven (the review, "The slider that outlived its problem"). Against ground truth the
  blend only adds colour error besides. The field and the shader path stay, so an edit that stored 0.5 renders
  exactly as it did — every stored edit carries the field, so no `PROCESS_VERSION` bump and no migration; a
  test holds that. If reconstruction is ever gated off (D5) the cast returns, and the control comes back with
  that change.

- **A half-float view canvas on deeper displays** (`canvasFormat` in `web/src/lib/gpu/view.ts`). Where the
  display reports 10 bits a channel or HDR (`(min-color: 10)`, `(dynamic-range: high)`), the canvas is
  `rgba16float` and the view pass dithers by a 10-bit step instead of an 8-bit one; elsewhere it stays the
  browser's 8-bit format, which a float canvas would only be quantised back to, undithered. The encoded values
  are the same either way. `?canvas=8` or `?canvas=16` forces one. Checked headless only for validity (both
  formats render with no GPU error); Chromium can't present a WebGPU canvas headless, so what it looks like
  is for a real display.

- **Highlight reconstruction: a bounded fill that keeps what was measured** (`INGEST_GENERATION` 4; the review's
  D14 and §3, "The highlight stack, end to end"). The pyramid's pull (`hilite_assemble`) keeps a measured pixel,
  takes the coarse estimate for one with nothing measured, and fills only the clipped channels of one partly
  clipped; the write-back (`hilite_doub`) replaces only samples nearing white, never below their own value. The
  scale is a ratio of sums over measured samples (`hilite_scale` in `shaders/ingest/common.wgsl`) held within
  16× the clip level, with no `exp`: vkdt's weights overflowed outside [0, 1] and made a truncated CR2 a
  quarter NaN. vkdt's `soft` and edge alpha are gone. Measured with the new `tonality-dev hilite-truth` (a frame
  clipped on purpose, compared with itself unclipped): the old pass was worse than plain clipping in the partly
  clipped band and is now better than both everywhere, on three frames at +2 and +4 EV. Checked: 0 NaN on the
  damaged file, server and phone; phone/server parity unchanged; a GPU test on Bayer and X-Trans. Open:
  `highlight_blend`'s default now adds error (owner's decision, `PROCESS_VERSION`).

- **The mobile module, stage 2: a RAW decoded and developed on the phone** (docs/MOBILE.md): LibRaw and the
  server's shim compiled to WebAssembly with Emscripten (`mobile/libraw/`) unpack the mosaic in a Web Worker;
  `web/src/lib/gpu/ingest.ts` runs the server's ingest shaders (now in `WEB_ENTRIES`) pass for pass as
  `Ingest::proxy` does; `LibrawColor::camera_color` in `tonality-color` is now the one mapping from LibRaw's data to
  a `CameraColor`, for the worker and the browser alike. The page shows the embedded preview, then opens the editor
  on the phone's own proxy with a RAW's controls; an sRAW/linear DNG, an oversized frame, more than 26 MP on a
  phone or a GPU error leaves the preview and the way to the server. `requestDevice` now asks for the adapter's
  texture and buffer limits (Chromium zero-fills a 21 MP RGBA32F texture through a 338 MB buffer). Checked: the
  wasm build reads five real CR2/NEF files to the same metadata and mosaic hash as the native build;
  `mobile/scripts/raw-parity.mjs` against a real `sidecar dev` — colour model identical and the proxy within
  0.06–0.10 % of signal (max 2 × 10⁻³) on four files; the phone's default render of a NEF against the server's
  `/preview` within JPEG and dither noise (0.2 / 255 at a sixteenth, no bias); `mobile-smoke.mjs --raw` end to
  end. Testing on real files found the review's D14 (the highlight pyramid turns a truncated CR2 into NaN, on the
  server first). Not yet run on a phone.

- **The mobile module, stage 1: a RAW's embedded preview on the phone** (docs/MOBILE.md): choosing a RAW in
  `/m` shows the JPEG the camera embedded in it at once, found by the phone (`mobile/src/local/preview.ts`), the
  right way up, with nothing uploaded, and labelled as the camera's rendering. JPEG streams are found by walking their
  marker segments rather than per format; lossless JPEG (CR2/DNG sensor data) is refused by its frame type; the
  largest wins; a JPEG's own orientation applies, else the RAW's. Checked: `mobile/scripts/preview-check.mjs`
  against ExifTool — byte-identical to its largest extracted image, same orientation — on 13 files (real CR2 incl.
  sRAW and a 180° frame, real NEF, ExifTool's samples, and a DNG and RW2 given previews by ExifTool); in Chromium,
  the shown picture against ExifTool's turned with PIL, 0.8 / 255 for the 180° CR2 (23.8 unturned); and
  `mobile-smoke.mjs --raw`, the preview on screen 432 ms after the pick with no request to the server. Real CR3,
  RAF, ARW and ORF previews are untested. The same session's real files also ran the LibRaw shim's `raw_pitch`
  copy (the review's D3) through the GPU ingest on llvmpipe: CR2 and NEF proxies correlate 0.91 with the camera's
  preview of the same frame.

- **An imported photo is called what it was filed as** (§3): an import into the editing folder showed its
  staging name in the editor (`138b8c5d1f1ed5a3-IMG_EDITOR.jpg`). `place` reads the staged copy for its capture
  date before filing it, and the worker's cached metadata, keyed by the bytes, kept the name of whichever path
  read them first. On a cache hit the name now follows the path being read, and the cache is rewritten when it
  changes; no re-hash and no ExifTool run. The same covers an import `free_name` numbered (`IMG_1-1.jpg`).
  Checked: a worker test that fails without the fix with exactly the staging name, and two real imports into a
  `sidecar dev` editing folder — `IMG_NAMED.jpg`, then a different photo of the same name as `IMG_NAMED-1.jpg`,
  each named so in its metadata and in Recent.

- **The mobile module, stage 0** (docs/MOBILE.md): an optional SvelteKit app in `mobile/`, served at `/m` by
  images built with the new `mobile` and `ml-mobile` targets (`-mobile` tags), and only where
  `server.mobile_root` holds a build. A developed photo chosen on the phone is decoded by the browser into the
  proxy shape the server sends (linear RGBA16F, Display P3 where the canvas allows), developed by the editor's
  own `DevelopPass`/`ViewPass`/packer and sections, saved as a JPEG on the phone, or sent to the server with the
  phone's edit as its first version; a RAW goes to the server the way a share does. Its `$lib` is the main
  app's (`files.lib`), so there is no second pipeline; for it, `SourceSpace` moved into `tonality-color` with a
  wasm export (`sc_source_color`), and the TypeScript sRGB curve, half floats and extension lists became one
  module each (the extension list checked against Rust by a test, after the picker and share target had drifted
  to 10 and 11 of 21). Checked: `mobile/scripts/mobile-smoke.mjs` against a real `sidecar dev` (no GPU on the
  worker, Chromium on SwiftShader) — the photo drawn, Exposure +1 EV brightening it 164 → 207 of 255, the
  shared Colour controls, a saved JPEG, and an import whose asset key is the photo's SHA-1 with the phone's
  edit stored on it; and the phone's render at default settings against the original JPEG, **mean 0.5 / 255
  per channel, p99 2 / 255** (re-encoding and dither). SwiftShader loses the device when it presents a WebGPU
  canvas headless, so under `--swiftshader` the script measures through the page's own readback instead of
  the screen; the module has not yet been on a phone.

- **A shared photo nothing matched can be imported** (§3): the Android share target hashed the file, opened
  `/open?sha1=…` and dropped the bytes, so a photo the server couldn't see — not backed up to Immich yet, or
  any photo in a deployment with no Immich — ended on an empty pick page with no way forward but finding the
  file some other way. The service worker now keeps the shared file in Cache Storage under its checksum
  (`web/src/lib/shared.ts`: the last three shares, none older than a day), the pick record carries the
  checksum `/open` was given, and the pick page offers **Import this photo** — first when nothing matched,
  under the matches when a name matched, since a name alone may be a different photo — through the same
  `POST /api/intake` the home page uses (`web/src/lib/intake.ts`), with the same choice of destination and the
  same consent before a full editing folder gives a photo up. The file leaves the phone only on that tap, and
  is let go once imported or found. Checked: two api tests (only a real checksum is carried; a pick saved
  before the field still reads) and a Playwright run of a real multipart POST to `/share` through the built
  service worker against a stand-in api, for both the no-match and the name-match case — the upload carried
  the shared bytes unchanged and the phone's copy was gone afterwards.

- **The camera's preview is labelled with the space it was written in** (§4): reported from the editor — the
  same photograph looked like four different pictures across Immich, Gwenview, the camera's screen and
  Tonalité, when it should have been two. Measured first, and the measurement said the pipeline was not the
  problem: the editor's canvas and its export agree to **1.1 % against 1.11 % at white, 0.00 % against
  0.03 % at black** on the reported frame, so Tonalité renders one picture, not two. What differed was the
  *camera's* preview, which carries no ICC profile, no `ColorSpace` and no `InteropIndex` — verified on the
  file — while the RAW carries Nikon's `ColorSpace: Adobe RGB` and the DCF filename convention says the same.
  Tonalité copied only the orientation onto that preview and so passed the camera's omission on; the browser
  guessed sRGB and under-saturated it. An Adobe RGB profile now goes on when the RAW says that is what it is,
  without re-encoding (546 bytes on that file). Checked: the served preview carries `A98C` with its
  orientation intact, and as the browser decodes it the mean saturation goes **62.46 % → 75.33 %** (mean RGB
  58.2/43.0/23.1 → 59.0/37.8/16.6) — confirmed correct by eye on the owner's calibrated display, which is
  the only instrument that settles it. Unit tests for the APP2 identifier and for what the RAW's tags mean.
  *What this does not fix:* Gwenview and Immich still guess, so Tonalité now differs from them **more**, and
  correctly. Whether a viewer applies the display's own profile is a separate question and outside Tonalité.

- **Highlights could not reach a highlight** (§7): reported from the editor — bringing Exposure down
  recovered a blown sky, so the data was plainly there, but Highlights at −100 left it exactly as it was.
  It was structural. The tone map sends everything at or above `white_ev` to display white before the LUT
  sees it, and the LUT's ends are pinned, so a control that only bends the curve below white can reach
  nothing already at it. Measured on a frame with a blown window: **15.4 % of it at white, and Highlights
  −100 changed that by 0.0** — while Whites −100 and Exposure −2 each took it to 0 %, because they act on
  where white is. The same photo under the old rendering clipped **0.03 %**: clipping begins at
  `white_ev − baseline_ev` scene stops above grey, and the baseline (1.15) with the lower white point (0.87)
  moved that from +4.50 to +2.48 stops, so the flaw had been there all along and only now had 2.02 stops of
  picture to show it with. Negative Highlights now adds up to `highlight_reach_ev` (2 stops, `PROCESS_VERSION`
  7) to the white point the curve is built on. Checked: four unit tests (the white point moves with the
  slider and only downward from 0; the scene level that clips; an older edit's white point does not move; a
  developed file's tone parameters do not move at all), and `web/scripts/highlight-recovery-smoke.mjs` on the
  real render — **15.4 % → 7.7 % → 0 %** across Highlights 0, −50, −100, with an edit from before the bump
  unchanged. The uniform did not change size; this is all in `pack`, which the browser and the server share.
  *Still open:* whether `DEFAULT_WHITE_EV` should move back up is a question for a survey, not for two
  photographs — see the roadmap.

- **An old rendering no longer spreads** (§4): two consequences of stored references that nobody chose.
  *The original is not an edit* — a history begun under an older version stored its own defaults in the
  root, and migrating them meant "open the original" handed back a rendering no one had ever asked for, on
  the one node that stands for the absence of an edit; `version_of` now returns today's defaults for it
  outright, while `edit_of` still rebuilds the stored root as written so that versions built on it do not
  move. *And an old rendering used to reproduce itself*: the references are inherited by whatever is edited
  from them, so a version saved today out of a version-2 sidecar came out marked 6 and rendering by 2's
  rules — measured directly, `baselineEv 0.0 | whiteZeroEv 4.5 | shoulderOrder 0.0` on a node created on the
  spot. So editing an old edit now brings it up to date first, said plainly while the photo is still
  untouched, with the way back offered for the session afterwards. This does not let the version-specific
  code go — a ported edit still has ancestors to render, and reading them still needs `migrate` — but it
  makes the set of edits on old references closed and shrinking instead of self-renewing, which is the
  precondition for ever removing any of it. Checked: two history tests (the original is today's rendering
  however old the history; an old root is still unchanged for the versions built on it) and
  `web/scripts/rendering-update-smoke.mjs`, which now sets the photo to an old rendering itself rather than
  leaning on a fixture's history — the standing notice, one ordinary change carrying the port (**+1.21 stops
  measured at the probe**, against 1.15 expected plus the triggering change's own small effect), the way
  back, that a further change then leaves it where they asked, and that a later session asks again.

- **An old edit can take up today's rendering** (§4): `migrate` keeps an old edit's picture by pinning the
  references the pipeline has moved on from, which is right — the person approved *that* picture — but it
  left no way back: a photo edited before `PROCESS_VERSION` 3 rendered 1.15 stops below where the
  measurement puts its middle grey, for as long as it existed, and checking out the original did not escape
  it (the two `the_original_of_…` tests say why). `adopt_current_rendering` is the other direction. It moves
  only the references, keeps every setting, and keeps Whites reading what it read by carrying its offset to
  the new white point; a developed file takes up the white point alone, since it has no baseline, shoulder
  or bleach of its own. The editor offers it where the other notices about a photo are, since the History
  section is not somewhere anyone would look for it, and taking it is an ordinary edit — the picture moves
  at once, Undo takes it back, saving files a version. Checked: four unit tests, including that packing the
  result lifts the exposure by exactly `BASELINE_EV`; and `web/scripts/rendering-update-smoke.mjs` in
  Chromium on a fixture whose sidecar really does predate the baseline, which reads the change off the
  Measure probe rather than describing it — **−0.37 stops from grey before, +1.17 stops after, against the
  1.15 expected** — then Undo back, Redo forward, and a save that leaves 18 versions as 19 with Exposure
  still at the +0.30 EV the person set.

- **The home page shows photographs, not grey boxes** (§3, §11): four changes to what it lists. The imported
  photos are their own row — **one thumbnail row high**, scrolling sideways rather than wrapping, with the
  count beside the heading and size, the exported mark and Remove kept behind *More info*; what is in that
  folder is left out of Recent, so no photograph appears twice. Recent itself keeps **40**
  (`RECENT_KEPT`): it is a way back to what you were working on, not a library view, and every row costs a
  thumbnail. Thumbnails now have a second source — `GET /api/assets/{key}/thumb` renders the photo as the
  edit currently renders it, small, from the cached proxy, so it costs a develop pass over a 480-pixel image
  rather than a decode. Immich's own thumbnail stays the fast path where there is one; Tonalité's answers both
  halves of the gap, a photo Immich has never seen *and* one it holds but will not thumbnail, the iPhone DNGs
  among them, through an `onerror` that falls through to the same place. And the editor has **a way back**:
  until now the only way out on a phone was the browser's own back gesture, which a photo opened from a share
  or a pasted link does not always have. Checked: `web/scripts/folder-limit-smoke.mjs` (25 assertions,
  including that the row is one tile tall at both widths and that every imported photo's thumbnail actually
  decoded), the thumb endpoint returning a 480×321 JPEG, and the back button at phone size — present, clear
  of the tools toggle, and landing on `/`.

- **The editing folder is bounded** (§3): a folder that lives inside the image cannot be allowed to grow
  until the host fills up, so it holds **four** photographs by default (`intake_limit`). What goes when it is
  full is the oldest one that has been *exported* — a render of it exists elsewhere, so the folder is no
  longer the only copy of that work. A photograph nobody has exported is never chosen however old it is, and
  an import that would need one is refused instead: the alternative is an editor that deletes someone's
  negative to make room for the next import. The home page asks before the file picker opens rather than
  after a photo has been uploaded, and names what would go; the server asks again when the bytes arrive, and
  asks it *after* the duplicate check, so re-opening something already in the folder never costs a
  photograph. Removing by hand takes two taps. Checked: `web/scripts/folder-limit-smoke.mjs` in Chromium
  (Playwright's filechooser event is what proves the picker did and did not open) — twenty assertions over
  both branches of the message; and against the API, four imports fill it, the fifth is refused `422` with
  nothing deleted and the staging folder clean, exporting one makes it `nextOut`, the next import takes
  exactly that one and logs it, a delete prunes the template's empty directories back to the root, and an
  unknown key is a `404`. Unit tests for the eviction order, for an unexported photo never being chosen, and
  for the default of four.

- **Tonalité without Immich, as a deployment rather than a possibility** (§3): the editing folder made a
  no-Immich configuration expressible; this makes it something you can run. `/photos` is created in the image
  and owned by the user Tonalité runs as, because Docker takes a fresh named volume's ownership from the
  image's directory at that path — a path the image does not have becomes root-owned, and the uid-1000
  process cannot write to it, which would have failed every import on a permission error. Verified with a
  two-line image: the chowned path writes, a root-owned one is refused. `deploy/standalone/` is the worked
  example — one root, no `immich_prefix`, no `[immich]` url, the folder a named volume, bound to loopback.
  Checked end to end on that exact config: session reports no Immich and no sign-in, an import lands at
  `2019/01.January/2019-01-02/IMG_1768.CR2`, an edit saves its XMP beside the original, `/open?path=` reopens
  it while a path outside the root is refused, and an export comes back as a 6024×4022 JPEG with
  `immichAssetId: null` — the upload is skipped and the file is always offered as a download. What is still
  missing is a way to *browse* the folder: import, Recent and a known path are the only ways in.

- **A photo can be imported without putting it in Immich** (§3): `POST /api/intake` only ever uploaded to the
  library, because an edit needs an original in a root and the library was the only kind of root there was. A
  root declared with no `immich_prefix` is now an *editing folder* — Immich can neither resolve into it nor
  be told about it — and `?to=folder` writes the photo straight there. The capture date still decides where
  it sits, since that is what makes a folder navigable, so the bytes go to a hidden `.incoming/` name inside
  the root, get ingested to read `capturedUnix`, and are renamed into the template's folder for that date;
  the same photo imported twice is one file, a different photo under a taken name gets `-1`. The home page
  offers the choice only where both exist, and where there is no Immich it no longer talks about sharing from
  Immich or pasting Immich links. Checked: against a server with an editing folder and no Immich — an import
  lands at `2019/01.January/2019-01-02/Imported_1768.CR2` (the file's own `DateTimeOriginal`, confirmed with
  exiftool, not the folder the fixture had been hand-placed in), importing it again returns the same asset
  key and leaves one file, a different photo of the same name becomes `-1`, nothing is left in `.incoming`,
  and an edit saved on the import writes its XMP beside the original in the editing folder; unit tests for
  the naming rule, for a prefix-less root being invisible to `mount_path` and `immich_path`, and for
  `Date::from_unix`, which is new in `tonality-template`.

- **The numbers behind a rendering** (§8): the histogram's corner triangles already knew how much of the
  picture was at white, but only as a tooltip on whichever rendering was on screen, which is no way to compare
  two of them. A **Measure** panel under the histogram now states it — at white, at black, and, once a place
  is probed, what that place holds in 0…255, in display-linear luminance and in stops from middle grey. The
  probe is kept in the picture's own frame, so a crop, a turn and the flip all read the same spot, and each
  side of the flip keeps its own reading: flipping to the compared version and back leaves **both columns on
  screen together**. *Copy* puts the table on the clipboard as text, which is how a measurement leaves the
  editor and reaches a bug report or a conversation. Nothing new is computed for the clipping figures — they
  are the counts the histogram pass already reads back — and the probe is one small `copyTextureToBuffer` on
  developedTex, queued at the histogram's own gate so it reads the picture as it then stood and costs nothing
  per frame. Checked: `web/scripts/measure-smoke.mjs` in Chromium — the probe reads a triplet and a stop
  figure, lifting the exposure raises both the probe and "at white", the flip brings a named second column
  that differs at the same place, and *Copy* yields the whole table. The first run of it also explained
  itself: the fixture's stored edit is an *old* one (`baselineEv 0`, `whiteEv 4.5`, `shoulderOrder 0`, kept
  renderable by the stored references of §7), so "As shot" — which uses today's defaults — sits 1.15 EV
  brighter and clips 14.5 % of the frame against the edit's 1.0 %. That difference was always there; this is
  the first time it could be read off rather than guessed at.

- **A version is the edit, wherever its files go** (§9): exporting to this device and then to Immich used to
  answer "already exported" and upload nothing — the device-only record matched on settings and was read as
  proof the file was in the library. An entry now counts as *in Immich* only when it names an asset there, and
  an export that finds its own record without one renders again under that version and uploads it, filling the
  entry in instead of making a second one. What tells two renders apart is the edit and the settings, which is
  also what the file name says: `-2048px`, `-p3`, `-q80` as they differ from a full-size sRGB JPEG at 92, so
  one version's files sit side by side instead of overwriting each other (quality is dropped for a TIFF, which
  has none, before it can split one file in two). Checked: the sheet driven in Chromium against a stub Immich —
  to the device, then *Also save to Immich* (one upload, one entry, `immichAssetId` filled in, the render time
  kept), then the same request again (answered from the record, nothing rendered or uploaded), then quality 80
  (a second file, `IMG_1768-v1-q80.jpg`, still version 1); unit tests for the version rule, the naming and the
  "in the library" test, and a sidecar round trip for recording one render twice.

- **Colour film, spectrally** (§7, "Colour film, spectrally"): FUJICHROME PROVIA 100F renders through its own
  data sheet — layer sensitivities, characteristic curves, dyes, light table — in the browser and on the
  server, from two tables the develop pass reads (`develop/slide.wgsl`). The licensed half of the chain is
  measured on the server from the operator's own copies of ISO 5-3 and ISO 7589 and served as a per-stock
  profile; a deployment without those files offers no stock. Checked: the pass agrees with `Slide::render` on
  the CPU within 0.06 stop over greys and saturated colours, and at amount 0 renders bit-identically to no
  stock; the uniform grew to 416 bytes, verified against the WGSL by naga; parity cases `slide-provia` and
  `slide-provia-mixed`. The stock replaces the neutral tone map; what it renders is then graded by the tone
  controls as a developed file is (`slide_tone`), the identity at their defaults. `Film.interlayer` is not
  part of a sheet's chain. *The first arrangement left those controls reaching the picture only through the
  neutral rendering, so at a full Amount they moved and did nothing — reported from the editor, and fixed.*
- **Named stocks** (§7, "Stocks"): ILFORD HP5 Plus and SFX 200, KODAK TRI-X 400 and 320, from
  the datasheets the owner supplied — spectral sensitivity and the characteristic curve's toe and shoulder.
  EASTMAN DOUBLE-X was traced and then dropped: its sheet's spectral curve stops at 420 nm and the owner found
  sources describing a strong response below that, so the held-flat trace would misreport the film. A named
  stock stands on its own sheet; where the sheet runs out, the stock is not offered.
  HP5's spectrogram was first read divided by its tungsten light; SFX 200's filter factors showed that wrong
  (×9 against the sheet's ×2.8 behind red) and it is now read as drawn. Checked: every fit within 0.015 density
  of its trace; Tri-X 400's speed point on ISO 400's (−2.701 against −2.699 log lux·s); each stock's red filter
  factor within 0.3 stop of its sheet; packing tests; parity `stock-hp5` and `stock-sfx-red` (21/21 pass);
  the six renderings of the tractor and the portrait, and SFX 200 against generic panchromatic behind red. In
  the editor a stock is a choice under its film type; the edit still names the stock.

- **Developers** (§7, "Developers"): adjacency through a low-resolution map of the whole frame, development N±2,
  compensation, grain per developer and a staining developer's grain masking. Checked: packing tests; an engine
  test of an edge (bright side 0.588 → 0.634, dark side 0.138 → 0.107, display-linear) and of a loupe tile given
  the whole frame's map (within 0.001); parity `dev-acutance`, `dev-staining-layers` and `dev-compensating`
  (19/19 pass); the tractor in each developer and at N±1, whole and in 100 % crops; the three editor smoke runs
  choose a developer, tungsten and N+1 and save them. Choosing the rendering already chosen no longer resets its
  settings.

- **Black and white under other light** (§7, "The scene's light"): daylight, tungsten, or the white balance's
  temperature. Checked: illuminants against colour-science's A and D50; tungsten's effect on a red and a sky;
  old edits without `light` read as daylight; the tractor in both film types under each light.

- **Grain** (§7, "Grain"): procedural, in exposure before the tone map, sized on a 35 mm frame and averaged by
  Selwyn's law where finer than a pixel. Checked: packing tests; parity `grain-mono`, `grain-film`, `grain-heic`
  identical browser to server (16/16 pass); a portrait developed at 1600 px and 5584 px with grain 0/40/80
  (midtones grainy, deep shadows and the bright fleece less so; the proxy softer, as expected); the three editor
  smoke runs set Amount 30 and Size 40 and save them. `tonality-dev develop` now passes black and white's table and
  demosaics at full size when asked for more than half the sensor.

- **Immich checksums:** Immich hashes file contents only for its internal library. External-library assets get `sha1("path:" + originalPath)` as their checksum, so checksum search can't find them. Resolution therefore relies on the date layout and filename search for external RAWs, confirms candidates by hashing the local files, and finds the Immich asset by `originalPath`.
- **Layouts that aren't the template's** (2026-11-06): a root's template is searched, not joined. `tonality_template::find_by_date_and_name` turns the folder part into one pattern per level — date tokens as their text (`{{W}}`/`{{WW}}`, the ISO week, among them), `{{MMMM}}`/`{{MMM}}` as any month name in English, French, German, Spanish, Italian, Portuguese or Dutch and any abbreviation of it, every other token (`{{album}}`, `{{hh}}`, an event) as anything — and matches folders case-insensitively, the exact join first so the usual layout costs what it did. When that misses, and Immich's filename search can't answer (or there is no Immich), the **name walk** (`find_by_name`, from #28) looks through each library for the exact name, bounded at 20,000 folders, newest first, hidden folders and symlinks left alone; whatever it finds is confirmed as the date path's finds are. Without Immich the picker's search walks the libraries too, by part of a name. So `2019/Holidays/` opens where the template says `2019/07.July/2019-07-04/`. This is finding an original for the editor, not a library: nothing is indexed or kept.
- **The histogram and overlays without WebGPU** (2026-11-06): in fallback, the view pass that draws the clipping and peaking overlays, and the histogram pass, don't run, so the server does what they do over the image its preview is about to encode (`tonality_worker::overlays`). Same bins (R, G, B and luma of the sRGB-encoded picture, 256 each), same white and black thresholds (half a code value from either end, on the brightest channel), same colours (red, blue, and the peaking yellow), same order. The 1,026 counts come back in an `x-histogram` header beside the JPEG, which the editor reads as it reads the GPU's. Focus peaking reads the focus mask made with the preview's proxy, taken through the lens correction and the geometry as the picture is. Toggling an overlay asks for a new preview. Checked by `fallback-overlays-smoke.mjs`: each channel counts every pixel, the pixels painted red are the clipped count (77,404 of 77,968 through JPEG), the editor's clipped share matches the server's (8.1 % against 8.11 %), and clipping and peaking appear when switched on.
- **Auto-edit, measured before it was built** (2026-11-06; ROADMAP "Context-aware auto-edit"): the textbook estimators are implemented from their papers (`tonality_color::auto`: grey-world, white-patch at the 99th percentile, shades-of-grey, grey-edge; Reinhard's log-average key for exposure) and measured on this library with two tools, before any Auto button. **White balance** (`tonality-dev autowb 150 <library>`), the angle to each camera's own as-shot light over 150 RAWs from 2003 to 2026: grey-world 4.59° median (p90 14.1°), white-patch 4.52°, shades-of-grey p=4 4.38°, **p=6 4.13° (p90 12.2°)**, grey-edge p=1 4.35°, p=6 5.26°; a third or fewer within 3°. The camera's estimate is not the truth, but it has its own metering to go on, and every statistical method sits 4–5° from it — the level the literature reports for them — so on a RAW that recorded an as-shot white balance, replacing it would usually make things worse. **Exposure** (`tonality-dev autotone 150 <library>`), against the owner's own Lightroom `crs:Exposure2012` on 150 photos: leaving exposure at 0 is within 0.11 stop of the person on average, while the key asks for +1.36 on average and correlates 0.30. Even recentred, damped and gated (the best of 35 settings, checked on a held-out half) it does worse than nothing: 0.133 against 0.101. The person set Whites and Blacks on 13 of 170 photos. So Tonalité's default rendering is already where its owner leaves a photo, and **no automatic adjustment is wired in**. The estimators stay, tested, for what has no as-shot light to keep: shades-of-grey p=6 is the one to use there. Face-weighted exposure (`key_ev`'s weights) could not be measured without the models in the tool and is not wired either.
- **Focus peaking, refined** (2026-11-06; ROADMAP "Subject-aware tools"): **Subject**, beside Focus peaking once the subject mask exists, peaks with the focus measure multiplied by the subject mask (`$lib/peaking`), so it answers "is the subject sharp?" rather than "where is anything sharp?"; the weighted mask replaces the focus mask's source, so the lens correction still moves it with the picture. **Eyes first**: while peaking is on, each face YuNet found has its eyes rated from the focus measure — the highest value within 15 % of the face's width of the eye's landmark, against the same threshold the view peaks at — and ringed over the photo, green when sharp, amber dashed when soft, largest face first, each with its score in its label. Checked by `web/scripts/peaking-smoke.mjs` on a portrait (both eyes rated, 87 % and 60 %; Subject takes the lit pixels from 1,038 to 471) and by eye in a crop that placed the rings on the eyes.
- **Immich is 3.2.0** on the server (floating `v3` tag). The API behaviour relied on is unchanged from 3.1.0. `GET /api/users/me` needs `user.read`, so the sign-in key needs `user.read, asset.read, asset.view, asset.upload, asset.update, stack.create`.
- **Uniform layouts** are mirrored by hand in `#[repr(C)]` Rust structs and checked against the WGSL by parsing it with naga in tests. `encase` 0.12 dropped glam support and `webgpu-utils` isn't needed: the browser packs uniforms with the same Rust code compiled to WebAssembly (`crates/color-wasm`).
- **Vulkan in containers** also needs `libegl1`, `libxext6` and `libx11-6` in the image; NVIDIA's ICD fails to initialise without libEGL.
- **Proxies (milestone 2)** use LibRaw's half-size mode (2×2 binning, no interpolation): 0.3–0.5 s for a 45 MP NEF, ~2 s for a compressed RAF. The GPU demosaic of milestone 5 replaces this.
- **XMP field names** follow the JSON parameters in PascalCase inside `sc:Sidecar/sc:Edit` (`sc:Ev`, `sc:TemperatureK`, …). The namespace URI is `https://sidecar.ls-tech.ca/ns/1.0/` and must never change.
- **Library root:** the external library's template starts at `/mnt/storage/Photography/Library`.
- **Lightroom-merged panorama DNGs** in JPEG XL, which LibRaw 0.22 can't decode, are read by `tonality_raw::linear_dng` (see below).
- **GPU ingest (milestone 5):** vkdt's highlight pyramid and RCD are ported to WGSL; RCD is split into five full-texture passes instead of vkdt's shared-memory tiles. X-Trans proxies use 3×3 binning on the GPU; full-resolution X-Trans (export, loupe) still uses LibRaw's Markesteijn on the CPU — a WGSL port of LibRaw's code is the remaining step. LibRaw is built with OpenMP (a Fuji RAF opens in 0.2 s instead of 1.7 s).
- **Export (milestone 6):** JPEG through `jpeg-encoder` (pure Rust, MIT/Apache + IJG) rather than mozjpeg. The worker streams NDJSON progress to the api, which relays it as SSE with `Last-Event-ID` replay. The outbox is reached through worker endpoints, so the api keeps `/cache` read-only.
- **Detail (milestone 7):** denoise and sharpening are implemented from the published methods (à-trous wavelets with square-root variance stabilization and a per-image noise estimate; Richardson–Lucy on luminance), not ported — vkdt's denoise depends on per-camera noise profiles. The worker keeps the last two full-resolution buffers for loupe tiles.
- **Internal library** roots can set `per_user = true`: Immich keeps a folder per user (storage label or id) before the template.
- **Entry points (milestone 8):** Android share target hashes in the service worker and opens `/open?sha1=…` (keeping the file, so a photo nothing matches can be imported from the pick page); desktop pastes an Immich link, resolved through `GET /api/assets/{id}`.
- **Development:** `./dev/serve` runs api + worker on the first free port from `127.0.0.1:8091`, the real library read-only, and a writable test copy under `testdata/cache/library`. It builds the `dev-serve` cargo profile (dependencies optimized, Tonalité's crates at `opt-level = 1`, incremental): touching `tonality-color` rebuilds in 2 s instead of 22 s. Each git worktree has its own target directory, server state and container; sccache shares compiled dependencies between them. `--web` adds Vite's dev server for live reload. See `docs/ARCHITECTURE.md`.
- **First live run (2026-09-15):** share → resolve → develop → sidecar → export → upload → stack, against the real external library. The Immich *admin* key is scoped without `asset.read`, so stacks can't be checked from the CLI — only in the Immich app.
- **Output space is a user setting** (§11), not a guess from `matchMedia`. It drives the develop uniform, the canvas, the loupe request and the export default together; the export sheet still overrides it for one export. The editor previewing in P3 while exports defaulted to sRGB was a real trap: saturated reds fit on screen and clipped in the file.
- **Tint direction:** the slider names what happens to the *image*, as every editor does. Positive tint moves the assumed illuminant toward green so the photo goes magenta. It shipped inverted and is fixed; `positive_tint_moves_the_illuminant_toward_green` pins it.
- **Where middle grey and white sit** (`PROCESS_VERSION` 3 and 4): `normalize.wgsl` puts sensor saturation at 1.0 linear, and the curve read middle grey at 0.18 of that and white at `0.18 × 2^4.5`. Both were wrong, and measurably: against the cameras' own JPEGs over **196 files, 11 bodies, 14 lenses, four brands**, a correctly exposed capture puts middle grey **1.15 stops lower** (so Tonalité rendered the camera's grey at −1.31 EV), and saturation sits **3.63 stops** over that grey, not 4.5 — so **no render ever reached display white**: 0 of 196 frames held a pixel there, and a blown window came out light grey. `Exposure::baseline_ev` (1.15) and `DEFAULT_WHITE_EV` (3.63) fix them; re-rendering all 196 puts grey at −0.01 EV and the brightest pixel on a clipping frame at 0.965 linear against 0.689. One constant for every camera deliberately — the per-body spread is barely larger than the spread within a body, and does not follow the exposure program. Both references are **stored per edit** (`baseline_ev`, `tone.white_zero_ev`) so an edit made before each bump renders exactly as it did and its sliders read where they were left.
- **What a blown highlight does** (`PROCESS_VERSION` 5): the output transform clips at display white instead of rolling the top tenth off with a tanh shoulder — that shoulder never reached white (a neutral blown pixel came out at 252 of 255, and a channel had to reach 1.2 to encode 255), and clipping per channel bleaches a bright colour toward white as film does, one channel reaching the ceiling before the next. Above that, **colour fades to neutral over the last stop** (`Tone::highlight_bleach`, from 0.5 display-linear, complete at white): a detector's receptors saturate one after another so a bright colour loses its cast before it gets there, where `tone_apply`'s luminance-ratio scale holds chromaticity to the ceiling and leaves a coloured band beside anything that reached white. Measured: a blown window goes from no white at all to 12.2% pure white, its bright-but-coloured pixels 34.7% → 23.4%, and **midtone saturation unchanged on every frame tested** — only the top stop moves. A coverage-driven control for neutralising fully clipped pixels was built first and withdrawn: once the white point is right those pixels render at white, where the bleach neutralises them anyway. An edit from before the bump keeps the highlights it was approved with.
- **The curve above middle grey** (`PROCESS_VERSION` 6): a straight segment in log-log — a stop of scene light for a stop of picture — meeting a shoulder `1 − (1 − t)ⁿ` that reaches white at `whiteEv` with no slope left over. Without a kink the knee is fixed at `(nH − W)/(n − 1)`, so the order is the whole choice, and it is **3** (`Tone::shoulder_order`), chosen from pictures. Against the logistic it replaces: a stop in is a stop out to +1.5 EV where the logistic held 0.74, paid for above +2.5 (0.42 against 0.50); on rendered frames local contrast in that band is 8–17% higher. Shadows are the logistic's throughout and are bit-identical. A fixed segment has no steepness for Contrast to set, so Contrast grades it as it grades a developed file, a power S-curve through encoded grey — the identity at 1, so grey stays where the segment puts it. An edit from before the bump keeps the logistic above grey. The uniform carries the shape in a new `tone_shape` lane and so grows to 432 bytes, verified against the WGSL by naga.
- **Lens correction (§15), from the file first:** a survey of this library found who writes what. Sony ARW
  (ZV-1, ILCE-7RM4) carries distortion, CA and vignetting tables; Fujifilm RAF (X100F) carries CA and
  vignetting; Lightroom's DNGs carry `WarpRectilinear`/`FixVignetteRadial` opcodes; Nikon DSLRs, Canon, Olympus
  and Panasonic carry only on/off flags or unverified tables, and phones only `GainMap` shading. Each reading
  was checked against a second source rather than assumed — Sony distortion and CA against Lightroom's opcodes
  for the same exposures (within a pixel) and against the camera's own JPEG (`tonality-dev camera-jpeg`: 36 of
  36 frames align better through the table), Fujifilm vignetting against Lightroom's to 0.3 %. Sony's
  vignetting table is left unused: the ZV-1 writes shading-corrected sensor data (its JPEG adds 0.00 EV at the
  corners where the table asks for 0.3–0.8), so applying it would correct twice. Everything converts into
  one radial model (`tonality_color::lens`), sampled into 64 knots for a separate lens pass
  (`shaders/client/lens.wgsl`, bicubic reads) that runs before develop — in the browser only when a lens
  setting changes, on the server after denoise and sharpening, with loupe tiles cropping only the source the
  tile reads. A zoom about the optical centre keeps blank edges out of the frame. ExifTool reads the tags in
  the same run as the AF point; `META_REVISION` re-reads cached metadata without rebuilding proxies.
- **lensfun for the rest:** the api fetches the database files from lensfun's repository on first start and
  monthly (`[lensfun]` in `tonality.toml`) and hands them to the worker, which has no internet route; cached
  metadata is re-matched when a newer database arrives. Lenses are matched on ExifTool's `LensID` among
  lenses that fit the body's mount, requiring the same focal range and maximum aperture. The crop factor is
  lensfun's for the body, not ExifTool's: a ZV-1 writes a rounded "24 mm" equivalent, and that 6 % showed up
  as the profile's radius being off against the camera's own JPEG. Only sensor mosaics get lensfun: a linear
  DNG a program made (Lightroom's merges) was corrected by it already.
- **JPEG XL linear DNGs:** Lightroom's panoramas since 2023 store linear RGB as JPEG XL tiles, which LibRaw
  0.22 can't open; `tonality_raw::linear_dng` reads the DNG structure and decodes them with `jxl-oxide`, a row
  of tiles at a time in parallel, averaged down to the size asked for (a 40 MP merge: 2.7 s). The tiles are
  tagged BT.2100 with the sRGB curve and must be rendered with a linear transfer to get the DNG's values back.
  Every other Lightroom-made DNG in the library (deflate float HDR merges, lossy-JPEG panoramas, Enhanced
  CFA) already decodes through LibRaw. Exports of merges wider than the GPU's texture limit are rendered at
  that limit.
- **Machine learning (`tonality-ml`, in progress):** its own program, not part of the worker, so a
  machine without the GPU for it never loads it and GPU memory comes back when it exits — burn only releases
  memory with its process. The worker will start it on demand with one end of a Unix socket pair as its
  stdin (framed JSON plus raw pixels, documented in `crates/ml/src/main.rs`); it exits after five idle
  minutes. burn on Vulkan (or Metal) through wgpu: no CUDA or other vendor runtime. f16 where the GPU has it
  (BiRefNet 1.0 s instead of 1.9 s on the A4000; 3.9 GB of GPU memory instead of 13), with LayerNorm weights
  kept f32. The model code in `crates/ml/src/models/` is generated by burn-onnx and committed, so builds need
  no Python. The weights ship only in the `-ml` image (`--target ml`): the Dockerfile's `ml-onnx` stages
  fetch them pinned by SHA-256 and convert two, and `dev/ml-models` uses the same stages to regenerate the
  code. Weights are found by the names the generated code gives them, so code and weights must come from the
  same conversion: the conversions are made reproducible (tf2onnx's constant names canonicalised, burn's
  random parameter ids stripped from the weight files) and pinned by hash, and the image compiles tonality-ml
  after importing. burn is a pre-release, pinned exactly. Tuned kernels and the driver's shader cache must live on a
  volume (`--cache`): without them each start recompiles for 30–90 s; with them it is ready in 1–6 s.
- **Masks (§15), the model-made kind:** the worker starts `tonality-ml` when a photo's masks are first asked
  for (`crates/worker/src/ml.rs`), develops the proxy at default settings — a normal-looking photo, what the
  models were trained on — and caches `subject`, `skin`, `face-skin`, `body-skin`, `hair`, `clothes` and the
  faces beside the photo's proxies, in the proxy's frame (oriented, before lens correction), keyed like the
  focus mask. `GET /api/assets/{key}/masks` lists them; `…/masks/{name}` is one as a PNG. In the browser,
  `$lib/masks` loads one as a texture and the editor lens-corrects it as it does the focus mask; the worker
  un-orients and corrects it to match the frame export, preview and loupe develop in. An adjustment names its
  mask (`EditParams.masks`, at most 8): the develop pass samples each mask and adds `wₖ ×` its exposure (in
  stops, before the tone map), white balance (camera-space gains), contrast and saturation (after the tone
  map). An edit without masks serializes as before, so no ETag, history id or export record moves, and no
  `ProcessVersion` bump was needed: an older Tonalité keeps masks it can't render, and entries a newer one adds
  (a `kind`) are carried and skipped here. The first masks on a new install take minutes while burn tunes
  itself to the GPU; after that a photo's masks take seconds, once.
- **The camera's rendering beside the edit:** the worker extracts the largest JPEG the camera embedded in a RAW
  (`JpgFromRaw`, `PreviewImage` or `OtherImage`, by ExifTool), copies the RAW's orientation tag onto it and
  caches it (`GET /api/assets/{key}/camera`). The editor's Camera toggle splits the view — the canvas keeps the
  left half (top on a phone) so everything drawn over it keeps its place — and is off while cropping or
  painting. Developed files have none: they are their own rendering.
  **The space that preview is in is attached on the way out.** A camera set to Adobe RGB writes its JPEGs in
  Adobe RGB and says so only in the RAW: the preview itself carries no profile, no `ColorSpace` and no
  `InteropIndex`, so every viewer guesses, and the guess is sRGB — which renders it under-saturated. The RAW
  does say it (`SourceSpace::from_tags`, D11), so an Adobe RGB profile goes on when it says so and the
  preview carries none of its own; a profile the camera wrote always wins. The pixels are not touched. The
  cache has its own `CAMERA_GENERATION` for this, since what invalidates it is the labelling rather than how
  a RAW decodes.
- **Mask edges (§15):** a layer's optional `edge` (width, feather, shift) blurs its finished mask — after the
  range and the strokes — over up to 5 % of the long edge and thresholds it again: the threshold moves the edge
  out or in (0.5 ± 0.45), the ramp around it sets how soft it is (feather 0 keeps it crisp, only moved and
  smoothed). Averaged down so the Gaussian's radius is at most 16 texels, in 16-bit textures so a moved
  threshold doesn't band; render passes (`client/mask_edge.wgsl`), since r8unorm can't be a storage texture.
  The browser's painter and the worker run the same passes from one plan (`MaskEdge::plan`, through wasm).
- **Depth effects (§15): lens blur and haze by distance.** A pass between the lens pass and develop, on
  camera-native linear light, so a blurred highlight spreads as the light it is and haze is light in the scene
  before white balance sees it (`shaders/depth/effects.wgsl` and three `client/depth_*.wgsl` entries, the same
  WGSL in the browser and the worker; uniform packed by `tonality_color::depth::pack`, 64 bytes). *Haze*:
  transmittance `t = exp(−τ·(1 − nearness))`, τ up to 3 at ±100; adding mixes toward the airlight, removing
  inverts that with t floored at 0.2. The airlight is the mean camera RGB of the farthest 3 % of the photo,
  estimated by the worker with the depth mask (`depth.json`, listed with the masks; `MASK_REVISION` 3).
  *Lens blur*: the circle of confusion is linear in the difference in nearness from the focus (Depth Anything
  gives inverse depth, which a thin lens's blur follows), minus half the depth of field, up to 2.5 % of the long
  edge. It is gathered at a scale where the largest disc is ≤ 16 texels (downsample with the haze, a
  160-sample golden-angle gather, then compose at full resolution), so a wide blur costs the same at any size.
  A sample counts if its own disc reaches the texel; a farther one only as far as the texel's own disc, so a
  sharp subject doesn't take in the blurred background behind it, while a nearer blurred one spreads over what
  is behind it (its share is kept in alpha and lets compose blur a sharp pixel it covers). Samples weigh by the
  inverse of their disc's area, so a bright point becomes a bright disc. A loupe tile is developed with the
  blur's reach of margin, its corner on the gather grid, and matches the whole (engine test). Tap to focus
  reads the depth mask under the tap. `EditParams.lensBlur` (amount, focus, range) and `haze` are left out when
  off. Measured on the tractor photo's server previews (edge energy, higher is sharper): focus near → fence,
  cab and trees 2.3, 2.5, 2.6; focus on the cab → 3.4, 10.8, 3.8; unblurred 5.3, 11.1, 13.8.
- **The depth map's edges are the photo's** (§7, "Depth"): the model's map is 518², so stretching it to the
  frame leaves a step smeared over a couple of its texels and a blur's edge drifts off the subject into a halo
  — visible around hair and thin branches. `client/depth_refine.wgsl` upsamples it against the photo instead
  (joint bilateral upsampling, Kopf et al. 2007, from the paper): 25 taps a texel apart, each weighted by
  distance and by how closely the photo's luminance there matches the photo's here, so depth steps where the
  photo steps and stays smooth where it does not. It depends on the photo and the map alone, not on any
  slider, so both engines render it once and keep it; it is capped at 2,048 on the long edge, four times the
  model's own. One pass takes most of an edge's error out rather than all of it — the texel being repaired is
  itself a tap — which is what the engine test holds it to, along with leaving flat regions and fine texture
  alone. Checked in the browser with `web/scripts/depth-edges.mjs`.
- **Depth masks (§15):** Depth Anything V2 *Small* (Apache-2.0; Base and Large are CC-BY-NC and excluded),
  simplified at 518² like BiRefNet and imported by burn-onnx, gives relative inverse depth: no unit, no fixed
  origin. `Ml::depth` stretches it between the photo's own 1st and 99th percentiles to 0–255, near white, and
  the worker caches it as `depth` with the other masks (`MASK_REVISION` 2, so cached sets are made again once
  with it). f16 stays within 2.4 % of f32's span at worst, 0.2 % on average, and runs in about 100 ms on the
  A4000. On its own the mask is a far-to-near gradient; a layer on it usually carries a `range`
  (`MaskAdjustment.range`: from, to, feather, 0–100 of the mask's value), which the brush composite applies
  when it seeds the layer from the model's mask (`in_range` in `client/brush_composite.wgsl`, the same pass
  in the browser and on export), so strokes still add to or take from the band it selects, and the develop
  pass is unchanged. A new depth layer starts as the nearer half (50–100, feather 15). A mirror's reflection
  sits at the mirror's distance, where Apple's Portrait matte counts it as subject.
- **Crop and straighten (§15):** `tonality_color::geometry` turns `EditParams.geometry` — quarter turns, a
  mirror, straighten, Vertical and Horizontal keystone (a virtual camera tilt of up to 30° with a focal length of
  0.8 picture diagonals, Aspect for the stretch that leaves), and a crop — into one projective map from the
  output to the lens-corrected picture. It is applied *after* develop, which is per pixel: the editor's view
  pass samples the developed texture through it (and the histogram counts the output's pixels through it); the
  worker's warp pass (`shaders/server/warp.wgsl`, bicubic) resamples the developed texture for export, the
  fallback preview and loupe tiles, with the pending orientation folded into the same matrix. So nothing
  upstream of develop changed and no parity case moved. The crop is stored in the straightened plane, in
  fractions of the picture, and is fitted by the same Rust code on every change (through wasm in the
  browser): a crop nobody drew is the largest of the photo's shape (or the locked ratio) the picture fills,
  and follows the straighten back and forth; a drawn one keeps its place and only shrinks as it must. The
  loupe's centre is in the output when the edit has geometry. Absent `geometry` means none and isn't
  serialized, so no ETag moved; a 0.4 app ignores the field (shows the photo uncropped) and its merge-on-save
  keeps it.
- **Mask layers (§15):** a layer now reaches every light and colour control: Whites and Blacks blend the
  tone map's parameters toward the layer's at its weight, the colour mixer's values add, and a layer curve
  (`curve`; Highlights and Shadows are its 25 % and 75 % points, as globally) is applied after the global
  curve from a row of an 8 × 4,096 `r32float` texture — `MaskParams` grew to 1,568 bytes. The develop
  shader's tone stage is split (`tone_*_curve_in` → curves → `tone_apply`) so the curves sit between;
  results without layers are bit-identical. New fields are left out at their defaults, so a layer using
  only 0.4's fields is stored as 0.4 stored it and still renders there; one using new fields is carried and
  skipped by 0.4. Two parity cases cover layers on a RAW and on a developed file.
- **Brushes (§15):** `strokes` on a layer (radius as a fraction of the long edge, feather, flow, points),
  over a model's mask or on a `brush` layer that starts empty. Points are stored in the photo before lens
  correction — the models' frame — so a stroke stays on what it covered whatever the lens, crop or
  straighten later do. Rasterized by `client/brush.wgsl` (each segment a capsule, blended `max` into a
  coverage target, so one stroke lays its flow down once) and `client/brush_composite.wgsl` (paint
  `b + (1 − b)c`, erase `b(1 − c)`), into `r8unorm` at the proxy's size in the browser and up to 4,096 px on
  the worker, then moved by `client/lens_mask.wgsl` — the lens pass as a render pass for one-channel targets.
  While a stroke is painted the editor doesn't develop the photo per move: at its first point it develops
  the photo twice — without the layer, and with it at full weight everywhere (an empty mask, inverted) — and
  each frame draws only what the finger added since the last, lens-corrects only that area of the mask, and
  blends the two renders by it there (`client/mask_preview.wgsl`). That is exact where the mask is 0 or 1;
  in a soft edge it blends results rather than parameters, which measured 0.04 levels from the exact render.
  The histogram, whose readback costs a phone frames, waits until the brush is off. On the A4000 the GPU had
  run a median 200 ms behind the finger; now it keeps up. When the finger lifts, the editor stores the stroke simplified (Ramer–Douglas–Peucker at a tenth of
  the radius) and rounded to 1e-4, and repaints from what was stored, so the editor shows what export renders.
- **Interaction:** slider rows allow vertical panning and claim a touch only after 4 px of sideways travel, so the tool panel scrolls. Holding a slider no longer hides the editor chrome — the histogram is exactly what you want to watch while dragging.

