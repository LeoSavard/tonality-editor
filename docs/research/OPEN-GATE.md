# Open gate without ProRes RAW's size

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub; begun in Tonalité NLE. Investigated 2026-12-08; the test app was run on the owner's iPhone 17
Pro (iOS 27.2.1) on 2026-12-09: [Results](#results-2026-12-09).*

*Brought from tonality-nle with its history on 2026-12-16 (ONE-SERVER.md, step 1); tonality-nle is archived. Its PLAN.md, HANDOFF.md, MODULES.md and INSTALL.md, named below, stayed there: the video plan is now [VIDEO.md](../VIDEO.md) and [ONE-SERVER.md](../ONE-SERVER.md); the app's documents (APP.md) are tonalite-ios's; the ProRes RAW decoder's clean room and specification are its own, private (VIDEO.md, "ProRes RAW").*

## The question

The owner shoots ProRes RAW on the iPhone 17 Pro mainly for **open gate** (the whole sensor, 4:3). ProRes RAW costs
about 2.7 Gbit/s (20 GB a minute) and an external SSD. Can an app record open gate and encode it into something far
smaller (10-bit HEVC, or ProRes) **before it is stored**?

## What is known

- **Apple's apps:** Final Cut Camera does not let the owner record ProRes RAW to an external drive on the owner's phone
  (2026-12-08); Blackmagic Camera does. Final Cut Camera's codecs there: HEVC, ProRes 422 LT, 422, 422 HQ.
- **Other apps record open gate in HEVC already**, but reportedly in Rec.709 only, or in Apple Log at 1920×1440
  (Blackmagic Camera, OpenCam). Full-resolution open gate in a log curve seems to be RAW only.
- **An app can receive the RAW frames in memory.** Apple DTS: ProRes RAW works with `AVCaptureVideoDataOutput` as
  well as `AVCaptureMovieFileOutput`, with the pixel format `kCVPixelFormatType_96VersatileBayerPacked12` (forum
  thread 814335). The iOS 26.5 SDK defines it as `'btp2'`: *"Bayer 12-bit little-endian, packed 12-bits per
  component in 96-bits; Bayer pattern (sensel ordering) and other raw conversion information is described via
  buffer attachments"*. So the frames are **uncompressed** Bayer: the phone needs no ProRes RAW decoding at all.
  `'bp16'` (16-bit Bayer) also exists in the SDK; whether the data output offers it is a survey question.
- **Reported:** 4224 × 3024 (the whole sensor's view, binned from 48 MP), 60 fps, on an iPhone 17 Pro Max (a
  developer's field notes, m-mode.cam). The packing is undocumented; one developer unpacked it with Metal.
- **The API's rules (SDK headers):** formats are found by their subtype `'btp2'`; white balance must be locked
  (`setWhiteBalanceModeLocked(with:)`) before `recommendedMovieMetadata(forVideoCodecType:assetWriterOutputFileType:)`
  may be asked for; `videoRotationAngle` must be 0 (RAW buffers are not rotated); stabilisation is only metadata
  for ProRes RAW; with a ProRes RAW format active, `deliversPreviewSizedOutputBuffers` gives Apple-processed 4:2:2
  buffers meant for proxy recording. `AVVideoCodecType.proResRAW` / `.proResRAWHQ` and `AVCaptureColorSpace_AppleLog2`
  exist from iOS 26.
- **Not known:** whether the phone's hardware HEVC encoder takes 4224 × 3024 (the HEVC standard allows 8192 × 4320;
  Apple documents no iPhone limit); whether developing and encoding 12.8 MP at 60 fps keeps up and stays cool.

## Results (2026-12-09)

**Yes: an app can record open gate at 60 fps and encode it to 10-bit HEVC on the phone.** The frames arrive
uncompressed and on time, their format is now known exactly, and the hardware encoder takes 4224 × 3024 at about
90 fps when it is set up for real time. Two runs on the owner's phone, with the output on an external SSD.

### The survey

| Camera | `'btp2'` formats (12-bit Bayer, frame rates) |
|---|---|
| Main (wide) | 4224 × 3024 at 1–60; 4224 × 2240 at 1–60; 4224 × 2240 at 1–120 |
| Ultra wide | 4224 × 3024 at 1–60; 4224 × 2240 at 1–60 |
| Telephoto | 4224 × 3024 at 1–60; 4224 × 2240 at 1–60 |

Every one lists colour spaces 3 and 4 (`AVCaptureColorSpace_AppleLog`, `…_AppleLog2`). The data output
offers `'btp2'` and nothing else once such a format is active; `'bp16'` was not offered. 4224 × 3024 is the whole
sensor binned 2 × 2 from 48 MP (`QuadraBinningFactor` 2, `ScalingFactor` 0.5 in each frame's metadata).

### The frames: timing

| Run | Asked | Received | Measured | Interval (min–max) | Dropped |
|---|---|---|---|---|---|
| 5 s, frames only | 60 fps | 302 | 60.003 fps | 16.666 ms, both | 8 before recording began, none during |
| 5 s, at 30 | 30 fps | 151 | 29.994 fps | 33.340 ms, both | none |
| 30 s, frames only | 60 fps | 1802 | 60.003 fps | 16.666 ms, both | 2, none during |
| 5 s, with Apple's ProRes RAW HQ writer to the SSD | 60 fps | 301, all written | 59.80 fps | 16.666–33.332 ms | 9; one frame missing during the recording (one 33 ms interval) |
| 30 s, the same, twice | 60 fps | 1802, all written | 60.003 fps | 16.666 ms, both | none during |

The frames arrive every 16.666 ms with no gap, through a 30-second recording that also writes ProRes RAW HQ (about
3.9 Gbit/s) to the SSD. The drops counted (`OutOfBuffers`, `FrameWasLate`) fall outside the recording, while the
session starts, except one frame in the 5-second run with the writer. Where it fell was not recorded; the app
copies five frames to the SSD while it records (frames 0, 1, 2, 30, 60), which a recorder would not.

### The frames: format

**`'btp2'`, worked out from the dumps and confirmed against Apple's own encoder:**

- Rows of 4224 sensels in **6336 bytes**: 12 bits each, no padding (the buffer is 64 bytes longer than the rows).
- **Two sensels in three bytes:** byte 0 is the first sensel's bits 11–4, byte 1 the second's bits 11–4, byte 2 holds
  their bits 3–0, the first sensel's in its low half. (The layout MIPI calls RAW12.) Found by smoothness: of six
  candidate layouts this is the only one whose same-colour neighbours are smooth and whose values sit above the
  black level; with the nibbles swapped the picture is rougher than with no low bits at all.
- **Bayer pattern 3, BGGR** (blue at the top-left sensel); `ProResRAW_BayerPattern` 3 is attached to each buffer.
- **Linear, black 16, white 4095** (`ProResRAW_BlackLevel`, `ProResRAW_WhiteLevel`).
- **Already white-balanced**, as ProRes RAW is (PLAN.md §4.7): the white-balance factors attached
  (`ProResRAW_WhiteBalanceRedFactor`, `…BlueFactor`, `…CCT`) describe the balance; a picture developed without them
  has natural colours, one developed with them has a strong magenta cast. The `ProResRAW_ColorMatrix` (nine
  little-endian `f32`) takes white-balanced camera RGB to XYZ: its rows sum to D65 white (0.9505, 1.0, 1.0888).
- Each buffer also carries `ProResRAW_GainFactor` (about 3.5–3.8 here) and the ISP's metadata (exposure, gains,
  temporal noise reduction strength, binning).

**Confirmed against Apple's encoder:** `raw.mov` (ProRes RAW HQ, `aprh`, written by `AVAssetWriter` from the same
buffers) decoded by the clean decoder (`tonality-nle-prores-raw`), fitted to the dumps of the same five frames:

- the movie's sensel = **15.996 × the dump's value + 0.1** (that is 16 ×: black 16 → 256, white 4095 → 65,520, the
  decoder's scale), with the four Bayer sites alike to 0.01 % and no bias at any level;
- the dumps unshifted fit 25 to 45 times better than shifted by one sensel in any direction, so the placement is
  exact;
- the movie's header says pattern BGGR and white-balance factors 1, like the buffers.
- What ProRes RAW HQ loses, measured on the way: under 0.2 of a 12-bit step (RMS) in the shadows, about 0.35 % of
  the value near white.

### The encoder

VideoToolbox, HEVC Main 10, hardware encoder required; 240 synthetic frames at each size, as fast as accepted.

| Size | As first run (`RealTime` off) | `RealTime` on | Speed before quality | Two sessions at once (together) |
|---|---|---|---|---|
| 4224 × 3024 | 47.3 fps | **87.9 fps** | 94.9 fps | 45.8 fps |
| 4032 × 3024 | 49.5 fps | 91.9 fps | 99.1 fps | 47.9 fps |
| 3840 × 2160 | 71.3 fps | 129.9 fps | 138.2 fps | 68.8 fps |

- **Open gate at 60 fps fits**, with half as much again in hand, in real-time mode. Without it the encoder works at
  about 600 million pixels a second, too slow; with it, about 1,100 million.
- **One encoder:** two sessions share it (together no faster than one).
- Synthetic frames say nothing about the bit rate real pictures need; the recorder will measure it.

### What this settles, and what it leaves

- **The capture and the encoder allow the recorder** (below): frames in memory at 60 fps, uncompressed, in a
  format we can read; an encoder fast enough. Left to measure on the phone: our GPU develop at 12.8 MP beside the
  encoder, heat over minutes, and memory. The develop is the doubt: see [the GPU's budget](#the-gpus-budget).
- **Apple's ProRes RAW writer needs the movie metadata** the data output recommends: without it `AVAssetWriter`
  refuses to start (`-11875`, missing ISO, white balance, and the white-balance colour matrices). The first run
  failed on this; the app was fixed.
- **4224 × 2240 at 120 fps** on the main camera is a second open-gate-width format, for slow motion.

## The recorder this points to

Bayer frames from the data output → developed on the GPU by Tonalité's RAW pipeline (highlight reconstruction,
demosaic, colour), its WGSL turned into Metal by naga, as PLAN.md §5 plans anyway → encoded by VideoToolbox →
written with sound. About 100–200 Mbit/s instead of 2.7 Gbit/s: 15 to 25 times smaller, internal storage enough.

What it writes is the owner's choice, later:

| | Keeps | Others can open it |
|---|---|---|
| HEVC 10-bit, Apple Log 2 | most of the range; white balance fixed at capture | yes |
| HEVC 10-bit, camera colour before white balance under our own log curve (the server's RAW-proxy form, PLAN.md §4.8) | white balance and exposure adjustable in Tonalité NLE | flat without our metadata |
| ProRes 422 HQ or LT | as Apple Log 2, intra-frame | yes; only 3 to 6 times smaller than RAW |

### Built (2026-12-09), and tested without the phone

The whole path exists and runs on the Mac; on the phone it is test 4 of OpenGateLab, first run on 2026-12-09 (“On the phone”, below).

| Piece | What it does |
|---|---|
| `shaders/raw/btp2.wgsl`, `shaders/ios/btp2_mosaic.wgsl` | The `'btp2'` layout above, as WGSL: one frame's rows (bound as 32-bit words) → the mosaic, cropped by one sensel from the top left so that BGGR becomes the RGGB Tonalité's Bayer path expects: 4222 × 3022. |
| Tonalité's ingest | The arithmetic `tonality_engine::ingest::Ingest::demosaic` runs for a Bayer sensor, with its sizes and uniforms: normalisation and hot pixels, the highlight-reconstruction pyramid, RCD. White-balance factors 1 (the frames arrive balanced). Either as Tonalité's own passes, or (the default) in fewer passes that work a tile at a time in workgroup memory and give the same pixels to the bit ([the GPU's budget](#the-gpus-budget)). |
| `shaders/video/hlg.wgsl`, `shaders/video/hlg_block.wgsl`, `shaders/ios/hlg_biplanar.wgsl` | Camera RGB → BT.2020 through the frame's own matrix, scaled by its gain → the BT.2100 HLG curve → Y′CbCr (BT.2020, narrow range, 10 bits), written straight into the planes of the encoder's buffer: 4:2:0 (P010) for HEVC, 4:2:2 or 4:4:4 for ProRes (`hlg_p010`, `hlg_p210`, `hlg_p410`; the luma is the same in all three, to the bit). It leaves out three pixels at each edge: RCD's outermost two rows and columns are off colour (green 1.6–1.8 times red and blue there, against 1.0 inside: it has no neighbours), so the movie is **4216 × 3016**. |
| `crates/nle-shaders` | Composes the WGSL (Tonalité's `//! requires:`, from this repository's `shaders/` or the Tonalité submodule's), translates the twenty-nine kernels to MSL with naga 30.0.1 as wgpu does (bounds checks included; three options of its own, below), and checks in tests that the committed MSL and generated uniforms are current. `cargo run -p nle-shaders --bin nle-msl -- ios/NLEKit/Sources/TonalityMetal/Kernels` regenerates them. Several kernels come from one entry through its pipeline-overridable constants (`override`): the output in each chroma layout, and each tile optimisation switched off; the branches a constant rules out are dropped, with the workgroup memory only they used. |
| `ios/NLEKit` (`ios/OpenGateKit` until 2026-12-10) | A Swift package of four libraries ([CAPTURE.md](../CAPTURE.md)). `TonalityMetal`: the kernels compiled when first used (or ahead, `Kernels.prepare`) and dispatched by name, their uniforms filled by field name from the layouts naga reads in the WGSL (`kernels.json`), a biplanar buffer's planes as textures. `TonalityRaw`: `Btp2Frame` (a frame's description from its attachments) and `RawDeveloper` (the passes, from a `'btp2'` frame or from a decoded ProRes RAW frame's 16-bit mosaic; its precision, schedule and optimisations). `NLEVideo`: `HLG` and `HLGMovieWriter` (the biplanar buffers; HEVC 4:2:0 or 4:2:2, or ProRes 422 Proxy to 4444 XQ, HLG, with AAC or PCM sound), `MovieInfo` (a finished movie's tracks, read back) and `LivePreview`. `NLECapture`: the mosaic's codec and its quality check. And `opengate-develop`, a Mac command that runs it all on OpenGateLab's dumps. |
| OpenGateLab test 4 | The recorder: camera and microphone → develop each frame → encode in real time → `opengate.mov`, turned upright by its track's transform as the Camera app does (RAW frames are never rotated, so a take held upright is otherwise sideways). Every choice above is a setting, and the run's logs say what happened to each frame ([the test app](#the-test-app-iosopengatelab)). |

**Parity, on three frames of the 60 fps dumps:** the unpacking kernel under wgpu differs from a plain CPU unpacking
in 0 sensels; the developed frame from the Metal path (naga's MSL, compiled by Apple's compiler) is identical to
Tonalité's own ingest on wgpu, the server's path: 0 of 38,276,652 values differ at all. The tiled passes give the
same developed frame to the bit (four frames of two takes, from `'btp2'` and from the decoder's 16-bit mosaic); their
P010 output differs from the passes' only where the passes round the developed frame to 16-bit floats before the
output, which the tiles do not: 4 % of the luma codes by one, none by more.

**A still developed this way** (`opengate-develop still`) looks natural: white balance as the phone set it,
highlights reconstructed, HLG HEIC for an HDR screen and a tone-mapped PNG.

**A whole take, on the Mac:** the 5-second 60 fps run's `raw.mov` (Apple's ProRes RAW HQ, 2.47 GB), decoded by the
clean decoder on its GPU path and developed from its 16-bit mosaic by
`opengate-develop movie --sensels 256:65520 --rotate 90`:

| | |
|---|---|
| Frames | 301 of 301, 60.00 fps, 5.017 s |
| Movie | HEVC Main 10, 4216 × 3016, tagged BT.2020 / HLG / BT.2020, narrow range; upright in a player (track transform `[0 1 −1 0 3016 0]`) |
| Size | 66.9 MB, 106.6 Mbit/s (150 asked; the Mac's software encoder chose less): **37 times smaller** than the RAW |
| Time | 1.6 s a frame, nearly all the Mac's software encoder; the develop's GPU time 44.8 ms a frame, beside the decoder's 119 ms |
| Extra | VideoToolbox adds Dolby Vision metadata, profile 8.4 (an HLG base layer with an RPU), as the iPhone's own HDR videos carry; a player without Dolby Vision shows the HLG |

Here one description, the first frame's matrix and gain, serves the whole take (the movie's frame headers carry the
same, to the bit); the recorder uses each frame's.

The first version of this movie took the decoder's mosaic through a 12-bit repack (`(v + 8) / 16`, back to
`'btp2'`). Developed from the 16 bits instead, the first frame differs from it by 5 × 10⁻⁵ on average (camera RGB, 1
at the clip level), in 0.1 % of its pixels by more than 1/1024, and not at all in clip coverage; the movie is the
same size. The phone's frames hold 12 bits, so what the other four add is the codec's error, not the scene's.

**The clean decoder on Metal**, its first run there (wgpu 30 on the Mac's AMD Radeon Pro 5500M): its self-test
grants both arithmetics, exact and the adapter's own, with the entropy code decoded on the device, and every frame
of the take came out identical to its CPU path. Here it is the slower path: 119 ms a frame with the read back,
against 28 ms for the CPU path alone (50 ms while the encoder runs). wgpu gives this adapter no timestamps, so the
split between entropy decoding and the pixel stages is not measured.

### The GPU's budget

On the Mac's GPU (AMD Radeon Pro 5500M, 192 GB/s), `opengate-develop profile` on a 60 fps frame. "MB" counts each
bound texture once, the least a pass can move. Each pass alone runs in a command buffer of its own, which varies by
up to a millisecond from run to run; the frame in one command buffer is steady to 0.1 ms.

**As Tonalité's passes** (`--schedule passes`), when first measured:

| Pass | ms | MB | GB/s | |
|---|---|---|---|---|
| `btp2_mosaic` | 0.83 | 70 | 85 | this project |
| `ingest_normalize` | 10.96 | 102 | 9 | Tonalité; 1.62 ms with the change below |
| `hilite_half` | 0.64 | 102 | 160 | Tonalité |
| `hilite_reduce` (11 levels) | 2.91 | 85 | 29 | Tonalité |
| `hilite_assemble` (11 levels) | 4.19 | 153 | 37 | Tonalité |
| `hilite_doub` | 0.95 | 153 | 162 | Tonalité |
| `rcd_conv` | 6.57 | 204 | 31 | Tonalité |
| `rcd_green` | 1.98 | 204 | 103 | Tonalité |
| `rcd_rb_diag` | 3.32 | 357 | 108 | Tonalité |
| `rcd_rb_green` | 5.26 | 459 | 87 | Tonalité |
| `hlg_p010` | 0.97 | 140 | 145 | this project |
| **A frame, in one command buffer** | **39.1** (24.4 now) | **2,031** (1,980 now) | | |

**A tile at a time** (the default, `RawDeveloper.Schedule.tiles`): the same arithmetic in six kinds of pass instead
of eleven, keeping what one step hands the next in workgroup memory, the way vkdt's RCD fill does, and reading back
nothing full-size it can avoid. The developed pixels are the passes' to the bit (above). The kernels are Tonalité's
(its branch `perf/rcd-fill-tile`, where its tests validate them; its worker and browser do not run them yet), except
the two that read `'btp2'` or write P010:

| Pass | ms | MB | In place of |
|---|---|---|---|
| `btp2_normalize_half` (this project; `normalize_half` for the decoder's mosaic) | 1.75 | 121 | `btp2_mosaic`, `ingest_normalize`, `hilite_half`: the tile's sensels unpacked and normalised once into workgroup memory, where the hot-pixel test finds its neighbours and half its 2 × 2 blocks; neither the 16-bit mosaic nor the normalised one is read back |
| `hilite_reduce_tile` (11 levels) | 0.68 | 85 | `hilite_reduce`: each tap's desaturation computed once, not once for each of the six or so pixels that read it (2.9 → 0.7 ms) |
| `hilite_assemble` (10 levels) | 0.68 | 38 | the same pass, less its finest level |
| `hilite_doub_assemble` | 1.69 | 166 | `hilite_assemble` at the finest level and `hilite_doub`: doub reads that level one pixel to one block, so each invocation assembles its own pixel and the level is never written |
| `rcd_conv_tile` | 4.84 | 153 | `rcd_conv`: the tile's samples loaded once; each high-pass computed once for the three pixels that share it; the diagonal discriminator and the low-pass green, which exist at red and blue pixels only, together in one half-width texture |
| `rcd_hlg_p010` (this project) | 8.27 | 191 | `rcd_green`, `rcd_rb_diag`, `rcd_rb_green` and `hlg_p010`: RCD's fill a 32 × 32 tile at a time, green, red and blue in workgroup memory, and the output from there; nothing full-size is written but the P010 planes |
| **A frame, in one command buffer** | **15.1** | **755** | |

- **Normalisation was seven times slower than it needs to be**, and the cause is the translation, not the work:
  `colour_at` takes the 6 × 6 colour pattern by value, so naga's MSL copies the 144-byte array into each pixel's
  private memory five times and indexes it at run time, which spills. Reading it in place (`P.pattern[k.x][k.y]`,
  with a `pattern_slot` helper in `ingest/common.wgsl`) takes the pass from 10.96 to 1.62 ms and the frame from 39.1
  to 30.7 ms, with output identical to the bit on Metal and on wgpu (three frames). It is a change to Tonalité, and
  likely helps its server and browser too (SPIR-V needs the same copy): **proposed to Tonalité as
  [pull request #35](https://github.com/LeoSavard/tonality-editor/pull/35)**; once it is merged, the submodule moves
  to it and `nle-msl` regenerates the kernels. No other recorder kernel copies an array this way.
- **Three of naga's MSL options are off** (`crates/nle-shaders/src/msl.rs`), with the output unchanged: zeroing
  workgroup memory (naga does it from one invocation of each workgroup: 190 ms for the fill, whose every array is
  written before it is read), and bounding loops and checking integer division (they kept Apple's compiler from
  unrolling: about 4 ms a frame). Workgroup arrays become threadgroup arguments in the MSL, whose sizes `kernels.json`
  records and `Kernels` sets, as wgpu does.
- **What is left is mostly arithmetic.** The two RCD passes move 25–45 GB/s of the Radeon's 192; with every mosaic
  read in the fill sent to one texel it still takes 7.2–7.7 ms. Its time splits about evenly between loading the
  tile, green, the colour red and blue pixels lack, and the colour and HLG output.

**Each optimisation can be switched off** (`RawDeveloper.Optimisations`, `opengate-develop --off …`, test 4's
settings), to measure on the phone what it saves there; the pixels are the same either way, to the bit (every
combination, both schedules, four frames of two takes). On the Mac, frame 30 of 083834:

| Switched off | Frame | MB | Kernels instead |
|---|---|---|---|
| nothing (the default) | 15.4 ms | 755 | |
| highlights: reduce tiled, finest level assembled in doub | 18.6 ms | 857 | `hilite_reduce`, `hilite_assemble` at every level, `hilite_doub` |
| fused input: unpack, normalise and halve in one pass | 16.4 ms | 857 | `btp2_mosaic`, `ingest_normalize`, `hilite_half` |
| packed RCD: discriminator and low-pass in half a texture | 15.6 ms | 857 | `rcd_conv_tile_wide`, `rcd_hlg_p010_wide` (full width, zeros at green) |
| shared filters: high-passes once for each centre | 15.0 ms | 755 | `rcd_conv_tile_direct` (each pixel's discriminators from its own samples) |
| all four | 19.6 ms | 1,061 | |
| tiles (RCD's fill as passes, the other two kept) | 20.2 ms | 1,776 | `rcd_conv`, `rcd_green`, `rcd_rb_diag`, `rcd_rb_green`, `hlg_p010` |
| tiles and all four: Tonalité's passes | 24.4 ms | 1,980 | |

On the Radeon the shared filters cost 0.3 ms rather than save it: its arithmetic is cheap next to the workgroup
memory and the barrier they need. Apple's GPUs keep workgroup memory on the core, so the phone may answer
differently; test 4 says. The output's chroma layout costs nothing measurable: 4:2:2 15.3 ms, 4:4:4 15.4 ms (38 MB
more).

**16-bit intermediates** (`RawDeveloper.HalfFloats`, `opengate-develop --half pyramid,rcd,mosaic|all`): the kernels
compute in 32 bits either way; Metal rounds what they store. The default stays 32 bits, as Tonalité; the choice is
the owner's (A/B stills: frame 30 of 083928, `ab-16bit/` beside the developed takes in `testdata/cache/`).

| Kept in 16-bit floats | Frame | MB | P010 luma codes changed (four frames) |
|---|---|---|---|
| nothing (the default) | 15.1 ms | 755 | |
| the highlight pyramid | 14.8 ms | 636 | 0.01 % of them, nearly all by one |
| and RCD's discriminators and low-pass green | 14.1 ms | 534 | 0.5 %, nearly all by one |
| and the mosaic, normalised and reconstructed | 13.6 ms | 406 | 4 % by one; 2 in 100,000 by 4 or more, up to 72, in fine detail, where a rounding flips RCD's choice of direction |

- **Memory on the phone.** The iPhone 17 Pro's memory gives about 76 GB/s at its peak (LPDDR5X-9600, 64 bits),
  shared with the camera, the encoder and the CPU. At 755 MB a frame the develop needs 23 GB/s at 30 fps and 45 GB/s
  at 60; at 406 MB, 12 and 24. Test 4 measures the A19 Pro on a camera frame before its take: its own setting, and
  (when asked) each precision and each optimisation off; Apple's GPUs compress some textures, so the phone may move
  less than this count.
- **Still possible, not tried:** skipping highlight reconstruction on a frame with nothing clipped (about 400 MB at
  full precision, at the cost of an uneven frame time); RCD's fill on larger tiles (less work repeated at tile edges,
  more workgroup memory); in this project, recording open gate at 30 fps through the full develop, and at 60 through
  something lighter, or as RAW.

### Codecs

HEVC is what the research is after; test 4 also offers what the phone's other encoder, its ProRes engine, makes from
the same developed frames: no motion search, so less work and less heat for the encoder, at a fixed rate for each
size several times HEVC's. The Mac's writer made 20 frames of the 60 fps takes in each (`opengate-develop movie
--codec`, the same picture in each, HLG BT.2020 tags written):

| Codec | Chroma | MB a frame | Mbit/s at 30 fps | at 60 fps | Of ProRes RAW HQ's rate |
|---|---|---|---|---|---|
| HEVC Main 10 | 4:2:0 | (the rate asked) | 100–400, a setting | | 2–10 % |
| HEVC Main 4:2:2 10 | 4:2:2 | | | | refused by the Intel Mac's writer; the phone is asked |
| ProRes 422 Proxy | 4:2:2 | 1.18 | 283 | 567 | 14 % |
| ProRes 422 LT | 4:2:2 | 2.48 | 595 | 1,190 | 30 % |
| ProRes 422 | 4:2:2 | 3.81 | 914 | 1,828 | 46 % |
| ProRes 422 HQ | 4:2:2 | 5.71 | 1,370 | 2,740 | 69 % |
| ProRes 4444 | 4:4:4 | 8.76 | 2,103 | 4,206 | 106 % |
| ProRes 4444 XQ | 4:4:4 | 12.98 | 3,115 | 6,230 | 158 % |

ProRes RAW HQ, from test 2: 2.47 GB for 5 s at 60 fps, 3,950 Mbit/s. So ProRes 422 HQ keeps two thirds of RAW's
size and ProRes 4444 none of its saving; Proxy and LT are the ProRes that is smaller by much. Test 3 now times each
codec's encoder on the phone at the output's size, and test 4 records with any of them.

### On the phone (2026-12-09, evening)

The owner ran test 3 and 25 takes of test 4, each 60 s of 4216 × 3016 HLG with 24-bit PCM sound: one take at 60 fps
and one at 30, the codec sweep, the develop sweep (stopped by the system at its seventh take, below) and the HEVC
rate sweep: 25 minutes of recording over an hour and three quarters, the last hour and a quarter of it on the
charger. Copies of the run folders are in the Mac's `testdata/cache/`.

**What a frame costs at full speed.** Before each take, test 4 times its develop on a camera frame
(`profileBeforeTake`). That is a burst of a few frames, which the phone runs at full speed however hot it is (below),
so it compares settings fairly. On the A19 Pro:

| Setting | Frame | Against the default |
|---|---|---|
| the default: 32 bits, every optimisation | 19.6 ms | 19.3–20.2 ms over the evening |
| 16-bit pyramid | 18.8 ms | −4 % |
| and RCD's | 18.6 ms | −5 % |
| 16 bits throughout | 18.1 ms | −8 % |
| highlights off | 24.1 ms | +23 % (Mac +21 %) |
| fused input off | 21.0 ms | +7 % (Mac +6 %) |
| packed RCD off, shared filters off, the passes | not measured | the sweep stopped before them |

Pass by pass, the default with 4:2:2 output (ms; the Mac's from the table above, each pass in a command buffer of its
own):

| Pass | Phone | Mac |
|---|---|---|
| `btp2_normalize_half` | 1.95 | 1.75 |
| `hilite_reduce_tile` (11 levels) | 1.24 | 0.68 |
| `hilite_assemble` (10 levels) | 0.75 | 0.68 |
| `hilite_doub_assemble` | 3.07 | 1.69 |
| `rcd_conv_tile` | 3.61 | 4.84 |
| `rcd_hlg_p210` (the Mac's: `rcd_hlg_p010`) | 9.11 | 8.27 |

RCD's fill is close to half the frame on both GPUs. The output's chroma layout costs nothing measurable here either
(`rcd_hlg_p010` 9.00 ms).

**What it costs for a minute: the phone slows down.** The GPU's time for each frame during the takes, averaged over
three ten-second spans:

| Take | Heat (start → end) | Battery | 0–10 s | 25–35 s | 50–60 s | Frames kept |
|---|---|---|---|---|---|---|
| 60 fps, the evening's first | nominal | 35 %, not charging | 21.0 | 25.5 | 27.5 ms | 2,425 of 3,599 |
| 30 fps, a minute later | nominal | | 20.0 | 25.2 | 29.5 ms | 1,797 of 1,800 |
| the codec sweep, 8 takes, 30 s apart | fair (one take briefly serious) | 30 → 20 % | 19.6–20.0 | 26–36 | 34–39 ms | 1,542–1,754 |
| the develop sweep's 16 bits throughout | fair → serious | 15 %, charging from here on | 18.3 | 23.5 | 32.5 ms | 1,800 |
| the HEVC rate sweep, takes 3–8 | serious | 30–45 % | 84–110 | 82–86 | 82–87 ms | 677–732 |

- **From cool, a frame takes half as long again within a minute of steady work**, with the phone's heat state
  still "nominal": 20 → 30 ms a frame at 30 fps, 21 → 28 ms at 60 with the GPU busy all the time (so this is heat,
  not the GPU idling between frames). A frame must take 33 ms or less at 30 fps: the full develop keeps every frame
  for about a minute from cool, and drops some from then on. At 60 fps it never keeps up: about 40 frames a second,
  falling. No take was longer than a minute, so where the speed settles is not known.
- **Hot and on the charger**, after an hour of takes, the GPU ran at a quarter of its speed: 82 ms a frame, 12
  frames a second kept of 30. The profile just before each of those takes still said 19.3 ms. The phone runs a
  burst at full speed and slows the GPU within a few seconds of steady work: 44, 74, 101, 125, then 80 ms in the
  first five seconds of one take. **So the profile is the measure of a setting, and a long take is the measure of
  what can be recorded.**
- **A pause restores the burst:** the two takes that began straight after the take before started at 30 ms; those
  after the sweep's 30-second cool-down started at 20.
- **The heat confounds every comparison between these sweeps' takes:** the codec and HEVC rate sweeps' GPU times
  follow the order of the takes, not the codec or the rate. The phone's heat state is coarse (the GPU halved its
  speed within "nominal"). The sweep's cool-down now waits until the phone is as cool as when the sweep began, ten
  minutes at most, and the sweep says when the phone is charging.

**The encoder costs nothing visible.**
- No take dropped a frame for the writer: every drop was the GPU's.
- Appending a frame took under 1 ms at p95, 2.8 ms at most.
- A frame reached the developer 18–25 ms after its capture.
- The sound was never refused: about 2,608 buffers a take.
- Every codec ran in hardware, HEVC 4:2:2 included (which the Intel Mac's writer refuses).

Test 3, at 4216 × 3016 with synthetic frames, in frames a second:

| Codec | The session's defaults | Real-time mode |
|---|---|---|
| HEVC 4:2:0 | 47 | 88 (95 with speed before quality, at 4224 × 3024) |
| HEVC 4:2:2 | 47 | 86 |
| ProRes 422 Proxy, LT, 422, HQ | 218–220 | 91–103 |
| ProRes 4444, 4444 XQ | 146 | 61–65 |

Two HEVC sessions at once share the one encoder (46 frames a second together). What the takes wrote, per frame kept:

| Codec | MB a frame, phone | Mac | Mbit/s at 30 fps |
|---|---|---|---|
| HEVC 4:2:0 or 4:2:2 at 400 Mbit/s | 1.64–1.72 | | 394–413 |
| ProRes 422 Proxy | 0.83 | 1.18 | 200 |
| ProRes 422 LT | 2.46 | 2.48 | 589 |
| ProRes 422 | 3.68 | 3.81 | 883 |
| ProRes 422 HQ | 5.38 | 5.71 | 1,292 |
| ProRes 4444 | 8.72 | 8.76 | 2,092 |
| ProRes 4444 XQ | 13.34 | 12.98 | 3,201 |

HEVC's rate is a rate a second, so a take that dropped frames gave each frame it kept more: the rate sweep, which
ran hot (12 frames a second kept), compares neither rates nor speed before quality, and is to be done again cool.

**Memory.** Each take left about 280 MB behind when it ended: the recorder (capture session, developer, writer and
their buffers) was never freed. The develop sweep's seventh take (packed RCD off) began with 2.9 GB in use, 621 MB
left and a memory warning, and the system stopped the app before its first frame; its movie is empty. Fixed the same
evening: a take now stops and empties its capture session and frees its developer, writer and kernels when it ends,
and its log counts the recorders alive and the memory in use.

**What this says.**
- The limit for a take longer than a few seconds is the GPU's sustained speed, which heat sets: the encoders, the
  writer and the memory have room to spare.
- For 30 fps that holds, the develop must cost less. 16 bits throughout saves 8 % at full speed, and gave the only
  take of the evening with every frame kept, but it was not cooler than its neighbours, so that is not conclusive.
  RCD's fill (`rcd_hlg_p210`, 9.1 ms) is the place to look first.
- 60 fps open gate through the full develop is out of this phone's reach.
- ProRes does not lighten the GPU's work; it only changes the size. HEVC 4:2:2 records at 400 Mbit/s in hardware.

**Next on the phone,** with the fixed build (installed 2026-12-09), on battery and cool:
1. the develop sweep again, for its last three settings and now cooled between takes;
2. a long take, 10 minutes at 30 fps, with the default and then with 16 bits throughout, to find the speed the
   phone holds;
3. the HEVC rate sweep again, cool, so that no frame is dropped.

### The camera screen on the phone (2026-12-10)

The owner opened the camera screen three times, one after another, on battery (50 → 44 %), each time at 60 fps
with HEVC 4:2:2 at 150 Mbit/s and one take: 74 s and 33 s with Tonalité's passes (tiles off: 37 ms a frame at full
speed), then 7.5 minutes with tiles, every optimisation and the 16-bit pyramid (19.0 ms at full speed). Copies are
in the Mac's `testdata/cache/`.

**The long take, in developed frames a second:**

| From the take's start | Developed a second | GPU a frame | Heat |
|---|---|---|---|
| 0–10 s | 44 | 22.7 ms | nominal |
| 20–30 s | 25 | 39.6 ms | nominal |
| 40–60 s | 23 | 44 ms | fair from 52 s |
| 2 min to the end (7.5 min) | 19–20 | 50–53 ms | fair |

- **With the camera screen, the phone held 20 developed frames a second**, a third of the 60 asked. At 30 fps it
  would have kept about two of every three. The first minute slowed further than without the screen: test 4's
  60 fps take of 2026-12-09 went from 21 to 27.5 ms a frame over its minute, this one from 22.7 to 44.
- **Every pass slowed alike**, 2.4 to 3.2 times (from the passes timed every 30th frame): the GPU's clock was
  lower, not one pass slower. The normalisation, which mostly moves memory, slowed the most.

  | Pass | Full speed | Mean over the take |
  |---|---|---|
  | `btp2_normalize_half` | 1.83 | 5.76 ms |
  | `hilite_reduce_tile` | 0.98 | 2.44 ms |
  | `hilite_assemble` | 0.72 | 2.15 ms |
  | `hilite_doub_assemble` | 2.83 | 7.07 ms |
  | `rcd_conv_tile` | 3.57 | 9.31 ms |
  | `rcd_hlg_p210` | 9.07 | 21.66 ms |
  | the frame | 19.0 | 48.4 ms |

- **Why it slowed further is not settled.** It may be the screen and the preview, or a phone already warm: the
  two sessions before had kept the GPU busy for about two of the three minutes before this one. The preview's own
  cost could not be read: its command buffers overlap the develop's on the GPU, so their spans (about 50 ms)
  include the develop's work, and the tick's `gpuBusyPercent`, which added the spans up, read 195–200 %. It is
  now their union, and the sum is kept as `gpuSpanSumPercent`. The `screen-cost` plan separates the causes (the
  test app, 6).
- **The screen** showed 16–20 frames a second: every frame developed, less about 2.5 a second skipped while two
  previews were still on the GPU. The main thread's longest stall grew from 33 to about 110 ms over the take.
- **The rest had room:** about a quarter of a CPU core, 1.5 GB of memory at most with 2 GB left, no frame refused
  by the writer, the sound whole, the movie at 152 Mbit/s for 150 asked.
- **Why the movies look choppy:** a frame is dropped whenever the GPU is still busy, so the frames kept come at
  uneven times (20 a second, at irregular intervals, for 60 asked). Dropping by rule, at a steady rate the phone
  holds, would play evenly.
- **Lost:** the long session's `log.txt` and its last events. Going to the background ends a take, as designed,
  and the system then stopped the app before the session closed. Now the event log is flushed, and `log.txt`
  written, at each take's end and when the app leaves the screen.
- **The first codec sweep of 2026-12-09 had crashed** during its second take: an event held a NaN, on which
  JSONSerialization raises an exception nothing catches (the phone's crash report, read over the network with
  `devicectl`). NaN and infinity are now written as null.

### What the screen costs, and the worst case (2026-12-10, night)

By the autopilot, the phone on its MagSafe charger (the owner's choice: people who record something this demanding
will have power in), still, the SSD in it, battery 40 → 60 %. The `smoke` plan, then `screen-cost`: five takes of
five minutes at 30 fps, HEVC 4:2:2 at 150 Mbit/s, the default develop (32 bits, tiles), 20 minutes between takes.
On the charger the phone never got back to "nominal": every cool-down ended at "fair", and every take was at
"serious" within about a minute. A frame took 20.1–20.6 ms at full speed, timed before each take.

| Take | Developed, over the take | 1st minute | 5th minute | GPU a frame, 5th minute |
|---|---|---|---|---|
| developed preview, waveforms | 59 % | 25.4 a second | 11.9 | 82 ms |
| developed preview, no waveforms | 65 % | 25.9 | 13.1 | 75 ms |
| the camera's preview | 66 % | 26.6 | 13.7 | 73 ms |
| no preview | 63 % | 26.9 | 11.6 | 88 ms |
| test 4, no camera screen | 63 % | 26.2 | 12.8 | 75 ms |

- **The screen costs little; heat sets the speed.** The waveforms cost a few points; the camera's preview, or none,
  did no better than the developed preview without them, and test 4 with no screen at all kept the same share.
- **It never levelled off.** From 26 frames a second to 12–14 over five minutes, the GPU's time a frame from 22 to
  73–88 ms, 3.6–4.3 times its full speed, and still slowing at the end. The HEVC rate sweep of 2026-12-09, hot and
  charging, read 82–87 ms: the same floor, if it is one.
- **Every frame not developed was dropped because the GPU was busy;** the encoder, the writer, the sound and the
  memory had room, as before.
- **The night's failures were the tools', not the recorder's:** a crash on NaN at 01:22, in a build from before
  that fix; one smoke run stopped by hand to put the phone on the charger; one stuck in standby because the
  camera screen was reused from step to step (fixed: a fresh screen each step); and the Mac stopped watching at
  02:33, so the plan's results were copied from the phone the next morning. Every movie closed whole.

**Designed for the worst case (the owner, 2026-12-10).** The recorder is designed for the phone at its hottest: on
its charger, at "serious", with the camera screen showing the developed preview and waveforms, in a long take. What
that asks, from what is measured so far:

- **The floor, measured the next morning (below), is 8.8 times slower than full speed:** a frame must then cost
  about 3.8 ms at full speed at 30 fps, preview included, against 19.5–20.5 ms now.
- **The movie must play evenly whatever the heat.** When the phone cannot keep every frame, it should drop by rule,
  to a steady rate it holds, not whenever the GPU is busy.
- **The camera has its own heat ladder,** `AVCaptureDevice.systemPressureState` (nominal, fair, serious, critical,
  then shutdown, where the system stops the capture). It is now logged each second as the tick's `pressure`, with
  its causes. A recorder for the worst case must lighten its work before "critical" and close its movie whole
  before "shutdown".

### The worst case, measured (2026-12-10, morning)

The `worst-case` plan, by the autopilot, the phone on its charger and still, the screen dim (10 %), the camera
screen with the developed preview and waveforms, 30 fps, HEVC 4:2:2 at 150 Mbit/s: a heat soak (5.8 minutes of
recording, cut short when the owner left the app; the take closed whole, as designed), then two 20-minute takes
with no cool-down. The phone was at "serious" throughout both, the camera's own pressure at "serious" from the
second minute (its cause: the system's temperature), never "critical". The battery fell from 65 to 60 % on the
charger.

| Minutes into the take | Default develop (19.5 ms at full speed) | | 16 bits throughout (about 18 ms) | |
|---|---|---|---|---|
| | developed a second | GPU a frame | developed a second | GPU a frame |
| 0–1 | 17.3 | 57 ms | 6.2 | 162 ms |
| 5 | 12.1 | 81 ms | 6.2 | 160 ms |
| 10 | 8.7 | 112 ms | 6.2 | 158 ms |
| 14–20 | **5.8** | **172 ms** | **6.3** | **158 ms** |

- **There is a floor, and it is flat:** from the fourteenth minute the default develop took 172.0–172.1 ms a frame
  for six minutes, and the second take, begun hot, was on its floor from the start. The GPU looks held at its
  lowest clock: both develops run 8.8 times slower than at full speed there, and 16 bits throughout keeps its 8 %.
- **The hot phone gives about 113 ms of full-speed GPU work a second,** whichever develop: 5.8 × 19.5 and 6.3 × 18
  both make 113, about a ninth of the GPU. At 30 fps that is **3.8 ms a frame**, preview included; at 24 fps,
  4.7 ms. The develop costs five times that. A lighter load might keep the GPU off its lowest clock, so this is the
  safe side, and the number to design for.
- **Everything else had room:** the GPU busy 87–95 % with two frames in flight, a quarter of a CPU core, 2 GB of
  memory left, the writer under a millisecond a frame; every frame lost was dropped because the GPU was busy. The
  movies closed whole (11,532 and 7,504 frames of 36,000).
- **Not yet tried:** a bright screen (it was dim), a warm room, and whether a load kept to a fixed share of the GPU
  stays off the lowest clock.

**What it means.** The full develop, live, at 30 fps open gate, cannot hold on a hot phone on its charger: no
tuning finds a factor of five while keeping the highlight reconstruction and RCD. What fits the budget is the work
the GPU already does cheaply: reading the mosaic and packing it (`btp2_normalize_half`, 1.8 ms at full speed),
with the hardware encoder, which has room to spare, doing the rest. The develop would then run after the take, in
the NLE, where Tonalité's develop runs anyway. That is for the owner to decide (HANDOFF.md).

### The mosaic through HEVC: a first look on the Mac (2026-12-10)

How much a recorded mosaic would lose, against what the live recorder's own encode loses. A scratch tool (not in the
repository until a direction is chosen) unpacks a dump's 12-bit mosaic, takes each sensel through a square-root
curve into 10 bits (the step under the shot noise at every level), packs the four Bayer planes into an HEVC frame,
encodes and decodes it with VideoToolbox, and unpacks it; `opengate-develop planes --sensels` then develops the
original and the decoded mosaic alike, and the outputs' P010 codes are compared. The live path's loss is measured
the same way: the developed frame encoded as HEVC Main 10 and decoded.

- **Only part of the question can be asked here.** The Intel Mac has no HEVC 4:2:2 encoder (the planes as luma
  and chroma, in a 4224 × 1512 frame, is the phone's case), and its hardware encoder refuses 4224 × 3024. So: the
  four planes in a 2 × 2 grid of luma, 4224 × 3024, Main 10 with flat chroma, Apple's software encoder, each frame
  coded alone (no motion prediction: the hard case), whose rate control holds the rate asked only loosely.

| Frame | Mosaic path: Mbit/s at 30 fps | its output's error | Live path: Mbit/s | its error |
|---|---|---|---|---|
| day, ISO 79 | 157 | 8.8 codes RMS | 154 | 4.3 |
| | 316 | 5.3 | 315 | 2.8 |
| | 467 (the most the encoder gives) | 3.4 | 409 | 2.2 |
| night, ISO 2115, nearly all within 64 of black | 189 (the most it gives) | 11.4 | 247–362 | 9.2–7.4 |

- **In daylight the mosaic needs about two and a half times the rate for the same loss:** about 390 Mbit/s to
  match the live path at 150. The phone's HEVC encoder records 400 Mbit/s. By eye, at 1:1 the branches against the
  sky are the same; two stops brighter, the shadows of the grass show blotches and smeared fine grain.
- **At night it is worse:** the encoder will not spend more than about 190 Mbit/s on the frame, and the develop's
  gain, applied after the encode, magnifies what was lost in the shadows. By eye: the grain smoothed away, and faint
  colour blotches.
- **But in the worst case the live path keeps 6 frames of 30.** The fair comparison is the mosaic at 30 fps with
  somewhat more loss against the live path at a fifth of the frames.
- **Still to try,** best on the phone, without the camera: its own hardware encoder (the one that counts), the 4:2:2
  packing, motion prediction over real takes, a curve that gives the shadows more codes, and the GPU's cost of the
  packing when hot. ProRes RAW, Apple's hardware path, also fits the GPU's budget, at about 2,000 Mbit/s for HQ at
  30 fps: five times the size.

### The mosaic, recorded: capture now, develop later (2026-12-10)

The owner chose to try it on the phone: record the mosaic while the camera runs, and develop it on the phone when
the user chooses. It is the recorder's default now (`RecordSettings.capture`, `mosaic`); `developed` is the live
path, which the sweeps and the earlier plans keep.

| Stage | What runs | Where |
|---|---|---|
| Capture | Each 'btp2' frame's four Bayer planes are packed into a 4:2:2 10-bit video-range buffer of 4224 × 1512 (`shaders/ios/mosaic_pack.wgsl`). Luma holds the green of the even rows, then the green of the odd rows; chroma holds red and blue. Each sensel goes through a square root from six sensels below black (`mosaic_curve.wgsl`: codes 64…940 in luma, 64…960 in chroma, from 10 to 4095; "12 bits in 10: the curve", below). The hardware encoder writes HEVC Main 4:2:2 10 at 400 Mbit/s by default, with the sound, to `mosaic.mov`. | `Record.swift`, NLECapture's `MosaicPacker` |
| Beside it | `mosaic.json` (`MosaicLayout`: sizes, levels, curve, ranges, frame rate, the rotation for the developed movie). `mosaic-frames.jsonl` holds each written frame's movie time, gain and colour matrix, which the buffer cannot carry. | |
| Develop | The movie is decoded (AVAssetReader, 4:2:2 IOSurfaces). Each frame is unpacked (`mosaic_unpack.wgsl`) into the sensels the ingest reads, at 16 times the camera's levels (black 256, white 65520, the clean decoder's scale). `RawDeveloper` develops it at full precision (32 bits, tiles, every optimisation), and the result is written as HLG in the settings' format, with the sound as 24-bit PCM, to `developed.mov`. Then `develop.json`: rate, GPU times, heat, the frames developed in the background, and a timeline. | NLECapture's `MosaicDevelop`, the app's `Develop.swift` |

- **The capture's GPU work** is one pass, about 45 MB of memory traffic a frame. It runs only during a take:
  between takes nothing is developed. The camera screen shows the sensor's frame through a monitor of its own
  ("Exposing by the sensor"), or the camera's own preview if the settings ask.
- **The develop runs when the user chooses** (Develop, on the main screen: one take, or all). It asks iOS 26 for a continued
  processing task (`BGContinuedProcessingTaskRequest`, under `<bundle id>.develop.*`), so that it goes on when the
  user leaves the app, with the system's progress display.
  - The GPU's use in the background needs the entitlement `com.apple.developer.background-tasks.continued-processing.gpu`,
    and a free Personal Team cannot sign it: Xcode answers "Personal development teams … do not support the
    Background GPU Access capability". The build signs it only when asked (`BACKGROUND_GPU=1 build-and-install`,
    a paid team).
  - Without it, the GPU refuses the work in the background (`MTLCommandBufferError.notPermitted`), and so may the
    decoder and the encoder. The develop then stops, and the take starts again from its first frame when the app
    comes back. A movie cannot be appended to, so a take is developed whole.
- **Round trip on the Mac, without the codec** (`opengate-develop mosaic`, two frames of 2026-12-09): the frame
  packed, unpacked and developed, against the frame developed as it comes.
  - The square root's steps alone move 41 % of the luma codes by one, and 1.2 % by two. That is the curve's
    quantisation, at or below the sensor's noise at every level. (Since the curve's zero, 2026-12-10, evening: 32 %
    and 0.3 % on a daylight dump that gave 36 % and 0.6 % before.)
  - Some 240 isolated pixels in 12.7 million move by 16 to 300 codes: hot pixels whose value sits near the clip
    level, which the highlight reconstruction then treats differently.
  - Chroma: 83 % of the codes are unchanged, and 0.15 % move by two or more. The phone's HEVC adds its own loss on
    top (the table above).
- **What the codec loses, measured on the phone itself** (`MosaicQuality`, added 2026-12-10). While a take
  records, the recorder keeps a frame now and then as the camera gave it (the setting "reference frame every n
  frames"; `ref/frameNNNNN.bin` and `.json`, 19 MB each). The autopilot's `quality` step, or
  `opengate-develop quality` on a Mac, then develops each of them twice: as it is, and from the same frame decoded
  from `mosaic.mov` and unpacked. It compares the two outputs' 10-bit codes and writes `quality.json`: the mean,
  RMS and largest difference, the share of codes off by more than 2 and by more than 8, and luma by level (codes
  below 300, 300 to 600, above 600). The first pair is also written as HEIC stills. Any scene will do, since each
  frame is compared with itself.
- **The check, tried on the Mac** (`opengate-develop mosaic-take`, which writes a take as the phone would; the Mac
  has no HEVC 4:2:2 encoder, so ProRes 422 HQ, about 700 Mbit/s at 30 fps). Five frames of 2026-12-09's daylight
  dumps:

  | | Mean difference | RMS | Off by more than 8 | Largest |
  |---|---|---|---|---|
  | Luma | 2.5–2.9 codes | 3.4–3.9 | 3.2 % | 232–318 |
  | Chroma | 1.0–1.2 | 1.6–1.7 | 0.07 % | 111 |

  Luma by level: 3.1–3.5 codes in the shadows (62–70 % of the frame here), 1.8–2.1 in the midtones, 1.2–1.4 in the
  highlights. Without the codec, the same frames move by less than one code on average (above), so even ProRes HQ
  costs something on a mosaic, which is all fine detail and noise. The phone's HEVC at 400, 250 and 150 Mbit/s is
  what the plan `anywhere` measures. `opengate-develop develop-take` then develops such a take as the phone does,
  into its `developed.mov` (on the Mac, slowly: its HEVC encoder is software at this size).
- **A trap for the Mac's tools:** a dump (`frameNNNN.data.bin`) is 64 bytes longer than its frame, so dumps piped
  one after another must be trimmed to `bytesPerRow × height` each, or every frame after the first starts in the
  wrong place and comes out in false colours (`opengate-develop`'s header shows how).
- **Each take guards itself** (added 2026-12-10): it stops when less than 2 GB is left where it writes, or the
  battery is under 5 % and not charging; `stats.json`'s `stoppedBy` says which. The camera screen shows the space
  left as gigabytes and as minutes at the take's rate.
- **To measure on the phone:**
  - whether 30 fps holds when hot with the capture alone (it does: "The worst case, with the mosaic", below);
  - what the phone's encoder loses at 400 Mbit/s and below (above);
  - how fast the develop runs, cool and hot, and whether iOS lets it run in the background at all without the GPU
    entitlement.

  The plans are `anywhere` and `quick check`, which need no Mac, charger or SSD (the test app, below), and
  `mosaic`, at the desk: one minute captured and developed by the autopilot, then twenty minutes left for the owner
  to develop by hand.

### 12 bits in 10: the curve (2026-12-10, evening)

The capture stage puts each 12-bit sensel into a 10-bit code. Which curve keeps the most of the mosaic: a log curve,
as cameras record video, or a curve shaped by the sensor's noise? Measured on the Mac with 2026-12-09's dumps (two
daylight runs at ISO 77 and 85, night runs at ISO 651 and 5204, three consecutive frames each). A scratch tool (not
in the repository) packed each frame through each curve, coded it, decoded it and measured the loss in the mosaic;
`opengate-develop planes --sensels` then developed it, to measure the loss in the HLG output too.

- Codecs: ProRes 422, LT and Proxy, Apple's, in the recorder's exact 4:2:2 layout (430, 300 and 135 Mbit/s here at
  30 fps). Apple's software HEVC Main 10, with the four planes as a 2 × 2 grid of luma, with motion prediction over
  the three frames.
- Neither encoder holds the rate exactly, and the curve changes what a frame costs. So curves are compared at the
  same actual rate, each one's error interpolated between its operating points.

**What the curve must do here.**
- Cost one cheap pass on a hot phone: the worst case leaves 3.8 ms of GPU a frame, packing included.
- Bring white back as white. The highlight reconstruction clips at 0.98, and near-clip values that move change what
  it does.
- Stay neutral to the grade. The take is developed later, its exposure and white balance free to move: the curve
  is storage, not a look.
- Hold up at night. At ISO 5204 the frame's gain is 12: the whole picture lies within about 40 DN of black, and the
  develop magnifies it twelve times.

**The sensor's noise, measured.** For each 16 × 16 block of each Bayer plane, the variance left after a fitted plane
(one frame) and the variance between consecutive frames, over the quietest 5–20 % of blocks at each level:

| Run | Variance at black (DN²) | Growth with level, a (DN² per DN) | r / a (DN) |
|---|---|---|---|
| Daylight, ISO 77–85 | 0.38–0.50 | about 0.035–0.07 (blurred by texture and motion) | 6–13 |
| Night, ISO 5204 (still: one frame and two frames agree) | 0.95 | 0.15 | 6.3 |
| Night, ISO 651 (textured: frame to frame only) | about 1 | about 0.04 | about 25 |

The frames are quieter than a raw sensor this size should be (by day, 3–5 DN² at 215 DN), so the 'btp2' frames are
probably already lightly processed. Ten bits are then not lavish. From black to white the daylight frame holds about
545 distinguishable levels (one noise σ wide), against 877 codes.

**The two families.**

| | Log, ln(x + k) | Square root, √(x + k) |
|---|---|---|
| Idea | the same number of codes in every stop | as many codes in each stop as the noise lets it hold; with k = r / a, the generalised Anscombe transform: noise of variance r + a·x becomes constant |
| Used by | video and cinema logs, made for developed pictures: Apple Log about 87 codes a stop in 10 bits, S-Log3 79, LogC3 78, LogC4 66. Apple's ProRes RAW curve on this iPhone (the decoder's specification, §8, clip C024) is also log above about 60 DN, finest at black, over 16 bits | Nikon's lossy NEF (12 bits into 683 levels), square-root coding of photon-counting instruments; this recorder since 2026-12-10, midday |
| In the shadows | many codes on levels the noise blurs (about 80 for the stop from 4 to 8 DN, which holds about 5) | about as many as there are levels |
| Near white | too few: about 72 codes for the top stop, which holds about 167 | about 255 |

Hybrids lie between them: a square root up to a knee, a log above it with the same slope (HLG's construction).

Each curve's step in 10 bits, in DN, against the sensor's noise σ (daylight; ISO 5204 in brackets):

| Level above black (DN) | 0 | 16 | 256 | 1024 | 4079 |
|---|---|---|---|---|---|
| Noise σ | 0.67 (0.97) | 1.1 (1.9) | 3.6 (6.3) | 7.2 (12) | 14 (25) |
| √sensel (the curve until now: k = black = 16) | 0.58 | 0.83 | 2.4 | 4.7 | 9.4 |
| √(x + 6), chosen | 0.36 | 0.68 | 2.4 | 4.7 | 9.3 |
| √(x + 6), log above 256 | 0.21 | 0.41 | 1.4 | 5.6 | 22 |
| ln(x + 16) | 0.11 | 0.22 | 1.8 | 7.0 | 28 |
| ProRes RAW's curve in 10 bits | 0.04 | 0.31 | 3.0 | 8.6 | 24 |

**Through the codecs.** Below, each curve's error against the curve until now, at the same actual rate: below 1 is
better. The mosaic's error is taken over the noise σ of each level band (shadows: up to 64 DN; highlights: 256 DN
and up). The developed error is in HLG output codes, at the develop's own exposure and two stops brighter. Ranges
cover the four scenes, ProRes from 150 to 420 Mbit/s and HEVC at 280.

| Curve | Mosaic: whole | shadows | highlights | Developed: as shot | two stops brighter | brightest output (≥ 600) |
|---|---|---|---|---|---|---|
| √(x + 6), chosen | 1.00–1.03 | 0.95–1.03 | 1.00–1.06 | 0.98–1.02 | 0.96–1.00 | 0.99–1.09 |
| √(x + 2) | 0.99–1.08 | 0.94–1.08 | 1.00–1.10 | 0.97–1.00 | 0.95–1.00 | 0.99–1.27 |
| √(x + 30) | 0.99–1.02 | 1.00–1.05 | 0.94–1.00 | 1.00–1.03 | 1.00–1.04 | 0.81–1.00 |
| √(x + 6), log above 1024 | 1.02–1.08 | 0.89–1.04 | 1.06–1.20 | 0.94–1.01 | 0.93–0.99 | 0.96–1.27 |
| √(x + 6), log above 256 | 1.02–1.22 | 0.78–1.02 | 1.14–1.72 | 0.92–0.98 | 0.87–0.97 | 0.98–1.61 |
| ln(x + 16) | 1.01–1.55 | 0.48–1.03 | 1.19–2.51 | 0.95–1.06 | 0.78–0.96 | 1.01–2.44 |
| ln(x + 4) | 1.08–1.92 | 0.41–1.09 | 1.25–3.21 | 0.95–1.21 | 0.80–0.95 | 1.07–3.15 |
| ProRes RAW's curve | 1.11–2.01 | 0.65–1.15 | 1.20–3.26 | 0.95–1.31 | 0.88–1.02 | 1.07–3.39 |

- **The square root was already the right curve.** Every offset from 2 to 30 DN is within a few per cent of it:
  near the optimum, the curve hardly matters.
- **Log curves move the codec's loss into the highlights.** They halve it in the deep shadows, and that pays only
  when the shadows are lifted. Elsewhere they lose up to three times as much in the bright half, where a sky or a
  face is. Apple's ProRes RAW curve has 16 bits to spend; squeezed into 10 it is the worst of all.
- **A log above a knee** lowers the developed error by 3–13 %, and raises it by up to 60 % in the brightest output
  codes, with less room to grade down: a trade for the owner's eye, not a gain.

**Chosen: the noise's own square root, with its zero made explicit.** The code is now √(sensel − zero), with zero =
black − 6 (10 for the main camera): the generalised Anscombe transform with the r / a measured at ISO 5204, the
cleanest measurement. Until now it was √sensel: the same transform, with an offset of 16 DN that came from the black
level, not from the noise, and that would change with any camera whose black differs. The change:
- `mosaic_curve.wgsl` takes the zero; `MosaicParams.curve_zero`; `MosaicLayout` version 2, with `curveZero`.
- A version 1 take reads as zero 0, so it decodes exactly as before.
- The same GPU work.

Measured end to end with `mosaic-take` and `quality`: ProRes 422 at about 430 Mbit/s, the five dumps of each run,
the build before the change against the one after.

| Run | Luma mean error, codes | Shadows | Midtones | Highlights | Movie's rate |
|---|---|---|---|---|---|
| Daylight, ISO 77 | 5.12 → 5.04 | −3 % | +3 % | +4 % | the same |
| Daylight, ISO 85 | 4.15 → 4.07 | −4 % | +5 % | +5 % | the same |
| Night, ISO 651 | 2.33 → 2.36 | 0 | +2 % | +3 % | 4 % lower |
| Night, ISO 5204 | 8.56 → 8.17 | −6 % | +5 % | +7 % | 12 % higher |

- **The rounding alone (`opengate-develop mosaic`, no codec):** mean output error 0.377 → 0.330 codes in daylight,
  1.75 → 1.45 at ISO 5204. In daylight, 32 % of the luma codes now move by one (36 % before) and 0.3 % by two (0.6 %).
- **A small gain, mainly in the shadows.** The codec's loss is the limit, not the curve.

**What the codec loses is the real limit.** At 300–430 Mbit/s the codec's error in detailed daylight is 2–5 times
the sensor's noise. The 10-bit rounding is 0.2 times it. No curve moves that by more than a few per cent. The levers
left:

- **Red and blue as differences from their four greens** (below): about a fifth less loss by day, a little more
  at night, on the Mac; built as a lab setting for the phone's HEVC to decide.
- **The rate:** 400 Mbit/s against 250 and 150 is what the plan `anywhere` measures.
- **Not tried:** a curve following each take's gain, and codes over the full 10-bit range (4…1019 instead of
  64…940). Both act only on the rounding, which is already small.

**Does 12 bits in 10 make the movie smaller?** Not by itself. HEVC's size is its rate, whatever goes in: 400
Mbit/s is 3 GB a minute. The curve decides what those bits keep. The 10 bits are what the phone's hardware HEVC 4:2:2
takes; it has no 12-bit encoder. Uncompressed, 10 bits are 17 % less than 12 (16.0 MB a frame against 19.2).

What a lossless coder would need, in bits a sensel (each Bayer plane's LOCO-I prediction residuals, their entropy;
frames 0 and 30):

| Scene | 12-bit linear | 10-bit linear (two bits dropped) | 10-bit square root (the recorder's) |
|---|---|---|---|
| Daylight, ISO 77 | 6.15 | 4.22 | 5.20 |
| Daylight, ISO 85 | 5.46 | 3.55 | 4.86 |
| Night, ISO 651 | 7.00 | 5.01 | 5.13 |
| Night, ISO 5204 (a dark frame; one with a light) | 3.70; 5.10 | 1.96; 3.19 | 4.50; 5.11 |

- Where there is light, the square root needs 0.6–1.9 bits less than 12-bit linear (11–27 %): the finest steps of
  the highlights hold only noise.
- In a dark frame it needs more (4.5 against 3.7): near black its steps are finer than 1 DN, where the noise is
  smallest.
- Dropping two bits saves about 1.9 bits, but its 4 DN step is six times the noise at black.
- At 400 Mbit/s and 30 fps, HEVC has 1.0 bit a sensel, against about 5 for lossless. It keeps a fifth, which is why
  its loss is the limit and the rounding is not.

### Red and blue as differences (2026-12-10, night)

Red and blue each sit between four greens and, in most of a picture, follow them. What is left once the greens are
taken away is small and smooth, and costs the codec less. JPEG XS's Bayer mode (the Star-Tetrix transform) and
CineForm RAW decorrelate a mosaic this way. Built as a lab setting (Lab settings, "The mosaic"), beside the present
packing, for the phone's HEVC 4:2:2 to decide (the plan `red and blue`).

- **What the chroma plane holds:** 512 + code(red or blue) − the mean of its four greens' codes, both on the luma
  plane's scale. The greens are taken as rounded, as the develop finds them when the codec loses nothing; at the
  frame's edges a missing green is the one opposite it. The develop adds the mean of its four decoded greens back.
- **Nothing clips.** Up to ±384 codes the difference is kept as it is. Beyond, it is squeezed so that the largest
  there can be (±876) reaches 4 and 1020: four codes a step there, in strongly saturated light only.
- **The take says which** (`mosaic.json` version 3: `chroma`, `differenceKnee`, a `chromaRange` of 4…1020). A
  version 2 take reads as before. The same kernels, one branch more; packing reads four more sensels a block.
- **Scaling the greens by the red/green ratio gains nothing:** in the square root's codes the ratio is 0.96–1.01,
  and in the dark night frames, where it wanders (0.68–1.34), it is no better.

How far the differences reach (0.1 to 99.9 %), how many sensels pass ±448 and ±508 codes in the worse frame, and
the lossless cost of red and blue, in bits a sensel:

| Scene | Red | Blue | Past ±448 | Past ±508 | Red: values → differences | Blue |
|---|---|---|---|---|---|---|
| Daylight, ISO 77 | −58…82 | −97…62 | 0 | 0 | 5.47 → 4.76 | 5.12 → 4.50 |
| Daylight, ISO 85 | −54…89 | −95…36 | 0 | 0 | 5.18 → 4.76 | 4.75 → 4.38 |
| Night, ISO 651 | −66…158 | −83…23 | 25 | 1 | 5.35 → 5.21 | 5.45 → 5.33 |
| Night, ISO 5204, with a saturated light | −169…370 | −185…62 | 1421 | 146 | 5.26 → 5.24 | 5.58 → 5.53 |

The knee sits past every frame's 99.9 %. A clamp at ±508 would have clipped 146 sensels of that light.

**Through the codecs.** `mosaic-take` and `quality`, the real kernels, five frames a scene, ProRes 422 and 422 LT
(the Mac has no HEVC 4:2:2). Luma: the output's mean error in codes. "At the same rate": the values' error at the
differences' rate, interpolated between the two ProRes flavours.

| Scene, codec | Rate (Mbit/s), values → differences | Luma error | At the same rate | Chroma error |
|---|---|---|---|---|
| Daylight ISO 77, 422 | 430 → 424 | 5.04 → 4.16 | −18 % | 1.80 → 1.23 |
| Daylight ISO 77, LT | 292 → 298 | 7.03 → 5.61 | −19 % | 2.32 → 1.51 |
| Daylight ISO 85, 422 | 428 → 479 | 4.07 → 3.32 | −11 % | 1.48 → 1.04 |
| Daylight ISO 85, LT | 300 → 303 | 5.32 → 4.55 | −14 % | 1.81 → 1.31 |
| Night ISO 651, 422 | 482 → 432 | 2.37 → 2.55 | +4 % | 0.93 → 0.87 |
| Night ISO 651, LT | 306 → 271 | 2.76 → 2.90 | +1 % | 1.08 → 1.00 |
| Night ISO 5204, 422 | 478 → 478 | 8.17 → 8.64 | +6 % | 3.12 → 3.00 |
| Night ISO 5204, LT | 285 → 280 | 9.70 → 10.19 | +5 % | 3.84 → 3.71 |

- **By day, a fifth less loss at the same rate**, a third less in colour, as the earlier trial found.
- **At night, a little more.** A red rebuilt from its greens carries their loss too. At night the noise, independent
  from sensel to sensel, leaves the difference about as costly as the red itself, so the greens' loss is added for
  nothing.
- Without a codec, both lose the same (luma 0.337 against 0.331 codes, daylight).
- **To decide:** the plan `red and blue` on the phone, once by day and once at night. If the phone agrees, the
  recorder could choose by take, from the ISO at its start, since each take records its own (not built). A weaker
  prediction at high ISO, a fraction of the greens, is not tried.
- **On the phone (2026-12-11 evening and 2026-12-12 night):** the plan, once indoors under warm light at ISO 103
  and 1/40 s (the camera on its target), once in the dark room at ISO 5184. Luma and chroma: the output's mean error
  in codes; grey: the grey map's RMS in curve steps.

  | Scene, asked | Rate used (Mbit/s), values → differences | Luma error | Chroma error | Grey |
  |---|---|---|---|---|
  | Evening, ISO 103, 400 | 87 → 62 | 1.37 → 1.50 | 0.62 → 0.58 | |
  | Evening, ISO 103, 150 | 65 → 63 | 1.41 → 1.52 (+8 %) | 0.64 → 0.59 (−8 %) | |
  | Night, ISO 5184, 400 | 402 → 403 | 7.19 → 7.63 (+6 %) | 2.08 → 2.07 | 1.19 → 1.28 |
  | Night, ISO 5184, 150 | 151 → 151 | 10.85 → 11.27 (+4 %) | 3.10 → 3.05 | 2.00 → 2.04 |

  The phone's HEVC does not give what ProRes gave on the Mac. With light, the encoder takes less than asked
  whichever the packing, and the differences cost fewer bits for a little more loss; at the same rate they lose
  8 % more in luma, 8 % less in colour. At night they lose 4–6 % more in luma and the same in colour, as the Mac
  foresaw. Packing them also takes 3.1 ms a frame on the GPU against 1.7. **The values stay the default**, and the
  differences a lab setting; a choice by take from the ISO would gain nothing.

### The worst case, with the mosaic (2026-12-10, night)

The owner queued the two worst-case plans, and the autopilot ran them on build 131709d. The phone was on its charger
and still, with the camera screen on, at 30 fps, recording to the SSD; the battery stood at 10 %.

- **First, `worst-case-mosaic`:** the mosaic, HEVC 4:2:2 at 400 Mbit/s, with the camera's own preview. It recorded
  20 minutes, developed, recorded 10 more minutes, and developed again.
- **Then, straight on, `worst-case` again:** the live develop, HEVC 4:2:2 at 150 Mbit/s, with the developed preview
  and waveforms. A 10-minute heat soak, then 20 minutes with the default develop and 20 with 16 bits throughout.

| Take | Thermal state | Frames a second | GPU a frame | Frames lost | Memory at most |
|---|---|---|---|---|---|
| Mosaic, 20 min, from cool | nominal, then fair from the sixth minute | 30.0 throughout | 1.7–1.9 ms | none of 36,016 | 570 MB |
| Mosaic, 10 min, warm | fair | 30.0 throughout | 1.7–1.8 ms | none of 18,024 | 483 MB |
| Live develop, heat soak, 10 min | fair, then serious within a minute | 24.4, falling to 11.4 | 37, rising to 87 ms | 8,910 of 18,008 | 1,411 MB |
| Live develop, 20 min | serious | 10.8, then 5.8 from the 13th minute | 92, then 171 ms | 27,497 of 36,010 | 1,425 MB |
| 16 bits throughout, 20 min | serious | 6.3 throughout | 159 ms | 28,513 of 36,019 | 1,235 MB |

- **The mosaic holds 30 fps in the worst case.** Its one pass took 1.7–1.9 ms a frame from the first minute to the
  thirtieth, and no frame was dropped. The phone never went past "fair", and the battery held at 10 % on the
  charger. With the live develop, the phone was "serious" within a minute, and the battery fell from 10 to 5 % on the
  charger.
- **The live develop's floor is the morning's, to the millisecond:** 171 ms a frame (5.8 a second) with the default
  develop from the 13th minute, and 159 ms (6.3 a second) with 16 bits throughout; the morning gave 172 and 158. The
  worst case is repeatable.
- **The develop after the take stopped on every take:** four of four, one of them at 23:16, before the plans began.
  Each stopped a second in with "the writer took no frame for 60 s". The cause wasn't heat:
  - The develop gave the movie writer the sound only a quarter of a second ahead of each frame.
  - AVAssetWriter, writing faster than real time, holds the frames back until the sound is further ahead, so it
    waited for sound it was never given. On the Mac, fed that way, it stalls 1.2 s in (ProRes, small frames). Given
    all the sound it takes, it lets the sound run about six seconds ahead, and no further.
  - The Mac's test take was one second long, too short to show it.
  - Fixed (26315e0): the writer is given all the sound it takes. On the Mac, a 10-second take develops whole in
    ProRes and in HEVC, with all its sound. It hasn't run on the phone yet.
- **The rest of each take's log** (its once-a-second state, read 2026-12-11):
  - The camera's own pressure stayed "nominal" through both mosaic takes. With the live develop it was "serious"
    (cause: the system's temperature) from the second minute.
  - The GPU was busy 5–6 % of the time with the mosaic, and 91–97 % with the live develop. Both used a fifth of a
    CPU core. Memory peaked at 480–570 MB against 1.2–1.4 GB.
  - Every take's sidecars are whole: each frame's metadata (36,016 of 36,016 in the 20-minute mosaic), the motion
    at 100 a second with no gap over 25 ms, and the sound (52,197 buffers, none refused).
- **The screen was not the worst case:** its brightness read 0, the lowest, in every take, in a dark room (ISO 5184
  at 1/30 s). The morning's run had it at 10 %.
- **Still to measure on the phone:** how fast it develops a mosaic, cool and hot, now that the develop runs; and the
  mosaic with the screen bright.

### Two tracks (2026-12-11)

The owner's use for the recorder is to measure: a subject 3 to 3.5 m from the phone and about half a metre deep,
whose fine cracks and pieces are to be counted, with the phone in place of a stereo camera. Two ways of getting there
are to be compared, and the app now has the settings to try both. **Everything in this section and the two after it
was written on a Linux workstation, with no Mac and no phone. The kernels and the Linux developer are tested there
(below). The Swift was checked as far as Linux allows ("What was checked without a Mac"); Xcode has not built it,
and none of it has run on the phone.**

| | For a workstation | On the phone alone |
|---|---|---|
| What the phone records | the mosaic, as before, at a low frame rate and a low rate | 30 or 60 frames a second |
| Where it is developed | on a Linux machine (`nle-develop`, below) | on the phone: while recording, or after the take |
| What counts | megabytes carried from the phone: the link may be 100 Mbit/s Ethernet or uneven Wi-Fi | the picture, and its size on the phone |
| The picture | full size or half, chosen afterwards | half size: 2112 × 1512, exactly half the open gate |
| Depth | the LiDAR scanner's maps beside the take, if the phone allows it | not asked |
| Plan | `two tracks: for the workstation` | `two tracks: on the phone alone` |

**The settings added** (Settings and Lab settings; a plan sets the same fields):

| Setting | Field | What it does |
|---|---|---|
| Camera | `camera`: `main`, `telephoto`, `ultraWide` | which back camera records; each offers the open gate ("The survey") |
| Depth | `depth`: `none`, `lidar`; `depthFps`; `depthFiltered` | the LiDAR's depth maps beside the take (below) |
| Frames a second | `fps`: 1, 2, 5, 10 and 15 as well | the cameras offer 1 to 60 |
| Mosaic rate | `mosaicBitsPerSecond`: from 10 Mbit/s | the screen says what it comes to, in megabytes a frame and a minute |
| Mosaic key frames | `mosaicKeyFrameSeconds` | the longest the encoder goes between frames that stand alone: at 5 frames a second, a second is five frames |
| Size | `develop`: `size` (`full`, `half`), `highlights`, `aligned` | the develop's size, while recording and after the take ("Half size, no demosaic") |
| Longest exposure | `longestExposure`, as 1/x s | a cap on the automatic exposure (`activeMaxExposureDuration`): at 5 frames a second the camera may otherwise expose for a fifth of a second, and blur what moves |
| ISO and shutter by hand | `manualISO`, `manualShutter` | exposure held there (`setExposureModeCustom`), within what the format allows; since replaced by the camera's controls (`controls`, "The camera's controls") |
| System noise reduction | `noiseReduction`: `system`, `off` | switches off what an app may: the low-light boost and video HDR, where the format has them, and the low-light noise reduction for video on the frames' connection. That last switch came with iOS 27 (`AVCaptureConnection.isLowLightVideoNoiseReductionEnabled`, `automaticallyEnablesLowLightVideoNoiseReduction`); the app asks the connection for it by name, so that it builds and runs against iOS 26 too. Whatever the setting, each session's `noiseReduction` event says whether these frames have it and whether it was on |

The recorder also asks for no stabilisation, and writes down what the connection reports (the `stabilisation`
event).

**What a megabyte buys, for the workstation.** The mosaic's size is its rate. A frame as the camera gives it is
19 MB; the takes so far were recorded at 400 Mbit/s, which at 30 frames a second is 1.7 MB a frame.

| Frames a second | MB a frame | Rate | A minute's take | Carried at 100 Mbit/s |
|---|---|---|---|---|
| 5 | 4 | 160 Mbit/s | 1.2 GB | 96 s |
| 5 | 2 | 80 Mbit/s | 600 MB | 48 s |
| 5 | 1 | 40 Mbit/s | 300 MB | 24 s |
| 5 | 0.5 | 20 Mbit/s | 150 MB | 12 s |
| 2 | 1 | 16 Mbit/s | 120 MB | 10 s |

What each loses is what the workstation plan measures against reference frames, on the phone (`quality`) and again
on the workstation (`nle-develop ref`). Not known yet: whether the hardware encoder keeps to a rate this low at a
frame rate this low, and whether key frames further apart help a still scene or only cost more when a frame is lost.

**What the lenses resolve at that distance**, by arithmetic from their nominal focal lengths (24 mm and 100 mm in
35 mm terms, on a 4:3 frame); the survey's `fieldOfView` has each format's own figure:

| Camera | The frame at 3.25 m | A sensel | A pixel at half size |
|---|---|---|---|
| Main | about 4.7 × 3.5 m | 1.1 mm | 2.2 mm |
| Telephoto | about 1.1 × 0.84 m | 0.27 mm | 0.53 mm |

**Depth.** With Depth: LiDAR, the recorder opens a session of several cameras (`AVCaptureMultiCamSession`): the
camera that records, and the LiDAR depth camera (`builtInLiDARDepthCamera`) with a depth output of its own, whose
maps go beside the take as they come (CAPTURE.md, "Depth"). Three things decide whether the phone allows it, and
none is known yet:

1. **Whether a 'btp2' format may run beside another camera** (the format's `isMultiCamSupported`). With two
   cameras in the session, each must be in such a format (the SDK's `AVCaptureSession.h`). Apple's account of those
   formats, in 2019, was binned formats up to 1920 × 1440, and "we do not support 12 megapixel"; RAW is not
   mentioned. The open gate is 12.8 megapixels, so this is the likeliest refusal.
2. **Whether the LiDAR camera may run beside the camera chosen** (`supportedMultiCamDeviceSets`). Apple says which:
   "Because the LiDAR Depth Camera uses the rear-facing wide-angle camera, the Telephoto and Ultra Wide cameras can
   be used in addition with an AVCaptureMultiCamSession" (WWDC 2022). So the telephoto records and the LiDAR's depth
   comes through the main camera's lens; the main camera recording beside the LiDAR camera is the same lens asked
   for twice.
3. **Whether the depth output delivers with only the LiDAR camera's depth connected**, and none of its video.
   Apple's samples connect both and do not say whether they must.

The survey (test 1) now answers the first two, camera by camera, in its last lines and in `formats.json`
(`severalCameras`); it also lists the LiDAR camera's own formats, in case one of them is 'btp2'. The recorder checks
both before it builds the session. Where the answer is no, it says why, and falls back: **two seconds of the LiDAR's
depth on its own before the camera opens** (`depth-before/` in the run's folder), then the take without depth; the
reason is in the take's `stats.json` (`depth.why`). The third shows as `depthMaps.received` staying at 0 in the
ticks.

**The LiDAR's depth on its own** is also a test (Tests, "LiDAR depth alone", and the plan step `depth`): the LiDAR
camera in a session of one camera, its largest depth map, for a few seconds, with one frame of its picture for
placing the maps (`DepthPass.swift`). It needs nothing of the above, so it answers the first question whatever the
phone allows: what does the scanner see of the subject at 3 to 3.5 m, and is it worth carrying?

A depth map is expected to be 320 × 240, to be confirmed by the survey: about 15 mm a sample at 3.25 m through the
main camera's field of view. That places a surface and gives the picture its scale; it does not see a crack.

**On the phone alone.** The half size in one pass reads the frame the mosaic's packer reads and writes less: the
packer writes 26 MB of planes a frame, the half size 10 MB at 4:2:0, and its encoder then works on half as many
pixels as the mosaic's. The packer held 30 frames a second on the hot phone at 1.7–1.9 ms a frame ("The worst case,
with the mosaic"), so the half size is expected to hold too. The phone plan measures it at 30 and at 60, live and
after the take, and through ten minutes. At 35 Mbit/s a minute is 260 MB.

### Half size, no demosaic (2026-12-11)

A Bayer mosaic is 2 × 2 blocks of one red, one blue and two greens. Taking each block as one pixel gives a picture
with every colour measured at every pixel and nothing interpolated: 2112 × 1512 from 4224 × 3024, exactly half. RCD,
which is half of the full develop's time, does not run.

- **Where the samples lie** (`shaders/raw/half.wgsl`). A block's two greens lie either side of its middle, and
  their mean is there. Its red and its blue are each a quarter of a pixel from the middle, on opposite sides: taken
  where they lie, an edge gets a red fringe on one side and a blue one on the other. By default each is brought to
  the middle from the four nearest of its colour, weighted 9, 3, 3 and 1 over 16 (`aligned`). It is a fixed filter
  of four samples, not a demosaic: nothing is chosen by the picture's content. It can be switched off, to see the
  difference on a real edge.
- **Three kernels, one arithmetic** (`shaders/ios/`), each written for 4:2:0, 4:2:2 and 4:4:4:

  | Kernel | Reads | Used by |
  |---|---|---|
  | `btp2_half_hlg` | the camera's frame as it comes | the recorder, live (Record: developed, Size: half) |
  | `mosaic_half_hlg` | a take's mosaic, its two planes as decoded | Develop on the phone; `nle-develop --size half` |
  | `half_hlg` | Tonalité's mosaic after its hot-pixel test and highlight reconstruction | either, with "Reconstruct highlights" |

  The first two are one pass from the frame to the output's planes, with no working texture at all. Without the
  highlight reconstruction a clipped highlight is white, and a hot pixel stays.
- **What it gives up.** Half the sensor's samples in each direction. For measuring fine cracks, the full size keeps
  twice the samples across a crack; a take's mosaic, kept as the original, allows either afterwards.

Checked on Linux (`crates/nle-develop/tests`), on a software Vulkan and on a workstation's GPU, with the same
numbers on both:

| Check | Result |
|---|---|
| each kernel against the same arithmetic on the CPU, in every chroma layout, aligned or not | within 1 code of 1023 |
| `mosaic_half_hlg` against `btp2_half_hlg` on the same frame, the mosaic's 10-bit curve between them | within 3 codes (6 with red and blue as differences) |
| `half_hlg` against the one pass, where nothing clips | within 1 code |
| half against the full develop, on a flat colour | 0.75 codes at worst, 0.27 on average |
| a take kept without loss, developed through ffmpeg in both directions | identical to the bit |

On the Mac and the phone the kernels are the same WGSL, through naga to MSL, and `nle-shaders`' tests check that the
MSL in the repository is current. They have not run on Metal yet: `opengate-develop develop-take <take> --size half`
and `opengate-develop still … --size half` try them on a Mac before the phone.

### On a Linux machine: `nle-develop` (2026-12-11)

The same WGSL on wgpu, so on Vulkan: a take's `mosaic.mov` is decoded by ffmpeg, unpacked and developed on the GPU
as the phone develops it (the passes are `RawDeveloper`'s, in the same order), and encoded by ffmpeg, which stays a
separate program. CAPTURE.md, "On a Linux machine", has the install and the commands.

- Three threads and two pipes. The planes cross them in ffmpeg's own layout, so ffmpeg converts nothing on the way
  in or out.
- Frames are paired with `mosaic-frames.jsonl` by their times. A frame the phone dropped is known, and filled with
  the one before it, so that the sound stays in step.
- `frames` and `ref` write the mosaic and the reference frames as NumPy arrays of sensels, for measuring without
  developing at all; `info` says what a take weighs and what must be carried to a workstation.

Speed on a workstation's GPU that other work shares, on a drawn take of 4224 × 3024 at 60 frames a second and
448 Mbit/s (a drawn picture is easier to encode than a real one):

| Develop | Encoder | Frames a second |
|---|---|---|
| full, 4216 × 3016 | x265, medium | 16 |
| full | x265, fast | 24 |
| full | the GPU's HEVC encoder | 35 |
| half, 2112 × 1512 | x265, medium | 40 |
| half | the GPU's HEVC encoder | 61 |

The develop alone, with the frame's upload and the planes' download: 13.7 ms a frame at full size, 6.1 ms at half
with the highlights, 3.7 ms at half. ffmpeg's decoding and the encoder are the rest. No real take has been through
it yet.

### What was checked without a Mac (2026-12-11)

No Apple SDK runs on Linux, so the Swift was checked against stand-ins, outside the repository:

- **`TonalityRaw` compiled by Swift 6.2 for Linux** against a stand-in for Metal that records dispatches. Every
  develop the recorder can ask for (full, half, half with highlights; from the frame, from sensels, from a take's
  mosaic; each chroma layout; 36 in all) was planned and dispatched through `Kernels` and the shipped
  `kernels.json`: every uniform field exists with its type and size, every kernel has its textures, the half size
  covers 2112 × 1512, and the one pass allocates no working texture.
- **The settings and the plans.** `RecordSettings` and the autopilot's merge, compiled the same way: all eleven plans
  read, step by step; settings kept by the build before still read, the new fields at their defaults; an unknown
  field stops a plan.
- **The depth log** (`NLECapture/Depth.swift`), compiled against a stand-in for `AVDepthData`: three maps with padded
  rows written, and read back value for value by the Python in CAPTURE.md.
- **The survey, the depth pass and the recorder's camera set-up** (the part of `open()` that builds the session,
  and the LiDAR functions) compile against stand-ins written with Apple's names and shapes. That shows the code
  agrees with those shapes, not that the phone accepts the session.
- **The names and shapes themselves** were then read in Apple's published reference, one by one: the session of
  several cameras, the LiDAR camera, the connections made by hand, the depth output and its delegate, the depth
  data and its calibration, the exposure and stabilisation properties. All exist as used, for iOS 26. Two things
  came of it: the noise-reduction switch is on the connection and came with iOS 27 (corrected: the app had looked
  for it on the camera); and the multi-camera properties do not exist on macOS, which is why they are used in the
  app only and `NLECapture`, built for the Mac too, has none of them.
- **Everything else in the app** (the recorder's take path, the screens) was parsed for syntax only.

So the first build on the Mac may still stop on a type, most likely in `Record.swift` or `Settings.swift`, whose
screens and take path no compiler has checked; and what the phone allows for depth beside the open gate is not
known.

### A grey map at full size (2026-12-11)

The subject the owner measures is mostly grey, and a program works on the maps: so each sensel can be read as grey,
at the sensor's full size, with nothing demosaiced or interpolated (`shaders/raw/grey.wgsl`). A sensel's value is
multiplied by its colour's correction, so that a grey subject reads the same through red, green and blue. The colour
comes beside it, from the half size (one pixel for each 2 × 2 block), and can be added afterwards.

- **The corrections** are estimated from the take itself: in a frame a second of its first ten, the blocks that look
  grey (none near black or clipped; red and blue within 1.5 times their greens), summed in tiles of 16 × 16 blocks
  on the GPU (`*_grey_stats`). A tile counts with at least 64 such blocks; for each colour, the correction is the
  median over the tiles of the greens' mean over the colour's. With fewer than 16 tiles nothing is corrected. They
  are kept beside the take as `grey.json`, the same file on the phone (`GreyCorrections`), on the Mac and on Linux
  (`nle-develop`'s `grey.rs`), estimated the same way.
- **Local corrections** (`local`): each sensel is also multiplied by the ratio of the half size's grey where it lies
  to its own colour's there (both from the four nearest blocks, weighted 9, 3, 3 and 1, as the half size brings red
  and blue to a block's middle). A patch of colour then reads as grey too. The ratio is smooth; the detail is still
  each sensel's own. It is the default for a develop, on the phone and in the tools (`--global` turns it off); the
  map measured against the mosaic in the quality check keeps the global corrections alone.
- **The combined picture** gives the grey the half size's colour: each pixel is its grey times the ratio of the half
  size's camera RGB to its grey where it lies. Where the subject is grey it is the map; detail comes from every
  sensel, colour from each block, as video keeps brightness finer than colour.

| Kernel | Writes | Used by |
|---|---|---|
| `btp2_grey`, `mosaic_grey` | the map: 16 bits, 0 at black, 65535 at the sensor's white, the sensor's pattern from (0, 0) | `opengate-develop maps`, `grey-maps`; `nle-develop maps` |
| `btp2_colour`, `mosaic_colour` | the colour: the half size's camera RGB, 16 bits a channel | the same |
| `btp2_grey_stats`, `mosaic_grey_stats` | each tile's sums of its grey blocks, and their count | the corrections |
| `btp2_combined_hlg_*`, `mosaic_combined_hlg_*` | the grey or combined picture as 10-bit HLG, in one pass | Develop and the recorder (Size: grey, combined); `nle-develop --size grey`, `combined` |

On the Mac's GPU (Radeon Pro 5500M), a frame of the map takes 1.6–4 ms, the combined picture 4.5–10 ms; the half size
1.5 ms, the full develop 14 ms. With the upload and the read-back (`nle-develop bench`): 79 ms for the grey, 86 for
the combined picture, 61 for the half size and 500 for the full develop. The tests (`crates/nle-develop/tests/grey.rs`)
check the map against each sensel times its correction (within what the mosaic's curve allows), the corrections
against a known cast on a grey subject (within 0.1 %), that nothing is corrected where nothing is grey, that local
corrections leave a patch of flat colour one grey (0 codes apart, from 11 766 without), and that the combined picture
is the grey where the subject is grey and changes slowly (within a code).

**Checked on the Mac (2026-12-11)**, on the daylight dump of 2026-12-09 (two of its frames, a sixtieth of a second
apart): the grey map with the frame's corrections (blue 1.031, the greens 1.000, red 0.982, from 4 750 of
12 540 tiles), with local corrections, with none, a map of the greens alone (red and blue sites the mean of their
four greens), the half size brought up to the sensels, and the full develop (RCD), its camera RGB weighed as the map
weighs the sensels. Measured by a program outside the repository.

The pattern each map leaves on a grey surface: the 2 × 2 alternations' mean over the window, in % of its level (what
noise and texture leave is about 0.1):

| Surface | Grey | Grey, local | No corrections | Greens alone | Half size | Full develop |
|---|---|---|---|---|---|---|
| concrete, in the sun | 5.9 | 0.10 | 7.6 | 0.09 | 0.10 | 0.11 |
| house wall, far | 1.5 | 0.08 | 3.0 | 0.10 | 0.10 | 0.10 |
| a stair post, against the sky | 7.9 | 0.41 | 9.6 | 0.41 | 0.41 | 0.38 |
| the stair's stringer, in shade | 14.3 | 0.07 | 16.0 | 0.06 | 0.07 | 0.06 |

The corrections are right for the grey they were estimated from, but in one frame greys lit by the sun and by the
sky differ by 6 to 16 % between colours: with the take's corrections alone, the pattern shows on all of them.
Local corrections take it away everywhere.

Edges: the width from 10 to 90 % across 88 straight edges found in the frame, in sensels (smaller is sharper), by
the edge's distance from the frame's middle:

| Where | Edges | Grey | Grey, local | Greens alone | Half size | Full develop |
|---|---|---|---|---|---|---|
| the middle (under 40 % of the way to a corner) | 36 | 1.44 | 1.49 | 1.85 | 2.55 | 1.46 |
| between (40 to 70 %) | 45 | 1.86 | 1.82 | 2.19 | 3.10 | 1.82 |
| toward the corners (over 70 %) | 7 | 4.57 | 4.81 | 5.14 | 5.31 | 4.98 |

The grey map is as sharp as the full develop; the greens alone are 20–27 % wider, the half size 70–75 %. Near the
corners every map is soft, the lens's and the near stair's (out of focus).

Noise on the concrete, in % of its level: per sensel, from one frame to the next (the second frame moved two
sensels, which is taken out); and per 2 × 2 block, from one frame (Immerkær's estimate):

| | Grey | Grey, local | Greens alone | Half size | Full develop |
|---|---|---|---|---|---|
| a sensel, between frames | 1.57 | 1.40 | 1.13 | | 1.24 |
| a 2 × 2 block | 1.18 | 1.31 | 0.83 | 1.18 | 1.01 |

Each pixel of the grey map is one sensel, averaged with nothing, and red and blue sensels are the noisier (less
light, raised by the white balance): per pixel it is the noisiest of the maps without a pattern, by 10–25 %. A block
of it is exactly the half size. The greens alone are quieter because half their pixels are means of four.

Lateral colour (red and blue magnified differently from green by the lens): matched window by window across the
colour map, 389 windows with detail, red and blue are scaled by 0.00003 of the distance from the middle: 0.1 sensel
at the corners. Each colour's edge on the 88 edges, from the map's own sensels, is within 0.35 sensel of the greens',
and no more toward the corners. Either the lens or the frames as the camera gives them are corrected: there is no
fringing for the grey map to suffer.

**What it settles.** For measuring cracks, the grey map with local corrections is as sharp as the full develop,
without its demosaic and in a quarter of its time or less, with no pattern on surfaces of any colour; the map with the take's
corrections alone keeps a pattern wherever the light differs from the grey it was estimated from. The greens alone
are quieter and softer; the half size is a block of the map.

**In the quality check.** `MosaicQuality` now compares the grey map from the mosaic with the grey map from each
reference frame as the camera gave it (`grey` in `quality.json`, in the camera's sensels; the corrections are left
at 1, so that only the recording is measured). On the Mac, on the SSD's four newest takes (the phone still, 30
frames a second, a dim scene: gain 3.4), 21 reference frames each:

| Mosaic | Its rate, asked and got | Picture's luma, mean error in codes | Chroma | Grey map, RMS in sensels | In the curve's codes | Dark, middle, bright (RMS) |
|---|---|---|---|---|---|---|
| red and blue as they are | 400, 87 Mbit/s | 1.37 | 0.62 | 3.55 | 1.42 | 1.1, 2.6, 6.3 |
| as differences | 400, 62 | 1.50 | 0.58 | 3.36 | 1.45 | 1.1, 2.6, 6.2 |
| as differences | 150, 63 | 1.52 | 0.59 | 3.45 | 1.47 | 1.1, 2.7, 6.4 |
| as they are | 150, 65 | 1.41 | 0.64 | 3.35 | 1.42 | 1.1, 2.6, 6.2 |

The picture's numbers are the phone's to the third decimal. The encoder took far less than it was asked for on this
scene, so 400 and 150 are nearly the same take. The grey map loses about one and a half of the curve's codes, with
no bias (under 0.1 sensel), and loses the same whichever way red and blue are kept; the developed picture's luma
loses 8–9 % more with differences in this dim light, its chroma 8 % less, as "Red and blue as differences" found at
night.

### The develop in segments (2026-12-11)

The develop on the phone stopped when the app left the front (the GPU is refused in the background without the
entitlement a free team cannot have), and started again from the take's first frame when it came back; a stall of
the writer in the background marked the take failed. `AVAssetWriter` cannot add to a movie it has closed, nor write
Matroska, so the develop now writes segments (`MosaicDevelop.Checkpoint`):

- About ten seconds of the take in each, a movie of its own in `developed.partial/`, its frames at their times in
  the mosaic; a checkpoint (`progress.json`) is written as each is finished, with what the develop was asked for.
- A develop stopped for any reason (the user, the system ending the background task, the GPU refused, the app
  closed) keeps its segments; only the one being written is lost. The next develop with the same settings reads the
  mosaic from the end of the last segment (`AVAssetReader.timeRange`); other settings start again.
- When the take is done, the segments are joined without being encoded again (`AVMutableComposition` and a
  passthrough export, a tenth of a second for twenty seconds of the take), with the mosaic's sound as it was
  recorded, and the folder goes.
- The queue keeps its job beside the takes (`develop-job.json`): the app goes on with it when it comes back to the
  front or is opened again, from the checkpoints. A take started 20 times without finishing is given up.

On the Mac (`opengate-develop develop-take … --segment-seconds 3 --stop-after N`), a take of 607 frames stopped
twice (at frames 200 and 450, which kept 180 and 450) and finished in a third run gives the same 607 frames, decoded,
as the take developed in one run, each at its time in the mosaic to the microsecond, and the sound over all of it.

### Frames at once (2026-12-11)

The develop waited for the GPU after each frame: the decoder, the GPU and the encoder took turns. It now has up to
three frames on the GPU (`MosaicDevelop.framesInFlight`, Settings: Frames at once): while they are developed the
next frame is decoded, and the oldest, once done, goes to the encoder. The frames reach the writer in the order they
were decoded; a segment is closed once its frames are all written. The developer's uniforms are copied as each frame
is encoded, and its working textures, shared by every frame, are tracked by Metal, so that a frame waits for the one
before wherever they share one. When the phone is hot (`ProcessInfo.thermalState` serious or critical) it has one,
since 2026-12-12 (two at most before; below).

| Where | Develop | Frames | One at a time | Three at once | The movies |
|---|---|---|---|---|---|
| Mac | half | 607 | 35.1 fps (GPU 3.5 ms) | 34.7 fps | identical |
| Mac | full | 90 | 48.0 s (GPU about 500 ms) | 49.7 s | identical, all three segments |

The Mac gains nothing: at half size its decoder and encoder take most of each frame, and at full size its GPU does.
On the phone a full-size develop took 21 ms of GPU in each 27.5 ms frame (36 frames a second, one at a time), so three
at once could bring it near the GPU's own limit, about 47. The plan `develop-at-once.json` measures it there.

**On the phone (2026-12-12), hot:** the phone was serious from start to end, so "three at once" was two (the rule
then), against one, on four takes of 30 s at 30 frames a second:

| Develop | One at a time | Two at once |
|---|---|---|
| Full size | 26.1 fps (GPU 33.8 ms) | 24.5 fps (GPU 38.2 ms) |
| Combined | 35.8 fps (GPU 15.2 ms) | 35.6 fps (GPU 18.4 ms) |

Hot, two at once gain nothing, and each frame in flight costs memory and heat: the develop now keeps one when the
phone is serious. Cool, three at once developed the three 20 s takes of `anywhere` at 35–39 frames a second at full
size, but one at a time was not run cool beside them: whether frames at once help a cool phone is still open.

### Both tracks at once (2026-12-11)

The two tracks of "Two tracks" can be one take: with the mosaic, Settings' **Half size beside the mosaic**
(`halfBesideMosaic`) develops each frame at half size as well, in the same command buffer as its packing
(`btp2_half_hlg`, one pass from the same frame), into `developed-half.mov` with the sound, in the developed movie's
codec and rate. The mosaic stays, to be developed on a workstation or again on the phone. A frame the half size's
encoder cannot take is dropped from it alone; the take's `stats.json` says how many (`halfBeside`). The packing takes
1.7–1.9 ms a frame on the hot phone and the half size about 1.5, so the GPU's part is about 3.5 ms of a frame's 33;
whether the phone's encoders keep both is what the phone plan's two new takes measure, at 30 and at 60 frames a
second. Run on 2026-12-12, hot: both tracks hold at 30 and at 60; by day too, and the half size costs the mosaic
nothing ("The plans of 2026-12-12", "By day").

### The camera's controls, and slow and fast motion (2026-12-11)

The picture is made by hand: the camera screen has a bar of controls under the exposure slider (SHUTTER, ISO, WB,
FOCUS, FPS, TURN), each opening a panel, and Settings has the same under Camera. They are `RecordSettings.controls`
(`CameraControls`, in `settings.json`), and a class of the app (`CameraControl`) holds the camera to them while the
recorder is open. They replace `manualISO` and `manualShutter`, which an older `settings.json` still gives.

| Control | Choices | How the camera is held |
|---|---|---|
| Shutter | the camera's; an angle (11.25° to 360°: 180° is 1/48 s at 24 frames a second); a speed (1/8000 to 1/8 s) | `setExposureModeCustom`; never longer than a frame, nor than the format allows |
| ISO | the camera's, or 50 to 6400 | the same; with one of the two set and the other the camera's, the app meters: five times a second it moves the other towards the camera's target (`exposureTargetOffset`), by a stop at most and a little short, so that it settles rather than hunts; the exposure slider moves that target |
| White balance | the camera's, held for each take as it begins and free between takes; or a colour temperature (2000 to 10000 K) and a tint (−150 to 150, green to magenta) | `setWhiteBalanceModeLocked`, with the camera's gains for that temperature and tint (`deviceWhiteBalanceGains(for:)`); the 17 Pro's RAW frames come white-balanced, so the gains are in the mosaic |
| Focus | the camera's, where the screen is tapped (a long press holds it); or the lens held where it is set | `setFocusModeLocked(lensPosition:)`, 0 the nearest, 1 the farthest |
| Turn | as the phone is held when the take begins, or 0°, 90°, 180°, 270° | the rotation a player or the develop applies (the frames are always the sensor's) |
| Frames a second | 1 to 60 (the camera offers what its format allows; the rest are refused) | the session is started again at the new rate |
| Plays at | as recorded, or 12 to 60 | below |

**Slow and fast motion.** A take recorded at one rate can play at another: undercranked (6 frames a second played at
24, what moves goes four times as fast; at 2 or 1, a time-lapse with the shutter as long as a frame allows), or
overcranked (60 played at 24, two and a half times as slow). The mosaic keeps the real times and the sound as
recorded, and says what it plays at (`mosaic.json`'s `playbackFps`); the movies made from it, live or afterwards on
the phone (`MosaicDevelop`, whose segments are joined at their played times) or by `nle-develop`, put frame *n* at
*n* / `playbackFps` and leave the sound out, since it would no longer match. `HLGMovieWriter.playing` makes the
times; its key frames and expected rate follow the played rate.

On the Mac a take of 607 frames at 30 frames a second, played at 15, gives a movie of 40.48 s with every frame,
no sound, and the same frames again when the develop is stopped and resumed. The plan `controls.json` (about 8
minutes, 3 GB) tries each control on the phone, then 6 frames a second played at 24 and 60 played at 24 (run on
2026-12-12: "The plans of 2026-12-12").

### Exposing by the sensor (2026-12-12)

The owner found the ND filter hard to set from the camera's own preview: Apple's processing of the frame, which
shows neither where the sensor clips nor what the develop will make of it. Recording the mosaic, the camera screen
now shows the sensor's frame through a monitor of its own (`shaders/ios/monitor.wgsl`, NLECapture's
`SensorMonitor`), between takes and during them:

| Tool | What it shows | Judged by |
|---|---|---|
| Look: HLG | the picture as the develop records it | the develop's matrix and the camera's gain, as for the half size |
| Look: SDR | a standard-range picture: BT.709, as it is up to a stop under diffuse white, then rolled off so that the sensor's clip reaches white; shown in HLG at reference white (75 %) | the same |
| Zebras | black stripes that crawl, wherever a sensel is at the clip (98 % of white, the develop's clip); thin grey ones the other way within half a stop of it | the sensels themselves |
| False colour | red clipped; yellow within half a stop of the clip; pink a stop over middle grey (skin); green middle grey (within a third of a stop); blue three to five stops under it; purple further down (the noise); the picture in grey elsewhere, with a key on the picture | the sensels for red and yellow; for the rest, the luma in stops from middle grey as the develop will show it (18 % of diffuse white, which the camera's gain sets) |
| Waveform | luma, RGB over one another, or a parade, in stops under the sensor's clip: the clip at the top, a line at each stop, 12 stops down; middle grey in green, labelled | the sensels' scale |
| Clip | the share of the frame's sensels at the clip, on the picture's chip (amber from 0.01 %); with the recorder's details, also the share within half a stop of the clip, the share in the noise, and where middle grey falls | the sensels |

Why the sensor: the develop can brighten or darken a take later, but it cannot bring back what the sensor clipped,
nor lift what its noise has taken. An ND filter, the shutter and the ISO move the scene against the sensor's range.
The waveform's top line, the zebras and the clip figure show how much headroom is left; the green line and false
colour's green show where the develop will put middle grey. The usual way: add ND until the zebras leave what
must keep its detail, then check that middle grey and skin are where they should be. By day at 180° the takes of
"By day" were 2.4 stops or more over at the least ISO (as far as the meter reads).

The camera's gain moves little with the exposure: 2.56 at 1/50 s and ISO 400, 2.5 stops over, against 3.3–3.5 with
the camera's own exposure. So the develop's brightness follows what reaches the sensor, and the looks show it.

One pass reads the frame as the camera gives it, every sensel once. Each pixel of the picture covers 2 × 2 of the
frame's blocks (4 × 4 sensels): 1056 × 756 for 4224 × 3024. On the Mac's Radeon, from a daylight frame of
2026-12-12, it takes 0.5 ms a frame for the picture, and 1.4 ms with the waveforms once warm. `opengate-develop
monitor` writes each look and overlay and the waveform as PNGs and prints the figures: here 0.58 % clipped, 1.4 %
within half a stop, and middle grey 4.2 stops under the clip. A backlit frame at dawn gave its sky in yellow, its
foreground in blue and its shadows in purple. Each `tick` in `events.jsonl` holds the figures (`monitor`), and
the look and overlay changes go in `control` events. The camera's own preview stays a choice (the camera
screen's Tools, Picture; Settings, Camera screen).

Not offered: a LUT of one's own (a `.cube` file); the looks are built in (a third, "final", came the same day: "A
look for the screen", below).

On the phone (iPhone 17 Pro, 60 fps, two takes that day) the monitor took **3.2–4.9 ms of the GPU a frame**, waveforms
on or off, not the Mac's 0.5: run for every frame, it kept the GPU about 24 % busy between takes. Why it costs that
much there is not yet known.

### A look for the screen (2026-12-12)

The owner recorded the same room in Final Cut Camera (its default: 3840 × 2160, 30 fps, HEVC 10-bit HLG with Dolby
Vision, 24.6 Mbit/s) and in OpenGateLab (the mosaic at 60 fps, 180°, developed on the phone at full size), a minute
apart. Measured on the decoded HLG signal, not on a display's rendering of it (the framing differs: 16:9 against the
open gate, and one person in ours only):

| | Final Cut Camera | Ours, developed |
|---|---|---|
| HLG signal: median, 1st and 99th percentiles | 62 %, 3.5 %, 96 % | 38 %, 11.5 %, 85 % |
| Mean scene luminance, in middle greys (18 % of diffuse white) | 4.3 | 1.35 |
| Saturation, (max − min) / max in linear light, 1 to 4 stops under grey | 0.56–0.58 | 0.17–0.29 |
| Grey world, red / green and blue / green | 1.056, 0.976 | 1.043, 0.969 |

- **The white balance agrees** to about 1 %.
- **Ours is the scene as the camera's matrix gives it**, by the book (BT.2408: grey at 38 %, diffuse white at 75 %),
  with no rendering: no curve, no added colour. Apple's is a rendering: the scene about 1.7 stops brighter, an
  S-curve (deeper blacks, highlights to the top of HLG), and colour two to three times as saturated at the same
  luminance.

**Decided by the owner:** the recording stays ours (the mosaic, developed as the scene is); the phone's screen may
show an approximation of the final rendering with fixed values; the workstation's develop adapts the rendering to the
scene and its context, with the user's input. So the monitor has a third look, **final** (`monitor.wgsl`): middle
grey raised to 45 % of diffuse white, contrast 1.5 under grey and 1.2 over it, a toe (y² / (y + 0.02)) for the
blacks, the highlights rolled off from diffuse white to HLG's peak, and the colour 1.25 times as saturated, each
channel through the curve on its own. Its values are a first guess from the table, to be judged on the phone.

The same takes, for the recorder: 240 and 340 frames at 60 fps, none dropped during the takes (eight dropped by the
camera, "out of buffers", in the first tenth of a second after it opened); packing 3.7 and 4.5 ms of the GPU a frame
on average (5.6 at worst); 0.25–0.4 of a CPU core; 647 MB at most; thermal nominal, on battery at 60 %. The screen
showed 30 frames a second of the 60 (its display link asked for 30); since then it refreshes at the rate the camera
records. The develop on the phone: 42.5 frames a second at full size, 21 ms of the GPU each.

### The mosaic as a picture (2026-12-11)

The owner's wish: record on the phone only what is needed, see a cheap preview while recording, and make the full
colour picture later, on a workstation or on the phone when asked. The mosaic already does that; this records it in
a second arrangement (`MosaicLayout.arrangement`, Settings: The mosaic), chosen by take:

| | Two planes (`planes`, as before) | A picture (`picture`) |
|---|---|---|
| The movie | 4224 × 1512, HEVC 4:2:2 10-bit | 4224 × 3024, the sensor's size, HEVC 4:2:0 10-bit (Main 10) |
| Luma | the greens of the even and odd rows side by side | every sensel where the sensor has it, through the same curve: a grey picture of the scene with the Bayer pattern in it |
| Chroma | red and blue (or their differences) | neutral: the middle of its range |
| `mosaic.json` | `version` 1 to 3 | `version` 4, `arrangement: "picture"` |
| What a player shows | two half pictures, side by side, in false colours | the scene in grey, at full size (a fine checker where colours are strong) |
| The encoder's work | 6.4 million luma pixels a frame | 12.8 million: twice, still within the 17 Pro's encoder at 60 frames a second ("The encoder": 87.9 at this size) |

Nothing is lost by the arrangement itself: every sensel is kept as it is in the planes, so the develop reads the
same values, and every develop (full, half, grey, combined, the quality check) works on both. The colour corrections
of the grey map are estimated when the take is developed, as before (`grey.json`). The camera screen's preview is
still the camera's own, which costs the app nothing.

On the Mac, with no codec, one real frame packed and unpacked both ways and developed comes out alike: luma 0.39
codes from the frame developed as it came with two planes, 0.42 as a picture, the same largest difference (one
highlight) in both. The take test (`the_picture_is_each_sensel_where_the_sensor_has_it`) checks the round trip and
that the develops from a picture match those from the planes, within 12 codes at full size (red and blue round on
the luma's scale here, on the chroma's in the planes) and 4 otherwise, a tenth of a code on average.

**Through a codec.** The 21 reference frames of a phone take at 30 frames a second (one a second, so every frame is
a new picture to the encoder) made into a picture take on the Mac (`mosaic-take --arrangement picture --codec hevc`),
then checked as the phone checks (`quality`):

| Take | Rate used | Luma, mean / RMS | Luma over 2 codes | Chroma, mean / RMS | Grey, RMS in codes |
|---|---|---|---|---|---|
| Two planes, the phone's encoder, 150 asked | 65.2 Mbit/s | 1.41 / 1.88 | 16.5 % | 0.64 / 0.97 | 1.42 |
| A picture, the Mac's encoder, 150 or 400 asked | 15.7 Mbit/s | 1.89 / 2.54 | 27.8 % | 0.85 / 1.31 | 1.94 |

The Mac's software encoder ignores the rate asked for at this size (the same file at 150 and 400), so the picture
had a quarter of the bits and lost about a third more. The picture take develops on the Mac at half size and
combined like any other. Whether the phone's encoder gives the picture more bits, and what it loses then, is what
the plan `picture.json` measures (about 12 minutes, 4 GB): two planes and a picture at 400 and 150 Mbit/s, a picture
at 60, the quality check, and the takes developed combined. Run on 2026-12-12: the phone's encoder takes the picture,
which loses more than the planes at the same rate; by day it loses the same luma bit for bit, more colour, and the
encoder gives it fewer bits ("The plans of 2026-12-12", "By day").

**Not built: grey and colour in one picture.** The chroma, neutral here, could carry the half size's colour, so that
a player showed the scene in colour at full size and the luma were the grey map (every sensel times its colour's
correction, "A grey map at full size"). The grey map is the sensels only approximately: the local correction depends
on the colour, which is the chroma's half size after its own rounding, so the mosaic could not be had back exactly.
It is the next step if a picture any player shows in colour matters more than an exact mosaic.

### The develop killed for its memory (2026-12-12)

The owner queued plans for the night; the app closed while developing. It was iOS ending it for its memory, not a
crash of the code: the phone's report (`JetsamEvent`, 22:31) gives OpenGateLab 3,577 MB, in front, ended at its
per-process limit. The app's log shows the same twice that evening: each time the first take of the develop finished
and the second was ended part-way (between frames 600 and 1,200 of a 60-frame take, and 300 and 600 of a 30-frame
one), and each time, opened again, the develop went on from its last segment and finished. The plan running ("anywhere",
at its develop step) and the queue behind it were lost: they were kept only in memory.

**Why.** On the phone the GPU's memory is the app's. A develop at full size holds about 1.2 GB of textures, freed when
it ends; but each take also left behind a texture of the developed frame's size (100 MB at full size, 25 at half),
kept alive by objects waiting in an autorelease pool that nothing drained: the queue develops take after take in one
long task, and a plan runs all its steps in another. Recording, the quality check and each take added to it until the
app reached its limit. On the Mac, `opengate-develop develop-take --repeat 3` (the take developed three times in one
process) shows it:

| | GPU memory left after each develop (MB) | Peak footprint, 150 and 600 frames (MB) |
|---|---|---|
| Before | 112, 214, 316 (full size); 27, 52, 78 (half) | 196, 214 |
| With the pools | 10, 10, 10 (full size, finished or stopped) | 214, 200 |

**What changed.** The develop drains a pool of its own for each take and for each frame (`MosaicDevelop.run`), the
quality check one for each take, and the plan one for each step. With less than a gigabyte left before iOS's limit
(`os_proc_available_memory`), the develop keeps one frame on the GPU instead of three. The plan running and the queue
are kept in `Documents/autopilot/state.json`: if the app is closed in the middle of a plan, the main screen says at
which step and offers to go on from there (the develop's own checkpoints still apply), then the queue.

The plan "anywhere", which the app had been ended in the middle of, ran again on the phone with the fix: its three
takes, the quality check and the develop of the three went through (results below, "The plans of 2026-12-12").
Each develop now writes its memory to `develop.json` (`memory`, and the footprint in its timeline). On the phone,
after six plans in a row, `quick check`'s develop at full size (one frame at a time, the phone serious) peaked at
1,059 MB with at least 2,480 MB left, and the app was back to 50 MB once it ended; the develops at half size of
`camera controls` held at most 178 MB. The phone's reports hold no memory kill since the fix.

### The plans of 2026-12-12

Four plans one after another, started from the Mac at 23:35 with the build that has the fix above: the phone set
down on its charger, screen on, in a room nearly dark: the camera at its most (ISO 5184, 1/30 s) and still 6.5
stops under its target. Its gain was 12 (the whole picture within about 40 DN of black, magnified twelve times by
the develop), so these are figures for the worst light; the takes went to the SSD. The
phone's reports hold no memory kill after the fix was installed.

**`anywhere`** (15 minutes). Every take kept 30 frames a second with nothing dropped, and the encoder gave the rate
asked to within 1 %:

| Take | Rate used | Luma, mean / RMS (output codes) | Luma over 8 | Chroma, mean / RMS | Grey, RMS (sensels; curve steps) |
|---|---|---|---|---|---|
| 400 asked | 401.9 Mbit/s | 6.82 / 9.94 | 27.7 % | 1.96 / 2.80 | 0.44; 1.09 |
| 250 asked | 252.0 Mbit/s | 9.31 / 12.87 | 40.5 % | 2.77 / 3.85 | 0.68; 1.65 |
| 150 asked | 151.9 Mbit/s | 10.50 / 14.65 | 44.1 % | 3.02 / 4.20 | 0.79; 1.90 |

At night the codec's loss in the mosaic stays under the sensor's own noise (about 1 DN at black at this gain, "12
bits in 10"): 0.44 DN at 400 Mbit/s, 0.79 at 150. In the developed picture it looks larger, since the develop
multiplies everything, the noise and the codec's error alike, by twelve. By day, 65 Mbit/s lost 1.42 curve steps in
the grey map ("The mosaic as a picture"); at night 150 lose 1.90: noise costs bits, and the rate matters more at
night.

| Develop, full size | Frames | Speed | Thermal | Frames at once | Movie |
|---|---|---|---|---|---|
| The three 20 s takes, one after another | 604–613 each | 38.9, 36.4, 34.9 fps | nominal | 3 | 396–406 MB each, 155–159 Mbit/s |
| The 5-minute take, straight after recording it | 9,025 | 24.2 fps (30.5 for the first 40 s, then 24–25) | fair, then serious after 80 s | 3, then 2 when serious | 5.9 GB |

The 5-minute take: 9,025 of 9,025 frames written at 30.0 frames a second and 401 Mbit/s, fair throughout, the app's
footprint at most 472 MB, packing 1.8 ms a frame on the GPU. Its develop took 6 min 14 s, a quarter longer than the
take, the phone serious for four fifths of it. Nobody left the app, so what iOS allows in the background is still
unanswered. **Charging:** the phone was on its charger throughout and still went from 35 % to 30 % during that
develop: hot and working, it drew more than the charger gave.

**`the mosaic as a picture`** (6 minutes), straight after, the phone serious throughout and at 30 % on the charger.
The phone's encoder takes the picture: 4224 × 3024 HEVC 4:2:0 10-bit at 30 frames a second, hot, nothing dropped,
the rate asked given (397, 153 and 60 Mbit/s). Packing it takes 2.2 ms a frame on the GPU against 1.7 for the two
planes, and the app's footprint was at most 566 MB against about 490.

| Take | Rate used | Luma, mean / RMS | Luma over 8 | Chroma, mean / RMS | Grey, RMS (sensels; curve steps) | Grey, RMS at mid levels (sensels) |
|---|---|---|---|---|---|---|
| Two planes, 400 asked | 401.9 Mbit/s | 7.15 / 10.31 | 29.4 % | 2.05 / 2.91 | 0.48; 1.18 | 3.39 |
| A picture, 400 asked | 397.5 Mbit/s | 8.86 / 12.34 | 38.6 % | 2.97 / 4.20 | 0.66; 1.62 | 4.88 |
| Two planes, 150 asked | 151.1 Mbit/s | 10.97 / 15.29 | 45.6 % | 3.12 / 4.34 | 0.85; 2.02 | 10.67 |
| A picture, 150 asked | 153.3 Mbit/s | 12.06 / 16.42 | 51.0 % | 3.73 / 5.21 | 0.92; 2.23 | 11.13 |
| A picture, 60 asked | 59.9 Mbit/s | 15.39 / 20.36 | 61.5 % | 4.22 / 5.88 | 1.14; 2.62 | 21.03 |

At the same rate the picture loses more than the two planes: about a third more at 400 Mbit/s (1.62 curve steps
against 1.18), a tenth more at 150. The encoder sees the Bayer pattern as a fine checker wherever colours differ
and spends bits on it, where the planes give it red and blue as smooth pictures of their own. At 60 Mbit/s the
picture still loses about the sensor's noise at black (1.14 DN), but in the mid levels four times what the picture
at 400 loses. So
the two planes stay the default; the picture is for a take that must play as a grey picture in any player. The five
takes developed combined at 30–34 frames a second, two at once (serious).

**`camera controls`** (5 minutes), straight after, serious throughout, 30 % on the charger; 24 frames a second with
the half size beside the mosaic, as the plan asks. What the camera did (its own readings once a second, and each
frame's metadata in `frames.csv`):

| Take | Asked | What the camera did | |
|---|---|---|---|
| Shutter at an angle | 180°, the ISO from the meter | 41.6 ms (a whole frame at 24) and ISO 5184 | not held (held since: below) |
| Both by hand | 1/50 s, ISO 400 | 20.0 ms and ISO 399 as the session opened; a second later 33.2 ms and ISO 409, then 41.6 ms and ISO 5184, the mode still custom | not held |
| ISO by hand | ISO 200, the shutter from the meter | ISO 427, 41.6 ms | the ISO not held |
| White balance | 3200 K; 5600 K | gains red 1.61, blue 2.69; red 2.34, blue 1.70 (the camera's own: 2.02, 2.45) | held |
| Focus by hand | near; far | the lens at 0, then at 1, focus locked | held |
| Turned | as a portrait | the movie turned 90° (its transform), whatever the phone's hold | right |
| Undercranked | 6 frames a second, played at 24 | 121 frames at 6.00 a second; the movie 5.04 s at 24, no sound; the shutter 66.7 ms (as long as the format allows, not 180°) | right but the shutter |
| Overcranked | 60, played at 24 | 604 frames at 59.97 a second; the movie 25.18 s at 24, no sound; the shutter 16.6 ms | right but the shutter |

Every take kept its rate with nothing dropped, and the half size developed afterwards at 96–106 frames a second (78
from 6 frames a second, 148 from 60). White balance, focus, the turn and the rates work; **the shutter and the ISO
held by hand do not**: what was set as the session opened was the camera's own choice a second later (in this
dark room, its longest shutter and highest ISO), though the camera still said it was in its custom mode, and no
code of the app sets those values then. The control now sets again, five times a second, whatever is held by hand
when the camera has moved from it, and writes down what it found (`control` events with `heldAgain`).

**Run again with that** (00:08, the phone still serious on the charger), every control holds, by each frame's own
metadata:

| Take | Asked | The frames |
|---|---|---|
| Shutter at an angle | 180° at 24, the ISO from the meter | 20.83 ms, ISO 5184 (the meter, in the dark) |
| Both by hand | 1/50 s, ISO 400 | 20.0 ms, ISO 399 |
| ISO by hand | 200, the shutter from the meter | ISO 200, 41.6 ms (the meter) |
| Undercranked | 180° at 6 frames a second | 83.3 ms |
| Overcranked | 180° at 60 | 8.33 ms |

What moved them: in the first two to three seconds after the session starts running, the camera puts its own
exposure in place of the one set before (found 33.3 ms at ISO 691, 41.6 ms at 5184, 166 ms, 16.6 ms: its choices
for the dark room), one to six times, and never after. The settings are made before `startRunning`, and the
session's start overrides them while it settles, whatever the mode says. Held again within a fifth of a second each
time, they were in place before the standby ended, so every frame of every take was as asked. White balance, focus,
the turn and the rates were as before. The develops at half size held at most 178 MB, with 3.36 GB left.

**`two tracks: on the phone alone`** (00:19, about 30 minutes), the build with the fixes, the phone serious from the
first take to the last, on the charger, its battery steady at 30 %. Takes of 60 s unless said:

| Take | Frames written | GPU a frame (mean / p95) | Peak footprint |
|---|---|---|---|
| Half size live, 30 fps | all 1,823 | 4.2 / 4.4 ms | 385 MB |
| Half size live, 60 fps | all 3,607 | 4.2 / 4.4 ms | 395 MB |
| Half size with the highlights rebuilt, 30 fps | all 1,804 | 20.3 / 32.9 ms | 613 MB |
| Half size with the highlights rebuilt, 60 fps | 1,978 of 3,607 (1,629 dropped, the GPU busy) | 29.9 / 38.4 ms | 630 MB |
| Half size, red and blue as sited, 30 fps, 20 s | all 619 | 1.9 / 2.1 ms | 382 MB |
| The mosaic, 60 fps, 400 Mbit/s | all 3,649 | 1.9 / 2.3 ms | 519 MB |
| Both tracks, 30 fps (the mosaic at 250 Mbit/s and the half size beside it) | all 1,824, and all of the half size | 5.8 / 6.2 ms | 574 MB |
| Both tracks, 60 fps (400 Mbit/s and the half size) | all 3,616, and all of the half size | 6.1 / 6.5 ms | 665 MB |
| Half size live, 30 fps, 10 minutes | all 18,025 | 4.2 / 4.4 ms | 382 MB |
| Half size live, 60 fps, 5 minutes | all 18,010 | 4.2 / 4.4 ms | 398 MB |

The half size holds live at 60 frames a second on the hot phone, for minutes on end, and so do both tracks at once: the mosaic and a
movie any player shows, from one pass, with nothing dropped from either. Rebuilding the highlights holds at 30 but
not at 60, where it takes nearly twice a frame's time: at 60 the highlights are for the develop afterwards. The
mosaic at 60 developed afterwards at half size at 123 frames a second (peak 187 MB, 56 MB after); the 30 fps mosaic
at half size with the highlights rebuilt, at 40 (peak 378 MB).

**The same plan again, cool (04:01).** Three hours after it ended, the app ran `two tracks: on the phone alone`
a second time by itself, under the same name: the main screen, shown again, read the launch's arguments again and
started the plan from its first step (`Autopilot.launchPlan`, now taken once a launch). Its takes are on the SSD and
its records in `testdata/cache/autopilot/two-tracks-phone-20261212-040110`. The phone had cooled (nominal, then
fair; 85 % on the charger), so it is the cool counterpart of the hot run:

| Take | Hot (00:19) | Cool (04:01) |
|---|---|---|
| Half size with the highlights rebuilt, 60 fps | 1,629 of 3,607 dropped; GPU 29.9 ms | 6 dropped; GPU 12.5 ms |
| Half size with the highlights rebuilt, 30 fps | none dropped; GPU 20.3 ms | none dropped; GPU 20.4 ms |
| The 30 fps mosaic developed at half size with the highlights | 40.3 fps | 81.3 fps |
| The 60 fps mosaic developed at half size | 123.3 fps | 122.2 fps |
| Everything else (half size live, both tracks, 10 and 5 minutes) | every frame | every frame, the same GPU times |

Heat more than halves the GPU's speed for heavy work: the highlights rebuilt live hold at 60 when the phone is
cool, not when it is hot, and their develop runs twice as fast cool. Light work is not slowed at all (the half size,
both tracks, the develop without highlights, held by the decoder and the encoder). At 30 frames a second the GPU
takes the same 20 ms hot or cool, a sign that it clocks down when it has time to spare: a frame's GPU time is not a
measure of the work alone.

**On the Mac, from the SSD (2026-12-12, morning).** Every movie of the night read back (`AVAssetReader`, 76 movies:
each developed, half-size and live movie): every one has exactly the frames its take wrote, at the rate it plays at,
with the sound where it should be and none in slow or fast motion; the half size recorded beside the mosaic plays
at 24 like the develop. The developed movies sit beside their takes on the SSD. In the dark room the pictures are
black to the eye, but their levels show the controls: 1/50 s at ISO 400 about forty times darker than 180° at ISO
5184, and 3200 K bluer than 5600 K (red over blue 0.92 against 1.92), as a white balance set lower makes it. The
phone's 400 Mbit/s picture take, copied into `testdata/cache/phone-20261212-picture` (checked by SHA-256) and
measured on the Mac (`opengate-develop quality`), gives the phone's figures to the last digit, all 22 over the same
21 frames: the Mac's decoder reads the phone's HEVC as the phone does, and the same kernels give the same codes on
the Mac's AMD GPU and the phone's.

**By day (09:48–10:02).** The owner ran two plans, the phone cool (nominal throughout) and off its charger (80 → 75 %),
the takes going to the SSD: `camera controls`, then `daylight: planes, picture, both tracks`
(`Plans/daylight-arrangements.json`): the three ways to record the mosaic on one scene, 20-second takes with a
reference frame every second. The light held through the second plan: the camera's own exposure at ISO 77 and about
1/500 s on every take, the develop's gain 3.4 (12 at night).

| Take | Rate used | Luma, mean / RMS | Luma over 8 | Chroma, mean / RMS | Grey, RMS (sensels; curve steps) | Grey, RMS at mid levels (sensels) |
|---|---|---|---|---|---|---|
| Two planes, 400 asked | 209.3 Mbit/s | 1.43 / 1.92 | 0.06 % | 0.61 / 0.96 | 3.94; 1.48 | 2.90 |
| A picture, 400 asked | 138.1 Mbit/s | 1.84 / 2.48 | 0.45 % | 1.24 / 1.80 | 6.01; 2.21 | 4.44 |
| Two planes, 120 asked | 122.2 Mbit/s | 1.87 / 2.52 | 0.51 % | 0.80 / 1.22 | 5.50; 2.02 | 4.00 |
| A picture, 120 asked | 91.9 Mbit/s | 2.39 / 3.24 | 2.18 % | 1.62 / 2.37 | 8.27; 2.95 | 5.97 |
| Two planes, 50 asked | 47.9 Mbit/s | 3.28 / 4.54 | 6.92 % | 1.38 / 2.05 | 10.72; 3.70 | 7.37 |
| A picture, 50 asked | 42.2 Mbit/s | 3.28 / 4.52 | 6.96 % | 2.34 / 3.45 | 11.84; 4.17 | 8.46 |
| Both tracks, 30 fps: two planes (400 asked) and the half size | 268.2 Mbit/s | 1.43 / 1.92 | 0.06 % | 0.61 / 0.96 | 3.95; 1.48 | 2.91 |
| Both tracks, 60 fps: two planes (400 asked) and the half size | 319.6 Mbit/s | 1.91 / 2.64 | 0.83 % | 0.68 / 1.06 | 5.21; 1.90 | 3.75 |

- **By day the encoder stops short of a high rate.** Asked 400 Mbit/s, it gave the two planes 209 (268 in the
  both-tracks take, on the same scene) and the picture 138. Asked 120 and 50, it gave the planes the rate and the
  picture about three quarters and five sixths of it. At night it gave every rate asked, since noise uses every bit.
  So the picture's best by day is what the encoder will give it, about 140 Mbit/s: it then loses as much luma as
  the planes at 120, and twice the planes' colour error at 400.
- **Bit for bit, the picture loses the same luma and more colour.** At about the same rate (the picture's 138
  against the planes' 122; 42 against 48), the developed luma loses the same (1.84 against 1.87; 3.28 and 3.28), the
  colour half as much again to twice as much (1.24 against 0.80; 2.34 against 1.38), and the mosaic itself about a
  tenth more (2.21 curve steps against 2.02). The colour is where the picture's fine checker, which the encoder
  smooths, ends up after the develop.
- **Both tracks hold by day too:** every frame of both at 30 and at 60 (623 and 1,202; the half size at 33 and 51
  Mbit/s), 6.1 ms a frame on the GPU, the app's footprint at most 576 and 673 MB. Beside the half size, the mosaic
  loses what it loses alone, the same to the second decimal (the two files differ from the third): the second
  encoder costs the mosaic nothing. At 60 frames a second the planes lose a little more (5.3 Mbit a frame against 7–9
  at 30), about what they lose at 120 Mbit/s at 30.
- **Against the night:** a fifth of the developed luma's loss at 400 (1.43 codes against 7.15), and big errors
  almost gone (0.06 % over 8 against 29 %): the develop multiplies by a quarter of the night's gain, and there is no
  noise to spend bits on. In the mosaic's own curve steps, the planes lose a little more by day (1.48 against 1.18),
  on half the bits.
- **The develop:** every take at full size in colour at 34–38 frames a second, at most 1.27 GB of memory with 2.27 GB
  left, 69–70 MB after each. The plan took 8 min 54 s and 9.2 GB on the SSD (the app's estimate: 20 minutes, 9.3 GB).
  Read on the Mac, every mosaic, develop and half-size movie has all its frames.

So the two planes stay the default, by day too: the same luma for the same bits, better colour, and a higher ceiling,
since asked 400 the encoder gives them half again the bits it gives the picture. For a movie any player shows, both
tracks: the half size costs the mosaic nothing, cool or hot. The picture only where one file must play everywhere,
with about twice the colour error.

**`camera controls` by day** (09:48). Every take kept its rate with nothing dropped, and the white balance, focus,
turn and rates worked as at night. The shutter and ISO held by hand held on every frame of their takes: 1/50 s at
ISO 400 (20.0 ms, ISO 399), ISO 200 with the meter's shutter (0.93 ms), 180° at 6 frames a second (83.3 ms) and at
60 (8.33 ms). Each was held again one to seven times in its first seconds, as at night. In sunlight a 180° shutter
wants an ND filter: the ISO at its least (54), and still the meter over its target by 2.4 stops or more (as far as
it reads) at 1/48 s and 1/12 s, by 1.2 at 1/120 s.

One take changed half-way. 180° at 24 with the ISO from the meter held 1/48 s at ISO 54 for its first 2.8 s (67
frames). Then the controls changed to the camera's own exposure: a `controls` event 2.6 s into the take, which
nothing in the plan asks for, and the rest of the take at the camera's choice (8.2 ms, falling to 0.26). The owner had
set the shutter to auto on the camera screen, the picture being white: not a fault. The camera screen's controls
stay live while a plan runs (the owner's choice), so a plan's takes are as asked unless the screen is used.

### How iOS gives an app the camera

All of it is AVFoundation, apart from ARKit. These are the ways to call it, from the most done for the app to the
least:

| Way | What the app gets | For this recorder |
|---|---|---|
| `UIImagePickerController` | the system's camera interface; the movie when done | nothing to set: no |
| `AVCaptureMovieFileOutput` | a movie written by the system: HEVC, ProRes, Apple Log 2 and, on the 17 Pro, ProRes RAW, stabilised by the system, with almost no work for the app | Apple's processing, not ours: no develop of our own, and ProRes RAW's size |
| `AVCaptureVideoDataOutput` (this recorder) | every frame as a pixel buffer, processed (YUV, Apple Log 2) or, on the 17 Pro, the sensor's Bayer frames (`btp2`), for the app to do anything with; with `AVAssetWriter`, any movie the app likes (ProRes RAW included, iOS 26) | the only way to develop the frames ourselves; every pixel's cost is the app's, and stabilisation is not applied (below). With a RAW format, `deliversPreviewSizedOutputBuffers` gives small processed 4:2:2 frames instead, meant for proxies: untried |
| `AVCaptureVideoPreviewLayer` | a preview the system draws, at almost no cost to the app | shows Apple's processing, not what is recorded; the camera screen's "the camera's" preview |
| `AVCaptureDataOutputSynchronizer`, `AVCaptureMultiCamSession` | several outputs' frames matched in time; two cameras at once | two cameras for the LiDAR's depth beside the frames ("Two tracks"), not yet run |
| `AVCapturePhotoOutput` | stills, ProRAW and Bayer RAW | stills only |
| ARKit | frames with the phone's pose, already tracked | its own formats and rate, not open gate: no |

The trade-off is always the same: the more the system does, the less it costs the app, and the less the app
decides. Only the data output lets Tonalité's develop make the picture, and then the GPU's work, the preview,
stabilisation and the writing are all the app's. Apple's own stabilisation is not applied to RAW frames: the
system attaches its stabilisation and lens-correction metadata to each unstabilised frame instead
(`kCVPixelBufferProResRAWKey_MetadataExtension`, an item named `com.apple.vdd` of 128 bytes a frame), for ProRes
RAW software to apply at playback. Its payload is not documented; the recorder now keeps it, frame by frame. Core
Motion gives an app the phone's motion at 100 samples a second at most (the batched sensors that go faster are
the Watch's).

### Still open

- **The look** (the owner's, by eye): the HLG transform is a placeholder: diffuse white (1 after the frame's gain)
  at 75 % HLG signal (ITU-R BT.2408), no tone curve, so the sensor's clip lands near HLG's peak at the gains seen
  (about 3.5–3.8). The choice of form (the table above) comes first.
- **The clip level** is fixed at 0.98 for video (Tonalité measures it per photo; a video's must not move).
  Tonalité's own rule gives 0.98 on every frame tried: five, three of them with 0.2–0.6 % of their sensels at
  white. Developed, their clipped areas come out smooth and neutral, with no magenta and no fringes at their
  edges.
- **Dolby Vision 8.4 metadata** comes with the HLG unless it is turned off
  (`kVTCompressionPropertyKey_HDRMetadataInsertionMode`): kept for now, as the Camera app keeps it.
- **The Mac's HEVC encoder** is software at this size (about 2.5 s a frame), so `opengate-develop movie` is only
  for short clips: the phone is where the movie path is really tested.

## The test app: `ios/OpenGateLab`

Written 2026-12-08 on the server; built, signed and installed from the owner's Mac on 2026-12-09.

**Since 2026-12-10 the app is kept light and simple, and most tests run from anywhere:** in hand or set down, on
the battery or the charger, with no Mac and no SSD. The owner chose the strategy (capture now, develop later), so
the app is now built around it. The main screen has:

| Part | What it does |
|---|---|
| Status | heat, battery and charging, free space where the takes go, refreshed every 5 seconds |
| Where the takes go | "This iPhone" (the app's Documents, seen in the Files app under On My iPhone, OpenGateLab: only since 2026-12-11, when `UIFileSharingEnabled` moved into the Info.plist, which Xcode had left out as a build setting) or a folder the user picks (the SSD); checked again each time the app comes back, so an unplugged SSD is noticed before a take |
| Plan | while a plan runs: its step, a prompt with Continue when it asks for something, Stop; after the app was closed in the middle of one (since 2026-12-12), Interrupted plan: the step it stopped at, Go on from there, or Discard |
| Developing | the develop under way: take, frames, progress |
| Camera | the recorder as a camera, with the capture stage by default; the screen shows the camera's own preview between and during takes, and a bar of the camera's controls (shutter, ISO, white balance, focus, frame rate and the rate it plays at, the turn) |
| Develop | the takes not yet developed: one, or all; the movies developed, newest first, each with Share (to Photos, AirDrop or Files) |
| Tests | the plans, each with its time and space estimated, and Run; Import a plan (a JSON file from the Files app); the single tests below |
| Results | every plan's and run's folder: its summary in plain lines, and Share logs (a zip of everything but the movies, for Mail, AirDrop or Files); Share the app's log (every line, with the time of day, across launches and crashes; each zip has it too, as `app-log.txt`) |
| Settings | the few that matter (the capture stage, frame rate and the rate it plays at, the mosaic's rate and arrangement, sound; the camera's controls; the developed movie's codec and rate, and whether to delete the mosaic once developed); everything else under Lab settings |

**How it looks (since 2026-12-12).** The app follows Tonalité's style guide (`docs/STYLE.md` in
`LeoSavard/tonality-editor`) and the decisions tonalite-ios took from it, in `OpenGateLab/Style.swift`: the picture
first, with one action that clears everything else from it; neutral greys (a ground of #3a3a3a, panels of #444444)
so that nothing on the screen tints how the picture is judged; one accent, the pick blue (#8fb3e8), for what is
chosen or under way, and red only for recording and errors; controls 36 points high with a 44-point target, slider
rows of 56; squircles for controls, round only for marks; nothing smaller than 12 points; words that say what
something is, rather than abbreviations.

| Screen | What changed |
|---|---|
| Camera | the picture on the neutral ground, nothing over it but one chip (recording and its time, or Standby; AE/AF held; the share clipped, recording the mosaic), false colour's key when it is on, and the eye at the top right, which leaves the picture alone (the record button stays); under it, the waveforms, Zebras, False colour and the Look (recording the mosaic), the exposure slider, the controls' bar and one line (time left at this rate, battery, the phone's heat), whose info button shows the recorder's full figures instead and is remembered; at the bottom, Close (or Stop plan), the record button (a squircle with a red dot, a square while recording, which VoiceOver names) and the takes so far |
| The controls' bar | each chip one line, the control's name and its value (Shutter 180°, ISO auto…); the chip whose panel is open, and the value chosen in a panel, in the pick blue |
| Main, Tests, Settings, Results | the neutral ground and panels; Camera is the one wide button; the interrupted plan; the log's lines in the muted grey |

The last lines of the log stay at the bottom. The plans that need no particular place:

| Plan | Time, space | What it answers |
|---|---|---|
| `quick check` | about 4 minutes, 3 GB | does everything work: 30 s of the mosaic with a reference frame every 2 s, the quality check, the develop |
| `anywhere` | about 25 minutes, 25 GB | what the mosaic loses at 400, 250 and 150 Mbit/s (three takes of 20 s, references compared on the phone); whether 5 minutes hold 30 fps with the screen on; how fast the phone develops; what happens to a develop when the user leaves the app |
| `profiles` | a few minutes | every develop setting timed on one frame |
| `two tracks: for the workstation` | about 12 minutes, 3 GB | which cameras run with the LiDAR (the survey); what the LiDAR sees on its own; what the mosaic loses at 5 frames a second and 4, 2, 1 and 0.5 MB a frame, at 2 and 10 frames a second, and with key frames 10 s apart; takes with the LiDAR's depth from the main camera and the telephoto ("Two tracks") |
| `two tracks: on the phone alone` | about 30 minutes, 12 GB | whether the half size holds live at 30 and 60 frames a second, with and without the highlights; how fast the develop after a take runs at half size; ten minutes live at 30 and five at 60, as the phone warms |
| `develop: frames at once` | about 6 minutes, 5 GB | how much faster the develop is with three frames on the GPU at once than one ("Frames at once") |
| `camera controls` | about 8 minutes, 3 GB | each of the camera's controls in a take, then 6 frames a second played at 24 and 60 played at 24 ("The camera's controls") |
| `the mosaic as a picture` | about 12 minutes, 4 GB | the mosaic as two planes against a picture: whether the phone's encoder takes the picture, its bits and what it loses ("The mosaic as a picture") |

The desk plans (`smoke`, `screen-cost`, `worst-case`, `mosaic`) keep the charger and the SSD. Before a plan starts,
the app checks that the space it needs is there (its estimate, a tenth more, and 2 GB in reserve) and refuses it
otherwise. The tests from before, below, are still there, under Tests.

The app writes everything to the folder chosen, for analysis off the phone:

1. **Survey:** every format of every back camera, the LiDAR depth camera among them (subtype, size, frame rates,
   colour spaces, binning, field of view; since 2026-12-11 also whether it may run beside another camera, its ISO
   and exposure ranges, the stabilisation it offers and the depth maps it comes with), and which cameras the phone
   lets run together → `formats.json`. Its last lines say, camera by camera, whether the open gate can be recorded
   with the LiDAR's depth beside it.
2. **RAW capture:** the main camera's largest `'btp2'` format at 60 fps (or 30), white balance locked; the frames
   written to a ProRes RAW movie by Apple's encoder (`raw.mov`), and frames 0, 1, 2, 30 and 60 dumped as their raw
   buffers with every attachment (`frameNNNN.*.bin`, `.json`); arrival times, drops and refusals → `stats.json`.
   **The packing is then worked out by comparison:** the clean decoder (`tonality-nle-prores-raw`) decodes
   `raw.mov`, and the dumps of the same frames are fitted to its mosaic. That is black-box work on our own
   recordings, clean-room safe (docs/CLEAN-ROOM.md).
3. **Encoder test:** VideoToolbox sessions with the hardware encoder required, HEVC Main 10, at 4224 × 3024,
   4032 × 3024 and 3840 × 2160; 240 synthetic frames each, as fast as accepted, in four modes (as first run, real
   time, speed before quality, two sessions at once). Then each codec test 4 offers, at the output's 4216 × 3016,
   as fast as it goes and in real time: frames a second, the rate it makes, hardware or not → `encoder.json`.
4. **Record open gate** (added 2026-12-09): the recorder above, with its settings on a screen of their own and kept
   between launches:

   | Setting | Choices |
   |---|---|
   | Take | 1, 2, 5, 10, 15, 24, 25, 30 or 60 fps; 5 s to 10 minutes; the camera (main, telephoto, ultra wide); the LiDAR's depth beside it; exposure capped or held by hand ("Two tracks") |
   | Encoding | HEVC 4:2:0 or 4:2:2, ProRes 422 Proxy, LT, 422, HQ, 4444, 4444 XQ; HEVC's mean rate (50–400 Mbit/s), speed before quality, key frames every 0.5, 1 or 2 s; sound none, AAC or 24-bit PCM |
   | Develop | working images in 32 bits, 16-bit pyramid, 16-bit pyramid and RCD, or 16 bits throughout; tiles or Tonalité's passes; each of the four optimisations; frames on the GPU at once (1–4) |
   | Logging | every frame's events; profile before the take; also profile every other develop setting |

   **Sweeps** record one take after another, each varying one thing from the settings as they are, in a folder of
   their own with `sweep.json`, cooling down between takes (at least the set time, then until the phone is as cool
   as when the sweep began, ten minutes at most; it says so when the phone is charging, which adds heat): every codec; the develop settings (each precision, each optimisation off, the passes); HEVC at 100,
   150, 200 and 300 Mbit/s, with and without speed before quality.

   **What a take writes:**

   | File | What it holds |
   |---|---|
   | `device.json`, `settings.json` | the phone (model, system, memory, GPU) and the settings, written first |
   | `events.jsonl` | one JSON object a line, flushed every second, on the host clock that capture and the GPU share: `frame` (arrival, the frame's age, frames in flight, whether the encoder was ready, or why it was dropped), `gpu` (start, end, time queued), `append` (time in the writer, how long it waited, refusals with the writer's error), `drop` (the camera's own drops and reason), `tick` once a second (thermal state, the camera's system pressure and its causes, memory footprint and what is left, CPU cores busy, battery, low power, free disk, GPU memory, the camera's ISO, exposure, lens and white balance, the session's and writer's state, the counters so far), `notice` (session errors and interruptions, thermal and power changes, memory warnings, the app leaving the screen), `compile`, `profile`, `writer`, `movie` |
   | `stats.json` | the summary: frames received, developed, written and dropped by reason; GPU and append times (mean, p50, p95, p99, max); the phone's extremes; the kernels' compile times; the profiles; the movie as written, read back (codec, size, rate, colour tags, sound) |
   | `opengate.mov`, `log.txt` | the take, and the log as shown |

   Every 30th frame (a setting) is developed with each pass in a command buffer of its own, so that `stats.json`'s
   `passMs` and the `gpu` events' `passes` show which passes slow down as the phone warms, take by take.
5. **Camera** (added 2026-12-10): the recorder as a camera is used, to see what it does and whether the phone keeps
   up once a screen and an app's overhead are added. It shows what is being recorded: the output's planes, averaged
   over 4 × 4 blocks and turned back into HLG R′G′B′ (`shaders/ios/preview.wgsl`, `video/hlg_decode.wgsl`), on a
   Metal layer that shows HLG in HDR, with waveforms counted from the same pixels (Y′, or R′, G′ and B′ over one
   another or side by side; `video/waveform.wgsl`, `shaders/ios/waveform.wgsl`; lines at 0, 25, 50, 75 and 100 %
   signal, 75 % being HLG's reference white). Tap to focus and expose there; hold to keep both where they settle;
   double-tap to go back to the centre; exposure compensation in thirds of a stop; record and stop. Between takes
   it still develops every frame, for the preview, with white balance on auto; a take holds it. To measure what
   the preview costs, the settings can turn its waveforms off, or show the camera's own preview instead
   (`AVCaptureVideoPreviewLayer`: Apple's processing, nearly free), or none (then nothing is developed between
   takes).

   On the Mac's Radeon the preview and its waveforms take about 1.1 ms a frame (`opengate-develop preview`, which
   writes both as PNGs from a frame dump). Recording the mosaic (the default), it shows the sensor's frame through
   the monitor instead, with its looks, zebras, false colour and waveforms in stops ("Exposing by the sensor").

   **What a session writes**, in `run-…-camera-…/`: `device.json`, `settings.json`, `log.txt` and one `events.jsonl`
   for the whole session, standby included; each take in `take-NN/` with its `opengate.mov`, `settings.json` and
   `stats.json` (with `previewMs`). Beyond test 4's events: `phase` and `take` (start, end); `gpu` events between
   takes, marked `"phase": "standby"`; `control` (focus, hold, exposure compensation, waveform); and in each `tick`
   the phase, `gpuBusyPercent` (the share of the last second the GPU spent on the develop and the preview: the
   union of their command buffers' spans; `gpuSpanSumPercent` adds them up, and passes 100 % when they overlap), the
   previews done and skipped and the last one's GPU time, frames developed and dropped between takes, the camera's
   focus and exposure modes and compensation, and `screen`: frames shown, display ticks, frames replaced before
   they were shown, the longest gap between ticks (the main thread's worst stall) and the screen's brightness.

   **Beside every take, for stabilisation later** (added 2026-12-10; tests 4 and 5; the setting "Motion and frame
   metadata", on by default), at no cost to the recording that matters (a few hundred CSV lines a second, written
   on queues of their own; nothing computed):

   | File | What it holds |
   |---|---|
   | `motion.csv` | Core Motion's device motion, as fast as it comes (100 a second is the most it gives an iPhone), from a second before the take: the time on the frames' clock; the attitude as a quaternion and as roll, pitch and yaw; the rotation rate (the gyroscope, bias removed); gravity; the acceleration the user gives the phone. Position is not measured (acceleration integrated twice drifts within seconds) |
   | `frames.csv` | every frame the camera delivered during the take: its number, its capture time on the same clock, its time in the movie if written, what became of it (written, or why dropped), its exposure, gain and light level, the lens position, the intrinsic matrix if the camera gives it, and Apple's metadata extension (above) as hex |

   `stats.json`'s `sidecars` gives the movie's start on that clock, the rate the motion came at, how late Core
   Motion handed samples over (small and positive if its timestamps share the frames' clock, as Apple's
   documentation implies), and the frames' counts by fate.
6. **Autopilot** (added 2026-12-10): tests run one after another with no hand on the phone, from a plan (JSON, in
   `ios/OpenGateLab/OpenGateLab/Plans/`, built into the app). On the phone, Tests runs any of them, or a plan
   imported from Files. Its results go in the app's Documents, `autopilot/<plan>-<date and time>/`: the log,
   `status.json` and `summary.txt`; its takes go where the main screen says. On the Mac,
   `BUNDLE=… DEVICE=… ios/OpenGateLab/run-plan OpenGateLab/Plans/<name>.json` copies
   the plan into the app's Documents and launches the app with it (`devicectl`, by cable or, once paired, over the
   network, so that the phone runs on its battery and keeps the SSD), shows each step as it starts, and copies the
   results back into `testdata/cache/autopilot/`: each run folder's logs (not its movies, which stay on the SSD or
   in the app's Documents), the session's `log.txt` and `status.json` (each step's result, heat and battery before
   and after). A step is `camera` (standby, takes of a set length, a waveform, an exposure compensation), `record`
   (test 4), `cooldown` (a time, then until the phone is as cool as asked), `wait`, `develop` (the plan's takes of
   the mosaic, as the Develop screen develops them; with a prompt shown while it runs, and the mosaic deleted after
   if asked), `quality` (the plan's takes with reference frames, measured as above), `check` (stops the plan unless
   there is enough free space, and battery or the charger; since 2026-12-12 any plan also stops before a step with
   the battery under 10 %, even on the charger, which a hot develop can outrun), `prompt` (a message, then Continue or a set time), `survey` or
   `encoder`, or `depth` (the LiDAR's depth on its own, for a set time); its
   `settings` change the recorder's defaults field by field, and the plan stops before it starts on a field
   that does not exist. `smoke.json` tries each kind of step in about three minutes; `screen-cost.json` asks
   what the camera screen costs: five takes of five minutes at 30 fps (the developed preview with and without
   waveforms, the camera's preview, none, and test 4 with no screen); `worst-case.json` looks for the speed the hot
   phone holds; `profiles.json` times every develop setting on one frame; `mosaic.json` tries the capture and
   develop stages ("The mosaic, recorded"). The plans before it keep the live develop (`"capture": "developed"`).
   The phone must be
   unlocked; the plan keeps it awake. Tried on 2026-12-10 over the network with a plan of one wait: launched,
   watched and its results copied back.

Build and install, on the Mac (the team, bundle ID and device are the owner's, passed in, never stored):
`TEAM=… BUNDLE=… DEVICE=… ios/OpenGateLab/build-and-install`. The team is listed by
`security find-identity -v -p codesigning` and Xcode's accounts; the device by `xcrun devicectl list devices`.

## Sources

- Apple Developer Forums 814335 (ProRes RAW with `AVCaptureVideoDataOutput`, Apple DTS):
  <https://developer.apple.com/forums/thread/814335>; 825883 (Bayer RAW, ProRAW): <https://developer.apple.com/forums/thread/825883>
- M-MODE field notes (4224 × 3024, 60 fps, 12-bit packed): <https://m-mode.cam/resources/field-notes/raw-8-raw-9-proraw>
- AVFoundation API diffs, Xcode 26.0 RC and 26.1 b1: <https://github.com/dotnet/macios/wiki/AVFoundation-iOS-xcode26.0-rc>,
  <https://github.com/dotnet/macios/wiki/AVFoundation-iOS-xcode26.1-b1>
- Open gate in other apps: <https://petapixel.com/2025/09/26/you-can-actually-record-prores-raw-open-gate-internally-on-iphone-17-pro/>,
  <https://www.cined.com/blackmagic-camera-app-3-1-2-update-for-ios-released-adds-1920x1440-open-gate-and-polishes-3-1-features/>,
  <https://epictutorials.com/blogs/articles/opencam-for-iphone-open-gate-video-with-apple-log>
- The iOS 26.5 SDK's `CVPixelBuffer.h`, `AVCaptureVideoDataOutput.h`, `AVCaptureSession.h`, `AVVideoSettings.h`.
- Depth and several cameras ("Two tracks"): the LiDAR depth camera with the telephoto and ultra wide, WWDC 2022,
  "Discover advancements in iOS camera capture", <https://developer.apple.com/videos/play/wwdc2022/110429/>, and
  Apple Developer Forums 702875, <https://developer.apple.com/forums/thread/702875>; the formats a session of
  several cameras allows, WWDC 2019, "Introducing Multi-Camera Capture for iOS",
  <https://developer.apple.com/videos/play/wwdc2019/249/>; Apple's reference for `AVCaptureMultiCamSession`,
  `AVCaptureDepthDataOutput`, `AVDepthData`, `AVCameraCalibrationData` and
  `AVCaptureConnection.isLowLightVideoNoiseReductionEnabled`, <https://developer.apple.com/documentation/avfoundation>;
  the raw DEFLATE of `COMPRESSION_ZLIB`, <https://developer.apple.com/documentation/compression/compression_zlib>.
- The A19 Pro's memory (LPDDR5X-9600, about 76 GB/s): <https://www.notebookcheck.net/Apple-A19-Pro-Processor-Benchmarks-and-Specs.1126974.0.html>,
  <https://wccftech.com/a19-pro-vs-a19-in-depth-specifications-differences-table>
- The curve (12 bits in 10): the Anscombe transform and its generalisation, <https://en.wikipedia.org/wiki/Anscombe_transform>;
  square-root coding matched to photon noise, <https://arxiv.org/pdf/2207.05601>; Nikon's lossy NEF,
  <https://www.photonstophotos.net/NikonInfo/NEF_Compression.htm>; Apple Log's constants (colour-science),
  <https://colour.readthedocs.io/en/latest/_modules/colour/models/rgb/transfer_functions/apple_log_profile.html>;
  S-Log3, <https://wikis.utexas.edu/download/attachments/148027475/Sony_Gamut_S-Log3.pdf?api=v2>; ARRI LogC4,
  <https://www.afcinema.com/IMG/pdf/9/2/e/arri_logc4_specification.pdf>; JPEG XS for Bayer mosaics (Star-Tetrix),
  <https://research.dial.uclouvain.be/handle/2078.5/108501>, <https://arxiv.org/pdf/2209.00932>; LOCO-I, the
  predictor of JPEG-LS, for the lossless costs, <https://doi.org/10.1109/83.855427>.
