# Integration plan — the modules come back onto the core

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

**Finished.** Its phases 0–4 were merged as pull requests #1–#6, and what lay past its STOP line went into
[part 2](INTEGRATION-PLAN-2.md). It is kept as a record. The repository it names, `LeoSavard/immich-editor-core`,
is now [LeoSavard/tonality-editor](https://github.com/LeoSavard/tonality-editor), public since 2026-12-04.

Written 2026-11-11 for whoever carries it out (an agent on this machine). Work top to bottom. Each phase is one
branch and one pull request in `LeoSavard/immich-editor-core`. **Stop at the line marked STOP** and report; what
lies past it needs decisions that are not yours to make.

## 0. What this is, in five lines

- **The core** is this repository (`/home/leosavard/Claude/sidecar-core`, GitHub `LeoSavard/immich-editor-core`,
  private): the raw developer alone. It was cut from the full build and then reshaped.
- **The full build** is `LeoSavard/sidecar-immich` (`/home/leosavard/Claude/sidecar`, `origin/main` at 4eba68d).
  It runs in production. It equals the core's starting point plus one research document.
- **The goal:** the core becomes the base; every module the core left out comes back *on top of it*, one at a
  time, so shared code exists once. When "core plus all modules" matches the full build, the deployed image
  switches to it. Until then the full build is not touched.
- **Why:** rendering changes (today: Highlights by region, clipped highlights in colour, `PROCESS_VERSION` 11)
  are made once, in the core, and reach the full build by this route — not by porting.
- `docs/MODULES.md` lists every module, where it lives in the full build and where it plugs in here.

## 1. Rules that hold throughout

Read `CLAUDE.md`, `docs/HANDOFF.md` and `docs/ARCHITECTURE.md` first. Then:

1. **The full build is read-only.** Never commit, push, or edit in `/home/leosavard/Claude/sidecar` or on
   `sidecar-immich`. Read its code with `git -C /home/leosavard/Claude/sidecar show origin/main:<path>` (the
   working tree there may be on another branch). Copying its code here is the point: same owner, same licence.
2. **Never touch** the containers `sidecar-serve-main` and `sidecar-sidecar-*`, the Immich containers, or
   anything under `/mnt/storage/` (read only). Never assume port 8090 or 8091; `./dev/serve` prints its port.
3. **Build and test only in the dev container:** `./dev/run <command>`. The shell's working directory resets
   between commands, so start each with `cd /home/leosavard/Claude/sidecar-core &&`.
4. **Licensing** as in `CLAUDE.md`. Each returning module brings its third-party projects back into `NOTICE`
   and the hand-kept part of `THIRD_PARTY_NOTICES.md` (the full build's copies have the text), and must pass
   `cargo deny check licenses`.
5. **One branch per phase**, named for the module (`module-luts`, …), off the latest `main`. Push the branch,
   open a pull request against `main`, wait for CI, and merge it yourself with a merge commit once CI is green
   and section 4's checklist is complete. Never push to `main` directly. Never force-push.
6. **Commits** end with the `Co-Authored-By` and `Claude-Session` lines your session's instructions give.
7. **Decisions already made by the owner — do not reopen:**
   - The old process-version migrations do **not** come back. Edits made before the core need not keep their
     look. Migrations are only for rendering changes made from here on (baseline: `PROCESS_VERSION` 11).
   - The highlight change is not ported to the full build.
   - Colour and tone questions are decided by the owner's eye, on an A/B, never by a statistic.
8. **A returning module must not move a pixel of the core.** With the module's edit fields at their defaults
   the render is bit-identical to `main`: the existing 25 parity cases keep passing with unchanged fixtures.
   Do not bump `PROCESS_VERSION` or `INGEST_GENERATION` in any phase of this plan. If a module seems to need
   it, that is a STOP.
9. If something here contradicts what you find in the code, trust the code, note the difference in the pull
   request, and carry on if the intent is clear. If the intent is not clear, stop and report.

## 2. How a module is built in (the design — follow it, do not redesign it)

Two builds come out of one codebase: the **core** (default features) and **full** (every module).

**2.1 What is feature-gated and what is not.**

- *Never gated:* the edit types (`EditParams` and its parts in `crates/color`), their generated TypeScript,
  shaders, uniform structs, and all web code. There is one web build and one set of generated files. A module's
  edit field (for example `lut`) exists in every build and is omitted from JSON at its default.
- *Gated behind a cargo feature named for the module:* server code — API routes, worker jobs and passes,
  devtools commands, whole crates — and their dependencies. The feature is declared on each crate that holds
  such code (`tonality-api`, `tonality-worker`, `tonality-devtools`, `tonality`), and `tonality`'s feature turns on
  the others'. `tonality` and `tonality-devtools` also get a `full` feature listing every module so far.
- A build **without** a module that meets an edit **using** it keeps the field and skips the effect — the
  rule the core already applies to a mask layer naming a model mask (`crates/worker/src/masks.rs`). Add a test
  for "kept and skipped" with each module: load, save, and the field is still there.

**2.2 How the editor knows.** `GET /api/capabilities` today relays the worker's answer (`gpu`). Extend it once,
in phase 0: the API adds `"modules": [...]`, the names of the module features compiled in (a `const` slice built
with `cfg!(feature = "…")`), merged into the relayed JSON. In the web app, one helper
(`web/src/lib/modules.ts`: `hasModule(capabilities, name)`) answers; absent capabilities means "show
everything", as `offered` in `web/src/routes/edit/[key]/+page.svelte` already assumes for `gpu`.

**2.3 Where a module's web code goes.** In `web/src/lib/modules/<name>/` (components, its fetch helpers). The
edit page and the home page import from there and render behind `hasModule`. Do not restructure the edit page
(1,800 lines); add the smallest hook that works: a section through `allSections`/`allGroups` and `offered`,
a control inside an existing section, or a button in the toolbar. A new section also goes in
`web/scripts/editor-smoke.mjs`'s `GROUP`.

**2.4 Both builds are tested.** CI and the local gate run the Rust tests twice: default features, and with
`full` on `tonality` and `tonality-devtools`. Parity runs on the full build (its cases include the core's 25).
The smoke scripts for a module run against `./dev/serve` built with `full` (phase 0 adds the switch).

**2.5 Docs.** When a module lands: move its row in `docs/MODULES.md` from "left out" to a new table "Modules
present" (feature name, crates touched, parity cases, smoke script); bring its section of the full build's
`docs/DESIGN.md` across; add a short entry to `docs/history/BUILD-LOG.md`; update `docs/HANDOFF.md` ("At the
last commit" and the list of modules in and out).

## 3. The gate (run all of it before every pull request)

```sh
cd /home/leosavard/Claude/sidecar-core
./dev/run sh -c 'cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace'
./dev/run sh -c 'cargo clippy --workspace --all-targets --features tonality/full,tonality-devtools/full -- -D warnings && cargo test --workspace --features tonality/full,tonality-devtools/full'
./dev/run sh -c 'cargo deny check licenses'
./dev/run sh -c 'cd web && npm run -s generate && npx svelte-kit sync && npx svelte-check --tsconfig ./tsconfig.json --output machine && npm run -s build'
git status --short     # generate must leave nothing modified: generated files are committed
# parity, as in docs/HANDOFF.md "How to work", with the devtools built with its `full` feature
# smoke: editor-smoke.mjs on cm_5639.NEF, plus the module's own script, against ./dev/serve
```

(The exact `--features` spelling depends on the package names; `cargo metadata` has them. Adjust the lines
above once in phase 0 and write the working commands into `docs/HANDOFF.md`.)

Pitfalls already met — save yourself the time:

- `./dev/serve` prints `editor: http://127.0.0.1:<port>` **before** it is ready. Wait until `curl` on that URL
  answers. Stop it with `docker stop tonality-serve-main` when done. Smoke scripts run with
  `TONALITY_DEV_EXTRA="--network host" ./dev/run sh -c "cd web && node scripts/<name>.mjs http://127.0.0.1:<port> …"`.
- `./dev/run` fails after an NVIDIA driver update: regenerate the CDI spec, or use `TONALITY_GPU=none`.
- The container has neither ImageMagick nor PIL; the host has `magick` and `montage`.
- Render anything about highlights with `tonality-dev ingest`, never `tonality-dev develop`.
- A UI change is not done until it has been seen working in a browser (Playwright against `./dev/serve`).
- Test photos are git-ignored copies under `testdata/cache/library/`. A smoke script written for one subject can
  fail on another without that being a regression; the full build's `docs/HANDOFF.md` and each script's header
  say which photo it wants. If a needed photo is missing, propose candidates to the owner; do not pick one.
- If the develop uniform grows: `DEVELOP_UNIFORM_BYTES` in `web/src/lib/color/pack.ts`, `npm run uniforms`,
  and `docs/ARCHITECTURE.md`'s checklist for a develop control. (No phase before STOP should need this.)

## 4. Checklist for every phase

1. Branch off `main`. Read the module's files in the full build (listed in the phase) and its pull request
   there (`gh pr view <n> --repo LeoSavard/sidecar-immich`) for what it does and how it was checked.
2. Bring the files across. Prefer the full build's code as it is; adapt only where the core differs (the core
   has no Immich, no accounts, one person; asset keys come from folders). Keep each file's SPDX header.
3. Put server code behind the module's feature (2.1). Types, shaders and web code are not gated.
4. Web code under `web/src/lib/modules/<name>/`, shown through `hasModule` (2.2, 2.3).
5. Tests: the module's unit tests from the full build; "kept and skipped" without the feature; its parity
   case(s) from the full build's `crates/devtools/src/parity.rs`; its smoke script from `web/scripts/`.
6. Section 3's gate, all of it, both builds.
7. In a browser against `./dev/serve` (full): use the feature once by hand through Playwright and take a
   screenshot into `testdata/cache/shots/`. Then check the **core** build shows no trace of it.
8. Docs (2.5), `NOTICE`, `THIRD_PARTY_NOTICES.md`, `deny.toml`.
9. Pull request: what came across, what was adapted and why, the gate's results, the screenshot's path, and
   anything you were unsure of. Merge when CI is green.

## 5. The phases

### Phase 0 — groundwork (no module yet)

1. **CI.** The first run on this repository failed twice at `apt-get install` (Ubuntu's mirror, not our code).
   Rerun it: `gh run rerun 43038961942 --repo LeoSavard/immich-editor-core --failed`. If it still fails, make
   the two install steps in `.github/workflows/ci.yml` retry (a small shell loop, three tries, with
   `apt-get update` inside the loop). Get one green run on `main`'s content before anything else.
2. `Cargo.toml`: `repository` still names `sidecar-immich`; point it at `immich-editor-core`. Check
   `README.md`, the workflows `binary.yml` and `image.yml`, and `docs/` for the same stale name. Do **not**
   let `image.yml` publish over the full build's image name; if it would, disable its push and say so.
3. The `full` feature on `tonality` and `tonality-devtools` (empty for now), and CI running tests for both
   builds (2.4). A switch for `./dev/serve` to build with it (an environment variable, `TONALITY_FEATURES=full`).
4. `modules` in `/api/capabilities` and `web/src/lib/modules.ts` (2.2), with a unit test on each side: the
   core build answers an empty list.
5. `docs/MODULES.md`: add the empty "Modules present" table and a paragraph stating section 2's rules.
   `docs/HANDOFF.md`: point to this plan.

Done when: CI green for both builds, no visible change in the editor, parity 25 of 25.

### Phase 1 — look LUTs (feature `luts`; full build's pull request #82)

A `.cube` file as a look, applied by its own pass **after** develop. It does not touch the develop uniform.

- From the full build: `crates/color/src/lut.rs` (428 lines; parser, `LookLut`, `LutSpace`),
  `crates/worker/src/luts.rs` (113), `crates/api/src/luts.rs` (260), `shaders/common/lut3d.wgsl`, the look
  pass in the client and server shader directories (find it from `lut3d`'s `//! requires:` users),
  `web/src/lib/luts.ts`, `web/src/lib/ui/sections/LutControls.svelte`, `web/scripts/lut-smoke.mjs`, the
  `lut` field of `EditParams`, routes `/api/luts` and `/api/luts/{id}`, and the parity case built from
  `parity_lut()`.
- `EditParams.lut` is not gated; `LookLut.ts` and `LutSpace.ts` are generated and committed.
- The full build's LUT work sat on top of Defringe, which the core already has. Where the full build's pass
  order matters, it is: retouch spots → lens → defringe → camera profile → develop → look LUT.
- Where LUT files live in a build without accounts: follow what the full build does for a single person; if it
  keys them per user, use the core's state directory instead and say so in the pull request.

Done when: section 4, the `lut` parity case within the gate, `lut-smoke.mjs` passing.

**After this phase, write a ten-line note for the owner in the pull request**: how the extension hooks turned
out in practice (2.2, 2.3) and anything awkward. Then continue; do not wait for an answer.

### Phase 2 — soft proofing (feature `proof`; pull request #83; needs phase 1)

- From the full build: `crates/api/src/proof.rs` (504 lines), `web/src/lib/proofs.ts`,
  `web/src/lib/ui/ProofControls.svelte`, `web/scripts/proof-smoke.mjs`, routes `/api/proofs/{id}` and
  `/api/proofs/{id}/table`, and the export path's proofing option.
- Dependencies: `lcms2 = "6"` and `lcms2-sys = { version = "4", features = ["static"] }` (LittleCMS, MIT;
  vendored C sources always, never the system library). Both optional, behind `proof`. Add LittleCMS to
  `NOTICE` and `THIRD_PARTY_NOTICES.md`. Check `cargo deny`.
- The full build has Rec.2020 export meeting the proof code ("a soft proof in it proofs with the LittleCMS
  profile built from its primaries"). Check whether the core kept Rec.2020 export (`grep -rn "Rec2020\|rec2020"
  crates/color crates/worker`); if not, leave that branch out and note it.
- The owner has not yet supplied a printer profile to check against a print. Use the profile the full build's
  tests use. Do not claim print accuracy.

### Phase 3 — virtual copies (feature `copies`; pull request #86)

- From the full build: `crates/api/src/copies.rs` (153 lines), `web/src/lib/ui/VirtualCopies.svelte`,
  `web/scripts/copies-smoke.mjs`, and whatever it adds to the XMP history and the asset key.
- Read first how the core's asset keys and XMP history differ from the full build's (`crates/api/src/folders.rs`,
  `crates/xmp`). The full build resolved keys through `resolve.rs`, which the core does not have. If copies
  cannot be expressed on the core's keys without changing the key format, that is a STOP for this phase only:
  write up the options, skip to phase 4.

### Phase 4 — multi-frame merges (feature `merge`; pull requests #67, #68, #69, #70, #71)

- From the full build: the crate `crates/merge` (about 4,000 lines: `align`, `blend`, `hdr`, `hdri`, `pano`,
  `focus`) as a new workspace member, optional dependency of `tonality-devtools` (and of the worker only if the
  full build's worker uses it), and the devtools commands that drive it.
- The core already has the reader (`crates/raw/src/linear_dng.rs`) and a writer (`crates/raw/src/dng_write.rs`):
  compare the writer with the full build's before bringing anything of it across.
- HDRIs wrote OpenEXR through `exr` (BSD-3-Clause): `NOTICE`, `THIRD_PARTY_NOTICES.md`, `deny.toml`.
- In the full build these are tools ("tool; editor to come"): no editor UI exists. Bring the tools and their
  tests; build no UI.
- The owner has not supplied a 360° set or a focus stack; those two were never tested end to end. Carry their
  unit tests, and say plainly in `docs/MODULES.md` what remains untested.

### Small items, after phase 4 if all went well

- **Subject-weighted focus peaking** needs model masks: leave it.
- **`rendering-update-smoke.mjs`, `folder-limit-smoke.mjs`, `peaking-smoke.mjs`** exist only in the full build.
  For each: if what it tests exists in the core, bring the script and run it; otherwise leave it.
- Update `docs/HANDOFF.md` with where things stand and the parity count.

---

## STOP — do not start these; report instead

Everything below needs a decision from the owner or a design this plan does not contain. When phases 0–4 are
merged (or blocked), write the report of section 6 and end.

1. **Film** (colour film, named stocks, developers, slide film, negatives; `FilmSection.svelte`,
   `crates/color/src/{stock,film_data,developer,slide}.rs`, `shaders/develop/{stock,developer,slide}.wgsl`).
   It lives **inside** the develop pass: the full build's develop uniform is twice the core's (84 lines of
   generated WGSL against 42). Under rule 2.1 its shader stages and uniform fields would be compiled into every
   build, which makes "the core" no longer small; the alternative is composing the develop shader per build,
   which doubles the parity surface. That choice is the owner's. Licensed ISO numbers must stay out of the
   repository and load at runtime.
2. **Depth effects** (lens blur, haze by depth): same question as film, and they need model masks first.
3. **Model masks** (`crates/ml`, 24,000 lines on burn; `crates/worker/src/{ml,models}.rs`; `mask_refine.rs`;
   Settings → Models; colour ranges' skin and hair-edge refinement). Heavy dependencies, model weights with
   their own licences, two MPL-2.0 crates `deny.toml` must allow by name, and no CUDA ever (Vulkan/wgpu only;
   the server's CPU has no AVX2). Needs a plan of its own.
4. **Immich** (timeline, albums, sign-in and accounts, sharing, intake, picks; `immich.rs`, `session.rs`,
   `store.rs`, `resolve.rs`, the `signin`, `setup` and `pick` routes). It changes who the user is and where
   photos come from, and Immich's code is AGPL-3.0: HTTP API only, nothing copied. Needs a plan of its own.
5. **Switching the deployed image** to core-plus-modules, and anything on `sidecar-immich`.
6. Anything that would bump `PROCESS_VERSION` or `INGEST_GENERATION`, or change a default rendering.

## 6. The report to leave when you stop

In `docs/HANDOFF.md` (committed) and as your final message:

- Each phase: merged (pull request number) or blocked (why, and the options).
- The gate's last results for both builds; the parity count; which smoke scripts ran and on which photos.
- What was adapted from the full build's code and why.
- What was not tested, said plainly.
- For film, the measured cost of each option if you looked (uniform bytes, shader lines) — measure only, do
  not build.
