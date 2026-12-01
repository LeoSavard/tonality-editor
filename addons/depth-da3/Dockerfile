# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# The add-on depth-da3 (addons/README.md): Depth Anything 3 Metric-Large in place of the built-in depth. Built on
# the server that asks for it, never published: `./install --add-on depth-da3` runs
#
#   docker build -f addons/depth-da3/Dockerfile --output type=local,dest=<install>/addons/depth-da3 .
#
# from the repository's root. It downloads the publisher's code and weights (pinned below), exports the network to
# ONNX, has burn-onnx generate its graph's Rust and compiles a tonality-ml with it (feature `depth-da3`). The output
# is three files: that tonality-ml, the weights (depth-da3.bpk) and a stamp (add-on.json) naming the version and the
# converter, which the worker checks before running it (crates/worker/src/models.rs, `add_on`). Python, PyTorch and
# the Rust toolchain stay in the build's layers.

# The publisher's code (ByteDance-Seed/Depth-Anything-3, Apache-2.0) and the model's weights
# (depth-anything/DA3METRIC-LARGE, Apache-2.0), both pinned.
FROM scratch AS sources
ADD https://github.com/ByteDance-Seed/Depth-Anything-3.git#3d835ec1a5802d64a8b8b15f817a1ab54809bfe4 /da3
ADD --checksum=sha256:bbea5b0b3ee389849cffa7ddae89de064a90abd2b055fc5aa99aac68db324776 \
    https://huggingface.co/depth-anything/DA3METRIC-LARGE/resolve/4010e39f3634a45bc60553321fb49fb760bd594e/model.safetensors /w/model.safetensors

# The export, on the CPU: PyTorch only traces the network here.
FROM python:3.12-slim AS export
RUN pip install --no-cache-dir --root-user-action=ignore --index-url https://download.pytorch.org/whl/cpu \
      torch==2.7.1 torchvision==0.22.1 \
 && pip install --no-cache-dir --root-user-action=ignore \
      "numpy<2" einops==0.8.1 omegaconf==2.3.0 safetensors==0.6.2 packaging pillow addict==2.4.0 onnx==1.23.0 onnxsim==0.7.3
COPY --from=sources /da3 /da3
COPY --from=sources /w/model.safetensors /w/
COPY addons/depth-da3/export.py /w/
# Simplified at its fixed input, as the Dockerfile does for the shipped models: it resolves the shapes burn-onnx
# can't import.
RUN cd /w && python export.py model.safetensors /da3 raw.onnx 504 \
 && onnxsim raw.onnx da3.onnx --overwrite-input-shape 1,3,504,504 \
 && rm raw.onnx model.safetensors

# tonality-ml with the add-on's graph, from this checkout, so it matches the server it runs beside.
FROM rust:1-trixie AS build
WORKDIR /src
COPY . .
COPY --from=export /w/da3.onnx /w/da3.onnx
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target/addon-depth-da3 \
    export CARGO_TARGET_DIR=/src/target/addon-depth-da3 TONALITY_DA3_ONNX=/w/da3.onnx \
 && cargo build --release -p tonality-ml --features depth-da3 --bin tonality-ml \
 && mkdir /out && cp "$CARGO_TARGET_DIR/release/tonality-ml" /out/tonality-ml \
 && cp "$(find "$CARGO_TARGET_DIR/release/build" -path '*/out/da3/da3.bpk' -newer /w/da3.onnx | head -1)" /out/depth-da3.bpk \
 && version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" \
 && converter="$(sed -n 's/^pub const CONVERTER: &str = "\(.*\)";/\1/p' crates/worker/src/models.rs)" \
 && printf '{"add_on":"depth-da3","version":"%s","converter":"%s"}\n' "$version" "$converter" > /out/add-on.json \
 && cat /out/add-on.json

FROM scratch
COPY --from=build /out/ /
