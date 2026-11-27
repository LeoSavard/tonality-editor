# Camera colour fit (tonality-camfit, 2026-11-26)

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

## Results

(Filled in when the 2021–2026 run is done.)
