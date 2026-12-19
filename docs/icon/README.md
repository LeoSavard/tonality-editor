<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor -->
# The icon: a Munsell colour solid

The owner's materials for the server's and the app's icon (2026-12-19), with a first render.

- `munsell_solid.py`: builds the solid and renders it headless in Blender (Cycles):
  `blender -b --factory-startup -P munsell_solid.py -- [--out DIR] [--samples N] [--no-render]`. It needs the
  `colour` package (colour-science, BSD-3-Clause) in Blender's Python, for the Munsell renotation data. Each block is
  a Munsell hue, value and chroma inside sRGB; a wedge of skin tones (2.5YR to 7.5YR) is opaque, the rest
  transparent by depth; the render's top faces are checked against the computed sRGB values within ±1/255.
- `munsell_solid.blend`: the scene the script writes.
- `munsell_solid.png`: the first render, 2048 × 2048.

Not used by the app yet. The icon sizes the web (favicon, `apple-touch-icon`, the manifest) and the iPhone app need
are made from it once the owner settles the design.
