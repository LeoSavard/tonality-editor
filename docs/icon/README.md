<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor -->
# The icon: a Munsell colour solid

The owner's materials for the server's and the app's icon (2026-12-19), with a first render.

- `munsell_solid.py`: builds the solid and renders it headless in Blender (Cycles):
  `blender -b --factory-startup -P munsell_solid.py -- [--out DIR] [--samples N] [--no-render]`; `GAMUT` at its top
  chooses sRGB or Display P3 (`munsell_solid[_p3]`). It needs the
  `colour` package (colour-science, BSD-3-Clause) in Blender's Python, for the Munsell renotation data. Each block is
  a Munsell hue, value and chroma inside sRGB; a wedge of skin tones (2.5YR to 7.5YR) is opaque, the rest
  transparent by depth; the render's top faces are checked against the computed sRGB values within ±1/255.
- `munsell_solid.blend`, `munsell_solid.png`: the sRGB scene and render (2048 × 2048, the first, of 2026-12-18), which
  the web's icons are made from (below). The web stays on them: browsers and Android show sRGB (the owner,
  2026-12-19).
- `munsell_solid_p3.blend`, `munsell_solid_p3.png`: the Display P3 scene and render (2026-12-19, 16:42), written by the
  same script with `GAMUT = "Display P3"` (Blender works in linear Rec. 2020 so P3 colours stay positive; the PNG is
  tagged P3, its sRGB chunk dropped). A block exists where its colour is inside P3, so the solid is fuller than the sRGB
  one. The skin wedge (2.5YR to 7.5YR) is opaque, the rest transparent by depth. Rendered again on 2026-12-27 with a
  value step of 1.98 (`H` is per gamut; the sRGB render keeps 1.75): the solid stands taller, its height 0.92 of its
  width, the owner's pick of three. **The iPhone app's icon is made from this one** (the owner, 2026-12-19: "I think it
  will read better than the previous one").
- `munsell_solid_p3_icon_1024.png`: that render at 1024 × 1024, opaque, tagged Display P3: the app's icon for its asset
  catalogue, as is (2026-12-27).
- `munsell_solid_p3_uniform.blend`, `munsell_solid_p3_uniform.png`: the first P3 render (13:21), every block at one
  transparency, no opaque wedge; kept for comparison, not used.

- `make-web-icons.py`: the web's icons from the render (Pillow), into `web/static/icons/`: favicons (16, 32, 48 and
  an `.ico`), the `apple-touch-icon` (180), the manifest's 192 and 512, and a maskable 512 with the solid inside the
  middle 70 %. Run it again after a new render. The web uses them since 2026-12-19 (the owner); the iPhone app's
  icon is the phone's to make from the same render.
