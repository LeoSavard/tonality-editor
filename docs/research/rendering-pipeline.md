# A unified rendering pipeline (2026-11-29)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The owner: replicate a maker's rendering 1:1 when wanted, go well beyond it (dramatic or subdued) otherwise, film-
simulation-like looks made in-house — no maker profiles in Tonalité in any capacity. First the discrepancies between
Tonalité and the cameras, then candidate pipelines compared, then one pipeline. Phone-readable version: the Claude
Doc "A unified rendering pipeline for Tonalité". Builds on `colour-system.md` (the tone pad's X and Y) and
`camera-rendering-model.md` (the records, matrices and curves).

## Method

`tonality-camfit pipelines` (`crates/camfit/src/pipelines.rs`): on the centre of each record, per camera and style
(26 groups of 200 or more photos, 96,491 photos; the ZV-1 split at its service by Sony's own colour matrix), each
candidate structure is fitted — its own monotone tone curve, a white-preserving 3×3, its particular parameters, one
exposure per photo — by Levenberg–Marquardt on the encoded error, and tested on held-out photos (one in five). Mean
OKLab ΔE ×100 per photo. Behaviour when pushed is measured on synthetic ramps (six hues and a skin tone, −3 to +6
stops) through each structure fitted to the X100F's Provia.

## Where Tonalité departs from the cameras (mean of 26 groups)

| Stage matched | ΔE after | Closed |
|---|---|---|
| Tonalité today | 4.96 | |
| Exposure per photo | 2.54 | 2.42 |
| The camera's tone curve (on luminance) | 1.77 | 0.77 |
| The curve on R, G, B | 1.57 | 0.20 |
| A 3×3 matrix | 1.44 | 0.13 |
| A hue-dependent stage | 1.33 | 0.11 |
| Any global mapping (17³ table) | 1.23 | 0.10 |
| Each photo's own table (floor) | 0.84 | 0.39 |

- Exposure is mostly Fujifilm's dynamic-range modes: against the camera at mid-tones Tonalité is 2.37 stops dark at
  DR400, 1.08 at DR200, 0.14 at DR100; other bodies within ±0.4 stop on median.
- Neutrals agree: where Tonalité's colour is neutral the cameras' is within 0.004 OKLab a, b.

## Pipelines

| Structure | Fit | Closest on | Hue drift | Chroma left at +6 stops | Chroma with +50 % contrast |
|---|---|---|---|---|---|
| `lum` (Tonalité today) | 1.61 | 0 | 13.9° | 0.29 | −3 % |
| `rgb` (per channel) | 1.44 | 3 | 13.3° | 0.00 | +20 % |
| `rgb-hue` (DNG method) | 1.48 | 0 | 8.3° | 0.00 | +20 % |
| `pad` (X, Y fitted) | 1.40 | 7 | 6.5° | 0.12 | +12 % |
| `perceptual` (luminance tone, chroma by lightness) | 1.35 | 16 | 8.5° | 0.00 | −11 % |
| `rgb+hue` | 1.33 | — | 14.5° | 0.00 | +14 % |
| `table` | 1.23 | — | — | — | — |

The pad's fitted positions spread widely (X 0.23–0.96, Y 0–1): it stands in for "how chroma follows lightness",
which the perceptual structure models directly — and keeps separate from contrast.

Film simulations (X100F): one shared tone curve (0.63 apart, against 1.7–2.4 between Nikon's picture controls);
per-channel-leaning structure (pad X 0.65–0.80, Y 0); overall chroma Provia ×0.96, Velvia ×0.97, Astia ×0.89,
Classic Chrome ×0.85, Pro Neg. Std ×0.84; hue tendencies (Pro Neg. Std a steady −10° to −26° rotation; Classic Chrome
every hue paler, warm colours lighter) are small on held-out photos (0–0.05) and overlap the matrix.

## The proposal

Scene (1 sensor to scene colour; 2 exposure from the camera's intent; 3 scene light) → Look, in a perceptual space,
before tone (4 primaries, a white-keeping 3×3; 5 per-hue hue, chroma and lightness with a vibrance curve; 6 grading)
→ Display (7 tone scale: grey, contrast, toe, shoulder; 8 colour through tone: chroma by lightness and how much
contrast adds colour — the tone pad's X and Y, kept as they are (owner, 2026-11-30); 9 gamut compression at constant hue, then output). Match the camera fits 2,
4, 5, 7, 8 from the photo's own JPEG, with an optional residual table for an exact match. Order of work and the
choices left to the owner by eye: the Claude Doc's last section.

## Decisions and the A/B (2026-11-30)

- **Colour independent of contrast stays in the tone pad** (owner): stage 8 is the pad's X and Y; the rendering
  system is not overhauled for it.
- **The perceptual space** is chosen by a blind A/B: `tonality-camfit ab-space` renders twelve of the owner's
  photos (picked by statistics: most colour outside sRGB, most blue, most chroma) at the editor's defaults, then
  three operations — chroma ×1.5, highlights bleached toward white, Display P3 into sRGB at constant hue with a soft
  knee — in OKLab and in CAM16-UCS's J, M, h (written from Li et al. 2017; checked against colour-science's
  documented example). Served on the home server's tailnet address only; the photos stay on the owner's network.

**Result (owner, 2026-11-30, 36 rows, blind):** CAM16 JMh preferred on 10 rows, OKLab on 4, the same on 22.
Highlights bleached toward white: JMh 8, OKLab 1, same 3. Vivid: JMh 2, OKLab 3, same 7. Into sRGB: the same on all
12. JMh wins where colour approaches white and loses nowhere that matters; the two are indistinguishable for chroma
boosts and gamut mapping. Recommendation: one space, JMh, for the look stages, the path to white and gamut mapping,
at some extra GPU arithmetic per pixel, to be measured on the Pi. The bleach rows also differ in where the fade
starts (each space's own lightness), so part of the preference may be for J as the lightness that drives it.

The A/B page's look (squircle cards, a neutral mid-grey palette) pleased the owner as a direction for the editor:
`ab-page-style.html`.

## The defaults (2026-11-30)

`tonality-camfit ab-defaults` rendered eleven of the owner's photos (picked by statistics: widest range, darkest,
brightest, most colourful, most typical; five bodies; each at the exposure the camera intended) three ways, every
pair blind: **T**, the rendering before; **R**, the cameras' tone curve (black −5.8, white +4.65 stops from grey,
fitted to their median curve with a blown highlight kept at white) with Out-of-gamut colour at 100; **C**, R with
the tone pad at the cameras' average (X 50, Y 25).

**Result (owner, 33 rows):** C over T 8 to 3; C over R 6 to 3, 2 the same; R against T 6 to 5. The curve alone
made no difference to the owner; with colour through contrast it did. On both bright photos the owner preferred T's
curve to R's. **C is a new edit's start** at `PROCESS_VERSION` 12 (docs/DESIGN.md, "Process version"); edits made
before keep their rendering.
