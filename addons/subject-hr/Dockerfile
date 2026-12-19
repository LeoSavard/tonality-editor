# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on subject-hr (addons/README.md): the subject mask from BiRefNet HR-matting at 2048 x 2048, where the built-in
# BiRefNet lite works at 1024 x 1024. This recipe exports the model to ONNX (/subject-hr.onnx) with what ONNX Runtime
# answers for a fixed picture (/subject-hr-synthetic.parity.json and its .f32 files), which the parity test compares
# burn's output with; addons/Dockerfile then compiles it into tonality-ml with the other add-ons chosen. Run by
# ./install --add-on subject-hr, never published.
#
# The steps are the ones of every recipe (addons/README.md, "Adding a model"): export at a fixed size, simplify,
# record the reference, fix and check for burn-onnx. Each of the first three runs under capped.py: the export of
# this model once took 60 GB (the exporter used now takes 2), simplifying it takes 9, and ONNX Runtime 20.

# The publisher's code and weights (ZhengPeng7/BiRefNet_HR-matting, MIT), pinned.
FROM scratch AS sources
ADD --checksum=sha256:a5a4de698739ea5e0e8bbab28e1b293dde95092b87a442d566cbc585c53cef55 \
    https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting/resolve/5d6b6f8adcb5b417c871b1d84ceaae9871355b7f/model.safetensors /m/model.safetensors
ADD --checksum=sha256:d0b779ee9a76bf079673c5852c346f439591f016ca0d778a87bbd1dcbe24398a \
    https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting/resolve/5d6b6f8adcb5b417c871b1d84ceaae9871355b7f/config.json /m/config.json
ADD --checksum=sha256:e7b8c2a74f6cea6a59553d517f71d47f2c1d90e670a13416af17c25fe2f3dc52 \
    https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting/resolve/5d6b6f8adcb5b417c871b1d84ceaae9871355b7f/BiRefNet_config.py /m/BiRefNet_config.py
ADD --checksum=sha256:2a45b4e0ece72d7c4212bca1a988e7d7e52bfe9f98ec59c58b8809c8a8b7a831 \
    https://huggingface.co/ZhengPeng7/BiRefNet_HR-matting/resolve/5d6b6f8adcb5b417c871b1d84ceaae9871355b7f/birefnet.py /m/birefnet.py

# The export, on the CPU. timm, kornia and einops are what the publisher's birefnet.py imports; onnxscript is the
# dynamo exporter's translator.
FROM python:3.12-slim AS export
# PyTorch's plain CPU kernels: its AVX2 ones die with an illegal instruction on a CPU without AVX2 (an Ivy Bridge Xeon,
# 2026-12-19). The export only traces the graph, so it gives the same ONNX either way.
ENV ATEN_CPU_CAPABILITY=default
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 torchvision==0.22.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" transformers==4.46.3 timm==1.0.31 kornia==0.9.2 einops==0.8.2 safetensors==0.8.0 packaging pillow \
      onnx==1.23.0 onnxsim==0.7.3 onnxruntime==1.23.2 onnxscript==0.7.2
COPY --from=sources /m /m
COPY addons/subject-hr/export.py addons/patterns.py addons/capped.py addons/simplify.py addons/reference.py \
     addons/onnxfix.py addons/burn-onnx-support.json /w/
# torch.export asks for the user's name, and a build has none.
ENV USER=export HOME=/tmp
RUN cd /w && mkdir /out \
 && python capped.py -- python export.py /m raw.onnx 2048 \
 && python capped.py -- python simplify.py raw.onnx simplified.onnx image 1,3,2048,2048 \
 && python capped.py -- python reference.py simplified.onnx /out --graph subject-hr --like imagenet \
 && python onnxfix.py simplified.onnx /out/subject-hr.onnx \
 && rm raw.onnx raw.onnx.data simplified.onnx

FROM scratch
COPY --from=export /out/ /
