# A model of camera rendering (2026-11-27)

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

Kept per photo (`tonality-camfit extract`), about 0.3 MB:

- **The scene**, as Tonalité sees it before any look: linear Rec.2020, white balance as shot, lens corrected,
  baseline exposure applied, 256 px on the long side, half floats, with the RAW's clipping as a mask. Not
  Tonalité's rendering: a model of the camera fitted to this stays valid whatever Tonalité's defaults become (the
  tone rendering pad has already moved them once).
- **The camera's rendering**: its embedded JPEG, decoded from the space it was written in to linear Rec.2020,
  aligned to the scene (turn and shift found), on the same grid, half floats.
- **Everything the file says**: every tag ExifTool reads (text), the binary ones that describe rendering (Nikon's
  `ContrastCurve`, a DNG's profile), the lens profile used, and the alignment's quality.

At 0.3 MB, the 98,000 RAWs of 2010–2026 take about 30 GB, against 2.4 TB as files. Sharpening and noise reduction
need full resolution and are not kept: they are Detail's, not colour's.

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

1. Extract the 2021–2026 records from the copies on the scratch disk; check every one (count, sizes, a sample
   re-measured against the first run).
2. Delete those copies.
3. Copy and extract 2010–2020 (57,700 RAWs, 1.27 TB), year by year.
4. Fit the stages per photo, then the hierarchy; validate as above.
