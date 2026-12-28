# Tonalité — one interface on the web and the iPhone

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

The owner asked on 2026-12-16: "Share design decisions between parts of the project so the UI/UX is consistent
between platforms." This is the one record of those decisions. It sits in tonality-editor, and tonalite-ios links to
it rather than copying it (the owner's choice: "One doc in tonality-editor that tonalite-ios links to"). Details only
the phone has (the camera, its gestures) stay in tonalite-ios's own docs, which point back here. A decision the owner
makes in either project's chat is added here with its date.

Each entry names where it is recorded: a file and section in this repository, or `ios:` and a path in tonalite-ios.
**Agreed** entries hold on both. **Open** entries are where the two differ today. Which way each one goes is the
owner's call, and until then neither side changes to match the other.

## Foundations (agreed)

- **The look.** Neutral greys around the photo, and one soft blue for what is selected (`pick` #8FB3E8, its fill
  `pick-ground` #2F3F55). The layout is the same on both: a top bar, the photo on mid-grey, the open group's sheet,
  and the tool strip. Every control is one height and a rounded rectangle, never a pill. STYLE.md (tokens,
  principles); ios: `App/Tonalite/Style.swift`, DESIGN.md "Look".
- **White to press, blue for what is chosen** (the owner, 2026-12-25, on the phone's question "white for what you
  press, blue only for what is chosen", the web to follow: "Go with the suggestion"). The one strong action on a screen
  is `fg` with `ground` words: Export, Send, New timeline, the timeline's +, Connect a phone. Everything chosen or on has one
  look, a `pick-ground` fill with a `pick` border, as a chip: Export's format, size, colour and destination, Settings'
  cards, the film and LUT choices, a folder's tile, a version marked Current, a selected photo (its ring and tick in
  `pick`). Until then the phone drew chosen things four ways (blue, white, grey, a tick) and half its main buttons
  blue. STYLE.md "States"; web: `lib/ui/kit/look.ts`, `Button.svelte`; ios: docs/UX-REVIEW.md, "What matters most".
- **The typeface.** IBM Plex Sans on the web; the system typeface on the phone, as IBM Plex's licence isn't one the
  app takes. STYLE.md "Type"; ios: DESIGN.md "Look". This is agreed: the two differ only in the typeface.
- **The port rule.** The phone has the web's screens, words, defaults and rules, and goes native only where the web
  has a stand-in. Two exceptions are native but use the web's operations and maths: the camera, and the video
  editor. ios: DESIGN.md "The port", ONE-APP.md "What this changes".
- **Sliders, thumb first.** Touching a slider doesn't make it jump. Moving the finger up off the row makes it finer.
  The default is a detent, and a double tap resets. The web types a value and steps with the arrow keys. The phone
  holds for a fine mode and gives a haptic at the detent, where Safari gives the web none. DESIGN.md §11 "Sliders";
  ios: DESIGN.md "Look".
- **Saving.** A draft is kept a moment after a change, a checkpoint after a gesture, and a save on leaving. History is
  a tree, with the same rules on both. DESIGN.md §4 "Edit history"; ios: DESIGN.md "Saving".
- **Words.** Precise terms stay, each with its ⓘ. An error is a whole sentence that says what to do. The phone shows
  the server's refusals as they come, so the server writes them as sentences too (for example "This server hasn't
  the clips …: send them from the device that holds them."). An explanation is 15 words or fewer, the rest behind the
  ⓘ (the owner, 2026-12-17). Where a tool's own steps matter, as Retouch's, which the owner found too vague in one
  line (2026-11-19), a short line comes first and the steps follow in full one tap away (the web's "More about this",
  the phone's glyph). STYLE.md principle 5; ios: the error sentences below; web: `kit/Help.svelte` (`more`).

## Interaction rules

- **Switches and choices** (the owner, 2026-12-25). "A second tap turns it off" (the owner, 2026-12-12: no separate
  Off or None button) now holds for switches only. On the phone's Single, HDR and Burst the owner said: "there should
  be an option for single along with hdr and burst. The logic of pressing again to go back does not apply here", and
  asked for the other places "offering the default option in the menu as well as the additional options". Two kinds:
  - **A switch** is on or not: an aid over the picture, a tool in the hand. It is one chip, lit while it is on; a
    second tap turns it off, and there is no Off beside it. View's chips (focus peaking, the loupe, Split…), a
    mask's Show and Invert, masks' Paint and Erase, Retouch's Heal, Clone and Red eye, On skin, Mirror, Dye layers,
    picking a neutral or the film base, soft proof's three, the lens correction and the ProRAW tone map (each Off and
    On until 2026-12-25; one chip, "Lens correction" and "ProRAW tone map", since).
  - **A choice** is one of several, and one always stands. All of them are in the row or the menu, the resting one
    first and by its name; the lit one, tapped again, stays. Medium (No film first), the colour stock (None first,
    back from 2026-12-21), black and white's stock, filter, light and print, the scene's light, a negative's Rendered
    as (Colour, Colour film, Black & white; neither lit had meant colour), the LUT (None), White balance's Profile,
    Crop's proportions, Export's choices, the clip browser's tags (Any first).
  - **Masks' brush** is two switches, as on the phone: Paint and Erase are tools in the hand, so the lit one tapped
    again puts the brush down, and the web's Off chip is gone. A new brush layer still starts with Paint lit.

  Web: `kit/Chip.svelte` (`pressed`, a switch; `checked`, one of a choice); ios: docs/UX-REVIEW.md, "Switches and
  choices".
- **Two-tap menus**, as in Final Cut Camera (the owner): a control opens its row of values. This is the camera's, and
  so the phone's only. Since 2026-12-25 the camera's own (Auto) is first in the row and the lit value stays, where
  tapping it again had returned to Auto ("Switches and choices"). ios: PHOTO-MODE.md "two-tap".
- **Removing.** A second tap on the same button confirms it: "Remove" becomes "Remove?", and "Delete" becomes
  "Delete?". This applies to presets, virtual copies, LUTs and intake folders, on both. A system confirmation is used
  only where much is lost: a whole timeline, later versions, and a paired device on the web. Web:
  `LookTools.svelte`, `VirtualCopies.svelte`, `Intake.svelte`, the timeline page and `Devices.svelte`; ios: PORT.md
  rows LookTools, VirtualCopies, LUT.
- **Undo** is in the photo editor's top bar. *Back to original* is a version like any other, so it can be undone.
  HistoryPanel; ios: PORT.md "HistoryPanel".
- **Scrolling rows** scroll rather than squeeze. Where more is hidden past an edge, that edge says so: the web fades
  it out over 72 px, and the phone darkens it (the owner, 2026-12-16). STYLE.md "Components"; ios:
  `ContentView.swift`, `edgeShade`. This is agreed in intent; the two draw it a little differently.
- **Design for the worst case:** a hot phone on its charger, with the screen on, recording long takes. ios:
  ONE-APP.md.
- **The hand** (Settings → Hand; the owner, 2026-12-16): the tools are on the hand's side in every layout, so each
  is the same way round. A phone upright: the sheet's 40 px scrolling strip on that side; on its side: the tool column
  and its strip at that edge; a tablet or a computer: the panel on that side, its inner edge the one dragged. The
  choice reads Left-handed, then Right-handed, as they sit. ios: `ContentView.swift` (`editor`); web:
  `surfaces/EditorSurface.svelte`.
- **A tool panel takes the sheet's full width** (the owner, 2026-12-16). With no LUT chosen, the LUT panel explains
  what a LUT is. ios: `LutPanel.swift`.

## Shared features

### Versions and History

- **Photos, the web on a computer:** History lists the versions first. A version's actions open under its row: *Open*,
  *Compare*, *Use its …* (a section of it) and *Delete later versions…* (a system confirmation: "This cannot be
  undone."); a double tap on a row opens it. *Back to original* is beside the count. Hold the photo to see a
  version. Under the versions, snapshots (*Take snapshot*, taken at once as "Snapshot N", then *Open*, *Side by
  side*, *Rename*) and looks (*Copy*, the sections chosen last, with *…* to choose them, *Paste*, *Save as preset…*,
  *Import…*, *Export*) have bars of their own. While a look is copied, *Paste* is also beside Undo in the top bar,
  and ⌘V / Ctrl+V pastes it. `HistoryPanel.svelte`, `VersionTree.svelte`, `SnapshotsBar.svelte`,
  `LookTools.svelte`.
- **Photos, the web on a phone** (the owner's calls of 2026-12-17, below): the phone's History. A tap opens a
  version; its ⋯, or a long press on its row (half a second, the finger still), opens its menu, nothing opening under
  the row. The menu is the phone's, in its order and words: *Open*, *Compare* (*Stop comparing*), *Side by side*;
  *Take snapshot…* (the current version, unnamed: "Take a snapshot", a name to keep, "Snapshot N" to start with) or
  *Name…*/*Rename…* ("Name this version"); *Copy look…* and *Save as preset…* (the sections to tick, and a preset's
  name); *New virtual copy…* ("New virtual copy", a name, "Copy N" to start with, made from that version); *Use a
  section of it*, its sections opening in place; *Delete later versions…* ("Delete the later versions?", naming the
  copies and snapshots that go with them). A named version reads "Snapshot" in the tree, and the snapshot bar and *New
  virtual copy* give way to the menu; the copies are listed once there are any, with *Rename* and *Remove*. The look
  bar (*Copy*, *Paste*, the presets) and *Back to original* stay as on a computer. Whether the web is on a phone is
  the editor's layout (`$lib/ui/kit/phone`: narrower than 1024 px, or lower than 501 px), the menu `kit/ActionMenu`, the
  questions `kit/Ask`.
- **Photos, the phone** (the owner, 2026-12-16): each version has a menu, from its ⋯ or a press and hold. The menu
  has *Open*, *Compare*, *Side by side*, *Take snapshot…* (on the current version) or *Name…*/*Rename…*, *Copy
  look…*, *Save as preset…*, *New virtual copy…*, *Use a section of it* and *Delete later versions…*. The header
  keeps the count, *Paste* once a look is copied, and a ⋯ menu for presets and *Back to original*. A snapshot is a
  named version in the tree, marked "Snapshot"; there is no separate list. *Compare* replaced the press and hold.
  ios: `HistoryPanel.swift`; PORT.md rows HistoryPanel, SnapshotsBar, LookTools.
- **Open 1:** settled on a phone (the owner, 2026-12-17): the web on a phone takes up the phone's version menu, and
  its snapshots and new copies come from it. Still open: whether the look bar folds into the header's ⋯, as the
  phone's, and whether the web on a computer takes the menu up too (the owner: it keeps the actions under the row).
- **Conflicts on a photo's edit:** both show a diff per setting (base, theirs, yours) to resolve, as the server
  answers it. ios: SYNC.md step 7, `ConflictSheet`.
- **Conflicts on a timeline:** the server answers which settings both changed (the name, the frame, the rate, the
  storyline, the separated sound). The phone asks "Changed on another device too: choose what to keep", with "This
  iPhone's" or "The other device's" for each setting, and keeps the choice as the next version (ios:
  VIDEO-EDITOR.md "Shared with your server", `ConflictTimelineSheet`). The web asks nothing: the tab's own version
  stays current, the other goes into History, and a line says so ("Also changed elsewhere, in the same place (the
  storyline): this tab's version is current, the other is in History."). See the timeline page and VIDEO.md
  "Versions".
- **Open 2:** whether the web asks per setting, as the phone does.
- **A timeline's History (agreed; the owner, 2026-12-16):** the video editor has the photo editor's History. Undo and
  redo sit at the start of the transport row, and History beside it (on the phone beside Export). History is the
  photo editor's tree, each version named by what changed: "Clip 2 trimmed", "Clip added", "Clips moved", "Clip 1 cut
  in two", "Clip 2's sound separated", "Sound moved", "Renamed “X”". A version's menu has *Open*, *Name…* (or
  *Rename…*) and *Delete later versions…*, and a version saved elsewhere reads "From another device". The phone names
  versions itself (ios: `Packages/TonaliteKit/Sources/History/TimelineHistory.swift`, `App/Tonalite/TimelineHistory.swift`);
  the server names its own in the same words (`summary`, `tonality_video::timeline::summary`), which the web shows
  (`routes/videos/timelines/[id]`, `lib/ui/VersionTree.svelte`, the tree the photo's History draws too). The phone
  keeps its own tree of a timeline's versions; the server's history is the server's. On a phone the web's sheet is the
  phone's: a tap opens a version, and its ⋯ or a long press gives the menu, with the phone's questions ("Name this
  version", "Delete the later versions?"); a version's exports are then in the page's ⋯, *Exports*. On a computer its
  actions and exports open under the chosen row.

### Channels

- In Effects, after Depth (2026-12-24). Four columns, Alpha, Green, Red, Blue, in the owner's order, each with its name
  over its block: a squircle with the channel's name and a dot of its colour. A tap turns a block off (hollow, struck
  through) or on; dragged to another column it trades places with the block there. Under them, one line says what they
  show ("Red shows blue, Green off"), which is also the history's wording.
- *Finished picture* or *Photosites* only on a RAW; the phone also needs the camera's colour (`knowsPhotosites`).
- *Reset*, at the end of that line as Crop's is, puts back the blocks, the stage and the background in one undoable step;
  greyed out while there is nothing to put back (the owner, 2026-12-25).
- *Background*: *Colour* (the grading wheel, and Luminance from 0 to 100) or *No fill*, which keeps the colour.
  It starts black, and black and white hold no colour: a colour picked on the wheel while Luminance is at either end takes
  it to 50, so that what is picked is seen (the owner, 2026-12-25).
- web: `ui/sections/ChannelsSection.svelte`, `state/channels.ts`; ios: `ChannelsPanel.swift`, `Develop/Channels.swift`.

### Masks

- *ML-assisted masks*, then "Finding…", then the masks with their models named. A retry is "Try again", on both.
  The web lists the masks the server's models can make (Subject, Skin, …, Sky) under Add from the start: choosing
  one runs the models, once per photo, and adds it when they are done, the time waited on its button; *Find them
  now* runs them without adding a mask (for focus peaking's faces and subject).
  A photo from the server uses the server's masks ("Your server finds the subject, sky, skin, hair and clothes in
  this photo with its models, as its editor does."). `MasksPanel.svelte`; ios: `MasksPanel.swift`, PORT.md
  "Masks".
- **Add, in groups** (the owner, 2026-12-21, on the phone; the web since, docs/PEER.md P-32): Tools (Brush, Colour
  range), Gradients (Linear gradient, Radial gradient), People (Subject, Skin, Face skin, Body skin, Hair, Clothes,
  then Person 1, Person 2…) and Features (Depth, Sky). A group opens with a tap and closes with a second, one open at
  a time, and is shown only where it has something to add; adding a layer closes it. The layers stay above Add, the
  models' credits below. `MasksPanel.svelte`; ios: `MasksPanel.AddMenu`.
- *Refine edges* (ViTMatte) is on the web, in Masks, either "As a second step" or "With the first" (Settings →
  Models). **Open 4:** whether the phone has it (an open decision for the owner). `ModelsSettings.svelte`.

### B&W and film

- **One Medium menu** (the owner, 2026-12-21, on the phone; the web since, P-32): No film, Colour film, Black & white, Film negative; a
  negative keeps its look ("Rendered as": Colour, Colour film, Black & white); black and white's film classes are its
  Emulsion section. The option ticked stays when chosen again, No film being one of them; the colour stock has None
  first; the scene's light and White balance's Profile keep their chips (all since 2026-12-25, "Switches and
  choices").
  `MonoSection.svelte`; ios: `MonoPanel.filmTypeMenu`.

### Videos

- **Clips from the server.** The search's prompt is "Name, folder or camera" on both. The count reads "N clips with
  these, of the K known". Each tag's values come after Any; the chosen one shows as chosen and stays when tapped
  again (2026-12-25, "Switches and choices").
  `ClipBrowser.svelte`; ios: `ServerVideos.swift`.
- **The tags.** The web shows a row of chips under each tag. The phone shows one row of menus (Make, Camera,
  Orientation, Resolution, Frame rate, Length, Colour, Year), each value with its count, and typing offers matching
  values. **Open 5:** whether the web makes its tags one compact row, as the phone does (the owner, in the phone's
  chat: tags as a compact control, not a block that pushes the results down).
- **Takes.** On the phone a take is marked "Phone", "Sending, 40 %", "Phone and server" or "Server". *Free up space*
  is offered only for what is on both, and the room left on the server shows under *Send* (ios: APP.md "Where each
  file is"). The web shows the room in the same words ("Phone footage: 120 GB used of the 500 GB it may take here ·
  380 GB left"), on the Videos page and in Settings → Devices, where the administrator sets the allowance and
  chooses *Send phone videos to Immich*. `FootageSpace.svelte`, `FootageInImmich.svelte`; DEVICES.md "Footage" and
  "Footage in Immich".
- **The timeline's page.** The phone's (the owner, 2026-12-16) never scrolls:
  - the picture (a tap plays), then the time with *Play* and *Export*, then the tools (+, *Edit clip*, cut at the
    playhead, separate the sound, remove), then the timeline;
  - the playhead stays in the middle: scrolling scrubs, a pinch zooms, and the timeline opens fitted;
  - the storyline is the first row, and separated sounds go in rows below it;
  - a tap selects (a yellow outline, with brackets outside the ends), dragging a bracket trims, and holding a clip
    moves it.
  - a drag scrolls across or up and down, never both, with the ruler pinned; each clip's sound is drawn under its
    picture as a waveform where the rows leave room; while trimming, the picture shows the frame at the edge; holding
    still while trimming or scrubbing zooms in about the edge or the playhead, and the zoom goes back half a second
    after letting go (the owner, 2026-12-16).

  The web follows it since 2026-12-17 (the next entry).
- **The timeline page agrees with the phone's** (the owner, 2026-12-17: "make the web app and the phone app agree on
  style and usability for the video editing module. Use the phone's design as reference since it has gotten the most
  testing"). Web: `routes/videos/timelines/[id]`, `modules/video/cut/`; ios: `VideoEditor.swift`,
  `TimelineTracks.swift`, `WaitingArea.swift`, `TitleEditor.swift`, `TimelineSettingsView.swift`.
  - **The same:** the layout and its order, never scrolling (the bar with the gear and ⋯ (Rename, Exports, Delete);
    the picture with no controls, a tap playing; Undo, Redo, the time, Play, History, Export; one status line; the
    tools: +, Edit clip, then Transform, cut at the playhead, separate the sound, remove, waiting for something
    chosen; the timing row (Speed, Fade in, Fade out) or the Transform row; the waiting area; the timeline). The
    words ("Changed on another device too: choose what to keep", "Hold one and drag it onto the timeline", "Put in the
    storyline"), the menus' choices (speeds ¼× to 4×, written as fractions where slow: the owner, 2026-12-17; fades None to 2 s), the time as "0:06.50 / 0:26.37", and the
    model's operations, ported with the phone's CutTests (`cut/model.ts`, `scripts/cut.test.mjs`). The chosen clip's
    yellow is the `warning` token (#F1C21B, the phone's trim colour).
  - **The web's own way:** a mouse and keys besides touch (a drag on the background scrubs, a block moves after 4 px
    without a hold, ⇧-click adds to those chosen; space, ← →, ⇧← ⇧→, Delete, ⌘Z, ⇧⌘Z, Escape). On a phone on its side
    or a tablet the picture is on the left with the rows beside it; on a desktop the rows go under it and the timeline
    is taller. The + menu has Text, Import from your server (the web's clip browser), Import from Files (a film or a
    picture from this computer, also dropped on the page, filed on the server as the phone's imports are) and Import
    from takes; the phone's Import from Photos has none here. A waiting piece also goes on the timeline by a click (Put in the storyline, Put over it at the
    playhead), which the phone offers to VoiceOver. History is the web's version tree; on a computer each version's
    actions open under its row, on a phone they are its ⋯ menu, as the phone's. Settings has what the server reads (the frame, the rate, fit or fill) and the web's codec choice (AV1 or
    HEVC) in place of the phone's colour, codec and sound settings. Edit clip opens the clip's own page (its grade in the library, sound and angle); Grade, beside Transform, grades the chosen piece itself ("A clip's grade, and a piece's", below).
- **A piece's Level, upright beside the meter** (the owner, 2026-12-28, on the web's page on the iPhone: "Can you place
  the volume slider next to the audio meter when it shows up?"; the web's since then; PEER.md S-76, the phone's to
  follow if it wants). The chosen piece's Level is no longer a row under the timing row, which pushed the timeline down
  as it came: it stands upright beside the level meter, on its inner side (between the meter and the tracks), as tall
  as the meter, and mirrors with it for the left hand. "Level" over its track, its figure under it ("−6.5", "Off"),
  the control's width and 44 px to a finger; the same range, steps, detent at 0 dB, double tap, hold for fine mode and
  Undo step as the row had, a drag on it never scrolling the page. Its place is kept while nothing with sound is
  chosen, so the tracks don't move as it comes and goes. The words the row's label held ("Level · 3 pieces · File
  −6 dB") are its name, said whole. Web: `Slider.svelte`'s `orientation="vertical"`, the timeline's page.
- **A timeline's exports, in its history** (the owner, 2026-12-17: "The server should keep a list of a timeline's
  exports in history"). The server keeps each export with the timeline's versions (VIDEO.md, "A timeline's exports"):
  the version it was made from, when, the codec, the frame and length, and its film. History shows each on its version,
  "Exported · AV1 · 0:26", with Play and Download while the server has the film (its outbox keeps one a day; after,
  "gone from the server: export this version again", nothing to play); the ⋯ menu's Exports lists them all, the newest
  first. The phone reads the same list: `GET /api/device/library/video/timelines/{id}/exports`, `{ exports: [{ id,
  node, created, codec, width, height, fps, duration, file, state: "exporting" | "ready" | "failed" | "gone",
  download?, bytes?, progress?, message? }] }`, the film at `download` by ranges. A version exported from is never
  amended by a later save of the same session.
- **Clip geometry** (the owner, 2026-12-16). Position, size, rotation and crop belong to each use of a clip in a
  timeline, not to the clip's own edit: an item's `transform` (`{ x, y, scale, rotation, crop: { left, top, right,
  bottom } }`, left out where it moves nothing; VIDEO.md, "Timelines"). Overlays (videos, pictures, titles) will go on
  free lanes above the storyline, as the separated sounds do below it, with box selection: hold a blank space and drag
  to choose every clip of a lane the box covers. The transform comes first, then overlays; the phone first, the
  server's export and the web after (the phone proposes the overlays' timeline format before writing it). History's
  words: "Clip 2 placed", "Clip 2 cropped", "Clip 2 reset in the frame"; a clash on it reads "Where clip 2 sits in
  the frame". The web's timeline page shows each picture where its transform puts it, and places it with the Transform tool.
  ios: `Cut/Transform.swift`, `App/Tonalite/TransformOverlay.swift`.
- **Overlays** (the owner, 2026-12-16; the phone's, tonalite-ios 803a24d). Videos and pictures over the storyline on
  free lanes, each keeping its own time when the storyline's clips move: lane 0 just above the storyline, a higher
  lane drawn over a lower one, two never overlapping on one lane (one put where another is goes to the next free lane
  up, and empty lanes under used ones close). Saved as the timeline's `overlays`, `[{ id, kind: video | picture, key,
  in_s, out_s, at_s, lane, transform, opacity, from }]` (VIDEO.md, "Overlays"); a picture is named by its content key,
  as a clip is (proposed to the phone, 2026-12-16), and is filed as the imported videos are (the owner, 2026-12-16):
  sent as take `imported`, in the day's `imported` folder, or in the person's Immich where footage goes there.
  A picture in a video looks as it does as an image (the owner, 2026-12-16: colour parity): read by its own
  profile (sRGB, Display P3, Adobe RGB), as the phone reads it, not as an SDR clip would be. On the phone: the + menu's
  "Over the storyline, at the playhead" (a video from your clips, a video from Photos, a picture from Photos); the
  lanes above the storyline, the highest at the top; hold an overlay to move it in time and between lanes; box
  selection (hold a blank space and drag: every clip, overlay and sound the box covers, the timeline scrolling at its
  ends; the bin removes them all, holding one moves the overlays and sounds among them together). History's words:
  "Overlay added", "N overlays added", "Overlay removed", "Overlay moved", "Overlay trimmed", "Overlay placed",
  "Overlay’s opacity"; two devices' changes put together overlay by overlay (`overlays/<id>/<field>`). The web lays,
  moves, trims and removes them on its timeline as the phone does ("The timeline page agrees with the phone's"). ios: `Cut/Overlay.swift`, `Export/StorylineComposition.swift`.
- **Titles** (the owner, 2026-12-16: ready-made styles first, then plain text, each style an object moved on the
  canvas; the phone's, tonalite-ios 3437bb1). An overlay of `kind: "title"`, its `key` `title` (no clip's, never
  missing), with `title: { text, style, size, colour, box, bold, align }`: `text` its words (`\n` between lines);
  `style` the preset it was made from (`lower-third`, `centred`, `caption`, `plain`), naming it only; `size` the
  font a share of the frame's height (0.06); `colour` `#rrggbb` (white); `box` black at 55 % behind the words, its
  corners rounded by 0.6 × the padding; `bold`; `align` leading, centre or trailing (centre). Drawn at its own size,
  wrapped at 0.9 of the frame's width less its padding (0.45 × the font with a box, 0.15 without), centred on the
  frame, then scaled, turned and moved by its transform (not fitted to the frame), at its opacity, its white the
  picture's white (HLG reference white). The presets: lower third ("Name\nWhat they do", 0.045, box, bold, leading;
  x −0.22, y 0.3), centred ("Title", 0.1, bold), caption ("Caption", 0.04, box; y 0.38), plain ("Text", 0.06).
  History's word: "Title changed". The typeface is Inter Display on the phone and the server alike (the owner,
  2026-12-17: one open font everywhere); the web's viewer loads the same two files. On the phone (the owner, 2026-12-17): the + menu has one "Text" entry ("Aa") adding plain text, its style
  chosen afterwards (Edit clip → Style); a title restyled that hasn't been moved since its last style placed it takes
  the new style's place (a lower third moves to the lower left). The web shows titles in its viewer; the server's
  export draws them in Inter Display, as the phone's renderer lays them out, and says so with `video.titles`. ios: `Cut/Title.swift`, `Export/TitleRenderer.swift`.
- **A clip's speed and fades** (the owner, 2026-12-17; the phone's, tonalite-ios 06715d8). An item and a
  separated sound take `speed` (0.1 to 16, 1 where left out), `fade_in` and `fade_out` (seconds of the timeline, 0
  where left out); an overlay or a title takes the two fades. A cut plays at its speed, its length on the timeline
  `(out_s − in_s) / speed`, its sound keeping its pitch; a separated sound copies its clip's speed and fades. A layer
  shows by `k = min(1, t / fade_in, (length − t) / fade_out)`, linear in time, both fades scaled down together where
  they would overlap: a storyline clip from and to black, an overlay or a title in opacity, a sound in level. History's
  words: "Clip 2 at 2×", "Fades". The web's timeline page plays each clip at its speed and shows its fades in its
  viewer; the server's export says `video.speed` and `video.fades` once it renders them. ios: `Cut/Project.swift`.
  - **A cut through a faded clip** (the owner, 2026-12-18; tonalite-ios PEER.md P-10): the cut is made plainly,
    then a bubble at the cut asks "fade left, fade right, both or none". The web's timeline follows when its Cut
    gains it.
- **Clips around the storyline** (the owner, 2026-12-17; the phone's, tonalite-ios 114fb1b):
  - **The timeline runs to its last frame**, whatever holds it: the storyline's end, an overlay's or a separated
    sound's. Nothing is cut at the storyline's end any more (this replaces "overlays are cut at the storyline's end"
    and the sound mixed only as long as the storyline): what goes on past it plays over black.
  - **Lanes under the storyline:** an overlay's `lane` may be negative, −1 just under the storyline, −2 under that.
    Per stretch the stack is the lanes below (farthest first), the storyline, then the lanes over it (0 up); a lane
    below shows wherever the storyline doesn't cover (a gap, past its end, a clip cropped, scaled down or faded). No
    overlaps on a lane; lanes close up toward the storyline on both sides.
  - **Pictures in the storyline:** an item may be `"kind": "picture"` (its key the picture's content key, `in_s` 0,
    `out_s` how long it shows, `speed` always 1): a stretch of the storyline showing the still, placed by its
    transform, with its fades, silent.
  - On the phone: a storyline clip held and dropped over or under the storyline goes onto a lane there, at its time;
    a lane's clip or picture dropped on the storyline goes in among its clips; where the rows don't fill the timeline
    the storyline sits in the middle, leaving room to drop onto new lanes above and below. The web's timeline page
    shows the lanes above and below the storyline, the storyline's pictures, and the timeline to its last frame; the
    server's export says `video.lanesBelow` and `video.storylinePictures` once it composes them.
- **Any clip onto a lane** (the owner, 2026-12-17; tonalite-ios 667d342): a lane clip (a video overlay) has its own
  `speed` (0.1 to 16, 1 where left out; videos only) and `sound_apart` (its sound then plays from the timeline's
  `audio`, the lane clip silent), as a storyline item has; a clip keeps both when it moves between the storyline and
  a lane. Its length on the timeline is its cut at its speed. History's word: "Overlay at 2×". The server's export
  says `video.laneSpeeds` once it plays them.
- **A clip's grade, and a piece's** (the owner, 2026-12-26, to the phone's session; its P-85, this side's S-73;
  VIDEO.md, "A clip's grade"). A grade is the settings that made it, never the frame it was made on: grading opens the
  frame under the playhead in the photo editor at the grade as it stands (an earlier grade is where its history
  starts, not an empty editor), and the frame's edit comes back as the grade. A clip graded in the library is apart
  from a clip on a timeline: a piece put on a timeline takes a copy of the library's grade, and keeps its own grade in
  the timeline (a storyline clip's `grade`, a lane video's), several where it was cut and graded after. A change of the
  library's grade never changes a timeline's look: the pieces that had none of their own are first given the one
  they played with (the server does it too). The web: the clip page's Grade this frame (the library's), and the
  timeline page's Grade tool for the chosen storyline clip or lane video (the piece's), a half-filled circle between
  the spacer and Transform (the web's own place until the phone's page shows where its Grade sits); the editor's way
  back is "Back to the clip" or "Back to the timeline". The server's export says `video.laneGrades` once it grades a
  lane video by its own grade.
- **A timeline's first version** is the timeline as it was made: settings chosen before its first clip (the name,
  the frame, the rate) go into it, so opening it never brings back a frame chosen against, and opening a version adds
  no step (the owner's report, 2026-12-16; the phone's tree and the server's history alike).
- **Separated sound.** Both use the shape agreed with the server: an item's `sound_apart`, and the timeline's
  `audio`. On the phone, the same button separates a clip's sound and brings it back. VIDEO.md "Timelines".
- **A clip the server hasn't.** Every timeline is shared (the owner). The phone shows "On your server · N clips not
  there yet", and a sheet, "Not on your server yet", that says for each clip how it gets there ("On this iPhone:
  it sends the take on its own…", "On <device>: open Tonalité there…"). A clip it can't play is named "On
  <device>: <name>" and plays black (ios: `TimelineSync.swift`). The web gets the clips' keys in `missing` from the
  server, but doesn't show them that way yet. **Open 7:** whether the web shows a missing clip in the phone's words.
- **Export.** The phone offers "On this iPhone" or "On your server", and its server sheet lists each clip with why
  it can't go yet (ios: `TimelineOnServer.swift`). The web exports on the server and offers the codec (AV1, or HEVC
  where the GPU encodes it; `CodecChoice.svelte`), described as "An HDR movie (HLG, AV1 10-bit, with its sound),
  1920 × 1080 at 30 fps, 1:02 long."
- **Progress.** The phone shows one line under the transport ("Waiting on your server…", "On your server, <stage>,
  40 %", "Bringing it back, 40 % of 1.2 GB", "Back from your server: <file>", "Failed: <sentence>"; ios:
  `ServerJobs.swift`). The web shows a job's stage and share where it was started (the export sheet, the Videos
  page's develop). This is agreed in substance, and the words are the phone's where both say the same thing.

### Send footage (the web, 2026-12-17)

- **The web's page** (`/send`, linked from Home; `$lib/modules/push/Send.svelte`; VIDEO.md "Send footage") sends a
  folder from a computer to the server: drop it, or *Choose a folder…*. It shows a plan in one line ("2 photos, 1
  video, 1 phone take to send · 4 already here · 1 not readable here · 2 left out"), *Exports from the phone* as an
  unticked choice, and *Where each file goes*, a list that opens, by folder. Then *Send N files*, the whole's progress
  bar and each file's share in the list, *Pause* and *Resume*, and at the end "N files sent · N already here, skipped
  · N refused or not readable here", with each refusal's sentence.
- **From a computer's Terminal** (2026-12-27; `Terminal.svelte`; SEND.md), a section that opens under the folder
  picker: what `tonality-send` is in a sentence, *Set up a computer…*, which shows the line to paste into that
  computer's Terminal with *Copy*, the step after it ("Then give it library access in Settings → Devices: tick *Can
  open this server's photos and films* beside it …, and run tonality-send again. Until then it can't send."), how
  long it works ("The line works once, for 9:41 more.") and *Done*; then the
  tool's four commands, each with what it does (`tonality-send list`, `--dry-run 1`, `1`, a folder). In the Terminal
  the tool says the plan as the page does, per kind and folder ("Photos: 204 (9.8 GB)", "Library › 2026/12.December/
  2026-12-20  120", "Already here: 4", "Left out: 3 (a hidden file, …)"), then one line that moves ("[12/418]
  DSC_1234.NEF  3.1 GB of 24 GB  41 MB/s, 9 min left") and at the end "Done: 418 files sent (24 GB)."
- **For the phone.** The phone may link to it (for a computer at hand) rather than offer its own: its own sending is
  the footage upload (DEVICES.md "Footage"), whose filing this page shares, so a take sent either way is the same take
  on the server. The page is laid out at 390 × 844 first as every page, but it is mostly a computer's.
- **Panoramas here** (2026-12-23; `Panoramas.svelte`), under the plan, when whoever asks has panoramas on this
  server: each package by its name, with its frames and day, and a line a way. *As your phone merges it* is the
  first merge (*Merge it* where it waits, its step and share with *Stop* under way, its size and *Open* once filed,
  the reason and *Try again* where it failed). Once it is filed, *This server's own merge* (flat, its lines kept
  straight, wherever the phone's is; the owner, 2026-12-23: "I did choose flat as the default"), then *This
  server's own merge, on a cylinder* where the server offers it (a wide capture, whose flat picture takes much
  more memory; the owner: "I would once again give the option to the user"), and then *The same picture, larger* (the owner's order, 2026-12-23) each say in a sentence what they are and the
  memory they take, with *Make it*; made, each has its size and *Open*. Where the phone sent its own merge and not the
  frames, the line under the name is *Merged on your phone* and the day, and under the first merge the page says that
  the frames are still on the phone, which offers to send them where it drew the picture smaller than they allow (the
  owner, 2026-12-24: "only for panoramas that would get a different result on the computer than the phone"). Each is a photo of its own: nothing
  replaces the first. The phone offers the same by the same names (PEER.md, S-45, S-53).
- **A merge opens cropped to where it is whole** (the owner, 2026-12-23: a crop that can be undone, "also
  implement this on the server"). A merged panorama's file keeps all of its picture, black rim included, and says
  which rectangle its frames fill. On both, a merge never edited opens cropped to it; *Crop and straighten* shows
  all of the picture with the crop on it; its *Reset* gives the rest back and stays so. Nothing new on screen and
  no new words. The web keeps the starting crop unsaved until a change or an export; the phone makes it the first
  version of a file it holds itself (PEER.md, S-52). Every merge does so, this server's own included, and a merge
  never opened is cropped the same in a library's tiles and in an export of it (S-54).

### Storage: where files go (the web, 2026-12-26; the phone's to build, PEER.md S-72)

*The owner, 2026-12-26: a folder and a scheme for each kind, set on the server; the phone shows where files go, and
filing stays the server's.* DEVICES.md, "Where files go"; VIDEO.md, "Storage settings".

- **The web's section** (Settings → *Storage*, `$lib/storage/Storage.svelte`), with an ⓘ (*Where files go*): "Where
  files sent to this server are filed, for each kind." A row per kind, by the server's `label`: *Photos*, *A camera's
  clips*, *The phone's takes*, *The phone's films and pictures*, each with where its next file would land, as one
  line (`Library › 2026/12.December/2026-12-26/IMG_0001.DNG`). Opened (the administrator's alone): the folder as chips
  (a line saying it is the only one, where there is one); the scheme as choices, each with its example under its
  name: *By day*, *By month*, *By year*, *All in one folder*, *Custom* (a field for the template: "Folders from the
  date, then the file's own name."); *Months in* where the scheme names months; the next file's place as it is
  edited, or the server's refusal in its place; *Use the configuration's* where one was saved. *Save* sends what
  changed; under it: "Only what arrives next follows a change; nothing already filed moves." Anyone else sees the
  rows alone, with the server's `who` ("Only this server's administrator, an Immich administrator, changes where
  files go."). A kind Immich decides says "Immich files these by its own scheme" (its template shown), or reads
  *Your Immich library, filed by Immich's storage template*.
- **The phone shows "where files go"** before it sends, from `GET /api/device/storage`: for each kind about to go, the
  server's `label` and its `example` as it comes (`Videos › 2026/2026-12-26/run-…/take-01/mosaic.mov`), under a line
  *Where files go on <server>*. It renders nothing itself and files nothing by it. It may link to the server's
  Settings → Storage for its administrator; it never sets them.
- **The same words on both:** *Storage*, *Where files go*, the four labels, the preset names, *Use the
  configuration's*, *Your Immich library*. The web's Send footage page names each place by the same folder
  (`Library · 2026/12.December/2026-12-17`) and says "Where each kind goes is set in Settings → Storage."

### Merging photos (the phone first, 2026-12-17; the web when it offers merges, ROADMAP item 9)

The phone's screen (tonalite-ios docs/MERGES.md), for the web to follow:

- **One screen, "Merge photos"**, choosing at the top what the photos make: **Panorama**, **HDR** or **Focus stack**.
  The panorama's options (ignore rotation, smooth tones, cut around moving things) show for a panorama alone.
- **The result** is one linear DNG in a folder of its own (`hdr-…`, `stack-…`), opened in the editor.
- **The footer says how they are lined up:** HDR, "The others are lined up to the photo of the middle exposure."; a
  stack, in the order they were taken, lined up to the middle one.
- **Progress, in these words:** "Reading the photos", "Aligning", then "Merging" and "Removing ghosts" (HDR) or
  "Finding what is sharp" and "Blending" (a stack), then "Writing".
- **Where the phone differs from the server's merge code** (all in MERGES.md):
  - exposure steps measured on 1600 px proxies;
  - a RAW's clip threshold at 85 %, since Core Image rebuilds greens above 90 % of white;
  - alignment also at half and quarter proxy size, for frames focused far apart;
  - a stack's frames matched in exposure;
  - a pixel no frame measured falls back to the next darkest frame, not black.
- **The server's alignment, as the phone's translation found it:** the devtools' proxy-to-full homography is built
  between pixel indices, while `hdr.rs`'s `Accum::add` applies it to pixel centres. The difference is the
  homography's linear part less the identity, times half a pixel: about 0.005 px at a scale of 1.01 and 0.009 px for
  a 1° turn, so far below half a pixel for a bracket's alignment. Made consistent the same day: the HDR path turns the map into one between centres once (`align::between_centres`, `T(+½)·h·T(−½)`, tested), as the phone's `Homography.betweenCentres` does; the stack stays on indices, as `focus::warp` and the phone's warp do.

### Error sentences (agreed pattern)

- "Pair a server first (Settings → Your server)."
- "Your server doesn't let this iPhone have its masks. Turn on Library for it in the server's Settings → Devices."
  The same sentence is used for videos.
- "Your server has no models to make masks with. Its Settings → Models installs them."
- The server's own refusals are full sentences that name what to do and where (for example "The phone's footage has
  used … : free some, or raise the allowance (Settings → Devices)."), and are shown as they come.

## The owner's calls of 2026-12-17 (as the phone session reported them)

- No soft proofing on the phone.
- Merges on both the phone and the server.
- A drive as the library, before merges.
- SDR in an HDR timeline decided by an A/B, before the drive.
- One open font for titles on every device: settled, the owner allowing OFL-1.1 for font files only. Inter Display,
  Regular and Bold 4.001, the same files on the phone and the server (`assets/fonts/`, its licence beside them), so
  titles match but for rasterising.

## The owner's calls of 2026-12-17 on History (as the phone session reported them)

- **The web on a phone mirrors the phone app's UI and interactions closely**, History included: a version's
  actions come from its ⋯ menu or a long press on its row, not under the chosen row. The same rule as the timeline
  page's rebuild, applied wherever the web runs on a phone.
- **The web on a computer** keeps a version's actions under the chosen row, as built.
- **The phone keeps its long-press menus** ("I think the phone's long press helps reduce the amount of information on
  screen"): Take snapshot and New virtual copy come from the version's menu, on the phone and on the web on a phone,
  rather than as one-tap buttons.

## Open, for the owner

1. Settled on a phone 2026-12-17: the web's History there takes up the phone's version menu, its snapshots and new
   copies with it ("Versions and History"). Still open: the look bar folded into the header's ⋯, as the phone's.
2. Timeline conflicts on the web ask per setting, as on the phone.
3. Settled 2026-12-16: timeline versions are named by what changed, in the phone's words, on both ("A timeline's
   History").
4. *Refine edges* comes to the phone.
5. The web's clip tags become one compact row of menus.
6. Settled 2026-12-17: the web's timeline page follows the phone's ("The timeline page agrees with the phone's").
7. The web shows a missing clip as "On <device>: <name>", with the phone's instructions.
8. Settled 2026-12-25: switches and choices ("Interaction rules"). The web's Off chips are gone where the control is
   a switch (masks' brush, the lens correction, the ProRAW tone map), and its choices name their resting option first.
