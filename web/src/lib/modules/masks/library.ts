// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Masks the models made for a photo (module `masks`; the worker's model_masks.rs): which there are, the faces found,
// and each mask as a texture in the proxy's frame — oriented, before lens correction, like the focus mask. The first
// request for a photo has the worker compute them all, which takes a few seconds (minutes, once, on a new install
// while the models tune themselves to the GPU).
import { api } from '$lib/api';
import { decodeGrey, greyTexture } from '$lib/masks';

export type Face = {
	score: number;
	/** x, y, width, height, as fractions of the photo. */
	bounds: [number, number, number, number];
	/** The subject's right eye, left eye, nose tip, right and left mouth corners. */
	landmarks: [number, number][];
};

/** `airlight`: the light haze tends to, camera RGB (the farthest part of the photo's colour), for haze by distance.
 *  `madeBy`: the models behind each mask (and `faces`), as the panel credits them. */
export type MaskSet = { available: boolean; names: string[]; faces: Face[]; airlight?: [number, number, number] | null; madeBy?: Record<string, string> };

/** The depth mask: near is white. A layer on it selects a band of distance with its `range`. */
export const DEPTH = 'depth';

const NONE: MaskSet = { available: false, names: [], faces: [] };

export class MaskLibrary {
	private set?: Promise<MaskSet>;
	private loading = new Map<string, Promise<GPUTexture>>();
	private loaded = new Map<string, GPUTexture>();
	private decoded = new Map<string, Promise<{ width: number; height: number; data: Uint8Array }>>();

	constructor(
		private device: GPUDevice,
		readonly key: string
	) {}

	/** Which masks this photo has. `available` is false without the models or a GPU. */
	manifest(): Promise<MaskSet> {
		this.set ??= api(`/api/assets/${this.key}/masks`)
			.then((r) => r.json() as Promise<MaskSet>)
			.catch(() => {
				this.set = undefined;
				return NONE;
			});
		return this.set;
	}

	/** A mask, once loaded; `undefined` until then. `load` fetches it. */
	ready(name: string): GPUTexture | undefined {
		return this.loaded.get(name);
	}

	/** Fetch a mask; resolves when `ready(name)` has it. A failure is forgotten, so the next ask tries again. */
	load(name: string): Promise<GPUTexture> {
		let p = this.loading.get(name);
		if (!p) {
			p = api(`/api/assets/${this.key}/masks/${name}`)
				.then((r) => r.arrayBuffer())
				.then((png) => greyTexture(this.device, png, `mask ${name}`))
				.then((t) => {
					this.loaded.set(name, t);
					return t;
				});
			p.catch(() => this.loading.delete(name));
			this.loading.set(name, p);
		}
		return p;
	}

	/** A mask's values on the CPU, 0…255 — to read one point. */
	values(name: string): Promise<{ width: number; height: number; data: Uint8Array }> {
		let p = this.decoded.get(name);
		if (!p) {
			p = api(`/api/assets/${this.key}/masks/${name}`)
				.then((r) => r.arrayBuffer())
				.then(decodeGrey);
			p.catch(() => this.decoded.delete(name));
			this.decoded.set(name, p);
		}
		return p;
	}

	destroy() {
		for (const t of this.loaded.values()) t.destroy();
		this.loaded.clear();
		this.loading.clear();
	}
}
