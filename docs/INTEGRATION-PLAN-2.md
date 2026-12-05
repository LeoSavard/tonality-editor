# Integration plan, part 2 — past the STOP line

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

**Finished.** Its phases were merged up to the audit (#21); its last phase, switching the deployed image, was
replaced by [part 3](INTEGRATION-PLAN-3.md). It is kept as a record. The repository it names,
`LeoSavard/immich-editor-core`, is now [LeoSavard/tonality-editor](https://github.com/LeoSavard/tonality-editor),
public since 2026-12-04.

Written 2026-11-11 for whoever carries it out (an agent on this machine). It continues
[`INTEGRATION-PLAN.md`](INTEGRATION-PLAN.md), whose phases 0–4 are merged (pull requests #1–#6): look LUTs,
soft proofing, virtual copies and the multi-frame merges are back. This part covers what that plan left behind
its STOP line: film, model masks, depth effects, Immich, and switching the deployed image. Work top to bottom
within a track. Each phase is one branch and one pull request in `LeoSavard/immich-editor-core`. **Stop at each
line marked STOP** and report.

## 0. Where things stand, and what the owner decided

- **Production runs on Immich**: the deployed configuration has an `[immich]` block and Immich-mapped roots.
  The image cannot switch before the Immich module is back.
- **Production holds 34 edited photos** (sidecars carrying the `sc:` namespace, counted 2026-11-11). By a
  rough text search about 10 mention film, 6 masks or black and white, 2 lens blur. The core's XMP writer keeps
  fields it does not know, so opening one in a build without the module loses the effect, never the data.
- **"Film" is four things inside the develop pass**: negative inversion; black and white's developers and
  named stocks; colour film (spectral slide, halation, grain per dye layer); alternative processes (cyanotype,
  tintype). Together 11 `vec4f` uniform fields, 176 bytes (the develop uniform goes from 416 to 592), and
  three texture bindings. The rest of the full build's 608 bytes is old process-version switches
  (`hl_strength`, `highlight_bleach`, `tone_shape`), which do not return.
- **Film cannot be copied across as it is.** The full build's film code leans on those switches, and the
  core's light controls now work by region. Film is re-fitted onto `PROCESS_VERSION` 11.

Decisions made by the owner on 2026-11-11 — do not reopen:

1. **No migration of old edits, at all.** The owner's 34 edits will render with today's process. Rendering
   them in both builds side by side (phase 9) is a diagnostic, to see whether something is not working as
   expected; it is not a gate and nothing is to be matched.
2. **History can be deleted from a node**, in the app (phase H below). This is how a photo is reset.
3. **Modules stay in this repository**, as cargo features of one codebase (part 1, section 2). No separate
   repositories, no plug-in loading.
4. **Film's engine is in every build; named stocks are data, never code.** The repository ships no named
   stock. A stock is a file in a standard format, imported into the install's permanent files, and shared
   separately at its owner's discretion. The app carries no decoder for any maker's datasheet: building a stock
   file from a sheet is done outside the app, by hand or by an agent, along a documented path (phase 5).
   Adding a stock never needs a rebuild.
5. **Model masks as the full build did them**: burn's two MPL-2.0 crates (`buildid`, `colored`) are allowed
   by name, and the `-ml` image ships the weights of the four models (phase 6).

## 1. Rules

Part 1's sections 1 to 4 hold unchanged: its rules, how a module is built in, the gate, and the checklist for
every phase. In particular: the full build (`/home/leosavard/Claude/sidecar`, `sidecar-immich`) is read-only
and read with `git -C /home/leosavard/Claude/sidecar show origin/main:<path>`; never touch the running
containers or write under `/mnt/storage/`; build only with `./dev/run`; one branch per phase off the latest
`main`; never push to `main`, never force-push.

Changed or added here:

1. **Merging.** The last session's permission settings refused merges, and back-to-back merges of stacked
   pull requests landed them in their bases instead of `main` (hence #6). So: open each pull request against
   `main`, not against the previous phase. If a phase needs the one before it, wait until that one is merged.
   If merging is refused, leave the pull request open, say so, and go on to a phase that does not depend on it.
2. **Rule 8 of part 1, restated for modules that live in the develop pass.** With a module's fields at their
   defaults the render is bit-identical to `main`, in both builds: the existing parity cases pass with
   **unchanged fixtures**. A uniform that grows changes `DEVELOP_UNIFORM_BYTES` and the generated WGSL, which
   is expected; a fixture image that changes is a STOP.
3. **No bump of `PROCESS_VERSION` or `INGEST_GENERATION`.** A module adds stages that do nothing at their
   defaults; it does not change what an existing edit renders.
4. **Colour and tone are decided by the owner's eye**, on an A/B served on two ports. Where a phase says
   "A/B", build it, send it, and carry on with work that does not depend on the answer.
5. **Named products use only their own published data** (the maker's datasheet, a standard). A stock whose
   sheet does not cover what the model needs is refused, not completed by guessing. Generic things (a generic
   developer, a cyanotype) may be approximated from published characteristics.
6. **ML and GPU work runs on Vulkan through wgpu only.** No CUDA, no cuDNN. The server's CPU has no AVX2.
7. **Immich's source is AGPL-3.0.** Talk to its HTTP API; copy nothing from it.

## 2. The order

```
H   Delete history from a node        core feature, first, on its own
A   5 film → 6 model masks → 7 depth  rendering track
B   8 Immich                          can run beside track A: mostly different files
    9 audit → 10 switch               when A and B are both in
```

Tracks A and B touch mostly different files (`crates/color`, `shaders/`, the edit page against `crates/api`,
the home page), so two sessions can work them at once, each off `main`. One session alone does A, then B.

---

## Phase H — delete history from a node (core, no feature)

A photo's history is a tree of nodes in its XMP (`crates/xmp/src/history.rs`: `commit`, `checkout`,
`set_label`, virtual copies). Nothing removes a node today.

- **One operation: "delete everything after this node".** Every descendant of the node, on every branch, is
  removed, and the photo is checked out at the node. On the first node this is the reset: the photo is left
  with its one untouched node. It is done in the app; nobody should need to remove an XMP file by hand.
- **What points into the deleted part goes with it**: a virtual copy whose head is a deleted node, a labelled
  snapshot on one. The confirmation names them ("also removes the copy 'Mono' and the snapshot 'Before
  crop'") and says the deletion cannot be undone once done.
- Read how nodes store their edits (`version_of`, `edit_of`) before writing it: if a node is stored as a
  difference from its parent, removing descendants is safe and removing anything else is not — which is why
  the operation is "after this node" and never "this node".
- The record of exported renderings (`exported_etags`) is about files that exist outside the sidecar: keep it.
- API: one route beside the history's others in `crates/api`. Web: an entry on a history node's menu.
- In a build without `copies`, copies are kept through every save (part 1, phase 3); deleting must still
  remove a copy whose head is gone, or the sidecar is left naming a node that no longer exists. Test it.
- Tests: unit tests in `crates/xmp` (a branch, the whole tree, a copy's head inside, a label inside, the first
  node); a smoke script `history-delete-smoke.mjs`; seen in a browser.

Done when: the gate passes, and a photo with a branched history can be reset from the editor.

---

## Track A — rendering

### Phase 5 — film (feature `film`)

**The split.** Under part 1's rule 2.1 the film stages, their uniform fields and their web code are in every
build. They are inert without a stock or a film setting. What the `film` feature gates is the server side: the
stock store and its routes, and the worker's profile building. The core build therefore shows no film
controls and renders an edit naming a stock as if it named none (kept and skipped).

Four pull requests, in this order, each off `main` once the one before is merged.

**5a — the film negative** (full build's pull request #80). `EditParams.negative`, `Negative::uniform`, the
inversion at the top of `shaders/client/develop.wgsl` and its server twin, `negative-smoke.mjs`, the parity
case. One uniform field. It is the smallest change that grows the develop uniform, so it proves the route:
follow `docs/ARCHITECTURE.md`'s checklist for a develop control, and confirm the 25 core fixtures are
unchanged before going further. If they are not, STOP.

**5b — the stock format, the store, and black and white's stocks and developers.**

- *The stock file.* Define one format, versioned, as JSON, with its Rust type in `crates/color` (ungated,
  generated to TypeScript like the edit types). It carries what the model takes and nothing derived from it:
  - identity: an id, the name as the maker writes it, the maker, and the sheet it was read from (title,
    publication number, date, URL);
  - black and white: the spectral sensitivity or spectrogram (sampled 380–730 nm at 10 nm, as `SAMPLES`
    has it) and the characteristic curve as points (log exposure, density), with the developer and time
    the sheet's curve was made with;
  - colour: per layer the characteristic curve and spectral sensitivity, and the three dyes' spectral
    densities;
  - per quantity, the range the sheet actually covers.
  The full build fits a curve's toe, straight line and shoulder outside the program
  (`film-data/sheets/fit.py`, giving `stock::Curve`). The fit moves into `crates/color`, so a file holds the
  sheet's points and the app derives the rest. Check the fitted values for the four known stocks against the
  constants in the full build's `stock.rs`.
- *Validation on import* (rule 5): refuse a file whose data does not cover what the model needs, saying which
  quantity and which range; refuse an unknown format version. Never extend a curve or a spectrum by holding
  its last value.
- *The store* (feature `film`): files under the state directory, one set for the install; routes to list,
  import, export (download the file as it was imported) and delete, shaped like `/api/luts` in
  `crates/api/src/luts.rs`; the worker reads the same files. An edit naming a stock the install does not have
  is kept, rendered without it, and the editor says the stock is missing — as a missing LUT is handled.
- *The browser.* In the full build the packer runs `tonality_color`'s film code in wasm with the stocks
  compiled in. It now takes the stock's data from the server. Keep the packer synchronous: fetch and cache a
  stock when an edit names it, as `web/src/lib/film.ts` does for slide profiles.
- *The engine*: `crates/color/src/{stock,developer}.rs`, `shaders/develop/{stock,developer}.wgsl`, the
  adjacency map's passes (`shaders/client/density_{down,blur}.wgsl`), the uniform fields `developer`, `stock`,
  `shoulder`, and black and white's controls from `FilmSection.svelte`. Developers are generic and stay in
  code. The core kept `mono.wgsl` and `MonoSection.svelte`: read both before deciding where the stock and
  developer controls go; prefer adding to the existing section.
- *No named stock in the repository.* `crates/color/src/film_data.rs` does not come across. Convert its
  HP5 Plus, Tri-X 320, Tri-X 400 and SFX 200 tables to stock files under `testdata/cache/stocks/`
  (git-ignored) and import them into the owner's dev install. Tests and the parity case use a synthetic stock
  made for the purpose, named so nobody mistakes it for a product, committed with the tests.
- *From a datasheet to a stock file*: `docs/STOCKS.md`. The format, field by field; how to read each graph of
  a sheet into points (calibrating the axes from gridlines or the vector frame, what to do where a trace
  needs judgement, how to record the range covered); how to check a file (`tonality-dev stock check <file>`:
  validates, prints the fitted curve and the speed point against the sheet's ISO). Written so a person or an
  agent can follow it with whatever tools they have.
- *The tracing scripts come across, as tools* (decided 2026-11-11): the full build's `crates/color/film-data/`
  scripts go to `tools/stocks/`, outside every crate and every build, with the README's commands. They hold no
  maker's data and work only on sheets the user fetches. Their outputs do **not** come: `traced.txt`,
  `provia.txt`, `kodak.txt`, `sfx.txt`, `sfx_curve.txt` and `doublex.txt` are named stocks' data. The two
  `emit.py` scripts write Rust tables today; rewrite them to write a stock file. `docs/STOCKS.md` presents
  them as worked examples of the path, not as the path: a sheet they do not cover is traced by whatever means
  and checked with `tonality-dev stock check`.

**STOP after 5b** and report before 5c: the stock format is what everything after it stands on, and the owner
should see a stock imported, exported and rendered once. Send the format's description and an A/B of one
black-and-white stock against the full build's rendering of the same edit.

**5c — colour film.** `crates/color/src/slide.rs` (without its compiled stock), `shaders/develop/slide.wgsl`,
the two 3D tables, the worker's profile building and cache (`crates/worker/src/stocks.rs`), the generic film
rendering (`Film.amount`, `interlayer`), halation (#97) and grain per dye layer (#96); uniform fields `film`,
`slide`, `slide_log_h`, `slide_tone`, and `grain`'s two unused components; the rest of `FilmSection.svelte`.

- A colour stock's file carries the sheet's data; the profile is still measured through the two ISO standards
  the install's operator supplies at runtime, which the repository never carries. An install without them
  offers no colour stock, as now.
- Provia 100F converts to a stock file like the others.
- `slide_tone` exists because a stock's chain replaces the neutral rendering. Re-read it against the core's
  tone code: `tone_shape` and the fade to neutral are gone, and the light controls run before the film is
  exposed. Where the full build's film code reads a field the core no longer has, say in the pull request
  what took its place.
- A/B for the owner: Provia and the generic rendering, core against the full build, on photos the owner
  picks.

**5d — alternative processes** (#99): the full build's `crates/color/src/process.rs` (cyanotype and tintype;
despite the name it has nothing to do with process versions), the stage after the tone map, uniform fields
`process`, `process_dark`, `process_light`. Generic processes: they stay in code.

Done when: section 4 of part 1 for each; `docs/MODULES.md` lists film as present with what is in every build
and what is gated; the repository contains no named stock's data.

### Phase 6 — model masks (feature `masks`; needs nothing from phase 5)

Subject, sky, people and depth masks. The largest module: `crates/ml` is 24,000 lines, most of it generated
model code, on burn through Vulkan.

- From the full build: `crates/ml` as a new workspace member and optional dependency of the worker;
  `crates/worker/src/{ml,models}.rs`; the rest of `crates/worker/src/masks.rs` (538 lines against the core's
  58); `crates/color/src/mask_refine.rs`; `crates/engine/src/sky.rs`; Settings → Models (#90); the sky mask
  (#76); colour ranges' skin and hair-edge refinement (#92, #94, #98); subject-weighted peaking and eye
  ratings (#93, `web/src/lib/peaking.ts`, `peaking-smoke.mjs`); `models-smoke.mjs`, `mask-edges-smoke.mjs`.
- The core already keeps and skips a mask layer that names a model mask: the feature turns the skip into the
  real thing. Keep that test, and add its opposite.
- *How the full build does it — do the same.* Each model's graph is Rust generated by burn-onnx from its
  ONNX file and committed (`crates/ml/src/models/`, under the model's own licence header), so a build needs
  no Python. Weights are never committed: `dev/ml-models` downloads them from their publishers, pinned by
  SHA-256, and converts them; the Dockerfile's `ml-onnx` stages do the same and bake them into a separate
  `-ml` image. All four models (YuNet MIT, BiRefNet lite MIT, MediaPipe multi-class Apache-2.0, Depth
  Anything V2 Small Apache-2.0) allow redistribution, and the registry (`crates/worker/src/models.rs`) marks
  them `Shipped`; its `OnDemand` path exists for weights that may be used but not redistributed, and has no
  entry yet. The models folder is scanned, so weights copied in by hand count: that is how the single binary
  gets them.
- `deny.toml`: burn pulls two MPL-2.0 crates, `buildid` and `colored`. Allow them **by name**, as the full
  build's `deny.toml` does, never MPL-2.0 as a licence. Each model's notice goes in `NOTICE` and
  `THIRD_PARTY_NOTICES.md` (the full build's section "Machine-learning models").
- **Decided by the owner, 2026-11-11:** the two MPL-2.0 exceptions are accepted, and the `-ml` image keeps
  shipping the four models' weights, since their licences allow it. A model whose weights may not be
  redistributed goes through the `OnDemand` path instead, and is a question for the owner when one comes up.
- CI: the full build now compiles burn. Measure the CI time before and after; if the full job passes thirty
  minutes, say so and propose a cache, do not drop the job.
- Depth sources beside the model — `crates/raw/src/{heif_aux,portrait_depth,gain_map}.rs` (Apple's depth and
  gain maps) — come in this phase only where the masks use them; the rest waits for phase 9.

### Phase 7 — depth effects (feature `depth`; needs phase 6)

Lens blur and haze by depth: `crates/color/src/depth.rs`, `crates/engine/src/depth.rs`,
`shaders/depth/effects.wgsl`, `shaders/client/depth_{down,gather,refine,compose}.wgsl`, their two uniform
structs, `web/src/lib/gpu/depth.ts`, `DepthSection.svelte`, `EditParams.lens_blur` and `haze`, `depth-edges.mjs`.
These are passes of their own after develop, like the look LUT: the develop uniform does not grow.

---

## Track B — Immich

### Phase 8 — Immich (feature `immich`)

It changes who the user is and where photos come from. The core without it stays what it is: one person,
folders, no sign-in. Three pull requests.

**8a — accounts and sign-in.** `crates/api/src/session.rs`, the session and user parts of `store.rs`, the
`signin` and `setup` routes, `ApiUser` on the handlers. Part 1 dropped `ApiUser` from every handler it brought
across (LUTs, proofs, copies, presets); with the feature on, each is per user or shared as the full build has
it, and without it nothing changes. Design the seam once — one extractor that is the signed-in user with the
feature and the single person without — rather than two copies of each handler. Fresh sign-in is tested on a
new `TONALITY_STATE_DIR`, never by removing state inside the container.

**8b — Immich as a source of photos.** `crates/api/src/{immich,resolve}.rs`, the `[immich]` and per-root
Immich settings in `config.rs`, the timeline and albums on the home page (404 lines against the core's 76),
sending an export back to Immich (`export.rs`, `ExportSheet.svelte`). Asset keys: the core's come from folders,
the full build's resolve through Immich. Both must open the same photo's same sidecar; write down the key
forms before coding, and if the two cannot coexist without changing the core's key format, STOP.
Test against a development Immich or recorded responses, never by writing to the owner's Immich; reading from
it is fine.

**8c — sharing, intake and picks.** The `pick` route, `web/src/lib/{intake,shared}.ts`, the editing folder
(`folder-limit-smoke.mjs`), upload from a device.

---

## Phase 9 — the audit

Part 1's phases and this plan's were listed from memory of what the core left out; the list is not complete.
One item is already known to be missing from every phase: the per-camera noise model around the denoiser
(`detail.noise_model`, #61).

1. List every file in the full build's `origin/main` that the core lacks, and every shared file that is more
   than a few lines shorter in the core. For each: back, deliberately gone (say why), or missed. Bring the
   missed ones, each behind the module it belongs to or as a small pull request of its own. Known candidates:
   `noise_model`; the rest of `heif_aux`, `gain_map`, `portrait_depth`;
   `rendering-update-smoke.mjs` (only if what it tests exists).
2. Deliberately gone, by the owner's decisions: process-version migrations and `adopt_current_rendering`;
   `mobile/`. (`crates/template` came back with 8c, on the owner's word: it is how Immich's standard directory
   is followed.)
3. Render the owner's 34 edited photos (copies under `testdata/cache/`, never the originals' folders) in the
   deployed build and in the core's full build, side by side, one sheet. Differences are expected: the
   rendering moved on purpose. The sheet is for the owner to look for anything that is broken rather than
   different.
4. Fix `docs/MODULES.md` to match, and write the inventory into `docs/HANDOFF.md`.

## STOP — phase 10, switching the deployed image

Do not start it. When phase 9 is merged, report, and wait for the owner. What the switch will be, so the
report can say whether it is ready:

- An image built from this repository with `full`, under a name that does not overwrite the full build's.
- Run beside production on another port, against the same libraries mounted read-only, for the owner to use.
- The swap itself, and keeping the old image tagged to go back to, are the owner's to do or to ask for.
- Old edits are not migrated. An edit the owner does not like under today's rendering is reset from its
  history (phase H).

## The report to leave at each STOP and at the end

In `docs/HANDOFF.md` (committed) and as your final message, as part 1's section 6: each phase merged or
blocked and why; the gate's last results for both builds and the parity count; smoke scripts run and on which
photos; what was adapted and why; what was not tested, said plainly; and every question waiting on the owner,
in one list.
