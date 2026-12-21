# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# addons/simplify.py for a graph with several inputs (the decoder): the same onnxsim call, with every input's shape.
#
#   python simplify_many.py IN.onnx OUT.onnx NAME=1,C,H,W [NAME=...]...
import sys

import onnx
from onnxsim import simplify

src, dst = sys.argv[1:3]
shapes = {n: [int(v) for v in s.split(",")] for n, s in (a.split("=") for a in sys.argv[3:])}
model, ok = simplify(onnx.load(src), overwrite_input_shapes=shapes)
if not ok:
    sys.exit(f"{src}: the simplified graph doesn't match the original")
onnx.save(model, dst, save_as_external_data=True, all_tensors_to_one_file=True, location=dst.split("/")[-1] + ".data")
print(f"simplified {src} -> {dst}")
