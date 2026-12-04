// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The browser's clip level (web/src/lib/gpu/levels.ts) on the synthetic mosaic `clip_level_matches_the_browser`
// in crates/engine/src/ingest.rs builds, which asserts the same numbers. Run with Node 22.18 or later (it strips
// the TypeScript types itself):  node web/scripts/levels-check.mjs
import { clipLevel } from '../src/lib/gpu/levels.ts';

/** A 512 × 512 RGGB frame over the whole range, its greens stopping at `greenCeiling` and its red and blue at
 * declared: each sample a ramp plus a hash, so nothing piles up but the clipping. */
function mosaic(greenCeiling) {
	const [w, h, black, white] = [512, 512, 512, 16383];
	const data = new Uint16Array(w * h);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) {
			const i = y * w + x;
			const hash = ((Math.imul(i, 2654435761) >>> 0) % 1000) / 1000;
			const level = black + (white - black) * Math.min(1.2 * ((x + y) / (w + h) + 0.1 * hash), 1);
			const green = (x + y) % 2 === 1;
			data[i] = Math.round(green ? Math.min(level, greenCeiling) : level);
		}
	const pattern = Array.from({ length: 36 }, (_, k) => [[0, 1], [3, 2]][Math.floor(k / 6) % 2][(k % 6) % 2]);
	return { width: w, height: h, data, black: [black, black, black, black], white, pattern, period: 2, flip: 0 };
}

const cases = { declared: clipLevel(mosaic(16383)), d7000: clipLevel(mosaic(15800)) };
console.log(JSON.stringify(cases));
if (Math.abs(cases.declared - 0.98) > 1e-6) throw new Error(`declared: ${cases.declared}`);
if (cases.d7000 !== Math.fround(0.94363284)) throw new Error(`d7000: ${cases.d7000}`);
