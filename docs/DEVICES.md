# The phone app and your server

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

Decided 2026-12-07. Built so far: step 1 of ["Order"](#order), the module itself (pairing, tokens, the prefix
and its layer, Settings → Devices, the proxy rules in INSTALL.md, "The phone app"), and step 2, a photo's masks
(claims, uploads and masks, 2026-12-18). Helper mode's exports are still a design. Tonalité for iPhone ([LeoSavard/tonalite-ios](https://github.com/LeoSavard/tonalite-ios))
is a native editor that works on its own. Everything runs on the phone by default. Someone who also runs this
server can pair the phone with it, and the app then hands the server the work a phone does poorly. This page is
the server's side: a new module, `devices`, and the routes the app calls. The app's side is in tonalite-ios's
docs/DESIGN.md, "Your own server".

## What the phone asks for

| Work | Why the server | What it reuses here |
|---|---|---|
| Model masks: subject, sky, skin, hair, clothes, depth | Vision, the phone's framework, has no sky or scene segmentation. Its edges are coarse, and it has no depth for an ordinary photo. | Module `masks`: the worker's masks, the sky (`tonality_engine::sky`), the refined edges |
| Lens blur and haze | Need the depth mask | Module `depth`; the depth mask and the airlight come in the masks' set (module `masks`) |
| Full-resolution export | Better demosaic, deconvolution and noise reduction, without the phone's memory limit or battery | `crates/api/src/export.rs`, the worker's export |
| Batches: one look on many frames, exported | Long jobs that keep running while the phone sleeps | The export queue |
| Merges: HDR, panorama, focus stack | Several RAWs in memory at once | `crates/merge`, once the editor has merges |

The live preview, the histogram, the loupe and Match the camera stay on the phone. The phone develops with its own
port of this editor's develop math (its "Process 1").

## Two modes

- **Helper mode, first.** The photo stays in the phone's library. The phone uploads the original, asks for
  jobs on it, and takes the results home: a mask, or an exported file. Nothing is written into the server's photo
  folders, and no sidecar is made.
- **Library mode.** The phone browses the server's folders and edits a photo there, and its films. It develops on the
  phone from the server's proxy, as the browser does, and saves into the photo's own history (the versioned body,
  `{ edit, base, checkpoint, session, resolves? }`; a save from a stale version is merged with what came since, or
  answered with the settings that clash, never lost: DESIGN.md §4, "Merging"). It is a separate
  grant, `library`, off until the device's person allows it (Settings → Devices, `PUT /api/devices/{id}/grants
  { library }`): a device paired for helper mode can't see the folders.

### Library mode's routes

Each is the browser's own route, run as the device's person: the same folders (those that person may browse), the
same edits, histories and Recent (opening a photo records it there, as in the browser). Refused (`403`) without the
grant, behind the token as everything under the prefix.

| Method | Path | The browser's |
|---|---|---|
| GET | `/api/device/library/folders` | `/api/folders` |
| GET | `/api/device/library/folders/{root}/list?dir=` | `/api/folders/{root}/list` |
| POST | `/api/device/library/folders/{root}/open` `{ path }` | `/api/folders/{root}/open`: `{ key }`, and the photo joins Recent |
| GET | `/api/device/library/folders/{root}/thumb?path=&longEdge=` | `/api/folders/{root}/thumb`: a photo found by browsing as a tile (at most 256), without opening it |
| GET | `/api/device/library/recent` | `/api/recent`: `[{ assetKey, fileName, openedAt, lastEdit? }]`, the latest opened first. `lastEdit` is `{ at, by? }` for a photo (or virtual copy, `<key>~c……`) that has been edited: `at` the time its current version was saved (its history head's `created`, UTC `YYYY-MM-DDTHH:MM:SSZ`), `by` where that save came from, `{ kind, name?, self? }`: `kind` `"device"` (a paired device's save through these routes) or `"web"` (the browser's); `name` the device's name as it is now, absent for `web` and for a device since removed; `self: true` when it is the device asking, absent otherwise. `by` is absent for a version saved before saves recorded it, and `lastEdit` for a photo never edited (at its original) or whose sidecar can't be read. Each save records it on the history nodes it makes as `by`: `"device:<id>"` or `"web"` (`…/history` shows it) |
| GET | `/api/device/library/assets/{key}/meta` | `/api/assets/{key}/meta`, with `render`: the route below. `info.userCrop` (`{ left, top, right, bottom }`, shares of the upright picture) where the file asks for a crop to start with (a merged panorama's: where its picture is whole; PEER.md S-52), absent otherwise: a photo never edited opens cropped to it, and its `…/thumb` is drawn so |
| GET | `/api/device/library/assets/{key}/render` | none (the browser works it out itself): what the edit takes to render beyond the proxy, below |
| GET | `/api/device/library/assets/{key}/camera-profile` | none: the camera profile the photo's file carries, below; `404` where it carries none |
| GET | `/api/device/library/assets/{key}/original` | none: the photo's file as it is on disk, with ranges (below) |
| GET | `/api/device/library/assets/{key}/mosaic`, `…/mosaic/data` | none: what LibRaw unpacked of the photo, described, and its samples, for the phone's own ingest (below); `422` with a sentence where there is none |
| GET | `/api/device/library/luts`, `…/luts/{id}/file` | `/api/luts`, `/api/luts/{id}/file` (module `luts`): the install's LUTs; one's `.cube` exactly as it was uploaded |
| GET | `/api/device/library/stocks`, `…/stocks/{id}`, `…/stocks/{id}/file`, `…/stocks/{id}/profile` | `/api/stocks`, `/api/stocks/{id}`, `…/file`, `…/profile` (module `film`): the install's stocks; one as the browser renders it (`model` for black and white, `slide` for colour); its file as it was imported; a colour stock's profile (binary, `SlideProfile::to_bytes`) |
| GET | `/api/device/library/assets/{key}/proxy?long_edge=[&camera_tone_map=false]` | `/api/assets/{key}/proxy`: RGBA16F, compressed as `Accept-Encoding` asks (br, gzip; zstd only when asked). With the tone map a ProRAW carries; `camera_tone_map=false` without it, for an edit that has it off (`…/render`'s `cameraToneMap`). Its `ETag` names the photo, the size and the generation that made it, with `Cache-Control: private, no-cache`: a client keeps its copy and asks again with `If-None-Match`, answered 304 at once while that holds, the new proxy as soon as a generation moves |
| GET | `/api/device/library/assets/{key}/thumb` | `/api/assets/{key}/thumb` |
| GET, PUT | `/api/device/library/assets/{key}/edit` | `/api/assets/{key}/edit`. A save keeps each value a slider sets to that slider's range (`contract/server/edit-ranges.json`) and names the ones it kept in the answer's `clamped`, by their paths in the edit (`["saturation", "geometry.rotate", "masks[1].exposure"]`; left out when none was), its `edit` holding what was kept: show that edit (DESIGN.md §4, "Values kept to their range"; PEER.md S-75; example `contract/server/edit-clamped.json`) |
| GET | `/api/device/library/assets/{key}/history` | `/api/assets/{key}/history` |
| POST, PUT, DELETE | `/api/device/library/assets/{key}/history/checkout`, `…/history/{node}/label`, `…/history/{node}/after` | A version opened, named, or the later ones deleted, as the browser's routes do (tonalite-ios PEER.md P-16) |
| GET | `/api/device/library/assets/{key}/masks[?refine=1]` | `/api/assets/{key}/masks` (module `masks`): `{ available, names, faces, airlight, madeBy, refined, refinable }`, made on first use |
| GET | `/api/device/library/assets/{key}/masks/{name}` | `/api/assets/{key}/masks/{name}`: one mask, a greyscale PNG in the proxy's frame (the whole upright picture, before any crop), at its model's own size: scale it to the picture |
| POST | `/api/device/library/assets/{key}/masks/refine` | `/api/assets/{key}/masks/refine`: the subject's edge refined (ViTMatte), the mask set as it then is |
| GET | `/api/device/library/models` | `/api/models`: the models this server has |
| GET | `/api/device/library/video/library` | `/api/video/library` (module `video`; the scan's choice stays the browser's) |
| GET | `/api/device/library/video/folders/{root}/list?dir=` | `/api/video/folders/{root}/list` |
| GET | `/api/device/library/video/clips?offset=&limit=&q=&<tag>=` | `/api/video/clips` |
| GET | `/api/device/library/video/clips/{key}` | `/api/video/clips/{key}`: the clip, the edit, and `grade`, the clip's grade in the library to read (`null` as it came; an edit from before grades were settings has `still` and its still's edit here: VIDEO.md, "A clip's grade") |
| PUT | `/api/device/library/video/clips/{key}/edit` | `/api/video/clips/{key}/edit`: the whole edit, as read with `grade` changed (a field left out is as it came; leave `still` out, it is the server's); a grade saved clears an old edit's `still`, an identity grade is kept as none, and before the grade changes every piece of the person's timelines with no grade of its own is given the one it played with (VIDEO.md, "A clip's grade"; PEER.md S-73). The grade's values are kept to their sliders' ranges and named in `clamped` as `grade.<path>`; `steadyBudget`, the clip page's Most enlargement, is the server's: leave it out and it is kept (PEER.md S-75) |
| GET | `/api/device/library/video/clips/{key}/poster` | `/api/video/clips/{key}/poster` |
| POST, GET | `/api/device/library/video/clips/{key}/proxy`, `…/proxy.mp4` | the preview made, then played by ranges |
| GET, POST | `/api/device/library/video/timelines` | `/api/video/timelines` (module `video-editor`): the person's timelines, one made |
| GET, PUT, DELETE | `/api/device/library/video/timelines/{id}` | `/api/video/timelines/{id}`: its version as `head` and `ETag`; a save names the version it was made from (`If-Match`) and its session (`X-Tonality-Session`), and one from a version since moved past is merged, or kept apart with its clash (VIDEO.md, "A timeline's history"). Each piece's own grade is its `grade`, an item's in `items[]` and a video's on a lane in `overlays[]`, its clip's where it has none (VIDEO.md, "A clip's grade"); a save keeps each grade's values to their sliders' ranges and names them in `clamped` (`items[2].grade.saturation`, `overlays[0].grade.exposure.ev`; PEER.md S-75) |
| GET, POST, PUT, DELETE | `/api/device/library/video/timelines/{id}/history`, `…/history/checkout`, `…/history/{node}`, `…/history/{node}/label`, `…/history/{node}/after` | its versions (each with `session` and `summary`, what changed from its parent in the phone's words), one made current again, what one holds (read without opening it), one named, every version after one deleted |
| POST | `/api/device/library/video/timelines/{id}/export` | `/api/video/timelines/{id}/export` (`{ codec, edits }`): the saved timeline exported without the device sending it again, with the device's own edits of its clips where it gives them (`edits`, by key, as the body export's); `202` with `{ jobId, file }`, polled at `/api/device/video/jobs/{id}` and fetched at `…/file`, as the device's other video jobs. A clip `GET` names as `pending` (the phone's own film of a take it sent, `from.take`) is developed here first, in the same job (stage `develop`; VIDEO.md, "Timelines") |
| GET | `/api/device/library/events[?since=]` | `/api/events`: the event stream, below (every build; `timeline` events need module `video-editor`) |
| GET | `/api/device/library/panoramas` | `/api/panoramas` (modules `devices` and `video`): the panoramas' packages sent here, below ("Panoramas") |
| GET, PUT | `/api/device/library/panoramas/{id}` | `/api/panoramas/{id}`: one package; `{ merge }` changes when it is merged |
| POST, DELETE | `/api/device/library/panoramas/{id}/merge` | `/api/panoramas/{id}/merge`: merge it now, or give the merge up |
| GET | `/api/device/library/panoramas/{id}/files/{name}` | `/api/panoramas/{id}/files/{name}`: a file of the package, with ranges |

### What an edit needs to render

The phone develops a photo from the proxy itself. Some of what an edit renders with it can't work out from the proxy:
the lens correction the server solves from its lensfun database, the camera profile the file carries, the stock and
LUT files the edit names. `GET /api/device/library/assets/{key}/render` (`crates/api/src/edit_info.rs`) answers them,
resolved for the photo and its edit as saved (a virtual copy's key, its copy's edit). The photo's `meta` names the
route (`"render": "/api/device/library/assets/{key}/render"`), so the meta stays as light as it was and a phone
learns the route from the server it talks to. It describes what the server renders and changes nothing in it.

Each item is `null` where the edit doesn't use it. Example: `contract/server/device-render.json` (a NIKON D5's NEF with
the AF-S Nikkor 85mm f/1.8G at f/2.8, its edit correcting the lens and taking a LUT); `device-render-monochrome.json`
(black and white through a stock, the lens correction off); `device-render-film.json` (a colour stock, distortion at
half strength); `device-render-proraw.json` (an iPhone 17 Pro's ProRAW, a new edit: `cameraToneMap` true). Written by
the api's tests `contract::what_an_edit_needs_to_render_is_its_example` and `contract::a_proraws_tone_map_is_its_example`
(contract/README.md).

| Field | What |
|---|---|
| `assetKey`, `etag` | The key asked for, and the ETag of the edit described (the edit's own, as `…/edit` answers it) |
| `needs` | What the edit uses beyond the core (`tonality_color::needs`, DESIGN.md §4, "What an edit needs"): `{ "kind": "module", "name" }` for each module, with `name` one of `luts`, `film`, `masks`, `depth` (the cargo features, as `/api/capabilities` lists them); `{ "kind": "lut", "id", "name" }`; `{ "kind": "stock", "id" }`. Modules first, each once. A phone holds back an edit naming what it can't render, a `kind` or a module it doesn't know among them, rather than render it without |
| `lens` | The lens pass as the edit applies it, as DNG opcodes (below); `null` where the edit leaves it off, the photo has no correction, or every strength is 0 |
| `lensProfile` | The same at full strength (100 each): what turning the correction on gives, or moving a strength; `null` where the photo has no correction (a developed file never has) |
| `cameraProfile` | `{ id: "file", name, route }` where the edit renders with the camera profile the file carries (`cameraProfile: "file"`, a RAW whose file carries one). `route` is `…/camera-profile`: `{ name, forward, hueSat, look }` as `tonality_color::dcp::Profile` reads them: `ForwardMatrix1/2` (white-balanced camera RGB → XYZ D50, rows) and `ProfileHueSatMapData1/2`, each beside its calibration's temperature, and `ProfileLookTableData` (`{ dims, data, srgb }`, the DNG order). The server reads no `ProfileToneCurve`: its own tone curve renders |
| `filmStock` | `{ id, route, file, profile }` for the colour stock `film.stock` names (`null` under black and white and for a developed file, which take its place): `route` is `…/stocks/{id}` (its `slide`, the model the packer takes), `profile` its profile, `file` its file |
| `lut` | `{ id, name, amount, space, file }` for the edit's LUT; `file` is `…/luts/{id}/file`, the `.cube` as uploaded |
| `monochromeStock` | `{ id, route, file }` for the stock `monochrome.film` names (`null` for a built-in film class) |
| `cameraToneMap` | Where the photo's file carries its own tone map (Apple's ProRAW, `ProfileGainTableMap`; the meta's `info.cameraToneMap`): `true` when the edit has it on, `false` when off, as `EditParams::camera_tone_map` resolves it (the edit's `cameraToneMap`, else on from process version 13 and off for an edit saved before). The map is part of the decode, so of the proxy: `false` means the proxy asked for with `camera_tone_map=false`. `null` for every other file. Never in `needs`: it is the core's (DESIGN.md §5, "The camera's own tone map") |

`lens` and `lensProfile` (`tonality_color::lens_opcodes`) are the server's lens pass after the edit's strengths, as
the DNG 1.4 specification's opcodes:

- `profile`, `label`, `source`: the correction's id (`dng`, `sony`, `fujifilm`, `lensfun:<maker>/<model>`), its name
  for the credit ("lensfun: Nikon AF-S Nikkor 85mm f/1.8G 179"), and where it comes from (the id before `:`).
- `strength`: `{ distortion, lateralCa, vignetting }`, 0…200, as the edit has them.
- `frame`, `center`: the image the opcodes are for, the meta's `width` and `height` (the proxy's orientation, at any
  size), and the optical centre in it, 0…1 from the top-left (both opcodes' `cx`, `cy`).
- `warpRectilinear`: `{ planes, maxError }`, `planes` one (every channel) or three (red, green, blue), each
  `[kr0, kr1, kr2, kr3, kt0, kt1]`; the tangential terms are 0. The radius is normalised to the longest distance from
  the centre to a corner, as the specification has it. Lateral CA is red's and blue's own planes. The zoom the server
  takes to keep blank edges out (`zoom`, for reference) is folded in: render the warp and nothing more. `null` where
  neither distortion nor lateral CA is corrected.
- `fixVignetteRadial`: `{ k, maxError }`, `k` being `k0 … k4`. Apply it to the image *before* the warp: the server's
  gain is a function of the radius a pixel is read from. `null` where vignetting is left alone.
- `maxError`: how far the polynomial is from the server's own curve over the radius: for the warp, a share of the
  normalising distance (times it in pixels, pixels), for vignetting a share of the gain. Against lensfun's own model
  (the test `the_dng_opcodes_follow_lensfuns_model` in `crates/raw/src/lensfun.rs`), on a 6000 × 4000 frame: the
  85 mm f/1.8G within 0.07 px and 0.05 % of its gain at f/2.8, 0.31 % wide open; a DX kit zoom at 18 mm within
  0.18 px and 0.02 %.

The files an edit names come by id from the install's own LUTs and stocks, under the same grant; nothing else is
served by these routes, and a name that isn't an id is `404`. Depth (Lens blur, haze) and the models' masks come
from `…/masks`, as before.

### A photo's original and its mosaic

The phone unpacks some RAW files itself and runs the server's ingest on them (tonalite-ios PEER.md P-23). For a file
it can't unpack (a compressed NEF, a CR2, a RAF…: P-28) it asks the server for what LibRaw unpacked, with every number
the server's ingest takes from LibRaw and the shim, and runs the same kernels on the same samples: an edit then looks
the same on both. Only LibRaw's outputs go, never its source. Both routes (`crates/api/src/originals.rs`) answer for
the photos `…/meta` answers for, by the same key and the same checks: `403` without the `library` grant, `404` for a
photo the device's person hasn't opened or a virtual copy the photo doesn't have (a copy's key gives its photo's
file and mosaic). `/api/device/capabilities` says the server has them: `library: { originals: true, mosaic: true }`.

**`GET /api/device/library/assets/{key}/original`**: the file as it is on disk. `ETag` is the file's SHA-1 in quotes
(its key), `Content-Type` is by extension (`image/x-nikon-nef`, `image/x-adobe-dng`, `image/jpeg`…;
`application/octet-stream` for one it doesn't name), `Content-Disposition: attachment` with the file's name (and
`filename*` in UTF-8). One range is served (`Range: bytes=a-b`, `a-`, `-n`; `206` with `Content-Range`, `416` past the
end); `If-Range` naming another `ETag`, or several ranges, get the whole file. `If-None-Match` with the `ETag` is
`304`. Never compressed on the way.

**`GET /api/device/library/assets/{key}/mosaic`**: the description (JSON), made on the first request (LibRaw's unpack
and the deflate take a few seconds for a 20-megapixel NEF) and kept in the worker's cache (`mosaic/`, a read keeps it,
`[devices] keep_days` unread removes it): the second request is a file read. It has an `ETag` (`304` to a matching
`If-None-Match`). Example: `contract/server/device-mosaic.json` (a NIKON D5's NEF), written by the
api's test `contract::the_mosaic_description_is_its_example`.

```json
{
  "assetKey": "b49b9a0babca9c7e7d14d65bddf830956fa3d0bc",
  "libraw": "0.22.2-Release",
  "samples": {
    "route": "/api/device/library/assets/b49b…c0bc/mosaic/data",
    "width": 5584, "height": 3728, "format": "u16le", "length": 41634304,
    "encoding": "deflate", "bytes": 26705586, "etag": "\"m1-d1e1419b3eb02952cb7b3301ac02e84d\"",
    "asUnpacked": true
  },
  "ingest": {
    "black": [400.0, 400.0, 400.0, 400.0], "white": 16383.0,
    "pattern": [[0, 1, 0, 1, 0, 1], [3, 2, 3, 2, 3, 2], "… six rows"], "period": 2,
    "crop": null, "flip": 0, "wb": [2.23876953125, 1.0, 1.5126953125], "clip": 0.98,
    "color": { "asShotMul": [2.23876953125, 1.0, 1.5126953125], "baselineExposure": null,
               "calibrations": [{ "temperatureK": 6504.0, "xyzToCamera": [[0.92, -0.3522, -0.0992], "…"] }] }
  },
  "readings": { "black": 400, "cblack": [0, 0, 0, 0, 0, 0], "maximum": 16383, "cam_mul": ["…"], "pre_mul": ["…"],
                "rgb_cam": ["…"], "flip": 0, "filters": 3031741620, "xtrans": ["…"], "raw_width": 5584,
                "raw_height": 3728, "width": 5584, "height": 3728, "left_margin": 0, "top_margin": 0,
                "raw_inset_crops": ["…"], "make": "Nikon", "model": "D5", "…": "…" }
}
```

- `samples`: the visible area (`width` × `height`, before orientation) as LibRaw left it after its unpack: LibRaw's
  raw image from `top_margin`, `left_margin` (`readings`), one 16-bit sample per pixel, row-major, no padding,
  little-endian (`format: "u16le"`); `length` bytes once inflated. `route` gives them; `bytes` is their deflated size
  and `etag` their `ETag`. `asUnpacked` is `true` where the samples are exactly LibRaw's; `false` only for a DNG whose
  black level varies within a colour (`BlackLevelDeltaH`/`V`, or a `BlackLevelRepeatDim` pattern that doesn't follow
  the CFA): the shim has taken that variation out of the samples, rounded to the nearest unit, so that `ingest.black`
  is one level per colour, and the samples are what the ingest reads. No such file is in the owner's library (S-22).
- `ingest`: what the server's GPU ingest takes (`tonality_engine::MosaicInput` and its white balance), exactly:
  - `black` per CFA colour (0 R, 1 G, 2 B, 3 G2) and `white`, in the samples' units: the ingest normalises each
    sample as `(v − black[c]) / (white − black[c])`. `black` composes LibRaw's `black`, `cblack[c]` and its repeat
    pattern (`cblack[4]`, `cblack[5]`, from `cblack[6]`), averaged per colour over the pattern; for a DNG, LibRaw's
    fractional levels (`dng_levels`) where they agree with its integers. `white` is LibRaw's `maximum`.
  - `pattern`: the colour of `(row % period, col % period)` from the visible area's corner, always 6 × 6 (a Bayer
    pattern repeats in it); `period` 2 (Bayer) or 6 (X-Trans; `readings.xtrans` is LibRaw's own pattern).
  - `crop`: the picture within the samples, `[x, y, width, height]`, a DNG's `DefaultCrop` as the file states it, or
    `null` for all of them. The demosaic runs on the whole mosaic and keeps this. The makers' own framings
    (`readings.raw_inset_crops`) are not applied: the picture is the whole visible area.
  - `flip`: LibRaw's orientation, applied after the demosaic and the crop (4 transposes, 2 mirrors top to bottom, 1
    left to right).
  - `wb`: the as-shot multipliers the ingest's highlight reconstruction and demosaic take, green 1: LibRaw's
    `cam_mul` (red and blue over green), else its `pre_mul`, else `[2, 1, 1.5]`.
  - `clip`: the clip level the ingest measures from these samples (`tonality_color::levels::mosaic_clip`, the
    browser's `levels.ts`), for checking the phone's own measurement.
  - `color`: the colour the develop pass takes in place of `rgb_cam` (`tonality_color::camera::CameraColor`, as the
    meta's `info.color` holds it): `calibrations`, XYZ → camera RGB at each illuminant's temperature (a DNG's
    `ColorMatrix1/2` composed with its `CameraCalibration` and `AnalogBalance`; else LibRaw's matrix for the camera,
    `cam_xyz`, at 6504 K), interpolated by the white balance's temperature; `asShotMul` the white balance a photo
    starts at. The camera profile a DNG carries, the lens correction and the camera's exposure intent are the meta's
    and `…/render`'s, as before.
- `readings`: everything `tonality-dev raw-readings` prints (`crates/raw/src/readings.rs`), after the unpack, in
  LibRaw's own names.
- `libraw`: the release that unpacked it.

**`GET /api/device/library/assets/{key}/mosaic/data`**: the samples as a zlib stream (RFC 1950, deflate inside),
`Content-Length` its size. To a client whose `Accept-Encoding` takes `deflate` (URLSession sends `gzip, deflate, br`) it
is sent as `Content-Type: application/octet-stream` with `Content-Encoding: deflate`, which URLSession undoes itself:
the body it hands over is the `length` bytes of samples. To any other it is `Content-Type: application/zlib`, the same
bytes. With Apple's Compression framework (`COMPRESSION_ZLIB` reads raw DEFLATE), skip the stream's two-byte header;
the last four bytes are its Adler-32. `ETag` as `samples.etag`, `304` to a matching `If-None-Match`. On the D5's NEF:
41.6 MB of samples, 26.7 MB deflated (64 %; the NEF itself is 43.6 MB, uncompressed).

**No mosaic**: `422` with a sentence, from both routes (the refusal is kept, so a second asking is cheap): a file LibRaw
can't unpack ("LibRaw can't unpack broken.NEF (…)."), a DNG this server reads without LibRaw (the JPEG XL and linear
DNGs: "LibRaw can't unpack IMG_3752.dng: this server reads it without LibRaw (a JPEG XL or linear DNG), and it has no
mosaic to send. The proxy is the picture."), one without a mosaic of one colour per pixel (sRAW, Foveon), and a
developed picture (JPEG, HEIC, PNG, TIFF). The phone develops those from the proxy, as before.

### The event stream

`GET /api/device/library/events` (`crates/api/src/events.rs`) tells the phone, as it happens, that one of its
person's photo edits or timelines changed: on this phone, on another, or in a browser. Without it a device learns
of another's change only by fetching. The stream is in every build; `edit` events always, `timeline` events only
on a server with module `video-editor` (`capabilities.events.kinds` says which this one sends). The browser has
the same stream at `GET /api/events`, for the signed-in person, named `events` in its `GET /api/capabilities`; the
timeline page and the photo editor listen to it (`web/src/lib/events.ts`, one stream for the page).

- **Auth.** As every library route: the device's token (`Authorization: Bearer`), over HTTPS, and the `library`
  grant (`403` without). It runs as the device's person and carries only that person's events, never another's. A
  device removed, or its library closed, stops hearing within 30 seconds: the stream ends.
- **The answer.** `200`, `text/event-stream`, open until the client closes it. A comment line (`: keep-alive`) every
  25 seconds keeps proxies from closing a quiet stream; ignore it. Behind nginx, `X-Accel-Buffering: no` keeps it
  unbuffered.
- **Events.** Each has an `id:` (below), an `event:` and one `data:` line of JSON:

  | `event:` | `data:` | When |
  |---|---|---|
  | `ready` | `{}` | First, on a connection without `since`: its `id` is where the stream starts; keep it as the last id heard |
  | `timeline` | `{ "id": "<timeline id>", "head": "<version id>", "updated": <ms>, "deleted": false, "at": <ms> }` | (Module `video-editor`.) A timeline of the person's has a new head: made (`head` is `original`), saved (a merge and a fork too), a version made current again (`…/history/checkout`), the versions after one deleted (`…/history/{node}/after`); naming a version sends none |
  | `timeline` | the same, `"deleted": true` | It was deleted: `head` the last it was, `updated` when |
  | `edit` | `{ "key": "<key>", "head": "<version id>", "etag": "<edit etag>", "at": <ms> }` | A photo of the person's had its history written (`PUT …/assets/{key}/edit`, a merge and a fork too; `…/history/checkout`; `…/history/{node}/after`; `…/history/{node}/label`; a virtual copy made, renamed or removed): `key` is the full key the route named, `<photo key>` or `<photo key>~<copy id>` for a save to a virtual copy, `head` that entry's head after the write and `etag` its edit's, as `GET …/assets/{key}/edit` answers them. Example: `contract/server/event-edit.json` |
  | `reset` | `{ "reason": "restarted" \| "too-old" \| "unknown" }` | What came after `since` can't be told: fetch the list and any open timeline again, then go on with this stream |

  `updated` is the timeline's own `updated` (milliseconds since 1970), as `GET` and a save answer it; `at` is when
  the event was made. A device's own saves come back to it too: one whose `head` and `updated` are what it already
  holds is its own, or already seen. Compare both: an editing session's saves within three minutes amend one version
  in place (VIDEO.md, "A timeline's history"), so `head` stays and `updated` moves. For a photo, compare `head`: a
  device showing `key` at another head, with nothing unsaved, reads the edit again (`GET …/assets/{key}/edit`) and
  shows it; one with changes unsaved does nothing now and saves as it would have, since the save's three-way merge
  puts both sides together (DESIGN.md §4, "Edit history"), the answer saying `merged` or `conflict`. A device's own
  save comes back as the head its answer gave. `capabilities.events.kinds` lists the kinds this server sends
  (`["timeline", "edit"]`, or `["edit"]` without module `video-editor`); skip an `event:` you don't know.
- **Ids.** `<epoch>-<n>`: `epoch` is random at each start of the server, `n` counts up from 1 across every person's
  events (so a person's own ids have gaps). Keep the last id heard, of any event; compare ids only for equality.
- **Resuming.** Reconnect with `?since=<last id>` or the standard `Last-Event-ID: <last id>` header (an
  `EventSource` sends it by itself; the header wins over `since`). The server holds the last 1000 events of all
  persons, for a day at most, in memory: the person's events after `since` that it holds are sent first, in order,
  then the stream goes on live. Nothing missed and nothing new: nothing is sent.
- **Reset.** One `reset` event, then the stream goes on live from it (its `id` is the new place to resume from),
  where `since`:
  - is from another start of the server (`restarted`: its epoch is not this one's);
  - is past one of the person's events no longer held (`too-old`), or the stream itself fell that far behind;
  - doesn't parse, or names an event not made yet (`unknown`).

  After a reset, fetch everything again (`GET …/video/timelines`, and `GET …/video/timelines/{id}` for one open;
  `GET …/assets/{key}/edit` for a photo open with nothing unsaved).

## Module `devices`

A module like the others (MODULES.md, "How a module comes back"):
- its feature is `devices`, with an entry in `deploy/options.toml`;
- its server code is gated: `crates/api/src/devices.rs`, its routes in `module_routes`;
- its settings page lives in `web/src/lib/modules/devices/`;
- `/api/capabilities` names it, so the editor shows Settings → Devices only where it is built in.

### Pairing

1. **A code.** In the editor, Settings → Devices → *Connect a phone* (`POST /api/devices/pairings`) makes a pairing
   code: 128 random bits, used once, valid for ten minutes. Only someone who can already use the editor can make
   one: the route sits behind whatever already guards the editor (the login proxy, or the Immich sign-in).
2. **A QR code.** The editor shows the server's address and the code. The address is the one the page was loaded
   from, unless `[devices] public_url` says otherwise.
3. **A token.** The app scans the QR code and calls `POST /api/device/pair { code, name }`. The answer is
   `{ deviceId, token }`, and the token is shown to the device once. The app keeps it in the iPhone's Keychain.

**A computer** (the Send footage tool, `tonality-send`; SEND.md) pairs the same way, and as a phone it may not open the
library, and so not send footage, until its person ticks *Can open this server's photos and films* for it in Settings
→ Devices (the owner, 2026-12-27). Its code is made on the Send footage page (*From a computer's Terminal* → *Set up a
computer…*, the same `POST /api/devices/pairings`), whose answer gives `install` beside the code (with module
`video`): the line the computer's Terminal runs, `curl -fsSL <server>/api/device/send/install | sh -s -- <code>`,
which installs the tool and pairs it. The tool then says, and the page beside the line: "This computer is paired. Give
it library access in Settings → Devices on <server> …, then run tonality-send again."

### The token

- **Made:** 256 random bits (`store::random_hex(32)`), sent as `Authorization: Bearer <token>`.
- **Kept:** only its SHA-256, in the state store: kind `devices` by device id, and kind `device-tokens` by the
  token's hash, which names the device. Each device's record holds the device's id, its
  name, its person, when it was paired, when it was last used, its grants (`helper`; later `library`), and its
  uploads. A stolen state directory gives no working token.
- **Checked:** by looking up the hash of the presented token, so no comparison runs over a secret.
- **Run as its person.** Each request runs as the person who paired the device (`person::run_as`). In the core
  that is the one person, `LOCAL`. With the `immich` module it is the person who was signed in when the code was
  made, and their access rules apply unchanged.
- **Revoked:** in Settings → Devices, which lists each device with its last use, or with
  `DELETE /api/devices/{id}`. Revoking also deletes the device's uploads.

### Reaching the server

Tonalité has no sign-in of its own, and something in front of it checks who is asking (INSTALL.md, "Using it from
other devices"). A phone app can't get past a browser login. The point of device tokens is that a phone can reach
a server behind the owner's own domain without Tailscale on the phone. So:

- **Every device route is under one prefix, `/api/device/`.** The proxy keeps its login for everything else, and
  lets through only requests under this prefix that carry a bearer token. INSTALL.md will give the rule for
  Caddy, nginx, Traefik and a Cloudflare Tunnel with Access (a bypass policy for that path).
- **Tonalité checks those requests itself:** a layer on the prefix answers `401` without a valid token, before any
  handler runs. Requests under the prefix are never admitted by anything else, not by the Immich session cookie
  and not by being on loopback.
- **Over a tailnet** it is the same: `tailscale serve` in front, and the same token.

The prefix is reachable from the internet, so it gets limits of its own:
- **HTTPS only.** A request that arrived over plain HTTP, as the proxy reports it, is refused, except on loopback.
  The proxy's `X-Forwarded-Proto` and `X-Forwarded-For` count only from this machine or its private network (the
  proxy's own connection); a connection straight from anywhere else is plain HTTP and is refused.
- **Failed attempts are rate-limited:** by address, for bad tokens and bad pairing codes. Ten failures in ten
  minutes and the address waits for an hour. Logged without the token.
- **Upload limits:** a size limit per upload (`[devices] upload_limit`, 512 MB by default; a large medium-format
  RAW is under that), and a total per device (`[devices] device_limit`, 8 GB). Past it, the oldest upload goes.
- **Nothing is parsed before the token is checked.** LibRaw and the models only ever see files from paired devices.

## Helper mode's routes

Everything about a file here is keyed as the rest of the server keys it: by the original's SHA-1, the 40-hex asset
key. A photo the phone uploads is then an asset like any other. Its proxies, masks and exports are cached and
found again by content. A photo that is also in one of the server's folders shares their cache: masks made for it
in the editor are already there.

| Method | Path | Purpose |
|---|---|---|
| POST | `/api/device/pair` | A pairing code for a token (above) |
| GET | `/api/device/send/tonality-send`, `/api/device/send/install` | The Send footage tool and its installer (modules `devices` and `video`; SEND.md), this server's address written in (`[devices] public_url`, else the address asked; only a plain address). **No token**: a computer has none before it pairs, and neither file holds anything else. HTTPS and the failed-attempt limit still apply |
| GET | `/api/device/capabilities` | This server's modules, models and limits, so the app offers only what it can do; `panoramas` (`{ receive: true, finished, merge, ways }`, or `null` without module `video`) says a panorama's package is taken through `/api/device/push`, whether the phone's own merge of it is taken in place of its frames (`finished`, "Panoramas" below), whether this server merges it (`merge`: its worker's `panoramaMerge`) and the ways it can (`ways`: `["phone", "larger", "server", "cylinder"]`, "Panoramas" below; `[]` where it merges none; `contract/server/capabilities-panoramas.json`); `events` (`{ path, kinds, resume }`) names the event stream and the kinds this build sends (`kinds`: `edit` always, `timeline` with module `video-editor`); `masks` (`{ assets: true }`, or `null` without module `masks`) says the routes below give a photo's masks; `limits` (`{ upload, device, keepDays }`, bytes and days) bound the uploads; `storage` (`{ path, revision }`) names where each kind goes ("Where files go", below) and its settings' revision |
| DELETE | `/api/device/self` | Unpaired on the phone: the device is removed here too, and its token stops working |
| GET | `/api/device/storage?day=yyyy-mm-dd` | Where each kind of footage goes on this server, to show before sending ("Where files go", below); `304` to `If-None-Match` with its `ETag` |
| POST | `/api/device/assets/{key}/claim` | "I have this photo": `{ nonce, expiresIn, proved }`, a challenge, or `404` if the server doesn't have it (below) |
| POST | `/api/device/assets/{key}/claim/answer` | `{ nonce, answer }`: the challenge answered. `200` with the photo as held, `{ key, uploaded, size, expiresIn }`; `403` for a wrong answer; `409` for a challenge not open |
| PUT | `/api/device/assets/{key}?name=<file name>` | Upload the original, the body the whole file. The server checks that its SHA-1 is `key` (`422` if not, and nothing is kept); `201` with the photo as held |
| GET | `/api/device/assets/{key}/masks[?refine=1]` | The photo's masks (module `masks`), as `/api/assets/{key}/masks` gives them: `{ available, names, faces, airlight, madeBy, refined, refinable }`, made on first use |
| GET | `/api/device/assets/{key}/masks/{name}` | One mask, a greyscale PNG in the proxy's frame (the whole upright picture, before any crop), at its model's own size: scale it to the picture |
| POST | `/api/device/assets/{key}/masks/refine` | "Refine edges" (the add-on `matte-vitmatte`, where `refinable`): the subject's edge refined, the mask set as it then is |
| POST | `/api/device/exports` | Export an edit the request carries: `{ assetKey, edit, format, colorSpace, quality, longEdge }` |
| GET | `/api/device/exports/{id}/events`, `/file` | Its progress (`text/event-stream`), then the file |
| DELETE | `/api/device/assets/{key}` | Forget a photo now, without waiting for it to expire: `204`. Its upload goes unless another device holds it too |

Every route about a photo (`/api/device/assets/{key}…`, the claim aside) answers `404` for a key the device hasn't
proved, exactly as for a photo the server has never seen. Built in `crates/api/src/device_assets.rs`, except the
exports (step 3).

**Proving it has the photo.** Knowing a SHA-1 isn't owning the photo. A key can turn up in a log or a link, and
helper mode mustn't hand out masks or renders of a library photo to anyone who has its key. So a device may use a
key only after it has shown it holds the file:
- **Uploading it**, the file checked against the key.
- **Answering a claim**, if the server already has the file:
  1. The server answers a claim with a random nonce.
  2. The app sends back SHA-256(nonce ‖ file).
  3. The server computes the same over its copy.

  A match adds the key to the device's record, with no upload. The phone's second job on a photo, or its first on
  a photo the server already holds, costs no transfer.

  In full:
  1. `POST /api/device/assets/{key}/claim` → `200 { "nonce": "<64 hex>", "expiresIn": 600, "proved": false }`.
     `proved` is true when the device holds the photo already (its proof not expired): it needn't answer. `404`: the
     server has no copy (not in its folders, Immich or another device's uploads); upload it instead.
  2. The app hashes the nonce's 64 characters as text (UTF-8), then the whole file: `answer` = lowercase hex of
     SHA-256(nonce ‖ file). `POST /api/device/assets/{key}/claim/answer { "nonce": "…", "answer": "…" }`.
  3. `200 { "key": "<40 hex>", "uploaded": false, "size": 0, "expiresIn": 604800 }`: proved. `403`: the answer is
     not the server's, nothing is proved. `409`: no challenge for this photo and device is waiting for that nonce
     (spent by an earlier answer, right or wrong; older than ten minutes; another device's). A challenge is
     answered once.

  The server's copy counts whoever opened it: a device proves a photo by holding it, which is its own warrant, so
  a device's person need not be allowed that photo in the browser (with module `immich`).

**Uploads** go to the cache, under `/cache/devices/<key>.<ext>`, never into a root. They are recorded as assets with
no folder (kind `device-uploads` in the state directory, apart from the browser's `assets`): not browsable, not in
Recent, and with no sidecar, as no route of the browser's finds them. They expire 7 days after their last use
(`[devices] keep_days`; a use is a claim, an upload or a mask asked for, counted to the hour), and the sweep removes
them hourly, as the housekeeping drops old exports, and after each upload. A file is uploaded once, streamed to disk
while its SHA-1 is computed, and refused if the SHA-1 doesn't match: `PUT /api/device/assets/{key}?name=IMG_0001.DNG`,
the body the file. `name` gives its extension, which must be one the editor opens (`415` otherwise); a file past
`upload_limit` is `413`, before it is read when `Content-Length` says so. Past `device_limit`, the device's upload
used longest ago goes. An upload of a file another device sent is kept once. A claim's proof stands on the server's
copy: when the only copy was an upload that has gone, the photo is not found again until it is sent again. Revoking a
device, or `DELETE /api/device/self`, deletes the uploads no other device holds. Each proved photo is listed in the
device's record (`held`: `{ key, uploaded, size, used }`).

**The masks** are the browser's, relayed to the worker unchanged: the example the phone's tests read is
`contract/server/device-masks.json`, written by the worker's test `the_contract_s_mask_set_is_the_worker_s`
(`TONALITY_CONTRACT_WRITE=1` writes it again). `names` lists the masks this photo has something in, in the editor's
order: `subject`, `skin`, `face-skin`, `body-skin`, `hair`, `clothes`, then each person's own (`person-1`, `person-2`…,
the largest first, where the add-on `segment-sam21` is built), `depth`, `sky`; `depth` is always there, every
photo having a distance, so Lens blur and haze need nothing more than this set (the `depth` module adds the lens and
haze passes to the server's own renders, not another mask). `airlight` is the colour haze tends to, camera RGB as the
proxy holds it. `madeBy` names, by mask and in the editor's words, the model that made it, as the models answered:
`"BiRefNet HR-matting"` for a subject made by the add-on `subject-hr`, `"BiRefNet lite"` for the built-in one (which
answers when the GPU had no room for the add-on), `"BiRefNet lite, edges by ViTMatte"` once refined. `faces` is
`[{ score, bounds: [x, y, w, h], landmarks: [[x, y] × 5], person? }]`, fractions of the picture; `person` names the
mask of the person the face is (`"person-2"`), where one was made. A person seen without a face (from behind) has a
mask and no face naming it. Each person's mask is fetched as any other, `…/masks/person-2`, and is that person's alone:
where two people overlap, each pixel is the one's the model is surer of. `madeBy.person` credits the model that made
them all (`"SAM 2.1, prompted by each face"`). `available` is false where this server has no models; then `names` is
empty. Without the add-on, or where the GPU had no room for it when the masks were made, there is no `person-…` in
`names` and no `person` in `faces`.

**Exports from an edit.** A web export renders the photo's saved edit (`edit_etag`). A device's photo has no
sidecar, so its export request carries the edit itself:
- **The edit** is `EditParams` JSON, the same type, versioned as ever.
- **Rendering:** the worker renders it as it renders a saved one.
- **Fields this build can't render** fail the job and name what's missing, as an export does today. It never
  renders the edit as something it isn't.
- **The result** waits under `/api/device/exports/{id}/file` until the phone has fetched it or a day has passed.

**The edit's format.** The phone keeps its own recipe and translates it to `EditParams` and back. Its develop math is
a port of this editor's, so what the phone has maps field for field. Fields it doesn't know are carried through
untouched. The phone's renders are held to this editor's within its parity bounds (mean ΔE2000 ≤ 0.5, p99 ≤ 2), by
a case in the phone app's evidence. When the phone can't render a field an edit uses, it shows the edit as this
editor does: not at all, with a panel that names what is missing.

## Footage

*Asked by the owner on 2026-12-12: footage from Tonalité NLE's camera (LeoSavard/tonality-nle, OpenGateLab for now)
goes into a videos folder on the server. Built: `crates/api/src/footage.rs`.*

Tonalité NLE records the iPhone's open gate as the sensor's mosaic and develops it later, on the phone or on a
workstation. Its takes are large (a minute of the mosaic at 400 Mbit/s is 3 GB) and belong on the server, beside the
rest of the owner's footage, where Tonalité NLE's server reads them. This module gives them a door: the same pairing,
the same token, the same prefix and its limits.

- **Where they go:** `[devices] videos`, a folder of its own, never a photo root. A file is filed as
  `<videos>/<the day's folders>/<take>/<name>`: the day the phone says it was recorded, written by the takes' scheme
  (Settings → Storage, "Where files go" below; until one is saved, `videos_template`, a storage template as a
  root's: `{{y}}/{{y}}-{{MM}}-{{dd}}` unless set, so `2026/2026-12-12`; a library that keeps its videos as
  `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}` gets `2026/12.December/2026-12-12`, beside its own), then the take's own
  folder as the phone names it (`run-20261212-114726-camera-60-mosaic-400/take-01`, up to four segments), then the
  file (`mosaic.mov`, `mosaic.json`, `developed.mov`, …). A take's files stay together, as the phone wrote them: a
  run already filed under an earlier scheme goes on filling where it is. A template whose folders would lead outside
  the videos folder files nothing.
- **Names:** letters, digits, `.`, `_` and `-`, none starting with a dot; anything else is refused, so nothing can
  be written outside the folder.
- **Resumable:** a phone's connection comes and goes, and a take is tens of gigabytes. Each file is sent in pieces
  (64 MB suggested), each one appended where the file stands. Asked again after an interruption, even after the app
  was closed, the server answers how much it has, and the phone sends the rest. An upload left unfinished is
  removed after `keep_days`.
- **Checked:** the phone gives the whole file's SHA-256 at the start. The last piece is checked against it before
  the file is filed; a file that does not match is thrown away, never filed. Until then it waits in
  `<videos>/.incoming/`, on the same disk, so filing it is a rename.
- **Room:** a file larger than `footage_limit` (256 GB) is refused, and so is one that would leave the disk with
  less than `videos_reserve` (20 GB) free, or take the phone's footage past `videos_quota` (when set), before a
  byte is sent: `507`, saying how much is used and what the file needs.
- **The allowance** counts the phone's takes' folders whole (what the server develops there included) and what is
  arriving in `.incoming`. The takes are those footage was filed in, recorded as it is; those sent before the record
  began are found once by their `mosaic.json`. Counted at most once a minute, and again after each file is filed.
  `GET /api/devices/footage` gives it to the web (the Videos page, Settings → Devices), and capabilities to the
  phone, as `{ free, quota, used, left }` in bytes: `free` the disk's room less the reserve, `quota` 0 for none,
  `left` what can still be sent, the lesser of the two. The web's also has `quotaGb`, `setHere`, `configGb` and
  `mayChange`.
- **Set in Settings → Devices** by the server's administrator (an Immich administrator; anyone, without sign-in):
  `PUT /api/devices/footage { quotaGb }`, kept in the state directory over `[devices] videos_quota`; `quotaGb: null`
  goes back to the configuration's. It is one allowance for the server, every phone's takes together.
- **Already there:** a file filed under the same take and name with the same size is answered as done; one of
  another size is a conflict, never overwritten.
- **Pictures brought in** (an overlay's still, from the phone's Photos; the owner, 2026-12-16: filed as the imports
  are) are sent as take `imported` too: filed in the day's `imported` folder, or sent on to the person's Immich where
  footage goes there, and known by their key (`tonality_video::media::key`, as a film's) at once
  (`footage::picture`), so a timeline naming one doesn't list it as missing. A picture is told by its name
  (`footage::is_picture`): JPEG, HEIC, PNG, TIFF or WebP, or a RAW the photos open (an iPhone's ProRAW DNG, a camera's
  RAW: `tonality_raw::formats::RAW_EXTENSIONS`; docs/VIDEO.md, "Overlays").
- **Known at once:** with module `video`, a film filed (not a take's packed mosaic, nor its sidecars) joins the video
  library as it is filed, so its key (`tonality_video::media::key`) answers at once, before its folder is opened or a
  scan reaches it.

| Method | Path | Purpose |
|---|---|---|
| POST | `/api/device/footage/uploads` | `{ take, name, size, sha256, day }`: the upload's id and how much is here (`201` new, `200` resumed or done) |
| GET | `/api/device/footage/uploads/{id}` | How much is here |
| PATCH | `/api/device/footage/uploads/{id}` | A piece, at `Upload-Offset` (else `409` with where the file stands); the last one files it (`422` if its SHA-256 differs) |
| DELETE | `/api/device/footage/uploads/{id}` | Give up an upload: what arrived is removed |
| GET | `/api/device/footage/take?day=…&take=…` | The files of a take filed here, with their sizes (and its films in the person's Immich, `immich` and `key`) |
| POST | `/api/device/footage/immich/check` | `{ sha1: [...] }`: which whole files the person's Immich holds already, each `{ sha1, asset }` (footage in Immich only) |

`/api/device/capabilities` says whether this server takes footage (`footage.videos`), the largest file, the piece
size, and the room left (`footage.space`, as above), so the phone can say so before it sends. A device sees only its own uploads. The intake never opens the files: no probe, no proxy, no sidecar. What the
video module reads of a filed take afterwards (its developed film as a clip; the depth maps the phone recorded beside
it, `tonality_video::depth`) is docs/VIDEO.md's.

### Footage in Immich

*Asked by the owner on 2026-12-16: "I want the developed files to show up in my immich library and I am okay with the
imports using the same folder structure as immich so my files stay organised. The sidecar files still need to follow
and be in the right place." Opt-in; the default stays the videos folder. Their answer on the sidecars: they stay with
the take. Built: `crates/api/src/immich_footage.rs`.*

With modules `devices`, `immich` and `video`, the server's administrator can send phone videos to Immich:
`[devices] videos_in_immich = true`, or *Send phone videos to Immich* in Settings → Devices (`GET`/`PUT
/api/devices/footage/immich { on }`, kept in the state directory over the configuration; `on: null` goes back to it).
Off, nothing changes. On, for a person signed in with Immich:

- **A video brought in** from the phone's Photos or Files (sent as take `imported`, or `imported/…`) and **a film
  developed from a take** (the phone's own `developed….mov`, or one developed here) go into the person's own Immich
  library, through Immich's API under their key (`POST /api/assets`), so Immich files them by its storage template
  as it does everything sent to it, in its own library, apart from any external library it scans (the owner,
  2026-12-16: kept so, rather than filed into the external library's folders). The videos folder keeps none of them. A brought-in video keeps its name; a take's
  film is named by the take's folders (`run-20261212-114726-camera-take-01.mp4`, `…-half.mp4` for half size).
- **A take's mosaic and sidecars stay in its folder** (`mosaic.json`, `motion.csv`, `frames.csv`, the depth maps):
  nothing of Tonalité's is written inside Immich's library. Each film sent is recorded by its key, with the take it
  came from and the name it would have there, so the take still lists it (`inImmich`), a phone still names it by
  `{ day, take, file }`, and steadying still finds the take's motion.
- **The server still uses it:** it reads the film where Immich keeps it, through a root Immich reads (`[[roots]]` with
  `immich_prefix`; Immich's own library must be mounted, as for photos), asking Immich again where it is when Immich
  has moved it. It is graded, steadied, cut and rendered as any clip, by its person only: another person's key
  doesn't open it, and the clip browser lists only the folders' own films. A film Immich hasn't filed yet in a
  folder this server sees (Immich's upload folder, before its storage template moves it) is opened once it has.
- **Arriving:** the last piece is checked as any file's, then the file waits in `.incoming` while it is sent on in
  the background. The answers (`PATCH`, and `GET` of the upload, `POST` of it again) carry `immich: { state, asset,
  key, message }`, `state` `sending`, `sent` or `failed`; a failed one is tried again when asked about. The phone
  frees its copy once it is `sent`.
- **A take's develop here** writes the film in `.incoming`, not in the take (Immich's scan of the videos folder would
  take it as well), sends it, and removes it; the job's `done` has `inImmich` and `asset`. Asked again without
  `force`, a film of the take already in Immich is the answer.
- **Already in Immich:** `POST /api/device/footage/immich/check { sha1: [...] }` answers which whole files the
  person's Immich holds (`POST /api/assets/bulk-upload-check`), so a video Immich's own app backed up needn't be sent.
  Immich keys a file it reads from a folder of its own by its path, not its content, so those aren't found; and an
  upload of a file Immich has already is answered by Immich as a duplicate, never a second copy.
- Capabilities say so to the phone (`footage.inImmich`).

### Send footage from a computer

*Asked by the owner on 2026-12-17: footage brought to a laptop is sent to the server from a page it publishes, and
later from a small command-line tool on the same routes. The page is built; the tool too, on 2026-12-27 (SEND.md).*
The page, its routes and the filing rules are docs/VIDEO.md, "Send footage". A take sent from the computer is filed exactly as the
phone's own take upload files it (`footage::place`, the same day and take folders), the phone's films and pictures as
its imports, and each is then known as if the phone had sent it.

**The phone's library drive** (the phone's own Documents, as the Files app or a cable shows it), which the page
recognises at the top of what was chosen or one folder down; a file's key is its path from there:
- `Takes/run-<yyyyMMdd-HHmmss>-<name>/take-NN/`: one take. Inside: `<timestamp>.mosaic`, `mosaic.json`,
  `mosaic-frames.jsonl`, `ref/frameNNNNN.{json,bin}`, and what the camera adds (`motion.csv`, `frames.csv`,
  `stats.json`, the depth files); a `developed*.mp4` may sit beside the `.mosaic`. Sent whole as one take, `ref/`
  included, on the day the run's name says.
- `Videos/…`: films brought in or recorded as plain movies, filed as the phone's imports, by day.
- `Pictures/…`: stills placed on timelines, named by their keys, filed as the phone's pictures (`know_picture`).
- `Shots/<kind>-<stamp>/…` (`shot`, `merge`, `hdr`, `stack`): photos and merges (`merged.dng`), filed as photos
  by the editing folder's storage template.
- `Shots/pano-<stamp>/…` with a `panorama.json`: a panorama's package, kept whole and merged here ("Panoramas", below).
- `Exports/…`: films the phone rendered, offered unticked ("Exports from the phone"), filed as a camera's clips.

**The device's routes** (mounted 2026-12-22, for the phone's panoramas; the tool's since 2026-12-27):

| Method | Path | The browser's |
|---|---|---|
| POST | `/api/device/push/plan` | `/api/push/plan`: `{ files: [{ path, size, modified, day? }], panoramaMerge? }` → `{ plan, files, counts, bytes, space, piece }` |
| POST | `/api/device/push/uploads` | `/api/push/uploads`: `{ plan, path, sha256?, panoramaMerge? }` → `{ id, offset, size, done, piece }` |
| GET, PATCH, DELETE | `/api/device/push/uploads/{id}` | `/api/push/uploads/{id}`: where it stands; a piece at `Upload-Offset`; given up |

The guard: the device's token (`401` without one, or with one no device holds), then the `library` grant (`403`
without it, with the same sentence as every route under `/api/device/library/`; the owner, 2026-12-22, since they file
photos into the library). The handlers are the browser's (`crate::push`), the JSON exactly docs/VIDEO.md's, "Send
footage": a camera's card planned through the device's route is the browser's plan of it, file for file
(`contract::the_tools_plan_is_the_browsers`, `contract/server/push-plan-card.json`). A device's uploads and plans are
its own (`device:<id>`): a plan made in the browser isn't the device's to send from.

**The tool** (SEND.md). The owner's script it replaces listed the removable media mounted on the laptop, let them
choose several by number, and sent them, with a dry run that printed where each file would go. `tonality-send` does
the same through these routes: it pairs as above (a code from the Send footage page or Settings → Devices, then library
access given there by hand; until then, the push routes' `403` and its sentence are said as the step to take), lists each folder's files into `POST
/api/device/push/plan` and shows the answer (its dry run, `--dry-run`), then sends each file with its SHA-256 (every
file, the owner's choice of 2026-12-27; `--no-verify` skips it) through `/api/device/push/uploads`, under this prefix and its layer, as the page
does under `/api/push/`.

### Where files go

*Asked by the owner on 2026-12-26: "There should be a configuration page in the server settings where a user
configures their destination folder and storage scheme. This gets stored as a config field for the phone to refer to.
Different servers will have different storage configurations, and the clients must respect them." Their answers the
same day: a folder and a scheme for each kind, each starting from what the server did before; a change applies to new
arrivals only; the phone shows where each kind will land before it sends, and filing stays the server's ("tasks for
the server to handle"); with sign-in only Immich's administrator changes them, everyone signed in and every paired
device reads them. Built: `crates/api/src/storage.rs`, Settings → Storage (docs/UI.md, "Storage"), docs/VIDEO.md,
"Storage settings".*

Each kind of footage sent here has a **folder** (one of this server's that takes that kind, by the name the server
gives it: a photo folder's `[[roots]] name`, *Videos* for `[devices] videos`; never a path on the server), a
**scheme** (the folders made under it from the day, a storage template as Immich writes one), and the language its
months' names are written in. The kinds:

| `kind` | What | Where it may go | The configuration's, before anything is saved |
|---|---|---|---|
| `photos` | A photo sent from a computer or uploaded from the browser; a panorama's merged DNG | any photo folder (with Send footage; the editing folder alone without it) | `[push] photos`, else the editing folder, by that root's `template` |
| `clips` | A camera's clip sent from a computer, under its own name | the videos folder | `[devices] videos_template` |
| `takes` | One of the phone's takes: the day's folders, then the take's own (`run-…/take-NN/`) | the videos folder | `[devices] videos_template` |
| `imports` | The phone's films and pictures (`imported`, its library's `Videos/` and `Pictures/`): the day's folders, then `imported/` | the videos folder, or the person's Immich ("Footage in Immich") | `[devices] videos_template` |

`GET /api/device/storage`, by the device's token, read only, answers where each goes **on this server**, with an
example for a day (`?day=yyyy-mm-dd`, today by the server's clock where absent):

```json
{
  "revision": 3,
  "day": "2026-12-26",
  "kinds": [
    { "kind": "photos", "label": "Photos", "folder": "Library",
      "template": "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}", "monthLocale": "en",
      "path": "2026/12.December/2026-12-26/IMG_0001.DNG",
      "example": "Library › 2026/12.December/2026-12-26/IMG_0001.DNG", "immich": false },
    { "kind": "clips", "label": "A camera's clips", "folder": "Videos", "template": "{{y}}/{{filename}}",
      "monthLocale": "en", "path": "2026/C0001.MP4", "example": "Videos › 2026/C0001.MP4", "immich": false },
    { "kind": "takes", "label": "The phone's takes", "folder": "Videos",
      "template": "{{y}}/{{y}}-{{MM}}-{{dd}}/{{filename}}", "monthLocale": "en",
      "path": "2026/2026-12-26/run-20261226-101500-camera/take-01/mosaic.mov",
      "example": "Videos › 2026/2026-12-26/run-20261226-101500-camera/take-01/mosaic.mov", "immich": false },
    { "kind": "imports", "label": "The phone's films and pictures", "folder": "Your Immich library",
      "template": null, "monthLocale": null, "path": null,
      "example": "Your Immich library, filed by Immich's storage template", "immich": true }
  ]
}
```

- **`kinds`**, in that order, only those this server takes now: a kind missing has nowhere to go here (no videos
  folder, no photo folder), and the phone sends none of it. `label` is how both sides name the kind (docs/UI.md,
  "Storage").
- **`folder`**, **`path`** and **`example`** are what the phone shows, as they are: `path` inside the folder, ending
  in a file such a kind sends (`IMG_0001.DNG`, `C0001.MP4`, a take's `mosaic.mov` under its run and take, an
  import's `IMG_0002.MOV` under `imported/`), and `example` the two joined by ` › `. The phone never renders a
  template: `template` and `monthLocale` are there to show the scheme by name, never to file by.
- **`immich`**: Immich decides where it goes. Either the folder is one Immich files itself (its internal library,
  `moves_files`: `template` is Immich's, as the configuration writes it, and can't be changed here), or the phone's
  films and pictures go to the person's Immich ("Footage in Immich"): `folder` is *Your Immich library*, and
  `template`, `monthLocale` and `path` are `null`. A take's developed film goes to Immich too where footage does; its
  take's other files stay in the take's folder, as `takes` says.
- **`revision`** counts the saves (0: nothing saved; the configuration's in force). `/api/device/capabilities` gives
  it too (`storage: { path, revision }`), so a phone reading capabilities knows when to ask again. The answer's
  `ETag` is its own content's: sent back in `If-None-Match`, an answer unchanged is `304` with no body (and
  `Cache-Control: no-cache`, so each read asks). The examples are for a day, so the answer changes from one day to
  the next.
- **When to read it:** once paired, and before each send (the takes, the imports, a folder through
  `/api/device/push`), then show where each kind of what is about to go will land.
- **What it is not:** the phone files nothing by it. Every route that takes footage (`/api/device/footage`,
  `/api/device/push`) decides the path itself, by the settings in force when the file arrives, and answers it
  (`path`, a plan's `dest` and `folder`). A change applies to what arrives next: nothing filed moves, a take begun
  before goes on filling its own folder (and is found there, by `{ day, take }`), and a file of the phone's imports
  sent again is known where it was filed. Panoramas' packages stay in this server's own storage, never set here.

Set on the web (Settings → Storage; `GET`/`PUT /api/settings/storage`, docs/VIDEO.md, "Storage settings"), by the
server's administrator (an Immich administrator; anyone, without sign-in); a device never sets them.

### Panoramas

*The owner, 2026-12-22: a panorama the phone captures is received whole, kept outside Immich's scan, merged here on
arrival unless asked to wait, and the server's merge is the master the phone edits.* Modules `devices` and `video`
(filing the merge: `intake`); `crates/api/src/panoramas.rs`, `crates/worker/src/panorama.rs`.

**Sending one.** The phone sends a package (`pano-<stamp>/`: `panorama.json`, `motion.csv`, a DNG per direction,
the bursts' kept frames) through Send footage's device routes, above: one plan listing every file, each `path` with
at least one folder above the package (`Shots/pano-20261220-101010/panorama.json`: the first folder stands for what was
chosen, and a package that is the first folder itself is refused), then each file's upload in pieces. Each file of it is
`kind: "panorama"`, `to: "panoramas"`, `package`, `merge`. `panoramaMerge` (`"arrival"`, the default, or `"later"`)
goes in the plan's body, or in an upload's to override it; the package keeps the choice its first file came with. The
last piece of each file answers `panorama`, the package as it then stands.

**The phone's own merge in place of the frames** (the owner, 2026-12-24: "I would send the finished panorama and its
seam map instead of the original files"; `capabilities.panoramas.finished`). A phone that merged the package sends
three files of its folder: `merged_<package>.dng`, the picture it made; `merge.json`, what its merge decided, the
seams between the frames included; and `panorama.json`, last, which says how each frame was taken and the noise each
burst's merge measured. That picture is the package's first merge: filed as it is, by the same name and on the same
day as one made here, nothing merged and the worker not asked. The package then says `finished: true`, and in `unsent`
the files a merge here would need: until they come (in another plan, the same way, at any time) no further way is
offered, and asking for one answers `409`. A package that has both the picture and the frames is filed the same way,
with every way on offer. **A burst's kept frames are not needed**: each direction's own DNG was merged from them, so a
package is whole without them, and only a plan that lists them has them waited for; the server's own merge merges a
burst again only where all of its frames are here. A server without `finished` in its capabilities waits for every
file the record names: send it those.

**The record goes last.** A package is whole once every file its `panorama.json` names is here, and what the phone's
merge decided (`merge.json`, which the record does not name) is not one of them: sent after the last frame, it would
arrive at a package already merging, by the phone's method deciding for itself instead of drawing what the phone
decided. So whoever sends a package sends `panorama.json` after everything else in its folder (the browser's page
does: `Send.svelte`, `isRecord`); until the record is here the package is `receiving`, `missing: ["panorama.json"]`.
The server also waits on its own: the plan leaves what it announced for a package in its folder (`.announced`,
never listed or served), and a merge on arrival starts only once every file of it is here, `merge.json` included,
whatever the order they came in. A merge asked for by hand needs only what the record names.

**Where it is.** `<[server] state_dir>/panoramas/<package>/`, the files under their own names, with `.tonality.json`,
where it stands. Not in the photo folder nor the videos folder: Immich scans both. A file there of the same name and
size is `here` when sent again; one of another size is refused, never replaced; a package of that name sent by
someone else (another person) is refused.

**Its states.** `receiving` (`missing` the files not here yet; `["panorama.json"]` until it is) → `ready`
(every file its first merge needs is here: the phone's own merge, or the record's files) → `queued` → `merging` (`progress`, `stage`) → `merged` (`result: { path,
key }`), or `failed` (`error`) or `cancelled`, both of which can be merged again. On arrival, `ready` goes straight on
to `queued`. A merge under way when the server stopped reads `failed` ("The merge stopped when this server did: start
it again.").

**The merge.** One DNG, filed in the photo folder by its storage template on the package's day (its name's, else its
record's), as `merged_<package>.dng`, the name the phone gives its own merge. Its `key` is the photo's: the phone opens
it in library mode by `/api/device/library/assets/{key}/original` and edits it as the master (its edit kept by
`…/assets/{key}/edit`). The package itself stays, its files served back by `…/panoramas/{id}/files/{name}`. Where
`capabilities.panoramas.merge` is false (a worker without a GPU) a merge fails with a sentence; the package is kept,
`failed`, and merged when asked once it can be.

**Three ways** (the owner, 2026-12-23: "Offer a choice to the user after they received their render from the server to
either have the same, but higher resolution, or the server's better render, at the cost of compute that not everyone
can afford"; `tonality_merge::ways`, docs/research/multi-frame-and-denoise.md, "Three ways"). The merge above is the
first, `phone`: the picture the phone made (drawn as its `merge.json` decided), or, where the phone merged nothing,
the one its method makes here. Once it is filed, two more can be asked for, each **another photo beside the first**,
never in its place: `merged_<package>_larger.dng` and `merged_<package>_server.dng`, each with its own `key`.

- `larger`: what the phone decided, drawn at the frames' own scale. The phone writes 150 million pixels at most, so
  a large panorama's picture is smaller than its frames; this is the same picture with every pixel the frames
  have, up to 600 million pixels and 65,535 a side (what its file holds; Tonalité's editor shows and exports a
  picture of any size at its own pixels), or as large as the worker's free memory allows where that is less.
  Offered only where the phone decided and the picture can be larger by a fiftieth or more.
- `server`: this server's own merge of the same frames (its own matching, its seams cut around what moved between
  frames and blended in bands, in the camera's own colour; all of its picture kept, its file saying where it is
  whole, as the phone's merge does, so `info.userCrop` comes with it and it opens cropped). **Flat, its straight lines
  straight, wherever the phone's merge is** (the owner, 2026-12-23: "I much prefer flat", and "I did choose flat
  as the default"): while no frame reaches further than 55° from the picture's middle, across and up, also past
  100° across, where its solve by itself lays a capture on a cylinder. Wider than that it is a cylinder, which
  keeps verticals straight and bows the other lines toward the picture's edges. A flat picture grows with the
  tangent of its angle: on a capture about 100° across, 22,464 × 11,736 with 24.5 GB held and a file of 581 MB.
  Another picture, not the phone's made finer: the frames are matched and placed again, so its
  framing and its seams are its own, and it takes two to four times the memory and the time. Its step under way
  reads `Developing`, `Solving`, `Cutting seams`, `Blending`, `Finishing`, `Writing`. It can also be asked for
  where the first merge failed.
- `cylinder`, a fourth (the owner, 2026-12-23, of a wide capture drawn both ways: "I much prefer flat, but the
  memory budget is quite significant. I would once again give the option to the user. Keep straight lines, more
  memory, more storage."): the server's own merge on a cylinder where `server` draws it flat, filed as
  `merged_<package>_cylinder.dng`. It takes less memory and is a smaller file, and lines other than verticals
  bow: on that capture, 17,912 × 11,192 with 15.1 GB held and a file of 460 MB. Offered only where it would be
  another picture than `server`: where the phone decided a flat picture 90° or more across or up (this server's
  solve takes a cylinder by itself from 100°). Where the solve then finds the capture narrow enough to be flat
  by itself, it ends `failed` with "This server's own merge of it is flat without being asked, its view narrow
  enough: on a cylinder it would save nothing." and writes nothing.

Shown, the server's own comes before the larger, and `cylinder` right after the server's own (the owner,
2026-12-23: of those that can be asked for, the server's own is the better picture): the page and the phone order
what they show; the answers below list `larger` first, as before, and `cylinder` last.

A single package's answer (`GET …/panoramas/{id}`, and what `PUT`, `POST …/merge` and `DELETE …/merge` answer) says
them in `ways`, with `memoryFree`, the worker's free memory in bytes where it says. Each entry is `{ way, state }`
and what goes with the state: `offered` (it can be asked for now) with `width`, `height` and `times` (how many times
the phone's picture) where they are known before merging, `needs` (the memory it takes at its most, bytes, an
estimate with a sixth added) and `fits` (whether that is free now); `queued` or `merging` with `progress` and `stage`;
`merged` with `result: { path, key }`, `width`, `height`; `failed` with `error`, and `cancelled`, both on offer again
with `needs` and `fits`. The list (`GET …/panoramas`) asks the worker nothing: its `ways` are those asked for so far.
The package's own `state`, `progress`, `stage`, `error` and `result` stay the first merge's, as before there were
ways; `made` is that picture's `{ width, height, method }`.

Asking: `POST …/panoramas/{id}/merge` with `{ "way": "larger" }`, `{ "way": "server" }` or `{ "way": "cylinder" }`
(no body, `{}` or `{ "way": "phone" }` is the first merge, as before): `202` and the package, the way `queued`. `409`
with a sentence before the first merge is filed, while it is merging or merged that way, or when there is nothing
larger to make, or no cylinder to make (the way is not among those offered); `422` for
a way this server does not know; `503` when its worker does not answer. The `larger` way and the server's own are
offered, and made, as large as the memory free allows where their frames' own size needs more, so the `width` and
`height` offered can change with what is free. Nothing is refused for `fits: false`: the estimate runs high, and
the merge itself asks again, of the picture it will really make, before it holds any of it; one that has no room
even for a picture of a million pixels ends `failed` with a sentence ("This server's own merge of it needs about
18 GB of memory for a picture of 20864 × 12160; 1 GB is free.") and nothing written. `DELETE …/merge?way=larger` gives one way's merge up; without `way`,
every merge of the package under way.

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/device/library/panoramas` | `{ panoramas: [package] }`, newest name first: the device's own and its person's |
| GET | `/api/device/library/panoramas/{id}` | One package; `404` for one not theirs |
| PUT | `/api/device/library/panoramas/{id}` | `{ merge: "arrival" \| "later" }`: the package; to `arrival` while `ready`, merged now |
| POST | `/api/device/library/panoramas/{id}/merge` | `{ way? }` (`phone`, the default: the first merge; `larger`, `server`, `cylinder`: another photo beside it, "Three ways" above): `202`, the package, that way `queued`; `409` with a sentence while files are still to come, or merging, or merged that way, or before the first merge is filed; `422` a record that doesn't read, or a way not known |
| DELETE | `/api/device/library/panoramas/{id}/merge` | `?way=` one way's merge, else every one under way: the package, `cancelled`; `409` when nothing is merging |
| GET | `/api/device/library/panoramas/{id}/files/{name}` | A file of it, with one range (`206`, `416`), `ETag` its size and time |

A package (`contract/server/panorama.json`):

```json
{ "id": "pano-20261220-101010", "owner": "device:<id>", "merge": "arrival", "state": "merged", "day": "2026-12-20",
  "missing": [], "files": [{ "name": "001-main.dng", "size": 41943040 }, …], "progress": 1.0,
  "result": { "path": "2026/12.December/2026-12-20/merged_pano-20261220-101010.dng", "key": "<sha-1>" } }
```

`stage` (what the merge is doing) and `error` (a sentence) appear while they mean something; `result` once merged
(`key` `null`, with `error`, where the DNG was filed but this server couldn't read it).

A package the phone merged has `"finished": true`, and `"unsent": ["motion.csv", "001-main.dng", …]` until its frames
are sent too (`contract/server/panorama-finished.json`).

The same package once its first merge is filed, the larger made, and this server's own and the same on a
cylinder on offer, the first needing more memory than is free (`contract/server/panorama-ways.json`):

```json
{ "id": "pano-20261220-161616", "state": "merged", "progress": 1.0, "memoryFree": 8000000000,
  "made": { "width": 4000, "height": 2000, "method": "Tonalité stitch 1" },
  "result": { "path": "2026/2026-12-20/merged_pano-20261220-161616.dng", "key": "<sha-1>" },
  "ways": [
    { "way": "phone", "state": "merged", "width": 4000, "height": 2000,
      "result": { "path": "2026/2026-12-20/merged_pano-20261220-161616.dng", "key": "<sha-1>" } },
    { "way": "larger", "state": "merged", "width": 6000, "height": 3000,
      "result": { "path": "2026/2026-12-20/merged_pano-20261220-161616_larger.dng", "key": "<another>" } },
    { "way": "server", "state": "offered", "needs": 12000000000, "fits": false },
    { "way": "cylinder", "state": "offered", "needs": 7000000000, "fits": true }
  ], … }
```

## On the phone

- **Settings → Your server.** Scan the code. Set *Wi-Fi only* (on by default) and what may be sent. See the
  server's state.
- **What it offers.** The app offers a server feature only when `/api/device/capabilities` lists it ("Sky, from your
  server"). Offline is normal, and nothing waits on the server.
- **Background transfers.** Uploads and downloads use a background `URLSession`, so they go on while the app is
  suspended. A local notification says when a result is back.
- **No push.** The server sends no push notifications: Apple's push service needs the app's own key, and this server
  won't hold it.

## Order

1. **The module:** pairing, tokens, the prefix and its layer, Settings → Devices, and the proxy rules in INSTALL.md.
   Built (`crates/api/src/devices.rs`, `web/src/lib/modules/devices/`, `devices-smoke.mjs`).
   - **Footage** into the videos folder, for Tonalité NLE's camera ("Footage", above). Built
     (`crates/api/src/footage.rs`).
   - **Video work** on a take filed here: the take's mosaic developed beside it, a clip rendered through the phone's
     edit, each a job polled, the film by ranges. Built with module `video` (VIDEO.md, "Running the phone's compute
     here" and "A take's develop"); steadying and timelines follow there.
2. **Masks:** claims, uploads and masks. Built (`crates/api/src/device_assets.rs`; the owner, 2026-12-18: the phone
   always runs its own vision first, and asks for the server's mattes only when paired).
3. **Exports:** exports from an edit, then batches.
4. **Library mode:** a grant of its own. Built (`devices::LIBRARY`, `device_library` in `crates/api/src/lib.rs`).
5. **Merges**, once the editor has them.

## Tests

- **The layer.** No token, a bad token, a revoked token, and a token for another person: each is refused. A
  request under the prefix is never admitted by the session cookie. Failed attempts are rate-limited. The Send
  footage tool's two files are served without a token, over HTTPS only, and nothing beside them
  (`the_tools_files_need_no_token`).
- **Send footage from a device.** The push routes are `401` without a token, `403` without the library, accepted with
  both (`pushing_is_the_librarys`); a computer pairs as a phone does, without the library until it is given
  (`a_computer_pairs_as_a_phone_does`); the device's plan is the browser's (`the_tools_plan_is_the_browsers`);
  the tool itself against a server (`send-cli-smoke.mjs`, SEND.md).
- **Pairing.** A code works once, then expires. Only the hash is stored.
- **Claims and uploads** (`device_assets.rs`'s tests). A key the device hasn't proved is `404` on every route. A
  wrong nonce answer proves nothing. An upload whose SHA-1 differs is refused and leaves nothing behind. Uploads
  expire and stay within the limits.
- **Originals and mosaics** (`originals.rs`'s tests). Both are `403` without the grant and `404` for a photo the
  server doesn't know. The original is served whole and by ranges (`206`, `416`, `If-Range`, `304`), never compressed
  again. A NEF's mosaic says its size and LibRaw's numbers; its samples inflate (as zlib, and as raw DEFLATE past the
  header) to exactly LibRaw's; the second request comes from the cache; what no one read for `keep_days` goes. A
  file LibRaw refuses, and a JPEG XL DNG, are `422` with a sentence.
- **Exports from an edit** match an export of the same edit saved as a sidecar, pixel for pixel.
- **Footage.** Pieces resume where the file stands, a piece at the wrong offset is refused with that offset, the last
  piece files the file by day and take, a file whose SHA-256 differs is thrown away, a name that would leave the
  folder is refused, a filed file is answered as done (`devices.rs`'s test `footage_arrives_in_pieces_…`).
- **A smoke script** (`devices-smoke.mjs`) pairs a device, uploads a RAW, claims it, fetches its masks and its sky
  mask (its depth where it has no sky), forgets it, and revokes the device. The export joins it with step 3.
