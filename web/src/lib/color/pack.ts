// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The Rust colour maths (crates/color) running as WebAssembly. Same code the worker uses for export.
import wasmUrl from './tonality_color.wasm?url';
import type { ColorRange } from '$lib/generated/edit/ColorRange';
import type { LookLut } from '$lib/generated/edit/LookLut';
import type { Need } from '$lib/generated/edit/Need';
import type { LutTable } from '$lib/modules/luts/luts';
import type { CameraColor, DisplaySpace, EditParams, Frame, Geometry, Gradient, Lens, LensProfile, MaskEdge, SourceKind } from '$lib/types';
import type { SlideModel } from '$lib/generated/stock/SlideModel';
import type { StockModel } from '$lib/generated/stock/StockModel';

/** Mirrors `tonality_color::params::EdgePlan`: the mask edge passes for one mask size. */
export type EdgePlan = { scale: number; small: [number, number]; radius: number; threshold: number; ramp: number };

type Exports = {
	memory: WebAssembly.Memory;
	sc_alloc(len: number): number;
	sc_free(ptr: number, len: number): void;
	sc_pack(ptr: number, len: number): number;
	sc_pack_lens(ptr: number, len: number): number;
	sc_geometry(ptr: number, len: number): number;
	sc_geometry_fit(ptr: number, len: number): number;
	sc_upright(ptr: number, len: number): number;
	sc_default_edit(): number;
	sc_needs(ptr: number, len: number): number;
	sc_without(ptr: number, len: number): number;
	sc_last_error(): number;
	sc_develop_uniform_bytes(): number;
	sc_camera_tone_map_version(): number;
	sc_white_from_neutral(ptr: number, len: number): number;
	sc_noise_model(ptr: number, len: number): number;
	sc_source_color(ptr: number, len: number): number;
	sc_camera_color(ptr: number, len: number): number;
	sc_dng_head_bytes(): number;
	sc_dng_color(ptr: number, len: number): number;
	sc_mask_edge(ptr: number, len: number): number;
	sc_pack_look(ptr: number, len: number): number;
	sc_pack_depth(ptr: number, len: number): number;
	sc_pack_proof(ptr: number, len: number): number;
	sc_gradient(ptr: number, len: number): number;
	sc_color_select(req: number, reqLen: number, uniform: number, uniformLen: number, pixels: number, pixelsLen: number, mask: number, maskLen: number): number;
};

/**
 * `masks` are the develop pass's mask uniforms (`DevelopPass.setMasks`), texture `i` being `edit.masks[i]`'s;
 * `maskCurves` the layers' curves, a 4,096-entry row each.
 */
export type Packed = {
	uniform: Uint8Array;
	lut: Float32Array;
	temperatureK: number;
	tint: number;
	masks: Uint8Array;
	maskCurves: Float32Array;
	monoLut: Float32Array;
	/** The camera profile pass (`DevelopPass.setProfile`), when the edit renders with the file's profile. */
	profile: ProfilePass | null;
	/** The defringe pass's uniform (`DevelopPass.setDefringe`), when the edit takes fringes out. */
	defringe: Uint8Array | null;
	/** The channels' pass's uniform (`DevelopPass.setChannels`), when the edit moves a channel or turns one off. */
	channels: Uint8Array | null;
	/** A colour stock's layer responses over the colour cube (module `film`); empty unless one is being rendered. */
	slideExposure: Float32Array;
};

/** `tonality_color::params::ProfilePass`: the pass's uniform and its HueSatMap and LookTable, four floats an entry. */
export type ProfilePass = { uniform: Uint8Array; hueSat: Float32Array; look: Float32Array };

/** `DevelopParams` (crates/color/src/params.rs). Checked against the wasm on load, so a
 *  struct that grew on one side fails here, by name, rather than as a garbled render. */
export const DEVELOP_UNIFORM_BYTES = 688;
const MASK_UNIFORM_BYTES = 1696;
const EMPTY = new Float32Array(0);
const LUT = 4096;
const MAX_MASKS = 8;

export class ColorPacker {
	private constructor(private x: Exports) {}

	static async load(): Promise<ColorPacker> {
		const { instance } = await WebAssembly.instantiateStreaming(fetch(wasmUrl), {});
		const x = instance.exports as unknown as Exports;
		const bytes = x.sc_develop_uniform_bytes();
		if (bytes !== DEVELOP_UNIFORM_BYTES) throw new Error(`The develop uniform is ${bytes} bytes in the colour maths but ${DEVELOP_UNIFORM_BYTES} here: rebuild the wasm (npm run generate).`);
		return new ColorPacker(x);
	}

	private framed(ptr: number): Uint8Array {
		const view = new DataView(this.x.memory.buffer);
		const len = view.getUint32(ptr, true);
		return new Uint8Array(this.x.memory.buffer, ptr + 4, len).slice();
	}

	defaultEdit(): EditParams {
		return JSON.parse(new TextDecoder().decode(this.framed(this.x.sc_default_edit())));
	}

	/**
	 * Whether `edit` has the tone map a file carries (Apple's ProRAW) applied: as it says, else on from the process
	 * version `EditParams::camera_tone_map` names, off for an edit from before. Nothing for a file without one.
	 */
	cameraToneMap(edit: EditParams): boolean {
		return edit.cameraToneMap ?? edit.processVersion >= this.x.sc_camera_tone_map_version();
	}

	/**
	 * Lens-pass uniforms for the proxy (`frame`, already oriented by `flip`), or `undefined` when the strengths
	 * leave nothing to correct. `sensorAspect` is width ÷ height before orientation.
	 */
	packLens(profile: LensProfile, lens: Lens, sensorAspect: number, frame: [number, number], flip: number): Uint8Array | undefined {
		const input = new TextEncoder().encode(JSON.stringify({ profile, lens, sensorAspect, frame, flip }));
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(this.x.sc_pack_lens(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		return out.length ? out : undefined;
	}

	private call(fn: (ptr: number, len: number) => number, request: unknown): Uint8Array {
		const input = new TextEncoder().encode(JSON.stringify(request));
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(fn(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		if (out.length === 0) throw new Error(new TextDecoder().decode(this.framed(this.x.sc_last_error())));
		return out;
	}

	/** The geometry's map and outline over a picture of `size` pixels (`tonality_color::geometry::frame`). */
	frame(geometry: Geometry, size: [number, number]): Frame {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_geometry, { geometry, size })));
	}

	/** `geometry` with its crop fitted after a change from `before` (`tonality_color::geometry::fit`). */
	fit(geometry: Geometry, before: Geometry, size: [number, number]): Geometry {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_geometry_fit, { geometry, before, size })));
	}

	/**
	 * `geometry` stood up by the photo's own lines (`tonality_color::upright::solve`): `lum` is the picture's
	 * luminance at `lumSize`, `focal` the lens in picture diagonals when known. Null when the photo hasn't the
	 * straight lines `mode` needs.
	 */
	upright(geometry: Geometry, size: [number, number], lum: Float32Array, lumSize: [number, number], mode: 'level' | 'vertical' | 'full', focal: number | null): Geometry | null {
		try {
			return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_upright, { geometry, size, lum: Array.from(lum, (v) => Math.round(v * 1e4) / 1e4), lumSize, mode, focal })));
		} catch {
			return null;
		}
	}

	/** A gradient layer's uniform for a mask `size` pixels big (`Gradient::uniform`, 48 bytes). */
	gradientUniform(gradient: Gradient, size: [number, number]): Uint8Array {
		return this.call(this.x.sc_gradient, { gradient, size });
	}

	/** A mask edge's passes for a mask `size` pixels big (`MaskEdge::plan`); null when it is too narrow to show. */
	edgePlan(edge: MaskEdge, size: [number, number]): EdgePlan | null {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_mask_edge, { edge, size })));
	}

	/**
	 * A colour-range layer's selection (`color_range::select`), one byte a pixel at the proxy's size: `proxy` is its
	 * camera RGB, `uniform` the develop uniform the edit packs to, `within` the model mask it is limited to.
	 */
	colorSelect(range: ColorRange, uniform: Uint8Array, proxy: { width: number; height: number; rgba: Float32Array }, within: { width: number; height: number; bytes: Uint8Array } | null): Uint8Array {
		const req = new TextEncoder().encode(JSON.stringify({ range, width: proxy.width, height: proxy.height, maskWidth: within?.width ?? 0, maskHeight: within?.height ?? 0 }));
		const px = new Uint8Array(proxy.rgba.buffer, proxy.rgba.byteOffset, proxy.rgba.byteLength);
		const parts = [req, uniform, px, within?.bytes ?? new Uint8Array(0)];
		const ptrs = parts.map((p) => {
			const ptr = this.x.sc_alloc(Math.max(p.length, 1));
			new Uint8Array(this.x.memory.buffer, ptr, p.length).set(p);
			return ptr;
		});
		const out = this.framed(this.x.sc_color_select(ptrs[0], req.length, ptrs[1], uniform.length, ptrs[2], px.length, ptrs[3], parts[3].length));
		parts.forEach((p, k) => this.x.sc_free(ptrs[k], Math.max(p.length, 1)));
		if (out.length === 0) throw new Error(new TextDecoder().decode(this.framed(this.x.sc_last_error())));
		return out;
	}

	/** The LUT pass's uniform (128 bytes) for develop's output in `display`, or `undefined` when the amount leaves nothing to do. */
	packLook(lut: LookLut, display: DisplaySpace, header: LutTable['header']): Uint8Array | undefined {
		const input = new TextEncoder().encode(JSON.stringify({ lut, display, header }));
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(this.x.sc_pack_look(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		return out.length ? out.slice() : undefined;
	}

	/** The depth passes' uniform (64 bytes) for the proxy, or `undefined` when the edit neither blurs nor hazes (module `depth`). */
	packDepth(edit: EditParams, airlight: [number, number, number], frame: [number, number]): Uint8Array | undefined {
		const input = new TextEncoder().encode(JSON.stringify({ edit, airlight, frame }));
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(this.x.sc_pack_depth(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		return out.length ? out.slice() : undefined;
	}

	/** A soft proof's uniform for the LUT pass (`lut::proof_uniform`), with the gamut warning painted when `warn`. */
	packProof(display: DisplaySpace, header: LutTable['header'], warn: boolean): Uint8Array {
		return this.call(this.x.sc_pack_proof, { display, header, warn }).slice();
	}

	/** The temperature and tint under which `neutral`, a camera RGB, is grey: the white balance eyedropper. */
	/** What the edit needs beyond the core (`EditParams::needs`). */
	needs(edit: EditParams): Need[] {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_needs, edit)));
	}

	/** The edit without what is missing (`EditParams::without`): what to go on editing from instead of loading it. */
	without(edit: EditParams, missing: Need[]): EditParams {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_without, { edit, missing })));
	}

	/** The noise model of a luminance image (`tonality_color::noise::estimate`), or null when it has too few flat
	 *  levels to fit one: what the preview's denoise stabilizes with, as the worker's does. */
	noiseModel(lum: Float32Array, w: number, h: number): { gain: number; read: number } | null {
		const input = new Uint8Array(8 + lum.byteLength);
		const head = new DataView(input.buffer);
		head.setUint32(0, w, true);
		head.setUint32(4, h, true);
		input.set(new Uint8Array(lum.buffer, lum.byteOffset, lum.byteLength), 8);
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(this.x.sc_noise_model(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		return out.length ? JSON.parse(new TextDecoder().decode(out)) : null;
	}

	whiteFromNeutral(camera: CameraColor, neutral: [number, number, number]): { temperatureK: number; tint: number } {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_white_from_neutral, { camera, neutral })));
	}

	/** The colour model of a developed photo in `space`, for one the browser decoded itself
	 *  (`tonality_color::camera::SourceSpace::camera_color`, the same one the worker gives a JPEG). */
	sourceColor(space: 'srgb' | 'display-p3' | 'adobe-rgb'): CameraColor {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_source_color, space)));
	}

	/** The colour model of a RAW the browser decoded, from the colour data LibRaw read (`LibrawColor`): the same
	 *  mapping the server applies to the same file (`tonality_color::camera::LibrawColor::camera_color`). */
	cameraColor(libraw: unknown): CameraColor {
		return JSON.parse(new TextDecoder().decode(this.call(this.x.sc_camera_color, libraw)));
	}

	/**
	 * What a mosaic DNG's own tags add to the colour model LibRaw reads from it, each as the server reads it
	 * (`tonality_color::dng::stated`): the camera profile it carries and the gain it states if Tonalité's phone made it.
	 * The colour maths' memory never shrinks, so it is given the file's first megabyte, then only the byte ranges it
	 * asks for beside it, rather than all of the file: some 120 KB more of a 47 MB DNG whose converter put the original
	 * RAW it embeds before the profile.
	 */
	dngColor(bytes: ArrayBuffer): Pick<CameraColor, 'profile' | 'baselineExposure'> {
		const ranges: [number, number][] = [[0, Math.min(bytes.byteLength, this.x.sc_dng_head_bytes())]];
		for (;;) {
			// `[u32 the file's length][u32 parts][(u32 offset, u32 length) for each][their bytes]` (`sc_dng_color`).
			const index = 8 + 8 * ranges.length;
			const total = ranges.reduce((sum, [, n]) => sum + n, index);
			const ptr = this.x.sc_alloc(total);
			const head = new DataView(this.x.memory.buffer, ptr, index);
			head.setUint32(0, bytes.byteLength, true);
			head.setUint32(4, ranges.length, true);
			let at = ptr + index;
			ranges.forEach(([offset, n], k) => {
				head.setUint32(8 + 8 * k, offset, true);
				head.setUint32(12 + 8 * k, n, true);
				new Uint8Array(this.x.memory.buffer, at, n).set(new Uint8Array(bytes, offset, n));
				at += n;
			});
			const out = this.framed(this.x.sc_dng_color(ptr, total));
			this.x.sc_free(ptr, total);
			if (out.length === 0) throw new Error(new TextDecoder().decode(this.framed(this.x.sc_last_error())));
			const answer = JSON.parse(new TextDecoder().decode(out));
			if (!answer.needs) return answer;
			// Given what it asked for, it answers: a second request would be a fault, not more of the file to read.
			if (ranges.length > 1) throw new Error('the DNG reader asked twice for more of the file');
			ranges.push(...(answer.needs as [number, number][]));
		}
	}

	/** `source` picks the develop pass's tone path: sensor light, or a picture a camera or app already rendered.
	 *  `provided` is what the editor provides beyond the core (`tonality_color::params::Provided`): the model masks'
	 *  textures (module `masks`), the stock the edit's black and white names, or the colour stock its film rendering
	 *  names, when it is in hand (module `film`). */
	pack(edit: EditParams, camera: CameraColor, source: SourceKind, display: DisplaySpace, provided: { modelMasks?: boolean; stock?: StockModel | null; slide?: SlideModel | null } = {}): Packed {
		const input = new TextEncoder().encode(JSON.stringify({ edit, camera, source, display, provided }));
		const ptr = this.x.sc_alloc(input.length);
		new Uint8Array(this.x.memory.buffer, ptr, input.length).set(input);
		const out = this.framed(this.x.sc_pack(ptr, input.length));
		this.x.sc_free(ptr, input.length);
		if (out.length === 0) throw new Error(new TextDecoder().decode(this.framed(this.x.sc_last_error())));
		const lutBytes = 4096 * 4;
		const U = DEVELOP_UNIFORM_BYTES;
		const view = new DataView(out.buffer, out.byteOffset);
		// Length-prefixed parts close the stream: black and white's table, the camera profile pass, defringe, a
		// colour stock's exposures, the channels' pass.
		let at = U + 16 + lutBytes + MASK_UNIFORM_BYTES + MAX_MASKS * LUT * 4;
		const table = () => {
			const floats = view.getUint32(at, true);
			const start = at + 4;
			at = start + floats * 4;
			return floats ? new Float32Array(out.slice(start, at).buffer) : EMPTY;
		};
		const monoLut = table();
		const profileBytes = view.getUint32(at, true);
		let profile: ProfilePass | null = null;
		at += 4;
		if (profileBytes) {
			const uniform = out.slice(at, at + profileBytes);
			at += profileBytes;
			profile = { uniform, hueSat: table(), look: table() };
		}
		const defringeBytes = view.getUint32(at, true);
		const defringe = defringeBytes ? out.slice(at + 4, at + 4 + defringeBytes) : null;
		at += 4 + defringeBytes;
		const slideExposure = table();
		const channelBytes = view.getUint32(at, true);
		const channels = channelBytes ? out.slice(at + 4, at + 4 + channelBytes) : null;
		return {
			uniform: out.slice(0, U),
			lut: new Float32Array(out.slice(U, U + lutBytes).buffer),
			temperatureK: view.getFloat64(U + lutBytes, true),
			tint: view.getFloat64(U + 8 + lutBytes, true),
			masks: out.slice(U + 16 + lutBytes, U + 16 + lutBytes + MASK_UNIFORM_BYTES),
			maskCurves: new Float32Array(out.slice(U + 16 + lutBytes + MASK_UNIFORM_BYTES, U + 16 + lutBytes + MASK_UNIFORM_BYTES + MAX_MASKS * LUT * 4).buffer),
			monoLut,
			profile,
			defringe,
			channels,
			slideExposure
		};
	}
}
