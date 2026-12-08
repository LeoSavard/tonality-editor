# Modules

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Tonalité is a core and modules. The core is the RAW developer: one rendering, one person, folders. Each module adds
a feature behind a cargo feature of its own, and you choose the modules when installing (INSTALL.md, "The
modules"). This page lists the modules present, the add-ons, what the core still leaves out, and the rules a module
follows.

Everything here was first built and tested in the original project (`LeoSavard/sidecar-immich`, branch
`light-model` at 57cc893). The core was cut from it and left the rest out, to stay small; most of it has come back
since, as modules.

## Modules left out

These parts of the original stayed out of Tonalité.

| Module | In the original | Plugs into the core at | Notes |
|---|---|---|---|
| **Process-version migrations** | `EditParams::migrate` and `adopt_current_rendering` in `crates/color/src/params.rs` (the original's `process.rs` is the alternative processes, part of film) | `EditParams` loading | The core renders every edit with today's process (PROCESS_VERSION 11); an older edit keeps its values but not its old look. Decided 2026-11-11: they do not come back; an old edit is reset from its history instead (INTEGRATION-PLAN-2.md, phase H). |
| **Phone app** (`mobile/`) | `mobile/`, `ios/`, `docs/MOBILE.md`, the image workflow's `-mobile` tags, the configuration's mobile root | its browser RAW decoder moved to `web/libraw`; the rest is superseded by docs/SERVERLESS.md | The native iPhone app (LeoSavard/tonalite-ios) and how it uses a server: [DEVICES.md](DEVICES.md), the planned module `devices` |
| **Named film stocks as code** | `crates/color/film-data/`, `crates/color/src/film_data.rs`, the stock tests in `spectral.rs` | `/api/stocks` (module `film`) | A stock is a file the operator imports (docs/STOCKS.md); no named stock's data is in this repository. The tests run on synthetic stocks. |
| **Research commands** of `tonality-dev` | `hilite`, `hilite_edge`, `radial`, `camera_jpeg`, `profile_check` in `crates/devtools/src/main.rs` (about 700 lines) | `crates/devtools` | Each measured one piece of work that is finished (highlight reconstruction, the makers' lens tables, camera profiles); `hilite-truth`, `levels`, `noise`, `compare-png` stayed. Copy one back when its subject is tuned again. |
| **Readers nothing calls** | `crates/raw/src/{heif_aux,gain_map,portrait_depth}.rs` (an HEIC's auxiliary images, an HDR gain map, an iPhone portrait's depth), `dev/survey-heic-aux`, `dev/hdr-gainmap-probe` | `tonality-raw`; the depth map would feed `masks` in place of the model's | Written ahead of ROADMAP items that were not built: no code in either build calls them. They come back with the feature that reads them. |
| **Deployment examples and CI images for other shapes** | `deploy/standalone`, `deploy/remote-proxy`, `deploy/sidecar.dev*.toml`; the `-ml` and `-mobile` jobs of `.github/workflows/image.yml` | `deploy/`, `.github/workflows/image.yml` | Each release publishes two images: the core (`latest`) and everything with the models (`full`). For any other set of modules, the installer builds the image and writes its compose file, so the original's examples for other shapes stayed out. |
| **Research notes and the shell probe** | `docs/research/{desktop-port-survey,pipeline-review-2026-10,session-2026-10-26,shell-experiment,tone-review-2026-11,ui-review-2026-10}.md`, `docs/V2.md`, `dev/shell-probe` | | History of the full build, kept there. |

Each entry says where the part lives in the original and where it would plug in here, so it can come back as a
self-contained change, following the rules below.

## How a module comes back

The plans that brought the modules back are finished ([INTEGRATION-PLAN.md](INTEGRATION-PLAN.md) and
[part 2](INTEGRATION-PLAN-2.md)). These are the rules they followed, and the rules a new module follows.

- **Two builds, one codebase.** The **core** is the default features. **Full** is every module, through the `full`
  feature of `tonality` and `tonality-devtools`. `./dev/serve` builds the full server with `TONALITY_FEATURES=full`.
- **What is never gated:** the edit types (`EditParams` and its parts), their generated TypeScript, the shaders, the
  uniform structs and all the web code. There is one web build, and a module's edit field exists in every build,
  left out of the JSON at its default.
- **What is gated:** server code (routes, worker jobs and passes, devtools commands, whole crates) and its
  dependencies. They sit behind a cargo feature named for the module, declared on each crate that holds such code.
  `tonality`'s feature turns on the others', and `full` lists every module.
- **The installer's checklist.** Each module is also an entry of `deploy/options.toml`. `cargo test -p tonality-api`
  fails when the two disagree, or when this page's "Modules present" does.
- **An edit a build can't render isn't rendered.** When a build without a module meets an edit that uses it, the
  build keeps the field and **doesn't render the edit at all**: not in the editor, not in an export, not as a
  thumbnail. It never renders it as something it isn't (the owner's decision; DESIGN.md §4, "What an edit needs").
  The editor covers the photo with a grey panel that names what is missing, with the module's own control to load
  what can be loaded (a stock's file, a LUT) and *Edit without it*.
- **Which fields belong to which module** is written once, in `tonality_color::needs`. A module that adds a field
  adds its line there, and its name to the worker's `needs::MODULES`.
- **Who is asking** is the core's `tonality_api::person`. The core is one person (`LOCAL`), and no handler takes a
  user. With sign-in (module `immich`), a layer runs each request as its person; the core's per-person records follow
  (`person::id()`), as do two hooks for which photos a person may open.
- **The other hooks** are in `tonality_api::hooks`, each a no-op without its module: a photo whose file moved
  (`relocate`), a first sidecar written (`sidecar_created`), and a finished render (`deliver`).
- **The editor asks the server.** The server names the modules it was built with in `GET /api/capabilities`
  (`modules`, from `MODULES` in `crates/api/src/lib.rs`). The editor shows a module's controls only where `hasModule`
  (`web/src/lib/modules.ts`) says so. A module's web code lives in `web/src/lib/modules/<name>/`.
- **No pixel moves.** With its fields at their defaults, a module moves no pixel of the core: the core's parity cases
  pass unchanged on both builds.
- **Its credits come back too.** A returning module's third-party projects go back into `NOTICE` and
  `THIRD_PARTY_NOTICES.md` (the original's copies of both have the text), and its crates into `deny.toml` if their
  licences need it.

## Modules present

| Module | Feature | Crates touched | Parity cases | Smoke script |
|---|---|---|---|---|
| **Look LUTs** — a `.cube` file as a look after develop; Colour → LUT | `luts` | `tonality-api` (`luts.rs`, `/api/luts`), `tonality-worker` (`luts.rs`, `/v1/luts/{id}`), `tonality-devtools` (the case), `tonality`; ungated: `tonality_color::lut`, `EditParams.lut`, `shaders/client/look.wgsl`, the engine's look pass, `web/src/lib/modules/luts/` | `look` | `lut-smoke.mjs` (any colour photo; `cm_5639.NEF`) |
| **Soft proofing** — a printer profile's proof and gamut warning, a view only; Proof beside Loupe | `proof` | `tonality-api` (`proof.rs`, `/api/proofs`, LittleCMS through `lcms2` and `lcms2-sys`, static), `tonality`; ungated: `lut::proof_uniform`, the look pass's warning, `web/src/lib/modules/proof/` | none (a view; the engine test `proof_warning_paints_what_the_table_marks`) | `proof-smoke.mjs` (any photo, a printer profile from disk: ghostscript's `default_cmyk.icc`) |
| **Virtual copies** — further entries for one photo, each a head of its own in its history; History → Virtual copies | `copies` | `tonality-api` (`copies.rs`, `split_key` accepting `~c……` keys, `/api/assets/{key}/copies`), `tonality`; ungated: `tonality_xmp`'s copies (kept in every build), `EditState.copies`, `web/src/lib/modules/copies/` | none (no rendering) | `copies-smoke.mjs` (any photo; `cm_5639.NEF`) |
| **Film** (in parts: 5a negatives, 5b stocks as data and developers, 5c colour film, 5d alternative processes) — a film negative inverted by its density (Colour → Film); black and white's stocks, imported as files (docs/STOCKS.md), and its developers (Black and white → Stock, Developer); colour film (Black and white → Colour film): per-channel curves with interlayer effects and halation, or a colour reversal stock from its file, and grain per dye layer; black and white printed as a cyanotype or made as a tintype (Black and white → Print) | `film` | `tonality-api` (`stocks.rs`, `/api/stocks`), `tonality-worker` (`stocks.rs`, `/v1/stocks/{id}`), `tonality-devtools` (`stock check`, `stock ends`, `TONALITY_STOCK`), `tonality`; the worker's colour profiles (`TONALITY_STATUS_A`, `TONALITY_ISO_DAYLIGHT`, `/v1/stocks/{id}/{slide,profile}`, relayed by `/api/stocks/{id}/profile`); ungated: `EditParams.{negative, film}`, `Grain.layered`, `Monochrome.developer`/`development`/`process`, `tonality_color::{stock, developer, slide, process}`, `Provided.slide`, `DevelopParams.{negative, developer, stock, shoulder, film, slide, slide_log_h, slide_tone, process, process_dark, process_light}`, the develop pass's two slide tables (bindings 6 and 7), `shaders/develop/{negative,developer,stock,film,slide,process}.wgsl`, `client/density_blur.wgsl` and the adjacency map in both renderers, `web/src/lib/modules/film/` | `negative`, `dev-acutance`, `dev-staining-layers`, `dev-compensating`, `stock-synthetic`, `stock-synthetic-red`, `cyanotype`, `tintype`, `film`, `film-layers`, `film-halation`, `grain-film`, `grain-film-layers`, `slide-synthetic`, `slide-synthetic-mixed` (every build; the stock cases use the synthetic stocks in `crates/color/testdata/`, the slide cases stand-in standards) | `negative-smoke.mjs`, `stocks-smoke.mjs`, `film-smoke.mjs`, `process-smoke.mjs` (any RAW; `cm_5639.NEF`, `IMG_1768.CR2`; `film-smoke.mjs` once with stand-in standards, once without) |
| **Model masks** — subject, skin, face and body skin, hair, clothes, depth and sky, made once per photo by four models and refined against it; mask layers on them, a colour range On skin, Settings → Models | `masks` | `tonality-ml` (new workspace member `crates/ml`: its own program, burn on Vulkan; the gate and CI build it apart, `--exclude tonality-ml`), `tonality-worker` (`ml.rs`, `models.rs`, `model_masks.rs`, `/v1/models`, `/v1/assets/{key}/masks`), `tonality-api` (`masks.rs`), `tonality`; ungated: `tonality_color::mask_refine`, `tonality_engine::sky`, `Provided::model_masks`, `web/src/lib/modules/masks/`. Weights: `dev/ml-models`, the Dockerfile's `ml` target | none new (the core's `masks` and `layers` cases render their model-mask layers in the full build: synthetic textures) | `models-smoke.mjs`, `mask-edges-smoke.mjs`; `mask-dump.mjs` writes a mask beside its photo, for looking at |
| **Depth effects** — lens blur and haze by distance, on the depth mask and the photo's airlight; Processing → Depth, tap to focus | `depth` (turns on `masks`) | `tonality-worker` (`depth.rs`: the pass between the lens pass and develop in the preview, the loupe's tiles and the export; without the feature the same functions pass the picture through), `tonality-api` (the module's name), `tonality`; ungated: `tonality_color::depth`, `tonality_engine::depth`, `shaders/depth/`, `shaders/client/depth_*.wgsl`, `EditParams.lens_blur` and `haze`, `web/src/lib/modules/depth/` (the pass is made in the browser the first time an edit asks for it) | none new (the full build has none either: the engine's tests hold the pass, tiles included) | `depth-edges.mjs` |
| **Immich**, part 8a: sign-in — an Immich API key, checked by Immich and kept sealed on the server; each request run as its person, whose Recent, settings and presets are theirs and who opens only the photos they opened | `immich` | `tonality-api` (`signin.rs`, `immich.rs`: `/api/session`, the sign-in layer), `tonality`; ungated: `tonality_api::person` (the core's one person, `LOCAL`), `web/src/routes/signin`, `web/src/lib/modules/immich/`, the api client's 401 → sign-in | none (no rendering) | `signin-smoke.mjs`, against `immich-stub.mjs` |
| **Immich**, part 8b: Immich as a source of photos — a photo opened from an Immich link or a share (by id, checksum or name), found on disk through the root holding Immich's library; followed when Immich moves it; an export sent into the library and stacked with its original; Immich asked to discover a new sidecar | `immich` | `tonality-api` (`immich_source.rs`: the `/open` layer, `/api/immich/assets/{id}/thumbnail`, delivery), `Root::immich_prefix`; ungated: `tonality_api::hooks` (relocate, deliver, sidecar created: no-ops in the core), `web/src/lib/modules/immich/{OpenLink,ExportDestination,ShortcutSetup}.svelte`, `web/src/routes/setup` (the iPhone shortcut that shares to `/open`) | none | `immich-source-smoke.mjs` |
| **Uploads** — a photo uploaded from the device being edited on into the editing folder (a root marked `intake`), with or without Immich: filed by the root's storage template, and bounded by `intake_limit` (0: no limit; when full, the oldest exported photo makes room, and nothing never exported is removed); the home page's list of the folder. Split out of Immich's part 8c, so a server with no Immich can take uploads with none of its code | `intake` | `tonality-template` (the storage template), `tonality-api` (`intake.rs`: `/api/intake`, `/api/intake/folder`), `Root::{template, month_locale, intake, intake_limit}`; `./install` asks which folder takes uploads and how many it holds; ungated: `web/src/lib/modules/intake/{Intake.svelte,intake.ts}` (shown when the server answers `/api/intake/folder`) | none | `intake-smoke.mjs` (profile `uploads`: this module alone) |
| **Immich**, part 8c: sharing and picks — the web app as a share target (the photo kept on the device by the service worker); a share found through the roots' storage templates by capture date and name, then by a name walk; the pick page when several photos match or none does, which can import the shared file; uploads into the Immich library as well as the editing folder | `immich` (turns on `intake`) | `tonality-api` (`picks.rs`: `/api/picks/{token}`, `/manifest.webmanifest` with the share target; `intake.rs`: the upload into the library; `immich_source.rs`: the resolver), `Root::{per_user, moves_files}`, `Server::allow_path_open`, the folders a signed-in person may browse (`signin::browsable_folder`, through `person::folder`); ungated: `web/src/service-worker.ts` (answers only `POST /share`, which only the module's manifest points at), `web/src/routes/pick`, `web/src/lib/modules/immich/shared.ts` | none | `immich-intake-smoke.mjs`, against `immich-stub.mjs` |
| **Devices** — Tonalité for iPhone paired with this server (docs/DEVICES.md): a pairing code from Settings → Devices, shown as a QR code, traded once for a token of the phone's own, of which only the SHA-256 is kept; every route the phone calls under `/api/device/`, which a login proxy lets through and a layer guards (the token, HTTPS, failed attempts limited by address); each request run as the person who paired it; the list, with each device's last use, and removing one | `devices` | `tonality-api` (`devices.rs`: `/api/devices/pairings`, `/api/devices`, `/api/device/pair`, `/api/device/capabilities`, `/api/device/self`, and the layer, outermost; `signin::layer` leaves the prefix alone; `SignIn::{seal_key, open_key}`), `[devices]` in the configuration, `qrcodegen` (MIT), `tonality` (the connection's address, `into_make_service_with_connect_info`); `web/src/lib/modules/devices/Devices.svelte` | none | `devices-smoke.mjs` |
| **Multi-frame merges** — align, HDR merge, panorama, HDRI, focus stack; tools only, no editor UI | `merge` (on `tonality-devtools`) | `tonality-merge` (new workspace member: `align`, `blend`, `hdr`, `hdri`, `pano`, `focus`, `linalg`; `exr`), `tonality-devtools` (`merge.rs`: `align`, `hdr`, `pano`, `hdri`, `stack`) | none (the crate's 17 unit tests) | none; `tonality-dev align`/`pano` on a four-frame panorama from a Nikon D3. **Untested end to end:** HDRIs (no 360° set) and focus stacks (no stack); HDR merge on a real bracket only in the full build |

## Add-ons

A module is compiled into the image or not. An **add-on** is a model that no image ships at all: a server builds it
for itself, from its recipe in [`addons/`](../addons/README.md), when someone asks (`./install --add-on <id>`).
Tonalité publishes the recipe, never the weights, the generated code or the program, so models whose licences don't
allow redistribution can come in this way. The default build keeps Depth Anything V2 Small, at the owner's choice.
[addons/README.md](../addons/README.md) explains how add-ons are built, and which model answers a task.

| Add-on | Needs | Code | What it changes |
|---|---|---|---|
| `depth-da3` — Depth Anything 3 Metric-Large | the `masks` module (the image's `ml` target) | `addons/depth-da3/` (recipe: the export); `addons/Dockerfile` (one tonality-ml with every chosen add-on); `crates/ml-models/da3` (its `build.rs` generates the graph), `tonality-ml` feature `depth-da3` (`depth_da3` in `crates/ml/src/lib.rs`); the worker's `models::{ADD_ONS, add_on, add_ons_dir}` and `ml::Ml::discover`; Settings → Models; `install --add-on` | depth from DA3 in place of V2 Small for the depth mask, lens blur and haze; its sky map put at the far plane, so the sky mask follows it |
| `matte-vitmatte` — ViTMatte | the `masks` module (the image's `ml` target) | `addons/matte-vitmatte/` (recipe: the export); `crates/ml-models/vitmatte` (its `build.rs` generates the graph), `tonality-ml` feature `matte-vitmatte` (`matte_vitmatte`, `erode`/`dilate` in `crates/ml/src/lib.rs`: the trimap, then ViTMatte in full precision on an f16 device); the worker's `models::ADD_ONS` | the subject mask's edge refined, so hair and soft edges are kept: every mask drawn from the subject, and depth snapped to it |
| `subject-hr` — BiRefNet HR-matting | the `masks` module (the image's `ml` target) | `addons/subject-hr/` (recipe: the export); `crates/ml-models/birefnet-hr` (its `build.rs` generates the graph), `tonality-ml` feature `subject-hr` (`subject_hr` in `crates/ml/src/lib.rs`); the worker's `models::ADD_ONS`, and the 2048-pixel picture it sends (`model_masks.rs`) | the subject mask made at 2048² instead of 1024², where the GPU has room: hair, fur and whiskers followed to their tips |
| `subject-small` — BiRefNet lite at 768² | the `masks` module (the image's `ml` target) | `addons/subject-small/` (recipe: the export from PyTorch); `crates/ml-models/birefnet-small`, `tonality-ml` feature `subject-small` | nothing at present: no task turns to it, since the CPU runs the built-in model in full where the GPU has no room |
