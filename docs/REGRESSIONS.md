# Regressions

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

A bug fixed once stays fixed, and a render doesn't change without anyone noticing. This page holds three things:

- the inventory of the bugs fixed so far, each with the test that would fail if it came back;
- the golden renders: photo exports, clip renders and a timeline export compared with baselines the owner blessed;
- the API contract: the JSON the iPhone app reads, compared with a recorded shape.

They run with the release check (`./dev/release-check`, ARCHITECTURE.md, "Before a major release"). The unit tests run
in its `gates` stage. The golden renders, the contract and `regressions-smoke.mjs` are smoke cases in `smoke.tsv`.
They also form a stage of their own, `regressions`, which `dev/periodic-check` runs every night:

```
./dev/release-check --stages regressions        the golden renders, the API contract and the regressions smoke
./dev/release-check --only golden               one of them
```

## The inventory

Each fixed bug found in the git log, the usability reviews (UX-REVIEW.md, UX-REVIEW-2.md), HANDOFF.md and the
histories, with the commit that fixed it and the test that pins it. **Before** is the test there was when this page
was written (2026-12-17); **now** is the test that pins it since. A test added here failed when the fix was undone
(checked for each by putting the old code back), except where the row says otherwise.

Counts: 58 bugs.

- **Pinned before: 37.** Three more had a test that couldn't catch them:
  - A1's check ran on a photo whose camera line always fitted;
  - the demosaic's swap showed only on one GPU's driver;
  - the timeline page's drag had lost its smoke step.
- **Pinned now: 50** (13 new pins).
- **Not pinned: 8:**
  - 3 can't be tested here: a film no fixture is, a pointer's capture Playwright can't take away, and CubeCL's
    configuration, read once per process;
  - 4 are timings or races, for the stress test;
  - 1 is a developer tool's A/B.

### The pages

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| A1: the desktop panel's header wider than the panel for an iPhone's camera line; Export and the hide button pushed past the screen's edge | 803cfb6 | editor-smoke "the panel", but on a Nikon photo, whose line always fitted: it passed before the fix | `regressions-smoke.mjs` A1, on IMG_3058.dng at 1440 and 2560 px |
| A1b: the aperture unrounded (f/2.7988281) | 8501893 | `editor.test.mjs` | the same |
| A2: Settings wider than a phone (an add-on's licence on one line) | f017555 | none | `regressions-smoke.mjs` A2 |
| A3: Paste look on an ungraded clip threw (`structuredClone`) | 5e3dd4a | `video-smoke.mjs` | the same |
| A4: renaming a version appended to the old name | 4c99912, fdd2b0b | `snapshots-smoke`, `copies-smoke`, `presets-smoke`, `video-timeline-smoke` | the same |
| A5: on a phone, the press-and-hold hint under the histogram | 0244db1 | none | `regressions-smoke.mjs` A5 (needs WebGPU for the histogram; says so and skips without it) |
| A6: a fold opened low in the desktop panel left below its edge | 803cfb6 | `editor-smoke.mjs` "the panel" | the same |
| An ⓘ inside an uppercase heading: its sheet took the capitals | e6ff9ef | none | `regressions.test.mjs`, every component (and the old markup itself) |
| The Videos page's rows of tag chips scrolled up and down on a phone | 338e391 | none | `regressions-smoke.mjs` 338e391 |
| A clip whose poster can't be made showed a broken image | 338e391 | none | **not pinned:** needs a film the server lists but can't decode (ProRes RAW without the private decoder); no fixture is one |
| The same photo under two names in the editing folder took From this device away (`each_key_duplicate`) | 6cada5a | none | `regressions-smoke.mjs` 6cada5a |
| The timeline page's drag: a storyline clip dragged to its place (by its grip, then by its block) | 5e3dd4a, c649bdd | `video-timeline-smoke` dragged by the grip until the page was rebuilt (c3286b2); none since | `regressions-smoke.mjs`, a block dragged past the next with the mouse (no single change undoes it, so it wasn't checked failing) |
| Choppy timeline playback: a film sought as it plays (left behind by the clock when it stalled, then sought forward; played from its old place after a scrub, then sought back) | a3ccde9 | none | `video-timeline-smoke` (the timeline played through its cut and again at once after a scrub: no film sought as it plays, the first frame first; the second failed about one run in three before), `viewer.test.mjs` (`follow`: the clock stands for a stalled film) |
| Play with the playhead put in a later clip: the viewer black to the end, on a phone or a slow line (the clip waited for paused, never asked to play; its still taken away) | 1b9927e | none | `video-timeline-smoke` (a page whose films load only once played: the second clip plays, the viewer never bare; no frame came before) |
| The playhead moved quickly to another part of the timeline, on the phone: no sound and a black picture (each place fetched again from the server) | 362c154 | none | `video-timeline-smoke` (the previews come to the device over a slow line; then with no line the playhead is moved and the timeline played, nothing asked of the server for a film), `clipstore.test.mjs` (the order, the pieces, each fetched once) |
| Play after a drag of the playhead, on the phone: only the sound, the time creeping (a film sent to a time while still going to another stays at its seek for good) | 83b7423 | none | `video-timeline-smoke` (a page that wedges a film sought over: the playhead dragged, no film is sent anywhere while it is going somewhere, and it plays; one wedged all the same is loaded afresh and plays) |
| Clips one over the other, or a cut, on the phone: playing stutters, stops, then the viewer goes black (a film that is heard, asked to play, pauses any other that is heard; a paused film's seek, not ending while another plays, taken for a wedge and the film loaded afresh) | 37be2e6 | none | `video-timeline-smoke` (a page that hears one film at a time and ends a paused film's seek only once it plays: a clip over the storyline plays through, no film stopping another, none loaded afresh) |
| A clip on a lane over the storyline, its film still coming: the storyline's clip seen through it | 37be2e6 | none | `video-timeline-smoke` (the clip on lane 0 is what is seen where it lies, paused, playing, moved aside, and while its film is held back), `viewer.test.mjs` (the order of the layers; when a clip is veiled) |
| Two lanes on the phone: where a clip on the lane above covers a storyline clip that is heard, the picture stutters and jumps until one lane is left (the clock kept to the clip under, the one heard; the one on screen was hurried at the most allowed, fell behind and was sought as it played, its still put over it at each seek) | de7f450 | none | `video-lanes-smoke` (a page that hears one film at a time and whose muted film falls behind: the clock's leader is the clip above while it covers, that clip never sought nor its speed changed, its still never back over it, the clip heard under it the one nudged; it failed at the leader before), `viewer.test.mjs` (`leading`) |
| A proxy kept a day by its address: a generation moved (INGEST_GENERATION 9) showed in a browser or on the phone only once that day was out | c255bac | none | `regressions-smoke` (a proxy carries an ETag naming its generation and `no-cache`; the same `If-None-Match` is answered 304 with no body, another 200), the worker's `a_proxys_validator_moves_with_the_generation` |
| Play did nothing on a timeline in Chromium on Linux (three rows: a clip with sound, itself again on a lane, another on a second lane), where a phone and Firefox played it: Immich's encode was the preview, of a kind Chromium decodes the sound of and not the picture, which it reports as a film that plays (ready, its time moving, no frame ever shown) | b853b76 | none | `video-copies-smoke` (a page given, as Immich's encode, a film this browser plays the sound of alone: the server's own preview is asked for by name and played, frames shown on every row; asked from the start when opened again; said where that can't be shown either; it failed at "the film under the playhead has a picture" before), `copies.test.mjs` (a film with no picture told from one that plays; which copy is played in its place), `the_servers_own_preview_is_asked_for_by_name` (tonality-api) |
| Only the storyline's clips showed their sound on the timeline: with several clips sounding, which were heard couldn't be seen | abfb684 | none | `video-copies-smoke` (a lane clip with sound draws it, one without draws none, the lane as high either way), `tracks.test.mjs` (`laneWave`) |
| A trim put back, cancelled or whose pointer was lost never ended | c649bdd | none | **not pinned:** Playwright can't take a pointer's capture away mid-drag; the drag's placement is in `tracks.test.mjs` |
| A page from an earlier build got the app's page for its old files | 7ced6c7 | `a_missing_build_file_is_not_found` | the same |
| An api path a build hasn't answered with the app's page (the Videos page broke without `video-editor`) | 2bd68f9 | none | `an_api_path_this_build_hasnt_is_not_found` (tonality-api) |
| Apple Log 2 named `apple-log-2` on the web, `apple-log2` on the server: "Unknown colour" | 2bd68f9 | none | `the_web_names_each_colour_as_the_server_writes_it` (tonality-video), reading the web's type |
| A RAW imported on a phone was never developed there (`keepOriginal` lost) | cbc5a53 | `raw-parity.mjs` | the same |
| Noise reduction in the preview over the loupe alone | de483fe | `editor.test.mjs` | the same |
| An edit missing a module, stock or LUT was rendered without it | 01b159a | `incomplete-smoke.mjs` | the same |
| Colour-range layers not rendered by the server | eafa43f | `color-range-smoke.mjs` (the worker's preview) | the same |

### Edits, timelines and their history

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| A save from an older version that changed nothing took the head back to it (a stale tab's Export undid another device's save) | e0c2719 | `an_unchanged_save_from_an_older_version_undoes_nothing` (xmp; versions) | the same |
| A save sent again (a lost answer, a retry) added a version | 2c1dc2d | `a_save_sent_again_adds_nothing` | the same |
| First-version merges: settings chosen before a timeline's first clip came back against the owner's choice | 7b888a0 | `a_timeline_keeps_its_versions` | the same, and the `library.timeline.merge` answer in the API contract |
| Timeline items merged by position, not by id; clashes not named by clip | 3df13fa, 687d642 | `items_are_put_together_by_id`, `timeline.test.mjs`, the versions tests | the same |
| Clips another device holds dropped from a shared timeline | 5d1d550 | the versions test's `missing` | the same |
| A film sent from the phone unknown until a scan | 36a3669 | `a_film_sent_is_known_at_once` | the same |
| A title refused by the export, or listed as a missing clip | 00bfcef, 241a622 | `a_title_is_sent_to_the_worker_and_not_refused`, `titles_are_drawn_over_the_storyline_as_the_phone_draws_them` | the same, and the golden `timeline` |
| The timeline page met its own save as another device's | e0c2719 | none | **not pinned:** a timing between two saves in the page; for the stress test |
| A timeline's versions and the timeline written under two locks | e0c2719 | none | **not pinned:** a race; for the stress test |
| The phone footage's allowance didn't count uploads under way | e0c2719 | none | **not pinned:** two uploads started together; for the stress test (`still_to_come` has no test of its own) |

### Video

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| A render failed (broken pipe) where a film's sound ends before its picture | db3a4ea | `a_sound_shorter_than_the_picture_keeps_every_frame` | the same, and the golden `clip-hlg` |
| A first look through a large folder held the Videos page for minutes | 60dbc02 | `a_scan_finds_each_film_once` (the scan); the 1.5 s answer isn't timed | the same |
| A take steadied by its picture when it had no `stats.json` | 6fecef5 | `the_sensors_size_is_read_from_whatever_the_take_has` | the same |
| The phone's render left out a steadying it can't render | e8ea679 | `video-device-smoke.mjs` | the same |
| A ProRes RAW decoder that stops partway gave a short develop | d5cc355 | `a_decoder_that_stops_partway_fails_the_develop` | the same |

### The GPU and the develop

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| The Vulkan loader crashed when a test binary's GPU tests opened and dropped devices in parallel (debug builds name every object) | 24f15dd | the capture crate's GPU tests (they crashed now and then; `tests/common` takes turns) | the same |
| Red and blue swapped at every green pixel of the tiled full size on one desktop Vulkan driver (`out[k] = …` into a `vec2f`) | 48f900a | `the_full_size_agrees_with_the_half_size`, **only on that driver** | `no_store_into_a_vector_by_a_computed_index` (tonality-capture-shaders, and the same in tonality-shaders for the browser's and the server's shaders), on any machine: on the old code it names the three kernels that composed it |
| A DNG's black level per CFA position averaged, fractions truncated | 29da6e5 | `a_dng_black_level_is_taken_out_as_the_file_states_it` | the same |
| A DNG's DefaultCrop left a 2-pixel colour fringe | 29da6e5 | `a_dng_default_crop_is_the_frame`, `opcodes_are_converted_into_the_default_crop` | the same |
| The clip level from the single brightest sample: stuck greens read as measured (the magenta sun) | history | `one_stuck_pixel_does_not_move_the_threshold` | the same |
| Clipped highlights turned flat grey | history (3d0edf5) | `highlight-recovery-smoke.mjs` | the same, and every golden photo |
| A never-edited Fujifilm DR photo opened too dark | 333cb49 | `fujifilm_dynamic_range_is_read_as_stops` | the same |
| The core's `tonality-dev ingest` left black and white's table out | HANDOFF, "Film stocks" | none | **not pinned:** a developer tool's A/B; the server's path is in every golden photo |
| No ExifTool installed failed every export | 9c13fc1 | none | `an_exiftool_not_installed_is_no_failed_export` (tonality-worker) |

### The model masks and the add-ons

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| A crash in the GPU's masks retried on the GPU for good | dbf11f0 | `a_crash_is_told_from_an_idle_exit` | the same |
| CubeCL's `CUBECL_*` variables ignored | 97828c6 | none | **not testable cheaply:** CubeCL's configuration is set once per process from its environment; checked by hand (`CUBECL_DEBUG_LOG`) |
| An exported graph imported with wrong numbers in f16 (casts, `ConstantOfShape`, `Range`) | 17d32da | onnxfix's checks, the `addons` stage | the same |
| A mask model's kernels kept in the cache that don't fit the GPU | 5f3598d | `tonality-ml check` | the same |

### The installer and the release check

| Bug | Fixed in | Before | Now |
|---|---|---|---|
| `./install --config` deleted the configuration in the install's folder | 30562d5 | `dev/test-install` | the same |
| `--set writable=` made every folder writable | 31aabb5 | `dev/test-install` | the same |
| The installer stopped at the first add-on (`rmdir` on its references) | d1dae56 | `dev/test-install` | the same |
| The compose writer's films loop reused its file's variable: any install with films failed | 2bd68f9 | `dev/test-install` | the same |
| The installer test stopped on the films question | eae42fa | `dev/test-install` | the same |
| The full build's tests didn't compile | 752f6e8 | the gates' `test-full` | the same |
| `presets-smoke` waited a fixed 5.5 s (a timing race) | f8993a0 | the smoke itself | the same |
| `/api/stocks` took 1.2 s and held every other request | 3e696d4 | none directly; the crawler's load found it | **not pinned:** a timing under load; the `crawl` stage's four browsers would show it again |

The open one the history names: a smoke that "failed once in the long run and passed alone, before and after the
merges: a timing flake, not fixed" (HANDOFF.md, the masks' release). It names no case; nothing here pins it.

## Golden renders

`web/scripts/golden.mjs` asks the server for 15 renders, as the pages ask for them:

- **Photos:** each of IMG_3129.dng (trees) and IMG_3058.dng (a road), both landscapes, exported as 16-bit TIFFs at
  1024 px with six edits:
  - `default`, the edit a photo opens with;
  - `exposure-curve`, +1.6 EV, contrast 35 and an S-curve;
  - `mask`, a linear gradient (−1.5 EV) and a radial one (+0.8 EV, saturation 30);
  - `film`, the film stage at its defaults;
  - `lut`, a warm-shadows, cool-highlights 9³ look LUT the script writes;
  - `crop-turn`, a quarter turn, 4.5° straightened and a crop.
- **Films,** made by ffmpeg (no film is a fixture):
  - `clip-hlg`, an HLG HEVC take with sound, rendered as it came;
  - `clip-sdr-graded`, an SDR AV1 clip trimmed to 0.5–2.5 s and graded (+0.7 EV, contrast, the S-curve, saturation −20);
  - `timeline`, a 1280 × 720 timeline export:
    - two storyline clips, one at twice its speed with a fade in, one graded with a fade out;
    - a picture with its own transparency, moved, scaled, turned and at 85 %;
    - a two-line boxed bold title;
    - a video overlay at half speed with a fade.

  Seven frames of it are compared, at times chosen to fall in each part.

Each render is scaled to 768 px (a film's frames to 480 px) and compared with its baseline by CIEDE2000, each pixel
read as sRGB. A case passes when its mean ΔE and 99th percentile are within the tolerance:

| Kind | Mean ΔE2000 | 99th percentile |
|---|---|---|
| Photo export | ≤ 0.15 | ≤ 1.0 |
| Film (clip render, timeline export) | ≤ 0.6 | ≤ 3.0 |

A different size, length or number of frames fails whatever the colours. For a case that moved, the report gives:

- where it moved: the worst cell of an 8 × 8 grid, and the ΔE there;
- how: the mean ΔL*, Δa* and Δb*, so lighter or darker, greener or redder, bluer or yellower reads at a glance;
- a heat map of the ΔE beside this run's renders.

The release check's report includes the table.

**Baselines are the owner's photos rendered, so they stay out of git**, under `testdata/cache/golden/<renderer>/`
(`gpu`, or `software` on lavapipe): small 16-bit PNGs and `baselines.json`, which says which commit blessed each and
when. `dev/periodic-check`'s tree links the main checkout's `testdata/cache`, so the nightly run reads the same ones.

**A baseline changes only by an explicit step**, after the owner has looked at what moved; looks are the owner's
call. The commit that changes the look says it was blessed.

```
./dev/serve (TONALITY_FEATURES=full, dev/release/config/video.toml's folders), then:
TONALITY_DEV_EXTRA="--network host" ./dev/run bash -c "cd web && node scripts/golden.mjs <url> <library>/golden <out> \
  --baselines /src/testdata/cache/golden --bless"
```

A missing baseline fails, saying how to bless it. `--runs N` renders each case N times and reports the spread
between runs. `--against <dir>` compares with another renderer's baselines. `--only a,b` narrows the run, and
`--photos` leaves out the films.

### How stable a render is

Measured on this machine's GPU and on lavapipe, three runs of every case.

- **Run to run:** every case was rendered three times on each renderer. On the GPU and on lavapipe alike, each of the
  15 cases gave the same pixels every time: mean ΔE 0.000, 99th percentile 0.00. That holds for the photo
  exports, the clip renders and the timeline export (the AV1 encoder, and on the GPU NVENC's HEVC, are repeatable
  for the same input).
- **GPU against lavapipe** (the GPU's renders against the software renderer's baselines):
  - photos: mean ΔE at most 0.003, 99th percentile at most 0.02 (the masks and the turn move a few edge pixels; the
    other cases are identical);
  - `clip-hlg`: mean 0.108, p99 1.55, max 6.75. The GPU encodes HEVC with NVENC; lavapipe's server has no HEVC
    encoder and writes AV1, so the encodes differ;
  - `timeline`: mean 0.187, p99 1.86, max 8.29 (the same, and the overlay's edges);
  - `clip-sdr-graded`: 0.000.
- **The tolerance:** photos mean ≤ 0.15, p99 ≤ 1.0; films mean ≤ 0.6, p99 ≤ 3.0.
  - Each renderer is compared with its own baselines, so the spread a test meets is the run-to-run one, which is 0.
  - Each limit is still above the GPU-against-CPU spread, so a baseline blessed on one renderer doesn't fail on the
    other (`--against`).
  - Each limit is below the smallest edit measured: the film stage at its defaults moves IMG_3129 by mean 1.73, p99
    6.0.
- The comparison names where and how a render moved. A baseline swapped for another case's was reported as "mean ΔE
  1.726, p99 6.03, most at the middle, left of centre (ΔE 4.30 there); ΔL* −0.19, Δa* −0.43, Δb* −0.09", with its
  heat map.

## The API contract

The contract with the phone is kept in `contract/` (docs/PEER.md, "The rule"; contract/README.md). Two tests in
`crates/api/src/contract.rs`, part of the gates, cover it:

- The phone's `timeline-everything.json` is read, kept field for field through the phone's save and read, named by
  the summary's words and accepted by the export.
- Each device route's answer is compared with its example in `contract/server/`, written with
  `TONALITY_CONTRACT_WRITE=1`.

The script below checks the same answers' shapes against a running server, as the release check's `api-contract` case.

`web/scripts/api-contract.mjs` asks for what the iPhone app reads, as the app asks for it (DEVICES.md, UI.md,
VIDEO.md):

- `/api/capabilities` and `/api/device/capabilities`;
- pairing;
- the library's grant;
- library mode's folders, recent photos, a photo's meta, edit, save and history;
- its films and a clip;
- its timelines: made, listed, read, saved, a save merged from the first version, their history, a version named,
  exported, their exports;
- a job;
- the phone's own timeline export;
- footage started;
- a computer's folder planned and started;
- a film imported;
- the event stream's type.

Each answer's shape (its fields, their types, an array's items, a map's values) is compared with
`web/scripts/api-contract.json`. The following fail:

- a field the contract has that the answer lost;
- a field whose type changed;
- an answer that stopped coming (a status other than 2xx).

A new field doesn't fail: the app ignores what it doesn't know. Values are never compared. A field seen only
sometimes is optional, and one seen as null and as something else is nullable. An object whose keys are hashes,
ids, dates or paths is a map. `regressions.test.mjs` checks the comparison itself and that the contract names the
answers the phone depends on.

A change the phone has been told about is recorded with `--record` (the commit says so): the same explicit step as a
baseline.

## The regressions smoke

`web/scripts/regressions-smoke.mjs` makes each page bug of the inventory happen as it happened, and checks it
doesn't. In the `video` profile it needs the following:

- the films;
- an editing folder;
- IMG_3058.dng, whose iPhone camera line is long, for A1.

## How long a run takes

Measured on this machine:

| Part | Time |
|---|---|
| The unit tests added (shaders, api, video, worker, `npm test`) | seconds, within the gates |
| `golden`, 15 cases, once, GPU | about 4 minutes (227 s) |
| `golden`, three runs and `--bless`, GPU | about 11.5 minutes (689 s) |
| `golden`, 15 cases, three runs, lavapipe | about 16 minutes (941 s) |
| `golden-software` (photos only, once, lavapipe) | about 4 minutes |
| `api-contract` | under 30 s |
| `regressions-smoke` | about 1.5 minutes |
| The contract's Rust tests | under 1 s, after the build |

The `regressions` stage also pays for the servers of its two profiles (`video` and `software`), each built and
started fresh: a few minutes more when the build is warm.
