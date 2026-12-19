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

- `make-web-icons.py`: the web's icons from the render (Pillow), into `web/static/icons/`: favicons (16, 32, 48 and
  an `.ico`), the `apple-touch-icon` (180), the manifest's 192 and 512, and a maskable 512 with the solid inside the
  middle 70 %. Run it again after a new render. The web uses them since 2026-12-19 (the owner); the iPhone app's
  icon is the phone's to make from the same render.
