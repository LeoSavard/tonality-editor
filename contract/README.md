# The contract's examples

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

What the server and the phone send each other, as files both sides' tests read (docs/PEER.md, "The rule").

- `phone/`: the phone's examples, copied from tonalite-ios by `dev/peer --contract`, with the commit they came from
  in `SOURCE`. The server's tests read them. Never edited here.
  - `timeline-everything.json`: a timeline with every field the phone writes, in the server's terms.
  - `panorama.json`, `panorama-motion.csv`: a panorama's record with every field the phone writes (version 2) and
    the motion file that goes with it (docs/research/multi-frame-and-denoise.md, "A phone's panorama"). Read by
    `tonality-merge`'s tests (`package.rs`), which need no feature and no fixture.
- `server/`: the server's own examples, written by its tests from its code (`TONALITY_CONTRACT_WRITE=1` writes them
  again after a change that is meant). The phone copies them the same way and its `ContractTests` read them.
  - Written by `crates/api/src/contract.rs` (run with the api's features: `cargo test -p tonality-api --lib --features
    devices,video,video-editor,video-steady,video-formats,immich,intake,masks contract::`). Each is the answer of a
    route the phone reads, with what changes from run to run (ids the server makes, tokens, times, heads, the disk's
    room, the build's version and modules) written as `"<varies>"`. The test fails on any other difference.
  - `timeline-everything.json`: `GET /api/device/library/video/timelines/{id}` for a timeline with every field the
    server writes; `timeline-save.json` the save's answer, `timelines.json` the list, `timeline-history.json` its
    versions, `timeline-exports.json` its exports.
  - `capabilities.json`: `GET /api/device/capabilities`.
  - `sound-match.json`: Sync audio (docs/VIDEO.md, "Sync audio"). Written by `cargo test -p tonality-video --features
    timeline the_contracts_cases` (with `TONALITY_CONTRACT_WRITE=1`), not by the api's tests: the cases `tonality_video::sync`
    is held to (the numbers its test sounds are made from, and where each must be found), which the phone's own
    method must find too, and one whole report as `POST /api/video/sync` answers it.
  - `library-folders.json`, `library-folder-list.json`: the library's folders and one folder's list.
  - `push-plan.json`: `POST /api/push/plan` for a camera's card.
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
  - Other files here are other tests' (each test writes only its own, and never removes one).
- The same test reads `phone/timeline-everything.json`. The server reads it with its timeline and overlay readers.
  A save and a read by the phone's routes keep every field: a grade compares as the edit it reads as, since the
  server leaves out a zero it reads back as zero. The summary's words name it, and the export's `prepare` takes it.
  It is skipped, saying so, while the file is absent.
