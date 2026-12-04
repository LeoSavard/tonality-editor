# Usability review (2026-11-16)

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

Can a lay person — someone who has never used a RAW editor — open a photo, make it look better, keep the result and
find it again, without help? Measured with a crawler and read against established practice; nothing in this
document changes colour or tone, which stay the owner's to judge by eye.

## How it was looked at

- **The crawler** (`web/scripts/crawl.mjs`, new): every page reachable from `/`, at 1440 and 390 px; eight photos
  of seven kinds (NEF, ARW, RAF, DNG, CR2 that LibRaw refuses, HEIC, JPEG) opened through the file browser's own
  API; in each, every section opened, every slider moved by keyboard, every choice tried, undo and redo in bursts,
  the next photo opened before the last one settled; then four browsers at once for two minutes. On every screen:
  accessible names, target sizes, contrast, text size, keyboard reach and visible focus, sideways scrolling, jargon
  and long help. Run on the full build over copies (`testdata/cache/library/crawl/`); reports in
  `testdata/cache/crawl/run{1,2}/` (`report.md`, `report.json`, screenshots).
- **The yardsticks:** Nielsen's ten usability heuristics; WCAG 2.2 AA (1.4.3 contrast 4.5:1, 2.5.8 targets at
  least 24 px, 2.4.7 visible focus, 4.1.2 names); Apple's Human Interface Guidelines and Material for touch (44 pt,
  48 dp targets) and text size; what people already know from Lightroom, Snapseed and Apple Photos (basic
  adjustments first, the rest a tap away, automatic saving).

## Robustness and speed: good, one bug fixed

- **No page error, no console error, no 5xx** across both runs: about 1,100 API requests, 128 photo opens, every
  section, every slider at its ends.
- **Fixed in this round: `GET /api/stocks` took 1.2 s and held up every other request.** The list re-checked each
  stored stock file, fitting its curves, on the async runtime: under load, settings, presets and LUTs answered in
  1.2 s at the median. Now it only reads the files (checked when imported) and does so off the runtime: 1 ms, and
  under the same load the four browsers opened 64 photos in two minutes instead of 16; every small endpoint's p95
  is under 12 ms.
- **Opening a photo:** controls in 0.25–0.5 s; the first picture in 1.3–1.7 s for a RAW, 2.3–2.7 s for a JPEG or
  HEIC (desktop, RTX A4000). Under load the proxy's p95 is 1.4 s. Nothing says "loading" meanwhile.
- **A file Tonalité can't read** (`File152.cr2`) answers 422 with LibRaw's own words, "Unsupported file format or
  not RAW file", which the folder browser shows as they are.

## Findings, most blocking first

Each says what was seen, why it matters, and a proposal. **P1** stops or misleads a lay person; **P2** fails an
accessibility rule or slows everyone; **P3** is polish.

### P1 — Is my edit kept? The save model is unclear

- **Seen:** the top bar has **Save**, which turns into a greyed **Saved**. Until Save, an edit lives only as a
  draft in this browser (it survives a reload, not another device). Leaving the photo with unsaved changes says
  nothing. "Saved" looks like a disabled button, not a status.
- **Why:** every app a lay person knows saves on its own (Lightroom, Photos, Snapseed). Visibility of system status
  and error prevention (heuristics 1 and 5).
- **Proposal (owner's call):** either save to the sidecar automatically a moment after the last change — History
  and undo are already the safety net — or keep Save and show a plain "Not saved yet" status, with a prompt when
  leaving a photo that has unsaved changes. Show "Saved" as text, not as a button.

### P1 — The read-only notice gives the wrong advice

- **Seen (step E, the owner's install):** on a library mounted read-only, an edit shows "Tonalité can't write in
  this photo's folder, so edits here can't be saved. Give the account Tonalité runs as write access to it." while
  Save stays offered. With a read-only mount no permission change helps, and Save cannot work.
- **Proposal:** tell the two causes apart on the server (a read-only file system against a permission refusal) and
  say which; disable Save with the reason; say the edit is kept on this device as a draft.

### P1 — Too much at once

- **Seen:** with its sections open the desktop panel holds about **200 controls and 700 words** (crawler, every
  RAW). Fifteen sections in five groups. Help is inline, in paragraphs of up to 66 words (colour film's), and a
  selected film type or developer unfolds its own description beneath it.
- **Why:** recognition over recall and minimalist design (heuristics 6 and 8); a newcomer needs four or five
  controls to improve most photos.
- **Proposal:** progressive disclosure, as the editors people know do it: a **Basic** view first — Light
  (Exposure, Contrast, Highlights, Shadows), White balance (Temperature, Tint), Crop — and every other section
  behind "More adjustments"; inside a section, the usual controls shown and the specialist ones under "More";
  explanations reduced to one line, the rest behind an ⓘ.

### P1 — Words a lay person doesn't know

- **Seen on the editor:** γ, µm, interlayer effects, halation, acutance, orthochromatic, panchromatic, LUT, EV,
  sRGB / P3, luminance, chroma, datasheet; "docs/STOCKS.md" (a file in the repository) in the colour film and
  stock help; LibRaw's error text; "XMP sidecar" on the home page; "API" in Settings.
- **Proposal:** name controls by what they do ("Film contrast" not "γ"; "Glow around highlights" for halation;
  "Colour profile" for LUT; "Red-blind (orthochromatic)" with the technical term second); keep units out of labels
  where a word will do ("Grain size: fine – coarse"); never show a repository path; turn server errors into
  sentences ("This camera's RAW format isn't supported yet").

### P1 — On a phone, the photo is covered

- **Seen at 390 px:** seven toggles (Histogram, Focus, Loupe, Proof, Split, Camera, sRGB) stacked down the right of
  the photo; the file name truncated to "_D5N3075.…"; every one of the 22 controls under 44 px.
- **Proposal:** one "View" button over the photo opening those toggles as a sheet; the file name on its own line;
  44 px targets throughout (Apple HIG).

### P2 — Targets and text too small (WCAG 2.5.8, HIG)

- **Seen:** 47–63 controls under 24 × 24 px on the desktop editor (Focus peaking, Loupe, Proof, Split, Camera,
  Probe, Copy, the Measure toggle at 17 px tall); on the home page Settings (20 px) and the folder chip; Settings'
  two checkboxes (20 px); Help's "← Back". 37–45 runs of 11 px text in the editor (group labels, chips, Measure).
- **Proposal:** 24 px minimum hit area everywhere (padding, not bigger glyphs), 44 px on touch; 12 px minimum text,
  13–14 px for anything read.

### P2 — Contrast (WCAG 1.4.3)

- **Seen:** the description under a selected film type or developer, muted grey on the raised background, is
  **3.48 : 1** (4.5 : 1 needed). The rest of the text passes.
- **Proposal:** a lighter muted colour on raised surfaces, or the description on the panel's own background.

### P2 — Waiting without feedback

- **Seen:** 1.3–2.7 s before a photo appears, longer under load; a Recent thumbnail that hasn't come yet is an
  empty grey box.
- **Proposal:** a spinner or "Opening…" over the canvas; a shimmer on thumbnails being made.

### P3 — Grouping and names

- "Processing" (Depth, Masks, Retouch, Detail, Lens) says nothing to a lay person; "Mixer", "Colour grading" and
  "LUT" sit side by side with no hint of how they differ. A task grouping reads better: **Basic** (Light, White
  balance, Crop), **Colour** (Mixer, Grading, Profile), **Effects** (Black & white and film, grain, Depth),
  **Repair** (Retouch, Lens, Noise and sharpening), **Local** (Masks), **History**.
- The home page's first-run line explains XMP sidecars before saying what the app is for; "Folders" with one chip
  doesn't look like a way in. A first-run state: "Choose a folder to start" with the folders as large tiles.
- Icon-only buttons (back, panel toggle, undo, redo) have names for screen readers and tooltips; the panel toggle's
  icon is the least obvious.

### What already works

- Every control has an accessible name (0 unnamed on every screen), focus is always visible (0 controls without a
  ring), nothing scrolls sideways at 390 px, radios and tabs carry proper roles, and the keyboard reaches the
  controls in order. Undo and redo hold up under bursts. No error under four concurrent users.

## Done in this round

- Black & white and Film are one section (owner's request): a scanned negative's switch at the top, then one
  choice of look — Colour, Colour film, Black & white — each with its controls, and grain for all three.
- `/api/stocks` fixed (above).

## What the crawler doesn't see

It drives the controls by keyboard and by role, so drag gestures (crop handles, the curve, colour wheels, masks)
were exercised only through their keyboard paths; it doesn't sign in (the sign-in smoke does), export, or import;
its "first picture" time is from the canvas's screenshot, which doesn't work for the small phone canvas (blank in
the narrow rows); and a review by measurement is no substitute for watching three people who have never seen the
app try to edit a photo — the cheapest next step if the proposals above are to be chosen between.
