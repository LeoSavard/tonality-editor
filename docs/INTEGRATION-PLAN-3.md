# Integration plan, part 3: the installer and the full image

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

**Finished.** Steps A to D were merged, and step E, the owner's install, became production on 2026-11-21
(HANDOFF.md, "Production is Tonalité"). It is kept as a record.

Written 2026-11-15, after part 2's audit (#21). It replaces part 2's
phase 10 ("switching the deployed image") with a way to get there that anyone can use: an installer that asks
which modules to build, builds that image, writes the compose file, and remembers the answers.

## Answered by the owner on 2026-11-15

- **Edits that come out brighter or darker than in the full build are expected**: the core gave every lightness
  control more range. No migration, no exception for edits without a baseline.
- **Tri-X 320 stays as it is.** Its file follows the sheet; that it is darker is the film.
- **HP5 Plus is included**, under the rule already decided on 2026-11-14: a trace that has reached zero inside
  its graph stays zero past the graph's end. Its file imports under that rule today (the audit rendered the
  owner's HP5 Plus edit through it); nothing about the stock changes here.

## What the installer is

One shell script, `./install`, at the repository's root. It needs Docker with Compose and nothing else on the
host. It does four things, in order: asks, builds, writes, starts.

### 1. The checklist comes from one file

`deploy/options.toml` lists everything a person can tick, and is the only place the installer learns of an
option. One entry per option:

```toml
[[option]]
id = "depth"
title = "Depth effects"
about = "Lens blur and haze by distance."
feature = "depth"          # the cargo feature it turns on
requires = ["masks"]       # ticking it ticks these
ml = false                 # true: the image is built with --target ml (the models, about 4 GB of GPU memory)
```

The seven modules of `docs/MODULES.md` are its first entries: `luts`, `proof`, `copies`, `film`, `immich`,
`masks` (`ml = true`), `depth`. Two build switches that are not modules are listed in a second table, because
they carry consequences a person must accept one by one and so are never part of "everything":

- `heif` — HEIC through libheif, run as a separate program (LGPL, and HEVC's patent pools; the Dockerfile says
  why the published image has none). Always asked on its own, default off.
- `browser-raw` — LibRaw in the browser (needs Emscripten at build time). Default on.

A test (`cargo test -p tonality-api`) fails when the file and the `full` feature disagree, so a module cannot be
added to the build without becoming a checkbox, and the other way round.

### 2. What it asks

**First install.** Three choices, then the checklist only for the third:

```
Which parts of Tonalité do you want?
  1) Everything           all seven modules, and whatever later versions add
  2) The core only        the editor, nothing else
  3) Let me choose        a checklist
```

Then only the questions the ticked options need:

- always: the photo folders, the port (the first free one from 8080 is proposed; never assumed), the account
  that owns the photos, the GPU (NVIDIA through CDI, Intel/AMD through `/dev/dri`, or none — detected, proposed,
  confirmed);
- `immich`: Immich's address, the admin key's file (optional), whether cookies are `Secure`;
- `film`: a folder of stock files to import (optional), and the two standards' files for colour stocks
  (optional; without them a colour stock is listed and not rendered, as today);
- or, instead of the folder questions, `--config my.toml`: an existing `tonality.toml` used as it is.

**Every later run** starts from what was answered before:

```
Tonalité is installed with: everything (luts, proof, copies, film, immich, masks, depth), HEIC on.
Photos: /mnt/photos   Port: 8080   GPU: NVIDIA

  Enter) Keep these settings
  e)     Edit them
```

Enter rebuilds with the same answers and asks nothing else. "Edit" walks the same questions with the current
answers as the defaults.

**When the version being installed has options the last install had not seen**, they are shown before that
prompt, each with its line from `options.toml`:

```
New in this version:
  [x] Print sizes — lay an export out on a sheet of paper        (on: you chose "everything")
```

- Installed with **Everything**: new options are on, and Enter keeps going with them.
- Installed with **the core only** or **a checklist**: new options are off, and Enter keeps going without them;
  the line says `(off: press e to add it)`.

In both cases Enter still means "as it is"; the only difference is what "as it is" includes. An option that a
version removes is dropped, with a line saying so. Each new option is announced once: after a run it counts as
seen.

**Without a terminal:** `./install --yes` keeps the current settings (and fails on a first install),
`--all`, `--core`, `--modules film,luts`, `--print` (write the files, build and start nothing).

### 3. What it remembers

`tonality.install` beside the compose file it writes (`--dir`, default `./deploy/installed/`, git-ignored): plain
`key=value` lines, readable and editable by hand.

```
mode=all                    # all | core | chosen
modules=luts,proof,copies,film,immich,masks,depth
seen=luts,proof,copies,film,immich,masks,depth,heif,browser-raw
heif=1
port=8080
…
```

`mode` is what makes "everything" mean everything later; `seen` is how a new option is told from one that was
declined.

### 4. What it builds, writes and starts

- **Builds** `docker build --build-arg FEATURES=<the features> [--target ml] [--build-arg HEIF=1] …`, tagged
  `sidecar:<version>-<short hash of the options>` and `tonality:installed`. The image that was `installed` before
  is kept as `tonality:previous`, and `./install --back` starts it again with the settings it was built for.
- **Writes** `compose.yaml` (one service, `tonality serve`; the file says it is generated and by what answers)
  and, unless `--config` gave one, `tonality.toml`. The compose project's name is asked once and pinned, so the
  volumes stay with the install.
- **Starts** it, waits for `/api/health`, then checks `GET /api/capabilities`: the modules the server reports
  must be the ones ticked, or the install says which differ and stops.
- **Imports the stocks** from the stock folder with a new command, `tonality stock import FILE…` (module `film`),
  run in the image against the state volume. It is the same check `/api/stocks` applies; a refused file is
  reported with the reason and the install goes on. No stock file is in the repository or the image: named
  stocks stay the operator's own files.

## Steps

Each is one pull request against `main`, gates and parity as in part 2.

| | Step | Done when |
|---|---|---|
| A | `deploy/options.toml`, and the test tying it to the `full` feature and to `docs/MODULES.md` | the test fails if either side gains or loses a module |
| B | `tonality stock import` | a unit test imports the synthetic stock and refuses a short one with the API's message |
| C | `./install`: questions, `tonality.install`, build, compose, start, checks, `--back` | `dev/test-install` passes (below); `docs/INSTALL.md` section 2 is the installer; `deploy/compose.yaml` stays as the hand-written example |
| D | The image workflow also publishes the full image (`:full`, with the models; no HEIF) | a tag push produces both; the installer may pull instead of build when the ticked set is exactly one of the two |
| E | **STOP.** The owner's install, beside production | see below |

**`dev/test-install`** runs the script with a stand-in for `docker` that records its calls, and checks:

1. first run, "everything": the build has `FEATURES=full --target ml`; `mode=all`;
2. second run, Enter: the same build line, no question asked;
3. `options.toml` gains an option, install was "everything": it is announced, on, and in the build;
4. the same with a checklist install: announced, off, not in the build; a third run does not announce it again;
5. "edit" changes one answer and keeps the rest;
6. ticking `depth` ticks `masks`;
7. the compose file passes `docker compose config` (the real one, in CI);
8. `--yes` on a first install fails with a sentence, not a default.

One real run closes step C: a core install and an "everything" install on this machine, each on its own project
name and port, the editor opened in a browser on each.

## Step E: the owner's install (part 2's phase 10)

Not started until asked. With the installer:

- directory `~/sidecar-core/` (outside both repositories), project name `sidecar-core` — not `tonality`, whose
  volumes are production's;
- everything, HEIC on (the library is mostly HEIC and JPEG);
- `--config` a copy of the deployed `tonality.toml` with `worker_url` removed and `secure_cookies` moved under
  `[immich]`; it is run this time, not only read;
- a free port that is not 8090, 8091 or 8092;
- the libraries mounted **read-only**, a fresh state volume, the NVIDIA GPU;
- the standards from `~/.config/sidecar/standards/`; stocks from `~/.config/sidecar/stocks/`, into which the
  HP5 Plus, Tri-X 400, Tri-X 320 and SFX 200 files are copied from `testdata/cache/stocks/` as they are.

Production's containers, volumes and Immich are not touched. The swap, and going back, stay the owner's to do
or to ask for; `--back` and the kept `sidecar:local` image are the two ways back.

Known before starting: with the libraries read-only an edit cannot be saved there, and an export "to Immich"
would write to the real Immich. The first is checked on a copy before the owner is asked to look (what the
editor says when a sidecar cannot be written); the second is left alone: no export to Immich is made by me.

## Waiting on the owner

1. **Build always, or pull when possible (step D)?** Building "everything" takes a long time the first time
   (the models). Publishing a full image lets "everything" installs skip the build. Recommended: yes, as step D,
   after the installer works by building.
2. **Provia 100F** is left out of the stock folder until question C is answered (recommended: sensitivities as
   the sheet shows them, dyes held at their last value). It can be added by one `tonality stock import` later.
3. **Where the installer's files live** by default: `./deploy/installed/` in the clone (proposed), or a folder
   outside it.
