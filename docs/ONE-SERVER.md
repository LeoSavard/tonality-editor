# One server: Tonalité NLE folded into Tonalité

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Planned 2026-12-12 at the owner's word. Not built. The questions at the end wait on the owner; until they are
answered, nothing here changes code.*

The owner asked for Tonalité for iPhone and Tonalité NLE's iPhone app to become **one app**, talking to **one
server**, and for Tonalité and Tonalité NLE's server to become **one program**. This repository and
[LeoSavard/tonalite-ios](https://github.com/LeoSavard/tonalite-ios) carry the project from here; Tonalité NLE
([LeoSavard/tonality-nle](https://github.com/LeoSavard/tonality-nle), private) is folded into them and then frozen.
This page is the server's half. The app's half is tonalite-ios's docs/ONE-APP.md.

## What the owner asked for

- **One app on the phone.** The camera (Tonalité NLE's capture module, tested as OpenGateLab), the photo editor
  (Tonalité for iPhone) and, later, the video editor are one app: tonalite-ios.
- **One server.** The phone pairs once, with one token, and everything it asks of the owner's computer goes to one
  address: photos (helper mode, DEVICES.md), footage (the videos folder, DEVICES.md "Footage") and video (the library,
  proxies, the develop of a take, exports).
- **One utility on the server.** `tonality` and `nle serve` become one program, one image, one install.

## What this changes in earlier decisions

Each of these was decided before; the owner's request reverses or settles it. They are listed so nobody follows the
old rule by mistake.

| Earlier decision | Where | Now |
|---|---|---|
| Tonalité NLE is a separate repository, with Tonalité as a git submodule; "Tonalité stays a photo editor" | tonality-nle docs/PLAN.md §9 | Its server comes here, as a **module**, `video`. The core stays the photo editor: with the module left out, the build is today's to the byte, and with it in, no photo pixel moves (MODULES.md's rules). |
| `nle serve` checks the phone's token by asking Tonalité (APP.md, the owner's answer 2), and needs a proxy rule of its own | tonality-nle docs/APP.md | Moot: one process. The `devices` layer already guards `/api/device/`; the video routes for the phone live under that prefix and run as the device's person. |
| OpenGateLab becomes the app (APP.md, the owner's answer 1) | tonality-nle docs/APP.md | Tonalité for iPhone becomes the app; OpenGateLab's lab comes with it (tonalite-ios docs/ONE-APP.md, question 1). |
| "Tonalité never opens the files" sent as footage | DEVICES.md, "Footage" | Still true of the core and of `devices`. Module `video` reads the videos folder as a footage root, read only, and writes only its own files (`developed-full.mov`, proxies in the cache). |
| This repository is the core; a left-out feature comes back only when the owner asks | CLAUDE.md, MODULES.md | The owner asked: video comes in as a new module, following "How a module comes back". |

What does not change: Apache-2.0; every pixel operation written once, in WGSL; the core is one person and folders;
the owner's photo libraries are read only; GitHub Actions only on a release tag; production is the owner's to
deploy.

## The shape

```
Tonalité for iPhone (tonalite-ios)                       tonality serve (this repository), one port
  Photos: the editor, helper mode ─────────┐               ├── api (axum)
  Camera: NLE's capture module             │  one token    │     core: roots, assets, edits, exports
  Takes: the upload queue, the marks ──────┼──────────────▶│     devices: /api/device/… (pair, capabilities, self)
  Edit: the video editor (later)           │  /api/device/ │     footage: /api/device/footage/… → <videos>/<yyyy>/<day>/<take>/
  Settings → Your server ──────────────────┘               │     video:   /api/video/… for the web,
                                                           │              /api/device/video/… for the phone
web browser ── the photo editor, and /video (module) ─────▶│
                                                           └── tonality-worker (loopback)
                                                                 decode, proxies, preview, export  (photos, as today)
                                                                 video jobs: probe, proxies, take develop, exports
                                                                   │ read only                 │ read-write
                                                                   ▼                           ▼
                                                     photo roots · footage roots ·      state · cache ·
                                                     the videos folder                  projects · outbox
```

One process answers the phone and the browser; one worker owns the GPU. Video jobs go through the worker's queue,
so a long proxy or take develop never takes the GPU from an open photo: interactive photo work is served first, and
a video job yields between frames.

## What moves where

From tonality-nle at the head of its last branch (see step 1), to this repository:

| In tonality-nle | Here | Notes |
|---|---|---|
| `crates/nle` (the prototype server: library, probe, keys, proxies, projects, exports; 1,700 lines) | `crates/video` (`tonality-video`), its routes mounted by `tonality-api` behind feature `video` | `nle serve`'s own `main.rs` and port go; its handlers become routes under `/api/video/`. Footage roots become roots in the configuration (`kind = "footage"`), read only like photo roots. |
| `crates/nle/web` (the prototype page, plain JS, already in Tonalité's style) | served at `/video` by the module, as it is; then translated to Svelte in `web/src/lib/modules/video/` | The second part is NLE PLAN.md's phase 5 (the web client), not needed to retire `nle serve`. |
| `crates/nle-develop` (a take's mosaic developed on a Linux GPU) | `crates/capture` (`tonality-capture`); its command becomes `tonality-dev take …` | The worker calls it for "Develop on my server" (step 6). Its ffmpeg is run as a separate program, as now. |
| `crates/nle-shaders` (NLE's WGSL composed beside Tonalité's; MSL for the iPhone by naga; `nle-msl`) | `crates/msl` (`tonality-msl`), with the command `tonality-dev msl` | The generator of the phone's Metal kernels for both halves of the app. tonalite-ios checks its generated kernels against it (ONE-APP.md, `dev/sync-kernels`). |
| `shaders/raw`, `shaders/ios`, `shaders/video`, `shaders/uniforms` | `shaders/capture/`, `shaders/video/`, `shaders/uniforms/` | Never gated (MODULES.md). Their uniforms are already made by `#[derive(Uniform)]`; the generator's environment variable is renamed to this repository's. Each file's attribution line becomes this repository's; `cargo test -p tonality-shaders` checks the headers. |
| `dev/Dockerfile` (the dev image with Debian's ffmpeg) | `dev/Dockerfile` gains ffmpeg for development | The published image: see "The image", below. |
| `docs/PLAN.md` (sections 3, 4, 7–9, the server's phases), `docs/AUDIO-SYNC.md`, `docs/CAPTURE.md` ("On a Linux machine", "On the server"), `docs/research/OPEN-GATE.md` | `docs/VIDEO.md` (the module's design, from PLAN.md), `docs/AUDIO-SYNC.md`, `docs/CAPTURE.md`, `docs/research/OPEN-GATE.md` | Each keeps its dates and the owner's decisions. The iPhone sections (PLAN.md §5, APP.md, CAPTURE.md's phone half) go to tonalite-ios. HANDOFF's open items are merged into this repository's HANDOFF.md. |
| `docs/CLEAN-ROOM.md`, `docs/specs/PRORES-RAW.md`, `tools/apple-oracle` | **stay in tonality-nle** | The ProRes RAW decoder lives in its own repository (`tonality-nle-prores-raw`, private) and comes here only as a dependency, when the owner decides (question 4). The licensing rules that protect it are copied into CLAUDE.md (below). |
| `ios/` (NLEKit, OpenGateLab) | **tonalite-ios** | ONE-APP.md. |
| `third_party/tonality` (this repository, as a submodule) | gone | Its crates are workspace members here; `tonality-engine`, `tonality-shaders`, `tonality-uniform` and `tonality-color` are used by path. NLE's `naga = "=30.0.1"` pin follows this workspace's `naga = "30"`. |
| `CLAUDE.local.md`, the owner's footage, the scratch drive | **never** | Not in git, and they stay out. |

## How it follows the module rules

As MODULES.md, "How a module comes back":

- **Feature `video`** on `tonality-api`, `tonality-worker`, `tonality-devtools` and `tonality`; `full` lists it. A
  build without it has no `/api/video/` and no `/video`, and runs no ffmpeg.
- **An entry in `deploy/options.toml`** (`id = "video"`), and a row in MODULES.md's "Modules present" with its smoke
  script, `video-smoke.mjs` (a drawn take and a short synthetic HLG clip; never the owner's footage). The test that
  holds options, `MODULES` and MODULES.md together catches a missing one.
- **Never gated:** the WGSL and uniform structs (above), the take folder's files (`mosaic.json`, `settings.json`,
  `frames.csv`, …) and the project format. Every build can read what the module wrote.
- **The server says what it has.** `GET /api/capabilities` names `video`; `GET /api/device/capabilities` gains a
  `video` entry beside `footage` (what it can do for a take: list, develop at full size, proxies, exports). The phone
  shows a server feature only where the entry says so, as it already does for `footage`.
- **Who is asking** is `person::id()`. A phone's video request runs as the device's person, set by the `devices`
  layer; a browser's as the core's one person, or the signed-in one with module `immich`.
- **No pixel moves.** The core's parity cases pass unchanged with and without `video`.
- **Credits.** NLE's NOTICE credits only Tonalité, vkdt (already here) and naga (already a dependency here); any
  project it credits by the time of a step goes into NOTICE and THIRD_PARTY_NOTICES.md with the code that uses it,
  not before.

## The phone's routes

All under `/api/device/`, so the proxy rule INSTALL.md already gives covers them, and the `devices` layer checks
the token, HTTPS and failed attempts.

| Method | Path | Purpose | Step |
|---|---|---|---|
| (existing) | `/api/device/pair`, `capabilities`, `self` | pairing, what the server offers, unpairing | done (#37) |
| (existing) | `/api/device/footage/…` | a take's files, resumable, checked by SHA-256 | done (#38) |
| GET | `/api/device/video/take?day=…&take=…` | the take as the server sees it: its files with sizes and where each is (for the phone's marks), whether it is listed as a clip, its developed movies | 5 |
| POST | `/api/device/video/take/develop` | develop the take at full size on the server; the job's id | 6 |
| GET | `/api/device/video/jobs/{id}` (and its events, SSE) | the job's progress, then the developed movie's name | 6 |
| GET | `/api/device/video/take/file?…` | a range request for the server's `developed-full.mov`, for Save to Photos | 6 |

The take's key is the one both sides already use (NLE PLAN.md: the file's size and its first and last 4 MiB), so a
cut made on the phone before the upload ends needs no relinking.

## The image and the install

- **ffmpeg.** The module runs ffmpeg as a separate program, never linked. ffmpeg brings an LGPL licence and HEVC's
  patent pools, the same consequences that keep HEIC out of the published image (the Dockerfile's `HEIF` switch).
  So the published image's ffmpeg is a `[[switch]]` of its own in `deploy/options.toml`, which the video module
  requires: an LGPL build (no `--enable-gpl`, no `--enable-nonfree`, no x264 or x265), its licence copied into
  `/usr/share/doc/tonality/`. The core image is unchanged.
- **The GPU's video engines.** NVENC and NVDEC need `video` in `NVIDIA_DRIVER_CAPABILITIES` (today
  `compute,utility,graphics`); VA-API needs `/dev/dri`, which the install already passes for Intel and AMD. Set only
  in a build with the module.
- **One install.** `./install` offers Video like any module. The owner's separate `nle serve` container is removed
  once the one server does what it did (step 4); its footage roots move into Tonalité's configuration.
- **One proxy rule.** Nothing new for the phone; `/video` sits behind the same login as the editor.

## Licensing, carried over

These rules come from tonality-nle's CLAUDE.md and are added to this repository's CLAUDE.md in step 2, so a session
working here on video follows them:

- **ffmpeg is run as a separate program, never linked**; a published image ships only an LGPL build of it.
- **Never copy, translate or closely paraphrase code from** Kdenlive, MLT, Shotcut, OpenShot, libopenshot, Olive,
  Pitivi, Flowblade, Blender or Videomator (added to the existing list); their documentation may be read.
- **The Blackmagic RAW SDK** may not be redistributed: nothing of it in the repository or an image, ever.
- **Decoders for formats whose only implementations are copyleft** (ProRes RAW: ffmpeg) are written by the clean-room
  method, in their own repository, by sessions that have never read that code (tonality-nle docs/CLEAN-ROOM.md and
  its contamination register). A session that has read a forbidden source writes no decoder code. Nothing from the
  contaminated material (the scratch drive's clones and patch) ever enters this repository.
- MIT, Apache-2.0 and BSD projects (OpenTimelineIO, mp4box.js, OpenCut, FreeCut) may be ported with credit.

## Steps

Each step is a pull request to this repository, with the checks its module needs, and nothing is deployed without the
owner. The app's steps (ONE-APP.md) are named where they meet these.

| # | Step | Done when |
|---|---|---|
| 0 | This plan, and ONE-APP.md | the owner has answered the questions below |
| 1 | **Freeze tonality-nle.** Its open branches (`opengate-two-tracks`, `opengate-recorder`) merged into its `main` and tagged `before-one-server`; its tracked files checked for anything private before any of it becomes public (addresses, paths, device and team identifiers, the owner's footage beyond fixture names; a first scan on 2026-12-12 found none); its README pointing here | tonality-nle's `main` holds everything, and the owner has said what may be published |
| 2 | **Shaders and the MSL generator.** `shaders/capture/`, `shaders/video/`, `crates/msl`, CLAUDE.md's carried-over rules, NOTICE | `cargo test --workspace` passes in the dev container; `tonality-dev msl` writes kernels identical to the ones in NLEKit today (compared byte for byte), and NLE's parity example passes on wgpu |
| 3 | **`tonality-capture`.** `nle-develop` as a crate and a `tonality-dev take` command, with its tests on drawn takes | a drawn take develops to the same frames as `nle-develop` at the tag |
| 4 | **Module `video`, part 1: the prototype.** Footage roots, probe, keys, proxies, projects and exports from `crates/nle`, behind the feature; `/video` serving the prototype's page; the options entry and the ffmpeg switch; `video-smoke.mjs` | the owner's day of iPhone, ZV-1 and D5 footage proxies and plays from the one server; the separate `nle serve` container can go |
| 5 | **Takes from the phone.** The videos folder as a footage root; a take folder listed as one clip (`developed.mov` and `developed-full.mov` the same take's pictures); `/api/device/video/take` | a take uploaded from the phone (ONE-APP.md step 5) plays at `/video`, and the phone's marks read "Phone and server" |
| 6 | **The develop on the server.** A worker job through `tonality-capture`; `developed-full.mov` written beside the mosaic under a temporary name and renamed when whole, carrying the take's date; progress for the phone | the app's Develop → On my server (ONE-APP.md step 6) gives the full-size take back, sorted next to its mosaic |
| 7 | **The video editor on the web.** `web/src/lib/modules/video/` in Svelte with the kit, on the same operations as the phone (NLE PLAN.md phase 5) | a cut started on the phone is finished in a browser |
| 8 | **Retire tonality-nle.** Archived on GitHub, read only; the decoder's repository stays as it is | nothing refers to `nle serve` but history |

Steps 2 and 3 need no GPU beyond the software renderer. Step 4 needs the owner's footage on the server (copies under
`testdata/cache/`), and step 6 the phone. ONE-APP.md's steps 1 to 3 can be built beside steps 2 to 4.

## Risks

- **Publishing what was private.** tonality-nle is private; this repository is public. Step 1's check, and the
  owner's word, come before anything moves. The clean-room material stays out entirely.
- **The image grows.** ffmpeg and the video module are opt-in, so the core image and its users see no change.
- **One GPU for both.** A take develop runs for minutes. The worker's queue must keep the photo editor responsive;
  step 4 measures a photo's preview time while a proxy job runs.
- **Two editors' habits in one repository.** NLE's documents and code follow this repository's style already (the
  owner moved its page to the style guide on 2026-12-12); its "Part of Tonalité NLE" lines become this repository's.

## Questions for the owner

| # | Question | Recommended |
|---|---|---|
| 1 | The one program's name: Tonalité, with video as a module, or a new name for the whole? | **Tonalité**, module `video`: the installs, the image names and the phone's pairing stay as they are |
| 2 | Video in the published `full` image, or built only by `./install` when chosen? | **Only when chosen**, through its ffmpeg switch, as HEIC is: the LGPL program and HEVC's patents are a consequence a person accepts |
| 3 | tonality-nle's history: brought in (filtered to the moved paths), or each step one commit naming the source commit? | **One commit per step, naming the source commit**; the full history stays in the archived private repository |
| 4 | The ProRes RAW decoder: stays private and separate until your patent assessment (its specification, §1)? | **Yes**: nothing of it comes here until you decide, and then only as a dependency |
| 5 | NLE's research (OPEN-GATE.md: your phone's measurements, no personal details found) published here? | **Yes**, after step 1's check |
