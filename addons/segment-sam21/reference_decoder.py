# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# addons/reference.py for the decoder, which takes more than a picture: what ONNX Runtime answers for the encoder's
# recorded outputs on the synthetic picture and one prompt of each kind, written in the same format
# (NAME.parity.json and its .f32 files; the labels are whole numbers kept as f32 there, as every recorded tensor is).
#
#   python reference_decoder.py DECODER.onnx OUT_DIR --graph ID --encoder ENCODER_ID [--points N]
#
# OUT_DIR already holds ENCODER_ID-synthetic.parity.json, recorded by reference.py --like imagenet. The synthetic
# picture's subject is a disc centred at 58 % across and 52 % down, 27 % of the side in radius.
import argparse
import json
import pathlib

import numpy as np

import reference

parser = argparse.ArgumentParser()
parser.add_argument("graph", type=pathlib.Path)
parser.add_argument("out_dir", type=pathlib.Path)
parser.add_argument("--graph", dest="graph_id", required=True)
parser.add_argument("--encoder", required=True)
parser.add_argument("--points", type=int, default=8)
args = parser.parse_args()

recorded = json.loads((args.out_dir / f"{args.encoder}-synthetic.parity.json").read_text())
high0, high1, embedding = (np.fromfile(args.out_dir / o["file"], "<f4").reshape(o["shape"]) for o in recorded["outputs"])
S = 1024
cx, cy, r = 0.58 * S, 0.52 * S, 0.27 * S
CASES = {
    "inside": ([[cx, cy]], [1]),
    "inside-outside": ([[cx, cy], [0.1 * S, 0.9 * S]], [1, 0]),
    "box": ([[cx - r, cy - r], [cx + r, cy + r]], [2, 3]),
    "box-inside": ([[cx - r, cy - r], [cx + r, cy + r], [cx, cy]], [2, 3, 1]),
    "background": ([[0.08 * S, 0.08 * S]], [1]),
}
for case, (points, labels) in CASES.items():
    p = np.zeros((1, 1, args.points, 2), np.float32)
    l = np.full((1, 1, args.points), -1, np.int64)
    p[0, 0, :len(points)] = points
    l[0, 0, :len(labels)] = labels
    masks, scores = reference.record(args.graph, args.out_dir, f"{args.graph_id}-{case}", args.graph_id,
                                     [embedding, high0, high1, p, l])
    best = int(scores[0, 0].argmax())
    print(f"{args.graph_id}-{case}: best candidate {best}, score {scores[0, 0, best]:.3f}, "
          f"{int((masks[0, 0, best] > 0).sum())} of {masks[0, 0, best].size} pixels inside")
