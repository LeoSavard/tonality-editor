# Towards one colour system (2026-11-20)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The owner, testing the tools: pictures come out dull and lifeless; could there be two modes for tone and
brightness, and more broadly, colour science that would unify the tools into one system — with the math chosen by
placing a marker on an XY grid. This note says why Tonalité renders the way it does, what the field offers, and a
proposal. The first step is built as an A/B: `Tone::per_channel` and `Tone::to_white` (0 = today's rendering).

## Why Tonalité looks the way it does

Module 4 (`shaders/develop/tone.wgsl`) computes one new **luminance** per pixel and scales R, G and B by the same
ratio, so every pixel keeps its colour ratios through the curve. Exact and principled — and the reason:

- **contrast never adds colour**: an S-curve darkens and brightens, saturation stays where it was;
- **bright colours never turn white**: a warm highlight is compressed but keeps its hue and chroma, and reads as a
  beige-grey instead of white;
- the output's per-channel soft clip is the only place a bright colour loses chroma, and only past the gamut.

Cameras, Lightroom/ACR and Capture One apply their curves to R, G and B (with some form of hue protection), which
makes an S-curve raise mid-tone saturation and run bright colours to white. Measured with Match the camera on four
cameras (docs/research/match-camera.md), the camera's rendering is Tonalité's plus **saturation +8 to +45**,
**deeper shadows**, and **bright tones cooled toward white** — the three things a per-channel curve does by itself.

## The landscape

What is published, how it handles the two questions that matter here — *what the curve acts on* and *where bright
colours go* — and whether it may be used (CLAUDE.md, licensing):

| Approach | Curve acts on | Bright colours | Hue | Licence / use |
|---|---|---|---|---|
| Tonalité today | luminance Y, ratios kept | keep colour | exact (RGB ratios) | ours |
| DNG "RGB tone curve" (Adobe, DNG spec) | R, G, B; largest and smallest through the curve, middle interpolated | to white | held in the hexcone sense | a published specification: the method may be implemented (done here, `hue_hold`) |
| Per-channel, no protection (Tonalité's film rendering, most game tone mappers) | R, G, B | to white | drifts: orange→yellow, blue→cyan, red→orange ("the notorious six") | — |
| darktable filmic / sigmoid | a choice of **norm**: none (per-channel), max RGB, luminance, power norm, RGB euclidean; sigmoid has a "preserve hue" 0–100 % | per norm: max RGB keeps colour, per-channel goes white | sigmoid blends | GPL-3.0: **ideas and documentation only**, no code |
| ACES 2.0 Output Transform (aces-core) | J in the Hellwig 2022 CAM (JMh), Siragusano's tonescale | **chroma compression** toward achromatic as J nears the top, then gamut compression at constant hue | perceptual hue (JMh) kept | Apache-2.0: may be ported, credited |
| Khronos PBR Neutral | peak channel, with a shoulder | an explicit **desaturation toward white** past a start point | kept below the start | Apache-2.0: small enough to port outright |
| AgX (T. Sobotka) | per channel, after the primaries are **inset** (pulled toward white) and later **outset** | to white, smoothly; inset controls how fast | inset/outset rotation bends hue on purpose, as film does | the method is described publicly; the implementations' licences differ — **check before porting** |
| OpenDRT (J. Smith) | a norm with hue-linear chroma handling | path to white with a "purity" curve | perceptual | GPL-3.0: **documentation only** |
| Tony McMapface (T. Stachowiak) | a 3D LUT baked from a spectral model | to white | kept | MIT/Apache (to confirm): a LUT, so a look rather than a model |
| OKLab / OKLCh (Ottosson) | — a perceptual space for chroma and hue | — | — | public domain / MIT: already used (mixer, grading, masks) |
| Hellwig 2022 CAM, JzAzBz, ICtCp (BT.2100) | — perceptual spaces with better hue linearity in blues | — | — | papers and a standard: free to implement; colour-science (BSD-3) has references |

Three ideas recur in the best of these, and none needs a GPL source:

1. **Separate what the curve acts on from what happens to colour.** The tone curve is one function; the "norm"
   it is applied to (luminance, max, per channel) decides how contrast and colour interact.
2. **An explicit path to white**: chroma reduced as lightness nears the top (ACES 2 chroma compression, PBR Neutral
   desaturation, AgX inset). Bright light reads as light, not as a saturated patch.
3. **Hue held in a perceptual space**, not in RGB: blues stay blue rather than turning purple when compressed (the
   classic RGB-hexcone failure), which is why ACES 2 works in JMh and OpenDRT is "hue-linear".

## Proposal: one rendering, a few real parameters, an XY pad

**One tone stage with orthogonal parameters**, each the actual math rather than an effect:

- **X — where the curve acts** (`per_channel`, built): 0 on luminance with ratios kept (today), 100 on R, G and B
  with the hue held (DNG's method). Contrast adds colour as X rises.
- **Y — where bright colours go** (`to_white`, built): 0 keep their colour, 100 toward the neutral of the same
  luminance as they near white. Prototype is a smoothstep over the upper half of the encoded range; ACES 2's
  chroma compression (Apache-2.0) is the principled replacement.
- **Hue** (later): held in RGB (today's per-channel) or in a perceptual space (OKLCh, then JMh); "free" gives
  film's unprotected drift on purpose, which is a look people want.
- **Gamut mapping** (later): today's per-channel soft clip, or compression toward neutral at constant perceptual
  hue (ACES 2's; Tonalité already pulls negatives in with a distance-based compressor in module 3).

**The XY pad**: X and Y as a square, a marker to drag, the photo updating live — the math chosen by eye, with the
numbers shown. Named spots on it are presets of the model, not filters: *Tonalité* (0, 0), *Camera* (about 80, 40),
*Film* (100, 60, hue free), *Neutral print* (40, 70). A long-press shows the two formulas in the glossary.

**What it unifies:**

- **Light** (Highlights, Shadows, Contrast, Clarity) acts on scene light before the tone stage, as now: unchanged.
- **Colour** (Saturation, Mixer, Grading, masks' colour) all in one perceptual space after it (OKLab now; JMh if
  blues demand it), so "saturation" means the same everywhere.
- **Film** becomes a point on the same model (X = 100, hue free, its own curve) instead of a separate path.
- **Match the camera** fits X and Y as well, and needs the grading wheels far less: the highlights wheel it uses
  today is standing in for Y.
- **Defaults**: the pad's position is a setting (Settings → Rendering), per photo overridable; existing edits stay
  at (0, 0).

## Order of work

1. **A/B of X and Y** (this note; built behind the two fields, no interface yet) — the owner chooses by eye.
2. The pad in Light (desktop and phone), with the chosen default in Settings; the glossary entry with formulas.
3. Match the camera fits X and Y.
4. Y on ACES 2's chroma compression (port from aces-core, Apache-2.0, credited in NOTICE), measured against the
   prototype.
5. Hue held in OKLCh as an option (the "Hue" control), then film as a point of the model.
6. Gamut mapping at constant perceptual hue, if the A/Bs of 4–5 show blues and saturated lights need it.
