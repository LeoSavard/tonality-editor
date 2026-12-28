# The contract's examples

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

What the server and the phone send each other, as files both sides' tests read (docs/PEER.md, "The rule").

- `phone/`: the phone's examples, copied from tonalite-ios by `dev/peer --contract`, with the commit they came from
  in `SOURCE`. The server's tests read them. Never edited here.
  - `timeline-everything.json`: a timeline with every field the phone writes, in the server's terms.
  - `pipeline.json`: the phone's own constants in `server/pipeline.json`'s shape, for what it implements (held here
    since 2026-12-23). The worker's test `contract::the_phones_pipeline_is_the_servers` holds every key of it to the
    server's value, and passes, saying so, while the file is absent.
  - `panorama.json`, `panorama-motion.csv`: a panorama's record with every field the phone writes (version 2) and
    the motion file that goes with it (docs/research/multi-frame-and-denoise.md, "A phone's panorama"). Read by
    `tonality-merge`'s tests (`package.rs`), which need no feature and no fixture.
  - `panorama-merge.json`, `steady.json`: what the phone's merge decides of its test scenes, and its `Steady`'s
    values to the bit, read by `tonality-merge`'s `stitch` tests. `panorama-merge.json` is held at the phone's
    commit whose method is this crate's `stitch::METHOD` (`SOURCE` says which) until the phone's newer method is
    written here.
  - The other files (`push-plan-panorama.json`, `panorama-merge-way.json`) are the phone's own tests' examples,
    copied with the folder; the server doesn't read them.
- `server/`: the server's own examples, written by its tests from its code (`TONALITY_CONTRACT_WRITE=1` writes them
  again after a change that is meant). The phone copies them the same way and its `ContractTests` read them.
  - Written by `crates/api/src/contract.rs` (run with the api's features: `cargo test -p tonality-api --lib --features
    devices,video,video-editor,video-steady,video-formats,immich,intake,masks contract::`). Each is the answer of a
    route the phone reads, with what changes from run to run (ids the server makes, tokens, times, heads, the disk's
    room, the build's version and modules) written as `"<varies>"`. The test fails on any other difference.
  - `timeline-everything.json`: `GET /api/device/library/video/timelines/{id}` for a timeline with every field the
    server writes; `timeline-save.json` the save's answer, `timelines.json` the list, `timeline-history.json` its
    versions, `timeline-exports.json` its exports.
  - `capabilities.json`: `GET /api/device/capabilities`. Its `events.kinds` lists what the event stream sends
    (`timeline`, `edit`).
  - `event-edit.json`: one `edit` event's `data:` as `GET /api/device/library/events` sends it (docs/DEVICES.md,
    "The event stream") after a photo's save: the full key the route names (`<key>` or `<key>~<copy id>`), the
    history head and the edit's etag the save left, and when (`at`, `"<varies>"`). The `etag` is the edit's own
    hash, so it is fixed for the example's edit.
  - `edit-ranges.json`: not a route's answer but the table a saved edit's values are kept to
    (`tonality_color::ranges::RANGES`; docs/DESIGN.md §4, "Values kept to their range"; docs/PEER.md S-75): `ranges`,
    each field's path in the edit (`[]` any item of a list, `*` any key) with its `min`, `max` and, for a value that
    goes round, `period`. `edit-clamped.json`: `PUT /api/device/library/assets/{key}/edit` with values outside it (a
    saturation of 1e308, a turn of 90, a layer's exposure of 9), the answer naming each in `clamped`. Written by
    `the_edit_ranges_and_a_clamped_save_are_their_examples`; the web's `scripts/ranges.test.mjs` holds the first to the
    web's own copy of the table.
  - `library-folders.json`, `library-folder-list.json`: the library's folders and one folder's list.
  - `push-plan.json`: `POST /api/push/plan` for a camera's card.
  - `push-plan-card.json`: `POST /api/device/push/plan` for a whole card as the Send footage tool lists it (docs/SEND.md):
    photos and an `.XMP`, a clip and Sony's `M01.XML`, the card's index, a thumbnail, a hidden file and a note left out
    or not readable. Written by `the_tools_plan_is_the_browsers`, which holds it to the browser's plan of the same card.
  - `import.json`: `POST /api/video/imports`, a picture.
  - `device-render.json`, `device-render-monochrome.json`, `device-render-film.json`: `GET
    /api/device/library/assets/{key}/render` (docs/DEVICES.md, "What an edit needs to render") for a NIKON D5's NEF
    with the AF-S Nikkor 85mm f/1.8G (`dev/release/fixtures.tsv`): its lens corrected and a LUT; in black and white
    through a stock, the correction off; through a colour stock. Written by `what_an_edit_needs_to_render_is_its_example`
    from the fixture (LibRaw and ExifTool read it, lensfun's lines for that lens in the test correct it), and skipped,
    saying so, without the fixture or ExifTool.
  - `device-render-proraw.json`: the same route for an iPhone 17 Pro's ProRAW (`library/golden/IMG_3129.dng` in
    `dev/release/fixtures.tsv`), a new edit: `cameraToneMap` `true`, the file's own tone map on. Written by
    `a_proraws_tone_map_is_its_example`, which also checks an edit from before process version 13 reads `false` and
    one turned on reads `true`; skipped, saying so, without the fixture.
  - `device-mosaic.json`: `GET /api/device/library/assets/{key}/mosaic` (docs/DEVICES.md, "A photo's original and its
    mosaic") for the same NIKON D5's NEF: what LibRaw unpacked, described. Written by `the_mosaic_description_is_its_example`
    from the fixture, skipped, saying so, without it. The samples' deflated size and `ETag` are `"<varies>"`: a newer
    compressor can change them.
  - `credits.json`: `GET /api/device/credits` (the same as `GET /api/credits`), the credits (docs/PEER.md, S-29), cut to
    a few entries of each list so a dependency's update doesn't change it. Written by `the_credits_are_their_example`.
  - `pipeline.json`: not a route's answer but the pipeline itself (docs/PEER.md, "The rule", 5): the process version
    and the versions each change of rendering took (`process`), the worker's generations and the GPU ingest's
    constants (`ingest`: highlight reconstruction's headroom, pyramid kernel, desaturation and soft white, RCD's
    epsilons and clamps, the hot-pixel rule; `tonality_color::ingest`), every constant that shapes a pixel in the
    develop (`develop`: the maps' layers and long edge, then `localContrast`, `tone`, `light`, `grading`, `negative`,
    `defringe`, `mixer`, `film`, `masks`, `haze`, `sky`, each key a constant's own name in camelCase), where a frame
    saturates and clips (`levels`), a camera's baseline, black and white points and the capture's scale (`camera`),
    temperature and tint's locus and search (`whiteBalance`), every colour matrix row-major with CAM16's folded
    viewing, OKLab's, the gamut compression's and the mixer's centres (`colour`; what the shaders hold as rounded
    literals is carried as those literals, through the formatting their tests hold the WGSL to), the tone curve's constants and
    the sRGB curve's (`tone`), and the parity bounds with the measure's names — Rec.2020 → D65 L*a*b* unclamped
    in f64, CIEDE2000 as Sharma (2005) writes it, the 99th percentile at `ceil(0.99 n) − 1` (`parity`). The
    server's numerics are canonical (docs/PEER.md, S-70): the phone writes each from its own constant and this
    file holds them equal. Written from the constants by the worker's test
    `contract::the_pipeline_is_its_example` (`cargo test -p tonality-worker contract::`; `TONALITY_CONTRACT_WRITE=1`
    writes it), keys sorted, floats as the code holds them, so a change diffs line by line. The phone's tests hold
    its own constants to it; a process version bump or a new constant lands with the file, or the test fails.
  - Other files here are other tests' (each test writes only its own, and never removes one).
- The same test reads `phone/timeline-everything.json`. The server reads it with its timeline and overlay readers.
  A save and a read by the phone's routes keep every field: a grade compares as the edit it reads as, since the
  server leaves out a zero it reads back as zero. The summary's words name it, and the export's `prepare` takes it.
  It is skipped, saying so, while the file is absent.
