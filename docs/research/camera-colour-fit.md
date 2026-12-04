# Camera colour fit (tonality-camfit, 2026-11-26)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The owner asked for a tool that maps each camera's own colour rendering as a 3D table from hundreds or thousands
of photos, then relates it to the settings recorded in each RAW — run on this machine, standalone so it can become
a module of Tonalité. It is `crates/camfit` (binary `tonality-camfit`); this note is its method and its results.

## Why a table, and what it can't hold

Match the camera (docs/research/match-camera.md) fits one photo with global controls; what it leaves is mostly a
camera's colour styling — Picture Control, Creative Style, Film Simulation — which shifts each hue differently.
A 3D table holds exactly that, and a camera's embedded JPEG beside every RAW gives a pair for free. What no table
holds: processing that changes across the frame (Active D-Lighting, an iPhone's local tone mapping), the camera's
sharpening and noise reduction, and clipped colour turning white where Tonalité keeps it (see `colour-system.md`).

## Method

**Per photo (`analyse`).** Tonalité's render of the RAW at the editor's defaults (`EditParams::default()`: what a
new photo opens with), through the engine on this machine's GPU, output in Display P3. The camera's largest
embedded JPEG (ExifTool's `JpgFromRaw`, `PreviewImage`, `OtherImage`), decoded and taken from the space the RAW
says it is in — read exactly as Tonalité reads it (`tonality_raw::decoded::exif`'s ungrouped tags) — to linear
Display P3. Both area-averaged, in linear light, to 192 px on the long side; the JPEG turned to stand as the
render stands (all four quarter turns tried) and placed within ±3 px by the correlation of log luminance, which
must reach 0.9 or the photo is set aside. Up to 6,000 pairs (Tonalité's colour → the camera's, P3-encoded) away
from edges (a pixel of misregistration there would read as a colour change), clipping and black. The settings
read per photo are listed in `crates/camfit/src/exiftool.rs` (`SETTING_TAGS`).

**Per group (`fit`).** A group is a camera model and its picture style. Its table (33³, Display P3, the sRGB curve:
the LUT tool's `LutSpace::DisplayP3`) is the change target − input, spread trilinearly over the grid and smoothed
by least squares (a neighbour term, and a faint pull to no change, so cells no photo reached fade to the
identity), then refined twice on what the trilinear reading leaves. Every photo weighs the same. Four photos in
five (by id, so the split never changes) fit it; the fifth tests it.

**Settings.** In a group, every setting with at least two values on enough photos gets a table per value; how far
apart those tables are over the group's colours (the effect) is set against how far apart two halves of the
commonest value's photos are (the noise of the measure). A white balance given in kelvin counts as one value.
A number-valued setting (contrast −3…+3 and the like) also gets a straight line per cell through its values'
tables, tested on held-out photos against the group's single table.

**Distances** are mean OKLab ΔE ×100 per photo, then averaged over photos.

## Running it

```
tonality-camfit scan    --library /library --years 2021-2026 --manifest /scratch/camfit/manifest.tsv
tonality-camfit copy    --library /library --manifest /scratch/camfit/manifest.tsv --to /scratch/raw
tonality-camfit analyse --raw /scratch/raw --out /scratch/camfit/out
tonality-camfit fit     --out /scratch/camfit/out
```

The library is mounted read-only into the container, and `copy` refuses a destination that overlaps it. `analyse`
writes each photo's outcome as it happens (`images.jsonl`, `failed.jsonl`) and resumes where it stopped.

## Found while building it

- ExifTool's `-q` silences the `{ready}` that ends a `-stay_open` reply: every worker waited for ever on the first
  photo. Never used now, and a watchdog kills a request past two minutes.
- A Nikon may state Adobe RGB only in its maker note (`Nikon:ColorSpace`); reading EXIF's group alone took it as
  sRGB. The space is now read with Tonalité's own ungrouped query.
- Apple's ProRAW DNGs are linear (already demosaicked): no mosaic for the GPU path, recorded as not measured.
- **Lens geometry (2026-11-28).** The whole-library extraction failed to line up 1,683 photos, mostly Nikon D7000
  NEFs (6 % of that body) in runs of consecutive frames. The owner suspected the older bodies' 12-bit encoding; the
  tags said otherwise (encoding identical between failed and measured photos of each body; ISO no different). The
  cause was the analysis: lensfun's profile describes the bare lens, and a camera's JPEG keeps the distortion
  unless the camera corrected it (Nikon's Auto Distortion Control is off by default). Correcting the render warped
  it away from the JPEG — the AF-S DX 18-140 mm most of all — and the photos that passed carried the same error at
  their corners. Now, with a lensfun profile both geometries are tried and the better kept (a file's own profile is
  what the camera applied, and is kept); placement is judged without the vignetting correction (Nikon's Vignette
  Control corrects only part of it), on pixels neither picture crushed or clipped, with a rank correlation as a
  second way to pass. Of the 1,683: 1,047 then lined up (the D7000's 744 at a median dE of 3.50, against 3.36 for
  its photos that always measured; 666 of them as shot). The rest show something else in their JPEG (multiple
  exposures, in-camera crops: median rank correlation 0.59). The library was extracted again with the fix
  (`library-v2`), and a whole-frame score (crushed and clipped pixels included) added as a third way to pass,
  which brought back 240 of 314 photos the stricter score had dropped. Final: 96,551 photos measured, 1,188 not.

## Results (2026-11-27)

The owner's library, 2021–2026: 40,060 RAWs copied to the scratch disk (1,146 GB, none failed), **39,770 measured
(99.3 %)** at 3.4 photos a second; 39,456 rendered with the editor's lens correction. Not measured: 246 whose JPEG
and render don't line up (multiple exposures, in-camera crops), 31 nearly black or blown, 13 Apple DNGs with no
mosaic. The first run, without lens correction, failed 931 at alignment (759 of them Sony ARWs, whose JPEG has the
camera's distortion correction); kept as `out-v1` for comparison.

Mean OKLab ΔE ×100 per photo, on held-out photos (one in five):

| Camera | Style | Photos | Held out | Defaults → camera | With the table |
|---|---|---|---|---|---|
| Nikon D3 | Neutral | 22,680 | 4,527 | 2.55 | 1.45 |
| Nikon D5 | Neutral | 10,087 | 2,008 | 4.28 | 2.22 |
| Nikon D5 | Portrait | 143 | 38 | 4.85 | 1.28 |
| Nikon D5 | Standard | 20 | 4 | 3.98 | 1.15 |
| Sony ZV-1 | Standard | 6,351 | 1,184 | 5.06 | 2.53 |
| Sony A7R IV | Standard | 426 | 77 | 4.20 | 3.23 (1.95 following Saturation) |

What the settings do (effect between the values' tables, against the measure's noise):

- **Sony's Dynamic Range Optimizer** (ZV-1: 4.87 against 0.07) — local tone mapping, which one table can only
  average: Sony photos with DRO on keep the largest residual.
- **Nikon's Vignette Control** (D3 1.47, D5 2.82 against ≤ 0.07): Tonalité's lens correction removes all the
  vignetting lensfun knows; the camera's Normal removes part of it.
- **A7R IV: DRO and Saturation changed together** (Auto with 0, Off with +32 on every photo): inseparable here; a
  table following Saturation brings the held-out error from 3.23 to 1.95.
- **White balance mode** (D5 4.04) and **high-ISO noise reduction** (D3 1.13): large, but confounded with the
  scene — the mode follows the light (Incandescent indoors, Cloudy out), and each value's table is fitted on
  different colours. The noise measure (two halves of one value) does not control for that. Candidates, not
  findings.

Where the tables and report are: `/mnt/scratch/camfit/out/` (`report.md`, `fit.json`, `luts/<camera>/<style>.cube`,
Display P3). They are derived from the owner's photos and stay off the repository.

## Next

- A settings analysis that controls for scene content: per-photo regression with the settings as factors over the
  same colours, rather than tables fitted on different photos.
- Nikon's `ContrastCurve` (the Picture Control's tone curve, stored in each NEF) decoded and compared with the
  fitted tables' neutral axis.
- In Tonalité: a fitted table offered for the camera and style a photo was taken with (Match the camera, or the
  LUT tool's list).
