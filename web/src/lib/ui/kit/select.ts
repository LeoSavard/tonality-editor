// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A name field that opens ready to be typed over: focused, its text selected, so a rename replaces the old name rather
// than adding to it. Use as `{@attach selectName}` on the field; a field that stays open while it names one thing after
// another uses `{@attach (el) => selectNameWhen(el, naming)}`, which selects it again whenever `naming` changes.
import { tick } from 'svelte';

/** Focuses the field and selects its text, once the value bound to it is in place. */
export function selectName(el: HTMLInputElement): void {
	tick().then(() => {
		el.focus();
		el.select();
	});
}

/** The same, again each time `key` changes: a field kept open while it names one thing after another. */
export function selectNameWhen(el: HTMLInputElement, key: unknown): void {
	void key;
	selectName(el);
}
