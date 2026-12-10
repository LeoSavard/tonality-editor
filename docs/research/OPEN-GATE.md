# Open gate without ProRes RAW's size

*Part of Tonalité NLE, by LeoSavard on GitHub. Investigated 2026-12-08; the test app was run on the owner's iPhone 17
Pro (iOS 27.2.1) on 2026-12-09: [Results](#results-2026-12-09).*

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
| `crates/nle-shaders` | Composes the WGSL (Tonalité's `//! requires:`, from this repository's `shaders/` or the Tonalité submodule's), translates the twenty-nine kernels to MSL with naga 30.0.1 as wgpu does (bounds checks included; three options of its own, below), and checks in tests that the committed MSL and generated uniforms are current. `cargo run -p nle-shaders --bin nle-msl -- ios/OpenGateKit/Sources/OpenGateKit/Kernels` regenerates them. Several kernels come from one entry through its pipeline-overridable constants (`override`): the output in each chroma layout, and each tile optimisation switched off; the branches a constant rules out are dropped, with the workgroup memory only they used. |
| `ios/OpenGateKit` | A Swift package: the kernels compiled when first used (or ahead, `Kernels.prepare`), `Btp2Frame` (a frame's description from its attachments), `RawDeveloper` (the passes, from a `'btp2'` frame or from a decoded ProRes RAW frame's 16-bit mosaic; its precision, schedule and optimisations), `HLG` and `HLGMovieWriter` (the biplanar buffers; HEVC 4:2:0 or 4:2:2, or ProRes 422 Proxy to 4444 XQ, HLG, with AAC or PCM sound), `MovieInfo` (a finished movie's tracks, read back), and `opengate-develop`, a Mac command that runs it all on OpenGateLab's dumps. |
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

Written 2026-12-08 on the server; built, signed and installed from the owner's Mac on 2026-12-09. It writes everything to a folder the user picks, on an external SSD, for analysis off the phone:

1. **Survey:** every format of every back camera (subtype, size, frame rates, colour spaces, binning, field of
   view) → `formats.json`.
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
   | Take | 24, 25, 30 or 60 fps; 5 s to 10 minutes |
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
   | `events.jsonl` | one JSON object a line, flushed every second, on the host clock that capture and the GPU share: `frame` (arrival, the frame's age, frames in flight, whether the encoder was ready, or why it was dropped), `gpu` (start, end, time queued), `append` (time in the writer, how long it waited, refusals with the writer's error), `drop` (the camera's own drops and reason), `tick` once a second (thermal state, memory footprint and what is left, CPU cores busy, battery, low power, free disk, GPU memory, the camera's ISO, exposure, lens and white balance, the session's and writer's state, the counters so far), `notice` (session errors and interruptions, thermal and power changes, memory warnings, the app leaving the screen), `compile`, `profile`, `writer`, `movie` |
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
   it still develops every frame, for the preview, with white balance on auto; a take holds it.

   On the Mac's Radeon the preview and its waveforms take about 1.1 ms a frame (`opengate-develop preview`, which
   writes both as PNGs from a frame dump).

   **What a session writes**, in `run-…-camera-…/`: `device.json`, `settings.json`, `log.txt` and one `events.jsonl`
   for the whole session, standby included; each take in `take-NN/` with its `opengate.mov`, `settings.json` and
   `stats.json` (with `previewMs`). Beyond test 4's events: `phase` and `take` (start, end); `gpu` events between
   takes, marked `"phase": "standby"`; `control` (focus, hold, exposure compensation, waveform); and in each `tick`
   the phase, `gpuBusyPercent` (the share of the last second the GPU spent on the develop and the preview), the
   previews done and skipped and the last one's GPU time, frames developed and dropped between takes, the camera's
   focus and exposure modes and compensation, and `screen`: frames shown, display ticks, frames replaced before
   they were shown, the longest gap between ticks (the main thread's worst stall) and the screen's brightness.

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
- The A19 Pro's memory (LPDDR5X-9600, about 76 GB/s): <https://www.notebookcheck.net/Apple-A19-Pro-Processor-Benchmarks-and-Specs.1126974.0.html>,
  <https://wccftech.com/a19-pro-vs-a19-in-depth-specifications-differences-table>
