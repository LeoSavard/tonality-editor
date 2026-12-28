# Tonalité — system design

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

This is the specification of Tonalité: what each part does, and why. If the code and this document disagree, the
code is right and this document needs fixing. ARCHITECTURE.md says where things live, and HANDOFF.md says where the
work stands.

Sections 4–9, 11, 14 and 15 were written for the original project, and still describe how Tonalité renders. Most of
the features they mention have come back as modules (MODULES.md): Immich, the model masks, film, soft proofing,
and the merges as developer tools. Two never came back, so what they say about them doesn't apply: process-version
migrations, and film stocks written as code (a stock is now a file you import, STOCKS.md). The original's build
log, its plan-era sections and its Immich design are in `history/`.

## 0. Summary

Tonalité is one program, `tonality serve`, running as one process with three parts:

- **The web app**, in SvelteKit. It opens a photo from a folder or by path, renders a 16-bit linear proxy through a
  WGSL develop pipeline in WebGPU, and computes the histogram on the GPU.
- **The api**, in Rust (axum). It handles the folders and photos, the XMP sidecars, the history, the presets, and
  exports, with their progress over SSE. Its XMP writer is the only code that writes into a photo folder.
- **The worker**, in Rust, on a loopback port of its own. It decodes with LibRaw and renders with wgpu (Vulkan,
  Metal or Direct3D 12): the ingest (highlight reconstruction, demosaic, proxy), 1:1 loupe tiles, the
  full-resolution export, and a preview rendered on the server for browsers without WebGPU.

One rule holds the design together: **every develop module is written once, in WGSL**, and runs both in the browser
(WebGPU) and on the machine (wgpu). Preview and export are the same code, so what was approved on screen is what
gets rendered. Tonalité ships as one file with the web app compiled in, or as a container image (SERVERLESS.md,
INSTALL.md).

## 2. Topology

```
browser ──HTTP(S)──▶ tonality serve ── api ──loopback──▶ worker ──▶ GPU (or lavapipe)
                                       │ rw, *.xmp only     │ ro
                                       ▼                    ▼
                                  the configured folders (roots)
```

Tonalité has no sign-in of its own. It listens on loopback unless told otherwise, and anything that reaches it from
another machine must go through something that checks who is asking (INSTALL.md).

**The XMP writer** is the only code path that writes into a photo folder. It works in four steps:

1. `realpath(target)` must resolve inside a configured root, and no symlink may lead out of it.
2. The target must end in `.xmp`, and its original must exist as a regular file.
3. It writes `.<name>.xmp.tmp-<random>` with `O_EXCL` in the same directory, calls `fsync`, `rename()`s it over the
   target, and calls `fsync` on the directory.
4. It offers no delete, truncate or chmod.

It still holds write access to the directories, so filesystem snapshots of the photo folders are the real safety
net.

## 3. Opening a photo

A photo is opened from a **root**: a folder named on the command line (`tonality serve ~/Pictures`), or in
`[[roots]]` in the configuration (`deploy/tonality.toml.example`).

- The home page browses the roots (`/api/folders`, `/api/folders/{root}/list`) and lists recent photos. Opening one
  (`POST /api/folders/{root}/open`) admits it, and the editor loads `/edit/{assetKey}`.
- `GET /open?path=<absolute path>` does the same for a path inside a root. It serves scripts, a file manager's
  "Open with", and the smoke tests (`crates/api/src/folders.rs`). A path outside every root is refused.

`assetKey` is the SHA-1 of the original's bytes, so a byte-identical copy is the same photo. Its edit is found by
path, beside it (§4).

**From Immich** (module `immich`). A root's `immich_prefix` names where Immich keeps the folder that root mounts.
With it, a photo can be opened from Immich:

- by a pasted link (`/open?immich=<asset id>`);
- or by a share (`/open?sha1=…&name=…`). On an iPhone, the share goes through a shortcut the person builds once;
  `/setup` walks them through it, with this server's address.

Tonalité finds the photo by its id; failing that, by its checksum (exact bytes, in the internal library); and
failing that, through Immich's filename search, RAW files first. Immich's `originalPath` maps to the mounted file,
which is admitted like any folder's photo: it gets the same key (the original's SHA-1) and the same sidecar,
whichever way it was opened.

- **Moved photos.** Immich's id is kept in the module's records, so a photo that Immich's storage template moved is
  found again (`hooks::relocate`).
- **A link that fails** answers with a page saying why, since the person followed it.
- **Exports** can go into the person's library (`ExportRequest.destination`: Immich, this device, or both), stacked
  with their original, with the JPEG on top. Their record in `sc:Exports` names the Immich asset.
- **New sidecars.** When a first sidecar appears beside a photo in Immich's library, Tonalité asks Immich to
  discover it, at most once an hour, with `[immich] admin_api_key_file`.

A share that Immich can't place by checksum is looked for on disk, in this order:

1. in the folders that a root's storage template (`template`, as Immich writes it; `tonality-template`) gives for
   the capture date, by name;
2. through Immich's filename search;
3. by walking every root for the name.

Given a checksum, the candidate files are hashed, and the one whose bytes match wins: files with the same bytes are
one photo. One answer opens the photo. Several answers, or none, lead to the pick page (`/pick/<token>`). It lists
the candidates by name (never by path) and searches by name. When the share came from this device, it also offers
to import the shared file, which the service worker kept on the device under its checksum.

**From this device** (module `intake`, with or without `immich`, which turns it on). `POST
/api/intake?to=folder|immich&name=…` takes the file as its body.

- `folder` writes it to the editing folder: the root with `intake = true`, which Immich knows nothing about. It goes
  under the path the root's template gives for its capture date (or the photos' scheme, where Settings → Storage
  sends photos to the editing folder: VIDEO.md, "Storage settings"), and the same bytes twice are one file.
- `immich` (module `immich` only) uploads it to the signed-in person's library, and opens what Immich filed once it
  is filed.

The editing folder is bounded by `intake_limit`. The default is 4 in a configuration written by hand; `./install`
asks, and proposes 100; 0 means no limit, for a server whose uploads are its library. When the folder is full, the
oldest photo that has been exported goes, original and sidecar. When nothing in it has been exported, the import is
refused, because a photo never rendered elsewhere is the only copy of its work. The home page asks before the file
picker opens. `DELETE /api/intake/folder/{key}` is the one place where Tonalité deletes a photo, and only one inside
the editing folder.

## 4. Edit state on disk

- **The file.** Tonalité reuses whichever sidecar exists: `DSC_1234.NEF.xmp`, then `DSC_1234.xmp`. Otherwise it
  creates `DSC_1234.NEF.xmp`, the name Immich and darktable both look for.
- **One wrapper element.** Everything Tonalité writes sits inside a single `sc:Sidecar` struct. Once Immich knows a
  sidecar, its metadata extraction merges every tag read from it over the RAW's own tags, and prefers its dates. A
  top-level `sc:ModifyDate` or `sc:WhiteBalance` would surface as the standard `ModifyDate` and `WhiteBalance` tags.
  Inside the wrapper, exiftool reports them as `TonalityModified`, `TonalityWhiteBalanceTemperature` and so on,
  which collide with nothing. Every `sc:` name elsewhere in this document lives inside the wrapper.
- **Its own namespace** (`sc:`), never Adobe's `crs:`: the maths differ, and Lightroom would misrender those
  values.
- **Read, modify, write**, through Adobe's `xmp_toolkit` crate (MIT OR Apache-2.0, built on the BSD-3-Clause XMP
  Toolkit SDK), which already keeps unknown namespaces. Tonalité parses the whole packet, replaces only the `sc:`
  elements it knows, and keeps everything else: other namespaces (Immich's ratings and descriptions, darktable's
  history) and any `sc:` elements written by a newer Tonalité.
- **Concurrency.** An edit's ETag is the SHA-256 of its canonicalized parameters. It leaves out `sc:Exports`, so a
  finishing export never makes the editor's next save conflict. A save names the history node it was edited from
  (`base`). When that node is no longer the head, because another device saved in between, the save is merged with
  what came since, or kept as a branch when the two clash; it never fails (see "Edit history", "Merging"). A bare edit without `base`, from a client that
  predates the history, still needs `If-Match`, and gets `412` with the current state.
- **Values kept to their range.** Every number of an edit that a slider sets is kept, when the edit is saved, to the
  range that slider offers. The ranges are one table, `tonality_color::ranges::RANGES`, by the field's path in the
  saved edit (`saturation`, `tone.whiteEv`, `masks[].exposure`, `mixer.*.hue`). The web's sliders take their ends from
  it (`web/src/lib/generated/edit/ranges.ts`, written from the table by tonality-color's `ts` test and checked by
  `dev/ci-checks generated-ts`; `web/scripts/ranges.test.mjs` fails on a slider with ends of its own), and the phone
  reads it from `contract/server/edit-ranges.json` (PEER.md S-75). A value outside is put at the nearer end; one that
  goes round (a hue, 0…360; a turn) is brought back by whole turns, which renders as it did. A value inside its range
  is never touched, to the bit. The save's answer names each field kept, by its path with each list's index:
  `clamped: ["saturation", "geometry.rotate", "masks[1].exposure"]`, left out when none was, its `edit` holding what
  was kept; the editor then shows that edit and says which values were kept. It applies on every route that saves an
  edit: `PUT /api/assets/{key}/edit` and the device library's, a preset made (`POST /api/presets`), a clip's grade
  (`PUT /api/video/clips/{key}/edit`, named `grade.saturation`), a timeline's pieces' grades (`PUT
  /api/video/timelines/{id}`, `items[2].grade.saturation`, `overlays[0].grade.exposure.ev`), and the grade a frame to
  grade starts at. Only on save: an edit saved before opens as it was saved, whatever it holds. Left out on purpose:
  what no slider sets (curve points, the crop, a spot's or gradient's position, the negative's base, a stroke's
  brush) and a radial gradient's size, roundness and angle, which its handles set beyond what its sliders show.
  `geometry.rotate` counts quarter turns clockwise (§15; the renderers read it modulo 4), so a 90 — degrees, sent as
  turns — was taken without a word and rendered half a turn. It is now brought back to the 2 it rendered as and named:
  a refusal would have lost the rest of the save, and clamping to 3 would have turned the picture again. A client
  that meant a quarter turn sends 1; straightening is `angle`, −45…45.
- **`sc:ProcessVersion`** records the rendering an edit was made under (§8, "An edit and the rendering it was made
  under"). A sidecar with a newer ProcessVersion than the running app opens read-only, saying "Update Tonalité to
  edit this photo", since a phone can hold an old cached copy of the app.
- **`sc:SourceSHA1`** ties the sidecar to its original, and catches a sidecar left behind by a rename.
- **Immich writes to the same file** (module `immich`). When a description, date, location, rating or tag changes in
  Immich, it writes those fields into `<original>.xmp` through exiftool, which keeps unknown namespaces. Tagging alone
  creates the file, so many RAW files already have one. Tonalité's writer checks the file's size and modification
  time again just before its rename, and starts over if Immich wrote in between. A test edits a rating in Immich and
  checks that `sc:Sidecar` survives.
- **Drafts.** The sliders' state is saved to IndexedDB as you go, per device, after 500 ms without change. It is
  committed to the XMP four seconds after a gesture ends (a checkpoint), on *Save*, on *Export*, and when the page is
  hidden (`visibilitychange → hidden`, through `fetch(…, { keepalive: true })`). Drafts also cover Safari's
  edge-swipe back gesture: swiping forward returns to the edit intact.

**How Immich finds sidecars** (module `immich`; Immich 3.1.0):

- **Discovery** checks `<original>.xmp`, then `<stem>.xmp`. It runs when a library scan imports or changes an
  external asset, and for every asset without a known sidecar when an admin starts the Tonalité job's *Missing* run.
  The `refresh-metadata` asset job only re-reads a sidecar Immich already knows; it never discovers a new one.
- **The external library.** Immich never moves these originals, so a sidecar stays beside its RAW for good, whether
  or not Immich knows it. Adding a sidecar doesn't change the RAW, so a library scan won't discover it; only a
  *Missing* run would.
- **The internal library** (an iPhone ProRAW DNG, for example). The storage template moves a sidecar with its
  original only if Immich knows the sidecar. So after creating a sidecar there, the api starts the Tonalité job's
  *Missing* run, with an admin API key that holds only `job.create`, read from a Docker secret. Runs are batched to
  at most one an hour, and happen only after an internal-library sidecar was created. In 3.1.0, the only way to start
  that run is `PUT /api/jobs/sidecar { "command": "start", "force": false }`, which is marked deprecated. The api logs
  a failure and the setup page shows a warning, so an Immich upgrade that removes it doesn't go unnoticed. Each run
  queues a check for every asset Immich knows no sidecar for, in both libraries: a couple of file lookups each, but
  many queued jobs on a large library, hence the batching. It also makes Immich aware of Tonalité's sidecars in the
  external library, which the `sc:Sidecar` wrapper makes harmless.
- **The internal library's integrity report.** In 3.1.0, the untracked-files check walks the internal library and
  counts only originals and encoded videos as tracked. So `.xmp` files there, Tonalité's and Immich's own, can appear
  in that report, which offers to delete them. Don't bulk-delete from it. The external library isn't scanned.

### Edit history

Every save is a version of the photo's edit. The versions are kept as a tree in `sc:Sidecar/sc:History`
(`tonality_xmp::history`), so the history travels with the file: it survives a reinstall, moves with the file under
Immich's storage template, and is the same on every device. `sc:Edit` stays the full current edit, the history's
head, so anything that reads only `sc:Edit` is unaffected.

- **Nodes.** Each node has an `id` (12 hex digits), a `parent`, an `etag` (of its full edit), `created`, a `kind`
  (`original`, `imported`, `save` or `auto`), an optional `label`, `user` and `session`, an optional `by` (where the
  save came from: `device:<id>` for a paired device's, `web` for the browser's; metadata only, which Recent reads,
  docs/DEVICES.md), a `delta`, and on a merge
  `merged`, the other side it put together (read only for ancestry). The root
  (`id = original`) holds the complete default parameters it was created with. Every other node holds only the
  fields that differ from its parent: objects recurse, and arrays and scalars are replaced whole. XMP has no null, so
  the fields a node turns off are listed in `removed`. A node takes a few hundred bytes; five versions of an iPhone
  HEIC's edit came to a 12 KB sidecar. Ids, ETags and labels are in the XMP reader's list of strings, since hex like
  `12e456…` would otherwise come back as a float.
- **Saving.** `PUT …/edit { edit, base, checkpoint, session, resolves? }`. From the head, a save adds a child. A
  save identical to its base changes nothing: from the head it seals a checkpoint, and from an older version someone
  has since moved past it leaves the head where it is (answered as a merge that brought nothing, so the client
  takes the head's edit), since moving it back would undo their save. Opening an older version (a checkout) makes it the head, so
  editing it makes a branch and discards nothing.
- **Merging** (the owner's rule: the server holds the master list of edits, and devices push to it and pull from it,
  merging as git does). A save whose `base` someone else has since moved past is merged with what was saved since:
  - Its own node is added under `base`, as it was made. The common ancestor of `base` and the head is found, through
    merges' other sides too, and what each side changed since then is compared setting by setting, as History names
    settings (Temperature and Tint are one white balance).
  - No setting changed on both sides to different values: a merge node is added under the head, holding the head's
    edit with the save's changes on top, its `merged` naming the save's node. It becomes the head and `sc:Edit`. The
    answer carries `merged: { node, from: [the head it found, the save's node] }`, and `edit` is the two together,
    which the editor shows from then on. When the save brought nothing new, `node` is the head as it was.
  - A setting both changed differently is a clash, and nothing is put together: the save's node is the head (a
    fork, `forked: true`, as before merging existed), and the answer carries `conflict: { base, theirs, yours,
    settings: [{ path, base, theirs, yours }] }`, each value `null` where the setting is at its default. A setting
    both set to the same value isn't listed.
  - The person picks per setting and saves the result with `base` set to `theirs` and `resolves` set to `yours`. It
    goes on top of `theirs` without merging again, recorded as a merge of the two (`merged.from = [theirs, yours]`).
  - Nothing is lost either way: both sides' saves stay in the tree. The phone shows a conflict as a diff to choose
    from; the web editor adopts a merged edit (one more undo step) and says so, and treats a conflict as the fork it
    always showed.
- **Checkpoints.** The editor saves four seconds after a gesture ends. A checkpoint folds into the head instead of
  adding a node when the head is this session's own checkpoint, under three minutes old, unlabelled, not exported
  and without children, and when the new changes go on adjusting a setting that checkpoint already adjusted.
  Temperature, Tint and as-shot count as one white balance, and the lens strengths as one lens correction. Whatever
  else changed in the same pause folds in with it: white balance tweaked three times, with exposure nudged in
  between, is one step, while exposure and then contrast alone are two. The three minutes run from the step's first
  checkpoint, so a step can't grow forever. A fold that leaves the node equal to its parent (an undo) removes the
  step.
- **Other operations.** `GET …/history` returns every node with its full edit and the exports made from it.
  `POST …/history/checkout { node }` makes a version, or the original, current. `PUT …/history/{node}/label` names
  one. Opening another version saves unsaved changes first.
- **What an edit needs** (`tonality_color::needs`; the owner's decision). The core renders an edit completely or not
  at all. `EditParams::needs` lists what an edit needs beyond the core: a module (`film` for a negative or a stock,
  `luts` for a LUT, `masks` for a model mask's layer), and any stock's file or LUT that this install must have.
  - The worker refuses to preview, export or render a loupe of an edit missing any of them (`409`, with the list),
    and its thumbnail is a grey tile saying it is incomplete.
  - The editor draws nothing while something is missing or still loading. A grey panel over the viewport names what
    is missing, with the module's own control to load what can be loaded, and *Edit without it*, which saves
    `EditParams::without` (those parts taken out, the rest kept) as a new version.
  - The tools stay usable, so History can open a version that needs nothing missing.
- **Deleting history.** `DELETE …/history/{node}/after` removes every descendant of a node, on every branch, and
  makes the node current, for the photo or for the virtual copy the key names. On the original, it is the reset: the
  photo is left with its one untouched version, and `sc:Edit` at the defaults.
  - Only descendants can go. Each node is stored as a difference from its parent, so removing one with anything
    after it would change what those mean. That is why the operation is "after this node", never "this node".
  - What points into the deleted part goes with it: a virtual copy whose head is there is removed (in every build:
    the history keeps copies whether or not the `copies` module is in), and so are the snapshots (labels) on its
    nodes. When deleting from a copy, the photo's own head moves to the node too, if it was in the deleted part.
  - `sc:Exports` is kept, because it is about files that exist outside the sidecar.
  - In the editor, it is *Delete later versions* on a version's menu, with a confirmation that names the copies and
    snapshots it takes, and says it can't be undone.
- **Pruning.** Past 300 nodes, the oldest node that isn't the original, the head, labelled, exported, a fork point
  or a merge's other side is squashed into its only child. Exports record the ETag they were made from, so the version behind every export
  stays reachable.
- **In the editor.** The History tool shows the tree like git does: the current version's ancestry in the first
  lane, and each branch in its own. Each step has a plain-language summary ("Exposure +0.30 EV · Whites −12"), read
  through the same slider mapping the controls use, and export badges. For each version, you can open it, compare it
  (press and hold the photo to see it), name it, or *use its* white balance, light, curve, colour mixer or detail in
  the current edit. Undo and redo are on screen too; they stay per session and per gesture.

```xml
<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:sc="https://sidecar.ls-tech.ca/ns/1.0/"
    xmp:Rating="4">
   <sc:Sidecar rdf:parseType="Resource">
    <sc:ProcessVersion>1</sc:ProcessVersion>
    <sc:SourceSHA1>9b2f0c4e8d1a7f3365b0e2c4d9a8f1e07c6b5a43</sc:SourceSHA1>
    <sc:Modified>2026-09-14T10:02:11Z</sc:Modified>
    <sc:WhiteBalance rdf:parseType="Resource">
     <sc:Mode>custom</sc:Mode>
     <sc:Temperature>5150</sc:Temperature>
     <sc:Tint>6</sc:Tint>
    </sc:WhiteBalance>
    <sc:Exposure rdf:parseType="Resource">
     <sc:EV>0.65</sc:EV>
     <sc:HighlightBlend>0.4</sc:HighlightBlend>
    </sc:Exposure>
    <sc:Tone rdf:parseType="Resource">
     <sc:BlackEV>-10.0</sc:BlackEV>
     <sc:WhiteEV>6.5</sc:WhiteEV>
     <sc:Contrast>1.15</sc:Contrast>
     <sc:Curve>
      <rdf:Seq>
       <rdf:li>0.000, 0.000</rdf:li>
       <rdf:li>0.250, 0.215</rdf:li>
       <rdf:li>0.750, 0.790</rdf:li>
       <rdf:li>1.000, 1.000</rdf:li>
      </rdf:Seq>
     </sc:Curve>
    </sc:Tone>
    <sc:MixerLuminance>
     <rdf:Seq>
      <rdf:li>0</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li>
      <rdf:li>0</rdf:li><rdf:li>-35</rdf:li><rdf:li>0</rdf:li><rdf:li>0</rdf:li>
     </rdf:Seq>
    </sc:MixerLuminance>
    <sc:Exports>
     <rdf:Seq>
      <rdf:li rdf:parseType="Resource">
       <sc:Version>1</sc:Version>
       <sc:EditETag>41c07be2</sc:EditETag>
       <sc:File>DSC_1234-v1.jpg</sc:File>
       <sc:Exported>2026-09-12T21:40:03Z</sc:Exported>
       <sc:ImmichAssetId>…</sc:ImmichAssetId>
      </rdf:li>
      <rdf:li rdf:parseType="Resource">
       <sc:Version>2</sc:Version>
       <sc:EditETag>3b9e0c71</sc:EditETag>
       <sc:File>DSC_1234-v2.jpg</sc:File>
       <sc:Exported>2026-09-14T10:03:40Z</sc:Exported>
       <sc:ImmichAssetId>…</sc:ImmichAssetId>
      </rdf:li>
     </rdf:Seq>
    </sc:Exports>
   </sc:Sidecar>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
```

`sc:MixerHue` and `sc:MixerSaturation` follow the same 8-entry order: red, orange, yellow, green, aqua, blue, purple,
magenta. ETags are shortened here. The namespace URI, `https://sidecar.ls-tech.ca/ns/1.0/`, must never change: it is
written into every saved edit.

## 5. Ingest and proxy (tonality-worker)

The first time a photo opens, the worker ingests it, and caches the result by `assetKey + ProcessVersion +
IngestGeneration` (`crates/engine/src/ingest.rs`):

1. **Open** with LibRaw (`open_file`, `unpack`), reading `black` and `cblack`, `maximum`, `cam_mul`, `pre_mul`,
   `rgb_cam`, the DNG's ColorMatrix1 and 2 with their illuminants, the CFA's `filters` or `xtrans`, `flip`, the ISO
   and the lens. A DNG's black level is taken as the file states it (`sc_get_mosaic` in
   `crates/libraw-sys/shim/shim.cpp`): a fractional level from LibRaw's float copies (its integers truncate 16.5
   to 16), a level per CFA position (`BlackLevelRepeatDim`), and `BlackLevelDeltaH` and `DeltaV`, a level per column
   and per row, which the shim reads from the file because LibRaw keeps only their mean. Each CFA colour's level goes
   to the ingest; whatever varies within a colour is taken out of the samples, rounded to the nearest unit. The
   browser's LibRaw build compiles the same shim.
2. **Upload** the CFA to the GPU as `r16uint`.
3. **Normalize** (`ingest/normalize.wgsl`): subtract each site's black level, and scale to [0, 1] at the sensor's
   saturation. On a Bayer sensor, a sample far above all four same-colour neighbours two pixels away is a hot pixel,
   and is replaced by their mean.
4. **Reconstruct the highlights** (`ingest/hilite_*.wgsl`, ported from vkdt's `hilite` module): clipped channels are
   rebuilt from unclipped neighbours by a multi-scale push-pull fill on the mosaic, at the as-shot white balance.
   A sample counts as clipped at one level, `IngestParams::clip` (`tonality_color::levels::ingest_clip`; the browser's
   copy is `web/src/lib/gpu/levels.ts`, held to the same numbers by `web/scripts/levels-check.mjs`). The level is 98 %
   of the brightest sample, lowered to 98 % of any CFA colour whose samples pile up short of the declared maximum
   (`TopOfRange`, a histogram of the top of the range). A Nikon D7000's greens stop at 0.963 while its red and blue
   reach 1.0. Under the brightest sample alone, the stuck greens read as measured, so a blown sun came out magenta,
   which Highlights −100 then pulled into plain view. Of 14 test files, only that one renders differently with this
   rule; the others are identical bit for bit.
5. **Demosaic.** Bayer: RCD (`ingest/rcd_*.wgsl`, ported from vkdt), which applies the as-shot white balance while it
   interpolates (demosaic algorithms assume roughly neutral input) and divides it back out at the end. That leaves
   camera-native linear RGB, which the client's white balance expects. X-Trans: for a proxy, each 3×3 block becomes
   one pixel (`ingest/xtrans_bin.wgsl`); a full-resolution export uses LibRaw's own Markesteijn demosaic
   (`crates/worker/src/export.rs`).

   **A DNG is then cropped to its `DefaultCrop`**, the picture its maker framed, after the demosaic rather than
   before it: the margin around the crop is there so that the pixels at its edge have neighbours. Without it the
   outer two rows and columns of an RCD demosaic lose about a third of their blue (top and left) or red (bottom and
   right). The metadata's width and height are the crop's (`RawInfo::crop` says where it sits), LibRaw's own demosaic
   is cropped the same way after its rotation, and a DNG's lens opcodes, which describe the uncropped active area,
   are converted into the crop (`tonality_raw::lens::Frame`). Other formats keep LibRaw's visible area.
6. **Mark the clipped pixels**: alpha is 1 where any sample under the pixel was at or above the clip level.
7. **Orient** the result by the EXIF `flip`.
8. **Keep the full resolution on the GPU** (45 MP in RGBA16F is about 360 MB) for loupe tiles. A picture longer than a
   texture is kept averaged down, its own pixels read from its file (§15, "Pictures larger than a texture"). The worker keeps the
   last two photos' buffers (`SESSION_LIMIT`), at most 1 GiB together (`SESSION_BYTES`, the most recently used kept
   even alone above it), the least recently used given up first. A buffer is also what a proxy of a new size is made
   from, rather than the file decoded again: for a RAW's mosaic, the ingest's own downsample of the demosaic, so the
   very pixels a decode gives (`derive_full`, engine test `a_proxy_is_the_full_demosaic_downsampled`), written to the
   cache like any proxy. A linear DNG's decode bins by a whole factor and a JPEG's averages on the CPU, so their
   buffer makes the preview's proxies of an editor without WebGPU only, at the decode's size, by the downsample over
   half floats (within 0.01 of the decode's on a test gradient): kept apart (`-session` in the cache's names), so
   the proxies WebGPU reads stay the decode's. The preview of an editor without WebGPU opens the photo's buffer in
   the background once it has answered (`warm_session`), so its first zoom or crop needs no decode: on a 48 MP
   ProRAW, a zoom to 3,072 px went from 5.5 s to 1.0 s, a crop from 4.7 s to 0.6 s, a zoom to 4,096 px from 7.7 s
   to 1.9 s, once the buffer is open (6.5 s after the first picture; a zoom before that decodes as it did).
9. **Downsample** with an area filter, in linear light, to the requested long edge. Alpha becomes the fraction of
   clipped source pixels under each output pixel.
10. **Store** the proxy as RGBA16F, little-endian, in `/cache`. The api compresses it as it sends it: brotli for
    Safari, zstd for Chromium, gzip otherwise.

Wire format:

```
GET /api/assets/{key}/proxy?long_edge=2560
Accept-Encoding: gzip, deflate, br

200 OK
Content-Type: application/x-tonality-rgba16f
Content-Encoding: br
X-Width: 2560
X-Height: 1707
X-Process-Version: 1

body: width × height × 8 bytes, row-major, top-left origin, orientation applied
```

The client calls `queue.writeTexture({ texture }, bytes, { bytesPerRow: width * 8 }, [width, height])` — no decode, no conversion. As-shot WB, matrices, levels and EXIF come from `GET /api/assets/{key}/meta`.

**Sizing.** `long_edge = min(maxViewportEdge × devicePixelRatio × 1.25, device.limits.maxTextureDimension2D,
classCap)`, where `classCap` is 2,560 on an iPhone and 4,096 on an iPad or a desktop. The texture limit is a ceiling,
not a target: one 4,096² RGBA16F texture is 128 MB, and the pipeline holds about two.

**Progressive.** A 768 px proxy arrives first (about 3 MB before compression), and the full proxy replaces it when
ready.

**Cache generation.** `ProcessVersion` versions the develop parameters in a sidecar, and raising it makes every
sidecar read-only to an older Tonalité. So it can't also stand for what decoded the pixels. `INGEST_GENERATION` does
that: it is raised by any change to what the ingest produces from the same original (demosaic, hot pixels,
highlight reconstruction, orientation, downsample). Both are in the cache file's name. Without the second, a fix
for a HEIC rotated 180° twice never reached a photo whose proxy was already built: the name hadn't changed, so the
cache kept answering, upside down. Files from an earlier generation can never be asked for again, so the worker
sweeps them at start-up. Cached metadata records the generation it was read under, and is read again when that
differs. It holds the orientation, the oriented size and the AF point, which is how support for the mirrored EXIF
orientations (2, 4, 5 and 7) reached photos opened before it.

**The camera's own tone map** (`INGEST_GENERATION` 8; `crates/raw/src/gain_table_map.rs`). A linear DNG can carry gain
tables the camera made for that one shot (`ProfileGainTableMap`, DNG 1.6). Apple's ProRAW does: it is the local tone
map Photos applies, which lifts a backlit frame's shadows and holds its sky. Without it a ProRAW opens far darker than
the iPhone shows it (the owner's report, 2026-12-07: a backlit frame's median 0.04 against Photos' 0.25).
`linear_dng::decode` applies it as the specification describes. The tables are spread over a grid (12 × 16 on an
iPhone 17 Pro, 257 entries each). Each pixel's gain is read from the four tables around it, between them, at its
brightness: a weighted mix of its red, green, blue, smallest and largest channel, in RIMM (linear ProPhoto) after
BaselineExposure. The gain multiplies the camera RGB, at full resolution and before the averaging down, with the clip
flag read before it. It is the starting point the develop works from, like the white balance the file states. Checked
against Apple's decoder (`CIRAWFilter`), which applies the same map: with its extended dynamic range at 0, Apple
applies the tables exactly as the specification says. Gains of 4 and 8 written into a copy of the owner's ProRAW come
out 4.000 and 8.000, and a table that steps from 4× to 1× at one input steps at that input. On the real table the two
agree within 0.005 stop at every gain. With Apple's extended dynamic range at 1, as Tonalité for iPhone decoded until
2026-12-08, Apple raises the tones above about 0.7 by up to 1.3 stops and applies the tables at four fifths of their
gain (1 + 0.8 × (gain − 1)), which is neither the specification nor this decode. The phone now decodes at 0, so the
two develop a ProRAW alike: mean ΔE2000 0.75 between the phone's rendering and the server's, the median lightness
equal (2.62 and +3.3 L* before).

*On or off, saved with each photo* (`EditParams::camera_tone_map`, `PROCESS_VERSION` 13; the owner's choice,
2026-12-08). Light shows a switch, "ProRAW tone map", for a file that carries a map (`RawInfo::camera_tone_map`). A
new photo starts On. An edit saved before version 13 reads Off and keeps the picture it was made on, since the decode
then never applied a map. The map stays in the decode, at full resolution, where the specification places it: the
worker keeps a photo's proxy, focus mask and loupe source once with it and once without (`-plain` in the cache's
names), and the edit's switch picks which. The browser fetches the other proxy when the switch, Undo or a version
from History turns it over (`camera_tone_map=false` on `/proxy` and `/focus`); the first time costs a decode, about
4 s for a 36-megapixel ProRAW in the dev container. A colour-range mask is selected from the proxy the edit has, as
the browser selects it; the masks the models make are made once per photo, from the proxy with the map. Before and
after, and the split, develop the compared version from the decode the edit has: with WebGPU from the proxy the page
holds, and without it the server is asked with the edit's switch, so both sides are one session there and a flip
decodes nothing. The server had decoded the other side, then opened its session in place of the edit's, and the edit's
again at the next zoom: on a 48-megapixel ProRAW with the map off, a first flip took 4.6 s and the zoom after it 8.5 s,
the worker's GPU memory rising from 578 to 956 MiB at each swap; now 0.22 s and 2.0 s, at 578 MiB throughout. A
compared version saved with the other setting shows its other settings over this decode.
`…/render` tells a paired phone which proxy an edit develops from (`cameraToneMap`, DEVICES.md, "What an edit needs to
render"). The release check's `camera-tone-map` smoke (`web/scripts/camera-tone-map-smoke.mjs`) checks it on an iPhone
17 Pro's ProRAW among the fixtures.

**Explicit bilinear in the proxy's resample** (`INGEST_GENERATION` 9; `shaders/ingest/resample.wgsl`, `RgbaF32::resampled`).
The proxy is the demosaic halved by 2 × 2 boxes while both sides stay at least twice the target, then resampled
bilinearly to the exact size. That last pass read its four texels through a hardware sampler, whose weights are fixed
point of the vendor's choosing (Vulkan and Metal promise no more than 8 bits), so the same code gave a different proxy
on each GPU: the phone's reference vectors, made on a Mac's AMD GPU, were a mean ΔE2000 0.02 from this server's
NVIDIA while the full-size pictures agreed to 0.00003 (the phone's finding, 2026-12-26), and on this machine the NVIDIA and
lavapipe (Mesa's software Vulkan) disagreed on 38 % of a proxy's values, mean ΔE2000 0.012 to 0.018, p99 0.025 to
0.051, their full-size pictures agreeing but for RCD's 0.005 to 0.014 % (`tonality-dev proxy-drift`, 2026-12-26). The
pass now reads the four texels with `textureLoad` and writes the blend out: output texel (x, y) is centred at source
position ((2x + 1)·in − out) / (2·out) in each direction, found in integers; the texel at its floor and the next, each
clamped into the picture, are blended by the fraction as `a + (b − a)·t`, single precision throughout, then stored as
half floats as before. With it the two GPUs' proxies differ only where their full-size pictures do (0.005 to 0.015 %
of values, mean ΔE2000 0.00001), and `RgbaF32::resampled` on the CPU gives the GPU's values (`the_resample_is_its_cpu_twin`:
to the bit on lavapipe; on the NVIDIA one value in some sixty thousand lands one half step away, where a fused
multiply-add's last bit crosses a half's edge). What the owner sees move: every proxy is made again once, by a mean
ΔE2000 0.012 to 0.018 on the NVIDIA (p99 0.05, the largest 0.3 at a hard edge); a photo's export and the loupe read
the demosaic, not the proxy, and are untouched. Two things besides the proxy go through this pass and move by the
same hair: a photo placed in a video frame smaller than itself (`timeline.rs`), and the frame-wide maps of a picture
too large for one texture, exported in tiles (`regions.rs`, `downsample_to`). It costs nothing measurable on the NVIDIA (the pass
is about a millisecond either way) and up to 3 ms more on lavapipe for a 2,560-pixel proxy (its build 1 to 5 %
slower). The phone writes the same expression in `Picture.resampled`, dropping its 1/256 weights (PEER S-71).

**One decode per photo.** Opening a photo fans out into four requests that all want the same decode: `/open`'s
background pre-build, the `meta` route's re-ingest pre-build, and the client's own proxy and focus fetches for the
first paint. They wait on each other by asset key, not by key and size, because one decode writes every size it
was asked for: a caller waiting on another size of the same photo still wants that decode to happen once. Two
decodes run at a time overall, so other photos aren't held up.

**Loupe.**

```
POST /api/assets/{key}/loupe
{ "center": [0.552, 0.518], "size": [1024, 1024], "params": { … }, "colorSpace": "display-p3" }

200 OK   image/png   display-encoded, 8-bit, 100% scale
```

`center` is relative to the oriented image, so it survives changes of proxy size, lens correction and crop (§15).
The tile runs noise reduction, deconvolution and the develop modules over the region, plus a margin equal to the
filters' reach, from the full-resolution buffer, or for a picture larger than a texture from its file (§15, "Pictures
larger than a texture"). The client asks for it 250 ms after the last change, and only while
the loupe is open.

## 6. Where each stage runs

| Stage | Ingest (server, once) | Preview (browser, per change) | Loupe (server, 1:1 tile) | Export (server, full res) |
|---|---|---|---|---|
| Normalize, hot pixels | ● | | reuses ingest | ● |
| Highlight reconstruction | ● as-shot WB | blend via clip alpha | reuses ingest | ● final WB |
| Demosaic (RCD; X-Trans binned for proxies, LibRaw's Markesteijn for export) | ● | | reuses ingest | ● |
| Noise reduction (à-trous wavelet) | | ● when its settings change | ● | ● |
| 1 White balance | | ● | ● | ● |
| 2 Exposure | | ● | ● | ● |
| 3 Camera → Rec.2020, gamut compression | | ● | ● | ● |
| Deconvolution (Richardson–Lucy) | | | ● | ● |
| 4 Tone map and curve | | ● | ● | ● |
| 5 Colour mixer | | ● | ● | ● |
| Output transform | | ● | ● | ● |
| Histogram, clip overlays | | ● | | |

Modules 1–5 and the output transform are the shared WGSL. Lens correction, crop and masks are described in §15.

## 7. Client pipeline (WebGPU)

```
proxy bytes → sourceTex (rgba16float, immutable)
                 │
   UBO + LUT ──▶ develop pass (fragment, modules 1–5) ──▶ developedTex (display-linear)
                                                              │                 │
                                   pan · zoom · clip ──▶ view pass ──▶ canvas   histogram compute → bins → mapAsync → UI
```

- **Develop pass**: a full-screen triangle drawn into `developedTex` (`rgba16float`, at the proxy's size). It runs at
  most once per animation frame, and only when the parameters changed.
- **View pass** (`client/view.wgsl`): samples `developedTex` through pan and zoom and the `geometry: mat3x3f`
  transform, the same projective map (crop, straighten, keystone, turns) that the worker's warp pass applies to an
  export. It uses a mip chain for zooming out, applies the clip overlays, encodes to sRGB, and adds a triangular
  dither of one step of the canvas's format (8-bit, or 10-bit for a half-float canvas on a deeper display). It runs
  on view changes and after each develop.
- **Histogram compute**: reads `developedTex` after each develop, every second pixel on a phone and every pixel on a
  desktop, with one readback in flight at a time.

The canvas is configured with `configure({ device, format: navigator.gpu.getPreferredCanvasFormat(), colorSpace,
alphaMode: 'opaque' })`, where `colorSpace` is the user's output space, not the display's gamut. Declaring sRGB on a
P3 screen makes the viewport a soft proof: the operating system maps it to the panel, so what is on screen is what
the exported file holds.

```wgsl
// shaders/client/develop.wgsl — composed from shaders/develop/*.wgsl
@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  let src = textureLoad(sourceTex, vec2i(pos.xy), 0);
  var c = src.rgb;                          // camera-native linear RGB
  c = whiteBalance(c, P.wbMul);             // 1   diagonal Von Kries, camera space
  c = exposure(c, P.exposure);              // 2   × 2^EV, no clamp
  c = highlightBlend(c, src.a, P.hlStrength);
  c = P.camToWork * c;                      // 3   camera → linear Rec.2020
  c = gamutCompress(c);                     //     pull negatives toward the neutral axis
  c = toneMap(c, P.tone);                   // 4   log encode → sigmoid → curve LUT on luminance
  c = colorMixer(c, P.mixer);               // 5   OKLCh, 8 bands
  c = P.workToDisp * c;                     //     Rec.2020 → sRGB / P3 primaries, soft clip (RAW) or clamp
  return vec4f(c, 1.0);
}
```

Module functions take their values as arguments and never read the uniform buffer themselves, so local masks (§15)
can call them with values blended per pixel. Module bypasses compile as pipeline `override` constants, so a disabled
module costs nothing.

1. **White balance.** The `color` crate, compiled to WebAssembly, turns Temperature (K) and Tint into multipliers:
   CIE xy on the Planckian locus, offset along the isotemperature line → an XYZ white → the camera's neutral,
   through the XYZ → camera matrix interpolated for that temperature → multipliers of 1 / neutral, normalized so
   that G = 1. For *As shot*, it runs the inverse, iterating on `cam_mul` to place the sliders.
   **Eyedropper.** The same inverse, with a picked patch as the neutral (`CameraColor::neutral_xy`; in wasm,
   `sc_white_from_neutral`). A tap on the photo maps back through crop, straighten and lens correction to the
   source texture, which is still camera RGB before white balance. The editor reads back a square about 9 CSS
   pixels across there, leaves out the pixels the ingest flagged as clipped, and sets the temperature and tint
   under which that average is grey. Without WebGPU the server reads the square from the same proxy, at the size
   the editor would have it on this screen (`POST /api/assets/{key}/sample`, `from: source`), so the eyedropper sets
   the same temperature and tint either way; the film base's eyedropper, and a negative's start
   (`from: blocks`), likewise.
2. **Exposure.** A gain of `2^EV`, computed on the CPU. Values above 1.0 pass through untouched.
   **The camera's exposure intent.** Fujifilm's dynamic-range modes expose the sensor one stop (DR200) or two
   (DR400) under what the photographer set and brighten the JPEG by as much; developed as it stands, such a RAW
   opens that much darker than the camera showed it (measured: 2.37 stops at DR400, 1.08 at DR200, 0.14 at DR100,
   docs/research/rendering-pipeline.md). `tonality_raw::intent` reads the setting from the maker note
   (`DevelopmentDynamicRange`, or `AutoDynamicRange` when the camera chose) into `RawInfo.exposure_intent`, and a
   photo never edited starts at that Exposure, shown as the slider's value and saved with the first change or
   before an export — as the file's lens correction is (§15). Existing edits keep their exposure. Lightroom's DNGs
   of the same files carry `BaselineExposure` 0.15 + the same 1 or 2 stops, which confirms the values; Tonalité
   reads the maker note rather than that tag, whose scale is Adobe's own.
   **Highlight blend.** Where alpha > 0, the pixel is blended toward its luminance-preserving neutral by `alpha ×
   strength`, to suppress the magenta cast that white balance multipliers put on reconstructed highlights. Since the
   bounded highlight fill (build log), there is no such cast to suppress, and the blend only adds colour error. So
   its strength is 0 and **no control sets it**; an existing edit keeps the 0.5 it stored, and renders as it did.
3. **Colour space.** Camera → XYZ (the inverse of the interpolated XYZ → camera matrix, normalized so that the
   camera's white lands on D65), then XYZ → Rec.2020, recomputed whenever the white balance changes. Gamut
   compression (distance-based, in the style of the ACES reference gamut compression) keeps saturated lights from
   producing negative channels.
   **Highlights, before process version 10,** bent the display-encoded curve, and also moved the white point (the
   original project's `tone_curve_lut` and `highlight_reach`). The core has neither: every edit renders its
   Highlights, Shadows and Contrast through today's light controls ("Light, per pixel" and "Light, by region",
   below).

4. **Tone map.** Luminance Y (Rec.2020 weights) → `log2(Y / 0.18)`, mapped from [BlackEV, WhiteEV] to [0, 1] →
   a sigmoid (contrast, pivot) → the user's curve LUT → decoded to Y′ → `rgb × Y′ / Y`, which keeps the channel
   ratios and therefore the hue. The curve is a Fritsch–Carlson monotone cubic over display-encoded values, baked
   into 4,096 entries in an `r32float` 1D texture and interpolated by hand, since `r32float` isn't filterable
   without an optional feature.
5. **Colour mixer.** Linear → OKLab → LCh, in eight bands: red, orange, yellow, green, aqua, blue, purple and
   magenta. Raised-cosine weights span neighbouring band centres and sum to 1. `h += Σ wᵢ·hueᵢ`,
   `C ×= 1 + Σ wᵢ·satᵢ`, and `L += Σ wᵢ·lumᵢ · smoothstep(0.02, 0.08, C)`, so that neutrals stay put. Then back to
   linear.

**Light, per pixel** (`PROCESS_VERSION` 10, `Tone::per_pixel_light`; `develop/light.wgsl`, mirrored by
`tonality_color::params::light_stops`). Highlights, Shadows and Contrast act on each pixel's luminance alone, in
stops from middle grey: u = log₂(Y / 0.18). They act on the scene's light, after Clarity and Dehaze and before film,
black and white and the tone map. It is one function for a RAW and a developed file, which differ only in the
rendering that follows.

A pixel is its light Y times its colour (R/Y, G/Y, B/Y). The controls choose a new Y and keep the ratios, as dimming
or brightening real light does. The owner chose this over keeping OKLab's a and b instead (so that a darkened colour
stays as colourful), by an A/B: the ratios looked natural ("the light curve is fixed and the adjustments nudge the
lightness"), and the other looked floating and digital.

- **Contrast** is a slope, in stops per stop, through grey: 1 + (stored − 1) × 0.5. So +100 is 1.5, and −70 is 0.65.
- **Highlights** and **Shadows** change the slope of the tones past a ramp that begins ½ stop from grey and is 1 stop
  wide. The ramp is an integrated smoothstep, so the curve has no kink.
  - Highlights −100 takes the slope to a quarter above +1½ stops: it darkens the bright tones and brings what lay
    past white into view.
  - Shadows +100 does the same below −1½ stops: it lifts the deep shadows while black stays black.
  - The slope never falls below a quarter of Contrast's. So tones never turn over, a slider does more the further it
    goes, and grey stays put; all three are tested.
  - The strength (`LIGHT_SLOPE_RANGE`: a quarter at full travel) was set a step past the half first tried, at the
    owner's request, for creative room.
- **What it costs**, measured with `web/scripts/tone-audit.mjs` (docs/research/tone-review-2026-11.md): within the
  range a slider changes, a texture keeps its share of the slope, at least a quarter of its contrast; outside it,
  nothing moves. A per-pixel control can't both move a band and keep that band's contrast. That would take a spatial
  filter, which the owner chose against for the light controls, except for Highlights (below).
- **No fade to neutral.** Until `PROCESS_VERSION` 11, a pixel with clipped samples around it (the ingest's alpha) was
  faded to neutral here, whatever Highlights did to it, so a blown sky pulled down became a flat grey patch. The fade
  is gone: a clipped area carries the colour that the ingest reconstructs for it ("Clipped highlights keep their
  colour", below).

**Light, by region** (`PROCESS_VERSION` 11; `light_apply`'s `detail`, `local_detail` in `develop/local.wgsl`).
Highlights brings the light down by region: it is the spatial filter the per-pixel control can't do without. It began
as a slider of its own, Keep detail (0 to 100). The owner judged it on real photographs, found it did its job at every
setting, and asked for it to be part of Highlights: none of it at 0, all of it at −100, and a straight line between.
An edit that stored `keepDetail` still loads; the field is ignored.

- **The model.** A pixel's luminance is illumination times reflectance (Land's Retinex; Durand and Dorsey, 2002, for
  splitting base and detail). In stops, that is a sum: u = base + detail. The base is the edge-preserving middle
  band's self-guided filter of the source's log luminance (He, Sun and Tang, 2010; B_m of the map that Texture and
  Clarity already build, "Local contrast" below, at every process version), which follows strong edges. The detail
  is what is left, limited to ±`LOCAL_LIMIT` stops, as Clarity's is.
- **The control.** w = clamp(−Highlights / 100, 0, 1) (`light_uniform`, tested by
  `highlights_down_keeps_detail_in_proportion`). The Highlights ramp reads u − w·detail in place of u, and the pixel
  keeps its own u under everything else: v = (1 + c)·(u + h·ramp(u − w·detail) + s·ramp(−u)). At w = 1, the illumination
  sets how much Highlights takes off, and the surface's contrast is carried over: less light falls on that part of
  the scene, as in the darkroom's burn. Shadows, Contrast, and Highlights above 0 stay per pixel.
- **Measured** (`light_by_region_keeps_a_regions_texture`): under Highlights −100, a ±0.15-stop ripple 2½ stops over
  grey keeps 41 % of its displayed swing per pixel, and all of it by region (more than at rest, since the tone map is
  steeper where the region now sits). The region's level lands within 0.01 stop of the per-pixel one, and a dark
  region across a hard edge moves by less than 0.02 stop. In the editor (`web/scripts/light-region-smoke.mjs`), on a
  frame with a bright sky, Highlights −100 darkens the frame, and the areas that were bright at rest keep 87 % of
  their fine contrast.
- **The cost.** Highlights below 0 is one more reason to build the local-contrast map (`local[2]`). The browser and
  the server build it the same way, and the `light-region` parity case holds them to it.

**Local contrast: Texture and Clarity** (`EditParams.presence`; `local_contrast` in `develop/local.wgsl`, mirrored
by `tonality_color::params::local_contrast_stops`; Light → Texture, Clarity, Dehaze). Both act on the scene's light,
before Dehaze and the light controls, as a gain on all three channels alike: hue and saturation stay, only contrast
moves. The detail is measured in the source's log₂ luminance ℓ against self-guided filters of it (He, Sun and Tang,
2010), built once per photo over the frame averaged down to 1,024 on the long edge (`DevelopPass::local_map`, the
browser's `LocalMap`): a filter of radius r and ε (in stops squared) follows any edge stronger than about √ε stops
and smooths what is gentler. The map holds three: the texture band's base B_f (r 0.3 % of the long edge, ε 0.04), an
edge-preserving middle base B_m (2.5 %, ε 0.25) and, from process version 14, Clarity's wide base B_w (3 %, ε 0.5).
The change, in stops, is softly limited to ±1.5 (`LOCAL_LIMIT`): Δ′ = 1.5 · tanh(Δ / 1.5), and the pixel is
multiplied by 2^Δ′.

- **Texture**: Δ = T · (ℓ − B_f), T = Texture / 100. +100 doubles the fine band in stops, −100 removes it.
- **Clarity, from process version 14** (`CLARITY_VERSION`; the owner's choice, 2026-12-21: "offer choices for all
  different users", calibrated to the common range). Raised, it acts on the wide band B_f − B_w, which takes in
  moderate edges — a cloud's rim, a clump of leaves against the next — up to about three quarters of a stop. Lowered,
  it acts on the edge-preserving band B_f − B_m, so inner texture flattens and edges stay. Its gain follows a curve,
  r = c · (½ + ½ |c|) for c = Clarity / 100: 2.5 r above zero (`CLARITY_GAIN_MAX`), r below. So +10 is a gain of
  0.14, +30 of 0.49, +60 of 1.2, +100 of 2.5 (the band 3.5 times its contrast in stops), and −100 takes the band
  away. It is weighted to the midtones by the level of the pixel's surroundings, exposed, in stops from grey:
  e = log₂(Y / 0.18) − (ℓ − B_w), Y the pixel's luminance as develop has it there. The weight rises over the first
  2.5 stops above the picture's black and falls over the last 1.5 below its white (smoothsteps; a RAW's black and
  white are the tone map's, `DevelopParams::tone` x and y, a developed file's −6 and +2.47), so the deep shadows'
  noise and the highlights near clipping are left alone. Δ = T · (ℓ − B_f) + gain · weight · band.
- **Clarity before process version 14** keeps its own picture: Δ = T · (ℓ − B_f) + c · (B_f − B_m), +100 doubling
  the edge-preserving band and −100 removing it. That band was too narrow for what Clarity commonly means: ε 0.25
  boosts only what is gentler than half a stop, so +80 raised the measured local contrast of `hilite-d5-sky-8pc.NEF`
  by 5 %. The uniform says which (`Presence::uniform`: `local` z is 1 before 14, 2 from it, with y Clarity / 100 or
  the gain).
- **Measured** (the worker's preview, `web/scripts/local-smoke.mjs`'s measure: the mean distance of each pixel's log
  luminance from its 9 × 9 neighbourhood's, over the middle of the frame, 1,200 px): on `hilite-d5-sky-8pc.NEF` +30
  raises it by 6 %, +80 by 24 % (the old +80, 5 %), +100 by 33 %, with the frame 0.06 log₂ darker at +80; on
  `IMG_3129.dng` (trees against the sky) +30 by 18 %, +100 by 79 %. A halo where trees meet the sky is not visible at
  +30, faint at +60, and a visible glow at +100, the gritty end the slider is meant to reach. On a synthetic 3.3-stop
  edge (`clarity_raises_middle_detail_without_halos`), 8 px out, +30 leaves about a tenth of a stop, as the old +100
  did, and +100 a third.
- **The other users of the map are unchanged.** The light controls' base ("Light, by region", `local_detail`) is
  B_m at every version, Dehaze has its own map, and the texture band is the same.
- **The cost**: a third guided filter over the averaged-down frame, and a fourth layer in develop's maps (`MAP_LAYERS`
  4: the local map's first layer, Dehaze's, the airlight, the wide band).

**Clipped highlights keep their colour** (`INGEST_GENERATION` 6; `hilite_fill` in `ingest/common.wgsl`, and the
`hilite_*` passes). A clipped photosite recorded a floor, not a value. The reconstruction (vkdt's push-pull pyramid,
BSD-2-Clause) gathers the colour of what was measured around the clip, and fills the clipped samples from it; the
develop pass then treats the result as any other pixel. Two things used to turn a blown sky into a grey patch under
Highlights −100: the fade described above, and a fill that did nothing while one channel was still measured.

- **Whose colour.** The pyramid's average is weighted by brightness: the fourth power of the brightest channel over
  white, carried in alpha. So the colour that continues into a clip is that of its bright rim: the sky next to the
  sun, not the roofline under it.
- **The model.** In white-balanced units, a pixel is a·u + b: a share a of the surrounding colour u, plus a share b of
  the light source itself, which is neutral there (the dichromatic reflection model, Shafer, 1985). 0 ≤ a ≤ 1 and
  b ≥ 0: a clip is at least as bright as its rim, and what it adds beyond the rim's colour is source light. So a sky
  whitens toward the sun instead of staying one blue.
- **The fit.** a and b come from a regularised least-squares fit to the channels that were measured, at full weight
  up to the clip level. (Fading them near it threw information away, and drew a yellow-green ring around the sun on
  one test frame.) A clipped channel is a floor: the one the fit leaves furthest below its recorded value joins the
  fit at that value, and afterwards every channel is at least what was recorded. With nothing measured, the result is
  the surrounding colour plus as much source light as meets every floor. It is bounded at `HILITE_HEADROOM` (16)
  times the clip level.
- **Measured** with `tonality-dev hilite-truth`, which clips a well-exposed frame artificially and compares the fill
  with what was there. The mean relative error over the pixels at 0.9 of the clip or more, for two exposures of four
  files, went from before to now: 0.0188 → 0.0142, 0.0765 → 0.0798, 0.0229 → 0.0308, 0.0143 → 0.0171,
  0.0071 → 0.0063, 0.0199 → 0.0184, 0.0298 → 0.0435, 0.0310 → 0.0384. That is mixed, and the test favours a pure
  ratio by construction: it scales a diffuse scene, which has no source light in it. The fade it replaces was 2 to 4
  times worse than any fill. The choice among fills was made on real clips: six frames with blown skies, doorways,
  windows and a sun, from a Nikon D5, a D7000 and a Fujifilm body.
- **What it can't do.** The colour inside a clip is an estimate from its rim: plausible, not measured. A wholly
  clipped core far from any rim, such as the sun's disc, comes out white with a hard edge. Filling inward in stages,
  each ring fitted to the one outside it, is the next step, if that edge matters.

**Developed files take a display-referred path.** A JPEG, HEIC, PNG or TIFF was rendered for display by whatever
wrote it, with its own tone curve, white clip and gamut, and none of that can be undone. So the stages above that
exist to render sensor light don't apply to it.

- `SourceKind::Developed` (from `RawInfo.source_kind`, passed to `pack`) sets `display_referred` in the uniform. The
  develop pass then skips the highlight blend (strength 0), gamut compression and the RAW tone curve, and ends in a
  plain 0–1 clamp instead of the output soft clip.
- Step 4 becomes `tone_display`, on sRGB-encoded luminance, which is the identity at default settings. In order: a
  shoulder that engages only once exposure is positive (knee `1 − 0.3·EV`, floor 0.4) → levels for Blacks (±0.1
  encoded) and Whites (±0.2) → a power S-curve through encoded middle grey for Contrast (its exponent is the stored
  contrast) → the same user-curve LUT → `rgb × Y′ / Y`, with black lifted to neutral grey.
- The stored fields are the RAW ones (`whiteEv`, `blackEv`, `contrast`), read through the slider mapping, so neither
  the editor nor the sidecar format needs a second meaning. The editor limits Exposure to ±2 EV.
- Whites is read as the difference from `tone.whiteZeroEv`, the white point the edit was made against, not from
  today's constant. A developed file has no white point to place, so its Whites would otherwise move whenever the RAW
  default did. `baselineEv` belongs to a RAW alone, and isn't applied here at all.
- Measured on an iPhone HEIC at default settings: a mean difference from the file of 0.03/255, and none above
  0.12/255.

**Negatives** (module `film`; `EditParams.negative`; Black and white → Medium → Film negative). A film negative, photographed or
scanned, is inverted by its density at the very start of develop (`shaders/develop/negative.wgsl`), so every stage
after it treats the result as any photo's light.

- **The model.** Transmittance is 10^−D, and above the base, a negative's density is γ·log₁₀ of the exposure. So the
  scene's light, per channel, is (T_base / T)^(1/γ). Dividing by the base removes the orange mask and the light it was
  lit by exactly, and γ (about 0.6 for colour negative film) undoes the film's contrast. The base's own level is
  subtracted, so that unexposed film is black, and grey is scaled into place (`NEGATIVE_SCALE`).
- **Turning it on.** The base starts at the clearest film in the frame: each channel's 99.5th percentile, which is the
  rebate if it shows. The white balance starts where the inverted picture's mean is grey: with the mask divided out,
  only the light's and the stock's balance is left. "Pick the film base" takes the base from the rebate instead. The
  white-balance eyedropper inverts what it samples first.
- **A negative keeps its look.** The edit holds `negative` apart from `monochrome` and `film`, so a negative is
  inverted to colour, rendered as colour film, or as black and white. B&W and film's one menu, **Medium** (the owner,
  2026-12-21, from the phone: docs/PEER.md P-32), offers No film, Colour film, Black & white and Film negative, the
  chosen one on its label and staying chosen when chosen again (the owner, 2026-12-25: UI.md, "Switches and
  choices"); under Film negative come Pick the film base, Film contrast (γ) and "Rendered as" Colour, Colour film or
  Black & white, then that look's controls. Leaving Film negative takes the negative off and its white balance back to as shot.
- **Copied with black and white, and grain**, since a roll's base and γ are the same from frame to frame.
- **It needs the module.** The stage itself isn't gated, but an edit with a negative needs `film` (§4, "What an edit
  needs"): a build without the module doesn't render it, and offers to edit without it.
- A developed file is never inverted (`pack` writes zero).
- **Checked:** a scene exposed onto γ 0.6 film through two different masks inverts to the same light, in proportion
  to the exposure above the threshold, to 1e-9. The parity case `negative` is ΔE 0, and `negative-smoke.mjs` checks the
  editor.

**Film.** A RAW can be rendered the way colour negative film renders light, as an alternative to step 4's neutral
rendering. It imitates the process, not the look of any stock. Film has three emulsion layers, each with its own
characteristic curve, so red, green and blue each pass through the curve on their own. A bright, saturated light
reaches the shoulder in one channel before the others, and fades toward white; midtones gain saturation from the toe
and shoulder pulling the channels apart. The neutral path's `rgb × Y′ / Y` holds the hue instead: that is its point,
and film's is not to. `EditParams.film` holds the settings; when absent, the rendering is neutral, so old edits are
unchanged and need no process version.

- **Amount**, 0 to 100 (default 100): a mix between the neutral result and the film result, after the user's curve.
- **Interlayer effects**, 0 to 100 (default 45). In film, developer by-products from one layer hold back development
  in its neighbours, which separates the colours. It is modelled as a spread in log exposure away from the pixel's
  mean over the channels, `x + s·(x − mean)`, with `s = interlayer/100 × 0.6`, before the curves. A neutral has no
  spread, so greys stay grey, and white balance keeps its meaning.

`film_curve_in` (`shaders/develop/tone.wgsl`) applies the same logistic, black point and white point as the neutral
path, to each channel; the user's curve LUT and the mask curves then apply per channel. A channel at zero is held four
stops under the black point, where the curve is flat. Developed files ignore it (`pack` writes 0), since their curve
was already applied. On ten RAW files from the library, 30 read as natural and 70 as strong (skin went orange-red);
the owner chose 45 as the default. Halation, grain per dye layer and film stocks follow below.

**Black and white.** `EditParams.monochrome { film, filter }` renders the light as a black-and-white film type would
see it, instead of taking a weighted sum of RGB.

- **A spectrum for each colour.** Three numbers can't say which spectrum a colour came from. Tonalité picks, from
  Jakob and Hanika's family (2019: a sigmoid of a quadratic in wavelength), the one whose colour under D65 is the
  pixel's. It is always a valid reflectance, smooth as surfaces are, and exactly the colour it came from. It is
  implemented from the paper in `tonality_color::spectral` (Newton's method on the CIELAB difference, stepping out from
  grey), with the CIE 1931 colour-matching functions and D65 at 10 nm taken from colour-science (BSD-3-Clause).
  colour-science's own implementation was too slow for this (minutes for a coarse table); Tonalité's fits a 17³
  table in about 0.16 s, once per process, and matches colour-science's spectra within 0.01.
- **At a surface's brightness.** Each colour is fitted at the luminance of middle grey, with no channel above 0.95,
  not scaled up until a channel reaches 1. The family's spectrum depends on brightness, and an implausibly bright,
  saturated colour comes back as a red that rises again in the violet: unseen by the eye, but seen by blue-sensitive
  film, which then rendered red paint lighter than panchromatic film did. Light is linear, so the scale divides back
  out.
- **The film's exposure** is the spectrum lit by D65 (the picture is white-balanced), through the filter's
  transmission and the film type's sensitivity, with white at 1. It is tabulated over the colour cube for the chosen
  film and filter (`mono_lut`, rebuilt per pack in well under a millisecond), read by the develop pass right after
  the camera matrix (`develop/mono.wgsl`, from eight corners, since `r32float` isn't filterable), and passed on to the
  tone map as a neutral. Film rendering gives way when both are set, and developed files can be black and white too.
- **Film types** (the editor's **Emulsion** section) are classes of sensitivity: panchromatic (classic), extended-red panchromatic (modern flat-grain),
  orthochromatic, and blue-sensitive (collodion; the ultraviolet that real plates saw isn't in any RAW). A named stock
  is different: it is a file imported from its datasheet (module `film`; "Stocks", below), which brings its own
  measured sensitivity and characteristic curve.
- **Filters** are generic: yellow, orange and red (long-pass, with edges at 500, 555 and 600 nm) and green (a band).
- **Measured** on everyday colours: blue-sensitive film darkens skin 0.7 stop against panchromatic and lifts the sky;
  orthochromatic film takes a saturated red to near black; a red filter darkens a blue sky 1.6 stops.

**The scene's light.** `Monochrome.light` names what lit the scene:

- `daylight`: D65, the default, left out of the saved edit;
- `tungsten`: CIE illuminant A, Planck's law at 2,848 K with the CIE's older constant, 1.435e-2;
- `white-balance`: the temperature the edit's white balance resolves to, as a black body below 5,000 K and CIE
  daylight above it (the split the CIE's colour-rendering index uses). Daylight comes from CIE 15's chromaticity
  formula and the basis functions S0, S1 and S2, taken from colour-science.

The white-balanced pixel says what the surface is. Film has no white balance, so it sees that reflectance times the
light, and the meter (white at 1) evens out the total. Under tungsten, panchromatic film renders a saturated red 0.86
stop lighter and a blue sky 0.55 stop darker than in daylight, against the same grey. Checked against colour-science:
illuminant A within 0.1 %, and D50 within 0.1 of 100.

**Developers.** `Monochrome.developer` (`standard`, `fine-grain`, `acutance`, `compensating` or `staining`; the default
is left out of the edit) and `Monochrome.development` (−2 to 2: the zone system's N−2 to N+2) act on the film's
exposure right after `mono_exposure`, before grain and the tone map (`develop/developer.wgsl`,
`tonality_color::developer`). In log exposure `x`, in stops from middle grey:

- *Adjacency:* `x + a·(x − local)`, where `local` is the exposure around the pixel, blurred over the developer's reach
  on a 35 mm negative. Developer exhausts in dense areas and stays fresh in thin ones, and diffusion carries both
  across an edge (the Eberhard effect, Mackie lines).
- *Development:* contrast × `5 / (5 − N)` above a speed point 2.5 stops under grey, rounded into the shadows by a
  softplus hinge. So N+1 fits four zones of subject into five of negative, and the shadows barely move.
- *Compensation:* density grows by `1 − c` as much above a knee 1.5 stops over grey.

| developer | adjacency | reach | compensation | grain |
|---|---|---|---|---|
| standard (general purpose) | 0 | — | 0 | × 1 |
| fine grain (solvent) | 0 | — | 0 | × 0.75 |
| high acutance (dilute) | 0.35 | 0.08 mm | 0.1 | × 1.2 |
| compensating (two-bath, stand) | 0.25 | 0.3 mm | 0.45 | × 1 |
| staining (pyro) | 0.2 | 0.15 mm | 0.3 | × 1, stain hides up to half at the white point |

Development scales grain by `1 + 0.15 N`. These are the developers' kinds as the literature describes them, not fits
to one formula's measurements. The standard developer at N returns its input exactly.

**The adjacency map.** `local` comes from a map of the whole frame:

1. The frame is averaged down by a whole number, to at most 1,024 texels on its long edge (`client/map_down.wgsl`, the
   whole-frame maps' own pass).
2. The develop pass itself develops it, with `mono.z` set, which returns the film's log exposure right after
   `mono_exposure`, through the whole frame's masks.
3. It is blurred twice (`client/density_blur.wgsl`, a separable Gaussian, with σ the reach in map texels).

The develop pass samples it bilinearly, at the pixel's place in the frame. A develop of the whole frame builds its own
map (in the browser, `DevelopPass` in `develop.ts`; on the server, `DevelopPass::render`), so the preview, the export
and parity need nothing more. The loupe builds one from the whole full-resolution source, lens-corrected at the map's
size, and hands it to every tile, so a tile's edges match the whole picture's (the engine test holds them within
0.001). Depth effects and the detail filters aren't in the loupe's map; at a reach of a fraction of a millimetre,
that doesn't show.

**Stocks** (module `film`; `tonality_color::stock`; how to make one: [STOCKS.md](STOCKS.md)). A stock is data, never
code: a file read from its maker's datasheet. It is imported into an install (`POST /api/stocks`), kept as it came in
`<state>/stocks/<id>.json`, handed to the worker, exported as it came (`GET /api/stocks/{id}/file`), and shared at its
owner's discretion. The repository ships none; tests and parity use a synthetic stock made for the purpose
(`crates/color/testdata/synthetic-stock.json`, marked "not a product"). Adding a stock never needs a rebuild.

- **The file** carries what the model takes, and nothing derived from it: its identity (the id, the name as the maker
  writes it, the maker, and the sheet's title, publication, date and URL); for black and white, the spectral
  sensitivity sampled every 10 nm from 380 to 730 nm, and the characteristic curve as the points read off its graph,
  with the developer and time it was made with and the sheet's ISO; for colour, each layer's curve and sensitivity,
  and the three dyes' spectral densities. Each spectrum states the wavelengths its graph covers, and the file is
  versioned (`format`, `version`).
- **Refused, never completed.** An import is checked (`StockFile::parse`), and refused for an unknown version; a
  spectrum whose sheet doesn't cover 380–730 nm, unless its trace has reached zero where the graph ends (zero stays
  zero past it; nothing else is ever assumed past a graph); a curve that doesn't show its toe down to fog (from
  0.1 log E below its speed point), or stops before the print's white at the default tone (grey + `DEFAULT_WHITE_EV`
  stops); or points that a toe, a straight line and a shoulder miss by more than 0.05 density. The refusal names the
  quantity and the range. A value is never extended by holding the last one. Inside a log-scale graph, a wavelength
  below its floor (where the sheet draws nothing) is none, and the file says where the floor is.
- **Derived by the app** (`StockFile::model`): the sensitivity's shape, with its largest value at 1 (a log scale taken
  out of the log), and the fitted curve (`Fit::of`: Nelder–Mead from nine starts, the original project's `fit.py`,
  ported): `fog + G·(w·sp((log E − e₀)/w) − c·v·sp((log E − e₁)/v))`, with `sp(u) = ln(1 + eᵘ)`. That is a toe that
  becomes the straight line, and a shoulder that takes `c` of the gradient away. Middle grey sits 1.2 log E (Zone V,
  four stops over Zone I) above the speed point at fog + 0.1, which is where Kodak's Tri-X 400 curve, in lux·s, puts
  it, on ISO 400's 0.8 / 400 lux·s. The browser takes the derived model from `GET /api/stocks/{id}` and hands it to
  the packer, which stays synchronous: an edit naming a stock not yet fetched packs without it, and draws again once it
  arrives.
- **Rendering.** An edit names a stock by its id in `Monochrome.film`, where a film class would be. The sensitivity
  takes the class's place in black and white's table. `stock = [1, toe at, toe width, shoulder strength]` and
  `shoulder = [at, width]` reach the develop pass, which bends exposure after grain (`develop/stock.wgsl`) by the
  curve's shape, scaled to a slope of 1 at grey. So the deepest shadows flatten into fog, and the grain with them; the
  highlights go over the shoulder; and grey and the midtone slope are kept. The print puts the fog half a stop over
  the tone map's black point (`tone_params`): the black point moves to the curve's floor, Blacks still moves it from
  there, and the steepness follows the narrower range. The gradient itself is the print's. This applies to a RAW
  only: a developed file keeps its own tones, and takes just the sensitivity.
- **A stock the install lacks** (an edit made where the stock was, opened where it isn't, or a build without `film`)
  is kept in the edit, and the edit isn't rendered (§4, "What an edit needs"). The incomplete-edit panel offers to
  import its file (with `/help/stocks`, the short version of STOCKS.md), or to edit without it.

*Named products use their own data.* Generic items, such as the film classes and the developer kinds, may rest on
assumptions. Anything carrying a product's name rests on that product's own sheet or a published standard, and a stock
whose sheet doesn't cover what the model needs is refused rather than completed.

**Colour film, spectrally** (module `film`). `crate::slide` renders a colour reversal stock from its datasheet
alone: each layer's spectral sensitivity, the three characteristic curves and each dye's spectral density,
as the stock's file carries them (docs/STOCKS.md; the repository ships no stock, and the tests and parity cases
use the synthetic one in `crates/color/testdata/`). It was built on FUJICHROME PROVIA 100F's sheet (AF3-036E):

1. The scene's spectrum: each colour's reflectance (Jakob and Hanika) under the scene's light, at the exposure a
   reflected-light meter gives ISO 100 for Tonalité's middle grey (ISO 2720: q·K/S = 0.65 × 12.5 / 100 lux·s).
2. Each layer's exposure through its sensitivity. FUJIFILM's sensitivities are relative (read as absolute, density
   1.0 would take ~0.1 J/cm², 10⁸ times what an ISO 100 film needs), so each layer is placed on its curve through the
   light the curves were exposed with — the sheet's "Daylight", **ISO 7589's sensitometric daylight**.
3. The characteristic curves give Status A densities, as the sheet measured them (a Fuji FAD-30S densitometer).
4. The dye amounts that read those densities through **ISO 5-3's Status A spectral products**, by Newton's method.
5. The slide on the sheet's ISO 3664 light table (CIE D50), the eye adapted to it (Bradford), on the display.

Both ISO tables are licensed, and stay **out of the public repository and image**. The owner found them: Status A in
ANSI/ISO 5-3-1995 (ANSI/NAPM IT2.18-1996, table 3: log₁₀ spectral products at 10 nm, with slopes beyond each listed
range; ISO 5-3:2009 keeps the same 10 nm values), and ISO sensitometric daylight in ISO 7589-1984, table 1 (D55 × the
ISO standard lens, at 350–690 nm, and 0 beyond, where Provia's layers see nothing and the eye sees under 0.1 % of a
lux). The current edition is ISO 7589:2002; its daylight table is still to be compared. With both, a metered middle
grey in ISO daylight renders [0.074, 0.080, 0.089]: equal Status A densities of about 1.1, slightly cool on the D50
light table.

They are read at run time from the operator's own files, named by `TONALITY_STATUS_A` and `TONALITY_ISO_DAYLIGHT`
(`Densitometer::parse`, `parse_spectrum`). Tests run the mechanics through a stand-in densitometer and D55
(`slide::stand_in_standards`), which render no real slide.

*What the develop pass reads.* Two tables (`develop/slide.wgsl`, eight corners each, since rgba32float does not
filter): each colour's three layer responses over the colour cube (`exposure_lut`), and the slide's colour over
layer log H, 65³, in log₂ (`response_lut`; within 2 % between lattice points). A pixel's responses are its
largest channel times the table's at its chromaticity, as light is linear; `SlideProfile`'s three offsets put
each layer's response on its own curve, and clamping to the table's domain is what holds every curve flat past
its ends — so an unexposed frame comes out at full density, as a reversal stock does. The stock takes the place
of the neutral tone map, and `Film.amount` mixes the two; `Film.interlayer` has no part in a sheet's chain and
is ignored (the editor hides it for a stock).

*Grading what comes out.* A stock's output is a rendered picture — a slide on a light table — so the tone
controls and the user's curve act on it the way they act on a developed file (`tone_display_curve_in`, with
`DevelopParams.slide_tone` carrying them in that form): the identity where they sit at their defaults, so the
chain's own colour is what appears, and a grade on top when they are moved. The knee is held at 1, because
Exposure has already moved the film along its own characteristic curve and the sheet's shoulder is the one
that counts. This replaced the first arrangement, where those controls reached the picture only through the
neutral rendering — which meant that at a full Amount, Contrast, Blacks, Whites, Highlights, Shadows and the
curve did nothing at all while still moving. Exposure worked throughout, since it is the film's exposure.

*Which side holds what, and why.* `pack` is compiled to wasm so that the browser packs the same uniforms, and the
browser must hold no ISO table. So a stock is split in two:

- **The profile**, meaning the response table and the three offsets (everything a standard touches), is measured on
  the server from the operator's files. It takes about four seconds, a quarter of a million dye solves, and is cached
  per stock (`tonality_worker::stocks`, in memory and under `cache/stocks`, with `PROFILE_VERSION` in its name, so a
  changed chain measures again). `GET /api/stocks/{id}/profile` serves it, and `GET /api/stocks/{id}` its numbers
  (`slide`). The browser fetches the table once per stock and uploads it straight to the GPU (bindings 6 and 7 of the
  develop pass). Neither standard can be recovered from it: it is a table of colours and three numbers.
- **Everything else**, the sheet's sensitivities and the scene's light, is public, so `exposure_lut` is built per edit,
  on whichever side is rendering.

A deployment without the two files still imports, lists and hands back a colour stock's file, but renders none.
`GET /api/stocks/{id}` then has `slide: null`, the worker answers 409, and an edit naming the stock is an edit missing
it ("What an edit needs"). It isn't shown: the panel offers to edit without it (film rendering on its per-channel
curves), and the Colour film section says why.

Edges, stated: a spectrum is what its sheet shows and nothing more. A graph that has reached zero inside its own
range is zero past it ("zero stays zero", the owner's rule); one still above zero where it ends short of
380–730 nm is refused, not completed. Whether to use only what such a sheet covers waits on the owner
(`tonality-dev stock ends` measures what the missing ends weigh; docs/HANDOFF.md). Viewing places the light
table at the display's white, so the slide keeps its density: a slide's middle grey is darker than Tonalité's
neutral rendering of the same exposure, as it is on a light table.

**Alternative processes** (module `film`; `Monochrome.process`; Black and white → Print; `tonality_color::process`,
`develop/process.wgsl`). Black and white is printed as a **cyanotype** or made as a **tintype**, each in colours
computed from a model of its materials under D65, not picked by hand.

- **A cyanotype** is Prussian blue formed in cotton-rag paper, whose reflectance runs from 0.80 to 0.86 across the
  spectrum. Its absorbance is a broad band centred at 700 nm (σ 110 nm) over a weak 15 % everywhere. Its peak density
  is solved so that the print's visual density reaches the ≈ 1.3 measured on cyanotypes: the band's shape decides the
  colour, and the measurement the range. The photo's luminance picks a density by Beer–Lambert, per channel.
- **A tintype** is collodion silver (a warm grey, from 30 % to 50 % reflectance) beside black japan (4 %), mixed
  additively, over about 3.5 stops.
- Each process's lightest surface is shown at 0.9 of white. These are generic processes, so the materials approximate
  their published characteristics; every number is in `process.rs`.
- **Checked:** `cyanotype_is_prussian_blue_on_white` (the deepest tone's hue is 249°, its visual Dmax 1.30),
  `tintype_is_warm_silver_on_black`, and the parity cases `cyanotype` and `tintype` (ΔE 0).
- **Not yet:** digital negatives for real cyanotypes, which need a step tablet scan.

**Grain.** `EditParams.grain { amount, size }` makes each spot's exposure flicker as a negative's grains do, before the
tone map, in colour or black and white, on a RAW or a developed file (`develop/grain.wgsl`).

- **The noise is procedural**, not a stored map: two octaves of value noise, with clumps at the grain's size and grains
  at half of it. The lattice values come from an integer hash of the pixel's place in the whole frame (pcg2d, from
  Jarzynski and Olano's 2020 paper in JCGT): four 16-bit uniform values summed to a near-Gaussian one.
- **The same on every GPU**, thanks to integer maths and an exact multiply: parity's grain cases are identical between
  the browser and the server.
- **No pattern.** Interpolated value noise is divided by its own spread at that position, so the lattice leaves no
  pattern of stronger and weaker grain.
- **The frame's position.** The develop pass adds `MaskParams.frame`'s offset, so a loupe tile's grain is the
  export's at the same pixels.
- **Size** is a grain on a 35 mm negative, from 5 to 40 µm (`Grain::microns`, doubling every third of the slider),
  turned into pixels from the frame's long edge at each rendering, so the grain keeps its share of the picture at
  every size. Where an octave is finer than a pixel, its lattice is the pixels, and its strength falls with the
  grain's size over the pixel's (Selwyn's law: granularity × √(area seen) is constant). So the proxy shows what a
  scaled-down export would, and the full-size export shows the grain itself.

**Halation** (`Film.halation`, Film → Halation). Light that crossed the emulsion reflects off the back of the film
base and exposes the red-sensitive bottom layer again: a red glow just beside bright things. Without an
anti-halation backing (CineStill's films, their rem-jet removed) the reflected share is of the order of 10–20 %; with
one, about 1 % — so 100 is `HALATION_MAX` = 0.15. The base is about 0.13 mm thick and total internal reflection
past the critical angle (≈ 42° at n ≈ 1.5) puts the strongest reflection in a ring about 0.24 mm out, modelled as a
Gaussian of `HALATION_MM` = 0.12 mm on a 36 mm frame (a ring kernel is the refinement if pictures ask for it).
Rendered with black and white's adjacency map machinery, which colour film never uses: the map pass returns the red
layer's linear exposure, the blur takes halation's reach (carried in the developer's reach lane, which colour leaves
free), and develop adds `k ×` the blurred red back — into red, and `HALATION_GREEN` = 15 % of it into green, the
reflected light being mostly red — as light, before the grain. Divided by `1 + k`, so a flat field is left as it
was, as a print's colour correction takes out a uniform cast: what remains is the glow. Generic colour film only (a
named spectral stock's chain is its sheet's). Checked: `halation_glows_red_beside_bright_things` (beside a
highlight, red goes from 0.011 to 1.0 and green to 0.31; far from it nothing moves), and parity case
`film-halation` (ΔE 0; each side builds its own map).

**Grain per dye layer** (`Grain.layered`, Film → Dye layers). Colour film has three emulsions — red-, green- and
blue-sensitive — each grained on its own, its grain growing with that layer's own density. In film rendering from a
RAW, Dye layers gives each channel its own noise (octaves of its own from the same hash, so the browser and the
server still agree) and its own σ from its own exposure (`grain_apply_layers`), each keeping its mean. Independent in
the working space, where the layers are, the three show on screen as colour in the grain: the Rec.2020 → sRGB
matrix's negative terms even correlate them negatively, and film's interlayer effects more so. Black and white has
one emulsion and a developed file is a print, so both keep one grain; so does the neutral rendering. New grain in
film rendering starts with Dye layers on; an edit saved before the field existed reads it as off and keeps its grain.
Checked: `grain_per_dye_layer_decorrelates_the_channels` (one grain moves the channels together, correlation 1.00;
per layer −0.44; the level is one grain's to 0.1 %), `grain_per_dye_layer_only_in_colour_film`, and the parity case
`grain-film-layers` (ΔE 0). The relative grain of the three layers is taken as equal: no datasheet surveyed gives it
per layer, so a named stock's would need measuring.

The flicker is in exposure, `exp2(σ·n)`, with its mean kept (`− σ² ln 2 / 2`). Grain is denser where the
negative is, so σ grows with the pixel's place between the black and white points (`√((0.2 + t)/1.2)`); the
tone curve then flattens it in the deep shadows and the clipped highlights, and more contrast shows more of it,
as a harder paper grade does. A developed file is already a print: its σ is shaped `4e(1 − e)` on the encoded
value instead. Amount 100 is a σ of 0.6 stop. Colour grain is one value for all three channels (luminance
grain), unless Dye layers (above) gives each channel its own.

**Channels** (the owner, 2026-12-24, from a fault that had red and blue in each other's place: "I liked the effect"). Effects → Channels feeds each channel of the picture, red, green, blue and alpha, from a channel of one's choice, or from nothing. `EditParams.channels` (`tonality_color::channels::Channels`) names the source of each, the sources turned `off`, where the change is made (`stage`), and the `background` with whether it is there (`fill`). Absent is the picture as it was, to the bit; no process version changes. A photo is opaque, so alpha as a source is 1 everywhere: in a colour's column it fills that colour, and a colour in alpha's column makes the photo as opaque as that colour is bright.

- *On the finished picture* (`picture`, the default, and all a developed file has): the pass `client/channels.wgsl`, after develop and the LUT and before a soft proof. The channels are linear **sRGB's** whatever the output space, so an edit is one picture on every screen and in every export; what a swap takes outside the output space is clipped to it.
- *On the photosites* (`photosites`, a RAW only; the owner: "Both options available for raw images where photosite data is available, only swap channels on compressed formats"): the camera's own red, green and blue, white-balanced and exposed. With M the matrix from there to the working space (Primaries in it) and S the change, develop applies M·S·M⁻¹ (`DevelopParams::sites`, `develop/channels.wgsl`), which needs no camera RGB at hand. It runs after Dehaze, whose airlight is measured in the photo's own colours, and before the light controls, so black and white, film and the mixer all work on the result; the map pass for halation and adjacency has it too.
- *The background*: a wheel (OKLab hue; saturation as a share of the most chroma sRGB holds at that hue and lightness, so no colour is clipped) and Luminance (OKLab lightness, 0 to 100). An opacity is the source channel's **encoded** value, and the mix over the background is of encoded values, as viewers of transparent files make it.
- *No fill* leaves the picture's alpha in the texture. The editor and the worker's preview show it over a board of two greys (`view.wgsl`, `overlays::board`); the loupe's tile is a PNG with alpha; a PNG and a TIFF have a fourth, unassociated sample (a PNG no colour where nothing shows); a JPEG and a film's frame are over black (`Provided::opaque`, `export::transparent`).

**The uniform buffer.** The develop pass's uniform, `DevelopParams` (688 bytes, `crates/color/src/params.rs`), is
written once, in Rust. Its WGSL is generated into `shaders/uniforms/develop_params.wgsl`, where each field's comment
says what it carries; that file is the reference, not a copy here. `#[derive(Uniform)]` (`crates/uniform`) writes it
from the struct, and the browser packs the uniform with the same Rust compiled to WebAssembly, so a field added to the
struct can't silently shift the offsets. The `uniforms` test fails when the file is stale, and checks every offset
with naga.

**Parameter flow.** Slider input → params store (Svelte 5 `$state`) → derived CPU values (WASM: WB → multipliers and matrix; curve → LUT) → `queue.writeBuffer` → dirty flag → next `requestAnimationFrame` runs develop → view → histogram. Undo snapshots on `pointerup`, not per input event.

**Device loss.** Safari drops the GPU device when a tab goes to the background; so do other mobile browsers. On `device.lost`: request a new adapter, re-upload the proxy from Cache Storage, rebuild pipelines. The params store is untouched.

**Memory on an iPhone** (2,560 × 1,707): sourceTex 35 MB, developedTex 35 MB plus 12 MB of mips, LUT/bins/uniforms under 1 MB — about 82 MB, well inside what Safari allows a tab.

## 8. Histogram and clipping

```wgsl
@group(0) @binding(0) var developed : texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> bins : array<atomic<u32>, 1024>; // R, G, B, luma × 256
@group(0) @binding(2) var<uniform> H : HistParams;                              // dims, stride

fn bin(v: f32) -> u32 { return min(u32(max(v, 0.0) * 256.0), 255u); }

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let p = id.xy * H.stride;
  if (any(p >= H.dims)) { return; }
  let e = srgbEncode(textureLoad(developed, p, 0).rgb);   // bins match the screen
  atomicAdd(&bins[bin(e.r)], 1u);
  atomicAdd(&bins[256u + bin(e.g)], 1u);
  atomicAdd(&bins[512u + bin(e.b)], 1u);
  atomicAdd(&bins[768u + bin(dot(e, vec3f(0.2126, 0.7152, 0.0722)))], 1u);
}
```

**Readback.** The bins are zeroed with `writeBuffer`; the pass is dispatched as `ceil(dims / stride / 16)`; the bins
are copied (`copyBufferToBuffer`) into a `MAP_READ` buffer, and mapped (`mapAsync`). If the previous readback hasn't
resolved, this one is skipped, never queued. 4,096 bytes cross to the CPU. A 16 × 16 workgroup is 256 invocations,
exactly WebGPU's default limit per workgroup.

**Clip overlays** are drawn in the view pass, before encoding and dither, with thresholds computed on the CPU as
`srgbDecode(254.5/255)` and `srgbDecode(0.5/255)`:

```wgsl
let m = max(c.r, max(c.g, c.b));
if ((V.flags & CLIP_HIGHS) != 0u && m >= V.hiT) { return vec4f(1.0, 0.0, 0.0, 1.0); }  // any channel at white
if ((V.flags & CLIP_LOWS)  != 0u && m <= V.loT) { return vec4f(0.0, 0.0, 1.0, 1.0); }  // every channel at black
```

The test runs after the tone map, so red means *the output file will clip here*, not "an intermediate value exceeded
1.0". Corner triangles on the histogram show the clipped percentage and toggle each overlay (`J` on a keyboard).

### Measure

The same counts, read rather than hovered. **Measure**, a fold under the histogram on the wide layout, states
what the rendering on screen holds:

| | |
|---|---|
| `at white` / `at black` | the clipped counts the histogram pass already returns, as a percentage of the pixels it counted |
| `probe, 0…255` | the probed place in the output's own encoding — what the exported file would carry there |
| `probe, linear` | its display-linear luminance (Rec. 709 weights) |
| `stops from grey` | `log2(Y / 0.18)`, which is how an exposure reads |
| `highest channel` | the greatest single channel there, which is what "at white" tests |

The probe reads a square about four proxy pixels out from the tapped place, averaged — a single pixel of a
proxy is noise. Its point is stored in the **picture's own frame**, the frame developedTex is in, so a crop, a
straighten, a turn or the flip all read the same place in the photograph. The readback is a
`copyTextureToBuffer` queued at the same gate as the histogram's, so it sees the picture as it stood when the
frame was drawn, whatever renders next, and no readback happens on a frame that would not already have run
one.

Each side of the flip (`\`, or hold on a touchscreen) keeps **its own** reading, named for the version it is:
flip to the compared version and back, and both columns stay on screen, which is the whole point — two
renderings of one photograph, read side by side instead of judged by eye. *Copy* writes the table as plain
text, so a measurement can leave the editor.

Without WebGPU, the server reads Measure while it is open or a probe is set (`POST /api/assets/{key}/sample`,
`from: developed`, `tonality_worker::sample`): the version on that side developed over the proxy WebGPU would have on
this screen, the probe's square cut and averaged as the browser cuts it, and the clipped counts over the output at
that size. The numbers are the ones the editor with WebGPU reads (`fallback-tools-smoke.mjs` compares them).

**Focus peaking** judges, too, what the pixels actually hold. The server measures a focus mask at full resolution
(`crates/engine/src/focus.rs`): high-frequency energy normalized by local contrast, so a crisp edge outscores a
blurred one of the same amplitude. It works on the demosaiced luminance, before any develop settings apply, so the
mask doesn't change when a slider moves. The editor fetches it with the proxy (`GET /api/assets/{key}/focus`), and
the view pass paints amber wherever it counts as in focus (`peak_t`), keeping red and blue for clipping. With the
module `masks`, peaking can be kept to the subject, and each face's eyes are rated for sharpness
(`$lib/modules/masks/peaking`). An export from the server paints the same overlays (`crates/worker/src/overlays.rs`).
Without WebGPU the server's preview paints peaking, on the subject alone too (`PEAK_SUBJECT`, `weigh_by_mask`, the
browser's `weighByMask` in Rust), and the editor rates the eyes from the focus mask WebGPU would peak with, at the
same size, so the marks are the same either way.

### An edit and the rendering it was made under

**Process version, in the core.** Every edit keeps the `PROCESS_VERSION` it was saved under (`SidecarDoc::edit`,
`History::version_of`; an edit stored without one counts as 11); a photo never edited, and Reset, are at the
current one. One thing depends on it: from **12** (`CAMERA_POINTS_VERSION`, 2026-12), a RAW's Blacks and Whites at
0 put black and white on the cameras' points, −5.8 and +4.65 stops from middle grey, instead of −8 and +3.63. The
sliders are stored as positions (`black_ev`, `white_ev` from the old points) and move both alike, so an edit from
before keeps its picture and its slider values, and a new one reads 0 at its start. From **13**
(`CAMERA_TONE_MAP_VERSION`, 2026-12-08), the tone map a ProRAW carries is on unless the edit turns it off; an edit from
before reads Off (§5, "The camera's own tone map"). From **14** (`CLARITY_VERSION`, 2026-12-21), Clarity is
calibrated to the common range; an edit from before keeps the Clarity it was made with (§7, "Local contrast"). A
preset or a pasted Light section brings Clarity's value, and the photo's own version renders it, as for the tone map
when the edit has not chosen. A new edit also starts with
the tone pad at X 50, Y 25 and Out-of-gamut colour at 0, Clip (the owner, 2026-12-08: "Out-of-gamut colour should
be at Clip by default"; it started at 100 from 2026-12 until 2026-12-22); those three fields read 0 when absent
from a saved edit, so no version is needed for them, and an edit that saved 100 keeps it. Pasting "Tone rendering" carries the version, since it decides where the
points sit. The choice was the owner's, by a blind A/B (docs/research/rendering-pipeline.md, "The defaults").
There is no update of an old edit to the current version yet: Reset takes a photo to it. Bumping the version
drops the worker's cached proxies (`cache_generation`), which are rebuilt as each photo is next opened.

What follows, to the end of §8, is the original project's mechanism (`migrate`, `adopt_current_rendering`). It was
left out of the core (docs/MODULES.md), and is kept here for when updating an old edit is wanted.

Stored references keep an old edit's picture: `migrate` pins `baseline_ev`, `white_zero_ev`,
`shoulder_order` and `highlight_bleach` to what the edit was approved with, so the person gets back the
photograph they chose. That is right, and it is not the whole story, because left alone it has two
consequences nobody chose.

**The original is not an edit.** A history begun under an older version stored *its* defaults in the root,
and `version_of` migrated them like any other node — so "open the original" handed back a rendering no one
had ever asked for, on a node that stands for the absence of an edit. It now returns `EditParams::default()`
outright: the original means this file as Tonalité renders it today. Only what is *handed out* changes;
`edit_of` still rebuilds the stored root as written, because every child's delta was taken against that and
replaying one onto a different base would move versions somebody did approve.

**An old rendering used to spread.** The references are inherited by whatever is edited from them, and
nothing stamped them as old: a version saved today, out of a sidecar from `PROCESS_VERSION` 2, came out
marked version 6 and rendering by version 2's rules — measured, before this changed. So a rendering nobody
could reach any more went on reproducing itself for as long as anyone kept editing, and the version number
said nothing about it.

So **editing an old edit brings it up to date first** (`adopt_current_rendering`, below). The photo says so
while it is still untouched — "changing anything brings it up to date, and the picture will change" — and
the first change carries the update with it. Afterwards the way back is offered for as long as the photo is
open; taking it restores the references and stops the asking **for that session only**, because an edit left
on old references is the thing this is here to stop. None of it is automatic in the background: nothing
changes until the person changes something, and Undo takes all of it back.

What this does **not** do is let the version-specific code go. A frozen or ported edit still has to render
its ancestors, and reading them still needs `migrate` — the version-1 curve anchors above all. What it does
is make the set of edits carrying old references **closed and shrinking** rather than self-renewing, which
is the precondition for ever removing any of it.

### Taking up today's rendering (the original project's, not in the core)

`EditParams::adopt_current_rendering` is the other direction from `migrate`. It sets the references a new
edit of this file would get and leaves everything the person set alone — Exposure, the curve, masks, film,
crop. Whites needs care, because it is stored as a white point and *read* as the distance from the
rendering's own: the offset is kept, so the slider still says what it said. Only references this file's
rendering actually reads are touched, so a developed file takes up the white point and nothing else — it has
no baseline, and `pack` holds its shoulder and bleach at zero anyway. That is also what makes
`behind_current_rendering` worth asking: nothing is offered, and nothing happens on an edit, unless
something would visibly change.

In the original project, the rule lived in `tonality-color` and reached the browser through `sc_adopt_rendering`,
so the two couldn't drift on what "today's rendering" means. It would come back the same way.

## 9. Export

Every export is kept: each distinct edit that gets exported becomes a numbered version. In the core, the finished
file waits in the worker's outbox until the browser downloads it. With the module `immich`, it can also go into the
person's Immich library, where the newest JPEG leads the photo's stack.

1. **Commit**: `PUT /api/assets/{key}/edit` with `If-Match` → the XMP is written → a new ETag.
2. **Create the job**: `POST /api/exports`, with an `Idempotency-Key` (one UUID per tap on Export), and
   `{ assetKey, editEtag, format, colorSpace, quality, longEdge }`, plus `destination` with the Immich module.
   - The api assigns the version under a per-photo lock and answers `202 { jobId, version }`. The job is
     pinned to that ETag; later edits don't touch it. Retrying with the same key returns the same job.
   - With Immich, an earlier export can answer instead: if `sc:Exports` already holds this ETag with these settings, *and that entry names an Immich
     asset*, the answer is `200 { version, immichAssetId }`, and nothing renders twice. Two things make it render
     anyway, under the existing version number and the recorded file name. One is the file being wanted on this
     device: the copy that was uploaded was deleted, so there are no bytes left to hand back. The other is the entry
     having no `immichAssetId`: an export that only ever went to the device, for which this is the upload it never
     had. What the entry already covers isn't done twice: the upload is skipped when the file is in the library, and
     the record is written only to add what this export did.
3. **Stream** the progress: `new EventSource('/api/exports/' + jobId + '/events')`.
4. **Render**: the worker, at full resolution.
5. **Deliver**: a download link in the `done` event; with Immich, the upload and the stack too.

**Destination** (module `immich`). `destination` is `immich` (the default, and what a client that sends nothing
means), `device` or `both`.

- `immich` uploads the file, stacks it, and drops the local copy.
- `device` and `both` keep the rendered file in the worker's outbox and put a download link in the `done` event, so
  the phone or laptop doing the editing is a destination in its own right, not only a remote control for the library.
  The browser hands the file to the share sheet where there is one (the path that ends in *Save Image* on a phone),
  and falls back to an ordinary download.
- Kept files are swept after 24 hours.
- The destination isn't part of what makes two exports the same version. So the same render asked for twice, once
  for each place, is one version, with one `sc:Exports` entry, which a later upload fills in with its `immichAssetId`
  rather than duplicating it.
- The sheet offers the other place as soon as a render finishes: *Also save to Immich* under a file that went to the
  device, and *Save to this device* under one already in the library. That one renders again, since its bytes are
  gone, and hands the result straight to the share sheet.

**Versions and file names.** A version is the *edit*: a new edit ETag takes the next number, and the same edit
exported again, in another format, size, quality, colour space or destination, reuses it. The file name carries the
rest, so two renders of one version never claim one name. The full-size sRGB JPEG at the default quality has the plain
name; anything else adds its shorthand, in the order size, space, quality. A render recorded before this rule keeps
the name it was recorded under, since those are the bytes in Immich.

| Export | File name |
|---|---|
| First exported edit, JPEG | `DSC_1234-v1.jpg` |
| Same edit, 16-bit TIFF | `DSC_1234-v1.tif` |
| Same edit, PNG | `DSC_1234-v1.png` |
| Same edit, JPEG at 2,048 px | `DSC_1234-v1-2048px.jpg` |
| Same edit, JPEG in Display P3 | `DSC_1234-v1-p3.jpg` |
| Same edit, JPEG at quality 80 | `DSC_1234-v1-q80.jpg` |
| Same edit, 1,024 px, P3, quality 100 | `DSC_1234-v1-1024px-p3-q100.jpg` |
| Changed edit, JPEG | `DSC_1234-v2.jpg` |

With Immich, uploads go into the internal library, under the storage template. With `fileCreatedAt` set to the RAW's
capture time, `DSC_1234-v2.jpg` lands in `2026/09.September/2026-09-14/`, the same folder path the RAW has in the
external library.

```
retry: 3000

id: 14
event: progress
data: {"stage":"denoise","stageProgress":0.85,"overall":0.52}

: keepalive

id: 22
event: done
data: {"version":2,"file":"DSC_1234-v2.jpg","immichAssetId":"…","stackId":"…"}
```

- The events are `queued {position}`, `progress`, `done`, and `failed {code, message, retryable}`.
- Each job's events sit in a ring buffer. On reconnecting, the browser sends `Last-Event-ID`, and the missed events
  replay.
- A `: keepalive` comment comes every 15 s. SSE still needs it against idle timeouts on carriers and proxies: one line,
  not a ping-pong protocol.
- The client calls `close()` on `done` or `failed`; otherwise `EventSource` reconnects after the server ends the
  stream.
- Safari suspends a background tab within seconds, which drops the stream. The render carries on on the server. On
  `visibilitychange → visible`, the stream reconnects and replays, or the page reads `GET /api/exports/{id}` if the job
  has already finished.
- Caddy's `reverse_proxy` flushes `text/event-stream` at once, with no extra configuration.

The full-resolution render develops the whole frame at once. Tiling it, for GPUs with little memory, is the first step
left in PORTABILITY.md. Its stages, with their share of the progress bar:

| Stage | Space | Progress weight |
|---|---|---|
| Decode, normalize, hot pixels | CFA | 5 % |
| Highlight reconstruction | CFA, white-balanced | 5 % |
| Demosaic (Bayer: RCD; X-Trans: LibRaw's Markesteijn) | camera RGB | 10 % |
| Denoise: variance-stabilized à-trous wavelet shrinkage | camera RGB, linear | 30 % |
| Develop 1–3 (shared WGSL) | → Rec.2020 linear | 5 % |
| Richardson–Lucy deconvolution on luminance, damped | Rec.2020 linear | 25 % |
| Resample to `longEdge` if set | linear | 5 % |
| Develop 4–5 + output transform (shared WGSL) | display | 5 % |
| Encode, metadata | — | 5 % |
| Upload and stack (module `immich`) | — | 5 % |

**Output file.**

- **JPEG**: 8-bit, 4:4:4, at the quality chosen in the export sheet (default 92), with a triangular dither before
  quantizing, encoded with `jpeg-encoder`. **TIFF**: 16-bit, uncompressed, with the `tiff` crate. **PNG** (the owner,
  2026-12-25: a TIFF's "file sizes are quite large, even at small export scale"): 8-bit, with the JPEG's dither,
  compressed without loss by the `png` crate, one flat picture. Of an iPhone's photo at 2,048 px: 18 MB as a TIFF, 3.4
  as a PNG, 0.5 as a JPEG; with transparency 24 and 4.2. The dither is about 15 % of a PNG, and kept for its skies.
- **The ICC profile** embedded is the compact sRGB or Display P3 v4 profile from Compact-ICC-Profiles (CC0).
- **Camera metadata**: `exiftool -tagsFromFile <raw> -all:all -Orientation=1` (the pixels are already rotated).
  ExifTool runs as a separate process; without it, the export carries only Tonalité's own XMP.
- **The export's own XMP** carries an `sc:Sidecar` wrapper with `SourceSHA1`, `Version`, `EditETag` and the complete
  edit parameters. So every version holds the edit that produced it, and the link back to its original lives in the
  file itself. Immich reads a JPEG's embedded XMP the way it reads a sidecar, so the wrapper matters there too.

**Upload and stack** (module `immich`; the api, with the person's Immich API key):

1. The worker writes the file to `/cache/outbox/<jobId>/` with a manifest.
2. `POST /api/assets` (multipart): `assetData`, `filename` = `DSC_1234-v2.jpg`, `fileCreatedAt` = RAW capture time, `fileModifiedAt`. Immich 3.1.0 has no `deviceAssetId` or `deviceId` fields; it detects duplicates by checksum per user and answers `{ id, status: "duplicate" }`, which counts as success.
3. Stack. In 3.1.0, `POST /api/stacks { assetIds }` makes the first ID the primary and merges in any existing stack whose *primary* is listed; a non-primary member listed there is pulled out of its stack instead. So the api reads the RAW asset's `stack.primaryAssetId` and sends:

   | RAW's state | JPEG export | PNG or TIFF export |
   |---|---|---|
   | Not stacked | `[export, raw]` | `[raw, export]` |
   | Stacked | `[export, currentPrimary]` | `[currentPrimary, export]` |

   Every merge creates a new stack ID, so Tonalité never stores one. No separate call to change the primary is needed.
4. Record the version in `sc:Exports` in the RAW's sidecar — as a new entry, or by filling in the one this
   render already has (the same edit and the same settings, so the same file) with where it has now reached.
5. Delete the outbox entry, unless the device asked for the file too. On restart the api retries leftover outbox entries with backoff, so an Immich outage never loses a finished render.

Step 4 is the one failure that doesn't sink the export. A render that reached Immich isn't lost because the sidecar
couldn't be written, most often because the api's container has no write access to a library folder. So that failure
is reported as a `warning` event and stepped over: the photo's version history misses an entry, and the file the
person asked for still arrives.

**Also confirmed** in the 3.1.0 source: stack creation checks `asset.update` on every listed asset, and a merge keeps all members of the absorbed stack.

## 10. API

The api's routes (`router` in `crates/api/src/lib.rs`):

**Who is asking** (`tonality_api::person`). The core is one person, `LOCAL`: no sign-in, and Recent, settings and
presets are one record each. With the `immich` module and `[immich] url` set, a request is signed in with an Immich
API key (`POST /api/session { apiKey }`, checked by `GET /api/users/me`, the key sealed with ChaCha20-Poly1305
under a per-install secret, the browser holding only an HttpOnly session cookie). A layer around every route
answers `401` to `/api/…` without a session (liveness and sign-in excepted), sends `/open` to the sign-in page and
back, and runs a signed-in request as its person (`person::run_as`): no handler takes a user. Records are kept per
person (`person::id()`), and a person opens only the photos they opened themselves (the module's `access`
records, through `person::may_open` and `person::admitted`). What they may open in the first place: a folder
Immich holds (`immich_prefix`) is not browsable — its photos are opened through Immich, which says who may see
each —, a per-person folder (`per_user`) is narrowed to their own subfolder (storage label, else id), and a photo
is opened by its path (`/open?path=`) only where `[server] allow_path_open` says so (`person::folder`,
`person::may_open_paths`; the module's `signin::browsable_folder`). An export job answers only the person who
started it. A first sidecar is announced to Immich only in a folder marked `moves_files` (its internal library,
whose originals it moves).

| Method | Path | Purpose |
|---|---|---|
| GET | `/api/health`, `/api/capabilities` | Liveness; whether the worker has a GPU, and which adapter (PORTABILITY.md); with the `masks` module and its models, the masks they can make (`maskNames`), offered before any is made |
| GET, PUT | `/api/settings` | The person's settings |
| GET | `/api/recent` | Photos opened lately |
| GET | `/api/folders`, `/api/folders/{root}/list?dir=` | The roots, and one folder's photos and subfolders |
| POST | `/api/folders/{root}/open` | Admit a photo, `{ assetKey }` |
| GET | `/api/folders/{root}/thumb?path=&longEdge=` | A photo found by browsing, as a tile (at most 256 px): as its edit renders it, or Immich's thumbnail where it isn't edited and Immich has it. Not opened (not in Recent), and only a tile-sized proxy is built (no editor's proxy ahead). An ETag of the photo and its edit, so an unchanged tile is a 304 |
| GET | `/open?path=` | Admit by absolute path, `303` to the editor |
| GET, POST, DELETE | `/api/presets`, `/api/presets/{id}` | Presets |
| GET | `/api/assets/{key}/meta`, `camera`, `focus`, `thumb` | Metadata and colour model, the camera's own rendering, the AF point, a thumbnail |
| GET | `/api/assets/{key}/proxy?long_edge=` | RGBA16F bytes (§5) |
| GET, PUT | `/api/assets/{key}/edit` | The edit + `ETag`; a save is a history node, `If-Match`, `412` on conflict |
| GET | `/api/assets/{key}/history` | The history tree |
| POST | `/api/assets/{key}/history/checkout` | Make a node the current edit |
| PUT | `/api/assets/{key}/history/{node}/label` | Name a version |
| DELETE | `/api/assets/{key}/history/{node}/after` | Delete every version after a node and make it current; on `original`, the reset |
| POST | `/api/assets/{key}/loupe` | A 1:1 tile, developed on the server |
| POST | `/api/assets/{key}/spot-source` | Where a new heal or clone takes its patch from, for an editor without WebGPU: `{ edit, longEdge, at: [x, y], radius }` → `{ from: [x, y] }`, chosen as the browser chooses it (`retouch::choose_source`) in the proxy at `longEdge` with the edit's spots applied |
| POST | `/api/assets/{key}/upright` | Upright for an editor without WebGPU: `{ edit, colorSpace, longEdge, mode, focal, proof? }` → `{ geometry }`, null when the photo hasn't the lines `mode` (`level`, `vertical`, `full`) needs; the proxy at `longEdge` developed with the edit, its luminance taken as the browser takes it and solved by the same code (§15, "Upright") |
| GET | `/api/assets/{key}/sessions` | What the worker holds of a photo and how often it decoded it whole since it started: `{ held: [{ toneMap, megabytes }], opening, decodes: { sessions, proxies } }` — a test's count, or a look into the server's memory |
| POST | `/api/assets/{key}/sample` | What lies under a point, for an editor without WebGPU (`tonality_worker::sample`): `{ edit, colorSpace, longEdge, at: [x, y], radius, from }` over the proxy at `longEdge` (the one WebGPU would have on this screen), `proof?` as for the preview. `from: source` — the proxy as decoded, `at` before lens correction, the square `radius` pixels out with its clipped pixels left out (the eyedroppers) — and `developed` — the edit developed, `at` in the picture before the geometry (Measure's probe) — answer `{ rgb: [r, g, b] \| null, max, count }`, `developed` with `clipping: { atWhite, atBlack, counted }` over the output; `blocks` answers `{ blocks: [[r, g, b], …] }`, the proxy box-averaged to at most `radius` a side (a negative's start) |
| POST | `/api/assets/{key}/preview` | The whole photo developed on the server, JPEG, with its histogram in `x-histogram` — for browsers without WebGPU: `{ edit, colorSpace, longEdge, overlays, region?, mask?, proof? }`, `proof` the soft proof's options (`{ id, intent, bpc, paper, warn }`, module `proof`), applied after develop as WebGPU applies it. `overlays` is the view's flags, painted in as `view.wgsl` draws them (1 highlight clipping, 2 shadow clipping, 4 focus peaking, 8 the mask of layer `mask` shown, greying what it leaves out, 32 with 4 peaking on the subject alone, the focus mask weighed by the subject mask as `weighByMask` does); with `region` (left, top, right, bottom, fractions of the output), only that part, and no histogram: what a zoomed-in editor shows |
| POST, GET | `/api/exports`, `/api/exports/{id}/events` | Start an export; its progress as `text/event-stream` |
| GET | `/api/exports/{id}`, `/api/exports/{id}/file` | An export's status; the rendered file, for a download |
| POST | `/api/debug/parity` | A browser's parity renders, where `parity_uploads` is on |
| POST, GET | `/api/client-log` | A page's diagnostic log, where its person turned it on; a session's lines read back by who administers the server (ARCHITECTURE.md, "The diagnostic log") |

Each module adds its own routes, only in a build that has it (`module_routes` in `crates/api/src/lib.rs`):

| Module | Method | Path | Purpose |
|---|---|---|---|
| `luts` | GET, POST | `/api/luts` | The LUTs, and uploading one |
| `luts` | GET, DELETE | `/api/luts/{id}` | One LUT's table, or removing it |
| `proof` | GET, POST | `/api/proofs` | The printer profiles, and uploading one |
| `proof` | DELETE; GET | `/api/proofs/{id}`; `/api/proofs/{id}/table` | Removing a profile; the proof's table |
| `film` | GET, POST | `/api/stocks` | The stocks, and importing one |
| `film` | GET, DELETE; GET | `/api/stocks/{id}`; `/api/stocks/{id}/file`, `/profile` | A stock, or removing it; its file as imported, and a colour stock's measured profile |
| `copies` | POST; PUT, DELETE | `/api/assets/{key}/copies`; `/api/assets/{key}/copies/{id}` | A new virtual copy; renaming or removing one |
| `masks` | GET | `/api/models`, `/api/activity` | The models and add-ons; what the models are doing now |
| `masks` | GET; POST | `/api/assets/{key}/masks`, `/masks/{name}`; `/masks/refine` | A photo's masks, and one of them; refining the subject's edges |
| `intake` | POST; GET; DELETE | `/api/intake`; `/api/intake/folder`; `/api/intake/folder/{key}` | An upload; the editing folder's photos; removing one |
| `immich` | GET, POST, DELETE | `/api/session` | The session: who is signed in, signing in, signing out |
| `immich` | GET; GET, POST | `/api/immich/assets/{id}/thumbnail`; `/api/picks/{token}` | An Immich photo's thumbnail; the pick page's candidates, and choosing one |
| `immich` | GET | `/manifest.webmanifest` | The web manifest, with the share target |

The edit's shape is `EditParams` in `crates/color/src/params.rs`; the web app's TypeScript is generated from it
(`web/src/lib/generated/`).

## 11. Interface

The interface follows [STYLE.md](STYLE.md): its tokens, its components, and its layouts for a phone upright, a phone
on its side and a desktop. This section keeps the behaviour behind them.

**Stack.** SvelteKit (static adapter) and Tailwind CSS, with Tonalité's own design kit (`web/src/lib/ui/kit/`). No
component library is used, and the icons are drawn in the kit.

**Design target.** A phone first: about 70 % of use is on a phone (UX-PLAN.md). A tablet and a desktop get the wide
layout, but every interaction is designed for a thumb first.

**Neutral surfaces.** Every surface is a pure grey, because a tinted interface shifts how white balance is
perceived. One soft blue accent marks what is selected, and nothing else. The values are STYLE.md's tokens.

**Safari on iOS:**

- The layout is in `dvh` units with `env(safe-area-inset-*)` padding, so the sheets clear the home indicator and
  Safari's toolbar.
- The canvas has `touch-action: none`, and `gesturestart` and `gesturechange` are prevented there, so a pinch zooms
  the photo rather than the page; Safari ignores `user-scalable=no`.
- The editor has `-webkit-touch-callout: none` and `user-select: none`, so pressing and holding shows the as-shot view
  instead of the callout menu.
- Controls stay 24 px clear of the screen's left edge, away from Safari's back swipe; drafts cover an accidental
  swipe anyway.
- `theme-color` is `#161616`, so Safari's toolbar matches the editor.

**Sliders** (`lib/ui/Slider.svelte`; sizes in STYLE.md):

- Touching the row doesn't make the value jump: a drag adjusts it from where it is.
- Moving the finger up, off the row, lowers the gain (full, ½, ¼), for fine work without a separate precision mode.
- Bipolar sliders (Temperature, Tint, Exposure, the mixer) fill from their default tick, and the Temperature and Tint
  tracks carry low-chroma gradients.
- The default is a detent. iOS Safari gives web pages no haptics, so the detent is a magnetic zone where the thumb
  catches, and pushing on releases it without a jump; Android also vibrates (`navigator.vibrate`).
- A double tap resets the value; a tap on the value lets you type it; the arrow keys step it, ×10 with Shift.
- Pressing and holding the photo shows the as-shot rendering.
- Floating overlays use a backdrop blur, switched off during drags: `backdrop-filter` over a live WebGPU canvas costs
  a phone frames.

**Keyboard** (`lib/editor/keys.ts`; `?` lists every shortcut): `\` before and after, `Escape` to close a sheet or
stop picking, `+` and `−` to zoom a step about the middle of the view (through 50, 100, 200 % and the stops between,
each press at least a sixth further; `viewport.ts`, `zoomStep`) and `0` back to fit, with WebGPU and without, and the
others the list shows. With ⌘ or Ctrl, `+`, `−` and `0` stay the browser's own zoom.

**Where the code is**: ARCHITECTURE.md, "Where to change things".

## 12. Repository and deployment

```
LICENSE, NOTICE, THIRD_PARTY_NOTICES.md   Apache-2.0; credits; every dependency and ported file
CLAUDE.md                source rules for implementing agents
deny.toml, about.toml    cargo-deny licence allowlist; cargo-about notice generation
Dockerfile               the image: `tonality serve` over /photos
deploy/                  compose.yaml, tonality.toml.example
dev/                     the dev container (`run`, `serve`, `bootstrap`, `bench-ingest`)
.github/workflows/       CI (tests, clippy, parity), the image, the single binary
third_party/libraw/      pinned LibRaw source (CDDL-1.0), git submodule
shaders/                 the single WGSL source for browser and worker
crates/                  see ARCHITECTURE.md
web/                     the SvelteKit app; web/libraw builds LibRaw for the browser
docs/                    this specification, HANDOFF, ARCHITECTURE, and the rest
```

### Publishing and licences

Tonalité is published under Apache-2.0, as container images on GitHub Container Registry and as a single file on each
GitHub release. It reuses existing code wherever it fits, with credit. Apache-2.0 is as permissive as MIT, and adds an
explicit patent grant and the `NOTICE` file's convention for credits; MIT would also work. This is the common
reading of these licences, not legal advice.

**What publishing changes.** A published image or file is distribution, so the licence of every component inside it
applies. Everything below allows that under Apache-2.0. The obligations are notices, credit, and pointing to the
source of the one file-level copyleft piece, LibRaw. NVIDIA's driver libraries are never in the image: the container
toolkit mounts them from the host at run time.

**Reused code**

| Stage | Project | Licence | How Tonalité uses it |
|---|---|---|---|
| RAW decoding | LibRaw (LibRaw LLC; builds on Dave Coffin's dcraw) | LGPL-2.1 or CDDL-1.0 — Tonalité takes CDDL-1.0 | Pinned source in `third_party/libraw`, statically linked through Tonalité's own flat C shim and Rust FFI (`crates/libraw-sys`; written here, not adapted from `libraw-rs`). CDDL is file-level: LibRaw's files stay CDDL and their source is linked from the notices; Tonalité's own code is unaffected. LGPL-2.1 would oblige letting users relink a static binary |
| Bayer demosaic (RCD) | vkdt `demosaic/rcd_conv.comp`, `rcd_fill.comp` (Johannes Hanika) | BSD-2-Clause | Ported GLSL → WGSL. None of the vkdt files in `demosaic`, `hilite`, `denoise`, `deconv` or `filmcurv` carries a GPL marking |
| X-Trans demosaic (Markesteijn) | LibRaw `xtrans_demosaic.cpp` | CDDL-1.0 | Not ported (the plan was a WGSL port): full-resolution exports run LibRaw's own Markesteijn inside LibRaw; proxies are binned 3×3 by Tonalité's own `shaders/ingest/xtrans_bin.wgsl` |
| Highlight reconstruction | vkdt `hilite` | BSD-2-Clause | Ported; the fill's arithmetic since rewritten (build log) |
| Denoise, deconvolution | Starck & Murtagh (à-trous), Richardson 1972, Lucy 1974 | Papers | Not ported from vkdt (its denoise needs per-camera noise profiles): implemented from the papers (history/BUILD-LOG.md, milestone 7) |
| Tone map reference | vkdt `filmcurv` | BSD-2-Clause | Reference for the sigmoid |
| Gamut compression | ACES Reference Gamut Compression, `aces-aswf/aces-core`; also in OpenColorIO | Apache-2.0; BSD-3-Clause | Formulas and constants |
| CPU colour maths | `palette` crate; `colour-science` for test values | MIT OR Apache-2.0; BSD-3-Clause | OKLab and conversions in `crates/color`; temperature and tint checked against colour-science |
| XMP | `xmp_toolkit` (Adobe) on the XMP Toolkit SDK | MIT OR Apache-2.0; BSD-3-Clause | All sidecar reading and writing |
| Metadata copy | ExifTool (Phil Harvey) | Perl terms: Artistic or GPL | Separate process in the image; its licence ships alongside |
| JPEG decoding inside LibRaw (lossy DNGs) | libjpeg-turbo (the libjpeg-turbo Project; the IJG) | IJG; BSD-3-Clause; Zlib | The system's shared library in the image and in builds from source; linked statically into the released single file (`TONALITY_STATIC_LIBS`), under the IJG line in the notices |
| JPEG, TIFF | `jpeg-encoder` crate (in place of the planned `mozjpeg`); `tiff` crate | (MIT OR Apache-2.0) AND IJG; MIT | Encoding. The IJG licence requires the line "this software is based in part on the work of the Independent JPEG Group" in the notices |
| ICC profiles | Compact-ICC-Profiles (Clinton Ingram) | CC0-1.0 | Embedded in exports |
| Titles over a timeline | Inter Display (the Inter Project Authors); `rustybuzz`; `unicode-linebreak`; `ab_glyph_rasterizer` | OFL-1.1; MIT; Apache-2.0; Apache-2.0 | The font vendored in `assets/fonts` and compiled into the worker; the words shaped, broken into lines and drawn (module `video-editor`, VIDEO.md "Overlays") |
| Dither | None: Tonalité's own triangular dither from a PCG hash (Jarzynski & Olano 2020) | — | View pass and 8-bit export; the planned blue-noise textures (Christoph Peters, CC0-1.0) are not used |
| Struct layout | None: Tonalité's own `#[derive(Uniform)]` (`crates/uniform`) | — | Uniform buffer layouts; `encase` and `webgpu-utils` were planned and not used (build log) |
| Parity tests | Playwright | Apache-2.0 | Drives the browser; ΔE2000 is Tonalité's own code |
| Server, GPU, web | axum, wgpu, naga, SvelteKit, Tailwind, shadcn-svelte, Bits UI | MIT or Apache-2.0 | Framework code |
| Lens correction | lensfun models and database | LGPL-3.0 library; CC BY-SA 3.0 database | The distortion, CA and vignetting models are reimplemented from lensfun's documentation, so the library isn't linked. The database is downloaded into `/cache` on first use rather than shipped in the image, and credited |

**Porting vkdt shaders.** vkdt's modules are GLSL compute shaders, the closest existing match to WGSL. naga's GLSL
front end produced a first WGSL draft once the `#include`s were expanded; the draft was cleaned by hand, and the WGSL
became the source of truth. Each port records its origin (below).

**Not used**, because their licences would bind the published image:

- darktable, RawTherapee and the original RCD repository: GPL-3.0. Reading their documentation is fine; copying or
  translating their code is not.
- `rawler` and `rawloader`: LGPL-2.1 Rust crates. Statically linked Rust makes LGPL's relinking requirement
  impractical.
- Immich's source: AGPL-3.0. Tonalité talks to its HTTP API, and copies none of its code.
- AMaZE: available only as GPL-3.0 code, and left out.

**Credit.**

- `NOTICE` names the projects Tonalité builds on: vkdt, LibRaw and dcraw, libjpeg-turbo and the IJG, Adobe's XMP
  Toolkit, ExifTool, ACES, colour-science, Clinton Ingram, lensfun, and the models' publishers.
- `THIRD_PARTY_NOTICES.md` has a hand-kept section for the ported shaders and the data files; at a release, CI adds the
  Rust crates' notices (`cargo-about`). It is copied into the image at `/usr/share/doc/tonality/`, ships beside the
  single file, and is shown in the app under *Settings → About → Credits*.
- Every file says who wrote it, in a line after its licence line, and a ported file also names its origin:

  ```wgsl
  // SPDX-License-Identifier: BSD-2-Clause
  // Copyright 2019 Johannes Hanika (vkdt). WGSL port copyright Tonalité contributors.
  // Ported to WGSL for Tonalité by LeoSavard, from vkdt by hanatos on GitHub: https://github.com/hanatos/vkdt
  // Ported from vkdt src/pipe/modules/demosaic/rcd_fill.comp @ <commit>
  ```

- The README's "Who made what" says which pieces are original to Tonalité and which come from others, with each
  original publisher.

**Enforcement**, so that nothing incompatible slips in:

- `cargo-deny` (`deny.toml`, run by CI and the release check) allows only Apache-2.0 (also with the LLVM exception),
  MIT, MIT-0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, IJG, CC0-1.0 and BSL-1.0. Its exceptions are named
  one by one: CDDL-1.0 for `libraw-sys` alone, and MPL-2.0 for crates used unmodified through burn.
- `cargo test -p tonality-shaders` requires an `SPDX-License-Identifier` header on every shader, fails on a GPL, LGPL
  or AGPL identifier, and requires a BSD-2-Clause file to name its vkdt origin.
- `npm test` (`web/scripts/attribution.test.mjs`) requires every file to say who wrote it.
- New npm packages are checked by hand against the same list (CLAUDE.md); there is no automated npm licence check yet.
- Image builds attach an SBOM and a provenance attestation, and label the image
  `org.opencontainers.image.licenses=Apache-2.0`.
- `CLAUDE.md` lists the allowed sources and the projects not to copy from, so that an implementing agent follows the
  same rules.

## 14. Decisions

The decisions taken when the design was first written, kept as a record of why things are as they are. Some have
since moved on: the phone is now reached through the browser alone (MODULES.md, "Phone app"), and Immich has become a
module. Later decisions are in HANDOFF.md, where each is dated.

| Question | Decision | What it changed |
|---|---|---|
| iOS at launch? | Yes — the primary platform | Shortcut entry in milestone 3; Safari is the design target; on-device parity check; magnetic detent instead of haptics |
| Managed or external library? | External, with a strict date layout; the internal library uses the same template | Resolution by capture date and filename; draft 1's hash index dropped; external sidecars never move; internal ones are made known to Immich with an admin key |
| Re-export? | Keep every version | Version numbers, `-vN` file names, `sc:Exports` history, identical re-exports return the existing version |
| Stack primary? | The edited JPEG | The newest JPEG export becomes primary; PNG and TIFF versions join without taking it |
| Crop, lens correction, local masks? | Yes, after V1 | V1 ships the hooks in §15 so each arrives without migrating stored edits |
| Admin API key for internal-library sidecars? | Yes, provided | `job.create`-only key as a Docker secret; batched Tonalité *Missing* runs; a warning if the deprecated endpoint disappears |
| Publish? | Yes — Docker image on GitHub, permissive licence, reuse and credit existing code | Apache-2.0; one image for api and worker; vkdt, LibRaw, `xmp_toolkit` and others reused with notices; GPL and LGPL sources excluded and checked in CI |
| Immich version? | 3.1.0 | API calls taken from its source: hex checksum search, no `deviceAssetId` on upload, primary-based stack merging, the `sc:Sidecar` wrapper, internal-library sidecar discovery |

**Confirmed:**

- The Immich iOS app shares the original asset, pulled from the server — original bytes, original name, readable Date Taken.
- *Generate Hash* handles the largest RAW from the share sheet, and matches `sha1sum` on the server.
- Folder month names are English (`09.September`).
- Immich 3.1.0 API behaviour, from its source: checksum search, upload fields and duplicates, stack merging, sidecar discovery and writes.

**Still open:** nothing blocks implementation.

## 15. Lens correction, crop, masks, and the features since

**Order.** Lens correction first, then crop and straighten, then masks. Lens correction redefines the image's geometry, and crop rectangles and mask shapes are stored in that geometry. Shipping it first means no stored crop or mask ever has to be migrated.

| Feature | Preview (phone) | Export (server) | Stored as |
|---|---|---|---|
| Lens correction — distortion, lateral CA, vignetting | A lens pass over the proxy, run when a lens setting changes: bicubic remap per channel and a vignetting gain, into the texture develop reads | Same WGSL, after denoise and before develop | `sc:Lens` — profile, per-correction amounts |
| Crop, straighten, keystone, turns | A projective map in the view pass; the histogram counts the output's pixels through it | The warp pass after develop, before resampling to `longEdge` | `sc:Geometry` — turns, mirror, angle, keystone, aspect, and the crop in the straightened plane |
| Mask layers — models' masks (sky included), brush, linear and radial gradients | Second bind group in the develop pass: each module's inputs blend by mask weight | Same shaders at full resolution | `sc:Masks` — the mask's name, strokes, and adjustments named like the global ones |

**Lens correction.** Profiles come from the file when it carries one: DNG opcodes (iPhone ProRAW, and Lightroom's
DNGs), and Sony's and Fujifilm's own tables, each verified as the build log describes. Otherwise they come from the
lensfun database, matched on the lens ExifTool identifies. The models are reimplemented from lensfun's documentation,
and the database (CC BY-SA 3.0) is downloaded on first use, not shipped (§12). An absent `sc:Lens` means off, so photos
edited before lens correction existed render unchanged; new edits default to on.

**The crop a file asks for.** A DNG may say the crop its maker wants an editor to start with (`DefaultUserCrop`:
top, left, bottom, right as shares of the picture). Tonalité's own panorama merges say there where their picture is
whole, the largest rectangle their frames fill, and cut nothing (docs/research/multi-frame-and-denoise.md, "Where
the picture is whole"). `tonality_raw::linear_dng` reads it into `RawInfo::user_crop`, turned upright, and a photo
never edited opens with it as its `sc:Geometry`'s crop, shown in the editor and saved with the first change or
before an export, as the file's lens correction is. It is a crop like any other from there: the crop tool shows
the rest of the picture and its Reset gives it back. For such a photo Reset stores an identity `sc:Geometry`
rather than none: an edit equal to the original is not a version, and with none the photo would count as never
edited and open cropped again. An absent `sc:Geometry` still means none wherever a stored edit is rendered, with
one exception: a photo never edited, drawn without being opened (its tile in a library, an export of it), is
drawn with the file's crop, as the editor would open it. The routes say so to the worker (`unedited`), which has
the file; a stored edit, or all of the picture said outright, is drawn as it stands.

**Upright.** Level, Vertical and Full (Crop and straighten) stand a photo up by its own lines
(`tonality_color::upright`). Line segments are found by growing regions of pixels whose gradients point the same
way, as the line-segment detector does (Grompone von Gioi, Jakubowicz, Morel and Randall, PAMI 2010, from the paper);
each family's vanishing point is found by RANSAC (Fischler and Bolles, 1981); and the geometry's own sliders are
solved through its map by Nelder–Mead, so the answer is sliders the person can carry on moving. The lines are found in
the developed picture before the geometry, box-averaged to at most 800 pixels a side. With WebGPU the page reads its
own develop and the colour wasm solves. Without it the server does the same (`POST /api/assets/{key}/upright`): it
develops the proxy WebGPU would have on this screen with the edit, takes the luminance in the browser's arithmetic
(`upright::luminance`: single-float sums in the page's order, rounded to four decimals as its JSON is) and runs the
same function (`upright::stand_up`), the picture's size the proxy's and the lens's focal length the page's. For one
developed picture the two answers are the same to the last digit (worker test `upright_without_webgpu_is_the_browsers`).
What can still differ is the develop, two GPU stacks rendering one proxy (the parity rule allows a mean ΔE2000 of 0.5):
on a NEF and a ProRAW the three modes came out the same to the last digit in Chromium's WebGPU and on the
server, and `fallback-tools-smoke.mjs` allows 0.05°, 0.3 on Vertical and Horizontal, 1 on Aspect and 0.002 on the crop.

**Defringe.** Lateral CA is the lens profile's job; what it leaves is longitudinal CA — the lens focusing blue-violet and green at a different distance from the rest, so a high-contrast edge in front of or behind the focal plane carries a purple or green rim. No profile models it, because it depends on the focus distance and the edge's own defocus. Defringe (`EditParams.defringe`, Lens → Defringe) takes the colour out of such rims and only such rims:

- A pixel is a candidate when its OKLab hue falls in the band's range (purple 280°–345°, green 120°–165° by default, each editable; 10° soft edges) — hue in a perceptual space, so the band matches what the eye calls purple at every lightness.
- It is a fringe only near an edge: the largest log-luminance range along x and along y within `FRINGE_REACH` (0.08 % of the frame's long edge, ≈ 5 px on a 24 MP frame — the width longitudinal CA has at ordinary apertures) must exceed `FRINGE_EDGE_STOPS` (a smoothstep from 0.7 to 1.5 stops). A purple flower or a green shirt has no such contrast within that reach across most of its area, so it keeps its colour; its outline against a much brighter or darker background is what defringe can touch.
- The fix moves the colour toward a neutral of the same luminance by `amount × band × edge`, in the working space, and returns it to camera RGB: the pass (`client/defringe.wgsl`) runs as a compute pre-pass over develop's input — the lens-corrected proxy on the phone, the full-resolution frame on the worker, the reach measured against the whole frame when a tile renders — so everything downstream sees a picture without the rims, and develop keeps its sampled-texture budget.
- Parity: the `defringe` case (ΔE 0); `web/scripts/defringe-smoke.mjs` checks the editor and the worker end to end.

**Presets, copy and paste, sync.** "Apply this to the other 200 frames" is the gap that bites after a shoot, so a look travels three ways, all built on one definition of what a section carries: `PICKS` in `web/src/lib/state/edit-view.ts`, the History tool's "use its …" sections. A control added to a section travels with copies and presets without either changing.

- **Copy and paste** (History → Look): Copy… chooses the sections — the look's by default (white balance, light, film, curve, colour, detail; lens correction, crop and masks belong to their own photo) — and remembers the choice; Paste takes them into this photo as one undoable change. The clipboard is the browser's (`look-clipboard.ts`).
- **Presets** (History → Presets): named sets of sections and their values, kept per person on the server (`tonality_api::presets`, `GET/POST /api/presets`, `DELETE /api/presets/{id}`). Only the chosen sections' values are stored, taken onto a fresh photo's edit, so a preset carries nothing else of the photo it was made from. Export writes a `.sidecar-preset.json` file (`format`, `version`, `name`, `sections`, `edit`) and Import reads one, keeping the sections this build knows: presets are a distribution channel as much as a convenience.
- **Sync across a selection** (home page → Select): the copied look or a preset applied to every photo chosen, each saved through the same `PUT /api/assets/{key}/edit` the editor uses, on top of its own head, so every photo's history shows the change and can step back from it. A photo whose sidecar is read-only or whose folder can't take one is reported, not skipped silently (`batch.ts`). Light keeps each photo's own rendering references (`baselineEv`, `whiteZeroEv`), as the History tool's pick does. Masks re-derive per photo from their names, so a pasted subject mask is that photo's subject.
- Checked end to end by `web/scripts/presets-smoke.mjs`: copy, paste, a preset saved, applied to a selection of two and in the editor, exported and imported.

**Snapshots.** Named states of one photo's edit, for A/B while editing. A snapshot is a labelled version in the photo's history (`sc:History`), which already keeps every version and never folds a labelled one into a later checkpoint or prunes it — so snapshots are in the sidecar, travel with the photo, and need nothing new on the server. History → Take snapshot saves the edit now and names the version that leaves current (`EditSession.snapshot`); each snapshot can be opened again or set beside the edit.

- **Split view** (Split beside Loupe, or a snapshot's *Side by side*): the compared version — as shot until one is chosen — left of a line, the edit right of it, framed alike by the edit's crop so the two meet. The compared side is developed into a texture of its own (`DevelopPass.renderInto`) only when what it shows changes; the view pass draws the two with scissor rectangles either side of a hairline (`ViewPass.render`'s `split`). The line drags, and moves with the arrow keys. The camera's pane and the split both take half the canvas, so turning one on turns the other off.
- Checked by `web/scripts/snapshots-smoke.mjs`: two snapshots at ±1 EV, each band of the split matched against renders of each, before and after the line is dragged.
- Virtual copies — a second entry sharing one RAW — are the other half of this item and come separately.

**Virtual copies** (module `copies`; docs/MODULES.md). A second entry for one photo — two deliverable looks from one file — with its own edit, history and exports. A copy is another head in the photo's own history (`tonality_xmp::VirtualCopy` in `sc:History.copies`): it starts at any version, its saves move only its head, and its versions are nodes of the same tree, so the History tool shows where it branched. Nothing is written beside the photo but its one sidecar, and `sc:Edit` — the photo's own edit, which other programs read — never changes for a copy.

- **Keys.** A copy's key is the photo's and `~c` with six hex digits. The edit routes (`…/edit`, `…/history`, checkout, labels, thumbnails, exports) take it as they take the photo's own; everything about the file itself — proxy, masks, metadata, the loupe and previews — stays keyed on the photo's, so a copy costs no decode, cache or mask of its own. Any other `~` suffix is not a key.
- **Saving** goes through `SidecarDoc::commit_to`: `History::with_copy` swaps the copy's head into place for the commit, the photo's own head waiting in the copy's slot, so pruning sees every head while it runs and never squashes one.
- **Editor.** History → Virtual copies lists the photo and its copies; New virtual copy saves what is on screen and starts the copy from that version; a copy can be renamed or removed (its versions stay in the tree). The editor names the copy it shows; moving between entries reloads the page, which is built around one key.
- **Recent** lists a copy under its own name and key, with a thumbnail of its own edit. **Exports** of a copy render its edit and carry its name: `IMG_1234-mono-v3.jpg`.
- **Without the module** the sidecar keeps every copy (the xmp crate reads and writes them in every build, and the photo's own saves keep them: `a_photos_copies_are_kept_by_its_own_saves`), but no `~` key opens, Recent leaves a copy's entry out, and the editor shows no Virtual copies.
- Checked by `copies-smoke.mjs` and the xmp tests (`a_virtual_copy_saves_beside_the_photo`, `pruning_keeps_a_virtual_copys_head`).

**Colour ranges.** A mask layer that selects by colour (`mask` = `color`, `MaskAdjustment.color`; Capture One's colour editor and Skin Tone tool are the reference): a hue sector — centre and width — with a saturation band and a soft edge, optionally only within a model mask (On skin, which is the skin preset: a range of skin hues times the skin mask, so wood and sand of the same hue are left alone). Every layer adjustment then works through it — exposure, contrast, white balance, the mixer, a curve, strokes and edges.

- **Colour as the edit sees it.** Camera RGB through the edit's own white balance and camera matrix, then OKLab (`tonality_color::color_range`): hue is perceptual, and saturation is OKLab chroma over lightness, which a change of exposure leaves alone — a face selected stays selected when it is brightened. Pixels below about 0.8 % linear (hue there is noise) and clipped pixels (no colour left) are not selected. The selection follows the white balance: change it and the range is judged again.
- **One function, both sides.** The worker (`Worker::color_selection`, beside the model masks it would otherwise load) and the browser (`$lib/color-range`, through wasm's `sc_color_select`) run the same Rust on the same input — the proxy at 1,024 px and the model mask — so the selection is the same where the picture is developed. It is a mask, so it then goes through the same composite, lens correction and edge as any other layer.
- **Uniformity** (`ColorRange.uniformity_hue`, `uniformity_saturation`; Masks → Uniformity). After the mixer, each
  colour range pulls what it selected toward its centre: the hue, the short way round, toward its hue, and the
  saturation (OKLab chroma over lightness) toward the middle of its saturation band. The pull is times the layer's
  weight (`mask_uniformity`, `MaskLayer.uniformity`, which grows the mask uniform to 1,696 bytes). Lightness is kept,
  so evening out redness doesn't move brightness.
  - *Not yet:* lightness uniformity (smoothing blotches of light and dark), which is a local operation, not a
    per-pixel one; and an eyedropper that centres the range on a tapped patch.
  - *Checked:* `uniformity_pulls_hue_and_saturation_to_the_centre` (four patches from 7° to 83° all go to 45.0° ±
    0.03, their saturations together, their lightness kept to 0.0001), and the parity case `uniformity` (ΔE ≤ 0.002
    mean; it moves 46,101 of the fixture's 131,072 pixels).
- Checked by `color_range` tests (OKLab hues of the primaries, skin selected at two exposures and sky, grey, black and clipped not, a sector across 0°) and `web/scripts/color-range-smoke.mjs`: with the layer's exposure raised, 91 % of what brightens was a warm hue under the default range and 99–100 % was blue once moved to 240°, in the canvas and the worker's preview alike.

**Hair-accurate edges.** The part masks (hair, skin, face and body skin, clothes) come from MediaPipe's 256² model,
which is right about *what* is hair but blocky about *where* it ends. So the worker serves them refined against the
photo (`tonality_color::mask_refine`, used by `Worker::mask`, and so by every layer, overlay and colour range's On
skin, in the browser and on export alike).

- **The method:** joint bilateral upsampling (Kopf et al., 2007) to the proxy at 1,024 px. Its taps are the coarse
  texels themselves, weighted by distance in texels and by the photo's OKLab colour difference at their centres
  (σ = 0.04). Colour rather than luminance, because hair against a sky of the same brightness differs in colour.
- **Made once.** The guide is the photo as shot, so a refined mask depends on the photo alone; it is made once and
  kept beside the model's (`<name>-refined.png`). BiRefNet's subject mask is already 1,024² and is served as it is.
- **Measured** with `tonality-dev maskedge`, which takes the photo's luminance gradient along the mask's half-way
  contour (higher means an edge sitting on the photo's): skin went from 0.975 to 1.100, and clothes from 1.197 to
  1.281, on a portrait; hair from 2.313 to 2.336 and from 2.316 to 2.496 on two others. Better on every mask measured
  and never worse, but modestly: the model's soft transitions stay soft (the share of the mask in transition doesn't
  drop), since that softness is the model's own uncertainty.
- **For crisper strands**, the add-ons `matte-vitmatte` and `subject-hr` refine or remake the subject mask
  (addons/README.md).

**3D LUTs** (module `luts`; docs/MODULES.md). A creative LUT is a table from display-encoded colour to display-encoded colour, built in one particular space; the `.cube` file (Adobe's Cube LUT Specification 1.0, which Resolve and most grading tools write) doesn't say which. So the edit does: `EditParams.lut` names the table, its amount and the space it was built for — sRGB (photo tools; the default), Rec.709 with BT.1886's γ 2.4 (video tools) or Display P3. Colour → LUT holds the controls.

- **Where it applies:** last, over develop's display-linear output (`client/look.wgsl`, a compute pass after develop in the engine and the browser alike), so everything the LUT's maker saw is upstream of it. The colour goes into the LUT's primaries, is held to that gamut — as the tool that built the table held it — encoded, normalised to the file's `DOMAIN_MIN`/`DOMAIN_MAX`, and looked up by tetrahedral interpolation (Kasson, Nin, Plouffe and Hafner, 1995), which keeps greys on the table's own greys where trilinear drifts.
- **Amount** mixes in the LUT's encoding, as a grading tool's opacity does. What the gamut held back is returned in proportion to what the LUT leaves, so 0 % is the picture exactly, out-of-gamut colour included.
- **Storage:** uploaded files live on the api, in `<state>/luts/`, named by the first 16 hex digits of their SHA-256: an edit names the very table it was made with, and the same file uploaded twice is one LUT. The api hands each to the worker on upload and on every start (`PUT /v1/luts/{id}`, kept in the worker's cache), and serves the browser the parsed table (`GET /api/luts/{id}`, immutable). An edit naming a LUT the server doesn't have renders without it in the editor, with a warning, and its export fails, saying which LUT is missing, rather than leaving the look out quietly. 1D LUTs, and 3D tables over 129³, are refused at upload.
- **Without the module** the edit keeps `lut` through every save and renders without it, editor and export alike; the editor shows no LUT section.
- **Checks:** `tonality_color::lut::sample` is the CPU reference; the engine test holds the GPU pass to it within f16 rounding, at full amount, half, and none. The parity case `look` (a Rec.709 LUT over a P3 display, full build) is ΔE 0. `web/scripts/lut-smoke.mjs` uploads a red↔blue swap and checks the editor, the worker, Amount 0 and None.
- **Still to come:** LUTs for log footage (LogC, S-Log3), which would take scene-linear light in place of the tone map, not follow it.

**Multi-frame merges** (module `merge`; docs/MODULES.md). Aligning frames, HDR merge of raw brackets, panoramas, HDRIs and focus stacks, in `crates/merge` (`tonality_merge`), each written as a linear DNG the core opens like any other (`crates/raw/src/linear_dng.rs`), or as OpenEXR / Radiance for an HDRI. They are tools for now — `tonality-dev align | hdr | pano | hdri | stack`, built with the devtools' `merge` feature — and the editor has no merge yet. The method of each, from the papers, is in [research/multi-frame-and-denoise.md](research/multi-frame-and-denoise.md); how each was built and checked is in history/BUILD-LOG.md ("Aligning frames", "HDR merge", "Panoramas", "HDRIs", "Focus stacking").

- **Tested end to end:** alignment and the panorama, on a four-frame panorama from a Nikon D3: its first frame is left out (10 of 54 matches agree), the other three stitch to 6,864 × 4,144, and the core develops the DNG. HDR merge on a real bracket was checked in the full build (a 9-frame ZV-1 bracket); in the core only by its synthetic tests.
- **Never tested end to end** (no data from the owner): an HDRI from a 360° set, and a focus stack. Both rest on their unit tests (synthetic rigs and stacks, the EXR and RGBE writers' round trips).

**Soft proofing** (module `proof`; docs/MODULES.md). How the picture will look printed through an output profile, and which of its colours the print can't hold — a view, never part of the edit or the export. Proof beside the photo's toggles opens it: a printer profile (one of the server's, or an `.icc` uploaded now), the intent into it (perceptual, relative colorimetric, saturation), black point compensation, Paper and ink, and the gamut warning.

- **One chain, one table.** The api composes display → print → display with LittleCMS (`crates/api/src/proof.rs`): the editor's own display space (sRGB or Display P3) into the profile by the chosen intent, with black point compensation if asked, and back relative colorimetric — or absolute, for Paper and ink, so the paper's white and the ink's black show as themselves. The result is one 33³ table over the display's encoded colour (`GET /api/proofs/{id}/table`), applied by the LUT pass after develop and the edit's own LUT (`client/look.wgsl`, `lut::proof_uniform`). No knowledge of the viewer's monitor is needed: the proof is shown in the space the editor already renders.
- **The gamut warning comes from the same chain.** LittleCMS's gamut check, run twice with different alarm colours so a node that comes back as the alarm both times is out; its verdict is the table's alpha, so the warning and the proof beside it cannot disagree (the failure documented for a parallel GPU path). Out of gamut is colorimetric — whether the print can match the colour at all, before any intent decides what to do with it — so a display black deeper than the ink's is out, and a dark photo through a newsprint-like profile is mostly grey. Warned colours show as mid grey (red and blue stay the clipping warnings').
- **Why LittleCMS:** it is the reference implementation of ICC transforms, intents and black point compensation (MIT, compiled in through `lcms2-sys`). moxcms, pure Rust, was tried first: it has no black point compensation, treats absolute colorimetric as relative, and mis-transformed one of the two CMYK profiles tested.
- **Profiles** are uploaded like LUTs and kept in `<state>/proofs/` under their SHA-256's first 16 hex digits. Real printer profiles are licensed, so none is in the repository: the tests build a small-gamut output profile with LittleCMS itself, and `a_real_profile` (ignored; `TONALITY_PROOF_ICC=…`) and `web/scripts/proof-smoke.mjs` run one from disk.
- **Without the module** there is no Proof button and no `/api/proofs`; nothing in an edit names a proof, so nothing else changes.
- **Without WebGPU** the editor sends the proof's options with each preview (`proof`), and the api composes the same table (kept, a few at a time) for the worker, which applies it after develop and the edit's own LUT with the same pass and uniform (`ProofTable::apply`, `lut::proof_uniform`), the gamut warning included; Measure's probe reads the proofed picture, as with WebGPU.
- **Not yet:** ink limits and the output sharpening a print wants are a print module's, not a proof's.

**Masks.**

- Weights: gradients are analytic in the shader. Brush strokes — normalized points, radius, feather, flow — are rasterized by shared WGSL render passes into `r8unorm` masks, at proxy size on the phone and up to 4,096 px on the server (see the build log).
- **Painting without WebGPU.** The editor collects a stroke as it does with WebGPU — points spaced at 0.15 of the radius and simplified in the pixels of the proxy WebGPU would have on this screen (`proxyDims`), so the same gesture saves the same stroke (`fallback-tools-smoke.mjs` compares them) — and draws it over the server's picture as it goes: an SVG line the brush's width, round like its dabs, as strong as its flow and softened by its feather, erasing in dark. When the stroke ends the edit changes and the server renders the mask with it (`brush.rs`), shown over the photo as the brush is on; the line goes once that render is on screen. Pressure isn't read, with WebGPU or without.
- **Retouch without WebGPU.** Spots are added, moved and removed as with WebGPU, the server's preview applying them
  first (`export::retouch`). A heal or clone's source is chosen by the server (`POST /api/assets/{key}/spot-source`):
  the browser's `chooseSource` and `proxyLuminance` ported to Rust (`tonality_engine::retouch::choose_source`,
  `source_luminance`) in the same order of operations, over the proxy WebGPU would have on this screen with the
  edit's spots applied. Both are held to the same answers on a synthetic luminance (`editor.test.mjs` and the engine
  test), and `fallback-tools-smoke.mjs` adds the same two heals with WebGPU and without and finds the same sources.
- **Model masks** (module `masks`: subject, skin, hair, clothes, depth and sky) run on the worker's GPU, or its CPU,
  through `tonality-ml`, a program of its own that the worker starts for a task (addons/README.md, "Which model
  answers"). The packer gives a layer on one its weight only where the caller provides the masks
  (`Provided::model_masks`). The core never does, and without the module an edit with one isn't rendered (§4, "What
  an edit needs"). A layer's `range` keeps a band of its mask's values: on depth, a band of distance. The sidecar
  stores only the mask's name; the raster lives in `/cache`, and is recomputed if the cache is gone, so nothing binary
  lands beside the RAW.
- **Depth effects** (module `depth`, which needs `masks`; `EditParams.lensBlur` and `haze`; Processing → Depth): lens
  blur and haze by distance.
  - **Where.** A pass between the lens pass and develop, on camera-native linear light, so that a blurred highlight
    spreads as the light it is, and haze is light in the scene before white balance sees it
    (`shaders/depth/effects.wgsl` and four `client/depth_*.wgsl` entries: the same WGSL in the browser and the
    worker; the 64-byte uniform is packed by `tonality_color::depth::pack`).
  - **Haze.** Transmittance is `t = exp(−τ·(1 − nearness))`, with τ up to 3 at ±100. Adding haze mixes toward the
    airlight; removing it inverts that, with t floored at 0.2. The airlight is the mean camera RGB of the farthest
    3 % of the photo, estimated by the worker with the depth mask.
  - **Lens blur.** The circle of confusion is linear in the difference in nearness from the focus (the model gives
    inverse depth, which a thin lens's blur follows), minus half the depth of field, up to 2.5 % of the long edge.
    It is gathered at a scale where the largest disc is 16 texels at most (a 160-sample golden-angle gather,
    composed at full resolution). A sample counts if its own disc reaches the texel, and a farther one only as far
    as the texel's own disc, so a sharp subject doesn't take in the blurred background behind it, while a nearer
    blurred one spreads over what is behind it. Samples weigh by the inverse of their disc's area, so a bright point
    becomes a bright disc.
  - **The depth map's edges are the photo's.** The model's 518² map is upsampled against the photo (joint bilateral
    upsampling, Kopf et al., 2007, from the paper; `client/depth_refine.wgsl`), once per photo, capped at 2,048 on
    the long edge.
  - A loupe tile is developed with the blur's reach as margin, and matches the whole (engine test). Tap to focus reads
    the depth mask under the tap.
  - Both fields are left out when off. An edit with either needs the module, and the depth model with it, and isn't
    rendered without them (§4, "What an edit needs"). `web/scripts/depth-edges.mjs` checks it in the browser.
- Blending: `ev = global.ev + Σ wₖ · maskₖ.ev`, and likewise for WB multipliers, contrast, saturation and mixer values; the tone map's parameters blend toward the layer's, and each layer's curve applies after the global one by its weight. Up to 8 layers per photo, in a fixed-size uniform array.
- Display: the selected mask shows as desaturation outside it, which keeps red and blue reserved for clipping.

**Pictures larger than a texture** (`crates/worker/src/regions.rs`; the owner, 2026-12-23). A graphics card's
texture is 16,384 pixels a side at most, and a merged panorama can be longer: the 44-frame package of
docs/research/multi-frame-and-denoise.md is 25,629 × 16,308 at its frames' own size. Such a picture, a linear DNG, was
opened averaged down by a whole factor and shown and exported at that size. It is shown and exported at its own pixels:

- **What a session holds.** Its texture is the picture averaged down by a whole factor to fit one (the overview,
  `linear_dng::Reader::averaged`), with a reader of the file (`regions::Full`) that gives any rectangle of the picture
  at its own size, decoding only the tiles the rectangle touches (`Reader::region`). The proxies, the masks, the depth
  map and the whole-frame maps are made from the overview, as they were from the whole: none is finer than 4,096
  pixels on its long edge. The noise is measured on the picture's central 1,024² at its own size, as it is on a
  picture held whole.
- **One develop for a rectangle** (`Regions`): the rectangle's source with the detail filters' margin, the part the
  lens correction reads and the blur's reach, then the develop with the whole frame's masks and maps read by the
  rectangle's place. It is the loupe's, as it was, and takes its source from the whole texture or from the file.
- **The loupe** of such a picture is therefore of the file's own pixels, a tile of the size asked for.
- **The export** is made in tiles of 4,096 pixels of the output, each developed so and put straight into the file's
  own samples (8 bits with the dither for a JPEG, 16 for a TIFF; the dither is each pixel's by its place in the
  picture, so tiles leave no trace in it), or averaged down as it comes where a long edge is asked for (the area
  filter a whole picture gets). With a crop or geometry a tile develops the part of the picture it reads and is
  warped as the whole is; a part longer than 8,192 pixels is made in halves. Neither the source nor the developed
  picture is ever whole on the card, or whole in memory as floats: a picture of 418 million pixels was opened,
  looked at and exported with 3.9 GB held at the most.
- **Retouch.** A spot is applied at the picture's own size to a window holding what it reads about its place and
  about where it takes from, the picture's edge repeated beyond it as a sampler repeats it, in order, and what it
  wrote is laid over what the file gives (`Patched`). A spot is made when something first asks for pixels it wrote,
  so a loupe's tile makes those that touch it and those they took from. A spot whose window would not fit a texture
  (its radius over about 3,650 pixels of the picture, for a texture of 16,384) is taken from the overview instead,
  its disc alone: softer inside the spot, the file's own pixels outside it.
- **The whole-frame maps** (Texture, Clarity, Dehaze, black and white's adjacency) come from the overview before
  noise reduction and sharpening, as the loupe's always have (§7: "the detail filters aren't in the loupe's
  map"), where the whole export of a smaller picture makes them after. A map's texel averages 17 pixels or more each
  way of a picture this size, which neither filter moves.
- **What a file holds.** A JPEG has 65,535 pixels a side at most and a 16-bit TIFF 4 GB, about 715 million pixels:
  an export past either is refused with a sentence before a tile is developed ("set a long edge").
- **Held to the whole.** A picture small enough for both is exported whole and then as a larger one would be
  (textures held to 1,024 pixels, tiles of a few hundred), and its loupe drawn both ways (the worker's tests
  `a_picture_larger_than_a_texture_is_exported_as_it_would_be_whole`,
  `the_loupe_of_a_picture_larger_than_a_texture_shows_its_own_pixels`,
  `a_spot_too_large_for_a_texture_is_made_from_the_overview`): the same samples unedited, with noise reduction and
  sharpening and through gradient masks; within 0.25 % of the full scale at most, 0.04 % on average, with the maps
  and spots, cropped, straightened, to a long edge, and with all of an edit at once.
- **Not this:** a JPEG, HEIC or TIFF longer than a texture (only linear DNGs are read by parts); the editor's own
  canvas, which shows the proxy as for any photo (the loupe is where the true pixels are); a photo laid in a video
  timeline, which takes the overview.

**The hooks that let lens correction, crop and masks arrive without migrating stored edits** (they were in place
before any of the three):

1. The view pass already applies a `geometry` matrix; crop and straighten compose into it.
2. Develop modules take values as arguments and never read the uniform buffer directly.
3. Loupe coordinates are normalized to the oriented image, not proxy pixels.
4. The XMP writer preserves unknown `sc:` elements, and a newer `ProcessVersion` opens read-only.
5. `EditParams` treats `lens`, `crop` and `masks` as optional, with absent meaning off.
