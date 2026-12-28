# Architecture — a map for working on Tonalité

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

This page says *where* things are; [`DESIGN.md`](DESIGN.md), the specification, says *why*. Read it before your
first change, whether you are a person or an agent picking the work up cold.

## The one rule

Every develop module is written once, in WGSL under `shaders/`, and runs both in the browser (WebGPU) and on the
machine (wgpu, on Vulkan, Metal or Direct3D 12). What the browser previews is what the export renders, and the
parity tests hold the two to a mean ΔE2000 of 0.5 at most. Anything that changes pixels changes both sides at once;
otherwise it's a bug.

## Crates

```
tonality (the binary: `tonality serve`, or `tonality` alone; the web app optionally compiled in, `embed-web`)
├── tonality-api      HTTP: folders and /open, assets, the XMP writer, history, presets, exports + SSE
│   ├── tonality-xmp      sc:Sidecar inside XMP, the edit history tree
│   └── tonality-color
└── tonality-worker   decode, proxies, loupe, preview, export, colour-range masks; on a loopback port
    ├── tonality-engine   wgpu device and passes: ingest, develop, detail, lens, warp, brush, focus, haze, retouch
    ├── tonality-raw      LibRaw wrapper (tonality-libraw-sys), JPEG/PNG/TIFF/HEIC, linear DNGs, lens tables
    ├── tonality-xmp
    └── tonality-color

tonality-color        the hub: EditParams, white balance, camera matrices and DNG profiles (and `dng`, the TIFF walk
                     that reads a DNG's own tags, for the worker and the browser), curve LUTs, lens model,
                     geometry and Upright, spectra for black and white, clip levels (`levels`), auto, and
                     `pack()` (`params/pack.rs`) — EditParams → the develop uniform. Also compiled to wasm
                     (tonality-color-wasm) so the browser packs uniforms with the same code.
tonality-shaders      embeds shaders/ and composes `//! requires:`; its binary writes the browser's WGSL
tonality-uniform      `#[derive(Uniform)]` (tonality-uniform-derive): a uniform struct's WGSL, written from Rust
                     into shaders/uniforms/; used by tonality-color and tonality-engine
tonality-capture-shaders  the phone's WGSL beside Tonalité's, and the iPhone's Metal from both: `tonality-capture-msl`
                     translates each kernel with naga (as wgpu does) into the phone's `MetalKernels/Kernels` — the
                     camera's sixty (unpacking, the ingest and its reductions, HLG output, monitor, mosaic, half size, grey map)
                     and the photo develop, `client/develop.wgsl`'s compute entry `cs` (the fragment entry `fs` is
                     the browser's and the server's; one `develop` function serves both) — with `kernels.json`, the
                     table the Swift runner reads (function, workgroup size, each binding's kind, group and Metal
                     slot, each uniform struct's layout), and `DevelopUniforms.swift`, the develop's uniform structs
                     for Swift to fill, read from the WGSL that `#[derive(Uniform)]` generated. The phone's
                     `dev/sync-kernels` runs it, and moves the Swift file into a target of its own,
                     `Sources/DevelopUniforms/`; `committed_msl_is_current` checks the phone's copy when
                     `TONALITY_IOS_KERNELS` names the kernels folder, looking for the Swift file in both places
                     (`committed_paths`). Nothing here writes MSL by hand (docs/VIDEO.md, "A take's
                     develop"; the engine's `DevelopPass::render_kernel` runs the same kernel under wgpu, and a test
                     holds its picture to the fragment pass's)
tonality-template     Immich's storage template (module `immich` only): the folder for a capture date, an original
                     found by date and name; used by tonality-api's resolver and the editing folder
tonality-devtools     tonality-dev: parity fixtures, ingest/develop of one file, levels, lens and profile checks,
                     stock checks (module `film`), and the merges (feature `merge`)
tonality-merge        aligning frames, HDR merge, panoramas, HDRIs, focus stacks, a burst merged on the mosaic, and a
                     panorama as Tonalité for iPhone packages it (`package`, `pano::Priors`, and `places` for its
                     frames that hold no corner; `stitch`, the phone's own merge written again and held to the
                     phone's `contract/phone/panorama-merge.json`, with the editor's ingest and DNG writer behind
                     the feature `editor`); tools only, through tonality-dev
tonality-camfit       measures each camera's own rendering from the JPEGs inside its RAW files (a study tool)

tonality-ml           the models program (module `masks`): the GPU device, the socket protocol, preprocessing,
│                    which model does each task; the worker starts it when a task needs it (below)
├── tonality-ml-birefnet, -depth, -multiclass, -yunet   each a model's generated graph (crates/ml-models/)
├── tonality-ml-da3, -vitmatte, -hr, -small, -sam21   the add-ons' graphs (depth-da3, matte-vitmatte, subject-hr,
│                    subject-small, segment-sam21: its encoder and decoder), each generated by its own build on the
│                    server that asks for it; a stub otherwise
└── tonality-ml-probe  any ONNX graphs in a folder, as burn code: the conversion's tests, and trying a new model
```

### Machine learning

`tonality-ml` is the ML core: one program that runs every model Tonalité supports, with what all of them share. That
is the GPU device and its kernel cache, the socket protocol, resizing and normalisation, loading the weights, and
the exit when idle.

Each model's graph, generated by burn-onnx, is a crate of its own in `crates/ml-models/`, so it compiles once and
stays cached. A change to the ML core then recompiles the core alone: 3.5 s in release, against minutes when
BiRefNet's graph was part of it. The shipped models' graphs are committed, and `dev/ml-models` regenerates them. An
add-on's crate (`addons/`; `docs/MODULES.md`, "Add-ons") generates its graph in its own build, from the ONNX file
its recipe exports, and `tonality-ml` takes it in through a feature, so a server builds only the add-ons it asked
for. The gates check the ML crates in a step of their own (`--exclude 'tonality-ml*'`, then `-p 'tonality-ml*'`).

`tonality-color` feeds most crates, so a change there rebuilds most of the workspace: about 2 s under
`./dev/serve`'s profile, and 20 s in release. What the core leaves out, and where it lives in the original, is in
[`MODULES.md`](MODULES.md).

## Requests

```
browser ──/api/folders/{root}/open or /open?path=…──▶ api: admit (inside a root) → 303 /edit/{assetKey}
browser ──/api/assets/{key}/meta, proxy, focus──▶ api ──/v1/…──▶ worker (decode once, cache in the cache dir)
browser: develop.wgsl on the proxy, every slider move; view.wgsl draws it; histogram.wgsl counts it
browser ──PUT …/edit {edit, base, checkpoint, session}──▶ api → tonality-xmp → <original>.xmp (history node)
browser ──POST /api/exports──▶ api ──/v1/render──▶ worker (full res, same WGSL) → outbox → download
no WebGPU: POST …/preview → worker develops the proxy with the same shaders → JPEG, placed and zoomed in the page;
           zoomed in, POST …/preview {region} → the part on screen, at the size it is shown;
           the eyedroppers and Measure, POST …/sample → read from the proxy WebGPU would have;
           a heal's source, POST …/spot-source → chosen there as the browser chooses it;
           Upright, POST …/upright → that proxy developed, its lines found and solved by the browser's own code;
           a proxy of a new size (zoom, crop) → made from the photo's full-resolution session, not the file;
           before and after on a ProRAW → both sides from the edit's decode, one session (GET …/sessions counts)
```

Per pixel, in order: decode and ingest (the worker, or the browser for a photo on the device) → detail (the worker;
noise reduction also in the browser) → lens pass → develop (white balance, exposure, camera matrix, local contrast and dehaze, the light controls,
black and white, grain, tone map, masks, mixer, output) → warp (crop and straighten) → view. Masks are seeded,
ranged, painted and edged by the brush passes before develop samples them.

`assetKey` is the SHA-1 of the original's bytes. The edit lives in the XMP beside the original, which is found by
*path*: `DSC_1234.NEF.xmp`, then `DSC_1234.xmp`.

## Where to change things

| To change… | Look in |
|---|---|
| A develop control (slider) | the checklist below |
| What a develop stage does to pixels | `shaders/develop/*.wgsl`, called from `shaders/client/develop.wgsl` |
| Decode, demosaic, highlight reconstruction, the clip level | `crates/raw`, `shaders/ingest/`, `crates/engine/src/ingest.rs`, `crates/color/src/levels.rs` — **and** `web/src/lib/gpu/{ingest,levels}.ts`, their ports for developing on the device: change both, then `web/scripts/levels-check.mjs` and `web/scripts/raw-parity.mjs` |
| Sharpening, noise reduction | `shaders/detail/`, `crates/engine/src/detail.rs` (the server: loupe, export); noise reduction over the browser's preview, `web/src/lib/gpu/denoise.ts` |
| Crop, straighten, keystone | `crates/color/src/geometry.rs`, `shaders/server/warp.wgsl`, `web/src/lib/ui/CropOverlay.svelte` |
| Lens correction | `crates/color/src/lens.rs`, `crates/raw/src/{lens,lensfun}.rs`, `shaders/lens/` |
| What an edit takes to render, for the phone (lens correction as DNG opcodes, the files it names, `needs`) | `crates/api/src/edit_info.rs`, `crates/color/src/lens_opcodes.rs`; [`DEVICES.md`](DEVICES.md), "What an edit needs to render" |
| Masks | `shaders/develop/masks.wgsl`, `crates/worker/src/masks.rs` (colour range), `web/src/lib/masks.ts` |
| Model masks (module `masks`): subject, skin, hair, clothes, depth, sky | `crates/ml` (`tonality-ml`, its own program; weights by `dev/ml-models`), `crates/worker/src/{ml,models,model_masks}.rs`, `crates/color/src/mask_refine.rs`, `crates/engine/src/sky.rs`, `crates/api/src/masks.rs`, `web/src/lib/modules/masks/` |
| Channels: each fed by another or turned off, over a background | `crates/color/src/channels.rs`, `shaders/develop/channels.wgsl`, `shaders/client/channels.wgsl`, `crates/worker/src/{export,overlays}.rs` (transparency), `web/src/lib/ui/sections/ChannelsSection.svelte`, `web/src/lib/state/channels.ts` |
| Depth effects (module `depth`): lens blur and haze by distance | `crates/color/src/depth.rs`, `crates/engine/src/depth.rs`, `shaders/depth/effects.wgsl`, `shaders/client/depth_{down,gather,refine,compose}.wgsl`, `crates/worker/src/depth.rs`, `web/src/lib/modules/depth/` |
| A mask's range, strokes and edge | `shaders/client/{brush_composite,brush,mask_edge}.wgsl`, `crates/engine/src/brush.rs`, `web/src/lib/gpu/brush.ts` |
| Black and white: spectra, film types, filters | `crates/color/src/spectral.rs` (+ `spectral_data.rs`), `shaders/develop/mono.wgsl` |
| The light controls (Highlights, Shadows, Contrast; Highlights below 0 by region) | `shaders/develop/light.wgsl`, `light_uniform` in `crates/color/src/params/pack.rs`, `local_detail` in `shaders/develop/local.wgsl` |
| Grain | `Grain` in `crates/color/src/params.rs`, `shaders/develop/grain.wgsl`, the Black and white section |
| Film stocks as data, developers (module `film`) | `crates/color/src/{stock,developer}.rs`, `shaders/develop/{stock,developer}.wgsl`, `client/density_blur.wgsl`, `crates/{api,worker}/src/stocks.rs`, `web/src/lib/modules/film/`; [`STOCKS.md`](STOCKS.md), `tools/stocks/` |
| Colour film (module `film`): per-channel curves, halation, grain per dye layer, colour reversal stocks | `crates/color/src/slide.rs`, `Film` and `Grain.layered` in `params.rs`, `shaders/develop/{film,slide,grain}.wgsl`, the worker's profiles in `crates/worker/src/stocks.rs`, `web/src/lib/modules/film/{FilmRendering,LayeredGrain}.svelte` (handed to `MonoSection` as snippets) |
| Alternative processes (module `film`): cyanotype, tintype | `crates/color/src/process.rs`, `shaders/develop/process.wgsl`, the Print choice in `web/src/lib/modules/film/StockControls.svelte` |
| The camera's own rendering beside the edit | `crates/worker/src/camera.rs`, the toggle in `web/src/lib/editor/ViewControls.svelte` |
| What's stored in the sidecar | `crates/xmp` — it serializes `EditParams` generically, field names in PascalCase |
| Edit history and versions | `crates/xmp/src/history.rs`, `web/src/lib/ui/HistoryPanel.svelte` |
| Export and versions | `crates/api/src/export.rs`, `crates/worker/src/export.rs` |
| The event stream: a photo edit's new head (every build) or a timeline's (module `video-editor`) told to the other devices as it happens | `crates/api/src/events.rs` (`edit`, pushed from `write_sidecar` in `lib.rs`; `timeline`, from `video/timelines.rs`), `/api/capabilities` and `/api/device/capabilities` naming it (`events`), `web/src/lib/events.ts` (one `EventSource` for the page), `web/src/lib/state/edit-events.ts` (what the photo editor does with one); [`DEVICES.md`](DEVICES.md), "The event stream" |
| A rectangle of a photo developed as export develops the whole: the loupe's tile, and the export in tiles of a picture larger than a texture | `crates/worker/src/regions.rs`, `Reader::region` in `crates/raw/src/linear_dng.rs`, `RetouchPass::spot` in `crates/engine/src/retouch.rs` |
| The editor's tools: names, groups, order, module, glossary terms | `web/src/lib/editor/catalog.ts` (plain data: the app, the smoke scripts and the tests read it) |
| A tool's controls | `web/src/lib/tools/<id>/Panel.svelte`, which wires `web/src/lib/ui/sections/*` (and a module's components) to the editor; `web/src/lib/tools/registry.ts` loads them and filters by what the server offers |
| The editor's behaviour: develop, view, geometry, brush, pickers, gestures, keys | `web/src/lib/editor/editor.svelte.ts` (`createEditor`), with its pure parts beside it, each tested in `web/scripts/editor.test.mjs`: `viewport.ts`, `keys.ts`, `save-status.ts`, `retouch.ts`, `photo-info.ts` |
| The editor's layouts: a phone upright, on its side, a desktop | `web/src/lib/surfaces/` (`EditorSurface.svelte` chooses; `phone/`, `desktop/`), around one `web/src/lib/editor/PhotoView.svelte`; the route `web/src/routes/edit/[key]/+page.svelte` only creates the editor |
| The design kit: buttons, chips, tabs, sheets, ⓘ, help, More | `web/src/lib/ui/kit/` — each holds its own minimum target (44 on touch, 24+ with a mouse) |
| Loading, saving, drafts, undo, versions; the save status | `web/src/lib/state/edit-session.svelte.ts`; `web/src/lib/editor/save-status.ts`, `StatusLine.svelte` |
| The glossary: every term, its formulas, the code that computes it | `web/src/lib/glossary/entries.ts`, `mathml.json` (`npm run glossary`, Temml), the pages in `web/src/routes/help/glossary/`; `web/scripts/glossary.test.mjs` keeps it true |
| What a section offers History and a copied look | `web/src/lib/state/edit-view.ts` (`CONTROLS`, `PICKS`) |
| Each slider's range, which a saved edit is kept to | `crates/color/src/ranges.rs` (`RANGES`, `clamp`), generated into `web/src/lib/generated/edit/ranges.ts` and read by the sliders through `web/src/lib/state/ranges.ts`; the phone's copy `contract/server/edit-ranges.json` |
| Developing on the device: a proxy made in the browser from the device's copy of the original | `web/src/lib/local/` (`develop.ts`, `originals.ts`, the decoders); [`SERVERLESS.md`](SERVERLESS.md). Its colour model is LibRaw's matrices (`LibrawColor::camera_color`) with what a DNG's own tags add, its camera profile and the phone's stated gain, read by the server's parser in the colour wasm (`crates/color/src/dng.rs`, `sc_dng_color`, `ColorPacker.dngColor`) from the file's first megabyte and the few ranges it asks for |
| The web app compiled into the binary, the free port, `--open` | `crates/tonality/src/main.rs`; [`SERVERLESS.md`](SERVERLESS.md) |
| Which GPU the server uses, the software-renderer note | `Gpu::new_headless` in `crates/engine/src/lib.rs`, `capabilities` in `crates/worker/src/lib.rs`; [`PORTABILITY.md`](PORTABILITY.md) |
| File extensions the web app offers | `web/src/lib/formats.ts` — checked against `tonality_raw::formats::RAW_EXTENSIONS` by a test |

### Adding a develop control

The global Saturation slider (PR #4: one commit for the core, one for the UI) is the worked example. In order:

1. `crates/color/src/params.rs` — the field on `EditParams` (or a sub-struct), its default, and
   `#[serde(skip_serializing_if = …)]` at the default so existing edits keep their ETag. The model lives there;
   its packing is `crates/color/src/params/pack.rs`.
2. If the shader needs it: the `DevelopParams` (or `MaskParams`) field — use padding before growing the struct —
   set in `pack()` (`params/pack.rs`), then `npm run uniforms` in `web/` (part of `npm run generate`), which rewrites
   `shaders/uniforms/develop_params.wgsl` from the struct; commit it. The field's doc comment becomes its comment
   in the WGSL. The `uniforms` test fails while the file is stale, and checks every offset with naga. A
   `mat3x3f` field needs `#[uniform(wgsl = "mat3x3f")]`, since `[[f32; 4]; 3]` could also be an array of
   vectors. If the struct grows, change
   `DEVELOP_UNIFORM_BYTES` in `web/src/lib/color/pack.ts` too: the browser checks it against the wasm's
   `sc_develop_uniform_bytes` on load, and the engine takes its size from Rust.
3. The stage in `shaders/develop/` taking the value as an argument; only `shaders/client/develop.wgsl` reads
   the uniform. Results at the default must be bit-identical to before.
4. Tests: the packing scale in `params/pack.rs`, and that the field is omitted at its default in `params.rs`.
5. `npm run types` in `web/` (part of `npm run generate`) regenerates `web/src/lib/generated/` from the Rust
   types; commit the result — CI fails on drift. A field serde leaves out at its default also needs
   `#[cfg_attr(feature = "ts", ts(as = "Option<…>", optional))]`, so the TypeScript says it can be absent.
6. `web/src/lib/state/edit-view.ts` — a `CONTROLS` entry (history summaries) and the right `PICKS` section
   ("use its …" in History, and what a copied look carries).
7. The slider's range in `crates/color/src/ranges.rs` (`RANGES`, by the field's path in the saved edit): the server
   keeps a saved value to it (DESIGN.md §4, "Values kept to their range"), `npm run types` writes it into
   `web/src/lib/generated/edit/ranges.ts`, and `TONALITY_CONTRACT_WRITE=1` into the phone's
   `contract/server/edit-ranges.json` (tell the phone, PEER.md). The slider spreads its ends from there,
   `{...span('path')}` (`web/src/lib/state/ranges.ts`); `web/scripts/ranges.test.mjs` fails on a slider with numbers
   of its own.
8. The slider in its section component (`web/src/lib/ui/sections/`), changing the edit through
   `onchange((e) => { … })` — never by mutating `edit` directly; `term="…"` names its glossary entry, which
   `web/src/lib/glossary/entries.ts` must have (with the formula the code computes, `npm run glossary` after).
   A specialist control goes inside the section's `<More>`. A new tool is a line in
   `web/src/lib/editor/catalog.ts` (its group, its terms) and a `web/src/lib/tools/<id>/Panel.svelte`, listed in
   `registry.ts`; the editor, the smoke scripts and the tests take it from there. A new smoke script goes in
   `dev/release/smoke.tsv` (the release check).
9. Keep old edits rendering as they did: a new field defaults to "off" and leaves the pixels bit-identical
   (Defringe is the example). The core has one rendering and no migrations — an edit saved under an older
   `PROCESS_VERSION` keeps its values and renders as today's — so a change to what existing values mean is
   the owner's decision, and brings back a migration (the original's `crates/color/src/process.rs`).
10. A parity case if the stage is new (`crates/devtools/src/parity.rs`).

## Working on it

- **Build and test inside the dev container**: `./dev/run <command>`. `./dev/bootstrap` makes a fresh clone or
  worktree buildable (submodule, dev image, npm packages, generated WGSL and wasm).
- **Run it**: `./dev/serve` picks a free port from 8091 and prints the URL; `./dev/serve --web` adds Vite's dev
  server, so Svelte and TypeScript edits show as you save. Shader or `tonality-color` changes need
  `./dev/run bash -c 'cd web && npm run generate'` (a second or two), then a reload.
- **Worktrees are isolated**: each gets its own cargo target directory, server state and container
  (`tonality-serve-<worktree>`). sccache shares compiled dependencies between them.
- **Formatting is rustfmt's, not yours.** `rustfmt.toml` sets `max_width = 100`, rustfmt's own default, written out
  so it can't drift with a future toolchain. Run `cargo fmt --all` before you push; CI checks it.
  - *Why so narrow:* git works line by line. Two branches that touch *different* arguments of one wide call collide
    in the same hunk, whereas at 100 those arguments sit on their own lines and merge cleanly. With a stack of
    branches that each merge `main` back down, that is the difference between a conflict and none. `git blame`
    gains the same precision.
  - *The one reflow* was done in the original project (its commit `cd20551`), before the core was imported, so this
    history has no formatting commit to step over. `.git-blame-ignore-revs` still names that commit, for anyone
    blaming across both histories, and is where any future formatting-only commit goes (then run
    `git config blame.ignoreRevsFile .git-blame-ignore-revs` once).
- **Fast checks**: `./dev/run cargo check -p <crate>`, `./dev/run cargo test -p <crate>`,
  `./dev/run bash -c 'cd web && npm run check'`.
- **Parity on a phone.** CI's parity drives headless Chromium. A phone's browser can't be driven, so it sends its
  renders instead. With `parity_uploads = true` (the dev configuration has it), open `/debug/parity?post` on the
  phone, through a tunnel to `./dev/serve`, since Safari's WebGPU needs HTTPS. The page posts its renders as a run
  under `<state>/parity/<run>/`. Then `tonality-dev parity compare web/static/parity testdata/parity-out <run dir>`
  checks them against this machine's native renders (run `parity native` first if the fixtures changed).
- **Before pushing.** `./dev/run ./dev/check` is the fast, optional gate for what you touched. `./dev/run
  ./dev/ci-checks` is the full gate (docs/CI.md): every step or some (`--list`), and the owner's Beelink runs it on
  every pushed branch head and posts the result as the commit status `beelink/checks`. GitHub's own CI stays off (its
  free minutes), so never start it. `check` and `test` passing is *not* the gate; Clippy is, with warnings denied.

  ```bash
  ./dev/run ./dev/check                # dev/ci-checks' steps for what changed since the upstream (committed or not)
  ./dev/run ./dev/check --list         # the plan alone: changed paths → crates → steps, and what is left out and why
  ./dev/run ./dev/check --base origin/main
  printf 'contract/server/capabilities.json\n' | ./dev/run ./dev/check --list --paths -   # a plan for given paths
  ./dev/check                          # the same from the host; in a worktree, the way that works (below)
  ./dev/run ./dev/ci-checks            # the full gate, as the Beelink runs it
  ```

  dev/check compares with the branch's upstream (what is already pushed; `origin/main` when there is none) and the
  working tree. `dev/check-plan.mjs` (from `cargo metadata`) maps each path to crates: the crate whose directory holds
  it (`shaders/` is `tonality-shaders`, `third_party/` `tonality-libraw-sys`), every crate that embeds it
  (`include_str!`, `include_bytes!`, a build script's path), and then their dependants; and the crates whose tests
  read it at run time (`Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")`, `concat!(env!(…), …)`), for
  their own tests only: so `contract/`, `shaders/uniforms/`, `web/src/lib/formats.ts` and `docs/MODULES.md` reach the
  tests that read them. It then runs `./dev/ci-checks <steps>` with `CI_PACKAGES`, `CI_FULL_PACKAGES` and
  `CI_FULL_FEATURES` set to those crates: fmt and web always (the attribution check covers every file), Clippy and
  the tests core and full, the licences when a `Cargo.toml` changed, the generated TypeScript when `tonality-color` is
  built from the change, `ml`, `install` and `parity` when what they build changed. The step commands live in
  dev/ci-checks alone. What the planner can't tell (the workspace's `Cargo.toml` or `Cargo.lock`,
  `rust-toolchain.toml`, `.cargo/`, `deny.toml`, `dev/Dockerfile`, `dev/ci-checks` itself, a path no rule covers) runs
  all of dev/ci-checks, and the plan says why. In a worktree, git's own files are outside what the container mounts:
  run `./dev/check` from the host, which starts the container itself with that directory mounted read-only. The
  planner's tests are `dev/check-plan.test.mjs`, run by the web's `npm test`.

  CI's other job is parity. It builds the fixtures, renders them natively and in Chromium's WebGPU under
  SwiftShader, compares the two, and checks the browser's clip level (`levels-check.mjs`).
  `TONALITY_GPU=none ./dev/run cargo test --package <crate>` runs a crate's tests on the software renderer, as a
  machine without a GPU would; only the crates that depend on `tonality-engine` or on `wgpu` can differ there.
- **Before a major release, run `./dev/release-check`.** It runs everything above and every browser test, locally,
  with one report. That covers the gates (CI's, plus the GPU crates' tests on the software renderer, `npm run
  check`, `npm test` and Clippy on the newest stable Rust), parity on this GPU and on SwiftShader, the installer
  test, every smoke script against a fresh server per profile, and the crawler. The profiles are full, core, film
  standards, no GPU at all, and the three Immich set-ups against the stand-in. It takes hours, not minutes.
  - Its manifests are in `dev/release/`: `smoke.tsv` (each case's profile, module, script and arguments),
    `not-run.tsv` (the scripts it deliberately doesn't run, and why), `fixtures.tsv` (the photos, copied afresh from
    `testdata/cache` for each profile and checked by SHA-1), and `config/` (the Immich profiles' configurations).
  - **A new test script or module must get a line in `smoke.tsv`**: `npm test` (`release-suite.test.mjs`) fails
    until it does.
  - `--list`, `--stages`, `--profiles` and `--only` narrow a run. The report and the logs land in
    `testdata/release-check/<time>/`.
  - **Regressions** (docs/REGRESSIONS.md):
    - the inventory of fixed bugs and the test that pins each;
    - the golden renders, against the owner's blessed baselines in `testdata/cache/golden`;
    - the phone's API contract (`web/scripts/api-contract.json`);
    - `regressions-smoke.mjs`.

    They are smoke cases, and also the stage `regressions`, which `dev/periodic-check` runs nightly. A render that
    moved is the owner's to judge. A baseline or the contract changes only by an explicit `--bless` or `--record`,
    noted in the commit.
- **The stress test, `./dev/stress`** (`web/scripts/stress.mjs`), runs the server itself in a container held to 6
  cores and 16 GB, and drives it under load, at its limits and over time: several sessions editing, previewing and
  exporting; two saving one photo or one timeline at once; many listeners on the event stream; bursts of video
  previews, posters and peaks; timeline exports queued, one given up, a take developed meanwhile; Send footage, the
  browser's imports and the phone's take uploads, large, interrupted and resumed; malformed and huge requests and
  broken files; a second server on a small disk that fills; ffmpeg and the server killed mid-job and mid-upload. Its
  report gives each request's p50, p95 and slowest, the errors, and the server's memory, open files, threads, GPU
  memory, render cache and outbox over time. It stops if the machine's available memory falls under 12 GB.
  `--short` is the release check's `stress` stage (about ten minutes); `--only soak --soak 45` is the weekly periodic
  check's `soak`, judged by the growth over its second half.
- **The crawler**, `web/scripts/crawl.mjs <url> <out>`, goes everywhere a person goes and tries to break it. It
  visits every page and what opens on each (Home, Photos, Settings and its models, a stand-in phone paired, Videos, a
  clip, Takes, the timeline page and its sheets, Send footage, the glossary and the ⓘ, the error pages) on a phone,
  upright and on its side, a desktop and a wide screen, and audits each. It opens photos in the editor and puts
  four browsers' load on the server.
  - **Its monkey** (`--monkey SECONDS`, `--seeds 1,2,3`) does random real things on every page: taps, long
    presses, drags, odd text, keys, resizing, back, reload mid-action, two tabs on one timeline, and bursts of trims
    and cuts on a timeline. After every action it checks the invariants: no page or console error, no 5xx or
    unexpected 4xx, no request waiting 30 s, nothing sideways at 390 px, no control at zero size or out of reach, and
    the server up with its memory not climbing. Now and then it also checks that Undo after N actions gets back to
    where it began, and that a reload shows the same saved state.
  - A seed gives the same run again. Each breach is written to `failures/` with its seed and steps, and
    `crawl.mjs <url> <out> --replay <file>` plays it again, exiting non-zero while it still breaks.
  - The release check's `crawl` stage runs it against the `video` profile with five minutes of monkey;
    `dev/periodic-check weekly` gives the monkey an hour (`CRAWL_MONKEY`).
  - To watch the server's memory, run it in the server's process namespace:
    `TONALITY_DEV_EXTRA="--network host --pid container:tonality-serve-<worktree>" ./dev/run bash -c "cd web && node scripts/crawl.mjs …"`.
- **The editor's smoke test**, `web/scripts/editor-smoke.mjs <url> <photo path>` (`--narrow`, `--fallback`), drives
  every section, saves, opens versions, and prints the saved edit. Run it before and after a refactor of the editor
  and compare the output: the same edit means the same behaviour. Run it from `web/`, with
  `TONALITY_DEV_EXTRA="--network host" ./dev/run …`, against `./dev/serve`.
- **The editor without WebGPU**, `web/scripts/fallback-editor-smoke.mjs <url> <photo path> [profile.icc]`: zoom, pan
  (the wheel and the keys), the sharper render of the part on screen, a slider's change shown while it moves with one
  render at a time, before and after (on a ProRAW with its tone map off too, counting the server's decodes through
  `GET /api/assets/{key}/sessions`: the flip decodes and opens nothing), the histogram, a mask shown, peaking on the
  subject and the eyes (a synthetic face), and with a printer profile the soft proof. In Firefox where Playwright has
  it (the dev image ships only Chromium; Firefox needs its browser and GTK installed), else Chromium with WebGPU
  switched off; it prints which.
- **The tools that read the photo, with WebGPU and without**, `web/scripts/fallback-tools-smoke.mjs <url> <photo path>
  [tool]`: each tool used at the same place in Chromium with WebGPU and then without, from the original each time,
  and what each saved compared — the white balance eyedropper, Measure, a film negative and its base, a brush stroke,
  two heals and their sources, Upright (Vertical, on the `--upright` photo: the geometry within a rounding step, the
  view rendered again), tap to focus.

### The diagnostic log

For a fault that shows only on a device that can't be looked into (a phone): what the page did, as the page tells
it, beside what the server did for it, in one file.

- **Turning it on.** `?log=1` in any page's address, kept on in that browser until `?log=0`; or **Record a
  diagnostic log** at the foot of Settings, which also shows the session's name. Off unless its person turns it on.
- **What the page records** (`web/src/lib/debuglog.ts`), each with the page's time and the clock's: every pointer
  and touch going down and up and every click, with what it was on (its role, and its label, test id or first 30
  characters); every key (in a field, only that one was pressed); the timeline page's actions (the editor's
  methods: `toggle`, `scrub`, `select`, `trim`, `move`, `exportFilm`…); each film's media events there (`play`,
  `playing`, `pause`, `waiting`, `seeking`, `seeked`, `stalled`, `suspend`, `canplay`, `loadeddata`, `error`…, and
  how each `play()` ended); what the player decides (what the clock waits for, the clip it follows, the seeks and
  speeds it sets, a film asked again or given up); page errors and unhandled rejections; the page going out of
  sight and back. No pictures, and no names but those the page shows. Entries go every 2 s, and with `sendBeacon`
  as the page is left, to `POST /api/client-log`, with the session and the browser's user agent.
- **What the server writes** (`crates/api/src/client_log.rs`): each entry as one line of
  `<state>/logs/client/<yyyy-mm-dd>.ndjson` (UTC), with `side: "client"`, the `session`, the `person`, and `at`,
  its time by the server's clock (ms; the page's clock set against the server's as the batch arrived). And, for
  every request that names the session in the `X-Tonality-Log` header (the page adds it to each of its own),
  its own side as a line of `side: "server"`: `method`, `path`, the names of the query's parts (never their
  values), `status`, `ms`, the `job` it started and, where it failed, the `error` it answered. Nothing is written
  for a request without the header. A batch is 256 kB at most (413 past it), a day's file 50 MB (lines past it are
  dropped and counted in the answer), and files older than 14 days are deleted as the next line is written. It is
  behind the same sign-in as everything else; a paired device sends to `POST /api/device/client-log`.
- **Reading it.** The file itself, or `GET /api/client-log` (who administers the server only): without
  `session`, the sessions there are (`{ sessions: [{ session, person, lines, first, last, ua }] }`); with
  `?session=<name>` (and `&day=yyyy-mm-dd` for one day), that session's lines from both sides in the order they
  happened, as NDJSON.
- **The overlay.** `?debug=1` on a timeline's page lays, over the top of the page, what each film on it is doing
  now (where it comes from, `readyState`, `networkState`, paused, seeking, its time and the time it should be at,
  muted, volume, error, how its last `play()` ended, the frames told since Play, its last events) and the player's
  state (waiting and for what, the clip it follows), with the last entries of the log under them: for a
  screenshot. It needs no log turned on.

### Traps that cost a session

Three traps that used to be silent are now loud. They are recorded here so that nobody undoes them:

- **Every file in `shaders/client/` is a browser entry,** because it is in that directory: `build.rs` lists it. Only
  the ingest passes that the browser also runs are kept by hand, in `WEB_INGEST`.
- **Every wasm request struct carries `#[serde(rename_all = "camelCase", deny_unknown_fields)]`,** and a test in
  `tonality-color-wasm` fails on one that doesn't. Without it, a two-word field silently reads as absent.
- **`npm run check` runs `npm run generate` first,** so it can no longer pass against a stale wasm or stale WGSL.
  `npm run build` and `npm run dev` still don't regenerate (the image builds those files in Rust first);
  `./dev/serve` does.

One trap is still silent:

- **In the editor, `developDirty = true` schedules nothing.** Work that lands in a promise, such as a fetch's `then`
  or a mask that finishes loading, must call `schedule(true)`. Otherwise the change only appears on the next
  unrelated interaction, which looks exactly like a broken feature.

### Testing pitfalls

- **Fixtures**: put copies under `testdata/cache/library/`, never in the user's own libraries. Give different
  content a *new file name*: the sidecar is found by path, so overwriting `a.nef` with other bytes hands the new
  photo the old one's edit. Byte-identical copies are the same asset, with the same `assetKey`.
- **WebGPU in headless Chromium** needs the flags `parity-browser.mjs` and `editor-smoke.mjs` pass
  (`--enable-unsafe-webgpu`, Vulkan); without them it finds no adapter and the editor falls back to the
  server's preview — the photo becomes an `<img>`, and the histogram and overlays are hidden.
- **Controls can exist twice in the DOM** (an open section can render in more than one place): pick the
  visible one.
- **Sliders** are `role="slider"` with `aria-valuenow`; arrow keys step (Shift ×10); clicking the value opens
  an input for an exact number — more reliable than dragging.
- **Edits persist** in the server state across runs of the same worktree: set absolute values in tests rather
  than stepping from wherever the last run left them.

## Decisions and their records

Changes to the specification go in `DESIGN.md`. Where the work stands and what comes next go in `HANDOFF.md`, and the
longer view in `ROADMAP.md`. The original project's build log is `history/BUILD-LOG.md`. The licensing rules are in
`CLAUDE.md`, enforced by `cargo deny`, the shader header test and the attribution test.
