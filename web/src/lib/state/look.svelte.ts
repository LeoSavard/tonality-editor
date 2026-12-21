// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The look copied (`./look-clipboard`), as state: what the History tool's Copy writes and every Paste button reads,
// the top bar's too, so a Paste appears beside Undo the moment a look is copied, in this tab or another.
import { copyLook, readLookClipboard, type LookClipboard } from './look-clipboard';
import type { EditParams } from '$lib/types';

let copied = $state<LookClipboard | null>(readLookClipboard());

// A copy made in another tab or window of this device: storage events come only from those.
if (typeof window !== 'undefined') addEventListener('storage', () => (copied = readLookClipboard()));

export const look = {
	/** The look on this device's clipboard, or null when none was copied. */
	get copied() {
		return copied;
	},
	/** Copies `sections` of `edit` (a plain object), labelled with `from`; the choice is remembered for the next copy. */
	copy(edit: EditParams, from: string, sections: string[]) {
		copyLook(edit, from, sections);
		copied = readLookClipboard();
	}
};
