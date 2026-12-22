# UX plan: a modular, phone-first website (2026-11-18)

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

**Built** on the branch `ux-build` (HANDOFF.md, "The UX plan, built", 2026-11-19), merged in #23. It is kept as
a record.

The website update that answers [UX-REVIEW.md](UX-REVIEW.md). Each finding is judged against standard design
practice, weighted for how Tonalité is used — **about 70 % on a phone, 30 % on a computer** — and turned into
ordered, testable steps. Nothing here changes colour or tone.

**The owner's answers so far (2026-11-18):**

- The review's findings: agreed in most cases.
- **Words:** accurate terms stay, specialised ones included; they are not to be swapped for what other apps say.
  A **glossary** explains every concept, with the formulas the code uses (Part B, step B5).
- **Structure:** the editor being one file for every device is to go. The website is **redesigned from the
  ground up, modular as the core is** (Part A), not just split.
- **Saving:** automatic wherever it covers the case, a manual control wherever it can't (B2 lists every case).
- **Groups:** the recommended order; each group titled by its main word, its contents as a subtitle (Colour —
  White balance, Mixer, Grading, LUT).
- **Migration:** replaced in stages; each stage deletes the old code it replaces. No setting, no old editor kept
  beside the new.
- **On the photo:** the loupe and the histogram stay; the other toggles go in View.
- **Glossary maths:** TeX, converted to MathML at build by Temml.

## Built (2026-11-19), branch `ux-build`

Everything in Part A and Part B except B6 (three people on their own phones, which only people can do). Every
step is a commit; `./dev/release-check` ran whole at the end (below).

| Step | What it is now |
|---|---|
| 0 | `web/scripts/crawl.mjs` audits a phone as a phone (touch, coarse pointer, 3×), upright and on its side, every tool and tab; photo share, controls over the photo, inputs under 16 px; first picture from `data-picture`. Baseline: `testdata/cache/crawl/baseline/`. |
| 0b | `tonality_xmp::WriteAccess` (`ok`, `read-only` from `EROFS`, `denied`), `EditState.write`; the notice says which; muted text on raised surfaces 4.9 : 1; every field 16 px on touch. |
| A2.1 | `web/src/lib/ui/kit/`: Button, IconButton, Chip, Tabs, Sheet, Info (ⓘ), Help, More, Icon — each holds its own target (44 touch, 24+ mouse). |
| A2.2 | `web/src/lib/editor/editor.svelte.ts` (`createEditor`): the page's behaviour, moved verbatim; pure parts beside it with tests (`viewport`, `keys`, `save-status`, `retouch`, `photo-info`). The route is 12 lines. |
| A2.3 | `web/src/lib/editor/catalog.ts` (data: tools, the owner's groups and order, modules, terms), `web/src/lib/tools/<id>/Panel.svelte` (14, loaded when first opened), `web/src/lib/tools/registry.ts`. `editor-smoke.mjs` reads the catalogue. |
| A3 | `web/src/lib/surfaces/`: phone upright (top bar, photo with histogram/loupe/View, the group with its subtitle and tabs, the strip at the bottom), phone on its side (side column, vertical strip), desktop (side panel with group headings and subtitles); one `PhotoView`, so the GPU's canvas survives turning the phone. The sheet's handle: hold then drag (kept), a tap steps 34 → 50 → 70 %. |
| B2 | No Save button: the status line (Saved, Saving…, Unsaved — tap or ⌘S to save now, Kept on this device, Couldn't save — retried 2, 4, 8… s and on `online`); leaving waits up to 5 s for the save; keepalive under 64 KiB; a stale draft offered back (Keep mine / Discard); a device's changes can be discarded. |
| B3 | The thumbnail under "Opening…" until the first frame; a failed open says why and offers the way back; shimmering thumbnails on the home page. |
| B4 | Help is one line, the rest a tap away (25 paragraphs); specialist controls under More, remembered per device. |
| B5 | `web/src/lib/glossary/entries.ts` (36 entries, formulas from the code, its file and function, sources), MathML by Temml at build (`npm run glossary`), `/help/glossary`; an ⓘ beside 27 controls; `glossary.test.mjs`; server errors as sentences (`web/src/lib/errors.ts`). |
| A4 | Home: what Tonalité is for first, Glossary and Settings as 44 pt links, "Choose a folder to start" with 56 px folder tiles on a first visit; Settings and the help page on the kit. |

**Changed from the plan, and why:**

- **The desktop, after the owner looked (2026-11-19):** the histogram, Measure and the viewing aids are a fixed
  block under the panel's header, as the original build has them (the tools scroll beneath it), so no open tool
  pushes them out of reach; the phone keeps its photo clear;
- **The panel's hierarchy, the owner's second look (2026-11-19):** Texture, Clarity, Dehaze is its own tool of the
  Light group (it had been a fold inside Light); a fold that held one control (Aspect, Sharpening radius) is gone, the
  control back with the rest; Defringe's fold looks like a submenu and no longer repeats its name inside; sibling
  tools are parted by a rule; each level is indented about a third less, for room on the right; the tool panel's width is dragged by its left
  edge (or arrow keys), remembered per device; groups are menus that fold, with a bright title and their contents
  under it, and their tools are submenus set in under a rule.

- **Tests run on Node's own runner, not Vitest:** `npm test` already used it; no new dependency. 29 tests.
- **History's summaries stay in `edit-view.ts`** (`CONTROLS`, `PICKS`), shared by the session, History and copied
  looks; the manifests are the catalogue and the panels. Adding a control: ARCHITECTURE.md, step 7.
- **Tapping the open group puts the tools away** on a phone (the photo gets the screen), as Lightroom mobile does.

**For the owner to look at:**

- **The More folds are a proposal:** Texture, Clarity, Dehaze; the sharpening radius; Aspect; Defringe;
  interlayer effects and halation. One line each to change (`<More>` in the section).
- **On the phone itself:** everything was measured on an emulated phone; B6 (three people) is still to do.
- **Still open from before:** Clarity's strength (`local-smoke`; decided and calibrated 2026-12-21, HANDOFF.md), a DNG's profile in the browser (`raw-parity`).

**The release check at the end (20261119-083547, at `0a525cf`): 73 passed, 2 failed** — the two colour questions,
left for later at the owner's word: `local` (Clarity's strength) and `raw-parity` (a DNG's profile in the browser).
Parity 41/41 on the GPU and on SwiftShader; the crawler's only problems are `File152.cr2`'s refusal, as expected.

| Measure (crawler) | Before (baseline) | Now | Target |
|---|---|---|---|
| Phone: controls under 24 px | 9 a screen | 0 | 0 |
| Phone: controls under 44 pt | 21–46 a tool | 2 on most screens, 8–10 on Mixer and B&W and film | 0 |
| Phone: text under 12 px | 6–18 runs | 0 | 0 |
| Phone: text inputs under 16 px | not measured | 0 | 0 |
| Photo share | 52 % upright, 52 % on its side (a strip) | 53 % upright, 62 % on its side | ≥ 50 %, ≥ 60 % |
| Controls over the photo | 10–25 | 5 (14 while cropping: the frame's handles) | — |
| Desktop: controls under 24 px | 40–44 | 0 | 0 |
| Desktop: text under 12 px | 37–45 runs | 0 | 0 |
| Editor route | 2,684 lines | 12 lines | ~100 |

Not met yet: the Mixer's colour swatches and the film panel's choice rows are still under 44 pt on a phone (their
own components, not yet on the kit), and the Black & white and film tool still holds ~300 words, most of them
folded help (the crawler counts folded text).

## 1. Yardsticks, and what "70 % phone" changes

| # | Rule | Source |
|---|---|---|
| R1 | Design at 390 × 844 first; the desktop is a second layout, not the reference. | Mobile-first; Material 3 window size classes |
| R2 | While editing, the photo keeps at least half the screen in portrait and 60 % in landscape. | HIG, photo editing: content first |
| R3 | Frequent actions in the lower third (thumb zone); rare ones at the top or in a sheet. | Hoober's thumb-zone studies; HIG / Material bottom navigation |
| R4 | Touch targets 44 × 44 pt on a coarse pointer; 24 px minimum (32 preferred) on a fine one. | HIG; Material 48 dp; WCAG 2.2 2.5.8 |
| R5 | Nothing behind hover alone: every tooltip has a tap equivalent. | WCAG 1.4.13; touch has no hover |
| R6 | Text: 12 px floor, 14 px for reading on a phone, **16 px in text inputs** (iOS Safari zooms the page below that). | HIG; WebKit behaviour |
| R7 | One tool at a time on a phone; progressive disclosure everywhere. | NN/g; Lightroom mobile, Snapseed |
| R8 | Save automatically; show status as text, never as a disabled button. | HIG "Saving"; Nielsen 1 and 5 |
| R9 | Over 1 s needs a progress cue; show something useful at once. | Nielsen's response-time limits |
| R10 | Precise terms, each one a tap away from its definition. | Owner's decision; Nielsen 6 and 10 (recognition, help in context) |

The review measured the phone barely: at 390 px the crawler audited only the editor's first screen and could not
time the first picture. Measuring the phone comes first (step 0).

## 2. The findings, judged

| Review finding | Verdict against practice | Phone weight | Where |
|---|---|---|---|
| **Save model unclear** (P1) | Agree, and cheaper than the review thought: the editor already saves to the sidecar 4 s after each gesture and when the tab hides (DESIGN.md, "Drafts", "Checkpoints"). The Save button misdescribes it. Missing: a save on in-app back. | High | B2 |
| **Read-only notice wrong** (P1) | Agree (Nielsen 9). `tonality_xmp::writable_beside` already gets `EROFS` and `EACCES` apart; only the mapping is missing. | Same everywhere | **0b, now** |
| **Photo covered on a phone** (P1) | Agree, the most important for this split, and worse than seen: no landscape layout, the tool row mid-sheet out of thumb reach. | Highest | A3 |
| **Too much at once** (P1) | Agree with progressive disclosure, **not** a global "Basic view" mode (mode errors; none of the reference apps has one). Order + "More" inside sections + one-line help with ⓘ. | High | B4 |
| **Jargon** (P1) | **Changed by the owner:** precise terms stay. What remains true: no repository paths in the UI, no raw server errors without a sentence, and no term without a definition one tap away. | Medium | B5 |
| **Targets and text too small** (P2) | Agree; 44 pt on phones. Sliders already pass; chips, toggles, 36 px undo/redo, 28 px sub-tabs fail. | High | A2 (in the kit) |
| **Contrast 3.48 : 1** (P2) | Agree: `--color-muted` fails only on `raised`. Chips over the photo on `bg-ground/80` can fail over bright photos. | Medium | **0b, now** |
| **Waiting without feedback** (P2) | Agree; show the existing thumbnail at once, then the proxy. | High (mobile networks) | B3 |
| **Grouping and names** (P3) | Agree with task grouping; the groups become the phone's tool strip. | Medium | B4 |
| **First-run home page** (P3) | Agree: a 20 px chip as the only way in. | Medium | A4 |
| **Icon-only buttons** (P3) | Agree, more so on phones (no tooltips). | Medium | A2 |

**Found while planning:** no landscape layout (a phone on its side keeps the bottom sheet at 48 dvh: ~200 px of
photo); iOS zooms on the slider's number field (`text-xs`); the tool row sits mid-sheet; the crawler never opens
a section on a phone nor emulates touch; in-app back doesn't save explicitly; and the editor is one
2,684-line component that every change edits.

# Part A — The rebuild: a modular website

## A1. Why, and the shape

The core is modular: a module is a cargo feature, declares once which edit fields it owns
(`tonality_color::needs`), plugs in through named hooks, and is announced by `/api/capabilities`. The web is not:
`lib/modules/<name>/` holds components, but `routes/edit/[key]/+page.svelte` imports all fourteen sections and
every module by hand, and also carries the GPU orchestration, crop maths, brush, retouch, the five pickers,
gestures, keys, the phone sheet and the desktop panel. Adding one control touches three web files besides its
section (ARCHITECTURE.md, "Adding a develop control", items 6–7), and every device shares one layout tree.

**The new shape, mirroring the core:**

```
routes/                       thin: load data, pick a surface — no logic
  edit/[key]/+page.svelte       ~100 lines
lib/editor/                   the headless editor: state and behaviour, no markup
  session.svelte.ts             the edit, undo, saving, history (today's EditSession, kept)
  view.svelte.ts                zoom, pan, compare, overlays shown, output space
  render.ts                     GPU passes, schedule, draw, device loss, server fallback
  geometry.ts                   crop / straighten / keystone maths
  input.ts                      one pointer-mode machine: view | crop | brush | spot | pick(white|base|focus|probe)
  keys.ts                       keyboard shortcuts, as a table
lib/tools/<id>/               one folder per tool — the web's equivalent of a module's crate
  tool.ts                       the manifest (below)
  Panel.svelte                  its controls
  Overlay.svelte                its on-photo handles, if any (crop, gradient, spots)
lib/modules/<name>/           a module's tools, view toggles and loaders, registered the same way
lib/registry.ts               collects every manifest; filters by `hasModule`; orders and groups
lib/ui/kit/                   the design system: Button, IconButton, Chip, Tabs, Sheet, Info, Slider, Status
lib/surfaces/                 layouts only, composed from the kit and the registry
  phone/                        portrait: top bar, photo, sheet, bottom tool strip
  phone-landscape/              side rail
  desktop/                      side panel of sections
  layout.svelte.ts              which surface: window class by width *and* height, not one breakpoint
lib/glossary/                 the glossary's entries (Part B, B5)
lib/gpu, lib/local, lib/color kept as they are: already modules, tested by parity
```

**A tool's manifest** — the one place a tool is declared, as `needs` is for a module's fields:

```ts
export default defineTool({
  id: 'light',
  label: 'Light',
  group: 'light',            // which strip entry / panel heading
  order: 10,
  module: undefined,         // or 'film', 'luts', … — hidden unless the server has it
  panel: () => import('./Panel.svelte'),     // loaded when first opened: a phone downloads less
  overlay: undefined,
  input: undefined,          // a pointer mode it arms, e.g. 'crop'
  controls: [ /* the CONTROLS / PICKS entries now in edit-view.ts: history summaries, copied looks */ ],
  terms: ['exposure', 'ev', 'highlights', 'clarity'],   // glossary entries its ⓘ links to
});
```

Adding a control becomes: the Rust steps 1–5 and 8–9 as today, then its `tool.ts` and `Panel.svelte`; no page,
no list, no smoke script's `GROUP` to edit (the smoke reads the registry).

**Recommended, not one layout per route:** the surfaces share one route and one headless editor. Separate
`/m/…` pages per device would duplicate behaviour and break shared links; separate surfaces over one core is what
the core does with its builds.

## A2. How it is built: designed from scratch, moved in by pieces

The design is new; the move is incremental, because the GPU pipeline and the gestures are the risky part and
the ~40 Playwright smoke scripts (`web/scripts/*-smoke.mjs`) are the safety net. **Each stage deletes the old
code it replaces** (owner, 2026-11-18): no setting, no old editor kept beside the new.

1. **The kit and tokens** (`lib/ui/kit/`, `layout.css`): each component enforces its own minimum target (44 pt
   coarse / 24 px fine), type scale 12 / 14 / 16, `--color-muted-raised` (#a8a8a8, 4.9 : 1 on `raised`), solid
   chips over the photo. `Info` opens a sheet on a phone and a popover on a desktop — never hover-only.
2. **The headless editor** (`lib/editor/`), extracted from the page with its behaviour unchanged, and **unit
   tests** for what has none today: geometry, the input machine, keys, saving. That needs a test runner:
   *Vitest* (MIT), in `NOTICE` and `THIRD_PARTY_NOTICES.md`.
3. **Registry and manifests**: the fourteen sections and the module controls become tools; `edit-view.ts`'s
   `CONTROLS`/`PICKS` move into the manifests and are rebuilt from the registry; `editor-smoke.mjs` reads it.
4. **The surfaces**, phone first (A3): the phone layout replaces the page's phone markup, then the desktop
   layout its side panel.
5. **Every stage lands only when** every smoke script passes (selectors by role and name, which the kit keeps),
   the crawler shows no regression against the step 0 baseline, and render parity is unchanged (pixels come from
   the same `lib/gpu`). With no old editor to fall back on, the way back is the previous release (`./install
   --back`).
6. **Last stage:** nothing of the old page is left; the route is about 100 lines.

Home, folders and Settings are rebuilt on the same kit and surfaces (A4).

## A3. The phone surface

Portrait (most use):

```
┌──────────────────────────────┐
│ ←  _D5N3075.NEF   ↶  ↷  ⇪    │  back, name (middle ellipsis), undo, redo, export — 44 pt each
│    Saved                     │  status line
│                              │
│           PHOTO              │  ≥ 50 % of the height
│ [▤][⌕]                  [◐]  │  histogram and loupe stay on the photo; View: focus peaking, split, camera, proof, AF point, output space
├──────────── ── ──────────────┤
│  Light   Curve               │  sub-tabs, 44 pt
│  Exposure ⓘ          +0.35   │
│  ━━━━━━━━━━━●━━━━━━━━━━━━━━  │  one tool's controls, scrolling
├──────────────────────────────┤
│ Crop Light Colour Effects …  │  tool strip at the bottom, icon + label
└──────────────────────────────┘
```

- The histogram and the loupe keep their own 44 pt toggles on the photo (owner); the rest go in View.
- Landscape: the same pieces as a side rail; photo ≥ 60 % of the width.
- The sheet keeps the owner's hold-then-drag handle; a tap on it also steps compact → medium → tall (optional).
- Slider value field 16 px on touch.
- Desktop surface: today's side panel on the kit; toggles as `Chip`s at 32 px.

## A4. Home, folders, Settings

- First run: "Choose a folder to start", the folders as full-width tiles (≥ 56 px) with their photo counts.
- Settings as a labelled 44 pt button. Every page on the kit.

# Part B — The UX work, on the new structure

## Step 0 — Measure the phone (S)

`web/scripts/crawl.mjs` at 390 × 844 and 844 × 390 with touch emulated (`hasTouch`, `isMobile`, coarse pointer);
every tool opened and audited on the phone; first picture timed from a `data-ready` attribute the page sets;
two new measures, **photo share** while editing and **text inputs under 16 px**. The run is kept as the baseline
(`testdata/cache/crawl/baseline/`).

## Step 0b — Fix now, on the current page (S)

Small enough not to wait for the rebuild, and one of them is wrong advice on the owner's own install:

- **Read-only notice:** the server's `writable: bool` becomes `write: "ok" | "read-only" | "denied"` from the
  errno (`writable` kept one release for old clients). Sentences:
  - read-only: "This folder is mounted read-only, so edits stay on this device as a draft. Export still works."
  - denied: "Tonalité's account may not write in this folder, so edits stay on this device as a draft."
  - Save disabled with the reason, in both cases.
- **Contrast:** `--color-muted-raised` on raised surfaces.
- **iOS zoom:** the slider's value field at 16 px on touch.

## B2 — Saving and status (M)

The owner's answer: automatic wherever it covers the case, a manual control wherever it can't. Every case the
editor meets (`lib/state/edit-session.svelte.ts`), and what covers it:

| Case | Today | Automatic | Manual control |
|---|---|---|---|
| You change something | Saved 4 s after you stop | Same | Tap the status line ("Unsaved") to save now |
| You leave the photo by the back arrow, the browser's back or a swipe back | Left to the 4 s timer | Leaving waits for the save (owner, 2026-11-18): `beforeNavigate` cancels the navigation while the edit is unsaved, "Saving…" shows, the save runs as an ordinary request (no 64 KiB cap), then the navigation goes ahead. A save that fails or takes over ~5 s lets it go anyway, the draft kept on the device | — |
| You close the tab or switch apps | Saved as the page hides (`keepalive`) | Can't be delayed: browsers don't wait for a page that is closing. `keepalive` when the edit is under 64 KiB, an ordinary request above it (an app switch freezes the page rather than killing it, so it usually finishes); in every case only the last few seconds are at risk (the 4 s checkpoints), and the draft, written 500 ms after each change, saves them on the next open on this device | — |
| A save fails (network, server) | Error shown, **never retried** (`save()` catches, no new checkpoint) | Retried with growing waits; the draft stays | Retry |
| No network | As a failed save | Saved on `online` | Retry |
| Folder read-only, or not allowed | Save offered, can't work | Kept on this device as a draft | Export; Discard this device's changes |
| Another device saved since this device's draft | **Draft dropped silently** (`load()` uses a draft only when its `baseEtag` matches) | — | Keep mine (saved on the draft's base, so it forks beside theirs in History) or Discard |
| Unsaved changes restored on this device | A note | Saved like any change | Discard this device's changes |
| Saved elsewhere while open | Merged (`merged`), a note; a clash keeps both (`forked`, `conflict`), a note | Same; a clash is shown as a diff to choose from | See History |
| A version you want to name | — | — | Take snapshot (exists) |
| Edited by a newer Tonalité | Read-only | — | None: update Tonalité |

The Save button goes; the status line reads Saved, Saving…, Unsaved, Kept on this device, or Couldn't save.
Tests in `lib/editor/` for every row.

## B3 — Waiting (S)

On open, the thumbnail (`/api/assets/{key}/thumb`) scaled to fit under "Opening…", then the proxy; a failed open
says why and offers "Back to folder". Thumbnails being made shimmer (static under reduced motion). Target:
something photo-shaped within 100 ms of the tap.

## B4 — Less at once (M; decision 2)

- Groups and order come from the manifests, each group titled by its main word with its contents as a
  subtitle (on a phone the subtitle heads the open sheet; the strip keeps the one word). *Chosen:* **Crop · Light** (Light, Curve) **· Colour** (White
  balance, Mixer, Grading, LUT) **· Effects** (Black & white and film, Depth) **· Detail** (Noise and
  sharpening, Retouch) **· Lens · Masks · History**.
- Each control may be marked `advanced` in its manifest; those fold under "More" in their tool (remembered per
  device). Which ones: chosen with the owner, screen by screen.
- Help under a control: one line at most; the rest is the glossary entry behind ⓘ.
- Targets: desktop first open ≤ 60 controls and ≤ 250 words (review: ~200 and ~700); ≤ 120 words per phone tool.

## B5 — Precise words and the glossary (M; decision 3)

**The interface keeps its terms** — γ, halation, interlayer effects, acutance, orthochromatic, panchromatic,
LUT, EV, sRGB / P3, luminance, chroma — and each one gets a definition one tap away. Changes to wording only
where something is wrong rather than technical:

- No repository path in the UI ("docs/STOCKS.md" becomes a link to the glossary or Help).
- A server error gets a sentence, with the original text kept beneath it: "LibRaw can't read this file:
  Unsupported file format or not RAW file."
- An inaccurate label is corrected, not simplified; the audit is part of writing each entry.

**The glossary** (`/help/glossary`, and `/help/glossary/<term>` for each entry):

- **One entry per concept**, in `web/src/lib/glossary/<term>.md`: the term and its symbol; a one-line definition
  (what ⓘ shows); what it does to the photo; **the formula(s), with every symbol defined**; the units and the
  slider's mapping to them (e.g. grain size 0–100 → µm on a 35 mm frame); **where it is computed** (the Rust or
  WGSL function, e.g. `Grain::microns` in `tonality-color`); its source (paper, datasheet, standard); related
  entries.
- **Formulas are transcribed from the code that runs**, not from textbooks, so the glossary is the
  specification's plain-language companion; where the code follows a paper, the entry cites it.
- **Rendering (owner's choice):** written in TeX, converted at build time to MathML, which Safari, Chrome and
  Firefox draw natively — no maths script on the phone. Converter: *Temml* (MIT; checked and added to `NOTICE`
  and `THIRD_PARTY_NOTICES.md` when it comes in).
- **Kept true by tests:** every `terms` id in a manifest has an entry; every entry's code reference names a file
  and symbol that exist (the test fails when one is renamed or removed, so the entry is revisited); no UI string
  contains a repository path.
- **First entries** (from the review's list and the sections): exposure and EV; white balance (temperature,
  tint); highlights and shadows; the tone curve; clarity, texture, dehaze; luminance, chroma, hue; the colour
  mixer; colour grading; LUT (3D, interpolation); sRGB, Display P3 and the working space; characteristic curve,
  density, γ; negative inversion and the film base; interlayer effects; halation; grain and granularity;
  orthochromatic and panchromatic; developers and acutance; noise reduction and sharpening; lens distortion,
  vignetting, chromatic aberration; keystone; soft proofing; depth effects; focus peaking; histogram and
  clipping; demosaicing; highlight reconstruction; ΔE2000.
- **Who checks it:** each entry's formula against its code (by the author, with a test where the formula can be
  evaluated against the function), and the owner for wording.

## B6 — Check with people (S)

Three people who have never used a RAW editor, on their own phones: open a photo, make it brighter and warmer,
crop it, find it again tomorrow. Then the crawler against the baseline, and the results written into
UX-REVIEW.md.

## 3. Decisions for the owner

All answered 2026-11-18 (top of this file).

## 4. Order and size

S ≈ a day, M ≈ 2–3 days, L ≈ a week.

| Order | Step | Size | Waits on |
|---|---|---|---|
| 1 | 0 Measure the phone | S | — |
| 2 | 0b Read-only notice, contrast, iOS zoom (current page) | S | — |
| 3 | A2.1 Kit and tokens | M | — |
| 4 | A2.2 Headless editor + unit tests | L | — |
| 5 | A2.3 Registry and manifests | M | — |
| 6 | A3 Phone surface (portrait, landscape), replacing the page's | L | — |
| 7 | B2 Saving and status · B3 Waiting | M + S | — |
| 8 | B5 Glossary (structure, tests, first entries) | M, then ongoing | — |
| 9 | B4 Less at once | M | — |
| 10 | Desktop surface; A4 home, folders, Settings | M + M | — |
| 11 | A2.6 Last stage: nothing of the old page left | M | the owner, on their phone |
| 12 | B6 People | S | — |

Gates on every step: `./dev/run npm run check`, the unit tests, every smoke script, the crawler at both widths
and both orientations with no regression against the baseline, and render parity unchanged.

## 5. Targets (crawler, every screen)

| Measure | Review | Phone target | Desktop target |
|---|---|---|---|
| Controls under 44 pt | 22 of 22 (first screen) | 0 | — |
| Controls under 24 px | 47–63 | 0 | 0 |
| Text under 12 px | 37–45 runs | 0 | 0 |
| Text inputs under 16 px | not measured | 0 | — |
| Contrast failures | 2 | 0 | 0 |
| Photo share while editing | not measured | ≥ 50 % portrait, ≥ 60 % landscape | unchanged |
| Words on first open | ~700 | ≤ 120 per tool | ≤ 250 |
| Terms without a glossary entry | — | 0 | 0 |
| Feedback after tapping a photo | none for 1.3–2.7 s | < 100 ms | < 100 ms |
| Lines in the editor route | 2,684 | ~100 | ~100 |

## 6. Not in this plan

Colour and tone, including any "Auto"; features left out of the core (MODULES.md); the phone app, which
production doesn't serve; a light theme (the neutral dark surfaces are deliberate, `layout.css`).
