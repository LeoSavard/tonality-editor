// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor's keyboard shortcuts, as a table: what each key does, and the list the `?` sheet shows, from one place.
// `actionFor` is pure, so the mapping is tested without a page (keys.test.mjs).

export type KeyAction =
	| 'shortcuts'
	| 'close'
	| 'stop-picking'
	| 'undo'
	| 'redo'
	| 'paste'
	| 'save'
	| 'before'
	| 'hide-tools'
	| 'clean'
	| 'export'
	| 'detail'
	| 'crop'
	| 'clipping'
	| 'previous'
	| 'next'
	| 'zoom-in'
	| 'zoom-out'
	| 'zoom-fit';

/** What the `?` sheet lists, in its order. */
export const SHORTCUTS: [string, string][] = [
	['\\', 'Before and after: see it as shot (or as the version chosen in History), and back'],
	['Press and hold the photo', 'The same, while held'],
	['⌘Z / Ctrl+Z', 'Undo'],
	['⇧⌘Z / Ctrl+Shift+Z', 'Redo'],
	['⌘V / Ctrl+V', 'Paste the look copied in History'],
	['⌘S / Ctrl+S', 'Save now (edits also save by themselves a few seconds after each change)'],
	['E', 'Export'],
	['← → or [ ]', 'The previous or next photo of the folder or list it was opened from'],
	['Z', 'Open or close Sharpening and noise, with the loupe'],
	['R', 'Crop and straighten'],
	['J', 'Show clipped highlights and shadows'],
	['H', 'Hide or show the editing tools'],
	['F', 'The photo alone: everything on it and the tools hidden, no clip warnings; F again brings them back'],
	['Double click or double tap', 'Zoom to 100 % and back; in the loupe, 100 → 150 → 200 %'],
	['+ / −', 'Zoom in or out a step (50, 100, 200 % and between), about the middle of the view'],
	['0', 'Back to fit'],
	['Esc', 'Stop picking (white balance, measure), or close a sheet'],
	['?', 'This list']
];

export type KeyLike = { key: string; metaKey?: boolean; ctrlKey?: boolean; shiftKey?: boolean; altKey?: boolean };

/**
 * What a key press does, given whether the shortcuts sheet is open and whether a picker is armed; null for a key
 * the editor leaves alone. A key typed into a field never reaches here, nor an arrow a control took for itself (a
 * slider, the tabs, the panel's edge): the caller checks.
 */
export function actionFor(e: KeyLike, state: { sheetOpen: boolean; picking: boolean }): KeyAction | null {
	const mod = !!(e.metaKey || e.ctrlKey);
	const k = e.key.toLowerCase();
	if (e.key === '?') return 'shortcuts';
	if (e.key === 'Escape') return state.sheetOpen ? 'close' : state.picking ? 'stop-picking' : null;
	if (mod && k === 'z') return e.shiftKey ? 'redo' : 'undo';
	if (mod && k === 's') return 'save';
	// [ and ] are typed with AltGr or Option on some keyboards (French Canadian, Swiss, German); ⌘[ is the browser's.
	if (!e.metaKey && e.key === '[') return 'previous';
	if (!e.metaKey && e.key === ']') return 'next';
	if (mod && k === 'v' && !e.shiftKey && !e.altKey) return 'paste';
	if (mod || e.altKey) return null;
	if (e.key === '\\') return 'before';
	if (k === 'h') return 'hide-tools';
	if (k === 'f') return 'clean';
	if (k === 'e') return 'export';
	if (k === 'z') return 'detail';
	if (k === 'r') return 'crop';
	if (k === 'j') return 'clipping';
	// + is = shifted on most keyboards, − is - unshifted; with ⌘ or Ctrl they are the browser's own zoom, left alone above.
	if (e.key === '+' || e.key === '=') return 'zoom-in';
	if (e.key === '-' || e.key === '_' || e.key === '−') return 'zoom-out';
	if (e.key === '0') return 'zoom-fit';
	if (!e.shiftKey && e.key === 'ArrowLeft') return 'previous';
	if (!e.shiftKey && e.key === 'ArrowRight') return 'next';
	return null;
}
