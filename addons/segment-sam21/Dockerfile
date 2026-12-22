# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-on segment-sam21 (addons/README.md): SAM 2.1 (Meta; code and weights Apache-2.0) answers a point and a box
# with a mask, which gives each person in a photo a mask of their own. This recipe exports the model to ONNX as two
# graphs, /segment-sam21-encoder.onnx (once a picture) and /segment-sam21-decoder.onnx (once a person), with what
# ONNX Runtime answers for a fixed picture and five prompts (the .parity.json files and their .f32 files);
# addons/Dockerfile then compiles both into tonality-ml, from the one crate crates/ml-models/sam21. Run by
# ./install --add-on segment-sam21, never published.
#
# SIZE chooses the model: base-plus (the default), tiny, small or large (./install --set segment_size=…). The graphs
# have the same names and shapes whatever the size, so the rest of Tonalité doesn't change with it. Base+ is the
# default as the smallest whose people agree with SAM 3's as well as Large's do (docs/research/people-masks.md); Small,
# as transformers exports it, scored far lower on the same photos, ONNX Runtime and PyTorch agreeing.
ARG SIZE=base-plus

# The publisher's weights and configuration, each size pinned by revision and SHA-256.
FROM scratch AS sources-tiny
ADD --checksum=sha256:48c14467e5cf9e51870511feb72c89688e82dd74523142c0538b663e193ac2a7 \
    https://huggingface.co/facebook/sam2.1-hiera-tiny/resolve/de431c4043854a71d8101e17995dfe596bf101a5/model.safetensors /m/model.safetensors
ADD --checksum=sha256:860aff9751b139d83a4ad7df1e5535416fded533e0ead02625edbefcb9953cce \
    https://huggingface.co/facebook/sam2.1-hiera-tiny/resolve/de431c4043854a71d8101e17995dfe596bf101a5/config.json /m/config.json

FROM scratch AS sources-small
ADD --checksum=sha256:0a4067b11ce1e23d5229203f11c718a823060d15a4b23fa2372a7d4b77cbbc60 \
    https://huggingface.co/facebook/sam2.1-hiera-small/resolve/ee5bba1d82bb8749febdf90f45e84b687142ba03/model.safetensors /m/model.safetensors
ADD --checksum=sha256:97ff9f65b76d107acda4247885f0a5555d0048850ae3c5f97183df289aaecde9 \
    https://huggingface.co/facebook/sam2.1-hiera-small/resolve/ee5bba1d82bb8749febdf90f45e84b687142ba03/config.json /m/config.json

FROM scratch AS sources-base-plus
ADD --checksum=sha256:2012733a0de5d03efd1bba550a2847c4551be9ef2e0d497c83074df66189f780 \
    https://huggingface.co/facebook/sam2.1-hiera-base-plus/resolve/b7320756a13354e7530a63935656d35b2f91a290/model.safetensors /m/model.safetensors
ADD --checksum=sha256:8e24a93b6a40d4dad86eaec383ce7b4044f37ec6360136460f5ff2ce55f87390 \
    https://huggingface.co/facebook/sam2.1-hiera-base-plus/resolve/b7320756a13354e7530a63935656d35b2f91a290/config.json /m/config.json

FROM scratch AS sources-large
ADD --checksum=sha256:dc407dce21301fd94abb395c5099b4f2c455fdc8a8f261ac3d0ea6d4cd197230 \
    https://huggingface.co/facebook/sam2.1-hiera-large/resolve/665f8e2ad61cf5f53d65644ff27c8ee525124610/model.safetensors /m/model.safetensors
ADD --checksum=sha256:00446988cf4d617118d2d347eabe2c46aebed744628facdd540508be30b69ec3 \
    https://huggingface.co/facebook/sam2.1-hiera-large/resolve/665f8e2ad61cf5f53d65644ff27c8ee525124610/config.json /m/config.json

FROM sources-${SIZE} AS sources

# The export, on the CPU. SAM 2 is in transformers only from far later than the 4.46.3 the other recipes pin, and that
# transformers wants a later torch than their 2.7.1: these are the versions the export was made and checked with. Each
# recipe has an image of its own, so the two sets don't meet.
FROM python:3.12-slim AS export
# PyTorch's plain CPU kernels: its AVX2 ones die with an illegal instruction on a CPU without AVX2. The export only
# traces the graph, so it gives the same ONNX either way.
ENV ATEN_CPU_CAPABILITY=default
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.14.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      numpy==2.5.5 transformers==5.27.1 safetensors packaging pillow \
      onnx==1.23.0 onnxsim==0.7.3 onnxruntime==1.23.2 onnxscript==0.7.2
COPY --from=sources /m /m
COPY addons/segment-sam21/export.py addons/segment-sam21/simplify_many.py addons/segment-sam21/reference_decoder.py \
     addons/segment-sam21/parity.py addons/segment-sam21/build.sh \
     addons/capped.py addons/simplify.py addons/reference.py addons/onnxfix.py addons/burn-onnx-support.json /w/
# torch.export asks for the user's name, and a build has none.
ENV USER=export HOME=/tmp
# build.sh holds the steps, each stopping the build when it fails: export both graphs, simplify, record the
# references from the simplified graphs, fix and check for burn-onnx (the encoder for f16, the decoder kept in f32),
# then compare ONNX Runtime on the final graphs with PyTorch.
RUN cd /w && bash build.sh /m /out 8

FROM scratch
COPY --from=export /out/ /
