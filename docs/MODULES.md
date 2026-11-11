# Modules the core left out

The core (this repository) is the raw developer: one rendering, one person, folders. Everything below was
built and tested in the original project (`/home/leosavard/Claude/sidecar`, branch `light-model` at 57cc893) and
left out to keep the core small. Each entry says where it lives there and what it would plug into here, so one
can come back as a self-contained change. Bring each back behind its own cargo feature or crate, with its own
parity case where it renders, and keep the default build the core.

| Module | In the original | Plugs into the core at | Notes |
|---|---|---|---|
| **Immich library** (timeline, albums, sign-in, sharing, upload from a device) | `crates/api/src/{immich,session,store,resolve}.rs`, `web/src/routes/{signin,setup,pick}`, the home page's timeline | `crates/api` as a second source of photos beside `folders.rs`; the editor already opens by asset key | Immich's code is AGPL-3.0: talk to its HTTP API only, never copy from it. The XMP field `immichAssetId` is still read and kept. |
| **Virtual copies** | `crates/api/src/copies.rs` | the asset key and the XMP's history | Branching history covers most uses. |
| **Model masks** (subject, sky, people, depth) | `crates/ml` (burn on Vulkan through CubeCL), `crates/worker/src/{ml,models}.rs`, `crates/color/src/mask_refine.rs` | `MaskLayer` (a layer naming a model mask is already kept and skipped, `crates/worker/src/masks.rs`) | No CUDA. Weights are licensed separately (BiRefNet MIT, MediaPipe Apache-2.0, Depth Anything V2 Small Apache-2.0); burn pulls two MPL-2.0 crates (`buildid`, `colored`) that `deny.toml` then needs to allow by name. |
| **Depth effects** (lens blur, haze by depth) | `shaders/depth/effects.wgsl`, `crates/color/src/depth.rs` | after the develop pass, with a depth map from the model masks | Needs model masks first. |
| **Colour film, negatives, named stocks, developers, slide film, look LUTs** | `crates/color/src/{stock,film_data,developer,slide,lut}.rs`, `shaders/develop/{stock,developer,slide}.wgsl`, `crates/worker/src/{stocks,luts}.rs`, `crates/api/src/luts.rs`, `crates/color/film-data/` | the develop chain beside `mono.wgsl` (black and white stayed in the core) | Named stocks use only their makers' published datasheets (see the memory note on film); ISO tables stay out of the public repository. |
| **HDR and panorama merge** | `crates/merge` (`align`, `blend`, `hdr`, `hdri`, `pano`, `focus`), devtools commands | a new worker job producing a linear DNG, which the core already opens (`crates/raw/src/linear_dng.rs`) | From the papers: a linear merge of the raw brackets (no response curve to fit), Brown and Lowe's panorama pipeline, Burt and Adelson's multi-band blending; focus stacking too. HDRIs wrote OpenEXR through `exr` (BSD-3). |
| **Soft proofing** | `crates/api/src/proof.rs`, LittleCMS through `lcms2` (MIT) | the export path and a view toggle | |
| **Process-version migrations** | `crates/color/src/process.rs` | `EditParams` loading | The core renders every edit with today's process (PROCESS_VERSION 11); an older edit keeps its values but not its old look. Bring migrations back before sharing edits between the two. |
| **Phone app** (`mobile/`) | `mobile/` | its browser RAW decoder moved to `web/libraw`; the rest is superseded by docs/SERVERLESS.md | |
| **Rendering templates** (`crates/template`) | `crates/template` | — | Its formats now live in `sidecar-raw`. |

When a module comes back, add its third-party projects to `NOTICE` and `THIRD_PARTY_NOTICES.md` again (the
original's copies of both files have the text), and its crates to `deny.toml` if their licences need it.
