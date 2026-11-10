# Next steps — a runbook for whoever continues

Written 2026-11-10 at the point the first session stopped. Work top to bottom; each step is small, says what
"done" means, and can be committed on its own. `docs/HANDOFF.md`, `ARCHITECTURE.md`, `DESIGN.md`, `ROADMAP.md`,
`INSTALL.md`, `README.md` and `CLAUDE.md` in this copy are **still the original project's text** and describe
things the core no longer has (step 9 fixes that). Until then, this file is the truth about the copy.

## Where things are

| | |
|---|---|
| Original, untouched, reference only | `/home/leosavard/Claude/sidecar` (branch `light-model`, 57cc893) |
| Refactored core | `/home/leosavard/Claude/sidecar-core` (branch `main`, local commits only, nothing pushed) |
| Test photos (git-ignored copies) | `sidecar-core/testdata/cache/` — `library/`, `_D5N3075.NEF`, `DSC01899.ARW`, `DSCF5152.RAF`, `interop.dng` |

Rules that still hold (from `CLAUDE.md`): build and test only through `./dev/run`; never write under
`/mnt/storage/`; leave the Immich, nextcloud and `sidecar-serve-main` / `sidecar-sidecar-*` containers alone; never
copy code from darktable, RawTherapee, rawler, rawloader, Immich or any GPL/LGPL/AGPL project.

Commands, always from `sidecar-core`:

```sh
./dev/run sh -c 'cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
./dev/run sh -c 'cd web && npm run -s generate && npx svelte-kit sync && npx svelte-check --tsconfig ./tsconfig.json --output machine && npm run -s build'
# parity (25 cases must pass):
./dev/run sh -c 'cargo run -q -p sidecar-devtools -- parity fixtures web/static/parity && cargo run -q -p sidecar-devtools -- parity native web/static/parity testdata/parity-out && cd web && node scripts/parity-browser.mjs ../testdata/parity-out && cd .. && cargo run -q -p sidecar-devtools -- parity compare web/static/parity testdata/parity-out'
./dev/serve            # prints its port (first free from 8091); container sidecar-core-serve-main
SIDECAR_DEV_EXTRA="--network host" ./dev/run sh -c "cd web && node scripts/editor-smoke.mjs http://127.0.0.1:<port> /src/testdata/cache/library/2026/10.October/2026-10-27/cm_5639.NEF"
```

If `npm run generate` has not been run after a change to a `#[derive(Uniform)]` struct or its doc comments, the
`uniforms::uniforms` test fails. Run generate, then the tests.

## What is done and verified

1. **The core copy** (commits `aed42cf` … `d5886ca`). One rendering (PROCESS_VERSION 10), one process
   (`sidecar serve [FOLDER...]`, api and worker together), one image, one person, folders only. Removed: Immich
   timeline and adapter, sign-in, sharing, intake, virtual copies, soft proofing, ML masks and models, depth
   effects, sky, colour film / negatives / named stocks / look LUTs, HDR and panorama merge commands, per-version
   migrations, the `mobile/` tree (its in-browser RAW decoder now lives in `web/libraw`). Kept: RAW decode and GPU
   ingest, white balance, exposure, the Light controls, curve, mixer, colour grading, Texture / Clarity / Dehaze,
   detail (sharpen, denoise), defringe, lens correction, crop and upright, gradient and colour-range layers,
   retouch, Black and white, grain, history, snapshots, presets, copy/paste, export, XMP sidecars, the
   browser/server parity gate. `git log` in the copy lists what each commit took out.
   Verified at `d5886ca`: fmt, clippy, all tests, svelte-check 0 errors, build, parity, editor smoke (wide,
   narrow, `--fallback`), and Bayer renders identical to the original (mean and p99 ΔE 0.000 on NEF/ARW/CR2 × 4 edits).
2. **Light by region** (commit `2d7ea3d`): `tone.keepDetail` 0…100, default 0, slider "Keep detail" in the Light
   section. Described in `docs/DESIGN.md` §7 "Light, by region". Verified: all tests, clippy, svelte-check, build,
   parity 25/25, and renders of two real photos looked at by eye (`testdata/cache/keep/`). **Not verified in a
   browser** — see step 1.

## Findings

- **Highlights, the mechanism behind "what I want is not what the math gives".** Two separate things:
  1. *Texture flattens.* Highlights −100 sets the slope above +1½ stops to ¼, so a bright region's own
     contrast is quartered along with its level. Measured: a ±0.15-stop ripple keeps 41 % of its displayed
     swing. Keep detail 100 keeps all of it at the same level (engine test `light_by_region_keeps_a_regions_texture`).
  2. *Clipped areas turn grey.* The curve has no notion of where the sensor clipped. By the formula in
     `shaders/develop/light.wgsl`, a pixel 3.6 stops over grey lands about 1.65 stops over grey at −100 — a
     flat light grey where the eye expects white. On `_D5N3075.NEF` the blown window does exactly this, with a
     blue rim along the clip boundary, at Keep detail 0 and 100 alike. Keep detail does not touch this.
- **A bug in the original**: `web/src/lib/gpu/pack.ts` packed the defringe stream wrongly; fixed in the core.
  Worth porting back to the original.
- **`sidecar-dev develop` is not repeatable on X-Trans** (`DSCF5152.RAF`): two runs of the same command differ by
  mean ΔE ≈ 0.6, in the original as well. It is the devtools' LibRaw half-size path only; the server ingests on
  the GPU. Do not use that command as a reference for RAF files until it is fixed.
- `testdata/cache/File152.cr2` is rejected by LibRaw ("Unsupported file format"); use
  `library/2019/03.March/2019-03-12/IMG_1768.CR2` for Canon.
- Smoke scripts `color-range`, `local`, `upright`, `gradient`, `detail-layer`, `measure` depend on the subject
  of the photo they are given; their failures on arbitrary photos are not regressions (`detail-layer` and
  `measure` pass on `cm_5639.NEF`). Each needs a suitable photo named in its header.

## Steps

### 1. Finish verifying Keep detail in a browser — done (`5806f3e`)
`web/scripts/light-region-smoke.mjs` is written, committed, and has **never run**. Known fault: it fetches
`/api/assets/{key}/preview` with GET, but the route is POST with a JSON body `{ edit, colorSpace, longEdge }`
(`crates/api/src/lib.rs`, `fn preview`). Change `measure()` to POST the saved edit, start `./dev/serve`, run the
script on `cm_5639.NEF`. Done when it prints `ok: true`.

### 2. Give the owner the A/B for Keep detail
The owner decides colour and tone questions by eye, never from a statistic. Serve the core twice on two ports
with separate `SIDECAR_STATE_DIR`s, or simply one server and the slider. Propose three or four candidate
photos with bright textured regions (clouds, white fabric, snow) and their numbers, and wait for the owner's
pick. Ask one question: with Highlights −100, is Keep detail 100 closer to what you want than 0? Record the
answer in `docs/DESIGN.md` §7. Do not change the default before that.

**Prepared 2026-11-10, waiting on the owner.** Highlights −100, measured on 700-px renders (`sidecar-dev
develop`; fine = mean |difference| between neighbouring pixels where the rest render is above 128 of 255):

| Photo (under `library/`) | bright share | mean rest → k0 / k100 | fine rest / k0 / k100 |
|---|---|---|---|
| `2017/…/survey_5285.NEF` (clouds) | 97.9 % | 228.7 → 180.0 / 180.2 | 0.67 / 0.39 / 0.67 |
| `2018/…/d5test_3085.RAF` (sunset) | 74.8 % | 186.6 → 150.8 / 151.5 | 0.85 / 0.50 / 0.76 |
| `2025/…/hilite-d5-doorway-4pc.NEF` (cat, window) | 27.2 % | 81.9 → 69.7 / 70.2 | 3.15 / 1.73 / 2.13 |
| `2025/…/hilite-d5-sky-8pc.NEF` (blown sky) | 27.2 % | 93.3 → 79.6 / 80.0 | 2.51 / 1.61 / 1.90 |

Sheet sent to the owner: `testdata/cache/keep-candidates.jpg` (rest | k0 | k100 per row). Keep detail
restores the clouds' texture fully at the same level. Two things it does not fix show up in the same renders,
and both belong to step 3: blown sky turns to a flat light grey (`hilite-d5-sky`, `hilite-d5-window`), and the
clipped sun in `survey_5285` becomes a **saturated magenta patch** at −100 (pale pink at rest). That is the
highlight reconstruction's colour being pulled into view, not something Keep detail causes.

### 3. Isolate the "clipped turns grey" behaviour, then propose — do not build first

**Progress, 2026-11-10.**
- *Use `sidecar-dev ingest`, not `develop`, for anything about highlights.* `develop` decodes through LibRaw's
  own demosaic (`develop_linear`), without the GPU ingest and highlight reconstruction the server runs. The
  Keep detail sheet in step 2 was made with `develop`; remake it with `ingest` before showing it again.
- *The magenta sun was a bug, now fixed* (DESIGN.md §5, step 8): the clip level ignored a channel saturating
  below the others. Only `survey_5285.NEF` (Nikon D7000) changes among the test files. Worth a scan of one
  blown frame per camera body in the owner's library with `sidecar-dev levels` (read-only) to see which other
  bodies saturate per channel.
- *Grey is confirmed on real reconstruction*: with the magenta gone, the reconstructed sun area at Highlights
  −100 is a flat light grey (`testdata/cache/clip-fix-survey.jpg`, right). Sub-steps 1–2 below still stand for
  the numbers; the remedies in 4 are unchanged.
- *The mechanism, from the code* (`shaders/client/develop.wgsl`, the fade to neutral; `rcd_rb_green.wgsl`, clip
  coverage):
  1. A pixel's alpha is 1 when any sample in its 2×2 neighbourhood saturated, so it covers partly clipped
     pixels as well as fully clipped ones; the downsample averages it into a fraction at the edges.
  2. The develop pass fades colour to neutral by that alpha, after the tone map: an area the sensor did not
     measure renders without colour. That was chosen when such areas always rendered at white (DESIGN §7
     "What a blown highlight does", PROCESS_VERSION 5), where neutral is what white looks like anyway.
  3. The light curve has no notion of clipping: Highlights −100 takes a pixel at the clip level, 3.63 stops
     over grey, to about 1.65 stops over grey. Neutral plus dimmed is the flat grey.
  4. The "blue rim" on `_D5N3075.NEF` is measured light around the clipped window: its blue is the scene's
     (daylight through the window under an indoor white balance), visible at rest as a pale cyan edge and
     plainly once Highlights dims everything. It reads as a rim because the interior beside it has had its
     colour removed, not because the edge is wrong.
- *Remedies to put to the owner* (crops: `testdata/cache/keep3/` at rest, k0, k100; `clip-fix-survey.jpg`):
  a. **The clip stays white.** Highlights compresses the measured range only: alpha-covered pixels keep the
     level the curve gives the clip point at rest (display white). Closest to "the sensor saw at least this
     much"; the rim stays the pale edge it is at rest. Risk: a step in level where measured meets clipped.
  b. **The clip takes its surroundings' colour.** Keep the curve, but fill unmeasured pixels with the chromaticity
     of the measured pixels around them (the reconstruction's estimate already carries one) instead of
     neutral. A darkened blown sky comes out pale blue, not grey. Risk: colour that was never measured.
  c. **Both.** a for level, b for the transition from measured to clipped.
  Build the chosen one behind an edit field that defaults to today's rendering, as Keep detail does.

1. Use `sidecar-dev levels <file>` to find where the sensor clips, in stops over grey, on `_D5N3075.NEF`.
2. Render Highlights 0 / −50 / −100 and read the window's output level. Confirm the 1.65-stop figure above.
3. Find what draws the blue rim: render with highlight reconstruction off and on (ingest), and with the fade
   to neutral (DESIGN §7, "The fade to neutral") inspected at the boundary.
4. Write the owner a short note with the crops and two candidate remedies, both physically honest:
   a. *Clip-aware curve*: a clipped sample is a lower bound on the light, not a measurement, so the curve
      should not darken it — Highlights compresses the measured range up to the clip level and leaves the
      clip level at display white.
   b. *Leave the curve, fix the boundary*: keep grey, remove only the rim.
   Let the owner choose. Build the chosen one behind a parameter defaulting to today's behaviour.

### 4. Stage-1 leftovers (small, mechanical) — done
NOTICE, THIRD_PARTY_NOTICES and deny.toml carry only what the core uses (`cargo deny check licenses` ok);
`crates/color/film-data/` deleted; stale Immich/phone wording reworded (the XMP field `immichAssetId` is kept so
older sidecars round-trip); no orphan shaders were found; `the_editors_whites_zero_is_the_default_white_point`
ties the two constants. The original list:
- `deny.toml`, `NOTICE`, `THIRD_PARTY_NOTICES.md`: drop entries for crates and projects the core no longer
  uses; run `./dev/run cargo deny check licenses`.
- `grep -rni "immich\|mobile" --include=*.rs --include=*.ts --include=*.svelte --include=*.html --include=*.mjs .`
  and fix stale wording (known: `crates/shaders/src/lib.rs`, `web/src/app.html`, `web/src/lib/gpu/ingest.ts`,
  `web/src/lib/local/preview.ts`, `web/src/lib/local/raw.ts`, the edit page, `web/scripts/export-smoke.mjs`).
- Look for WGSL files nothing `requires:` any more and delete them.
- Add a Rust test that `WHITE_ZERO_EV` in `web/src/lib/state/edit-view.ts` equals `DEFAULT_WHITE_EV` (3.63).

### 5. Rendering on non-NVIDIA systems — measure first — first pass done
Measured on lavapipe, D3D12 enabled, the adapter reported and a software adapter flagged in the editor;
results and the remaining work (tiled export, pipeline cache, adaptive proxy, real hardware) are in
`docs/PORTABILITY.md`. The original list:
1. Baseline without the GPU: `SIDECAR_GPU=none ./dev/run cargo test --workspace` (lavapipe). Note what fails
   and how long ingest, develop and export take on one 45 MP file.
2. List every optional wgpu feature and limit the engine asks for (`grep -rn "Features::\|Limits" crates/engine`).
   For each, either drop it or add a fallback, so Intel, AMD, Apple and software adapters all start.
3. Adapter choice: prefer a discrete GPU, accept integrated, fall back to software with a visible notice; report
   the chosen adapter in `/api/capabilities`.
4. Memory: integrated GPUs share system RAM. Tile the full-resolution export, and size the editing proxy from
   the adapter's limits rather than a constant.
5. Start-up: create pipelines once, asynchronously, and keep a pipeline cache on disk in the state directory.
6. The server CPU has no AVX2 and nothing may depend on CUDA or any proprietary runtime — Vulkan/wgpu only.
7. Write what was measured and decided to `docs/PORTABILITY.md` (`dev/run` already refers to it).

### 6. Running without a server install — route 2 done, route 1 designed
The single binary works (`cargo build --release -p sidecar --features embed-web`; `sidecar` alone serves
~/Pictures and opens the browser). The browser-alone design, mapped route by route, is `docs/SERVERLESS.md`.
The original notes:
Two routes; both keep the one codebase, neither is tied to a distribution or an app store.
1. **In the browser alone (desktop and mobile).** `web/src/lib/local/` already holds a local backend and
   `web/libraw/` an in-browser LibRaw (CDDL-1.0 header kept; `web/libraw/build.sh` needs emsdk, which the dev
   image lacks — the `Dockerfile`'s `BROWSER_RAW=1` stage builds it). Steps: build the wasm; make the app pick
   the local backend when `/api/health` is absent; open files with the File System Access API where it exists
   and a plain file input elsewhere; keep edits in OPFS/IndexedDB and offer the `.xmp` as a download; add a
   service worker and a web manifest so it installs and runs offline; host the static build anywhere.
   Check with `web/scripts/raw-parity.mjs` that the browser's decode matches the server's.
2. **One file to run (desktop).** Embed `web/build` in the `sidecar` binary (`rust-embed` or `include_dir`,
   both MIT/Apache — add to `NOTICE`), so `sidecar serve ~/Pictures` needs no `--web`, and open the default
   browser on start. Ship static builds per platform from CI. No installer, no daemon.
Write the design and what works to `docs/SERVERLESS.md` (comments already refer to it).

### 7. The Lightroom assessment — done: `docs/ASSESSMENT.md`
Write `docs/ASSESSMENT.md` (DESIGN §7 already points to its "Highlights" heading). Suggested shape:
1. *What Sidecar does by a sounder method*: scene-referred light throughout; controls defined in stops on
   luminance with colour ratios kept; one WGSL pipeline for browser and server held together by a ΔE gate; edits
   as open XMP sidecars beside the files; nothing proprietary.
2. *At parity or close*: the list of kept features in "What is done" above — check each in the running editor
   before claiming it.
3. *Missing for a Lightroom user*: a catalogue (search, keywords, ratings, collections); subject/sky masks and
   brush masks (model masks were removed from the core; a brush is not there); noise reduction of the modern
   learned kind; HDR and panorama merge (in the original, not the core); camera-matching profiles; print and
   soft proofing; tethering; device sync.
4. *The two hard problems*: licensing (what may be ported, what must be written from papers — the CLAUDE.md
   list) and highlights (findings above, steps 2–3).
Verify every claim against the code or the running app; mark anything unverified as such.

### 8. Optional modules — done: `docs/MODULES.md`
Write `docs/MODULES.md`: one short entry per thing the core dropped (film, ML masks, depth, Immich, sign-in and
sharing, merges, soft proofing), saying where it lives in the original and what it would plug into here.

### 9. Rewrite the copy's documents
Cut `HANDOFF.md`, `ARCHITECTURE.md`, `DESIGN.md`, `ROADMAP.md`, `INSTALL.md`, `README.md`, `CLAUDE.md` down to
what the core is. `DESIGN.md` is 2,400 lines, the first 980 a build log: keep the specification, move the log
out. Fold this file's "Findings" into `HANDOFF.md` and delete this file when its steps are done.

## Suggested order
1 → 2 (hand to the owner, keep working while they look) → 4 → 3 → 5 → 6 → 7 → 8 → 9.
