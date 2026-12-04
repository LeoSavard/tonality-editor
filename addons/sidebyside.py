# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
"""A model's output side by side: ONNX Runtime's recorded one, burn's in each precision, and where they differ.

For a change that alters masks (a precision, a model), the numbers and the pictures the owner chooses from:

    python sidebyside.py PARITY_DIR BURN_DIR NAME OUT.png [--output N] [--band] [--gain 8]

PARITY_DIR holds NAME.parity.json (addons/reference.py), BURN_DIR what `tonality-ml probe --save` wrote
(NAME.f16.outN.f32, NAME.f32.outN.f32). The picture is one row: the reference, then for each precision burn's output
and |difference| x gain. The output is shown stretched between its own least and greatest reference values.
--band is for a matting model whose input's fourth channel is a trimap: the numbers are also given over the unknown
band alone, which is all tonality-ml keeps of the output.
"""
import argparse
import json
import pathlib

import numpy as np


def stats(ours, theirs):
    d = np.abs(ours.astype(np.float64) - theirs.astype(np.float64)).ravel()
    if d.size == 0:
        return "no values"
    corr = np.corrcoef(ours.ravel(), theirs.ravel())[0, 1] if np.ptp(theirs) > 0 else 1.0
    return (f"max |Δ| {d.max():.5f}, mean {d.mean():.6f}, 99th percentile {np.percentile(d, 99):.5f}, "
            f"over 1/255: {100 * np.mean(d > 1 / 255):.2f} %, over 4/255: {100 * np.mean(d > 4 / 255):.3f} %, "
            f"correlation {corr:.6f}")


def main():
    from PIL import Image

    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("parity", type=pathlib.Path)
    parser.add_argument("burn", type=pathlib.Path)
    parser.add_argument("name")
    parser.add_argument("out", type=pathlib.Path)
    parser.add_argument("--output", type=int, default=0)
    parser.add_argument("--band", action="store_true")
    parser.add_argument("--gain", type=float, default=8)
    args = parser.parse_args()

    record = json.loads((args.parity / f"{args.name}.parity.json").read_text())
    entry = record["outputs"][args.output]
    shape = [d for d in entry["shape"] if d != 1]
    if len(shape) != 2:
        raise SystemExit(f"output {args.output} of {args.name} is {entry['shape']}: not one plane to show")
    reference = np.fromfile(args.parity / entry["file"], "<f4").reshape(shape)
    band = None
    if args.band:
        first = record["inputs"][0]
        trimap = np.fromfile(args.parity / first["file"], "<f4").reshape(first["shape"])[0, 3]
        band = (trimap > 0.25) & (trimap < 0.75)
    lo, hi = float(reference.min()), float(reference.max())
    span = max(hi - lo, 1e-12)

    def shown(plane):
        return np.clip((plane - lo) / span * 255, 0, 255).astype(np.uint8)

    panels = [shown(reference)]
    for precision in ("f16", "f32"):
        path = args.burn / f"{args.name}.{precision}.out{args.output}.f32"
        if not path.is_file():
            continue
        ours = np.fromfile(path, "<f4").reshape(shape)
        print(f"{args.name} {precision}: {stats(ours, reference)}")
        if band is not None:
            print(f"{args.name} {precision}, the band ({100 * band.mean():.1f} % of the picture): "
                  f"{stats(ours[band], reference[band])}")
        panels += [shown(ours), np.clip(np.abs(ours - reference) / span * 255 * args.gain, 0, 255).astype(np.uint8)]
    Image.fromarray(np.concatenate(panels, axis=1)).save(args.out)
    print(f"{args.out}: the reference, then burn's output and |difference| x {args.gain:g} for each precision")


if __name__ == "__main__":
    main()
