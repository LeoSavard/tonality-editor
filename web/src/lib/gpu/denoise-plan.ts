// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The arithmetic of the preview's noise reduction (`./denoise`), apart from the GPU so Node can test it: the worker's
// band constants (`crates/engine/src/detail.rs`), the thresholds it derives from them, and the tiling.

/** `tonality_engine::detail::BAND_NOISE`: the noise each à-trous band keeps of unit white noise. */
export const BAND_NOISE = [0.889, 0.2, 0.086, 0.041, 0.02];
/** `CHROMA_NOISE`: chroma noise against luminance noise in the opponent channels. */
export const CHROMA_NOISE = 2.45;
/** Inner tile and margin, in proxy pixels: the margin covers the bands' reach, 2·(1 + 2 + 4 + 8 + 16) = 62. */
export const TILE = 768;
export const MARGIN = 64;
/** The tiles that cover `w × h`: each inner rectangle, and the rectangle read around it (the margin, clipped). */
export function tiles(w: number, h: number, tile = TILE, margin = MARGIN) {
	const out: { x: number; y: number; w: number; h: number; rx: number; ry: number; rw: number; rh: number }[] = [];
	for (let y = 0; y < h; y += tile)
		for (let x = 0; x < w; x += tile) {
			const iw = Math.min(tile, w - x), ih = Math.min(tile, h - y);
			const rx = Math.max(0, x - margin), ry = Math.max(0, y - margin);
			out.push({ x, y, w: iw, h: ih, rx, ry, rw: Math.min(w, x + iw + margin) - rx, rh: Math.min(h, y + ih + margin) - ry });
		}
	return out;
}

/** The thresholds one band soft-thresholds at (`Detail::denoise`): luminance at full strength (the strength map
 *  scales it per pixel) and chroma. */
export function bandThresholds(sigma: number, chroma: number, band: number): [number, number] {
	const t = sigma * BAND_NOISE[band];
	const kc = (4 * Math.min(100, Math.max(0, chroma))) / 100;
	return [3 * t, kc * t * CHROMA_NOISE];
}
