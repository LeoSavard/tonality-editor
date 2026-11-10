// SPDX-License-Identifier: Apache-2.0
/**
 * Colour-range layers in the browser (DESIGN.md §15, "Colour ranges"): each layer's selection made by the same
 * Rust the worker runs (`sidecar_color::color_range::select`, through wasm) from the same input — the proxy at
 * `SELECT_SIZE` — and kept as a texture until its range or the white balance
 * it is judged under changes.
 */
import { api } from '$lib/api';
import type { ColorPacker } from '$lib/color/pack';
import { fromHalf } from '$lib/color/transfer';
import type { ColorRange } from '$lib/generated/edit/ColorRange';

/** `color_range::SIZE`: the long edge the selection is computed at. */
export const SELECT_SIZE = 1024;

type Pixels = { width: number; height: number; rgba: Float32Array };

export class ColorSelections {
	private proxy?: Pixels | 'loading';
	private made = new Map<number, { key: string; texture: GPUTexture }>();

	constructor(
		private device: GPUDevice,
		private assetKey: string,
		private packer: ColorPacker
	) {}

	/**
	 * Layer `i`'s selection under the develop uniform the edit packs to, or `undefined` while what it needs loads —
	 * `ready` is called when it lands. `judgedUnder` names what of the edit the selection depends on (its white
	 * balance), so a change there makes it again.
	 */
	texture(i: number, range: ColorRange, uniform: Uint8Array, judgedUnder: string, ready: () => void): GPUTexture | undefined {
		const proxy = this.loadProxy(ready);
		if (!proxy) return undefined;
		const key = JSON.stringify([range, judgedUnder]);
		const had = this.made.get(i);
		if (had?.key === key) return had.texture;
		const sel = this.packer.colorSelect(range, uniform, proxy, null);
		const texture = had?.texture.width === proxy.width && had.texture.height === proxy.height ? had.texture : this.device.createTexture({ label: `colour range ${i}`, size: [proxy.width, proxy.height], format: 'r8unorm', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST });
		if (had && had.texture !== texture) had.texture.destroy();
		this.device.queue.writeTexture({ texture }, sel, { bytesPerRow: proxy.width }, [proxy.width, proxy.height]);
		this.made.set(i, { key, texture });
		return texture;
	}

	private loadProxy(ready: () => void): Pixels | undefined {
		if (this.proxy === 'loading') return undefined;
		if (this.proxy) return this.proxy;
		this.proxy = 'loading';
		api(`/api/assets/${this.assetKey}/proxy?long_edge=${SELECT_SIZE}`)
			.then(async (r) => {
				const [width, height] = [Number(r.headers.get('x-width')), Number(r.headers.get('x-height'))];
				const half = new Uint16Array(await r.arrayBuffer());
				const rgba = new Float32Array(half.length);
				for (let k = 0; k < half.length; k++) rgba[k] = fromHalf(half[k]);
				this.proxy = { width, height, rgba };
				ready();
			})
			.catch(() => (this.proxy = undefined));
		return undefined;
	}
}
