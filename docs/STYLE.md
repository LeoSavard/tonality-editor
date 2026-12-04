# Tonalité — style guide

*Originally published by GitHub user [LeoSavard](https://github.com/LeoSavard) in [tonality-editor](https://github.com/LeoSavard/tonality-editor).*

The rules every screen follows, so the editor looks and behaves the same from one update to the next. They come from
the usability studies (docs/UX-REVIEW.md, docs/UX-PLAN.md: 70 % phone, 30 % desktop; designed at 390 × 844 first),
the A/B pages the owner found easy to read on the phone (docs/research/ab-page-style.html), and the owner's notes of
2026-12-01. The values live once, as tokens in `web/src/routes/layout.css`; components take them from there, and
`web/scripts/style.test.mjs` fails on a raw size or colour that bypasses them.

## Principles

1. **The photo first.** Nothing on the photo that isn't asked for; one action clears everything from it.
2. **Neutral.** Every surface is a grey with no tint, a mid-grey around the photo, because a tinted or very dark
   surround changes how the eye reads white balance and contrast. One accent, a soft blue, marks what is selected and
   nothing else; the only other saturated colours are the clip warnings and errors.
3. **One size per kind of thing.** Every button, chip, tab, field and choice is the control height. Every slider row,
   with its label and value, is the slider height. A component never sets its own.
4. **Same shape everywhere.** Rounded rectangles ("squircles"), never pills or circles for controls.
5. **Precise words, explained.** Specialised terms stay; each has its ⓘ (docs/UX-PLAN.md).

## Tokens

### Colour

| Token | Value | For |
|---|---|---|
| `ground` | `#3a3a3a` | around the photo; pages |
| `panel` | `#444444` | bars, sheets, cards |
| `strip` | `#262626` | the tool strip (the scrolling menu of groups), darker than the rest (the owner, 2026-12-01) |
| `raised` | `#333333` | a control's fill, a slider's track |
| `line` | `#5a5a5a` | a control's border, separators |
| `fg` | `#eeeeee` | text, icons |
| `fg-2` | `#c8c8c8` | secondary text, idle icons |
| `muted` | `#b4b4b4` | hints, units (4.6 : 1 on `panel`) |
| `pick` | `#8fb3e8` | the selected thing's border, text or indicator; focus ring |
| `pick-ground` | `#2f3f55` | the selected control's fill |
| `danger` | `#ff9da2` | errors (4.6 : 1 on `panel`) |
| `warning` | `#f1c21b` | half-done, not failed |

Text is at least 4.5 : 1 on whatever it sits on. Over the photo, a control sits on `ground` at 55 % with a blur.

### Size

| Token | Touch | Mouse | For |
|---|---|---|---|
| `control` | 36 px | 32 px | the visible height of every button, chip, tab, field, segmented choice; an icon button is a square of it |
| hit target | 44 px | 32 px | a touch control's target extends 4 px past what is drawn on every side (the `::after` in layout.css), so it meets Apple's 44 pt while looking smaller |
| `slider` | 56 px | 44 px | one slider row: its label line (20 px) and its track; the ⓘ and the value never change it |
| inline | 20 px | 20 px | an ⓘ or a slider's value inside a line of text: drawn at the line's height, answering 12 px beyond on touch (44) and 4 px with a mouse (28) |
| `bar` | 48 px | — | the phone's top bar, under the safe area |
| `strip` | 60 px | — | the phone's tool strip, over the safe area |
| icon | 18 px | 16 px | in a control; 22 px in the tool strip |

Space comes in steps of 4 px: 4 between a label and its control, 8 between controls, 12 between groups, 16 at a
sheet's edges.

### Type

IBM Plex Sans. 14 px for controls and body (`text-sm`), 12 px for captions and units (`text-xs`), 16 px for a sheet's
title, 13 px for the tool strip's words. Numbers that change are tabular. Nothing under 12 px.

### Shape

| Token | Value | For |
|---|---|---|
| `rounded-control` | 8 px | controls |
| `rounded-card` | 10 px | sheets, cards, the histogram, the loupe |
| `rounded-photo` | 6 px | thumbnails |

Dots, slider thumbs and handles stay round: they are marks, not controls.

## States

- **Idle:** `raised` fill, a 1 px `line` border. Quiet controls (in a bar) have neither.
- **Selected / on:** `pick-ground` fill, `pick` border; in the tool strip, the icon on a `pick-ground` squircle and the
  word in `fg`.
- **Pressed:** 0.97 scale for 100 ms. **Disabled:** 40 % opacity. **Focus:** a 2 px `pick` ring.

## Components

- **Button, IconButton, Chip, Tabs** (`lib/ui/kit/`): the control height, `rounded-control`. An icon button shows its
  word where the icon isn't obvious.
- **Slider** (`lib/ui/Slider.svelte`): the slider height, always: label and ⓘ on the left, the value on the right on
  one 20 px line, the track under it. In a narrow column the label's words are cut short, never the ⓘ or the value.
  Fine mode's range shows inside the track's area. Gestures as before (no jump on touch, gain by moving up, detent,
  hold for fine).
- **Tone pad** (`lib/ui/TonePad.svelte`): on a phone, the pad as large as the sheet allows, X and Y stacked beside it,
  Out-of-gamut colour under both; the pad's side is the smaller of the row's height and its width less the fields.
- **Sheet**: `panel`, `rounded-card` on its top corners, a 16 px title.
- **Scrolling rows** (the tool strip, tabs, chip rows): they scroll rather than squeeze, along their length only, and
  fade out over 72 px at an edge where more is hidden, on that edge only.

## The phone, upright (390 × 844)

```
┌──────────────────────────────┐
│ ←  name · Saved     ↶  ↷  ⇪  │  bar: 48, quiet 36 px icons
├──────────────────────────────┤
│ [loupe]       [histogram] ▣  │  the column on the right edge, top down:
│                           ◱  │  hide everything, histogram, loupe, view
│           PHOTO           ◐  │  the histogram opens left of it
│                           ⤢  │  the loupe in the top-left corner
├──────────────────────────────┤
│ Light   Texture…   Curve     │  the open tool's sheet (tabs at the control height)
│ Exposure ⓘ          0.00 EV  │  slider rows, 56 each
│ ━━━━━━━━━━━●━━━━━━━━━━━━━━━  │
├──────────────────────────────┤
│ ✂  ▦  ☀  ◎  ✦  ▤ ›           │  strip: 60, 64 px per group, scrolls, fades
└──────────────────────────────┘
```

- **On the photo:** one column of over-photo icon buttons at the right edge. "Hide everything" clears the column, the
  histogram, the loupe, the zoom readout and the tools' sheet in one tap, and shows the photo as it will be exported
  (no clip warnings); a single faint button in the same corner brings it all back. The histogram opens to the left of
  the column, the loupe in the top-left corner.
- **Processing:** when work on the photo (a server render, a proxy, the masks, a loupe tile, a long GPU pass) has run
  for more than 500 ms, a small chip at the bottom's middle — a 12 px spinning ring, what the photo is doing and
  that step's seconds, on the over-photo grey — fades in, and goes when the work is done (`$lib/activity`). While
  the models work it names the model and its step ("BiRefNet + ViTMatte · finding the subject and its edges · 12 s",
  `/api/activity`), with "(first run: loading it)" while a model is read and compiled; otherwise what the request
  is ("Developing the loupe"). A note stays at least 1 s before another replaces it, so steps that follow each other
  quickly don't flash. Never for less than 500 ms: a slider's frames don't flicker it. Shown in the photo-alone view
  too.
- **The loupe:** a square, 45 % of the photo's width (at most 220 px), its scale one button in its corner (100, 150,
  200 % in turn, as a double tap on it does); a tap on the photo moves where it looks.
- **The tool strip:** every group at 64 px wide with a 22 px icon and its word; the row scrolls sideways and fades at
  the edge where groups are hidden.

## The phone on its side, and the desktop

Same tokens. On its side: the strip is a column at the screen's edge (scrolling and fading vertically), the sheet a
column beside the photo, the photo's column of buttons at its right edge. On a desktop: the mouse sizes, the side
panel, the same column on the photo.

## Changing this guide

The owner decides changes to it. A new screen or control is built from the kit and the tokens; if it needs a size or a
colour that isn't here, the guide changes first. `npm test` runs `style.test.mjs`, which rejects raw touch sizes
(`min-h-11`, `pointer-fine:min-h-*`), pills on controls and hex colours in components.
