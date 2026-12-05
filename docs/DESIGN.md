# Tonalité — system design

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

This is the specification of Tonalité: what each part does, and why. If the code and this document disagree, the
code is right and this document needs fixing. ARCHITECTURE.md says where things live, and HANDOFF.md says where the
work stands.

Sections 4–9, 11, 14 and 15 were written for the original project, and still describe how Tonalité renders. Most of
the features they mention have come back as modules (MODULES.md): Immich, the model masks, film, soft proofing,
and the merges as developer tools. Two never came back, so what they say about them doesn't apply: process-version
migrations, and film stocks written as code (a stock is now a file you import, STOCKS.md). The original's build
log, its plan-era sections and its Immich design are in `history/`.

## 0. Summary

One program, `tonality serve`, in one process:

- **The web app** — SvelteKit. Opens a photo from a folder or by path, renders a 16-bit linear proxy through a
  WGSL develop pipeline in WebGPU, computes the histogram on the GPU.
- **The api** — Rust (axum). Folders and photos, the XMP sidecars (the only code that writes into a photo
  folder), history, presets, exports with progress over SSE.
- **The worker** — Rust, on a loopback port of its own. LibRaw decode plus wgpu (Vulkan, Metal or Direct3D 12):
  ingest (highlight reconstruction, demosaic, proxy), 1:1 loupe tiles, full-resolution export, a server-side
  preview for browsers without WebGPU.

One rule holds the design together: **every develop module is written once in WGSL** and runs both in the
browser (WebGPU) and on the machine (wgpu). Preview and export are the same code, so what was approved on screen
is what gets rendered. It ships as one binary with the web app compiled in, or as a container image
(SERVERLESS.md, INSTALL.md).

## 2. Topology

```
browser ──HTTP(S)──▶ tonality serve ── api ──loopback──▶ worker ──▶ GPU (or lavapipe)
                                       │ rw, *.xmp only     │ ro
                                       ▼                    ▼
                                  the configured folders (roots)
```

Tonalité has no sign-in: it listens on loopback unless told otherwise, and anything reaching it from another
machine goes through something that authenticates (INSTALL.md).

**The XMP writer** is the only code path that writes into a photo folder:

1. `realpath(target)` resolves under a configured root; no symlink leaves it.
2. The target ends in `.xmp` and its original exists as a regular file.
3. Write `.<name>.xmp.tmp-<random>` with `O_EXCL` in the same directory, `fsync`, `rename()` over the target,
   `fsync` the directory.
4. The writer exposes no delete, truncate, or chmod.

It still holds write access to directories, so filesystem snapshots of the photo folders are the real safety net.

## 3. Opening a photo

A photo is opened from a **root** — a folder named on the command line (`tonality serve ~/Pictures`) or in
`[[roots]]` of the configuration (`deploy/tonality.toml.example`). The home page browses the roots
(`/api/folders`, `/api/folders/{root}/list`) and lists recent photos; opening one
(`POST /api/folders/{root}/open`) admits it and the editor loads `/edit/{assetKey}`. `GET /open?path=<absolute
path>` does the same for a path inside a root, for scripts, a file manager's "Open with", and the smoke tests
(`crates/api/src/folders.rs`). A path outside every root is refused.

`assetKey` is the SHA-1 of the original's bytes, so a byte-identical copy is the same photo; its edit is found
by path, beside it (§4).

**From Immich** (module `immich`). With a root's `immich_prefix` naming where Immich keeps the folder it mounts, a
photo is opened from Immich by a pasted link (`/open?immich=<asset id>`), or a share (`/open?sha1=…&name=…`; on an
iPhone through a shortcut the person builds once, `/setup` walks them through it with this server's address):
by its id; else by checksum (exact bytes, internal library); else Immich's filename search, RAWs first. Its
`originalPath` maps to the mounted file, which is admitted like a folder's photo — the same key (the original's
SHA-1) and the same sidecar whichever way it was opened. Immich's id is kept in the module's records, so a photo
Immich's storage template moved is found again (`hooks::relocate`). An `/open` that can't open the photo answers
with a page saying why, since it is a link the person followed. An export can go into the person's library
(`ExportRequest.destination`: Immich, this device, both), stacked with its original, the JPEG on top; its record
in `sc:Exports` names the Immich asset. A first sidecar beside a photo in Immich's library has Immich asked to
discover it (at most hourly, with `[immich] admin_api_key_file`).

A share Immich can't place by checksum is looked for on disk: in the folders a root's storage template (`template`,
as Immich writes it; `tonality-template`) gives for the capture date, by name; then by Immich's filename search;
then by a walk of every root for the name. Given a checksum, files are hashed and the one whose bytes match wins —
files with the same bytes are one photo. One answer opens; several, or none, go to the pick page (`/pick/<token>`),
which lists them by name (never by path), searches by name, and — when the share came from this device — offers
to import the shared file, which the service worker kept on the device under its checksum.

**From this device** (module `intake`, with or without `immich`, which turns it on). `POST
/api/intake?to=folder|immich&name=…`, the file as the body. `folder` writes it to the editing folder — the root with
`intake = true`, which Immich knows nothing about — under the path its template gives for the capture date; the same
bytes twice are one file. `immich` (module `immich` only) uploads it to the signed-in person's library and opens what
Immich filed, once it is filed. The editing folder is bounded by `intake_limit` (4 by default in a configuration
written by hand; `./install` asks, proposing 100; 0 for no limit, for a server whose uploads are its library): when it is full the oldest photo that has been exported goes, original and sidecar, and when
nothing in it has been exported the import is refused — a photo never rendered elsewhere is the only copy of its
work. The home page asks before the file picker opens. `DELETE /api/intake/folder/{key}` is the one place Tonalité
deletes a photo, and only one inside the editing folder.

## 4. Edit state on disk

- **File.** Reuse whichever sidecar exists (`DSC_1234.NEF.xmp`, then `DSC_1234.xmp`); otherwise create `DSC_1234.NEF.xmp` — the name Immich and darktable both look for.
- **How Immich 3.1.0 finds sidecars.** Discovery checks `<original>.xmp`, then `<stem>.xmp`. It runs when a library scan imports or changes an external asset, and for every asset without a known sidecar when an admin starts the Tonalité job's *Missing* run. The `refresh-metadata` asset job only re-reads a sidecar Immich already knows about — it never discovers a new one.
- **External library.** Immich never moves these originals, so a sidecar stays beside its RAW for good, whether or not Immich knows about it. Adding a sidecar doesn't change the RAW, so a library scan won't discover it; only a *Missing* run would.
- **Internal library** (an iPhone ProRAW DNG, say). The storage template moves a sidecar with its original only if Immich knows about it. After creating a sidecar there, the api starts the Tonalité job's *Missing* run with an admin API key holding only `job.create`, read from a Docker secret. Runs are batched to at most one an hour and happen only after an internal-library sidecar was created. In 3.1.0 the only way to start that run is `PUT /api/jobs/sidecar { "command": "start", "force": false }`, which is marked deprecated. The api logs a failure and the setup page shows a warning, so an Immich upgrade that removes it doesn't go unnoticed. Each run queues a check for every asset Immich knows no sidecar for, in both libraries — a couple of file lookups each, but many queue jobs on a large library, hence the batching. It also makes Immich aware of Tonalité's external-library sidecars, which the `sc:Sidecar` wrapper makes harmless.
- **Internal-library integrity report.** In 3.1.0 the untracked-files check walks the internal library and only counts originals and encoded videos as tracked, so `.xmp` files there — Tonalité's and Immich's own — can appear in that report, which offers deletion. Don't bulk-delete from it. The external library isn't scanned.
- **One wrapper element.** Everything Tonalité writes sits inside a single `sc:Sidecar` struct. Once Immich knows about a sidecar, metadata extraction merges every tag read from it over the RAW's own tags, and prefers its dates. Top-level `sc:ModifyDate` or `sc:WhiteBalance` would surface as the standard `ModifyDate` and `WhiteBalance` tags; inside the wrapper, exiftool reports them as `TonalityModified`, `TonalityWhiteBalanceTemperature` and so on, which collide with nothing. Every `sc:` name elsewhere in this document lives inside the wrapper.
- **Namespace.** Tonalité's own (`sc:`). Never Adobe `crs:` — the math differs, and Lightroom would misrender those values.
- **Read–modify–write**, through Adobe's `xmp_toolkit` crate (MIT OR Apache-2.0, built on the BSD-3-Clause XMP Toolkit SDK), which already preserves unknown namespaces. Parse the whole packet, replace only the `sc:` elements Tonalité knows, keep everything else — other namespaces (Immich ratings and descriptions, darktable history) and any `sc:` elements written by a newer Tonalité.
- **Concurrency.** ETag = SHA-256 of the canonicalized edit parameters. It excludes `sc:Exports`, so a finishing export never makes the editor's next save conflict. A save names the history node it was edited from (`base`); when that is no longer the head — another device saved in between — the save forks instead of failing, and the editor says both were kept (see *Edit history*). A bare edit without `base`, from a client that predates history, still needs `If-Match` and gets `412` with the current state.
- **`sc:ProcessVersion`** pins the math. A pipeline change that alters output bumps it; older sidecars keep rendering with the older path until the user updates them. A sidecar with a newer ProcessVersion than the running app opens read-only with "Update Tonalité to edit this photo" — a phone can hold an old cached copy of the app.
- **`sc:SourceSHA1`** ties the sidecar to its original and catches a sidecar left behind by a rename.
- **Immich writes too.** When a description, date, location, rating or tag changes in Immich, it writes those fields into `<original>.xmp` — the same file — through exiftool, which preserves unknown namespaces. Tagging alone creates the file, so many RAWs will already have one. Tonalité's writer re-checks the file's size and modification time just before its rename and starts over if Immich wrote in between. A test edits a rating in Immich and asserts `sc:Sidecar` survives.
- **Drafts.** Slider state autosaves to IndexedDB (per device, 500 ms debounce). It commits to XMP four seconds after a gesture ends (a checkpoint), on *Save*, on *Export*, and on `visibilitychange → hidden` via `fetch(…, { keepalive: true })`. Drafts also cover Safari's edge-swipe back gesture: swiping forward returns to the edit intact.

### Edit history

Every save is a version of the photo's edit, kept as a tree in `sc:Sidecar/sc:History` (`tonality_xmp::history`),
so it travels with the file, survives a reinstall, moves with it under Immich's storage template, and is the
same on every device. `sc:Edit` stays the full current edit — the history's head — so anything that reads
only it is unaffected.

- **Nodes.** `id` (12 hex), `parent`, `etag` (of its full edit), `created`, `kind` (`original`, `imported`,
  `save`, `auto`), optional `label`, `user` and `session`, and `delta`: the root (`id = original`) holds the
  complete default parameters it was created with; every other node only the fields that differ from its
  parent (objects recurse, arrays and scalars are replaced whole). XMP has no null, so fields a node turns
  off are listed in `removed`. A few hundred bytes per node; five versions of an iPhone HEIC's edit came to
  12 KB of sidecar. Ids, ETags and labels are in the XMP reader's string list — hex like `12e456…` would
  otherwise come back as a float.
- **Saving.** `PUT …/edit { edit, base, checkpoint, session }`. From the head, a save adds a child. From an
  older node, it adds a child there: editing an old version branches and discards nothing. A save identical
  to its base just moves the head there.
- **Checkpoints.** The editor saves four seconds after a gesture ends. A checkpoint folds into the head
  instead of adding a node when the head is this session's own checkpoint, under three minutes old,
  unlabelled, not exported, childless, and the new changes go on adjusting a setting that checkpoint already
  adjusted (Temperature, Tint and as-shot count as one white balance; the lens strengths as one lens
  correction). Whatever else changed in the same pause folds in with it: white balance tweaked three times
  with exposure nudged in between is one step, while exposure then contrast alone is two. The three minutes
  run from the step's first checkpoint, so a step can't grow forever. A fold that leaves the node equal to
  its parent (an undo) removes the step.
- **Other operations.** `GET …/history` returns every node with its full edit and the exports made from it;
  `POST …/history/checkout { node }` makes a version (or the original) current; `PUT …/history/{node}/label`
  names one. Opening another version saves unsaved changes first.
- **What an edit needs** (`tonality_color::needs`; decided by the owner, 2026-11-12). The core renders an edit
  completely or not at all. `EditParams::needs` lists what it needs beyond the core: a module (`film` for a
  negative or a stock, `luts` for a LUT, `masks` for a model mask's layer), and a stock's file or a LUT that this
  install must have. The worker refuses to preview, export or render a loupe of an edit missing any of them (`409`,
  with the list), and a thumbnail of one is a grey tile saying it is incomplete. The editor draws nothing while
  something is missing or still loading: a grey panel over the viewport names what is missing, with the module's
  own control to load what can be loaded, and *Edit without it*, which saves `EditParams::without` (those parts
  taken out, the rest kept) as a new version. The tools stay usable, so History can open a version that needs
  nothing missing.
- **Deleting history.** `DELETE …/history/{node}/after` removes every descendant of a node, on every branch, and
  makes the node current (for the photo, or for the virtual copy the key names). On the original it is the
  reset: the photo is left with its one untouched version and `sc:Edit` at the defaults. Only descendants can
  go — each node is stored as a difference from its parent, so removing one with anything after it would
  change what those mean — which is why the operation is "after this node" and never "this node". What
  points into the deleted part goes with it: a virtual copy whose head is there is removed (in every build:
  the history keeps copies whether or not the `copies` module is in), and so are the snapshots (labels) on
  its nodes; when deleting from a copy, the photo's own head, if it was there, moves to the node too. `sc:Exports`
  is kept: it is about files that exist outside the sidecar. In the editor it is *Delete later versions* on a
  version's menu, with a confirmation that names the copies and snapshots it takes and says it cannot be undone.
- **Pruning.** Past 300 nodes, the oldest node that is not the original, the head, labelled, exported or a
  fork point is squashed into its only child. Exports record the ETag they were made from, so the version
  behind every export stays reachable.
- **Editor.** A History tool shows the tree, git-style — the current version's ancestry in the first lane,
  each branch in its own — with a plain-language summary of each step ("Exposure +0.30 EV · Whites −12",
  read through the same slider mapping the controls use), export badges, and per version: open, compare
  (press and hold the photo to see it), name, and *use its* white balance, light, curve, colour mixer or
  detail in the current edit. Undo and redo are on screen too; they stay per session and per gesture.

```xml
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:sc="https://sidecar.ls-tech.ca/ns/1.0/"
    xmp:Rating="4">
   <sc:Sidecar rdf:parseType="Resource">
    <sc:ProcessVersion>1</sc:ProcessVersion>
    <sc:SourceSHA1>9b2f0c4e8d1a7f3365b0e2c4d9a8f1e07c6b5a43</sc:SourceSHA1>
    <sc:Modified>2026-09-14T10:02:11Z</sc:Modified>
    <sc:WhiteBalance rdf:parseType="Resource">
     <sc:Mode>custom</sc:Mode>
     <sc:Temperature>5150</sc:Temperature>
     <sc:Tint>6</sc:Tint>
    </sc:WhiteBalance>
    <sc:Exposure rdf:parseType="Resource">
     <sc:EV>0.65</sc:EV>
     <sc:HighlightBlend>0.4</sc:HighlightBlend>
    </sc:Exposure>
    <sc:Tone rdf:parseType="Resource">
     <sc:BlackEV>-10.0</sc:BlackEV>
     <sc:WhiteEV>6.5</sc:WhiteEV>
     <sc:Contrast>1.15</sc:Contrast>
     <sc:Curve>
      <rdf:Seq>
       <rdf:li>0.000, 0.000</rdf:li>
       <rdf:li>0.250, 0.215</rdf:li>
       <rdf:li>0.750, 0.790</rdf:li>
       <rdf:li>1.000, 1.000</rdf:li>
      </rdf:Seq>
     </sc:Curve>
    </sc:Tone>
    <sc:MixerLuminance>
     <rdf:Seq>
      <rdf:li>0</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li>
      <rdf:li>0</rdf:li><rdf:li>-35</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li>
     </rdf:Seq>
    </sc:MixerLuminance>
    <sc:Exports>
     <rdf:Seq>
      <rdf:li rdf:parseType="Resource">
       <sc:Version>1</sc:Version>
       <sc:EditETag>41c07be2</sc:EditETag>
       <sc:File>DSC_1234-v1.jpg</sc:File>
       <sc:Exported>2026-09-12T21:40:03Z</sc:Exported>
       <sc:ImmichAssetId>…</sc:ImmichAssetId>
      </rdf:li>
      <rdf:li rdf:parseType="Resource">
       <sc:Version>2</sc:Version>
       <sc:EditETag>3b9e0c71</sc:EditETag>
       <sc:File>DSC_1234-v2.jpg</sc:File>
       <sc:Exported>2026-09-14T10:03:40Z</sc:Exported>
       <sc:ImmichAssetId>…</sc:ImmichAssetId>
      </rdf:li>
     </rdf:Seq>
    </sc:Exports>
   </sc:Sidecar>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
```

(`sc:MixerHue` and `sc:MixerSaturation` follow the same 8-entry order: red, orange, yellow, green, aqua, blue, purple, magenta. ETags are shortened here. The namespace URI, `https://sidecar.ls-tech.ca/ns/1.0/`, must never change.)

## 5. Ingest and proxy (tonality-worker)

On first open, cached by `assetKey + ProcessVersion + IngestGeneration`:

1. **Open** — LibRaw `open_file` + `unpack`. Read `black`/`cblack`, `maximum`, `cam_mul`, `pre_mul`, `rgb_cam`, DNG ColorMatrix1/2 with illuminants, CFA `filters`/`xtrans`, `flip`, ISO, lens.
2. **Upload CFA** to the GPU as `r16uint`.
3. **Normalize** — subtract per-site black level, divide by (white − black).
4. **Hot and dead pixels** — replace a pixel with the median of same-colour neighbours when it deviates by more than k·σ. (LibRaw only maps bad pixels from a supplied list.)
5. **Saturation mask** — per CFA site, raw ≥ 0.99 × white level.
6. **Pre-WB** — multiply by as-shot `cam_mul`; demosaic algorithms assume roughly neutral input.
7. **Demosaic** — RCD for Bayer, ported from vkdt's compute shaders; Markesteijn 3-pass for X-Trans, ported from LibRaw. Both WGSL compute (§12).
8. **Highlight reconstruction** — rebuild clipped channels from unclipped neighbours using the mask (multi-scale inpainting, after vkdt's `hilite` module), at as-shot WB.
   A sample counts as clipped at one level, `IngestParams::clip` (`tonality_color::levels::ingest_clip`; the
   browser's copy is `web/src/lib/gpu/levels.ts`, held to the same numbers by `web/scripts/levels-check.mjs`):
   98 % of the brightest sample, lowered to 98 % of any CFA colour whose samples pile up short of declared
   (`TopOfRange`, a histogram of the top of the range). A Nikon D7000's greens stop at 0.963 while its red and
   blue reach 1.0; under the brightest sample alone the stuck greens read as measured and a blown sun came out
   magenta, which Highlights −100 then pulled into plain view. Of 14 test files only that one renders
   differently (`testdata/cache/clip-fix-survey.jpg`, before | after); the others are identical bit for bit.
9. **Undo pre-WB** — divide `cam_mul` back out, leaving camera-native linear RGB — what the client's WB module expects.
10. **Orientation** — apply EXIF `flip`.
11. **Session buffer** — keep the full-resolution result in VRAM (45 MP × RGBA16F ≈ 360 MB) for loupe tiles; LRU-evicted against the VRAM budget.
12. **Downsample** — area filter in linear light to the requested long edge; alpha = fraction of clipped source pixels under each output pixel.
13. **Pack** — RGBA16F little-endian into `/cache`, stored pre-compressed as brotli (Safari) and zstd (Chromium) so nothing is compressed per request.

Wire format:

```
GET /api/assets/{key}/proxy?long_edge=2560
Accept-Encoding: gzip, deflate, br

200 OK
Content-Type: application/x-tonality-rgba16f
Content-Encoding: br
X-Width: 2560
X-Height: 1707
X-Process-Version: 1

body: width × height × 8 bytes, row-major, top-left origin, orientation applied
```

The client calls `queue.writeTexture({ texture }, bytes, { bytesPerRow: width * 8 }, [width, height])` — no decode, no conversion. As-shot WB, matrices, levels and EXIF come from `GET /api/assets/{key}/meta`.

**Sizing.** `long_edge = min(maxViewportEdge × devicePixelRatio × 1.25, device.limits.maxTextureDimension2D, classCap)` with `classCap` = 2,560 on iPhone and 4,096 on iPad and desktop. The texture limit is a ceiling, not a target: one 4,096² RGBA16F texture is 128 MB, and the pipeline holds about two.

**Progressive.** A 768 px proxy arrives first (≈ 3 MB before compression); the full proxy swaps in when ready.

**Cache generation.** `ProcessVersion` versions the develop parameters in a sidecar, and raising it marks
every sidecar read-only to an older Tonalité — so it cannot also stand for what the pixels were decoded by.
`INGEST_GENERATION` does that, and is bumped by any change to what ingest produces from the same original:
demosaic, hot pixels, highlight reconstruction, orientation, the downsample. Both are in the file name.
Without the second one, 0.2.1's fix for a HEIC being rotated 180° twice never reached a photo whose proxy had
already been built — the name hadn't changed, so the cache kept answering, upside down. Files from an earlier
generation can never be asked for again, so the worker sweeps them at startup. Cached metadata records the
generation it was read under and is re-read when that differs: it holds the orientation, the oriented size
and the AF point, which is how 0.2.2's support for the mirrored EXIF orientations (2, 4, 5, 7) reaches photos
opened before it.

**One decode per photo.** Opening a photo fans out into four requests that all want the same decode: `/open`'s
background pre-build, the `meta` route's re-ingest pre-build, and the client's own proxy and focus fetches for
the first paint. They are serialized on the asset key, not on key + edge, because one decode writes every size
it was asked for — a caller waiting on a different edge of the same photo still wants that decode to happen
once. Two decoders run at a time overall, so different photos are unaffected.

**Loupe.**

```
POST /api/assets/{key}/loupe
{ "center": [0.552, 0.518], "size": [1024, 1024], "params": { … }, "colorSpace": "display-p3" }

200 OK   image/png   display-encoded, 8-bit, 100% scale
```

`center` is normalized to the oriented image, so it survives proxy-size changes and, later, lens correction and crop (§15). The tile runs denoise, deconvolution and the develop modules over the region plus a margin equal to the filters' support, from the session buffer. The client asks 250 ms after the last change, and only while the loupe is open.

## 6. Where each stage runs

| Stage | Ingest (server, once) | Preview (phone, per change) | Loupe (server, 1:1 tile) | Export (server, full res) |
|---|---|---|---|---|
| Normalize, hot pixels | ● | | reuses ingest | ● |
| Demosaic (RCD / Markesteijn) | ● | | reuses ingest | ● |
| Highlight reconstruction | ● as-shot WB | blend via clip alpha | reuses ingest | ● final WB |
| Denoise (à-trous wavelet) | | | ● | ● |
| 1 White balance | | ● | ● | ● |
| 2 Exposure | | ● | ● | ● |
| 3 Camera → Rec.2020, gamut compress | | ● | ● | ● |
| Deconvolution (Richardson–Lucy) | | | ● | ● |
| 4 Tone map + curve | | ● | ● | ● |
| 5 Color mixer | | ● | ● | ● |
| Output transform | | ● | ● | ● |
| Histogram, clip overlays | | ● | | |

Modules 1–5 and the output transform are the shared WGSL. Lens correction, crop and masks slot in after V1 (§15).

## 7. Client pipeline (WebGPU)

```
proxy bytes → sourceTex (rgba16float, immutable)
                 │
   UBO + LUT ──▶ develop pass (fragment, modules 1–5) ──▶ developedTex (display-linear)
                                                              │                 │
                                   pan · zoom · clip ──▶ view pass ──▶ canvas   histogram compute → bins → mapAsync → UI
```

- **Develop pass** — full-screen triangle into `developedTex` (`rgba16float`, proxy size). At most once per animation frame, only when parameters changed.
- **View pass** — samples `developedTex` through a `geometry: mat3x3f` transform (pan and zoom in V1; crop and straighten compose into it later), mip chain for zoom-out, applies clip overlays, sRGB-encodes, adds dither from Christoph Peters' blue-noise textures (CC0). Runs on view changes and after develop.
- **Histogram compute** — reads `developedTex` with stride 2 on phones, 1 on desktop, after each develop; one readback in flight.

Canvas: `configure({ device, format: navigator.gpu.getPreferredCanvasFormat(), colorSpace, alphaMode: 'opaque' })`, where `colorSpace` is the user's output space (§11), not the display's gamut. Declaring sRGB on a P3 screen makes the viewport a soft proof: the OS maps it to the panel, and what is on screen is what the exported file holds.

```wgsl
// shaders/client/develop.wgsl — composed from shaders/develop/*.wgsl
@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  let src = textureLoad(sourceTex, vec2i(pos.xy), 0);
  var c = src.rgb;                          // camera-native linear RGB
  c = whiteBalance(c, P.wbMul);             // 1   diagonal Von Kries, camera space
  c = exposure(c, P.exposure);              // 2   × 2^EV, no clamp
  c = highlightBlend(c, src.a, P.hlStrength);
  c = P.camToWork * c;                      // 3   camera → linear Rec.2020
  c = gamutCompress(c);                     //     pull negatives toward the neutral axis
  c = toneMap(c, P.tone);                   // 4   log encode → sigmoid → curve LUT on luminance
  c = colorMixer(c, P.mixer);               // 5   OKLCh, 8 bands
  c = P.workToDisp * c;                     //     Rec.2020 → sRGB / P3 primaries, soft clip (RAW) or clamp
  return vec4f(c, 1.0);
}
```

Module functions take their values as arguments and never read the uniform buffer themselves, so local masks (§15) can call them with per-pixel blended values. Module bypasses compile as pipeline `override` constants, so disabled modules cost nothing.

1. **White balance.** The `color` crate (compiled to WASM) turns (Temperature K, Tint) into CIE xy on the Planckian locus offset along the isotemperature line → XYZ white → camera neutral through the XYZ→camera matrix interpolated for that temperature → multipliers = 1/neutral, normalized so G = 1. For *As shot* it runs the inverse, iterating on `cam_mul` to place the sliders.
   **Eyedropper.** The same inverse with a picked patch as the neutral (`CameraColor::neutral_xy`, wasm
   `sc_white_from_neutral`): a tap on the photo maps back through crop, straighten and lens correction to the
   source texture, which is still camera RGB before white balance; the editor reads back a square about 9 CSS
   pixels across there, leaves out pixels the ingest flagged as clipped, and sets the temperature and tint under
   which that average is grey. Needs WebGPU (the source lives on the GPU); without it the button is hidden.
2. **Exposure.** `2^EV`, computed on the CPU. Values above 1.0 pass through untouched.
   **The camera's exposure intent.** Fujifilm's dynamic-range modes expose the sensor one stop (DR200) or two
   (DR400) under what the photographer set and brighten the JPEG by as much; developed as it stands, such a RAW
   opens that much darker than the camera showed it (measured: 2.37 stops at DR400, 1.08 at DR200, 0.14 at DR100,
   docs/research/rendering-pipeline.md). `tonality_raw::intent` reads the setting from the maker note
   (`DevelopmentDynamicRange`, or `AutoDynamicRange` when the camera chose) into `RawInfo.exposure_intent`, and a
   photo never edited starts at that Exposure, shown as the slider's value and saved with the first change or
   before an export — as the file's lens correction is (§15). Existing edits keep their exposure. Lightroom's DNGs
   of the same files carry `BaselineExposure` 0.15 + the same 1 or 2 stops, which confirms the values; Tonalité
   reads the maker note rather than that tag, whose scale is Adobe's own.
   **Highlight blend.** Where alpha > 0, blend toward the pixel's luminance-preserving neutral by `alpha × strength`, suppressing the magenta cast WB multipliers put on reconstructed highlights. Since the bounded highlight fill (build log) there is no such cast to suppress and the blend only adds colour error, so strength is 0 and **no control sets it** (build log, 2026-10-30); an existing edit keeps the 0.5 it stored and renders as it did.
3. **Color space.** Camera → XYZ (inverse of the interpolated XYZ → camera matrix, normalized so camera white lands on D65) then XYZ → Rec.2020, recomputed whenever WB changes. Gamut compression (distance-based, in the style of the ACES reference gamut compression) keeps saturated lights from producing negative channels.
#### Highlights, and what it can reach

Highlights has two halves, and before `PROCESS_VERSION` 7 it only had the first.

The **LUT's bend** grades what is below white: `tone_curve_lut` lifts or lowers the curve weighted toward
the top, with its ends pinned so nothing walks off the histogram because a slider moved
(`the_ends_are_pinned_whatever_the_sliders_do`). That is right for a grade and useless for a recovery,
because the tone map maps everything at or above `white_ev` to display white *before* the LUT sees it — so
anything blown arrives as exactly 1.0, and `LUT(1) = 1`. Highlights could not move a blown highlight at all.

The **white point's reach** is the other half: negative Highlights adds up to `highlight_reach_ev` (2 stops
at −100) to the `white_ev` the curve is built on, bringing more of the scene's top end into the picture for
the shoulder to compress. Recovery has to act on where white *is*; there is nowhere else to act from.

Two stops because that is what the rendering's own defaults put past white. Clipping begins at
`white_ev − baseline_ev` scene stops above middle grey, and the baseline (1.15) with the lower white point
(4.5 → 3.63) moved that from **+4.50 to +2.48** — 2.02 stops, which on a frame with a blown window is the
difference between **0.03 % and 15.4 %** of it rendering as flat white. At full travel Highlights now reaches
all but a hundredth of a stop of it, and Whites still moves the point itself (±2 EV), so the two compose.

A developed file has none of this: whatever wrote it chose where its white went, there is no scene above it
to recover, and `display_tone` grades what is there. And an edit from before version 7 keeps the Highlights
it was approved with — `migrate` sets its reach to zero, so the slider bends the curve and leaves the white
point alone, exactly as it did.

4. **Tone map.** Luminance Y (Rec.2020 weights) → `log2(Y / 0.18)` mapped from [BlackEV, WhiteEV] to [0, 1] → sigmoid (contrast, pivot) → user curve LUT → decode to Y′ → `rgb × Y′ / Y`, which keeps channel ratios and therefore hue. The curve is Fritsch–Carlson monotone cubic over display-encoded values, baked into 4,096 entries in an `r32float` 1D texture and interpolated manually (`r32float` isn't filterable without an optional feature). Shadows / Midtones / Highlights sliders in the UI move curve control points — the same spline.
5. **Color mixer.** Linear → OKLab → LCh. Bands: red, orange, yellow, green, aqua, blue, purple, magenta. Raised-cosine weights span neighbouring band centres and sum to 1. `h += Σ wᵢ·hueᵢ`, `C ×= 1 + Σ wᵢ·satᵢ`, `L += Σ wᵢ·lumᵢ · smoothstep(0.02, 0.08, C)` so neutrals stay put. Back to linear.

**Light, per pixel** (`PROCESS_VERSION` 10, `Tone::per_pixel_light`; `develop/light.wgsl`, mirrored by
`tonality_color::params::light_stops`). Highlights, Shadows and Contrast act on each pixel's luminance alone, in
stops from middle grey, u = log₂(Y / 0.18), on the scene's light after Clarity and Dehaze and before film, black and
white and the tone map — one function for a RAW and a developed file, which differ only in the rendering that
follows. A pixel is its light Y times its colour (R/Y, G/Y, B/Y): the controls choose a new Y and keep the ratios,
as dimming or brightening real light does. The A/B of 2026-11-09 against keeping OKLab a and b instead (so a
darkened colour stays as colourful) went this way: the owner found the ratios natural — "the light curve is fixed
and the adjustments nudge the lightness" — and the other floating and digital.

- **Contrast** is a slope in stops per stop through grey: 1 + (stored − 1) × 0.5, so +100 is 1.5 and −70 is 0.65.
- **Highlights** and **Shadows** change the slope of the tones past a ramp that begins ½ stop from grey and is
  1 stop wide (a smoothstep, integrated, so the curve has no kink): Highlights −100 takes the slope to a quarter
  above +1½ stops, darkening the bright tones and bringing what lay past white into view; Shadows +100 does the same
  below −1½, lifting the deep shadows while black stays black. The slope never falls below a quarter of
  Contrast's, so tones never turn over, a slider does more the further it goes, and grey stays put (all tested).
  The strength (`LIGHT_SLOPE_RANGE`, a quarter at full travel) was set a step past the half first tried, at the
  owner's asking, for creative room.
- What it costs, measured with `web/scripts/tone-audit.mjs` (docs/research/tone-review-2026-11.md): within the
  range a slider changes, a texture keeps its share of the slope — at least a quarter of its contrast — and outside
  it nothing moves. A per-pixel control cannot both move a band and keep that band's contrast; that would take a
  spatial filter, which the owner chose against for the light controls.
- **No fade to neutral.** Until `PROCESS_VERSION` 11 a pixel with clipped samples around it (the ingest's
  alpha) was faded to neutral here, whatever Highlights did to it; pulled down, a blown sky became a flat grey
  patch. The fade is gone: a clipped area carries the colour the ingest reconstructs for it ("Clipped
  highlights keep their colour", below).

**Light, by region** (`PROCESS_VERSION` 11; `light_apply`'s `detail`, `local_detail` in `develop/local.wgsl`).
Bringing Highlights down is done by region: it is the spatial filter the per-pixel control cannot do without.
It began as a slider of its own (Keep detail, 0…100); the owner judged it on real photographs, found it did its
job at every setting, and asked for it to be part of Highlights — none at 0, all of it at −100, in a line
between. An edit that stored `keepDetail` loads; the field is ignored.

- **The model.** A pixel's luminance is illumination times reflectance (Land's Retinex; Durand & Dorsey 2002 for
  the base/detail split). In stops that is a sum: u = base + detail. The base is the clarity band's self-guided
  filter of the source's log luminance (He, Sun & Tang 2010; the map Texture and Clarity already build), which
  follows strong edges; the detail is what is left, limited to ±`LOCAL_LIMIT` stops as Clarity's is.
- **The control.** w = clamp(−Highlights / 100, 0, 1) (`light_uniform`, tested by
  `highlights_down_keeps_detail_in_proportion`). The Highlights ramp reads u − w·detail in place of u, and the
  pixel keeps its own u under everything else: v = (1 + c)·(u + h·ramp(u − w·detail) + s·ramp(−u)). At w = 1 the
  amount Highlights takes off is set by the illumination and the surface's contrast is carried over — less light
  on that part of the scene, the darkroom's burn. Shadows, Contrast and Highlights above 0 stay per pixel.
- **Measured** (`light_by_region_keeps_a_regions_texture`): a ±0.15-stop ripple 2½ stops over grey under
  Highlights −100 keeps 41 % of its displayed swing per pixel and all of it by region (more than at rest, since
  the tone map is steeper where the region now sits), the region's level lands within 0.01 stop of the per-pixel
  one, and a dark region across a hard edge moves by less than 0.02 stop. In the editor
  (`web/scripts/light-region-smoke.mjs`, `hilite-d5-sky-8pc.NEF`): Highlights −100 darkens the frame and the
  areas bright at rest keep 87 % of their fine contrast.
- **Cost.** Highlights below 0 is one more reason to build the local-contrast map (`local[2]`); the browser and
  the server build it the same way, and the `light-region` parity case holds them to it.

**Clipped highlights keep their colour** (`INGEST_GENERATION` 6; `hilite_fill` in `ingest/common.wgsl`, the
`hilite_*` passes). A clipped photosite recorded a floor, not a value. The reconstruction (vkdt's push-pull
pyramid, BSD-2-Clause) gathers the colour of what was measured around the clip and fills the clipped samples
from it; the develop pass then treats the result as any other pixel. Two things made a grey patch of a blown
sky under Highlights −100: the fade above, and a fill that did nothing while one channel was still measured.

- **Whose colour.** The pyramid's average is weighted by brightness (the fourth power of the brightest channel
  over white, carried in alpha): the colour that continues into a clip is that of its bright rim — the sky next
  to the sun, not the roofline under it.
- **The model.** In white-balanced units a pixel is a·u + b: a share a of the surrounding colour u plus a share
  b of the light source itself, which is neutral there (the dichromatic reflection model, Shafer 1985). 0 ≤ a ≤ 1
  and b ≥ 0: a clip is at least as bright as its rim, and what it adds beyond the rim's colour is source light,
  so a sky whitens toward the sun instead of staying one blue.
- **The fit.** a and b are a regularised least-squares fit to the channels that were measured, at full weight
  up to the clip level (fading them near it threw information away and drew a yellow-green ring round the sun
  on `survey_5285.NEF`). A clipped channel is a floor: the one the fit leaves furthest below its recorded value
  joins the fit at that value, and afterwards every channel is at least what was recorded. With nothing
  measured, the surrounding colour plus as much source light as meets every floor. The result is bounded at
  `HILITE_HEADROOM` (16) times the clip level.
- **Measured** (`tonality-dev hilite-truth`: clip a well-exposed frame artificially and compare with what was
  there; mean relative error over the pixels at ≥ 0.9 of the clip, two exposures of four files, before → now):
  0.0188 → 0.0142, 0.0765 → 0.0798, 0.0229 → 0.0308, 0.0143 → 0.0171, 0.0071 → 0.0063, 0.0199 → 0.0184,
  0.0298 → 0.0435, 0.0310 → 0.0384. Mixed, and the test favours a pure ratio by construction (it scales a
  diffuse scene, which has no source light in it). The fade it replaces was 2 to 4 times worse than any fill.
  The choice among fills was made on real clips: `hilite-d5-sky-8pc`, `-doorway-4pc`, `-window-10pc`,
  `_D5N3075.NEF`, `survey_5285.NEF`, `d5test_3085.RAF`.
- **What it cannot do.** The colour inside a clip is an estimate from its rim; it is plausible, not measured. A
  wholly clipped core far from any rim (the sun's disc on `survey_5285.NEF`) comes out white with a hard edge.
  Propagating inward in stages, each ring fitted to the one outside it, is the next step if that edge matters.

Before version 10, Highlights and Shadows were a bump on the display-encoded curve (`tone_curve_lut`), Highlights
also moved the white point (`highlight_reach`), and Contrast set the curve's steepness; an older edit renders that
way, and taking up today's rendering moves it to this.

**Developed files take a display-referred path.** A JPEG, HEIC, PNG or TIFF was rendered for display by
whatever wrote it — tone curve, white clip, gamut — and none of that can be undone, so the stages above that
exist to render sensor light don't apply to it. `SourceKind::Developed` (from `RawInfo.source_kind`, passed to
`pack`) sets `display_referred` in the uniform, and the develop pass then skips highlight blending (strength
0), gamut compression and the RAW tone curve, and ends in a plain 0–1 clamp instead of the output soft clip.
Step 4 becomes `tone_display`, on sRGB-encoded luminance, the identity at default settings: a shoulder that
only engages once exposure is positive (knee `1 − 0.3·EV`, floor 0.4) → levels for Blacks (±0.1 encoded)
and Whites (±0.2) → a power S-curve through encoded middle grey for Contrast (exponent = the stored
contrast) → the same user-curve LUT → `rgb × Y′ / Y`, with black lifted to neutral grey. The stored fields
are the RAW ones (`whiteEv`, `blackEv`, `contrast`), read through the slider mapping, so the editor and the
sidecar format need no second meaning; the editor limits Exposure to ±2 EV.
Whites is read as the difference from `tone.whiteZeroEv`, the white point the edit was made against, rather
than from today's constant — a developed file has no white point to place, so its Whites would otherwise move
whenever the RAW default did. `baselineEv` is a RAW's alone and is not applied here at all.
Measured on an iPhone HEIC at default settings: mean difference from the file 0.03/255, none above 0.12/255.

**Negatives** (module `film`; `EditParams.negative`, Colour → Film → Film negative). A film negative
photographed or scanned is inverted by its density, at the very start of develop (`shaders/develop/negative.wgsl`),
so every stage after it treats the result as any photo's light.

- **The model:** transmittance is 10^−D, and above the base a negative's density is γ·log₁₀ of the exposure. So
  the scene's light per channel is (T_base / T)^(1/γ). Dividing by the base removes the orange mask and the
  light it was lit by exactly, and γ (about 0.6 for colour negative) undoes the film's contrast. The base's own
  level is subtracted so unexposed film is black, and grey is scaled into place (`NEGATIVE_SCALE`).
- **Turning it on:** the base starts at the clearest film in the frame (each channel's 99.5th percentile; the
  rebate if it shows), and the white balance starts so the inverted picture's mean is grey: with the mask
  divided out, only the light's and the stock's balance is left. "Pick the film base" takes it from the rebate
  instead. The white-balance eyedropper inverts what it samples first.
- **Copied with Black and white, grain:** a roll's base and γ are the same frame to frame.
- **Every build renders it.** The stage is not gated; the `film` feature only shows the controls. An edit with a
  negative opened in the core build renders inverted, with no control to change it.
- A developed file is never inverted (`pack` writes zero).
- Checked: a scene exposed onto γ 0.6 film through two different masks inverts to the same light, in proportion
  to the exposure above the threshold, to 1e-9; parity case `negative` ΔE 0; `negative-smoke.mjs`.

**Film.** A RAW can be rendered the way colour negative film renders light, as an alternative to step 4's
neutral rendering — the process, not a look imitating any stock. Film has three emulsion layers, each with its
own characteristic curve, so red, green and blue each pass through the curve separately: a bright saturated
light reaches the shoulder in one channel before the others and fades toward white, and midtones gain
saturation from the toe and shoulder pulling channels apart. The neutral path's `rgb × Y′ / Y` holds hue
instead; that is its point, and film's is not to. `EditParams.film` (absent = neutral, so old edits are
unchanged and need no process version) holds:

- **Amount** 0–100 (default 100): a mix between the neutral and the film result, after the user's curve.
- **Interlayer effects** 0–100 (default 45): in film, developer by-products from one layer hold back
  development in its neighbours, which separates colours. Modelled as a spread in log exposure away from the
  pixel's mean over the channels, `x + s·(x − mean)`, with `s = interlayer/100 × 0.6`, before the curves. A
  neutral has no spread, so greys stay grey and white balance keeps its meaning.

`film_curve_in` (shaders/develop/tone.wgsl) applies the same logistic, black and white points as the neutral
path to each channel; the user's curve LUT and mask curves then apply per channel. A channel at zero is held
four stops under the black point, where the curve is flat. Developed files ignore it (`pack` writes 0): their
curve was already applied. Judged on ten RAWs from the library: 30 reads as natural, 70 is strong (skin goes
orange-red); the user chose 45 as the default. Halation, grain and monochrome film are later steps.

**Black and white.** `EditParams.monochrome { film, filter }` renders the light as a black-and-white film type
would see it, instead of taking a weighted sum of RGB. Three numbers can't say which spectrum a colour came
from; Tonalité picks the one of Jakob and Hanika's family (2019: a sigmoid of a quadratic in wavelength) whose
colour under D65 is the pixel's — always a valid reflectance, smooth as surfaces are, and exactly the colour
it came from — implemented from the paper in `tonality_color::spectral` (Newton's method on the CIELAB
difference, from grey out in steps), with CIE 1931 colour matching functions and D65 at 10 nm taken from
colour-science (BSD-3). colour-science's own implementation was too slow for this (minutes for a coarse table);
ours fits a 17³ table in about 0.16 s, once per process, and matches its spectra within 0.01.

Each colour is fitted at a surface's brightness (luminance at middle grey's, no channel above 0.95), not
scaled until a channel reaches 1: the family's spectrum depends on brightness, and an implausibly bright,
saturated colour comes back as a red that rises again in the violet — unseen by the eye, seen by blue-sensitive
film, which then rendered red paint lighter than panchromatic did. Light is linear, so the scale divides back
out. The film's exposure is the spectrum lit by D65 (the picture is white-balanced), through the filter's
transmission and the film type's sensitivity, white at 1; tabulated over the colour cube for the chosen
film and filter (`mono_lut`, rebuilt per pack in well under a millisecond), read by the develop pass right
after the camera matrix (`develop/mono.wgsl`, eight corners, since r32float isn't filterable), and passed on as a
neutral to the tone map. Film rendering gives way when both are set; developed files can be black and white too.

Film types are the classes' sensitivities — panchromatic (classic), extended-red panchromatic
(modern flat-grain), orthochromatic, blue-sensitive (collodion; the ultraviolet real plates saw is not in any RAW) — not
measured curves of named stocks, which need their datasheets digitised. Filters are generic yellow, orange,
red (long-pass edges at 500, 555, 600 nm) and green (a band). Measured on everyday colours: blue-sensitive film
darkens skin 0.7 stop against panchromatic and lifts the sky; orthochromatic takes a saturated red to near
black; a red filter darkens a blue sky 1.6 stops. Not yet: the stock's own characteristic curve.

**The scene's light.** `Monochrome.light` names what lit the scene: `daylight` (D65, the default, left out of
the serialized edit), `tungsten` (CIE illuminant A: Planck's law at 2,848 K with CIE's older constant 1.435e-2),
or `white-balance` — the temperature the edit's white balance resolves to, as a black body below 5,000 K and CIE
daylight above (the split CIE's colour-rendering index uses; daylight from CIE 15's chromaticity formula and
basis functions S0, S1, S2, taken from colour-science). The white-balanced pixel says what the surface is; film
has no white balance, so it sees that reflectance times the light, and the meter (white at 1) evens out the
total. Under tungsten, panchromatic film renders a saturated red 0.86 stop lighter and a blue sky 0.55 stop
darker than in daylight, against the same grey. Checked against colour-science: A within 0.1 %, D50 within 0.1
of 100.

**Developers.** `Monochrome.developer` (`standard`, `fine-grain`, `acutance`, `compensating`, `staining`; the
default left out of the edit) and `Monochrome.development` (−2 … 2, the zone system's N−2 … N+2) act on the film's
exposure right after `mono_exposure`, before grain and the tone map (`develop/developer.wgsl`,
`tonality_color::developer`). In log exposure `x`, stops from middle grey:

- *Adjacency:* `x + a·(x − local)`, where `local` is the exposure around the pixel, blurred over the developer's
  reach on a 35 mm negative — developer exhausts in dense areas and stays fresh in thin ones, and diffusion
  carries both across an edge (the Eberhard effect, Mackie lines).
- *Development:* contrast × `5 / (5 − N)` above a speed point 2.5 stops under grey, rounded into the shadows
  with a softplus hinge: N+1 fits four zones of subject into five of negative; shadows barely move.
- *Compensation:* density grows by `1 − c` as much above a knee 1.5 stops over grey.

| developer | adjacency | reach | compensation | grain |
|---|---|---|---|---|
| standard (general purpose) | 0 | — | 0 | × 1 |
| fine grain (solvent) | 0 | — | 0 | × 0.75 |
| high acutance (dilute) | 0.35 | 0.08 mm | 0.1 | × 1.2 |
| compensating (two-bath, stand) | 0.25 | 0.3 mm | 0.45 | × 1 |
| staining (pyro) | 0.2 | 0.15 mm | 0.3 | × 1, stain hides up to half at the white point |

Development scales grain by `1 + 0.15 N`. These are the developers' kinds as the literature describes them, not
fits to one formula's measurements. The standard developer at N returns its input exactly.

`local` comes from an *adjacency map*: the frame averaged down by a whole number to at most 1,024 texels on its
long edge (`client/map_down.wgsl`, the whole-frame maps' own pass), developed by the develop pass itself with `mono.z` set — which returns
the film's log exposure right after `mono_exposure`, through the whole frame's masks — then blurred twice
(`client/density_blur.wgsl`, separable Gaussian, σ the reach in map texels). The develop pass samples it
bilinearly at the pixel's place in the frame. A develop of the whole frame builds its own map (browser:
`DevelopPass` in `develop.ts`; server: `DevelopPass::render`), so preview, export and parity need nothing new;
the loupe builds one from the whole session source, lens-corrected at the map's size, and hands it to every
tile, so a tile's edges are the whole picture's (engine test: within 0.001). Depth effects and the detail
filters are not in the loupe's map; at a fraction of a millimetre's reach this doesn't show.

**Stocks** (module `film`; `tonality_color::stock`; how to make one: [STOCKS.md](STOCKS.md)). A stock is data,
never code: a file read from its maker's datasheet, imported into an install (`POST /api/stocks`, kept as it
came in `<state>/stocks/<id>.json`, handed to the worker), exported as it came (`GET /api/stocks/{id}/file`) and
shared at its owner's discretion. The repository ships none; tests and parity use a synthetic stock made for the
purpose (`crates/color/testdata/synthetic-stock.json`, "not a product"). Adding a stock never needs a rebuild.

- *The file* carries what the model takes and nothing derived from it: identity (id, the name as the maker writes
  it, the maker, the sheet: title, publication, date, URL); for black and white, the spectral sensitivity sampled
  at 380–730 nm every 10 nm and the characteristic curve as the points read off its graph, with the developer and
  time it was made with and the sheet's ISO; for colour, each layer's curve and sensitivity and the three dyes'
  spectral densities. Each spectrum states the wavelengths its graph covers. Versioned (`format`, `version`).
- *Refused, never completed.* An import is checked (`StockFile::parse`): an unknown version; a spectrum whose
  sheet does not cover 380–730 nm, unless its trace has reached zero where the graph ends (zero stays zero past
  it; nothing else is ever assumed past a graph); a curve that does not show its toe down to fog (from 0.1 log E below its speed
  point) or stops before the print's white at the default tone (grey + `DEFAULT_WHITE_EV` stops); points a toe, a
  straight line and a shoulder miss by more than 0.05 density. The refusal names the quantity and the range. A
  value is never extended by holding the last one. Inside a log-scale graph, a wavelength below its floor (where
  the sheet draws nothing) is none, and the file says where the floor is.
- *Derived by the app* (`StockFile::model`): the sensitivity's shape, largest 1 (a log scale taken out of the
  log); the curve fitted (`Fit::of`, Nelder–Mead from nine starts, the full build's `fit.py` ported) as
  `fog + G·(w·sp((log E − e₀)/w) − c·v·sp((log E − e₁)/v))`, `sp(u) = ln(1 + eᵘ)`: a toe that becomes the
  straight line, and a shoulder taking `c` of the gradient away. Middle grey sits 1.2 log E (Zone V four stops
  over Zone I) above the speed point at fog + 0.1 — where Kodak's Tri-X 400 curve, in lux·s, puts it on ISO
  400's 0.8 / 400 lux·s. The browser takes the derived model from `GET /api/stocks/{id}` and hands it to the
  packer, which stays synchronous: an edit naming a stock not yet fetched packs without it and draws again once
  it lands.
- *Rendering.* An edit names a stock by its id in `Monochrome.film`, where a film class would be. The
  sensitivity takes the class's place in black and white's table; `stock = [1, toe at, toe width, shoulder
  strength]` and `shoulder = [at, width]` reach the develop pass, which bends exposure after grain
  (`develop/stock.wgsl`): the curve's shape, scaled to slope 1 at grey, so the deepest shadows flatten into fog,
  grain with them, and the highlights go over the shoulder, while grey and the midtone slope are kept. The print
  puts the fog half a stop over the tone map's black point (`tone_params`): the black point moves to the curve's
  floor, Blacks still moves it from there, and the steepness follows the narrower range. The gradient itself is
  the print's. From a RAW only; a developed file keeps its own tones and takes just the sensitivity.
- *A stock the install lacks* — an edit made where it was, opened where it isn't, or a build without `film` — is
  kept in the edit, and the edit is not rendered (§4, "What an edit needs"): the incomplete-edit panel offers to
  import its file (with `/help/stocks`, the short version of STOCKS.md), or to edit without it.

*Named products use their own data.* Generic items (the film classes, the developer kinds) may rest on
assumptions; anything carrying a product name rests on that product's own sheet or a published standard, and a
stock whose sheet does not cover what the model needs is refused rather than completed.

**Colour film, spectrally (stage 3; module `film`).** `crate::slide` renders a colour reversal stock from its data
sheet alone: each layer's spectral sensitivity, the three characteristic curves and each dye's spectral density,
as the stock's file carries them (docs/STOCKS.md; the repository ships no stock, and the tests and parity cases
use the synthetic one in `crates/color/testdata/`). It was built on FUJICHROME PROVIA 100F's sheet (AF3-036E):

1. The scene's spectrum: each colour's reflectance (Jakob and Hanika) under the scene's light, at the exposure a
   reflected-light meter gives ISO 100 for Tonalité's middle grey (ISO 2720: q·K/S = 0.65 × 12.5 / 100 lux·s).
2. Each layer's exposure through its sensitivity. FUJIFILM's sensitivities are relative (read as absolute, density
   1.0 would take ~0.1 J/cm², 10⁸ times what an ISO 100 film needs), so each layer is placed on its curve through the
   light the curves were exposed with — the sheet's "Daylight", **ISO 7589's sensitometric daylight**.
3. The characteristic curves give Status A densities, as the sheet measured them (a Fuji FAD-30S densitometer).
4. The dye amounts that read those densities through **ISO 5-3's Status A spectral products**, by Newton's method.
5. The slide on the sheet's ISO 3664 light table (CIE D50), the eye adapted to it (Bradford), on the display.

Both ISO tables are licensed and stay **out of the public repository and image**. The owner found them: Status A
in ANSI/ISO 5-3-1995 (ANSI/NAPM IT2.18-1996, table 3: log₁₀ spectral products at 10 nm, with slopes beyond each
listed range; ISO 5-3:2009 keeps the same 10 nm values), and ISO sensitometric daylight in ISO 7589-1984, table 1
(D55 × the ISO standard lens, 350–690 nm; 0 beyond, where Provia's layers see nothing and the eye under 0.1 % of
a lux) — the current edition is ISO 7589:2002; its daylight table is still to be compared. With both: a metered
middle grey in ISO daylight renders [0.074, 0.080, 0.089] — equal Status A densities of about 1.1, slightly cool
on the D50 light table. They are
read at run time from the operator's own files, named by `TONALITY_STATUS_A` and `TONALITY_ISO_DAYLIGHT`
(`Densitometer::parse`, `parse_spectrum`). Tests run the mechanics through a stand-in densitometer and D55
(`slide::stand_in_standards`), which render no real slide.

*What the develop pass reads.* Two tables (`develop/slide.wgsl`, eight corners each, since rgba32float does not
filter): each colour's three layer responses over the colour cube (`exposure_lut`), and the slide's colour over
layer log H, 65³, in log₂ (`response_lut`; within 2 % between lattice points). A pixel's responses are its
largest channel times the table's at its chromaticity, as light is linear; `SlideProfile`'s three offsets put
each layer's response on its own curve, and clamping to the table's domain is what holds every curve flat past
its ends — so an unexposed frame comes out at full density, as a reversal stock does. The stock takes the place
of the neutral tone map, and `Film.amount` mixes the two; `Film.interlayer` has no part in a sheet's chain and
is ignored (the editor hides it for a stock).

*Grading what comes out.* A stock's output is a rendered picture — a slide on a light table — so the tone
controls and the user's curve act on it the way they act on a developed file (`tone_display_curve_in`, with
`DevelopParams.slide_tone` carrying them in that form): the identity where they sit at their defaults, so the
chain's own colour is what appears, and a grade on top when they are moved. The knee is held at 1, because
Exposure has already moved the film along its own characteristic curve and the sheet's shoulder is the one
that counts. This replaced the first arrangement, where those controls reached the picture only through the
neutral rendering — which meant that at a full Amount, Contrast, Blacks, Whites, Highlights, Shadows and the
curve did nothing at all while still moving. Exposure worked throughout, since it is the film's exposure.

*Which side holds what, and why.* `pack` is compiled to wasm so the browser packs the same uniforms, and the
browser must hold no ISO table. So a stock splits in two. The **profile** — the response table and the three
offsets, all a standard touches — is measured on the server from the operator's files, cached per stock
(`tonality_worker::stocks`, in memory and under `cache/stocks`; about four seconds, a quarter of a million dye
solves; `PROFILE_VERSION` in its name, so a changed chain measures again) and served by
`GET /api/stocks/{id}/profile`, the numbers beside it in `GET /api/stocks/{id}` (`slide`); the browser fetches the
table once per stock and uploads it straight to the GPU (bindings 6 and 7 of the develop pass). Neither standard can be recovered from it: it is a table of colours and three numbers. Everything else
— the sheet's sensitivities and the scene's light — is public, so `exposure_lut` is built per edit on whichever
side is rendering. A deployment without the two files still imports, lists and hands back a colour stock's
file, but renders none: `GET /api/stocks/{id}` then has `slide: null`, the worker answers 409, and an edit naming
the stock is an edit missing it ("What an edit needs") — not shown, with the panel offering to edit without it
(film rendering on its per-channel curves), and the Colour film section saying why.

Edges, stated: a spectrum is what its sheet shows and nothing more. A graph that has reached zero inside its own
range is zero past it ("zero stays zero", decided 2026-11-14); one still above zero where it ends short of
380–730 nm is refused, not completed. Whether to use only what such a sheet covers waits on the owner
(`tonality-dev stock ends` measures what the missing ends weigh; docs/HANDOFF.md). Viewing places the light
table at the display's white, so the slide keeps its density: a slide's middle grey is darker than Tonalité's
neutral rendering of the same exposure, as it is on a light table.

**Alternative processes** (`Monochrome.process`, Black and white → Print, `tonality_color::process`, `develop/process.wgsl`; module `film`). Black and white printed
as a **cyanotype** or made as a **tintype**, each in colours computed from a model of its materials under D65, not
picked. A cyanotype is Prussian blue formed in cotton-rag paper (reflectance 0.80 → 0.86 across the spectrum); its
absorbance is a broad band centred at 700 nm (σ 110 nm) over a weak 15 % everywhere, and its peak density is solved
so the print's visual density reaches the ≈ 1.3 measured on cyanotypes — the band's shape decides the colour, the
measurement the range. The photo's luminance picks a density by Beer–Lambert, per channel. A tintype is collodion
silver (a warm grey, 30 % → 50 % reflectance) beside black japan (4 %), mixed additively, about 3.5 stops. Each
process's lightest surface is shown at 0.9 of white. Generic processes, so the materials are approximations of
their published characteristics, every number in `process.rs`. Checked: `cyanotype_is_prussian_blue_on_white` (deepest
tone hue 249°, visual Dmax 1.30), `tintype_is_warm_silver_on_black`, parity cases `cyanotype` and `tintype` (ΔE 0).
Digital negatives for real cyanotypes need a step tablet scan and are still to come.

**Grain.** `EditParams.grain { amount, size }` makes each spot's exposure flicker as a negative's grains make
it, before the tone map, in colour or black and white, on a RAW or a developed file (`develop/grain.wgsl`). The
noise is procedural, not a stored map: two octaves of value noise — clumps at the grain's size, grains at half
of it — whose lattice values come from an integer hash of the pixel's place in the whole frame (pcg2d, from
Jarzynski and Olano's 2020 JCGT paper), four 16-bit uniforms summed to a near-Gaussian value. Integer maths and
an exact multiply make it the same on every GPU: parity's grain cases are identical between browser and server.
Interpolated value noise is divided by its own spread at that position, so the lattice leaves no pattern of
stronger and weaker grain. Position is the frame's: the develop pass adds `MaskParams.frame`'s offset, so a
loupe tile's grain is the export's at the same pixels.

Size is a grain on a 35 mm negative, 5–40 µm (`Grain::microns`, doubling every third of the slider), turned into
pixels from the frame's long edge at each rendering, so grain keeps its share of the picture at every size.
Where an octave is finer than a pixel, its lattice is the pixels and its strength falls with grain size over
pixel size — Selwyn's law, granularity × √(area seen) constant — so the proxy shows what a scaled-down export
would, and the full-size export shows the grain itself.

**Halation** (`Film.halation`, Film → Halation). Light that crossed the emulsion reflects off the back of the film
base and exposes the red-sensitive bottom layer again: a red glow just beside bright things. Without an
anti-halation backing (CineStill's films, their rem-jet removed) the reflected share is of the order of 10–20 %; with
one, about 1 % — so 100 is `HALATION_MAX` = 0.15. The base is about 0.13 mm thick and total internal reflection
past the critical angle (≈ 42° at n ≈ 1.5) puts the strongest reflection in a ring about 0.24 mm out, modelled as a
Gaussian of `HALATION_MM` = 0.12 mm on a 36 mm frame (a ring kernel is the refinement if pictures ask for it).
Rendered with black and white's adjacency map machinery, which colour film never uses: the map pass returns the red
layer's linear exposure, the blur takes halation's reach (carried in the developer's reach lane, which colour leaves
free), and develop adds `k ×` the blurred red back — into red, and `HALATION_GREEN` = 15 % of it into green, the
reflected light being mostly red — as light, before the grain. Divided by `1 + k`, so a flat field is left as it
was, as a print's colour correction takes out a uniform cast: what remains is the glow. Generic colour film only (a
named spectral stock's chain is its sheet's). Checked: `halation_glows_red_beside_bright_things` (beside a
highlight, red goes from 0.011 to 1.0 and green to 0.31; far from it nothing moves), and parity case
`film-halation` (ΔE 0; each side builds its own map).

**Grain per dye layer** (`Grain.layered`, Film → Dye layers). Colour film has three emulsions — red-, green- and
blue-sensitive — each grained on its own, its grain growing with that layer's own density. In film rendering from a
RAW, Dye layers gives each channel its own noise (octaves of its own from the same hash, so the browser and the
server still agree) and its own σ from its own exposure (`grain_apply_layers`), each keeping its mean. Independent in
the working space, where the layers are, the three show on screen as colour in the grain: the Rec.2020 → sRGB
matrix's negative terms even correlate them negatively, and film's interlayer effects more so. Black and white has
one emulsion and a developed file is a print, so both keep one grain; so does the neutral rendering. New grain in
film rendering starts with Dye layers on; an edit saved before the field existed reads it as off and keeps its grain.
Checked: `grain_per_dye_layer_decorrelates_the_channels` (one grain moves the channels together, correlation 1.00;
per layer −0.44; the level is one grain's to 0.1 %), `grain_per_dye_layer_only_in_colour_film`, and the parity case
`grain-film-layers` (ΔE 0). The relative grain of the three layers is taken as equal: no datasheet surveyed gives it
per layer, so a named stock's would need measuring.

The flicker is in exposure, `exp2(σ·n)`, with its mean kept (`− σ² ln 2 / 2`). Grain is denser where the
negative is, so σ grows with the pixel's place between the black and white points (`√((0.2 + t)/1.2)`); the
tone curve then flattens it in the deep shadows and the clipped highlights, and more contrast shows more of it,
as a harder paper grade does. A developed file is already a print: its σ is shaped `4e(1 − e)` on the encoded
value instead. Amount 100 is a σ of 0.6 stop. Colour grain is one value for all three channels (luminance
grain); separate grain per dye layer belongs to stage 3's spectral colour film.

Uniform buffer:

```wgsl
struct DevelopParams {            // offset  size
  wbMul      : vec3f,             //    0     12   camera-space multipliers, G = 1
  exposure   : f32,               //   12      4   2^EV
  camToWork  : mat3x3f,           //   16     48
  workToDisp : mat3x3f,           //   64     48
  tone       : vec4f,             //  112     16   RAW: blackEv, whiteEv, steepness, pivot
                                  //                developed: blacks, whites, contrast, knee
  hlStrength : f32,               //  128      4
  displayReferred : f32,          //  132      4   0 RAW, 1 developed
  saturation : f32,               //  136      4   global chroma gain − 1
  _pad1      : f32,               //  140      4
  mixer      : array<vec4f, 8>,   //  144    128   per band: hue, sat, lum, unused
  film       : vec4f,             //  272     16   amount 0–1 (0 neutral), interlayer spread, unused ×2
  mono       : vec4f,             //  288     16   black and white: 1 on, the table's side, 1 = output the
                                  //                adjacency map's log exposure, unused
  grain      : vec4f,             //  304     16   σ in stops (0 none), size ÷ long edge, stain masking, unused
  developer  : vec4f,             //  320     16   adjacency, reach ÷ long edge, development contrast, compensation
  stock      : vec4f,             //  336     16   a named stock's curve: 1 on, toe at, toe width, shoulder strength
  shoulder   : vec4f,             //  352     16   the stock's shoulder: at, width (stops from grey), unused ×2
}                                 //  total 368 bytes
```

**Struct layouts.** The 368-byte table above documents the layout; code never hard-codes it. Tonalité's own `#[derive(Uniform)]` (`crates/uniform`) derives it from the Rust struct and generates the WGSL; the browser packs uniforms with the same Rust compiled to WebAssembly, so a field added to the struct can't silently shift the offsets. (`encase` and `webgpu-utils` were the plan; neither is used.)

**Parameter flow.** Slider input → params store (Svelte 5 `$state`) → derived CPU values (WASM: WB → multipliers and matrix; curve → LUT) → `queue.writeBuffer` → dirty flag → next `requestAnimationFrame` runs develop → view → histogram. Undo snapshots on `pointerup`, not per input event.

**Device loss.** Safari drops the GPU device when a tab goes to the background; so do other mobile browsers. On `device.lost`: request a new adapter, re-upload the proxy from Cache Storage, rebuild pipelines. The params store is untouched.

**Memory on an iPhone** (2,560 × 1,707): sourceTex 35 MB, developedTex 35 MB plus 12 MB of mips, LUT/bins/uniforms under 1 MB — about 82 MB, well inside what Safari allows a tab.

## 8. Histogram and clipping

```wgsl
@group(0) @binding(0) var developed : texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins : array<atomic<u32>, 1024>; // R, G, B, luma × 256
@group(0) @binding(2) var<uniform> H : HistParams;                              // dims, stride

fn bin(v: f32) -> u32 { return min(u32(max(v, 0.0) * 256.0), 255u); }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let p = id.xy * H.stride;
  if (any(p >= H.dims)) { return; }
  let e = srgbEncode(textureLoad(developed, p, 0).rgb);   // bins match the screen
  atomicAdd(&bins[bin(e.r)], 1u);
  atomicAdd(&bins[256u + bin(e.g)], 1u);
  atomicAdd(&bins[512u + bin(e.b)], 1u);
  atomicAdd(&bins[768u + bin(dot(e, vec3f(0.2126, 0.7152, 0.0722)))], 1u);
}
```

Readback: zero the bins with `writeBuffer`, dispatch `ceil(dims / stride / 16)`, `copyBufferToBuffer` into a `MAP_READ` buffer, `mapAsync`. If the previous readback hasn't resolved, skip this one — never queue. 4,096 bytes cross to the CPU. A 16 × 16 workgroup is 256 invocations, exactly WebGPU's default per-workgroup limit.

Clip overlays, in the view pass before encoding and dither (thresholds precomputed on the CPU as `srgbDecode(254.5/255)` and `srgbDecode(0.5/255)`):

```wgsl
let m = max(c.r, max(c.g, c.b));
if ((V.flags & CLIP_HIGHS) != 0u && m >= V.hiT) { return vec4f(1.0, 0.0, 0.0, 1.0); }  // any channel at white
if ((V.flags & CLIP_LOWS)  != 0u && m <= V.loT) { return vec4f(0.0, 0.0, 1.0, 1.0); }  // every channel at black
```

The test runs after tone mapping, so red means *the output file will clip here*, not "an intermediate value exceeded 1.0". Corner triangles on the histogram show the clipped percentage and toggle each overlay (`J` with a keyboard).

### Measure

The same counts, read rather than hovered. **Measure**, a fold under the histogram on the wide layout, states
what the rendering on screen holds:

| | |
|---|---|
| `at white` / `at black` | the clipped counts the histogram pass already returns, as a percentage of the pixels it counted |
| `probe, 0…255` | the probed place in the output's own encoding — what the exported file would carry there |
| `probe, linear` | its display-linear luminance (Rec. 709 weights) |
| `stops from grey` | `log2(Y / 0.18)`, which is how an exposure reads |
| `highest channel` | the greatest single channel there, which is what "at white" tests |

The probe reads a square about four proxy pixels out from the tapped place, averaged — a single pixel of a
proxy is noise. Its point is stored in the **picture's own frame**, the frame developedTex is in, so a crop, a
straighten, a turn or the flip all read the same place in the photograph. The readback is a
`copyTextureToBuffer` queued at the same gate as the histogram's, so it sees the picture as it stood when the
frame was drawn, whatever renders next, and no readback happens on a frame that would not already have run
one.

Each side of the flip (`\`, or hold on a touchscreen) keeps **its own** reading, named for the version it is:
flip to the compared version and back, and both columns stay on screen, which is the whole point — two
renderings of one photograph, read side by side instead of judged by eye. *Copy* writes the table as plain
text, so a measurement can leave the editor.

**Focus peaking** shares the pass and the same principle — judge what the pixels actually hold:

```wgsl
let step = max(1.0 / vec2f(textureDimensions(developed)), vec2f(V.uv_from_px[0][0], V.uv_from_px[1][1]));
if (focus_energy(uv, step) >= V.peak_t) { return vec4f(PEAK_COLOUR, 1.0); }   // amber; red and blue stay clipping
```

`focus_energy` is the central-difference gradient of encoded luminance. **This is a stopgap:** measured on the proxy it reports edge contrast rather than sharpness, and the real measure belongs at full resolution on the server, shipped as a layer — see the roadmap. The step is the larger of one texel and one canvas pixel, so zooming out averages detail away instead of aliasing downscaling noise into false peaks. It reads the proxy, so at fit zoom it reports composition-scale sharpness; critical focus means zooming in or opening the loupe.

### An edit and the rendering it was made under

**Process version, in the core.** Every edit keeps the `PROCESS_VERSION` it was saved under (`SidecarDoc::edit`,
`History::version_of`; an edit stored without one counts as 11); a photo never edited, and Reset, are at the
current one. One thing depends on it: from **12** (`CAMERA_POINTS_VERSION`, 2026-12), a RAW's Blacks and Whites at
0 put black and white on the cameras' points, −5.8 and +4.65 stops from middle grey, instead of −8 and +3.63. The
sliders are stored as positions (`black_ev`, `white_ev` from the old points) and move both alike, so an edit from
before keeps its picture and its slider values, and a new one reads 0 at its start. A new edit also starts with
the tone pad at X 50, Y 25 and Out-of-gamut colour at 100; those three fields read 0 when absent from a saved
edit, so no version is needed for them. Pasting "Tone rendering" carries the version, since it decides where the
points sit. The choice was the owner's, by a blind A/B (docs/research/rendering-pipeline.md, "The defaults").
There is no update of an old edit to the current version yet: Reset takes a photo to it. Bumping the version
drops the worker's cached proxies (`cache_generation`), which are rebuilt as each photo is next opened.

What follows is the original project's mechanism (`migrate`, `adopt_current_rendering`), left out of the core
(docs/MODULES.md); kept for when updating an old edit is wanted.

Stored references keep an old edit's picture: `migrate` pins `baseline_ev`, `white_zero_ev`,
`shoulder_order` and `highlight_bleach` to what the edit was approved with, so the person gets back the
photograph they chose. That is right, and it is not the whole story, because left alone it has two
consequences nobody chose.

**The original is not an edit.** A history begun under an older version stored *its* defaults in the root,
and `version_of` migrated them like any other node — so "open the original" handed back a rendering no one
had ever asked for, on a node that stands for the absence of an edit. It now returns `EditParams::default()`
outright: the original means this file as Tonalité renders it today. Only what is *handed out* changes;
`edit_of` still rebuilds the stored root as written, because every child's delta was taken against that and
replaying one onto a different base would move versions somebody did approve.

**An old rendering used to spread.** The references are inherited by whatever is edited from them, and
nothing stamped them as old: a version saved today, out of a sidecar from `PROCESS_VERSION` 2, came out
marked version 6 and rendering by version 2's rules — measured, before this changed. So a rendering nobody
could reach any more went on reproducing itself for as long as anyone kept editing, and the version number
said nothing about it.

So **editing an old edit brings it up to date first** (`adopt_current_rendering`, below). The photo says so
while it is still untouched — "changing anything brings it up to date, and the picture will change" — and
the first change carries the update with it. Afterwards the way back is offered for as long as the photo is
open; taking it restores the references and stops the asking **for that session only**, because an edit left
on old references is the thing this is here to stop. None of it is automatic in the background: nothing
changes until the person changes something, and Undo takes all of it back.

What this does **not** do is let the version-specific code go. A frozen or ported edit still has to render
its ancestors, and reading them still needs `migrate` — the version-1 curve anchors above all. What it does
is make the set of edits carrying old references **closed and shrinking** rather than self-renewing, which
is the precondition for ever removing any of it.

### Taking up today's rendering

`EditParams::adopt_current_rendering` is the other direction from `migrate`. It sets the references a new
edit of this file would get and leaves everything the person set alone — Exposure, the curve, masks, film,
crop. Whites needs care, because it is stored as a white point and *read* as the distance from the
rendering's own: the offset is kept, so the slider still says what it said. Only references this file's
rendering actually reads are touched, so a developed file takes up the white point and nothing else — it has
no baseline, and `pack` holds its shoulder and bleach at zero anyway. That is also what makes
`behind_current_rendering` worth asking: nothing is offered, and nothing happens on an edit, unless
something would visibly change.

The rule lives in `tonality-color` and reaches the browser through `sc_adopt_rendering`, so the two cannot
drift on what "today's rendering" means.

## 9. Export

Every export is kept. Each distinct edit that gets exported becomes a numbered version, and the newest JPEG leads the photo's stack in Immich.

1. **Commit** — `PUT /api/assets/{key}/edit` with `If-Match` → XMP written → new ETag.
2. **Create job** — `POST /api/exports` with `Idempotency-Key` (one UUID per Export tap) and `{ assetKey, editEtag, format, colorSpace, quality, longEdge, destination }`.
   - If `sc:Exports` already holds this ETag with these settings *and that entry names an Immich asset*, the answer is `200 { version, immichAssetId }` — nothing renders twice. Two things make it render anyway, both under the existing version number and the recorded file name: the file being wanted on this device (the copy that was uploaded is deleted, so there are no bytes left to hand back), and the entry having no `immichAssetId` — an export that only ever went to the device, for which this is the upload it never had. What the entry already covers is not done twice: the upload is skipped when it is in the library, and the record is written only to add what this export did.
   - Otherwise the api assigns the version under a per-photo lock and answers `202 { jobId, version }`. The job is pinned to that ETag; later edits don't touch it. Retrying with the same key returns the same job.
3. **Stream** — `new EventSource('/api/exports/' + jobId + '/events')`.
4. **Render** — worker, full resolution, tiled.
5. **Upload and stack** — api.

**Destination.** `destination` is `immich` (the default, and what a client that sends nothing means), `device`
or `both`. `immich` is the original behaviour: upload, stack, drop the local copy. The other two keep the
rendered file in the worker's outbox and put a download link in the `done` event, so the phone or laptop doing
the editing is a destination in its own right rather than only a remote control for the library. The browser
hands it to the share sheet where there is one — that's the path that ends in *Save Image* on a phone — and
falls back to an ordinary download. Kept files are swept after 24 hours; the destination is not part of what
makes two exports the same version, so asking for the same render twice, once for each place, is one version —
one `sc:Exports` entry, which a later upload fills in with its `immichAssetId` rather than duplicating. The
sheet offers the other place as soon as a render finishes: *Also save to Immich* under a file that went to the
device, *Save to this device* under one that is already in the library (that one renders again, since its
bytes are gone, and hands the result straight to the share sheet).

**Versions and file names.** A version is the *edit*: a new edit ETag takes the next number, and the same edit
exported again — another format, size, quality, colour space or destination — reuses it. The file name carries
the rest, so two renders of one version never claim one name. The full-size sRGB JPEG at the default quality
is the plain name; anything else adds its shorthand, in the order size, space, quality. A render recorded
before this rule keeps the name it was recorded under: those are the bytes in Immich.

| Export | File name |
|---|---|
| First exported edit, JPEG | `DSC_1234-v1.jpg` |
| Same edit, 16-bit TIFF | `DSC_1234-v1.tif` |
| Same edit, JPEG at 2,048 px | `DSC_1234-v1-2048px.jpg` |
| Same edit, JPEG in Display P3 | `DSC_1234-v1-p3.jpg` |
| Same edit, JPEG at quality 80 | `DSC_1234-v1-q80.jpg` |
| Same edit, 1,024 px, P3, quality 100 | `DSC_1234-v1-1024px-p3-q100.jpg` |
| Changed edit, JPEG | `DSC_1234-v2.jpg` |

Immich stores uploads in the internal library under the storage template. With `fileCreatedAt` set to the RAW's capture time, `DSC_1234-v2.jpg` lands in `2026/09.September/2026-09-14/` — the same folder path the RAW has in the external library.

```
retry: 3000

id: 14
event: progress
data: {"stage":"denoise","stageProgress":0.85,"overall":0.52}

: keepalive

id: 22
event: done
data: {"version":2,"file":"DSC_1234-v2.jpg","immichAssetId":"…","stackId":"…"}
```

- Events: `queued {position}`, `progress`, `done`, `failed {code, message, retryable}`.
- Each job's events sit in a ring buffer; on reconnect the browser sends `Last-Event-ID` and missed events replay.
- A `: keepalive` comment every 15 s. SSE still needs this against idle timeouts on carriers and proxies — one line, not a ping/pong protocol.
- The client calls `close()` on `done` or `failed`; otherwise `EventSource` reconnects after the server ends the stream.
- Safari suspends a background tab within seconds, which drops the stream. The render carries on server-side; on `visibilitychange → visible` the stream reconnects and replays, or the page reads `GET /api/exports/{id}` if the job already finished. The new version also appears in Immich as the stack's cover.
- Caddy's `reverse_proxy` flushes `text/event-stream` immediately; no extra config.

Full-resolution render, in 4,096² tiles with overlap ≥ the largest filter support, feathered at seams:

| Stage | Space | Progress weight |
|---|---|---|
| Decode, normalize, hot pixels | CFA | 5 % |
| Demosaic | camera RGB, pre-WB | 10 % |
| Highlight reconstruction at final WB | camera RGB | 5 % |
| Denoise: variance-stabilized à-trous wavelet shrinkage | camera RGB, linear | 30 % |
| Develop 1–3 (shared WGSL) | → Rec.2020 linear | 5 % |
| Richardson–Lucy deconvolution on luminance, damped | Rec.2020 linear | 25 % |
| Resample to `longEdge` if set | linear | 5 % |
| Develop 4–5 + output transform (shared WGSL) | display | 5 % |
| Encode, metadata | — | 5 % |
| Upload, stack | — | 5 % |

**Output file.**

- JPEG: 8-bit, 4:4:4, quality from the export sheet (default 92), triangular dither before quantizing, encoded with `jpeg-encoder`. TIFF: 16-bit, with the `tiff` crate.
- ICC profile embedded: the compact sRGB or Display P3 v4 profile from Compact-ICC-Profiles (CC0).
- `exiftool -tagsFromFile <raw> -all:all -Orientation=1` (pixels are already rotated). ExifTool runs as a separate process inside the image.
- The export's own XMP carries an `sc:Sidecar` wrapper with `SourceSHA1`, `Version`, `EditETag` and the complete edit parameters. Immich reads a JPEG's embedded XMP the same way it reads a sidecar, so the wrapper matters here too. Every version holds the edit that produced it, and the link back to the original lives in the file, not only in Immich's stack.

**Upload and stack** (api, with the user's Immich API key):

1. The worker writes the file to `/cache/outbox/<jobId>/` with a manifest.
2. `POST /api/assets` (multipart): `assetData`, `filename` = `DSC_1234-v2.jpg`, `fileCreatedAt` = RAW capture time, `fileModifiedAt`. Immich 3.1.0 has no `deviceAssetId` or `deviceId` fields; it detects duplicates by checksum per user and answers `{ id, status: "duplicate" }`, which counts as success.
3. Stack. In 3.1.0, `POST /api/stacks { assetIds }` makes the first ID the primary and merges in any existing stack whose *primary* is listed; a non-primary member listed there is pulled out of its stack instead. So the api reads the RAW asset's `stack.primaryAssetId` and sends:

   | RAW's state | JPEG export | TIFF export |
   |---|---|---|
   | Not stacked | `[export, raw]` | `[raw, export]` |
   | Stacked | `[export, currentPrimary]` | `[currentPrimary, export]` |

   Every merge creates a new stack ID, so Tonalité never stores one. No separate call to change the primary is needed.
4. Record the version in `sc:Exports` in the RAW's sidecar — as a new entry, or by filling in the one this
   render already has (the same edit and the same settings, so the same file) with where it has now reached.
5. Delete the outbox entry, unless the device asked for the file too. On restart the api retries leftover outbox entries with backoff, so an Immich outage never loses a finished render.

Step 4 is the one failure that doesn't sink the export. A render that reached Immich is not lost because the
sidecar couldn't be written — the commonest reason being a library folder the api container has no write
access to — so that failure is reported as a `warning` event and stepped over: the photo's version history
misses an entry, and the file the person asked for still arrives.

**Also confirmed** in the 3.1.0 source: stack creation checks `asset.update` on every listed asset, and a merge keeps all members of the absorbed stack.

## 10. API

The api's routes (`router` in `crates/api/src/lib.rs`):

**Who is asking** (`tonality_api::person`). The core is one person, `LOCAL`: no sign-in, and Recent, settings and
presets are one record each. With the `immich` module and `[immich] url` set, a request is signed in with an Immich
API key (`POST /api/session { apiKey }`, checked by `GET /api/users/me`, the key sealed with ChaCha20-Poly1305
under a per-install secret, the browser holding only an HttpOnly session cookie). A layer around every route
answers `401` to `/api/…` without a session (liveness and sign-in excepted), sends `/open` to the sign-in page and
back, and runs a signed-in request as its person (`person::run_as`): no handler takes a user. Records are kept per
person (`person::id()`), and a person opens only the photos they opened themselves (the module's `access`
records, through `person::may_open` and `person::admitted`). What they may open in the first place: a folder
Immich holds (`immich_prefix`) is not browsable — its photos are opened through Immich, which says who may see
each —, a per-person folder (`per_user`) is narrowed to their own subfolder (storage label, else id), and a photo
is opened by its path (`/open?path=`) only where `[server] allow_path_open` says so (`person::folder`,
`person::may_open_paths`; the module's `signin::browsable_folder`). An export job answers only the person who
started it. A first sidecar is announced to Immich only in a folder marked `moves_files` (its internal library,
whose originals it moves).

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/health`, `/api/capabilities` | Liveness; whether the worker has a GPU, and which adapter (PORTABILITY.md) |
| GET, PUT | `/api/settings` | The person's settings |
| GET | `/api/recent` | Photos opened lately |
| GET | `/api/folders`, `/api/folders/{root}/list?dir=` | The roots, and one folder's photos and subfolders |
| POST | `/api/folders/{root}/open` | Admit a photo, `{ assetKey }` |
| GET | `/open?path=` | Admit by absolute path, `303` to the editor |
| GET, POST, DELETE | `/api/presets`, `/api/presets/{id}` | Presets |
| GET | `/api/assets/{key}/meta`, `camera`, `focus`, `thumb` | Metadata and colour model, the camera's own rendering, the AF point, a thumbnail |
| GET | `/api/assets/{key}/proxy?long_edge=` | RGBA16F bytes (§5) |
| GET, PUT | `/api/assets/{key}/edit` | The edit + `ETag`; a save is a history node, `If-Match`, `412` on conflict |
| GET | `/api/assets/{key}/history` | The history tree |
| POST | `/api/assets/{key}/history/checkout` | Make a node the current edit |
| PUT | `/api/assets/{key}/history/{node}/label` | Name a version |
| DELETE | `/api/assets/{key}/history/{node}/after` | Delete every version after a node and make it current; on `original`, the reset |
| POST | `/api/assets/{key}/loupe` | A 1:1 tile, developed on the server |
| POST | `/api/assets/{key}/preview` | The whole photo developed on the server, JPEG — for browsers without WebGPU |
| POST, GET | `/api/exports`, `/api/exports/{id}/events` | Start an export; its progress as `text/event-stream` |
| POST | `/api/debug/parity` | A browser's parity renders, where `parity_uploads` is on |

The edit's shape is `EditParams` in `crates/color/src/params.rs`; the web app's TypeScript is generated from it
(`web/src/lib/generated/`).

## 11. Interface

**Stack.** SvelteKit (static adapter) + Tailwind + shadcn-svelte (Bits UI primitives). Immich's web app is SvelteKit + Tailwind, and shadcn/ui itself is React-only. Carbon supplies density and spacing; Apple's HIG supplies touch behaviour.

**Design target.** iPhone in Safari. iPad and desktop get the wide layout, but every interaction is designed for a thumb first.

**Neutral surfaces.** Pure, unbiased greys — a tinted UI shifts perceived white balance. Carbon Gray 100 steps: `#161616` background, `#262626` panel, `#393939` raised, text `#f4f4f4` / `#c6c6c6`. One low-chroma accent for focus and active slider fill; saturated red and blue are reserved for clip overlays.

**iPhone (primary).** Image on top; compact histogram as a toggleable overlay; a chip row of tools above a bottom sheet showing one section at a time. While a slider is dragged, everything except that slider and its value fades out.

**iPad and desktop (≥ 1,024 px).** Canvas on the left; 320 px panel on the right. Histogram pinned at the top of the panel. Accordion sections in pipeline order: White balance · Light · Tone curve · Color mixer · Detail. Export pinned at the bottom. Carbon's 32 px small row height; spacing 4 / 8 / 16 / 24 px.

**Safari on iOS.**

- Layout in `dvh` units with `env(safe-area-inset-*)` padding, so the bottom sheet clears the home indicator and Safari's toolbar.
- `touch-action: none` on the canvas, and `gesturestart` / `gesturechange` prevented there, so pinches zoom the photo rather than the page — Safari ignores `user-scalable=no`.
- `-webkit-touch-callout: none` and `user-select: none` on the editor, so press-and-hold shows the as-shot view instead of the callout menu.
- Controls stay 24 px clear of the left screen edge, away from Safari's back swipe; drafts cover an accidental swipe anyway.
- `theme-color` `#161616`, so Safari's toolbar matches the editor.

**Slider.**

- Visual track 4 px; hit area 44 pt tall on touch (HIG minimum), 32 px with a pointer; thumb 28 pt on touch, 16 px with a pointer.
- Relative drag: touching the row doesn't jump the value; movement adjusts from where it is.
- Scrub gain: moving the finger up off the row lowers gain — full, ½, ¼ — for fine work without a separate precision mode.
- Bipolar sliders (Temperature, Tint, Exposure, mixer) fill from the default tick; Temperature and Tint tracks carry low-chroma gradients.
- Default detent: iOS Safari exposes no haptics to web pages, so the detent is a magnetic zone (± 2 % of the range) where the thumb snaps and the value label flashes. Android adds a short `navigator.vibrate`.
- Double-tap resets; tap the value to type; arrow keys step, Shift ×10.
- Press and hold the image to see the as-shot rendering.
- Floating overlays use backdrop blur (HIG *Materials*), switched off during drags — `backdrop-filter` over a live WebGPU canvas costs phones frames.

**Keyboard (iPad keyboard, desktop).** `\` before/after · `J` clip overlays · `Ctrl/⌘ Z`, `Shift Ctrl/⌘ Z` · `E` export · `Z` loupe.

```
web/src/
  service-worker.ts              app shell + proxy cache; Android share target
  routes/edit/[key]/+page.svelte
  routes/pick/+page.svelte       candidate picker and search
  routes/+page.svelte            Recent
  lib/gpu/     device.ts · proxy.ts · develop.ts · view.ts · histogram.ts · uniforms.ts
  lib/color/   WASM bindings to crates/color (WB ↔ temperature, matrices, spline LUT)
  lib/state/   params.svelte.ts · history.ts · drafts.ts (IndexedDB) · sync.ts (ETag PUT)
  lib/ui/      Slider · Histogram · CurveEditor · ColorMixer · BottomSheet · Loupe · ExportSheet
```

## 12. Repository and deployment

```
LICENSE, NOTICE, THIRD_PARTY_NOTICES.md   Apache-2.0; credits; every dependency and ported file
CLAUDE.md                source rules for implementing agents
deny.toml, about.toml    cargo-deny licence allowlist; cargo-about notice generation
Dockerfile               the image: `tonality serve` over /photos
deploy/                  compose.yaml, tonality.toml.example
dev/                     the dev container (`run`, `serve`, `bootstrap`, `bench-ingest`)
.github/workflows/       CI (tests, clippy, parity), the image, the single binary
third_party/libraw/      pinned LibRaw source (CDDL-1.0), git submodule
shaders/                 the single WGSL source for browser and worker
crates/                  see ARCHITECTURE.md
web/                     the SvelteKit app; web/libraw builds LibRaw for the browser
docs/                    this specification, HANDOFF, ARCHITECTURE, and the rest
```

### Publishing and licences

Tonalité is published as an Apache-2.0 Docker image on GitHub Container Registry, and reuses existing code wherever it fits, with credit. Apache-2.0 is as permissive as MIT and adds an explicit patent grant and the `NOTICE`-file convention for credits; MIT would also work. This is the common reading of these licences, not legal advice.

**What publishing changes.** A published image is distribution, so every licence of every component inside it applies. Everything below allows that under Apache-2.0; the obligations are notices, credit, and pointing to source for the two file-level copyleft pieces (LibRaw, and the X-Trans port derived from it). NVIDIA's driver libraries are never in the image — the container toolkit mounts them from the host at run time.

**Reused code**

| Stage | Project | Licence | How Tonalité uses it |
|---|---|---|---|
| RAW decoding | LibRaw (LibRaw LLC; builds on Dave Coffin's dcraw) | LGPL-2.1 or CDDL-1.0 — Tonalité takes CDDL-1.0 | Pinned source in `third_party/libraw`, statically linked through Tonalité's own flat C shim and Rust FFI (`crates/libraw-sys`; written here, not adapted from `libraw-rs`). CDDL is file-level: LibRaw's files stay CDDL and their source is linked from the notices; Tonalité's own code is unaffected. LGPL-2.1 would oblige letting users relink a static binary |
| Bayer demosaic (RCD) | vkdt `demosaic/rcd_conv.comp`, `rcd_fill.comp` (Johannes Hanika) | BSD-2-Clause | Ported GLSL → WGSL. None of the vkdt files in `demosaic`, `hilite`, `denoise`, `deconv` or `filmcurv` carries a GPL marking |
| X-Trans demosaic (Markesteijn) | LibRaw `xtrans_demosaic.cpp` | CDDL-1.0 | Not ported (the plan was a WGSL port): full-resolution exports run LibRaw's own Markesteijn inside LibRaw; proxies are binned 3×3 by Tonalité's own `shaders/ingest/xtrans_bin.wgsl` |
| Highlight reconstruction | vkdt `hilite` | BSD-2-Clause | Ported; the fill's arithmetic since rewritten (build log) |
| Denoise, deconvolution | Starck & Murtagh (à-trous), Richardson 1972, Lucy 1974 | Papers | Not ported from vkdt (its denoise needs per-camera noise profiles): implemented from the papers (history/BUILD-LOG.md, milestone 7) |
| Tone map reference | vkdt `filmcurv` | BSD-2-Clause | Reference for the sigmoid |
| Gamut compression | ACES Reference Gamut Compression, `aces-aswf/aces-core`; also in OpenColorIO | Apache-2.0; BSD-3-Clause | Formulas and constants |
| CPU colour maths | `palette` crate; `colour-science` for test values | MIT OR Apache-2.0; BSD-3-Clause | OKLab and conversions in `crates/color`; temperature and tint checked against colour-science |
| XMP | `xmp_toolkit` (Adobe) on the XMP Toolkit SDK | MIT OR Apache-2.0; BSD-3-Clause | All sidecar reading and writing |
| Metadata copy | ExifTool (Phil Harvey) | Perl terms: Artistic or GPL | Separate process in the image; its licence ships alongside |
| JPEG, TIFF | `jpeg-encoder` crate (in place of the planned `mozjpeg`); `tiff` crate | (MIT OR Apache-2.0) AND IJG; MIT | Encoding. The IJG licence requires the line "this software is based in part on the work of the Independent JPEG Group" in the notices |
| ICC profiles | Compact-ICC-Profiles (Clinton Ingram) | CC0-1.0 | Embedded in exports |
| Dither | None: Tonalité's own triangular dither from a PCG hash (Jarzynski & Olano 2020) | — | View pass and 8-bit export; the planned blue-noise textures (Christoph Peters, CC0-1.0) are not used |
| Struct layout | None: Tonalité's own `#[derive(Uniform)]` (`crates/uniform`) | — | Uniform buffer layouts; `encase` and `webgpu-utils` were planned and not used (build log) |
| Parity tests | Playwright | Apache-2.0 | Drives the browser; ΔE2000 is Tonalité's own code |
| Server, GPU, web | axum, wgpu, naga, SvelteKit, Tailwind, shadcn-svelte, Bits UI | MIT or Apache-2.0 | Framework code |
| Lens correction (after V1) | lensfun models and database | LGPL-3.0 library; CC BY-SA 3.0 database | The distortion, CA and vignetting models are reimplemented from lensfun's documentation, so the library isn't linked. The database is downloaded into `/cache` on first use rather than shipped in the image, and credited |

**Porting vkdt shaders.** vkdt's modules are GLSL compute shaders, the closest existing match to WGSL. naga's GLSL front end produces a first WGSL draft once `#include`s are expanded; the draft is hand-cleaned, and the WGSL becomes the source of truth. Each port records its origin (next paragraph).

**Not used**, because their licences would bind the published image:

- darktable, RawTherapee and the original RCD repository — GPL-3.0. Reading their documentation is fine; copying or translating their code is not.
- `rawler` and `rawloader` — LGPL-2.1 Rust crates. Statically linked Rust makes LGPL's relinking requirement impractical.
- Immich's source — AGPL-3.0. Tonalité talks to its HTTP API and copies none of its code.
- AMaZE — only available as GPL-3.0 code, and left out.

**Credit.**

- `NOTICE` names the projects Tonalité builds on — vkdt, LibRaw and dcraw, Adobe's XMP Toolkit, ExifTool, the IJG, ACES, colour-science, Clinton Ingram, lensfun, and the models' publishers. The README's "Who made what" says which pieces are original to Tonalité and which come from others.
- `THIRD_PARTY_NOTICES.md` is generated in CI by `cargo-about` for Rust crates and a licence report for npm packages, plus a hand-kept section for ported shaders and data files. It's copied into the image at `/usr/share/doc/tonality/` and shown in the app under *Settings → About → Credits*.
- Every ported file starts with its origin:

  ```wgsl
  // SPDX-License-Identifier: BSD-2-Clause
  // Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
  // Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
  // Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp @ <commit>
  ```

- The README's *Built on* section links each project.

**Enforcement in CI**, so nothing incompatible slips in:

- `cargo-deny` allows only Apache-2.0, MIT, MIT-0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, IJG and CC0-1.0, with CDDL-1.0 allowed for `libraw-sys` alone.
- An npm licence check applies the same allowlist to the web app.
- A script requires an `SPDX-License-Identifier` header on every file in `shaders/` and fails on GPL, LGPL or AGPL identifiers.
- Image builds attach an SBOM and provenance attestation, and label the image `org.opencontainers.image.licenses=Apache-2.0`.
- `CLAUDE.md` lists the allowed references and the projects not to copy from, so an implementing agent follows the same rules.

## 14. Decisions

| Question | Decision | What it changed |
|---|---|---|
| iOS at launch? | Yes — the primary platform | Shortcut entry in milestone 3; Safari is the design target; on-device parity check; magnetic detent instead of haptics |
| Managed or external library? | External, with a strict date layout; the internal library uses the same template | Resolution by capture date and filename; draft 1's hash index dropped; external sidecars never move; internal ones are made known to Immich with an admin key |
| Re-export? | Keep every version | Version numbers, `-vN` file names, `sc:Exports` history, identical re-exports return the existing version |
| Stack primary? | The edited JPEG | The newest JPEG export becomes primary; TIFF versions join without taking it |
| Crop, lens correction, local masks? | Yes, after V1 | V1 ships the hooks in §15 so each arrives without migrating stored edits |
| Admin API key for internal-library sidecars? | Yes, provided | `job.create`-only key as a Docker secret; batched Tonalité *Missing* runs; a warning if the deprecated endpoint disappears |
| Publish? | Yes — Docker image on GitHub, permissive licence, reuse and credit existing code | Apache-2.0; one image for api and worker; vkdt, LibRaw, `xmp_toolkit` and others reused with notices; GPL and LGPL sources excluded and checked in CI |
| Immich version? | 3.1.0 | API calls taken from its source: hex checksum search, no `deviceAssetId` on upload, primary-based stack merging, the `sc:Sidecar` wrapper, internal-library sidecar discovery |

**Confirmed:**

- The Immich iOS app shares the original asset, pulled from the server — original bytes, original name, readable Date Taken.
- *Generate Hash* handles the largest RAW from the share sheet, and matches `sha1sum` on the server.
- Folder month names are English (`09.September`).
- Immich 3.1.0 API behaviour, from its source: checksum search, upload fields and duplicates, stack merging, sidecar discovery and writes.

**Still open:** nothing blocks implementation.

## 15. After V1: lens correction, crop, local masks

**Order.** Lens correction first, then crop and straighten, then masks. Lens correction redefines the image's geometry, and crop rectangles and mask shapes are stored in that geometry. Shipping it first means no stored crop or mask ever has to be migrated.

| Feature | Preview (phone) | Export (server) | Stored as |
|---|---|---|---|
| Lens correction — distortion, lateral CA, vignetting | A lens pass over the proxy, run when a lens setting changes: bicubic remap per channel and a vignetting gain, into the texture develop reads | Same WGSL, after denoise and before develop | `sc:Lens` — profile, per-correction amounts |
| Crop, straighten, keystone, turns | A projective map in the view pass; the histogram counts the output's pixels through it | The warp pass after develop, before resampling to `longEdge` | `sc:Geometry` — turns, mirror, angle, keystone, aspect, and the crop in the straightened plane |
| Mask layers — models' masks, brush (gradients and sky still to come) | Second bind group in the develop pass: each module's inputs blend by mask weight | Same shaders at full resolution | `sc:Masks` — the mask's name, strokes, and adjustments named like the global ones |

**Lens correction.** Profiles come from the file when it carries one — DNG opcodes (iPhone ProRAW and Lightroom's DNGs), Sony's and Fujifilm's own tables, each verified as the build log describes — otherwise from the lensfun database, matched on the lens ExifTool identifies. The models are reimplemented from lensfun's documentation, and the database (CC BY-SA 3.0) is downloaded on first use, not shipped (§12). Absent `sc:Lens` means off, so photos edited in V1 render unchanged; new edits default to on.

**Defringe.** Lateral CA is the lens profile's job; what it leaves is longitudinal CA — the lens focusing blue-violet and green at a different distance from the rest, so a high-contrast edge in front of or behind the focal plane carries a purple or green rim. No profile models it, because it depends on the focus distance and the edge's own defocus. Defringe (`EditParams.defringe`, Lens → Defringe) takes the colour out of such rims and only such rims:

- A pixel is a candidate when its OKLab hue falls in the band's range (purple 280°–345°, green 120°–165° by default, each editable; 10° soft edges) — hue in a perceptual space, so the band matches what the eye calls purple at every lightness.
- It is a fringe only near an edge: the largest log-luminance range along x and along y within `FRINGE_REACH` (0.08 % of the frame's long edge, ≈ 5 px on a 24 MP frame — the width longitudinal CA has at ordinary apertures) must exceed `FRINGE_EDGE_STOPS` (a smoothstep from 0.7 to 1.5 stops). A purple flower or a green shirt has no such contrast within that reach across most of its area, so it keeps its colour; its outline against a much brighter or darker background is what defringe can touch.
- The fix moves the colour toward a neutral of the same luminance by `amount × band × edge`, in the working space, and returns it to camera RGB: the pass (`client/defringe.wgsl`) runs as a compute pre-pass over develop's input — the lens-corrected proxy on the phone, the full-resolution frame on the worker, the reach measured against the whole frame when a tile renders — so everything downstream sees a picture without the rims, and develop keeps its sampled-texture budget.
- Parity: the `defringe` case (ΔE 0); `web/scripts/defringe-smoke.mjs` checks the editor and the worker end to end.

**3D LUTs.** A creative LUT is a table from display-encoded colour to display-encoded colour, built in one particular space; the `.cube` file (Adobe's Cube LUT Specification 1.0, which Resolve and most grading tools write) doesn't say which. So the edit does: `EditParams.lut` names the table, its amount and the space it was built for — sRGB (photo tools; the default), Rec.709 with BT.1886's γ 2.4 (video tools) or Display P3. Film → LUT holds the controls.

- **Where it applies:** last, over develop's display-linear output (`client/look.wgsl`, a compute pass after develop in the engine and the browser alike), so everything the LUT's maker saw is upstream of it. The colour goes into the LUT's primaries, is held to that gamut — as the tool that built the table held it — encoded, normalised to the file's `DOMAIN_MIN`/`DOMAIN_MAX`, and looked up by tetrahedral interpolation (Kasson, Nin, Plouffe and Hafner, 1995), which keeps greys on the table's own greys where trilinear drifts.
- **Amount** mixes in the LUT's encoding, as a grading tool's opacity does. What the gamut held back is returned in proportion to what the LUT leaves, so 0 % is the picture exactly, out-of-gamut colour included.
- **Storage:** uploaded files live on the api, in `<state>/luts/`, named by the first 16 hex digits of their SHA-256: an edit names the very table it was made with, and the same file uploaded twice is one LUT. The api hands each to the worker on upload and on every start (`PUT /v1/luts/{id}`, kept in the worker's cache), and serves the browser the parsed table (`GET /api/luts/{id}`, immutable). An edit naming a LUT the server doesn't have renders without it in the editor, with a warning, and its export fails, saying which LUT is missing, rather than leaving the look out quietly. 1D LUTs, and 3D tables over 129³, are refused at upload.
- **Checks:** `tonality_color::lut::sample` is the CPU reference; the engine test holds the GPU pass to it within f16 rounding, at full amount, half, and none. The parity case `look` (a Rec.709 LUT over a P3 display) is ΔE 0. `web/scripts/lut-smoke.mjs` uploads a red↔blue swap and checks the editor, the worker, Amount 0 and None.
- **Still to come:** LUTs for log footage (LogC, S-Log3), which would take scene-linear light in place of the tone map, not follow it.

**Soft proofing.** How the picture will look printed through an output profile, and which of its colours the print can't hold — a view, never part of the edit or the export. Proof beside the photo's toggles opens it: a printer profile (one of the server's, or an `.icc` uploaded now), the intent into it (perceptual, relative colorimetric, saturation), black point compensation, Paper and ink, and the gamut warning.

- **One chain, one table.** The api composes display → print → display with LittleCMS (`crates/api/src/proof.rs`): the editor's own display space (sRGB or Display P3) into the profile by the chosen intent, with black point compensation if asked, and back relative colorimetric — or absolute, for Paper and ink, so the paper's white and the ink's black show as themselves. The result is one 33³ table over the display's encoded colour (`GET /api/proofs/{id}/table`), applied by the LUT pass after develop and the edit's own LUT (`client/look.wgsl`, `lut::proof_uniform`). No knowledge of the viewer's monitor is needed: the proof is shown in the space the editor already renders.
- **The gamut warning comes from the same chain.** LittleCMS's gamut check, run twice with different alarm colours so a node that comes back as the alarm both times is out; its verdict is the table's alpha, so the warning and the proof beside it cannot disagree (the failure documented for a parallel GPU path). Out of gamut is colorimetric — whether the print can match the colour at all, before any intent decides what to do with it — so a display black deeper than the ink's is out, and a dark photo through a newsprint-like profile is mostly grey. Warned colours show as mid grey (red and blue stay the clipping warnings').
- **Why LittleCMS:** it is the reference implementation of ICC transforms, intents and black point compensation (MIT, compiled in through `lcms2-sys`). moxcms, pure Rust, was tried first: it has no black point compensation, treats absolute colorimetric as relative, and mis-transformed one of the two CMYK profiles tested.
- **Profiles** are uploaded like LUTs and kept in `<state>/proofs/` under their SHA-256's first 16 hex digits. Real printer profiles are licensed, so none is in the repository: the tests build a small-gamut output profile with LittleCMS itself, and `a_real_profile` (ignored; `TONALITY_PROOF_ICC=…`) and `web/scripts/proof-smoke.mjs` run one from disk.
- **Not yet:** the fallback preview without WebGPU shows no proof; ink limits and the output sharpening a print wants are a print module's, not a proof's.

**Presets, copy and paste, sync.** "Apply this to the other 200 frames" is the gap that bites after a shoot, so a look travels three ways, all built on one definition of what a section carries: `PICKS` in `web/src/lib/state/edit-view.ts`, the History tool's "use its …" sections. A control added to a section travels with copies and presets without either changing.

- **Copy and paste** (History → Look): Copy… chooses the sections — the look's by default (white balance, light, film, curve, colour, detail; lens correction, crop and masks belong to their own photo) — and remembers the choice; Paste takes them into this photo as one undoable change. The clipboard is the browser's (`look-clipboard.ts`).
- **Presets** (History → Presets): named sets of sections and their values, kept per person on the server (`tonality_api::presets`, `GET/POST /api/presets`, `DELETE /api/presets/{id}`). Only the chosen sections' values are stored, taken onto a fresh photo's edit, so a preset carries nothing else of the photo it was made from. Export writes a `.sidecar-preset.json` file (`format`, `version`, `name`, `sections`, `edit`) and Import reads one, keeping the sections this build knows: presets are a distribution channel as much as a convenience.
- **Sync across a selection** (home page → Select): the copied look or a preset applied to every photo chosen, each saved through the same `PUT /api/assets/{key}/edit` the editor uses, on top of its own head, so every photo's history shows the change and can step back from it. A photo whose sidecar is read-only or whose folder can't take one is reported, not skipped silently (`batch.ts`). Light keeps each photo's own rendering references (`baselineEv`, `whiteZeroEv`), as the History tool's pick does. Masks re-derive per photo from their names, so a pasted subject mask is that photo's subject.
- Checked end to end by `web/scripts/presets-smoke.mjs`: copy, paste, a preset saved, applied to a selection of two and in the editor, exported and imported.

**Snapshots.** Named states of one photo's edit, for A/B while editing. A snapshot is a labelled version in the photo's history (`sc:History`), which already keeps every version and never folds a labelled one into a later checkpoint or prunes it — so snapshots are in the sidecar, travel with the photo, and need nothing new on the server. History → Take snapshot saves the edit now and names the version that leaves current (`EditSession.snapshot`); each snapshot can be opened again or set beside the edit.

- **Split view** (Split beside Loupe, or a snapshot's *Side by side*): the compared version — as shot until one is chosen — left of a line, the edit right of it, framed alike by the edit's crop so the two meet. The compared side is developed into a texture of its own (`DevelopPass.renderInto`) only when what it shows changes; the view pass draws the two with scissor rectangles either side of a hairline (`ViewPass.render`'s `split`). The line drags, and moves with the arrow keys. The camera's pane and the split both take half the canvas, so turning one on turns the other off.
- Checked by `web/scripts/snapshots-smoke.mjs`: two snapshots at ±1 EV, each band of the split matched against renders of each, before and after the line is dragged.
- Virtual copies — a second entry sharing one RAW — are the other half of this item and come separately.

**Virtual copies** (module `copies`; docs/MODULES.md). A second entry for one photo — two deliverable looks from one file — with its own edit, history and exports. A copy is another head in the photo's own history (`tonality_xmp::VirtualCopy` in `sc:History.copies`): it starts at any version, its saves move only its head, and its versions are nodes of the same tree, so the History tool shows where it branched. Nothing is written beside the photo but its one sidecar, and `sc:Edit` — the photo's own edit, which other programs read — never changes for a copy.

- **Keys.** A copy's key is the photo's and `~c` with six hex digits. The edit routes (`…/edit`, `…/history`, checkout, labels, thumbnails, exports) take it as they take the photo's own; everything about the file itself — proxy, masks, metadata, the loupe and previews — stays keyed on the photo's, so a copy costs no decode, cache or mask of its own. Any other `~` suffix is not a key.
- **Saving** goes through `SidecarDoc::commit_to`: `History::with_copy` swaps the copy's head into place for the commit, the photo's own head waiting in the copy's slot, so pruning sees every head while it runs and never squashes one.
- **Editor.** History → Virtual copies lists the photo and its copies; New virtual copy saves what is on screen and starts the copy from that version; a copy can be renamed or removed (its versions stay in the tree). The editor names the copy it shows; moving between entries reloads the page, which is built around one key.
- **Recent** lists a copy under its own name and key, with a thumbnail of its own edit. **Exports** of a copy render its edit and carry its name: `IMG_1234-mono-v3.jpg`.
- **Without the module** the sidecar keeps every copy (the xmp crate reads and writes them in every build, and the photo's own saves keep them: `a_photos_copies_are_kept_by_its_own_saves`), but no `~` key opens, Recent leaves a copy's entry out, and the editor shows no Virtual copies.
- Checked by `copies-smoke.mjs` and the xmp tests (`a_virtual_copy_saves_beside_the_photo`, `pruning_keeps_a_virtual_copys_head`).

**Colour ranges.** A mask layer that selects by colour (`mask` = `color`, `MaskAdjustment.color`; Capture One's colour editor and Skin Tone tool are the reference): a hue sector — centre and width — with a saturation band and a soft edge, optionally only within a model mask (On skin, which is the skin preset: a range of skin hues times the skin mask, so wood and sand of the same hue are left alone). Every layer adjustment then works through it — exposure, contrast, white balance, the mixer, a curve, strokes and edges.

- **Colour as the edit sees it.** Camera RGB through the edit's own white balance and camera matrix, then OKLab (`tonality_color::color_range`): hue is perceptual, and saturation is OKLab chroma over lightness, which a change of exposure leaves alone — a face selected stays selected when it is brightened. Pixels below about 0.8 % linear (hue there is noise) and clipped pixels (no colour left) are not selected. The selection follows the white balance: change it and the range is judged again.
- **One function, both sides.** The worker (`Worker::color_selection`, beside the model masks it would otherwise load) and the browser (`$lib/color-range`, through wasm's `sc_color_select`) run the same Rust on the same input — the proxy at 1,024 px and the model mask — so the selection is the same where the picture is developed. It is a mask, so it then goes through the same composite, lens correction and edge as any other layer.
- **Uniformity** (`ColorRange.uniformity_hue`, `uniformity_saturation`, Masks → Uniformity): after the mixer, each colour range pulls the hue — the short way round — and the saturation (OKLab chroma over lightness) of what it selected toward its centre (its hue; the middle of its saturation band), by the pull times the layer's weight (`mask_uniformity`, `MaskLayer.uniformity`, which grows the mask uniform to 1,696 bytes). Lightness is kept, so evening out redness doesn't move brightness. Lightness uniformity — smoothing blotches of light and dark — is a local operation, not a per-pixel one, and is still to come, as is an eyedropper that centres the range on a tapped patch. Checked: `uniformity_pulls_hue_and_saturation_to_the_centre` (four patches from 7° to 83° all to 45.0° ± 0.03, their saturations together, lightness kept to 0.0001) and parity case `uniformity` (ΔE ≤ 0.002 mean; it moves 46,101 of the fixture's 131,072 pixels).
- Checked by `color_range` tests (OKLab hues of the primaries, skin selected at two exposures and sky, grey, black and clipped not, a sector across 0°) and `web/scripts/color-range-smoke.mjs`: with the layer's exposure raised, 91 % of what brightens was a warm hue under the default range and 99–100 % was blue once moved to 240°, in the canvas and the worker's preview alike.

**Hair-accurate edges.** The part masks — hair, skin, face and body skin, clothes — come from MediaPipe's 256² model: right about *what* is hair, blocky about *where* it ends. The worker now serves them refined against the photo (`tonality_color::mask_refine`, used by `Worker::mask` and so by every layer, overlay and colour range's On skin, in the browser and on export alike): joint bilateral upsampling (Kopf et al. 2007) to the proxy at 1,024 px, its taps the coarse texels themselves, weighted by distance in texels and by the photo's OKLab colour difference at their centres (σ = 0.04) — colour rather than luminance, because hair against a sky of the same brightness differs in colour. The guide is the photo as shot, so a refined mask depends on the photo alone and is made once and kept beside the model's (`<name>-refined.png`). BiRefNet's subject mask is already 1,024² and is served as it was. Measured with `tonality-dev maskedge` (the photo's luminance gradient along the mask's half-way contour; higher is an edge sitting on the photo's): skin 0.975 → 1.100, clothes 1.197 → 1.281 on a portrait; hair 2.313 → 2.336 and 2.316 → 2.496 on two others. Better on every mask measured and never worse, but modestly: the model's soft transitions stay soft (the share of the mask in transition doesn't drop), since that softness is the model's own uncertainty. A matting model would be the next step if pictures ask for crisper strands.

**3D LUTs** (module `luts`; docs/MODULES.md). A creative LUT is a table from display-encoded colour to display-encoded colour, built in one particular space; the `.cube` file (Adobe's Cube LUT Specification 1.0, which Resolve and most grading tools write) doesn't say which. So the edit does: `EditParams.lut` names the table, its amount and the space it was built for — sRGB (photo tools; the default), Rec.709 with BT.1886's γ 2.4 (video tools) or Display P3. Colour → LUT holds the controls.

- **Where it applies:** last, over develop's display-linear output (`client/look.wgsl`, a compute pass after develop in the engine and the browser alike), so everything the LUT's maker saw is upstream of it. The colour goes into the LUT's primaries, is held to that gamut — as the tool that built the table held it — encoded, normalised to the file's `DOMAIN_MIN`/`DOMAIN_MAX`, and looked up by tetrahedral interpolation (Kasson, Nin, Plouffe and Hafner, 1995), which keeps greys on the table's own greys where trilinear drifts.
- **Amount** mixes in the LUT's encoding, as a grading tool's opacity does. What the gamut held back is returned in proportion to what the LUT leaves, so 0 % is the picture exactly, out-of-gamut colour included.
- **Storage:** uploaded files live on the api, in `<state>/luts/`, named by the first 16 hex digits of their SHA-256: an edit names the very table it was made with, and the same file uploaded twice is one LUT. The api hands each to the worker on upload and on every start (`PUT /v1/luts/{id}`, kept in the worker's cache), and serves the browser the parsed table (`GET /api/luts/{id}`, immutable). An edit naming a LUT the server doesn't have renders without it in the editor, with a warning, and its export fails, saying which LUT is missing, rather than leaving the look out quietly. 1D LUTs, and 3D tables over 129³, are refused at upload.
- **Without the module** the edit keeps `lut` through every save and renders without it, editor and export alike; the editor shows no LUT section.
- **Checks:** `tonality_color::lut::sample` is the CPU reference; the engine test holds the GPU pass to it within f16 rounding, at full amount, half, and none. The parity case `look` (a Rec.709 LUT over a P3 display, full build) is ΔE 0. `web/scripts/lut-smoke.mjs` uploads a red↔blue swap and checks the editor, the worker, Amount 0 and None.
- **Still to come:** LUTs for log footage (LogC, S-Log3), which would take scene-linear light in place of the tone map, not follow it.

**Multi-frame merges** (module `merge`; docs/MODULES.md). Aligning frames, HDR merge of raw brackets, panoramas, HDRIs and focus stacks, in `crates/merge` (`tonality_merge`), each written as a linear DNG the core opens like any other (`crates/raw/src/linear_dng.rs`), or as OpenEXR / Radiance for an HDRI. They are tools for now — `tonality-dev align | hdr | pano | hdri | stack`, built with the devtools' `merge` feature — and the editor has no merge yet. The method of each, from the papers, is in [research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md); how each was built and checked is in history/BUILD-LOG.md ("Aligning frames", "HDR merge", "Panoramas", "HDRIs", "Focus stacking").

- **Tested end to end:** alignment and the panorama, on the library's D3 panorama (2024-08-16, LSP_1020–1023): LSP_1020 is left out (10 of 54 matches agree), the other three stitch to 6,864 × 4,144, and the core develops the DNG. HDR merge on a real bracket was checked in the full build (a 9-frame ZV-1 bracket); in the core only by its synthetic tests.
- **Never tested end to end** (no data from the owner): an HDRI from a 360° set, and a focus stack. Both rest on their unit tests (synthetic rigs and stacks, the EXR and RGBE writers' round trips).

**Soft proofing** (module `proof`; docs/MODULES.md). How the picture will look printed through an output profile, and which of its colours the print can't hold — a view, never part of the edit or the export. Proof beside the photo's toggles opens it: a printer profile (one of the server's, or an `.icc` uploaded now), the intent into it (perceptual, relative colorimetric, saturation), black point compensation, Paper and ink, and the gamut warning.

- **One chain, one table.** The api composes display → print → display with LittleCMS (`crates/api/src/proof.rs`): the editor's own display space (sRGB or Display P3) into the profile by the chosen intent, with black point compensation if asked, and back relative colorimetric — or absolute, for Paper and ink, so the paper's white and the ink's black show as themselves. The result is one 33³ table over the display's encoded colour (`GET /api/proofs/{id}/table`), applied by the LUT pass after develop and the edit's own LUT (`client/look.wgsl`, `lut::proof_uniform`). No knowledge of the viewer's monitor is needed: the proof is shown in the space the editor already renders.
- **The gamut warning comes from the same chain.** LittleCMS's gamut check, run twice with different alarm colours so a node that comes back as the alarm both times is out; its verdict is the table's alpha, so the warning and the proof beside it cannot disagree (the failure documented for a parallel GPU path). Out of gamut is colorimetric — whether the print can match the colour at all, before any intent decides what to do with it — so a display black deeper than the ink's is out, and a dark photo through a newsprint-like profile is mostly grey. Warned colours show as mid grey (red and blue stay the clipping warnings').
- **Why LittleCMS:** it is the reference implementation of ICC transforms, intents and black point compensation (MIT, compiled in through `lcms2-sys`). moxcms, pure Rust, was tried first: it has no black point compensation, treats absolute colorimetric as relative, and mis-transformed one of the two CMYK profiles tested.
- **Profiles** are uploaded like LUTs and kept in `<state>/proofs/` under their SHA-256's first 16 hex digits. Real printer profiles are licensed, so none is in the repository: the tests build a small-gamut output profile with LittleCMS itself, and `a_real_profile` (ignored; `TONALITY_PROOF_ICC=…`) and `web/scripts/proof-smoke.mjs` run one from disk.
- **Without the module** there is no Proof button and no `/api/proofs`; nothing in an edit names a proof, so nothing else changes.
- **Not yet:** the fallback preview without WebGPU shows no proof; ink limits and the output sharpening a print wants are a print module's, not a proof's.

**Masks.**

- Weights: gradients (still to come) are analytic in the shader. Brush strokes — normalized points, radius, feather, flow — are rasterized by shared WGSL render passes into `r8unorm` masks, at proxy size on the phone and up to 4,096 px on the server (see the build log).
- Model masks (module `masks`: subject, skin, hair, clothes, depth and sky) run on the worker's GPU through `tonality-ml`, a program of its own the worker starts for a task. The packer gives a layer on one its weight only where the caller provides the masks (`Provided::model_masks`): the core never does, and without the module an edit with one is not rendered (§4, "What an edit needs"). A layer's `range` keeps a band of its mask's values — on depth, a band of distance. The sidecar stores only the mask's name; the raster lives in `/cache` and is recomputed if the cache is gone, so nothing binary lands beside the RAW. See the build log.
- Depth effects (module `depth`, which needs `masks`: `EditParams.lensBlur` and `haze`, Processing → Depth): lens blur and haze by distance, a pass between the lens pass and develop on camera-native linear light, so a blurred highlight spreads as the light it is and haze is light in the scene before white balance sees it (`shaders/depth/effects.wgsl` and four `client/depth_*.wgsl` entries, the same WGSL in the browser and the worker; uniform packed by `tonality_color::depth::pack`, 64 bytes). *Haze*: transmittance `t = exp(−τ·(1 − nearness))`, τ up to 3 at ±100; adding mixes toward the airlight, removing inverts that with t floored at 0.2. The airlight is the mean camera RGB of the farthest 3 % of the photo, estimated by the worker with the depth mask. *Lens blur*: the circle of confusion is linear in the difference in nearness from the focus (the model gives inverse depth, which a thin lens's blur follows), minus half the depth of field, up to 2.5 % of the long edge; gathered at a scale where the largest disc is ≤ 16 texels (a 160-sample golden-angle gather, composed at full resolution). A sample counts if its own disc reaches the texel, a farther one only as far as the texel's own disc, so a sharp subject doesn't take in the blurred background behind it while a nearer blurred one spreads over what is behind it; samples weigh by the inverse of their disc's area, so a bright point becomes a bright disc. The depth map's edges are the photo's: the model's 518² map is upsampled against the photo (joint bilateral upsampling, Kopf et al. 2007, from the paper; `client/depth_refine.wgsl`), once per photo, capped at 2,048 on the long edge. A loupe tile is developed with the blur's reach of margin and matches the whole (engine test). Tap to focus reads the depth mask under the tap. Both fields are left out when off; an edit with either needs the module, the depth model with it, and is not rendered without (§4, "What an edit needs"). Checked in the browser with `web/scripts/depth-edges.mjs`.
- Blending: `ev = global.ev + Σ wₖ · maskₖ.ev`, and likewise for WB multipliers, contrast, saturation and mixer values; the tone map's parameters blend toward the layer's, and each layer's curve applies after the global one by its weight. Up to 8 layers per photo, in a fixed-size uniform array.
- Display: the selected mask shows as desaturation outside it, which keeps red and blue reserved for clipping.

**Hooks that ship in V1** so all three arrive without migrations:

1. The view pass already applies a `geometry` matrix; crop and straighten compose into it.
2. Develop modules take values as arguments and never read the uniform buffer directly.
3. Loupe coordinates are normalized to the oriented image, not proxy pixels.
4. The XMP writer preserves unknown `sc:` elements, and a newer `ProcessVersion` opens read-only.
5. `EditParams` treats `lens`, `crop` and `masks` as optional, with absent meaning off.
