# syntax=docker/dockerfile:1
# Sidecar — one image, one process: `sidecar serve` (the web app, the sidecar writer, RAW decoding and the
# GPU renderer). The same binary runs outside a container; see docs/INSTALL.md.
FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends zlib1g-dev libjpeg62-turbo-dev pkg-config \
 && rm -rf /var/lib/apt/lists/* && rustup target add wasm32-unknown-unknown
COPY --from=node:24-trixie-slim /usr/local/bin/node /usr/local/bin/node
COPY --from=node:24-trixie-slim /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build --release -p sidecar -p sidecar-shaders \
 && cargo build --release -p sidecar-color-wasm --target wasm32-unknown-unknown \
 && cp target/release/sidecar /usr/local/bin/sidecar \
 && ./target/release/sidecar-shaders web/src/lib/gpu/wgsl \
 && cp target/wasm32-unknown-unknown/release/sidecar_color_wasm.wasm web/src/lib/color/sidecar_color.wasm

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

FROM debian:trixie-slim AS runtime
ARG VERSION=dev
ARG REVISION=unknown
LABEL org.opencontainers.image.title="Sidecar" \
      org.opencontainers.image.description="A RAW photo editor that keeps its edits in XMP sidecars" \
      org.opencontainers.image.licenses="Apache-2.0" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.version="${VERSION}"
# libEGL, libXext and libX11 are needed by NVIDIA's Vulkan driver inside containers; mesa-vulkan-drivers is
# the open driver for Intel and AMD GPUs (pass /dev/dri) and the software renderer when there is no GPU.
# /cache, /state and /photos exist in the image, owned by the user Sidecar runs as: Docker takes a fresh
# volume's ownership from the image's directory at that path, and a root-owned one could not be written.
RUN apt-get update && apt-get install -y --no-install-recommends \
      libvulkan1 mesa-vulkan-drivers libegl1 libxext6 libx11-6 libgomp1 libjpeg62-turbo zlib1g \
      libimage-exiftool-perl ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home sidecar \
 && mkdir -p /cache /state /photos && chown sidecar:sidecar /cache /state /photos

# Opt-in HEIC support, off in the published image. Every HEIF decoder worth having is LGPL (libheif), which
# an Apache-2.0 image can't link, and HEVC carries patent-pool royalties regardless of the decoder's copyright
# licence. So Sidecar never links one: it runs whatever decoder it finds as a separate program, the boundary
# NOTICE already documents for ExifTool. Building with `--build-arg HEIF=1` installs one and accepts both
# consequences for that build.
ARG HEIF=0
RUN if [ "$HEIF" = "1" ]; then \
      apt-get update && apt-get install -y --no-install-recommends libheif-examples \
   && rm -rf /var/lib/apt/lists/*; \
    fi
COPY --from=build /usr/local/bin/sidecar /usr/local/bin/sidecar
COPY --from=build /src/web/build /usr/share/sidecar/web
COPY LICENSE NOTICE THIRD_PARTY_NOTICES.md /usr/share/doc/sidecar/
COPY third_party/libraw/LICENSE.CDDL /usr/share/doc/sidecar/LibRaw-LICENSE.CDDL
COPY assets/icc/LICENSE /usr/share/doc/sidecar/Compact-ICC-Profiles-LICENSE
ENV NVIDIA_DRIVER_CAPABILITIES=compute,utility,graphics
USER sidecar
ENTRYPOINT ["sidecar"]
# There is no sign-in: publish the port to loopback, or put your own authenticating proxy in front.
CMD ["serve", "--listen", "0.0.0.0:8080", "--state", "/state", "--cache", "/cache", "/photos"]
