# Roadmap

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The longer view, in the order that brings Tonalité closest to "a Lightroom user could switch" while keeping the
rendering physically based (ASSESSMENT.md has the reasoning). What is being worked on now, and what waits on the
owner, is in HANDOFF.md. The original project's roadmap, with the research behind many current choices, is
`history/ROADMAP.md`; code comments cite it by heading.

## Rendering

1. **Inside a clip** — the fill gives a clip its rim's colour plus source light (DESIGN.md §7, "Clipped
   highlights keep their colour"); a wholly clipped core still ends in a hard-edged white. Propagating inward
   in stages is the next step, if the owner's eye asks for it.
2. **A scan of the owner's camera bodies** with `tonality-dev levels` (read-only) for channels that saturate early,
   as the D7000's greens do; one blown frame per body.
3. **Camera-matching looks built from measurements**: each body's own JPEGs against its raws, fitted into
   Tonalité's controls — no Adobe profile, nothing copied.
4. **Vibrance**, defined on chroma in a perceptual space so skin and already-saturated colours move least.

## Running anywhere

5. **Tiled full-resolution develop** for GPUs with little memory (PORTABILITY.md, step 1).
6. **Pipeline cache** on disk, and **an editing proxy sized to the device** (PORTABILITY.md, steps 2–3).
7. **macOS and Windows binaries** (LibRaw's build checked on each), then measurements on Intel, AMD and Apple GPUs.
8. **The browser alone**: the local backend, export, detail, XMP writing, offline (SERVERLESS.md, in that order).

## Becoming a library

9. **Ratings, flags and keywords** written to the XMP (`xmp:Rating`, `dc:subject`), which other programs read;
   a grid that filters on them. No database: the folder and its sidecars are the catalogue.
10. **Model masks back as a module** (subject, sky, people) on wgpu, with openly licensed weights (MODULES.md).
11. **HDR and panorama merge back as a module**, producing a linear DNG the core already opens (MODULES.md).
