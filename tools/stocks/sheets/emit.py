# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# Write stock files from the tracers' outputs: KODAK TRI-X 400 and 320 (kodak.py → kodak.txt) and ILFORD SFX 200
# (sfx.py → sfx.txt, sfx_curve.py → sfx_curve.txt).
#   python3 emit.py <out dir>
import math
import os
import re
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from stockfile import curve, spectrum, write  # noqa: E402

out = sys.argv[1] if len(sys.argv) > 1 else "."


def parse(text):
    return [(float(a), float(b)) for a, b in re.findall(r"\((-?[\d.]+), (-?[\d.]+)\)", text)]


kodak = {l.split(":")[0]: l.split(":", 1)[1] for l in open("kodak.txt") if ":" in l}
# kodak.py samples the spectral curve at 380-730 nm; NaN past the curve's end, where it meets the graph's floor
# (log sensitivity 0). The graph itself spans 250-750 nm.
trix_log = [float(v) for v in kodak["TRIX SPECTRAL log sensitivity 380-730"].split(",")]
trix_spec = spectrum([(380 + 10 * i, v) for i, v in enumerate(trix_log)], (250, 750), unit="log10", floor=0.0,
                     graph="page 7, spectral sensitivity (density 1.0 above gross fog)")
sheet = {"title": "KODAK PROFESSIONAL TRI-X 320 and 400 Films", "publication": "F-4017", "date": "2016-02"}
for id, key, name, iso, graph in (
    ("tri-x-400", "TRIX400 D-76 8min", "TRI-X 400", 400, "page 8, characteristic curves, 35 mm and roll"),
    ("tri-x-320", "TRIX320 D-76 8min", "TRI-X 320", 320, "page 9, characteristic curves, sheets"),
):
    write(os.path.join(out, f"{id}.json"), id=id, name=f"KODAK PROFESSIONAL {name}", maker="Kodak Alaris", sheet=sheet,
          black_and_white={"sensitivity": trix_spec,
                           "curve": curve(parse(kodak[key]), "KODAK D-76", "8 min, large tank, 20 °C", "lux-seconds", graph=graph),
                           "iso": iso},
          notes="Read from the sheet's vector graphs by tools/stocks/sheets/kodak.py (each graph's frame gives its axes). "
                "The sheet gives one spectral curve for TRI-X 320 and 400.")

# sfx.py samples the spectrogram at 380-730 nm, 0 past the trace; it traces image columns 12-746 of a graph whose
# ticks put 400 nm at column 101 and 800 nm at 728.
sfx_nm = lambda x: 400 + (x - 101) / (728 - 101) * 400
sfx_vals = [float(v) for v in open("sfx.txt").read().split("SFX200 380-730:")[1].split("\n")[0].split(",")]
sfx_spec = spectrum([(380 + 10 * i, v) for i, v in enumerate(sfx_vals)], (sfx_nm(12), sfx_nm(746)),
                    graph="page 1, wedge spectrogram to tungsten light")
sfx_curve = parse(open("sfx_curve.txt").read().split(":", 1)[1])
write(os.path.join(out, "sfx-200.json"), id="sfx-200", name="SFX 200", maker="ILFORD (HARMAN technology)",
      sheet={"title": "ILFORD SFX 200 technical information", "date": "2018-11"},
      black_and_white={"sensitivity": sfx_spec,
                       "curve": curve(sfx_curve, "ILFORD ID-11 stock", "10 min, 20 °C", "relative", graph="page 2, characteristic curve"),
                       "iso": 200},
      notes="Traced from the sheet's graph images by tools/stocks/sheets/sfx.py and sfx_curve.py (calibration in their headers). "
            "The curve is as traced: the flat fog points the full build's fit.py prepended at log E 0.1-0.5 are not added.")
