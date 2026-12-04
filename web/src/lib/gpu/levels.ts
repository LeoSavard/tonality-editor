// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Where the mosaic saturates, for the browser's ingest: a port of `tonality_color::levels` (`TopOfRange`,
// `ingest_clip`) and of `clip_level` in crates/engine/src/ingest.rs. A change to either side is a change to both.
// The arithmetic is rounded to f32 at each step, as the Rust does it, so a sample lands in the same bin.
import type { Mosaic } from './ingest';

const f = Math.fround;
const BINS = 256;
const FLOOR = 0.5;
const SHARE = 0.0005;
const RELIEF = 8;
const DECLARED = f(0.995);
const SHORT_OF_DECLARED = f(0.99);

/** One channel's top of range: `TopOfRange` in tonality-color. */
export class TopOfRange {
	bins = new Uint32Array(BINS);
	counted = 0;
	private readonly span: number;
	private readonly black: number;
	constructor(declared: number, black: number) {
		this.black = black;
		this.span = f(f(declared) - f(black));
	}

	add(sample: number) {
		if (this.span <= 0) return;
		const t = f(f(f(sample) - f(this.black)) / this.span);
		if (Number.isNaN(t) || t < FLOOR) return;
		const at = Math.trunc(f(f(f(t - FLOOR) / f(1 - FLOOR)) * BINS));
		this.bins[Math.min(at, BINS - 1)]++;
		this.counted++;
	}

	threshold(): number {
		if (this.counted === 0) return DECLARED;
		const floorCount = Math.max(f(this.counted * SHARE), 2);
		let top = -1;
		for (let at = BINS - 1; at >= 0; at--)
			if (this.bins[at] >= floorCount) {
				top = at;
				break;
			}
		if (top < 0) return DECLARED;
		const from = Math.max(top - 8, 0);
		const n = Math.max(top - from, 1);
		let sum = 0;
		for (let at = from; at < top; at++) sum = f(sum + this.bins[at]);
		const below = f(sum / n);
		if (top === 0 || this.bins[top] <= f(below * RELIEF)) return DECLARED;
		const t = f(FLOOR + f(f(top / BINS) * (1 - FLOOR)));
		return Math.min(Math.max(t, FLOOR), DECLARED);
	}
}

/** `ingest_clip`: 98 % of where the frame saturates, lowered to a channel that saturates short of declared. */
export function ingestClip(whiteObs: number, thresholds: number[]): number {
	let clip = whiteObs > 0.5 ? Math.min(f(whiteObs * 0.98), f(0.985)) : f(0.985);
	for (const t of thresholds) if (t < SHORT_OF_DECLARED) clip = Math.min(clip, f(0.98 * t));
	return clip;
}

/** `IngestParams.clip` for a mosaic: `clip_level` in ingest.rs. */
export function clipLevel(m: Mosaic): number {
	const tops = m.black.map((b) => new TopOfRange(m.white, b));
	// Samples under the histogram's floor are skipped by an integer test first; `add` still decides.
	const skip = Math.max(Math.min(...m.black.map((b) => Math.trunc(f(b + f(FLOOR * f(m.white - b)))))) - 1, 0);
	let max = 0;
	for (let y = 0; y < m.height; y++) {
		const row = (y % m.period) * 6;
		for (let x = 0; x < m.width; x++) {
			const v = m.data[y * m.width + x];
			if (v > max) max = v;
			if (v > skip) tops[m.pattern[row + (x % m.period)]].add(v);
		}
	}
	const blk = f(Math.min(...m.black));
	const whiteObs = Math.min(f(f(max - blk) / f(m.white - blk)), 1);
	return ingestClip(whiteObs, tops.map((t) => t.threshold()));
}
