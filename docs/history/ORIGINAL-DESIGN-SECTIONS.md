# Sections of the original design that the core replaced

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Moved from DESIGN.md (2026-11-10), unchanged: the plan-era notes, the Immich topology and opening flow, the
original API, the original repository layout and models, and the build order.

## 0. Summary

Three services beside an existing Immich install, shipped as one Apache-2.0 Docker image on GitHub Container Registry:

- **tonality-web** — SvelteKit web app. Opens from an iOS Shortcut in Safari (primary) or the Android share sheet, renders a 16-bit linear proxy through a WGSL develop pipeline in WebGPU, computes the histogram on the GPU.
- **tonality-api** — Rust (axum). Resolves a shared photo to its original on disk, reads and writes XMP sidecars (the only process that can write into the libraries), schedules jobs, streams export progress over SSE, uploads versions to Immich and stacks them.
- **tonality-worker** — Rust. LibRaw decode plus wgpu on Vulkan on the RTX card: ingest (demosaic, highlight reconstruction, proxy), 1:1 loupe tiles, full-resolution export. Mounts the libraries read-only.

One rule holds the design together: **every develop module is written once in WGSL** and runs both in the browser (WebGPU — Metal underneath on iPhone) and on the server (wgpu → Vulkan). Preview and export are the same code, so what the user approved on the phone is what gets rendered.


## 1. Where the plan changes

Everything the plan selected stays. These points either can't work as written or leave a hole.

| Kind | Plan says | Problem | Design | § |
|---|---|---|---|---|
| Breaks | Client `POST`s; backend answers with `text/event-stream`; `EventSource` reconnects | `EventSource` only issues `GET` — it can't send a body, so it can't open or resume a `POST` stream. | `POST /api/exports` creates a job (`202`). `GET /api/exports/{id}/events` streams it. The job lives server-side; reconnects replay via `Last-Event-ID`. | 9 |
| Breaks | RAW directory `:ro`, "parallel overlay" `:rw`, `.xmp` written next to the RAW | A file can't be created beside a RAW through a read-only mount; an overlay's upper directory puts the `.xmp` where Immich and darktable never look. | Split privilege by process: the worker (which parses RAW files) mounts `:ro`; the api mounts the same host paths `:rw` and its writer can only create `*.xmp` beside an existing original, atomically. Filesystem snapshots are the backstop. | 2, 4 |
| Breaks | Web Share Target is the entry vector | No support on iOS or iPadOS — the primary platform. Android only (plus ChromeOS). A share also delivers file bytes, not a path or an ID. | On iPhone, a Shortcut in the share sheet sends the file's hash, name and capture date to Safari; the api finds the original through the library's date layout. Android keeps the share target; desktop pastes an Immich link. Nothing is uploaded. | 3 |
| Breaks | Proxy as "16-bit half-float OpenEXR or PNG" | PNG has no half-float type; browsers decode 16-bit PNG to 8 bits and can't decode EXR natively. | Raw little-endian RGBA16F bytes with HTTP compression, handed to `writeTexture` into an `rgba16float` texture unchanged. | 5 |
| Breaks | Highlight recovery kicks in when exposure pushes values above 1.0 | In a float pipeline ×2^EV loses nothing; clipping happened at the sensor. Clamping at 1.0 before tone mapping throws away the range that recovery needs. | No clamp in linear stages. Reconstruction runs on the server against the sensor saturation mask; per-pixel clip coverage ships in the proxy's alpha channel for a cheap client-side blend. | 5, 7 |
| Breaks | Client WebGPU shaders; server "headless compute shaders" | Two implementations of the same math drift; the export stops matching the preview. | WGSL single source, wgpu on the server, parity checks in CI and on the iPhone itself. | 7, 12 |
| Refine | AMaZE on the GPU via LibRaw | LibRaw demosaics on the CPU only; AMaZE has no production GPU implementation (darktable runs it on CPU). | RCD on the GPU for Bayer (close to AMaZE, GPU-friendly); Markesteijn 3-pass on the GPU for X-Trans. Port from vkdt's GLSL compute shaders (BSD-2-Clause) and LibRaw's X-Trans code (LGPL-2.1 or CDDL-1.0): both sit closer to WGSL than darktable's OpenCL and fit Tonalité's Apache-2.0 image (§12). AMaZE exists only as GPL-3.0 code and is left out. | 5, 12 |
| Refine | Static camera → Rec.2020 matrix; temperature-only WB | DNG dual-illuminant matrices are interpolated by white balance. Temperature alone can't neutralize green/magenta casts. | CPU recomputes the matrix on every WB change; add a Tint control. | 7 |
| Refine | HSL with piecewise-linear bands | HSL isn't perceptual (lightness moves with hue); piecewise bands tear at band edges. | Same 8-band Hue/Saturation/Luminance controls, evaluated in OKLCh with overlapping raised-cosine weights that sum to 1. | 7 |
| Refine | Cubic splines for curves | Natural cubic splines overshoot and can invert tones between control points. | Monotone cubic (Fritsch–Carlson), baked to a 4,096-entry LUT on each edit. | 7 |
| Refine | γ = 2.2 before sRGB / Display P3 | Both spaces use the piecewise sRGB transfer; 2.2 won't match the exported file. | sRGB transfer function in preview and export alike. | 8 |
| Gap | Spatial passes bypassed on the client | At proxy scale (a third to a quarter of sensor width) noise and fine detail are invisible, so Sharpen and Denoise would be set blind. | Server-rendered 1:1 loupe tiles from a full-resolution buffer kept in VRAM for the session. | 5 |
| Gap | Histogram compute evaluates "the pipeline output" | A compute shader can't read back a canvas texture after it's presented. | Develop into an offscreen texture that feeds both the view pass and the histogram. | 7, 8 |


## 2. Topology

```
iPhone: Immich app ──share──▶ Shortcut (hash · name · date) ──Open URL──▶ Safari editor ──HTTPS──▶ Caddy ──▶ tonality-api ──jobs──▶ tonality-worker
                                                                                                             │   ▲ lookup/upload/stack   │
                                                                                                             │   └──── immich-server     │
                                                                                               rw, *.xmp only▼                           ▼ ro
                                                                                     external + internal libraries (same date layout)
```

| Container | Runs | Library mounts | Other mounts | Network |
|---|---|---|---|---|
| tonality-api | HTTP, auth, `/open` and resolve, XMP read/write, job scheduler, SSE, Immich client, static web build | `/library/external`, `/library/internal` rw — writes `*.xmp` only | `/cache` ro, `/state` rw (sessions, recent list, outbox manifests), `tonality.toml` ro | Caddy, immich-server, worker |
| tonality-worker | LibRaw + wgpu (Vulkan): ingest, loupe, export | `/library/external`, `/library/internal` ro | `/cache` rw | internal only |
| caddy (existing) | TLS, reverse proxy | — | — | public |
| immich-server (existing) | unchanged — pinned at 3.1.0 | — | — | — |

**The XMP writer** is the only code path that writes into a library:

1. `realpath(target)` resolves under a configured root; no symlink leaves it.
2. The target ends in `.xmp` and its original exists as a regular file.
3. Write `.<name>.xmp.tmp-<random>` with `O_EXCL` in the same directory, `fsync`, `rename()` over the target, `fsync` the directory.
4. The writer exposes no delete, truncate, or chmod.

It still holds write access to directories, so btrfs/ZFS snapshots of both libraries are the real safety net.

**GPU sharing.** RTX A4000 (16 GB) and RTX 4000 Ada (20 GB) both fit; budget for 16 GB, because Immich's ML and transcoding use the same card. The worker enforces a configurable VRAM budget (default 8 GB) and runs two queues: *interactive* (proxy, loupe) and *export*. Exports yield at tile boundaries when interactive work arrives.


## 3. Opening a photo

| Platform | User action | Mechanism |
|---|---|---|
| iPhone / iPad — primary | Share → *Edit in Tonalité*, from the Immich app | Shortcut → Safari `GET /open?…` |
| Android | Share → Tonalité, from the Immich app | Web Share Target → service worker → `/open` |
| Desktop | Paste an Immich photo link | `/photos/<uuid>` → Immich API → checksum → `/open` |
| Any | Choose or drag a file on the device being edited on | `POST /api/intake` → Immich upload → `/edit/{assetKey}` |

### The iOS Shortcut

*Edit in Tonalité* — shown in the share sheet, accepts Images and Files:

1. **Get Details of Images** → Date Taken → **Format Date** (Date Format: ISO 8601, Include ISO 8601 Time on) → `taken`, e.g. `2018-03-27T13:11:29-04:00`
2. **Get Details of Files** → Name → **URL Encode** → `name`
3. **Get Details of Files** → File Size → **Format File Size** (bytes, no units) → `size`
4. **Generate Hash** (SHA1) of the Shortcut input → `sha1`
5. **Open URLs** → `https://edit.example.com/open?sha1=…&name=…&taken=…&size=…`

Use ISO 8601 rather than the Long formats. Long output (`March 27, 2018 at 13:11:29 EDT`) follows the phone's language and region settings — month names, the word "at", 12- or 24-hour clock, and a time-zone abbreviation instead of an offset — so a settings change would silently break parsing. The api still accepts the English Long form as a fallback.

It reads the file the Immich app already downloaded in order to share it; nothing is uploaded. Distributed as an iCloud link with an Import Question for the server address, linked from the editor's `/setup` page, with a copy kept in `ios/`.

**Why Safari and not the Home Screen app.** iOS can't route a URL into a Home Screen web app, so a Shortcut always lands in Safari. Sign in once there. The Home Screen app, if installed, shows *Recent* — the last 50 photos opened from any device — so a photo can be reopened without sharing it again.

### `GET /open`

Cookie-authenticated (a signed-out visitor goes to sign-in and comes back). It resolves the photo, records it in *Recent*, starts ingest in the background so the proxy is usually decoding before the page loads, and answers `303 → /edit/{assetKey}`. Several candidates go to `/pick`, which shows Immich thumbnails; no match goes to `/pick` with search.

The recorded path can stop being true while the record stays valid — Immich moves a file in its internal
library whenever the storage template's inputs change. So a stored path that no longer exists is re-resolved
through Immich by asset id, once, and written back, rather than every route failing until the photo is opened
from Immich again. Reopening from *Recent* is the case this matters for; `/open` always resolves afresh.

### Intake from the editing device

Every route above finds a photo that is already on the server. `POST /api/intake` (multipart, one `file`
field) is for one that isn't: a photo picked on the phone or laptop doing the editing, or dropped on the home
page.

It is not a separate kind of asset. An edit lives in an XMP beside an original, so the original has to become
a file in a library root before there is anywhere to put one — the photo is uploaded to Immich with the
user's own key, and from there it is opened exactly like anything else. Nothing downstream of `/edit/{key}`
knows it arrived this way.

The one wrinkle is timing. `POST /api/assets` returns as soon as the bytes land, but the capture date the
storage template is keyed on comes from metadata extraction, which runs after — so for a moment the asset's
`originalPath` names somewhere Tonalité either can't see or would open only to have the file move out from
under it. Intake polls the asset until its path maps to a file under a configured root, for up to 20 seconds,
and otherwise says the photo is safely in the library but not openable from here yet. An exact duplicate is
already filed and resolves on the first try.

**`?to=folder`: the editing folder.** The library is one destination, not the only one. A root declared with
no `immich_prefix` is a folder Immich knows nothing about — an *editing* folder — and marking one `intake =
true` makes it where imported photos go. `POST /api/intake?to=folder` writes the bytes there itself: no
upload, no key, nothing to tell Immich, and nothing to wait for a library to file.

What a library does for free then has to be done here. Immich settles a photo's path by its capture date
through the storage template; this does the same, with the date read from the file — which only the worker
can do. So the bytes are written to a staging name inside the root (`.incoming/`, hidden, and on the same
filesystem so what follows is a rename rather than a copy), ingested to learn `capturedUnix`, and renamed
into the folder the root's template gives for that date. A file with no `DateTimeOriginal` is filed under the
day it was imported, as a library with nothing else to go on would file it. A failure anywhere after the
write takes the staged file away again.

A name already taken in that folder is stepped past — `IMG_1768-1.CR2`, `-2` — unless the file already there
holds *exactly* these bytes, in which case that is the same photo and its path is what comes back: importing
one twice gives one file and one asset key, as it would in a library. From there it is opened, edited and
tonality-written exactly like anything else; the XMP lands beside the original in the editing folder.

**The folder is bounded, and that is the point.** A library is a disk someone chose; the editing folder is
usually a volume inside the image, so left alone it grows until the host fills up — one 30 MB original at a
time, for as long as anyone keeps editing. `intake_limit` (default **4**) is what stops that. It is
deliberately small: the folder is a workbench, not a shelf, and the components are all here for anyone who
wants a bigger one.

What goes when the folder is full is **the oldest photograph that has been exported**. A render of it exists
somewhere else, so the folder is no longer the only copy of that work. A photograph nobody has exported is
never chosen, however old — losing it to make room would be the editor deleting someone's negative — and an
import that would need one is **refused**, with the person deciding what to let go of instead.

The question is asked before the file picker opens, not after a photo has been chosen and uploaded: the home
page reads `GET /api/intake/folder` and, when the folder is full, puts a message between the import button
and the picker naming exactly what would go. `make_room` asks the same question again when the bytes arrive,
because a client that skipped the message still meets the rule. A re-import of something already there is a
duplicate and adds nothing, so the check sits *after* the dedupe — being full never costs you a photograph
you were only reopening.

`DELETE /api/intake/folder/{key}` takes one out by hand: the original, both spellings of its sidecar, and the
record it was ever opened, after which the template's now-empty directories are pruned back to the root. This
is the one place Tonalité deletes a photograph, so it is confined to the intake root, keyed by content hash
rather than path — a key is not a path, and nothing outside the folder is nameable through it. In the
interface it takes **two taps**: the first arms the button and says `Remove?`, the second does it, and an
armed button disarms itself after four seconds.

`GET /api/session` reports `intakeFolder` (the root's name, or `null`), so the home page offers the choice
only where there is one. `?to=immich` without an Immich library answers `501`, and so does `?to=folder`
without an editing folder; with no `?to=` at all the destination is the library, which is what it always was.

### Library roots

```toml
# tonality.toml
[immich]
admin_api_key_file = "/run/secrets/immich_admin_key"   # job.create only; internal-library sidecar discovery (§4)

[[roots]]
name          = "external"
immich_prefix = "/mnt/photos"                     # originalPath prefix inside immich-server
mount         = "/library/external"
template      = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"
month_locale  = "en"                              # 09.September
moves_files   = false                             # Immich never moves external files

[[roots]]
name          = "internal"
immich_prefix = "/data/library/<storage label>"
mount         = "/library/internal"
template      = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"
month_locale  = "en"
moves_files   = true                              # storage template applies

[[roots]]
name          = "Editing folder"                  # shown on the home page
# No immich_prefix: Immich knows nothing about this folder, so no lookup can resolve into it and no file in
# it is ever given an originalPath. It is an editor's folder, not a second library.
mount         = "/library/editing"
template      = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"
month_locale  = "en"
intake        = true                              # photos imported from the device land here
```

A root without `immich_prefix` drops out of `mount_path` and `immich_path`, which is the whole of what makes
it invisible to Immich: the checksum and `originalPath` steps of the cascade below can never name it, and the
template step skips it whenever Immich is configured. Where Immich is *not* configured, its files resolve by
date and name like any other root's — which is the filesystem editor's configuration, a deployment with no
Immich in it at all. At most one root is the intake; the first one marked wins.

### Resolution cascade

tonality-api tries each in turn and stops at the first hit:

1. **Checksum** (when `sha1` is present) — `POST /api/search/metadata { checksum }` with the requesting user's API key. Immich 3.1.0 accepts the checksum as 40-character hex or 28-character base64, so the Shortcut's hex goes through unchanged → `originalPath` → matching root by prefix → mount path. This also proves the user may open the photo.
2. **Date and name through the template** (when `taken` and `name` are present) — take the calendar date exactly as written in `taken`, in the phone's time zone and never converted to UTC (`13:11:29-04:00` on 27 March stays 27 March). Render each root's template for that date, e.g. `2026/09.September/2026-09-14/`, and look for `DSC_1234.*` and `DSC_1234+N.*` there, then in the previous and next day's folders (captures near midnight, time zones). Among stem matches prefer RAW extensions over a camera JPEG, then an exact name, then matching size, then matching SHA-1. Confirm Immich lists an asset at that path for this user with `POST /api/search/metadata { originalPath }` — a case-insensitive substring match in 3.1.0, so compare the returned path exactly. Works without the hash, and even if a share delivers a converted file, because only the stem has to match.
3. **Filename search** — `POST /api/search/metadata { originalFileName }`, also a substring match, filtered to exact stem matches. One match opens; several go to the picker.
4. **Picker** with search.

Draft 1's local hash index is gone: the strict layout makes step 2 two or three directory listings, with no scan and no dependency on Immich's database.

`assetKey` is the hex SHA-1 of the original's bytes — content-derived, identical to what Immich computes, unchanged by any database rebuild. When resolution succeeded without a hash, the api computes it from the NVMe copy (well under a second for a 60 MB RAW). Immich UUIDs appear only transiently (step 1, desktop links); nothing stores them.

**Confirmed:** the Immich iOS app pulls the original asset from the server before sharing, so the Shortcut receives the RAW's exact bytes under its original name with a readable Date Taken. *Generate Hash* runs from the share sheet on the largest RAW in the library, and its result matches `sha1sum` of the file on the server — so step 1 resolves every share directly, and step 2 only runs when Immich can't answer (unreachable, or mid-rescan after a database rebuild).

**Also confirmed:** folder month names are English (`09.September`), matching `month_locale = "en"`.

**Immich's own edits.** Immich 3.x can crop, rotate and mirror an asset itself. Those edits live in Immich's database and change its thumbnails, not the file. Tonalité develops the untouched original and ignores them; when the RAW's asset reports `isEdited`, the editor says so. If a share ever delivers Immich's edited rendering instead of the original, the hash won't match and step 2 still finds the RAW by its stem.

**Browsing folders.** Without Immich there is no library to share from, and the editing folder lists only what was imported; a photo already on disk could be opened only by knowing its path (`/open?path=`, off by default). The home page's **Folders** section is a file browser over the folders Immich doesn't stand in front of: the editing folder, and every root when no Immich is configured. A library Immich serves is never listed — Immich decides who sees which of its photos, and listing its folders would step round that. `GET /api/folders`, `GET /api/folders/{root}/list?dir=` (one level: subfolders, dated ones newest first, and the editable files with their size and whether a sidecar sits beside them; at most 5,000 entries) and `POST /api/folders/{root}/open { path }`, which admits the file as `/open` does and answers with its key. Paths are plain names below the root for this user (`per_user` included), checked again after links are resolved, so `..`, an absolute path or a link out of the root lead nowhere. A browser, not a catalogue: nothing is indexed, decoded or written by looking — the darktable warning about XMPs written on import applies. Thumbnails would need a decode per file and are left out. Checked by `folders_smoke` (`web/scripts/folders-smoke.mjs`) and `paths_stay_inside_the_root`.


## 10. API

| Method | Path | Purpose |
|---|---|---|
| GET | `/open` | `?sha1&name&taken&size` → resolve, record in Recent, start ingest, `303` to the editor or picker |
| POST | `/api/resolve` | `{ sha1?, name?, taken?, size?, immichAssetId? }` → `{ assetKey, filename, camera, hasTonality }` or `{ candidates }` |
| GET | `/api/recent` | Last 50 photos opened by this user, any device |
| GET | `/api/assets/{key}/meta` | Dimensions, orientation, as-shot WB (K, tint), multipliers, matrices, EXIF, export versions |
| GET | `/api/assets/{key}/proxy?long_edge=` | RGBA16F bytes (§5) |
| POST | `/api/assets/{key}/loupe` | 1:1 tile, PNG |
| GET | `/api/assets/{key}/edit` | Params + `ETag` |
| PUT | `/api/assets/{key}/edit` | Commit; `If-Match` required; `412` on conflict |
| POST | `/api/intake` | multipart `file` → upload to Immich, `{ assetKey }`; `501` without a library |
| POST | `/api/exports` | `202` new job, or `200` existing version; `Idempotency-Key`; `destination` |
| GET | `/api/exports/{id}/events` | `text/event-stream` |
| GET | `/api/exports/{id}` | Status snapshot |
| DELETE | `/api/exports/{id}` | Cancel |

**Auth.** The user signs in once per browser (Safari, Home Screen app, desktop) with an Immich API key holding `asset.read`, `asset.view` (thumbnails in the picker), `asset.upload`, `asset.update` and `stack.create` — stack creation in 3.1.0 checks `asset.update` on each asset. The admin key for internal-library sidecar discovery (§4) is separate, holds only `job.create`, and is read from a Docker secret. It's stored server-side, encrypted at rest; the browser gets an HttpOnly, `SameSite=Lax` session cookie — `Lax` so the cookie comes along on the top-level navigation from the Shortcut. Every resolve goes through that key, so nobody opens a photo Immich wouldn't show them.

```ts
type Band = 'red' | 'orange' | 'yellow' | 'green' | 'aqua' | 'blue' | 'purple' | 'magenta';

interface EditParams {
  processVersion: 4;
  whiteBalance: { mode: 'asShot' | 'custom'; temperatureK: number; tint: number };   // 2,000–50,000 K; −150…+150
  exposure:     { ev: number; baselineEv: number; highlightBlend: number };          // −5…+5 EV; the rendering's own, not a control; 0…1
  tone:         { blackEv: number; whiteEv: number; whiteZeroEv: number; contrast: number;
                  curve: Array<[x: number, y: number]> };                            // the whiteEv this edit calls Whites 0
  mixer:        Record<Band, { hue: number; saturation: number; luminance: number }>; // −100…+100
  detail:       { sharpen: { amount: number; radius: number; iterations: number };
                  denoise: { luminance: number; chroma: number } };
  // After V1, optional: lens?, geometry?, masks? — absent means off (§15)
}
```


## 12. Repository and deployment

```
sidecar/
  LICENSE                 Apache-2.0
  NOTICE                  headline credits (Apache-2.0 convention)
  THIRD_PARTY_NOTICES.md  every dependency and ported file, generated in CI
  CLAUDE.md               source rules for implementing agents (§12)
  deny.toml               cargo-deny licence allowlist
  about.toml              cargo-about notice generation
  Dockerfile              one image, two commands: tonality api · tonality worker
  .github/workflows/      CI, licence checks, image build → ghcr.io
  third_party/libraw/     pinned LibRaw source (CDDL-1.0), git submodule
  shaders/            single WGSL source for browser and worker
    common/           transfer functions, OKLab, luminance
    develop/          wb · exposure · highlight_blend · matrix · gamut · tone · mixer · output
    ingest/           normalize · hotpixel · rcd · markesteijn · hl_reconstruct · downsample
    detail/           atrous_denoise · rl_deconvolve
    client/           develop · view · histogram
  crates/
    sidecar/          the one binary: `tonality api`, `tonality worker`, `sidecar dev`
    api/              axum · open/resolve · XMP writer · history · jobs · SSE · Immich client · lensfun sync
    worker/           caches · ingest · loupe · export · preview · outbox
    engine/           wgpu device and passes: ingest, develop, detail, lens, focus
    shaders/          WGSL composition (`//! requires:`) for the worker and the browser
    raw/              LibRaw wrapper, developed files, JPEG XL linear DNGs, lens tables, lensfun, AF point
    libraw-sys/       bindings to third_party/libraw, adapted from libraw-rs (MIT OR Apache-2.0)
    color/            WB/temperature, DNG matrix interpolation, tone curve, lens model, uniform packing
    color-wasm/       `color` for the browser, as wasm32
    xmp/              sc:Sidecar schema on top of xmp_toolkit, and the edit history
    template/         storage-template rendering and date/name lookup
    ml/               tonality-ml: subject, face and hair/skin models on burn (the `-ml` image)
    devtools/         tonality-dev: shader composition, parity fixtures, lens checks
  web/                SvelteKit app
  ios/                Edit in Tonalité.shortcut + setup notes
  deploy/             compose.yaml · Caddyfile · tonality.toml
  testdata/           one RAW per sensor family + reference renders
```

**Parity checks.** Safari's WebGPU runs on Metal and Chromium's on Dawn, and the phone is the one that matters.

- CI: each test RAW × a fixed parameter set renders through the worker (wgpu) and headless Chromium WebGPU (Playwright). Fail if mean ΔE2000 > 0.5 or p99 > 2.
- On the iPhone: `/debug/parity` renders the same fixtures in Safari, reads back `developedTex`, and posts the pixels to the api, which compares them against the worker's renders with the same thresholds. Run before every release.
- Bit-exact output isn't achievable across GPU stacks (fused multiply-add, rounding), so perceptual equality is the contract.

```yaml
services:
  tonality-api:
    image: ghcr.io/<you>/tonality:1.0.0
    command: ["sidecar", "api"]
    user: "1000:1000"                                  # owner of the library files
    environment:
      IMMICH_URL: http://immich-server:2283
      WORKER_URL: http://tonality-worker:8081
    volumes:
      - ./tonality.toml:/etc/tonality.toml:ro
      - /srv/nvme/photos:/library/external:rw          # XMP writer only
      - /srv/nvme/immich/library/<storage label>:/library/internal:rw
      - tonality-cache:/cache:ro
      - tonality-state:/state
    secrets: [immich_admin_key]                        # job.create only
    networks: [immich, sidecar]

  tonality-worker:
    image: ghcr.io/<you>/tonality:1.0.0                  # same image, so api and worker versions can't drift
    command: ["sidecar", "worker"]
    read_only: true
    cap_drop: [ALL]
    environment:
      NVIDIA_DRIVER_CAPABILITIES: compute,utility,graphics   # graphics = Vulkan
      VRAM_BUDGET_MB: "8192"
    volumes:
      - /srv/nvme/photos:/library/external:ro
      - /srv/nvme/immich/library/<storage label>:/library/internal:ro
      - tonality-cache:/cache
    tmpfs: [/tmp]
    deploy:
      resources:
        reservations:
          devices: [{ driver: nvidia, count: 1, capabilities: [gpu] }]
    networks: [sidecar]                                # no route to Immich or the internet

volumes:
  tonality-cache: {}
  tonality-state: {}

secrets:
  immich_admin_key: { file: ./immich_admin_key }

networks:
  immich: { external: true }
  sidecar: { internal: true }
```

```caddyfile
edit.example.com {
    reverse_proxy tonality-api:8080
    # text/event-stream responses are flushed immediately.
    # Proxies arrive already compressed, so no `encode` directive.
}
```

### Models

Settings → **Models** lists the machine-learning models Tonalité can run (`tonality_worker::models::MODELS`), what
each enables, its weights' licence and what that restricts, and whether this server has it: *on this server*, *not
in this image* (the plain image has no `tonality-ml`), *not downloaded*, or *needs updating*. Weights arrive two
ways. **Shipped**: cleared for distribution and baked into the `-ml` image — BiRefNet lite, MediaPipe's
multi-class model, YuNet and Depth Anything V2 Small. **On demand** (ROADMAP, "Models on demand"): fetched by an
administrator from the publisher's own URL, pinned by SHA-256, converted on the server, never shipped. Only
weights travel; a model's graph is compiled into `tonality-ml`, so what can run is this list, fixed per release.
The models folder (`TONALITY_MODELS_DIR`, `models/` in the cache by default) is scanned rather than recorded, so
a file copied in by hand counts like a download, and a file stamped for another converter (`<file>.json`) reads
as needing an update rather than loading into a structure that changed under it. No model is on demand yet:
the download and its conversion come with the first feature that needs one, so that they are built against
real weights. Weights with no licence at all are never listed. Checked by `scans_the_image_and_the_models_folder`,
`every_model_has_a_licence` and `web/scripts/models-smoke.mjs`.


## 13. Build order

Each milestone ends usable on an iPhone; the riskiest integration comes first.

1. **Parity harness** — licence tooling in CI (`cargo-deny`, SPDX header check, `CLAUDE.md` rules) from the first commit, then `shaders/`, `crates/color`, wgpu headless, the Playwright runner, and `/debug/parity` on the phone render one synthetic linear image. Proves the single-source WGSL contract on Metal, Dawn and Vulkan before anything depends on it.
2. **Linear preview** — LibRaw with its built-in CPU demosaic (DHT) → proxy endpoint → WB, exposure, matrix and output transform in Safari. A RAW opens on the iPhone from a typed URL.
3. **Identity and sidecars** — `/open`, the iOS Shortcut, template-based resolution, Recent, XMP read–modify–write with ETags, drafts.
4. **Tone and color** — tone map and curve editor, OKLCh mixer, histogram, clip overlays, the iPhone layout, Safari gesture handling, slider behaviour.
5. **GPU ingest** — port vkdt's RCD and `hilite` and LibRaw's Markesteijn, add hot pixels; retire the CPU demosaic.
6. **Export** — jobs, SSE, tiling, encoding, metadata, versions, outbox, Immich upload and stacking with the JPEG as primary.
7. **Detail** — session buffers, loupe, denoise, deconvolution.
8. **Other entry points** — Android share target, desktop link paste, device-loss hardening.
9. **Release** — image build to `ghcr.io` with SBOM and notices, README *Built on* section, *Credits* screen.

After V1: lens correction, then crop and straighten, then local masks (§15).

