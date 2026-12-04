// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Where a heal or a clone takes its patch from: pure arithmetic on a luminance image, tested in retouch.test.mjs.

/**
 * Of the places two to four radii away from `p` (0…1 of the picture), inside it, the one whose surroundings — rings
 * of log luminance around it — are most like the target's, so the edge the patch blends into is the same kind of
 * surface. `r` is the spot's radius as a share of the long edge; `lum` is `w × h` log luminance, row by row.
 */
export function chooseSource(lum: ArrayLike<number>, [w, h]: [number, number], p: [number, number], r: number): [number, number] {
	const long = Math.max(w, h);
	const at = (x: number, y: number) => lum[Math.min(h - 1, Math.max(0, Math.round(y))) * w + Math.min(w - 1, Math.max(0, Math.round(x)))];
	const rings = (cx: number, cy: number) => {
		const v: number[] = [];
		for (const k of [1.2, 1.45, 1.7])
			for (let a = 0; a < 24; a++) {
				const t = (a / 24) * 2 * Math.PI;
				v.push(at(cx + Math.cos(t) * k * r * long, cy + Math.sin(t) * k * r * long));
			}
		return v;
	};
	const [tx, ty] = [p[0] * w, p[1] * h];
	const target = rings(tx, ty);
	let best: [number, number] = [p[0] + 2.5 * r * (long / w), p[1]];
	let bestScore = Infinity;
	for (const d of [2.2, 2.8, 3.6])
		for (let a = 0; a < 24; a++) {
			const t = (a / 24) * 2 * Math.PI;
			const [cx, cy] = [tx + Math.cos(t) * d * r * long, ty + Math.sin(t) * d * r * long];
			const reach = 1.8 * r * long;
			if (cx < reach || cy < reach || cx > w - reach || cy > h - reach) continue;
			const c = rings(cx, cy);
			const score = c.reduce((s, v, i) => s + Math.abs(v - target[i]), 0) / c.length;
			if (score < bestScore) [bestScore, best] = [score, [cx / w, cy / h]];
		}
	return best;
}
