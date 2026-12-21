# One server: Tonalité NLE folded into Tonalité

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Planned 2026-12-12 at the owner's word, and answered by the owner the same day ("Decided by the owner", at the end).
Not built.*

*Revised 2026-12-13: the owner split video into a core and modules. [VIDEO.md](VIDEO.md) holds the split (`video`,
`video-editor`, `video-steady`, `video-formats`, in place of the three parts below) and the order of the work; the
history, the clean room and the licensing here still stand.*

The owner asked for Tonalité for iPhone and Tonalité NLE's iPhone app to become **one app**, talking to **one
server**, and for Tonalité and Tonalité NLE's server to become **one program**. This repository and
[LeoSavard/tonalite-ios](https://github.com/LeoSavard/tonalite-ios) carry the project from here. Tonalité NLE
([LeoSavard/tonality-nle](https://github.com/LeoSavard/tonality-nle), private) and its clean-room ProRes RAW decoder
([LeoSavard/tonality-nle-prores-raw](https://github.com/LeoSavard/tonality-nle-prores-raw), private) come here whole,
history and all, and are then archived. In the owner's words, they "have served their purpose and it's now an
interesting legacy": they "get new leases on life in the single project". This page is the server's half. The app's
half is tonalite-ios's docs/ONE-APP.md.

## What the owner asked for

- **One app on the phone:** Tonalité, from tonalite-ios. It holds the camera (Tonalité NLE's capture module, tested
  as OpenGateLab), the photo editor and the video editor.
- **One server:** this repository's program, still named Tonalité (`tonality`). The phone pairs once, with one token,
  and everything it asks of the owner's computer goes to one address: photos (helper mode, DEVICES.md), footage (the
  videos folder, DEVICES.md "Footage") and video.
- **Video as a module in three parts, each opt-in:**
  - **the camera**, lab and all;
  - **the editor**, basic, for most uses, reading the iPhone's HEVC;
  - **the advanced formats**: the ProRes RAW decoder, HEVC encoding, and the rest.

  The owner's own server builds all three.
- **Everything comes:** the research (published), the clean-room record, the ProRes RAW specification and the decoder.
- **History comes too**, as a series of pull requests that each add one piece, starting with the research.

## What this changes in earlier decisions

Each of these was decided before. The owner's request reverses or settles it. They are listed so nobody follows the
old rule by mistake.

| Earlier decision | Where | Now |
|---|---|---|
| Tonalité NLE is a separate repository, with Tonalité as a git submodule; "Tonalité stays a photo editor" | tonality-nle docs/PLAN.md §9 | Its server comes here as the module **video**, in three parts. The core stays the photo editor. With the parts left out, the build is today's to the byte. With them in, no photo pixel moves (MODULES.md's rules). |
| `nle serve` checks the phone's token by asking Tonalité (APP.md, the owner's answer 2), and needs a proxy rule of its own | tonality-nle docs/APP.md | No longer needed: it is one process. The `devices` layer already guards `/api/device/`. The video routes for the phone live under that prefix and run as the device's person. |
| OpenGateLab becomes the app (APP.md, the owner's answer 1) | tonality-nle docs/APP.md | Tonalité for iPhone becomes the app. The test app becomes a separate app, maintained in tonalite-ios (ONE-APP.md). |
| The ProRes RAW decoder lives apart from the planning repository, and its specification is read only by clean sessions | tonality-nle docs/CLEAN-ROOM.md | The clean-room work is finished. The decoder, its specification, its four sessions' statements and the register come here as a record (below, "The clean room, as a record"). |
| "Tonalité never opens the files" sent as footage | DEVICES.md, "Footage" | Still true of the core and of `devices`. The video module reads the videos folder as a footage root, read only, and writes only its own files (`developed-full.mov` beside a take, proxies in the cache). |
| This repository is the core; a left-out feature comes back only when the owner asks | CLAUDE.md, MODULES.md | The owner asked. Video comes in as a new module, following "How a module comes back". |

What does not change: Apache-2.0; every pixel operation written once, in WGSL; the core is one person and folders;
the owner's photo libraries are read only; GitHub Actions only on a release tag; production is the owner's to
deploy.

## The shape

```
Tonalité for iPhone (tonalite-ios)                       tonality serve (this repository), one port
  Recent photos, the photo editor ─────────┐               ├── api (axum)
  Camera: photo and video modes            │  one token    │     core: roots, assets, edits, exports
  Takes: the upload queue, the marks ──────┼──────────────▶│     devices: /api/device/… (pair, capabilities, self)
  The video editor                         │  /api/device/ │     footage: /api/device/footage/… → <videos>/<yyyy>/<day>/<take>/
  Settings → Your server ──────────────────┘               │     video:   /api/video/… for the web,
                                                           │              /api/device/video/… for the phone
web browser ── the photo editor, and /video ──────────────▶│
                                                           └── tonality-worker (loopback)
                                                                 decode, proxies, preview, export  (photos, as today)
                                                                 video jobs: probe, proxies, take develop, exports
                                                                   │ read only                 │ read-write
                                                                   ▼                           ▼
                                                     photo roots · footage roots ·      state · cache ·
                                                     the videos folder                  projects · outbox
```

One process answers the phone and the browser. One worker owns the GPU. Video jobs go through the worker's queue,
so a long proxy or take develop never takes the GPU from an open photo. Interactive photo work is served first, and
a video job yields between frames.

## The three parts

Each part is its own cargo feature and its own entry in `deploy/options.toml`, so `./install` offers them one by
one. `full` lists all three, and the owner's server is built with `full`.

| Part | Feature | What it holds | Needs |
|---|---|---|---|
| **The camera** | `video-camera` | What the server does for the phone's camera: a take's mosaic developed at full size on the GPU (`tonality-capture`, from `nle-develop`), written beside the mosaic, with progress for the phone; the take's status for the phone's marks; the lab's server side (the develop's measurements, `tonality-dev take …`). The research behind it is OPEN-GATE.md. | `devices` (the phone's pairing and footage intake) |
| **The editor** | `video-editor` | The prototype, grown: footage roots, probe, content keys, proxies, thumbnails, projects (the storyline), exports, the `/video` page; takes from the videos folder listed as clips. Basic, for most uses: it **decodes HEVC**, so it reads the iPhone's own footage (the owner, 2026-12-12). | ffmpeg, run as a separate program (below) |
| **The advanced formats** | `video-formats` | What needs our own decoders or carries its own consequences: **ProRes RAW** through our clean-room decoder and Tonalité's RAW ingest (preview, proxies, exports graded as a photo is), **HEVC encoding** (HEVC proxies and exports; the editor alone makes them in AV1 or H.264), Apple Log and Apple Log 2, and later CinemaDNG and MCRAW (NLE PLAN.md §4.7). | `video-editor` |

The camera and the editor stand alone. A server with only the camera develops takes for the phone without listing
them as clips. A server with only the editor cuts footage without the phone's camera. The advanced formats add to
the editor and turn it on.

**What is never gated:** the WGSL and its uniform structs, the take folder's files (`mosaic.json`, `settings.json`,
`frames.csv`, …), the project format, and the decoder's specification. Every build can read what any part wrote.

## What moves where

| From | Here | Notes |
|---|---|---|
| tonality-nle `docs/RESEARCH.md`, `docs/research/OPEN-GATE.md` | `docs/research/` | Published, as the owner decided. Comes first (step 1). |
| tonality-nle `docs/CLEAN-ROOM.md`, `docs/specs/PRORES-RAW.md`, `tools/apple-oracle` | `docs/clean-room/` (the rules, the register, the specification at its last revision, the Apple oracle) | A record of how the decoder was made. |
| tonality-nle-prores-raw (the decoder, its tests, fuzz targets and seeds, the GPU path, `apple-oracle/`, README with the four sessions' clean-room statements, `QUESTIONS.md`, its `.claude/settings.json` fetch rules) | `crates/prores-raw` (`tonality-prores-raw`), its WGSL in `shaders/prores_raw/`; the statements and questions under `docs/clean-room/` | Its fixtures stay git-ignored and are listed by name and checksum, as now. |
| tonality-nle `crates/nle-shaders`, `shaders/{raw,ios,video,uniforms}` | `crates/msl` (`tonality-msl`, with `tonality-dev msl`); `shaders/capture/`, `shaders/video/`, `shaders/uniforms/` | The generator of the phone's Metal kernels, for both halves of the app. tonalite-ios checks its kernels against it (ONE-APP.md, `dev/sync-kernels`). The uniforms are already made by `#[derive(Uniform)]`. |
| tonality-nle `crates/nle-develop` | `crates/capture` (`tonality-capture`), with `tonality-dev take …` | The camera part. Its ffmpeg is run as a separate program, as now. |
| tonality-nle `crates/nle` and its page | `crates/video` (`tonality-video`), routes mounted by `tonality-api`; the page served at `/video`, then translated to Svelte in `web/src/lib/modules/video/` | The editor part. `nle serve`'s own `main.rs` and port go. Footage roots become roots in the configuration (`kind = "footage"`). |
| tonality-nle `docs/PLAN.md` (the server's sections), `AUDIO-SYNC.md`, `CAPTURE.md` (its server half), `MODULES.md`, `HANDOFF.md` | `docs/VIDEO.md`, `docs/AUDIO-SYNC.md`, `docs/CAPTURE.md`; MODULES.md's rows; HANDOFF.md's open items | Each keeps its dates and the owner's decisions. The iPhone sections (PLAN.md §5, APP.md, CAPTURE.md's phone half, INSTALL.md's iPhone sections) go to tonalite-ios. |
| tonality-nle `dev/Dockerfile` (Debian's ffmpeg) | `dev/Dockerfile` gains ffmpeg for development | |
| tonality-nle `ios/` | **tonalite-ios** | ONE-APP.md. |
| tonality-nle `third_party/tonality` (this repository, as a submodule) | gone | Its crates are workspace members here. NLE's `naga = "=30.0.1"` pin follows this workspace's `naga = "30"`. |
| `CLAUDE.local.md`, the owner's footage, the scratch drive | **never** | Not in git, and they stay out. |
| The ffmpeg clones and `ffmpeg-prores-raw-bayer.patch` on the scratch drive | **never** | They are ffmpeg's LGPL code, not this project's. The register names them, and that is enough of a record. |

## The history, piece by piece

Each step below is one pull request that brings one piece **with its own commits**:

1. Clone the source repository fresh.
2. Keep only the piece's paths, moved to their new places (`git filter-repo --path … --path-rename …`).
3. Merge the result into a branch from `main` (`--allow-unrelated-histories`).
4. Add one last commit that fits the piece to this repository: attribution lines, workspace paths, NOTICE, checks.
5. Merge the pull request with a merge commit, as this repository already does, so the commits stay.

`git log --follow` on a moved file then reaches back into its NLE days.

- **What becomes public.** tonality-nle's 59 commits and the decoder's 21 were scanned on 2026-12-12, every line of
  every diff, for addresses, paths, device and team identifiers. **None were found.** Their commits carry the same
  three author addresses this repository's public history already does. OpenGateLab's `build-and-install` reads the
  team ID from a variable. Each pull request's branch is scanned again before it is pushed.
- **Branches first.** tonality-nle's `opengate-recorder` is already inside `opengate-two-tracks`, which is 50 commits
  ahead of its `main`; it is merged into `main` before the first piece is cut. The decoder's `decoder-spec-r4` holds
  r1 to r3.

## How it follows the module rules

As MODULES.md, "How a module comes back":

- **Features** `video-camera`, `video-editor`, `video-formats` on `tonality-api`, `tonality-worker`,
  `tonality-devtools` and `tonality`, as each needs them. `full` lists all three. A build without them has no
  `/api/video/` and no `/video`, and runs no ffmpeg.
- **Entries in `deploy/options.toml`**, and rows in MODULES.md's "Modules present" with their smoke scripts. The
  scripts use a drawn take and short synthetic clips, never the owner's footage. The test that holds options,
  `MODULES` and MODULES.md together catches a missing one.
- **The server says what it has.** `GET /api/capabilities` names each part. `GET /api/device/capabilities` gains a
  `video` entry beside `footage`, saying what the server can do with a take. The phone shows a server feature only
  where the entry says so, as it already does for `footage`.
- **Who is asking** is `person::id()`. A phone's request runs as the device's person, set by the `devices` layer.
  A browser's runs as the core's one person, or the signed-in one with module `immich`.
- **No pixel moves.** The core's parity cases pass unchanged with and without each part.
- **Credits.** NLE's NOTICE credits Tonalité, vkdt (already here) and naga (already a dependency here). The decoder
  uses rayon, wgpu, pollster and bytemuck (all already here). Anything else a piece brings goes into NOTICE and
  THIRD_PARTY_NOTICES.md with it.

## The phone's routes

All under `/api/device/`, so the proxy rule in INSTALL.md already covers them. The `devices` layer checks the
token, HTTPS and failed attempts.

| Method | Path | Purpose | Part |
|---|---|---|---|
| (existing) | `/api/device/pair`, `capabilities`, `self` | pairing, what the server offers, unpairing | `devices` (#37) |
| (existing) | `/api/device/footage/…` | a take's files, resumable, checked by SHA-256 | `devices` (#38) |
| GET | `/api/device/video/take?day=…&take=…` | the take as the server sees it: each file with its size and where it is (for the phone's marks), its developed movies, and whether the editor lists it | camera |
| POST | `/api/device/video/take/develop` | develop the take at full size on the server; the job's id | camera |
| GET | `/api/device/video/jobs/{id}` (and its events, SSE) | the job's progress, then the developed movie's name | camera |
| GET | `/api/device/video/take/file?…` | a range request for the server's `developed-full.mov`, for Save to Photos | camera |
| | `/api/device/video/…` library, projects, proxies, exports | the phone's video editor working on the server's footage | editor (with the phone's editor, ONE-APP.md) |

The take's key is the one both sides already use (NLE PLAN.md: the file's size and its first and last 4 MiB). A cut
made on the phone before the upload ends needs no relinking.

## One rendering, three places

The phone's video editor is built natively, but with the same math and operations as the web's (the owner, as for
the photo editor). **The phone, the web and the server must agree on colour and on the renders that come out.** So:

- **The same math:** every pixel operation in WGSL, run by wgpu here, WebGPU in the browser and Metal on the phone
  (MSL from `tonality-msl`).
- **The same operations:** the timeline's model and its operations, the grade's parameters (`EditParams`) and the
  project format are written once, here, and the phone reads the same definitions.
- **Held together by parity checks:** a still from each place compared by this repository's bounds (mean ΔE2000 ≤ 0.5,
  p99 ≤ 2) for every look and format the editor offers. An export's frames are compared with the phone's preview, as
  NLE PLAN.md phase 4 asks.

## The image and the install

- **ffmpeg** is run as a separate program and never linked, for the camera (it writes the developed movie) and the
  editor (probe, proxies, exports). The published image's ffmpeg is an LGPL build (no `--enable-gpl`, no
  `--enable-nonfree`, no x264 or x265), with its licence in `/usr/share/doc/tonality/`. HEVC **decoding** is in every
  build with the editor, since the iPhone records HEVC; the installer says the editor carries HEVC's patent pools.
  HEVC **encoding** (the GPU's encoders through ffmpeg) is enabled only with `video-formats`. The core image is
  unchanged.
- **ProRes RAW's patents.** The clean-room method answers copyright, not patents (the specification, §1). The decoder
  sits in the advanced formats, opt-in, so a person who ticks it accepts that too.
- **The GPU's video engines.** NVENC and NVDEC need `video` in `NVIDIA_DRIVER_CAPABILITIES` (today
  `compute,utility,graphics`). VA-API needs `/dev/dri`, which the install already passes for Intel and AMD. Set only
  in a build with a video part.
- **One install.** `./install` offers the three parts. The owner's install ticks everything. The separate `nle serve`
  container is removed once the editor part does what it did, and its footage roots move into Tonalité's
  configuration.
- **One proxy rule.** Nothing new for the phone. `/video` sits behind the same login as the editor.

## Licensing, carried over

These rules come from tonality-nle's CLAUDE.md and join this repository's CLAUDE.md in step 3:

- **ffmpeg is run as a separate program, never linked.** A published image ships only an LGPL build of it.
- **Never copy, translate or closely paraphrase code from** Kdenlive, MLT, Shotcut, OpenShot, libopenshot, Olive,
  Pitivi, Flowblade, Blender or Videomator (added to the existing list). Their documentation may be read.
- **The Blackmagic RAW SDK** may not be redistributed: nothing of it in the repository or an image, ever.
- MIT, Apache-2.0 and BSD projects (OpenTimelineIO, mp4box.js, OpenCut, FreeCut) may be ported with credit.

## The clean room, as a record

The decoder was written from the specification alone, by four sessions that never read ffmpeg's decoder. Their
statements and the register are why it can be Apache-2.0. Kept here, they stay true only as long as the decoder's
later changes keep to the same line. **Whoever changes `crates/prores-raw` or `shaders/prores_raw/` must not read
ffmpeg's ProRes RAW decoder or `proresraw_rs`.** A session that has read them may still amend the specification, as
the specification side always did. `docs/clean-room/README.md` says this in a few lines, and links to the register,
the statements and the specification.

## Steps

Each step is a pull request to this repository, bringing its piece's history (above). Nothing is deployed without the
owner. The app's steps (ONE-APP.md) are named where they meet these.

| # | Step | Done when |
|---|---|---|
| 0 | This plan, and ONE-APP.md | the owner has answered (done 2026-12-12, but for the open question) |
| 1 | **The research.** tonality-nle's `docs/RESEARCH.md` (now `docs/research/video-editors.md`), `docs/research/OPEN-GATE.md`, `docs/CAPTURE.md` and `docs/AUDIO-SYNC.md`, with their history, from its `opengate-two-tracks` (done 2026-12-16; tonality-nle then archived) | the research reads here, its links fixed to their new places |
| 2 | **The clean room and the decoder.** The register, the rules and the specification under `docs/clean-room/`; the decoder as `crates/prores-raw`, with its history from both repositories | `cargo test -p tonality-prores-raw` passes in the dev container (the fixture tests skip when the fixtures are absent, as now); `cargo deny` passes |
| 3 | **Shaders and the MSL generator**, with CLAUDE.md's carried-over rules | `cargo test --workspace` passes; `tonality-dev msl` writes kernels identical to the ones in NLEKit today (compared byte for byte); NLE's parity example passes on wgpu |
| 4 | **The camera part.** `tonality-capture` and `tonality-dev take`; feature `video-camera` with its options entry | a drawn take develops to the same frames as `nle-develop` at the source commit |
| 5 | **The editor part.** `crates/video` from `crates/nle`, feature `video-editor`, `/video`, ffmpeg (with HEVC decoding) in the image, its smoke script | a day of the owner's footage from three cameras proxies and plays from the one server, and the separate `nle serve` container can go |
| 6 | **The advanced formats.** Feature `video-formats`: HEVC encoding in the image's ffmpeg; ProRes RAW through the decoder and Tonalité's RAW ingest, in the library, proxies and exports (the decoder a private program the owner's image alone holds; a clip developed once into an HLG film: docs/VIDEO.md, "ProRes RAW") | a ProRes RAW clip from an iPhone previews, proxies and exports from the one server |
| 7 | **Takes from the phone.** The videos folder as a footage root; a take folder as one clip; `/api/device/video/take` | a take uploaded from the phone (ONE-APP.md) plays at `/video`, and the phone's marks read "Phone and server" |
| 8 | **The develop on the server.** A worker job through `tonality-capture`; `developed-full.mov` beside the mosaic, written under a temporary name and renamed when whole, carrying the take's date; progress for the phone | the app's Develop → On my server gives the full-size take back, sorted next to its mosaic |
| 9 | **The editor's operations and parity.** The timeline's model and operations as the phone reads them; the parity cases across wgpu, the browser and the phone's Metal | the phone's render of a cut matches the server's export within the bounds |
| 10 | **The video editor on the web.** `web/src/lib/modules/video/` in Svelte with the kit, on the same operations (NLE PLAN.md phase 5) | a cut started on the phone is finished in a browser |
| 11 | **Archive** tonality-nle and tonality-nle-prores-raw on GitHub, read only, their READMEs pointing here | nothing refers to `nle serve` but history |

Steps 1 to 4 need no GPU beyond the software renderer. Step 5 needs the owner's footage on the server (copies under
`testdata/cache/`), and steps 7 and 8 need the phone. ONE-APP.md's first steps can be built beside steps 1 to 5.

## Risks

- **The image grows.** Every video part is opt-in, so the core image and its users see no change.
- **One GPU for both.** A take develop runs for minutes. The worker's queue must keep the photo editor responsive.
  Step 5 measures a photo's preview time while a proxy job runs.
- **The record must stay true.** The decoder's clean-room statements hold only if later changes keep to the rule above.
- **Two projects' habits in one repository.** NLE's documents and code already follow this repository's style (its
  page moved to the style guide on 2026-12-12). Its "Part of Tonalité NLE" lines become this repository's in each
  piece's last commit.

## Decided by the owner (2026-12-12)

| # | Question | The owner's answer |
|---|---|---|
| 1 | The one program's name | **Tonalité** (`tonality-editor`) |
| 2 | Video in the published image, or chosen at install? | **Opt-in**, in three parts: the camera (lab and all), the editor (basic, for most uses), the advanced formats (the RAW decoder, HEVC, and the rest). The owner's server builds everything |
| 3 | tonality-nle's history | **Brought in**, as a series of pull requests that each add one piece, starting with the research |
| 4 | The ProRes RAW decoder and the clean-room material | **They come too**: "they have served their purpose and it's now an interesting legacy". The decoder is the advanced formats' ProRes RAW |
| 5 | The open-gate research | **Published** |
| 6 | The phone's video editor | **Native, with the same math and operations as the web's.** The two must agree on colour and on the renders that come out |
| 7 | HEVC: in the editor or the advanced formats? | **Decoding in the editor**, so it reads the iPhone's footage; encoding stays in the advanced formats |

