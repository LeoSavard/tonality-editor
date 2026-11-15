# Modules

The core (this repository) is the raw developer: one rendering, one person, folders. Everything below was
built and tested in the original project (`/home/leosavard/Claude/sidecar`, branch `light-model` at 57cc893) and
left out to keep the core small. Each entry says where it lives there and what it would plug into here, so one
can come back as a self-contained change. Bring each back behind its own cargo feature or crate, with its own
parity case where it renders, and keep the default build the core.

## Modules left out

| Module | In the original | Plugs into the core at | Notes |
|---|---|---|---|
| **Depth effects** (lens blur, haze by depth) | `shaders/depth/effects.wgsl`, `crates/color/src/depth.rs` | after the develop pass, with a depth map from the model masks | Needs model masks first. |
| **Alternative processes** (negatives, black and white stocks and developers, and colour film are back: "Modules present") | `crates/color/src/process.rs`, `Monochrome.process` | the develop chain beside `mono.wgsl` (black and white stayed in the core) | Named stocks use only their makers' published datasheets (see the memory note on film); ISO tables stay out of the public repository. |
| **Process-version migrations** | `EditParams::migrate` and `adopt_current_rendering` in `crates/color/src/params.rs` (the original's `process.rs` is the alternative processes, part of film) | `EditParams` loading | The core renders every edit with today's process (PROCESS_VERSION 11); an older edit keeps its values but not its old look. Decided 2026-11-11: they do not come back; an old edit is reset from its history instead (INTEGRATION-PLAN-2.md, phase H). |
| **Phone app** (`mobile/`) | `mobile/` | its browser RAW decoder moved to `web/libraw`; the rest is superseded by docs/SERVERLESS.md | |

When a module comes back, add its third-party projects to `NOTICE` and `THIRD_PARTY_NOTICES.md` again (the
original's copies of both files have the text), and its crates to `deny.toml` if their licences need it.

## How a module comes back

The plan and its order are in [`INTEGRATION-PLAN.md`](INTEGRATION-PLAN.md) (phases 0–4, done) and
[`INTEGRATION-PLAN-2.md`](INTEGRATION-PLAN-2.md) (film, model masks, depth, Immich, the switch); these are the rules.

Two builds come out of one codebase: the **core** (default features) and **full** (every module that has come
back; the `full` feature of `sidecar` and `sidecar-devtools`). The edit types (`EditParams` and its parts),
their generated TypeScript, shaders, uniform structs and all web code are never gated: there is one web build,
and a module's edit field exists in every build, omitted from JSON at its default. Server code — routes, worker
jobs and passes, devtools commands, whole crates — and its dependencies sit behind a cargo feature named for the
module, declared on each crate that holds such code; `sidecar`'s feature turns on the others', and `full` lists
every module. A build without a module that meets an edit using it keeps the field and **does not render the edit
at all** — not in the editor, not in an export, not as a thumbnail — rather than render it as something it isn't
(decided by the owner, 2026-11-12; DESIGN.md §4, "What an edit needs"). Which fields belong to which module is
written once, in `sidecar_color::needs`; a module that adds a field adds its line there, and the worker's
`needs::MODULES` its name. **Who is asking** is the core's `sidecar_api::person`: the core is one person
(`LOCAL`) and no handler takes a user; with sign-in (module `immich`) a layer runs each request as its person, and
the core's per-person records follow (`person::id()`), as do two hooks for which photos a person may open. The
other places a module joins the core's flow are `sidecar_api::hooks`, each a no-op without it: a photo whose file
moved (`relocate`), a first sidecar written (`sidecar_created`), a finished render (`deliver`). The editor covers the photo with a grey panel naming what is missing, with the
module's own control to load what can be loaded (a stock's file, a LUT) and *Edit without it*. The server names
the modules it was built with in `GET /api/capabilities` (`modules`, from `MODULES` in `crates/api/src/lib.rs`),
and the editor shows a module's controls only where `hasModule` (`web/src/lib/modules.ts`) says so. A module's
web code lives in `web/src/lib/modules/<name>/`. With its fields at their defaults a module moves no pixel of
the core: the core's parity cases pass unchanged on both builds. `./dev/serve` builds the full server with
`SIDECAR_FEATURES=full`.

## Modules present

| Module | Feature | Crates touched | Parity cases | Smoke script |
|---|---|---|---|---|
| **Look LUTs** — a `.cube` file as a look after develop; Colour → LUT | `luts` | `sidecar-api` (`luts.rs`, `/api/luts`), `sidecar-worker` (`luts.rs`, `/v1/luts/{id}`), `sidecar-devtools` (the case), `sidecar`; ungated: `sidecar_color::lut`, `EditParams.lut`, `shaders/client/look.wgsl`, the engine's look pass, `web/src/lib/modules/luts/` | `look` | `lut-smoke.mjs` (any colour photo; `cm_5639.NEF`) |
| **Soft proofing** — a printer profile's proof and gamut warning, a view only; Proof beside Loupe | `proof` | `sidecar-api` (`proof.rs`, `/api/proofs`, LittleCMS through `lcms2` and `lcms2-sys`, static), `sidecar`; ungated: `lut::proof_uniform`, the look pass's warning, `web/src/lib/modules/proof/` | none (a view; the engine test `proof_warning_paints_what_the_table_marks`) | `proof-smoke.mjs` (any photo, a printer profile from disk: ghostscript's `default_cmyk.icc`) |
| **Virtual copies** — further entries for one photo, each a head of its own in its history; History → Virtual copies | `copies` | `sidecar-api` (`copies.rs`, `split_key` accepting `~c……` keys, `/api/assets/{key}/copies`), `sidecar`; ungated: `sidecar_xmp`'s copies (kept in every build), `EditState.copies`, `web/src/lib/modules/copies/` | none (no rendering) | `copies-smoke.mjs` (any photo; `cm_5639.NEF`) |
| **Film** (in parts: 5a negatives, 5b stocks as data and developers, 5c colour film) — a film negative inverted by its density (Colour → Film); black and white's stocks, imported as files (docs/STOCKS.md), and its developers (Black and white → Stock, Developer); colour film (Black and white → Colour film): per-channel curves with interlayer effects and halation, or a colour reversal stock from its file, and grain per dye layer | `film` | `sidecar-api` (`stocks.rs`, `/api/stocks`), `sidecar-worker` (`stocks.rs`, `/v1/stocks/{id}`), `sidecar-devtools` (`stock check`, `stock ends`, `SIDECAR_STOCK`), `sidecar`; the worker's colour profiles (`SIDECAR_STATUS_A`, `SIDECAR_ISO_DAYLIGHT`, `/v1/stocks/{id}/{slide,profile}`, relayed by `/api/stocks/{id}/profile`); ungated: `EditParams.{negative, film}`, `Grain.layered`, `Monochrome.developer`/`development`, `sidecar_color::{stock, developer, slide}`, `Provided.slide`, `DevelopParams.{negative, developer, stock, shoulder, film, slide, slide_log_h, slide_tone}`, the develop pass's two slide tables (bindings 6 and 7), `shaders/develop/{negative,developer,stock,film,slide}.wgsl`, `client/density_blur.wgsl` and the adjacency map in both renderers, `web/src/lib/modules/film/` | `negative`, `dev-acutance`, `dev-staining-layers`, `dev-compensating`, `stock-synthetic`, `stock-synthetic-red`, `film`, `film-layers`, `film-halation`, `grain-film`, `grain-film-layers`, `slide-synthetic`, `slide-synthetic-mixed` (every build; the stock cases use the synthetic stocks in `crates/color/testdata/`, the slide cases stand-in standards) | `negative-smoke.mjs`, `stocks-smoke.mjs`, `film-smoke.mjs` (any RAW; `cm_5639.NEF`, `IMG_1768.CR2`; `film-smoke.mjs` once with stand-in standards, once without) |
| **Model masks** — subject, skin, face and body skin, hair, clothes, depth and sky, made once per photo by four models and refined against it; mask layers on them, a colour range On skin, Settings → Models | `masks` | `sidecar-ml` (new workspace member `crates/ml`: its own program, burn on Vulkan; the gate and CI build it apart, `--exclude sidecar-ml`), `sidecar-worker` (`ml.rs`, `models.rs`, `model_masks.rs`, `/v1/models`, `/v1/assets/{key}/masks`), `sidecar-api` (`masks.rs`), `sidecar`; ungated: `sidecar_color::mask_refine`, `sidecar_engine::sky`, `Provided::model_masks`, `web/src/lib/modules/masks/`. Weights: `dev/ml-models`, the Dockerfile's `ml` target | none new (the core's `masks` and `layers` cases render their model-mask layers in the full build: synthetic textures) | `models-smoke.mjs`, `mask-edges-smoke.mjs` |
| **Immich**, part 8a: sign-in — an Immich API key, checked by Immich and kept sealed on the server; each request run as its person, whose Recent, settings and presets are theirs and who opens only the photos they opened | `immich` | `sidecar-api` (`signin.rs`, `immich.rs`: `/api/session`, the sign-in layer), `sidecar`; ungated: `sidecar_api::person` (the core's one person, `LOCAL`), `web/src/routes/signin`, `web/src/lib/modules/immich/`, the api client's 401 → sign-in | none (no rendering) | `signin-smoke.mjs`, against `immich-stub.mjs` |
| **Immich**, part 8b: Immich as a source of photos — a photo opened from an Immich link or a share (by id, checksum or name), found on disk through the root holding Immich's library; followed when Immich moves it; an export sent into the library and stacked with its original; Immich asked to discover a new sidecar | `immich` | `sidecar-api` (`immich_source.rs`: the `/open` layer, `/api/immich/assets/{id}/thumbnail`, delivery), `Root::immich_prefix`; ungated: `sidecar_api::hooks` (relocate, deliver, sidecar created: no-ops in the core), `web/src/lib/modules/immich/{OpenLink,ExportDestination}.svelte` | none | `immich-source-smoke.mjs` |
| **Immich**, part 8c: sharing, picks and importing — the web app as a share target (the photo kept on the device by the service worker); a share found through the roots' storage templates by capture date and name, then by a name walk; the pick page when several photos match or none does; a photo imported from the device into the Immich library or into the editing folder, which is filed by the template and bounded (`intake_limit`: the oldest exported photo makes room, and nothing never exported is removed) | `immich` | `sidecar-template` (workspace member again, a dependency only of this feature: the storage template, as Immich files originals and their sidecars), `sidecar-api` (`intake.rs`: `/api/intake`, `/api/intake/folder`, `/api/picks/{token}`, `/manifest.webmanifest` with the share target; `immich_source.rs`: the resolver), `Root::{template, month_locale, per_user, intake, intake_limit}`; ungated: `web/src/service-worker.ts` (answers only `POST /share`, which only the module's manifest points at), `web/src/routes/pick`, `web/src/lib/modules/immich/{Intake.svelte,intake.ts,shared.ts}` | none | `immich-intake-smoke.mjs`, against `immich-stub.mjs` |
| **Multi-frame merges** — align, HDR merge, panorama, HDRI, focus stack; tools only, no editor UI | `merge` (on `sidecar-devtools`) | `sidecar-merge` (new workspace member: `align`, `blend`, `hdr`, `hdri`, `pano`, `focus`, `linalg`; `exr`), `sidecar-devtools` (`merge.rs`: `align`, `hdr`, `pano`, `hdri`, `stack`) | none (the crate's 17 unit tests) | none; `sidecar-dev align`/`pano` on the D3 set (2024-08-16, LSP_1020–1023). **Untested end to end:** HDRIs (no 360° set) and focus stacks (no stack); HDR merge on a real bracket only in the full build |
