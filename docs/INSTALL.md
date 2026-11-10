# Installing Sidecar

Three ways, from simplest. All three are the same program, `sidecar serve`.

## 1. One file

Download `sidecar` for your platform (CI builds it: `.github/workflows/binary.yml`; Linux x86-64 so far), or
build it — see "From source". Then:

```sh
./sidecar                                  # ~/Pictures, browser opened
./sidecar serve ~/Photos /mnt/archive      # these folders; open the address it prints
./sidecar serve --config sidecar.toml      # deploy/sidecar.toml.example
```

It needs a GPU driver with Vulkan (Linux, Windows), Metal (macOS) or Direct3D 12 (Windows, untested) — or none,
and it renders on the CPU, several times slower (docs/PORTABILITY.md). On Linux it also uses the system's
libstdc++, libgomp and libjpeg, which desktop distributions have. ExifTool, if installed, copies camera metadata
into exports. State goes to your user state folder, the cache to your user cache folder; nothing is written
beside the binary, and nothing in a photo folder but `.xmp` files.

**Sidecar has no sign-in.** It listens on 127.0.0.1 unless told otherwise. To use it from another device, put
something that authenticates in front: a reverse proxy with a login, a Cloudflare Tunnel with Access, or
`tailscale serve`. Browsers only offer WebGPU on secure pages (HTTPS or localhost); without WebGPU the editor
falls back to the server rendering each change, slower but the same result.

## 2. Container

```sh
docker build -t sidecar .
# then deploy/compose.yaml: set your photo folder, pick the GPU block, `docker compose up -d`
```

- `user:` in the compose file must own the photo folder: edits are saved as XMP beside the originals.
- GPU: `/dev/dri` for Intel and AMD (Mesa), the NVIDIA block for NVIDIA (container toolkit), neither for the
  software renderer.
- `--build-arg HEIF=1` adds HEIC support through libheif (LGPL, run as a separate program, never linked); the
  default image has none, so that it stays Apache-2.0 throughout. `--build-arg BROWSER_RAW=0` leaves out the
  in-browser LibRaw (WebAssembly), which needs Emscripten to build.

## 3. From source

Everything builds inside the dev container, so nothing needs installing on the host but Docker (or Podman):

```sh
git clone --recurse-submodules <repository>
./dev/bootstrap
./dev/run sh -c 'cd web && npm run -s generate && npm run -s build'
./dev/run cargo build --release -p sidecar --features embed-web
# the binary: the container's $SIDECAR_TARGET_DIR/release/sidecar, in the sidecar-dev-cache volume
```

To build outside the container you need what `dev/Dockerfile` installs: Rust (edition 2024) with the
`wasm32-unknown-unknown` target, Node 24, a C/C++ compiler, pkg-config, zlib and libjpeg headers, and a Vulkan
loader and driver.
