# Tonalité — style guide

*Part of [Tonalité](https://github.com/LeoSavard/tonality-editor), by [LeoSavard](https://github.com/LeoSavard) on GitHub.*

These are the rules every screen follows, so that the editor looks and behaves the same from one update to the next.
They come from three places:

- the usability studies (docs/UX-REVIEW.md and docs/UX-PLAN.md), which found Tonalité used about 70 % on a phone
  and 30 % on a desktop, so every screen is designed at 390 × 844 first;
- the A/B pages the owner found easy to read on a phone (docs/research/ab-page-style.html);
- the owner's notes.

The values live in one place, as tokens in `web/src/routes/layout.css`. Components take them from there, and
`web/scripts/style.test.mjs` fails on a raw size or colour that bypasses them.

## Principles

1. **The photo first.** Nothing goes on the photo unless it is asked for, and one action clears everything from it.
2. **Neutral.** Every surface is a grey with no tint, with a mid-grey around the photo, because a tinted or very dark
   surround changes how the eye reads white balance and contrast. One accent, a soft blue, marks what is selected,
   and nothing else. The only other saturated colours are the clip warnings and the errors.
3. **One size per kind of thing.** Every button, chip, tab, field and choice is the control height. Every slider row,
   with its label and value, is the slider height. A component never sets its own.
4. **Same shape everywhere.** Rounded rectangles ("squircles"), never pills or circles for controls.
5. **Precise words, explained.** Specialised terms stay; each has its ⓘ (docs/UX-PLAN.md).

## Tokens

### Colour

| Token | Value | For |
|---|---|---|
| `ground` | `#3a3a3a` | around the photo; pages; the main action's words |
| `panel` | `#444444` | bars, sheets, cards |
| `strip` | `#262626` | the tool strip (the scrolling menu of groups), darker than the rest, at the owner's request |
| `raised` | `#333333` | a control's fill, a slider's track |
| `line` | `#5a5a5a` | a control's border, separators |
| `fg` | `#eeeeee` | text, icons; the main action's fill |
| `fg-2` | `#c8c8c8` | secondary text, idle icons |
| `muted` | `#b4b4b4` | hints, units (4.6 : 1 on `panel`) |
| `pick` | `#8fb3e8` | the selected thing's border, text or indicator; focus ring |
| `pick-ground` | `#2f3f55` | the selected control's fill |
| `danger` | `#ff9da2` | errors (4.6 : 1 on `panel`) |
| `warning` | `#f1c21b` | half-done, not failed |

Text has a contrast of at least 4.5 : 1 with whatever it sits on. Over the photo, a control sits on `ground` at 55 %,
with a blur behind it.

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

Space comes in steps of 4 px: 4 between a label and its control, 8 between controls, 12 between groups, and 16 at a
sheet's edges.

### Type

The typeface is IBM Plex Sans: 14 px for controls and body text (`text-sm`), 12 px for captions and units
(`text-xs`), 16 px for a sheet's title, and 13 px for the tool strip's words. Numbers that change are tabular.
Nothing is smaller than 12 px.

### Shape

| Token | Value | For |
|---|---|---|
| `rounded-control` | 8 px | controls |
| `rounded-card` | 10 px | sheets, cards, the histogram, the loupe |
| `rounded-photo` | 6 px | thumbnails |

Dots, slider thumbs and handles stay round: they are marks, not controls.

## States

- **Idle:** a `raised` fill and a 1 px `line` border. Quiet controls, in a bar, have neither.
- **Selected, or on:** a `pick-ground` fill and a `pick` border, wherever something is chosen: a chip, a tab, a
  choice of format or size, a card in Settings, a folder's tile, a version marked Current. In the tool strip, the icon
  sits on a `pick-ground` squircle and the word is in `fg`. A control that draws itself takes the look from
  `lib/ui/kit/look.ts` (`chipLook`, `CHOSEN`).
- **The main action** (Button's `primary`, the one strong action on a screen: Export, Send, New timeline, the
  timeline's +): an `fg` fill with `ground` words. White is for what is pressed to act, blue only for what is chosen,
  so a chosen option never reads as a button to press (the owner, 2026-12-25: "Go with the suggestion", the phone's
  "white for what you press, blue only for what is chosen").
- **Pressed:** scaled to 0.97 for 100 ms.
- **Disabled:** at 40 % opacity.
- **Focus:** a 2 px `pick` ring.

## Components

- **Button, IconButton, Chip, Tabs** (`lib/ui/kit/`): the control height and `rounded-control`. An icon button shows
  its word where the icon isn't obvious. Button's `primary` is white, its `secondary` and Chip's idle a `raised` fill
  with a `line` border.
- **Slider** (`lib/ui/Slider.svelte`): always the slider height. The label and ⓘ sit on the left and the value on the
  right, on one 20 px line, with the track under it. In a narrow column, the label's words are cut short, never the
  ⓘ or the value. Fine mode's range shows inside the track's area. The gestures are unchanged: no jump on touch, more
  gain by moving up, a detent, and holding for fine mode. Upright (`orientation="vertical"`, only the timeline's Level
  beside its meter): the control's width, answering 4 px beyond each side on touch, a short caption over the track and
  the value's figure under it, its full name said, not shown; the finer gain by moving off to either side.
- **Tone pad** (`lib/ui/TonePad.svelte`): on a phone, the pad is as large as the sheet allows, with X and Y stacked
  beside it and Out-of-gamut colour under both. The pad's side is the smaller of the row's height and its width less
  the fields.
- **Sheet**: `panel`, with `rounded-card` on its top corners and a 16 px title.
- **ⓘ** (`lib/ui/kit/Info.svelte`): opens its glossary entry. On a touch screen it is a sheet. With a mouse it is a
  popover beside the ⓘ: under it, or over it where there is no room below, 8 px from it and from the screen's edges,
  `panel` with a `line` border, and nothing dimmed behind it. An ⓘ never sits inside an uppercase heading: it goes
  beside the heading, since its popover would take the heading's capitals.
- **The side panel** (a desktop): it starts at 18 % of the screen's width, between 320 and 480 px. Its inner edge
  drags it from 280 px to 60 % of the screen (720 px at most), and the arrow keys move that edge too. A double click
  on the edge brings back the usual width. The width is remembered per device.
- **Scrolling rows** (the tool strip, tabs, chip rows): they scroll rather than squeeze, along their length only. At an
  edge where more is hidden, and on that edge only, they fade out over 72 px.

## The phone, upright (390 × 844)

```
┌──────────────────────────────┐
│ ←  name · Saved ‹ › ↶  ↷  ⇪  │  bar: 48, quiet 36 px icons
├──────────────────────────────┤
│ [loupe]       [histogram] ▣  │  the column on the right edge, top down:
│                           ◱  │  hide everything, histogram, loupe,
│           PHOTO           ◐  │  focus peaking, view
│                           ⩘  │  the histogram opens left of it
│                           ⤢  │  the loupe in the top-left corner
├──────────────────────────────┤
│ Light   Texture…   Curve     │  the open tool's sheet (tabs at the control height)
│ Exposure ⓘ          0.00 EV  │  slider rows, 56 each
│ ━━━━━━━━━━━●━━━━━━━━━━━━━━━  │
├──────────────────────────────┤
│ ✂  ▦  ☀  ◎  ✦  ▤ ›           │  strip: 60, 64 px per group, scrolls, fades
└──────────────────────────────┘
```

- **The bar:** ‹ and › open the previous and next photo of the folder or list the photo was opened from, as a
  sideways swipe on the photo does; they are there only when it was opened from one.
- **On the photo:** one column of icon buttons at the right edge. "Hide everything" clears the column, the histogram,
  the loupe, the zoom readout and the tools' sheet in one tap, and shows the photo as it will be exported, without
  clip warnings. A single faint button in the same corner brings it all back. The histogram opens to the left of the
  column, and the loupe in the top-left corner.
- **Processing:** when work on the photo has run for more than 500 ms, a small chip fades in at the middle of the
  bottom edge, and goes when the work is done (`$lib/activity`). The work can be a server render, a proxy, the
  masks, a loupe tile or a long GPU pass.
  - The chip shows a 12 px spinning ring, what the photo is doing, and that step's seconds, on the over-photo grey.
    It is shown in the photo-alone view too.
  - While the models work, it names the model and its step ("BiRefNet + ViTMatte · finding the subject and its
    edges · 12 s", from `/api/activity`), adding "(first run: loading it)" while a model is read and compiled.
    Otherwise it says what the request is ("Developing the loupe").
  - A note stays at least 1 s before another replaces it, so that steps following each other quickly don't flash.
    Nothing shows for work under 500 ms, so a slider's frames don't make it flicker.
- **The loupe:** a square, 45 % of the photo's width and 220 px at most. Its scale is one button in its corner, which
  goes through 100, 150 and 200 %, as a double tap on the loupe does. A tap on the photo moves where it looks.
- **The tool strip:** every group is 64 px wide, with a 22 px icon and its word. The row scrolls sideways and fades
  at the edge where groups are hidden.

## The phone on its side, and the desktop

Both use the same tokens.

- **A phone on its side:** the strip becomes a column at the screen's edge, scrolling and fading vertically. The sheet
  is a column beside the photo, and the photo's column of buttons stays at its right edge.
- **A desktop:** the mouse sizes, the side panel, and the same column of buttons on the photo.

## The iPhone app

Tonalité for iPhone follows this guide, and the decisions the two share (words, interaction rules, how each shared
feature looks and behaves) are kept in one place, [UI.md](UI.md), with the places where the two still differ.

## Changing this guide

The owner decides changes to this guide. A new screen or control is built from the kit and the tokens; if it needs a
size or a colour that isn't here, the guide changes first. `npm test` runs `style.test.mjs`, which rejects raw touch
sizes (`min-h-11`, `pointer-fine:min-h-*`), pills on controls, hex colours in components, and a chosen state drawn
in the main action's white.
