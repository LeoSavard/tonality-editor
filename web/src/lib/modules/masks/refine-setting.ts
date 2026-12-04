// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Whether "ML-assisted masks" also refines the subject's edge (module `masks`, the add-on `matte-vitmatte`): off,
// the refinement is a second step the person asks for ("Refine edges"), as most first masks are good enough; on,
// both run at once (the owner, 2026-12-04). Kept per device, as other view preferences are.

const KEY = 'tonality.refineWithMasks';

export function refineWithMasks(): boolean {
	try {
		return globalThis.localStorage?.getItem(KEY) === '1';
	} catch {
		return false;
	}
}

export function setRefineWithMasks(on: boolean): void {
	try {
		if (on) globalThis.localStorage?.setItem(KEY, '1');
		else globalThis.localStorage?.removeItem(KEY);
	} catch {
		// Storage refused (a private window): the choice lasts this page.
	}
}
