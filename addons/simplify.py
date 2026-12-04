# SPDX-License-Identifier: Apache-2.0
# Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
# An exported graph simplified at its fixed input, as the Dockerfile does for the shipped models: it resolves the
# shapes burn-onnx can't import. onnxsim's Python function, not its command: the command's summary table crashed in
# sympy's newer releases (2026-12-01), after the simplification had worked.
#
#   python simplify.py IN.onnx OUT.onnx INPUT_NAME 1,C,H,W
import sys

import onnx
from onnxsim import simplify

src, dst, name, shape = sys.argv[1:5]
model, ok = simplify(onnx.load(src), overwrite_input_shapes={name: [int(v) for v in shape.split(",")]})
if not ok:
    sys.exit(f"{src}: the simplified graph doesn't match the original")
onnx.save(model, dst)
print(f"simplified {src} -> {dst} at {shape}")
