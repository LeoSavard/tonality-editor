# Running Tonalité without a server install

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Two ways, one codebase, no distribution or app store assumed.

| | One binary (desktop) | Browser alone (desktop and mobile) |
|---|---|---|
| State | **Works** (2026-11-10) | Designed below; parts exist |
| What the person does | Downloads one file, runs it | Opens a web page, may install it as an app |
| Where photos live | Folders on the machine | Files the browser is given |
| GPU | The machine's, through Vulkan / Metal / D3D12 | The browser's WebGPU |
| Everything the editor does | Yes | Not yet: see "What is missing" |

## 1. One binary

```sh
npm --prefix web run build                      # the web app, into web/build
cargo build --release -p tonality --features embed-web
./target/release/sidecar                        # serves ~/Pictures, opens the browser
./target/release/tonality serve ~/Photos --open  # any folders
```

- The web app is compiled into the executable (`rust-embed`, MIT), served with an `index.html` fallback and
  long-lived caching for SvelteKit's hashed files (`crates/tonality/src/main.rs`, `mod embedded`). `--web <dir>`
  still overrides it; a build without the feature reads `/usr/share/tonality/web`, as the image does.
- No arguments means `serve ~/Pictures --open` (`$XDG_PICTURES_DIR` if set). With no `--listen`, it takes the
  first free port from 127.0.0.1:8080, so a second copy or another program on 8080 doesn't stop it.
- State goes to `$XDG_STATE_HOME/sidecar` (else `~/.local/state/sidecar`, `%LOCALAPPDATA%\sidecar` on Windows),
  the cache to `$XDG_CACHE_HOME/sidecar`. Nothing is written beside the binary.
- **Checked**: a release build run straight on a Fedora host, outside the dev container, with nothing
  installed for it; `editor-smoke.mjs` passes against it in WebGPU mode (all 14 steps).
- **What it needs from the system** (`ldd`): glibc, libstdc++, libgomp (OpenMP, for LibRaw), libjpeg.so.62, and
  the Vulkan loader with a driver (loaded at run time; without one it falls back to LibRaw on the CPU and the
  editor hides what needs the GPU). Every mainstream desktop Linux has these. To drop libjpeg and libgomp,
  link them statically in `crates/libraw-sys/build.rs`; glibc's floor is set by the build machine, which is
  why `.github/workflows/binary.yml` builds on the oldest Ubuntu runner.
- **Not done**: macOS and Windows builds (LibRaw's C++ build through `libraw-sys` has to be checked on each),
  signing, and a launcher icon.
- **ExifTool** copies the camera's metadata into exports when it is installed. Without it an export still
  succeeds, carrying only Tonalité's own XMP, and the log says so once (it used to fail outright, which would
  have broken every export from the binary on a desktop without ExifTool; checked with `export-smoke.mjs`).

## 2. Browser alone

The aim: open a page, pick photos, edit, export — on a phone too — with nothing running anywhere but the browser.
What exists:

- `web/libraw/`: LibRaw compiled to WebAssembly (CDDL-1.0, unmodified). `web/libraw/build.sh` needs Emscripten
  (the Dockerfile's `BROWSER_RAW=1` stage has it; the dev image does not).
- `web/src/lib/local/`: decoding a RAW in a worker (`raw.ts`, `raw.worker.ts`), the embedded JPEG shown at once
  (`preview.ts`), a developed photo through the browser's decoder (`decode.ts`), and `develop.ts`, which makes
  the proxy on this GPU with the server's own ingest shaders (`$lib/gpu/ingest`). `web/scripts/raw-parity.mjs`
  checks that proxy against the server's.
- In the browser already: ingest, develop, lens, local contrast and dehaze maps, retouch, brushes, histogram.

What is missing, and how each part maps. The editor talks to the server through one function, `api()` in
`web/src/lib/api.ts`, and through `<img src="/api/…/thumb">`. A **local backend** answers the same routes in
the page — same paths, same JSON, the TypeScript types already generated from the Rust — so the editor does
not change. In the page rather than a service worker, because the GPU work needs WebGPU, which pages have
everywhere and service workers do not.

| Route | Local answer |
|---|---|
| `/api/folders…`, `/open` | The File System Access API's directory picker where it exists (Chromium desktop); elsewhere a file input, the files copied into the origin's private file system (OPFS). |
| `/api/assets/{key}/meta`, `camera`, `focus` | LibRaw-wasm's metadata and colour (`raw.ts`), through the colour crate's wasm (`tonality-color-wasm`). The key stays the SHA-1 of the file's bytes. |
| `proxy`, `thumb` | `developOnDevice` (exists). Thumbs as blob URLs; the `<img>` sources go through a helper instead of a path. |
| `edit`, `history`, `checkout`, `label` | JSON in OPFS with the server's shapes. The history logic (`crates/xmp/src/history.rs`) is plain Rust: compile it to wasm beside the colour crate rather than rewrite it. |
| XMP sidecars | `tonality-xmp` writes through Adobe's XMP Toolkit (C++), which does not build for wasm. A small pure-Rust writer for the `sc:` struct, behind a feature, reading and keeping other namespaces as text, would; then a sidecar is written beside the photo where the directory handle allows it, and offered as a download where not. |
| `presets`, `settings`, `recent` | OPFS / IndexedDB. |
| `loupe`, `preview` | The full-resolution develop on this GPU. A phone holds about 26 MP today (`PHONE_MAX_PIXELS`); tiling (PORTABILITY.md, step 1) is the same work here. |
| Detail (sharpen, denoise) | Server-only now (`crates/engine/src/detail.rs`, `shaders/detail/`). The shaders are WGSL already: port the pass sequence to TypeScript as `ingest.ts` was, with a parity case. |
| `exports` | Develop at full size, encode with `jpeg-encoder` and `tiff` compiled to wasm (both pure Rust), save with the file picker or a download. |
| Lens profiles | Corrections embedded in the file work as they are; the lensfun database (CC BY-SA, downloaded at run time on the server) would be fetched by the page, cached, and credited. |
| Offline | A service worker caching the app shell and the wasm, and the web manifest that exists (`web/static/manifest.webmanifest`), so the page installs and opens with no network. |

Suggested order, each step usable on its own: (1) build LibRaw-wasm in CI and serve it; (2) the local backend
for open, meta, proxy, edit and history with OPFS, behind a `?local` switch; (3) export; (4) detail; (5) XMP
writing; (6) the offline service worker; (7) make local the default when `/api/health` does not answer.
Check each with the existing smoke scripts pointed at the local mode.
