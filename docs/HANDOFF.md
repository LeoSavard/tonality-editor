# Handoff

Where the work stands, what waits on the owner, and what comes next, in order. Read this first; then
ARCHITECTURE.md (the code map) and DESIGN.md (the specification). Last updated 2026-11-11.

## What this repository is

The **core** of Sidecar, cut from the original project (`/home/leosavard/Claude/sidecar`, branch `light-model`
at 57cc893, left untouched): the raw developer, one person, folders, one process. Everything else the original
had — Immich, sign-in, model masks, depth, colour film, merges, soft proofing, migrations, the phone app — is
listed in MODULES.md with where it lives and where it would plug back in. The repository is
`LeoSavard/immich-editor-core` on GitHub (private); work lands on `main` through pull requests.

**The integration plan ([INTEGRATION-PLAN.md](INTEGRATION-PLAN.md)) has run to its STOP line**: the left-out
modules come back onto the core one pull request each, behind cargo features (MODULES.md, "How a module comes
back"). Where it stands is the next section.

**Part 2 under way:** phase H, deleting history from a node, is its own pull request (`history-delete`).

**What comes next is [INTEGRATION-PLAN-2.md](INTEGRATION-PLAN-2.md)**: deleting history from a node, then film
(stocks as imported data files), model masks, depth effects and Immich, an audit, and the switch of the
deployed image. It records the owner's decisions of 2026-11-11.

## Integration plan: where it stands (2026-11-11)

Every phase was a pull request, stacked on the one before. **All are merged**: #1 into `main`, #2–#5 into their
stacked bases and from there into `main` through #6.

| Phase | Pull request | Feature | State |
|---|---|---|---|
| 0 Groundwork | #1 `phase0-groundwork` | `full` | CI green. Also: CI on `ubuntu-24.04` (26.04 runners could not reach Ubuntu's mirror) |
| 1 Look LUTs | #2 `module-luts` | `luts` | CI green |
| 2 Soft proofing | #3 `module-proof` | `proof` | CI green; CI's `cargo deny` now checks all features |
| 3 Virtual copies | #4 `module-copies` | `copies` | keys fit the core's: no STOP |
| 4 Multi-frame merges | #5 `module-merge` | `merge` (devtools) | tools only, as in the full build |

Modules back: **look LUTs**, **soft proofing**, **virtual copies**, **multi-frame merges**. Still out: film,
depth, model masks, Immich, migrations (MODULES.md) — the STOP list, waiting on the owner.

**The gate's last results** (local, dev container, RTX A4000, on #5's head): fmt; clippy `-D warnings` and
`cargo test --workspace` pass for the core and for `--features sidecar/full,sidecar-devtools/full`;
`cargo deny --all-features check licenses` ok; svelte-check 0/0; `npm run build`; `npm test` 3/3.
**Parity: 25 of 25 in the core build, 26 of 26 in the full one** (`look` ΔE 0).

**Smoke scripts run**, all on `testdata/cache/library/2026/10.October/2026-10-27/cm_5639.NEF`:
`editor-smoke.mjs` on both builds after each phase (exit 0); `lut-smoke.mjs` 7/7; `proof-smoke.mjs` 8/8 with
ghostscript's SWOP (`testdata/cache/icc/default_cmyk.icc`); `copies-smoke.mjs` 10/10. Merges have no smoke
script: `sidecar-dev align` and `pano` were run on copies of the library's D3 panorama
(`testdata/cache/merge/pano/`, LSP_1020–1023). Screenshots of each module in the full build and of its
absence in the core: `testdata/cache/shots/phase{0,1,2,3}-*`, `phase4-pano-d3.jpg`.

**Adapted from the full build's code, and why** (details in each pull request):
- No accounts: `ApiUser` dropped from every handler; LUTs and printer profiles are one set in the state
  directory (the full build's sets were shared across accounts too); Recent is the single `desk` record.
- The LUT controls had lived in Film, which the core lacks: they are their own Colour → LUT section; a LUT
  copied from a version comes with Colour grading, so the core shows no trace of it.
- The engine's look pass is not gated (a pass that does nothing without a table); only server routes, stores,
  devtools commands and the merge crate's use are.
- Without a module: the worker's stub `luts::for_edit` renders an edit's LUT as absent; `split_key` refuses
  copy keys and `/api/recent` hides their entries; the sidecar keeps LUTs and copies through every save
  (tested).
- The plan's "export path's proofing option" does not exist in the full build (proofing is a view only).
- The plan named `origin/main` at 4eba68d as the full build and HANDOFF named `light-model` at 57cc893; the
  code was taken from `origin/main`.

**Not tested, said plainly:** an export through a LUT end to end (preview checked, same code); the LUT-missing
warning in the editor; print accuracy of soft proofing (no printer profile of the owner's; SWOP stands in) and
the no-WebGPU fallback with a proof or a copy; HDR merge on a real bracket in the core (the full build's ZV-1
bracket isn't recorded anywhere I could find); HDRIs and focus stacks end to end, in either build.

**Small items:** `rendering-update-smoke.mjs`, `folder-limit-smoke.mjs` and `peaking-smoke.mjs` were not brought:
the core has none of what they test (no `adopt_current_rendering` — DESIGN.md §8's "Taking up today's
rendering" describes code the core no longer has —, no Immich editing folder, no model masks for eye ratings).

**For the film decision (measured, nothing built):** the full build's develop uniform is 608 bytes against the
core's 416 (`DEVELOP_UNIFORM_BYTES`), its generated `develop_params.wgsl` 84 lines against 42, its
`client/develop.wgsl` 228 lines against 127; film adds `shaders/develop/{stock,developer,slide}.wgsl` (25, 30,
46 lines), `crates/color/src/{stock,film_data,developer,slide}.rs` (229, 612, 87, 737 lines), 18 files of
`crates/color/film-data/`, and `FilmSection.svelte` (288). Part of the uniform difference belongs to the other
left-out modules (depth, model masks), not film alone.

## State, verified

At the last commit:

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` and `cargo test --workspace` pass,
  on the GPU and on the software renderer (`SIDECAR_GPU=none`).
- svelte-check: 0 errors; `npm run build` succeeds; `cargo deny --all-features check licenses` passes.
- Parity: 25 of 25 cases in the core build, 26 of 26 in the full one, within the gate (mean ΔE2000 ≤ 0.5, p99 ≤ 2).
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

## Testing sign-in (module `immich`)

Against the stand-in, never the owner's Immich: `web/scripts/immich-stub.mjs` answers `/api/users/me` for two
made-up keys (`stub-key-a`, `stub-key-b`). A fresh state directory each time (never remove state inside the
container):

```sh
SIDECAR_DEV_EXTRA="--network host --name sidecar-core-immich-stub" ./dev/run node web/scripts/immich-stub.mjs 18283 &
SIDECAR_STATE_DIR=/cache/core/state-signin-$(date +%s) SIDECAR_CONFIG=testdata/cache/immich/stub.toml \
  SIDECAR_FEATURES=full SIDECAR_DEV_EXTRA="--add-host=host.docker.internal:host-gateway" ./dev/serve
```

with `testdata/cache/immich/stub.toml` holding `[immich] url = "http://host.docker.internal:18283"` and
`secure_cookies = false`. Then `signin-smoke.mjs <url> <photo>`.

For Immich as a source, the stub also takes a library folder — Alice's assets are the photos under its `alice/`, a
copy: `node web/scripts/immich-stub.mjs 18283 /src/testdata/cache/library/smoke/immich` — and the server
`testdata/cache/immich/source.toml`, which adds `admin_api_key_file` and a root `immich_prefix = "/data/library"`
mounted there. Then `immich-source-smoke.mjs <url> http://127.0.0.1:18283`.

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
