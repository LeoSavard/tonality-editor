# Architecture — a map for working on Tonalité

[`DESIGN.md`](DESIGN.md) is the specification and says *why*; this page says *where*. Read it before your
first change, whether you're a person or an agent picking the work up cold.

## The one rule

Every develop module is written once, in WGSL under `shaders/`, and runs in the browser (WebGPU) and on the
machine (wgpu on Vulkan, Metal or Direct3D 12). What the browser previews is what export renders. Parity tests hold it to mean ΔE2000
≤ 0.5. Anything that changes pixels changes both sides at once, or it's a bug.

## Crates

```
sidecar (the binary: `tonality serve`, or `tonality` alone; the web app optionally compiled in, `embed-web`)
├── tonality-api      HTTP: folders and /open, assets, the XMP writer, history, presets, exports + SSE
│   ├── tonality-xmp      sc:Sidecar inside XMP, the edit history tree
│   └── tonality-color
└── tonality-worker   decode, proxies, loupe, preview, export, colour-range masks; on a loopback port
    ├── tonality-engine   wgpu device and passes: ingest, develop, detail, lens, warp, brush, focus, haze, retouch
    ├── tonality-raw      LibRaw wrapper (tonality-libraw-sys), JPEG/PNG/TIFF/HEIC, linear DNGs, lens tables
    ├── tonality-xmp
    └── tonality-color

tonality-color        the hub: EditParams, white balance, camera matrices and DNG profiles, curve LUTs, lens model,
                     geometry and Upright, spectra for black and white, clip levels (`levels`), auto, and
                     `pack()` — EditParams → the develop uniform. Also compiled to wasm (tonality-color-wasm) so
                     the browser packs uniforms with the same code.
tonality-shaders      embeds shaders/ and composes `//! requires:`; its binary writes the browser's WGSL
tonality-uniform      `#[derive(Uniform)]` (tonality-uniform-derive): a uniform struct's WGSL, written from Rust
                     into shaders/uniforms/; used by tonality-color and tonality-engine
tonality-template     Immich's storage template (module `immich` only): the folder for a capture date, an original
                     found by date and name; used by tonality-api's resolver and the editing folder
tonality-devtools     tonality-dev: parity fixtures, ingest/develop of one file, levels, lens and profile checks
```

`tonality-color` feeds most crates, so a change there rebuilds most of the workspace — about 2 s under
`./dev/serve`'s profile, 20 s in release. What the core left out, and where it lives in the original, is
[`MODULES.md`](MODULES.md).

## Requests

```
browser ──/api/folders/{root}/open or /open?path=…──▶ api: admit (inside a root) → 303 /edit/{assetKey}
browser ──/api/assets/{key}/meta, proxy, focus──▶ api ──/v1/…──▶ worker (decode once, cache in the cache dir)
browser: develop.wgsl on the proxy, every slider move; view.wgsl draws it; histogram.wgsl counts it
browser ──PUT …/edit {edit, base, checkpoint, session}──▶ api → tonality-xmp → <original>.xmp (history node)
browser ──POST /api/exports──▶ api ──/v1/render──▶ worker (full res, same WGSL) → outbox → download
no WebGPU: POST …/preview → worker develops the proxy with the same shaders → JPEG
```

Per pixel, in order: decode/ingest (worker, or the browser for a photo on the device) → detail (worker only)
→ lens pass → develop (white balance, exposure, camera matrix, local contrast and dehaze, the light controls,
black and white, grain, tone map, masks, mixer, output) → warp (crop and straighten) → view. Masks are seeded,
ranged, painted and edged by the brush passes before develop samples them.

`assetKey` is the SHA-1 of the original's bytes. The edit lives in the XMP next to the original, found by
*path* (`DSC_1234.NEF.xmp`, then `DSC_1234.xmp`).

## Where to change things

| To change… | Look in |
|---|---|
| A develop control (slider) | the checklist below |
| What a develop stage does to pixels | `shaders/develop/*.wgsl`, called from `shaders/client/develop.wgsl` |
| Decode, demosaic, highlight reconstruction, the clip level | `crates/raw`, `shaders/ingest/`, `crates/engine/src/ingest.rs`, `crates/color/src/levels.rs` — **and** `web/src/lib/gpu/{ingest,levels}.ts`, their ports for developing on the device: change both, then `web/scripts/levels-check.mjs` and `web/scripts/raw-parity.mjs` |
| Sharpening, noise reduction | `shaders/detail/`, `crates/engine/src/detail.rs` (server only: loupe, export) |
| Crop, straighten, keystone | `crates/color/src/geometry.rs`, `shaders/server/warp.wgsl`, `web/src/lib/ui/CropOverlay.svelte` |
| Lens correction | `crates/color/src/lens.rs`, `crates/raw/src/{lens,lensfun}.rs`, `shaders/lens/` |
| Masks | `shaders/develop/masks.wgsl`, `crates/worker/src/masks.rs` (colour range), `web/src/lib/masks.ts` |
| Model masks (module `masks`): subject, skin, hair, clothes, depth, sky | `crates/ml` (`tonality-ml`, its own program; weights by `dev/ml-models`), `crates/worker/src/{ml,models,model_masks}.rs`, `crates/color/src/mask_refine.rs`, `crates/engine/src/sky.rs`, `crates/api/src/masks.rs`, `web/src/lib/modules/masks/` |
| Depth effects (module `depth`): lens blur and haze by distance | `crates/color/src/depth.rs`, `crates/engine/src/depth.rs`, `shaders/depth/effects.wgsl`, `shaders/client/depth_{down,gather,refine,compose}.wgsl`, `crates/worker/src/depth.rs`, `web/src/lib/modules/depth/` |
| A mask's range, strokes and edge | `shaders/client/{brush_composite,brush,mask_edge}.wgsl`, `crates/engine/src/brush.rs`, `web/src/lib/gpu/brush.ts` |
| Black and white: spectra, film types, filters | `crates/color/src/spectral.rs` (+ `spectral_data.rs`), `shaders/develop/mono.wgsl` |
| The light controls (Highlights, Shadows, Contrast; Highlights below 0 by region) | `shaders/develop/light.wgsl`, `light_uniform` in `crates/color/src/params.rs`, `local_detail` in `shaders/develop/local.wgsl` |
| Grain | `Grain` in `crates/color/src/params.rs`, `shaders/develop/grain.wgsl`, the Black and white section |
| Film stocks as data, developers (module `film`) | `crates/color/src/{stock,developer}.rs`, `shaders/develop/{stock,developer}.wgsl`, `client/density_blur.wgsl`, `crates/{api,worker}/src/stocks.rs`, `web/src/lib/modules/film/`; [`STOCKS.md`](STOCKS.md), `tools/stocks/` |
| Colour film (module `film`): per-channel curves, halation, grain per dye layer, colour reversal stocks | `crates/color/src/slide.rs`, `Film` and `Grain.layered` in `params.rs`, `shaders/develop/{film,slide,grain}.wgsl`, the worker's profiles in `crates/worker/src/stocks.rs`, `web/src/lib/modules/film/{FilmRendering,LayeredGrain}.svelte` (handed to `MonoSection` as snippets) |
| Alternative processes (module `film`): cyanotype, tintype | `crates/color/src/process.rs`, `shaders/develop/process.wgsl`, the Print choice in `web/src/lib/modules/film/StockControls.svelte` |
| The camera's own rendering beside the edit | `crates/worker/src/camera.rs`, the toggle in `web/src/lib/editor/ViewControls.svelte` |
| What's stored in the sidecar | `crates/xmp` — it serializes `EditParams` generically, field names in PascalCase |
| Edit history and versions | `crates/xmp/src/history.rs`, `web/src/lib/ui/HistoryPanel.svelte` |
| Export and versions | `crates/api/src/export.rs`, `crates/worker/src/export.rs` |
| The editor's tools: names, groups, order, module, glossary terms | `web/src/lib/editor/catalog.ts` (plain data: the app, the smoke scripts and the tests read it) |
| A tool's controls | `web/src/lib/tools/<id>/Panel.svelte`, which wires `web/src/lib/ui/sections/*` (and a module's components) to the editor; `web/src/lib/tools/registry.ts` loads them and filters by what the server offers |
| The editor's behaviour: develop, view, geometry, brush, pickers, gestures, keys | `web/src/lib/editor/editor.svelte.ts` (`createEditor`), with its pure parts beside it, each tested in `web/scripts/editor.test.mjs`: `viewport.ts`, `keys.ts`, `save-status.ts`, `retouch.ts`, `photo-info.ts` |
| The editor's layouts: a phone upright, on its side, a desktop | `web/src/lib/surfaces/` (`EditorSurface.svelte` chooses; `phone/`, `desktop/`), around one `web/src/lib/editor/PhotoView.svelte`; the route `web/src/routes/edit/[key]/+page.svelte` only creates the editor |
| The design kit: buttons, chips, tabs, sheets, ⓘ, help, More | `web/src/lib/ui/kit/` — each holds its own minimum target (44 on touch, 24+ with a mouse) |
| Loading, saving, drafts, undo, versions; the save status | `web/src/lib/state/edit-session.svelte.ts`; `web/src/lib/editor/save-status.ts`, `StatusLine.svelte` |
| The glossary: every term, its formulas, the code that computes it | `web/src/lib/glossary/entries.ts`, `mathml.json` (`npm run glossary`, Temml), the pages in `web/src/routes/help/glossary/`; `web/scripts/glossary.test.mjs` keeps it true |
| What a section offers History and a copied look | `web/src/lib/state/edit-view.ts` (`CONTROLS`, `PICKS`) |
| Developing on the device: a proxy made in the browser from the device's copy of the original | `web/src/lib/local/` (`develop.ts`, `originals.ts`, the decoders); [`SERVERLESS.md`](SERVERLESS.md) |
| The web app compiled into the binary, the free port, `--open` | `crates/tonality/src/main.rs`; [`SERVERLESS.md`](SERVERLESS.md) |
| Which GPU the server uses, the software-renderer note | `Gpu::new_headless` in `crates/engine/src/lib.rs`, `capabilities` in `crates/worker/src/lib.rs`; [`PORTABILITY.md`](PORTABILITY.md) |
| File extensions the web app offers | `web/src/lib/formats.ts` — checked against `tonality_raw::formats::RAW_EXTENSIONS` by a test |

### Adding a develop control

The global Saturation slider (PR #4: one commit for the core, one for the UI) is the worked example. In order:

1. `crates/color/src/params.rs` — the field on `EditParams` (or a sub-struct), its default, and
   `#[serde(skip_serializing_if = …)]` at the default so existing edits keep their ETag.
2. If the shader needs it: the `DevelopParams` (or `MaskParams`) field — use padding before growing the struct —
   set in `pack()`, then `npm run uniforms` in `web/` (part of `npm run generate`), which rewrites
   `shaders/uniforms/develop_params.wgsl` from the struct; commit it. The field's doc comment becomes its comment
   in the WGSL. The `uniforms` test fails while the file is stale, and checks every offset with naga. A
   `mat3x3f` field needs `#[uniform(wgsl = "mat3x3f")]`, since `[[f32; 4]; 3]` could also be an array of
   vectors. If the struct grows, change
   `DEVELOP_UNIFORM_BYTES` in `web/src/lib/color/pack.ts` too: the browser checks it against the wasm's
   `sc_develop_uniform_bytes` on load, and the engine takes its size from Rust.
3. The stage in `shaders/develop/` taking the value as an argument; only `shaders/client/develop.wgsl` reads
   the uniform. Results at the default must be bit-identical to before.
4. Tests in `params.rs`: the packing scale, and that the field is omitted at its default.
5. `npm run types` in `web/` (part of `npm run generate`) regenerates `web/src/lib/generated/` from the Rust
   types; commit the result — CI fails on drift. A field serde leaves out at its default also needs
   `#[cfg_attr(feature = "ts", ts(as = "Option<…>", optional))]`, so the TypeScript says it can be absent.
6. `web/src/lib/state/edit-view.ts` — a `CONTROLS` entry (history summaries) and the right `PICKS` section
   ("use its …" in History, and what a copied look carries).
7. The slider in its section component (`web/src/lib/ui/sections/`), changing the edit through
   `onchange((e) => { … })` — never by mutating `edit` directly; `term="…"` names its glossary entry, which
   `web/src/lib/glossary/entries.ts` must have (with the formula the code computes, `npm run glossary` after).
   A specialist control goes inside the section's `<More>`. A new tool is a line in
   `web/src/lib/editor/catalog.ts` (its group, its terms) and a `web/src/lib/tools/<id>/Panel.svelte`, listed in
   `registry.ts`; the editor, the smoke scripts and the tests take it from there. A new smoke script goes in
   `dev/release/smoke.tsv` (the release check).
8. Keep old edits rendering as they did: a new field defaults to "off" and leaves the pixels bit-identical
   (Defringe is the example). The core has one rendering and no migrations — an edit saved under an older
   `PROCESS_VERSION` keeps its values and renders as today's — so a change to what existing values mean is
   the owner's decision, and brings back a migration (the original's `crates/color/src/process.rs`).
9. A parity case if the stage is new (`crates/devtools/src/parity.rs`).

## Working on it

- **Build and test inside the dev container**: `./dev/run <command>`. `./dev/bootstrap` makes a fresh clone or
  worktree buildable (submodule, dev image, npm packages, generated WGSL and wasm).
- **Run it**: `./dev/serve` picks a free port from 8091 and prints the URL; `./dev/serve --web` adds Vite's dev
  server, so Svelte and TypeScript edits show as you save. Shader or `tonality-color` changes need
  `./dev/run bash -c 'cd web && npm run generate'` (a second or two), then a reload.
- **Worktrees are isolated**: each gets its own cargo target directory, server state and container
  (`tonality-serve-<worktree>`). sccache shares compiled dependencies between them.
- **Formatting is rustfmt's, not yours**: `rustfmt.toml` sets `max_width = 100`, which is rustfmt's own
  default, stated so it cannot drift with a future toolchain. `cargo fmt --all` before you push; CI checks it.
  The width is deliberately narrow for a codebase this wide, and the reason is mechanical rather than
  aesthetic: git is line-granular, so two branches that touch *different* arguments of one wide call collide
  in the same hunk, where at 100 those arguments sit on their own lines and merge cleanly. With a stack of
  branches that each merge `main` back down, that is the difference between a conflict and no conflict.
  `git blame` gets the same benefit. The one-time reflow was done in the original project (its commit
  `cd20551`), before the core was imported, so the core's history holds no reformatting commit to step over;
  `.git-blame-ignore-revs` still names that commit for anyone blaming across both histories, and is where any
  future formatting-only commit goes (then `git config blame.ignoreRevsFile .git-blame-ignore-revs` once).
- **Fast checks**: `./dev/run cargo check -p <crate>`, `./dev/run cargo test -p <crate>`,
  `./dev/run bash -c 'cd web && npm run check'`.
- **Parity on a phone.** CI's parity drives headless Chromium; a phone's browser can't be driven, so it sends its
  renders instead. With `parity_uploads = true` (the dev config has it), open `/debug/parity?post` on the phone —
  through a tunnel to `./dev/serve`, since Safari's WebGPU needs HTTPS — and the page posts its renders as a run
  under `<state>/parity/<run>/`. Then `tonality-dev parity compare web/static/parity testdata/parity-out <run dir>`
  checks them against this machine's native renders (`parity native` first, if the fixtures changed).
- **Before pushing, run what CI runs** (`.github/workflows/ci.yml`). CI itself runs only on a release tag (`v*`) or
  by hand, so Actions minutes go to major releases (the owner, 2026-12-01): an ordinary push is checked here or not
  at all. `check` and `test` passing is *not* the gate; clippy is, with warnings denied:

  ```bash
  ./dev/run cargo fmt --all --check
  ./dev/run cargo clippy --workspace --exclude tonality-ml --all-targets -- -D warnings
  ./dev/run cargo test --workspace --exclude tonality-ml    # tonality-ml (module `masks`) is checked on its own
  # the full build too (docs/MODULES.md): the same two with --features tonality/full,tonality-devtools/full
  ./dev/run bash -c 'cd /src && TS_RS_EXPORT_DIR=/src/web/src/lib/generated cargo test -q -p tonality-color --features ts export_bindings'
  git status --porcelain -- web/src/lib/generated   # must be empty: CI fails on drift
  ```

  CI's other job is parity, which builds the fixtures, renders them natively and in Chromium's WebGPU under
  SwiftShader, compares, and checks the browser's clip level (`levels-check.mjs`). `TONALITY_GPU=none ./dev/run
  cargo test --workspace` runs everything on the software renderer, as a machine without NVIDIA would.
- **Before a major release: `./dev/release-check`.** Everything above and every browser test, locally, with one
  report: the gates (CI's, plus the workspace tests on the software renderer, `npm run check`, `npm test`), parity
  on this GPU and on SwiftShader, the installer test, every smoke script against a fresh server per profile (full,
  core, film standards, no GPU at all, and the three Immich set-ups against the stand-in), and the crawler. Hours,
  not minutes. Its manifests are `dev/release/`: `smoke.tsv` (each case: profile, module, script, arguments),
  `not-run.tsv` (scripts it deliberately doesn't run, and why), `fixtures.tsv` (the photos, copied afresh from
  `testdata/cache` per profile and checked by SHA-1) and `config/` (the Immich profiles' configurations).
  **A new test script or module must get a line in `smoke.tsv`**: `npm test` (`release-suite.test.mjs`) fails
  until it does. `--list`, `--stages`, `--profiles` and `--only` narrow a run; the report and logs land in
  `testdata/release-check/<time>/`.
- **Editor smoke test**: `web/scripts/editor-smoke.mjs <url> <photo path>` (`--narrow`, `--fallback`) drives
  every section, saves, opens versions, and prints the saved edit. Run it before and after an editor refactor
  and diff the output: the same edit means the same behaviour. From `web/` with
  `TONALITY_DEV_EXTRA="--network host" ./dev/run …` against `./dev/serve`.

### Traps that cost a session

- **Three traps that used to be silent are now loud** (V2's A3, 2026-11-05), recorded so nobody undoes them:
  every file in `shaders/client/` is a browser entry because it is in that directory (`build.rs` lists it;
  only the ingest passes the browser also runs are kept by hand, in `WEB_INGEST`); every wasm request struct
  carries `#[serde(rename_all = "camelCase", deny_unknown_fields)]`, and a test in `tonality-color-wasm`
  fails on one that doesn't — without it a two-word field silently reads as absent; and `npm run check`
  runs `npm run generate` first, so it can no longer pass against a stale wasm or stale WGSL. `npm run build`
  and `npm run dev` still don't regenerate (the image builds the artefacts in Rust first); `./dev/serve` does.
- **In the editor, `developDirty = true` schedules nothing.** Work that lands in a promise — a fetch's
  `then`, a mask loading — must call `schedule(true)`, or the change only appears on the next unrelated
  interaction, which looks exactly like a broken feature.

### Testing pitfalls

- **Fixtures**: put copies under `testdata/cache/library/` (never touch `/mnt/storage/`). Use a *new file
  name* for different content: the sidecar is found by path, so overwriting `a.nef` with other bytes hands the
  new photo the old one's edit. Byte-identical copies are the same asset (same `assetKey`).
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

Specification changes go in `DESIGN.md`. Where the work stands and what comes next go in `HANDOFF.md`; the
longer view in `ROADMAP.md`. The original project's build log is `history/BUILD-LOG.md`. Licensing rules are in `CLAUDE.md` and enforced by `cargo deny` and the
shader header test.
