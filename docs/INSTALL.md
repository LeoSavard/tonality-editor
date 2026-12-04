# Installing Tonalité

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Three ways, from simplest. All three are the same program, `tonality serve`.

## 1. One file

Download `tonality` for your platform (CI builds it: `.github/workflows/binary.yml`; Linux x86-64 so far), or
build it — see "From source". Then:

```sh
./tonality                                 # ~/Pictures, browser opened
./tonality serve ~/Photos /mnt/archive      # these folders; open the address it prints
./tonality serve --config tonality.toml      # deploy/tonality.toml.example
```

It needs a GPU driver with Vulkan (Linux, Windows), Metal (macOS) or Direct3D 12 (Windows, untested) — or none,
and it renders on the CPU, several times slower (docs/PORTABILITY.md). On Linux it also uses the system's
libstdc++, libgomp and libjpeg, which desktop distributions have. ExifTool, if installed, copies camera metadata
into exports. State goes to your user state folder, the cache to your user cache folder; nothing is written
beside the binary, and nothing in a photo folder but `.xmp` files.

**Tonalité has no sign-in.** It listens on 127.0.0.1 unless told otherwise. To use it from another device, put
something that authenticates in front: a reverse proxy with a login, a Cloudflare Tunnel with Access, or
`tailscale serve`. Browsers only offer WebGPU on secure pages (HTTPS or localhost); without WebGPU the editor
falls back to the server rendering each change, slower but the same result.

## 2. Container, with the installer

```sh
git clone --recurse-submodules <repository> && cd <repository>
./install
```

`./install` needs bash, Docker with Compose, and the clone. It asks which parts of Tonalité to build —
everything, the core only, or a checklist of the modules (`deploy/options.toml` is the list) — and then only
the questions those parts need: the photo folders, the port (the first free one from 8080 is proposed), the
account that owns the photos, the GPU (NVIDIA through CDI, Intel/AMD through `/dev/dri`, or none: detected and
proposed), HEIC; with Immich, its address, the admin key's file, whether cookies are `Secure` and the Docker
network it is on; with film, a folder of stock files to import and the two standards' files for colour stocks.
`--config tonality.toml` uses an existing configuration as it is instead, and asks which folder of this machine
each of its roots is mounted from.

It then builds the image (`sidecar:<version>-<hash of the choices>`, tagged `tonality:installed-<project>`),
writes `compose.yaml` and `tonality.toml` in `deploy/installed/` (`--dir` for elsewhere), imports the stocks,
starts it, waits for `/api/health` and checks that the server reports the modules that were ticked.
When the clone is at a release tag and the choices are exactly one of the two published images — the core, or
everything with the models, both without HEIC and with RAW decoding in the browser — it pulls that image
(`ghcr.io/leosavard/tonality-editor:<tag>` or `:<tag>-full`) instead of building; `--build` builds anyway,
and a pull that fails (a private repository needs `docker login ghcr.io`) falls back to building.

The answers are kept beside the compose file in `tonality.install`, plain `key=value` lines. A later run shows
them, and Enter rebuilds with the same answers; `e` walks the questions again with them as defaults. Installed
with *everything*, a module a later version adds is turned on; installed with the core or a checklist, it is
announced and left off. `./install --back` starts the image installed before, with the settings it was built
for (and again, to return).

Without a terminal: `--yes` keeps the current settings (and fails on a first install), `--all`, `--core` and
`--modules film,luts` choose the parts, `--set KEY=VALUE` answers a question ahead (the keys are those of
`tonality.install`), and `--print` writes the files without building or starting anything.

- The account that owns the photos must be able to write there: edits are saved as XMP beside the originals.
  Mounted read-only (a question), no edit can be saved there, and the editor says so; `--set writable=/a:/b`
  leaves those folders writable (an editing folder beside read-only libraries).
- HEIC is through libheif (LGPL, run as a separate program, never linked; HEVC is under patent pools): it is
  always asked on its own and off unless chosen, so that the default image stays Apache-2.0 throughout. RAW
  decoding in the browser (LibRaw as WebAssembly, needing Emscripten to build) is on unless unticked.
- *Everything* includes the models (`--target ml`): a long first build, and about 4 GB of GPU memory.

`deploy/compose.yaml` is a hand-written example of the same thing, for a build of your own
(`docker build -t sidecar .`, `--build-arg FEATURES=…`, `--build-arg HEIF=1`, `--build-arg BROWSER_RAW=0`).

## 3. From source

Everything builds inside the dev container, so nothing needs installing on the host but Docker (or Podman):

```sh
git clone --recurse-submodules <repository>
./dev/bootstrap
./dev/run sh -c 'cd web && npm run -s generate && npm run -s build'
./dev/run cargo build --release -p tonality --features embed-web
# the binary: the container's $TONALITY_TARGET_DIR/release/sidecar, in the tonality-dev-cache volume
```

### Rootless Podman

The scripts call `docker`. On a host with rootless Podman and no Docker (Fedora Server, for one), put
`dev/podman` first on the `PATH`: its `docker` runs `podman` and undoes the one difference that matters. `dev/run`
hands new files back with `chown <your uid>`, and under rootless Podman your uid inside the container is a
subordinate uid outside, so the files left you and git refused the repository ("dubious ownership").

```sh
systemctl --user enable --now podman.socket   # Compose talks to Podman through it
sudo dnf install -y docker-compose              # `podman compose` hands over to it
PATH="$PWD/dev/podman:$PATH" ./dev/bootstrap
PATH="$PWD/dev/podman:$PATH" ./install --set user=0:0
```

`--set user=0:0` for the same reason: the container's root is you, so edits are written as your files; any other
uid is a subordinate one on the host and can't write to your folders. An Intel or AMD GPU is `--set gpu=dri`
(`/dev/dri/renderD128` is usually readable by everyone; nothing else is needed). For the container to come back
after a reboot: `loginctl enable-linger $USER` and `systemctl --user enable podman-restart.service`.

To build outside the container you need what `dev/Dockerfile` installs: Rust (edition 2024) with the
`wasm32-unknown-unknown` target, Node 24, a C/C++ compiler, pkg-config, zlib and libjpeg headers, and a Vulkan
loader and driver.
