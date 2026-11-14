# SPDX-License-Identifier: Apache-2.0
# Write a Sidecar stock file (docs/STOCKS.md) from what a tracer read off a datasheet. Shared by the emitters.
# Nothing here completes a sheet: a wavelength the graph does not show is written as null, and Sidecar refuses a
# file that does not cover what its model needs.
import json
import math

FIRST_NM, STEP_NM, SAMPLES = 380, 10, 36


def interp(points, x):
    """Linear between the traced points; None outside them."""
    pts = sorted(points)
    for (xa, ya), (xb, yb) in zip(pts, pts[1:]):
        if xa <= x <= xb and xb > xa:
            return ya + (yb - ya) * (x - xa) / (xb - xa)
    return None


def spectrum(points, covers, unit="relative", graph=None, floor=None):
    """A spectrum sampled at 380-730 nm every 10 nm from traced (nm, value) points. `covers` is the graph's own
    wavelength axis. Inside it, where the trace has no point, the sheet draws nothing above its floor: 0 on a linear
    scale, null on a log scale (then `floor` says where the graph's bottom is). Outside it: null."""
    values = []
    for i in range(SAMPLES):
        nm = FIRST_NM + STEP_NM * i
        v = interp(points, nm)
        if v is not None and math.isnan(v):
            v = None
        if not covers[0] <= nm <= covers[1]:
            v = None
        elif v is None and unit != "log10":
            v = 0.0
        values.append(None if v is None else round(v, 4))
    out = {"unit": unit, "covers": [round(covers[0], 1), round(covers[1], 1)], "values": values}
    if graph:
        out["graph"] = graph
    if floor is not None:
        out["floor"] = floor
    return out


def curve(points, developer, development, exposure, graph=None):
    """A characteristic curve: the traced (log E, density) points, as read. `exposure` is "lux-seconds" when the
    sheet's axis is in lux·s, "relative" otherwise."""
    out = {"developer": developer, "development": development, "exposure": exposure,
           "points": [[round(e, 3), round(d, 4)] for e, d in sorted(points)]}
    if graph:
        out["graph"] = graph
    return out


def write(path, id, name, maker, sheet, notes, black_and_white=None, colour=None):
    doc = {"format": "sidecar-stock", "version": 1, "id": id, "name": name, "maker": maker, "sheet": sheet}
    if black_and_white:
        doc["blackAndWhite"] = black_and_white
    if colour:
        doc["colour"] = colour
    doc["notes"] = notes
    with open(path, "w") as f:
        json.dump(doc, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"wrote {path}: check it with `sidecar-dev stock check {path}`")
