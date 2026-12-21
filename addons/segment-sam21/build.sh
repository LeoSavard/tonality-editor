#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The recipe's steps (the Dockerfile's RUN), for trying it outside a build:
#   build.sh MODEL_DIR OUT_DIR [POINTS]     run from a folder holding this recipe's files and addons/*.py
set -euo pipefail
m="$1"; out="$2"; n="${3:-8}"; here="$(cd "$(dirname "$0")" && pwd)"; tools="${TOOLS:-$here}"
work="$out/work"; mkdir -p "$work"
python "$tools/capped.py" -- python "$here/export.py" "$m" "$work" "$n"
python "$tools/capped.py" -- python "$tools/simplify.py" "$work/encoder.raw.onnx" "$work/encoder.sim.onnx" image 1,3,1024,1024
python "$tools/capped.py" -- python "$here/simplify_many.py" "$work/decoder.raw.onnx" "$work/decoder.sim.onnx" \
    embedding=1,256,64,64 high0=1,32,256,256 high1=1,64,128,128 points=1,1,"$n",2 labels=1,1,"$n"
python "$tools/capped.py" -- python "$tools/reference.py" "$work/encoder.sim.onnx" "$out" --graph segment-sam21-encoder --like imagenet
PYTHONPATH="$tools" python "$here/reference_decoder.py" "$work/decoder.sim.onnx" "$out" --graph segment-sam21-decoder \
    --encoder segment-sam21-encoder --points "$n"
# The encoder runs in f16 where the GPU has it; the decoder is kept in f32: it turns the labels into floats, which
# burn-onnx would type f32 inside an f16 model, and it costs a few milliseconds either way.
python "$tools/onnxfix.py" "$work/encoder.sim.onnx" "$out/segment-sam21-encoder.onnx"
python "$tools/onnxfix.py" "$work/decoder.sim.onnx" "$out/segment-sam21-decoder.onnx" --precision full
python "$here/parity.py" "$m" "$out/segment-sam21-encoder.onnx" "$out/segment-sam21-decoder.onnx" "$n"
rm -rf "$work"
