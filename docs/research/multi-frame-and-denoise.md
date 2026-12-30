# Multi-frame (HDR, panoramas, HDRIs, focus stacks) and a raw denoiser of our own

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Desk research, 2026-11-06, for the owner's request to build these. Licences were read from the projects'
own repositories that day; every algorithm named is from a published paper. Nothing here has been run yet.*

## The design that ties them together: a merge produces a new original

Lightroom's answer is the right shape for Tonalité too: **an HDR merge, a panorama, a focus stack and a
denoised frame each produce a new linear raw file — a DNG — beside the frames it came from**, and that file
is then edited like any other original. Nothing in the editor, the sidecar, history, masks or export has to
learn about multi-frame; the merge is a tool that makes an input, not a pipeline mode. Concretely:

- **Output:** a DNG with `PhotometricInterpretation = LinearRaw` (demosaiced, three channels), 16-bit float
  samples, the source camera's colour matrices and as-shot neutral copied across, and an extended white level
  so an HDR merge keeps its range. LibRaw already opens linear DNGs (Tonalité reads them today, including
  JPEG XL-compressed ones), so the editor needs no new decoder. Writing one needs a small TIFF/DNG writer on
  the `tiff` crate (MIT).
- **Where it lands:** next to the sources when their root is writable (the same rule as the sidecar), or in
  the editing folder; the sources each get nothing written.
- **Provenance:** the new file's own sidecar records which frames made it and with what settings, so a merge
  can be redone.

**Memory is the architectural constraint the roadmap warned about.** A 45 MP frame as RGBA16F is ~360 MB; a
five-frame bracket is ~1.8 GB of VRAM, a twenty-frame panorama far more. The merge work therefore runs on the
worker, tile by tile, holding only the tiles in flight — the export path already tiles; this generalises it.

## Shared infrastructure, built once

| Piece | Used by | From |
|---|---|---|
| Linear float DNG writer | all | DNG 1.7 specification |
| Frame alignment: features + RANSAC homography, then sub-pixel refinement (ECC or optical-flow on luminance) | HDR, focus stack, handheld panorama | Brown & Lowe 2007; Evangelidis & Psarakis 2008 (ECC) |
| Feature detector and descriptor | panorama, alignment | SIFT (patent expired 2020) or ORB/AKAZE; implemented here, on the GPU over a downscaled luminance |
| Gaussian/Laplacian pyramid on the GPU | multi-band blending, exposure fusion, focus stacking, local Laplacian (clarity) | Burt & Adelson 1983 |
| Noise model per camera and ISO (Poisson–Gaussian) | HDR merge weights, the VST, the denoiser | Foi et al. 2008; Granados et al. 2010 |
| Tiled worker job with progress over SSE | all | the export job's machinery |

## HDR merge (bracketed raws)

**Raw makes this simpler than most guides suggest:** a raw file's response is linear, so no camera response
curve has to be estimated (Debevec–Malik is for JPEGs). Each frame is scaled by its exposure (shutter ×
aperture² × ISO, from EXIF, checked against the overlapping pixels) into one radiance scale, and merged
per pixel with noise-optimal weights — inverse variance from the noise model, so the cleanest exposure wins
where it is valid (Granados et al., "Optimal HDR reconstruction with linear digital cameras", CVPR 2010;
Hasinoff et al. 2010). A sample within a margin of its channel's saturation (the clip threshold Tonalité
already measures per frame, `tonality-dev levels`) gets weight zero, which is what keeps clipped highlights
out without blending tricks.

- **Alignment:** handheld brackets need it; tripod brackets want a check that finds nothing to do. Align on
  luminance normalised by exposure.
- **Ghosts:** where frames disagree by more than their noise allows (a moving branch, a person), take that
  region from one reference exposure only (Granados et al. 2013, "Automatic noise modeling for ghost-free HDR
  reconstruction"). A user-chosen reference and a ghost-strength control are what every tool converges on.
- **Output:** the linear float DNG above, with its real range. The existing Highlights, Whites, curve and —
  once built — local Laplacian tone mapping are what bring it into a display; exposure fusion (Mertens et al.
  2007) is the alternative "natural look" path and reuses the pyramid.
- **Reference:** colour-hdri (BSD-3-Clause) is an allowed implementation to read. `hdrmerge`
  (jcelaya, GPL-3.0) is not; its approach is in a published paper.

## Panoramas

The pipeline is Brown & Lowe's ("Automatic Panoramic Image Stitching using Invariant Features", IJCV 2007),
which every open stitcher descends from:

1. **Lens correction first** — Tonalité already has it (the file's own profile, or lensfun's).
2. **Features and matches** on downscaled luminance; RANSAC per image pair; the image-match graph decides
   which frames belong to one panorama (so a folder of frames can be offered as "these 12 make a pano").
3. **Camera model:** rotation-only (a handheld pano pivots), focal length from EXIF; **bundle adjustment**
   (Levenberg–Marquardt over rotations and focal) across all pairs; **wave correction** so the horizon is
   straight.
4. **Projection:** rectilinear (few frames), cylindrical (a row), spherical/equirectangular (a full sphere —
   which is the HDRI case).
5. **Exposure:** in linear raw a constant gain per frame is exact, so compensation is a solved scalar per
   frame, far better behaved than the gamma-domain version.
6. **Seams** (graph cut, or a cheaper dynamic-programming seam) to route around moving things, then
   **multi-band blending** (Burt & Adelson) on the shared pyramid. Built in two steps: first each direction from
   the frame whose axis is nearest, blended ("Tonalité pano 1"); since 2026-12-23 the seams are cut first where
   the frames agree ("Tonalité pano 2": "The server's own seams", under "Three ways" below); since 2026-12-24 each
   frame has a colour and one no matches join has its gain from its neighbours ("Tonalité pano 3": "The server's
   own exposure and colour", there).
7. **Output:** the linear float DNG, with an optional crop to the largest rectangle.

Licences: OpenCV's `stitching` module is Apache-2.0 and an allowed reference (but a heavy C++ dependency, and
this server's CPU has no AVX2); Hugin and Enblend/Enfuse are GPL — excluded. The one Rust stitcher found
(`ilia3101/Panorama`) carries an "Anti-Capitalist Software Licence" — not permissive, excluded. Building it
here is the plan; the GPU does detection, warping and blending, the CPU only the small solvers.

## A burst on the mosaic

*Built 2026-12-22 (`tonality_merge::burst`), for the owner's request of that day to Tonalité for iPhone: a panorama
whose every direction is several of the sensor's frames merged, "without reusing the proraw apple files since they
already include tone curves that are detrimental to the blending of the frames".*

Several frames of one exposure, taken a thirtieth of a second apart, hold more light than one: where nothing moved,
their mean has one frame's noise over the square root of their number. The merge is done **on the mosaic**, before
any demosaic, white balance or tone curve, so its result is a frame like any other, with finer levels: it is
developed exactly as a single frame is, and frames merged this way blend with each other as single frames do. A
ProRAW is the opposite case: already demosaiced, fused and locally toned by the phone, so two of them disagree where
they overlap.

- **Alignment** is HDR+'s (Hasinoff et al., SIGGRAPH Asia 2016, §4, read with Monod, Delon and Veit's analysis, IPOL
  2021): the sharpest frame is the reference; the others are aligned to it tile by tile, coarse to fine, on a grey
  picture of half the mosaic's size, so a tile moves by whole 2 × 2 blocks and every sensel stays on its own colour.
  Nothing is resampled.
- **The merge** is Wronski et al.'s robustness weight (SIGGRAPH 2019, §5.2) in place of HDR+'s Wiener filter: a
  frame counts at a place by how far it is from the reference there against what the sensor's noise alone would
  give. What moved between frames is taken from the reference alone.
- **The noise** is a · x + b at level x above black, as a DNG's `NoiseProfile` writes it; when the frames state none
  it is measured from the burst itself.
- **The result** is a mosaic of up to sixteen times the sensor's levels (a 12-bit sensor's frames fill 16 bits), its
  black and white scaled the same.

It is the same merge as the phone's (`BurstMerge.swift` in tonalite-ios: the same steps and constants), written
twice from the same papers so that either side can make a direction from its frames. **Measured, 2026-12-22:** on
five bursts of four frames written by the phone's engine (a made-up scene, the sensor's noise added, the hand a
block off between frames), the two merges differ by 1 level of 65,520 at most, 0.00 on average.

## A phone's panorama

*Built 2026-12-22 (`tonality_merge::package`, `pano::Priors`, `tonality-dev pano-package`). Tonalité for iPhone's
side is its `docs/PANORAMA.md`; what the two share is in `contract/phone/panorama.json` and `panorama-motion.csv`.*

Tonalité for iPhone takes a panorama as a **package**: a folder with a mosaic DNG for each direction (a burst merged
as above, or one frame), the burst's own frames when the person asked to keep them, the phone's motion over the
capture (`motion.csv`, Core Motion's device motion as it came, a hundred samples a second), and `panorama.json`:
where each frame looked, with which lens, how it was exposed and focused, what the survey before the capture
planned and what the guide asked for. Exposure, focus and white balance are held for the whole capture. The phone
merges it itself; the package is so that a server can carry on from the sensor's frames instead.

What the server does with one (`tonality-dev pano-package <out.dng> <folder>`; a developer's tool, as every merge
here still is):

1. **Reads the record and the motion** (`package`): version 1 or 2; a file the record names that is not a plain
   name of its folder is refused. The motion's attitude is read whichever way round takes the world's down to where
   the phone measured gravity, and gives the camera's rotation at any time, between samples along the shortest turn.
2. **Each direction's frame** is its DNG, or with `--bursts` the sensor's own frames merged here (`burst`), on the
   reference the phone chose and with the noise it measured, and compared with the phone's own merge.
3. **Solves with what the phone said** (`pano::solve_primed`), six ways:
   - **Matches are looked for where the phone puts the frames over each other.** Two frames it puts apart are not
     compared. For two it puts together, each feature is looked for near where its rotations and lens put it in the
     other frame; the pairs that agree vote for how far off the phone was; the homography of those that agree with
     the vote is fitted, and the matches are those near it. Things that repeat (tiles, windows) match each other
     blind as well as they match themselves, and the ratio test then drops them all; near where the phone says, a
     thing matches only itself. Blind matching is still tried when this finds nothing.
   - **Two frames that hold no corner are matched by their places** (`places`, the phone's own matcher written
     again for the proxies: its `docs/PANORAMA.md`, "Matches"). A room has more edges than corners, and a blurred
     proxy of it holds none: a place is, in each cell of a grid, a corner where the cell has one (Shi and Tomasi)
     and an edge where it has only that. Each is looked for near where the phone says it is, by the correlation of
     a 13-pixel patch drawn as the other frame would see it, on a picture four times smaller first, to a fraction
     of a pixel; and four times as far (64 pixels of the proxy) from a picture four times smaller again, the
     farther place taken only when its surroundings are clearly more alike. The patch's own gradients say how
     surely it is known each way (a corner both ways, an edge across itself only), and the adjustment weighs each
     match so: an edge pulls the frames together across itself and says nothing of where along. Of a pair's
     places, those are kept that tell one story of how far off the phone was (one shift, and a little that grows
     across the frame); a thing matched to its like nearby, one that moved, or one much nearer than the rest when
     the camera moved, tells another. A frame joined this way starts from the phone's turn, not from Horn's
     method, which would take an edge's match for a place.
   - **A frame that matches nothing stands where the phone said**, carried by the frame taken before it (a
     gyroscope drifts slowly, so what it says of two frames a few seconds apart is worth more than what it says of
     the whole) rather than being left out: a bare wall, a ceiling, the sky.
   - **The others are held loosely to the phone's word**: a degree for a frame, three tenths between two taken one
     after the other, two parts in a hundred for the focal length, each weighed against a match one pixel of the
     full frame off, as the phone's own adjustment weighs them. Hundreds of matches a frame outweigh that, except
     along what a row of frames leaves nearly open (a longer focal length with smaller turns fits the overlaps
     almost as well), where the phone's word decides.
   - **The horizon is level by the gravity the phone measured**, not guessed from how the frames were held.
   - **A view straight down or up is faced** (`pano::faced`): frames within 55° of a mean direction steeper than
     60° by that gravity have no horizon, and laid out about the vertical they are a ring around the pole, a full
     turn wide. The picture looks along their mean direction instead, its rows the frames' own, by the quarter
     turn that keeps the frames' own up.
4. **Stitches as `pano` does.** A frame's outermost two pixels are now left out of every stitch: a demosaic has no
   neighbours there, and a row of them inside a panorama showed as a line.

**Measured, 2026-12-22** (the crate's tests; a made-up scene on the sphere, 720 × 480 frames):

- A wall of one thing repeated every 4°: blind, "no two frames overlap"; guided, every neighbouring pair matched
  (277 to 305 matches) and the frames within 0.09° of the truth, with the phone a third of a degree further off at
  each frame.
- A frame of a bare wall among four that match, the phone drifting 0.12° a frame, every frame held rolled 8°: the
  wall stands 0.12° from the truth (one frame's drift, not the three since the reference); down is within 0.12° of
  the truth's.
- Frames that match, the phone half a degree off for each (up, down, rolled): within 0.003° of the truth, better
  than without the phone (0.035°, from the focal length the phone gives). Its focal length 2 % off: the solved one
  0.12 % off, the frames 0.09° apart over 72°, the seams as good (0.10 px).

- Frames of soft light and shade and one soft edge, no corner in them, the phone half a degree and more off for
  each: alone "no two frames overlap"; by their places every neighbouring pair joined (117 to 147 matches, 202 of
  the 444 edges), 0.30 px between them, the frames within 0.10° of the truth, all of it the focal length's (0.35 %
  short, which a row of frames leaves nearly open).
- `places` alone: of a frame 9 px from where it was said, 377 of 391 places found, none wrong, 0.012 px off (the
  median); 50 px from it, 313 found by the far look, 73 of them something alike nearby (places near the border,
  which have no small picture around them to look far on), and of the 241 that agree none known both ways is
  wrong. One soft edge: every place an edge, known across itself to 0.2 px and not along.
- Twelve pairs of blank frames straight down, at any heading: a flat picture no larger than what they saw, the
  frames' rows its own, where it was a sphere's full turn.

**End to end, 2026-12-22:** a package written by the phone's own engine in its Linux tests' container (five
directions of 960 × 720, four frames each, kept; the motion drifting 0.03° a second), merged by `pano-package` on
the software renderer: seven pairs matched with 106 to 350 inliers (blind: four, with 109 to 138), 0.22 px between
matched rays, the focal length 0.06 % from the phone's, the frames 0.05° to 0.30° from where the phone said, the
picture without a visible seam. The phone's made-up scene had to be given hard-edged squares for that: the corner
detector here finds nothing to hold in its soft blobs, where the phone's own matcher does.

**On real packages, 2026-12-22.** Six packages from a phone, taken by the app's panorama code from before this
one (version 1: one DNG a direction, no bursts, no motion file; nothing of them is in the repository), through
`pano-package` on the NVIDIA card, before and after the two additions above:

| The package | Before | After |
|---|---|---|
| 2 frames straight down, three lenses | a sphere's full turn, 10,240 to 76,288 px wide | 2,432 × 4,224 (a cylinder: 105° is over the 100° a flat picture has here), 3,072 × 4,224, 3,072 × 4,352, the same way up as the phone's own merge |
| 10 frames, telephoto | 13 pairs joined, 0.83 px | 21 pairs, 8 of them by places; the corners' matches meet as before (0.86 px) |
| 17 frames, telephoto | 3 pairs joined; 12 frames stood by the phone's word alone, and the picture was broken at most of its seams | 15 pairs, 12 of them by places (12 to 69 matches each, two in five of them edges), one frame left to the phone's word; the picture whole but for what is said below |
| 44 frames, telephoto | 65 pairs joined, 17 frames by the phone's word alone | 112 pairs, 47 of them by places, no frame left to the phone's word; the corners' matches meet as before (0.53 px, 0.51 before) |

What they still show. (1) The 17-frame capture has things at several distances and a camera that moved between frames:
the places that agree are one surface's, the frames meet there, and something nearer steps by a few tens of pixels of
the full picture where a seam crosses it; a thing that moved is shown twice in one place. The phone's merge places
each frame by where the camera stood, bends each frame to its neighbours and cuts its seams around what moved; none of
that is here. (2) With the places in, the solved focal length is 2.6 % and 2.8 % under the phone's on the 10- and
44-frame captures (1.1 % and 0.2 % before): the frames that had no corners now say something of it, and it is not
known which is right (the phone's own solve says 3.5 % under and 0.6 % over, with a lens model of its own). The
corners' matches meet as well either way. (3) The frames of the three small captures show nothing that matches: they stand by the
phone's word.

**Not done:** the phone's new capture has not run on a phone yet, so no package with bursts and a motion file from a
real sensor has been through it. The matches are still made on 1600-pixel proxies, a quarter of a phone frame's width.
No moving-object seams, no per-frame warp and no place for where the camera stood, all of which the phone's merge has
(and which a package now gets: the phone's own method is the next section, and this solve is `pano-package --own`).
The server's push still files a panorama folder's DNGs as loose photos and does not read `panorama.json` or
`motion.csv` (PEER.md, S-36): until the owner decides where a package goes, one reaches this tool by copying its
folder.

## The phone's own merge, here

*Built 2026-12-22 (`tonality_merge::stitch`, `tonality-dev pano-package` and `same`), branch `panorama-agree`. The
phone's side is its `docs/PANORAMA.md`, "The same merge on the server"; what the two share is
`contract/phone/panorama-merge.json`.*

The owner, that day: "get the server and phone to agree completely in how they merge images … I would like to get
the phone and server renders to be the same, or have both versions coexist in peace." The section above is the
server's own solve of a phone's package (Brown and Lowe's adjustment, a multi-band blend); the phone's merge is
another method (alignment about the motion's word, matches of corners and edges weighed by how surely each is
known, an adjustment with the lens and where the camera stood, warps, exposures and tones, seams cut around what
differs). Two methods give two pictures. So the phone's is now here too, and is what a package gets.

**One method, written twice.** `stitch` is Tonalité for iPhone's `Stitch` written again in Rust, file for file
(`align`, `matches`, `adjust`, `lens`, `photometric`, `seams`, `maxflow`, `render`, `picture`, `mosaic` and the
top-level `merge`), in the phone's order and at its precision: `f32` where it has `Float`, sums added in the same
sequence, the first of equals where it takes the first; what runs on every core is what gives the same answer in any
order. `stitch::METHOD` ("Tonalité stitch 7"; 1 until 2026-12-24, then 2, "A frame taken when the light had changed"
below, 3, "Frames made to meet along the seams", 4, "The fits read the dark", 5, "Frames each exposed on its own", and 6, a
wide view drawn flat with its far edges cut, HANDOFF.md's "Flat with its far edges cut", all the same day; 7 the day
after, the picture opened as bright as the middle one of its frames)
is the phone's `Merge.method`: the last of a merge's notes before the picture's size, so in the merged file's
description. The solve of the section above stays, for any camera's frames
(`pano`) and for a package by `pano-package --own`, and says `method: Tonalité pano 3` in what it makes. The
package's numbers are read to the last digit (`serde_json`'s `float_roundtrip`, in this crate's manifest): without it
a rotation's sixteenth digit came out one off.

**One arithmetic (2026-12-23).** The contract below, written on one Linux machine, failed in its second case on the
home server and on a Mac. A machine's maths library is not the next one's: glibc answers with one routine on a
processor that has fused multiply-add and with another on one that hasn't (the home server's has no AVX2), Apple's
is a third, and a few of their sines and logarithms differ in the last bit. The solve made of that a focal length of
458.0695 for 458.0686, a lens term differing in the fifth figure, and 72 to 167 other cells in three frames' seams.
So nothing in `stitch` asks the library: `stitch::steady` has its own sin, cos, tan, atan, atan2, asin, acos, exp,
exp2, ln and log2, from + − × ÷ and √ alone, which every IEEE machine rounds alike, in one fixed order (Cody and
Waite's reduction, then each function's series; within a few units in the last place of the true value). It is the
phone's `Steady.swift` written again, step for step, and `contract/phone/steady.json` holds 533 values of them to
the bit, which this crate's test reproduces (a third writing, in Python, did too). A rotation's angle is read from
its sine and its cosine both, as the phone's now is: the cosine alone cannot tell a small turn from none. Checked
with glibc's other routines forced on this machine (`GLIBC_TUNABLES=glibc.cpu.hwcaps=-AVX2,-FMA,-FMA4,-AVX512F,-AVX`):
the code before failed with the home server's very numbers, and this one passes either way, every number 0.0 apart;
the phone's test writes the same contract either way. A 44-frame package takes as long as before (18.4 s deciding,
13.5 s drawing as decided, on the card).

**A contract.** `contract/phone/panorama-merge.json`, made by the phone's tests, holds what its merge decides of two
made-up panoramas (each frame's rotation, focal length, lens, stand, warp, gain, colour and tones, the fall-off,
the plan, the seams, the headroom, and the picture at 48 places; since method 3 each frame's warp is one line of
the file, the case's `warps`, which `contract::Case::unpacked` puts back where a `merge.json` has it). Their pictures are drawn with additions, multiplications,
divisions and square roots alone, which every machine rounds alike; `stitch::contract` draws them again to the bit,
merges them, and is held to the file: on Linux the two agree on every number to the last digit. When the phone's
method changes, its `Merge.method` and the file change and the test here fails until `stitch` follows.

**A frame taken when the light had changed (2026-12-24, `Tonalité stitch 2`).** The owner, of the phone's merges
after its v0.2.5: "I'm not sure about the panorama results". One of the captures sent with that (21 frames, exposure
and white balance held; read where it is, nothing of it in the repository) had the light change while it was taken:
one frame read 1.4 stops lower than every neighbour for the same places, and of another colour. It was the frame the
others are placed from, whose gain the fit held at 1: every other frame was brought down to it, the picture came out
1.4 stops dark, and the frame stayed a patch of another colour, a gain being one number for red, green and blue. The
phone's method changed (its docs/PANORAMA.md, "The merge", step 4, and "On real captures"; PEER P-57) and `stitch`
with it, file for file:

- **Levelled on the middle one.** `Photometric::fit(…, level)`: a panorama's gains have the middle one of them
  (the median, of the frames that share a place with another) taken from each. No frame is the right one more than
  its neighbours.
- **A colour a frame.** `Photometric::coloured`: three more log gains, red's, green's and blue's, fitted on what the
  gains and the fall-off leave at the places two frames share. The places are read on small pictures of the frames
  (`stitch::colours`, the phone's `Colours.swift`: halved until 400 pixels on the long side, about 2 500 places a
  pair). Least squares twelve times over, each place weighed by how near the fit before it is (Cauchy's weight, from
  no colour at all; Holland and Welsch, "Robust regression using iteratively reweighted least-squares",
  Communications in Statistics 6, 1977); the middle one of each colour keeps none. (A gain an image and no image the
  reference is Brown and Lowe's §6.)
- **Tones of red, green and blue each.** `Photometric::smoothed` fits three grids a frame on those same places,
  where it fitted one on the luminance.
- **Drawn.** `render` divides red, green and blue each by its own (`Curve::factors`); the seams still look at the
  luminance (`Photometric::factor`).
- **What was decided.** A frame of `merge.json` may carry `colour` (three numbers) and its `tone` is 108 numbers
  where it was 36 (`Placed`, `fits`). A package decided by method 1 is another method's: it is decided again here,
  and has no `larger`.

Held to the phone by the contract, written again by its tests with a frame half as bright and of another colour in
its first case: every number 0.0 apart on the first run, decided here and drawn as decided. On the capture, on the
card: drawn here as the phone decided, the same size and 0.0095 % of the values differing (by 0.00006 of white on
average, 0.0004 at the farthest), as method 1 measured below; decided here, 16 926 × 8 560 for the phone's 16 942 ×
8 558, every gain within 0.01 stop of the phone's and the colours at most 0.50 stops for its 0.51 (9 s as decided,
11 s deciding). The patch is gone and the picture is as bright as its frames (looked at on a 2 100-pixel view and
at the place, at full size).

**Frames made to meet along the seams (2026-12-24, `Tonalité stitch 3`).** What that capture still showed, on the
phone's merge and here alike: along its seams, things twice and edges broken. Measured where the seams run, the two
frames a seam passes between were 9.8 pixels apart at the middle place and 33 at one in ten: a phone turned at
arm's length before things near and far, which a turn, a lens, a stand before one surface and a warp of 8 × 8
points a frame do not hold. The phone's method changed again (its docs/PANORAMA.md, "Seams", step 5, and "Frames
made to meet"; PEER P-59) and `stitch` with it: `stitch::meet` is its `Meet.swift`, line for line.

- **Measured where it counts.** Once the seams are cut, at places about every 18 pixels along them (the middles of
  the edges between two frames' cells), a patch of one frame is looked for in the other, both drawn through all the
  merge knows of them at the frames' own size: a normalised cross-correlation (Lewis, "Fast normalized
  cross-correlation", Vision Interface 1995; worked out directly), four times smaller over ±48 pixels, then at
  full size to a part of a pixel. What tells too little (no texture, a poor or a second-best match) counts for
  less by ramps, never by a threshold outright, so that two machines a last digit apart do not differ by a place;
  an edge alone tells only across itself, and is asked only that.
- **Asked of the warps.** Each of the two frames is asked half of what was found, on a grid of 29 × 29 points (which
  holds the adjustment's 8 × 8 exactly): a membrane held a little to nothing, solved by conjugate gradients
  (Hestenes and Stiefel, 1952), five times over with the places far off the fit counting less (Cauchy's weight).
  Measured and fitted three times; no point moves more than 48 pixels. The idea, aligning for the seam and not for
  the whole overlap, is Lin, Jiang, Cheong, Do and Lu's ("SEAGULL: seam-guided local alignment for
  parallax-tolerant image stitching", ECCV 2016), on the warps of Zhang and Liu (CVPR 2014); written from the
  papers.
- **The seams stay.** Their cells are kept as cut and softened again for the frames as they are in the end
  (`Seams::decided`), which is what drawing from a `merge.json` does: a merge drawn as decided is still the same
  picture.
- **What was decided.** `lens::Warp` is a square grid of any side, and a frame's `warp` in `merge.json` is
  2 × n × n numbers (128, or 1 682 once moved at the seams; `fits`). The notes have one more line ("frames met at
  the seams: …"). A package decided by method 2 is another method's: decided again here, and no `larger`.

Held to the phone by the contract, written again by its tests: every number 0.0 apart, decided here and drawn as
decided, both cases. On the capture, on the card: drawn here as the phone decided, the same size and 0.0095 % of
the values differing (by 0.00006 of white on average, 0.0004 at the farthest), as before, in 9 s; decided here,
16 926 × 8 560, "at 1165 places of 15871 they were 10.3 px apart (nine in ten under 33.7), then 0.7 (4.6); warped
by up to 34.9 px" for the phone's 1 128 of 16 291, 9.8 (33.0), then 0.7 (4.3) and 38.9, in 12 s. The phone's
engine on this machine's processor, four more of its captures (the phone's document has the table): 4.7 pixels to
0.3, 1.5 to 0.6, 0.3 to 0.1, and one whose frames were not placed at all left alone; the step is about a second of
each merge and holds no more memory. What it does not mend: where a seam crosses the edge of a thing in front of
something far, the edge still steps, since no smooth move of a frame serves both; and this server's own solve
(`pano`) has no such step.

**The fits read the dark (2026-12-24, `Tonalité stitch 4`).** The owner, of a guided panorama of a dark place with
something bright in it: "the guided panorama's end result got worse … there are a lot of different colour patches".
One exposure is held through a capture, set for what is bright, and most of such a picture is under a hundredth of
white. The fits left that out: gains were read from places over a hundredth of white, colours and tones from places
over four thousandths, so of the 300 to 700 places two dark frames share, none to four counted, and frames of one
exposure were given gains from −2.08 to +0.52 stops. The phone's method changed (its docs/PANORAMA.md, "In a dark
scene"; PEER P-60) and `stitch` with it, file for file:

- **A place is believed by its light, not kept or left out.** `Sight::weight` is l² / (l² + 0.0008²), l² the product
  of the two frames' values; a place under a weight of 0.004, or with a value of 0.8 of white or more, is left out.
  The small pictures the places are read on are halved until 200 pixels on the long side (it was 400), which is
  less noise a place. The gains and the fall-off are read there too, where they had their own places.
- **One way to fit.** `Photometric::fit` has the reweighted least squares the colours had: twelve times over, each
  place by its light and by how near the fit before it is.
- **Tones held less, solved better.** The phone's raw is not one exposure's all over: its shading changes from frame
  to frame, along the sensor's rows, by up to a stop in the dark. `stitch::tones` fits the 6 × 6 points a frame as
  blocks, eight times over, held to their neighbours by a fiftieth of the samples one of the frame's points has and
  to nothing by a five hundredth, by conjugate gradients in `f64`; at most two stops (it was one).
- **Noise is not detail.** The seams prefer the frame with more fine detail, and in the dark what is fine is noise:
  the cut ran along the frames' ends, where it is most. A lack of detail now counts by the light of the darker of
  the two, l² / (l² + 0.01²) (`seams::Look::light`).

Held to the phone by the contract, written again by its tests: every number 0.0 apart, decided here and drawn as
decided. On the capture of 37 telephoto frames, on the card: decided here, 11 496 × 13 046 for the phone's 11 500 ×
13 042, every gain within 0.01 stop of the phone's, the colours at most 0.12 stops on both, the tones 0.75 for its
0.74 (18 s); drawn here as the phone decided, 0.0056 % of the values differing, by 0.00024 of white at the farthest
(13 s). The phone's document has the steps at the seams, measured on seven captures: on this one 0.221 stops at the
middle stretch before and 0.044 after, where the scene and its noise alone make 0.034 to 0.045. What it leaves: a
frame's darkest places are lifted a little by their noise, more in a noisier frame; and this server's own solve
(`pano`) has none of this.

**Frames each exposed on its own (2026-12-24, `Tonalité stitch 5`).** One exposure held through a panorama has to serve
its brightest direction and its darkest. The phone can now give each direction its own, within two stops of its
neighbours' (its docs/PANORAMA.md, "Each direction exposed on its own"; PEER P-61), and `stitch` follows its method,
file for file:

- **What is known is not fitted.** Where the record says every frame's seconds and ISO, a frame is developed as its own
  exposure made it, and its gain begins from its light over the first frame's (`Frame::exposure`); the fit, and the
  levelling on the middle one, are of what is left. The picture is as bright as the first photo's exposure made it, and
  a frame that shares no place with another still has the right gain. Before, a frame was scaled by its DNG's
  `BaselineExposure`, which is what the camera would brighten it by for a normal picture and says nothing of its light.
- **Lost light stays white.** A lamp clipped in a frame given two stops more would come out two stops under the same
  lamp clipped in the first: a grey one. Where all three channels are lost, they are brought to the first's white
  (`Picture::whitened`).
- **The seams keep what was not lost.** A cell lost in the frame given more light, and whole in the other, costs the
  first (`seams::Look::blown`, `LOST`): nothing between frames of one exposure, all of it at a stop apart or more.
- **Detail is claimed less near a frame's ends** (`CLAIMED`), where the sensor's noise is most at any light, and what a
  frame was given beyond the first is not counted as light there: it may be the sensor's gain, which brightens the noise
  with the rest. This is the one change that moves the seams of captures of one exposure.

Held to the phone by the contract's three cases, the third four frames given 1, 4, 2 and 0.5 times the light and clipped
at white: every number 0.0 apart, decided here and drawn as decided. On six captures of one exposure, how far
apart the two frames of a seam are along it (the mean over the seams' cells of the difference in the log of the light,
1 at most a cell), method 4 and then 5: 0.156 to 0.015, 0.043 to 0.019, 0.170 to 0.100, 0.289 to 0.143, 0.049 to 0.044
and 0.057 to 0.033. On two captures whose sensels were multiplied and clipped
as if each direction had had its own exposure, of some 5 400 cells lost in one frame and whole in another, 10 and 5
were taken from the frame that lost them; without the cost, 3 247 and 3 388.

**What was decided goes with the package.** One method is not enough for one picture. The develop is the editor's
ingest on each side's own graphics hardware, and the phone's and this server's results differ in 0.001 to 0.016 % of
a capture's codes (a third to a half of them by one of 65 535, nearly all the rest by two to eight). That is nothing
to the eye, and enough for a search to land elsewhere: which corners pass, which matches are kept, whether a turn
alone explains the frames. So the phone's merge writes what it decided beside its picture, `merge.json`
(`stitch::Decided`: the method, the notes and the `Solution`, the seams' cells as runs), and it goes with the
package. `stitch::merge` draws from it when the folder has it and it is this method's and of these frames
(`stitch::drawn`: nothing searched or fitted, each frame put where it was found to look, with its lens, its
exposure, its share of the picture and the same headroom); without it, or with `Options::decide`, it decides by the
same method. The phone can draw from a server's decisions the same way (its `Merge.panorama(_:as:)`).

**Measured, 2026-12-22**, on six real packages (2 frames of each of three lenses, then 10, 17 and 44 telephoto
frames; read where they are, nothing of them in the repository), the phone's engine run on Linux (its
`panorama-merge`) against `pano-package`, the two files compared value by value (`tonality-dev same`):

| | The two pictures |
|---|---|
| The same developed frames (`--pictures`), each side deciding | the same, every value, on all six (38 to 450 million values); what was decided the same to the last digit |
| The same developed frames, drawn here as the phone decided | the same, every value, on all six |
| Developed here, drawn as the phone decided | the same size; 0.004 to 0.010 % of the values differ on the NVIDIA card (0.001 to 0.003 % on the software renderer), those that do by 0.00001 to 0.0002 of white on average and by 0.003 at the farthest |
| Developed here and decided here (`--solve`) | the 2-frame packages as the line above; the 10-frame one 6 pixels narrower and 8 lower (1167 of 1261 matches kept, the phone 1180 of 1264); the 17-frame one 18 narrower and 14 higher on the card, and on the software renderer another outcome altogether (it kept where the camera stood, which the phone tried and left); the 44-frame one 28 narrower and 16 higher (10 166 of 12 213 matches, the phone 9 564 of 11 613) |

On the card, deciding here takes 3 to 16 s and drawing as decided 1 to 14 s (the 44-frame package, 150 million
pixels); the phone's engine on this machine's processor, its develop included, 7 to 92 s.

**Against the server's own solve, 2026-12-23.** Four of the packages by both methods on the NVIDIA card: the time,
the most memory held, and the picture written.

| Frames | The server's own solve (`--own`) | The phone's method, deciding here | Drawn as the phone decided |
|---|---|---|---|
| 2 | 2.7 s, 1.5 GB, 3 008 × 4 208 cropped | 8.1 s, 0.7 GB, 3 028 × 4 228 | 1.2 s, 0.6 GB |
| 10 | 12.3 s, 6.4 GB, 12 248 × 7 208 cropped (13 184 × 8 448 whole) | 5.5 s, 2.4 GB, 12 824 × 8 254 | 4.6 s, 2.3 GB |
| 17 | 19.1 s, 11.1 GB, 12 200 × 11 072 cropped (16 384 × 12 800 whole) | 8.4 s, 3.5 GB, 13 828 × 10 846 | 6.6 s, 3.4 GB |
| 44 | 53.1 s, 15.1 GB, 17 912 × 11 192 cropped (20 864 × 12 160 whole) | 18.6 s, 5.8 GB, 15 326 × 9 786 | 13.5 s, 5.5 GB |

The phone's method is the quicker and the lighter from ten frames up. What it costs here is size: it writes at most
150 million pixels (`Options::max_pixels`, the phone's own limit, for its memory), so the 17-frame picture is at
0.87 of its frames' scale and the 44-frame one at 0.60, where the solve above keeps the frames' scale. Asked for
more (`--max-pixels 400000000`, which decides here), the same method writes the 44-frame picture at 25 028 × 15 980
in 24 s and 8.7 GB, and the 17-frame one at 15 982 × 12 536 in 8 s. A picture drawn as the phone decided is the
phone's size; the same decisions drawn larger came next ("Three ways", below). The two also lay a picture out differently (the phone's
stays flat up to a wider view and keeps the parts no frame saw, black: 12 to 26 % of these; the solve above took a
cylinder sooner, flat being a way to ask for there ("Straight lines" below), and cuts to the largest whole rectangle) and keep its colour differently (the solve above in the
camera's own RGB with the camera's matrices, the phone's in Rec. 2020 with the white balance applied). Which is the
better picture where frames disagree (things at several distances, something that moved) was looked at on previews
only, where the two fail differently, and is the owner's to judge; sharpness and noise at full size were not
compared.

**Three ways (2026-12-23).** The owner, that day: "I want the best quality possible, so if the phone is limited to
what was done tonight, that's fine, if the server can do better, then by all means it should", and "Offer a choice to
the user after they received their render from the server to either have the same, but higher resolution, or the
server's better render, at the cost of compute that not everyone can afford". So a package is merged first as the
phone would have, and two more pictures can then be asked for, each a file of its own (`ways`, `Way`):

- **`phone`**, the first. Drawn as the phone decided where its `merge.json` is there and fits the frames; else by
  the phone's method deciding here, within this server's limits rather than the phone's 150 million pixels.
- **`larger`**: what the phone decided, at the frames' own scale (`Decided::larger`, `stitch::drawn_larger`).
  Nothing is searched or fitted again: every frame stays where the phone found it to look, with its lens, its
  exposure, its tones and its share of the picture; the picture's focal length, its origin and its size alone are
  multiplied. The seams are the phone's, on a grid whose cells are as much larger to the nearest pixel, each new cell
  given the frame of the cell that was at its middle. The file's headroom is measured again, there being other
  pixels. Tested on the contract's cases: the larger picture averaged back down is within 0.0075 of white of the
  small one on average, where a picture one pixel off is 0.036 away (`what_was_decided_is_drawn_larger`).
- **`server`**: the solve of "Panoramas", above (`own`, moved from `tonality-dev` into the library): its own
  matches, its seams cut around what moved and blended in bands ("The server's own seams", below), cut to the
  largest rectangle, in the camera's colour.
- **`straight`**, a fourth since the same day ("Straight lines", below): that solve drawn flat where it would
  be a cylinder, offered only where it would be another picture than `server`.

**The limit was the editor's, and is lifted (2026-12-23, branch `full-size`).** `tonality_raw::linear_dng` opened a
linear DNG whose longer side is over the graphics card's largest texture (16 384 pixels) averaged down by a whole
factor: a picture 16 385 wide was shown and exported at 8 193, so every way was held to 16 384 on its longer side.
The editor now draws such a picture's loupe and export from the file's own pixels, in tiles (DESIGN.md §15, "Pictures
larger than a texture"), and `Limits::EDITOR` is what the files hold: 600 million pixels, 65 535 a side. The 44-frame
package's `larger` picture is 25 629 × 16 308 (1.669 times the phone's; 21 s, 8.7 GB, a file of 699 MB), and its
`server` picture 17 912 × 11 192 (55 s, 15.1 GB). Where the memory free is under what a picture's frames' own size
needs, it is drawn as large as the memory allows (`ways::fitted`), not refused. The table below is as it was
measured under the old limit.

On the NVIDIA card, through the worker's job, the routes and the browser's page as a person uses them (a dev server
of this branch, the packages sent from the Send footage page; time is the merge's, memory the most held, measured
on the same merges run by `tonality-dev pano-package --way`):

| Frames | `phone` | `larger` | `server` |
|---|---|---|---|
| 10 | 12 828 × 8 260, 5 s, 2.3 GB | none: the phone's is at its frames' scale already | 12 248 × 7 208, 12 s, 6.4 GB |
| 17 | 13 846 × 10 832, 7 s, 3.4 GB | 15 987 × 12 507 (1.155 times), 8 s, 4.0 GB | 12 200 × 11 072, 19 s, 11.2 GB |
| 44 | 15 354 × 9 770, 14 s, 5.5 GB | 16 384 × 10 425 (1.067 times), 14 s, 5.8 GB | 16 384 × 10 296 (0.92 of its frames' scale), 48 s, 13.3 GB |

**What a way needs is said before it is asked for** (`ways::offers`, the worker's `/v1/panorama/ways`): the memory
the phone's method holds at its most is about 0.3 GB + 7.1 bytes a frame pixel + 12 a picture pixel, and the server's
own solve 1 GB + 6.7 a frame pixel + 42 a pixel of its picture before it is cut (six and three runs, within 0.15 GB
and 0.6 GB); a sixth is added. The server's own picture is not known until it has solved, so what is offered takes
it for the larger picture's size and a seventh more (15.0, 14.1 and 8.1 GB said for the three above; at full size
that said 29.1 GB for the 44-frame package where 15.1 were taken, its own picture being a cylinder where the
phone's is flat; a wide flat picture of the phone's is now taken for a cylinder's size, 17.9 GB said, and the flat
size is `straight`'s, 29.1 said where 24.5 were taken: "Straight lines", below), and the merge asks again of the
real one before it blends. A merge that needs more than the machine has free (`MemAvailable`) is
refused with a sentence before it holds any of it, and nothing is written; a person is told, not stopped, where the
estimate says it may not fit.

**The server's own seams (2026-12-23, `Tonalité pano 2`).** The owner asked that the server do better where it
can, and on the 17-frame package it did worse in one thing: something moved between frames, the phone's method cut
its seams around it and kept it whole, and the server's own solve, whose seams went by the nearest frame, cut
through it, left a piece of it apart from the rest and showed another part of it twice. So its seams are now cut
too (`pano::Canvas::cut`), before any frame is blended and from what the solve already holds:

- **The cut** is the phone's (`stitch::seams::laid`, Kwatra et al.'s graph cut, the laying of the frames taken
  out of `Seams::cut` as a function both use; the stitch's contract test holds it unchanged). Each frame is seen on
  a grid of at most two million cells through its proxy (the log of its luminance, averaged to about a cell, with
  its gain and its vignetting flattened), with how far in from its edges each cell is; the frames are laid one
  after another, each cut against what is laid where the two agree. A frame its cells were given to then takes
  every pixel of them it sees, a seam running straight between the cells' middles, and what is covered, so the
  picture's size, is as before.
- **Kept out of the blend where it differs.** A multi-band blend spreads a frame's coarse bands far past a seam,
  and a seam cut around what moved passes right beside it: with the cut alone the piece was gone and a faint
  shade of it stayed. So where a frame's luminance is outside what the frame a cell was given to shows in that
  cell and those around it (or the other way round) by more than 0.05 in the log and a quarter of what those cells
  span, and a cell around, the frame is left out of the blend and filled from its surroundings as past its own
  edges (`blend::fill`); not in the cells beside its own, so that the filled meets the real clear of the seam. An
  edge a fraction of a cell off between two frames is inside both ranges and is left alone.
- **Measured.** On a made-up scene where one frame saw a disc the next did not, right on the nearest frame's seam
  (`the_seams_are_cut_around_what_moved`): by the nearest frame, part of the disc; cut, none of it, and the place
  1.7 % off the scene without it (3.6 % with the frame that saw it left in the blend). Where nothing moved
  (`seams_cut_where_nothing_moved_leave_the_scene_as_it_is`) the picture is nearer the scene than by the nearest
  frame (95th centile of the error 0.3 % against 1.2 %), a seam now passing where the frames agree. On the three
  packages above, on the card: the same sizes, the same memory at its most (6.3, 11.2 and 13.3 GB), and 1 to 2
  seconds more (12.6, 21 and 50 s). On the 17-frame package the piece apart and the part shown twice are gone;
  1.6 % of the picture's values changed by more than 8 in 255 of a preview, the most of them at what moved and
  where things at several distances meet (the places that changed most were looked at, not every one). `tonality-dev pano … --nearest` and `pano-package … --own --nearest` draw as
  before the cut, to compare.
- **What it does not do.** A camera that moved between frames leaves things at several distances apart whatever
  the seam: this solve turns frames about one point and has neither the phone's place for where the camera stood
  nor its warps, so a step can still show where a seam must cross something near in front of something far (it
  does on the 17-frame package, behind what moved, as it did before elsewhere). On a full turn the grid does not
  wrap: the seams are cut everywhere but across the column where the canvas's edges meet. The frames are compared
  by luminance alone: something that moved and is as bright as what is behind it is not seen to have moved.

**The server's own exposure and colour (2026-12-24, `Tonalité pano 3`).** The capture whose light changed ("A
frame taken when the light had changed", above) showed the fault here another way. The picture was as bright as its
frames, the reference being another frame; but the frame taken in the other light stayed a darker patch of another
colour, its edges softened by the blend. Twelve of the capture's 21 frames found no matches (taken at arm's length
with things near: this solve turns frames about one point) and stood by the device's word. The exposure solve's
rows are of matched pairs, so those frames had none and kept the gain their settings give, 1: the settings do not
say that the light changed. Three things changed in `pano`:

- **A frame no matches join has its gain from what it shares** (`unmatched`). It stands where the device said, to
  a degree or two, so what it shares with its neighbours is known about that well. The proxies are averaged to 400
  pixels across (a pixel a sixth of a degree for a phone's main camera), about 2 500 places are read for each two
  frames that share any, and each such frame's gain is fitted on them by `settle`: least squares twelve times over
  with Cauchy's weights, as the phone's colour fit, from the middle one of what its places say. A fit that looks
  for what most places say is what a place not quite shared asks for. The matched frames' gains and the vignetting
  stay as they were found.
- **A colour a frame** (`colours`): one more gain for each of red, green and blue, fitted the same way on what the
  gains and the vignetting leave, over every two placed frames, from no colour at all; the middle one of each keeps
  none. It needs each frame's colours, small (`Input::colour`, `pano::Small`): `own::stitch` gives them from the
  proxy it already reads; `tonality-dev pano`, whose directions are brackets merged, gives none and has no colours.
- **Levelled on the middle one** (`Solution::level`), where the frames are of one exposure (what their settings let
  in within 1 % of each other, as a phone's package): `own::stitch` takes the middle one of the gains from each, so
  that the picture is as bright as most of its frames whichever is the reference. Frames of several exposures keep
  the reference's, as before.

The canvas multiplies red, green and blue each by its gain and colour; the seams' cut sees a frame's luminance with
its colour's mean; the file's `LinearResponseLimit` is the least of gain × colour.

- **Measured.** On a made-up scene (`a_frame_taken_when_the_light_had_changed_is_brought_to_the_others`): a frame
  0.4 as bright as the others and tinted (1.2, 1, 0.7), no match joining it. Placed where it was, its three
  multipliers come out within 0.03 % of what undoes the change, and the canvas is the scene in red, green and blue
  (the error's median 0.02 %, its 95th centile 1.2 %); placed a degree off, within 0.7 %. On the capture, on the
  card: that frame has a gain of +1.23 EV and a colour of −0.29, +0.10, +0.60 where it had +0.00 and none, the three
  frames before it +0.20, +0.28 and +0.39 (the phone's method finds 0.10, 0.20 and 0.32 there), and two matched
  frames after it a colour of about +0.3 and +0.2 in all three, which is brightness the matched pairs' rows had not
  found. The patch is gone to the eye (a 2 352-pixel view, and the place itself), in the same size (18 816 ×
  8 960) and the same time (25 s). Three earlier packages (10, 17 and 44 frames): colours at most 0.06 EV, gains
  within 0.09, and 13, 20 and 64 s.
- **What it does not do.** A frame placed by the device's word is still placed to a degree or two: on this capture
  edges show twice along the seams of the twelve, which is the solve's (one point to turn about, no place for where
  the camera stood), not the exposure's. No tone is smoothed within a frame, as the phone's method does: the blend
  hides what is left across a seam. And the gain and the colour are split by how they were found, not by what they
  are: a matched frame's brightness that its matched rows missed is in its colour, three times over.

**Where the two still differ to the eye.** `server` is another picture, not the phone's made finer: its frames are
matched and placed again (other framing, by a few pixels to a few tens), it was cut to a rectangle (it keeps
all of its picture since `own-merge-whole`, below), and its seams
are hidden by a blend across them in every band where the phone's are softened over a cell. Which of the two is
the better picture is the owner's to judge by eye, on the three files a package gives. The owner, 2026-12-23, of
three captures merged both ways: "I prefer the server's implementation with the crop already done. I wonder if it
keeps lines straight? If so, that's the clear winner for me."

**Straight lines (2026-12-23, branches `own-straight-lines` and `straight-lines-option`).** A flat picture keeps
every straight line straight and stretches toward its edges (by 1 / cos² of the angle from its middle: three times
at 55°); a cylinder keeps verticals straight and bows the rest. `pano::layout` chooses flat under 100° each way;
the phone's merge (`stitch`'s `shape`) is flat while every frame's corner is within 55° of the middle, across and
up. Of the three captures the owner looked at, two were flat here and the widest, about 100° across, was a
cylinder, flat from the phone. Drawn flat here too it is 22,464 × 11,736 in 62 s with 24.5 GB held and a file of
581 MB, where the cylinder is 17,912 × 11,192 in 53 s with 15.1 GB and 460 MB (the canvas before the cut is 28,672
× 17,280 against 20,864 × 12,160: what the tangent costs).

`own-straight-lines` first made flat the rule wherever no frame reaches further than 55° from the middle. The
owner, shown both and what each takes: "I much prefer flat, but the memory budget is quite significant. I would
once again give the option to the user. Keep straight lines, more memory, more storage." So the rule is as it
was (a cylinder from 100°), and flat is a way to ask for, `straight` (`ways::Way::Straight`, `own::Shape::straight`):

- **Offered** where the phone decided a flat picture 90° or more across or up (`ways::wide_and_flat`, read from
  its `merge.json`: the picture's edges on its plane, as angles). The solve measures a capture by its frames in
  steps of 5° and only once it has solved, so the offer is made from a little under its 100°.
- **Made** by the same solve, its layout told to be flat: only where the solve's own choice is not flat already
  (else it writes nothing and says "This server's own merge of it keeps its lines straight already: the picture
  would be the same."), and only while no solved frame reaches further than 57° from the middle (`pano::flat_reach`;
  the phone's 55° and 2° for what the solve moves a frame by), past which a plane has no sensible picture.
- **What each is said to need.** The cylinder's picture is smaller than the flat one's by the angle over the
  tangent across, and by the cosine of the angle at its sides up and down (a flat picture's top and bottom rise
  toward its sides): 0.52 for that capture, 0.51 measured. `server` is offered at that size and `straight` at the
  flat one: 17.9 and 29.1 GB said where 15.1 and 24.5 were taken.
- Of the six real captures, two are offered it: the widest, and a pair of ultra-wide frames 105° up and down
  (3,008 × 4,208 flat where the cylinder is 2,408 × 3,088; both in under 10 s with 1.4 GB). The phone drew the
  other four narrower than 90°, and this solve draws them flat by itself: the 17-frame one, asked for anyway
  through `tonality-dev pano-package --way straight`, is refused in 3 s with the sentence above.

**Flat is the rule (2026-12-23, branch `flat-by-default`).** The reading above had the owner's words the wrong
way round. Asked whether the three branches should land although they "make flat the default", the owner: "I did
choose flat as the default". So `server` is flat wherever no solved frame reaches further than 57° from the middle
(`own::Lines::Straight`, the default of `own::Shape`; `pano::layout` itself still takes a cylinder from 100°, and
`own::stitch` asks it for a flat picture), and the way to ask for is the other picture, `cylinder`
(`ways::Way::Cylinder`, `own::Lines::Cylinder`): offered where `straight` was, made by leaving the layout to the
solve, refused with a sentence where the solve is flat by itself or the frames reach too far for `server` to be
flat. What each is said to need is turned about with them: 29.1 GB for `server` and 17.9 for `cylinder` on the
widest capture, where 24.5 and 15.0 were taken. Nothing else of the section above changed: the sizes, the times
and the two captures of six that are offered the choice are the same, by the other name.

**Where the picture is whole (2026-12-23, branch `merge-crop`).** A panorama's frames rarely fill a rectangle,
and `phone` and `larger` draw all of what the phone decided, black where no frame looked (26 % of the 44-frame
capture's picture). The phone's merge cut nothing, and the owner chose that it stay so with a crop the editor can
undo, here as well. The merge finds the largest rectangle every pixel of which a frame saw, as it draws
(`stitch::whole`: for each row the height of seen pixels above each column, then the largest rectangle under those
heights with a stack, the well-known method; a few bytes a column, one pass), and writes it as the DNG's
`DefaultUserCrop`. Measured: 59 % of that picture (21,128 × 11,759 of 25,629 × 16,308) and 82 % of the 10-frame
one, with no time added (21 s before and after). The largest rectangle, not the frames' bounding box cut at some
share seen: any black inside the starting crop would be the first thing the eye lands on. The editor's part is in
DESIGN.md, §15, "The crop a file asks for". This server's own merge cut its picture itself and wrote no tag,
until the next paragraph.

**The own merge, whole (2026-12-23, branch `own-merge-whole`).** The owner agreed that this server's own merge
keep all of its picture too. It draws the whole canvas before anything is cut, so nothing more is held or
computed; the cut only made a second copy, which is gone. What it costs is the file and what an editor opens: on
a cylinder the canvas is 1.01 to 1.25 times the whole part (the widest capture: 509 MB where 460), but flat, the
default since `flat-by-default`, the corners of a wide view stretch away from the frames and the canvas is 1.9
times the whole part there (28,672 × 17,280 for 22,464 × 11,736; 717 MB where 581, the black rim compressing to
little). Under 600 million pixels still, the layout's limit, which a wider flat capture would pass: such a
picture is now made smaller instead of refused. With every merge saying where it is whole, a photo never edited
is also drawn so where nobody opened it (a library's tile, an export): the routes tell the worker the edit is
nobody's, and the worker, which has the file, adds its crop.

**The merged file** is written as the phone writes its own (`stitch::editor::write`): half floats (rounded to the
nearest, as the phone's writer does) in linear Rec. 2020 (D65), `ColorMatrix1` Rec. 2020's and the neutral 1, 1, 1,
`BaselineExposure` what the middle one of its frames opens at (`stitch::opens`: the gain each file states and its light
beside the first's; the editor's 1.15 stops until method 7) and what the headroom takes, `UniqueCameraModel` "Tonalite merge", the
notes as `ImageDescription`, and the date its first frame was taken by the phone's clock, in TIFF's `DateTime` and
EXIF's `DateTimeOriginal` with `OffsetTimeOriginal` (`stitch::taken_local`: the record's `taken` is in UTC, and the
folder's name, which the phone writes by its own clock, tells how far that clock was from it). `dng_write` gained
`write_with` and `DngNotes` for these, and writes text as the phone does (é as e, × as x, ° as deg). `Software` is
whoever wrote the file. The phone's file has a preview and says DNG 1.7.1; this one has neither: the pictures are
what was compared.

**What is not known.** (1) The phone's own GPU develop (Metal) against this server's: the phone's engine was run
here with its develop on the processor, which is the same kernels. It should differ as little; no phone has run
this. (2) A phone's run of the contract since the stitch has its own sines and logarithms ("One arithmetic",
above). A Mac's is known: the phone's side reports that both contracts held on an Intel Mac on 2026-12-23 (its
docs/PANORAMA.md, "The same merge on the server"), so the file written on Linux is the Mac's too. (3) On the software renderer (lavapipe), the ingest gave blue 0 at about thirty clipped pixels of one
frame of the 17-frame package (102 of the frame's 38 million codes far from the phone's; on the card, none): the software renderer's ingest of a
clipped highlight is worth a look by whoever next works on it. (4) `--bursts` (the sensor's own frames merged here
against the phone's merge of them) is `--own`'s: the phone's method merges a kept burst only where the phone has
not, as the phone does. (5) The larger picture's seams are the phone's on a coarser footing (a cell of the phone's
grid is 9 pixels; drawn 1.15 times larger it stands for 10): against the same method deciding at full size, which
cuts its seams again and so is another picture, it was not compared by eye. (6) The server's own solve against the
phone's method at full size: sharpness, noise and the seams were not compared ("Where the two still differ to the
eye", above). (7) The phone's side of the choice: its engine sends a package and reads the ways (its P-47), its
screen was not compiled. (8) The server's own seams on a full turn of real frames: the cut was run on a made-up
ring only (`a_full_turn_wraps`).

## HDRIs

An HDRI is a **full-sphere (360°×180°) equirectangular HDR image used to light 3D scenes**, so it is the
intersection of the two above with stricter rules:

- **Capture:** several rows of brackets around a nodal point (or a fisheye in 3–6 directions), so the merge
  is HDR *per direction*, then a spherical stitch of the merged frames. Merge first, stitch second: alignment
  is better on noise-optimal merged frames, and a moving cloud ghosts once instead of per exposure.
- **Accuracy over looks:** no tone curve, no local contrast, a neutral fixed white balance, every frame
  developed identically. What a 3D renderer wants is radiance, so the output is **scene-linear** and
  optionally **absolute** — scaled to real luminance from the exposure metadata, which Tonalité has.
- **The sun clips** at any practical shutter speed; the honest options are an ND filter frame, or flagging it
  and letting the user add an analytic sun in their renderer. Worth stating in the UI, not hiding.
- **Poles:** zenith and nadir need care — local tone mapping makes artefacts there (Hugin's own guide), and
  the nadir usually shows the tripod, which wants a patch (the heal tool, once it exists).
- **Formats:** OpenEXR (half or float, ZIP/PIZ) via the `exr` crate (BSD-3-Clause), and Radiance `.hdr`
  (the `image` crate, MIT/Apache-2.0); a tone-mapped equirectangular JPEG preview beside it.

## Focus stacking

Alignment must include **scale**, because focusing changes the field of view (focal breathing) — so a
similarity transform per frame, not a translation. Then a per-pixel focus measure (Tonalité's focus-peaking
measure already exists), a depth/index map smoothed so the choice doesn't flicker between frames, and a
pyramid blend of the chosen samples (the same pyramid again).

### Focus stacks taken by hand (2026-12-30)

The owner's stacks are taken by hand: a macro lens, the focus turned between frames while the camera drifts.
`tonality-dev stack` refused the first of them tried ("don't look like one focus stack") and, forced, stopped at a
frame it could not align. Its alignment matched details between neighbouring frames (`align::align`) and chained
one map a frame: of such frames thirty to forty details agree where it needs hundreds, because what is sharp in one
frame is a blur in the next. And one map a frame does not say what the hand did: through a long stack the scale
runs from 0.79 to 1.25 of the middle frame's, the picture moves by tens of pixels, and near things move against
far ones.

What such frames do share is their coarse picture, which defocus leaves alone. `crates/merge/src/handheld.rs`:

1. Every proxy (log luminance, 1600 pixels long) is **blurred** (about a Gaussian of 6 pixels), until a frame in
   focus and one out of it look alike.
2. **An affine map** from the middle frame to each frame, with a gain and an offset of its light, by least squares
   on the blurred pictures themselves (Lucas and Kanade's way; pictures 16, 8, 4 and 2 times smaller in turn).
   Outwards from the middle frame: each frame starts from its neighbour's map, found the same way, and is then
   settled against the middle frame itself. Going straight to the middle frame from nothing failed on a stack of 37
   (its ends are a quarter apart in scale); chaining alone lets small errors add up.
3. **A shift at each point of a grid** 32 pixels apart, for what an affine map cannot say: the move that best lays
   the frame's blurred picture over the middle one's around the point (each window about its own mean), believed
   by how much there is to see there, smoothed, held to 12 pixels. `focus::warp_shifted` draws a frame through its
   map and its shift.
4. How **alike** the blurred pictures then are (their correlation where the frame sees). A frame under 0.9, or one
   that sees less than half of the middle frame, is **left out** and named: the stack is made of the rest.
5. **The order of focus is the order of scale**, not the order taken: by hand the focus goes back and forth, and
   the depth map is a frame's place in that order (focusing nearer magnifies, as moving nearer does).

The depth map, the blend and the crop to what every frame saw are as before. `--tripod` keeps the alignment by
details for frames that share them (it holds a map to a fraction of a pixel where this one holds it to about one).

**How wide the detail is that says "in focus".** The measure (the modified Laplacian, `focus::measure`) was taken a
pixel wide on a picture this size (a three-thousandth of its length). At ISO 1600 and 2500 that is the sensor's
noise: on a flower whose middle three frames had sharp, the depth map came out flat and the middle soft. It is now
taken about a thousandth of the length wide (5 pixels of 5584; `--step` says another): the depth map follows the
flower, and the middle is as sharp as its sharpest frame. `--as-taken` keeps the order taken as the order of focus
(a rail, or a camera that steps its lens).

On the owner's ten groups (Nikon D5, 60 mm macro, 5584 × 3728, on a machine of 48 threads, software renderer):

| Frames | Used | Result | Time | By eye |
|---|---|---|---|---|
| 10 | 10 | 5160 × 3512 | 28 s | sharp through its depth (scale 0.979 to 1.052 of the middle frame's) |
| 37 | 35 (two under 0.9 alike) | 4400 × 2896 | 97 s | sharp through its depth; some thin things double (scale 0.79 to 1.25) |
| 21 | 21 | 5192 × 3384 | 59 s | sharp |
| 22 | 22 | 5240 × 3440 | 61 s | sharp |
| 25 | 25 | 5272 × 3456 | 69 s | sharp through its depth |
| 11 | 11 | 5408 × 3208 | 31 s | soft: little of it is sharp in any frame |
| 23 | 23 | 5216 × 3416 | 65 s | sharp |
| 16 | 16 | 4920 × 3192 | 45 s | sharp |
| 5 | 5 | 4864 × 3160 | 16 s | sharp |
| 4 | 4 | 5208 × 3480 | 12 s | its subject moved: drawn twice |

**Limits.** A subject that moves between frames (a spider on its web) is drawn once for each place it was: nothing
here tells a thing that moved from a camera that did. Where the camera moved enough to change what hides what, thin
things double. The result is cropped to what every frame used saw, so a stack whose scale runs far loses its
margin (the 37: 61 % of the frame). The made-up test (`handheld::tests`) shows the whole works and a frame of
another view is left out; its scene is too smooth once blurred to hold a map to better than three pixels in 480, so
the precision was judged on the photographs.

## A raw denoiser of our own

The roadmap's plan stands and the ingredients are now confirmed from their own repositories:

- **Noise synthesis:** Sony Research's "Noise Modeling in One Hour" (Li, Jiang, Iso, CVPR 2025) — code at
  `SonyResearch/raw_image_denoising`, **MIT**. It needs only **dark frames** per camera (lens cap on, a set of
  ISOs and shutter speeds, fully automatable in about an hour), dropping the gain-calibration and
  signal-independent profiling steps, and reports beating the previous best synthesis.
- **Architecture:** NAFNet (`megvii-research/NAFNet`, **MIT**) — convolution-only, small and fast, which suits
  both training here and inference through burn on wgpu. Restormer (**MIT**) and SCUNet (**Apache-2.0**) are
  the heavier alternatives; BasicSR (**Apache-2.0**) is the reference training loop.
- **Training without CUDA.** The owner's rule rules out PyTorch on CUDA here. burn (Apache-2.0, 0.21 released
  with up to 8× lower framework overhead) trains on wgpu with autodiff, on this server's RTX A4000 through
  Vulkan. No independent figure for burn-wgpu training speed exists, so **the first step is a benchmark**:
  NAFNet-width-32 on 256² packed-Bayer crops, iterations per second.
- **What the model sees:** the raw mosaic packed to four half-resolution planes (RGGB), black-subtracted and
  normalised, plus a per-pixel noise-level map from the camera's noise model, so one network serves every
  ISO. Raw-domain, before demosaic, is the published consensus. X-Trans needs a different packing and is out,
  as X-Trans full resolution already is.
- **Where it runs:** an explicit, progress-barred, tiled export-time operation on the worker — "Denoise" makes
  a denoised linear DNG beside the original (the multi-frame design above), so the editor previews the result
  at full speed afterwards instead of running a network per slider move.
- **Weights we own, under Apache-2.0** — trained here, from data we are allowed to use.

**What it needs from the owner** (it cannot be built from the repository alone):

1. **Dark frames** from each camera to support: lens cap on, each whole-stop ISO, a few shutter speeds.
2. **Clean training targets.** Low-ISO, well-exposed raws, as varied as possible. The obvious source is the
   owner's own library — but weights trained on it would then be **published under Apache-2.0**. A network
   doesn't store its training photos in recoverable form, yet whether personal photos may train published
   weights is the owner's call. Public raw datasets mostly carry research-only terms (the "NTIRE tradition"
   the upscaling entry describes) and would need checking one by one.
3. **Its eye on real high-ISO frames**, against the existing wavelet noise reduction — PSNR on synthetic noise
   is the training signal, not the verdict.
