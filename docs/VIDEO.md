# Video

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

*Planned 2026-12-13 at the owner's word. It revises [ONE-SERVER.md](ONE-SERVER.md)'s three parts and sets the order
of the work. The phone's side is tonalite-ios's docs/PORT.md and docs/VIDEO-EDITOR.md.*

The owner (2026-12-13): video is "a core set of components that are required to demosaic the footage, edit the audio
levels, angle (rotation), length and colour grade a movie, whilst any additional parts need a module, the non-linear
editor for example". The editor "will be able to apply colour grading and any available effect (except the ones
enabled by the ML module) to movies". Whatever the phone does, the server does the same or more, and any compute the
phone does can be sent to the server.

## The modules

| Module | Feature | What it holds | Needs |
|---|---|---|---|
| **Video** | `video` | The core of video. Footage: the videos folder (`[devices] videos`) and footage roots, read only (a take's develop is the one film written, beside its mosaic), probed and keyed. **Developing a take**: a phone's `.mosaic` demosaiced on the GPU into a film (`tonality-capture`). **A clip's own edit**: its length (in and out), its angle (quarter turns, and the grade's straighten and crop), its sound (level, mute) and its grade, which is the photo editor's develop with every effect a photo has except the ML module's. **A clip rendered** into a movie, HLG, with its sound. The Videos page and a clip's page; the phone's routes for all of it. | ffmpeg, run as a separate program |
| **Timelines** | `video-editor` | The non-linear editor: timelines (Tonalité NLE's storyline and its project JSON, which the phone already reads and writes), a timeline's export, the timeline page. | `video` |
| **Steadying** | `video-steady` | A clip steadied: by the phone's motion where a take carries it (`motion.csv`, `frames.csv`), else by the picture. The analysis and the warp. | `video` |
| **Advanced formats** | `video-formats` | What carries its own consequences: HEVC encoding on the GPU (patent pools), Apple Log and Apple Log 2 ("Formats"); ProRes RAW through the clean-room decoder, later. | `video` |

`full` lists all four. The phone app's video editor is the same split: what the phone does with one clip is the
core; timelines and steadying are modules here because a server can do without them.

**Not in a video grade: the ML module's effects.** A grade is an `EditParams`. Fields that need module `masks` or
`depth` (`tonality_color::needs`) are not rendered on a movie. As MODULES.md asks of any edit a build can't render, the
clip isn't rendered as something it isn't: the render is refused, naming the effect, until the grade does without it.
A take recorded with depth carries what `depth` needs (`tonality_video::depth` reads it), but the refine and the
effects run on a photo today; until a worker step runs them on each frame, the refusal stands for a take too.

**What changes from ONE-SERVER.md.** The camera part (`video-camera`) is folded into `video`: developing a take is
demosaicing footage, which the owner puts in the core. The editor part becomes `video` (one clip) and `video-editor`
(timelines). Steadying is new. The advanced formats stay as planned. HEVC *decoding* stays in every video build, since
the iPhone records HEVC (the owner, 2026-12-12).

## What the phone does, and the server

From tonalite-ios's PORT.md ("The phone's own", "To bring to the web editor and the server") and VIDEO-EDITOR.md.

| The phone | Where | The server | Module |
|---|---|---|---|
| Develop a take: `.mosaic` → `developed.mov`, at full or half size | Capture's `MosaicDevelop` | Built (step 4): `tonality-capture`, from tonality-nle's `nle-develop` with its history, which runs the phone's own WGSL on wgpu, the full size through the engine's demosaic; a worker job writing `developed.mp4` beside the mosaic; Develop on the Videos page and `POST /api/device/video/takes/develop` ("A take's develop") | `video` |
| Takes: where each is, Send, Free up space once the server has checked a take | `TakesView`, Server's `FootageQueue` | Built (#38, #41): the videos folder, resumable uploads. Takes listed on the Videos page | `video` |
| A clip's grade: its settings, made on a frame opened in the photo editor, the frame thrown away; a timeline's piece keeps its own (P-85) | `ClipEditor`, `Export/VideoGrade.swift` | The same ("A clip's grade"): the frame under the playhead opened at the grade as it stands, its edit kept back as the clip's or the piece's `grade`; every frame through the same develop as an exported photo | `video` |
| Sound: level −40…+12 dB, mute | `ClipEdit` | The same, rendered by ffmpeg's `volume` | `video` |
| — (a storyline item's in and out) | `Project` | A clip's own in and out, and the timeline's | `video` |
| — (a take's rotation, as recorded) | `MosaicLayout.rotation` | Quarter turns of a clip, and the grade's straighten | `video` |
| HDR: developed for an HLG screen's headroom (1000 cd/m² over 203) | `Develop.swift`, `Tone.swift` | The develop's headroom ported (one uniform; at 1, every photo is as before) | `video` |
| Timelines: the storyline, Set in and out, Earlier, Later, Remove, Export | `VideoEditor`, `StorylineComposition` | tonality-nle's `crates/nle` (projects, the storyline's export), each clip through its own edit | `video-editor` |
| A take's develop and an export in HEVC, as AVFoundation writes them; Apple Log and Apple Log 2 footage | Capture's `MosaicDevelop`, `Export/VideoExport.swift` | Built (step 8, "Formats"): HEVC 10-bit on the GPU (NVENC or VA-API) for every render, timeline and develop, beside AV1; both log curves read, Apple Wide Gamut taken to Rec. 2020 | `video-formats` |
| Steadying by the phone's motion; by the picture | `Cut/MotionSteadying.swift`, `Export/SteadyAnalysis.swift` | Built (step 7, "Steadying"): the motion's homographies ported step for step; the picture's shifts by phase correlation (on the CPU, to a share of a pixel, where Vision finds whole ones); applied by the warp pass | `video-steady` |
| Home in two zones, Photos and Videos | `HomeView`, `PhotosPage`, `VideosPage` | The same: Home names the two, each its page; without `video`, Home is the Photos page as today | `video` |
| Depth beside a take: the LiDAR's maps as the take records, with their times and the scanner's calibration (`depth.json`, `depth.jsonl`, `depth.bin`) | Capture's `DepthLog`, `DepthPass` | Sent with the take's other sidecars (#41). Read here by `tonality_video::depth`, which also makes of a map's metres the nearness module `depth` takes. Not in a take's grade yet: each frame's map has to be brought onto the frame and refined against it (`client/depth_refine.wgsl`, as a photo's is), a worker step still to build | `video` |
| Photo mode's DNG with depth; merges and the guided panorama (Stitch) | `PhotoCamera`, `Still`, `Stitch` | Not yet: photos, not video. Written down for the photo side (tonalite-ios's server document) | — |

## Running the phone's compute here

The phone keeps its token and its one address (DEVICES.md). Every video route it calls is under `/api/device/video/`,
so the proxy rule already lets it through and the `devices` layer checks it. A job is answered with its id at once;
its progress is a `GET` the phone polls; its result is a file the phone downloads with ranges.

| Method | Path | Purpose | Built |
|---|---|---|---|
| GET | `/api/device/video/clips?day=…&take=…` | The films of a take filed here as clips: each a `Clip` (`key`, `duration`, `size`, `colour`, …) with `file`, its name in the take. A take's packed mosaic is left out | Step 5 |
| POST | `/api/device/video/clips/render` | `{ day, take, file } \| { key }`, with `edit`: the clip rendered through it. `202` with `{ jobId, file }` | Step 5 |
| GET | `/api/device/video/jobs/{id}` | A job: `state` (`queued`, `running`, `done`, `failed`); while it runs `stage` and `done` (0…1); then `file`, `bytes`, `width`, `height`, or `error`; a take's develop adds `key`, the clip it made | Step 5 |
| GET | `/api/device/video/jobs/{id}/file` | The result, with ranges, as an attachment: a rendered clip or a developed take; later an exported timeline | Step 5 |
| POST | `/api/device/video/takes/develop` | `{ day, take, size: "full" \| "half", force }`: a take filed here developed beside its mosaic. `202` with `{ jobId, file }`; `409` while it is being developed, or where its folder can't be written | Step 4 |
| POST | `/api/device/video/clips/steady` | `{ day, take, file } \| { key }`: the clip's steadying measured here (`video-steady`), by the take's motion where its files were sent with it, else by the picture. `202` with `{ jobId }`; done, the job's poll has `steady`, as the phone keeps it (`Steadying`), for the phone to keep in its edit and send back with a render | Step 7 |
| POST | `/api/device/video/timelines/export` | `{ project, edits }`: the phone's project as it keeps it (its items' grades `EditParams`), and each clip's edit by key, read as a render's (a `steady` refused without `video-steady`): the timeline exported (`video-editor`). `202` with `{ jobId, file }`, polled and fetched as a render's | Step 6 |

The edit a render takes is the server's `ClipEdit`, camelCase: `inS`, `outS` (seconds, `null` for the end), `turns`
(quarter turns clockwise, 0…3, on top of those that stand the clip upright: 0 is the clip as a player shows it),
`volumeDb` (−40…+12), `muted`, and `grade`, an `EditParams` as a photo's sidecar holds
it (`null`, or an identity grade, for the footage as it came: "A clip's grade"), and `steady`, the phone's `Steadying`
as it keeps it (`null`: as it was shot). A field left out is the identity. The phone converts its `ClipEdit` and
`EditRecipe` into it, field by field, as it does for an export. A still is the server's: the phone sends its grade.
A part of the phone's edit this server can't render yet is refused (`422`, naming the module that would), never left
out: a `steady` on a server without `video-steady` is the one there is.

Two copies of one film (a take filed by the phone, copied into a `[video]` folder) are one clip, found by its content,
so a take's file always names it. A render with a grade that needs the ML modules (a model's mask, depth or haze)
fails, its error naming what it needs. The phone's video routes need both modules, `devices` and `video`; built with
only `devices`, `capabilities` says `"video": null`.

**Films alone.** A server needs a photo folder or a folder of footage, not both: `serve` starts with `[video] folders`
or `[devices] videos` and no `[[roots]]`, and the installer takes none for the photo folders where the `video` module
is in (then a folder of films, or the phone's videos folder). `GET /api/capabilities` says `photos: false`, and Home's
Photos zone says the server has none and opens nothing; a clip's stills are still kept and graded (their root is
the server's own).

`GET /api/device/capabilities` gains `video`: `{ render, develop, steady, timelines, formats, codecs, transform,
overlays, titles }`, each `true` only
where this server has it (`render` and `develop`, `timelines` with `video-editor`, `steady` with `video-steady`,
`formats` with `video-formats`), and `codecs`, what a film can be encoded as here (`["av1"]`, or `["av1", "hevc"]` where
the GPU encodes HEVC), `transform` (with `video-editor`: a timeline's export places each picture by its item's
`transform` and the timeline's `fill`, "Placing a picture") and `overlays` (with `video-editor`: it lays a timeline's
overlays over its storyline as the phone does, "Overlays") and `titles` (with `video-editor`: it draws a timeline's
titles, "Overlays"), so the phone offers the server where it can do the work. A grade sent by the
phone is its `EditRecipe` (the same slider units as `EditParams`, which it was ported from), converted field by field;
a field the server can't render refuses the job, as above. `web/scripts/video-device-smoke.mjs` pairs a phone and
goes through it all (dev/release-check, profile `video`).

## The pipeline of a frame

ffmpeg decodes the clip to 16-bit RGBA in its own transfer and primaries (`rgba64le`, the frame's matrix and range
undone by ffmpeg's `scale` with both named, never guessed; `-noautorotate`, the clip's quarter turns by `transpose`: those that stand it upright and then its edit's;
a constant frame rate at the clip's own).

**Its angle.** A film is stood upright by its rotation flag (its display matrix), as every player does: a phone held
upright stores its picture on its side and says so, and so does a take developed here. A clip's `upright` (quarter
turns clockwise, as the API lists it) is the flag's, worked out each time the clip is read; its edit's `turns` are on
top of them, and the worker is given both together (`ClipEdit::of_stored`). One flag isn't trusted: Blackmagic
Camera's ProRes RAW carries one that doesn't match its picture, which is stood as stored. The preview is the stored
picture, turned on the page the same way. On the GPU, a WGSL pass takes it to the working space (linear Rec. 2020, 1 the reference white:
203 cd/m² for HLG and PQ as ITU-R BT.2408 places it, SDR white for BT.709); the develop runs as on an exported photo,
with the grade's `EditParams` and the headroom of the output (1000 / 203 for HLG); a WGSL pass encodes HLG (BT.2100)
back to 16-bit; ffmpeg encodes it with its colour tags and the sound. One frame at a time goes up and comes down: the
worker owns the GPU, and a video job yields to an open photo between frames.

Encoders: AV1 (SVT-AV1, BSD) 10-bit in MP4 in every video build; HEVC 10-bit on the GPU (NVENC, VA-API) in a
QuickTime movie with `video-formats` ("Formats"). The sound: AAC, ffmpeg's own.

## A take's develop

A take the phone sent is a folder of the videos folder (`[devices] videos`, filed by day and take, FOOTAGE in
DEVICES.md) with its packed mosaic, `mosaic.json` (which names the mosaic, `movie`: a `.mosaic` file, so Immich, which
may scan the folder, leaves it alone) and `mosaic-frames.jsonl`. The worker develops it with `tonality-capture`
(`crates/capture`, from tonality-nle's `nle-develop`, its history kept; its shaders in `crates/capture-shaders`, the
phone's own WGSL) beside the mosaic, into `developed.mp4` at full size or `developed-half.mp4` at half: 10-bit HLG
(BT.2020), AV1 4:2:0 at CRF 24, the take's sound copied (re-encoded to AAC where an MP4 can't carry it). The library
then reads it as any clip, to grade, cut and render. AV1, because the image's ffmpeg is LGPL and has no HEVC encoder
on the processor; with `video-formats`, `codec: "hevc"` develops on the GPU into `developed.mov` (`developed-half.mov`)
as the phone writes it ("Formats"). The phone's own `developed.mov`, where it sent one, is left as it is (a develop
never writes over a film unless asked): both are clips of the take.

- **Full size** demosaics every sensel with the engine's own passes (`Ingest::demosaic_texture`, RCD, as a photo's
  RAW), then the capture's HLG output pass: the sensor's frame less the border the demosaic needs. The phone's tile
  kernels (`rcd_conv_tile`, `rcd_hlg_biplanar`, from tonality-editor's unmerged `perf/rcd-fill-tile`) swap red and
  blue at green sensels: tonality-nle's own tests fail on it (a flat colour 8 codes off, 44 codes between full and
  half size). The server doesn't run them; the phone's full-size develop is likely to show it.
- **Half size** takes each quad of sensels as a pixel, as the phone's, with its highlight reconstruction.
- The videos folder is the one folder of footage the server writes in (it files the phone's takes there). A develop
  never touches the mosaic, never writes over a film unless asked (`force`; asked again without, it answers with the
  film there), and is refused (`409`) while the take is being developed or where the folder can't be written.
- **Footage in Immich** (DEVICES.md, where the administrator turns it on): the film is written in the videos
  folder's `.incoming` rather than the take, sent to the person's Immich under the take's name and removed here; the
  take lists it (`inImmich`), its clip is read where Immich keeps it, and steadying finds the take's motion in the
  take's folder. `web/scripts/video-immich-smoke.mjs` develops one against the Immich stand-in (profile
  `videoimmich`).

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/video/takes` | The takes in the videos folder, the latest first: `path` (in the folder), `movie`, `movieBytes`, `sensor`, `fps`, `rotation`, `films` (each `file` and its clip's `key`), `developing`; `{ videos: false }` without a videos folder |
| POST | `/api/video/takes/develop` | `{ path, size, force }`: as the phone's, its progress an export's (`/api/exports/{id}/events`); done, `file`, `width`, `height`, `bytes` and `key` |
| POST | `/v1/video/develop` (worker) | `{ take, size, fileName, force, out }`: the develop itself, into the take, or `out` where given; its progress streamed as an export's |

The routes need `video` and `devices` (the videos folder is the phone's). `web/scripts/video-develop-smoke.mjs`
develops a synthetic take (`tonality-capture synth`, its mosaic renamed `.mosaic` as the phone names it) from both
sides (dev/release-check, profile `video`).

## A clip's grade

The owner (2026-12-26, to the phone's session): "I think the grade should be applied to a whole clip and rather than
save the frame that's been edited, just save the settings that made the grade and apply them to the clip and any later
frame that's used for grading. These settings should follow the clip between the phone and the server. A clip that's
graded in the library is separate from a clip within a timeline. A clip that has a grade in the timeline, or several
grades if it's been cut and graded after, should save its grading in the timeline itself." Agreed with the phone, its
P-85; this side's answer is PEER.md S-73.

- **A grade is settings.** A clip's grade in the library is the `grade` of its edit (an `EditParams`), and nothing
  else. The frame it was made on is a picture to grade on, thrown away. An edit from before (a `still`, no `grade`)
  renders as it did, its still's edit the grade, until a grade is first saved on it: any save that sends a grade
  writes `grade` and clears `still`, a device's save that leaves `still` out clears it, and nothing sets one
  (`video::saved_edit`).
- **An identity grade is none.** A grade equal to `EditParams::default()`, its process version left out of the
  comparison (`{}` reads as one), is the footage as it came: no graded preview is made for it and the export
  develops nothing for it. One helper decides it, `tonality_video::edit::is_identity_grade`, which `ClipEdit::settled`,
  `timeline::Item::edit`, `overlay::Overlay::edit`, the api's grades (a clip's, a poster's, a graded preview's, a
  device's edit) and the worker's handlers ask. A clip's library grade at identity is kept as none.
- **Grade this frame**, on the clip's page: the frame under the playhead is kept in the stills' root
  (`POST /api/video/clips/{key}/still`, `{ at }`), and its sidecar made to start at the clip's grade as it stands, a
  version of its own over the frame as it came, so the photo editor's history begins at that grade and Undo goes back
  from it. The clip's edit is not touched. The page notes the frame and the ETag its edit starts at for the tab
  (`grading.ts`), and when it is shown again, however the person comes back (the editor's way back, the browser's, a
  reload), takes the frame's edit as the clip's `grade` where it was changed and saves it; where it wasn't, nothing is
  written. Graded again on another frame, the editor starts from the grade the first made. Why this way: the photo
  editor stays the photo editor, editing a photo's sidecar with its history, its autosave and its versions; the clip
  is written once, when the person is done, not at every slider's step; and nothing the person didn't change is
  written.
- **A piece keeps its own grade** in the timeline: a storyline item's `grade` in `items[]`, as before, and a video on a
  lane's `grade` in `overlays[]`, the same `EditParams` by the same rule: its own where it has one (an identity one is
  its own, as it came), else its clip's (`Item::edit`, `Overlay::edit`). The export grades each so, the timeline's
  viewer plays each piece's graded preview by it, and its frames and the strip's thumbnails are drawn with it (the
  poster's `grade`). The timeline page's **Grade** tool grades the chosen storyline clip or lane video as Grade this
  frame does a clip, the frame named for the piece (`{ at, grade, piece }`: the piece's grade, its own or its clip's,
  `null` as it came), and its edit comes back as the piece's own `grade`, a change of the timeline (one step of undo,
  a version). A piece's grade goes with it between the storyline and a lane, and to both halves of a cut.
- **The library and a timeline are apart.** A clip put on a timeline takes a copy of its library grade where it has
  one (the page does it as the piece is placed). Before a clip's library grade changes, every piece of the person's
  timelines that plays it with no grade of its own is given the grade it played with, an identity grade where that was
  none, so no timeline's look changes under the person. The server does this wherever a library grade is saved
  (`PUT /api/video/clips/{key}/edit`, the browser's and a device's: `timelines::keep_looks`), each timeline changed
  kept as a version of its own and heard on the event stream. A timeline's saves read a piece's `grade` for the
  edit it is, not for how it is written (`versions::same_grade`: the same `EditParams`, or both identity, `{}`
  too): a save crossing the server's write of the same grade in another form (the phone's whole `EditParams`, its
  defaults written out) makes no version of its own and clashes with nothing. Why the server: a client that forgets (an older phone,
  a page left open since before) can't change a timeline; the server holds every timeline of the person's and
  writes them under the lock their saves take, where a client would load and save each with its own version and
  race the others; and a client that does it first, as the phone's P-85 says it will, finds nothing left to do. The
  phone's own projects, kept on the phone, are the phone's to keep.
- **Between the phone and the server**, a clip's library grade is the edit at
  `/api/device/library/video/clips/{key}` (`grade`: the one to read, `null` as it came), saved by its `PUT …/edit` as
  the clip page saves it: the whole edit as read, `grade` changed. `GET /api/device/capabilities` says
  `video.laneGrades: true` where the export grades a lane video by its own grade.
- Tests: `edit`'s `an_identity_grade_is_none`, `timeline`'s `an_items_edit_is_its_clips_cut_by_it` and
  `a_library_grade_change_leaves_the_timelines_look`, `overlay`'s `an_overlays_own_grade_is_over_its_clips`, the
  api's `a_frame_to_grade_starts_at_the_clips_grade`, `a_grade_saved_is_the_clips_and_its_still_goes`,
  `each_pieces_grade_goes_to_the_worker` and `a_library_grade_change_keeps_each_timelines_look`, the worker's graded
  preview's names, the web's `cut.test.mjs` and `viewer.test.mjs`, and `web/scripts/video-grades-smoke.mjs`
  (dev/release-check, profile `video`): a clip graded twice, the second time from the first grade; put on a timeline,
  its copy; the library's grade changed, the timeline's look kept; a piece graded on the timeline page; an identity
  grade with no graded preview.

## Timelines

Module `video-editor` (step 6). A timeline is Tonalité NLE's project as its prototype kept it (tonality-nle's
`crates/nle/src/project.rs`, whose only history is the prototype's commit, already in this repository's) and as the
phone reads and writes it (`Cut/Project.swift`): `id`, `name`, `width`, `height`, `fps_num`, `fps_den`, `items` (each
its own `id` (see "A timeline's history"), `key`, `in_s`, `out_s`, `grade` where the phone gave the item one,
`speed`, `fade_in` and `fade_out` where it set them: "Speed and fades" below, `gain_db` and `muted`: "A piece's own
level" below, and `kind: "picture"` for a picture: "Pictures in the storyline" below; a piece's own `grade`: "A clip's
grade" above),
`updated`, snake case, so a project moves between the phone and the server as it is. Its checks are the prototype's (`Timeline::validate`).

Each item is its clip used with the clip's own edit (angle, sound, grade, crop and straighten), cut by the item's in
and out; an item's own `grade` is the grade there (`Item::edit`; an identity one as it came). The export (`/v1/video/timeline`, the worker's
`timeline.rs`) runs each item's frames through the clip's grade as a clip's render does, read at the timeline's rate
(conformed by the frames' times, as the prototype did) and at the size that fills the frame once developed, then
placed in the middle of the frame with black around (or filling it, or where the item's `transform` puts it: "Placing
a picture" below). Each item takes exactly its length in frames (its last frame
held if the clip falls a frame short), so the sound, made in one pass (each item's at its clip's level, or silence
for a clip without sound or muted, each exactly as long as its frames, joined, AAC), stays with its picture. The
picture is 10-bit HLG AV1 (SVT-AV1), as a render's; the two are put together without encoding again. Frames offered:
3840 × 2160, 1920 × 1080 and both upright (`timeline::FRAMES`); any even size from 16 to 8192 is accepted.

Built in step 6. `tonality_video::timeline` (cargo feature `timeline`) holds the model, its checks, an item's edit,
fitting and letterboxing, an item's transform (`tonality_video::transform`), and the sound's and the join's ffmpeg arguments; the worker's `timeline.rs` the export; the
api's `video/timelines.rs` the rest:

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/video/timelines` | The person's timelines, the last saved first: `id`, `name`, `width`, `height`, `fps`, `items`, `duration` (from its first frame to its last: "The timeline's length" below), `updated`, `first` (the first clip's key, not a picture's, for a poster) |
| POST | `/api/video/timelines` | `{ name }`: a new, empty timeline (4K, 60 fps, as the phone's). `201` |
| GET | `/api/video/timelines/{id}` | The timeline, the version it is (`head`, and its `ETag`), the clips it names, by key, and those it names that aren't here: `pending` (films of a device's takes filed here, developed here as an export begins) and `missing` (the rest), each a list of keys ("Shared timelines" below) |
| PUT | `/api/video/timelines/{id}` | The timeline, checked against the clips here (`422` with the reason), kept and stamped as a version: made from the version `If-Match` names (the head without it), by the editing session `X-Tonality-Session`. Answered with the timeline kept and `head`, and `merged` or `forked` and `conflict` where the version it was made from had been moved past; `412` with `{ timeline, head }` where that version isn't kept |
| GET | `/api/video/timelines/{id}/history` | Its versions, oldest first (`id`, `parent`, `merged`, `created`, `label`, `session`, `summary`: what changed from its parent in the phone's words, and in brief `name`, `width`, `height`, `fps`, `items`, `duration`), and `head` |
| POST | `/api/video/timelines/{id}/history/checkout` | `{ node }`: that version made current again, nothing removed; answered as a save |
| GET | `/api/video/timelines/{id}/history/{node}` | what that version holds (`timeline`, stamped when the version was made), without making it current: what the page's Undo steps back to after a reload |
| PUT | `/api/video/timelines/{id}/history/{node}/label` | `{ label }`: a version named (`null`: unnamed); `204` |
| DELETE | `/api/video/timelines/{id}/history/{node}/after` | Every version after that one deleted, on every branch, named ones too, and it made current; answered as `checkout` (`404`: no such timeline or version) |
| DELETE | `/api/video/timelines/{id}` | `204`, its versions with it |
| GET | `/api/video/timelines/{id}/exports` | Its exports, the newest first, each on the version it was made from, with where its film stands (`exporting`, `ready` with `download`, `failed`, `cancelled`, `gone`): "A timeline's exports" |
| DELETE | `/api/video/timelines/{id}/exports/{job}` | An export cancelled while it is made or waits its turn (the owner, 2026-12-19): the worker stops at its next frames, freeing the GPU and ffmpeg, and throws its half-made film away; the export stays in the list as `cancelled`. `204`; `409` once it has finished; `404` for an export this timeline hasn't, or one made before a restart. Also under the device library prefix |
| GET | `/api/video/timelines/{id}/exports/{job}/file` | An export's film, by ranges (`?download`: as a file); `404` with a sentence once the worker's outbox no longer has it |
| POST | `/api/video/imports?name=&day=` | A film or a picture from the browser, the body streamed to disk, filed as the phone's imports are: "Imports from a browser" |
| POST | `/api/video/timelines/{id}/export` | `{ codec, edits }`, both optional: the export, each clip with the person's edit of it (a still's grade read from its sidecar), or with the one `edits` gives for its key (`{ key: ClipEdit }`, a device's own edit of a clip it keeps itself, in the body export's form; a pending clip's applies to the film developed for it; one that can't be rendered is refused, `422`): `202` with the job; its film at `/api/video/renders/{id}/file`, named after the timeline. A `pending` clip's take is developed first, in the same job (its stages `develop`, then the export's); a `missing` one is refused (`404`, naming them) |
| GET | `/api/video/clips/{key}/peaks` | A clip's sound for the timeline to draw under its picture (a storyline clip's) or along its foot (a lane clip's, the lane no taller: `tracks/layout.ts`, `laneWave`), as the phone draws it: bytes, one per fiftieth of a second (`X-Peaks-Rate: 50`), each the loudest sample there from 0 to 255, read once by ffmpeg at 8 kHz in mono and kept while the server runs; no bytes for a clip without sound (`404`: no such clip) |
| GET | `/api/video/pictures/{key}/preview` | `?width=` (1280 where left out; 64 to 4096): a picture of a timeline (in its storyline or over it) for the web's viewer, the still the export lays (decoded, upright, a RAW developed as never edited), at most that wide and never larger than the file, as a clip's poster shows its frames: developed at the defaults for an SDR screen in sRGB. A JPEG; a PNG where the picture has its own transparency. Kept by the browser (its key names its content); `404` for a picture this server hasn't |
| POST | `/v1/video/picture` (worker) | `{ key, path, width }`: that preview, kept in the worker's cache by key and width |
| POST | `/v1/video/timeline` (worker) | `{ jobId, fileName, codec, timeline, clips, pictures, audio, overlays }`: each clip item's clip with its edit as the item cuts it, each picture of the storyline's file (`{ key, path }`, "Pictures in the storyline"; left out where there are none), each separated sound's clip with the clip's own edit, and each overlay with its clip and the clip's own edit, or a picture's file, or a title's words and look ("Overlays"; left out where there are none) |

A person's timelines are one record of the state directory's store (`video-timelines`, by person). The page is
`/videos/timelines/{id}`; the storyline's edits are the phone's own (`web/src/lib/modules/video/storyline.ts`, tested
by `npm test`). Tests: the crate's, the worker's `a_timeline_exports_its_items_in_its_frame`,
`a_timeline_places_each_picture_as_its_transform_says` and `overlays_lie_over_the_storyline_while_they_last`, and
`web/scripts/video-timeline-smoke.mjs` (dev/release-check, profile `video`): a timeline of the two films made,
refused where a cut leaves its clip, played through its cut on its page with no film sought as it plays (and from
its first frame when played again at once after a scrub; and from the second clip, the playhead put there, by a page
whose films load only once they play, as a phone's do; and, the previews come to the device over a slow line, with
no line at all, nothing asked of the server for a film; and, the playhead dragged on a page that wedges a film
sent to a time while it is going to another, as a phone's does, with no film so sent, one wedged all the same
loaded afresh; and a clip on lane 0 over the storyline seen where it lies, paused, playing, moved aside and while
its film is still coming, and played through on a page that hears one film at a time, with no film stopping
another), reordered on its page, exported and fetched; the phone's project exported with
its edits, a steadied one refused, then with an overlay (a picture not brought in refused); the timeline deleted. `web/scripts/video-pending-smoke.mjs` (profile `video`, on the
synthesized take): the phone's timeline naming its own film of the take, `pending`, developed and exported in one
job, exported again by the phone by id, and a cut past the film refused.

**Separated sound** (the owner's request, 2026-12-16: "the audio can be split from the clips and then lives in a second
timeline, just for the audio"), as the phone writes it in its project:
- An item's `sound_apart: true` (written only when true): its picture plays silent, its sound having been separated.
- The timeline's `audio: [{ id, key, in_s, out_s, at_s }]`: a clip's sound cut by `in_s` and `out_s` in seconds of the
  clip, starting `at_s` seconds into the timeline. Any clip's, not only one the storyline holds; sounds may overlap
  (the lanes the phone stacks them in aren't kept). Each plays at its clip's own level and mute (`volume_db`,
  `muted`), to its end, past the storyline's too ("The timeline's length").
- **Shared timelines** (every timeline is shared between the person's devices and the web): a save keeps items and
  sounds whose clip this server doesn't hold (another device's, not sent yet), checking their cut only where the clip
  is here. A device says where such a clip is from in the item's `from`, the device's own field; the phone's
  `from.take`, `{ day, take, size }` (`yyyy-mm-dd`, the take as the phone names it, `full` or `half`), says the clip is
  its own develop of a take it has sent. `GET` names those whose take is filed here (a folder of the videos folder
  with its `mosaic.json`, as footage files it) in `pending`: they need a develop here. The others are in `missing`, and
  an export refuses them by name (`404`) until they are sent.
- **Develop before export** (module `devices`, `video/timelines/pending.rs`): an export of a timeline with `pending`
  clips is one job, polled as any export (and by the phone at `/api/device/video/jobs/{id}`). Each pending take is
  developed here at its `size` as "A take's develop" does (AV1; into the take, or with footage in Immich into the
  person's Immich; a develop of it already running is waited for), unless the take has a film of that size developed
  here before (`developed.mp4` or `developed.mov`, `developed-half.*` at half size, in the take or in the person's
  Immich), which is taken. Its progress is `{ stage: "develop", overall, clip }` (`clip` the device's key), over the
  job's first half, shared between the takes developed; then the export's own stages over the rest. The export then
  runs with each pending clip's key made the server's film's, in the copy exported only: the timeline kept still names
  the device's film. The same mosaic developed here is as many frames as the device's film, but its length may round
  otherwise: a cut past the film's end by up to two frames (or the 0.05 s a save allows) is brought to its end, and one
  further fails the job (`The clip of take <take> (<day>), developed here, is 0.800 s long: the timeline cuts it from
  0.000 s to 5.000 s.`, `retryable: false`). A develop that fails fails the job too (`The clip of take <take> (<day>)
  couldn't be developed here: <why>`). Without pending clips the export is as it was. The phone's export of a
  timeline sent whole (`POST /api/device/video/timelines/export`, one not saved here yet) takes its pending clips the
  same way.
- **Changes arrive as events.** Each new head of a person's timeline (made, saved, merged or forked, a version made
  current again, deleted) is an event on the person's stream (`crates/api/src/events.rs`): `GET /api/events` for the
  browser, `GET /api/device/library/events` for a device in library mode, Server-Sent Events, resumable from the last
  id heard (DEVICES.md, "The event stream"). `event: timeline`, `data: { id, head, updated, deleted, at }`. The
  timeline page listens: a change from elsewhere (its `head` and `updated` not what the page shows) is fetched again
  and shown, saying so; while the page has a change waiting or being saved it lets that save meet the other's and be
  merged with it instead.
- A timeline, its items and its sounds also keep the fields this server doesn't know (a device's own, as the phone's
  `from`), written back as they came.
- Kept as they come by `GET`/`PUT` and the versions, checked as items are (a clip the server has, cut within it), and
  rendered by an export: the storyline's sound with a separated item silent, each separated sound mixed in where it is
  laid (`timeline::sound_args`, `Laid`). The web's timeline page separates a clip's sound and brings it back as the phone does, and draws each sound apart in the rows under the storyline (stacked where they overlap), trimmed, moved and removed there ("The pages", *A timeline*).
  `timeline`'s `separated_sound_is_mixed_where_it_is_laid` hears silence before a sound is laid and the sound after,
  on past the storyline's end to the sound's own, the whole as long as the timeline.

**Placing a picture** (the phone's clip geometry, 2026-12-16: "moving the position of clips in the image"), as the
phone writes it (`Cut/Transform.swift`) and the export renders it:
- An item's `transform`: `{ "x": 0, "y": 0, "scale": 1, "rotation": 0, "crop": { "left": 0, "top": 0, "right": 0,
  "bottom": 0 } }`, in this use of the clip only, left out when it moves nothing; a missing key is its default (shown).
  `x` and `y` move the picture's centre, in fractions of the frame's width and height, right and down; `scale` 1 is
  the picture as the timeline fits or fills it; `rotation` turns it clockwise, in degrees, about the frame's centre;
  `crop` cuts off each side, in fractions of the picture's width and height, the rest staying where it was (not
  fitted again), each way keeping at least a hundredth. The field stays among the item's own (`other`), kept and
  written back as it came; `tonality_video::transform::Transform::of` reads it (one that can't be read is none, as the
  phone reads it).
- The timeline's `fill` (the phone's export setting, `false` by default, beside its `colour_space` and codecs): a
  picture of another shape fills the frame, cropped about its middle, instead of fitting into it with black around.
- The matrix is the phone's, in pixels, y down, from the upright developed picture (`sw` × `sh`, after the clip's own
  turn and its grade's crop and straighten) to the frame (`fw` × `fh`): move by (−sw/2, −sh/2), scale by fit ×
  `scale` (fit = min(fw/sw, fh/sh), the max where the timeline fills), turn clockwise by `rotation`, move by (fw/2 +
  x·fw, fh/2 + y·fh). The crop is the part of the picture kept, in its pixels, before the matrix (`Transform::kept`;
  `Transform::corners` is the outline the phone's viewer draws).
- The export (the worker's `timeline.rs`) reads such an item's frames at about the size the picture shows at in the
  frame (no larger than the footage, unless that is smaller than the fitted picture, nor than the GPU's textures),
  and places the developed frame on the GPU before it is read back (`server/video_place.wgsl`): each frame pixel's
  centre taken back through the matrix, read bilinearly in linear light within the part kept, black around it, the
  kept part's edge softened over one frame pixel (the phone's Core Image compositor samples linearly too). An item
  with no transform in a timeline that doesn't fill is letterboxed as before, byte for byte. At 3840 × 2160 the
  placing and its read back take about 60 ms a frame, no more than the letterbox's; a whole export runs at the same
  speed with or without a transform.
- Tests: `transform`'s (the phone's numbers, from its `TransformTests` and `TransformRenderTests`), the engine's
  `a_picture_is_placed_texel_for_texel_with_black_around`, and the worker's
  `a_timeline_places_each_picture_as_its_transform_says` (moved, scaled, cropped, turned and filling, pixels read back
  from the film).

**Overlays** (the owner, 2026-12-16: free lanes over the storyline, each overlay keeping its own time when the
storyline's clips move), as the phone writes them (`Cut/Overlay.swift`) and composes them
(`StorylineComposition.swift`, `FrameGrader.compose`):
- The timeline's `overlays`, left out where there are none, kept as they come (a field of the timeline's own,
  `tonality_video::overlay` reads it):

  ```json
  "overlays": [
    { "id": "<uuid>", "kind": "video", "key": "<clip key>", "in_s": 0.5, "out_s": 2.0, "at_s": 3.25, "lane": 0,
      "transform": { "x": 0.25, "scale": 0.5 }, "opacity": 0.8, "from": { … } },
    { "id": "<uuid>", "kind": "picture", "key": "<picture key>", "in_s": 0, "out_s": 4, "at_s": 1.0, "lane": 1 }
  ]
  ```

  `kind` `video` (where left out) or `picture`; a video's `in_s` and `out_s` its cut of its clip, a picture's 0 and
  how long it shows; `at_s` where it starts on the timeline, in seconds; `lane` from 0, just above the storyline, a
  higher lane drawn over a lower one, or below 0, under the storyline ("Lanes under the storyline" below; two
  overlays never overlap on one lane); `transform` as an item's ("Placing a
  picture"); `opacity` 0 to 1, 1 where left out; `from` the device's own, as an item's; a video's own `speed` and
  `sound_apart`, as an item's ("Lane clips at their speed" below). An entry that can't be read (no `key` or `out_s`)
  is left out of the export, as the phone leaves it out.
- **The export composes as the phone does.** Each stretch between any start or end of a clip or an overlay is a stack
  of layers: the storyline's clip at the bottom, then the overlays lying over it, by lane, low to high. Each layer is
  its clip used with the clip's own edit (grade, turn, steadying, as the storyline's items get theirs; a video
  overlay's own `grade` in place of its clip's where it has one, as an item's: "A clip's grade"), placed by its transform (fitted or filling as the timeline's `fill` says, then the matrix),
  and laid over the layers under it "source over" at its opacity, all over black, in linear light (display light over
  reference white, as the developed frames are), then written as HLG. An overlay lies over the frames whose time is
  within it (from the first at or after `at_s`, its clip read from the time that frame falls on); a clip a frame short
  of its cut holds its last frame. Nothing is cut at the storyline's end: an overlay past it lies over black, and the
  timeline lasts until it ends ("The timeline's length").
- **Its sound.** A video overlay's sound plays from `at_s` for its length, at its clip's level and mute, mixed in as a
  separated sound is (`timeline::sound_args`, `Laid`; `Overlay::sound`), to its end, past the storyline's too; at
  its speed, and none where it is apart ("Lane clips at their speed").
- **What the export needs** (`prepare` in `video/timelines.rs`): each video overlay's clip, found by key as an item's
  is, with the device's own edit for that key where the export gives one (`edits`), else the edit kept here. The worker
  is sent, for each overlay, `{ path, clip, edit, kind, key, in_s, out_s, at_s, lane, opacity, transform }` (the edit the
  clip's own with the overlay's own grade where it has one, `Overlay::edit`; the worker cuts it by the overlay; a
  grade that can't be read refuses the export, `422`), with `fade_in`, `fade_out`, `speed` and `sound_apart` where it has
  them. A video overlay whose clip is a device's film of a take filed here
  (`from.take`) is `pending` and developed before the export, as an item is ("Develop before export"). A picture
  overlay is sent with its file, found by its key (`footage::picture`), and no clip: `{ path, kind: "picture", key,
  in_s, out_s, at_s, lane, opacity, transform }` (no edit yet; the worker takes one, `edit` with a grade, where one
  comes). `missing` (`GET`, and the export's refusal) names the overlays' keys this server lacks too: a video's clip,
  and a picture not brought in; a timeline naming one is refused as one with a missing clip (`404`, "This server
  hasn't the clips …: send them from the device that holds them."). A title is sent with its words and look, no file
  and no clip: `{ kind: "title", key: "title", in_s, out_s, at_s, lane, opacity, transform, title: { text, style,
  size, colour, box, bold, align } }`, each field of `title` the phone's default where it was missing.
- **Titles** (docs/UI.md, "Titles"; the phone's `Cut/Title.swift`, drawn by its `Export/TitleRenderer.swift`). An
  overlay of `kind: "title"`, `key` `title`, `in_s` 0 and `out_s` how long it shows, with `title: { text, style, size,
  colour, box, bold, align }` (defaults: `""`, `plain`, 0.06, `#ffffff`, no box, not bold, `centre`). The worker
  (`crate::title`) draws it once, as the phone draws it: its words in **Inter Display** (Regular, or Bold where
  `bold`; vendored in `assets/fonts`, SIL Open Font License 1.1, compiled into the worker so the drawing is the same
  everywhere), shaped with their kerning and ligatures (rustybuzz) and broken where Unicode allows (UAX #14), a word
  wider than a line between its characters; the font `size` × the frame's height in pixels (`size` kept to 0.01…0.5,
  at least 4 pixels); `\n` between lines, each line wrapped at 0.9 × the frame's width less twice its padding and
  aligned leading, centred or trailing in the block (as wide as its widest line, as high as its lines, each the
  font's ascent, descent and gap: 1.21 × the font, San Francisco's 1.19); padding around the block, 0.45 × the font
  with a box and 0.15 × without; the picture as large as the block and its padding, cut to whole pixels as the
  phone's `Int(…)` cuts it; the box black at 55 % over the whole picture, its corners rounded by 0.6 × the padding;
  the words in `colour` (white where it can't be read) over the box, both drawn in sRGB as Core Graphics draws
  them. The picture is then made linear Rec. 2020 light, its white the reference white (as a picture's still: HLG
  reference white in the film), its colour premultiplied by its coverage, which it carries. It is laid at its own
  size (`Transform::matrix_at` with a fit of 1, the phone's `natural`): centred on the frame's centre, then scaled,
  turned and moved by its transform (never fitted to the frame nor filling it), and laid "source over" at its
  opacity by its coverage (`server/video_over_premultiplied.wgsl`, as a picture with transparency), over the layers
  below. The phone's typeface is San Francisco, its system font, which isn't free to ship; Inter Display is close
  to it in shape and line height, so the words are close, not identical: a line's width differs by a few per cent,
  the box with it. A character Inter hasn't (Chinese, Japanese, emoji) draws as its empty box: no fallback font yet.
  Tests: `title`'s (`a_title_is_its_words_and_its_padding`, `a_title_wraps_at_nine_tenths_of_the_frame`,
  `the_lower_third_is_about_the_phones_size`, `a_title_is_drawn_with_its_box_and_words`), `transform`'s
  `a_picture_at_its_own_size_is_centred_then_placed`, the worker's
  `titles_are_drawn_over_the_storyline_as_the_phone_draws_them` (a red storyline at 1280 × 720, a centred bold white
  title then the lower third as it comes, read back from the film: white words where the layout puts them and
  nothing around them, the box as dark as a black clip at 0.55 over the red, its edges within 3 pixels of the
  layout's), and the api's `a_title_is_sent_to_the_worker_and_not_refused`.
- **Pictures.** A picture overlay's still is one the phone brought in, sent as take `imported` (DEVICES.md, "Pictures
  brought in"): filed in the day's `imported` folder of the videos folder, or in the person's Immich where footage
  goes there, and known by its content key (`tonality_video::media::key`). It is laid as a video overlay is, placed
  by fit or fill then its transform, "source over" at its opacity, for its time (`in_s` 0, `out_s` how long it
  shows), over the layers below. The worker decodes it once with the photos' decoder (JPEG, HEIC, PNG or TIFF,
  `tonality_raw::decoded`; a HEIC needs the install's HEIF decoder, as a photo does), turned upright as the file says
  (a JPEG's EXIF orientation; a HEIC's decoder turns it by its own), to linear light by its own transfer and in its
  own primaries (its ICC profile's: sRGB, Display P3, Adobe RGB), then to Rec. 2020 with its white at the reference
  white: the light an SDR clip's frames hold once read, so an SDR still goes into the HLG film as an SDR clip does
  (the same open tone call: SDR white at HLG's reference white, nothing expanded). It is made about as large as it
  shows in the frame (no larger than the file, nor than the GPU's textures), put on the GPU once, and used for every
  frame it lies over.
- **Transparency** (the owner, 2026-12-16): a picture with its own alpha (a PNG's, a palette's transparent colours,
  a TIFF's, associated or not; a HEIC's where its decoder writes one) is laid by it, as the phone's Core Image lays
  it ("source over" with premultiplied alpha): what is under it shows where it is transparent, and it covers by its
  alpha times the overlay's `opacity` (and the kept part's softened edge). The decoder keeps the file's alpha beside
  the picture, straight (`Decoded::alpha`; the pixels' own alpha stays the photos' clipping fraction, zero); the
  worker multiplies it into the colour in linear light as soon as it is decoded, before the still is resized,
  turned, taken to Rec. 2020 and placed, so that every resampling (the area resize on the CPU, the bilinear read on
  the GPU) is of premultiplied values and a transparent pixel's colour never darkens an edge. Laid by
  `server/video_over_premultiplied.wgsl`: colour × coverage + under × (1 − alpha × coverage). With a grade, the
  colour is made straight again for the develop and multiplied by the alpha after it (the alpha cropped and
  straightened as the picture is). A picture whose every pixel is opaque, or whose file has no alpha, is laid as
  before, byte for byte, as are video overlays.
- **HDR stills.** A photo with a gain map is laid as its HDR rendition, as the phone lays it (Core Image's
  `expandToHDR`), its highlights in HLG's headroom (`decoded::decode_hdr`, `tonality_raw::gainmap`, from the published
  formats only):
  - **Which.** An Ultra HDR JPEG (Google's format: the gain map a second JPEG after the picture, found by its
    Multi-Picture Format index or its XMP `Container:Directory`, its metadata Adobe's `hdrgm:` XMP); an iPhone's HEIC
    (the primary image's auxiliary image `urn:com:apple:photo:2020:aux:hdrgainmap`) or JPEG (the same image as its
    second picture), the headroom from Apple's maker note (tags 33 and 48, by Apple's formula) or else the gain map's
    XMP (`HDRGainMap:HDRGainMapHeadroom`, which on the photos checked is the formula's result). ISO 21496-1's binary
    metadata (an Ultra HDR v1.1 JPEG's APP2, a HEIC's `tmap` item) isn't read: its syntax is in the ISO standard,
    which isn't public. The phones' files checked carry it beside one of the above (an iPhone HEIC's `tmap` takes
    Apple's gain map as its input), which is read; a file with ISO 21496-1 metadata alone is laid as its SDR picture.
  - **How.** The picture is decoded as before (linear light in its own primaries, SDR white at 1), then each pixel
    becomes `(SDR + offset_sdr) · 2^(log_boost · w) − offset_hdr` (Adobe's maths; `log_boost` between `GainMapMin`
    and `GainMapMax` by the map's value to the power 1 / `Gamma`) or `SDR · (1 + (H − 1) · g)^w` (Apple's, `g` the
    map linearised by BT.709's curve, `H` the headroom), the map stretched over the picture bilinearly, in the
    picture's own primaries; then to Rec. 2020 as an SDR still is. A HEIC's gain map is decoded by the install's HEIF
    decoder, from a copy of the file whose primary item is the gain map (two bytes changed: `pitm`, and the item's
    hidden flag), turned as its own `irot` says (an iPhone's says the picture's).
  - **The weight `w`, a choice made here.** The rendition for HLG's display: a headroom of 1000 / 203 = 4.93 over
    SDR white (`transfer::HLG_HEADROOM`), 2.30 stops. Adobe's weight is `(log2 4.93 − HDRCapacityMin) /
    (HDRCapacityMax − HDRCapacityMin)`, clamped to 0…1: all of the map where the photo reaches no further than HLG's
    peak, a share in stops where it reaches further. Apple's formula has none (it renders the photo's whole
    headroom); here it gets the same in stops, `w = min(1, log2 4.93 / log2 H)`, so an iPhone photo's brightest
    lands at HLG's peak, not past it. Highlights above the reference white stay above it through the placing and the
    layering (linear, RGBA16F, nothing clamps) and HLG's output keeps them up to its peak (`linear_to_hlg`: 1 is
    HLG's 75 % signal, 4.93 its 100 %); only what is beyond the peak is clipped, a channel at a time. The phone renders
    an Apple gain map for the same 4.93 (Core Image's `applyingGainMap(_:headroom:)`), so the two exports agree; an
    Ultra HDR photo reaching further than HLG's peak it tone-maps down to it rather than weighting the map, so there
    the two may differ slightly.
  - A picture without a gain map, or whose gain map can't be read (the reason logged), is laid exactly as before. The
    photo editor's decode is unchanged: only the export's stills read gain maps.
- **RAW pictures.** A RAW brought in as a picture (an iPhone's ProRAW DNG, or a camera's RAW: any extension the photos
  open, `tonality_raw::formats::RAW_EXTENSIONS`, which `footage::is_picture` takes) is recorded by its key as a JPEG
  is, and drawn as the photo editor shows the photo **never edited**: the worker develops it with the photo export's
  own develop (`export::develop`: the same decode and demosaic, a linear DNG such as ProRAW read as the photos read it,
  with the tone map a ProRAW carries, on for a photo never edited (DESIGN.md §5, "The camera's own tone map"),
  white balance as shot, the default tone rendering and colour, the lens correction the file or lensfun provides at
  full strength, and the exposure the camera intended, as the editor opens a photo: `Rendering::unedited`), for an SDR
  screen in Rec. 2020's primaries rather than the photo export's sRGB or Display P3, so nothing is clipped to a
  smaller gamut. That is linear light with the rendering's display white at 1, the reference white, as a JPEG's still
  is, so it goes into the HLG film as any SDR still does. It stays on the GPU: box-reduced to about the size it shows
  in the frame, turned upright as the RAW says (its orientation; the warp pass, identity crop), then laid as above:
  opaque (a RAW has no transparency), and as its SDR rendering (it has no gain map to read).
  **An edit of that photo on this server isn't used**, even one kept under the same key: a picture carries no edit
  yet. The overlay request leaves room for one (its `edit`, which a picture would take with a grade), but nothing
  sends it. Checked by `a_raw_picture_lies_as_the_photo_export_of_it` (worker): a CR2, a NEF turned a quarter and a
  linear DNG, each laid as a picture, block by block as their own photo exports (a 16-bit sRGB TIFF) laid the same way.
- **Left out for now** (the owner, 2026-12-17: not to be implemented for a long while): ISO 21496-1's binary gain-map
  metadata alone (such a file is laid as its SDR picture); a fallback font for titles, and right-to-left text in
  them; and a picture's edit (a picture is laid as it is, never with an edit the person keeps of that photo here).
- **The worker** (`timeline.rs`): an item under an overlay for any of its frames is placed (fitted too) and kept on the
  GPU as the bottom of the stack; each overlay lying over a frame has its own reader of its clip open (opened at its
  first frame, closed after its last; a picture its still, decoded at its first frame and let go after its last), its
  frames graded with its developer and laid over the stack
  (`server/video_over.wgsl`: placed as `video_place.wgsl` places a picture, then "source over" at its opacity; a
  picture with transparency by `video_over_premultiplied.wgsl`), and the
  stack read back once as HLG. A timeline without overlays, or an item no overlay lies over, is exported as before,
  byte for byte. An overlay's reader is ffmpeg of its own, so its decode runs beside the storyline's: at 3840 × 2160,
four seconds of a graded clip under a graded overlay (at half the frame's size, or the whole frame turned) export at
the same speed as without the overlay, about 2 frames a second on the development machine, where the AV1 encode and
the footage's decode and scaling on the CPU take most of the time (a release build, measured 2026-12-16).
- `GET /api/device/capabilities` says `video.overlays: true` where the export does this (module `video-editor`); the
  phone exports a timeline with overlays on the server only then. It says `video.titles: true` where the export draws
  titles (the same module); the phone exports a timeline with a title on the server only then.
- Tests: `overlay`'s (the phone's format read, the keys named as missing, the checks), the engine's
  `an_overlay_covers_what_is_under_it_by_its_opacity` and `a_picture_covers_by_its_own_alpha`, the decoder's
  `the_decode_keeps_a_pictures_alpha`, the worker's `overlays_lie_over_the_storyline_while_they_last`
  (a red storyline, a green overlay at half its size, a blue one half covering it on the lane above, and one going
  on past the storyline's end, over black there: pixels read back from the film), `a_picture_lies_over_the_storyline_as_an_sdr_clip_of_it_would`
  and `a_picture_at_half_opacity_is_half_over_what_is_under_it` (a PNG, green and white, at half its size over a red
  storyline while it lasts, at full and half opacity, each film read back against the same export with an SDR clip of
  that picture in its place: alike within 6 levels in 255), `a_picture_with_transparency_is_laid_by_its_alpha` (a PNG
  at scale 1 over a red storyline, a green disc on transparent black and a band of blue at 128 of 255: the red as it
  was where it is transparent, the band as an opaque blue at that opacity gives, no block across the disc's edge
  darker than both colours; and the same with a grade), `a_pictures_gain_map_lifts_its_highlights_into_hlgs_headroom`
  (an Ultra HDR JPEG made in the test, white, a full 2-stop map on its right half: SDR white where the map is nought,
  as without the map, and near HLG's peak under it), `tonality-raw`'s `gainmap` tests (the specifications' maths
  and numbers, an Ultra HDR JPEG and an iPhone JPEG made in the test and read back, an iPhone HEIC's boxes built by
  hand, and a real iPhone HEIC from the release check's fixtures where they are there; no HEIC with a gain map can be
  written in the dev image, which has no HEIF encoder), `an_overlays_sound_is_heard_while_it_lasts`, the api's
  `a_picture_brought_in_is_sent_to_the_worker_with_its_file`, `pending`'s
  `a_clip_of_a_take_here_is_pending_and_developed_for_its_export` (a pending video overlay sent with the film
  developed here; a picture missing and refused), and `video-timeline-smoke.mjs` (the phone's project exported with an
  overlay, a picture not brought in refused).

**Speed and fades** (the owner, 2026-12-17: a clip's own speed, and fades), as the phone writes them
(`Cut/Project.swift`) and plays and renders them (`StorylineComposition.swift`, `VideoGrade.swift`):
- **The format.** Each optional, left out at its default, kept among the entry's own fields (`other`) and written back
  as it came, so a timeline without them is written as before, byte for byte:
  - an item's `speed` (0.1 to 16, 1 where left out), `fade_in` and `fade_out` (seconds of the timeline, 0 where left
    out);
  - a separated sound's `speed`, `fade_in` and `fade_out`: the phone copies its clip's when it separates it;
  - an overlay's (a video's, a picture's or a title's) `fade_in` and `fade_out`, and a video's `speed` ("Lane clips at
    their speed" below).

  ```json
  "items": [{ "id": "<uuid>", "key": "<clip key>", "in_s": 0, "out_s": 4, "speed": 2, "fade_in": 1 }],
  "audio": [{ "id": "<uuid>", "key": "<clip key>", "in_s": 4, "out_s": 10, "at_s": 2, "speed": 2, "fade_out": 0.5 }],
  "overlays": [{ "id": "<uuid>", "kind": "title", "key": "title", "in_s": 0, "out_s": 3, "at_s": 1, "fade_in": 0.25 }]
  ```

  Read as the phone reads them (`Item::speed`, `Item::fades`, `SeparatedSound::speed` and `fades`,
  `Overlay::fades`): a speed kept to 0.1…16, a fade not below 0, a value that isn't a number its default.
- **Speed.** The cut (`in_s` to `out_s`, seconds of the clip) plays at that rate: its length on the timeline is
  (`out_s` − `in_s`) / `speed` (`Item::duration`; `Item::cut` is the clip's seconds). Every length on the timeline
  takes it: an item's frames (`Timeline::frames_of`), the timeline's duration, where each item starts
  (`Timeline::starts`), a separated sound's length, and so the timeline's length ("The timeline's length"). A cut
  and its checks stay in the clip's own seconds (`Timeline::validate`, and a pending clip's cut fitted to
  the film developed here, `pending.rs`'s `fit`, which needs no change). The clip's time at `t` seconds of the
  timeline is `in_s` + (`t` − start) × `speed`, where its steadying is read too (the phone's `Layer`).
- **Fades.** Over `fade_in` from its start and `fade_out` to its end, the entry is multiplied by k = min(1,
  t / `fade_in`, (length − t) / `fade_out`), linear in the timeline's time (`Fades::at`, the phone's `faded`). The two
  are kept within the length first (`Fades::within`, the phone's `keepFades`: each at most the length, both scaled
  down alike where they add up to more). The phone keeps them so when they are set; the export keeps them so too, for
  a timeline trimmed shorter since. A storyline clip fades from and to black, an overlay or a title in its opacity,
  a sound in its level, from silence to its clip's level and back. An overlay's and a separated sound's length is
  its own, past the storyline's end too (nothing is cut there), so a fade out ends where it does.
- **How the export does it** (the worker's `timeline.rs`):
  - *Frames at a speed.* The item's clip is read with its times divided by its speed and conformed to the timeline's
    rate by ffmpeg's `fps` filter with `round=up` (`FrameReader::open_at_speed`): the film's frame `n` is the clip's
    frame showing at `in_s` + `n` / fps × `speed`, the nearest at or before that time, as AVFoundation presents a
    stretched or squeezed range (`scaleTimeRange`). Twice as fast skips every other frame; 1.5 times shows the clip's
    frames 0, 1, 3, 4, 6, …; half as fast shows each twice. At speed 1 the clip is read exactly as before.
  - *Sound at a speed.* The item's sound is its clip's seconds for its frames' length at its speed, stretched or
    squeezed keeping its pitch by ffmpeg's `atempo` (WSOLA), chained so that each step is between 0.5 and 2 (16 is
    four steps of 2; 0.1 is 0.5, 0.5, 0.5, 0.8) (`timeline::tempo_filters`), then padded and cut to its frames as
    before. A separated sound likewise, over its length on the timeline. The phone's is AVFoundation's spectral
    time-pitch; `rubberband` would be closer to it, but the image's ffmpeg is built without it (it is GPL, and the
    image's ffmpeg is LGPL only: "ffmpeg in the image"), so `atempo` it is; a tone keeps its pitch within a per
    cent or two.
  - *A clip's fade.* Each of its frames is laid "source over" black at k (`server/video_over.wgsl`, as an overlay at
    that opacity: in linear light, the frame times k), as the phone lays the storyline's layer over black at its
    fade's opacity, before the overlays are laid over it; so an item that fades is placed and kept on the GPU as one
    under an overlay is. Its first frame is black (k = 0).
  - *An overlay's fade.* Its opacity times k at that frame (`Layer::covering`, as the phone's `Layer.covering`).
  - *A sound's fade.* ffmpeg's `afade` in and out, linear (`curve=tri`), over the sound's own time from its start
    (`Fades::sound_filters`): an item's over its frames, a separated sound's and a video overlay's over what is heard
    of it.
  - A timeline without speeds or fades is exported as before, byte for byte: the worker's films of
    `a_timeline_exports_its_items_in_its_frame`, `a_timeline_places_each_picture_as_its_transform_says`, the overlay,
    title, picture, transparency, gain-map, RAW and overlay-sound tests hashed alone before and after, the same
    (2026-12-17); and `sound_without_speed_or_fades_is_made_as_before` holds the sound's ffmpeg arguments to those
    made before.
- **History's words**, the phone's (`TimelineHistory.swift`): "Clip 2 at 2×" for each clip played at another speed
  (a whole number without decimals, any other as Swift writes it: "0.5", "1.25"), after "trimmed"; "Fades" where any
  clip's, sound's or overlay's fades changed; a sound's length in "Sound moved" is its cut at its speed; "Overlay at
  2×" for a lane clip's ("Lane clips at their speed").
- `GET /api/device/capabilities` says `video.speed: true` and `video.fades: true` where the export does this (module
  `video-editor`); the phone exports a timeline with a speed or a fade on the server only then. The api sends an
  overlay's fades with it to the worker (`fade_in`, `fade_out`, where it has some); an item's and a separated sound's
  go with the timeline, sent whole.
- Tests: `timeline`'s `a_clips_speed_sets_its_length_and_its_fades_stay_within_it` (the phone's
  `aClipsSpeedSetsItsLengthAndCutsStayInItsOwnSeconds`: lengths, starts, a cut and a separated sound in the clip's
  seconds, fades kept within a length, k through a fade, the fields read and kept as they came),
  `speeds_and_fades_have_the_phones_words`, `sound_at_its_speed_keeps_its_pitch_and_fades` (440 Hz then 880 Hz at
  2×, each where it falls and at its pitch by its zero crossings; at 0.5× still 440 Hz; a fade in a quarter of the
  way at a quarter of the level; a fade out to silence), `sound_without_speed_or_fades_is_made_as_before`; the
  worker's `a_clip_at_its_speed_skips_or_holds_frames_and_a_fade_starts_from_black` (the phone's
  `aClipAtTwiceItsSpeedIsHalfAsLongAndAFadeStartsFromBlack`: a clip whose frames say their numbers in white blocks,
  4 s of it at 2×, 1.5 s at 1.5× and 1 s at 0.5× fading in over a second, 2 + 1 + 2 s frame for frame, each frame the
  clip's expected one, the fade's first frame black and its end as an unfaded frame, the sound's pitch kept and its
  fade from silence) and `an_overlay_fades_in_its_opacity` (half way into its fade as the same overlay at half
  opacity); the api's `a_title_is_sent_to_the_worker_and_not_refused` (an overlay's fades sent, the capabilities).

**A piece's own level** (the owner, 2026-12-21: "Yes, make the level per piece"): each piece of a timeline (a storyline
clip, a sound apart, a video on a lane) has a level of its own, heard on top of its clip's (`ClipEdit.volumeDb` and
`muted`, which the clip's page sets wherever the clip is used), so two halves of one clip, or one clip used twice, can
each be set alone, and nothing of it follows the clip into another timeline.
- **The format.** `gain_db` (dB, added to the clip's level) and `muted` (`true`: this piece alone is silent), each
  optional, left out at 0 and `false`, kept among the entry's own fields (`other`) and written back as they came, so a
  timeline without them is written and heard as before:

  ```json
  "items": [{ "id": "<uuid>", "key": "<clip key>", "in_s": 0, "out_s": 4, "gain_db": -6 }],
  "audio": [{ "id": "<uuid>", "key": "<clip key>", "in_s": 4, "out_s": 10, "at_s": 2, "gain_db": 3, "muted": true }]
  ```

  Read as the clip's level is (`timeline::Gain::of`; the web's `gain.ts`, `pieceLevel`): `gain_db` kept to −40…+12
  dB (`edit::VOLUME_DB`), 0 where it isn't a number; `muted` only where it is `true`. A piece is heard at the clip's
  level plus its own, silent where either is muted (`Gain::heard`); the sum is not kept to the range (−40 and −40 is
  −80 dB).
- **Edits.** A piece cut in two keeps its level on both halves; one moved onto a lane or back keeps it. A sound
  separated starts with its clip's level and mute and has its own from then on (the clip, its picture silent, has
  none to set while its sound is apart); brought back, the clip takes the level its sound was last heard at where
  exactly one sound goes, else keeps its own (`cut/model.ts`: `separateSound`, `rejoinSound`, `carried`).
- **The export** (`timeline::sound_args`): each item's sound through `volume=<clip + piece>dB` (none at 0 dB, as
  before), silence where either is muted; a separated sound's and a video overlay's alike (`Overlay::sound` carries
  the overlay's, and the api sends it with the overlay: `with_fades`). History says "Level" where any piece's changed.
- Tests: `timeline`'s `each_pieces_level_is_added_to_its_clips` (the filter graph of two halves at −6 and −26 dB, a
  piece muted, a clip muted, −6 + 6 with no filter, a sound at −3 dB, one muted left out; the fields as read), the
  api's `a_title_is_sent_to_the_worker_and_not_refused` (an overlay's level sent, kept to its range),
  `scripts/cut.test.mjs` (absent is 0 dB, a split keeps it, several pieces moved together, a sound separated and
  brought back), and `video-audio-smoke.mjs` (one half at −20 dB heard and exported 20 dB under the other).

**The timeline's length** (the owner, 2026-12-17: a picture after the storyline's end was cut away; the phone's
`Project.length`):
- A timeline runs from its first frame to its last, whatever holds it: the latest of the storyline's end, every
  overlay's `at_s` plus its length, and every separated sound's `at_s` plus its length at its speed. In frames
  (`Timeline::length_frames`): the storyline's, or, for something past it, every frame whose time is before its end
  (⌈end × fps⌉, as an overlay lies over the frames whose time is within it); in seconds, `Timeline::length`.
- Nothing is cut at the storyline's end any more (overlays and sounds were, and the export was as long as the
  storyline). Past it the picture is black but for the overlays lying there, on any lane, and the sound is silence
  but for the separated sounds and video overlays' sounds heard there: the storyline's sound is followed by silence
  to the timeline's end (`timeline::sound_args`' `length`), into which they are mixed. A picture overlay that starts
  after the storyline shows.
- A timeline whose overlays and sounds end within its storyline is exported as before, byte for byte: the films of
  every timeline test of the worker, hashed alone before and after (2026-12-17), are the same but for the two whose
  overlay ran past the storyline's end, `overlays_lie_over_the_storyline_while_they_last` and
  `an_overlays_sound_is_heard_while_it_lasts`, which now go on to its end. A timeline of overlays or sounds alone, no
  storyline, is exported too, black where nothing lies; one with nothing in it is refused as before ("The timeline
  has no clips.").
- The list's `duration` and the history's are this length.
- Tests: `timeline`'s `the_timeline_runs_to_its_last_frame_whatever_holds_it` and
  `separated_sound_is_mixed_where_it_is_laid`; the worker's `a_picture_after_the_storylines_end_is_part_of_the_timeline`
  (the phone's `aPictureAfterTheStorylinesEndIsPartOfTheTimeline`: a grey storyline of 2 s and a white picture from
  2.5 s for a second, a film of 3.5 s, black between, the picture showing), `a_sound_past_the_storylines_end_is_heard_there`
  (a sound laid from 0.5 s for a second after a silent storyline of a second: heard to 1.5 s, the film as long, black
  after the storyline), and the two above.

**Lanes under the storyline** (the owner, 2026-12-17: "the second video can't go under the first one"; the phone's
`Overlay.swift`, `lanesBelow`):
- An overlay's `lane` may be negative: −1 just under the storyline, −2 under that, and so on, read as the phone reads
  it (a whole number kept to −16…16; `Overlay::below`), of any kind. No two overlap on a lane and the lanes close up
  toward the storyline on both sides (the phone's `freeLane` and `compactLanes`): the phone keeps that; the server
  draws what it is given.
- **The stack.** Each stretch, bottom first, over black: the lanes under the storyline, the farthest first (−2, then
  −1), then the storyline's layer, then lanes 0, 1, … as before (`overlay::drawn`, the phone's
  `StorylineComposition`). Every layer, the storyline's too, is placed (fitted or filling, then by its transform) and
  laid "source over" by its coverage at its opacity through its fades, as the phone's `FrameGrader.compose` lays each
  layer over those under it. So a lane under the storyline shows wherever the storyline's layer doesn't cover: past
  the storyline's end, around a clip cropped or made smaller (outside the part kept, whose edge is softened over a
  frame pixel), and through a fade (the storyline's clip at k over what is under it rather than over black).
- **How the export does it** (the worker's `timeline.rs`): where an overlay on a lane under the storyline lies over a
  frame, those lanes are laid over black (`Overlays::under`), the storyline's developed frame is laid over them as an
  overlay is (`server/video_over.wgsl`, placed, at its fade's k: `storyline_over`), and the lanes over it after. Where
  none does, the storyline's frame is laid as before (over black, or letterboxed), byte for byte.
- `GET /api/device/capabilities` says `video.lanesBelow: true` where the export does this (module `video-editor`).
- Tests: `overlay`'s `lanes_under_the_storyline_are_drawn_beneath_it_the_farthest_first`; the worker's
  `a_lane_under_the_storyline_and_a_picture_in_it` (below), `the_lanes_under_the_storyline_lie_beneath_it_the_farthest_first`
  (a blue clip on lane −2 over all the frame, a green one on −1 at three quarters of its size, the red storyline at
  half, a white one on lane 0 at a quarter: from the middle out white, red, green, blue) and
  `a_lane_under_the_storyline_shows_through_its_fade` (a red storyline clip fading in over a second over a green one
  on −1: green at its first frame, both half way in, red once in).

**Pictures in the storyline** (the owner, 2026-12-17: "I cannot place an image on the same timeline as the video";
the phone's `Project.Item.kind`, `addPicture`, `itemToLane` and `laneToStoryline`):
- An item's `"kind": "picture"` (left out for a clip; a title's, or anything else, read as a clip, as the phone reads
  it), kept among the item's own fields (`Item::is_picture`): `key` the picture's content key, as a picture
  overlay's (brought in from the phone, filed in the videos folder's `imported` or in the person's Immich:
  `footage::picture`); `in_s` 0 and `out_s` how long it shows; `transform`, `fade_in` and `fade_out` as an item's;
  its speed 1 whatever it says (`Item::speed`).

  ```json
  { "id": "<uuid>", "kind": "picture", "key": "<picture key>", "in_s": 0, "out_s": 4, "fade_in": 0.5 }
  ```

- It takes a stretch of the storyline as a clip does, as many frames as its length; that stretch's layer is the
  still, decoded once as a picture overlay's is (`still`: its gain map, its own alpha, a RAW developed unedited;
  "Overlays", Pictures), placed by its transform (fitted or filling as the timeline says), through its fades from and
  to what is under it (black, or the lanes under the storyline). No film, and silence: its stretch of the storyline's
  sound is silent.
- **The api.** A picture of the storyline is never looked up as a clip (no `clip_for`, no probe:
  `Timeline::clip_keys`), never `pending` (even where its `from` names a take filed here), and checked only for its
  length (`in_s` ≥ 0, `out_s` > `in_s`). `missing` names its key where this server hasn't the picture, and an export
  is refused as for a picture overlay. The worker is sent each such picture once, `pictures: [{ key, path }]`, with
  the storyline's clips alone in `clips` and the timeline whole.
- `GET /api/device/capabilities` says `video.storylinePictures: true` where the export does this (module
  `video-editor`).
- Tests: `timeline`'s `a_picture_in_the_storyline_takes_its_stretch_and_is_no_clip`; the worker's
  `a_lane_under_the_storyline_and_a_picture_in_it` (the phone's `aLaneUnderTheStorylineAndAPictureInIt`: a red clip of
  2 s at half its size, with its sound, over a green clip on lane −1, then a white picture for a second: the green
  around the red, the red in the middle, then the picture over the whole frame, silent); the api's
  `a_picture_in_the_storyline_is_sent_with_its_file_and_is_no_clip`.

**Lane clips at their speed** (the owner, 2026-12-17: "any clip moves onto a lane", keeping its speed and its sound
apart; the phone's `Overlay.swift`, `itemToLane`, `laneToStoryline`, `setOverlaySpeed`):
- **The format.** A video overlay's own `speed` (0.1 to 16, 1 where left out or not a number) and `sound_apart` (true
  where its sound plays apart; left out where false), as an item's, kept among its own fields (`other`) and written
  back as they came, so a timeline without them is written as before, byte for byte. Read as the phone reads them
  (`Overlay::speed`, `Overlay::sound_apart`): a picture's and a title's speed is always 1, whatever it says.

  ```json
  "overlays": [{ "id": "<uuid>", "kind": "video", "key": "<clip key>", "in_s": 0, "out_s": 8, "at_s": 1, "lane": 0,
                 "speed": 2, "sound_apart": true }]
  ```

- **What the phone does, and the server.** A clip moved from the storyline onto a lane keeps both, and back (the
  phone's `itemToLane` and `laneToStoryline`); a trim moves `in_s` or `out_s` by `speed` × the timeline's seconds,
  and a new speed keeps the cut and changes the length, moved off a neighbour on its lane (the phone's `trimOverlay`
  and `setOverlaySpeed`). That is the phone's work: the server reads what it is given.
- **Its length.** Its cut (`in_s` to `out_s`, seconds of the clip) at its speed: (`out_s` − `in_s`) / `speed` on the
  timeline (`Overlay::duration`, the phone's `duration`; `Overlay::cut` the clip's seconds). Every use of its length
  takes it: the timeline's length to its last frame (`Timeline::length_frames`), the frames it lies over (`Layer`),
  its fades (kept within that length), its sound's length, and the history's "Overlay moved" (its `at_s` changed, its
  length the same). Its cut and its checks stay in the clip's seconds (`Overlay::check`).
- **Its frames.** The clip's time at `t` seconds of the timeline is `in_s` + (`t` − `at_s`) × `speed`, where its
  steadying is read too; the worker opens its clip at that time at its first frame and reads it at its speed as an
  item's (`FrameReader::open_at_speed`: the clip's frame showing then, the nearest at or before it; twice as fast
  skips every other frame).
- **Its sound.** At its speed, keeping its pitch, as an item's (`atempo`, `timeline::tempo_filters`; `Overlay::sound`
  carries its speed), heard from `at_s` for its length on the timeline. With `sound_apart` the overlay is silent: its
  sound plays from the timeline's `audio`, where the phone put it when it was separated (a separated sound as any
  other, at the speed the phone gave it).
- **The api** sends a video overlay's `speed` (where not 1) and `sound_apart` (where true) with it to the worker
  (`with_fades` in `video/timelines.rs`), as its fades.
- **History's words**, the phone's: "Overlay at 2×" for the first overlay played at another speed (written as "Clip 2
  at 2×" is), after the overlays' other words ("Overlay moved", "Overlay trimmed", "Overlay placed", "Overlay’s
  opacity", "Title changed") and before "Renamed".
- `GET /api/device/capabilities` says `video.laneSpeeds: true` where the export does this (module `video-editor`).
- A timeline whose overlays have neither is exported as before, byte for byte: the films of the worker's 17 timeline
  tests (the RAW one with the release check's fixtures), each run alone before and after (2026-12-17), the same.
- Tests: `overlay`'s `a_sped_clip_with_its_sound_apart_lies_on_a_lane_for_its_cut_at_its_speed` (the phone's
  `aSpedClipWithItsSoundApartMovesOntoALaneAndBack`, as far as the server reads it: the fields, lengths trimmed and
  at another speed, the timeline's length, its sound's speed, a picture's and a title's speed 1),
  `timeline`'s `speeds_and_fades_have_the_phones_words` ("Overlay at 2×", "½×", "1.25×", a sped overlay moved);
  the worker's `a_lane_clip_plays_at_its_speed_and_its_sound_apart_from_the_audio` (over a silent red storyline of
  3 s, a clip whose frames say their numbers, 4 s of it at 2× on lane 0 from 0.5 s: frames 12 to 59 the clip's 0, 2,
  4, …, 94, the red before and after; its sound 440 Hz then 880 Hz where they fall, silence from 2.5 s; with
  `sound_apart` the same picture, silent there, its sound from `audio` moved to 1.5 s heard at its pitch); the api's
  `a_lane_clip_is_sent_with_its_speed_and_its_sound_apart`.

**A timeline's history** (the owner's decision, 2026-12-15: the same kind of history as a photo's). Each timeline has
its versions, one record of the store beside it (`video-timeline-versions`, by person and timeline;
`api::video::versions`), as a photo's edit has them (DESIGN.md §4, "Edit history"):
- The first version holds the whole timeline; each other only what differs from its parent, objects recursing and
  the storyline replaced whole (a version stores it whole; merging goes by item, below). What is versioned is the
  timeline less when it was saved.
- One editing session's saves (`X-Tonality-Session`, a tab) within three minutes are one version, as a photo's
  checkpoints are; a named version, one with versions after it, or a merge is never folded into. A save that
  undoes its version back to its parent removes it. Past 300 versions, the oldest with nothing of its own (not the
  first, the current, a named one, a fork point or a merge's other side) is squashed into its only child.
- A save made from a version someone else has since moved past (another tab, another device) is merged as a
  photo's edit is ("Merging"): what each side changed since their common ancestor is put together, setting by
  setting — the name, the frame (width and height together), the rate, any other top-level field by its name — and
  the storyline and the separated sounds entry by entry (below). Both changing one thing differently is a clash: the
  save is kept as its own branch and made current (`forked`), nothing of the other side's put into it, and
  `conflict` lists every clash with its three values. A save sent again adds nothing.
- **Item ids** (2026-12-16, so two devices trimming different clips don't clash). Each item and each separated sound
  has an `id`, a string of 1 to 64 bytes; a device makes a UUID (version 4, lowercase, as `crypto.randomUUID()` and
  `UUID().uuidString.lowercased()` make it), and any such string is kept as given (one longer, or not a string, is
  replaced):

  ```json
  { "id": "6f1c2a9e-3b7d-4e0a-9c55-0d8e4b1a7f20", "key": "<clip key>", "in_s": 0.5, "out_s": 2.0,
    "grade": { … }, "sound_apart": true, "from": { … } }
  { "id": "b2d4e6f8-1a3c-4e5f-8a9b-c0d1e2f3a4b5", "key": "<clip key>", "in_s": 0.5, "out_s": 1.5, "at_s": 2.25 }
  ```

  (an item, then a sound in `audio`; `grade`, `sound_apart` and the device's own fields as before). A device gives a
  new item or sound its id when it makes it, keeps it through every edit (trim, move, grade, separating its sound),
  and never reuses one: an item cut in two keeps its id on the first half, the second half being a new item with a
  new id; a duplicated item gets a new id. Every save gives an id to an item or sound without one (or with one its list
  used before it): the id of the entry of the version the save names (then the current one) that it is the same as
  but for the id, where that id isn't otherwise used, so a device that doesn't keep ids doesn't change them; else a
  new UUID. So every version saved from then on has ids, and every answer (`GET`, `PUT`) carries them: a device
  should take them from the answer.
- **Merging by id.** Where the save sent an id on every entry of a list, and the common ancestor and the current
  version have one on every entry of it too, that list is put together entry by entry; where any of the three has an
  entry without one (a version saved before ids were kept, a device that doesn't send them), the list is one setting,
  replaced whole, as before (`conflict` path `items` or `audio`), ids given where there were none counting as no
  change. Entry by entry, against the common ancestor:
  - added on one side: kept, after the entry before it on that side (both sides adding after the same item: theirs
    first, then this save's);
  - removed on one side and left as it was on the other: removed; removed on one side and changed on the other: a
    clash, `items/<id>` (the side that removed it has `null`);
  - changed on both: put together field by field (`key`, `in_s`, `out_s`, `grade`, `sound_apart`, `at_s`, a
    device's own fields, each whole), each field as the side that changed it has it; a field both changed
    differently is a clash, `items/<id>/<field>` (`audio/<id>/<field>` for a sound);
  - the order of the storyline, the order of the items all three still hold: the side's that changed it; both
    changed it differently, a clash, `items/order`, its values each side's ids in order. A sound's place is its
    `at_s`, so the order of `audio` is never a clash: a merge keeps the current version's, this save's new sounds
    after it.
- A clash's values are the clashing values: a field's three values, an item whole (`null` where removed), or the
  three orders of ids. Two trims of one clip, from one version, by the phone and then a tab, and the tab's answer:

  ```json
  { "id": "p1765700000000", "name": "Walk", "items": [ … ], "head": "4f0c1d2e3a5b", "forked": true,
    "conflict": { "base": "9a8b7c6d5e4f", "theirs": "1e2d3c4b5a69", "yours": "4f0c1d2e3a5b", "settings": [
      { "path": "items/6f1c2a9e-3b7d-4e0a-9c55-0d8e4b1a7f20/in_s", "base": 0.0, "theirs": 0.5, "yours": 0.25 } ] } }
  ```

  Other paths: `{ "path": "items/<id>", "base": { "id": "<id>", "key": …, "in_s": 0.0, "out_s": 2.0 }, "theirs":
  null, "yours": { "id": "<id>", "key": …, "in_s": 0.5, "out_s": 2.0 } }` (removed there, trimmed here);
  `{ "path": "items/order", "base": ["a", "b", "c"], "theirs": ["b", "a", "c"], "yours": ["c", "a", "b"] }`;
  `{ "path": "audio/<id>/at_s", "base": 0.0, "theirs": 0.75, "yours": 0.25 }`; and as before `name`, `size`,
  `rate`, `items` and `audio` whole. Where nothing clashed the answer is `merged` (`{ node, from: [theirs, yours] }`),
  its `items` the two put together.
- **What changed** (2026-12-16, the phone's History for the video editor). Each version of `…/history` says what
  changed from its parent (`summary`), in the words of Tonalité for iPhone's `TimelineStep.summary`
  (`tonality_video::timeline::summary`, ported with its tests), so a version reads the same on the phone and in a
  browser: the first two of "Clip 2 trimmed" (or "Clips trimmed"), "Clip added" ("2 clips added"), "Clip removed"
  ("2 clips removed"), "Clips moved" (as many clips, not in the same order), "Clip 1 cut in two" (one clip in two
  halves, back to back; the second half's new id aside), "Clip 2's sound separated", "Clip 2's sound brought back",
  "Sound removed", "Sound moved", "Sound trimmed", "Renamed “Walk”", "Frame 1920 × 1080", "Frame rate 29.97",
  "Export settings" (the phone's `encoding`), joined by " · "; "Changed" where none of those says it (a grade).
  `null` for the first version, or one whose parent isn't kept. Each also has the editing session it came from
  (`session`, `null` where none was sent). A node:

  ```json
  { "id": "4f0c1d2e3a5b", "parent": "9a8b7c6d5e4f", "merged": null, "created": 1765700000000, "label": null,
    "session": "<X-Tonality-Session>", "summary": "Clip 1 trimmed", "name": "Walk", "width": 3840,
    "height": 2160, "fps": 60.0, "items": 3, "duration": 12.5 }
  ```
- **The first version is the timeline as it was made:** a save made from it while the timeline has no clip and no
  separated sound yet (its name, frame or rate chosen) goes into it rather than making a version of its own, so
  opening it never brings back a frame chosen against (as the phone's tree does, the owner's report of 2026-12-16).
  One editing session's only: another session's save from it was made from the timeline as it was made, kept in the
  node (`made`), so the first session's settings become a version of their own first and the two are put together.
  Opening a version (`…/history/checkout`) adds no version.
- **Deleting later versions** (as a photo's "Delete later versions…"): `DELETE …/history/{node}/after` deletes
  every version after `node`, on every branch: its descendants, a merge going where its `parent` does (a merge kept
  whose other side went no longer names it in `merged`), named ones with them. `node` is made current and the
  timeline becomes what it holds, stamped now; the answer is `checkout`'s (the timeline, `head`, and the `ETag`),
  and the event stream hears it as a new head. Final. A version with nothing after it is made current, nothing
  deleted.
- The page names the version it edits from in `If-Match`, says what a save met (put together with another's
  change, or kept apart from it), and has the iPhone app's History (UI.md, "A timeline's History"): **Undo** and
  **Redo** at the start of the transport row (this tab's own changes, a version opened undone as one; then, back along
  the parents of the version the page opened, each read as Undo reaches it, `GET …/history/{node}`, and saved as a
  change of its own, so Undo works after a reload and nothing is lost; another device's change heard sets it back to
  those versions alone; Ctrl or ⌘ Z, with Shift to redo), and **History** beside them, a sheet with the
  photo's version tree (`VersionTree.svelte`), each version named by what changed (`summary`) or by its name, with
  when, "From another device" for another session's save, "Put together" for a merge. A version chosen has **Open**
  (made current again; what is waiting to be saved is saved first), **Name…** and **Delete later versions…** (asked
  again; every version after it goes, on every branch, and it opens). It gives a new item its id when it adds it (and the second half of a cut its own), gives ids to a
  timeline that has none when it opens it, and names a clash by the clip it is about ("the in point of the clip
  “IMG_1.MOV”").
- Tests: `versions`' unit tests (two trims of different clips put together, one field changed on both a clash,
  removed against trimmed a clash, an insert on one side and a reorder on the other, the order changed on both,
  sounds by id, ids given on save, a list without ids one setting, deleting after a version), `timeline`'s for each
  word of `summary` (the phone's own test among them), `timelines`' `items_are_put_together_by_id` and
  `a_timeline_keeps_its_versions` (a trim named, deleting after a version) through the API, and
  `video-timeline-smoke.mjs`, two sessions trimming different clips of one version.

## Steadying

Module `video-steady` (`tonality_video::steady`, the worker's `steady.rs`, the api's `video/steady.rs`): the phone's two
steadyings, ported from `Cut/ClipEdit.swift`, `Cut/MotionSteadying.swift` and `Export/SteadyAnalysis.swift`, with
the phone's tests. The result is the phone's `Steadying`, field for field (`times`, `dx`, `dy`, `zoom`,
`homographies`, `size`), kept in the clip's edit as `steady`, so a steadying made on either side is read on the other.

- **By the phone's motion**, where a take's `motion.csv` and `frames.csv` sit beside its film (the phone sends them
  with the take; the sensor's size is `stats.json`'s `captureSize`, else `mosaic.json`'s, else the film's, since a
  take whose stop was cut short has no `stats.json`): where the camera looked at each frame, from Core Motion's attitude at the frame's
  capture time, that path smoothed (a Gaussian of 0.6 s, narrowed at the ends), and each frame turned from where it
  looked to where the smooth path looks: a homography per frame, which undoes turns and tilts about all three axes,
  the roll included. The picture is enlarged so the turned frames cover it nine frames in ten, at most a fifth; a
  frame turned further is turned only as far as covers it. The phone names its take, and the take's own folder is
  read, even where the same film is also in a footage folder.
- **By the picture**, for any other film: every frame of the file read grey at 1024 wide, as stored; how far its
  picture moved from the frame before by phase correlation (the middle of the frame, a power of two each way, Hann
  windowed; the peak of the normalised cross-power spectrum, to a share of a pixel by a parabola), that path smoothed
  steady within a corridor (below), and each frame shifted onto it, the picture enlarged by just what the largest
  shift needs. The phone measures whole pixels with Vision; this measures shares of one.

**The budget and the corridor** (the server's, more than the phone's). The clip page's slider, **Most enlargement**
(2…20 %, 10 % to start), is the most the picture may be enlarged. By the picture, the path is fitted to it
(`steady::fit`): smoothed over 1.5 s, carried past either end along the line fitted there (so the first and last
seconds are smoothed as fully as the middle, where the phone narrows its window and leaves them nearly as shot);
then, wherever it leaves a corridor of half the budget either side of the camera's own path, by how much is widened
and blurred over three quarters of a second and the path moved by it, until it stays inside. So a hand held still
but jittering is held still, its jitter gone from the first frame to the last; a jolt wider than the corridor is
followed only as far as it must be, eased in and out; a walk or a pan keeps its course. What was measured is kept
in the steadying (`moved`), so letting go of the slider fits it again in a moment, without reading the film. By the
motion, the budget caps the enlargement (the phone's own reaches 20 %). The steadying keeps its `budget`; the phone
ignores both fields. The slider itself is kept in the clip's edit, `steadyBudget` (`ClipEdit::steady_budget`, within
2…20 %), with the clip's other settings and whether or not the clip is steadied yet, so it opens where it was left
(it was kept only in a steadying, and went back to 10 % on reload when there was none). Left out, the slider stands
where the steadying was fitted, else at 10 %; a save that leaves it out (the phone's, which has none) keeps it, and a
steadying asked without a budget is fitted to it.

Applying it is a pass of the worker's warp (`server/warp.wgsl`, Catmull-Rom) on each frame in linear light, before
the develop, as the phone applies it before the grade: the steadying is the stored picture's, carried through the
clip's quarter turns and the decoded size (`steady::frame_map`), and the frame's time is its time in the file. A
render, a poster and a timeline's export are steadied; a grade's still is not (it is the frame as it is). Without
the module, an edit with a `steady` is refused where it would be rendered (`409` from the worker, `422` from the
phone's routes), never rendered unsteadied.

On the clip page, **Steadying**: Most enlargement (the budget, kept with the clip's edit and fitted again when let go), Steady (or Measure again),
its progress, and what was done ("Steadied by the phone's motion" or "by the picture", and the enlargement); As it
was shot takes it off. `POST /api/video/clips/{key}/steady` takes `{ budget, refit }`; the phone's route takes
`budget`, and `steady`, a steadying this server made, to fit again. The worker's
`a_shaken_film_is_measured_and_rendered_steady` shakes a still film with a crop that jumps about, measures it,
renders it through the steadying and measures the render: 47 pixels of shake a frame become under half a pixel.
`steady`'s own tests hold a still, jittery hand with a jolt in it to a still view at two budgets, ease the jolt, and
keep a pan's course to its ends.
`web/scripts/video-steady-smoke.mjs` steadies a shaken film from its page and renders it, then sends a take the
camera's motion files and steadies its film for the phone (dev/release-check, profile `video`).

## Formats

Module `video-formats` (step 8): what carries its own consequences.

**HEVC on the GPU.** The image's ffmpeg is LGPL and has no HEVC encoder on the processor (x265 is GPL), so HEVC is
encoded on the GPU: NVIDIA's NVENC, else VA-API (Intel and AMD, through Mesa's or Intel's driver), whichever encodes
a short film of ffmpeg's test pattern when the worker starts (`tonality_video::ffmpeg::hevc`; logged as "HEVC is
encoded by …"). 10-bit 4:2:0 (Main 10), HLG BT.2020 and tagged so, `hvc1` as Apple's players want, in a QuickTime
movie, as the phone writes: NVENC at its `p6` preset, `hq`, constant quality 20; VA-API at a constant QP of 22; a
take's develop at QP 20 on either. Every render can be HEVC: a clip's (`POST /api/video/clips/{key}/render` and the
phone's render take `codec`, `av1` or `hevc`, AV1 when not said), a timeline's export (`…/export`, the same), and a
take's develop (`codec: "hevc"` writes `developed.mov` or `developed-half.mov`, the names the phone gives its own).
Where no encoder works (no GPU passed to the container, or its driver lacks the encoder), HEVC is refused (`409`),
never made AV1 instead, and the pages offer no choice; AV1 stays everywhere. The pages offer **AV1** or **HEVC**
beside Render, Export and the takes' Develop, remembered on the device. `GET /api/capabilities` says which encoder
(`video.hevc`: `nvenc`, `vaapi` or `null`); the phone's capabilities, `codecs`. HEVC is under patent pools whatever
the encoder's licence: encoding it is this module's consequence (NOTICE, THIRD_PARTY_NOTICES.md).
Both encoders were checked on hardware (2026-12-14): NVENC on the owner's server (the worker's tests and the smoke
test above), VA-API on an AMD integrated GPU through Mesa, in the image built with `FORMATS=1`: the server chose it ("HEVC
is encoded by Vaapi") and ffmpeg encoded HEVC Main 10, `hvc1`, at its settings above. That GPU has no AV1 at all and
decodes no HEVC 4:2:2, which doesn't matter here: AV1 is SVT-AV1 on the processor, and footage is decoded by ffmpeg on
the processor.
An Apple Log 2 clip from an iPhone (HEVC 4:2:2, 10-bit, 4.4 s, 4K) rendered there through VA-API in 32 s, graded, HEVC
Main 10 HLG. To run the image so on Fedora with rootless Podman: `--device /dev/dri/renderD128`, `:z` on bind mounts
(SELinux) and `--init`. A configuration with `[video] folders` and no `[[roots]]` is a server of films alone.

**Apple Log and Apple Log 2.** Read as scene light: Apple Log's curve (the Apple Log Profile white paper, 2023, which
Apple Log 2's of 2025 keeps: a parabola from black, then a log; a grey card is 0.488 of the signal, a 90 % white
0.682, and the top of the signal is twelve times white), 1 a white of 100 % reflectance, taken as reference white as
BT.2408 places diffuse white. Apple Log is BT.2020; Apple Log 2 is Apple Wide Gamut (red 0.725, 0.301; green 0.221,
0.814; blue 0.068, −0.076; D65), taken to Rec. 2020 through XYZ. Both are told apart by the sample description's
`logs` atom, as before; the YCbCr matrix read is BT.2020's. The develop then grades them as any footage, with the
headroom of an HLG render, so a log clip comes out graded, not flat. Without the module they are refused by name
("Apple Log footage needs module video-formats"). `transfer`'s tests hold the curve to colour-science's check value
and the round trip on both of its pieces, and the primaries to the ACES configuration's own matrix for Apple Log 2
(OpenColorIO-Config-ACES, Bradford to ACES 2065-1); the engine's `apple_log_is_scene_light` holds the GPU to it. A
clip's proxy, which the browser plays, is the log picture as it is (flat): its poster and renders are graded.

**ProRes RAW** is decoded by a program of its own, `tonality-prores-raw`, which this repository doesn't hold. The
owner's clean-room decoder stays in a private repository for now (ProRes RAW may be under patents, which a clean room
doesn't answer: ONE-SERVER.md, "ProRes RAW's patents"), and only an image built with it has it: the installer's
`prores_raw` setting fetches it and hands it to the build (Dockerfile, the `prores-raw` stages; INSTALL.md). It is run
as ffmpeg is, in a process of its own, so that the server links none of it:

- `tonality-prores-raw probe <movie>` writes one JSON object, `{ "tracks": [ … ] }`: each ProRes RAW video track's
  `id`, `codec` (`aprn` or `aprh`), `width`, `height`, `timeScale`, `frames`, `duration` and `frameDuration` (in the
  time scale), `matrix` (the track header's, QuickTime's fixed point), and `first`, its first frame's header.
- `tonality-prores-raw decode <movie> [--track ID] [--from N] [--count N] [--step N] [--eighth] [--cpu]` writes the
  frames to its output, each as `PRRF`, a 32-bit little-endian length, a JSON object (`index`, `width`, `height`,
  `damaged`, `header`; or `index` and `error`, with a size of 0), then `width × height` 16-bit little-endian sensels,
  row by row, as stored: linear, black and white as the header says.
- A header is `version`, `vendor`, `width`, `height`, `pattern` (`RGGB`, `GRBG`, `GBRG` or `BGGR`), `black`, `white`,
  `crop` (`left`, `right`, `top`, `bottom`), `wbRed`, `wbBlue`, `matrix` (camera RGB to XYZ, D65, row by row), `gain`
  and `colourTemperature`.

It decodes on the GPU where it can, else on the processor. On the owner's server the decoder takes 4224 × 3024 frames
at about 130 a second on the GPU and 39 on the processor; the program adds each frame's copy back from the GPU and
through the pipe.

**A ProRes RAW clip is developed once into a film**, and is that film from then on (with module `video-formats` and
the program; `tonality_video::ffmpeg::prores_raw`):
- **The develop** is a take's at full size (`tonality_capture::prores`, `develop::SensorDeveloper`): each frame's
  sensels cropped to start on red, Tonalité's ingest on them at the frame's own levels (normalisation, highlight
  reconstruction, RCD), and the HLG output through the frame's matrix (camera RGB, white-balanced, → XYZ: the
  iPhone's and the Blackmagic app's frames arrive white-balanced; other factors are folded into the matrix) and its
  gain, as a take's frame is. So a ProRes RAW clip and a take from the phone come out alike. RCD's border of three
  sensels is left out, as a take's is.
- **The film** is 10-bit HLG at the movie's own rate (a fraction, as its time scale says), HEVC on the GPU where the
  worker encodes it (`.mov`, constant QP 18) or AV1 (`.mp4`, CRF 20), with the movie's sound, in the worker's cache
  (`video/prores-raw/<key>`), never beside the movie: a folder of films is read only. A frame the decoder can't read
  is the frame before it again, so the film keeps its length and its sound stays in step. It is as the sensor stored
  it: the clip's own turns stand it up, as they do any clip's.
- **Making the clip's preview develops it**: `POST …/proxy` on a ProRes RAW clip with no film yet develops it (four
  fifths of the preview's progress), then makes the preview from the film. Everything else (posters, the grade's
  still, renders, steadying, a timeline's export) reads the film in the clip's place (`as_developed` in the worker),
  and before there is one says to open the clip's page.

`tonality-capture prores-raw <movie> --out FILE` runs the same develop from the command line (the take's options:
`--codec`, `--crf`, `--frames`, `--exposure`, …) and says where the time went. On the owner's server, at 4224 × 2240
on the GPU with NVENC, it develops about 27 frames a second, where it developed 12.5:

- The ingest keeps its textures from one frame to the next (`tonality_engine::ingest::Scratch`). Making some thirty
  anew for each frame, 600 MB of them, took 27 ms on the calling thread, and the GPU, which clears a new texture,
  27 ms for passes that take 8. A take's full size gained as much: 26 ms a frame at that size, from 61.
- The sensels go up as they come, 16 bits each, the crop to red being where the upload starts: 5 ms, from 8.
- Three frames are on the GPU at once (`SensorDeveloper::begin` and `finish`), so it works while the calling thread
  uploads the next frame and reads the one before.
- Three decoder programs run at once, each on a third of the frames (`--from`, `--step`). One program gives about 16
  frames a second at that size, most of it the frames' way back from its GPU and through its pipe.

The calling thread now spends about 22 ms on a frame, half of it reading the picture back, and waits in turn for the
decoders and the encoder, which share the GPU with the develop. The pictures are the same to the code:
`a_sensors_frames_develop_to_the_same_bytes_as_before` holds the develop to the bytes it gave before, on the four
Bayer patterns, for frames in flight together.

`tonality-capture`'s `a_prores_raw_movie_develops_from_the_decoders_frames` runs the develop with a stand-in for the
program (a script writing its protocol): every frame there, one it can't read as the one before, each the colour it
was, at the movie's rate; and `a_sensors_mosaic_of_one_colour_is_that_colour_on_every_pattern` holds the develop to
one colour on the four Bayer patterns.

The worker's `apple_log_renders_into_hevc` renders a film taken for Apple Log 2 into HEVC and reads it back (HEVC,
`hvc1`, 10-bit, HLG, with its sound); `a_take_from_the_phone_develops_beside_its_mosaic` also develops a take into
`developed.mov` where the GPU encodes HEVC. `web/scripts/video-formats-smoke.mjs` renders a clip in HEVC from its
page, develops a take into `developed-half.mov`, exports a timeline in HEVC and has a paired phone render one; where
there is no encoder, it checks that HEVC is refused and not offered (dev/release-check, profile `video`).

## ffmpeg in the image

A separate program, never linked (ONE-SERVER.md, "Licensing, carried over"). The image builds ffmpeg 7.1.3 from its
release, pinned by SHA-256 (its signature checked against FFmpeg's release key when the pin was taken), as LGPL: no
`--enable-gpl`, no `--enable-nonfree`, no x264 or x265, and the build stops if its configuration says otherwise. With
it: dav1d and SVT-AV1 (BSD), Debian's; `--disable-autodetect`, so nothing else is picked up. Its licence goes in
`/usr/share/doc/tonality/ffmpeg/`. Only a build with `video` has it (`--build-arg VIDEO=1`, which the installer passes
with the module; the `ffmpeg-0` stage is empty); the core image is unchanged. The dev image takes Debian's ffmpeg,
for development only. With `video-formats` (`--build-arg FORMATS=1`, which the installer passes with the module), the
same ffmpeg is built with the GPU's HEVC encoders: NVIDIA's codec headers (MIT, Debian's `libffmpeg-nvenc-dev`; the
driver's own encoder library is loaded when it runs, the container toolkit passing it in with the `video` capability,
which the image asks for) and VA-API through libva (MIT), with Mesa's and Intel's VA-API drivers in the image. The
build checks that both encoders are there, and still that nothing is GPL or nonfree.

## The pages

**Home**, with `video`: two zones, **Photos** and **Videos**, each with a word on what developing means there, and
each opening its page; Glossary and Settings at the top, as now. The Photos page is today's Home. Without `video`,
Home is the Photos page, unchanged. Everything follows STYLE.md: designed at 390 × 844 first, the kit's controls, the
tokens.

**Videos**: Takes (from the phone: each take, developed or not, and **Develop**), and Clips (the library, below),
each opening its page. With `video-editor`, Timelines and **New timeline** above the clips.

### The library

The clips are browsed as photos are: **Folders**, one level at a time as they are filed (dated folders newest first,
then the others by name; a phone's take marked as such), and a folder's films are read (keyed and probed) as it
opens, those of that folder only, the page asking again for that folder alone while they are. **All clips**: the
clips the server knows, the latest first, a page at a time (**Show more**), found by words in their path or camera
and filtered by their tags, each tag's values counted among the clips with the other tags chosen. The browser opens
where it was last left on this device, the tab and the folder (`ClipBrowser.svelte`, kept in the browser's storage);
a timeline's **Add a clip** opens where it was last left for that timeline, else where it was last left anywhere, so
the next clip from the same folder is two taps. Its tiles take as many columns as its width holds.

**Scan the library** is the server's choice, off at first: on, every film of every folder not known yet is read in
the background (four at a time, the keys kept every 10 s), so every clip is known and can be filtered; off, the
clips known are those of the folders opened. Turning it off stops the scan under way, and what it found stays known.
While it is on, the page asking starts a scan again at most every ten minutes, for films that arrived since. Either
way, the clips known before are known at once when the server starts, from the keys and probes it kept, without
reading a film. A scan reads a film again only where it has changed, or its colour couldn't be told: not because
its probe is older than this server's (`media::PROBE`), which would read the whole library again for a little more
(the make, worked out from the camera's model meanwhile). Opening a folder reads its films with an older probe
again. A phone's take and a develop name their films, which are read on their own: no
lookup scans. A film linked into a folder is one of its films; a linked folder isn't followed.

Each clip's **tags** (`media::Tags`): make (as the file says, `com.apple.quicktime.make` and the like, else as its
model or brand tells), camera (its model), orientation (as shown, stood upright), resolution (by the long edge),
frame rate, length (under 10 s, to 1 min, to 5 min, over), colour, and the year it was recorded.

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/video/library` | `{ scan, known, scanning, folders }`: the choice, the clips known, the scan under way (`{ done, total }`), the folders by name (`index`, `name`, `phones`: the videos folder, `[devices] videos`, as *Videos*, with `phones` true, since the phone's takes are filed there beside whatever else is kept there, each take marked `take` in its listing); with the scan on, a scan is started if none is under way and none ended in the last ten minutes |
| PUT | `/api/video/library` | `{ scan }`: the choice kept, the server's; on, a scan starts; off, the scan under way stops |
| GET | `/api/video/folders/{root}/list?dir=` | One level: `folders` (`name`, `take`), `films` (`name`, `size`, `clip` once read, `unreadable`), `pending` (films being read, in the background), `truncated` (past 5,000) |
| GET | `/api/video/clips?offset=&limit=&q=&make=…` | A page of the clips known (`limit` 120 by default, at most 500) with each tag asked for (`make`, `model`, `orientation`, `resolution`, `rate`, `length`, `colour`, `year`): `clips`, `total`, `facets` (each tag's values and counts), `known`, `scanning` |

**Immich's copies** (module `immich`, `crate::immich_copies`; the owner's decision, 2026-12-15). Immich makes a
thumbnail of every film it imports and, with its usual settings, a 720p encode. Where it has them, they are what is
shown rather than the server making its own: a clip not edited is shown by Immich's thumbnail (its first frame,
`…/poster` without `at`), and a clip plays from Immich's encode (`POST …/proxy` answers `{ state: "ready", upright:
true }` at once, and `…/proxy.mp4` relays Immich's playback, by ranges). Immich's encode plays upright, so the page
turns it by the edit's own turns alone. What is graded is always the server's: a poster at a time or through an edit,
and every render, come from the film itself. Immich's encode of an HDR clip is its own SDR, and of a log clip flat,
as the server's own proxy of one is.
- A film is found in Immich as the person asking, with their key, so what they can't see there isn't shown either.
  A film in a root is found by the path Immich gives it (the root's `immich_prefix`). A folder of footage Immich
  scans under a path of its own is found without one: by the film's name, then the asset whose path ends with the
  film's path in the folder (dated folders make that one); the folder's place in Immich is then known, and the next
  film is asked by its path.
- An encode is told from the film itself by the size Immich's playback gives: a film Immich plays as it is has no
  encode, and gets the worker's preview. A film Immich doesn't have is asked about again after ten minutes, as it may
  have imported it meanwhile.
- A photo not edited is shown by Immich's thumbnail in the same way (`…/thumb`): its preview, for a tile of 480.
- **A browser that can't show Immich's encode plays the server's own** (the owner's report, 2026-12-21: Play did
  nothing on a timeline in Chromium on Linux, where a phone and Firefox played it). Immich's encode is of the kind
  Immich is set to make (H.264 or HEVC, with AAC). A Chromium without that decoder plays such a film's sound and not
  its picture, and reports nothing: the film loads, says it can play, its time moves, it seeks at once, and no
  frame of it is ever shown. The page tells it by what came (`web/src/lib/modules/video/copies.ts`, `soundOnly`: a
  film with data whose picture has no size), and asks for the server's own preview by name: `POST …/proxy?own=1`
  and `GET …/proxy.mp4?own=1` are the worker's AV1 preview whatever Immich has, made when first asked, and played
  turned as the clip is (the server's own is not upright). The timeline's page and the clip's both do so; the
  timeline's lets go what the device held of the encode. The browser keeps that it is one given the server's own
  (`localStorage`, `tonality.previews.own`), and asks for it from the start from then on. Where the server's own
  has no picture either, the page says "This browser can’t show this clip’s picture" and the sound plays on, the
  clip's still over it. An encode the browser refuses outright (a media error) is replaced the same way, for that
  clip alone. The diagnostic log says what the browser says it plays (`this browser says it plays: …`) and each
  film that came with no picture. Test: `web/scripts/video-copies-smoke.mjs`, `scripts/copies.test.mjs`.

**A clip**: the player, the clip's length (**Set in**, **Set out** at the playhead), **Rotate** (a quarter turn),
**Sound** (Level, Mute), **Grade** (the frame under the playhead opened in the photo editor, as on the phone), and
**Render** with its progress, then the movie to play or download. With `video-steady`, **Steady**.

*Built in step 3.* **One player for a take and a timeline** (the owner, 2026-12-21, from the phone: docs/PEER.md P-34):
the clip plays in the timeline's own viewer (`cut/Viewer.svelte`) over a timeline of the clip alone, whole, in its
own shape, with the clip's edit as the server keeps it (its grade, level and mute); a tap on the picture plays or
pauses. Under it, the timeline's strip (`cut/Tracks.svelte`, `fixed`) of that clip, one clip tall with its sound,
and its playhead: a drag across it seeks, a pinch scales the time, a scrub held still zooms in fine; nothing on it is
chosen, trimmed or moved. There is no Play button, time or slider; the in and out stay marked under it. The viewer
plays Immich's own encode of the clip where Immich has one (module `immich`; below), else the worker's AV1 preview
(made once per clip, 720 lines at most, by ranges), turned as the clip is, and its **graded preview** once there is
one (below); paused, the graded frame under the playhead (the worker's poster, through the clip's edit). "Graded
frame", the switch that showed the graded still over the paused player, is gone: the grade plays. **Grade this frame** opens the frame under the playhead in the photo editor at the clip's grade as it stands,
whose way back is the clip, where the frame's edit is kept as the clip's grade and the frame thrown away ("A clip's
grade"). A grade can also be a **Paste look** (a look copied in the photo editor, its sections onto the clip's grade, or onto the
default edit where it has none) or a **preset**, applied as it is chosen; **As it came** takes it off. On a wide
screen (from 1280 px) the player takes the room, as tall as the screen allows, and the tools sit in a column beside it.

**Graded previews** (the owner, 2026-12-21: "the grade shows in the viewer"; P-34). A graded clip plays graded on
its page and in a timeline's viewer, on the storyline and on the lanes, its LUT and colour stock with it. The server
makes it: `POST /api/video/clips/{key}/graded` (a body `{ grade }` for a timeline piece's own grade, a storyline
item's or a lane video's) answers where it stands, `{ state, version }`, starting it when there is none, and `GET …/graded/{version}.mp4` is the film, by ranges.
It is the proxy's size and encoding (AV1, SVT-AV1 preset 10, CRF 32, 720 lines), every frame of the file run through
the worker's `Developer` exactly as a render runs it (`video::graded`: linear in, the grade for an HLG screen, the
turn, the steadying, the grade's crop and straighten, back to HLG), with the file's sound as recorded: the page sets
the level and mute, and its in and out, so changing those makes no new one. It is named by the rest of the edit
(`graded_version`: the clip's key and its grade, turn and steadying, hashed), so a changed grade is a new name and a
new film; the worker keeps three per clip and removes the older. Made one at a time, the GPU taken frame by frame as
an export takes it, so a poster or a photo asked meanwhile waits a frame, not the film. The viewer
(`cut/graded.svelte.ts`) asks for one for each video whose edit grades or steadies it, plays it once it is ready
(already turned and cropped, so laid in its box as the clip's frame through its edit is), and until then, or where
it can't be had or played, plays the ungraded preview with the graded stills over it when paused, as before. A
browser that doesn't play AV1 is never asked to. A clip whose edit grades nothing has none, an identity grade's
too (`{ state: "none" }`). The timeline's clip store
keeps the ungraded previews only, so a graded one plays from the server. **Why on the server:** the browser can't
grade a playing film to match the render. A `<video>` element gives WebGPU the picture after the browser's own
colour handling, which tone-maps an HLG or log film to the screen in its own way, so the develop would start from
other light than the render's `VideoPass::to_linear`; and the photo develop has no per-frame path for video. The
render's own develop, run once per grade, is what the export is, LUTs and stocks included, on every browser and on
an iPhone without WebGPU or the battery for it. The cost is the encode's time and the disk of a second proxy per
graded clip, made again when the grade changes. Test: `web/scripts/video-player-smoke.mjs`.

**A timeline** (`video-editor`): the phone's page (`VideoEditor.swift`, the owner's layout of 2026-12-16) in the web's
kit, agreeing with it in its layout, order, words and icons (the owner, 2026-12-17: "Use the phone's design as
reference"; UI.md, "The timeline page agrees with the phone's"). It never scrolls; from the top:
- **The bar:** back, the timeline's name, the gear (Timeline settings) and ⋯ (Rename, Exports, Delete this timeline).
- **The picture**, in the timeline's own shape, as large as the rows leave it, with no controls: a click or tap plays or
  pauses (`cut/Viewer.svelte`). The clips' previews are kept on the device (**the clip store**, `cut/clipstore.ts`):
  each is fetched whole, in pieces of 1 MB, the clip under the playhead first, then those after it, then those
  before (`cut/clipplan.ts`); a move of the playhead re-orders what is left, and nothing kept is fetched again. A
  clip whole on the device plays from there (a `blob:` address), so the playhead put anywhere plays at once, with
  no line; one still coming plays from the server as before, and while it does on a slow line the store waits.
  The previews stay in the browser's Cache Storage between visits (in memory, for the visit and 256 MB at most, where the page
  has none: a plain `http` address), each under its version (the preview's `ETag`: one made again is fetched again),
  2 GB at most, the clips wanted longest ago let go first. A thin line along the foot of each clip on the tracks
  says how much of it is here. A copy the browser won't play is left for the server's; `?clips=server` in the
  page's address leaves the store out.
  The picture is laid as the export composes it (`cut/compose.ts`, `layers`): the lanes under the storyline, the
  farthest first, the storyline, then the lanes over it, low to high, so a clip on a higher lane covers what lies
  under it, at its opacity and in its place. A clip whose film has no frame yet is black in its own place, then
  its still, then its film: what lies under it is never let through meanwhile. A silent clip of which nothing is
  seen (a film over it covers the whole frame, opaque: `veils`) rests, and starts running a second before it is
  seen again. One still heard plays on under the other for its sound, and is not the clip on screen: the clock
  keeps to the film that covers it, which plays as a film plays alone (its speed untouched, never sought), and the
  one under it is nudged to the clock, unseen, as a sound apart is (`leading`; it led once, being the one heard,
  and the film on screen was hurried, fell behind and was sought as it played: the owner's recording, 2026-12-25).
  Its speed is left alone while it is within 0.08 s of the clock, and changed in few steps past that, so under a
  film that keeps the page's time its sound plays untouched. Where the film on screen stalls, the clock stands
  with it, and after a moment the sound waits too; stopped so, it goes on from where it stands. A clip sought for
  having strayed keeps its film on show as it goes (its still, of where playing began, came back over it at each
  such seek). Smoke `video-lanes-smoke.mjs`, on a page that stands in for the phone.
  On a phone's browser (iOS) one film is heard at a time: a film that is heard, asked to play, pauses
  any other that is heard and holds the page up; there the loudest clip under the playhead is heard and every
  other plays muted (`cut/player.svelte.ts`, `single`), so two clips' sounds are not mixed on the phone's page as
  the export mixes them.
  Once a tap has let the browser run it, the sound is mixed in the page (`cut/mixer.ts`, Web Audio): each film through
  a gain of its own, its clip's level with its piece's own added ("A piece's own level") through its fades (each piece
  is a film of its own, so a piece's level is heard only while it plays) (on an iPhone, where a film's own `volume` can't be set, the
  only way its level is heard), into one mix. A film it can't take (no Web Audio, or a film from another site) is
  heard as before, unmeasured.
- **The level meter**, beside the timeline (since 2026-12-23, the owner: "left of the timeline, not the video
  player"; beside the picture before), on the side away from the hand the controls are for (Settings, Handedness): the mix's left and right as it plays, in dBFS from −60 to 0 (`cut/LevelMeter.svelte`, `cut/meter.ts`),
  each bar's peak held 1.5 s then falling at 20 dB a second, the bar in the warning colour over −6, a mark lit where
  the sound reached full scale (until tapped), and the higher held peak in figures. Dimmed, with a word on why, where it
  can't read the whole sound. Between it and the tracks, the chosen piece's Level, upright (below).
- **The transport:** Undo, Redo, the time ("0:06.50 / 0:26.37"), Play, Full screen, History and Export (its progress
  in its place while it runs).
- **The picture as large as the page allows** (the owner, 2026-12-23: "always favour the biggest player possible"):
  its row grows up to the picture's own height at its width before the timeline takes more than its minimum (10 rem
  upright, 9 rem on a phone on its side, 13 rem on a computer); where the width holds the picture back, as on an upright
  phone, the timeline takes the rest. CSS grid gives the bounded row its limit before the `1fr` one any more.
- **Full screen** (Full screen, or F; F or Escape leaves): the picture's area covers the screen, with the browser's own
  full screen where it has one for a page (a computer, an iPad, Android) and the window alone on an iPhone (the Home
  Screen web app's whole screen). Over it, Play or Pause, the time, the playhead as a slider and a way back; they stay
  while paused and hide 2.5 s after the last move while playing (a move that doesn't move, as a browser repeats under a
  still pointer, doesn't count). Smoke `video-layout-smoke.mjs`, at three sizes.
- **One status line:** where the timeline stands ("0:26.37 · 3840 × 2160 · 60 fps"), Saving…, an export's stage and
  share, another device's change merged ("Also changed on another device: those changes were added to this one.") or
  kept apart ("Changed on another device too: choose what to keep", opening History, which says what clashed).
- **The tools:** + (Text, Import from your server, Import from takes), Edit clip (the chosen clip's own page, or a
  title's words and look); then Transform, Cut the clip at the playhead, Separate the clip's sound (or bring it back),
  Remove: each acts on what is chosen, and waits for it.
- **The timing row**, while something is chosen: Speed (a clip's: ¼×, ½×, ¾×, 1×, 1.5×, 2×, 4×; the slow ones as fractions, the owner's call of 2026-12-17), Fade in, Fade out, each a menu; the
  Transform row instead while that tool is on (`cut/TransformRow.svelte`).
- **The Level slider**, while a piece with sound of its own is chosen (`cut/gain.ts`): that piece's own level in the
  timeline (`gain_db`, `muted`: "A piece's own level"), on top of its clip's, −40 to +12 dB with Off (muted) below,
  0 dB at a double tap; heard at once as it moves, kept when let go as a change of the timeline, as a speed or a fade
  is (one step of its Undo, one version). Upright, beside the level meter on its inner side, between it and the tracks,
  and as tall as it (the owner, 2026-12-28: "place the volume slider next to the audio meter"; a row under the timing
  row before, which pushed the timeline down as it came): "Level" over its track and the figure under it ("−6.5",
  "Off"; said whole, "−6.5 dB"), the control's width and 44 px to a finger (`Slider`'s `orientation="vertical"`). A
  drag on it takes no gesture of the browser's, so it never scrolls the page; the finger moved off to either side
  gives the finer gain, as moving up does off a row. Its place beside the meter is kept while nothing with sound is
  chosen, so the tracks keep their width and their place as it comes and goes; the meter's ticks and the slider's dB
  are different measures (the mix's level, a piece's gain) and are not lined up. Where the clip itself has a level (its
  page's), the slider's name notes it ("Level · File −6 dB"), as it says how many pieces move ("Level · 3 pieces");
  its column has room for "Level" alone. Several pieces chosen move together: the slider shows the first one's level
  and each other moves by as many dB from its own; Off mutes them all, and leaving Off brings them back. Smoke
  `video-layout-smoke.mjs` (on an iPhone's page, by touch) and `video-audio-smoke.mjs`.
- **The waiting area**, while something waits: what the + menu chose, each piece dragged onto the timeline (held first
  on a touch screen), or clicked to go into the storyline or over it at the playhead.
- **The timeline** (`cut/Tracks.svelte`): the lanes over the storyline, the storyline, the lanes under it and the sounds
  apart, under a playhead fixed in the middle; the full width at the bottom, taller on a big screen.

On a phone on its side or a tablet the picture sits on the left with the rows beside it; on a desktop (from 1024 px)
the rows go under the picture. With a mouse and keys: a drag on the timeline's background scrubs, a scroll across
scrubs and up and down scrolls the rows, ⌘ or Ctrl with the wheel (or a pinch) zooms; a click chooses and ⇧-click adds
to those chosen; space plays and pauses, ← and → step a frame (with ⇧, a second), Delete removes what is chosen, ⌘Z
and ⇧⌘Z undo and redo, Escape lets go. Every change is applied with the phone's operations (`cut/model.ts`, its
CutTests in `scripts/cut.test.mjs`): shown live while a bracket or a block is dragged, kept when it is let go, as one
step of undo and one version. Import from your server opens where it was last left for the timeline. Import from
Files (the owner, 2026-12-17: "The server should get an upload route") sends a film or a picture from this computer,
picked or dropped anywhere on the page, its share sent on the status line; once in, it waits as any piece does, a
picture going into the storyline or onto a lane. The phone's Import from Photos has no web counterpart. The settings
are those this server reads: the frame (the phone's shapes and long edges, or a custom size), the frame rate, how a
clip of another shape meets the frame (`fill`), and the export's codec (this device's choice). Exports lists the
timeline's exports as the server keeps them (below), the newest first; History shows each on the version it was made
from ("Exported · AV1 · 0:26", Play and Download).

**Imports from a browser** (`POST /api/video/imports?name=&day=`, modules `video-editor` and `devices`, said by
`/api/capabilities`' `videoImports`): the file is the body, its size in `Content-Length`, streamed to the videos
folder's `.incoming` as it arrives, never held whole. It is filed as the phone's imports are: take `imported`, under
the day it was taken (`day`, the browser reading the file's date; today where absent), by its own name made one a file
may have here (letters, digits, `.`, `_`, `-`), and counted toward the phone footage's allowance; with footage in
Immich, it goes to the person's Immich under its own name instead. Only the films (`.mov`, `.mp4`, `.m4v`, `.mts`,
`.m2ts`, `.mkv`) and pictures (JPEG, HEIC, PNG, TIFF, WebP, a RAW) this server reads are taken. Refused with a
sentence: another type (`415`), past `[devices] footage_limit` (`413`), no room once the allowance and `[devices]
videos_reserve` are counted (`507`), a name already imported that day (`409`). Answered `201` with `{ key, kind:
"video" | "picture", name, day, path }` (`immich`, the asset, where it went there): a film is a clip at once, a picture
known by its key (`/api/video/timelines/{id}` no longer names it missing).

**A timeline's exports** are kept with its versions (`versions::Export`, in the same record, so they outlive a restart
and every device sees them): each with the version it was made from (`node`; a version exported from is never amended
or squashed after, so the film stays what it is; deleting the versions after one takes their exports from the list),
when, the codec, the frame (`width`, `height`, `fps`), its length (`duration`) and the film's name, 50 at most.
`GET /api/video/timelines/{id}/exports` (and under `/api/device/library/`, its `download` then under that path):
`{ exports: [{ id, node, created, codec, width, height, fps, duration, file, state, download?, bytes?, progress?,
message? }] }`, the newest first, `state` `exporting` (with `progress`, 0 to 1), `ready` (with `download`), `failed`
(with `message`) or `gone`. The film waits in the worker's outbox, which keeps one a day: one no longer there is
`gone`, without a `download`. `GET …/exports/{job}/file` (`?download` as a file) serves it by ranges from the kept
record, so a film made before a restart is still found. A day is enough (the owner, 2026-12-17): an export can be
made again from its version, and the finished film is kept wherever it was downloaded to.

## Send footage

*Asked by the owner on 2026-12-17: "I usually shoot on my phone or my cameras, bring the footage over to a laptop, and
there I push it to my server using a shell script I wrote. If I can have a small utility on my laptop, or through a
page that server publishes, and push the footage to the server that way and edit it on either the phone or the
laptop, that would be ideal." The page first; a command-line tool later, on the same routes. Built:
`crates/api/src/push.rs`, `web/src/lib/modules/push/`, the page at `/send`; the tool, `tonality-send`, on 2026-12-27
(docs/SEND.md).*

**Send footage** (modules `devices` and `video`, photos with `intake`, into the photo folder Settings → Storage chooses, at first the root `[push] photos` names or else the editing folder; `/api/capabilities`' `push`, linked from Home)
takes a folder from a computer — a camera's card, the phone's library drive, any folder — dropped on the page or
picked with a folder picker. It asks the server first what it already has and shows a plan ("2 photos, 1 video, 1
phone take to send · 4 already here · 1 not readable here · 2 left out"), with each file's place in a list that
opens ("Where each file goes", by folder). **Send** sends the files three at a time (photos, films and takes first,
then the sidecars that go beside them), with each file's share and the whole's; **Pause** stops, and **Resume** goes on
where each file stopped, even after the page was closed and the folder chosen again. At the end it says what was
sent, what was already here, and what was refused and why.

**From a computer's Terminal** (2026-12-27; docs/SEND.md): the same, without a browser, by `tonality-send`, a POSIX
shell script the server hands out with its address in it. The page's *From a computer's Terminal* → *Set up a
computer…* shows one line (`curl -fsSL <server>/api/device/send/install | sh -s -- <code>`) that installs it and pairs
the computer; once given library access in Settings → Devices, as a phone is, then `tonality-send list` numbers the cards and drives plugged in,
`tonality-send --dry-run 1` shows the server's plan per kind and folder, and `tonality-send 1` sends it, resuming where
it stopped when run again. It replaces the owner's rsync script: the same routes and rules as the page, as a paired
device (below, "Who").

**Where each file goes** (the server decides, from the list alone and the storage settings, "Storage settings" below;
the client never names a folder). The examples are the configuration's, which stand until a scheme is saved:

| What | Told by | Filed |
|---|---|---|
| A photo (a RAW, JPEG, HEIC, PNG, TIFF: what the editor opens), anywhere but the phone's `Pictures/` | its name (`tonality_raw::formats::is_editable`) | the photos' folder (`photos`: at first the root `[push] photos` names, else the editing folder, `intake`), by its scheme on the day it was taken: `2026/12.December/2026-12-17/DSC_1234.NEF` with `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}` |
| Its `.xmp` (`DSC_1234.XMP`, `DSC_1234.NEF.xmp`) | the photo of that name in the same folder | beside the photo, named after it where the photo was renamed (`DSC_1234-1.XMP`) |
| A camera's clip (`.mov`, `.mp4`, `.m4v`, `.mts`, `.m2ts`, `.mkv`; ProRes RAW in a `.mov`) | its name (`library::is_film`) | the videos folder, in the day's own folder (`clips`: at first `[devices] videos_template`), by its own name: `2026/12.December/2026-12-17/C0001.MP4` (the owner's script's layout: no take folder) |
| Sony's clip sidecar (`C0001M01.XML`) | the clip whose name it starts with, in the same folder | beside the clip |
| The phone's take: a folder with a `mosaic.json` (`Takes/run-<yyyyMMdd-HHmmss>-<name>/take-NN/`), every file in it, `ref/` and all | the `mosaic.json` | as the phone's own take uploads file it (DEVICES.md, "Footage"): `<the run's day>/<run>/<take>/…`, on the day the run's name says; a take's `developed….mp4` goes to Immich where footage goes there |
| The phone's films (`Videos/…`) and pictures (`Pictures/…`, named by their keys) | the phone's library: a folder holding `Takes`, `Shots`, `Pictures` or `Exports`, at the top of what was chosen or one down | as the phone's imports are: the day's `imported` folder (a picture known by its key, `device-pictures`, so a timeline naming it finds it), or the person's Immich where footage goes there |
| The phone's panorama: a folder with a `panorama.json` (`Shots/pano-<stamp>/`), every file in it | the `panorama.json` (the deepest such folder; deeper than a take it is in) | whole, into this server's own storage, `<[server] state_dir>/panoramas/<pano-…>/…`, which no library's scan reads (Immich scans the photo folder and the videos folder); merged there into one DNG, filed as a photo (below, "Panoramas") |
| The phone's shots and merges (`Shots/<kind>-<stamp>/…`, `merged.dng`) | the phone's library | photos, as above |
| The phone's exports (`Exports/…`) | the phone's library | as a camera's clips; offered, **not ticked** ("Exports from the phone") |
| The card's `MEDIAPRO.XML`, a `THMBNL` folder, hidden files (`._…`, `.DS_Store`) | their names | left out, never sent |
| Anything else | | not readable here, never sent |

- **The day.** A photo's DateTimeOriginal, else its or a clip's CreateDate, read by ExifTool once the file has arrived
  (the image has it); else the day of its modified time on the computer, which the page sends. The plan shows the
  modified day's folder; a photo whose own date differs lands under its own, and is found there when sent again.
- **Already here.** The same name and size in the folder it would be filed in is already here, and skipped (rsync's
  rule in the owner's script); so is a file this page filed before, wherever its own date put it (kept by its name,
  size and modified time). The same name with another size gets `-1`, `-2` … before its extension, never replacing
  the one there. A take's file of the same name and another size is refused, as the phone's are: a take's files
  don't change names.
- **Names** are cleaned as the browser's imports are (`footage::kept_name`: letters, digits, `.`, `_`, `-`), so a
  camera's own names stay as they are; a take's must already be such names.
- **Room.** Asked before anything is sent and again as each file starts: the videos folder keeps `[devices]
  videos_reserve` free, a file is at most `[devices] footage_limit`, and the phone's own footage (its takes, films and
  pictures) stays within the phone's allowance; a camera's clips count only against the disk. The editing folder holds
  at most its `intake_limit` photos (0: no limit; another photo folder has none): past it a photo is refused, and nothing is removed to make room (the
  page's single upload removes the oldest exported photo; a folder sent at once would empty it). Each is said with a
  sentence ("There isn't room for it in the videos folder: it needs 3.1 GB, and 1.2 GB is left there, with 20 GB kept
  free.").
- **A photo folder a library keeps** (`[push] photos`, or chosen in Settings → Storage: a root Immich scans): new files are only added, by its
  template, never one there moved, renamed or replaced, and a folder the template names that isn't there yet is made.
- **Read-only footage.** `[video] folders` stay read only: everything goes to the videos folder, `[devices] videos`.
- **What a plan says** is where a file goes: each file's `folder` (the folder by the name the server gives it:
  `Library`, `Videos`) and `dest` inside it; a photo's upload keeps its plan's folder even if the settings change before
  it arrives. Its own date, read once it has arrived, may still move it to another day's folder.
- **Streamed, resumable.** Each file is sent in pieces (64 MB) appended where the file stands, as the phone's footage
  is (`footage.rs`), never held whole. Until its last piece it waits beside where it goes, on the same disk
  (`<videos>/.incoming/<id>.push.part`, `<photo folder>/.incoming/<id>.push.part`: no extension a library's scan such as
  Immich's reads, the file's kind kept in the upload's record), so filing it is a rename; one left
  unfinished goes after `[devices] keep_days`. An upload is named by who sends it and the file's path, size and
  modified time, so the same file chosen again resumes. A file of any size the disk takes is sent: a ProRes film of
  tens of gigabytes as a JPEG.
- **Panoramas.** (The owner, 2026-12-22.) A package is the phone's (tonalite-ios, the panorama capture): its record
  `panorama.json` (read by `tonality_merge::package::Package`), `motion.csv`, a mosaic DNG per direction and maybe each
  burst's kept frames (`001-main-b01.dng` …). Its folder's name and its files' must be plain (letters, digits, `.`,
  `_`, `-`, not starting with a dot), and it is sent with its own folder: a package chosen as the folder itself is
  refused ("choose the folder that holds it"), as a take is. Its day is the one its name says (`pano-20261220-…`), else
  its `panorama.json`'s. A file of the same name and size is already here; one of another size is refused, never
  replaced. Each file waits in `<state_dir>/panoramas/.incoming/` while it arrives. Once every file the record names
  (`Package::files`) is here the package is `ready`, and **merged on arrival** (the default) or **later**, when asked:
  chosen per upload (`panoramaMerge`, the page's "Merge each panorama into one photo as soon as all of it is here"),
  the package keeping the choice its first file came with, and changed afterwards (`PUT /api/panoramas/{id}`). The
  page sends each package's `panorama.json` after everything else of it: what the phone's merge decided
  (`merge.json`) is not a file the record names, and must be here when the package becomes whole (DEVICES.md, "The
  record goes last"). A file is remembered as sent by its kind, name, size and time, and a panorama's by its package
  and folder too: every package's files have the same names, and their frames the same size. The
  worker merges one package at a time, in the GPU's slot exports take (`POST /v1/panorama/merge`,
  `tonality_worker::panorama::merge_package`). The merge is filed in the photo folder as a photo is, on the package's day, as
  `merged_<package>.dng` (`-1` … where another of that name is there), and known by its key: **the master the phone
  edits in library mode** (`/api/device/library/assets/{key}/original`). The package stays where it is. Where it
  stands is kept in its folder, `.tonality.json`; it is its sender's, and their person's. The routes are below; the
  phone's in DEVICES.md, "Panoramas". Filing the merge needs module `intake`'s photo folder: without one it fails
  with a sentence.
- **More from a panorama.** (The owner, 2026-12-23.) That merge is the phone's picture. Once it is filed the page's
  **Panoramas here** (`Panoramas.svelte`, under the plan; the newest six packages of whoever asks) offers more
  from the same frames, each a photo of its own beside the first: **The same picture, larger** (the phone's merge
  drawn from the frames at their own size, with its size and how many times the phone's), **This server's own
  merge** (matched again here, its seams cut around what moved and blended across; it says
  that it is another picture, to compare with the phone's, and that it takes several times the memory and the
  time; flat, its lines kept straight, wherever the phone's is) and, for a wide capture the phone drew flat,
  **This server's own merge, on a cylinder** (it says that it takes less memory and is a smaller file, and that
  lines other than verticals bow toward the picture's edges). Each says the memory it needs
  before it is asked for, and the memory free; where that may not be enough it says so and can still be tried,
  the merge refusing itself with a sentence before it starts. Under way, a way shows its step and share, with
  **Stop**; made, its size and **Open** (the editor). The ways, their states and the routes' `way` are in
  DEVICES.md, "Three ways"; the worker's side is `POST /v1/panorama/merge { dir, out, way? }` and `POST
  /v1/panorama/ways { dir }` (what each way would make of a package and need, beside the memory free).
- **Known at once.** A film filed joins the video library (`clips_of`), as the phone's do; the library's scan finds
  the day's folders too, the videos folder being one of its folders.

| Method | Path | Purpose |
|---|---|---|
| POST | `/api/push/plan` | `{ files: [{ path, size, modified, day? }], panoramaMerge? }` (`path` inside what was chosen, its own folder's name first; `modified` in ms; `day` the computer's, `yyyy-mm-dd`; `panoramaMerge` `"arrival"`, the default, or `"later"`): `{ plan, files, counts, bytes, space, piece }`, below. At most 50,000 files |
| POST | `/api/push/uploads` | `{ plan, path, sha256?, panoramaMerge? }` (`panoramaMerge`: for a panorama's file, in place of the plan's): `201` `{ id, offset: 0, size, done: false, piece }`; `200` the same where some is here (resumed), or `{ offset: size, size, done: true, here: true, to, path }` where all of it is. `415` a file not readable here, `422` one the plan refused (its `why`), `404` a plan no longer kept (make it again), `507` no room now |
| GET | `/api/push/uploads/{id}` | `{ id, offset, size, done }`: how much is here |
| PATCH | `/api/push/uploads/{id}` | A piece at `Upload-Offset` (else `409` with `{ offset }` and the header where the file stands); the last files it: `{ id, offset, size, done: true, to, path, here?, key?, immich?, panorama? }` (`key` a film's clip; `immich` the asset where it went there; `panorama` a panorama's package as it then stands, below). `422` a file whose `sha256` didn't match, thrown away |
| DELETE | `/api/push/uploads/{id}` | Give it up: what arrived is removed |
| GET | `/api/panoramas` | The packages of whoever asks, newest name first: `{ panoramas: [package] }` |
| GET | `/api/panoramas/{id}` | One package (`id` its folder's name, `pano-…`) |
| PUT | `/api/panoramas/{id}` | `{ merge: "arrival" \| "later" }`: when it is merged, changed; to `arrival` while it is `ready`, it is merged now. The package |
| POST | `/api/panoramas/{id}/merge` | `{ way? }`: merge it now (`phone`, the default: the first merge), or make another picture of it (`larger`, `server`, `cylinder`, once the first is filed): `202` and the package (that way `queued`); `409` while files of it are still to come, while it is merging or merged that way, before the first merge is filed, or when there is nothing larger, or no cylinder, to make; `422` a record that doesn't read, or a way not known |
| DELETE | `/api/panoramas/{id}/merge` | Give the merge up, `?way=`'s or every one under way: the package (`cancelled`); `409` when none is under way |
| GET | `/api/panoramas/{id}/files/{name}` | A file of the package as it arrived (`name` may hold its folder inside the package), with one range where asked for (`206`, `416`), `ETag` its size and time |

A file of the plan: `{ path, size, modified, kind, state, ticked, day, name, to?, dest?, folder?, take?, package?,
merge?, within?, of?, imported, why? }`:
- `kind` `photo`, `video`, `picture`, `export`, `take`, `panorama`, `sidecar`, `unknown` or `skipped`;
- `state` `send`, `here`, `refused` (with `why`), `unreadable` or `skipped`; `ticked` whether it goes unless the person
  says otherwise (every `send` but the phone's exports, and their sidecars);
- `to` `photos`, `videos`, `immich` or `panoramas`, `dest` the path inside that folder (for Immich, the name it is sent
  as; for `panoramas`, `<package>/<name>`), `folder` that folder by its name here for `photos` and `videos` (`Library`,
  `Videos`; since 2026-12-26, "Storage settings");
- a take's file: `take` (`run-…/take-01`) and `within` (`ref`); a panorama's: `package` (`pano-…`), `within` (empty
  for the package's own files) and `merge` (`arrival` or `later`); a sidecar: `of`, the path of its photo or clip;
- `imported`: filed in the day's `imported` folder, as the phone's imports.

`counts` `{ photos, videos, pictures, exports, takes, panoramas, sidecars, here, refused, unreadable, skipped }` (those to
send, the takes and panoramas counted once); `bytes` what the ticked files weigh; `space` the videos folder's room (`footage::Space`);
`piece` the piece size. A plan is kept a day, in memory; the uploads made from it outlive a restart.

A package: `{ id, owner, merge, state, day, missing, files: [{ name, size }], progress, stage?, error?, result? }` —
`owner` who sent it (`device:<id>` or `web:<person>`); `merge` `arrival` or `later`; `state` `receiving` (files
still to come: `missing`, `["panorama.json"]` until the record is here), `ready`, `queued`, `merging`, `merged`,
`failed` (`error`, a sentence; started again with `POST …/merge`) or `cancelled`; `progress` 0 to 1 and `stage` the
merge's; `result` `{ path, key }` where the merge was filed (`path` inside the photo folder, `key` the photo's, `null`
where this server couldn't read it, `error` then saying so). A merge under way when the server stopped is `failed`.
Example: `contract/server/panorama.json`; the plan of one, `contract/server/push-plan-panorama.json`.

**Who.** The browser's session, as every `/api/` route: the page runs behind whatever guards the editor. A paired
device calls the same handlers under `/api/device/push/…` with its token and the `library` grant (DEVICES.md, "Send footage from a
computer"), mounted since 2026-12-22 for the phone's panoramas: its uploads are its own.
The Send footage tool (`tonality-send`, docs/SEND.md) is such a device, paired from the page and given the `library`
grant by hand in Settings → Devices. A package is seen and steered by whoever sent it and by their person, in the browser (`/api/panoramas`) and in
library mode (`/api/device/library/panoramas`) alike. The tool gives `sha256` for every file (the owner, 2026-12-27:
always; `--no-verify` none), checked before the file is filed. The page gives
none, so as not to read a file of tens of gigabytes twice.

### Storage settings

*Asked by the owner on 2026-12-26: a page in the server's settings where a user configures their destination folder
and storage scheme, kept for the phone to refer to, since "different servers will have different storage
configurations, and the clients must respect them". Their answers: per kind, each starting from what the server did
before; new arrivals only; the phone shows where files go, and filing stays the server's; Immich's administrator
alone changes them where there is sign-in. Built: `crates/api/src/storage.rs`, `web/src/lib/storage/`, Settings →
Storage (docs/UI.md, "Storage"); the phone's side is DEVICES.md, "Where files go".*

Where each kind is filed comes from the **storage settings** now, never from the configuration directly:

| Kind | Its folder may be | Until a scheme is saved |
|---|---|---|
| Photos (Send footage's, the editing folder's uploads, a panorama's merged DNG) | any photo folder but the clips' stills; one Immich files itself (`moves_files`) only where the configuration sends photos there already | `[push] photos`, else the editing folder; its `template` and `month_locale` |
| A camera's clips | the videos folder | `[devices] videos_template`, `videos_month_locale` |
| The phone's takes | the videos folder | the same |
| The phone's films and pictures | the videos folder (then `imported/`), or the person's Immich ("Footage in Immich") | the same |

- **What is saved:** for each kind set, its folder (by name), its scheme (a storage template ending in
  `{{filename}}`, as `tonality_template` writes it) and its months' language, in `<state_dir>/settings/storage.json`,
  written to a temporary file and renamed over the last (`store::write_atomic`), with a `revision` that counts the
  saves and, for each kind, the schemes it had before. A kind not set is the configuration's; `null` sets it back.
- **Read at every arrival.** `push` (photos and their plan's folder, clips, takes, the phone's films and pictures, a
  panorama's merged DNG), `footage` (the phone's takes and imports, `/api/device/footage`), `intake` (an upload into
  the editing folder: the photos' scheme where they go there, else the folder's own template) and the browser's
  imports (`/api/video/imports`) all ask `storage::scheme`. A change applies to the next file that arrives.
- **Nothing moves.** What was filed stays where it is: a photo sent before is still *already here* where it went (its
  record keeps its folder); a take begun under an earlier scheme goes on filling its own folder and is found there by
  its day and name (`footage::place` looks under each earlier scheme for its run's folder); a file of the phone's
  imports sent again is known where it was filed. Finding a shared photo by its date (`immich_source`) searches with
  the photos' scheme too.
- **Checked before it is saved** (`422`, a sentence, nothing saved): the folder is one of this server's for that kind;
  the scheme ends with `{{filename}}`, its folders hold only plain text and the date's tokens (`{{y}}`, `{{yyyy}}`,
  `{{yy}}`, `{{MMMM}}`, `{{MMM}}`, `{{MM}}`, `{{M}}`, `{{WW}}`, `{{W}}`, `{{dd}}`, `{{d}}`, `{{filetype}}`,
  `{{filetypefull}}`), and none leads outside the folder or into a hidden one (`tonality_template::check`); the
  language is one the months can be named in (`en`, `fr`, `de`, `es`, `it`, `pt`, `nl`). A folder Immich files keeps
  Immich's template; while the phone's films and pictures go to Immich, theirs isn't changed here.
- **Who:** anyone who can use the editor, and every paired device, reads them; the server's administrator saves them
  (an Immich administrator; anyone, without sign-in): `403` with a sentence otherwise.
- **Not set here:** panoramas' packages stay in this server's own storage (`<state_dir>/panoramas`), outside every
  library's scan.

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/settings/storage` | `{ revision, day, kinds, languages, mayChange, who }`: each kind this server takes as the device route has it (`kind`, `label`, `folder`, `template`, `monthLocale`, `path`, `example`, `immich`), with `setHere`, `configured` (the configuration's `{ folder, template, monthLocale }`), `folders` (`[{ name, immich, own }]`, `own` Immich's scheme where it files the folder) and `presets` (`[{ name, template, path, example }]`: By day `{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}`, By month `{{y}}/{{MM}}.{{MMMM}}/{{filename}}`, By year `{{y}}/{{filename}}`, All in one folder `{{filename}}`), every example for today |
| PUT | `/api/settings/storage` | `{ kinds: { photos?, clips?, takes?, imports? } }`, each `{ folder, template, monthLocale }` or `null`: the kinds named, set; the others as they were. Answered as `GET`; `403`, `422` as above |
| POST | `/api/settings/storage/example` | `{ kind, folder, template, monthLocale }`: `{ path, example }` today by that scheme, or `422` why it can't be saved; what the page shows as a scheme is written |
| GET | `/api/device/storage` | The phone's (DEVICES.md, "Where files go") |

## The order

Each step is a pull request. The history of tonality-nle's pieces comes with the step that needs them
(ONE-SERVER.md, "The history, piece by piece"); the research and the clean room come after these, as their own steps.

1. **This plan.**
2. **The develop's headroom.** *Done.* `Provided::headroom` → `DevelopParams::pipeline` w, as the phone's `Tone.swift`
   extends the shoulder; `Rendering::pack_for` takes it. The shader reads it only on a second pipeline
   (`override HDR` in `client/develop.wgsl`, built on first use): with the headroom a runtime value, the compiler
   folded SDR's constants differently and 37 of the 43 parity cases moved by one half-float step at white. With the
   override, all 43 are the same to the bit as before, and the browser's parity passes.
3. **`tonality-video` and module `video`, the clip.** ffmpeg (probe, decode, encode), the frame pipeline above, a
   clip's edit and its render as a worker job, the routes, the Videos and clip pages, Home in two zones, ffmpeg in
   both images. *Done.* The api's routes: `GET /api/video/clips` (now a page of the clips known, by their tags: "The library"), `GET
   /api/video/clips/{key}` (the clip and the person's edit), `PUT …/edit` (made sane, kept per person in the state
   directory), `GET …/poster`, `POST …/proxy` and `GET …/proxy.mp4` (`?own=1`: the server's own, where Immich's encode would be given; "Immich's copies"), `POST …/graded` and `GET …/graded/{version}.mp4` (the graded preview: "Graded previews"), `GET …/source`, `POST …/render` (a job answered
   at `/api/exports/{id}` and its events, as an export's), `GET /api/video/renders/{id}/file` (`?download=1`). Films
   are served by ranges and never compressed; the worker's carry an `ETag` (their size and when they were written). The folders: `[video] folders`, and `[devices] videos`; the installer
   asks for the first and mounts them read only at `/films/N`. The worker test renders a film ffmpeg makes;
   `web/scripts/video-smoke.mjs` drives the pages.
   - **3c, the grade's still.** *Done.* `POST /api/video/clips/{key}/still` keeps the frame, turned and not graded,
     as the worker's `VideoPass::to_linear` sees it, in a 16-bit PNG in **PQ** with its `cICP` (9, 16, 0, 1): PQ
     rather than HLG because PQ is a curve per channel, so the photo decoder's table reads it back exactly
     (`SourceSpace::Rec2100Pq`, 203 cd/m² its 1), where HLG's system gamma mixes the channels. The worker's test
     reads the still back within 0.2 % of the light a render develops. The stills are kept in `video/stills` in the
     state directory, a root of its own ("Video stills") so their sidecars can be written. Until 2026-12-26 the clip's
     edit named its still (`still`, an asset key) and the api read the grade from that sidecar; since, the frame is
     a picture to grade on and the grade is the clip's settings ("A clip's grade"), an old edit's still read until
     its grade is first saved.
4. **Developing a take.** *Done.* `nle-shaders` and `nle-develop` with their history, as `tonality-capture` and
   `tonality-capture-shaders`; the worker's job, the phone's route, Develop on the Videos page ("A take's develop").
5. **The phone's offload.** *Done.* A take's clips, a render through the phone's edit, the job polled, its movie by
   ranges (the routes above marked step 5), and a pull request to tonalite-ios that documents them for the app, with
   the phone's heavy work that has no route yet.
6. **`video-editor`.** *Done.* The timeline model, the worker's export, the api's timelines and their export, the
   phone's export route (`capabilities.video.timelines`), the timeline page and Timelines on the Videos page, the
   module in the build and the installer ("Timelines").
7. **`video-steady`.** *Done.* The phone's two steadyings, ported ("Steadying"): the analysis and the warp, the
   worker's measuring job, the api's route and the phone's (`capabilities.video.steady`), Steadying on the clip page,
   the module in the build and the installer.
8. **`video-formats`.** *Done*, but for ProRes RAW ("Formats"): HEVC on the GPU for every render, timeline and
   develop, `developed.mov` as the phone writes it, the codec on the routes and the phone's (`capabilities.video.codecs`),
   the choice on the pages; Apple Log and Apple Log 2 read; ffmpeg built with NVENC and VA-API; the module in the
   build and the installer. ProRes RAW follows the clean room's step (ONE-SERVER.md, step 2).

## Open questions for the owner

- **Apple Log's white.** Log footage is scene light, and its 100 % white is taken as reference white (203 cd/m² in an
  HLG render), as BT.2408 places diffuse white; an HLG clip's grey card comes out about half a stop darker than a log
  clip's of the same scene. Until the owner chooses by eye.

- **An SDR clip in an HLG render.** The phone lets AVFoundation convert it (its grey comes out darker); tonality-nle
  placed SDR white at 203 cd/m². The server does as tonality-nle did, until the owner chooses by eye.
- **The HDR shoulder.** The headroom's extension is the phone's placeholder ("until the owner chooses by eye"),
  ported as it is.
- **Where a clip's render goes.** Beside the clip in the videos folder (`<take>/graded.mov`, which Immich would
  import), or in the server's cache to download. The cache, until the owner says otherwise.
