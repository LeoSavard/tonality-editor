# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on subject-small (addons/README.md): the subject mask from BiRefNet lite at 768 x 768, for a GPU without
# the 3.1 GB the built-in graph holds at 1024 x 1024. This one holds 1 GB, and is what answers where the other
# doesn't fit (crates/ml/src/memory.rs); where it does, nothing changes. The same network and weights as the
# built-in one, which is a download fixed at 1024 x 1024: a smaller size has to be exported from the publisher's
# PyTorch, as here. This recipe exports the model to ONNX (/subject-small.onnx) with what ONNX Runtime answers for
# a fixed picture (/subject-small-synthetic.parity.json and its .f32 files), which the parity test compares burn's
# output with; addons/Dockerfile then compiles it into tonality-ml with the other add-ons chosen. Run by
# ./install --add-on subject-small, never published.
#
# Why 768: what a graph holds on the GPU takes a step where one of its tensors passes 256 MB (burn then keeps a
# 2 GB page for it). Measured 2026-12-02, the process's peak: 0.9 GB at 512, 1.1 GB at 768, 3.2 GB at 896 and at
# 1024. And against the mask at 1024, on three pictures: the same subject within 1 % (IoU 0.989 to 0.995) at 768,
# within 2 % at 512.
#
# The steps are the ones of every recipe (addons/README.md, "Adding a model"): export at a fixed size, simplify,
# record the reference, fix and check for burn-onnx. The export script is subject-hr's: the same publisher's code,
# with another backbone and at another size.

# The publisher's code and weights (ZhengPeng7/BiRefNet_lite, MIT), pinned.
FROM scratch AS sources
ADD --checksum=sha256:4417d89795250e698c3cb0ae8df15743810065f646f48a694fdfa7ca052d0815 \
    https://huggingface.co/ZhengPeng7/BiRefNet_lite/resolve/aa62cd87eafb9cc43056d08ef3615a14628b831d/model.safetensors /m/model.safetensors
ADD --checksum=sha256:9dc8614fccddd40c601aeadc69b9db6dd820598179b2a2198492e6ffa016a824 \
    https://huggingface.co/ZhengPeng7/BiRefNet_lite/resolve/aa62cd87eafb9cc43056d08ef3615a14628b831d/config.json /m/config.json
ADD --checksum=sha256:e7b8c2a74f6cea6a59553d517f71d47f2c1d90e670a13416af17c25fe2f3dc52 \
    https://huggingface.co/ZhengPeng7/BiRefNet_lite/resolve/aa62cd87eafb9cc43056d08ef3615a14628b831d/BiRefNet_config.py /m/BiRefNet_config.py
ADD --checksum=sha256:af8568b5be406bf4d2a68a7ed6d72e40f73b37a1fb6fc9ebd71b5b3cbcd069c9 \
    https://huggingface.co/ZhengPeng7/BiRefNet_lite/resolve/aa62cd87eafb9cc43056d08ef3615a14628b831d/birefnet.py /m/birefnet.py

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
 && python capped.py -- python export.py /m raw.onnx 768 \
 && python capped.py -- python simplify.py raw.onnx simplified.onnx image 1,3,768,768 \
 && python capped.py -- python reference.py simplified.onnx /out --graph subject-small --like imagenet \
 && python onnxfix.py simplified.onnx /out/subject-small.onnx \
 && rm raw.onnx raw.onnx.data simplified.onnx

FROM scratch
COPY --from=export /out/ /
