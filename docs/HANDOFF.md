# Handoff

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Where the work stands, what waits on the owner, and what comes next. Read this first, then ARCHITECTURE.md (the
code map) and DESIGN.md (the specification). The sections below are dated, newest first. Last updated 2026-12-30.

## What this repository is

Tonalité, a RAW developer used from a web browser, at
[LeoSavard/tonality-editor](https://github.com/LeoSavard/tonality-editor). The repository has been **public since
2026-12-04**. Work lands on `main` through pull requests.

It began as the core of the original project (the repository `LeoSavard/sidecar-immich`, branch `light-model` at
57cc893, left untouched): the raw developer alone, for one person, over folders. The original's other features then came
back as modules, one pull request each, behind cargo features: look LUTs, soft proofing, virtual copies, film,
uploads, Immich, model masks and depth effects. The multi-frame merges came back as developer tools. What stayed
out, and why, is in MODULES.md.

The three integration plans that brought them back are finished ([INTEGRATION-PLAN.md](INTEGRATION-PLAN.md),
[part 2](INTEGRATION-PLAN-2.md), [part 3](INTEGRATION-PLAN-3.md), the installer). Production is an installed build
of this repository ("Production", below). What comes next is in "Next, in order", near the end, and in
ROADMAP.md.

## Where it stands (2026-12-28)

`main` holds everything (pull request #87, 72757d4). Production runs build ecc3938 (pull request #86), every module and
the add-ons `depth-da3`, `matte-vitmatte`, `subject-hr` and `segment-sam21`. The deploy branch is `video-prores-raw`:
a landing fast-forwards it, deploys from it, and merges it into `main` by a pull request, and only once the server
answers healthy (a landing that merged after a failed health check took production down on 2026-12-26; see
"Builds", below). Nothing waits to land. GitHub's CI is off on purpose (the free tier's minutes): don't start `ci.yml`
on GitHub. The checks are `dev/ci-checks`, run on the owner's Beelink for every pushed branch head (`beelink/checks`
on the commit; docs/CI.md) and by `./dev/run ./dev/ci-checks` before pushing; a landing also runs the release check's
smokes for what it touches. A plain checkout matters: `npm test`'s attribution check skips itself in a worktree inside
the dev container, and only a machine without a GPU encoder catches the contract's machine-dependent values.

**Builds.** Each checkout builds into a Cargo target of its own: the image's and the add-ons' BuildKit cache mounts are
named by `TARGET_CACHE` (the installer's checkout, each release-check worktree; pull request #80), because one shared
target let a release check's build of a branch leave its shader in production's build of `main`, which then failed to
start (2026-12-26; rolled back, fixed the same day). The dev image sets no `CARGO_TARGET_DIR` (pull request #87):
`dev/run` gives each checkout its own, and a command run without it builds into the checkout's `target/`. Production
keeps one image to go back to (`tonality:previous-tonality-live`, `./install --back`); the older untagged builds were
removed on 2026-12-28 with 414 GB of stale caches (the disk at 31 %).

**To try, the owner:** `tonality-send` on the Mac (Send footage → From a computer's Terminal → Set up a computer…, then
library access in Settings → Devices; it has run only against a stand-in so far); a clip's grade both ways between
the phone and the server (the phone's session asked the owner to, since a library grade's save writes to the
timelines that use it); Upright's Vertical on `IMG_3058.dng`, which lands at the slider's end (−100) in both editors.

**Known and left:** frames thrown away after Grade this frame collect under `video/stills`, with no cleanup yet; a
ProRAW's before and after doesn't show the tone-map switch alone (the owner: fine as it is); the server reads a DNG's
camera profile only where ExifTool runs (`read_extras`); `GET /api/assets/{key}/sessions` answers anyone who can open
the photo.

**Landed since 2026-12-21** (newest first; PEER.md has the details the phone needs; pull requests #64 to #87):
- **The dev image without a shared target** (pull request #87) and **builds in a target of each checkout's own**
  (#80): "Builds", above.
- **A piece's Level stands upright beside the meter** (pull request #86, 2026-12-28; PEER S-76; UI.md): the timeline's
  Level row is gone; its slot beside the meter is kept, so choosing a piece no longer moves the tracks.
- **A proxy names the generation that made it** (pull request #79; DEVICES.md, the proxy row): a proxy, a focus mask
  and a camera's JPEG carry an `ETag` of the photo, the size and the generation, with `Cache-Control: private,
  no-cache`; a generation moved shows at the next look instead of a day later. PEER S-77.
- **The phone's study on the web** (pull request #83; PEER S-74): white to press and blue for what is chosen, a second
  tap for switches only, explanations of 15 words with the rest a tap away.
- **Storage settings** (pull request #82; PEER S-72; "Storage settings: where files go", below), with the phone's
  contract from its main.
- **Numerics canonical, constants in the contract** (#77; PEER S-70); **events in every build, the phone's contract,
  the develop as a generated kernel and PNG export** (#75; PEER S-67 to S-69); **two lanes play on a phone** (#74);
  **Channels and its background colour** (#71, #72; PEER S-63, S-66); **Recent's last edit** (#69; PEER S-60); **the
  timeline's meter, largest picture and full screen** (#66).
- **Hardening and three bugs** (branch `s5-hardening`; merged and live, pull request #85, 2026-12-28; the owner's 2.1, 2.2 and 2.6–2.8 of
  2026-12-22; PEER S-75). (1) A saved edit's values are kept to their sliders' ranges and the save's answer names each
  (`clamped`), on every route that saves an edit (DESIGN.md §4, "Values kept to their range"): one table,
  `tonality_color::ranges::RANGES`, which the web's sliders read (`generated/edit/ranges.ts`, `state/ranges.ts`;
  `scripts/ranges.test.mjs` fails on a slider with ends of its own) and the phone copies
  (`contract/server/edit-ranges.json`). A saturation of 1e308 is kept at 100; nothing is clamped on read. (2)
  `geometry.rotate` counts quarter turns: a 90 is brought back to the 2 it rendered as, and named, rather than refused
  (a refusal would lose the rest of the save). (3) The installer's compose sets `MALLOC_ARENA_MAX=2` (glibc's arenas
  made the server's memory creep), as does the hand-written example. (4) A clip's Most enlargement is kept in its edit
  (`steadyBudget`) whether or not it is steadied: it went back to 10 % on reload. (5) A folded help's links and ⓘ past
  its line are `inert` until it is opened (`kit/Help.svelte`): Tab reached links no one could see. Smokes:
  `editor-wide`/`-narrow` (the folded help), `video-steady` (Most enlargement after a reload), `video-grades` (a grade
  kept to its ranges). The three golden cases whose edits held Contrast as the field at 35 and 25 (×35, ×25, which no slider makes) were corrected to 1.35 and 1.25 and blessed again by the owner (2026-12-27: "the three baseline renders now look right"); every other case is bit-identical.
- **Send footage from a computer's Terminal: `tonality-send`** (branch `s5-send-cli`; merged and live, pull request #84, 2026-12-27; build list
  2.5, the owner, 2026-12-22; SEND.md). A POSIX shell script, served by the server with its address in it
  (`GET /api/device/send/tonality-send`, `/api/device/send/install`, under the device prefix without a token), that
  replaces the owner's rsync script: the Send footage page's *From a computer's Terminal* → *Set up a computer…* shows
  one line that installs it and pairs the computer, which may send once the owner gives it library access in
  Settings → Devices, as for a phone (the owner, 2026-12-27; until then the tool and the page say so plainly); then `tonality-send list` (the volumes by number), `--dry-run N` (the server's plan per kind and folder),
  `N` (sent in resumable pieces, progress, what is there skipped, non-zero with a sentence on failure). The device push
  routes were already mounted under the library grant (2026-12-22, for the phone's panoramas; the build list's
  "written, not mounted" was stale); now tested refused without a token or the grant and planning as the browser
  (`contract/server/push-plan-card.json`). Why a script and not a Rust binary: SEND.md, "Why a shell script". Smoke
  `send-cli`.
- **Upright without WebGPU, and one decode for a ProRAW's before and after there** (branch `s5-fallback`; merged and live,
  pull request #84; the owner's list of 2026-12-22; "Upright and one decode for before and after, without WebGPU", below).
- **A clip's grade is its settings, not a frame** (branch `clip-grades`; merged and live, pull request #81, 2026-12-27; PEER S-73, answering
  P-85; the owner, 2026-12-26: "just save the settings that made the grade and apply them to the clip and any later
  frame that's used for grading"; VIDEO.md, "A clip's grade"). Grade this frame opens the frame at the clip's grade
  as it stands and its edit comes back as the clip's `grade`, the frame thrown away; an edit from before (a `still`)
  renders as it did until its grade is first saved. A timeline's piece keeps its own grade (an item's, and now a lane
  video's, rendered by the export and the viewer: `video.laneGrades`), graded with the timeline page's Grade tool; a
  clip put on a timeline takes a copy of its library grade, and before a library grade changes the server gives every
  piece with none of its own the grade it played with, so no timeline's look changes. An identity grade
  (`tonality_video::edit::is_identity_grade`) is none: no graded preview, no develop. Smoke `video-grades`. Landed with the phone's (its main dcc72aa).
- **The proxy's resample is explicit arithmetic** (branch `resample-explicit`; the owner judged output and speed and said
  yes; merged and live, pull request #78, 2026-12-27): `shaders/ingest/resample.wgsl` reads its four texels with `textureLoad` and writes
  the blend out in place of a hardware bilinear sampler, whose fixed-point weights differed from one GPU to the next
  (the phone's finding: mean ΔE2000 0.02 between its Mac-made vectors and this NVIDIA, the full-size pictures
  agreeing). `INGEST_GENERATION` 9: every cached proxy is made again once; a photo's export reads the demosaic and is untouched
  (a photo placed small in a video frame, and the frame-wide maps of a tiled export, go through the pass too).
  `RgbaF32::resampled` is the pass on the CPU, held to the GPU by `the_resample_is_its_cpu_twin`; `tonality-dev
  proxy-drift` measures two GPUs against each other (DESIGN.md, "Explicit bilinear in the proxy's resample"; PEER.md
  S-71). The phone's `Picture.resampled` and its `kernels.json` follow (the sampler binding is gone).
- **The browser's own decode reads a DNG's tags as the server does** (branch `fix/stale-home-smokes`; merged and live, pull request #76): the
  camera profile a DNG carries (forward matrices, hue/saturation maps, look table) and the gain a mosaic of the phone
  states. The TIFF walk and both readers moved from `tonality_raw::linear_dng` into `tonality_color::dng`, which the
  worker still runs and the colour wasm now does too (`sc_dng_color`); `develop.ts` merges what it returns into the
  colour model LibRaw's matrices give. The page copies the file's first megabyte into the wasm and then only the
  byte ranges the reader asks for: of the 47 MB `xtrans-blown.dng`, whose profile sits past a 20 MB embedded original,
  1.2 MB. `raw-parity` passes on all four of its files. The editor already drew an imported RAW with the server's
  colour model (`meta.info.color`), so nothing on screen changes: the browser's own model is what now agrees, the one
  a page with no server would render with (SERVERLESS.md).
- **A photo of the phone's own camera opens at the gain it states** (branch `as-seen`, on `panorama-own-exposure`; merged
  and live, pull request #73; PEER S-65, answering P-74; the owner's S18, 2026-12-25: "Yes, they should open at their stated exposure"). A
  mosaic DNG whose IFD 0's `Software` begins `Tonalit` takes its `BaselineExposure`, finite and within ±8, in the place of
  the stand-in 1.15 (`linear_dng::stated_by_tonalite`, read as LibRaw opens the file; `META_REVISION` 8, so cached
  metadata is read again). Every other maker's mosaic keeps 1.15. The browser's own RAW decode of a dropped file
  (`web/src/lib/local/develop.ts`) reads it too since 2026-12-25 (the entry above), so it no longer opens such a file at
  1.15. Landed with `panorama-own-exposure` and the phone's `as-seen` (its pull request #37).
- **The phone's method opens a panorama as bright as its frames, here too** (branch `panorama-own-exposure`; merged and
  live with `as-seen`, pull request #73; PEER S-64): `Tonalité stitch 7`, `stitch::opens`. The values are method 6's; only `BaselineExposure` differs. To
  land with the phone's branch of the same name, and with P-74 (a photo of the phone's own camera opened at the gain it
  states), which is not in it: without P-74 a package's frames open here at 1.15 beside a panorama that does not. The
  server's own solve (`own`) writes its middle frame's colour, so it follows P-74 by itself.
- **Channels: each channel fed by another, or turned off** (branch `channel-swap`; merged, PR #71, 2026-12-25; PEER S-63;
  "Channels", below, and DESIGN.md §7). To land with the phone's branch of the same name.
- **The phone's method draws a wide panorama flat, and one all the way round whole, here too** (branch
  `panorama-wide-flat`, stacked on `panorama-stated-gain`; merged and live, pull request #70; PEER S-61; "Flat with its far edges cut", below):
  `Tonalité stitch 6`, `stitch::projections`. To land with the phone's branch of the same name.
- **The phone's own panorama taken in place of its frames** (branch `panorama-finished`, stacked on
  `panorama-each-exposure`; merged and live, pull request #70; PEER S-59; "A panorama sent finished", below).
- **The phone's method takes frames each exposed on its own, here too** (branch `panorama-each-exposure`, stacked on
  `panorama-even-light`; merged and live, pull request #70; PEER S-58; "Frames each exposed on its own", below): `Tonalité stitch 5`, for the
  phone's new switch Vary. To land with the phone's branch of the same name.
- **The phone's method reads the dark, here too** (branch `panorama-even-light`; merged and live, pull request #70; PEER S-57;
  "The phone's method in a dark scene", below): `Tonalité stitch 4`, `stitch::tones`, the exposure, colour and tone
  fits weighed by light, the seams' preference for detail too. To land with the phone's branch of the same name.
- **The phone's method makes the frames meet along the seams, here too** (branch `panorama-seams-meet`, stacked on
  `panorama-light-change`; merged and live, pull request #68; PEER S-56; "Frames made to meet along the seams", below): `Tonalité stitch
  3`, `stitch::meet`, a frame's warp a grid of any side. To land with the phone's branch of the same name.
- **A frame taken when the light had changed is brought to the others, by both merges** (branch
  `panorama-light-change`, from main; merged and live, pull request #67; PEER S-55; "A frame taken when the light had changed", below):
  the phone's method is its 2 here too (`Tonalité stitch 2`: gains levelled on their middle one, a colour a frame,
  tones of red, green and blue each), and this server's own solve is `Tonalité pano 3` (a frame no matches join
  has its gain from its neighbours, a colour a frame, a package's gains levelled). To land with the phone's branch
  of the same name.
- **The server's own merge keeps all of its picture, and a photo never edited is drawn cropped as its file asks**
  (branch `own-merge-whole`, stacked on `flat-by-default`; merged and live, pull request #65; PEER S-54; "The server's own merge, whole",
  below): `server` and `cylinder` cut nothing and say where the picture is whole, as `phone` and `larger` do; a
  library's tile and an export of a photo never opened follow that crop.
- **Flat is the server's own merge's default; the cylinder is the way to ask for** (branch `flat-by-default`,
  stacked on `merge-crop`; merged and live, pull request #65; PEER S-53; "Flat by default", below): `straight-lines-option` had it the
  other way round, which the owner corrected. `server` keeps straight lines straight wherever the phone's merge
  does, and `cylinder` replaces `straight` as the fourth way.
- **A merge's file says where its picture is whole** (branch `merge-crop`, stacked on `straight-lines-option`; merged
  and live, pull request #65; PEER S-52; "A merge's file says where its picture is whole", below): `phone` and `larger` cut nothing,
  write the largest rectangle the frames fill as the DNG's `DefaultUserCrop`, and the editor opens a photo never
  edited cropped to it, Reset in the crop tool giving the rest back.
- **A panorama's fourth way** (branch `straight-lines-option`, stacked on `denoise-zero-gain`; merged and live, pull request #65; PEER
  S-51; "The server's own merge with its lines kept straight, a way to ask for", below): a choice between this
  server's own merge flat and on a cylinder where they differ. Which of the two is the default was turned about
  by `flat-by-default`, above.
- **Pictures larger than a texture** (branch `full-size`, stacked on `panorama-agree`; merged and live, pull request #64; PEER S-47;
  "Pictures larger than a texture", below): the editor's loupe and export draw a linear DNG of any size at its own
  pixels, and a merged panorama is no longer held to 16,384 pixels a side.
- **A panorama three ways** (branch `panorama-agree`, PEER S-45; "A choice after the first render", below): the first
  merge is the phone's picture; then the same larger and this server's own can be asked for, each a photo of its own.
- Panoramas' packages through Send footage (branch `pano-plumbing`, PEER S-41; merged and live, pull request #64): kept whole in
  `<state_dir>/panoramas/`, merged by the worker on arrival or later, filed as `merged_<package>.dng`; the device's
  push routes mounted; `/api/panoramas` and library mode's. The merge itself waits for the stitch
  (`tonality_worker::panorama::merge_package`, `BUILT`), which another session fills in.
- The phone's UI decisions on the web (PEER P-32, P-34; S-31): Masks → Add in groups; one "Medium" menu for B&W,
  colour film and film negative; colour stocks without None; the clip page plays through the timeline's own player and
  strip; a storyline clip's sound drawn along its foot.
- **Graded previews** (VIDEO.md, "Graded previews"): a graded or steadied clip plays graded, on its page and in a
  timeline's viewer, from an AV1 film the worker makes through the render's own develop at the proxy's size, named
  by the grade (three kept a clip). AV1 only: an iPhone without AV1 decoding plays the ungraded preview.
- Capabilities say which process version the server writes (`build.processVersion`, 14; S-30).
- The credits (`/credits`, `/api/credits`, `/api/device/credits`), generated from the lock files (S-29).
- The no-WebGPU editor's eight missing tools.
- Each timeline piece has its own level (`gain_db`, `muted`; S-27); the timeline has a level meter, and lane clips
  have waveforms.
- Chromium plays the server's own AV1 proxy where it can't play a clip.
- A mask for each person (`segment-sam21`; S-26; docs/research/people-masks.md).
- Clarity at process version 14 and ProRAW's own tone map at 13 (their sections below).

**Standing decisions** (hold for all work):
- No WebGL2 path (2026-12-21): a browser without WebGPU uses the server-rendered editor, which is improved instead.
  The editor's GPU work is compute shaders; a second pipeline would have to be kept in step.
- The owner tests in iPhone Safari as a Home Screen web app: design media for its rules first (a paused `<video>`
  may not load after a seek until played, `volume` is read-only, unmuted playback needs a tap, few videos decode at
  once). Chromium can't reproduce them: simulate, say what was verified and what reasoned, and ask for a retest.
- The phone's UI decisions are built on the web without asking again (2026-12-22): they come from the owner's own
  testing. Exception: the phone's smaller loupe.
- Previews and playback use Immich's thumbnails and encodes where it has them; the server's own proxies are AV1,
  720 lines. A developed take imported by Immich is fine (2026-12-22).

**The owner's decisions of 2026-12-22.** Those to build all landed by 2026-12-28 ("Next, in order"). Decided, nothing to build:
- Proof of holding the file is enough for a device's masks, even where Immich's sharing hides the photo.
- The credits keep their three behaviours: shown again at Home after a change, skipped by automation,
  `/api/credits` public.
- The clip-level fix (3d0edf5) stays on for every edit.
- The clipped-highlight fill is accepted as it is.
- A mosaic DNG's `BaselineExposure` stays ignored, but for the phone's own (Software beginning `Tonalit`), which
  open at the gain they state (the owner's S18, 2026-12-25; pull request #73).
- The server keeps its model's sky; Apple's sky matte stays the phone's.

**Out-of-gamut colour starts at Clip (0) for a new edit** (the owner's rule of 2026-12-08, applied 2026-12-22; PEER
P-36, S-38). It had been written then and left unmerged. Absent still reads 0 and a saved 100 keeps it, so no process
version. Three golden cases moved; the owner looked and they were blessed on 2026-12-22.

**`perf/rcd-fill-tile` was superseded.** Its tiled ingest kernels reached `main` on 2026-12-14 inside
`tonality-capture-shaders`, with a later driver fix (`rcd_rb_at_g`, 48f900a). The phone gets them through
`tonality-capture-msl` (PEER S-39). The owner deleted the branch.

**The owner's answers of 2026-12-23** (asked in the Claude Doc "Questions for Tonalité", where every question for the
owner now goes): `video-prores-raw` into `main`, yes; pull requests #58 to #60 reviewed before any merge; the Beelink
posts no status for a commit it can't check (`dev/beelink-ci`); unused Docker images removed (the installer's rollback
image kept); the work below in the order listed; the icon's H raised toward 1.98; the ProRes RAW decoder not published
yet (the patent questions are open); the phone wires panorama sending now (PEER S-48); the `full-size` branch landed
once it passes every check (live since 54d0449; `main` = pull request #64). Later the same day: the fork's panorama
stack above `full-size` (`own-straight-lines`, `denoise-zero-gain`, `straight-lines-option`, `merge-crop`) lands as
one, with **flat (straight lines kept) as the default** of the server's own merge and the choice still offered ("I did
choose flat as the default"); pull requests #58 and #60 fixed and merged after the Beelink passes, #59 reworked as a
planner on top of `dev/ci-checks`. 2026-12-24 (S12): `panorama-light-change` (stitch 2, pano 3) lands, live on the
server the same day the phone's branch of the same name merges, as their merge methods must match; `panorama-seams-meet` (stitch 3) the same way, after it (S13). Then `panorama-even-light` (stitch 4, S14) and `panorama-each-exposure` (stitch 5, S15), each pair
live on both sides the same day, method 5 only once the phone reports it working on the phone. The owner tested methods 4 and 5 on the phone ("they work well") and said to land
`panorama-finished` (S16) and `panorama-wide-flat`, method 6 (S17), in that order: the whole chain landed the same day. The golden renders
were blessed on 2026-12-22.

**From the phone:** S-10 was answered by P-11 (absent grade fields read as 0); the phone writes process version 14
(P-37) and plays the Level slider while it moves (P-38), on its branch `web-ui-port`. Answered in S-38: P-23,
P-24, P-27, P-36, P-41. For the owner: P-25 (device routes to import and remove a colour stock) and P-42 (a panorama
package, merged on the server and kept whole by Send footage).

## Focus stacks taken by hand (2026-12-30), branch `focus-handheld`

`tonality-dev stack` merges the owner's handheld macro stacks, which it refused: a new alignment,
`crates/merge/src/handheld.rs` (docs/research/multi-frame-and-denoise.md, "Focus stacks taken by hand"; PEER S-79).
The old alignment by details is behind `--tripod`. The focus measure is taken five times wider than before (a thousandth of the picture's
length; at a pixel it followed the noise), for every stack, tripod or not. From main, not merged. Checked: the merge crate's tests, and the
owner's ten groups by eye on this machine (the table there). Not done: ghosts of a subject that moved, the crop of
a stack whose scale runs far, the phone's twin, any way to ask for a stack from the editor (it is a developer tool).

## Upright and one decode for before and after, without WebGPU (2026-12-27), branch `s5-fallback`

Two of the owner's decisions of 2026-12-22 for the editor a browser without WebGPU gets ("Next, in order", 1).

- **Upright, built:** the Crop tool's Level, Vertical and Full are offered without WebGPU too. The page asks
  `POST /api/assets/{key}/upright` (`{ edit, colorSpace, longEdge, mode, focal, proof? }` → `{ geometry }`); the worker
  develops the proxy WebGPU would have on this screen with the edit (`develop_proxy`, what the page's
  `develop.output` holds), takes its luminance in the browser's arithmetic (`upright::luminance`: Rec. 709 over
  boxes to 800 px, single-float sums in the page's order, four decimals as `ColorPacker.upright`'s JSON rounds them)
  and solves with the function the wasm now calls too (`upright::stand_up`), the picture's size the proxy's. The
  edit's geometry is set as WebGPU sets it, and the server renders the view again. DESIGN.md §15, "Upright".
- **Upright, how close:** for one developed picture, the same answer to the last digit (worker test
  `upright_without_webgpu_is_the_browsers`, the browser's steps written out beside the route on a synthetic facade).
  Across the two GPU stacks (Chromium's WebGPU and the server's wgpu, one RTX A4000), Level, Vertical and Full gave
  the same geometry to the last digit on `hilite-d5-overcast-10pc.NEF` and `IMG_3058.dng`. In `IMG_3129.dng`, the
  smoke's own photo, the server finds the lines for no mode, so `fallback-tools-smoke.mjs` runs Upright → Vertical on
  the NEF (`--upright`), allowing 0.05°, 0.3 on Vertical and Horizontal, 1 on Aspect and 0.002 on the crop: the room
  two develops of one proxy may leave under the parity rule, unused today.
- **Before and after on a ProRAW, built:** the compared version (before, and the split's other side) is asked of the
  server with the edit's `cameraToneMap` (`comparedOnServer` in the editor, for the preview, the eyedropper and
  Measure), as WebGPU develops it from the proxy the page holds. The server opened the other decode's session at each
  flip and the edit's again at the next zoom (`open_session` keeps one session a photo): now one session serves both
  sides. The worker counts each photo's whole decodes, `GET /api/assets/{key}/sessions` (`{ held, opening, decodes:
  { sessions, proxies } }`).
- **Measured** (48-megapixel `IMG_3129.dng`, its edit at +0.7 EV with the tone map off, a fresh cache, Chromium without
  WebGPU at 1,400 × 1,000): before, the first flip 4,585 ms (a proxy decoded with the map, then its session opened, 7 s
  on the GPU, in place of the edit's), the zoom after it 8,488 ms (the edit's decode again), two sessions and two
  proxies decoded by the flip and the zoom, the worker's GPU memory 578 MiB with peaks of 956 MiB at each swap. After:
  223 ms and 2,040 ms (the zoom's proxy from the session), nothing decoded, 578 MiB throughout (834 MiB for a moment
  while the 4,096 px proxy is made, as before). Later flips, from the renders the page keeps: about 10 ms either way.
- **Decided here, not by the owner:** the compared side is developed from the edit's decode, as WebGPU already did; a
  compared version whose only difference is the tone map switch therefore looks like the edit, in both editors. The
  diagnostic route is public to whoever may open the photo, like its meta.
- **Checked:** `tonality-color`'s `luminance_is_the_browsers`, the worker's `upright_without_webgpu_is_the_browsers`
  and its session test's counts; `fallback-tools-smoke.mjs` (Upright) and `fallback-editor-smoke.mjs` (the ProRAW's
  flip: the request carries `cameraToneMap: false`, the server's counts do not move, under 1.5 s); the new step fails
  on the client from before.
- **For the owner:** whether before and after should show the ProRAW tone map's own difference. It would need the map
  applied on the GPU over one decode, in both editors (today it is applied in the decode, at full resolution, before
  the averaging down). And seen while measuring, in both editors alike: Vertical on `IMG_3058.dng` comes out at
  −100, the slider's end, worth a look by eye.

## Storage settings: where files go (2026-12-26), branch `storage-settings`

The owner asked for a page in the server's settings where the destination folder and the storage scheme are set,
kept for the phone to read once paired. Their answers: a folder and a scheme per kind (photos, a camera's clips, the
phone's takes, the phone's films and pictures), each starting from what the server did; new arrivals only; the phone
shows where files go and the server keeps filing; Immich's administrator alone changes them where there is sign-in.

- **Built:** `crates/api/src/storage.rs` (the settings in `<state_dir>/settings/storage.json` over the configuration,
  checked by `tonality_template::check`), read by every place that files an arrival (`push`, `footage`, `intake`, the
  browser's imports, a panorama's merged DNG); Settings → Storage (`web/src/lib/storage/`); `GET /api/device/storage`
  for the phone, named in capabilities, with an `ETag` and `304` (`contract/server/device-storage.json`). Docs:
  VIDEO.md "Storage settings", DEVICES.md "Where files go", UI.md "Storage"; PEER.md S-72.
- **Decided here, not by the owner:** the presets are By day (`{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}`), By month,
  By year and All in one folder; a take keeps the folder its run began in when the takes' scheme changes; the phone's
  imports always go under `imported/` in their day's folders; a plan's photo keeps its plan's folder; a folder Immich
  files itself is offered for photos only where the configuration already sends photos there.
- **Checked:** the api's tests (`storage::tests`, `tonality_template`'s `check`), `storage-smoke.mjs` in the `video`
  profile, the push, devices, uploads and api-contract smokes.

## The everyday gate, `./dev/check` (2026-12-22, reworked 2026-12-23), branch `helper/everyday-check`

The owner asked to "streamline the test suite, CI runner, crawler, regression testing, so that it takes less time for
updates to be released/deployed", then (2026-12-23): "rework #59 as a fast planner on top of the Beelink's
dev/ci-checks".

- **Built:** `./dev/run ./dev/check`, the fast, optional gate before a push (ARCHITECTURE.md, "Before pushing").
  `dev/check-plan.mjs` maps the paths changed since the branch's upstream (else `origin/main`; `--base` overrides) and
  in the working tree to crates: the crate that holds a path, the crates that embed it and their dependants, and the
  crates whose tests read it at run time (`CARGO_MANIFEST_DIR` joined with a path, now scanned as `include_str!` was:
  `contract/`, `shaders/`, `web/src/lib/formats.ts`, `deploy/`, `docs/MODULES.md`). dev/check then runs
  `./dev/ci-checks <steps>` with `CI_PACKAGES`, `CI_FULL_PACKAGES` and `CI_FULL_FEATURES` set; dev/ci-checks reads
  them in its four cargo steps and is unchanged when they are unset (the Beelink's run). The toolchain files, the
  workspace's `Cargo.toml`/`Cargo.lock`, `dev/Dockerfile`, `.cargo/`, `deny.toml`, dev/ci-checks itself and a path no
  rule covers run all of dev/ci-checks, and say why. The step commands are dev/ci-checks' alone: dev/check's own
  copies and its `--all` are gone. In a worktree, `./dev/check` from the host (it mounts the git directory
  read-only into the container). The planner's tests (`dev/check-plan.test.mjs`) run in the web's `npm test`.
- **Kept from the first version:** dev/release-check's `software-renderer` step runs the GPU crates alone
  (`dev/check-plan.mjs --gpu-crates`), and its `say`/`record`/`step` live in `dev/steps.sh`. Dropped: the workflow's
  Playwright cache (Actions are off).
- **Left out of dev/check on purpose:** the software-renderer pass the first version ran (dev/ci-checks has no such
  step; the Beelink has no GPU, so its run is the software renderer's).

## Channels (2026-12-24), branch `channel-swap`

The owner's idea, from a fault that had red and blue in each other's place: a tool in Effects with a column for each
channel (Alpha, Green, Red, Blue, in that order) and a block in each that a tap turns off or on and a drag moves to
another column. Asked, the owner chose both places for a RAW (its photosites or its finished picture), the finished picture
alone for "compressed formats", and a background colour with a wheel and a luminance slider, no fill among the choices.

What is built is in DESIGN.md §7, "Channels". Decided here, not by the owner: a block dropped on another column trades
places with the one there; the background starts black; the swap is of sRGB's channels on every output; a JPEG with no fill
is over black. A `null` in an edit doesn't outlive a save (the sidecar leaves it out), hence `fill` beside `background`.

Checked: the parity cases `channels-sites`, `channels-picture` and `channels-clear` (server's GPU against the browser's,
SwiftShader); `web/scripts/channels-smoke.mjs` end to end on an iPhone's DNG and a made JPEG; a TIFF and a JPEG exported
with no fill. Not done: a colour stock or a film's grade under the tool has no case of its own.

## The phone's merge and the server's are one (2026-12-22), branch `panorama-agree`

The owner, that day: "get the server and phone to agree completely in how they merge images … the phone and server
renders to be the same, or have both versions coexist in peace." What was built and measured is in
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "The phone's own merge, here"; the
phone's side is its branch of the same name (tonalite-ios, docs/PANORAMA.md, "The same merge on the server").

- **Built, in `tonality-merge`:** `stitch`, the phone's merge written again file for file (`METHOD`, "Tonalité
  stitch 1" then; 2 since `panorama-light-change`, 3 since `panorama-seams-meet`, 4 since `panorama-even-light`
  and 5 since `panorama-each-exposure`, above); `stitch::Decided` and `stitch::drawn`, a picture drawn from what a merge decided (the package's
  `merge.json`, which the phone's merge now writes); `stitch::editor` (feature `editor`), the editor's ingest and DNG
  writer around it: `merge_package(gpu, ingest, folder, out, software, options, progress)` is a folder in and the
  merged file out. `pano::METHOD` names the server's own solve.
- **Built around it:** `Ingest::demosaic_at` (a demosaic at a clip level the caller gives: a panorama's frames
  share one); `dng_write::write_with` and `DngNotes` (a merge's name, description and date; text written as the
  phone writes it); `tonality-dev pano-package` now merges as the phone does (`--own` for the solve it had,
  `--solve`, `--decided`, `--solution`, `--pictures`, `--keep-pictures`) and `tonality-dev same <a.dng> <b.dng>`
  says how far two merged files are from each other.
- **Checked:** `cargo fmt`, clippy on the core and the full builds with warnings denied, the workspace's tests, core
  (538) and full (735), among them `tonality-merge`'s 38 (the contract held on every number to the last digit, a
  picture drawn as decided the same to the last value, decisions of another method or other frames refused), and
  `npm test` (183), in the dev container. On six real packages against the phone's
  engine run on Linux: the same picture to every value from the same developed frames, deciding or drawing as
  decided; the same size and at most 0.010 % of values differing when this server develops and draws as the phone
  decided (the table in the research section).
- **The same on every machine (2026-12-23):** the contract's second case failed on the home server (a processor
  without AVX2) and on a Mac: glibc's routines for a processor with fused multiply-add, its others and Apple's differ
  in the last bit of a few sines and logarithms, and the solve amplifies it. `stitch::steady` (the phone's
  `Steady.swift` written again, held to `contract/phone/steady.json` to the bit) now gives the stitch its own, from
  + − × ÷ and √ alone; nothing in `stitch` calls the library's. Checked with glibc's other routines forced
  (`GLIBC_TUNABLES=glibc.cpu.hwcaps=-AVX2,-FMA,-FMA4,-AVX512F,-AVX`): the old code failed with the home server's very
  numbers, this one passes either way, every number 0.0 apart; the merge takes as long as before. A new
  transcendental in `stitch` goes through `steady`, here and on the phone, or the contract fails on some machine.
- **Not checked:** the phone's GPU develop against this one, and a phone's run of the contract with `Steady` in
  (a Mac's held, the phone's side reports, 2026-12-23: the research section, "What is not known"); `cargo deny` (no crate was added: `half` was in the workspace, and is now this
  crate's too, for its tests).
- **For whoever builds the job** (branch `video-prores-raw`, `crates/worker/src/panorama.rs`): the body of
  `merge_package` there is one call to `stitch::editor::merge_package`, with `tonality-merge`'s feature `editor`
  on. A pushed package keeps its `merge.json` with the folder: with it the job's picture is the phone's.
- **Answered by the owner, 2026-12-23:** the phone's limit of 150 million pixels is the phone's alone; the server
  offers more ("A choice after the first render", next).
- **Waiting on the owner:** whether the software renderer's ingest of clipped highlights is looked at (the research
  section, "What is not known", 3).

## A panorama sent finished (2026-12-24), branch `panorama-finished`

The owner: "Sending the panorama to the server is much much slower than processing it on the phone", and "I would send
the finished panorama and its seam map instead of the original files." A package with its bursts' kept frames weighed
6 GB and more; without them 0.5 to 1 GB; the merged picture weighs 0.2 to 0.5 GB.

- **What is taken:** `merged_<package>.dng`, `merge.json`, `panorama.json` (docs/DEVICES.md, "Panoramas"). The picture
  is the first merge: `run` files it as it files one of the worker's (`package::finished`), and it stays with the package.
- **What it leaves out:** the frames, named in `unsent`. The further ways need them (`Record::held`), and are offered
  once they are sent. A burst's kept frames are needed by nothing (`Package::needed`): `own` merges a burst again only
  where all of them are here.
- **Checked:** `panoramas::tests` (filed with a worker that would fail every merge; the frames sent after; waiting when
  asked to; a burst's kept frames not waited for) and the example `contract/server/panorama-finished.json`.
- **Not run:** a real phone's send, the page in a browser. The whole of `dev/ci-checks` passes.
- **For the phone:** its branch `panorama-send-finished` (P-62), which looks at `capabilities.panoramas.finished` and
  sends every file as before to a server without it. It offers to send the frames only of a panorama it drew smaller
  than they allow (the owner: "only for panoramas that would get a different result on the computer than the phone"),
  so most packages keep their `unsent`. Either side can land first.

## Flat with its far edges cut (2026-12-24), branch `panorama-wide-flat`

Stacked on `panorama-stated-gain`; merged and live, pull request #70. The phone's side is its branch of the same name
(tonalite-ios 32ff545, docs/PANORAMA.md, "Which projection"; PEER P-67), and **the two land together**, after method 5's
two. The owner chose, of panoramas that came out as bowed spheres, a flat picture that cuts off the far edges where that
is under a third of the view, ending 65° from its middle; and had a panorama all the way round keep the 16° opposite its
middle that it lost.

- **Built, in `stitch`** (`METHOD`, "Tonalité stitch 6" then): `projections` (`own`, `plan`, `left_out`), the rule that was
  `shape`, now decided before the frames are aligned; `Plan::bounds`, how far a frame reaches in a picture, for the plan,
  the render's rows and the seams' cells; the note `beyond its edges`. A `merge.json` has the same shape.
- **`contract/phone/panorama-merge.json`** is the phone's new one (`SOURCE` says its commit): its three cases as they
  were, and eight views without pictures, `views`, for the projection each takes and where each projection's picture ends
  (`stitch::contract::the_views_are_the_phones`).
- **The ways** (`ways::wide_and_flat`): a flat picture of the phone's that reaches 57° or more from its middle offers no
  `cylinder`. This server's own solve draws nothing flat that wide (`pano::FLAT_REACH`): it is a cylinder or a sphere by
  itself there, and the way would have been refused every time. So **for such a view the phone's picture is flat and
  this server's own is not**; `phone` and `larger` are flat.
- **Checks run:** `./dev/run ./dev/ci-checks` whole on the software renderer, in a worktree: all eleven steps passed. And
  one of the owner's captures that goes all the way round (21 frames, 17,610 × 8,518): drawn here as the phone's merge
  decided, 0.0024 % of the values differ, by 0.0002 of white at the farthest; decided here from its own developed frames
  it is 17,614 × 8,516, the frames placed a little otherwise.
- **Not checked:** through the worker's job or in a browser; a real capture that this method draws flat with its edges
  cut (the contract's views have no pictures).

## Frames each exposed on its own (2026-12-24), branch `panorama-each-exposure`

Stacked on `panorama-even-light`; merged and live, pull request #70. The phone's side is its branch of the same name
(tonalite-ios fb2b93e, docs/PANORAMA.md, "Each direction exposed on its own"; PEER P-61), and **the two land
together**, after method 4's two. The owner, of the iPhone's own camera: it "exposes the photos for a different amount
of time depending on the darkness of the scene, but it matches the overall brightness very well". The phone has a
switch for it now (Vary, off by default until the owner has compared both), and the merge had to be ready:
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "Frames each exposed on its own".

- **Built, in `stitch`** (`METHOD`, "Tonalité stitch 5"): `Frame::exposure`, from the record's `exposureSeconds` and
  `iso` (`develop`); `Photometric::fit` begins from it; `Picture::whitened`; `seams::Look::blown`, and the costs
  `LOST` and `CLAIMED`. `contract/phone/panorama-merge.json` is the phone's new one, with a third case, `exposed`,
  copied by hand as before (`SOURCE` says its commit). What a `merge.json` carries has the same shape.
- **Checks run:** `./dev/run ./dev/ci-checks` whole on the software renderer, in a worktree: all eleven steps passed.
  In them, `stitch::contract` against the phone's new file, three cases, every number 0.0 apart, decided here and drawn
  as decided, and one new in `stitch`, of a frame's exposure read from the record.
- **Measured** on the NVIDIA card, on six of the owner's captures of one exposure (read where they are, nothing of
  them here): the two frames of a seam are less far apart along it than with method 4 on all six, under half on three;
  6 to 21 s each. The same captures with their sensels multiplied and clipped, as if each direction had had its own
  exposure: the picture looks as the one of one exposure does, by this method and by this server's own solve.
- **The gain a frame's DNG states is counted** (branch `panorama-stated-gain`, 2026-12-24, on `panorama-finished`; the
  phone's `vary-stated-gain`, its P-64; both land with method 5, whose name stays): a frame's light is seconds × ISO over
  2 to its `BaselineExposure`. An iPhone gives a frame's sensor a part of its ISO and leaves the rest to that number,
  another part from one exposure to the next. On the owner's two brackets, the first real frames given each its own
  exposure, merged as panoramas on the NVIDIA card: the steps the fits find are the same with and without (the raw's own),
  and the picture is 0.07 and 0.09 stops from its first frame where it was 0.59.
- **Not checked:** (1) No panorama has directions of truly different exposures yet. (2) Nothing through the worker's job or in a browser. (3) This
  server's own solve (`pano`) knows nothing of the exposures or of what a frame lost: it was looked at on one such
  made-up capture, small, and no more.
- **For the phone:** PEER S-58. Nothing to change there beyond its own branch.

## The phone's method in a dark scene (2026-12-24), branch `panorama-even-light`

From main; merged and live, pull request #70. The phone's side is its branch of the same name (tonalite-ios 04641a4,
docs/PANORAMA.md, "In a dark scene"; PEER P-60), and **the two land together**: between them a phone's `merge.json`
is another method's here. The owner, of a guided panorama: "the guided panorama's end result got worse … there are a
lot of different colour patches". What was wrong and what was measured:
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "The fits read the dark".

- **Built, in `stitch`** (`METHOD`, "Tonalité stitch 4"): `colours::Sight::weight` (a place two frames share is
  believed by its light) and small pictures of 200 pixels; `photometric::fit(frames, sights, reference, level)` on
  those same places, by the reweighted least squares the colours had (`settle`); `tones` (new), the phone's
  `Tones.swift`: the tone grids' least squares as blocks, solved by conjugate gradients in `f64`, at most two stops;
  `seams::Look::light`, by which a frame's lack of detail counts. `smoothed` is gone; `smoothed_at` is the only one.
  `contract/phone/panorama-merge.json` is the phone's new one, copied by hand as before (`SOURCE` says its commit).
  What a `merge.json` carries has the same shape as method 3's.
- **Measured** on the NVIDIA card, on the two captures the phone's branch was made for (read where they are, nothing
  of them here): decided here, every gain within 0.01 stop of the phone's (37 frames, 18 s); drawn as the phone
  decided, the phone's picture but for 0.0056 % of its values, by 0.00024 of white at the farthest (13 s). Looked at
  opened four stops: no patches.
- **Checks run:** `./dev/run ./dev/ci-checks` whole on the software renderer, after a `fetch` in this worktree: all
  eleven steps passed. In them, `stitch::contract` against the phone's new file, every number 0.0 apart, and one new
  in `colours`, of a place's weight. The phone's test of a made-up dark scene merged whole
  (`aDarkScenesFramesAgreeAndItsSeamsKeepFromTheirNoise`) was not written again here. On the card, `tonality-dev pano-package … --solve` on both
  captures and `--way phone` on one.
- **Not checked, and what it leaves:** (1) Nothing through the worker's job or in a browser. (2) This server's own
  solve (`pano`, the `server` and `cylinder` ways) still reads its gains, colours and tones as it did: on a dark
  capture it is likely to show the same patches; not looked at.
- **For the phone:** PEER S-57. Nothing to change there beyond its own branch.

## Frames made to meet along the seams (2026-12-24), branch `panorama-seams-meet`

Stacked on `panorama-light-change`; merged and live (pull request #68). The phone's side is its branch of the same name
(tonalite-ios, docs/PANORAMA.md, "Seams", step 5, and "Frames made to meet"; PEER P-59), and **the two land
together**, after `panorama-light-change` on both sides: between them a phone's `merge.json` is another method's
here. What it is for and what was measured:
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "Frames made to meet along the seams".

- **Built, in `stitch`** (`METHOD`, "Tonalité stitch 3"): `meet` (new), the phone's `Meet.swift` line for line:
  `run` measures the two frames of each seam against each other along it and fits each frame's warp, three times
  over; `Options` are the phone's (29 points a side, a search of 48 pixels, a place every 18). `lens::Warp` is a
  square grid of any side (`Warp::new`, `side`, `side_of`; its fields are private now), which `adjust`, `fits` and
  `drawn_as` follow. `finish` has the step ("Closing seams", after "Cutting seams"), softens the seams again for
  the frames as they end (`Seams::decided`) and adds the note. `Options::meet` (true) turns it off for a merge
  decided here. `contract::Case` reads the contract's `warps` (a frame's warp on one line) back into the solution.
  `contract/phone/panorama-merge.json` is the phone's new one, copied by hand as before (`SOURCE` says its commit).
- **Measured** on the NVIDIA card, on the capture of the section below (read where it is, nothing of it here):
  drawn as the phone decided, the phone's picture but for 0.0095 % of its values, in 9 s; decided here in 12 s,
  the two frames of a seam 10.3 pixels apart at the middle place before and 0.7 after (the phone's own: 9.8, then
  0.7).
- **Checks run:** `./dev/run ./dev/ci-checks` whole on the software renderer, after a `fetch` in this worktree:
  all eleven steps passed (core 574 tests, full 784). In them: the merge crate's 55 (`stitch::contract` against
  the phone's new file, every number 0.0 apart, decided here and drawn as decided; `meet`'s own two, the phone's
  of the same names). On the card, `tonality-dev pano-package … --way phone` and `--solve` on the capture.
- **Not checked, and what it leaves:** (1) Nothing was driven in a browser or through the worker's job: the
  worker passes the step's name on as it does the others'. (2) This server's own solve (`pano`, the `server` and
  `cylinder` ways) has no such step: on a capture taken at arm's length its seams still show things twice, and it
  places fewer frames than the phone's method to begin with (the section below, "Not checked", 2). The same step
  would serve it; not built. (3) Where a seam crosses the edge of a thing in front of something far, the edge
  still steps: a seam that knew where the frames could not be made to meet would go around more of those; not
  built on either side.
- **For the phone:** PEER S-56. Nothing to change there beyond its own branch.

## A frame taken when the light had changed (2026-12-24), branch `panorama-light-change`

From main; merged and live, pull request #67. The phone's side is its branch of the same name (tonalite-ios 4685268,
docs/PANORAMA.md, "The merge", step 4, and "On real captures"; PEER P-57), and **the two land together**: between
them a phone's `merge.json` is another method's here. The owner, of the phone's merges after its v0.2.5: "I'm not
sure about the panorama results". One of the two captures sent with that had the light change while it was taken;
what it showed and what was measured is in
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "A frame taken when the light had
changed" (the phone's method here) and "The server's own exposure and colour" (this server's own solve).

- **The phone's method, its 2** (`stitch::METHOD`, "Tonalité stitch 2"). `stitch::photometric`: `fit(…, level)`
  takes the middle one of a panorama's gains from each; `coloured` gives each frame three more log gains;
  `smoothed` fits three tone grids a frame. `stitch::colours` (new) is the phone's `Colours.swift`: the frames'
  small pictures and the places two frames share. `render` divides red, green and blue each by its own.
  `Placed.colour` (optional, three numbers) and a `tone` of 108 numbers are what a `merge.json` carries; one of
  method 1 is decided again here. `contract/phone/panorama-merge.json` is the phone's new one (`SOURCE` says its
  commit); the copy was made by hand, one file, as `merge-crop` did, and `dev/peer --contract` will find nothing
  else to change once the phone's branch is in its main.
- **This server's own solve, its 3** (`pano::METHOD`, "Tonalité pano 3"). `pano::unmatched`: a frame no matches
  join has its gain from what it shares with its neighbours where the device put it. `pano::colours`: each frame a
  colour, where the frames come with their small pictures (`Input::colour`, `pano::Small`; `own::stitch` gives
  them). `Solution::level`, called by `own::stitch` for frames of one exposure: the gains over their middle one.
  `Canvas` multiplies each of red, green and blue by gain × colour. Both fits are `pano::settle`, least squares
  reweighted with Cauchy's weights.
- **Measured** on the NVIDIA card, on the capture (21 frames; read where it is, nothing of it here). The phone's
  method: drawn here as the phone decided, the phone's picture but for 0.0095 % of its values, a hair apart, in
  9 s; decided here in 11 s, the gains within 0.01 stop of the phone's. This server's own solve: the frame taken in
  the other light has +1.23 EV and a colour where it had nothing, and its patch is gone, in the same 25 s and the
  same size. Three earlier packages by the own solve: colours at most 0.06 EV, the same times.
- **Checks run:** `./dev/run ./dev/ci-checks` whole on the software renderer: every step passed (core 572 tests,
  full 782; the two web steps on a second run, the worktree having had no `fetch`). In them: the merge crate's 53
  (`stitch::contract` against the phone's new file, every number 0.0 apart; `colours`' own; `pano`'s new
  `a_frame_taken_when_the_light_had_changed_is_brought_to_the_others`), the worker's and the routes'. One test of
  `pano` was loosened: frames that show nothing had gains of exactly 1, and are now measured to be 1 within 10⁻⁹.
  On the card, `tonality-dev pano-package … --way phone`, `--solve` and `--way server` on the capture, and `--way
  server` on three earlier packages.
- **Not checked, and what it leaves:** (1) Nothing was driven in a browser or through the worker's job on this
  branch: `ways` and the worker only pass the method's name on, and their tests ran. (2) The own solve on this
  capture places twelve of 21 frames by the device's word alone, and edges show twice along their seams: the
  exposure is mended, that is not (a solve that turns frames about one point, frames taken at arm's length). (3)
  The own solve's gain and colour are split by how they were found: a matched frame's brightness that its matched
  pairs' rows missed ends in its colour, the same in all three. Fitting every frame's gain on the shared places
  would say it in the gain; the picture would be the same. (4) `contract/server/panorama-ways.json` and DEVICES.md
  still say "Tonalité stitch 1" in an example of `made`: a name in an example, left as it was.
- **For the phone:** PEER S-55. Nothing to change there beyond its own branch.

## The server's own merge, whole (2026-12-23), branch `own-merge-whole`

Stacked on `flat-by-default`; merged and live, pull request #65. `merge-crop` (two sections down) left two things: this
server's own merge still cut its picture for good, and the tile of a merge never edited showed all of it, black
rim included. Asked whether the own merge should keep all of its picture too, with tiles and exports of a photo
never edited following the file's crop, the owner, 2026-12-23: "I agree with your suggestion".

- **The own merge cuts nothing** (`own::Rim::Kept`, the default of `own::Shape`): the picture is the whole
  canvas, and its file says where it is whole (`DefaultUserCrop`, the rectangle it was cut to before, found the
  same way). `tonality-dev pano` and `pano-package --own` take the same default; `--cut` cuts as before and
  `--no-crop` keeps all and says nothing. The picture is no longer copied before it is written, where the cut
  made a second one.
- **A picture of more than 600 million pixels is made smaller, not refused** (`own::stitch`, `MOST_PIXELS`). The
  layout refused one outright, which only a capture far larger than any here met while the default was a
  cylinder; a wide capture drawn flat is several times its frames.
- **A photo never edited is drawn as the editor opens it, where its file asks for a crop.** The worker's
  `/v1/preview` and `/v1/render` take `unedited`, and `export::Rendering::starting` adds the file's crop to an
  edit without geometry. The routes say it where the stored edit is the default one and not a virtual copy's:
  both tile routes (`render_thumb`) and an export (`export::create`). The crop alone: the lens correction and the
  camera's exposure stay the editor's to show and save, so a tile is otherwise as it was.
- **Immich's own thumbnail is not taken for such a file** (module `immich`): the tile routes read the start of a
  DNG never edited (`linear_dng::asks_for_a_crop`, off the routes' threads) and render it here when it asks for a
  crop. Other files keep Immich's thumbnail.
- **Measured** on the NVIDIA card. The 44-frame capture, `server`: 28,672 × 17,280 in 61 s with 24.5 GB held, a
  file of 717 MB (22,464 × 11,736 and 581 MB when cut: the same memory, the same time, a quarter more file; its
  whole part is 53 % of the picture). `cylinder`: 20,864 × 12,160, 509 MB (460 cut). The 17-frame one 16,384 ×
  12,800, 402 MB (326); the 10-frame one 13,184 × 8,448, 243 MB (225), its whole part 12,248 × 7,208. **The owner
  was told "a file about 10 % larger", measured on the cylinder before `flat-by-default`: drawn flat it is 8 to 23
  %, and the picture the editor opens is up to 1.9 times the pixels.**
- **Checks run:** the merge crate's tests, `tonality-raw`'s writer test (the tag told from the file's start), the
  worker's `a_file_that_says_where_it_is_whole_starts_cropped_to_it` (an export of the default edit said to be
  nobody's is the cropped picture to the value; said outright, all of it stays all of it), the routes'
  `a_tile_of_a_photo_never_edited_says_so`. `./dev/ci-checks` whole on the software renderer: ten steps passed
  and `test-full` ended once in a segmentation fault inside the worker's tests, with no test failed (the crash
  seen once before on this renderer, 2026-12-23, before these branches); run again three times, it passed each
  time. In a browser,
  against a dev server of this branch on the NVIDIA card, the 10-frame and the 44-frame captures sent from Send
  footage: the ways in order (`phone`, `server`, `cylinder`, `larger` for the wide one, 29 and 18 GB said),
  `server` made (495 million pixels in 73 s for the wide one); never opened, its tile by both routes and a JPEG
  export of it cropped to the whole part (the export of the large one in tiles, 20 s); opened, cropped and
  nothing saved; the crop tool showing the ragged picture; Reset, then the tile all of the picture.
- **Not checked, and what it leaves:** (1) module `immich` with an Immich that has the file (the test server has
  none: the check of the file's start ran, the thumbnail it stands in for did not). (2) A tile of a photo with a
  crop is drawn from a proxy of 2,048 pixels and comes back about 1,700 wide where 256 were asked for: so for any
  cropped photo before this, and now for a merge never opened (`preview`'s sizes). (3) A photo on a video
  timeline, and the phone's own renders of a server's photo, are as `merge-crop` left them. (4) A browser with
  WebGPU on a real display.
- **For the phone:** PEER S-54. Nothing to change there: it reads `info.userCrop` already (its P-53).

## Flat by default (2026-12-23), branch `flat-by-default`

Stacked on `merge-crop`; merged and live, pull request #65. `straight-lines-option` (two sections down) read the owner's
"I much prefer flat, but the memory budget is quite significant. I would once again give the option to the user.
Keep straight lines, more memory, more storage." as: a cylinder stays the rule past 100°, and flat is the way to
ask for. Asked by the session that lands these branches whether to land them although the first two "make flat
the default, which you didn't choose", the owner, 2026-12-23: "Yes, and I did choose flat as the default in that
session, which is why you didn't see it." So the rule is `own-straight-lines`' again, and the choice offered is
the other picture.

- **`server` is flat wherever the phone's merge is.** `own::Shape::lines` is `Lines::Straight` by default: where
  the solve by itself takes a cylinder (`pano::layout`, from 100° across or up, unchanged) and no solved frame
  reaches further than 57° from the middle (`pano::flat_reach`; the phone's 55° and 2° for what the solve moves a
  frame by), the layout is asked for a flat picture. Wider than that, the solve's own. Nothing is refused.
- **The fourth way is `cylinder`** (`ways::Way::Cylinder`, `own::Lines::Cylinder`; filed as
  `merged_<package>_cylinder.dng`), in place of `straight`: the solve's own cylinder, for less memory and a
  smaller file. Offered where `straight` was (the phone decided a flat picture 90° or more across or up,
  `ways::wide_and_flat`). Asked for where the solve is flat by itself, it writes nothing and ends with "This
  server's own merge of it is flat without being asked, its view narrow enough: on a cylinder it would save
  nothing."; where the frames reach too far for `server` to be flat, with a sentence saying the picture would be
  the same.
- **What each is said to need** is turned about with them: `server` the flat picture's (29.1 GB said for the
  widest capture, 24.5 taken), `cylinder` the smaller one's (17.9 said, 15.0 taken).
- **The routes and the page.** `capabilities.panoramas.ways` and the worker's `panoramaWays` end in `cylinder`;
  `POST …/merge { "way": "cylinder" }`; `straight` is no longer a way (`422`). Nothing was released or deployed
  with `straight`. Send footage shows *This server's own merge, on a cylinder* where *…, its lines kept straight*
  was, saying that it takes less memory, is a smaller file, and bows lines other than verticals. The examples
  `contract/server/capabilities-panoramas.json` and `panorama-ways.json` are written again (the second now has
  `server` needing more than is free and `cylinder` fitting, which is what the choice is for).
- **Measured** on the NVIDIA card, `tonality-dev pano-package --way`: the 44-frame capture `server` 22,464 ×
  11,736 in 62 s with 24.5 GB held (581 MB), `cylinder` 17,912 × 11,192 in 52 s with 15.0 GB (460 MB). The pair
  of ultra-wide frames, 105° up and down: 3,008 × 4,208 and 2,408 × 3,088. The 10- and 17-frame captures and a
  pair of main-lens frames: `server` as before, `cylinder` not offered, and refused in under 3 s when asked
  anyway.
- **Not changed:** `tonality-dev pano` and `pano-package --own` take `own::Shape`'s default, so they are flat
  under the same rule now; `--projection` still says otherwise.
- **For the phone:** PEER S-53; its `PanoramaWay.straight`, already in its `main`, becomes `cylinder` on its
  branch `panorama-cylinder` (its P-54).

## A merge's file says where its picture is whole (2026-12-23), branch `merge-crop`

Stacked on `straight-lines-option`; merged and live, pull request #65. The phone's merge, and this server's drawing of
it (`phone`, `larger`), leave the picture's rim black where no frame looked (a quarter of the widest capture's
picture). Asked whether the phone's merge should be cut to a rectangle, with a crop the editor can undo as the
suggestion, the owner, 2026-12-23: "Go with your suggestion, also implement this on the server".

- **Nothing is cut from the file.** While the picture is drawn, `stitch::whole` finds the largest rectangle every
  pixel of which some frame saw (a row at a time: the largest rectangle under the heights of the seen columns,
  the first met of two as large), `Rendered::whole`. `stitch::editor::write` says it in the DNG as
  `DefaultUserCrop` (tag 51125: top, left, bottom, right as exact fractions of the picture's pixels;
  `DngNotes::default_user_crop`), the DNG specification's tag for the crop a file asks an editor to start with.
  No tag where frames saw all of the picture or none. `merge.json`, `Merge.method` and the routes are as they
  were. The phone's `Stitch/Whole.swift` is the same loop: both tests give one checksum over the same 400
  made-up pictures, and `contract/phone/panorama-merge.json` has each case's `whole`, which this merge meets
  exactly (the test allows 2 pixels a side).
- **Read back.** `linear_dng::info` reads the tag into `RawInfo::user_crop` (`UserCrop`: left, top, right, bottom
  as shares of the upright picture, turned as the file's orientation says), the meta's `info.userCrop`, absent
  where the file asks for none. Only this reader has it: a DNG LibRaw unpacks does not. `META_REVISION` is 7, so
  cached metadata is read again once.
- **The editor.** A photo never edited (its history at the original, no geometry, no draft brought back, not
  read-only) whose file asks for a crop opens with that crop as its geometry (`edit-view.ts` `startingGeometry`,
  `edit-session.svelte.ts` `begin` and `cropDefaulted`): shown, not saved, until the first change or an export,
  as the file's lens correction and the camera's exposure are. The crop tool shows all of the picture with the
  crop on it. For such a photo Reset, and a geometry brought back to nothing, leave **an identity geometry said
  outright** (`editor.svelte.ts` `resetGeometry`, `setGeometry`) where any other photo is left with none: an edit
  equal to the original is not kept as a version ("Nothing changed since the base"), and the photo would open
  cropped again. Reset is offered while the geometry does anything (`CropSection.svelte`).
- **The worker.** `Rendering::unedited` has the crop too (`Rendering::user_crop`), beside the lens correction and
  the exposure.
- **Measured** on the NVIDIA card, `tonality-dev pano-package --way`: the 44-frame capture drawn `larger`, 25,629
  × 16,308, in 21 s with 8.7 GB held, as before the change (21 s); its file asks for 21,128 × 11,759, 59 % of
  the picture. The 10-frame one drawn `phone`, 12,828 × 8,260 in 5 s: 12,221 × 7,094, 82 %. `server`'s file has
  no tag: this server's own merge cuts its own picture, as it did.
- **Checks run:** `tonality-raw`'s writer tests (the tag's bytes, read back, a file LibRaw opens at its full size
  still, a rectangle outside the picture not written); `tonality-merge`'s (the rectangle against every rectangle
  of 400 pictures, the contract's two panoramas, a merge drawn twice); the worker's
  `a_file_that_says_where_it_is_whole_starts_cropped_to_it` (a file turned a quarter: the unedited export is that
  part of the whole export to the value, and an identity geometry exports the whole); `./dev/ci-checks` whole on
  the software renderer. In a browser, against a dev server of this branch on the NVIDIA card: a 10-frame
  package sent from Send footage and merged, opened cropped with nothing saved; the crop tool showing the whole
  picture; Reset saved as a version with the identity geometry; the page loaded again showing the whole picture.
- **Not checked, and what it leaves** ((1) and (5) are done since, on `own-merge-whole`, above): (1) **a tile in
  the library, and the proxy a phone asks for, of a merge never edited show all of the picture**, rim and all,
  until its first save: they render `EditParams::default()`, as they do before the file's lens correction is
  saved. (2) History's *Original* is all of the picture; opened
  and the page loaded again, the photo counts as never edited and opens cropped. (3) A look pasted with its crop
  from a photo with none can bring the starting crop back the same way. (4) A still on a video timeline does not
  apply geometry, so `unedited`'s crop does nothing there. (5) This server's own merge (`server`, `straight`) is
  cut as it was, not tagged. It draws all of its picture before it cuts (`own::stitch`), so keeping it all would
  cost a file a tenth larger and nothing else; whether it should, with (1) put right in the same change, is
  asked of the owner (2026-12-23). (6) A browser with WebGPU on a real display, and a phone: its app side builds
  on the Mac and Core Image does not apply the tag itself (its P-53), but nothing of it has run on a phone.
- **For the phone:** PEER S-52; its side is on its branch `merge-crop` (2ce9a0b, its P-53).

## The server's own merge with its lines kept straight, a way to ask for (2026-12-23), branch `straight-lines-option`

**Turned about the same day** (`flat-by-default`, above): the owner had chosen flat as the default, and the
choice to offer is the cylinder. What follows is this branch as it was; of it the offer's condition, the estimates
and the measurements stand, under the other way's name.

Stacked on `denoise-zero-gain`; merged and live, pull request #65. `own-straight-lines` (two sections down) had made a
flat picture the rule wherever the phone draws one. The owner, 2026-12-23, shown the widest capture both ways and
what each takes: "I much prefer flat, but the memory budget is quite significant. I would once again give the
option to the user. Keep straight lines, more memory, more storage."

- **The rule is as it was.** `pano::layout` chooses flat under 100° each way and a cylinder beyond; the 55° rule
  of `own-straight-lines` is gone from it (`FLAT_REACH` and `pano::flat_reach` stay, for the way below).
- **A fourth way, `straight`** (`ways::Way::Straight`, `own::Shape::straight`; filed as
  `merged_<package>_straight.dng`): this server's own merge drawn flat where it would be a cylinder. Offered only
  where it would be another picture than `server`: where the phone decided a flat picture 90° or more across or
  up (`ways::wide_and_flat`). Asked for where the solve's own picture turns out flat, it writes nothing and ends
  with "This server's own merge of it keeps its lines straight already: the picture would be the same."; where a
  solved frame reaches further than 57° from the middle, with a sentence saying the view is too wide.
- **What `server` is said to need** was the flat picture's memory even where it draws a cylinder (29.1 GB said for
  the widest capture, 15.1 taken, since `full-size`). It is now a cylinder's there (17.9 said), and the flat size
  is `straight`'s (29.1 said, 24.5 taken).
- **The routes and the page.** `capabilities.panoramas.ways` and the worker's `panoramaWays` gain `straight`; a
  package's `ways` lists it last where the worker offers it; `POST …/merge { "way": "straight" }`, `409` with a
  sentence where there is none to make (DEVICES.md, "Three ways"). Send footage's *Panoramas here* shows *This
  server's own merge, its lines kept straight* right after *This server's own merge* (`push.ts`, `shownWays`; a
  way the page does not know now comes last instead of first). The examples
  `contract/server/capabilities-panoramas.json` and `panorama-ways.json` are written again.
- **Measured** on the NVIDIA card, `tonality-dev pano-package --way`, the six real packages: two are offered it.
  The 44-frame one: `server` 17,912 × 11,192 in 53 s with 15.1 GB held (a file of 460 MB), `straight` 22,464 ×
  11,736 in 62 s with 24.5 GB (581 MB). A pair of ultra-wide frames, 105° up and down: 2,408 × 3,088 and 3,008 ×
  4,208, each in under 10 s with 1.4 GB. The other four are not offered it; the 17-frame one asked anyway is
  refused in 3 s with the sentence above.
- **Checks run:** `tonality-merge`'s tests (50: a row of 104° says how far it reaches and is flat when asked; the
  way is offered for a wide flat picture and a tall one, not for a narrow one or one the phone drew as a cylinder,
  with a cylinder's memory for `server`); the worker's and the routes' panorama tests with the way in them;
  `./dev/ci-checks` whole on the software renderer, its 11 steps pass (`svelte-check` among them). In a browser,
  against a dev server of this branch on the NVIDIA card: the 44-frame package's lines on Send footage in their
  order, `straight` on offer with "about 29 GB of memory; 126 GB is free now", *Make it*, made in 66 s (22,464 ×
  11,736), filed beside the others and opened in the editor.
- **Not checked:** a server short of memory for the flat picture (it is then drawn smaller, as any way's is, by
  the code `server` uses); the `failed` sentence for a capture the solve finds flat, through the routes (it was
  seen from `tonality-dev` only, the routes offering the way for no such package here); a phone asking for it.
- **For the phone:** PEER S-51; its side is on its branch `panorama-agree` (its P-52), the screen not compiled.

## Noise reduction on a picture whose noise does not grow with the light (2026-12-23), branch `denoise-zero-gain`

Stacked on `own-straight-lines`; merged and live, pull request #65. The owner, 2026-12-23, to "fix noise reduction turning
a picture black when its noise does not grow with brightness, on its own branch": "Go with your suggestion".

- **The fault.** Noise reduction runs under the generalized Anscombe transform of the photo's measured noise,
  σ² = gain·y + read. As the papers write it, 2·√(y/gain + ⅜ + read/gain²), it adds read/gain² to every pixel.
  Where the fitted gain is nothing (`noise::fit` gives 0 when the slope it finds is negative: a picture developed
  already, one merged from many frames, a made-up one) the shaders held it at 10⁻¹², the term was about 10¹⁹, and a
  32-bit float had nothing left for the picture: the luminance slider alone, or the colour one, gave a picture
  black but for its brightest part.
- **The fix.** The same transform less its value at no light, (2/gain)·(√(gain·y + z) − √z) with z = ⅜·gain² + read,
  computed as 2·y / (√(gain·y + z) + √z), and Mäkitalo and Foi's inverse with its large terms cancelled on paper
  (`shaders/detail/to_opponent.wgsl`, `from_opponent.wgsl`; `tonality_color::noise::forward`, `inverse`). Every
  pass between the two reads differences of the stabilized value, so moving it by a constant changes nothing
  else. With no gain it is y/√read, a Gaussian's. For a model with a gain it is the papers' transform to a
  32-bit float's rounding (held to their forms in double precision by a test), so no process version: an edit
  renders as it did, and the pictures that came out black come out as pictures.
- **Checks run:** `tonality-color`'s `noise` tests (the papers' forms; a model with no gain there and back within
  a hundred-thousandth); the engine's `detail` tests on the software renderer (flat noise over eight levels: each
  level's mean kept, its noise brought to 9 to 13 % alike, with the gain as measured, at nothing, and the true
  model; the same test against the old shaders fails); the worker's
  `noise_reduction_keeps_a_picture_whose_noise_does_not_grow_with_the_light` (a linear DNG that measures gain 0,
  read 8.7 × 10⁻⁶, exported with each slider: 0.5 % of the full scale from the picture on average, where it was
  black); `./dev/ci-checks` whole on the software renderer, its 11 steps pass.
- **Not checked:** in a browser (it runs the same two shaders, copied by `npm run shaders`; parity passes on
  photos whose models have a gain); a real photo that measures with no gain (none was looked for in the
  library).
- **For the phone:** its `Detail.metal` and `Detail.swift` wrote the transform the same way (PEER S-50); the same
  change is on its branch `denoise-zero-gain` (its P-51), the Metal not compiled yet.

## The server's own merge keeps its lines straight (2026-12-23), branch `own-straight-lines`

Stacked on `full-size`; merged and live, pull request #65. The owner, 2026-12-23, having looked at three captures merged
the phone's way and this server's own: "I prefer the server's implementation with the crop already done. I wonder
if it keeps lines straight? If so, that's the clear winner for me."

**Taken back in part the same day** (`straight-lines-option`, above), **and restored** (`flat-by-default`, further
above): the owner had chosen flat as the rule, as this section has it. The rule now lives in `own::Shape`
(`Lines::Straight`), not in `pano::layout`, and the cylinder is a way to ask for.

- **It did on two of the three, and now does on the third.** `pano::layout` drew a flat picture (straight lines
  straight) under 100° each way and a cylinder beyond; the phone's merge is flat while every corner is within 55°
  of the middle. So the widest of the three captures, a little over 100° across, was flat from the phone and a
  cylinder from here. The layout is now flat too wherever no frame reaches further than 55° from the middle across
  or up (`FLAT_REACH`); what was flat before is flat still, since the old rule stands beside the new.
- **Measured** on the NVIDIA card, the six real packages of the research section: the three of two frames are flat
  (one was a cylinder: 3,072 × 4,224 where it was 2,432 × 4,224), the 10- and 17-frame ones as they were (12,248 ×
  7,208 in 12 s with 6.3 GB; 12,200 × 11,072 in 19 s with 11.2 GB), the 44-frame one 22,464 × 11,736 flat in 62 s
  with 24.5 GB held, where the cylinder was 17,912 × 11,192 in 55 s with 15.1 GB: a flat picture's canvas grows
  with the tangent (28,672 × 17,280 before the cut, 20,864 × 12,160 as a cylinder).
- **The order on the page.** *This server's own merge* is listed before *The same picture, larger*
  (`push.ts`, `shownWays`); the wire's order is `Way::ALL`'s, unchanged. The phone's screen does the same (its
  `PanoramaWay.shownOrder`, branch `panorama-agree`).
- **Checks run:** `tonality-merge`'s tests (the new one lays out rows of 104°, 113° and a lopsided 87°);
  `./dev/ci-checks` whole on the software renderer, its 11 steps pass; `svelte-check` on the page, no errors.
- **Not checked:** the page in a browser (the order is one sort; no smoke test has a panorama in it); a capture
  between 100° and 110° on a server short of memory (the merge is then drawn smaller, `own::stitch`, as for any
  picture that does not fit).
- **For the owner, by eye:** the widest capture both ways, flat and as a cylinder (the questions' document, P3).

## Pictures larger than a texture (2026-12-23), branch `full-size`

Stacked on `panorama-agree` (82361bb); merged and live (pull request #64). The owner's answer that day to "whether to lift
the editor's 16,384 px limit": "Yes". The design is DESIGN.md §15, "Pictures larger than a texture"; what the phone
needs is PEER S-47.

- **What changed.** A linear DNG longer than the graphics card's texture was opened averaged down by a whole factor,
  and its loupe and exports were of that. Now the session holds it averaged down (the overview) with a reader of
  the file, and the loupe's tile and the export are developed from the file's own pixels
  (`crates/worker/src/regions.rs`; `linear_dng::Reader`; `RetouchPass::spot`). The loupe's develop of a rectangle
  moved from `loupe_png` into `regions::Regions`, unchanged for a picture held whole; the export of a picture that
  fits a texture is as it was (`export::whole`), a larger one is made in tiles (`export::in_tiles`).
- **The merge's limit** (`Limits::EDITOR`) is now 600 million pixels and 65,535 a side: what a linear DNG's file
  holds (4 GB) and a JPEG's side. The `larger` way and this server's own are drawn as large as the memory free
  allows where their frames' own size needs more (`ways::fitted`, `fitted_own`), rather than refused; `offers` says
  that size.
- **Measured** on the NVIDIA card, the 44-frame package: `larger` 25,629 × 16,308 (1.669 times the phone's) in 21 s
  with 8.7 GB held, a file of 699 MB; `server` 17,912 × 11,192 in 55 s with 15.1 GB (its offer says 29.1: it takes
  the phone's larger picture's size for its own before the cut, and that one is here two thirds larger). The first, in the
  editor's worker: opened in 3.7 s (held at 12,815 × 8,154), a loupe tile of 1,024² in 0.03 s unedited and 0.16 to
  0.33 s under an edit with noise reduction, sharpening, Texture, Clarity, Dehaze and three spots; exported at its own
  size as a 16-bit TIFF (2.4 GB) in 19 s, as a JPEG in 20 s, edited in 34 s, and to 8,000 pixels in 32 s; 3.9 GB
  held at the most. The second: opened in 2.0 s, exports in 10 to 17 s, 2.2 GB.
- **Checks run:** the worker's three tests of it and `export`'s two on the software renderer (a picture exported
  whole and in tiles, its loupe both ways: the same samples unedited, with noise reduction and sharpening, and
  through two gradient masks; 0.25 % of the full scale apart at most, 0.04 % on average, with the maps, the spots,
  a crop, a straightening, and all of an edit at once); `tonality-raw`'s (a rectangle read is that part of the whole decode, value for
  value); `tonality-merge`'s 48. On the real file, the loupe's tiles against the same places of the exports (0.2 to
  0.5 of 255 apart on average, through the JPEG's own loss), and a crop across the meeting of four tiles looked
  at: no seam. `./dev/ci-checks` whole, on the software renderer: its 11 steps pass.
- **How to check a large file:** `TONALITY_LARGE_DNG=<file> TONALITY_LARGE_OUT=<folder> cargo test --release -p
  tonality-worker --all-features --lib -- --ignored a_large_picture --nocapture` writes the loupe's tiles and the
  exports there and says how long each took.
- **Found on the way:** the whole export makes the whole-frame maps from the picture after noise reduction and
  sharpening, the loupe from the picture before them (DESIGN.md §7 says so of the loupe: "that doesn't show"). The
  tiles follow the loupe. On the tests' picture of 2,200 pixels the two exports are 0.2 % of the full scale apart
  at most, 0.04 % on average, with Texture, Clarity, Dehaze, noise reduction and sharpening together. (An earlier
  note here said 10 % on average: that was measured on a picture the fault below had blacked out.)
- **A fault found on the way** (the engine's, there before, and mended since on the branch `denoise-zero-gain`,
  above): noise reduction made a picture black, or nearly, when its measured noise did not grow with the light
  (`NoiseModel` with `gain` 0 and `read` above 0). Seen on this branch's first test picture (the same noise at
  every level: `gain` 0, `read` 8.7 × 10⁻⁶; the luminance or the chroma slider alone took the export's mean from
  about 0.65 to 0.04, in the whole-picture export too), which is why the test picture's noise grows with its
  light. Not seen on the real merged pictures (`gain` 2.9 × 10⁻²³ with `read` 0 on one, where the arithmetic
  held; no model on the other, so the fixed transform).
- **Not checked:** the page and the loupe in a browser on such a picture (the routes were not run, the worker's
  functions were); an oriented real file (the tests' picture is turned a quarter); a lens profile on a picture read
  by parts (that branch of the rectangle's develop is the loupe's, unchanged, and no test picture has a profile);
  a painted mask, a model's (subject, sky, a person), a colour range and the depth effects on one (they are made
  from the overview and read by place, as before, untested at this size; a gradient's is tested); a Lightroom panorama's JPEG XL tiles read by parts (the reading is shared with the whole decode,
  the placing is tested on Tonalité's own tiles only); a machine short of memory really fitting a merge to it (the
  arithmetic is tested).
- **Not done:** a JPEG, HEIC or TIFF longer than a texture; the preview of an editor without WebGPU zoomed in past
  the overview; the phone's words (PEER S-47).

## A choice after the first render (2026-12-23), branch `panorama-agree`

The owner, that day: "I want the best quality possible, so if the phone is limited to what was done tonight, that's
fine, if the server can do better, then by all means it should", and "Offer a choice to the user after they received
their render from the server to either have the same, but higher resolution, or the server's better render, at the
cost of compute that not everyone can afford". The ways, the measurements and what is not known are in
[research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "Three ways"; the routes in DEVICES.md,
"Three ways"; the page in VIDEO.md, "More from a panorama".

- **Built:** `tonality_merge::ways` (`Way`: `phone`, `larger`, `server`; `offers`, what each would make of a package
  and the memory it needs, nothing merged; `merge_package`, one way made); `Decided::larger` and
  `stitch::drawn_larger` (the phone's decisions at the frames' own scale); `stitch::Limits` and `Limits::EDITOR`;
  `tonality_merge::own` (the server's own solve of a package, moved out of `tonality-dev`, with a longest side and
  a memory it may not pass); the worker's job takes `way` and says the picture it `made`, and `POST
  /v1/panorama/ways` says the offers and the memory free; `/api/panoramas/{id}/merge { way }`, each way's standing
  and filed photo kept in the package's record (`renders`), `ways` in its answer, `capabilities.panoramas.ways`;
  the page's "Panoramas here" (`Panoramas.svelte`); `tonality-dev pano-package --way`, `--larger`, `--max-edge`.
- **Two faults found on the way, mended:** a file sent is remembered by its kind, name, size and second, and every
  package's files have the same names and their frames the same size, so a second package copied to a computer with
  the first was taken for it, "already here", and never sent (`push::filed_key` now counts a panorama's package
  and folder); and a package was whole, and merging, once the files its record names had arrived, which
  `merge.json` is not, so a merge could start before what the phone decided was here (the page now sends each
  record last, and the phone is asked to: DEVICES.md, "The record goes last").
- **The server's own seams** (the same day, after the owner's "if the server can do better, then by all means it
  should"): its merge cut through something that moved where the phone's method cut around it. Its seams are now cut
  around what moved too (`pano::Canvas::cut`, by the phone's cut, `stitch::seams::laid`, on the proxies the solve
  holds), and a frame is kept out of the blend where it differs from the frame a place was given to, so that no
  shade of what moved is left beside the seam; `Tonalité pano 2`; `--nearest` on `tonality-dev pano` and
  `pano-package --own` draws as before, to compare. The same sizes and memory, 1 to 2 seconds more. The research
  section, "The server's own seams", has the method, what was measured and what it does not do (things at several
  distances where the camera moved; the column where a full turn's edges meet).
- **Checked:** `cargo fmt`, clippy with warnings denied and the tests of `tonality-merge` (46), `tonality-worker` (28)
  and `tonality-api` (every module on: 150, with the contract's examples and a stand-in worker through every state
  of every way), `svelte-check`, `npm test`. Then for real, on the NVIDIA card: a dev server of this branch, the
  17-frame and the 44-frame packages sent from the Send footage page in a browser, merged on arrival as the phone
  decided, the larger and the server's own asked for from the page, the six photos filed and each opened in the
  editor (the table in the research section).
  After the seams: `tonality-merge`'s tests (48, with and without `editor`), and `dev/ci-checks`, all eleven steps,
  on the software renderer (on the seams' commit, and again with the home server's cd97963 merged in); the three
  packages merged with and without the cut
  on the card and looked at where they differ, the 17-frame one also through `pano-package --way server`, the job's
  own path (the same picture, every value).
- **Seen once, not found:** `dev/ci-checks` on 8d463b2 (before the seams), on the software renderer: ten steps of
  eleven passed, and `test-full` stopped with the worker's test binary crashing (SIGSEGV) while its video and
  render tests ran, the panorama's three already passed. The same binary then passed six times of six, the worker's
  tests three times of three, and the step itself three times since.
- **Not checked:** the page in a browser since the seams (one sentence of it changed, and a way's step can now read
  `Cutting seams`); the page's smoke test has no panorama in it (`push-smoke.mjs`); a merge refused for
  memory on a machine that is really short (the refusal is tested with a stand-in, and by its arithmetic); the
  phone's side, which does not send a package yet.
- **Waiting on the owner:** (1) **Full size**: answered ("Yes", 2026-12-23) and done on the branch `full-size`
  ("Pictures larger than a texture", above). (2) **Which picture is the better one**: answered, 2026-12-23, this
  server's own ("The server's own merge keeps its lines straight", above). What was asked, as it stood:
  by eye. This server's own merge cut through something that moved in the 17-frame package where the phone's method
  cut around it; that is mended (`Tonalité pano 2`: its seams are cut around what moved, by the phone's cut, and a
  frame is kept out of the blend where it differs; the research section, "The server's own seams"). What is left
  is a choice of look on the three files a package gives: the server's blend across its seams against the phone's
  seams softened over a cell, and whether the phone's method should take that blend. Where the camera moved
  between frames, the server's own merge can still step at a seam between something near and something far: it
  has neither the phone's place for where the camera stood nor its warps.

## The develop as a generated kernel (2026-12-23), branch `helper/develop-kernel`

The owner's go-ahead (2026-12-23) on the phone's plan to compare its hand-written Metal develop with one generated
from this repository's WGSL (tonalite-ios docs/SHADER-COMPARISON.md): its steps 1 and 2 are this side's, and they are
here. Nothing about how a photo renders changed.

- **Built:** `shaders/client/develop.wgsl` has a compute entry, `cs`, beside the web's `vs`/`fs`: the fragment's body
  is now `develop(pixel: vec2i) -> vec4f`, which both entries call (the fragment passes `vec2i(pos.xy)`; what read
  `pos.xy` reads `vec2f(pixel) + 0.5`, the same value to the bit). The kernel writes `developed_tex`, a
  `texture_storage_2d<rgba16float, write>` in a group of its own (2), so groups 0 and 1 are the fragment pass's to the
  binding. `crates/capture-shaders`: `DEVELOP` (`client/develop.wgsl` → `develop`), `kernels()` (the recorder's and
  it), `outputs()` (every file the binary writes); the translator takes an entry file's compute entry alone, binds any
  group (a binding entry carries `group` when it is not 0), names a texture's `dimension` when it is not plain 2D, and
  lays out a uniform field that is a struct, or an array of them, as `struct` (and `count`), the inner struct in the
  table too; its composer reads Tonalité's space-separated `//! requires:` as well as the phone's comma-separated.
  `src/swift.rs` writes `DevelopUniforms.swift` — `DevelopParams`, `MaskParams`, `MaskLayer` as `Sendable` structs
  with `byteSize`, `layout` and `encode(into:at:)` at naga's offsets — from the composed WGSL, the files
  `#[derive(Uniform)]` generates from `crates/color/src/params.rs`. `tonality-capture-msl <dir>` now writes 61
  `.metal` (the camera's sixty and the develop), `kernels.json` and `DevelopUniforms.swift`. The engine's `DevelopPass` takes the kernel too
  (`render_kernel`: the same bind groups, now visible to the compute stage as well, and a third for the output;
  SDR only). PEER.md S-68 has the binding table and what the phone does next.
- **Checked:** `the_kernel_renders_the_fragment_passs_picture` (tonality-engine): five recipes on a 48 × 32 synthetic
  frame — the defaults; exposure, a curve, the gamut map, the light controls, Texture, Clarity and Dehaze; black and
  white on the acutance developer with grain; a mask layer with its own curve over a colour range; a developed file —
  every component the same bits between `fs` and `cs` on lavapipe. `the_develop_is_a_kernel_with_the_fragment_passs_bindings`
  and `the_develops_swift_mirror_is_the_rust_structs` (tonality-capture-shaders): the table's twenty bindings and
  slots, the three uniform structs, each Swift struct's `byteSize` and every field's offset against
  `#[derive(Uniform)]`'s. The generated Swift compiled and encoded right under swift:6.3 on Linux (a throwaway check
  against the Rust offsets, not a test here). `committed_msl_is_current` against the phone's committed folder (no
  `develop.metal` yet) passes, checking the camera's kernels alone and saying so: every camera kernel's MSL and table
  entry is byte for byte what it was.
- **The phone:** runs `dev/sync-kernels <this checkout>` to get `develop.metal` and `DevelopUniforms.swift`, fills
  `DevelopParams` from its `DevelopParameters`, and compares against its hand-written `Develop.metal` per its plan
  (S-68). Its script moves the Swift file into a target of its own, `Packages/TonaliteKit/Sources/DevelopUniforms/`
  (P-78: `Develop` and `Render` import it; the kernels folder is a resource SwiftPM copies as it is), and
  `committed_msl_is_current` looks for it there as well as beside the kernels (`committed_paths`); against the
  phone's `develop-kernel` branch (synced at c2da8b9) all 58 kernels, `kernels.json` and the Swift file are byte for
  byte what this checkout writes. Since the rebase onto main (2026-12-25) that copy is stale: main's Channels step
  added `sites` to `DevelopParams` (688 bytes, 608 before) and three ingest kernels to the camera's table, so against
  it `committed_msl_is_current` fails on the three missing kernels, then on `develop.metal`, `kernels.json` and
  `DevelopUniforms.swift`, while its 57 camera kernels are byte for byte what this checkout writes; the phone
  re-syncs at this head. No phone pixel moves until the owner decides (its step 5).
- **Not done:** no HDR variant of the kernel (`HDR` is false; the web's HDR pipeline is a video's); the binary still
  writes everything into one folder, as the phone's script expects; the phone's steps 3 to 5 (the harness, the hot
  run, the A/B) are the phone's.

## A phone's panorama, carried on here (2026-12-22), branch `panorama-package`

The owner's request to Tonalité for iPhone that day: a panorama taken as bursts of the sensor's frames with the
phone's motion, "packaged with the images so that a server can take the package and carry on the development process
if a user so chooses" (tonalite-ios pull request 15, its `docs/PANORAMA.md`). This is the server's side: reading the
package and merging it, as a developer's tool like every merge here (MODULES.md). The research and what was measured
are in [research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md), "A burst on the mosaic" and "A
phone's panorama".

- **Built, in `tonality-merge`:** `package` (the record `panorama.json`, versions 1 and 2, and `motion.csv`: where
  the camera looked at any time); `burst` (several of the sensor's frames into one mosaic of sixteen times the
  levels: the phone's merge, written again from the same papers); `pano::Priors` and `solve_primed` (matches looked
  for where the phone puts the frames over each other; a frame that matches nothing stands where the phone said;
  the others held loosely to it; the horizon level by its gravity); `linalg::rotation_vector`. `pano::solve` is
  `solve_primed` with nothing said, and solves as before.
- **Added after the owner's real packages went through it (the same day):** `places` (two frames that hold no
  corner are matched by their places, corners and edges, each match weighed in the adjustment by how surely it is
  known each way: `pano::Known`; the phone's own matcher, written again for the proxies) and `pano::faced` (a view
  straight down or up is laid out facing it, not as a ring around the pole). Only where the device spoke: `pano`
  and `hdri` on a camera's frames match as before.
- **Built, in `tonality-dev`:** `pano-package <out.dng> <folder> [--bursts] [--no-motion]` and the options `pano`
  has. `pano` and it share their second half (`stitch`).
- **Changed for every stitch:** a frame's size is now the demosaic's, not the file's: a Bayer mosaic that does not
  start on red loses a row and a column to the ingest, and `pano` refused such a camera ("demosaiced to 958×718,
  expected (960, 720)"). And a frame's outermost two pixels are left out (`pano::EDGE`): a row of them showed as a
  line inside the panorama.
- **Checked here:** the crate's 31 tests on the host (`cargo test -p tonality-merge --release`), which read the
  phone's examples in `contract/phone/`; in the dev container, on the software renderer: `cargo fmt`, Clippy with
  warnings denied and the workspace's tests, core (530) and full (727), `npm test` (183); `pano-package` on a
  package written by the phone's engine, three ways (as packaged, `--bursts`, `--no-motion`) on the software
  renderer and once on the NVIDIA card, and `pano` on the same five frames (a BGGR mosaic, which it refused
  before). The server's burst merge and the phone's differ by 1 level of 65,520 at most on those frames.
- **Checked after the additions:** the crate's 35 tests, `cargo fmt`, Clippy with warnings denied (core and full)
  and `npm test` (183) in the dev container; `pano-package` again on the phone's engine's package, three ways,
  with the same pairs and numbers as before; and on six real packages from a phone (version 1, from the app's
  panorama code before this one; read where they are, nothing of them in the repository), before and after:
  the table in research/multi-frame-and-denoise.md, "On real packages". In short: three captures straight down
  are one frame's size where they were a sphere's full turn; a 17-frame capture that joined 3 pairs and came out
  broken joins 15 and comes out whole, with steps of a few tens of pixels left where something nearer than the rest crosses
  a seam and a thing that moved shown twice; the 10- and 44-frame captures, which were fine, join more pairs and
  their corners' matches meet as before. `npm test` was failing on this branch before this: `contract/phone/panorama-motion.csv`
  has no line saying who wrote it and is the phone's to write; it is exempt now, with `SOURCE` beside it.
- **Not checked:** a package with bursts and a motion file from a real phone (the phone's new capture has not run
  on one; the real packages are the earlier code's); the workspace's other tests after the additions (only the
  merge crate changed, and `tonality-dev`'s printing);
  `pano` on the D3 panorama again after the two changes above (the fixture is not on this machine); `cargo deny`
  (no new crate: `serde` and `serde_json` were in the tree); the generated TypeScript's drift check (no type it
  exports was touched).
- **Known, not fixed:** with the places in, the solved focal length moved from 1.1 % and 0.2 % under the phone's
  to 2.6 % and 2.8 % under on the two captures that were fine, and nothing here says which is right; no seams
  around what moved, no per-frame warp, no place for where the camera stood (the phone's merge has all three);
  `tonality-dev linear-dng` stopped on the 44-frame result (17,912 px wide) where the 12,632 px one developed:
  not looked into (the merge's own `--png` wrote it).
- **Waiting on the owner:** where a package goes when it is pushed. Today `push::classify` files a panorama folder's
  DNGs as loose photos and does not send `panorama.json` or `motion.csv` (PEER.md, S-36). Keeping the folder whole
  (as a take's folder is) needs a place for it and a decision on whether the server merges it by itself.
- **For the phone:** PEER.md, S-36 and S-37.

## Clarity calibrated to the common range (2026-12-21), branch `helper/clarity`, merged and deployed
## Live photo edit events (2026-12-22), branch `helper/edit-events`

A photo's edit made on one device reached another only when it opened the photo again: the event stream carried
`timeline` alone. Stacked on `helper/pipeline-contract` (PR #58), so the PEER.md and HANDOFF.md entries don't clash.

- **Built:** `events::edit` (`crates/api/src/events.rs`), kind `edit`, `{ key, head, etag }` (`at` added on the
  wire as every event's), pushed from `write_sidecar` (`crates/api/src/lib.rs`), which every write to a photo's
  history goes through: `PUT …/edit` (browser and device routes), checkout, delete-after, label, and the `copies`
  module's make, rename and remove. `key` is the full key the route named (`full_key`, `split_key`'s inverse), so a
  save to a virtual copy is heard as `<key>~<copy id>` with the copy's head. `capabilities().events.kinds` is
  `["timeline", "edit"]`; `contract/server/capabilities.json` regenerated and `contract/server/event-edit.json` added,
  written by `contract::the_servers_answers_are_its_examples` from a save on the device route, read off the device's
  stream (`events::testing::Frames`, the stream reader the events tests had, shared). The web: `web/src/lib/events.ts`,
  one `EventSource` for the page (`listen(kind, on)`, opened by the first listener, closed after the last; `reset`
  reaches every listener as `null`), the timeline module's `changes()` now through it; `web/src/lib/state/edit-events.ts`,
  the decision alone (`reaction`: `reload` where another head is told and nothing is unsaved or saving, `behind`
  where changes are unsaved, `none` for another photo, the head shown, or while a save is out); `EditSession.listen()`
  / `end()` / `behind`, the editor calling them around `begin` and in its mount's cleanup, only where the server has
  module `video-editor` (the stream is that module's). A reload reads `GET …/edit`, shows it, keeps the view, and
  starts the in-session undo over, as a version opened does. No UI for `behind` yet.
- **Checked:** `cargo fmt --all --check`; Clippy with warnings denied on `tonality-api`, core and `--all-features`;
  `cargo test -p tonality-api --all-features` (the new `events::a_photo_s_history_write_is_heard_with_its_key_and_head`:
  a save, a checkout, a copy made and the copy's save, each heard with its key and head; the contract test first
  writing `event-edit.json` then holding it); `npm run check`; `npm test` (`web/scripts/edit-events.test.mjs`).
- **The phone:** PEER.md S-43 (the event, the key's form, `capabilities.events.kinds`, and the ask: read again on a
  differing head with nothing unsaved, else let the save merge).
- **The phone answered (P-45, 2026-12-23; branch `helper/phone-contract`):** it reads the photo again on an `edit`
  whose `head` is not the one it holds with nothing unsaved and no save of its own out, and lets its save merge
  otherwise; its `ContractTests` read `event-edit.json` and `capabilities.json`'s `events.kinds`.
- **Built (2026-12-23, branch `helper/events-core`, stacked on this one):** the stream is the core's, the owner's
  decision of 2026-12-23 ("ungate in a follow-up PR"). `events`, `App.events`, `GET /api/events`,
  `GET /api/device/library/events` and the `edit` push in `write_sidecar` lost their `video-editor` cfg; only
  `events::timeline` (and its callers in `video/timelines.rs`) keep it. `events::capabilities(path)` names the
  asker's path and the kinds the build sends (`["edit"]` in the core, `["timeline", "edit"]` with the module), under
  `events` in `/api/device/capabilities` as before and now in `/api/capabilities` too; the web editor listens where
  `capabilities.events` is there (`hasEvents`, `web/src/lib/modules.ts`) instead of where module `video-editor` is.
  PEER.md S-67 tells the phone. The stream needed no dependency beyond the core's (`tokio`'s `Notify`, axum's SSE). `cargo test -p tonality-api`
  without features runs the events tests now; the device test, which makes timelines, stays under `video-editor`.
- **Not done:** an export recorded in the sidecar (`export.rs`, `record_export`) changes no head and sends no
  event. The web shows nothing for `behind` yet, and gives no word when a reload replaced what was shown (the
  timeline page's "Changed on another device" notice is the model).

## The pipeline as a contract with the phone (2026-12-22), branch `helper/pipeline-contract`

The owner's rule for the two pipelines (2026-12-22): "Each new feature or process version change is systematically
done for both platforms in parallel", and they "have to agree systematically on each step in order to keep results
consistent", a user getting "the exact same result on both platforms". The server's half of what holds it by test
(PEER.md, "The rule", item 5; contract/README.md).

- **Built:** `contract/server/pipeline.json`, written from the code's constants by the worker's test
  `contract::the_pipeline_is_its_example` (`crates/worker/src/contract.rs`, test-only; the worker sees every
  constant: `tonality-color`, `tonality-engine` and its own generations) and compared on every run, the api's
  compare-or-write convention (`TONALITY_CONTRACT_WRITE=1` writes it again; a difference fails, naming each key).
  Grouped, keys the constants' names in camelCase, sorted: `process` (the version and the versions each change of
  rendering took), `ingest` (the three generations), `develop` (the maps' layers and long edge; every pixel-shaping
  `pub const` of `params.rs` and `params/pack.rs` under `localContrast`, `tone`, `light`, `grading`, `negative`,
  `defringe`, `mixer`, `film`, `masks`; the engine's `haze` and `sky`) and `parity`. The parity bounds moved from
  `tonality-dev` to `tonality_color::parity` (`MEAN_LIMIT`, `P99_LIMIT`; devtools re-exports them) so the worker can
  read them. A second test, `contract::the_phones_pipeline_is_the_servers`, holds every key of the phone's
  `contract/phone/pipeline.json` to the server's value once `dev/peer --contract` has copied one, and passes, saying
  so, until then. Single-precision constants are written as their shortest decimal (`0.06`, not the double it widens
  to).
- **Checked:** `cargo fmt --all --check`; Clippy with warnings denied on the three crates, core and with every module
  of theirs on; the two contract tests, first writing the file, then holding it, then with a tampered copy and a
  made-up phone file (both fail naming the keys); the colour crate's and `tonality-dev`'s tests; `npm test`.
- **The phone:** PEER.md S-42 (the file's shape, and the ask: its `ContractTests` reading the server's copy in place
  of the hard-coded 14, and its own `contract/phone/pipeline.json`).
- **Built (2026-12-23, branch `helper/phone-contract`, stacked on `helper/events-core`):** the phone's
  `contract/phone/pipeline.json` is held here since 2026-12-23, copied by `dev/peer --contract` from tonalite-ios
  `main` (bc3b6f2, its PR #21, then c95981d on 2026-12-25; PEER.md P-44 answers S-42).
  `contract::the_phones_pipeline_is_the_servers` now compares: 44 keys, every one the server's value; the keys the
  phone leaves out (`sky`, `grading`, `ingest`, `parity`, `mapLayers`, `baselineEv`, `cameraPoints`) are what it
  doesn't implement, not checked. The same copy brought its `timeline-everything.json` with `gain_db`, `muted` and
  `processVersion` 14, kept field for field by the api's `contract::the_phones_timeline_is_read_kept_named_and_exported`,
  and two files of the phone's own tests the server doesn't read (`push-plan-panorama.json`,
  `panorama-merge-way.json`). `panorama-merge.json` is kept at the phone's `panorama-wide-flat` 32ff545 ("Tonalité
  stitch 6", which `crates/merge`'s `the_merge_is_the_phones` holds `METHOD` to): the phone's `main` has "Tonalité
  stitch 7", to be written here first (docs/PEER.md); `SOURCE` says both.
- **Not done:** constants outside `params.rs` that also shape pixels are not in the file yet (`jmh.rs`'s vibrance
  and gamut mapping, `depth.rs`'s blur and haze reach, `spline::LUT_SIZE`, `tone.rs`'s headroom); the shaders'
  own `const`s (`GUIDED_LUMA`, `GUIDED_LOG_FLOOR`) have no Rust twin to write from. Add them as the phone comes to
  implement each.

## Clarity calibrated to the common range (2026-12-21), branch `helper/clarity`

The owner's decision on Clarity's strength (it was waiting on them, "Waiting on the owner" below): "The aim of the
project is to offer choices for all different users, I think that it's fine to let people go beyond what I would
personally use, for people who prefer smaller adjustments, there's always a fine tuning option." So Clarity now
reaches the common range: small values stay gentle, the top of the slider reaches the strong, gritty look.

- **Built:** `PROCESS_VERSION` 14 (`CLARITY_VERSION`). Raised, Clarity acts on a wide band (a third self-guided
  filter, 3 % of the long edge, ε 0.5: moderate edges count as detail) with a response curve (gain 2.5 · c · (½ +
  ½|c|)), weighted to the midtones against the picture's black and white; lowered, on the edge-preserving band as
  before, so edges stay. An edit saved before version 14 keeps the old Clarity exactly (its uniform is the old one, bit
  for bit). Texture, Dehaze and the light controls' base are unchanged. DESIGN.md §7, "Local contrast". A preset or a
  pasted Light section brings Clarity's value and the photo's own version renders it, as the tone map does when an
  edit has not chosen; pasting Tone rendering carries the version, as before. The bump drops the worker's cached
  proxies (`pv14` in their names), rebuilt as each photo is next opened.
- **Measured** on `hilite-d5-sky-8pc.NEF` (the smoke test's measure, the worker's preview): +30 raises local contrast
  6 %, +80 24 % (the old +80, 5 %). `local-smoke` now wants +80 ≥ 20 % in the worker and 15 % in the browser's canvas
  (measured 21 %), +30 below +80, the brightness within 0.15 log₂, and an edit at version 13 at the old strength.
- **For the owner, by eye:** A/B renders of `IMG_3129.dng`, `IMG_3058.dng` and `hilite-d5-sky-8pc.NEF` at −50, 0,
  +30, +60, +100 and the old +100 were handed over with the branch. At +100 there is a visible glow where the trees
  meet the sky; at +30 none.
- **Checked:** every gate; the smoke cases `local`, `presets`, `editor-wide`; parity (`local` mean ΔE2000 0.000 on the
  GPU, 0.017 on SwiftShader); the golden renders on the GPU and the software renderer, all unmoved (none uses Clarity).
- **The phone:** PEER.md S-28 (the formula, the constants, the version rule and a test vector).

## ProRAW's own tone map (2026-12-08, merged 2026-12-21), branch `profile-gain-table-map`

The owner turned Apple's ProRAW tone map on in Tonalité for iPhone after its A/B and asked for it in the server too
("Make the phone and server versions agree"); on 2026-12-21: "update it and merge it". The branch, made on 2026-12-08
on an older base, is merged here with its history (DESIGN.md §5, "The camera's own tone map").

- **Built:** `crates/raw/src/gain_table_map.rs`, the DNG 1.6 specification's `ProfileGainTableMap` (pages 69–71),
  written from its text alone, applied by `linear_dng::decode_with` to each pixel at full resolution as the tiles are
  decoded (0.8 s on 36 MP). `PROCESS_VERSION` 13 (`CAMERA_TONE_MAP_VERSION`): `EditParams::camera_tone_map`, on or off
  with each photo, on for a new edit, off for one saved before, which keeps the picture it was made on. The worker
  keeps a proxy, focus mask and loupe source with the map and without (`-plain`); Light shows "ProRAW tone map" for a
  file that carries one (`RawInfo::camera_tone_map`, `META_REVISION` 6). `INGEST_GENERATION` 8 (7 was already the
  DNG crop's), so every cached proxy is decoded again once. For an A/B by hand, `tonality-dev linear-dng` takes
  `TONALITY_CAMERA_TONE_MAP=0`.
- **Merged into today's code:** the photo export's and a timeline's RAW picture overlay's decode take the switch (an
  overlay is a photo never edited: on); a colour-range mask is selected from the proxy the edit has; a paired phone
  reads the switch in `…/render` (`cameraToneMap`, `contract/server/device-render-proraw.json`; PEER.md S-25). The
  release check runs `camera-tone-map-smoke.mjs` on a fixture ProRAW.
- **Apple's decoder applies the specification exactly** with its extended dynamic range at 0: gains of 1, 4 and 8
  written into copies of a ProRAW come out 1.000, 4.000 and 8.000, and on the real table the two agree within 0.005
  stop. The phone decodes at 0 since tonalite-ios f5e5e9b: phone against server on that ProRAW, mean ΔE2000 2.62 →
  0.75. The develop shaders, phone against server, 763 colours × 31 edits: within 0.07, but Highlights below zero.
- **Waiting on the owner:**
  1. The golden renders: all twelve photo cases are on the two ProRAWs and start as never-edited photos, so they now
     render with the map. Their baselines are for the owner to look at and bless (a contact sheet, 2026-12-22).
  2. **Decided 2026-12-22: stays ignored.** A mosaic DNG's own `BaselineExposure` (also under "The DNG decode checked", below). How other decoders treat the
     tag, from their documentation only (no code read): Adobe's converters apply it, as the specification intends;
     LibRaw parses it and leaves applying it to the program using it; darktable's "compensate camera exposure"
     corrects the Exif exposure bias and documents no use of it; RawTherapee's documentation says nothing of it.
  3. **Decided 2026-12-22: the server keeps its model's sky.** The camera's sky matte. An iPhone's ProRAW carries Apple's semantic sky matte (SubIFD 1, 8-bit, a third of the
     photo's size each way). Decided (2026-12-08): Apple's matte for an iPhone's photos, feathered by a colour guided
     filter (He, Sun and Tang), no steepening; built on the phone (tonalite-ios 41fa66b, `SkyMatte`). Not built here:
     this repository's sky mask is unchanged.
- The model weights in the published image: decided (2026-12-08), the image stays as it is, the weights in `-full`,
  with their MIT texts now in THIRD_PARTY_NOTICES.md.

## Branch `video-prores-raw` (2026-12-15), stacked on #53

Pull request #54; deployed to production, at the owner's request, as each piece was finished. It brings:

- **ProRes RAW** (step 6's last part). The owner decided the clean-room decoder stays private (ONE-SERVER.md,
  "ProRes RAW's patents"): it is a program of its own that only the owner's image holds (the installer's `prores_raw`
  setting, the Dockerfile's `prores-raw` stages), run as ffmpeg is. A ProRes RAW clip's first preview develops it
  once into an HLG film in the worker's cache (`tonality_capture::prores`, a take's full size through Tonalité's
  ingest), and everything else reads that film (VIDEO.md, "ProRes RAW"). `tonality-capture prores-raw` runs it by
  hand. About 27 frames a second at 4224 × 2240 (VIDEO.md says where the time goes): the decoder programs and the
  encoder now set the pace with the develop (a possible next step: the encoder given the GPU's own layout, P010,
  which ffmpeg converts the planar frames to on one thread).
- **Clips stood upright by their rotation flag**, but Blackmagic's ProRes RAW, whose flag doesn't describe the picture.
- **A server of films alone** (no photo folder), in the server and the installer.
- **The video library** browsed by folder as photos are; films read only when their folder opens, or by a scan the
  owner turns on (stoppable, and re-reading only new films); every clip tagged (make, model, orientation,
  resolution, rate, length, colour, year) and filtered by its tags (VIDEO.md, "The library").
- **Library mode** for a paired phone (DEVICES.md): the server's photos, films and timelines through
  `/api/device/library/…`, behind a grant the device's person gives in Settings → Devices; folder tiles by path.
- **Merging** (the owner's rule: the server holds the master history, devices push and pull, conflicts shown as
  diffs, as git does): a photo edit saved from an older version is merged setting by setting, or kept as a branch with
  its clashes (DESIGN.md §4, "Merging"); a save sent again adds nothing. Timelines have the same history and merging
  (VIDEO.md, "A timeline's history"), with History on their page.
- **Immich's copies**: where Immich has them, its thumbnails show photos and clips not yet edited, and its encodes
  play clips (VIDEO.md, "Immich's copies"). Confirmed by the owner on the live server.
- **The phone footage's allowance** (`[devices] videos_quota`, or Settings → Devices by the administrator): the room
  left shown on the Videos page, in Settings and to the phone; a take that wouldn't fit refused before it is sent;
  the installer offers a Docker volume for the videos folder, with an allowance (INSTALL.md).
- Fixes: a render no longer fails where a film's sound ends before its picture; a take is steadied by its motion
  without `stats.json`; the release check's video profile files its take where the smoke scripts look.

Checked: the release check's gates and installer stages, and its `video` profile's seven smoke cases, all passing at
the branch's head. The phone's side (tonalite-ios `video-editor`) reads the merge answers, the footage room and the
folder tiles; it hasn't yet taken up server timelines or Immich's encodes.

For the owner: the merges (#51 to #53, then this branch); the phone's `library` grant; an allowance for phone footage if
wanted; colour and tone by eye, ProRes RAW's included.

## Video, where it stands (2026-12-14)

The owner's request: video as a core of components (demosaic the footage; a clip's sound level, angle, length and
grade), everything else a module (the non-linear editor first); new pages in the style guide, Home split into Photos
and Videos; server hooks to develop the phone's footage; the editor with every effect but the ML modules'; whatever the
phone does, the server the same or more; any compute of the phone's sent to the server, and where there is no route
yet, a pull request on tonalite-ios that documents it. The plan is docs/VIDEO.md, "The order".

The branches stack, each a pull request on the one before:

| Step | Branch | Pull request | State |
|---|---|---|---|
| 1, 2 | (main) | #43, #44 | Merged: the plan, the develop's headroom |
| 3 | `video-clips` | #45 | Merged into main: module `video`, a clip, its edit, its grade on a still, its render; Home in two zones |
| 5 | `video-offload` | #46 | Merged into its base, `video-clips` |
| 4 | `video-develop` | #47 | Merged into its base, `video-offload`: a take's develop (`tonality-capture` with tonality-nle's history, the worker, the api, the Videos page's Takes, the phone's route) |
| 6 | `video-editor` | #50 | Merged into its base, `video-develop`: module `video-editor`, timelines kept per person, their export, the timeline page, Timelines on the Videos page, the phone's export route |
| 4–6 | `video-editor` | #51 | Steps 4, 5 and 6 onto main (the stacked merges above landed in their bases, not main), main's #48 and #49 merged in |
| 7 | `video-steady` | #52 | Module `video-steady`: the phone's two steadyings ported (by its motion, by the picture), applied by the warp pass in renders, posters and timeline exports; Steadying on the clip page; `/api/device/video/clips/steady`. Stacked on #51 |
| 7 | `video-steady` | #52 | Also: a first look through a large videos folder no longer holds the Videos page (the clips listed as they are found, the keys kept every 10 s) |
| 8 | `video-formats` | #53 | Module `video-formats`: HEVC on the GPU (NVENC, VA-API) for renders, timeline exports and a take's `developed.mov`, the choice on the pages and the phone's `codec`; Apple Log and Apple Log 2 read; ffmpeg built with the GPU's encoders. Stacked on #52. ProRes RAW came later, on `video-prores-raw` (above) |

On tonalite-ios, #6 (`server-offload`, stacked on #5) is docs/SERVER-OFFLOAD.md: how the app sends its video work
(the render, a take's develop, a timeline's export, steadying since step 7, and the `codec` and `codecs` of step 8),
the `EditRecipe` → `EditParams` translation still to write, and the phone's heavy work with no route yet (ProRes RAW,
masks, exports and batches, merges, photo mode's shots). It also reports a defect for the app: its full-size develop's
tile kernels swap red and blue at green sensels (VIDEO.md, "A take's develop").

Step 8 is built but for ProRes RAW, which needs the clean room first (ONE-SERVER.md, step 2): its decoder is written
apart from the specification, by someone who hasn't read ffmpeg's ProRes RAW decoder or proresraw_rs. Apple Log
and Apple Log 2 were checked against the white papers' numbers and the ACES configuration's matrix, not yet against
a film from a phone: the first real one should be looked at by eye. Each step's tests: the crate's own
(`cargo test -p tonality-video --features timeline,steady,formats`, `cargo test -p tonality-worker --features
video-editor,video-steady,video-formats`), clippy
`-D warnings` with and without `tonality/full`, the smoke scripts against `./dev/serve` with
`TONALITY_FEATURES=video-editor,video-steady,video-formats,devices` and a `[video]`/`[devices] videos` configuration as dev/release/config/video.toml has
it, and `./dev/release-check --only video` where the photo fixtures are. `./dev/run` takes `TONALITY_GPU=none` for
Mesa's software Vulkan when the GPU isn't available; the video tests run on it, slower.

For the owner, still open: the merges above; deploying with the installer (`video`, `[video] folders`, `[devices]
videos`); the open questions in VIDEO.md; colour and tone, by eye.

## Video, step 4: a take's develop (2026-12-14), branch `video-develop`

tonality-nle's `nle-develop` and `nle-shaders`, their history kept (filter-branch onto `crates/capture` and
`crates/capture-shaders`), fitted as `tonality-capture` and `tonality-capture-shaders` (VIDEO.md, "A take's develop").
The worker's `POST /v1/video/develop` develops a take in the videos folder beside its mosaic into `developed.mp4`
(full) or `developed-half.mp4` (half), 10-bit HLG AV1; the api's `GET /api/video/takes` and
`POST /api/video/takes/develop` (the Videos page's Takes, with Develop and its progress) and the phone's
`POST /api/device/video/takes/develop`; `capabilities.video.develop` is `true`. A take's mosaic is the file
`mosaic.json` names (`movie`, a `.mosaic`), `mosaic.mov` before. The full size runs the engine's demosaic, not the
phone's tile kernels, which swap red and blue at green sensels (tonality-nle's tests fail on it; the owner should
know the phone's full-size develop likely shows it). The ingest shaders the capture's passes need are pinned in
`crates/capture-shaders/wgsl/ingest/` from tonality-editor's `perf/rcd-fill-tile`, as the phone's kernels were made;
`committed_msl_is_current` compares with the phone's kernels when `TONALITY_IOS_KERNELS` names them (no code
differences today). Tests: the capture's own, the worker's `a_take_from_the_phone_develops_beside_its_mosaic`,
`web/scripts/video-develop-smoke.mjs` (release-check's `video` profile synthesizes the take).

## Video, step 5: the phone's offload (2026-12-14), branch `video-offload`

With modules `devices` and `video`, a paired phone sends its video work here (VIDEO.md, "Running the phone's compute
here"): `GET /api/device/video/clips` lists a take's films as clips (each with `file`, its name in the take, found by
content so a copy elsewhere is the same clip), `POST /api/device/video/clips/render` renders one through the edit the
phone sends (`ClipEdit`, its grade an `EditParams`), `GET /api/device/video/jobs/{id}` is the job to poll and
`…/file` its movie by ranges. `capabilities` gains `video` (`render`; `develop` from step 4). `tonality_video::library::films_in`
lists a take's films as a scan does. Test: `web/scripts/video-device-smoke.mjs` (release-check's `video` profile, which
now files a take in `[devices] videos`). A pull request on tonalite-ios documents the routes for the app and lists the
phone's heavy work with no route yet (develop a take, steadying, a timeline's export, masks, exports, merges).

## Video, step 3: the clip (2026-12-14), branch `video-clips`

Module `video` (VIDEO.md, step 3): `tonality-video` (tonality-nle's media library, with its history, fitted here: keys,
probes, a clip's edit, HLG and PQ, ffmpeg run as a separate program); the worker's frames through the develop with the
headroom of step 2 (a poster, an AV1 preview, a render as an HLG AV1 movie with its sound); the api's `/api/video/`
routes, each person's clip edits in the state directory, renders as jobs answered at `/api/exports/{id}`; Home in
two zones, the Videos page and a clip's page; `[video] folders` beside the phone's videos folder; the installer's
question and read-only mounts; ffmpeg 7.1.3 built as LGPL in the image (`--build-arg VIDEO=1`). Tests: the worker's
`a_clip_renders_through_its_grade`, `web/scripts/video-smoke.mjs` (release-check's `video` profile). The grade is
made on a still of the clip in the photo editor (3c): a PQ PNG with its `cICP`, in the server's own "Video stills"
root. Not yet: developing a take (step 4), the phone's offload routes (step 5).

## Video (2026-12-13), a plan, branch `video-plan`

The owner asked for video as a core of components (demosaic the footage, a clip's sound level, angle, length and
grade) and modules for the rest (timelines first), the server at least as able as the phone, and the phone's compute
sent here where it can be. [VIDEO.md](VIDEO.md) is the plan: modules `video`, `video-editor`, `video-steady` and
`video-formats`, the phone's features against the server's, the routes the phone will call, and eight steps.

## One server and one app (2026-12-12), a plan, branch `one-server`

The owner asked for Tonalité for iPhone and Tonalité NLE's iPhone app to become one app talking to one server, and
for Tonalité and Tonalité NLE's server to become one program, carried by this repository and tonalite-ios.
[ONE-SERVER.md](ONE-SERVER.md) is the server's half. NLE's server becomes module `video`, in three opt-in parts (the
camera, the editor, the advanced formats), and the owner's server builds all three. The open-gate research, the
clean-room record and the ProRes RAW decoder come too. Each piece arrives with its history in a pull request of its
own, starting with the research. The app's half is tonalite-ios's docs/ONE-APP.md. The owner answered the plan's
questions the same day, HEVC decoding in the editor among them. Nothing is built.

## Devices: the phone app paired with this server (2026-12-07), branch `devices-module`

The owner chose (2026-12-07) to let Tonalité for iPhone (LeoSavard/tonalite-ios) use their own server as an optional
helper, with device tokens rather than Tailscale alone, helper mode first, and asked for it "sooner than later". The
design is [DEVICES.md](DEVICES.md); this branch builds its step 1, the module itself.

- **Built:** `crates/api/src/devices.rs` (pairing codes, tokens kept as SHA-256 only, the `/api/device/` layer with
  HTTPS and failed-attempt limits, capabilities, the device forgetting itself), Settings → Devices
  (`web/src/lib/modules/devices/Devices.svelte`, a QR code drawn on the server by `qrcodegen`, MIT), the proxy rules
  in INSTALL.md ("The phone app"), the installer's option, `devices-smoke.mjs`.
- **Checked on the MacBook test box:** the api's tests with every module (natively, Metal); Clippy core, `devices`
  alone and full, `cargo fmt`, `npm test`, `npm run check` (dev container); `devices-smoke.mjs` against `./dev/serve`
  with the module. Pairing from the iPhone app in the simulator, through a stand-in proxy. Not run: `cargo deny` (not
  in the dev image; `qrcodegen` is MIT), the release check.
- **Next:** step 2, masks for the phone (claims, uploads, masks), then exports from an edit.
- **Footage (2026-12-12, branch `devices-footage`, on top of this one):** the owner asked for footage from Tonalité
  NLE's camera to go into a videos folder on the server. `crates/api/src/footage.rs`: `[devices] videos`, files sent
  in resumable pieces, checked against their SHA-256, filed as `<videos>/<yyyy>/<yyyy-mm-dd>/<take>/<name>`
  (DEVICES.md, "Footage"; INSTALL.md, "Footage from the phone"). Checked on the MacBook test box, natively: the api's
  tests with `devices`, with every module and with none; Clippy (`-D warnings`) the same three ways; `cargo fmt`. Not
  run: the dev container's checks, `cargo deny` (`rustix` is already in the tree, through `tonality-xmp`), a real
  phone (the camera's side is not written yet: tonalite-ios's docs/APP.md).
- **Footage filed by a template (2026-12-12, branch `footage-template`):** the owner keeps videos as a library does,
  by year, month and day, and asked for the phone's takes to land among them. `[devices] videos_template` (and
  `videos_month_locale`) write the day's folders as a root's storage template does (`tonality-template`); unset, the
  layout is the one above. A day must be a calendar date, and a template that leads outside the folder files nothing
  (`a_take_is_filed_by_the_template`).
- **The installer's videos folder (2026-12-12, branch `install-videos`):** with module `devices`, `./install` asks for
  the videos folder (`videos`, and `videos_template` for a configuration it writes), mounts it read-write at `/videos`
  and names it under `[devices]`; with `--config` it says when the configuration doesn't. `dev/test-install`: 77 pass.

## The DNG decode checked; its black levels and `DefaultCrop` (2026-12-08), branch `dng-black-and-crop`

The owner asked for the DNG decoder's precision to be checked on DNGs from two Huawei phones (P30 and P10), ORFs from
an Olympus E-PL5, and dpreview's sample galleries of the Ricoh GR III and the Leica M10. dpreview sits behind a
Cloudflare check that refuses automated fetches, so one GR III and one M10 DNG from raw.pixls.us (CC0) stood in.

- **How:** an independent reader written from the DNG specification (tifffile and imagecodecs for the TIFF and its
  lossless JPEG, colour-science for CCT, Bradford and ΔE2000), compared with what the server's decode hands on at
  each stage: LibRaw's mosaic and levels, the GPU ingest's full-resolution demosaic (averaged over 16 × 16 blocks
  against the CFA's own samples), and the develop uniform's matrices. The tools read the owner's photos, so they are
  kept outside the repository.
- **Sound:** the sensor values are LibRaw's bit for bit on all 15 DNGs (uncompressed, lossless JPEG, one with a
  `LinearizationTable`). Levels, CFA layout and orientation match the tags. The GPU demosaic is within 0.1 % per
  channel, ΔE2000 0.06–0.15 in smooth areas (0.08–0.25 on the 47 ORFs, against LibRaw's own levels). The
  camera-matrix path and the file-profile path each match the specification's within ΔE 0.04. The Huaweis'
  `GainMap` opcodes are all 1.0, so leaving them out loses nothing.
- **Decided (the owner, 2026-12-08): the camera matrix stays the default.** Both Huawei models carry the same
  `ColorMatrix1` and `2` to the last digit, and each file's `ForwardMatrix` gives colours 1–5 ΔE2000 away (and an
  as-shot tint of about +130 on the P30); from an A/B the owner prefers the `ColorMatrix` rendering. "(from the
  file)" still offers the forward matrices.
- **Fixed, the shim's black levels** (DESIGN.md §5, step 1): a level per CFA position was averaged into one, a
  fractional level truncated, and `BlackLevelDeltaH` and `DeltaV` folded into their mean. On patched copies of a P10
  DNG (8, 16, 24 and 32 per position) red read 26 % high and smooth areas ΔE 3.2; now ΔE 0.09, as the unpatched
  file. No DNG in the owner's libraries (11,736 read) carries any of the three, so no photo there changes for it.
  Test: `a_dng_black_level_is_taken_out_as_the_file_states_it`, on a DNG the test writes.
- **Fixed, a DNG's `DefaultCrop`** (DESIGN.md §5, step 5): applied after the demosaic, on the GPU, in LibRaw's own
  demosaic and in the browser. It removes a 2-pixel colour fringe the demosaic left on every frame's edges (blue 63–70 %
  of its true value along the top and left, red along the bottom); every edge now reads within 1 %. The shim reads
  the crop from the file: LibRaw moves its corner onto the CFA's period (an X100F's 16, 21 to 18, 24). Frames lose
  their margins: 8 px on each side on the Huawei DNGs, 20–48 px in all on Adobe-converted X100F, EOS M3, D7000 and D3
  DNGs. `INGEST_GENERATION` 7 rebuilds every cached proxy and re-reads metadata. A DNG's lens opcodes, which describe
  the uncropped active area, are converted into the crop (`opcodes_are_converted_into_the_default_crop`: on the
  X100F they now agree with Fujifilm's own table with no scale between them).
- **Existing edits on DNGs** keep their normalized geometry, so a crop, mask or retouch spot moves by up to the crop's
  margin: 8 px on the Huawei DNGs, up to 32 px (0.5 % of the frame) on an X100F's.
- **Checked:** the reference rerun on all 15 DNGs and the patched copies: each frame is its file's `DefaultCropSize`
  (the GR III's crop sits inside an `ActiveArea` that starts at 28, 58), every channel within 0.1 % in smooth areas,
  and every edge within 1 % but where a blown sky is reconstructed. The GPU and LibRaw paths frame the same rectangle
  (P10 at orientation 6, P30, X100F, D3: within a fifth of a proxy pixel). On 22 files from every maker in the test
  set and the library, the levels `tonality-dev levels` reports are the same as `main`'s: outside DNGs that carry
  the three cases, only the crop changes pixels. An X-Trans sensor's unused colour 3 keeps its level
  (`an_unused_colour_keeps_the_sensor_level`): the clip level's scan takes the lowest of the four. Gates: fmt; Clippy
  and tests, core and full; `npm run check` and `npm test`.
- **The phone's decode:** `raw-parity` with the browser's LibRaw built from the branch: the NEF, RAF and CR2 fixtures
  pass exactly; `xtrans-blown.dng` (X-Trans, cropped) and a P10 portrait DNG (Bayer, cropped, orientation 6) give the
  server's proxy exactly (largest difference one half-float step) and fail only on the colour model, the gap waiting
  on the owner since the release check of 2026-11-18 ("A DNG's embedded camera profile isn't read by the browser's
  decode"; closed 2026-12-25, `tonality_color::dng`). A phone keeps developing the uncropped frame until the browser's LibRaw is rebuilt, which every image
  build does. A 40 MP P30 DNG is over the phone's 26 MP limit, so the server develops it.
- **Not done:** dpreview's own GR III and M10 files, which need downloading by hand.
- **Waiting on the owner:**
    - **Other formats' own crops.** ORF, NEF, CR2 and the rest keep LibRaw's visible area, and with it the 2-pixel
      fringe. LibRaw reads their makers' crops too (Olympus's `CropLeft`…, Nikon's, Canon's); applying them, or
      trimming two pixels, is a change of frame for most of the libraries.
    - **`BaselineExposure`** is not read on the LibRaw path (GR III −0.51, M10 −0.78, the Huaweis 0); the linear-DNG
      path takes it in place of `BASELINE_EV`. Which reading is right is open.
    - **Adobe profiles' tables** (`HueSatMap`, `LookTable`) weren't checked against an independent implementation.

## Tonalité 0.1.2 (2026-12-06)

The owner asked for the documentation to be finished, merged, and released as 0.1.2.

- **In it, since 0.1.1:** the ML lab's work and the owner's ML decisions (#31, #32: BiRefNet HR at 2048 where it
  fits, Refine edges as its own step, BiRefNet lite in full precision, the CPU where the GPU has no room); every file
  saying who wrote it; the documentation rewritten in plain sentences and brought up to date; the single file attached
  to each release, with libjpeg and libgomp linked in so it runs beyond Ubuntu.
- **Checked before tagging (RTX A4000):** fmt; Clippy core, full and ML; tests core and full; `npm run check` and
  `npm test`. Not run: the full release check (hours), the software-renderer tests, `cargo deny` (CI runs it on the
  tag).
- **The tag's workflows all passed:** `ci`, `image` and `binary`. The `binary` workflow's new steps ran for the first
  time: it built with `TONALITY_STATIC_LIBS=1` and attached the file to the release. Downloaded without signing in,
  the file asks only for glibc, libstdc++ and libm, and served the editor on this Fedora machine with its GPU.
- **The images are public:** `v0.1.2` (and `latest`) and `v0.1.2-full` (and `full`) pull without `docker login`.

## Plainer docs, and the repository made public (2026-12-05), branch `plain-docs`

- **Every file says who wrote it**, in a line after its licence line: "Part of Tonalité, by LeoSavard on GitHub:
  https://github.com/LeoSavard/tonality-editor" (the owner approved the wording on 2026-12-05). Files holding others'
  work name them instead: the seven vkdt ports, the generated model graphs, the CIE tables. The generators write the
  line, and `web/scripts/attribution.test.mjs` checks every file for it. README.md, "Who made what", says what is
  original and what comes from others.
- **INSTALL.md and README.md rewritten** in plain sentences: the four ways to install and which to pick, the
  installer's questions and options, the modules and what each needs, what each way needs, when `sudo` is needed,
  and two Mermaid diagrams (what goes in and comes out; each module's inputs and outputs).
- **Brought up to date** for the public repository and the modules being back: ASSESSMENT.md, ROADMAP.md,
  DESIGN.md's opening, MODULES.md's images, the three integration plans and the UX plan (each now says it is
  finished), `deploy/compose.yaml` (the published image), and `web/README.md` (it was the Svelte CLI's template;
  now the web app's own).
- **Personal details trimmed** (the owner, 2026-12-05): this machine's paths, the production domain and the server's
  layout are out of the tracked files. What agents need of them is in `CLAUDE.local.md` (loaded by Claude Code) and
  the production history in `docs/local/production.md`; both are git-ignored. Two things stay on purpose: the XMP
  namespace `https://sidecar.ls-tech.ca/ns/1.0/`, an identifier written into every saved edit, and the fixtures'
  photo file names, which the release check needs. Git history still holds the earlier text.
- **Waiting on the owner:**
    - **The single file on Fedora and Debian:** the `binary` workflow attaches the file to each release, built with
      libjpeg and libgomp linked in (`TONALITY_STATIC_LIBS=1`), so it runs on any x86-64 Linux with glibc 2.35.
      Checked by building it so in an Ubuntu 22.04 container and running it on this Fedora machine; v0.1.2 is the
      first release built so. v0.1.1's file, attached by hand, predates this and needs Ubuntu's libjpeg.
    - **The other documents in plain sentences:** proposed in the Claude Doc "Tonalité: plainer docs, a proposal"
      (2026-12-04), with an order: addons/README, ASSESSMENT, STOCKS and tools/stocks first.
## The owner's ML decisions, built (2026-12-04), branch `install-plan`

The owner decided the lab's seven questions and one more in comments on the doc "ML lab handback: seven
decisions" (claude.ai, 2026-12-04). Built:

- **BiRefNet lite in f32** on the GPU: exact against ONNX Runtime (a portrait's logits 0.000025 off on average,
  0.087 in f16). It holds 7052 MB where f16 held 3135 MB and takes 1.9 s where f16 took 0.9 s (A4000).
- **The CPU when the GPU has no room**, at the model's own size (a CPU twin of the models in `tonality-ml`),
  never a smaller model: `subject-small` left the chain (recipe kept). Never BiRefNet HR on the CPU.
- **`--gpu-share 0.8`** (80 % of what the driver reports free; `TONALITY_ML_GPU_SHARE` changes it, an environment
  variable as the worker's other model settings are, not `tonality.toml`), **`--rest-after 3`**, **`--idle 120`**.
- **Refine edges**: ViTMatte is no longer run with the subject; `refine` is its own task and "Refine edges" its own
  button (Masks, under the credits), the first mask kept as `subject-first.png`, the refined one asked for under
  its own address. Settings → Models: "As a second step" (default) or "With the first" (`?refine=1`). Not offered
  where BiRefNet HR made the subject.
- **BiRefNet HR at 2048**: the worker sends the picture at 2048 and asks for 2048 where `subject-hr` is installed.
  MASK_REVISION 8.
- **Credits** by the publisher's names (BiRefNet lite, BiRefNet HR-matting, "BiRefNet lite, edges by ViTMatte"),
  the reason in the ⓘ (glossary entry `mask-models`). A mask set that fails says why on the panel, with Try again.

Checked: the gates (all but `web-test`'s attribution test, which can't run `git ls-files` from a worktree inside
the dev container; it passes in the main checkout); the installer test; the mask smoke cases against a server
built from the branch, with two add-on programs built from it (`DEV_EXTRA="-e TONALITY_ADD_ONS=…"`, which
`dev/release-check` now passes to its servers): with ViTMatte and no HR, Refine edges offered and refining
("BiRefNet lite, edges by ViTMatte"); with all four, the subject by BiRefNet HR at 2048 and no Refine edges.
Under a 1 GB ceiling the subject came from the CPU.

**Decided (the owner, 2026-12-04, from the side-by-side):** BiRefNet HR "provides a better looking result
overall" than BiRefNet lite + ViTMatte, on five portraits (`testdata/cache/abhr/sheets/`, local only: the owner's
photos). The two differ in which subject they take, not only at the edge: on `IMG_1768` HR keeps all four people
and lite + ViTMatte drops one. So HR makes the subject wherever it fits; lite (and Refine edges) where it doesn't.
Live rebuilt from this branch with `depth-da3`, `matte-vitmatte` and `subject-hr` (`subject-small` is no longer used).

## The ML lab's work (2026-12-03), branch `install-plan` — waiting on the owner

The lab's handback (`tonality-ml-handback-2026-12-02.tar.gz`, at the main checkout's root; its README and
SUMMARY.md) brought 13 commits to `crates/ml`, `crates/ml-models`, `addons/` and `dev/ml/`, the worker's credits
patch and the lab's report (`docs/research/ml-cold-start.md`). Its `apply.sh` couldn't apply them: the lab was cut
at about 242d0ce, before #25 and #28 changed the same files. They were cherry-picked from its `lab.bundle` instead,
one by one, keeping both sides:

- **#28's CPU path and the lab's GPU memory plan together.** On the CPU (Flex) nothing asks wgpu, CubeCL or
  Vulkan about GPU memory (that would open the GPU the CPU was chosen to avoid): no pools, no budget, and every model
  fits. The start line says where it runs and the memory: `GPU ready (discrete GPU …), f16; GPU memory: 14.8 GB
  free for the models of 16.0 GB (the driver's count)`. `--device` and `--gpu-memory` both exist.
- `tonality-ml check` passes `--device` to both halves. The lab's parity test runs where `tonality-ml` would; its
  memory test on the GPU. `addons/template` is neither exported by the release check nor offered by the installer.
- NOTICE and THIRD_PARTY_NOTICES.md: ash, CubeCL's persistence, the add-ons `subject-hr` and `subject-small`, the
  recipes' build tools. `for-the-owner/sheets/` (pictures) stayed out, as the handback asks.

**Checked here (RTX A4000):** every gate (fmt; Clippy core, full, ml, newest Rust; tests core, full, ml, software
renderer; web; licences), the installer test, the add-ons stage (all four recipes export, and one `tonality-ml`
compiles with them: subject-hr's export took 10 min and passed; it failed once 81 s in during a full run, cause not
seen through `docker build -q`), and the smoke cases detail, export, models, mask-edges, peaking, masks-on-request
and depth-edges. A 1 GB ceiling (`--gpu-memory 1`) refuses BiRefNet and names `subject-small`. A subject mask on the
CPU against the GPU's: mean difference 0.015 %. **Not checked:** the models' parity test with recorded references
(`TONALITY_ML_PARITY`; none on this machine), `tonality-ml check` on the live server's cache, a GPU of 8 GB or less.

**The owner's decisions, from the lab's SUMMARY.md:** `subject-small` an add-on or shipped; how a new cache tunes
(CubeCL level "full"); whether the worker passes `--gpu-memory` or `--rest-after`; the idle time (300 s); ViTMatte
in f16 (left in f32); `subject-hr` in place of ViTMatte (the worker would send and ask for 2048 px); the words for
the two new models' credits. Each with its options and a recommendation: the owner's doc "ML lab handback: seven
decisions" (claude.ai, 2026-12-03).

**On the server, 2026-12-03 (RTX A4000).** Live rebuilt from `install-plan` with every module and the four add-ons
(`./install --yes --add-on depth-da3,matte-vitmatte,subject-hr,subject-small` in the live install's folder; the
image before is `previous`, `./install --back` returns to it). Its first warm-up took 163 s.

- **Cold start:** a full mask set from a cold `tonality-ml`, live's program on a copy of live's cache
  (`crates/ml/examples/maskset.rs`, 5 runs): **8.7 s** (about 30 s before), warm 5.2 s. Subject 5.1 / 3.3 s by
  `subject-hr`, depth 2.6 / 1.0 s by Depth Anything 3, parts and faces 0.4 s each.
- **`tonality-ml check` on live's cache** with every reference below: the kept kernels are what fresh ones give, to
  the bit, in all 16 cases.
- **Accuracy against ONNX Runtime**, all eight models on the synthetic picture and on a portrait with one face
  (`crawl/2026/phone/DSC_0094.JPG`; references recorded with onnxruntime 1.23.2, kept locally, not committed):
  within limits but for **BiRefNet lite in f16 on the portrait** (logits mean 0.087 > 0.06, p99 2.05 > 1; in the
  mask 0.33 % of pixels past 4/255, 0.06 % past 16/255, 0.14 at worst). In f32 on the CPU it matches exactly: the
  lab's limits came from other pictures on another GPU. f32 or wider limits is the owner's call (it changes masks);
  until then the parity test can't gate a release.
- **GPU memory:** exporting a ~24 MP NEF beside a mask set, the renderer peaked at 2.1 GB, the stock masks at 4.4 GB;
  live's set with `subject-hr` is about 7.2 GB. About 9.3 of 16 GB: no ceiling needed on this GPU today.
- **Live now makes its subject masks with `subject-hr`** (the memory plan prefers it when it fits) from the 1024 px
  the worker sends: about 1 s slower than BiRefNet lite + ViTMatte, for no gain until the worker sends 2048
  (decision 6). Taking it off live until then is `./install --yes --add-on
  depth-da3,matte-vitmatte,subject-small` in the live install's folder.
- **Fixed on the way:** the installer stopped at the first add-on, the lab's recipes now leaving their references
  beside the graph (kept in `<install>/addons/references/`, tested); `tonality-ml check` said to delete sound kernels
  when only a precision limit failed (each finding has its own sentence now).

Still open from before the brief (the owner's doc, "Left undone from before the brief"): the processing note names
the model from the add-ons installed, not the one the memory plan ran; the parity test and `onnxfix` tests aren't
in the periodic check; Depth Anything 3's metric depth is unused (lens blur and haze in metres, a 3:2 input, the
owner's A/B); matting step 3 (depth snapped to the matte); CorridorKey 2.0 answered in chat only (not an option:
green-screen video, PyTorch only, CC BY-NC-SA).

## Tonalité 0.1.1 (2026-12-02)

The owner asked for the repository to be renamed `tonality-editor`, a first styled landing page, the open pull
requests merged in order, and 0.1.1 released once all was merged and clean.

- **Merged into `ux-build`, in order:** #24, #25, #27, #28, #29 (the section below). Each merged cleanly; the result
  is the tree `install/beelink` already ran. #28 was checked to take the GPU path on a discrete GPU (the release
  check's log: `GPU ready (discrete GPU NVIDIA RTX A4000)`), which its own test could not.
- **Then, on `install-plan`, into `main` with `ux-build`:** the repository's new name where code names it (the
  installer's registry, its test, the crate's `repository`; images are published as
  `ghcr.io/leosavard/tonality-editor`, since the image workflow names them after the repository; v0.1.0 stays under
  the old name); a README with a banner in the style guide's tokens (`docs/readme/banner.svg`, no photographs);
  the full build's tests, which did not compile since Uploads became a module (ce175a4); two unused dependencies
  the newest Clippy refuses; four smoke tests brought to "masks on request"; the version.
- **Release check on the merged result (RTX A4000):** every gate passes (fmt, Clippy core/full/ml and newest Rust,
  tests core/full/ml/software renderer, web check and tests, licences), the installer test, parity, the crawl and
  all smoke cases but two, the two waiting on the owner below ("Waiting on the owner (both colour, so not
  changed)"): `local` (Clarity's strength; decided and calibrated 2026-12-21) and `raw-parity` (a DNG's embedded profile in the browser). `defringe`
  failed once in the long run and passed alone, before and after the merges: a timing flake, not fixed.
- **A question for the owner, found on the way:** Focus peaking's eye ratings and its Subject toggle need the masks,
  which since "masks on request" come only after "ML-assisted masks". Pressing Focus peaking alone shows no eyes.
  Should Focus peaking ask the models itself, as Depth's button does?

## The first install on an AMD iGPU (2026-12-02), branch `install/beelink`

The owner installed the full build on a headless mini PC (AMD Ryzen, Radeon iGPU, Fedora Server, rootless Podman,
reached through `tailscale serve`), with uploads and no Immich. Four problems surfaced; each has a pull request
against `ux-build`, and `install/beelink` is `ux-build` with all four merged: what that server runs.

- **#24, formats by content.** An iPhone saved a NEF as `IMG_3888.jpeg`. Chosen by extension, it was read as a
  developed JPEG and its metadata (no white balance) cached under its SHA-1; the same bytes uploaded again as
  `_D5N5776.NEF` were then developed green. The first bytes now decide; `META_REVISION` 5 re-reads the cache.
- **#25, CUBECL_* variables.** `keep_tuning_in` replaced CubeCL's configuration and every `CUBECL_*` variable with
  it; they apply again. That is what made the masks' failure visible (PORTABILITY.md, "Measured (2026-12-02)").
- **#27, uploads under two names.** The editing folder's list was keyed by asset key; two files with the same
  bytes threw `each_key_duplicate` and the whole "From this device" section, import button included, vanished.
- **#28, model masks on any machine.** On the iGPU one BiRefNet convolution outlasts amdgpu's 10 s watchdog and the
  GPU is reset (the renderer's work with it); on lavapipe Mesa 25 segfaults. `tonality-ml` now runs on a discrete
  GPU or else on the CPU (burn Flex), and a crash pins it to the CPU (`<cache>/ml/gpu-failed`). About 40 s for all
  seven masks on that CPU. #26 (masks off on a software renderer) is closed, superseded.

On that server: the renderer on the iGPU (`gpu=dri`, a NEF's first proxy 1.0 s against 3.5 s on lavapipe), the
masks on the CPU. Rootless Podman needs `dev/podman` first on the `PATH` (INSTALL.md, "Rootless Podman").

Left open, found on the way:
- `DELETE /api/intake/folder/{key}` names a photo by asset key, so with the same bytes under two names it can't say
  which file goes. Remove by the file (`at`) instead.
- The browser's `developOnDevice` (`web/src/lib/local/develop.ts`) still tells a RAW by its extension; a RAW
  called `.jpeg` falls back to the server, which is now right, but the browser could sniff as the server does.
- That D5 NEF shows no lens in Tonalité, though ExifTool reads `LensID: AF Micro-Nikkor 60mm f/2.8D` (a screw-drive
  lens with a CPU chip); LibRaw's lens field is empty for it, so no lens correction is offered. Not looked into.
- #28 is untested on a discrete GPU (still the GPU path, unchanged) and on Windows, whose default watchdog (TDR,
  2 s) is shorter than Linux's; the crash fallback covers a GPU that fails anyway.
- The installer can't tell Podman from Docker: `--set user=0:0` has to be given by hand there.

## Uploads, their own module (2026-12-02), branch `ux-build`

The owner is installing a server on a small headless machine with uploads and no Immich. Uploads were part of the
module `immich` (8c); they are now the module **`intake`** ("Uploads"), which `immich` turns on: `/api/intake`
(`?to=folder`; `?to=immich` only with `immich`), the editing folder and its list (`intake.rs`), the storage template.
The pick page and the share target moved to `picks.rs` and stay `immich`'s. `intake_limit = 0` is no limit, and the
folder's listing keeps each file's key by size and time, so a large folder isn't hashed again on every listing.
`./install` asks, with the module, which photo folder takes uploads and how many photos it holds (proposing 100; 0:
none), marks that root, and keeps it writable among read-only folders. Checked by `dev/test-install` (67) and the
release check's new profile `uploads` (`TONALITY_FEATURES=intake`, `web/scripts/intake-smoke.mjs`). Live needs
`--set intake_folder=-` once on its next `--yes` install (a new question).

## Add-ons: one program, DA3 and ViTMatte (2026-12-01), branch `ux-build`

Models Tonalité can't redistribute come in as add-ons a server builds for itself (addons/README.md). Each recipe now
only exports its model to ONNX; `addons/Dockerfile` compiles one `tonality-ml` with every add-on chosen, stamped with
their ids, the version and the converter; the worker runs it in the stock one's place (`models::add_on_program`).
Two exist: `depth-da3` (Depth Anything 3 Metric-Large) and `matte-vitmatte` (the subject mask's edge refined by
ViTMatte in a 20 px band around BiRefNet's edge, in f32 on the f16 device: f16 drifted by up to 0.07 on soft edges).
On three local photos ViTMatte changed 0.7–2.7 % of pixels: a bench's slats resolved, a rock's edge more natural,
and the out-of-focus edges of a child's arms and the table soft where BiRefNet cut them hard. Waiting on the owner:
whether that reads better in edits, on live (both add-ons there); the band width (`BAND` in `crates/ml/src/lib.rs`)
is the knob if not. The warm-up (`ml::warm_in_background`) runs every model once when the program or weights change.
Next: BiRefNet HR (2048²) as an add-on, if its export fits in memory with the low-memory exporter.

Later the same night (2026-12-01, the owner on live): the models now run only when asked — "ML-assisted masks" in
Masks, "ML-assisted depth" in Depth, or an edit that already has a layer on a model's mask or depth effects; a brush
or a gradient never starts them (checked by `web/scripts/masks-on-request.mjs`). Only the masks a photo has are
offered (`present`, 0.2 % of it at least half selected), and the panel credits the models behind each
(`Ml::made_by`, `madeBy` in the mask set; the add-ons are in the masks' cache key). The photo's processing note names
the model and step with its seconds (`/api/activity`). A cold start of the add-ons' program is ~30 s, 13 s of it
ViTMatte compiling its f32 kernels in every new process; the warm-up now runs it too. BiRefNet HR converts (dynamo
exporter at 45 GB, Min/Max → Clip and constant biases folded) and runs in 2.2 s at 2048², but in f16 its alpha is off
(mean 0.067, correlation 0.92) and f32 didn't fit in 16 GB: parked.

## The style guide (2026-12-01), branch `ux-build`

The owner asked for a strong style guide so the look stops drifting between updates, and for the phone's photo to
come first. **[STYLE.md](STYLE.md)** is it: the A/B pages' neutral mid-grey palette and squircles, one control height
(36 px drawn, answering to 44 on touch; 32 with a mouse), one slider-row height (56 / 44), tokens in
`web/src/routes/layout.css`, and `web/scripts/style.test.mjs` failing on a raw size, a pill or a hex colour in a
component. Built with it: the photo's buttons in one column down its right edge; "the photo alone" (four-corner
button, or F) hides everything on it and the tools, with no clip warnings; the loupe a square in the top-left with one
scale button; the tool strip scrolls and fades where groups are hidden; the tone pad's fields beside it on a phone;
the sheet at 30 % by default. Checked with `web/scripts/phone-shots.mjs` (upright, on its side, desktop) and the
crawler: no phone control under 24 px, 2 under 44 on most screens, the photo 57 % of the screen. Waiting on the
owner: a look on the phone itself; whether to mark where the loupe looks with a ring on the photo.

## The rendering pipeline, being built (2026-11-30), branch `ux-build`

The owner's goal: replicate a camera's rendering 1:1 when wanted, go well past it (dramatic or subdued) otherwise,
film-simulation-like looks made in-house, no maker profiles inside Tonalité. The study behind it is
`docs/research/{camera-colour-fit,camera-rendering-model,rendering-pipeline}.md` (the `tonality-camfit` tool, run on
the owner's whole library; its records stay on this machine's scratch drive) and the Claude Doc "A unified rendering pipeline
for Tonalité". The plan is nine stages in three bands (scene, look, display).

Owner's decisions (2026-11-30): colour independent of contrast **stays in the tone pad** (X, Y); the perceptual
space is **CAM16 J, M, h** (blind A/B: preferred 10 to 4, 8 to 1 where bright colours bleach); the Pi is not a
priority.

Built, each with Rust reference, GPU test and parity case (all 43 cases pass in Chromium on the GPU and SwiftShader):

| Stage | What | Commit |
|---|---|---|
| 2 | A never-edited Fujifilm DR200/DR400 photo opens at the camera's brightness (`tonality_raw::intent`, shown as Exposure) | `333cb49` |
| — | J, M, h: `tonality_color::jmh`, `shaders/common/jmh.wgsl` (constants checked by a test) | `3c9b408` |
| 8 | The pad's Y takes bright colours to white in J, M, h (edits with Y > 0 render a little differently) | `3c9b408` |
| 9 | `Tone::gamut_map`: colour beyond the display compressed at constant J and h; the Out-of-gamut colour slider under the pad (0 = Clip, today's rendering) | `d8398a0`, `59551dd` |
| 4–5 | The look stage before the tones: `Mixer::scene` (a photo's mixer first moved from nothing acts on the scene in J, M, h; older edits keep theirs), Vibrance, Primaries (one white-keeping 3×3 folded into the camera's matrix) | `02b3589`, `8aa0fab` |

| — | Match the camera also sets the pad's X and Y, the mixer's bands on the scene, Vibrance and Out-of-gamut colour; better than before on 8 of 8 photos (`docs/research/match-camera.md`) | `4671b4f` |
| 7–9 | **A new photo's start** (owner's blind A/B, C won 8 to 3 against the rendering before): `PROCESS_VERSION` 12 puts a RAW's Blacks/Whites 0 on the cameras' points (−5.8 / +4.65 stops), the pad at X 50, Y 25, Out-of-gamut colour 100. Edits keep the version they were saved under, so older ones keep their look (DESIGN.md, "Process version") | this branch |

Grading stays after the tones, as planned. Open: an "update to the current version" action for an old edit (today
only Reset gets there); whether bright scenes want the old curve (the owner preferred it on both bright photos).
The live install runs on the GPU again since the reboot; rebuild it with `./install --yes --build` in its folder.

## Integration plan, part 3: the installer (2026-11-15)

[INTEGRATION-PLAN-3.md](INTEGRATION-PLAN-3.md). Steps A–D are built, on branch `install-plan` (#22), one commit
each. The owner answered 2026-11-16: publish a full image that can be pulled (D, done); `./deploy/installed/` is
the default; start E once the core has the full build's features — it does not yet (below).

- **A, `deploy/options.toml`:** the seven modules and two build switches (`heif`, alone and off; `browser-raw`,
  on, asked only in the checklist). `crates/api/tests/install_options.rs` fails when the file and the `full`
  feature disagree, when an option's `requires` is not what its feature turns on, when `MODULES` (in the full
  build) or docs/MODULES.md's "Modules present" names other modules, when a switch's argument is not the
  Dockerfile's, or when a line leaves the plain form the installer's awk reads.
- **B, `tonality stock import [--state DIR | --config FILE] FILE|FOLDER…`** (film build): the api's check and store
  are one function, `stocks::store`; a refusal is the api's sentence; exit 1 if any file was refused. Also new:
  `tonality modules`, the build's modules one per line, which the installer asks when sign-in stands in front of
  `/api/capabilities`.
- **D, the full image:** the image workflow publishes `:<tag>-full` and `:full` (target `ml`, `FEATURES=full`,
  no HEIF) beside the core, which now names its target: without one it built the Dockerfile's last stage, `ml`,
  so the core image carried `tonality-ml` and the models. `./install` pulls when the clone is at the release tag
  and the choices are exactly one image's; otherwise, with `--build`, or when the pull fails, it builds. Not run:
  the workflow itself (it runs on a tag push).
- **C, `./install`:** as the plan describes; `dev/test-install` (in CI, job `install`) runs it against a stand-in
  for `docker` and checks the plan's eight points and `--back`, 35 checks. INSTALL.md section 2 is the installer.

**Adapted, and why:**

- **Image tags are per install: `tonality:installed-<project>` and `tonality:previous-<project>`**, not the plan's
  `tonality:installed`/`tonality:previous`. Two installs on one machine (step C's own check) would otherwise retag
  each other's image, and this machine already has a `tonality:previous` from the original project, which the
  plan's name would have overwritten. The compose file names the `installed-` tag; `sidecar:<version>-<hash>`
  is the build itself.
- **The stocks are imported before the start, not after:** the api hands the worker its stored stocks when it
  starts, so a stock imported into a running install would not reach exports until a restart. Every run
  recreates the container (`up -d --force-recreate`).
- **"Everything" builds `FEATURES=full`**, and step A's test is what makes `full` every option; a checklist
  builds the list of its features. Without the models the target is `runtime` (the Dockerfile's last stage is
  `ml`, so no `--target` would have built the models).
- **Questions the plan did not list:** whether the photo folders are mounted read-only (step E needs it), the
  address to listen on (127.0.0.1 by default), Immich's Docker network, and, per folder, the path Immich's own
  container sees it at (`immich_prefix`). With `--config`, the host folder each root's `mount` comes from, and
  the host file for its `admin_api_key_file`.
- **`--set KEY=VALUE`** answers any question ahead, beside the plan's `--yes`/`--all`/`--core`/`--modules`/
  `--print`: without a terminal an unanswered question fails, naming it, rather than taking a default. On a
  later run, any of these flags means "keep, with these changes", without the Enter/e prompt.
- **A project name that another compose file already uses is refused** (`docker compose ls`): its volumes would
  be shared. `tonality` is production's here.
- **`security_opt: label=disable`** in the compose file, as production has: on SELinux the photo folders would
  otherwise have to be relabelled, which is a write to them.

**Tested:**

- Gates: fmt; clippy `-D warnings` and `cargo test --workspace` (core and full); `dev/test-install` 35/35, with
  the real `docker compose config` on the compose files it writes.
- **The real run, both on this machine (RTX A4000), over a copy of two photos** (`testdata/cache/library/install/`).
  Each install's directory is `testdata/cache/install/{core,all}/`.
  - *Core*: project `sidecar-core-install-core`, port 18480; built and started in 5 min 36 s; the server
    reports no modules.
  - *Everything, HEIC on*: project `sidecar-core-install-all`, port 18481, 12 min 32 s. The four black and white
    stocks were imported by `tonality stock import`, HP5 Plus among them, and the standards were mounted read-only
    from `~/.config/sidecar/standards/`. The server reports all seven modules, the models are installed and
    `heif-dec` is in the image.
  - `editor-smoke.mjs` exits 0 on both (WebGPU). Screenshots: `testdata/cache/shots/install-{core,all}.png`; the
    full one shows Proof and Colour film, which the core's lacks.
  - Both are still running; `docker compose -f testdata/cache/install/<x>/compose.yaml down` stops one (add `-v`
    to drop its volumes).
- **Not tested:** `--back` and a second build against real Docker (the stand-in covers both); Intel/AMD through
  `/dev/dri`; an install with Immich (address, key, network, `immich_prefix`); a `--config` install started for
  real (only `--print` with a copy of production's file, which mounted its three roots as expected); the macOS
  shell (the script needs bash 4 and GNU `stat`).

## The UX plan, built (2026-11-19), branch `ux-build`

The owner asked to build [UX-PLAN.md](UX-PLAN.md) whole and run the release check after; the colour questions wait.
Built: every step but B6 (three people, on their phones). What each step is now, what changed from the plan, and
the measures before and after: UX-PLAN.md, "Built". The last release check: 73 passed, 2 failed (the two colour
questions below). The code map is ARCHITECTURE.md's (`lib/editor`, `lib/tools`, `lib/surfaces`, `lib/ui/kit`,
`lib/glossary`).

**Waiting on the owner:** the More folds (a proposal: Texture, Clarity, Dehaze; the sharpening radius; Aspect;
Defringe; interlayer effects and halation); a look on the phone itself; B6; and the two colour questions below.

## Release check (2026-11-18), branch `release-check`

The owner asked for a regression suite that tests every feature locally before a major release.
**`./dev/release-check`** (ARCHITECTURE.md, "Before a major release"): CI's gates and more, parity on the GPU and
on SwiftShader, the installer test, all 44 smoke cases against nine fresh server profiles, and the crawler, with one
report in `testdata/release-check/<time>/report.md`. `npm test` now fails when a test script or a module has no
case in `dev/release/smoke.tsv`. A complete run takes about 45 minutes here (RTX A4000), plus ~8 minutes the first
time to build the browser's LibRaw.

**Last complete run (20261118-230818, at `cbc5a53`): 71 passed, 3 failed**; `presets` was a timing race in the
test, since fixed (three runs out of three pass). Found and fixed on the way:

- **A regression: a RAW imported on a phone was never developed on the phone** (`importPhoto` lost its
  `keepOriginal` in the core refactor, eafa43f): every photo went to the server, silently. Fixed; `raw-parity`
  now matches the server exactly on NEF, RAF and CR2.
- Out-of-date tests: `detail-smoke` (Detail is a tab of Processing on a phone), `preview-check` (a CR2's
  multi-picture preview), `presets-smoke` (a fixed sleep).
- `cargo deny` had never run locally (wrong argument order); it passes.

**Waiting on the owner (both colour, so not changed):**

1. **Clarity's strength: decided, calibrated to the common range, 2026-12-21** (the section of that date, above).
   `local-smoke` measured 5 % at +80 on `hilite-d5-sky-8pc.NEF` with the old Clarity; the new one, 24 %.
2. **A DNG's embedded camera profile isn't read by the browser's decode.** `xtrans-blown.dng` develops on a phone
   without the "Adobe Standard" profile the server applies, so its colours differ from the server's. The original
   project's browser decode didn't read it either: a gap, not a regression. A change here is a change to
   `crates/engine/src/ingest.rs`'s pair too. **Closed 2026-12-25**: the colour wasm reads it with the server's own
   parser (`tonality_color::dng`), and `raw-parity` passes on the file. The ingest was not involved: the profile is
   part of the colour model, and the editor had drawn the file with the server's model all along.

## Usability round (2026-11-16)

The owner signed in on step E's install, saw the read-only notice (as designed: the libraries are mounted
read-only beside production; the notice's advice is wrong for that case, P1 in the review), and asked for Black and
white and Film to be merged and for an overall look at the logic and UI/UX with a crawler. Done:

- **One section, "Black & white and film"** (commit "Editor: Black & white and Film are one section").
- **`web/scripts/crawl.mjs`**: pages, photos, every control, undo bursts, four browsers at once; usability checks
  per screen. Usage in its header; reports in `testdata/cache/crawl/`.
- **`/api/stocks` took 1.2 s and stalled other requests** under load: fixed (read, not re-checked; off the runtime).
- **[UX-REVIEW.md](UX-REVIEW.md)**: findings by priority with proposals. Waiting on the owner: which to build, in
  particular the save model (automatic, or Save with a "not saved" status) and a Basic view.
- **[UX-PLAN.md](UX-PLAN.md)** (2026-11-18): the review judged for 70 % phone / 30 % desktop use. The owner
  decided: precise terms stay, with a glossary and its formulas; the website is rebuilt modular, as the core is
  (Part A). Owner answered every decision 2026-11-18.

## Production (since 2026-11-19)

Production is an install of this repository made with `./install`, with every module and the add-ons in use. Where
it runs, its address and how to go back are in this machine's notes, which are not in git (`CLAUDE.local.md`). How
it got there, and what was learnt on the way:

- **2026-12-26, a build that didn't start:** the deploy of pull request #79 (the proxy's validator) restarted in a loop
  for about twenty minutes: wgpu refused `ingest/resample.wgsl`, a shader without a sampler against a pipeline that
  still bound one. The shader was #78's, not yet landed: `dev/release-check`'s `browser-libraw` step had built #78's
  branch with the same BuildKit cache mount for `/src/target` as the install, and Cargo, which tells a crate is fresh
  by its files' times, kept that branch's `tonality-shaders` in a build of `main` whose files were older. Touching
  the files and building again changed nothing (BuildKit's layers are keyed by content, not times), so production
  was rolled back to the previous image, by hand. The landing script had merged #79 although the health check had
  failed. **Fixed:** each checkout builds into a target of its own (`TARGET_CACHE`, pull request #80; the dev image
  too, #87), and a landing merges only after the deployed server answers healthy.
- **2026-11-21, after the rename:** production moved to a `tonality` install. Its state volume is a copy of the
  previous one, with the same secret key, so no one was signed out. **Found on the way:** the copied configuration
  named `web_root = "/usr/share/sidecar/web"`, which the renamed image doesn't have, so the API answered but the
  pages were 404 for about five minutes, until the path was fixed. The server now falls back to
  `/usr/share/tonality/…` for an old path that is missing (`renamed_path`), and a switch is checked on the page
  itself, not only on `/api/health`.
- **2026-11-19, the core takes over** from the original project's build, at the owner's request, with the libraries
  writable as before. Production's state was converted, in a copy, to the core's layout (each `assets/*.json`'s
  `users` → `access/`, `immichAssetId` → `immich-assets/`; `users/` → `desk/`), keeping the secret key and the
  sessions. The old stack was stopped, not removed, and both of production's volumes were backed up first. An edit
  saved by the new build is process version 11, which the old build opens read-only. **Found on the way:** the
  installer wrote `0.0.0.0:` for "every address", which Docker binds on IPv4 only; the first swap gave the public
  site a 502 and was rolled back within minutes. It now writes no address (both families), and `dev/test-install`
  checks it.

## Step E: the owner's install, beside production (2026-11-16)

Before the switch, an install of everything (HEIC on) ran beside production, on its own port and state, with the
libraries mounted **read-only** and a copy of production's `tonality.toml` (`worker_url` removed, `secure_cookies`
moved under `[immich]`).

- **Checked:** the server reported all seven modules; it reached production's Immich (a wrong key is refused); the
  sign-in page showed. Production's containers, volumes and Immich were not touched.
- **Published on loopback only:** with `secure_cookies = true`, a browser keeps the session cookie only over HTTPS
  or on localhost. From another device: `ssh -L <port>:127.0.0.1:<port> <server>`, then `http://localhost:<port>`
  (WebGPU works there too).
- **Read-only, checked on a copy first:** an edit shows "Tonalité can't write in this photo's folder, so edits here
  can't be saved. Give the account Tonalité runs as write access to it." and nothing is written.
- **Not done, on purpose:** no export to Immich and no import into Immich; both would write to the real library.
- Upgraded to the UX build on 2026-11-19 with `./install --yes --build`, every answer kept.

**GitHub Actions minutes ran out on 2026-11-16, until 2026-12-01.** Until then every check runs locally and
commits stay local, pushed in bulk afterwards. The image workflow dispatched on `install-plan` (run 43927692656)
had published the core image (`:install-plan`) and was building the full one when the minutes ran out; whether
`:install-plan-full` was published is to be checked. A pull needed `docker login ghcr.io` (the repository was
private then); this machine was not logged in.

Found on the way: `./install --config` with the configuration in the install folder deleted it (fixed, tested).
Real runs of the installer since step C: a second run that keeps the answers with one change (`--set read_only=1`,
4 min 53 s, the image before kept as `previous`), and `--back` twice, each restoring the image and the files.

## Parity with the full build, before step E (2026-11-16)

The owner's condition for starting step E: the same features in both. Not met on 2026-11-16 morning; the owner
then asked for the three differences below to be brought back (2026-11-16), and **they are** (commit "Sign-in: the
folders a person may browse, export jobs, moves_files"): `signin::browsable_folder` through `person::folder` and
`person::may_open_paths`, `[server] allow_path_open` and `Root::moves_files` (module `immich`), and `Job::person`.
Tested: unit tests for each; `signin-smoke.mjs` 16/16 (it now opens its photo from its folder, and checks that
`/open?path=` is refused with sign-in), `immich-source-smoke.mjs` 14/14, `immich-intake-smoke.mjs` all checks.

**What "the full build" is.** Production runs `sidecar:local`, built 2026-11-09 from `light-model` at 57cc893;
the original's `origin/main` (4eba68d) is that and two research notes. Of the original's 50 other branches, all
but three landed in its `main` (95–100 % of their added code lines are there; the rest is code refactored
since): `clip-histogram` (15 %, superseded here by the clip-level fix), `local-sign-in` (4 %, local accounts,
never merged) and `clarity` (89 %). None is in production.

**Compared, beyond phase 9's file inventory:** the HTTP routes of the api and the worker, every field of the edit
format, every Svelte component and page, `tonality-dev`'s commands, the configuration's keys and the environment
variables read.

**Diverging, and not decided** (as found; all three since brought back):

1. **Which folders a signed-in person may browse and open (module `immich`).** In the full build, with Immich
   configured, a folder Immich holds (`immich_prefix`) is not browsable; a `per_user` folder is narrowed to the
   person's own subfolder (`mount_for`); and `/open?path=` is refused unless `allow_path_open` (production: off).
   In the core none of the three exists: `/api/folders` lists every root, `/api/folders/{root}/list` and
   `/open?path=` reach any file under any root, and opening a file admits it for that person. With production's
   configuration, any signed-in Immich account could browse and edit every account's originals in Immich's
   internal library. **This blocks the migration.**
2. **Export jobs are not tied to who started them.** The full build answers `/api/exports/{id}` and its events
   and file only to the person who started the job; the core answers anyone signed in who has the id (128 random
   bits, so it must leak first).
3. **Asking Immich to discover a new sidecar.** The full build asks only for roots marked `moves_files` (production:
   the internal library); the core asks for every root Immich holds (production's external library too), which
   starts Immich's sidecar discovery job there as well. `moves_files` is ignored.

**Diverging by the owner's decisions** (no action): the process-version migrations and the nine per-edit
pins that served them (`baselineEv`, `highlightBlend`, `highlightBleach`, `highlightReachEv`, `whiteZeroEv`,
`shoulderOrder`, `perPixelLight`, `gamutAp1`, `noiseModel`), whence the ten brighter RAW edits; clipped
highlights keep their colour instead of `highlightBleach`'s neutral; the phone app (production does not serve
it: no `mobile` directory in `sidecar:local`); named stocks as code (now files: four to import); the research
commands; the unused readers, with `TONALITY_HEIF_AUX_DECODER`; `/api/film/stocks` renamed `/api/stocks`; the
keys `mobile_root`, `allow_path_open` (see 1), `moves_files` (see 3) and `server.secure_cookies` (now under
`[immich]`); two processes (`api`, `worker`) become one (`serve`).

**The same:** every other route, every other edit field, every component and page (the core has 17 more, its
modules' own), the editor's sections, presets, Recent, settings, copies and picks per person, and the 34 edited
photos (phase 9).

## Integration plan, part 2: where it stands (2026-11-14)

Merged: H (#10), 5a (#11), and the dependency gate (#12: an edit missing a module, stock or LUT is not rendered).
The session's permission settings refuse `gh pr merge`, so each phase waits for the owner:

| Phase | Branch | Pull request | State |
|---|---|---|---|
| 5b Stocks as data, developers | `module-film-stocks` | #13 | **STOP: the owner looks at the format** |
| 6 Model masks | `module-masks` | #14, contains #13 | waiting |
| 8a Immich sign-in | `module-immich-signin` | #15, contains #14 | waiting |
| 8b Immich as a source | `module-immich-source` | #16, contains #15 | waiting |

All four target `main`, and each branch carries the ones before it with their conflicts resolved (5b and 6
conflicted in ten files; both now hand the packer what they provide through `Provided`). Merge them in order, or
merge a later one alone and it lands everything before it. All four are merged (2026-11-14). 8c (sharing, picks,
importing) is `module-immich-intake`: the owner's call (2026-11-14) was that `crates/template` stays, since it is
how files from Immich and their sidecars are put in Immich's standard directory; what stayed out is the earlier
attempts, not that. Still to do: 5c (decided 2026-11-14: the stock format is accepted; a short spectrum is zero
where the sheet has no data — "zero stays zero" — and using only what a sheet covers waits on a measurement),
5d, 7 (depth), 9 (audit), 10 (STOP) — 5c, 5d and 7 are since built (below).

**5c, colour film (`module-film-colour`).** Black and white → Colour film turns on film rendering from a RAW:
per-channel curves with interlayer effects and halation, or a colour reversal stock imported as a file, under the
scene's light; Grain → Dye layers grains each layer on its own. All of it is the `film` module's: the core's
`MonoSection` takes the two controls as snippets and knows nothing of them. A colour stock renders only where
the operator has configured the two standards (`TONALITY_STATUS_A`, `TONALITY_ISO_DAYLIGHT`; STOCKS.md); elsewhere
an edit naming one is not shown, the panel offers to edit without it, and the section says why.

- **Tested:** parity 39/39 (new: `film`, `film-layers`, `film-halation`, `grain-film`, `grain-film-layers`,
  `slide-synthetic`, `slide-synthetic-mixed`; largest mean ΔE 0.0019); `film-smoke.mjs` with stand-in standards
  17/17 and without 15/15, on `IMG_1768.CR2` (`testdata/cache/shots/phase5c-{film,stock,stock-unmeasured}.png`).
- **Not tested:** a real stock through the real standards (the smoke uses the synthetic stock and stand-ins, which
  render no real slide); an export through a colour stock end to end (the worker's preview is checked).
- **With a stock,** Halation and Interlayer effects are not offered (the stock's chain is its sheet's), and a
  scene's light the build doesn't know renders the per-channel curves.
- **Measured for the owner's question C** (use only what a sheet covers?), with `tonality-dev stock ends` on the
  Provia 100F file through the stand-in standards, 124 colours, ΔE2000 against filling the ends with nothing:
  - *Sensitivities (400–700 nm on the sheet).* Red and green: nothing in the missing ends. Blue: holding its last
    value adds 2.3 % to its response in D65 (0.03 stop; 1.6 % in tungsten), following its last slope 0.3 %.
    Rendered: holding moves colours by 0.29 mean, 3.0 at p99, 4.6 at most; the slope by 0.03 mean, 0.42 at most.
  - *Dyes (388–719 nm).* The missing ends carry 0.04 % of the light table's X, 0.01 % of Y, 0.02 % of Z. Holding
    or following the slope moves colours by 0.09 mean, 1.05 at p99, about 1.2 at most (near-blacks), and the two
    agree; reading the dyes as zero there is the physically wrong one, since a dye does not stop absorbing.
  - *Recommended:* sensitivities as the sheet shows them and nothing past it; dyes held at their last value.
    Open: the blue trace reaches 390 nm although the file says the graph covers 400–700 nm; if the sheet's axis
    really starts at 390, the file should say so and most of the blue question goes away.

**The stock format, for the owner** ([STOCKS.md](STOCKS.md) has it field by field, with how to read a sheet):

- A versioned JSON file per stock. It holds:
  - the stock's identity and the sheet it was read from;
  - for black and white, the spectral sensitivity sampled at 380–730 nm every 10 nm, with the wavelengths the
    graph covers, and the characteristic curve as the points read off it, with developer, development and ISO;
  - for colour, the same per layer, plus the three dyes.
- Nothing derived is stored. The app fits the curve (`fit.py`, ported).
- **Refused, not completed:**
  - an unknown version;
  - a spectrum whose graph doesn't cover 380–730 nm;
  - a curve that doesn't show its toe down to fog or stops before white;
  - points no toe, line and shoulder fit within 0.05 density.

  The refusal names the quantity and the range.
- Imported, listed, exported as imported and removed in Black and white → Stock. The repository ships none. An
  edit naming a stock the install lacks keeps it and renders as the panchromatic class, and the editor says so.

**Seen and measured:**

- **Import, export, render:** `stocks-smoke.mjs` 9/9, with the synthetic stock on `IMG_1768.CR2`. Import chooses
  the stock; the canvas and the worker's preview render it; export is byte-identical; a refusal names its quantity
  and range; removal leaves the edit naming a missing stock, and the editor says so.
- **Tri-X 400 against the full build**, same edit, both builds' `tonality-dev develop`: ΔE2000 mean 0.002, max 1.2
  on `cm_5639.NEF`, `hilite-d5-overcast-10pc.NEF` and `IMG_1768.CR2`. Sheet:
  `testdata/cache/ab-5b-trix400-sheet.jpg` (columns: core panchromatic class | core Tri-X 400 from its file |
  full build's Tri-X 400).
- **The dev install** (`./dev/serve`'s state) has Tri-X 400, Tri-X 320 and SFX 200 imported.
- **Screenshots:**
  - `testdata/cache/shots/phase5b-trix400-full.png`;
  - `phase5b-stock-missing.png`;
  - `phase5b-core-no-stocks.png` (the core build: no Stock or Developer controls).

**Gate, last run on `module-film-stocks`:**

- fmt; clippy `-D warnings` and `cargo test --workspace` on the core and on `full`;
- `cargo deny --all-features check licenses`;
- svelte-check 0/0, `npm run build`, `npm test` 3/3.
- **Parity 32/32 on the full build.** The five new cases (three developers, two with the synthetic stock) are at ΔE
  ≤ 0.0002 mean. Every earlier case's native render is byte-identical to `main` (5a) and to 5a's (5b): no fixture
  moved.
- **Smoke:** `editor-smoke.mjs` exits 0 on both builds after each phase. Also run: `history-delete-smoke.mjs` 10/10
  (full) and 9/9 (core), `negative-smoke.mjs` 5/5, `stocks-smoke.mjs` 9/9. Each ran on its own copy under
  `testdata/cache/library/smoke/`.

**Adapted, and why:**

- **History deletion takes copies in every build.** Copies live in the history struct whatever the build, so a
  build without `copies` removes a copy whose head is deleted.
- **The negative is its own stage module.** The full build put it inline in the develop entry shader; here it is
  `develop/negative.wgsl` (the convention). The worker runs the same entry file, so there is no "server twin".
- **The negative's controls are a new Colour → Film section.** The core had no Film section. 5c's controls join it.
- **Stock and developer controls sit in Black and white,** through a snippet the `film` module fills, as the plan
  preferred.
- **The adjacency map reuses `map_down.wgsl`.** The full build's `density_down.wgsl` was the same code.
- **Stocks reach the worker as LUTs do:** pushed on import and at start, cached by id.
- **An unknown film id now renders as the panchromatic class, not in colour.** That is the plan's "kept, rendered
  without it". The old rule rendered it in colour, with a test pinning it.
- **The fog points stay out of SFX 200's file.** The full build's `fit.py` prepended them; adding them would hold a
  value. Its fit differs a little from the full build's constant (fog 0.253 against 0.276).
- **The core's `tonality-dev ingest` left black and white's table out.** So does the full build's. Fixed here; the
  A/B used `develop` in both.

**Not tested, said plainly:**

- A real film negative scan.
- An export through a stock end to end: the worker's preview is checked, and it is the same code.
- The loupe with a developer's adjacency: the engine test checks a tile against the whole.
- HP5 Plus and Provia, refused (questions below).
- Colour stock files are only checked, not rendered (5c).

**Questions waiting on the owner:**

1. **The stock format.** Does it carry what you want, and in the form you want? 5c builds colour film on it.
2. **HP5 Plus is refused.** Its traced spectrogram covers 350–698 nm; its sensitivity is already 0 from about 660
   nm, inside the graph. Two options:
   - keep refusing;
   - allow "the trace has reached zero inside the graph and the graph goes on" to count as zero beyond the graph's
     end.

   Your rule decides. The same applies to Provia's 400–700 nm sensitivities and 388–719 nm dyes (5c). The sheets
   could not be fetched to re-read the graphs' axes (the maker's site answers a bot check), so the 698 nm is the
   tracer's column range through its ticks.
3. **Tri-X 320's speed point sits 0.76 stop under ISO 320.** That comes from the sheet film's curve in Kodak's
   F-4017. Worth knowing; no change made.
4. ~~A missing stock renders as the panchromatic class.~~ **Answered 2026-11-12:** an edit missing anything is
   not rendered at all; a grey panel offers to load it (with a help page) or to edit without it. Done in #12
   ("What an edit needs") and wired to stocks here.
5. ~~A negative renders in the core build too.~~ **Answered 2026-11-12:** it doesn't; in the core it is an edit
   needing the film module, so the same panel. Done in #12.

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
`cargo test --workspace` pass for the core and for `--features tonality/full,tonality-devtools/full`;
`cargo deny --all-features check licenses` ok; svelte-check 0/0; `npm run build`; `npm test` 3/3.
**Parity: 25 of 25 in the core build, 26 of 26 in the full one** (`look` ΔE 0).

**Smoke scripts run**, all on `testdata/cache/library/2026/10.October/2026-10-27/cm_5639.NEF`:
`editor-smoke.mjs` on both builds after each phase (exit 0); `lut-smoke.mjs` 7/7; `proof-smoke.mjs` 8/8 with
ghostscript's SWOP (`testdata/cache/icc/default_cmyk.icc`); `copies-smoke.mjs` 10/10. Merges have no smoke
script: `tonality-dev align` and `pano` were run on copies of the library's D3 panorama
(`testdata/cache/merge/pano/`, four frames). Screenshots of each module in the full build and of its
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

## State at the cut (2026-11-11)

What was verified when the core was cut. The latest checks are in the dated sections above.

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` and `cargo test --workspace` pass,
  on the GPU and on the software renderer (`TONALITY_GPU=none`).
- svelte-check: 0 errors; `npm run build` succeeds; `cargo deny --all-features check licenses` passes.
- Parity: 25 of 25 cases in the core build, 26 of 26 in the full one, within the gate (mean ΔE2000 ≤ 0.5, p99 ≤ 2).
- Renders match the original bit for bit on NEF, ARW and CR2 under four edits (`tonality-dev develop`, at the cut); since then the rendering
  moved on purpose: Highlights below 0 works by region, clipped highlights keep their colour (`PROCESS_VERSION` 11,
  `INGEST_GENERATION` 6), and the clip-level fix (one test file of 14 changes).
- Browser end-to-end, this round: `editor-smoke.mjs` (all 14 steps, WebGPU) against the single binary run on
  the host; `light-region-smoke.mjs`; `export-smoke.mjs` on a host without ExifTool. In the cut itself
  (commit d5886ca): editor smoke wide, narrow and `--fallback`; defringe, retouch, snapshots, presets, folders,
  fallback overlays and highlight-recovery smokes.

## How to work

```sh
# from this checkout: the core build, then the full build (every module; docs/MODULES.md)
./dev/run sh -c "cargo fmt --all --check && cargo clippy --workspace --exclude 'tonality-ml*' --all-targets -- -D warnings && cargo test --workspace --exclude 'tonality-ml*'"
./dev/run sh -c "cargo clippy --workspace --exclude 'tonality-ml*' --all-targets --features tonality/full,tonality-devtools/full -- -D warnings && cargo test --workspace --exclude 'tonality-ml*' --features tonality/full,tonality-devtools/full"
# tonality-ml (module `masks`) and the models' crates on their own: burn is slow to build and nothing else needs it
./dev/run sh -c "cargo clippy -p 'tonality-ml*' --all-targets -- -D warnings && cargo test -p 'tonality-ml*'"
./dev/run sh -c 'cargo deny --all-features check licenses'
./dev/run sh -c 'cd web && npm run -s generate && npx svelte-kit sync && npx svelte-check --tsconfig ./tsconfig.json --output machine && npm run -s build && npm test'
git status --short   # generate must leave nothing modified
# parity, on the full build (its cases include the core's):
# (the browser serves web/build, which copies the fixtures when it is built: build after making them)
./dev/run sh -c 'cargo run -q -p tonality-devtools --features full -- parity fixtures web/static/parity && cargo run -q -p tonality-devtools --features full -- parity native web/static/parity testdata/parity-out && cd web && npm run -s build && node scripts/parity-browser.mjs ../testdata/parity-out && cd .. && cargo run -q -p tonality-devtools --features full -- parity compare web/static/parity testdata/parity-out'
./dev/serve      # prints its port (first free from 8091); container tonality-serve-main
TONALITY_FEATURES=full ./dev/serve   # the same, with every module
TONALITY_DEV_EXTRA="--network host" ./dev/run sh -c "cd web && node scripts/editor-smoke.mjs http://127.0.0.1:<port> /src/testdata/cache/library/2026/10.October/2026-10-27/cm_5639.NEF"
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
TONALITY_DEV_EXTRA="--network host --name sidecar-core-immich-stub" ./dev/run node web/scripts/immich-stub.mjs 18283 &
TONALITY_STATE_DIR=/cache/core/state-signin-$(date +%s) TONALITY_CONFIG=testdata/cache/immich/stub.toml \
  TONALITY_FEATURES=full TONALITY_DEV_EXTRA="--add-host=host.docker.internal:host-gateway" ./dev/serve
```

with `testdata/cache/immich/stub.toml` holding `[immich] url = "http://host.docker.internal:18283"` and
`secure_cookies = false`. Then `signin-smoke.mjs <url> <photo>`.

For Immich as a source, the stub also takes a library folder — Alice's assets are the photos under its `alice/`, a
copy: `node web/scripts/immich-stub.mjs 18283 /src/testdata/cache/library/smoke/immich` — and the server
`testdata/cache/immich/source.toml`, which adds `admin_api_key_file` and a root `immich_prefix = "/data/library"`
mounted there, marked `moves_files = true` (the stand-in plays Immich's internal library, and only such a folder
asks Immich to discover a new sidecar). Then `immich-source-smoke.mjs <url> http://127.0.0.1:18283`.

For sharing, picks and importing: the stub over `/src/testdata/cache/library/smoke/immich-intake` (two different
photos both called `pair.NEF` under `alice/a` and `alice/b`), the server with `testdata/cache/immich/intake.toml`
(that root, and an editing folder: `intake = true`, `intake_limit = 2`, a `template`), and
`immich-intake-smoke.mjs <url> http://127.0.0.1:18283 /src/testdata/cache/intake-src` — a folder outside every
root holding `IMG_1768.CR2`, `d5test_3085.RAF` and `survey_5285.NEF`. `immich-source-smoke.mjs` expects its photo to
have no sidecar yet: remove the `.xmp` a previous run left in the copy before running it again.

## Waiting on the owner (colour and tone, since 2026-11-11)

Colour and tone are decided by eye. Newer questions are in the dated sections above.

1. **Keep detail** — decided 2026-11-11: it is part of Highlights (none at 0, all at −100, linear), and the
   slider is gone. DESIGN.md §7 "Light, by region".
2. **Clipped highlights turn flat grey** — decided 2026-11-11: "cannot ship". Fixed: the fade to neutral is
   removed and the ingest's fill gives a clip the colour of its bright rim plus source light. DESIGN.md §7
   "Clipped highlights keep their colour", with what it cannot do. Sheet sent to the owner:
   `testdata/cache/highlights-before-after.jpg` (before | after, at rest and at Highlights −100, six frames).
   **Accepted by the owner.** Two other fills are kept for comparison, `testdata/cache/fills/`:
   `common.fill8.wgsl` (near-clip measurements faded: yellow-green ring on `survey_5285.NEF`) and
   `common.fill9.wgsl` (no cap on the surrounding colour's share: a sky stays one saturated blue up to the sun).
3. **The clip-level fix** (commit 3d0edf5) changes how `survey_5285.NEF` renders: its blown sun is no longer
   magenta. Not answered yet. It is a bug fix (a channel saturating below the others went undetected), but it moves pixels on
   any body that saturates per channel. **Decided 2026-12-22: on for every edit, no switch.**

## Findings worth keeping

- **`tonality-dev develop` is not the server's path.** It decodes with LibRaw's own demosaic; the server uses the
  GPU ingest and the vkdt-derived highlight reconstruction. Use `tonality-dev ingest` for anything about
  highlights or decoding. (`develop` is also not repeatable on X-Trans files, in the original too.)
- **The magenta sun** (Nikon D7000): its greens saturate at 0.963 of declared, red and blue at 1.0; the clip
  level came from the single brightest sample, so stuck greens read as measured. Fixed with the histogram
  detector that was already in the code but used only by `tonality-dev levels` (the original's research notes
  D6/D7 had called for it).
- **Without ExifTool every export failed.** Now the export goes out without the camera metadata and the log
  says so once — necessary for the single binary on ordinary desktops.
- **A bug in the original worth porting back**: `web/src/lib/gpu/pack.ts` packed the defringe stream wrongly;
  fixed in the core during the cut.
- `testdata/cache/File152.cr2` is rejected by LibRaw ("Unsupported file format"); use
  `library/2019/03.March/2019-03-12/IMG_1768.CR2` for Canon.
- On lavapipe (no GPU) everything passes, about 5–14× slower than the RTX A4000 (PORTABILITY.md).

**5d, alternative processes (`module-film-processes`, on top of 5c).** Black and white → Print: silver gelatin
(the default), cyanotype or tintype, each in colours computed from a model of its materials (`process.rs`, as in
the full build; generic processes, so they stay in code). The stage sits after the grade and before the output
transform, three more fields on the develop uniform (592 bytes). An edit with a process needs the film module;
without it the process goes and the black and white stays. Tested: parity 41/41 (new: `cyanotype`, `tintype`,
ΔE 0), `process-smoke.mjs` 15/15 on `IMG_1768.CR2` (`testdata/cache/shots/phase5d-{cyanotype,tintype}.png`).
Not tested: an export through a process end to end (the worker's preview is checked).

With 5d the film module is whole: MODULES.md lists what is in every build and what is gated, and the repository
holds no named stock's data.

**7, depth effects (`module-depth`).** Lens blur and haze by distance (Processing → Depth, tap to focus), the
`depth` feature, which turns on `masks`: the effects read the depth mask and the photo's airlight. The core is
touched in three places. The edit gains `lensBlur` and `haze` (left out when off; an edit with either needs the
module and is not rendered without). The worker's `depth.rs` is always compiled, and without the feature its
functions pass the picture through, so the preview, the loupe's tiles and the export call it without a `cfg` of
their own. The editor's `developShown` calls `depthEffects()` where it set the lens pass's result as develop's
input; without the module that is what it still does, and the pass itself is made the first time an edit asks.
A section a version can hand another (`PICKS`) may now name its module, and History and the look tools list it
only in a build that has it. Tested: both gates, parity 41/41 (no new case: the full build has none; the engine's
tests hold the pass and its tiles), `depth-edges.mjs` 7/7 on `IMG_1768.CR2` against a `full` server — the blur and
the haze in the browser's canvas and in the worker's preview, which agree once the canvas's margins are counted
(blur: 54.8 % of the canvas, 76.0 % of the preview, the photo being 72 % of the canvas; captures in
`testdata/cache/shots/depth-edges-*`). On the core build the same photo's edit is refused (the incomplete-edit
panel names "Depth effects", the preview answers 409, *Edit without it* takes the haze out), there is no Depth
section, and `editor-smoke.mjs` exits 0. Not tested: an export or a loupe tile with a depth effect end to end on
a real photo (the engine's tile test and the worker's preview are), tap to focus in a browser, a phone's width,
and a server with the module but without the depth model (Depth is then left out, by the same rule as Detail
without a GPU).

**9, the audit (`audit`).** Every file of the full build's `origin/main` (4eba68d) that the core lacks (90), and
every shared file more than a few lines shorter here, sorted into back, deliberately gone, or missed.

*Back, under another name or place:* the web files of each module (`film.ts`, `gpu/depth.ts`, `intake.ts`,
`luts.ts`, `peaking.ts`, `proofs.ts`, `shared.ts`, the section components) are under `web/src/lib/modules/`;
`crates/raw/src/levels.rs` is `crates/color/src/levels.rs`; `density_down.wgsl` is `map_down.wgsl`;
`crates/api/src/{session,resolve}.rs` are `signin.rs` and `immich_source.rs`; `/api/film/stocks` is `/api/stocks`;
devtools' merge, parity and stock commands are files of their own; the editing folder's limit
(`folder-limit-smoke.mjs`) is checked by `immich-intake-smoke.mjs`; `slide-check.mjs` by `film-smoke.mjs`.
`detail.noise_model` (#61): the per-camera noise model is in the core and always on (`crates/engine/src/detail.rs`);
only the switch between it and the old transform is gone, which was a process-version switch.

*Missed, brought in this phase:*

- `/setup`, the page that walks a person through the iPhone shortcut sharing a photo from Immich to `/open`: it
  went with the single-person refactor. Back in module `immich` (`ShortcutSetup.svelte`, `routes/setup`), linked
  from the home page's "Open from Immich".
- `/open`'s error page: a failed open answered in plain text to a link the person followed. A page again.
- `slide-tone.mjs`'s check that Contrast and Blacks reach a colour stock (they once did nothing): two checks added
  to `film-smoke.mjs`.
- `mask-dump.mjs` (a mask beside its photo, for looking at), as it was.

*Deliberately gone* (docs/MODULES.md, "Modules left out", has each with where it lives in the full build):
process-version migrations and everything that served them (`adopt_current_rendering`, `tone_curve_lut`,
`highlight_weight`, `contrast_above_grey`, `highlight_bleach`, `baselineEv`, their tests, and
`rendering-update-smoke.mjs`); `mobile/`, `ios/` and the mobile root; named stocks as code; five research commands
of `tonality-dev`; the readers `heif_aux`, `gain_map`, `portrait_depth` (nothing in either build calls them);
the other deployment examples and the `-ml`/`-mobile` image jobs; research notes.

*The 34 edited photos.* Copies of each original and its sidecar (`testdata/cache/library/audit34`, a second copy
for the other build) rendered by the worker at each one's stored edit, in the deployed image (`sidecar:local`, run
as a separate pair of containers over the copy, with the real standards mounted read-only; production's containers,
state and libraries were only read) and in this branch's full build (with `hp5-plus` imported, the one stock the
edits name). The sheet: `testdata/cache/sheets/audit34/audit34-sheet.jpg`, each pair with its mean difference.

- All 34 render in both; none is refused, none comes out black, turned, cropped differently or without its masks
  (four use model masks, three film rendering, two black and white, one of them on HP5 Plus).
- **Ten RAW edits come out about a stop brighter** (10, 11, 16, 22, 23, 24, 25, 27, 28, 30; mean +26 to +58
  levels). They were saved before the baseline exposure existed (`baselineEv` 0 in the full build's reading of
  them, 1.15 for later edits) and the full build held them at the exposure they were made at. The core has no
  such field: it is the "old edits are not migrated" decision, seen on the owner's photos. Several have blown
  skies or skin where they did not (22, 25, 27, 28).
- Developed files (HEIC, JPEG) saved before the same change come out a little darker (−8 to −15 levels on 02,
  04, 05, 08, 09, 19).
- The rest differ by a few levels: today's tone curve.

## Integration plan, part 2: the report at its end (2026-11-15)

**Phases.** Merged: H (#10), 5a (#11), the dependency gate (#12), 5b (#13), 6 (#14), 8a (#15), 8b (#16). Open, CI
green, each stacked on the one before, waiting for the owner to merge in this order (this session cannot merge):
#17 (8c sharing, picks, importing), #18 (5c colour film), #19 (5d alternative processes), #20 (7 depth effects),
then the audit's pull request. Merging the last one alone lands them all. Phase 10 is not started.

**Gates, on `audit`:** `cargo fmt`, clippy with `-D warnings` and `cargo test --workspace` for the core and for
`full`, clippy on Rust 1.100 for both, `cargo deny check licenses`, `svelte-check`, `npm test`: all pass. Parity:
41 of 41 cases (run on `module-depth`; this phase changes no shader or packer).

**Smokes run in this phase:** `film-smoke.mjs … standards` on `smoke/film/IMG_1768.CR2` (19 checks, with the two
new ones); `/setup` at desktop and phone width; `immich-source-smoke.mjs` against the stand-in. Earlier phases' are
in their paragraphs above.

**Not tested, said plainly:** a real stock through the real standards in a smoke (the audit's sheet does render
the owner's HP5 Plus edit through them); an export through a stock, a process or a depth effect end to end (the
worker's preview is, and it is the same code); tap to focus in a browser; the depth section at phone width; the
depth module without the depth model; the shortcut itself on an iPhone; the 34 photos in a browser (the sheet is
the worker's rendering, which parity ties to the browser's); an image built with `FEATURES=full`.

**Is the switch (phase 10) ready?** The code is: every module production uses is back, and all 34 edits open and
render. Three things are not, and are the switch's own work:

1. No image of the full build has been built from this repository (`docker build --build-arg FEATURES=full
   --target ml`), and the image workflow publishes the core only.
2. The core is one process (`tonality serve`), production is two containers: it needs its own compose file. The
   deployed `tonality.toml` should load as it is (read against `config.rs`, not run): `server.secure_cookies` is now
   `[immich] secure_cookies` with the same default; `allow_path_open` and `moves_files` are gone and ignored.
3. Stocks are files now: the install needs `hp5-plus` imported (and any stock the owner wants) and the two
   standards configured, or that edit is not shown.

**Waiting on the owner, in one list:**

1. Merge #17, #18, #19, #20 and the audit, in order.
2. **The ten brighter RAW edits.** Keep the decision (reset each from its history, phase H), or allow one
   exception: read an edit that has no baseline as carrying −1.15 EV of exposure, once, on load. It is a
   migration, a small one; it is not built.
3. **Colour stocks whose sheet stops short (C, measured in 5c above):** recommended: sensitivities take only what
   the sheet shows (holding blue's last value adds 2.3 % response, 0.03 stop, ΔE mean 0.29, p99 3.0); dyes hold
   their last value (the ends carry at most 0.04 % of the light-table XYZ; ΔE mean 0.09, p99 1.05; zero would be
   physically wrong). Open: the blue trace reaches 390 nm though the file says 400–700. An A/B on two ports can
   follow, on images proposed first.
4. Tri-X 320's speed point sits 0.76 stop under ISO 320 (the sheet film's curve); no change made.
5. The research commands and the three unused readers stay out unless asked for.
6. Phase 10: say when to build the full image and run it beside production.

**Answered 2026-11-15:** 2 — brighter and darker edits are expected (the core's lightness controls have more
range); no migration. 4 — Tri-X 320 stays as its sheet has it. 6 — planned in `docs/INTEGRATION-PLAN-3.md`: an
installer that asks for the modules, builds the image and remembers the answers; HP5 Plus goes in under "zero stays
zero". Nothing of that plan is built yet.

## Testing colour film (module `film`)

`film-smoke.mjs <url> <a RAW> [standards|none]`, twice, each on a fresh state directory: once with the standards
configured, once without. The real standards are the operator's; for the mechanics, any two CSVs of the right
shape do (the ones used here are `testdata/cache/standins/{densitometer,light}.csv`, git-ignored, and render no
real slide):

```sh
TONALITY_STATE_DIR=/cache/core/state-film-$(date +%s) TONALITY_FEATURES=full \
  TONALITY_DEV_EXTRA="-e TONALITY_STATUS_A=/src/testdata/cache/standins/densitometer.csv -e TONALITY_ISO_DAYLIGHT=/src/testdata/cache/standins/light.csv" \
  ./dev/serve
TONALITY_DEV_EXTRA="--network host" ./dev/run node web/scripts/film-smoke.mjs http://127.0.0.1:<port> \
  /src/testdata/cache/library/smoke/film/IMG_1768.CR2 standards
```

and the same without the two `-e`, with `none`. The parity cases `slide-synthetic*` build their profile from
stand-ins inside `tonality-dev parity fixtures`, so they need no files.

## Next, in order

1. Done: the owner's decisions of 2026-12-22, every one landed by 2026-12-28 (edit values kept to their ranges,
   `MALLOC_ARENA_MAX=2`, the three bugs: #85; Upright and one decode for a ProRAW's before and after without WebGPU,
   and the Send footage command-line tool: #84; the phone's icon at H 1.98: #84, the server's sRGB icon unchanged),
   and pull requests #58 to #63 (reviewed and merged).
2. The owner's tries above ("To try, the owner"), and whatever they bring back.
3. Tiled full-resolution develop (PORTABILITY.md, step 1) — it is also what the browser-alone export needs.
4. Pipeline cache and a device-sized proxy (PORTABILITY.md, steps 2–3).
5. macOS and Windows binaries (`.github/workflows/binary.yml` builds Linux only).
6. The browser-alone local backend (SERVERLESS.md, "Suggested order").
7. Ratings, flags and keywords in the XMP, and a filtering grid (ROADMAP.md, 8).

## Documents

| | |
|---|---|
| README.md | What Tonalité is, how to install it, and who made what |
| INSTALL.md | The four ways to install, the installer's questions and options, the modules, what each way needs |
| SEND.md | Sending footage from a computer's Terminal: `tonality-send`, how to install and use it, why a shell script |
| ARCHITECTURE.md | Where things live; adding a develop control; the traps and testing pitfalls |
| DESIGN.md | The specification |
| STYLE.md | The rules every screen follows: tokens, states, components, the phone's layout |
| MODULES.md | The modules present, the add-ons, what stayed out, and the rules a module follows |
| ../addons/README.md | How add-ons are built, which model answers a task, and how to add a model |
| STOCKS.md | From a film datasheet to a stock file |
| ASSESSMENT.md | Tonalité against Lightroom, feature by feature and by method |
| ROADMAP.md | The longer view |
| CI.md | Where the checks run: dev/ci-checks, the owner's Beelink, GitHub's CI kept off |
| PORTABILITY.md | Rendering without NVIDIA: measured, done, and left to do |
| SERVERLESS.md | The single file, and the design for the browser alone |
| INTEGRATION-PLAN.md, -2, -3; UX-PLAN.md, UX-REVIEW.md | Finished plans and the review behind the UX plan, kept as records |
| research/ | Studies: what was measured or tried, and what was found |
| prompts/ | Briefs given to other sessions (the ML lab) |
| history/ | The original project's build log, roadmap and replaced design sections |
