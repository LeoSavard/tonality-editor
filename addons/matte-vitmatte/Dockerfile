# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on matte-vitmatte (addons/README.md): the subject mask's edge refined by ViTMatte. This recipe exports the
# model to ONNX (/matte-vitmatte.onnx); addons/Dockerfile then compiles it into tonality-ml with the other add-ons
# chosen. Run by ./install --add-on matte-vitmatte, never published.

# The publisher's weights and configuration (hustvl/vitmatte-base-composition-1k), pinned.
FROM scratch AS sources
ADD --checksum=sha256:b2521bcc4b719fb24611c39605b6642162fd7502e69b3cc846506ca921757b41 \
    https://huggingface.co/hustvl/vitmatte-base-composition-1k/resolve/bf486d01a7d9e3dbcc8400f7942835caf0eaf76e/pytorch_model.bin /m/pytorch_model.bin
ADD --checksum=sha256:67d70e8cbd850adfde5714af6e1b4078cd266b8867a362cdf6023f1f9e045634 \
    https://huggingface.co/hustvl/vitmatte-base-composition-1k/resolve/bf486d01a7d9e3dbcc8400f7942835caf0eaf76e/config.json /m/config.json

FROM python:3.12-slim AS export
# PyTorch's plain CPU kernels: its AVX2 ones die with an illegal instruction on a CPU without AVX2 (an Ivy Bridge Xeon,
# 2026-12-19). The export only traces the graph, so it gives the same ONNX either way.
ENV ATEN_CPU_CAPABILITY=default
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" transformers==4.46.3 safetensors packaging onnx==1.23.0 onnxsim==0.7.3
COPY --from=sources /m /m
COPY addons/matte-vitmatte/export.py addons/patterns.py addons/simplify.py /w/
RUN cd /w && python export.py /m raw.onnx 1024 \
 && python simplify.py raw.onnx simplified.onnx pixels 1,4,1024,1024 \
 && rm raw.onnx
# Then what ONNX Runtime answers for a fixed picture, which the parity test compares burn's output with, and the
# check against what burn-onnx imports (addons/README.md, "Adding a model"), for a model kept in f32
# (--precision full); nothing in this graph needs fixing, and it comes out of the check byte for byte.
# ONNX Runtime is installed only now: with it there, onnxsim folded this graph's resized position tables to other
# last digits (2026-12-02), and the graph is to stay the one exported so far.
RUN pip install --no-cache-dir --root-user-action=ignore onnxruntime==1.23.2
COPY addons/reference.py addons/onnxfix.py addons/burn-onnx-support.json /w/
RUN cd /w && mkdir /out \
 && python reference.py simplified.onnx /out --graph matte-vitmatte --like matte \
 && python onnxfix.py simplified.onnx /out/matte-vitmatte.onnx --precision full \
 && rm simplified.onnx

FROM scratch
COPY --from=export /out/ /
