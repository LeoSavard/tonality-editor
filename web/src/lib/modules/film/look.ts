// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The Colour film look (module `film`): what an edit starts with when it is chosen.
import type { EditParams } from '$lib/generated/edit/EditParams';

/** Colour film with no stock: each channel through its own curve, the interlayer effects at their default. */
export function startColourFilm(e: EditParams) {
	e.film ??= { amount: 100, interlayer: 45 };
}
