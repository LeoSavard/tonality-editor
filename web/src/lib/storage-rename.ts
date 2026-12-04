// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The browser's remembered preferences moved from `sidecar.*` to `tonality.*` when Sidecar became Tonalité
// (2026-11-21): copied once, at start, so a panel's width, the open groups and the rest are kept. A key already
// under the new name wins. Storage that may be missing or refused (a private window) is simply skipped.

const BEFORE = 'sidecar.';
const NOW = 'tonality.';

export function moveStoredPreferences(store: Storage | undefined = globalThis.localStorage): number {
	let moved = 0;
	try {
		if (!store) return 0;
		const old: string[] = [];
		for (let i = 0; i < store.length; i++) {
			const k = store.key(i);
			if (k?.startsWith(BEFORE)) old.push(k);
		}
		for (const k of old) {
			const next = NOW + k.slice(BEFORE.length);
			const v = store.getItem(k);
			if (store.getItem(next) === null && v !== null) {
				store.setItem(next, v);
				moved++;
			}
			store.removeItem(k);
		}
	} catch {
		// No storage here: nothing to move.
	}
	return moved;
}
