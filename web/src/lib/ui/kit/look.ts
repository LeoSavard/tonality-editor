// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The looks of a control's states (docs/STYLE.md, "States"), for a control that draws itself rather than use Chip: what
// is chosen, or on, is the one blue, as Chip and Tabs draw it; what is pressed to act is white, as Button's primary. The
// owner, 2026-12-25: "white for what you press, blue only for what is chosen".

/** Chosen, or on: a `pick-ground` fill and a `pick` border. */
export const CHOSEN = 'border border-pick bg-pick-ground text-fg';
/** Idle beside it: a `raised` fill and a `line` border, as Chip's. */
export const IDLE = 'border border-line bg-raised text-fg';
/** Idle in a list of options with words under them (an emulsion, a developer): no fill until chosen. */
export const QUIET = 'border border-transparent text-fg-2 hover:bg-raised/60';
/** The one strong action on a screen: `fg` with `ground` words. */
export const PRIMARY = 'border border-fg bg-fg text-ground font-medium';

/** A chip's look, chosen or not; `idle` for a control that rests on something other than a chip's fill. */
export const chipLook = (on: boolean, idle = IDLE) => (on ? CHOSEN : idle);
