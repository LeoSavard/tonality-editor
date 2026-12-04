// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Where the picture sits on the canvas, and how zooming and panning move it: plain arithmetic, kept apart from the
// editor so it can be tested without a GPU (viewport.test.mjs).

/** Zoom (1 = fit) and pan, in canvas pixels, of what is shown. */
export type Viewport = { zoom: number; panX: number; panY: number };

export const FIT: Viewport = { zoom: 1, panX: 0, panY: 0 };

/** The most the editor zooms in, as a multiple of fit. */
export const MAX_ZOOM = 16;

/**
 * Where an output of `out` pixels sits on a canvas of `canvas` pixels at `v`: its top-left corner, size, and its
 * scale at zoom 1 (`fit`).
 */
export function placeOnCanvas(out: [number, number], canvas: [number, number], v: Viewport) {
	const [ow, oh] = out;
	const fit = Math.min(canvas[0] / ow, canvas[1] / oh);
	const w = ow * fit * v.zoom;
	const h = oh * fit * v.zoom;
	return { x: (canvas[0] - w) / 2 + v.panX, y: (canvas[1] - h) / 2 + v.panY, w, h, fit };
}

/**
 * Zoom to `next` keeping the canvas point `at` where it is, from `from`. Clamped to 1…MAX_ZOOM; back at 1 the pan
 * goes too, so fit is always centred.
 */
export function zoomAround(at: { x: number; y: number }, next: number, canvas: [number, number], from: Viewport): Viewport {
	const z = Math.min(MAX_ZOOM, Math.max(1, next));
	if (z === 1) return { ...FIT };
	const cx = canvas[0] / 2;
	const cy = canvas[1] / 2;
	const k = z / from.zoom;
	return { zoom: z, panX: (at.x - cx) * (1 - k) + from.panX * k, panY: (at.y - cy) * (1 - k) + from.panY * k };
}

/** Inside the convex outline the picture makes after straightening and keystone. */
export function insideQuad(quad: [number, number][], [x, y]: [number, number]): boolean {
	let sign = 0;
	for (let i = 0; i < 4; i++) {
		const [a, b] = [quad[i], quad[(i + 1) % 4]];
		const cross = (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
		if (Math.abs(cross) < 1e-9) continue;
		if (!sign) sign = Math.sign(cross);
		else if (Math.sign(cross) !== sign) return false;
	}
	return true;
}
