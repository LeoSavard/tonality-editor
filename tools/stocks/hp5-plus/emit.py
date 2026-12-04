# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# Write HP5 Plus's stock file from trace.py's output (traced.txt): its spectrogram and its characteristic curve.
#   python3 trace.py > traced.txt && python3 emit.py hp5-plus.json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from stockfile import curve, spectrum, write  # noqa: E402

# trace.py's spectrogram calibration: wavelength from the ticks, piecewise linear, over the columns it traces.
TICKS = [(72, 400), (129, 450), (187, 500), (244, 550), (301, 600), (359, 650)]
FIRST_COLUMN, LAST_COLUMN = 15, 415


def nm(x):
    pairs = list(zip(TICKS, TICKS[1:]))
    (xa, la), (xb, lb) = pairs[0] if x < TICKS[1][0] else pairs[-1] if x > TICKS[-2][0] else next(p for p in pairs if p[0][0] <= x <= p[1][0])
    return la + (lb - la) * (x - xa) / (xb - xa)


lines = open("traced.txt").read().split("\n")
at = lines.index("SPECTRUM nm sensitivity")
curve_points = [tuple(map(float, l.split())) for l in lines[1:at] if l.strip()]
spec_points = [tuple(map(float, l.split())) for l in lines[at + 1:] if l.strip()]

write(
    sys.argv[1] if len(sys.argv) > 1 else "hp5-plus.json",
    id="hp5-plus",
    name="HP5 PLUS",
    maker="ILFORD (HARMAN technology)",
    sheet={"title": "ILFORD HP5 PLUS technical information", "date": "2018-11",
           "url": "https://www.ilfordphoto.com/amfile/file/download/file/1903/product/691/"},
    black_and_white={
        "sensitivity": spectrum(spec_points, (nm(FIRST_COLUMN), nm(LAST_COLUMN)), graph="page 1, wedge spectrogram to tungsten light (2,850 K)"),
        "curve": curve(curve_points, "ILFOTEC HC 1+31", "6½ min, 20 °C", "relative", graph="page 5, characteristic curve"),
        "iso": 400,
    },
    notes="Traced from the sheet's embedded graph images by tools/stocks/hp5-plus/trace.py (calibration in its header). "
          "The spectrogram's wavelength range is the tracer's columns through its tick calibration, not read from the graph's own axis.",
)
