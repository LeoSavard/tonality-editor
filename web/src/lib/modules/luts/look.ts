// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The edit's LUT as the develop pass takes it (module `luts`).
import type { ColorPacker } from '$lib/color/pack';
import type { PostTable } from '$lib/gpu/develop';
import type { DisplaySpace, EditParams } from '$lib/types';
import { cachedTable, loadTable } from './luts';

/** The edit's LUT for the develop pass, once its table is here (`ready` is called when it lands); until then, and for none, no look. */
export function lookFor(l: EditParams['lut'], packer: ColorPacker, display: DisplaySpace, ready: () => void): PostTable | null {
	if (!l) return null;
	loadTable(l.id, ready);
	const t = cachedTable(l.id);
	const uniform = t && packer.packLook(l, display, t.header);
	return t && uniform ? { uniform, size: t.header.size, rgba: t.rgba } : null;
}
