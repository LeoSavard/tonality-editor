# Roadmap

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

The longer view, in the order that brings Tonalité closest to "a Lightroom user could switch" while keeping the
rendering physically based. ASSESSMENT.md has the reasoning, and HANDOFF.md says what is being worked on now and
what waits on the owner. The original project's roadmap, with the research behind many current choices, is
`history/ROADMAP.md`; code comments cite it by heading.

## Rendering

1. **Inside a clip.** The fill gives a clipped area its rim's colour plus the source light (DESIGN.md §7, "Clipped
   highlights keep their colour"), but a wholly clipped core still ends in a hard-edged white. Filling it inward in
   stages is the next step, if the owner's eye asks for it.
2. **A scan of the owner's camera bodies** with `tonality-dev levels` (read-only), for channels that saturate early
   as the D7000's greens do: one blown frame per body.
3. **Named camera profiles built from measurements.** Match the camera already fits one photo's look to its
   embedded JPEG, and `crates/camfit` measures a camera's own rendering from many photos; what remains is a named
   profile per body built from those measurements. No Adobe profile, nothing copied.

## Running anywhere

4. **Tiled full-resolution develop** for GPUs with little memory (PORTABILITY.md, step 1).
5. **A pipeline cache** on disk, and **an editing proxy sized to the device** (PORTABILITY.md, steps 2 and 3).
6. **macOS and Windows binaries** (LibRaw's build checked on each), then measurements on Intel, AMD and Apple GPUs.
7. **The browser alone**: the local backend, export, detail, XMP writing and working offline (SERVERLESS.md, in that
   order).

## Becoming a library

8. **Ratings, flags and keywords** written to the XMP (`xmp:Rating`, `dc:subject`), which other programs read, and
   a grid that filters on them. No database: the folder and its sidecars are the catalogue.
9. **HDR and panorama merges in the editor.** They exist as developer tools (`crates/merge`) and write a linear DNG
   the editor already opens; what remains is offering them in the editor.

## Done since this list was written

- **Vibrance**, defined on chroma in a perceptual space, so that skin and already saturated colours move least.
- **Match the camera**: a photo's look fitted to the JPEG its camera embedded (`docs/research/match-camera.md`).
- **Model masks**, as the module `masks`: subject, sky, skin, hair, clothes and depth, on wgpu, with openly
  licensed weights; lens blur and haze by distance as the module `depth`.
