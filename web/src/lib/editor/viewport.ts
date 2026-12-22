// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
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

/** What + and − step through: the photo's own pixels per device pixel, as the zoom readout says them (100 % = 1). */
export const ZOOM_STOPS = [0.0625, 0.125, 0.25, 1 / 3, 0.5, 2 / 3, 1, 1.5, 2, 3, 4, 6, 8, 12, 16];

/**
 * The zoom (1 = fit) a press of + (`dir` 1) or − (−1) goes to from `zoom`, `fit` being the scale at fit
 * (`placeOnCanvas`): the next of `ZOOM_STOPS` at least a sixth beyond the scale shown, so every press shows, held to
 * fit…MAX_ZOOM, so − ends at fit.
 */
export function zoomStep(zoom: number, fit: number, dir: 1 | -1): number {
	const scale = zoom * fit;
	const stop = dir > 0 ? ZOOM_STOPS.find((s) => s > scale * 1.15) : [...ZOOM_STOPS].reverse().find((s) => s < scale / 1.15);
	const next = stop === undefined ? (dir > 0 ? MAX_ZOOM : 1) : stop / fit;
	return Math.min(MAX_ZOOM, Math.max(1, next));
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

/** A part of the picture: left, top, right, bottom, as fractions of it. */
export type Region = [number, number, number, number];

/**
 * The sizes the server is asked for beyond the screen's: few, since each new size is a decode of its own there
 * (`tonality_worker`'s preview rounds a cropped photo's the same way).
 */
const SHARP_EDGES = [2048, 2560, 3072, 4096];

/**
 * Without WebGPU, the long edge of a sharper render to ask the server for while zoomed in: the smallest of a few
 * sizes that holds as many pixels as the screen shows of the picture, `shown` its larger side in device pixels. 0 when
 * the render at the screen's size, `base` on its long edge, is sharp enough already.
 */
export function sharpEdge(shown: number, base: number): number {
	if (shown <= base * 1.15) return 0;
	const edge = SHARP_EDGES.find((e) => e >= shown) ?? SHARP_EDGES[SHARP_EDGES.length - 1];
	return edge > base ? edge : 0;
}

/**
 * The part of the picture on a canvas of `canvas` pixels, the picture at `rect` on it (`placeOnCanvas`), and that part
 * with `margin` of it more on every side, so a short pan stays inside what was rendered: `seen` and `wanted`, clamped
 * to the picture.
 */
export function visibleRegion(rect: { x: number; y: number; w: number; h: number }, canvas: [number, number], margin = 0.15): { seen: Region; wanted: Region } {
	const c = (v: number) => Math.min(1, Math.max(0, v));
	const s = [-rect.x / rect.w, -rect.y / rect.h, (canvas[0] - rect.x) / rect.w, (canvas[1] - rect.y) / rect.h];
	const [mw, mh] = [(s[2] - s[0]) * margin, (s[3] - s[1]) * margin];
	return { seen: [c(s[0]), c(s[1]), c(s[2]), c(s[3])], wanted: [c(s[0] - mw), c(s[1] - mh), c(s[2] + mw), c(s[3] + mh)] };
}

/** `outer` holds all of `inner`. */
export function holds(outer: Region, inner: Region): boolean {
	const e = 1e-6;
	return outer[0] <= inner[0] + e && outer[1] <= inner[1] + e && outer[2] >= inner[2] - e && outer[3] >= inner[3] - e;
}
