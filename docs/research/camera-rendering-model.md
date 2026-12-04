# A model of camera rendering (2026-11-27)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The owner asked for a method that extracts as much as can be learnt from each photo, kept in a form that serves
cameras and settings Tonalité has never seen — so the RAW copies can go and earlier years be studied — and whether
a ΔE of 0 can be reached.

## Can ΔE reach 0?

No model that starts from the RAW can, and the data says where it stops. For 200 photos per group, a 17³ table fitted
to each photo's own pixels — the best any colour-to-colour mapping could ever do for that photo — and tested on its
other pixels (`tonality-camfit floor`):

| Camera | Style | Tonalité's defaults | Shared table (`fit`) | Own table, own pixels | Own table, other pixels |
|---|---|---|---|---|---|
| Nikon D3 | Neutral | 2.57 | 1.45 | 0.93 | 0.94 |
| Nikon D5 | Neutral | 4.24 | 2.22 | 0.92 | 0.93 |
| Nikon D5 | Portrait | 4.83 | 1.28 | 1.10 | 1.10 |
| Sony ZV-1 | Standard | 5.04 | 2.53 | 0.67 | 0.68 |
| Sony A7R IV | Standard | 4.29 | 3.23 | 1.15 | 1.16 |

(Mean OKLab ΔE ×100 per photo; the shared table's figures are on held-out photos.)

- **Between the shared table and the photo's own (≈ 0.5–2)**: what changes from photo to photo — settings, the
  camera's per-shot decisions, the light. A model of settings and scene can win much of it back.
- **Under the photo's own table (≈ 0.7–1.2)**: what no colour mapping can express — processing that changes across
  the frame (local tone mapping: Active D-Lighting, DRO; vignetting control), noise, demosaicking, a pixel of
  misregistration. A spatial model (local tone, radial gain) can take part of it.
- **What nothing can take**: what the camera threw away — a JPEG's 8-bit steps (≈ 0.25 per pixel, less averaged),
  its compression, colour it clipped — and what it decided from information the RAW doesn't keep.

So the target is the floor, about 1 for a global model and somewhat below with a spatial one. Exactly 0 is only the
JPEG itself.

## The method

### 1. One permanent record per photo — the RAW no longer needed

Kept per photo (`tonality-camfit analyse --records`; the format is `crates/camfit/src/record.rs`), about 0.58 MB:
half-float planes on one grid, 192 px on the long side, oriented and aligned to each other.

- **`scene`**: the sensor's own linear RGB before white balance (the as-shot multipliers and the calibration are
  in the header, to apply it as the develop shader does), distortion and lateral CA corrected. Not Rec.2020, not Tonalité's rendering:
  a body's own matrix can be fitted from it, and a model fitted to it stays valid whatever Tonalité's defaults
  become (the tone rendering pad has already moved them once).
- **`vignetting`**: the gain the lens profile would apply, kept apart: the scene keeps the lens's falloff. A
  body's profile is fitted with the lens's effect taken out, and a lens's own effect (falloff, and colour cast
  once enough photos share it) measured against it.
- **`clip`**: the share of each cell's sensor pixels at the clip level.
- **`camera`**: the camera's embedded JPEG, linear Display P3 (negative where Adobe RGB leaves P3), turned and
  shifted onto the grid.
- **`render`**: Tonalité's defaults, as the first study compared.
- **The header**: every tag ExifTool reads (`-G1 -a -u`, binary ones base64 — Sony's tone curve, Nikon's
  maker-note blocks, a DNG's profile), the camera's colour data as Tonalité reads it, the lens profile, the
  orientation and the alignment.

The 98,000 RAWs of 2010–2026 take about 57 GB, against 2.4 TB as files. Sharpening and noise reduction need full
resolution and are not kept: they are Detail's, not colour's. `tonality-camfit verify` reads every record back
and checks it against its measurement.

### 2. A model in stages, as cameras render

Each photo's pair is explained by a short chain, each stage a small set of numbers fitted per photo:

1. **Tone**: a curve from scene luminance (in stops from grey) to output, and where it acts — on luminance or on R, G
   and B (the tone rendering pad's X and Y, measured rather than chosen).
2. **Colour**: hue, chroma and lightness changes as a function of hue, chroma and lightness in OKLCh — the shape of a
   DNG profile's HueSatMap and LookTable, which Tonalité already reads (`tonality_color::dcp`).
3. **Local tone**: output luminance as a function of the pixel's luminance and its neighbourhood's at two or three
   scales — where Active D-Lighting and DRO live.
4. **Radial gain**: brightness against distance from the centre — vignetting control.

A photo then becomes a parameter vector θ of a few hundred numbers, its residual a figure of how well it is
explained.

### 3. From settings to parameters — what carries to the unseen

θ is predicted from what the file says, in a hierarchy: **maker** (Nikon's colour science is shared by its bodies) →
**style** (Neutral, Portrait, Standard…) → **body** (a small offset), with **settings** as effects shared across a
maker's bodies (Nikon's Contrast +1 does the same on a D3 and a D5; a number-valued setting is a slope, so a value
never seen is interpolated) and the scene's own statistics (its brightness, its light) as covariates, so a setting
is weighed on the same colours rather than on different photos. Each level carries its uncertainty.

For a camera never seen: its maker and style; for a maker never seen: the pooled typical camera. And every RAW
still carries its own JPEG, so a new photo's own fit (Match the camera) can be shrunk toward the prediction —
the prediction where the photo says little, the photo where it says much.

### 4. Validation that tests the unseen

- **Leave one body out**: fit without the D5, predict the D5. The figure that says how a new camera will fare.
- **Leave one setting value out**: fit without Contrast +2, predict it from the slope.
- **Held-out photos** inside a group, as now.

### 5. The run

1. Extract the 2021–2026 records from the copies on the scratch disk.
2. Extract 2010–2020 (57,700 RAWs, 1.27 TB) reading the library in place, mounted read-only: the analysis reads
   each RAW whole, once, in path order — what a copy does — and writing 1.27 TB to the shingled scratch drive
   would have taken longer than the extraction (the first copy ended at 34 MB/s). Photo ids depend only on the
   path under the year folders, so both runs fill one record set. There are no RAWs before 2010.
3. `verify` every record; then delete the 2021–2026 copies (1.15 TB).
4. Fit the stages per photo, then the hierarchy; validate as above.

## First results: the colour matrices (2026-11-29)

`tonality-camfit matrices` (`crates/camfit/src/matrix.rs`) fits, per body and picture style, `camera ≈ T(e · D ·
C · scene)` on the centre of the frame (radius < 0.55 of the half-diagonal): `C` is Tonalité's colorimetric matrix
for the photo (its calibration at its white balance), `D` a white-preserving 3×3 — the camera's look relative to
colorimetric, comparable across sensors — `T` one tone curve on R, G and B, `e` one exposure per photo. 96,551
records, 31 groups of 40 or more photos; one photo in five held out.

Checked first against Tonalité's own default render (`CAMFIT_TARGET=render`): `D` comes out the identity within 0.03
and the error is 0.8, so the colorimetric side is right. (A first run read the scene plane as white-balanced; it is
the sensor's RGB before white balance, as the ingest divides the balance out after its demosaic.)

- **The camera's tone curve and an exposure carry nearly all of it.** With `D` held at the identity — Tonalité's
  colours, the camera's curve, one exposure per photo — the held-out error at the centre is 0.9–2.1 for every group
  (Tonalité's defaults over the whole frame: 2.5–5). Fitting `D` takes off only 0.02–0.3 more (Monochrome aside).
- **Looks are close to colorimetric** as 3×3 matrices: 0.3–1.1 ΔE from the identity. Chroma of `D` alone: Nikon
  ×1.0–1.24 (Landscape, Portrait and the D5's Portrait the most), Fujifilm ×0.80–0.97 (Pro Neg. Std ×0.84, Classic
  Chrome ×0.85), Canon ×0.87–0.96, Sony ×1.0–1.07. Saturation also lives in the curve: an RGB curve with more
  contrast saturates on its own, so Vivid's ×1.01 understates it.
- **Groupings are weak at this level.** Mean distance between looks: Fujifilm's styles among themselves 0.48, Nikon's
  0.6–0.74, Nikon to Fujifilm 1.09. One Nikon style across bodies (0.74) is no closer than styles on one body (0.62).
  What tells styles and makers apart is not a 3×3 matrix but the curve and hue-dependent changes — the next stage.
- **A body never seen**, fitted on the other bodies of its maker and style: Nikon 1.3–2.5 against 0.8–1.8 for its
  own fit (0.1–1.4 more); Sony A7R IV from the ZV-1 2.24 against 1.84.

## The tone curves (2026-11-29)

`tonality-camfit curves` (`crates/camfit/src/curves.rs`) fits the same model per body and style (at most 3,000
photos a fit), and Tonalité's own default curve from the render each record keeps, at the same pixels. Each curve is
read anchored at mid-grey (the input that comes out at 18 %). Output sRGB-encoded; grey is 0.46. Groups of 200 or
more photos, Monochrome aside:

| Stops from grey | −3 | −2 | −1 | +1 | +2 | +3 |
|---|---|---|---|---|---|---|
| Tonalité's default curve | 0.12 | 0.20 | 0.31 | 0.64 | 0.86 | 0.99 |
| Cameras, mean | 0.09 | 0.17 | 0.29 | 0.65 | 0.82 | 0.95 |
| Cameras, range | 0.05–0.15 | 0.12–0.23 | 0.26–0.34 | 0.60–0.69 | 0.74–0.87 | 0.88–0.98 |

- **Cameras put shadows deeper and roll highlights off later than Tonalité.** Tonalité lifts the shadows (0.12
  against 0.09 three stops under grey) and reaches near-white (0.97) 2.7 stops over grey, where the cameras' median
  is 3.3 (2.8–5.7). Contrast at grey is about the same (Tonalité 0.160; cameras 0.125–0.223). A lifted shadow and an
  early shoulder read as a flatter, duller picture — what the owner noticed.
- **Distance from Tonalité's curve** (mean encoded difference, −6 to +3 stops, ×100): 1.5 (D3 Neutral) to 5.0 (Canon
  User Def. 1); Nikon Neutral and Fujifilm Pro Neg. Std closest, Nikon Vivid and Canon Standard furthest.
- **Curves are where styles differ.** Between Nikon's curves, the same style across bodies is 1.66 apart and different
  styles on one body 2.41: the style sets the curve more than the body does (the reverse of the matrices). Fujifilm's
  film simulations share nearly one curve (0.63 apart): they differ in colour, not tone.
- **Settings, against the measure's noise** (two halves of one value):
  - Active D-Lighting Auto: contrast at grey down by 0.02–0.07 and 0.2–0.5 stop more highlight room (D7000 Neutral
    2.54 apart against 0.04; Standard 2.09 against 0.09; D3000 Landscape 4.45 against 0.16).
  - Fujifilm's DR100/200/400: no change to the curve's shape (0.13–0.19 against 0.11–0.26). The setting works by
    exposure (the sensor kept under its clip), not by a different curve.
  - Fujifilm Highlight Tone −2: a small softening (0.46 against 0.09).
  - Canon Contrast −4: very flat, near-white 5.7 stops over grey.
  - Sony's DRO is confounded: the ZV-1's "DRO Off" photos (Dec 2024–Jun 2025) carry a different colour matrix and
    white-balance tables in their files than its "DRO Auto" ones, with the same firmware: another unit, or another
    calibration. Not separable from the files.
- How deep the shadows go below 0.05 is not measured: pixels under 4 % in the JPEG are left out, so the curve below
  that is extrapolated.

Not yet done: the hue-dependent stage (colour as a function of hue, chroma and lightness), where the film
simulations should come apart.

## After the model

- **A standard profile per body**: from the levels above, the body's own matrix, tone and colour per style, with
  each lens's effect (falloff from the profile; any residual cast shared across bodies) taken out first.
- **JPEG-only cameras**: for photos with no RAW, the fitted models run backwards — from a camera's JPEG to an
  estimate of its scene — to recover range the JPEG's tone curve compressed (shadows and highlights), with the
  model's uncertainty saying how far that can be trusted.
