// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Soft proofing as the editor holds it (module `proof`): a view of the picture and not part of the edit — on or off,
// and its options, remembered per browser — and the proof for the develop pass.
import type { ColorPacker } from '$lib/color/pack';
import type { PostTable } from '$lib/gpu/develop';
import type { DisplaySpace } from '$lib/types';
import { cachedTable, loadTable, type ProofOptions } from './proofs';

const KEY = 'tonality.proof';

function read(): ProofOptions | null {
	try {
		return JSON.parse(localStorage.getItem(KEY) ?? 'null');
	} catch {
		return null;
	}
}

export class ProofView {
	on = $state(false);
	options = $state<ProofOptions | null>(read());

	set(next: ProofOptions | null) {
		this.options = next;
		try {
			localStorage.setItem(KEY, JSON.stringify(next));
		} catch {
			// A private window: the choice lasts the page.
		}
	}

	/** The soft proof for the develop pass, once its table is here (`ready` is called when it lands); until then, and when off, none. */
	post(packer: ColorPacker, display: DisplaySpace, ready: () => void): PostTable | null {
		const o = this.options;
		if (!this.on || !o?.id) return null;
		loadTable(o, display, ready);
		const t = cachedTable(o, display);
		return t ? { uniform: packer.packProof(display, t.header, o.warn), size: t.header.size, rgba: t.rgba } : null;
	}
}
