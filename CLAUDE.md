# Tonalité — working rules

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Start with `docs/HANDOFF.md`: where the work stands, the open questions waiting on the owner, and the next
steps in order. Read `docs/DESIGN.md` before changing behaviour; it is the specification. `docs/ARCHITECTURE.md`
maps the code: where things live, the checklist for adding a develop control, and the testing pitfalls. Build
and test only inside the dev container: `./dev/run <command>` (GPU, Rust, Node and Chromium are there; nothing
is installed on the host); `TONALITY_GPU=none ./dev/run …` runs on the software renderer. In a fresh clone or
worktree, run `./dev/bootstrap` first. `./dev/serve` prints the port it chose; never assume 8090, which a real
deployment may hold.

This repository is the core: the raw developer, one person, folders. Features left out on purpose, and where
they live in the original project, are in `docs/MODULES.md`; don't bring one back without the owner asking.

## Licensing — non-negotiable

Tonalité is published as an Apache-2.0 image. Every file you add must keep that possible.

- **Allowed to port or copy, with credit:** vkdt (BSD-2-Clause; check each file's header — a few vkdt files
  are GPL-3.0 and are off limits), LibRaw (CDDL-1.0; a port keeps the CDDL-1.0 header), aces-core
  (Apache-2.0), OpenColorIO (BSD-3-Clause), colour-science (BSD-3-Clause), any MIT / Apache-2.0 / BSD / ISC /
  Zlib / CC0 project. Published papers are always fine.
- **Never copy, translate or closely paraphrase code from:** darktable, RawTherapee, the original
  RCD-Demosaicing repository, rawler, rawloader, Immich's source (AGPL-3.0), or any GPL/LGPL/AGPL project.
  Reading their documentation is fine; reproducing their code from memory is not.
- Every WGSL file starts with `// SPDX-License-Identifier: <id>`; a ported file also names its origin, the
  upstream path and commit, and the original copyright. `cargo test -p tonality-shaders` enforces the header.
- New Rust crates must pass `cargo deny check licenses` (see `deny.toml`). New npm packages must be MIT,
  Apache-2.0, BSD, ISC or similar.
- Add every new third-party project to `NOTICE` and the hand-kept section of `THIRD_PARTY_NOTICES.md`.
- Every file says who wrote it, in a line near its top, after the SPDX line: `Part of Tonalité, by LeoSavard on
  GitHub: https://github.com/LeoSavard/tonality-editor`. A file holding someone else's work names them instead (see
  the vkdt ports and `crates/ml-models/*/src/model.rs`), and is listed in the README's "Who made what". `npm test`
  checks for the line; the generators write it (`crates/uniform`, `crates/ml/src/bin/import.rs`, and
  `web/scripts/attribute-generated.mjs` after ts-rs).

## Safety on the real server

- This machine's details (where the photo libraries are, the production install, the original project's checkout,
  the scratch drive) are in `CLAUDE.local.md`, which is not in git. In a worktree, read it from the main checkout.
  The repository is public: never write those details, or anything about the owner's photos beyond a fixture's
  file name, into a tracked file.
- The photo libraries are the user's. Read them freely; never write, rename or delete there during development.
  Tests use copies under `testdata/cache/`.
- Don't touch the running Immich containers or their data, nor the original project's dev servers
  (`sidecar-serve-*`, `sidecar-sidecar-*`); this copy's are `tonality-serve-*`.

## Conventions

- Shaders: modules take values as arguments; only entry files (`shaders/client/*`, `shaders/server/*`) read
  bindings. Declare dependencies with `//! requires:`. An array in a uniform indexed by a value computed per pixel is
  indexed where it is bound: a module returns the index (as `pattern_slot` does) rather than take the array by
  value, which naga copies into every invocation's private memory (it made the ingest's normalisation seven times
  slower on Metal).
- Uniform structs are written once, in Rust, with `#[derive(Uniform)]`; their WGSL in `shaders/uniforms/` is
  generated (`npm run uniforms`), committed, and checked against the struct and by naga in tests.
- Parity: `web/scripts/parity-browser.mjs` + `tonality-dev parity …`; mean ΔE2000 ≤ 0.5, p99 ≤ 2
  (`tonality_color::parity`).
- The phone's pipeline is this one: a process version bump, a new develop constant or a new stage is one change on
  both sides, carried by `contract/server/pipeline.json` (docs/PEER.md, "The rule", 5; the worker's `contract` test).
- Anything about highlights or the RAW decode: render with `tonality-dev ingest` (the server's GPU path), not
  `tonality-dev develop` (LibRaw's own demosaic, for comparisons only).
- A change to the browser's ingest (`web/src/lib/gpu/ingest.ts`, `levels.ts`) is a change to
  `crates/engine/src/ingest.rs` too, and the other way round.
- Colour and tone are the owner's call by eye: build an A/B, propose the photos, and wait for the choice.
