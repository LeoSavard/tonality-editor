# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# A recipe, to copy to addons/<id>/Dockerfile and fill in (addons/README.md, "Adding a model";
# addons/subject-hr/Dockerfile is one filled in). The add-on <id>: <what it changes>. This recipe exports the model
# to ONNX (/<id>.onnx) with what ONNX Runtime answers for a fixed picture (/<id>-synthetic.parity.json and its .f32
# files); addons/Dockerfile then compiles it into tonality-ml with the other add-ons chosen. Run by
# ./install --add-on <id>, never published.

# The publisher's code and weights, each pinned by the commit or revision in its address and by its SHA-256: a
# file that changes upstream must stop the build, not ship other weights.
FROM scratch AS sources
ADD --checksum=sha256:<SHA-256> https://huggingface.co/<PUBLISHER>/<MODEL>/resolve/<REVISION>/model.safetensors /m/model.safetensors
ADD --checksum=sha256:<SHA-256> https://huggingface.co/<PUBLISHER>/<MODEL>/resolve/<REVISION>/config.json /m/config.json

# The export, on the CPU: PyTorch only traces the network here. Every version pinned; onnxscript is the dynamo
# exporter's translator, onnxruntime records the reference.
FROM python:3.12-slim AS export
# PyTorch's plain CPU kernels: its AVX2 ones die with an illegal instruction on a CPU without AVX2 (an Ivy Bridge Xeon,
# 2026-12-19). The export only traces the graph, so it gives the same ONNX either way.
ENV ATEN_CPU_CAPABILITY=default
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 torchvision==0.22.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" safetensors==0.8.0 packaging pillow onnx==1.23.0 onnxsim==0.7.3 onnxruntime==1.23.2 onnxscript==0.7.2
COPY --from=sources /m /m
COPY addons/<id>/export.py addons/patterns.py addons/capped.py addons/simplify.py addons/reference.py \
     addons/onnxfix.py addons/burn-onnx-support.json /w/
# torch.export asks for the user's name, and a build has none.
ENV USER=export HOME=/tmp
# The four steps, each stopping the build when it fails:
#   export.py      the network at its fixed size (<INPUT> is the graph's input name, 1,C,S,S its shape)
#   simplify.py    shapes resolved and constants folded at that size
#   reference.py   ONNX Runtime's answer for a fixed picture, prepared as tonality-ml prepares it for this model
#                  (--like imagenet | unit-nhwc | bgr255 | matte), recorded from the graph before anything is fixed
#   onnxfix.py     the fixes burn-onnx needs, then the check against what it imports; --precision full for a model
#                  kept in f32 on every GPU (Floats::Full in crates/ml/src/lib.rs), half (the default) otherwise
# capped.py keeps each under 45 GB and stops it if the machine has under 10 GB left: a `docker build` step has no
# memory limit of its own.
RUN cd /w && mkdir /out \
 && python capped.py -- python export.py /m raw.onnx <S> \
 && python capped.py -- python simplify.py raw.onnx simplified.onnx <INPUT> 1,<C>,<S>,<S> \
 && python capped.py -- python reference.py simplified.onnx /out --graph <id> --like <LIKE> \
 && python onnxfix.py simplified.onnx /out/<id>.onnx --precision half \
 && rm -f raw.onnx raw.onnx.data simplified.onnx

FROM scratch
COPY --from=export /out/ /
