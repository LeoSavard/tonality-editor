# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# Write PROVIA 100F's stock file from provia.py's output (provia.txt): each layer's characteristic curve and log
# sensitivity, and the three dyes' spectral densities. A colour reversal stock.
#   python3 provia.py > provia.txt && python3 emit.py provia-100f.json
import os
import re
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from stockfile import curve, spectrum, write  # noqa: E402

text = open("provia.txt").read()


def row(prefix):
    return text.split(prefix, 1)[1].split("\n", 1)[0]


def sampled(prefix):
    """provia.py's samples at 380-730 nm (NaN where the sheet draws nothing) and the trace's own range."""
    line = next(l for l in text.split("\n") if l.startswith(prefix))
    lo, hi = map(float, re.search(r"range (-?[\d.]+)\.\.(-?[\d.]+)", line).groups())
    vals = [float(v) for v in line.split(":", 1)[1].split(",")]
    return [(380 + 10 * i, v) for i, v in enumerate(vals)], (lo, hi)


layers = {}
for name in ("red", "green", "blue"):
    pts = [(float(a), float(b)) for a, b in re.findall(r"\((-?[\d.]+), (-?[\d.]+)\)", row(f"CURVE {name}:"))]
    sens, _ = sampled(f"SENS {name}")
    # provia.py's sensitivity graph: 400-700 nm on its grid, log sensitivity down to its plotted floor (-1).
    layers[name] = {"sensitivity": spectrum(sens, (400, 700), unit="log10", floor=-1.0, graph="page 6, spectral sensitivity"),
                    "curve": curve(pts, "Process E-6", "standard", "lux-seconds", graph="page 6, characteristic curves (daylight, 1/50 s)")}
dyes = {}
for name in ("cyan", "magenta", "yellow"):
    pts, covers = sampled(f"DYE {name}")
    # The dyes are plotted only over the trace's range: nothing outside it is written.
    dyes[name] = spectrum(pts, covers, unit="density", graph="page 6, spectral dye density")

write(sys.argv[1] if len(sys.argv) > 1 else "provia-100f.json", id="provia-100f", name="FUJICHROME PROVIA 100F Professional [RDP III]",
      maker="FUJIFILM", sheet={"title": "FUJICHROME PROVIA 100F Professional [RDP III] data sheet", "publication": "AF3-036E", "date": "unknown"},
      colour={**layers, **dyes, "iso": 100},
      notes="Read by tools/stocks/provia-100f/provia.py: sensitivities from the page's vector paths, curves and dyes from its stencil images. "
            "The green and blue curves are drawn only where they part from red; elsewhere the sheet shows them on the red curve.")
