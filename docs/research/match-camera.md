# Match the camera (2026-11-20)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The owner asked to dissect the camera's own rendering of one photo (`_DSN5639.NEF`, Nikon D5, ISO 3200, a child in
a white helmet under street light) and make the RAW look like it with the editor's tools — and, if there is a
method, to make it one click. There is: **Match the camera**, beside "Camera's rendering" (`web/src/lib/editor/
match-camera.ts`, glossary entry `match-camera`).

## What the camera did

Tonalité's defaults against the camera's JPEG, both made 240 px wide and compared pixel for pixel (they line up
with no shift). The camera's JPEG is **Adobe RGB** (the worker attaches the profile, `crates/worker/src/camera.rs`);
read as sRGB it looks paler and differently toned, which misled the first measurement here.

| | Tonalité default | Camera |
|---|---|---|
| deep shadows (2nd percentile, encoded luminance) | 0.028 | 0.014 |
| shadows (10th) | 0.046 | 0.025 |
| mid grey (50th) | 0.108 | 0.103 |
| upper mids (90th) | 0.303 | 0.352 |
| mid-tone saturation | 0.58 | 0.77 |
| brightest 0.5 % | (1, 1, 0.93) | (1, 1, 1) |

- An **S-curve** through the same mid grey: darker shadows, brighter upper mids.
- **More colour**, and colour that **depends on lightness**: the helmet (bright) close to neutral, the shadows and
  the ground keeping the street light's warmth. A single white balance and a single saturation can't do both — a
  first fit that tried (white balance by Newton's method on temperature and tint) went warm all over (7118 K).
- **Bright colours run to white**: a camera's curve acts on R, G and B apart; Tonalité's keeps each pixel's colour
  (DESIGN.md §7, module 4).
- Its own sharpening and noise reduction (visible on the lettering and the knit).

## The method

Everything is fitted with the editor's own controls, so the result is an ordinary edit:

1. **Tone curve.** For each level of the render's luminance (sRGB-encoded Y), the camera's median at the same
   pixels in 48 equal-count bins, made non-decreasing by pooling adjacent violators. The curve's points go at the
   photo's own luminance quantiles (3, 15, 35, 60, 82, 95 %), plus black and white.
2. **Colour**, in OKLab: `c ≈ k·r + Σ wᵢ(L)·gᵢ` — the camera's a, b as the render's scaled (**Saturation**,
   k = 1 + s/100, applied before grading) plus a shift weighted by lightness (**the three colour grading wheels**,
   whose weights at the defaults are exactly `wᵢ`, and which add exactly `gᵢ`: `develop/grading.wgsl`). Linear in
   its seven unknowns: least squares through the normal equations, with a small ridge so a range the photo hardly
   has gets no wheel. Solved, rendered, solved again on the result (rounding to the sliders and clipping).
3. **Tone curve again**, on the colour as fitted: each point's output moved to where the camera has it.

**White balance stays as shot** — the camera's own multipliers; the wheels together carry any overall shift. The
look (white balance, exposure, tone, mixer, saturation, grading, presence, film, black and white, grain) starts
from the photo's defaults; crop, lens, detail, retouch, masks and depth effects are kept. The renders are the
server's (`POST …/preview`, the export's pipeline) at 720 px, made 240 px for comparing: five renders, about a
second on the RTX A4000.

## Results

Mean ΔE in OKLab (×100) between the render and the camera's JPEG, over the pixels not clipped:

| Photo | Camera | Defaults | Matched |
|---|---|---|---|
| cm_5639.NEF (the owner's) | Nikon D5 | 3.2 | 1.4 |
| _D5N5665.NEF | Nikon D5 | 5.9 | 2.1 |
| DSCF5152.RAF | Fujifilm | 6.0 | 1.2 |
| DSC01899.ARW | Sony | 6.2 | 3.4 |
| IMG_3495.dng | Apple (DNG) | 8.5 | 3.6 |

On the owner's photo, region by region (OKLab L and C), matched against camera: helmet L 0.691/0.667, C 0.059/
0.052; face L 0.307/0.315, C 0.074/0.077; background L 0.183/0.187, C 0.032/0.033; ground L 0.502/0.504, C 0.100/
0.097. The fit: saturation +28; wheels shadows 358°/11, midtones 102°/17, highlights 249°/65; curve
(0.031→0.015, 0.085→0.071, 0.138→0.149, 0.224→0.262, 0.472→0.530).

## What it does not reach

- **Clipped colour turning white** (the helmet's hot spot): a per-channel curve's doing, which Tonalité's
  luminance curve deliberately isn't.
- **Hue that turns with hue** (a camera's own colour matrix and "Picture Control"): the Mixer could carry it, a band
  at a time; not fitted yet. The two cameras left furthest (Sony, Apple) are where to look.
- **Sharpening and noise reduction**: Detail's, judged at full resolution, not fitted.

## The new controls (2026-11-30)

Match the camera now also sets the tone pad (X and Y, a small search judged after each spot's curve and colour are
fitted), the mixer's eight bands on the scene (`Mixer::scene`, measured per band and set twice), Vibrance and
Out-of-gamut colour (each kept only where it helps). Compared with the previous fit on eight of the owner's photos
(`web/scripts/match-camera-compare.mjs`, the same server renders; mean OKLab ΔE ×100 after the match):

| Photo | Before | Previous fit | Now | Chosen |
|---|---|---|---|---|
| Nikon D5 | 5.86 | 1.42 | 1.38 | pad 0/100, 3 bands |
| Nikon D5 | 6.06 | 2.04 | 1.84 | pad 50/50, 6 bands |
| Nikon D5 | 4.50 | 2.00 | 1.88 | pad 100/50, gamut 100, 4 bands |
| Sony ZV-1 | 5.06 | 3.99 | 3.68 | pad 100/0, 6 bands |
| Sony ZV-1 | 7.12 | 2.83 | 2.62 | pad 100/50, 5 bands |
| Sony ZV-1 | 6.39 | 2.90 | 2.69 | pad 50/50, 5 bands |
| Fujifilm X100F | 5.31 | 2.73 | 2.63 | pad 50/0, 4 bands |
| iPhone (DNG) | 8.41 | 3.54 | 3.39 | pad 0/0, 4 bands |

Better on all eight, by 0.04 to 0.31. A first version that chose the pad's spot on the curve alone was worse on one
(1.70 against 1.42): a spot is now judged after its colour is fitted. 22 renders, about 75 ms each on the server.
Vibrance was never kept on these: the cameras' colourfulness follows their curve, which the pad already carries.
