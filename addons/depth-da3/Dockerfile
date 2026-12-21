# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on depth-da3 (addons/README.md): Depth Anything 3 Metric-Large in place of the built-in depth. This recipe
# downloads the publisher's code and weights (pinned below) and exports the network to ONNX (/depth-da3.onnx);
# addons/Dockerfile then compiles it into tonality-ml with the other add-ons chosen. Run by ./install --add-on
# depth-da3, never published. Python and PyTorch stay in the build's layers.

# The publisher's code (ByteDance-Seed/Depth-Anything-3, Apache-2.0) and the model's weights
# (depth-anything/DA3METRIC-LARGE, Apache-2.0), both pinned.
FROM scratch AS sources
ADD https://github.com/ByteDance-Seed/Depth-Anything-3.git#3d835ec1a5802d64a8b8b15f817a1ab54809bfe4 /da3
ADD --checksum=sha256:bbea5b0b3ee389849cffa7ddae89de064a90abd2b055fc5aa99aac68db324776 \
    https://huggingface.co/depth-anything/DA3METRIC-LARGE/resolve/4010e39f3634a45bc60553321fb49fb760bd594e/model.safetensors /w/model.safetensors

# The export, on the CPU: PyTorch only traces the network here.
FROM python:3.12-slim AS export
# PyTorch's plain CPU kernels: its AVX2 ones die with an illegal instruction on a CPU without AVX2 (an Ivy Bridge Xeon,
# 2026-12-19). The export only traces the graph, so it gives the same ONNX either way.
ENV ATEN_CPU_CAPABILITY=default
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 torchvision==0.22.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" einops==0.8.1 omegaconf==2.3.0 safetensors==0.6.2 packaging pillow addict==2.4.0 onnx==1.23.0 onnxsim==0.7.3
COPY --from=sources /da3 /da3
COPY --from=sources /w/model.safetensors /w/
COPY addons/depth-da3/export.py addons/simplify.py /w/
# Simplified at its fixed input, as the Dockerfile does for the shipped models: it resolves the shapes burn-onnx
# can't import.
RUN cd /w && python export.py model.safetensors /da3 raw.onnx 504 \
 && python simplify.py raw.onnx simplified.onnx image 1,3,504,504 \
 && rm raw.onnx model.safetensors
# Then what ONNX Runtime answers for a fixed picture, which the parity test compares burn's output with, and the
# check against what burn-onnx imports (addons/README.md, "Adding a model"); nothing in this graph needs fixing,
# and it comes out of the check byte for byte. ONNX Runtime is installed only now: with it there, onnxsim folds
# some constants to other last digits (2026-12-02), and the graph is to stay the one exported so far.
RUN pip install --no-cache-dir --root-user-action=ignore onnxruntime==1.23.2
COPY addons/reference.py addons/onnxfix.py addons/burn-onnx-support.json /w/
RUN cd /w && mkdir /out \
 && python reference.py simplified.onnx /out --graph depth-da3 --like imagenet \
 && python onnxfix.py simplified.onnx /out/depth-da3.onnx \
 && rm simplified.onnx


FROM scratch
COPY --from=export /out/ /
