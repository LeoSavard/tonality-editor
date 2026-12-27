# Running Tonalité without a server install

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

There are two ways to run Tonalité without installing a server, from the same codebase, and neither assumes an app
store or a package.

| | One file (desktop) | The browser alone (desktop and phone) |
|---|---|---|
| State | **Works** | Designed below; some parts exist |
| What you do | Download one file and run it | Open a web page, and perhaps install it as an app |
| Where the photos are | Folders on the computer | Files you give the browser |
| GPU | The computer's, through Vulkan, Metal or Direct3D 12 | The browser's WebGPU |
| Everything the editor does | Yes | Not yet: see "What is missing" |

## 1. One file

```sh
npm --prefix web run build                         # the web app, into web/build
cargo build --release -p tonality --features embed-web
./target/release/tonality                          # serves ~/Pictures and opens the browser
./target/release/tonality serve ~/Photos --open    # any folders
```

- **The web app is compiled into the program** (`rust-embed`, MIT). It is served with an `index.html` fallback, and
  SvelteKit's hashed files are cached for long (`crates/tonality/src/main.rs`, `mod embedded`). `--web <dir>` still
  overrides it, and a build without the feature reads `/usr/share/tonality/web`, as the image does.
- **With no arguments**, it runs `serve ~/Pictures --open` (`$XDG_PICTURES_DIR` if set). With no `--listen`, it takes
  the first free port from 127.0.0.1:8080, so a second copy, or another program on 8080, doesn't stop it.
- **Its state** goes to `$XDG_STATE_HOME/sidecar` (else `~/.local/state/sidecar`, or `%LOCALAPPDATA%\sidecar` on
  Windows), and its cache to `$XDG_CACHE_HOME/sidecar`. Nothing is written beside the program.
- **Checked:** a release build ran straight on a Fedora host, outside the dev container, with nothing installed for
  it, and `editor-smoke.mjs` passed against it in WebGPU mode (all 14 steps).
- **What it needs from the system** (`ldd`): glibc, libstdc++, libgomp (OpenMP, for LibRaw), libjpeg, and the Vulkan
  loader with a driver. The driver is loaded at run time; without one, Tonalité falls back to LibRaw on the CPU and
  the editor hides what needs the GPU.
- **The released file needs less.** It is built on Ubuntu 22.04 (`.github/workflows/binary.yml`), the oldest runner,
  so that it asks for the oldest glibc it can (2.35). It is built with `TONALITY_STATIC_LIBS=1`, which links libjpeg
  and libgomp into it (`crates/libraw-sys/build.rs`): otherwise it would ask for Ubuntu's `libjpeg.so.8`, which
  Fedora and Debian don't have (theirs is `libjpeg.so.62`). What it asks of the system is then glibc 2.35, libstdc++
  (`GLIBCXX_3.4.29`, GCC 11's) and libm. Checked: built so in an Ubuntu 22.04 container, it served the editor on a
  Fedora host.
- **Not done:** macOS and Windows builds (LibRaw's C++ build through `libraw-sys` has to be checked on each),
  signing, and a launcher icon.
- **ExifTool**, when installed, copies the camera's metadata into exports. Without it, an export still succeeds,
  carrying only Tonalité's own XMP, and the log says so once (`export-smoke.mjs` checks it).

## 2. The browser alone

The aim: open a page, pick photos, edit and export, on a phone too, with nothing running anywhere but the browser.

What exists:

- **`web/libraw/`**: LibRaw compiled to WebAssembly (CDDL-1.0, unmodified). `web/libraw/build.sh` needs Emscripten,
  which the Dockerfile's `BROWSER_RAW=1` stage has, so every published image includes it. The dev image doesn't.
- **`web/src/lib/local/`**: decoding a RAW in a worker (`raw.ts`, `raw.worker.ts`), showing its embedded JPEG at once
  (`preview.ts`), decoding a developed photo with the browser's own decoder (`decode.ts`), and `develop.ts`, which
  makes the proxy on this GPU with the server's own ingest shaders (`$lib/gpu/ingest`), and its colour model from
  LibRaw's matrices and a DNG's own tags (its camera profile, the phone's stated gain), which the colour wasm reads
  with the server's parser (`tonality_color::dng`). `web/scripts/raw-parity.mjs` checks both against the server's.
- **Already in the browser:** ingest, develop, lens corrections, the local contrast and dehaze maps, retouching,
  brushes, the histogram, and noise reduction (`$lib/gpu/denoise.ts`).

### What is missing

The editor talks to the server through one function, `api()` in `web/src/lib/api.ts`, and through
`<img src="/api/…/thumb">`. A **local backend** would answer the same routes inside the page, with the same paths
and the same JSON, using the TypeScript types already generated from the Rust, so the editor wouldn't change. It
belongs in the page rather than a service worker, because the GPU work needs WebGPU, which every page has and
service workers don't.

| Route | How the page would answer it |
|---|---|
| `/api/folders…`, `/open` | The File System Access API's directory picker where it exists (Chromium on a desktop); elsewhere, a file input, with the files copied into the origin's private file system (OPFS). |
| `/api/assets/{key}/meta`, `camera`, `focus` | LibRaw-wasm's metadata and colour (`raw.ts`), through the colour crate's wasm (`tonality-color-wasm`). The key stays the SHA-1 of the file's bytes. |
| `proxy`, `thumb` | `developOnDevice`, which exists. Thumbnails as blob URLs, with the `<img>` sources going through a helper instead of a path. |
| `edit`, `history`, `checkout`, `label` | JSON in OPFS, in the server's shapes. The history logic (`crates/xmp/src/history.rs`) is plain Rust: compile it to wasm beside the colour crate rather than rewrite it. |
| XMP sidecars | `tonality-xmp` writes through Adobe's XMP Toolkit, in C++, which doesn't build for wasm. A small pure-Rust writer for the `sc:` struct would, behind a feature, keeping other namespaces as text. A sidecar would then be written beside the photo where the directory handle allows it, and offered as a download where it doesn't. |
| `presets`, `settings`, `recent` | OPFS or IndexedDB. |
| `loupe`, `preview` | The full-resolution develop on this GPU. A phone holds about 26 MP today (`PHONE_MAX_PIXELS`); tiling (PORTABILITY.md, step 1) is the same work here. |
| Sharpening | Server-only for now (`crates/engine/src/detail.rs`, `shaders/detail/`). The shaders are WGSL already: port the Richardson–Lucy passes to TypeScript, as `denoise.ts` was, with a parity case. |
| `exports` | Develop at full size, encode with `jpeg-encoder` and `tiff` compiled to wasm (both pure Rust), and save with the file picker or as a download. |
| Lens profiles | Corrections embedded in the file work as they are. The lensfun database (CC BY-SA, downloaded at run time on the server) would be fetched by the page, cached and credited. |
| Offline | A service worker caching the app shell and the wasm, with the web manifest that exists (`web/static/manifest.webmanifest`), so the page installs and opens with no network. |

### The suggested order

Each step is usable on its own. Check each one with the existing smoke scripts pointed at the local mode.

1. ~~Build LibRaw-wasm in CI and serve it~~: done, in every image built with `BROWSER_RAW=1`.
2. The local backend for open, meta, proxy, edit and history, with OPFS, behind a `?local` switch.
3. Export.
4. Sharpening.
5. Writing XMP.
6. The offline service worker.
7. Making the local backend the default when `/api/health` doesn't answer.
