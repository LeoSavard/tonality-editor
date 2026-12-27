// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Where each develop slider ends: the server's table (`tonality_color::ranges::RANGES`, generated into
// `$lib/generated/edit/ranges.ts`), the one the server keeps a saved edit to (DESIGN.md §4, "Values kept to their
// range"). A slider takes its `min` and `max` from here, never as numbers of its own, so the two can't drift
// (`scripts/ranges.test.mjs` holds every slider to it).
import { EDIT_RANGES, type EditRangePath } from '../generated/edit/ranges.ts';

export { EDIT_RANGES, type EditRangePath };

/** A slider's `min` and `max` for the field at `path`, as `{...span('saturation')}` spreads them. */
export function span(path: EditRangePath): { min: number; max: number } {
	const r = EDIT_RANGES[path];
	return { min: r.min, max: r.max };
}

/** A slider whose position maps to its field (`toPosition`): its `min` and `max`, the positions at the field's ends,
 *  in order (Whites runs the other way to its field). */
export function spanThrough(path: EditRangePath, toPosition: (field: number) => number): { min: number; max: number } {
	const r = EDIT_RANGES[path];
	const [a, b] = [toPosition(r.min), toPosition(r.max)];
	return { min: Math.min(a, b), max: Math.max(a, b) };
}

/** A developed file's Exposure: ±2 EV of the ±5 a RAW's slider shows (it holds no headroom past white). */
export const DEVELOPED_EV = 2;

/** Where the Whites slider reads 0: `tonality_color::params::DEFAULT_WHITE_EV`, which a test there holds this to. */
export const WHITE_ZERO_EV = 3.63;
/** Where the Blacks slider reads 0: `tonality_color::params::DEFAULT_BLACK_EV`. */
export const BLACK_ZERO_EV = -8;

/** A slider position derived from a stored parameter, without the float noise of the conversion (`format.ts`'s). */
const clean = (v: number) => Number(v.toFixed(3));

/** The Light sliders that show a position rather than their field: the position from the field, and back. */
export const light = {
	contrast: { position: (c: number) => clean((c - 1) * 100), field: (v: number) => 1 + v / 100 },
	whites: { position: (w: number) => clean(((WHITE_ZERO_EV - w) / 2) * 100), field: (v: number) => WHITE_ZERO_EV - (v / 100) * 2 },
	blacks: { position: (b: number) => clean(((BLACK_ZERO_EV - b) / 3) * 100), field: (v: number) => BLACK_ZERO_EV - (v / 100) * 3 }
};

/** A retouch spot's Size slider, 0…100, and its radius, a share of the long edge: a scale of powers between the
 *  radius range's ends, so small spots get most of the slider. */
const [SPOT_MIN, SPOT_MAX] = [EDIT_RANGES['spots[].radius'].min, EDIT_RANGES['spots[].radius'].max];
export const spotSize = {
	position: (r: number) => (Math.log(r / SPOT_MIN) / Math.log(SPOT_MAX / SPOT_MIN)) * 100,
	field: (v: number) => SPOT_MIN * (SPOT_MAX / SPOT_MIN) ** (v / 100)
};
