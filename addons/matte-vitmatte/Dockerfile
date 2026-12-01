# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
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
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" transformers==4.46.3 safetensors packaging onnx==1.23.0 onnxsim==0.7.3
COPY --from=sources /m /m
COPY addons/matte-vitmatte/export.py addons/simplify.py /w/
RUN cd /w && python export.py /m raw.onnx 1024 \
 && python simplify.py raw.onnx matte-vitmatte.onnx pixels 1,4,1024,1024 \
 && rm raw.onnx

FROM scratch
COPY --from=export /w/matte-vitmatte.onnx /
