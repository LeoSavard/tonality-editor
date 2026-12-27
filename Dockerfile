# syntax=docker/dockerfile:1
# Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
# Tonalité — one image, one process: `tonality serve` (the web app, the sidecar writer, RAW decoding and the
# GPU renderer). The same binary runs outside a container; see docs/INSTALL.md.
# `--build-arg FEATURES=…` picks the modules compiled in (docs/MODULES.md): none is the core, `full` all of them.
# `--target ml` adds `tonality-ml` and the models' weights for the `masks` module (build it with that module).
# `--build-arg VIDEO=1` adds ffmpeg, which the `video` module runs (build it with that module; the installer does).
# `--build-arg FORMATS=1` builds that ffmpeg with the GPU's HEVC encoders, NVENC and VA-API, for `video-formats`.
# `--build-context prores-raw=DIR` builds a ProRes RAW decoder's program from DIR into the image (the `prores-raw`
# stages below). No decoder is in this repository: without it, the image has none.
ARG VIDEO=0
ARG FORMATS=0
# The models tonality-ml runs, pinned by SHA-256, converted to ONNX that burn-onnx imports. Two need a Python
# tool each; `dev/ml-models` builds `ml-onnx` from here too, so there is one list of what the models are.
# The conversions are pinned by hash as well: the code in crates/ml-models/ is generated from exactly
# these files, and a converter that starts writing something else must stop the build, not ship weights the
# code can't load.
FROM scratch AS ml-sources
ADD --checksum=sha256:8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4 \
    https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx /w/yunet.onnx
ADD --checksum=sha256:5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333 \
    https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/main/onnx/model.onnx /w/birefnet_lite_dynamic.onnx
ADD --checksum=sha256:c6748b1253a99067ef71f7e26ca71096cd449baefa8f101900ea23016507e0e0 \
    https://storage.googleapis.com/mediapipe-models/image_segmenter/selfie_multiclass_256x256/float32/latest/selfie_multiclass_256x256.tflite /w/multiclass.tflite
ADD --checksum=sha256:afb6a5c28f3b6bf1618c6e43f02073ef9dfdc70e937502d51603e57b0a1df10c \
    https://huggingface.co/onnx-community/depth-anything-v2-small/resolve/main/onnx/model.onnx /w/depth_dynamic.onnx

# BiRefNet lite, simplified at its fixed 1024² input: that resolves the dynamic shapes burn-onnx can't import.
FROM python:3.12-slim AS ml-birefnet
RUN pip install --no-cache-dir --root-user-action=ignore onnx==1.23.0 onnxsim==0.7.3
COPY --from=ml-sources /w/birefnet_lite_dynamic.onnx /w/
RUN cd /w && onnxsim birefnet_lite_dynamic.onnx birefnet.onnx --overwrite-input-shape 1,3,1024,1024 \
 && echo "d46e8e42a87b10478f3b7c710e1903cc45b4cd749de802ef0d53714b101cd952  birefnet.onnx" | sha256sum -c

# MediaPipe's multi-class model ships as TFLite.
FROM python:3.12-slim AS ml-multiclass
RUN pip install --no-cache-dir --root-user-action=ignore onnx==1.23.0 tf2onnx==1.17.0 tensorflow-cpu==2.21.0
COPY --from=ml-sources /w/multiclass.tflite /w/
COPY dev/ml/canonical_names.py /w/
# tf2onnx names folded constants in an order that changes between runs; renamed by first use, the conversion
# is the same file every time, which the committed generated code depends on.
RUN cd /w && python -m tf2onnx.convert --tflite multiclass.tflite --output converted.onnx --opset 17 \
 && python canonical_names.py converted.onnx multiclass.onnx \
 && echo "68cd929ca26e76743337685f155708672495032037277eee35af2fcaaf6a5f05  multiclass.onnx" | sha256sum -c

# Depth Anything V2 Small, simplified at its 518² input like BiRefNet. Only Small is Apache-2.0; Base and Large
# are CC-BY-NC.
FROM python:3.12-slim AS ml-depth
RUN pip install --no-cache-dir --root-user-action=ignore onnx==1.23.0 onnxsim==0.7.3
COPY --from=ml-sources /w/depth_dynamic.onnx /w/
RUN cd /w && onnxsim depth_dynamic.onnx depth.onnx --overwrite-input-shape 1,3,518,518 \
 && echo "f2f2a6917075c03c841dc24ca46a27fa8ddbbf86cb018506fd5b6254a1da1a0a  depth.onnx" | sha256sum -c

FROM scratch AS ml-onnx
COPY --from=ml-sources /w/yunet.onnx /
COPY --from=ml-birefnet /w/birefnet.onnx /
COPY --from=ml-multiclass /w/multiclass.onnx /
COPY --from=ml-depth /w/depth.onnx /

FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends zlib1g-dev libjpeg62-turbo-dev pkg-config \
 && rm -rf /var/lib/apt/lists/* && rustup target add wasm32-unknown-unknown
COPY --from=node:24-trixie-slim /usr/local/bin/node /usr/local/bin/node
COPY --from=node:24-trixie-slim /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm
WORKDIR /src
COPY . .
# Each checkout builds into a Cargo target of its own (`TARGET_CACHE`: the installer names its checkout's, dev/release-check
# each worktree's). Cargo tells a crate is fresh by its files' times and BuildKit's layers by their contents, so a target
# shared with another checkout could hold a crate built from that checkout's newer files and keep it: on 2026-12-26 the
# release check's build of a branch left its shader in the live install's build, which then failed to start.
ARG TARGET_CACHE=default
ARG FEATURES=
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=tonality-target-${TARGET_CACHE},target=/src/target \
    cargo build --release -p tonality ${FEATURES:+--features "$FEATURES"} -p tonality-shaders \
 && cargo build --release -p tonality-color-wasm --target wasm32-unknown-unknown \
 && cp target/release/tonality /usr/local/bin/tonality \
 && ./target/release/tonality-shaders web/src/lib/gpu/wgsl \
 && cp target/wasm32-unknown-unknown/release/tonality_color_wasm.wasm web/src/lib/color/tonality_color.wasm

# LibRaw for the browser (docs/SERVERLESS.md): the server's own LibRaw and shim compiled to WebAssembly with
# Emscripten, pinned to the version it was built and checked with. `--build-arg BROWSER_RAW=0` leaves it out;
# the editor then always asks the server to decode.
ARG BROWSER_RAW=1
ARG EMSDK_VERSION=6.0.13
RUN if [ "$BROWSER_RAW" = "1" ]; then \
      apt-get update && apt-get install -y --no-install-recommends python3 xz-utils && rm -rf /var/lib/apt/lists/* \
   && git clone --depth 1 https://github.com/emscripten-core/emsdk.git /emsdk \
   && /emsdk/emsdk install "$EMSDK_VERSION" && /emsdk/emsdk activate "$EMSDK_VERSION" \
   && bash -c 'source /emsdk/emsdk_env.sh && web/libraw/build.sh'; \
    fi
RUN --mount=type=cache,target=/root/.npm cd web && npm ci --no-audit --no-fund && npm run build

# tonality-ml and its weights. The import runs first and tonality-ml is compiled after it, so the program is
# always built from the same conversion as the weights it ships with: weights are looked up by the names the
# generated code gives them. (Compiled the other way round, a conversion that numbered its constants
# differently from the committed code shipped weights that failed to load.)
FROM build AS build-ml
ARG TARGET_CACHE=default
COPY --from=ml-onnx / /models/src/
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,id=tonality-target-${TARGET_CACHE},target=/src/target \
    cargo build --release -p tonality-ml --features import --bin tonality-ml-import \
 && ./target/release/tonality-ml-import /models \
 && cargo build --release -p tonality-ml --features import --bin tonality-ml \
 && cp target/release/tonality-ml /usr/local/bin/tonality-ml \
 && rm -r /models/src

# A ProRes RAW decoder for module `video-formats` (docs/VIDEO.md, "Formats"), run as a separate program, as ffmpeg is.
# This repository holds none: the stage `prores-raw` is empty, and the image gets no decoder, unless the build is given
# a decoder's source in its place (`--build-context prores-raw=DIR`; the installer's `prores_raw` setting). The source
# is a Cargo package whose binary `tonality-prores-raw`, built with features `cli` and `gpu`, speaks the protocol of
# docs/VIDEO.md ("ProRes RAW").
FROM scratch AS prores-raw
FROM rust:1-trixie AS prores-raw-build
COPY --from=prores-raw / /prr/
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/prr-target \
    mkdir -p /out \
 && if [ -f /prr/Cargo.toml ]; then \
      cd /prr && CARGO_TARGET_DIR=/prr-target cargo build --release --locked --features cli,gpu \
        --bin tonality-prores-raw \
   && cp /prr-target/release/tonality-prores-raw /out/; \
    fi

# ffmpeg for module `video` (docs/VIDEO.md, "ffmpeg in the image"), run as a separate program and never linked. Built
# from its release, pinned by SHA-256 (its signature checked against FFmpeg's release key when the pin was taken), as
# LGPL: no --enable-gpl, no --enable-nonfree, so no x264 or x265. With dav1d and SVT-AV1 (BSD), Debian's. Its own
# decoders read the iPhone's HEVC and ProRes; AAC is its own encoder. With FORMATS=1 (module `video-formats`), the
# GPU's HEVC encoders too: NVENC through NVIDIA's codec headers (MIT; the driver's own library is loaded when it
# runs) and VA-API through libva (MIT). Neither is nonfree to ffmpeg; HEVC itself is under patent pools.
FROM debian:trixie-slim AS ffmpeg-1
ARG FFMPEG_VERSION=7.1.3
ARG FFMPEG_SHA256=f0bf043299db9e3caacb435a712fc541fbb07df613c4b893e8b77e67baf3adbe
ARG FORMATS=0
RUN apt-get update && apt-get install -y --no-install-recommends build-essential nasm pkg-config curl ca-certificates \
      xz-utils libsvtav1enc-dev libdav1d-dev \
 && if [ "$FORMATS" = "1" ]; then apt-get install -y --no-install-recommends libffmpeg-nvenc-dev libva-dev; fi \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /build
RUN curl -fsSLo ffmpeg.tar.xz "https://ffmpeg.org/releases/ffmpeg-${FFMPEG_VERSION}.tar.xz" \
 && echo "${FFMPEG_SHA256}  ffmpeg.tar.xz" | sha256sum -c - \
 && tar xf ffmpeg.tar.xz && cd "ffmpeg-${FFMPEG_VERSION}" \
 && gpu="" && if [ "$FORMATS" = "1" ]; then gpu="--enable-ffnvcodec --enable-nvenc --enable-vaapi"; fi \
 && ./configure --prefix=/opt/ffmpeg --disable-debug --disable-doc --disable-ffplay --disable-network \
      --disable-autodetect --enable-libsvtav1 --enable-libdav1d $gpu \
 && make -j"$(nproc)" && make install \
 && ! ./ffmpeg -hide_banner -buildconf | grep -E -e '--enable-(gpl|nonfree|version3)' \
 && mkdir -p /opt/ffmpeg/share/doc/tonality/ffmpeg && cp COPYING.LGPLv2.1 LICENSE.md /opt/ffmpeg/share/doc/tonality/ffmpeg/ \
 && if [ "$FORMATS" = "1" ]; then \
      cp /usr/share/doc/libffmpeg-nvenc-dev/copyright /opt/ffmpeg/share/doc/tonality/ffmpeg/nv-codec-headers.copyright; fi \
 && rm -rf /opt/ffmpeg/include /opt/ffmpeg/lib /opt/ffmpeg/share/ffmpeg

# Without the module, nothing.
FROM debian:trixie-slim AS ffmpeg-0
RUN mkdir -p /opt/ffmpeg

FROM ffmpeg-${VIDEO} AS ffmpeg

FROM debian:trixie-slim AS runtime
ARG VIDEO=0
ARG FORMATS=0
ARG VERSION=dev
ARG REVISION=unknown
LABEL org.opencontainers.image.title="Tonalité" \
      org.opencontainers.image.description="A RAW photo editor that keeps its edits in XMP sidecars" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.version="${VERSION}"
# libEGL, libXext and libX11 are needed by NVIDIA's Vulkan driver inside containers; mesa-vulkan-drivers is
# the open driver for Intel and AMD GPUs (pass /dev/dri) and the software renderer when there is no GPU.
# /cache, /state, /photos and /videos exist in the image, owned by the user Tonalité runs as: Docker takes a
# fresh volume's ownership from the image's directory at that path, and a root-owned one could not be written
# (/videos is a volume of its own where the installer is told `videos=volume`).
RUN apt-get update && apt-get install -y --no-install-recommends \
      libvulkan1 mesa-vulkan-drivers libegl1 libxext6 libx11-6 libgomp1 libjpeg62-turbo zlib1g \
      libimage-exiftool-perl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home tonality \
 && mkdir -p /cache /state /photos /videos && chown tonality:tonality /cache /state /photos /videos

# Opt-in HEIC support, off in the published image. Every HEIF decoder worth having is LGPL (libheif), which
# an Apache-2.0 image can't link, and HEVC carries patent-pool royalties regardless of the decoder's copyright
# licence. So Tonalité never links one: it runs whatever decoder it finds as a separate program, the boundary
# NOTICE already documents for ExifTool. Building with `--build-arg HEIF=1` installs one and accepts both
# consequences for that build.
ARG HEIF=0
RUN if [ "$HEIF" = "1" ]; then \
      apt-get update && apt-get install -y --no-install-recommends libheif-examples \
   && rm -rf /var/lib/apt/lists/*; \
    fi
# ffmpeg (module `video`): the program, its licence beside Tonalité's, and the two BSD libraries it was built with.
COPY --from=ffmpeg /opt/ffmpeg/ /usr/local/
# With FORMATS=1, libva and the VA-API drivers for Intel and AMD (Mesa's, Intel's media driver); NVENC's library
# comes with NVIDIA's driver, which the container toolkit passes in (`video` among its capabilities, below).
RUN if [ "$VIDEO" = "1" ]; then \
      apt-get update && apt-get install -y --no-install-recommends libsvtav1enc2 libdav1d7 \
   && if [ "$FORMATS" = "1" ]; then \
        apt-get install -y --no-install-recommends libva2 libva-drm2 mesa-va-drivers intel-media-va-driver; fi \
   && rm -rf /var/lib/apt/lists/* \
   && mv /usr/local/share/doc/tonality /usr/share/doc/tonality \
   && ffmpeg -hide_banner -encoders | grep -q libsvtav1 \
   && if [ "$FORMATS" = "1" ]; then ffmpeg -hide_banner -encoders | grep -q hevc_nvenc \
        && ffmpeg -hide_banner -encoders | grep -q hevc_vaapi; fi; \
    fi
COPY --from=build /usr/local/bin/tonality /usr/local/bin/tonality
# The ProRes RAW decoder's program, where the build was given one (the `prores-raw` stages); nothing otherwise.
COPY --from=prores-raw-build /out/ /usr/local/bin/
COPY --from=build /src/web/build /usr/share/tonality/web
COPY LICENSE NOTICE THIRD_PARTY_NOTICES.md /usr/share/doc/tonality/
COPY third_party/libraw/LICENSE.CDDL /usr/share/doc/tonality/LibRaw-LICENSE.CDDL
COPY assets/icc/LICENSE /usr/share/doc/tonality/Compact-ICC-Profiles-LICENSE
COPY assets/fonts/LICENSE /usr/share/doc/tonality/Inter-LICENSE
# `video`: NVENC's library, for module `video-formats`' HEVC (asked for whatever the build; unused without it).
ENV NVIDIA_DRIVER_CAPABILITIES=compute,utility,graphics,video
# The build, for Settings to say which one runs (the owner, 2026-12-19): last, so a new commit rebuilds nothing above.
ENV TONALITY_VERSION="${VERSION}" TONALITY_REVISION="${REVISION}"
USER tonality
ENTRYPOINT ["tonality"]
# There is no sign-in: publish the port to loopback, or put your own authenticating proxy in front.
CMD ["serve", "--listen", "0.0.0.0:8080", "--state", "/state", "--cache", "/cache", "/photos"]

# The same image with the models (module `masks`: build with `--build-arg FEATURES=masks` or `full`), for subject,
# sky, skin, hair, clothes and depth masks, on a GPU with the memory for them (about 4 GB). tonality-ml runs as its
# own process, started for a task and gone when idle.
FROM runtime AS ml
COPY --from=build-ml /usr/local/bin/tonality-ml /usr/local/bin/tonality-ml
COPY --from=build-ml /models /usr/share/tonality/models
LABEL org.opencontainers.image.description="A RAW photo editor that keeps its edits in XMP sidecars, with its machine-learning models"
