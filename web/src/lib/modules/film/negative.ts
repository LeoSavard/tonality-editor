// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A film negative (`tonality_color::params::Negative`), as the editor needs it outside develop: inverting a
// sampled camera colour the way develop does, and the starting base and balance when one is turned on.
import type { EditParams } from '$lib/generated/edit/EditParams';
import type { Negative } from '$lib/generated/edit/Negative';

/** `tonality_color::params::NEGATIVE_SCALE`. */
const NEGATIVE_SCALE = 0.0018;

/** A camera colour of the negative as develop inverts it (`Negative::invert`). */
export function invertNegative(c: [number, number, number], n: Negative): [number, number, number] {
	const g = 1 / Math.min(3, Math.max(0.2, n.gamma));
	return c.map((v, k) => Math.max(0, (Math.max(n.base[k], 1e-6) / Math.max(v, 1e-6 * Math.max(n.base[k], 1e-6))) ** g - 1) * NEGATIVE_SCALE) as [number, number, number];
}

/**
 * Where a negative starts, from the source's camera RGB: the clearest film in the frame as its base (each channel's
 * 99.5th percentile, the rebate if it shows), γ 0.6, and the mean of the inverted picture — what the white balance
 * is solved for, since with the mask divided out only the light's and the stock's balance is left.
 */
export function startNegative(px: [number, number, number][]): { negative: Negative; mean: [number, number, number] } {
	const pick = (k: number) => {
		const v = px.map((p) => p[k]).sort((a, b) => a - b);
		return v[Math.floor(v.length * 0.995)] ?? 1;
	};
	const negative: Negative = { base: [pick(0), pick(1), pick(2)], gamma: 0.6 };
	const mean: [number, number, number] = [0, 0, 0];
	for (const p of px) invertNegative(p, negative).forEach((v, k) => (mean[k] += v / px.length));
	return { negative, mean };
}

/** A negative taken off an edit: the white balance, which it set from the inverted picture, back to as shot. */
export function takeNegativeOff(e: EditParams) {
	delete e.negative;
	e.whiteBalance = { ...e.whiteBalance, mode: 'asShot' };
}
