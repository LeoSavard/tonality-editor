# Usability review 2 (2026-12-17)

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

The owner asked: "Conduct a usability study on the server build's UI. Check for actions that require 2 clicks or more
to implement. Look for places where the text explaining the feature or process is not needed (available in glossary)
or more than 15 words." Then: "Check the wide screen ui as well." This study looks only: nothing in the app was
changed by it. Its first review is [UX-REVIEW.md](UX-REVIEW.md) (2026-11-16).

## The findings that matter most

1. **Bugs found on the way.**
   - On a desktop, an iPhone photo's long camera line pushes Export and the hide-tools button past the panel's edge,
     at every width (A1).
   - "Paste look" on a clip with no grade yet does nothing: it throws, and the clip stays ungraded (A3).
   - Renaming a version appends to the old name (A4).
   - Settings ran wider than a phone; fixed the same day (A2).
2. **Switching photos takes 3 taps** (Back → Photos → thumbnail) on every layout: there is no previous/next.
3. **On a phone a tool group always reopens on its first tool**, so Mixer, Colour grading, LUT, Depth and Retouch cost
   2 taps each time; remembering the last tool makes them 1.
4. **Adding a clip to a timeline takes 4 taps every time**, the clip sheet starting from the top folders; reopening the
   last folder makes it 2.
5. **History is deep**: last in the tool strip and the panel, its versions under four other blocks, a version's actions
   away from its row. Opening a version: 3 taps and 2–3 scrolls.
6. **A default photo export takes 3 taps**; on a desktop it could download when the render finishes.
7. **Text: 105 explanations run over 15 words**, about 30 of them repeating a glossary entry an ⓘ already gives. The
   video pages have no ⓘ, because the glossary has no video entries.
8. **Wide screens**: every page but the editor is a fixed column (30 % of a 2560 screen), text lines reach 128
   characters, a 4K timeline is previewed at 736 × 414, and the editor's panel stays 320 px wide. Clicks are the same
   as at 1440.

Every count below was measured in the running app, by a script driving it, unless it says "from code". Intended
second taps (a confirmation on a destructive action, docs/UI.md "Removing") are listed as low, not as problems.

## Clicks per task

### How it was measured

- **Build:** `video-prores-raw` at `607a9d0`, `./dev/serve` with `TONALITY_FEATURES=full`. The modules were luts,
  proof, copies, film, intake, immich, masks, depth, devices, video, video-editor, video-steady and video-formats, and
  the model weights were installed (BiRefNet, MediaPipe, YuNet, Depth Anything; no ViTMatte). The library held the
  fixtures (JPEG, NEF, CR2, DNG, HEIC). The videos were three films made with ffmpeg, plus two takes (one synthetic
  mosaic, one developed film), staged as `dev/release-check` stages its `video` profile.
- **Driven by Playwright** in the dev container, against the running app, on the real GPU (WebGPU on). Every number
  below was counted by the script  as it did the task and checked the task worked. Where a
  task could not be run here, the row says **from code**.
- **Layouts:**
  - *Phone upright:* the iPhone 13 profile (390 × 664 CSS px of page, touch, mobile).
  - *Phone on its side:* 750 × 342.
  - *Desktop:* 1440 × 900.
  - *Wide:* 1920 × 1080 and 2560 × 1440.
- **Start state:** each task starts in a fresh browser context, as on a first visit, from the most natural place: the
  editor open on a photo, home, the Videos page, a clip's page, a timeline's page, or Settings. On a first visit the
  desktop panel opens Light and Colour, with Light › Light and Colour › White balance unfolded. The panel then
  remembers what you open, so later visits can be shorter.
- **Counted:** every tap or click, menu opened, disclosure (`<details>`) opened, confirm, and focus into a text field.
  Enter or a Save tap also counts; typing doesn't. A native `<select>` counts 2 (open, choose). A slider drag, a press
  and hold, and a double tap each count as 1 gesture. A system `confirm()` OK counts 1.
- **Scrolls** are counted apart, as `+Ns`: a control that was off screen, or hidden under something, when it was
  needed. On the phone this includes the tool strip's sideways scroll. The scrolls aren't in the click counts.
- **Photos:** a landscape (`IMG_3129.dng`, trees) and a cityscape (`IMG_3058.dng`). Every other fixture shows people.
  The study's screenshots, kept outside the repository, blur every thumbnail.

**Wide screens:** every task took the same number of clicks at 1920 × 1080 and 2560 × 1440 as at 1440 × 900, so the
table shows 1440 only. The differences were in scrolls: the taller screens needed fewer. See "Wide screens" below.


### Every task measured

Columns are clicks, with `+Ns` for the scrolls needed. A path step in `[scroll]` is where a scroll was needed. "same"
means the desktop path is the phone's. "n/a" means not offered in this layout or on this server (see the notes).

| Area | Task | Start | Phone upright | Phone on its side | Desktop 1440 | Path (phone upright) | Path (desktop) |
|---|---|---|---|---|---|---|---|
| navigation | Open a photo by browsing folders | home | 5 +2s | 5 +2s | 5 +2s | Photos zone → [scroll] → library folder tile → [scroll] → 2025 folder → phone folder → IMG_3129.dng | same |
| navigation | Open a recent photo | home | 2 | 2 | 2 | Photos zone → recent thumbnail | same |
| navigation | Switch to another photo (next/previous) | editor | 3 | 3 | 3 | Back (to home) → Photos zone → other photo’s thumbnail | same |
| navigation | Go back home from the editor | editor | 1 | 1 | 1 | Back | same |
| navigation | Open Settings from the editor | editor | 2 | 2 | 2 | Back → Settings | same |
| navigation | Open the glossary from home | home | 1 | 1 | 1 | Glossary | same |
| navigation | Read a term’s definition from a control (ⓘ) and its whole entry | editor | 2 | 2 | 2 | ⓘ beside Exposure → The whole entry | same |
| navigation | Open the Videos page from home | home | 1 | 1 | 1 | Videos zone | same |
| editor | Change exposure | editor | 1 | 1 | 1 | Exposure slider (drag) | same |
| editor | Type an exact exposure value | editor | 2 | 2 | 2 | Exposure value → type 0.5 → Enter | same |
| editor | Reset a slider (after changing it) | editor | 1 | 1 | 1 | Exposure slider (double) | same |
| editor | Undo (after a change) | editor | 1 | 1 | 1 | Undo | same |
| editor | Redo (after an undo) | editor | 1 | 1 | 1 | Redo | same |
| editor | Compare before/after (hold) | editor | 1 | 1 | 1 | Press and hold the photo (hold) | same |
| editor | Split view (before | after) | editor | 2 | 2 | 1 | View (on the photo) → Split chip | Split chip |
| editor | Open tool: Crop → Crop and straighten | editor | 1 | 1 | 1 | Crop (tool strip) | Crop and straighten fold |
| editor | Open tool: Rendering → Tone rendering | editor | 1 | 1 | 1 | Rendering (tool strip) | Tone rendering fold |
| editor | Open tool: Light → Light | editor | 0 | 0 | 0 | (nothing to tap) | same |
| editor | Open tool: Light → Texture, Clarity, Dehaze | editor | 1 | 1 | 1 +1s | Texture, Clarity, Dehaze tab | [scroll] → Texture, Clarity, Dehaze fold |
| editor | Open tool: Light → Curve | editor | 1 | 1 +1s | 1 +1s | Curve tab | [scroll] → Curve fold |
| editor | Open tool: Colour → White balance | editor | 1 | 1 | 0 | Colour (tool strip) | (nothing to tap) |
| editor | Open tool: Colour → Mixer | editor | 2 | 2 | 1 +1s | Colour (tool strip) → Mixer tab | [scroll] → Mixer fold |
| editor | Open tool: Colour → Colour grading | editor | 2 | 2 | 1 +1s | Colour (tool strip) → Grading tab | [scroll] → Colour grading fold |
| editor | Open tool: Colour → LUT | editor | 2 | 2 +1s | 1 +1s | Colour (tool strip) → LUT tab | [scroll] → LUT fold |
| editor | Open tool: Effects → Black & white and film | editor | 1 | 1 | 2 +1s | Effects (tool strip) | [scroll] → Effects group → Black & white and film fold |
| editor | Open tool: Effects → Depth | editor | 2 | 2 | 2 +1s | Effects (tool strip) → Depth tab | [scroll] → Effects group → Depth fold |
| editor | Open tool: Detail → Sharpening and noise | editor | 1 | 1 | 2 +1s | Detail (tool strip) | [scroll] → Detail group → Sharpening and noise fold |
| editor | Open tool: Detail → Retouch | editor | 2 | 2 | 2 +1s | Detail (tool strip) → Retouch tab | [scroll] → Detail group → Retouch fold |
| editor | Open tool: Lens → Lens | editor | 1 +1s | 1 +1s | 1 +1s | [scroll] → Lens (tool strip) | [scroll] → Lens fold |
| editor | Open tool: Masks → Masks | editor | 1 +1s | 1 +1s | 1 +1s | [scroll] → Masks (tool strip) | [scroll] → Masks fold |
| editor | Open tool: History → History | editor | 1 +1s | 1 +1s | 1 +1s | [scroll] → History (tool strip) | [scroll] → History fold |
| editor | Make it black and white | editor | 2 | 2 | 3 +1s | Effects (tool strip) → Black & white | [scroll] → Effects group → Black & white and film fold → Black & white |
| editor | Change the tone rendering (pad) | editor | 2 | 2 | 2 | Rendering (tool strip) → drag the pad’s marker | Tone rendering fold → drag the pad’s marker |
| editor | Turn the lens correction on/off | editor | 1 +1s | 1 +1s | 1 +1s | [scroll] → Lens (tool strip) | [scroll] → Lens fold |
| editor | Crop to a set proportion (e.g. 1:1) | editor | 3 | 3 | 3 | Crop (tool strip) → Proportions → 1:1 | Crop and straighten fold → Proportions → 1:1 |
| editor | Straighten | editor | 2 | 2 | 2 | Crop (tool strip) → Straighten slider (drag) | Crop and straighten fold → Straighten slider (drag) |
| editor | Rotate 90° | editor | 2 | 2 | 2 | Crop (tool strip) → ⟳ Right | Crop and straighten fold → ⟳ Right |
| editor | Focus peaking on | editor | 2 | 2 | 1 | View → Focus peaking | Focus peaking |
| editor | Show highlight clipping | editor | 1 | 1 | 1 | highlight corner of the histogram | same |
| editor | See the histogram | editor | 0 | 0 | 0 | (nothing to tap) | same |
| editor | Loupe (1:1 detail) | editor | 1 | 1 | 1 | Loupe | same |
| editor | Switch output space to P3 | editor | 2 | 2 | 1 | View → P3 | P3 |
| editor | Match the camera’s rendering | editor | 2 | 2 | 1 | View → Match the camera | Match the camera |
| editor | See the keyboard shortcuts | editor | n/a | n/a | 1 +1s | (nothing to tap) | [scroll] → Keyboard shortcuts (?) |
| editor | The photo alone (hide everything) | editor | 1 | 1 | 1 +1s | The photo alone | [scroll] → Hide the editing tools (the button is pushed past the screen edge: see A1) |
| history/looks | Open History | editor | 1 +1s | 1 +1s | 1 +1s | [scroll] → History (tool strip) | [scroll] → History fold |
| history/looks | Open an earlier version | editor | 3 +3s | 3 +2s | 3 +2s | [scroll] → History (tool strip) → [scroll] → an earlier version row → [scroll] → Open | [scroll] → History fold → [scroll] → an earlier version row → Open |
| history/looks | Name a version | editor | 4 +2s | 4 +2s | 4 +2s | [scroll] → History (tool strip) → [scroll] → a version row → Name → type “Warm” (field focused by itself) → Enter | [scroll] → History fold → [scroll] → a version row → Name → type “Warm” (field focused by itself) → Enter |
| history/looks | Delete later versions | editor | 4 +4s | 4 +3s | 4 +3s | [scroll] → History (tool strip) → [scroll] → an earlier version row → [scroll] → Delete later versions → [scroll] → Delete N versions (confirm) | [scroll] → History fold → [scroll] → the oldest version row → [scroll] → Delete later versions → Delete N versions (confirm) |
| history/looks | Copy the look | editor | 3 +2s | 3 +2s | 3 +2s | [scroll] → History (tool strip) → Copy… → [scroll] → Copy these | [scroll] → History fold → Copy… → [scroll] → Copy these |
| history/looks | Paste a look (on another photo) | editor (another photo) | 2 +1s | 2 +1s | 1 +1s (2 on a first visit: History was left open by the copy) | [scroll] → History (tool strip) → Paste | [scroll] → Paste |
| history/looks | Save a preset | editor | 4 +2s | 4 +2s | 4 +2s | [scroll] → History (tool strip) → Save as preset… → Name field → type “Study phone” → [scroll] → Save preset | [scroll] → History fold → Save as preset… → [scroll] → Name field → type “Study desktop” → Save preset |
| history/looks | Apply a preset | editor | 2 +1s | 2 +1s | 2 +2s | [scroll] → History (tool strip) → the preset’s name | [scroll] → History fold → [scroll] → the preset’s name |
| history/looks | Take a snapshot | editor | 3 +2s | 3 +1s | 3 +2s | [scroll] → History (tool strip) → Take snapshot → [scroll] → Keep | [scroll] → History fold → [scroll] → Take snapshot → Keep |
| history/looks | Set a snapshot side by side | editor | 2 +2s | 2 +1s | 2 +2s | [scroll] → History (tool strip) → [scroll] → Side by side | [scroll] → History fold → [scroll] → Side by side |
| history/looks | Make a virtual copy | editor | 3 +2s | 3 +1s | 3 +2s | [scroll] → History (tool strip) → [scroll] → New virtual copy → Make it | [scroll] → History fold → [scroll] → New virtual copy → Make it |
| history/looks | Back to original | editor | 2 +2s | 2 +2s | 2 +2s | [scroll] → History (tool strip) → [scroll] → Back to original | [scroll] → History fold → [scroll] → Back to original |
| export | Export a photo (defaults) and save it to the device | editor | 3 | 3 | 3 | Export (top bar) → Export (sheet) → Save to this device | same |
| export | Export as TIFF at a chosen size | editor | 5 | 5 | 5 | Export (top bar) → TIFF, 16-bit → size 4096 px → Export (sheet) → Save to this device | same |
| masks | Add an ML-assisted Subject mask | editor | 3 +1s | 3 +1s | 3 +2s | [scroll] → Masks (tool strip) → ML-assisted masks → Subject (add) | [scroll] → Masks fold → [scroll] → ML-assisted masks → Subject (add) |
| masks | Add a brush mask and paint | editor | 3 +1s | 3 +1s | 3 +1s | [scroll] → Masks (tool strip) → Brush (add) → paint on the photo (drag) | [scroll] → Masks fold → Brush (add) → paint on the photo (drag) |
| masks | Erase part of a brush mask | editor, Masks open, brush layer selected | 2 +1s | 2 +1s | 2 +1s | [scroll] → Erase → erase on the photo (drag) | same |
| masks | Add a linear gradient | editor | 2 +1s | 2 +1s | 2 +1s | [scroll] → Masks (tool strip) → Linear gradient | [scroll] → Masks fold → Linear gradient |
| settings/devices | Settings: output space | Settings | 1 | 1 | 1 | Display P3 | same |
| settings/devices | Settings: start with highlight warnings on | Settings | 1 | 1 +1s | 1 | checkbox | same |
| settings/devices | Settings: hand | Settings | 1 | 1 +1s | 1 | Left-handed | same |
| settings/devices | Settings: refine edges with the first step | Settings | n/a | n/a | n/a | (nothing to tap) | same |
| settings/devices | Settings: footage allowance | Settings | 2 +1s | 2 +1s | 2 +1s | [scroll] → Phone footage may take … GB field → type “50” → Save | [scroll] → Phone footage may take … GB field → type “70” → Save |
| settings/devices | Settings: send phone videos to Immich | Settings | n/a | n/a | n/a | (nothing to tap) | same |
| settings/devices | Pair a device (show the code) | Settings | 1 +1s | 1 +1s | 1 +1s | [scroll] → Connect a phone | same |
| settings/devices | Allow a device to open the library | Settings | 1 +1s | 1 +1s | 1 +1s | [scroll] → Can open this server’s photos and films | same |
| settings/devices | Remove a device | Settings | 2 +1s | 2 +1s | 2 +1s | [scroll] → Remove → OK in the system confirm | same |
| videos | Open a clip by browsing folders | Videos | 3 +3s | 3 +3s | 3 +2s | [scroll] → films folder tile → [scroll] → day folder → [scroll] → street-sdr clip | films folder tile → [scroll] → day folder → [scroll] → street-sdr clip |
| videos | Scan the library | Videos | 1 +1s | 1 +1s | 1 | [scroll] → Scan the library | Scan the library |
| videos | Filter clips by a tag | Videos | 2 +1s | 2 +1s | 2 | [scroll] → All clips tab → a tag value chip | All clips tab → a tag value chip |
| videos | Search clips by name | Videos | 2 +1s | 2 +1s | 2 | [scroll] → All clips tab → search field → type “street” | All clips tab → search field → type “street” |
| videos | Grade a clip (open the photo editor on its frame) | clip page | 1 +1s | 1 +1s | 1 +1s | [scroll] → Grade this frame | same |
| videos | Paste a look onto a clip | clip page | 1 +1s | 1 +1s | 1 +1s | [scroll] → Paste look | same |
| videos | Apply a preset to a clip | clip page | 3 +1s | 3 +1s | 3 +1s | [scroll] → Choose a preset… (menu: open + choose) → Apply preset | same |
| videos | Set a clip’s in point | clip page | 2 | 2 +1s | 2 | Playhead (drag) → Set in | same |
| videos | Steady a clip | clip page | 1 +1s | 1 +1s | 1 +1s | [scroll] → Steady | same |
| videos | Render a clip with a codec and download it | clip page | 3 +2s | 3 +2s | 3 +2s | [scroll] → codec HEVC → Render → [scroll] → Download | same |
| takes | Develop a take (full size) | Videos | 1 | 1 +1s | 1 | Develop | same |
| takes | Develop a take at half size | Videos | 1 | 1 +1s | 1 | Develop at half size | same |
| takes | Develop a take again | Videos | 1 | 1 +1s | 1 | Develop again | same |
| timelines | Create a timeline | Videos | 1 | 1 +1s | 1 | New timeline | same |
| timelines | Add a clip to a timeline | timeline page | 4 | 4 +2s | 4 | Add a clip → films folder tile → day folder → street-sdr clip | same |
| timelines | Set a clip’s in point in the timeline | timeline page | 2 | 2 +1s | 2 | Playhead (drag) → Set in | same |
| timelines | Split a clip | timeline page | 2 | 2 +1s | 2 | Playhead (drag) → Split | same |
| timelines | Move a clip later | timeline page | 1 | 1 +1s | 1 | Later | same |
| timelines | Select another clip in the storyline | timeline page | 1 +1s | 1 +1s | 1 | [scroll] → the clip in the storyline | the clip in the storyline |
| timelines | Change the frame | timeline page | 2 +1s | 2 +1s | 2 +1s | [scroll] → Frame (menu: open + choose) | same |
| timelines | Change the frame rate | timeline page | 2 +1s | 2 +1s | 2 +1s | [scroll] → Frame rate (menu: open + choose) | same |
| timelines | Rename the timeline | timeline page | 2 | 2 | 2 | Name field → type “Study phone” → Enter | Name field → type “Study desktop” → Enter |
| timelines | Undo in a timeline | timeline page | 1 | 1 | 1 | Undo | same |
| timelines | Remove a clip from the timeline | timeline page | 1 | 1 +1s | 1 | Remove | same |
| timelines | Export a timeline and download it | timeline page | 2 +2s | 2 +2s | 2 +2s | [scroll] → Export → [scroll] → Download | same |
| timelines | Timeline History: open an earlier version | timeline page | 3 | 3 | 3 | History → a version row → Open | same |
| timelines | Timeline History: name a version | timeline page | 4 | 4 | 4 | History → a version row → Name… → type “Cut 1” (field focused by itself) → Save | same |
| timelines | Timeline History: delete later versions | timeline page | 4 | 4 | 4 | History → an older version row → Delete later versions… → Delete N versions (confirm) | same |
| timelines | Delete a timeline | timeline page | 2 +1s | 2 +1s | 2 +1s | [scroll] → Delete this timeline → OK in the system confirm | same |
| history/looks | Delete a preset | editor | 3 +1s | 3 +1s | 3 +2s | [scroll] → History (tool strip) → Delete → Delete? (second tap) | [scroll] → History fold → [scroll] → Delete → Delete? (second tap) |
| navigation | Paste a copied look onto two photos at once | Photos page (a look copied) | 4 | – | 4 | Select → first photo → second photo → Paste look | same |


**From code** (not reachable on this server: no Immich sign-in configured, no intake folder, no ViTMatte, no phone to
lay overlays):

| Area | Task | Start | Clicks (all layouts) | Path |
|---|---|---|---|---|
| masks | Refine edges | editor | 4 (+1 on the 3 above) | Masks → ML-assisted masks → (wait) → Refine edges; then add Subject |
| settings | Refine edges with the first step | Settings | 1 | "With the first" chip in Models |
| settings | Send phone videos to Immich | Settings | 1 | checkbox in Devices |
| navigation | Import a photo (intake) | Photos page | 1 + the system picker (1–2) | Import a photo → choose the file in the picker; it opens in the editor |
| navigation | Remove an imported photo from the editing folder | Photos page | 3 | More info → Remove → Remove? (second tap, intended) |
| navigation | Sign in with an Immich API key | sign-in page | 2 | key field (paste) → Sign in |
| navigation | Open a photo from an Immich link | Photos page | 2 | link field (paste) → Open |
| export | Export into Immich instead of a download | editor | 3 | Export → "Save to" destination → Export |
| timelines | See overlays | timeline page | 0 | the Overlays section lists them under the viewer (laid on the phone; nothing to tap) |


### Actions that take 2 clicks or more

Priority: **high** means frequent and fixable; **medium** means worth doing; **low** means rare, or the step is
intended (a confirmation on a destructive action, per docs/UI.md: "a second tap on the same button confirms it"; "a
system confirmation is used only where much is lost").

#### Editor

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Switch to the next or previous photo | Back → Photos zone → thumbnail | 3 / 3 / 3 | Add previous/next: a swipe on the photo on a phone, ← → or [ ] on a desktop, through the folder or Recent the photo was opened from. That's 1 action. Also send Back to `/photos` rather than `/`: with the video module, `/` is the Photos/Videos chooser, so every photo-to-photo trip pays one more tap (`backHref` in `lib/editor/back.ts`). | **high** |
| Open a tool after the group's first (Mixer, Colour grading, LUT, Depth, Retouch) | group in the strip → tab | 2 / 2 / 1 (+1 scroll) | On the phone, a group always opens on its first tool (`ToolStrip.svelte`: `g.tools[0]` unless the group is the open one). So going Colour → Light → Colour lands on White balance again, and Mixer is 2 taps every time. Remember the last tool per group: 1 tap. | **high** |
| Open a tool in a closed desktop group (Effects, Detail) | group fold → tool fold | – / – / 2 (+1 scroll) | Two nested disclosures. Opening a group could open its first (or last-used) tool too. Or the subtitle under each group name ("Black & white and film, Depth") could link to each tool, opening group and tool in 1 click. | medium |
| Black and white | Effects → (fold) → Black & white | 2 / 2 / 3 (+1 scroll) | Follows from the two above. | medium |
| Crop to a proportion | Crop → Proportions → 1:1 | 3 / 3 / 3 | On a desktop the ratios fit on one row: show them without the Proportions disclosure (2). On a phone, keep. | medium |
| Focus peaking | View → Focus peaking | 2 / 2 / 1 | On the phone it sits in the View sheet. Peaking is checked on most photos, so give it its own button in the on-photo column, as the loupe has (1). | medium |
| Split view | View → Split | 2 / 2 / 1 | Press and hold already compares in 1, so keep. | low |
| Output space | View → P3 | 2 / 2 / 1 | Set once in Settings (1); keep. | low |
| Match the camera | View → Match the camera | 2 / 2 / 1 | Rare; keep. | low |
| Type an exact value | value → type → Enter | 2 / 2 / 2 | Inherent. | low |
| Straighten / rotate 90° | Crop → slider or ⟳ Right | 2 / 2 / 2 | Inherent (open the tool, then act). R opens Crop on a desktop. | low |
| Tone rendering | Rendering → drag the pad | 2 / 2 / 2 | Inherent. | low |
| Keyboard shortcuts | scroll to the panel's end → Keyboard shortcuts | – / – / 1 (+1 scroll) | `?` works. Fine. | low |
| Hide the editing tools (desktop) | Hide the editing tools | – / – / 1 (+1 scroll) | The button is pushed past the screen's edge: see A1. `H` works. | (bug A1) |

#### History and looks

Every History task starts by reaching History. On the phone it is the last entry of the tool strip, which has to be
scrolled sideways first. On a desktop it is the last fold of the panel, under all the others. Then the versions sit
under Look, Presets, Snapshots and Virtual copies. In the 30 % sheet on a phone they start below the fold. Choosing a version opens its actions at the top of the list, above the tree, so after
scrolling down to the row you scroll back up to act on it.

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Open an earlier version | History → row → Open | 3 (+3 s) / 3 (+2 s) / 3 (+2 s) | Put the version's actions beside its row, as the phone app's ⋯ menu does (UI.md "Open 1"). A double tap on a row could open it (2). Putting the version tree before Look and Presets, or folding those, removes a scroll. | medium |
| Name a version | History → row → Name → (type) → Enter | 4 (+2 s) / 4 / 4 | The field opens with the current name and the cursor at its end, so typing appends: a snapshot here became "Snapshot 6WarmWarm". Select the text on focus. | medium |
| Delete later versions | History → row → Delete later versions → Delete N versions | 4 (+4 s) / 4 (+3 s) / 4 (+3 s) | The confirming step is intended (UI.md: "later versions" are a case for a full confirmation). The scrolls aren't: the confirmation opens at the list's top, away from the row. | low (intended); the scrolls medium |
| Copy the look | History → Copy… → Copy these | 3 (+2 s) / 3 / 3 | The section chooser opens every time. Let "Copy" copy the sections last chosen (it already remembers them, `lastSections()`), with a "…" beside it to change them: 2. | medium |
| Paste a look | History → Paste | 2 / 2 / 2 on a first visit | Paste is in the History panel only. Put Paste beside Undo in the top bar while a look is copied, and ⌘V on a desktop: 1. | medium |
| Take a snapshot | History → Take snapshot → Keep | 3 (+2 s) / 3 / 3 | The name is prefilled ("Snapshot N"). Take it on the first tap and offer Rename after: 2. | medium |
| Make a virtual copy | History → New virtual copy → Make it | 3 / 3 / 3 | Same: the name is prefilled ("Copy N"), so make it on the first tap (2). Rare; it reloads the page. | low |
| Save a preset | History → Save as preset… → name field → Save preset | 4 / 4 / 4 | Focus the name field when it opens (−1), as the version name does. Rare. | low |
| Apply a preset | History → preset name | 2 / 2 / 2 | Fine. | low |
| Delete a preset | History → Delete → Delete? | 3 / 3 / 3 | The second tap is intended (UI.md, Removing). | low (intended) |
| Set a snapshot side by side | History → Side by side | 2 / 2 / 2 | Fine. | low |
| Back to original | History → Back to original | 2 (+2 s) / 2 / 2 | Fine (it is undoable). | low |
| Paste a look onto several photos | Select → photo → photo → Paste look | 4 / – / 4 | Inherent. | low |

#### Export

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Export with the defaults and keep the file | Export → Export → (wait) → Save to this device | 3 / 3 / 3 | On a desktop, download as soon as the render is done (2). On iOS, "Save to this device" has to come from a tap to open the share sheet, so 3 there is intended. A one-tap "Export again with these settings" could sit in the top bar after a first export. | **high** |
| Export as TIFF at a chosen size | Export → TIFF → size → Export → Save | 5 / 5 / 5 | One tap per choice. Not checked here whether the choices are kept for the next export: if they are, a repeat costs 3. | medium |

#### Masks

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| ML-assisted Subject mask | Masks → ML-assisted masks → (wait) → Subject | 3 (+1 s) / 3 / 3 (+2 s) | The models run on request, a deliberate choice (`masks-on-request`). Show Subject, Sky and the rest as buttons from the start, and run the models when one is tapped, adding it when ready: 2. With "Refine edges" as a second step it is 4 (from code). | medium |
| Brush mask, then paint | Masks → Brush → paint | 3 / 3 / 3 | Inherent. | low |
| Erase | Erase → erase | 2 / 2 / 2 | Inherent. Masks still has an Off/Paint/Erase picker (UI.md lists this as Open). | low |
| Linear gradient | Masks → Linear gradient | 2 / 2 / 2 | Inherent. | low |

#### Settings and devices

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Footage allowance | field → (type) → Save | 2 (+1 s) / 2 / 2 | Enter submits the form already. Fine. | low |
| Remove a device | Remove → OK in the system confirm | 2 / 2 / 2 | Intended (UI.md: a paired device gets a system confirmation on the web). | low (intended) |
| Open Settings from the editor | Back → Settings | 2 / 2 / 2 | Rare; fine. | low |
| Settings on a phone | – | – | The page is wider than the phone: see A2. | (bug A2) |

#### Videos

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Open a clip by its folder | films → day → clip | 3 (+3 s) / 3 (+3 s) / 3 (+2 s) | Folders are browsed from the top on every visit. Reopen the last folder (1). The Clips section sits under Takes and Timelines, so a phone always scrolls to it. | medium |
| Filter by a tag / search | All clips → chip, or All clips → search field | 2 / 2 / 2 | Remember the tab last used. | low |
| Apply a preset to a clip | Choose a preset… (menu) → Apply preset | 3 / 3 / 3 | Apply on choosing, without the button (2). Same in the Photos selection bar. | low |
| Paste a look onto a clip | Paste look | 1 / 1 / 1 | 1 tap, but on a clip with no grade yet it does nothing: see A3. | (bug A3) |
| Set a clip's in point | playhead → Set in | 2 / 2 / 2 | Inherent. | low |
| Render with a codec, then download | codec → Render → Download | 3 / 3 / 3 | The codec is optional (2 without it). Fine. | low |

#### Takes

All three (Develop, Develop at half size, Develop again) take 1 tap. "Develop again" replaces the developed film with
no confirmation. It can be made again, so that is probably right, but it is the owner's call.

#### Timelines

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Add a clip | Add a clip → folder → subfolder → clip | 4 / 4 (+2 s) / 4 | The most frequent timeline action, and the sheet browses from the top each time. Open it at the last folder used, or on the clips just added: 2. | **high** |
| Move a clip several places | Later × N | N | One place per tap. Drag to reorder in the storyline (1 gesture). | medium |
| Undo after reopening the page | – | – | Undo is disabled on every visit: the stack lives in the page, so after a reload the last change can only be reverted through History (3 taps). Seed undo from the server's versions. | medium |
| Set in / Split | playhead → Set in / Split | 2 / 2 / 2 | Inherent. The playhead is the selected clip's own, so another clip takes 1 more tap. | low |
| Frame / frame rate | menu (open + choose) | 2 / 2 / 2 | Rare; fine. | low |
| Rename | name field → (type) → Enter | 2 / 2 / 2 | Fine. | low |
| Export, then download | Export → Download | 2 / 2 / 2 | Fine. | low |
| History: open / name / delete later versions | History → row → Open (3); → Name… → Save (4); → Delete later versions… → Delete N (4) | 3 / 4 / 4 | Same tree as the photo's. The delete confirmation is intended. Name opens with the old name, as for photos. | low |
| Delete the timeline | Delete this timeline → OK | 2 / 2 / 2 | Intended (UI.md: "a whole timeline" gets a system confirmation). | low (intended) |
| Remove a clip | Remove | 1 | No confirmation, but Undo brings it back: consistent. | – |

#### Navigation

| Task | Path | Phone / side / desktop | Suggestion | Priority |
|---|---|---|---|---|
| Open a photo by its folder | Photos → library tile → 2025 → phone → file | 5 (+2 s) / 5 / 5 | With one root folder, open it at once, as the clip browser does (`ClipBrowser.svelte` opens a lone folder): 4. Reopening the last folder: 2. | medium |
| Open a recent photo | Photos → thumbnail | 2 / 2 / 2 | The Photos/Videos chooser costs a tap before every photo. Recent photos (and clips) on the chooser page itself would make it 1. | medium |
| A term's whole glossary entry | ⓘ → The whole entry | 2 / 2 / 2 | Intended: the one-line definition comes first. | low (intended) |


### Defects found along the way

- **A1, high. The desktop panel's header is wider than the panel for an iPhone photo, at every desktop width.** The
  camera line ("Apple iPhone 17 Pro · ISO 125 · 1/121 · f/2.7988281") has `truncate`, but it sits in a CSS grid whose
  column sizes to its content (`header class="grid …"` in `surfaces/desktop/SidePanel.svelte`), so the header grows
  to 344–398 px inside the 320 px panel.
  - *Measured at 1440:* Export spans 1400–1472 px for `IMG_3129.dng` (cut by the screen's edge), and 1446–1518 px for
    `IMG_3058.dng` (wholly off screen).
  - *The same at 2560.* The panel-hide button is always past the edge.
  - *Clicking a fold low in the panel scrolls the whole editor sideways* by about 32 px to bring the header in: the photo shifts left.
  - *Nikon photos* (shorter line) fit.
  - *Fix:* `grid-cols-[minmax(0,1fr)]` on that header, or `min-w-0` on its rows.
- **A1b, low. The aperture isn't rounded:** "f/2.7988281" in that camera line (`IMG_3058.dng`).
- **A2, high (phone). Settings is wider than the phone. Fixed on 2026-12-17** (reported by the owner the same day: an add-on's licence now wraps, its hyphens unbroken). An add-on model's card ("Depth Anything 3 Metric-Large",
  "ViTMatte") keeps its licence and state on one line (`whitespace-nowrap` on a long licence string in
  `ModelsSettings.svelte`). The page lays out 677 px wide and the phone shows it zoomed out: in the emulation, taps on
  Settings' Devices controls missed and had to be scripted. 
- **A3, high. "Paste look" on a clip with no grade yet does nothing.** It throws "Failed to execute 'structuredClone'
  on 'Window': #<Object> could not be cloned" from `base()` in `routes/videos/[key]/+page.svelte`, which calls
  `structuredClone(defaults)` on the ColorPacker's default edit. Reproduced: copy a look, open an ungraded clip, tap
  Paste look, and the Grade line still reads "As it came". "Apply preset" goes through the same `base()`; not
  separately confirmed.
- **A4, medium. Renaming a version appends to the old name** (the field isn't selected on focus): photo History and
  the timeline's Name… alike.
- **A5, low. On the phone, the "Press and hold the photo…" hint is drawn under the histogram** at the photo's top
  right (seen in the masks screenshot run).
- **A6, low. Opening a fold low in the desktop panel doesn't bring it into view.** Its content opens below the panel's
  bottom edge (History, Masks), so every such task carries a scroll.


### Wide screens (1920 × 1080 and 2560 × 1440)

, at device scale 2, with thumbnails blurred. The editor shows the
landscape `IMG_3129.dng`.

- **Clicks:** identical to 1440 × 900 in all 102 tasks run at those sizes (every task in the table but the multi-photo paste). Only scrolls changed: the taller screens needed none for the
  Clips folders, the timeline's Frame and rate, Steady, Grade this frame, Mixer and the other tool folds that sit just
  below 900 px. Nothing appears or breaks only at these widths. A1 (the panel header) is the same at every desktop
  width.
- **Narrow columns, large empty areas.** Every page but the editor is a fixed column centred in the window:
  - Home, Photos, Videos, a clip, a timeline: 768 px (`max-w-3xl`).
  - Glossary: 672 px. Settings: 576 px.
  - At 2560 that is 30 % of the width, with 896 px empty on each side; at 1920, 40 %.
  - **The players stay small.** A 4K timeline is previewed 736 × 414 px on a 2560 × 1440 screen, and a clip's player
    is the same width. On a wide screen the viewer could take the width, with the storyline and the tools beside it
    rather than under it.
- **Lines over 80 characters** (measured: text width over the font's average character width):
  - a clip page, 128 ("Less keeps more of the picture…", the Steady hint);
  - the Videos page, 124 (the scan line and the takes' blurb);
  - the timeline, 109 ("Each clip is fitted into the frame…");
  - Photos, 105 (the intro);
  - Settings, 105 (the add-on cards);
  - the glossary list, 85–93 on 52 entries.

  They come from 12 px text in a 736 px column, so they are the same at 1440. A `max-w-prose` (about 65 ch) on these
  paragraphs, or the 14 px size, brings them under 80.
- **The editor uses the photo's room well, the panel's poorly.** The photo fills its area: 1600 × 1080 at 1920, and
  2240 × 1440 at 2560, fitted by height. The panel stays at 320 px with 12 px text: 17 % of the width at 1920, 12.5 %
  at 2560. It can be dragged to 720 px, but nothing says so beyond a hover title. On a wide screen it could start
  wider, or the text could scale with it.
- **Controls far from what they act on.**
  - At 2560 the panel is at the right edge, so a slider is about 1,100 px from the middle of the photo it changes.
    That is the design (one panel); with Settings → Hand it can be on the left.
  - The ⓘ definition opens centred on the screen: at 2560, 448 × 160 px at x 1056–1504, about 900 px from the ⓘ that
    opened it (x ≈ 2340). Near its ⓘ, or in the panel, would read better.
  - The Export sheet (448 × 416) also opens mid-screen, over the photo, far from the Export button. It is modal, so
    that matters less.
- **Sheets:** Export, ⓘ and the timeline's History (448 px), and Add a clip (672 px, three clip tiles across), keep
  phone-like sizes on a 2560 screen. Add a clip would show more clips per row if it were wider at large widths.

## Text: explanations over 15 words, or already in the glossary

**Method.** Every text a person can see was pulled from the web app's components (`web/src/**/*.svelte` markup, and
the sentences in their scripts): 762 texts. 162 run over 15 words; 55 of those turned out to be code, not text, and 2 more are on the
glossary and debug pages, left out, which leaves **105 texts over 15 words** . Each was read, sorted, and given a replacement of 15 words or fewer, or an ⓘ to the glossary entry
that already says it. Where a text joins several states (`{#if}` branches), each state was judged on its own.

**Rule used.** A text explaining *what a control does* repeats the glossary when an entry covers it: it should be one
line, or nothing, beside an ⓘ. A text saying *what to do* (an instruction), *why something is refused* (a state)
or *what is about to be lost* (a confirmation) stays, in 15 words or fewer. "G" names the glossary entry.

### Already in the glossary: replace with an ⓘ (and a short line where one is still needed)

| Where | Words | Glossary | Now (start) | Proposed |
|---|---|---|---|---|
| Home, `Photos.svelte:59` | 28 | `xmp-sidecar` | "Develop your photos: open one from a folder…" | "Open a photo from a folder to edit it." ⓘ |
| Settings, output space `settings/+page.svelte:61` | 41 | `colour-space` | "The viewport, the loupe and new exports all use this…" | "Used by the viewport, the loupe and new exports." ⓘ |
| Export sheet, widest space `ExportSheet.svelte:181` | 35 | `colour-space` | "The widest of the three, for further editing or print…" | "Widest: for print or further editing. Best in a 16-bit TIFF." ⓘ |
| Tone rendering pad `tools/rendering/Panel.svelte:38` | 57 | `tone-rendering` | "Drag the marker. Right: the curves act on…" | "New photos start at X 50, Y 25." ⓘ (developed file: "A JPEG or HEIC keeps its tones; the pad acts on RAWs.") |
| Retouch intro `RetouchSection.svelte:76` | 33 | `retouch` | "Removes small things from the photo — dust…" | "Removes dust, blemishes or red eye. Choose a tool, then tap the spot." |
| Retouch heal `RetouchSection.svelte:77` | 20 | `retouch` | "…covers the spot with texture from nearby…" | (none) ⓘ |
| Retouch heal/clone `RetouchSection.svelte:82` | 70 | `retouch` | "Tap the thing to remove. A solid circle marks it…" | "Tap what to remove. The dashed circle shows where the patch comes from." |
| B&W filters `MonoSection.svelte:117` | 34 | `black-and-white` | "A filter on the lens lets its own colour through…" | "Yellow to red darken skies; green lightens foliage." ⓘ |
| B&W from white balance `MonoSection.svelte:124` | 39 | `spectral-sensitivity`, `white-balance` | "Film has no white balance: under a tungsten bulb…" | "Film has no white balance: this uses the light your white balance names." |
| B&W film type `MonoSection.svelte:125` | 25 | `spectral-sensitivity` | "Each colour's spectrum is estimated from the photo…" | (none) ⓘ |
| B&W film types (choices) `MonoSection.svelte:34–37` | 19–29 | `spectral-sensitivity` | "Classic black-and-white film, as a class…" | "Sees every colour, reds a little dark." / "Sees further into red: skin lighter." / "Blue only: warm colours go black." |
| Grain `MonoSection.svelte:134` | 40 | `grain` | "Size is a grain on a 35 mm negative…" | "Zoom in to see grain as exported; the preview softens it." ⓘ |
| Colour grain `LayeredGrain.svelte:23` | 30 | `grain` | "Colour film has three emulsions…" | "Dye layers: each colour gets its own grain, as on film." ⓘ |
| Lens profile `LensSection.svelte:54` | 19 | `lens-distortion` | "This lens is designed to be corrected in software…" | "This lens needs software correction; without it, the frame is distorted." |
| Defringe `LensSection.svelte:79` | 29 | `chromatic-aberration` | "Takes the colour out of purple and green fringes…" | "Removes purple and green fringes on contrasty edges, not purple or green things." ⓘ |
| Crop `CropSection.svelte:90` | 23 | `crop`, `keystone` | "Drag the frame's corners and edges to crop…" | "Drag corners or edges to crop, inside to move." |
| Linear gradient `MasksPanel.svelte:139` | 29 | `masks` | "Full effect at the larger handle, none at the smaller…" | "Full effect at the larger handle, none at the smaller. Drag the ends or line." |
| Colour range `MasksPanel.svelte:162` | 27 | `hue-chroma-luminance` | "Hue and saturation as the eye sees them (OKLab)…" | "Starts on skin tones. Show the mask to see what it picks." ⓘ |
| Depth band `LayerControls.svelte:56` | 18 | `depth-effects` | "0 is the farthest part of the photo, 100 the nearest…" | "0 farthest, 100 nearest. Show the mask to see the band." |
| Depth intro `DepthSection.svelte:41` | 22 | `depth-effects` | "Lens blur and haze by distance need to know…" | "Lens blur and haze need a depth map; the models make it." |
| Focus distance `DepthSection.svelte:63` | 25 | `depth-effects` | "Focus distance runs from the farthest part…" | "Focus: 0 farthest, 100 nearest." ⓘ |
| LUT space `LutControls.svelte:77` | 24 | `lut` | "A LUT applies after everything else…" | "Pick the space the LUT was built in; the file doesn't say." ⓘ |
| Push/pull `StockControls.svelte:128` | 24 | `developer`, `characteristic-curve` | "Longer development (N+) gives the negative…" | "N+: more contrast and grain. N−: less, for contrasty scenes." ⓘ |
| Developers (choices) `StockControls.svelte:21` | 16 | `developer` | "A pyro developer: highlights held…" | "Highlights held, grain hidden, edges sharper." |
| Processes (choices) `StockControls.svelte:87–88` | 23–28 | `alternative-processes` | "Prussian blue on cotton paper…" | "Prussian blue on cotton paper." / "Warm grey on black. Pair with Blue-sensitive film." |
| Film without a stock `FilmRendering.svelte:120`, `StockControls.svelte:110` | 18–36 | `characteristic-curve` | "Without a stock, film's way with light…" | "Film's response in general. Import a stock for one film." ⓘ |
| Slide film `FilmRendering.svelte:114` | 40 | `characteristic-curve` | "…each layer's spectral sensitivity and characteristic curve…" | "From X's datasheet, as a slide on a light table: darker than neutral." |
| Film's effects `FilmRendering.svelte:142` | 66 | `tone-curve`, `interlayer-effects`, `halation` | "Each colour gets its own tone curve…" | (none) ⓘ on each control |
| Film white balance `FilmRendering.svelte:136` | 36 | `white-balance` | "Colour film is not white balanced…" | "Colour film isn't white balanced; set Blacks and Whites as for a scanned slide." |
| ML masks `masks/Notice.svelte:38` | 23 | `masks`, `mask-models` | "Finds the subject, skin, hair, clothes, sky and depth…" | "Finds subject, skin, hair, clothes, sky and depth with the server's models." |

### Needed, but over 15 words: shorten

**Settings and devices**

| Where | Words | Proposed |
|---|---|---|
| Clipping warnings `settings:85` | 32 | "Red marks lost highlights, blue lost shadows. Toggle them per photo on the histogram." |
| Hand `settings:106` | 65 | "Puts the tools, and the strip that scrolls them, on your thumb's side." |
| Models intro `ModelsSettings:65` | 27 | "Models run on this server's GPU; nothing is sent elsewhere." |
| Refine edges `ModelsSettings:72` | 38 | "ViTMatte redraws soft edges, hair and fur: with every mask, or on request." |
| Stronger models `ModelsSettings:80` | 36 | "Downloaded from their publisher and built on this server, once, when you ask." |
| Devices intro `Devices:93` | 73 | "Your iPhone can ask this server for masks and full-size exports, and open its library." |
| Footage in Immich `FootageInImmich:51` | 62 | "Phone imports and developed films go to Immich; mosaics and sidecars stay here." |
| Footage allowance hint `FootageSpace:103` | 30 | "0: no limit but the disk's. A take past it is refused before sending." |
| Footage room, full `FootageSpace:74` | 25 | "Phone footage: 120 of 500 GB used · 380 GB left. Full: new takes refused." |
| Immich sign-in `SignIn:30` | 22 | "Paste an Immich API key. It's kept encrypted on the server, not in this browser." |
| Shortcut setup `ShortcutSetup:26–64` | 23–38 each | Intro: "Share a photo from Immich to open it here. Set up once: about five minutes." Steps as numbered lines of 15 words or fewer. |

**Editor states and confirmations**

| Where | Words | Proposed |
|---|---|---|
| No WebGPU `Notices:16` | 37 | "No WebGPU here: the server renders, updating when you release a slider." |
| Saved elsewhere, local changes `Notices:27` | 24 | "Saved elsewhere meanwhile. Keep your changes (theirs stay in History), or discard them?" |
| Sidecar of another file `Notices:41` | 32 | "This sidecar belonged to another file. Its edit is shown; saving keeps it for this one." |
| No GPU on the server `PhotoView:191` | 22 | "No GPU on the server: the same result, but slower to open and export." |
| Something missing `IncompleteEdit:36` | 29 | "Made with something this server lacks. Load it, or edit without it." |
| Take the missing out `IncompleteEdit:54` | 22 | "Removes the missing parts as a new version; the old one stays in History." |
| Delete later versions `HistoryPanel:120` | up to 39 | "Deletes N later versions on every branch[, with copies X and snapshots Y]. Can't be undone." |
| LUT missing `LutControls:70` | 21 | "“X” isn't on this server: upload it, or edit without it." |
| Another LUT `LutLoader:22` | 18 | "That's another LUT (“X”), now kept with your LUTs; this edit uses “Y”." |
| Stock missing `StockControls:102`, `FilmRendering:112` | 27 | "“X” isn't on this server: import its file, or edit without it." |
| Standards missing `FilmRendering:110` | 42 | "“X” needs two standards files this server lacks: edit without it meanwhile." |
| Film on a developed file `FilmRendering:99` | 18 | "Film rendering acts on RAW files; this one is developed." |
| Mask edge `MasksPanel:133` | 21 | "Width: how far. Feather: how soft. Shift: inward or outward." |
| Radial `MasksPanel:142` | 27 | "Full effect inside, none at the outline. Invert puts it outside." |
| Uniformity `MasksPanel:161` | 22 | "Evens out blotches and redness in the range, keeping lightness." |
| Mask detail `MasksPanel:207` | 19 | "Adds to Detail where the mask is; see it in the 1:1 loupe." |
| Finding masks `masks/Notice:41`, `DepthSection:44` | 27–29 | "Finding the masks… The first run on a new server takes a few minutes." |
| Refine running `masks/Notice:62` | 16 | "Redrawing soft edges: hair and fur. A few seconds." |
| No depth model `DepthSection:46` | 24 | "No depth model on this server. Settings → Models adds one." |
| Haze `DepthSection:67` | 18 | "Haze grows with distance; below 0 removes it." |
| Red eye `RetouchSection:79` | 37 | "Tap the middle of each red pupil." |
| Move a spot `RetouchSection:83` | 25 | "Drag either circle to adjust. Tap the tool again when done." |
| Spot size `RetouchSection:85` | 24 | "Size and opacity set the next or selected spot; × removes one." |

**Intake, picks, Immich**

| Where | Words | Proposed |
|---|---|---|
| Removing `Intake:222` | 25 | "Removing deletes the original and its edits here; your exports aren't touched." |
| Folder full, nothing exported `Intake:169`, `pick:117` | 39–42 | "Full, and nothing is exported yet. Export or remove a photo first." |
| Oldest exported goes `Intake:161` | 25 | "Removes the oldest exported original and its edits; the export stays." |
| No library `pick:113` | 24 | "This server has nowhere to put new photos: only photos already here open." |
| Stocks help page `StocksHelp` | 16–60 | A help page may run longer, but as numbered steps of 15 words or fewer. |

**Videos**

| Where | Words | Proposed |
|---|---|---|
| Takes hint `videos:117` | 30 | "Each take's mosaic develops into an HDR film, graded like any clip." |
| No timelines `videos:184` | 18 | "No timelines yet: cut clips together into one movie." |
| Not scanned `videos:198` | 33 | "Folders' films are read as you open them. Scan to filter every film." |
| Films only `Zones:30` | 21 | "No photo folder on this server. Run ./install again to add one." |
| Videos intro `Zones:10` | 22 | "Trim, grade and render your films as HDR movies. The originals stay untouched." |
| Overlays `timeline:699` | 32 | "Videos, pictures and titles laid on the phone; higher lanes draw on top." |
| Separated sound `timeline:766` | 30 | "Sound separated on the phone. The export mixes it in; this preview doesn't." |
| Frame and rate `timeline:814` | 21 | "Clips fit the frame with black around; rates conform by timestamp." |
| Stale save `timeline:172` | 25 | "Changed elsewhere from an old version: showing the latest. Your last change wasn't kept." |
| Clash `timeline:186` | 18 | "Also changed elsewhere (X): your version is current; theirs is in History." |
| Steady `videos/[key]:329` | 20 | "Steady measures the shake on the server, from the phone's motion or the picture." |
| Steady amount `videos/[key]:336` | 25 | "Less keeps more picture and follows the camera; more holds it stiller." |
| Grade `videos/[key]:371` | 16–20 | "Every frame gets this grade, as an exported photo gets its edit." |

**The video pages have no ⓘ at all.** HDR and HLG, takes and mosaics, timelines, overlays, steadying and separated
sound are explained in place because the glossary has no video entries. Adding those entries would let the video
pages lose most of their explanations, the way the editor's tools can.
