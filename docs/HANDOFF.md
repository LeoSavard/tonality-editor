# Handoff

Where the work stands, what waits on the owner, and what comes next, in order. Read this first; then
ARCHITECTURE.md (the code map) and DESIGN.md (the specification). Last updated 2026-11-10.

## What this repository is

The **core** of Sidecar, cut from the original project (`/home/leosavard/Claude/sidecar`, branch `light-model`
at 57cc893, left untouched): the raw developer, one person, folders, one process. Everything else the original
had — Immich, sign-in, model masks, depth, colour film, merges, soft proofing, migrations, the phone app — is
listed in MODULES.md with where it lives and where it would plug back in. The repository is
`LeoSavard/immich-editor-core` on GitHub (private); work lands on `main` through pull requests.

**Under way: [INTEGRATION-PLAN.md](INTEGRATION-PLAN.md)** — the left-out modules come back onto the core, one
pull request each, behind cargo features (MODULES.md, "How a module comes back"). Phase 0, the groundwork, is
the `full` feature, `modules` in `/api/capabilities`, `hasModule` in the web app, and CI testing both builds.
Modules back so far: **look LUTs** (`luts`), **soft proofing** (`proof`), **virtual copies** (`copies`), **multi-frame merges** (`merge`, devtools tools). Still out: film, depth,
model masks, Immich, migrations (MODULES.md). Parity: 25 cases in the core build, 26 in the full one.

## State, verified

At the last commit:

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` and `cargo test --workspace` pass,
  on the GPU and on the software renderer (`SIDECAR_GPU=none`).
- svelte-check: 0 errors; `npm run build` succeeds; `cargo deny check licenses` passes.
- Parity: 25 of 25 cases within the gate (mean ΔE2000 ≤ 0.5, p99 ≤ 2).
- Renders match the original bit for bit on NEF, ARW and CR2 under four edits (`sidecar-dev develop`, at the cut); since then the rendering
  moved on purpose: Highlights below 0 works by region, clipped highlights keep their colour (`PROCESS_VERSION` 11,
  `INGEST_GENERATION` 6), and the clip-level fix (one test file of 14 changes).
- Browser end-to-end, this round: `editor-smoke.mjs` (all 14 steps, WebGPU) against the single binary run on
  the host; `light-region-smoke.mjs`; `export-smoke.mjs` on a host without ExifTool. In the cut itself
  (commit d5886ca): editor smoke wide, narrow and `--fallback`; defringe, retouch, snapshots, presets, folders,
  fallback overlays and highlight-recovery smokes.

## How to work

```sh
cd /home/leosavard/Claude/sidecar-core
# the core build, then the full build (every module back so far; docs/MODULES.md)
./dev/run sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
./dev/run sh -c 'cargo clippy --workspace --all-targets --features sidecar/full,sidecar-devtools/full -- -D warnings && cargo test --workspace --features sidecar/full,sidecar-devtools/full'
./dev/run sh -c 'cargo deny --all-features check licenses'
./dev/run sh -c 'cd web && npm run -s generate && npx svelte-kit sync && npx svelte-check --tsconfig ./tsconfig.json --output machine && npm run -s build && npm test'
git status --short   # generate must leave nothing modified
# parity, on the full build (its cases include the core's):
# (the browser serves web/build, which copies the fixtures when it is built: build after making them)
./dev/run sh -c 'cargo run -q -p sidecar-devtools --features full -- parity fixtures web/static/parity && cargo run -q -p sidecar-devtools --features full -- parity native web/static/parity testdata/parity-out && cd web && npm run -s build && node scripts/parity-browser.mjs ../testdata/parity-out && cd .. && cargo run -q -p sidecar-devtools --features full -- parity compare web/static/parity testdata/parity-out'
./dev/serve      # prints its port (first free from 8091); container sidecar-core-serve-main
SIDECAR_FEATURES=full ./dev/serve   # the same, with every module
SIDECAR_DEV_EXTRA="--network host" ./dev/run sh -c "cd web && node scripts/editor-smoke.mjs http://127.0.0.1:<port> /src/testdata/cache/library/2026/10.October/2026-10-27/cm_5639.NEF"
```

Test photos are git-ignored copies under `testdata/cache/` (`library/` is what `./dev/serve` serves). Smoke
scripts that need a particular subject: `light-region` passes on `library/2025/08.August/2025-08-14/hilite-d5-sky-8pc.NEF`;
`detail-layer` and `measure` on `cm_5639.NEF`; `color-range`, `local`, `upright` and `gradient` need a photo
with the subject they test (a clear colour, a horizon, converging lines, an open sky) and fail on others
without that being a regression.

## Waiting on the owner

Colour and tone are decided by eye.

1. **Keep detail** — decided 2026-11-11: it is part of Highlights (none at 0, all at −100, linear), and the
   slider is gone. DESIGN.md §7 "Light, by region".
2. **Clipped highlights turn flat grey** — decided 2026-11-11: "cannot ship". Fixed: the fade to neutral is
   removed and the ingest's fill gives a clip the colour of its bright rim plus source light. DESIGN.md §7
   "Clipped highlights keep their colour", with what it cannot do. Sheet sent to the owner:
   `testdata/cache/highlights-before-after.jpg` (before | after, at rest and at Highlights −100, six frames).
   Still the owner's to confirm by eye. Two other fills are kept for comparison, `testdata/cache/fills/`:
   `common.fill8.wgsl` (near-clip measurements faded: yellow-green ring on `survey_5285.NEF`) and
   `common.fill9.wgsl` (no cap on the surrounding colour's share: a sky stays one saturated blue up to the sun).
3. **The clip-level fix** (commit 3d0edf5) changes how `survey_5285.NEF` renders: its blown sun is no longer
   magenta. Not answered yet. It is a bug fix (a channel saturating below the others went undetected), but it moves pixels on
   any body that saturates per channel; say if it should sit behind a switch instead.

## Findings worth keeping

- **`sidecar-dev develop` is not the server's path.** It decodes with LibRaw's own demosaic; the server uses the
  GPU ingest and the vkdt-derived highlight reconstruction. Use `sidecar-dev ingest` for anything about
  highlights or decoding. (`develop` is also not repeatable on X-Trans files, in the original too.)
- **The magenta sun** (Nikon D7000): its greens saturate at 0.963 of declared, red and blue at 1.0; the clip
  level came from the single brightest sample, so stuck greens read as measured. Fixed with the histogram
  detector that was already in the code but used only by `sidecar-dev levels` (the original's research notes
  D6/D7 had called for it).
- **Without ExifTool every export failed.** Now the export goes out without the camera metadata and the log
  says so once — necessary for the single binary on ordinary desktops.
- **A bug in the original worth porting back**: `web/src/lib/gpu/pack.ts` packed the defringe stream wrongly;
  fixed in the core during the cut.
- `testdata/cache/File152.cr2` is rejected by LibRaw ("Unsupported file format"); use
  `library/2019/03.March/2019-03-12/IMG_1768.CR2` for Canon.
- On lavapipe (no GPU) everything passes, about 5–14× slower than the RTX A4000 (PORTABILITY.md).

## Next, in order

1. The owner's answers above, then build the chosen highlight remedy.
2. Tiled full-resolution develop (PORTABILITY.md, step 1) — it is also what the browser-alone export needs.
3. Pipeline cache and a device-sized proxy (PORTABILITY.md, steps 2–3).
4. macOS and Windows binaries (`.github/workflows/binary.yml` builds Linux only).
5. The browser-alone local backend (SERVERLESS.md, "Suggested order").
6. Ratings, flags and keywords in the XMP, and a filtering grid (ROADMAP.md, 9).

## Documents

| | |
|---|---|
| ASSESSMENT.md | Sidecar against Lightroom, feature by feature and by method |
| ARCHITECTURE.md | Where things live; adding a develop control; testing pitfalls |
| DESIGN.md | The specification |
| INSTALL.md | One binary, the container, from source |
| MODULES.md | What the core left out, and how it would come back |
| PORTABILITY.md | Rendering without NVIDIA: measured, done, left to do |
| SERVERLESS.md | The single binary; the browser-alone design |
| ROADMAP.md | The longer view |
| history/ | The original project's build log, roadmap and replaced design sections |
