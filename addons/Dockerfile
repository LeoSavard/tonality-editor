# syntax=docker/dockerfile:1
# SPDX-License-Identifier: Apache-2.0
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# The add-ons' program (addons/README.md): one tonality-ml with every chosen add-on in it, from this checkout so it
# matches the server it runs beside. Each add-on's recipe (addons/<id>/Dockerfile) has exported its model to
# <id>.onnx in the build context `onnx`; ./install runs
#
#   docker build -f addons/Dockerfile --build-context onnx=<exports> --build-arg ADD_ONS=<id>,<id> \
#     --output type=local,dest=<install>/addons .
#
# Out: tonality-ml, each add-on's weights as <id>.bpk beside it, and add-on.json naming the add-ons, the version
# and the converter, which the worker checks before running it (crates/worker/src/models.rs, `add_on_program`).
# An add-on's id is its tonality-ml feature, and its graph's crate is the package tonality-ml-<the id after its first
# dash> in crates/ml-models/ (da3, vitmatte, tonality-ml-hr in birefnet-hr, tonality-ml-small in birefnet-small).
# An add-on of one graph has its weights as <id>.bpk; one of several (segment-sam21: an encoder and a decoder) has
# one crate generating each graph under its own name, and its weights as <id>-<graph>.bpk.
FROM rust:1-trixie AS build
WORKDIR /src
COPY . .
COPY --from=onnx / /w/onnx/
ARG ADD_ONS
# A Cargo target of each checkout's own, as the main Dockerfile's (`TARGET_CACHE`, there).
ARG TARGET_CACHE=default
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=tonality-addons-${TARGET_CACHE},target=/src/target/addons \
    test -n "$ADD_ONS" \
 && export CARGO_TARGET_DIR=/src/target/addons TONALITY_ADD_ON_ONNX=/w/onnx \
 && cargo build --release -p tonality-ml --features "$ADD_ONS" --bin tonality-ml \
 && mkdir /out && cp "$CARGO_TARGET_DIR/release/tonality-ml" /out/tonality-ml \
 && ids="" \
 && for id in $(echo "$ADD_ONS" | tr , ' '); do \
      crate="tonality-ml-${id#*-}"; \
      model="$(dirname "$(ls -t $(find "$CARGO_TARGET_DIR/release/build" -path "*/$crate[-/]*/out/model/*.bpk") | head -1)")"; \
      ls "$model"/*.bpk >/dev/null 2>&1 || { echo "no weights from $crate; there are:" >&2; find "$CARGO_TARGET_DIR/release/build" -name "*.bpk" >&2; exit 1; }; \
      for bpk in "$model"/*.bpk; do \
        graph="$(basename "$bpk" .bpk)"; \
        if [ "$graph" = model ]; then cp "$bpk" "/out/$id.bpk"; else cp "$bpk" "/out/$id-$graph.bpk"; fi; \
      done; \
      ids="$ids${ids:+,}\"$id\""; \
    done \
 && version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)" \
 && converter="$(sed -n 's/^pub const CONVERTER: &str = "\(.*\)";/\1/p' crates/worker/src/models.rs)" \
 && printf '{"add_ons":[%s],"version":"%s","converter":"%s"}\n' "$ids" "$version" "$converter" > /out/add-on.json \
 && cat /out/add-on.json

FROM scratch
COPY --from=build /out/ /
