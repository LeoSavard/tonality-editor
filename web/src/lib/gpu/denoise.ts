// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Noise reduction over the whole preview (the owner, 2026-11-21: it showed in the loupe only). The worker's own
// passes (`crates/engine/src/detail.rs`, `Detail::denoise`): variance-stabilized opponent channels, five à-trous
// bands soft-thresholded against the noise level, back to linear RGB — run in the browser over the proxy, before
// the lens pass and develop, as early as the server runs it.
//
// Compute kept in bounds: it runs when the noise settings, the proxy or its retouch spots change, never per frame,
// and not at all when both amounts are 0; it works in tiles of 768 px with a 64 px margin (the five bands reach
// 62 px), so its working textures stay near 64 MB whatever the proxy's size. The noise level is measured once per
// proxy, on the proxy itself, the way the worker measures it on the full image (`Detail::noise`): the median
// absolute finest detail of a centre tile. Measured on the proxy it is the proxy's noise, so the same thresholds
// do at the proxy's scale what the export does at full size.
import toOpponentWgsl from './wgsl/detail_to_opponent.wgsl?raw';
import fromOpponentWgsl from './wgsl/detail_from_opponent.wgsl?raw';
import blurWgsl from './wgsl/detail_atrous_blur.wgsl?raw';
import shrinkWgsl from './wgsl/detail_shrink.wgsl?raw';
import bandWgsl from './wgsl/detail_detail_band.wgsl?raw';

import { BAND_NOISE, MARGIN, TILE, bandThresholds, tiles } from './denoise-plan';

/** Where the worker measures: a centre tile of up to this many pixels a side. */
const MEASURE = 512;

/** Half-float to float, for reading the measured band back. */
function f16(h: number): number {
	const s = h & 0x8000 ? -1 : 1, e = (h >> 10) & 0x1f, f = h & 0x3ff;
	if (e === 0) return s * 2 ** -14 * (f / 1024);
	if (e === 31) return f ? NaN : s * Infinity;
	return s * 2 ** (e - 15) * (1 + f / 1024);
}

type Params = { w: number; h: number; step?: number; axis?: number; a?: number; b?: number; c?: number; d?: number };

/** The photo's noise as the preview measured it: the model it stabilizes with (σ² = gain·y + read, the generalized
 *  Anscombe transform and its unbiased inverse), or none (the fixed transform), and the noise level under it. */
export type Noise = { model: { gain: number; read: number } | null; sigma: number };

/** The stabilization's part of `DetailParams` for `to_opponent` and `from_opponent` (`Stabilization::params`). */
const stab = (n: Pick<Noise, 'model'>) => (n.model ? { a: n.model.gain, b: n.model.read, c: 1 } : {});

export class DenoisePass {
	private ubos: GPUBuffer[] = [];
	private work?: { size: number; tex: GPUTexture[] };
	private strength: GPUTexture;

	private constructor(
		private device: GPUDevice,
		private toOpp: GPUComputePipeline,
		private fromOpp: GPUComputePipeline,
		private blur: GPUComputePipeline,
		private shrink: GPUComputePipeline,
		private band: GPUComputePipeline
	) {
		this.strength = device.createTexture({ label: 'denoise strength', size: [1, 1], format: 'rgba32float', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST });
	}

	static async create(device: GPUDevice): Promise<DenoisePass> {
		const make = async (label: string, code: string) => {
			const module = device.createShaderModule({ label, code });
			const errors = (await module.getCompilationInfo()).messages.filter((m) => m.type === 'error');
			if (errors.length) throw new Error(`${label}: ${errors.map((e) => `${e.lineNum}:${e.linePos} ${e.message}`).join('; ')}`);
			return device.createComputePipelineAsync({ label, layout: 'auto', compute: { module, entryPoint: 'main' } });
		};
		const [a, b, c, d, e] = await Promise.all([
			make('denoise to opponent', toOpponentWgsl),
			make('denoise from opponent', fromOpponentWgsl),
			make('denoise à-trous blur', blurWgsl),
			make('denoise shrink', shrinkWgsl),
			make('denoise band', bandWgsl)
		]);
		return new DenoisePass(device, a, b, c, d, e);
	}

	/** The `i`th uniform buffer, written with `DetailParams` (32 bytes: size, step, axis, a, b, c, d). */
	private params(i: number, p: Params): GPUBuffer {
		while (this.ubos.length <= i) this.ubos.push(this.device.createBuffer({ label: 'denoise params', size: 32, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST }));
		const v = new DataView(new ArrayBuffer(32));
		v.setUint32(0, p.w, true);
		v.setUint32(4, p.h, true);
		v.setUint32(8, p.step ?? 0, true);
		v.setUint32(12, p.axis ?? 0, true);
		v.setFloat32(16, p.a ?? 0, true);
		v.setFloat32(20, p.b ?? 0, true);
		v.setFloat32(24, p.c ?? 0, true);
		v.setFloat32(28, p.d ?? 0, true);
		this.device.queue.writeBuffer(this.ubos[i], 0, v.buffer);
		return this.ubos[i];
	}

	private dispatch(enc: GPUCommandEncoder, pipe: GPUComputePipeline, ubo: GPUBuffer, views: GPUTextureView[], w: number, h: number) {
		const bind = this.device.createBindGroup({
			layout: pipe.getBindGroupLayout(0),
			entries: [{ binding: 0, resource: { buffer: ubo } }, ...views.map((v, i) => ({ binding: i + 1, resource: v }))]
		});
		const pass = enc.beginComputePass();
		pass.setPipeline(pipe);
		pass.setBindGroup(0, bind);
		pass.dispatchWorkgroups(Math.ceil(w / 16), Math.ceil(h / 16));
		pass.end();
	}

	/** Working textures for a tile of up to `size` a side: the source, five float ones, the result. */
	private workFor(size: number) {
		if (this.work && this.work.size >= size) return this.work.tex;
		this.work?.tex.forEach((t) => t.destroy());
		const make = (format: GPUTextureFormat, label: string, copy = false, clear = false) =>
			this.device.createTexture({
				label,
				size: [size, size],
				format,
				usage:
					GPUTextureUsage.STORAGE_BINDING |
					GPUTextureUsage.TEXTURE_BINDING |
					(copy ? GPUTextureUsage.COPY_SRC | GPUTextureUsage.COPY_DST : 0) |
					// The accumulators are cleared to 0 for each tile, by a render pass's clear.
					(clear ? GPUTextureUsage.RENDER_ATTACHMENT : 0)
			});
		const tex = [
			make('rgba16float', 'denoise tile in', true),
			make('rgba32float', 'denoise fine'),
			make('rgba32float', 'denoise tmp'),
			make('rgba32float', 'denoise coarse'),
			make('rgba32float', 'denoise acc a', false, true),
			make('rgba32float', 'denoise acc b', false, true),
			make('rgba16float', 'denoise tile out', true)
		];
		this.work = { size, tex };
		return tex;
	}

	/** `rgba16float` texels of `tex` (`w × h` from its origin) read back as floats, four per pixel. */
	private async readHalf(tex: GPUTexture, w: number, h: number): Promise<Float32Array> {
		const row = Math.ceil((w * 8) / 256) * 256;
		const buf = this.device.createBuffer({ label: 'denoise read', size: row * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
		const enc = this.device.createCommandEncoder({ label: 'denoise read' });
		enc.copyTextureToBuffer({ texture: tex }, { buffer: buf, bytesPerRow: row }, [w, h]);
		this.device.queue.submit([enc.finish()]);
		await buf.mapAsync(GPUMapMode.READ);
		const u16 = new Uint16Array(buf.getMappedRange());
		const out = new Float32Array(w * h * 4);
		for (let y = 0; y < h; y++) for (let i = 0; i < w * 4; i++) out[y * w * 4 + i] = f16(u16[(y * row) / 2 + i]);
		buf.unmap();
		buf.destroy();
		return out;
	}

	/**
	 * The proxy's noise, measured as the worker measures the photo's (`Detail::noise`): on a centre tile, the noise
	 * model of its luminance (`estimate`, the WebAssembly build of `tonality_color::noise::estimate`), then the
	 * noise level under that model's transform — the median absolute finest-band detail over the band's own noise.
	 */
	async measure(input: GPUTexture, estimate: (lum: Float32Array, w: number, h: number) => Noise['model']): Promise<Noise> {
		const w = Math.min(MEASURE, input.width), h = Math.min(MEASURE, input.height);
		const [src, fine, tmp, coarse] = this.workFor(Math.max(w, h, TILE + 2 * MARGIN));
		const copy = this.device.createCommandEncoder({ label: 'denoise measure tile' });
		copy.copyTextureToTexture({ texture: input, origin: [(input.width - w) >> 1, (input.height - h) >> 1] }, { texture: src }, [w, h]);
		this.device.queue.submit([copy.finish()]);
		const rgba = await this.readHalf(src, w, h);
		const lum = new Float32Array(w * h);
		for (let i = 0; i < w * h; i++) lum[i] = (rgba[i * 4] + rgba[i * 4 + 1] + rgba[i * 4 + 2]) / 3;
		const model = estimate(lum, w, h);
		const bandTex = this.device.createTexture({ label: 'denoise measured band', size: [w, h], format: 'rgba16float', usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.COPY_SRC });
		const enc = this.device.createCommandEncoder({ label: 'denoise measure' });
		this.dispatch(enc, this.toOpp, this.params(0, { w, h, ...stab({ model }) }), [src.createView(), fine.createView()], w, h);
		this.dispatch(enc, this.blur, this.params(1, { w, h, step: 1, axis: 0 }), [fine.createView(), tmp.createView()], w, h);
		this.dispatch(enc, this.blur, this.params(2, { w, h, step: 1, axis: 1 }), [tmp.createView(), coarse.createView()], w, h);
		this.dispatch(enc, this.band, this.params(3, { w, h }), [fine.createView(), coarse.createView(), bandTex.createView()], w, h);
		this.device.queue.submit([enc.finish()]);
		const band = await this.readHalf(bandTex, w, h);
		bandTex.destroy();
		const d = new Float32Array(w * h);
		for (let i = 0; i < w * h; i++) d[i] = band[i * 4];
		d.sort();
		return { model, sigma: Math.max(d[d.length >> 1] / 0.6745 / BAND_NOISE[0], 1e-5) };
	}

	/** Denoise `input` into `output` (same size, `rgba16float` with storage binding): luminance and chroma 0…100,
	 *  under the noise `measure` found. Tile by tile; each tile's margin is read and thrown away. */
	run(input: GPUTexture, output: GPUTexture, luminance: number, chroma: number, noise: Noise) {
		const sigma = noise.sigma;
		const [src, fineA, tmp, coarseA, accA, accB, out] = this.workFor(TILE + 2 * MARGIN);
		this.device.queue.writeTexture({ texture: this.strength }, new Float32Array([Math.min(100, Math.max(0, luminance)) / 100, 0, 0, 1]), { bytesPerRow: 16 }, [1, 1]);
		for (const t of tiles(input.width, input.height)) {
			const { rw: w, rh: h } = t;
			const enc = this.device.createCommandEncoder({ label: 'denoise tile' });
			enc.copyTextureToTexture({ texture: input, origin: [t.rx, t.ry] }, { texture: src }, [w, h]);
			let u = 0;
			this.dispatch(enc, this.toOpp, this.params(u++, { w, h, ...stab(noise) }), [src.createView(), fineA.createView()], w, h);
			let fine = fineA, coarse = coarseA, accIn = accA, accOut = accB;
			// The details accumulate from 0 (`shrink` adds to what it reads): the worker's are new textures, these
			// are the last tile's, so they are cleared.
			enc.beginRenderPass({ colorAttachments: [{ view: accIn.createView(), loadOp: 'clear', clearValue: [0, 0, 0, 0], storeOp: 'store' }] }).end();
			for (let j = 0; j < BAND_NOISE.length; j++) {
				const step = 1 << j;
				this.dispatch(enc, this.blur, this.params(u++, { w, h, step, axis: 0 }), [fine.createView(), tmp.createView()], w, h);
				this.dispatch(enc, this.blur, this.params(u++, { w, h, step, axis: 1 }), [tmp.createView(), coarse.createView()], w, h);
				const [a, b] = bandThresholds(sigma, chroma, j);
				this.dispatch(enc, this.shrink, this.params(u++, { w, h, a, b }), [fine.createView(), coarse.createView(), accIn.createView(), accOut.createView(), this.strength.createView()], w, h);
				[accIn, accOut] = [accOut, accIn];
				[fine, coarse] = [coarse, fine];
			}
			this.dispatch(enc, this.fromOpp, this.params(u++, { w, h, ...stab(noise) }), [fine.createView(), accIn.createView(), out.createView()], w, h);
			enc.copyTextureToTexture({ texture: out, origin: [t.x - t.rx, t.y - t.ry] }, { texture: output, origin: [t.x, t.y] }, [t.w, t.h]);
			this.device.queue.submit([enc.finish()]);
		}
	}

	/** A texture the pass can write, the size of `like`. */
	target(like: GPUTexture, label: string): GPUTexture {
		return this.device.createTexture({
			label,
			size: [like.width, like.height],
			format: 'rgba16float',
			usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST
		});
	}
}
