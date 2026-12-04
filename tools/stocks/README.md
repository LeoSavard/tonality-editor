# Tracing scripts for stock files

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Worked examples of [docs/STOCKS.md](../../docs/STOCKS.md): scripts that read film datasheets' graphs and write
Tonalité stock files. They come from the original project's `crates/color/film-data/`. They hold no maker's data:
they work only on sheets you fetch yourself, and what they write stays with you (Tonalité ships no stock). They
are outside every crate and every build. A sheet they do not cover is traced by whatever means, and checked with
`tonality-dev stock check`.

Python 3 with Pillow; `pdfimages` and `pdftocairo` from poppler. Run each from a directory holding the sheet's
extracted graphs; the output is a stock file.

| Kind of sheet | Scripts | Example |
|---|---|---|
| Graphs as embedded images | `hp5-plus/probe.py` (finds gridlines to calibrate from), `hp5-plus/trace.py`, `hp5-plus/emit.py` | ILFORD HP5 Plus, HARMAN technical information, Nov 2018: p. 1 spectrogram, p. 5 curve |
| Graphs as embedded images, two curves crossing | `sheets/sfx.py`, `sheets/sfx_curve.py`, `sheets/emit.py` | ILFORD SFX 200, Nov 2018: p. 1 spectrogram, p. 2 curve |
| Graphs as vector paths | `sheets/vectors.py` (lists a page's paths), `sheets/kodak.py`, `sheets/emit.py` | KODAK TRI-X 320 and 400, F-4017, Feb 2016: pp. 7–9 |
| Colour, vectors and stencil images | `provia-100f/grid.py`, `provia-100f/provia.py`, `provia-100f/emit.py` | FUJICHROME PROVIA 100F, AF3-036E, p. 6 |

`stockfile.py` is what the emitters share: sampling a spectrum at 380–730 nm, writing `null` where the graph
does not reach, never filling in. On a linear scale it writes 0 past a trace's end only where the trace had come
down to the axis (within a twentieth of its peak).

```bash
# Images (HP5 Plus)
pdfimages -f 1 -l 1 -j hp5plus.pdf p1      # p1-002.jpg: spectrogram
pdfimages -f 5 -l 5 -j hp5plus.pdf p5      # p5-000.jpg: characteristic curve
python3 tools/stocks/hp5-plus/probe.py     # gridlines and ticks, to check trace.py's calibration
python3 tools/stocks/hp5-plus/trace.py > traced.txt
python3 tools/stocks/hp5-plus/emit.py hp5-plus.json

# Vectors (Tri-X) and images (SFX 200)
pdftocairo -svg -f 7 -l 7 trix.pdf trix-p7.svg   # and -f 8 -l 8 → trix-p8.svg, -f 9 -l 9 → trix-p9.svg
python3 tools/stocks/sheets/kodak.py > kodak.txt
pdfimages -f 1 -l 2 -j sfx200.pdf sfx && magick sfx-002.ppm sfx-002.png
python3 tools/stocks/sheets/sfx.py > sfx.txt && python3 tools/stocks/sheets/sfx_curve.py > sfx_curve.txt
python3 tools/stocks/sheets/emit.py .            # tri-x-400.json, tri-x-320.json, sfx-200.json

# Then, for each file
./dev/run cargo run -q -p tonality-devtools --features film -- stock check tri-x-400.json
```

Each tracer's header says how its graph is calibrated (gridlines, ticks or the vector frame). The index numbers
of paths and stencils in `kodak.py` and `provia.py` are those of the sheet editions named above; another edition
needs `vectors.py` and `grid.py` to find them again.

What these readings found, as `stock check` reports it:

- Tri-X 400's curve fits within 0.007 density, and its speed point falls 0.01 stop from where ISO 400 puts it.
- Tri-X 320's (sheet film) falls 0.76 stop under ISO 320's.
- HP5 Plus passes. Its traced spectrogram covers 350–698 nm (the tracer's columns through its ticks; the graph's
  own axis was not re-read); its trace meets the axis by 660 nm, so it is read as zero from there to 730 nm (zero
  stays zero, docs/STOCKS.md).
- PROVIA 100F is refused: a colour stock, which Tonalité does not render yet. Its sensitivities are plotted over
  400–700 nm and the blue layer's is not at the floor at 400 nm; its dyes are plotted over 388–719 nm and are
  not at zero at either end.
