# Capture: pictures and movies from the iPhone

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub; begun in Tonalité NLE. Planned 2026-12-10 at the owner's word: OpenGateLab's recorder becomes
the NLE's capture module, on Tonalité's rendering, as simple and modular as Tonalité's own modules.*

*Brought from tonality-nle with its history on 2026-12-16 (ONE-SERVER.md, step 1); tonality-nle is archived. Its PLAN.md, HANDOFF.md, MODULES.md and INSTALL.md, named below, stayed there: the video plan is now [VIDEO.md](VIDEO.md) and [ONE-SERVER.md](ONE-SERVER.md); the app's documents (APP.md) are tonalite-ios's; the ProRes RAW decoder's clean room and specification are its own, private (VIDEO.md, "ProRes RAW").*

[research/OPEN-GATE.md](research/OPEN-GATE.md) is the research: why open gate, what the phone can do, what was
measured. This page is the module's design: what it is made of, how it plugs into the NLE and into Tonalité, and the
steps to get there. [MODULES.md](MODULES.md) has the rules every module follows.

## What it does

- **Movies.** The main camera's open-gate RAW frames (4224 × 3024, 12-bit Bayer) are recorded as the sensor's mosaic,
  packed by the GPU and compressed by the hardware HEVC encoder, about 3 GB a minute at 400 Mbit/s instead of ProRes
  RAW's 20 GB. That is the capture stage: light enough for a hot phone on its charger, with the screen on, for long
  takes (the owner's worst case). The take is developed on the phone when the user chooses, through Tonalité's RAW
  ingest, into 10-bit HLG HEVC (the develop stage). The mosaic stays the take's original, as a RAW file stays a
  photo's.
- **Two ways of working, being compared** (2026-12-11; research/OPEN-GATE.md, "Two tracks"; written without a Mac,
  not yet on the phone). For a workstation: the mosaic at a low frame rate and a low rate, from the camera chosen
  (main, telephoto or ultra wide), with the LiDAR's depth beside it where the phone allows, developed on a Linux
  machine ("On a Linux machine"). On the phone alone: 30 or 60 frames a second developed at half size with no
  demosaic, 2112 × 1512, while recording or after the take.
- **Pictures** (not built). The same camera's Bayer RAW as a DNG, written by iOS (`AVCapturePhotoOutput`). Tonalité
  opens a DNG as it opens any RAW photo, so a picture needs no format of ours.
- **Where they go.** A folder the user picks (an external SSD), or the phone. From there into the NLE as clips, and
  into Tonalité as photos, through the server's uploads (PLAN.md §5.3; Tonalité's module `intake`).

## How it fits

```
Tonalité (third_party/tonality)        the WGSL: RAW ingest (normalise, highlights, RCD), develop;
   │                                   tonality-engine runs it on wgpu (the server)
   │ naga, at build time (crates/nle-shaders: nle-msl)
   ▼
TonalityMetal ─▶ TonalityRaw ─▶ NLEVideo ─▶ NLECapture ─▶ the NLE's iPhone app (phase 3)
 the runner       the ingest     HLG, movies   the module    OpenGateLab (the lab, for tests)
                                                   │
                                                   │ take folders (below)
                                                   ▼
                                  nle serve, feature `capture`: a take is a clip
```

One renderer: the phone runs the same WGSL as the server, translated by naga. Swift never writes a pixel operation;
it chooses kernels by name, fills their uniforms and dispatches them.

## The parts

The Swift package `ios/NLEKit` (`ios/OpenGateKit` until 2026-12-10) holds four libraries, each with one job, each
depending only on those before it. The app chooses what it links; a native Tonalité for iOS would link the first two
(PLAN.md §5.4).

| Library | Its one job | Depends on |
|---|---|---|
| `TonalityMetal` | Tonalité's WGSL on Metal: the kernels naga translated (`Kernels/`, `kernels.json`), compiled once each, dispatched by name; their uniforms filled **by field name**, from the layout naga reads in the WGSL; textures, a `CVPixelBuffer`'s planes among them, without a copy | Metal, CoreVideo |
| `TonalityRaw` | Tonalité's RAW ingest, as `tonality_engine::ingest` runs it: a 'btp2' frame or 16-bit sensels, normalised, highlights reconstructed, demosaiced by RCD, to camera RGB and then to HLG planes | `TonalityMetal` |
| `NLEVideo` | 10-bit HLG frames: their buffers and tags, the movie writer (picture and sound), a movie's description, the HDR preview and its waveforms | `TonalityMetal`, AVFoundation |
| `NLECapture` | the module: the camera's open-gate RAW, the recorder (`Recorder`, with the camera's controls and the recorder's settings), the mosaic packed and encoded during a take, take folders, the develop on the phone (in the background where iOS allows), the quality check; the camera and Develop screens. The camera's files build for the iPhone only, so that the package still builds `opengate-develop` on a Mac | the three above, AVFoundation, SwiftUI |
| `NLEServer` | the owner's server: pairing with Tonalité's devices module, the token in the Keychain, what the server offers (APP.md) | Foundation |

Around them, and not part of the module:

| | What it is |
|---|---|
| `opengate-develop` | the package's command-line tool: the same code on a Mac, on the phone's frame dumps, for tests without the phone |
| `nle-develop` (`crates/nle-develop`) | the develop stage on a Linux machine: the same WGSL on wgpu, ffmpeg beside it ("On a Linux machine") |
| OpenGateLab | becoming the NLE's app (APP.md): the camera, the takes, the server and Settings; and the lab, shown from Settings → Lab: plans, the autopilot, results, sweeps, the format survey and the encoder test. It links `NLECapture` and `NLEServer` and adds nothing to them. |

### Rules the code follows

These come from Tonalité (its CLAUDE.md, ARCHITECTURE.md and MODULES.md), applied to Swift:

- **A uniform is laid out once.** Tonalité writes each uniform struct once, in Rust, and generates its WGSL. The
  phone must not copy those offsets: `nle-msl` writes every uniform's fields, as naga reads them in the WGSL, into
  `kernels.json`, and Swift sets fields by name. A field that is missing, or a value of the wrong size, stops with
  its name. Until 2026-12-10 the ingest's 224-byte `IngestParams` was written in Swift at offsets copied by hand: a
  change in Tonalité would have moved pixels on the phone with no error.
- **Modules take values; entry files bind.** As in Tonalité's `shaders/`, so the phone's entry files
  (`shaders/ios/`) and the server's share every stage.
- **Small types, plain names.** One file, one job. The recorder that the lab instruments (events, telemetry,
  profiles) reports through a small observer; it doesn't know the lab exists.
- **The lab stays out.** Plans, sweeps and the autopilot are tests of the module, not part of it. The module's
  settings are the ones a user would set: what to record, the rates, where takes go.

## A take folder

A take is a folder: the module's only format, which the phone writes, the phone develops, and the server reads.

| File | What it holds | Written by |
|---|---|---|
| `mosaic.mov` | the mosaic, with the sound: as two planes, a 4224 × 1512 4:2:2 10-bit HEVC frame for each sensor frame (luma: the greens of the even and odd rows side by side; chroma: red and blue, or their differences from their greens); or as a picture, 4224 × 3024 4:2:0 10-bit HEVC (luma: every sensel where the sensor has it; chroma: neutral), a grey picture any player shows | the capture stage |
| `mosaic.json` | `MosaicLayout`: sizes, levels, the square-root curve and its zero, the code ranges, the arrangement (`planes`, or `picture` from `version` 4) and the chroma's packing, the frame rate, the rate the movies made from it play at (`playbackFps`, if not the frame rate: slow or fast motion), the rotation to apply when developing; `version` 1 to 4 | the capture stage |
| `mosaic-frames.jsonl` | for each frame written: its time in the movie, its gain and colour matrix, which the HEVC frame can't carry | the capture stage |
| `motion.csv`, `frames.csv` | Core Motion's attitude and rotation; each delivered frame's capture time, exposure, lens and Apple's stabilisation metadata, for stabilisation in the NLE | the capture stage |
| `depth.bin`, `depth.jsonl`, `depth.json` | the LiDAR's depth maps, their times and what they are ("Depth") | the capture stage, when asked and where the phone allows; else once for the run, in `depth-before/` |
| `ref/` | a few frames as the camera gave them, for the quality check | the capture stage, when asked |
| `developed.mov` | the take developed: 10-bit HLG, HEVC (or ProRes), with the mosaic's sound as it was recorded; at full size, half, grey or combined, as the settings say (`develop.json` says which) | the develop stage |
| `developed.partial/` | a develop not finished yet: its segments of about ten seconds (`part-NNN.mov`) and its checkpoint (`progress.json`); the next develop with the same settings goes on from there, and joins the segments when done | the develop stage |
| `develop.json`, `quality.json` | what the develop and the quality check measured | the develop stage; the quality check |
| `grey.json` | each colour's correction for the grey map (blue, the two greens, red), estimated from the blocks of the take that look grey; written once, when first needed; a file written by hand needs only its `gains` | the develop stage, `nle-develop`, `opengate-develop` |
| `developed-half.mov` (on the phone) | the half size developed live beside the mosaic, with the sound (Settings: Half size beside the mosaic) | the capture stage, when asked |
| `developed-full.mov`, `developed-half.mov`, `developed-grey.mov`, `developed-combined.mov`, `develop-linux.json` | the take developed on a Linux machine, and what that measured | `nle-develop develop` |
| `grey/`, `colour/`, `maps.json` | the grey map (16-bit, the sensor's size) and the colour beside it (16-bit camera RGB, half the size), a PNG each a frame, for a program to measure | `nle-develop maps`, `opengate-develop grey-maps` |
| `frames/`, `ref/*.npy`, `ref/ref-compare.json` | the mosaic's frames and the reference frames as NumPy arrays of sensels, and what the recording lost | `nle-develop frames`, `nle-develop ref` |
| `stats.json`, `settings.json` | what the take measured, and the settings it was made with (the camera's controls among them: `controls`) | the capture stage |

## Depth

With Depth: LiDAR in the settings, and where the phone lets the LiDAR depth camera run beside the camera that
records (research/OPEN-GATE.md, "Two tracks": not known yet, and Apple's rules make it doubtful for RAW), each take
keeps the scanner's depth maps as they come. Where it does not, the same three files are written once, from two
seconds of the LiDAR camera alone before the camera opens, in the run's `depth-before/`, with one frame of that
camera's picture (`picture.bin`: 8-bit luma rows from the top; `picture.json`) and `depth-pass.json`. The test
"LiDAR depth alone" writes the same into a run folder of its own. `NLECapture/Depth.swift` writes the maps; nothing
is computed on the phone.

| File | What it holds |
|---|---|
| `depth.json` | once: the maps' size, and the lens they were seen through: its focal lengths and centre in pixels (`fx`, `fy`, `cx`, `cy`, of `referenceDimensions`), a pixel's size in millimetres, its distortion tables, and where it sits against the phone's reference camera (`extrinsicColumns`: a rotation's three columns, then a translation in millimetres) |
| `depth.jsonl` | a line for each map: its number `n`, its time `t`, where its bytes are in `depth.bin` (`offset`, `bytes`), how they are packed (`packing`: `deflate` or `none`), its `width` and `height`, and what the camera says of it (`quality`, `accuracy`, `filtered`) |
| `depth.bin` | the maps one after another: metres as 16-bit floats, little-endian, row after row from the top, never turned (like the frames); each packed alone with DEFLATE (RFC 1951, no header) when that is smaller |

`t` is in seconds on the capture clock, the clock of `frames.csv`'s capture times: a map belongs with the frame whose
time is nearest. A sample with no measurement is as the camera gives it (not a number, or zero); nothing is filled
unless "Smoothed and filled by the system" is on. A map is 154 kB before packing at 320 × 240. In Python:

```python
import json, pathlib, zlib
import numpy as np

def depth_maps(take):
    """A take's depth maps: (seconds on the capture clock, metres as float16 [height, width]) for each."""
    take = pathlib.Path(take)
    blob = (take / "depth.bin").read_bytes()
    for line in (take / "depth.jsonl").read_text().splitlines():
        m = json.loads(line)
        chunk = blob[m["offset"]:m["offset"] + m["bytes"]]
        if m["packing"] == "deflate":
            try:
                chunk = zlib.decompress(chunk, -15)   # raw DEFLATE, as Apple documents its zlib
            except zlib.error:
                chunk = zlib.decompress(chunk, 47)    # with a zlib or gzip header, should a system add one
        yield m["t"], np.frombuffer(chunk, "<f2").reshape(m["height"], m["width"])
```

## On a Linux machine

`nle-develop` (`crates/nle-develop`) develops a take with no Apple hardware: `mosaic.mov` decoded by ffmpeg, the
frames unpacked and developed on the GPU by the same WGSL as the phone (wgpu, on Vulkan), the picture encoded by
ffmpeg. ffmpeg stays a separate program, found on the `PATH` or given with `--ffmpeg` or `NLE_FFMPEG`.

**Install.** It needs Rust, a Vulkan driver (a GPU's own, or Mesa's software one, which is slow but exact) and
ffmpeg with ffprobe beside it. On Debian or Ubuntu:

```sh
sudo apt install ffmpeg mesa-vulkan-drivers          # an NVIDIA or AMD driver brings its own Vulkan
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
git clone <this repository> tonality-nle && cd tonality-nle
git submodule update --init                          # Tonalité, whose WGSL it runs
cargo install --locked --path crates/nle-develop     # → ~/.cargo/bin/nle-develop
nle-develop gpus                                     # the GPUs it can use
nle-develop synth /tmp/drawn && nle-develop develop /tmp/drawn --size half   # a drawn take, to try it
```

tonality-nle's INSTALL.md had the same from a git bundle, and the Mac's side.

**Use.** A take is copied from the phone as its folder; `nle-develop info <take>` says what it holds and what must
be carried (the mosaic, its sidecars and any depth).

| Command | What it does |
|---|---|
| `nle-develop develop <take or folder of takes>…` | each take → `developed-full.mov` beside it: 4216 × 3016, demosaiced, 10-bit HLG HEVC, with the take's sound and its rotation |
| `… --size half` | → `developed-half.mov`: 2112 × 1512, one pixel for each 2 × 2 block, no demosaic; `half-highlights` adds the highlight reconstruction; `--unaligned` leaves red and blue where the sensor has them |
| `… --size grey \| combined [--global]` | → `developed-grey.mov` or `developed-combined.mov`, 4224 × 3024: every sensel a pixel of grey, times its colour's correction (`grey.json`, estimated if missing), alone or given the half size's colour; each sensel is corrected by the colour where it lies as well, unless `--global` (research/OPEN-GATE.md, "A grey map at full size") |
| `nle-develop maps <take> [--every N] [--frames N] [--global]` | the grey map and the colour beside it as 16-bit PNGs (`grey/`, `colour/`) and `maps.json`, for a program to measure |
| `… --codec x265 \| nvenc \| prores`, `--mbit N`, `--crf N`, `--preset NAME`, `--chroma 420 \| 422 \| 444` | the encoder: x265 on any machine, NVIDIA's hardware HEVC, or ProRes; a mean rate or a constant quality (`--crf 0` with x265 loses nothing); `--encoder "ARGS"` gives ffmpeg's arguments as they are |
| `… --skip N --frames N`, `--exposure STOPS`, `--out FILE`, `--force` | part of a take; stops of exposure; where the movie goes; write again a movie already there |
| `nle-develop frames <take> [--every N]` | frames of the mosaic as NumPy arrays (`frames/frameNNNNN.npy`: 16-bit sensels of the whole sensor, 16 times the camera's values) and `frames.json`, for measuring without developing |
| `nle-develop ref <take>` | the reference frames as NumPy arrays in the camera's own values, and each compared with its frame of the mosaic: what the recording lost, in sensels and decibels (`ref-compare.json`) |
| `nle-develop bench`, `synth [--differences \| --picture]`, `gpus` | the develop's speed on this GPU with no ffmpeg; a drawn take (with red and blue as differences, or as a picture); the GPUs offered |

A take recorded at one rate to be played at another (`playbackFps`) gives a movie at the played rate, with no sound. `--gpu NAME` (part of a name from `gpus`, or `software`) or `NLE_GPU` chooses the GPU. A second run leaves a movie
already there alone. Its speed, and what its tests check, are in research/OPEN-GATE.md, "On a Linux machine". It
does not read `depth.bin` (the Python above does), and it has not developed a real take yet.

## On the server

**Reading a take, in the core (built 2026-12-10).** The formats a module writes are never gated (MODULES.md), so
every build of `nle` knows a take folder: a folder whose `mosaic.mov` has its `mosaic.json` beside it.

- **A take is one clip.** Its `developed.mov`, once the phone has developed it, is an ordinary iPhone HLG clip: proxied
  and exported as one.
- **Until then, the mosaic.** It is listed with the colour `mosaic`, neither proxied nor exported ("a take not
  developed yet: develop it on the phone"). Its pixels aren't a picture, and before this it would have been proxied
  as SDR.

**Developing on the server, feature `capture` of `nle` (not built)**, following Tonalité's module rules (server code
behind a cargo feature named for the module). `nle-develop` (above) is that develop as a tool of its own, built
first so that the route could be tried; the feature would call the same crate:

- **The take's original is the mosaic.** Exports, and RAW grading later (PLAN.md §4.8, phase 7), develop it again on
  the server's GPU through the same WGSL: the phone's `mosaic_unpack.wgsl`, then Tonalité's ingest on wgpu.
- **What Tonalité lacked for that.** `tonality_engine::Ingest::demosaic` takes a mosaic in memory and measures a clip
  level for each photo. A video frame's mosaic is already on the GPU (unpacked there), and its clip level must not
  move from frame to frame. Tonalité's [pull request #36](https://github.com/LeoSavard/tonality-editor/pull/36) adds
  `Ingest::demosaic_texture`: the ingest from a mosaic texture already on the GPU, at a clip level the caller gives,
  the photo path unchanged and identical to the bit.

## Pictures (not built)

`AVCapturePhotoOutput` gives the main camera's Bayer RAW as a DNG that iOS writes. Saved beside the takes, it goes to
the server like a take, into the root that takes uploads, where Tonalité opens it as any DNG. The camera screen gets
a still button. Nothing in the pipeline changes.

## Steps

| # | Step | Done when |
|---|---|---|
| 1 | This plan | the owner has read it |
| 2 | `OpenGateKit` split into the four libraries, the tool and the app on top: done 2026-12-10, as `ios/NLEKit` | everything builds; the tool's frames identical to the bit before and after |
| 3 | Uniforms filled by name from `kernels.json`: done 2026-12-10 | no offset left in Swift; frames identical to the bit |
| 4 | The recorder, the develop queue, the motion sidecars and the camera and Develop screens moved from the app into `NLECapture`, the lab's instrumentation behind an observer. Begun 2026-12-10: the sidecars, the develop stage and its screen are in. 2026-12-12: the recorder, the camera's controls, the recorder's settings, the session log and the camera screen moved into `NLECapture` as they were; the camera screen reaches the app through `CameraHost`. Left: the split below (an observer for the lab's measurements, the live develop as a stage) | the recorder is `NLECapture`'s, the lab's code apart from it (OpenGateLab becomes the app, with the lab inside it: APP.md); the plans run as before on the phone |
| 5 | Tonalité: the ingest from a GPU texture at a given clip level: [pull request #36](https://github.com/LeoSavard/tonality-editor/pull/36), opened 2026-12-10 | its pull request open, its tests passing |
| 6 | `nle`: take folders as clips (the core reads them: done 2026-12-10); feature `capture`, developed on the server | a take recorded on the phone plays in the prototype's page |
| 7 | Pictures | a still from the camera screen opens in Tonalité |
| 8 | The NLE's iPhone app links `NLECapture`, and sends takes to the server's videos folder (tonalite-ios's APP.md) | phase 3 (PLAN.md §10) |

### The recorder (step 4, next)

OpenGateLab's `Record.swift` (since 2026-12-12 NLECapture's `Recorder.swift`, moved as it was) is both the module's recorder and the lab's instrument: the camera, the movie, the sound
and the sidecars, woven with the real-time develop of test 4, the pass timing, the profiles and the event log. It
needs the phone to check, so it waits for a night the phone is free. The split:

- **`Recorder`, in `NLECapture`:** the camera (`'btp2'` at the rate asked; focus, exposure and bias; white balance held
  for a take), the movie and its sound, the take's folder (layout, frame log, motion and frames, references for the
  quality check), the storage and battery guards, and its status for the screen.
- **A frame's GPU work is a stage the recorder is given:** `MosaicPacker` for the capture stage, the module's; the
  lab's real-time develop (test 4) another, which stays in the lab.
- **What the lab measures comes through an observer:** an event with its fields, and the recorder's state once a
  second. OpenGateLab's event log and telemetry are that observer; the module writes none of it.
- **The camera screen**, in `NLECapture`: the camera's own preview, the controls and the take's status. The lab adds
  its scripts and its developed preview around it.

Done when the plans run on the phone as before, with the same files in each take.

