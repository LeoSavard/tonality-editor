# UX plan: phone first (2026-11-17)

The website update that answers [UX-REVIEW.md](UX-REVIEW.md). Each of its findings is judged against standard
design practice, re-weighted for how Sidecar is used — **about 70 % on a phone, 30 % on a computer** — and turned
into ordered, testable steps. Nothing here changes colour or tone; renames, groupings and the save model are
proposals for the owner (section 4).

## 1. What "70 % phone" changes

The review measured the desktop thoroughly and the phone barely: at 390 px the crawler audited only the editor's
first screen (22 controls, no section opened) and could not time the first picture. A phone-first plan therefore
starts by measuring the phone (step 0) and judges every finding by its phone weight first.

The yardsticks, as applied here:

| # | Rule | Source |
|---|---|---|
| R1 | Design at 390 × 844 first; the desktop panel is the enhancement, not the reference. | Mobile-first (Wroblewski); Material 3 window classes |
| R2 | While editing, the photo keeps at least half the screen in portrait and 60 % in landscape. | HIG "Photo editing": content first, controls defer to it |
| R3 | Frequent actions sit in the lower third (thumb zone); rare ones at the top or in a sheet. | Hoober's thumb-zone studies; HIG / Material bottom navigation |
| R4 | Touch targets 44 × 44 pt on a coarse pointer; 24 px minimum (32 preferred) on a fine one. | HIG; Material 48 dp; WCAG 2.2 2.5.8 |
| R5 | No information behind hover alone: every `title` tooltip has a tap equivalent or is redundant. | WCAG 1.4.13; touch has no hover |
| R6 | Text: 12 px floor, 14 px for anything read on a phone, **16 px in any text input** (iOS Safari zooms the page on focus below 16 px). | HIG Dynamic Type; WebKit behaviour |
| R7 | One tool at a time on a phone; progressive disclosure everywhere. | NN/g progressive disclosure; Lightroom mobile, Snapseed |
| R8 | Save automatically; show status as text, never as a disabled button. | HIG "Saving"; Nielsen 1 (status) and 5 (error prevention) |
| R9 | Over 1 s needs a progress cue, under 0.1 s needs none; show something useful at once (progressive image load). | Nielsen's response-time limits |
| R10 | Plain words first, the specialist term second or behind ⓘ; keep the terms the target apps have already taught (Exposure, Highlights, Clarity, Luminance). | Nielsen 2 (match the real world) |

## 2. The findings, judged

| Review finding | Review | Verdict against practice | Phone weight | Plan priority |
|---|---|---|---|---|
| Save model unclear | P1 | **Agree, and cheaper than the review thought**: the editor already saves to the sidecar 4 s after each gesture and when the tab hides (DESIGN.md, "Drafts", "Checkpoints"). The Save button misdescribes what already happens. | High: frees the crowded phone header | **1** |
| Read-only notice wrong | P1 | **Agree** (Nielsen 9: precise cause, constructive fix). The probe (`sidecar_xmp::writable_beside`, `access(W_OK)`) already gets `EROFS` and `EACCES` separately; only the mapping is missing. | Same everywhere | **1** |
| Photo covered on a phone | P1 | **Agree, and the most important for this split**, beyond what the review saw: no landscape layout, and the tool row sits mid-sheet, out of thumb reach (section 3). | Highest | **1** |
| Too much at once | P1 | **Agree with progressive disclosure, not with a global "Basic view" mode.** A mode toggle is a known source of mode errors ("where did my slider go?"), and none of the reference apps have one. Use order + disclosure instead: the basic tools first, specialist controls under "More" inside each section, help as one line + ⓘ. On a phone the sheet already shows one section, so the problem there is density per section and 66-word help paragraphs in a sheet ~400 px tall. | High (density) | **2** |
| Jargon | P1 | **Agree, with limits** (R10): drop units and physics words from labels, but keep the vocabulary Lightroom/Snapseed already taught — "Luminance" in the mixer and "Clarity" stay. "LUT" → **"Profile"** follows Lightroom's own name for the same thing. Server errors become sentences. | Medium | **2** |
| Targets and text too small | P2 | **Agree**; on a phone 44 pt (R4), not 24 px. Sliders already pass (`Slider.svelte`: 44 px track on touch); the failures are chips, toggles, header buttons, `size-9` (36 px) undo/redo, the 28 px sub-tabs. | High | **1** (comes with the phone layout) |
| Contrast 3.48 : 1 | P2 | **Agree.** `--color-muted` #8d8d8d passes on `ground` and (4.56) on `panel` but fails on `raised`. Also: chips over the photo on `bg-ground/80` can't guarantee contrast on a bright photo — make them solid. | Medium (outdoor screens make it worse) | **2** |
| Waiting without feedback | P2 | **Agree, and go further** (R9): show the photo's existing thumbnail (`/api/assets/{key}/thumb`, already made for Recent) scaled up at once under "Opening…", then the proxy. Perceived wait drops on slow mobile links, where it matters most. | High (mobile networks) | **2** |
| Grouping and names | P3 | **Agree with task grouping**; propose aligning with the taxonomy Lightroom mobile users know (Light, Colour, Effects, Detail, Optics) instead of a new "Basic" group: order does what "Basic" would. | Medium (the groups become the phone's tool strip) | **2** |
| First-run home page | P3 | **Agree.** A single 20 px chip as the only way in fails R4 on a phone and doesn't look like a way in. | Medium (first impression) | **3** |
| Icon-only buttons | P3 | **Agree, and promote on phones**: tooltips don't exist on touch (R5), so the panel toggle's meaning is invisible there. Give ambiguous icons a label. | Medium | **2** |

## 3. Found while planning (phone, not in the review)

- **N1 — No landscape layout.** The layout switches at `min-width: 1024px` only (`wide`); a phone on its side
  (844 × 390) keeps the bottom sheet at 48 dvh, so the photo gets ~200 px of height. Practice (Lightroom mobile,
  Photos): in landscape the tools move to a side rail. Proposal: a side panel when the viewport is short and
  landscape (`(orientation: landscape) and (max-height: 500px)`), using the phone's one-tool-at-a-time content.
- **N2 — iOS zoom on the slider's number input.** `Slider.svelte` types values in a `text-xs` field; iOS Safari
  zooms the page to any focused input under 16 px, and the page's own zoom is disabled (`page-zoom.ts`), so the
  user is stranded zoomed in. Fix: 16 px on coarse pointers.
- **N3 — The tool row is in the middle of the sheet** (header → tabs → content), the hardest place to reach
  one-handed. Practice (Lightroom mobile, Snapseed, iOS tab bars): the tool strip sits at the very bottom and the
  section's controls above it.
- **N4 — Measurement blind spots on phones**: the crawler opens no section at 390 px, can't time the first
  picture there, and never runs a coarse pointer (so `pointer-fine:` styles are what it measures). Step 0.
- **N5 — In-app back doesn't save explicitly.** Leaving with the back arrow relies on the 4 s checkpoint timer or
  on the tab hiding; an automatic-save model needs a commit on leave (SvelteKit `beforeNavigate`, keepalive).
- **N6 — The editor is one 2,684-line component** (`routes/edit/[key]/+page.svelte`), with the same chip markup
  written out ~20 times. The phone and desktop chrome must be split out first, or every step below edits the same
  file and the styling drifts again.

## 4. Decisions for the owner

Each is a question with a recommendation; the step that needs it waits for the answer.

1. **Save model (step 2).** *Recommended:* automatic, which is what the code already does. Remove Save; show a
   status line — "Saved", "Saving…", "Changes kept on this device — this folder is read-only", "Couldn't save —
   Retry". Named versions stay with History → Take snapshot. Alternative: keep Save and add "Not saved yet" and a
   prompt when leaving.
2. **Tool order and grouping (step 4).** *Recommended phone strip, left to right:* **Crop · Light** (Light,
   Curve) **· Colour** (White balance, Mixer, Grading, Profile) **· Effects** (Black & white and film, Depth)
   **· Detail** (Noise and sharpening, Retouch) **· Lens · Masks · History**. The same groups as the desktop
   panel's headings. Alternative: the review's Basic / Colour / Effects / Repair / Local / History.
3. **Renames (step 5).** The glossary in step 5; each row to accept or refuse.
4. **The sheet's hold-then-drag handle** (the owner's call, kept). Practice is snap heights (iOS/Material
   detents). *Recommended:* keep hold-then-drag, add a tap on the handle cycling compact → medium → tall.
   Optional.
5. **What the View sheet holds on a phone (step 3).** *Recommended:* Histogram, Focus peaking, Loupe, Compare
   (Split), Camera's rendering, Proof, AF point, and Output colour space (sRGB / P3; also in Export and Settings).

## 5. The update, in order

One commit (or pull request) per step; each step leaves the app shippable. Sizes: S ≈ a day, M ≈ 2–3 days,
L ≈ a week. The gates for every step: `./dev/run npm run check`, the web tests, `editor-smoke.mjs`, and the
crawler at both widths, with no new failures in its audit table.

### Step 0 — Measure the phone (S)

- `web/scripts/crawl.mjs`: at 390 × 844 **and** 844 × 390, emulate touch (`hasTouch`, `isMobile`, coarse
  pointer) so `pointer-coarse` styles are the ones measured; open **every** tool tab on the phone and audit each as
  its own screen; time the first picture from the canvas's first non-empty frame (a `data-ready` attribute set by
  the page) rather than a screenshot; add two measures: **photo area share** while editing (R2) and **text inputs
  under 16 px** (N2).
- Re-run, and keep the result as the baseline in `testdata/cache/crawl/baseline/`.

### Step 1 — Foundation: tokens, small components, the editor split (M)

- `layout.css`: add `--color-muted-raised` (#a8a8a8, 4.9 : 1 on `raised`), size tokens (`--tap: 44px` coarse /
  `32px` fine), and the type scale (12 / 14 / 16).
- `lib/ui/kit/`: `Chip.svelte` (toggle and radio), `IconButton.svelte` (icon + accessible name + optional visible
  label), `Sheet.svelte` (modal bottom sheet on phones, popover on desktop; focus trap, Escape, swipe down),
  `Info.svelte` (the ⓘ: tap opens a sheet/popover, never hover-only). Each enforces the minimum target on its own,
  so the size rule lives in one place.
- Split `routes/edit/[key]/+page.svelte` into `EditorTopBar`, `ViewControls`, `ToolStrip`, `SectionPanel` and
  `StatusLine` under `lib/ui/editor/`, with no change of behaviour (screenshots before and after match). Section
  list and groups move to `lib/ui/editor/sections.ts`.
- **Done when:** the page component is under ~1,500 lines, no chip is styled inline, the crawler's tables are
  unchanged.

### Step 2 — Status and saving (S–M; needs decision 1)

- Server: `EditState.writable: bool` becomes `write: "ok" | "read-only" | "denied"` from `writable_beside`'s errno
  (`EROFS` → read-only, `EACCES`/`EPERM` → denied). The TypeScript type is regenerated (ts-rs). Old clients read
  `writable`: keep it one release.
- Client (if automatic): remove Save; `StatusLine` shows the save state as text with `role="status"`;
  commit on leave (`beforeNavigate` + keepalive) and on Export (already). Failed save: the line turns to
  "Couldn't save — Retry" and the draft stays.
- The read-only and denied sentences:
  - read-only: "This folder is read-only, so edits stay on this device. Export still works."
  - denied: "Sidecar isn't allowed to write in this folder, so edits stay on this device. An administrator can
    give Sidecar write access."
  - newer edit (`readOnly`): "This photo was edited with a newer Sidecar. Update Sidecar to change it."
- Tests: the api's unit test for the three cases (a read-only bind mount needs root; test `EROFS` mapping through
  a seam); a web test that leaving the editor commits; `signin-smoke` and `editor-smoke` unchanged.

### Step 3 — The phone layout (L)

Portrait (most use):

```
┌──────────────────────────────┐
│ ←  _D5N3075.NEF   ↶  ↷  ⇪    │  top bar: back, name (middle-ellipsis), undo, redo, export; 44 pt each
│    Saved                     │  status line under the name
│                              │
│           PHOTO              │  ≥ 50 % of the height (R2)
│                         [◐]  │  one View button → View sheet (decision 5)
├──────────── ── ──────────────┤
│  Light   Curve               │  sub-tabs, 44 pt
│  Exposure            +0.35   │
│  ━━━━━━━━━━━●━━━━━━━━━━━━━━  │  one section's controls, scrolling
│  …                           │
├──────────────────────────────┤
│ Crop Light Colour Effects …  │  tool strip at the bottom (N3), icons + labels
└──────────────────────────────┘
```

- The seven overlay toggles leave the photo for the View sheet; the file name gets a whole line; undo/redo grow
  to 44 pt; Export becomes the share icon with a visible name in its sheet.
- Landscape phone (N1): the same pieces as a right-hand rail — tool strip vertical at the edge, section beside
  it, photo the rest.
- Slider value input at 16 px on coarse pointers (N2).
- Desktop: the toggles under the histogram become `Chip`s at 24 px minimum (32 px row); nothing else moves.
- **Done when:** on every phone tab, 0 controls under 44 pt and 0 inputs under 16 px; photo share ≥ 50 % portrait,
  ≥ 60 % landscape; the owner has tried it on their phone.

### Step 4 — Less at once (M; needs decision 2)

- Re-group and re-order the sections (decision 2) in `sections.ts`; on a phone the strip, on the desktop the panel
  headings, from the same list.
- Desktop panel: Light and White balance open on first use; all others closed; the open set remembered per
  device (as now).
- Per section, mark specialist controls `advanced` and fold them under "More" (closed by default, remembered):
  e.g. Light's Texture, Dehaze; Detail's radius and threshold; film's interlayer and halation. The list is drafted
  with the owner on a screen-by-screen A/B, not decided here.
- Help: one line under a control at most (≤ 15 words); the rest behind `Info` (ⓘ). The film type and developer
  descriptions become ⓘ too, instead of unfolding under the selection.
- **Done when:** the desktop panel shows ≤ 60 controls and ≤ 250 words on first open (review: 200 and 700); no
  phone tab over 120 words.

### Step 5 — Words (S; needs decision 3)

Draft glossary — label first, term second or in ⓘ:

| Now | Proposed |
|---|---|
| Film contrast (γ) | Film contrast (γ in ⓘ) |
| Halation | Glow around highlights |
| Interlayer effects | Colour separation |
| High acutance (developer) | Crisp edges |
| Orthochromatic / Panchromatic | Red-blind (orthochromatic) / All colours (panchromatic) |
| Grain "Size" shown in µm | Size shown as fine – coarse (µm in ⓘ) |
| LUT | Profile |
| Exposure "EV" suffix | No unit; EV in ⓘ |
| Output sRGB / P3 | Colour space: Standard (sRGB) / Wide (P3), in the View sheet and Export |
| "docs/STOCKS.md", "datasheet" | Removed from the UI; a link to Help |
| XMP sidecar (home) | "Your edits are saved next to each photo; the original is never changed." |
| API (Settings) | Plain wording per setting |

- Server errors map to sentences in one place (`lib/api.ts`): 422 from the decoder → "This camera's RAW format
  isn't supported yet." with LibRaw's words behind ⓘ.
- The crawler's jargon list stays the check: 0 hits outside ⓘ.

### Step 6 — Waiting (S)

- On open: the thumbnail, scaled to fit, under a small "Opening…" (`role="status"`), replaced by the proxy; on a
  failed open, a sentence and "Back to folder".
- Recent and folder thumbnails: a shimmer while missing (static under `prefers-reduced-motion`, already global).
- **Done when:** something photo-shaped is on screen within 100 ms of tapping a photo, on the phone emulation.

### Step 7 — The first screen (S)

- Home with no Recent: "Choose a folder to start" and the folders as full-width tiles (≥ 56 px) with their photo
  counts; Settings as a 44 pt icon button with a visible label.
- The XMP sentence becomes the one in step 5.

### Step 8 — Check with people (S)

- Three people who have never used a RAW editor, **on their own phones**: open a photo, make it brighter and
  warmer, crop it, find it again tomorrow. Note where they hesitate; no help given. This is the review's own
  "cheapest next step", and the only check of steps 3–5 that measurement can't do.
- Re-run the crawler; compare with step 0's baseline; write the results into UX-REVIEW.md.

## 6. Targets, in one table (crawler, every screen)

| Measure | Review (desktop) | Phone target | Desktop target |
|---|---|---|---|
| Controls under 44 pt | 22 of 22 (first screen) | 0 | — |
| Controls under 24 px | 47–63 | 0 | 0 |
| Text under 12 px | 37–45 runs | 0 | 0 |
| Text inputs under 16 px | not measured | 0 | — |
| Contrast failures | 2 | 0 | 0 |
| Photo share while editing | not measured | ≥ 50 % portrait, ≥ 60 % landscape | unchanged |
| Words on first open | ~700 | ≤ 120 per tab | ≤ 250 |
| Jargon outside ⓘ | 13 terms | 0 | 0 |
| Feedback after tapping a photo | none for 1.3–2.7 s | < 100 ms | < 100 ms |

## 7. Not in this plan

- Colour and tone, including any "Auto" button: the owner's eye decides those.
- Features left out of the core (MODULES.md).
- The phone app, which production doesn't serve.
- A light theme: the dark neutral surfaces are deliberate (`layout.css`: a tinted UI shifts how the eye reads white
  balance).
