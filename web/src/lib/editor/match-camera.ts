// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Match the camera: the global look of a RAW fitted to the JPEG the camera embedded in it, with the editor's own
// controls — the tone curve, Saturation and colour grading — so the result stays an ordinary edit, every value
// visible and changeable (the owner asked for it as one click, 2026-11-20).
//
// Measured on one photo first (docs/research/match-camera.md): against Tonalité's defaults the camera drew an
// S-curve through the same mid grey, gave more colour, and let colour depend on lightness — its bright tones run
// toward white (its curve acts on R, G and B apart) while its shadows keep the light's warmth. Those are what this
// fits, with the tone curve, Saturation and the three colour grading wheels; the white balance stays as shot,
// which is the camera's own.
//
// The renders come from the server (`POST …/preview`, the export's own pipeline), so what is fitted is what is
// exported. Pure arithmetic here; `render` and the camera's image are handed in, which keeps it testable in Node.
import type { EditParams } from '$lib/types';

/** An image as a canvas reads it: RGBA, sRGB-encoded, `w × h`. The render and the camera's are the same size. */
export type Img = { w: number; h: number; data: ArrayLike<number> };
export type Render = (edit: EditParams) => Promise<Img>;

// ---- colour arithmetic -------------------------------------------------------------------------------------------

const decode = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const encode = (v: number) => (v <= 0.0031308 ? 12.92 * v : 1.055 * Math.max(v, 0) ** (1 / 2.4) - 0.055);

/** Linear sRGB → OKLab (Björn Ottosson, 2020; the matrices are published as public domain). */
export function oklab(r: number, g: number, b: number): [number, number, number] {
	const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
	const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
	const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
	return [
		0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
		1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
		0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
	];
}

/** One pixel of each, linear, with the luminance the tone curve sees (sRGB-encoded Y). */
type Sample = { r: [number, number, number]; c: [number, number, number]; xr: number; xc: number; clipped: boolean };

/** The two images pixel by pixel, a border left out (lens correction and the JPEG's edge differ there). */
export function samples(render: Img, camera: Img): Sample[] {
	if (render.w !== camera.w || render.h !== camera.h) throw new Error('match-camera: the two images differ in size');
	const out: Sample[] = [];
	const bx = Math.round(render.w * 0.04), by = Math.round(render.h * 0.04);
	for (let y = by; y < render.h - by; y++)
		for (let x = bx; x < render.w - bx; x++) {
			const i = (y * render.w + x) * 4;
			const re = [render.data[i] / 255, render.data[i + 1] / 255, render.data[i + 2] / 255];
			const ce = [camera.data[i] / 255, camera.data[i + 1] / 255, camera.data[i + 2] / 255];
			const r = re.map(decode) as [number, number, number];
			const c = ce.map(decode) as [number, number, number];
			const Y = (v: number[]) => 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
			out.push({ r, c, xr: encode(Y(r)), xc: encode(Y(c)), clipped: Math.max(...re, ...ce) >= 0.985 });
		}
	return out;
}

// ---- tone --------------------------------------------------------------------------------------------------------

/** The camera's luminance as a function of the render's: medians in equal-count bins, made non-decreasing
 *  (pool-adjacent-violators). Returned as points of a piecewise-linear map, x ascending. */
export function toneMap(s: Sample[], bins = 48): [number, number][] {
	const v = s.map((p) => [p.xr, p.xc] as [number, number]).sort((a, b) => a[0] - b[0]);
	if (v.length < bins * 4) bins = Math.max(4, Math.floor(v.length / 4));
	const pts: { x: number; y: number; n: number }[] = [];
	for (let k = 0; k < bins; k++) {
		const part = v.slice(Math.floor((k * v.length) / bins), Math.floor(((k + 1) * v.length) / bins));
		if (!part.length) continue;
		const ys = part.map((p) => p[1]).sort((a, b) => a - b);
		pts.push({ x: part.reduce((t, p) => t + p[0], 0) / part.length, y: ys[ys.length >> 1], n: part.length });
	}
	// Pool adjacent violators: a block whose value falls below the one before merges with it, weighted by count.
	const blocks: { x: number; y: number; n: number }[] = [];
	for (const p of pts) {
		blocks.push({ ...p });
		while (blocks.length > 1 && blocks[blocks.length - 1].y < blocks[blocks.length - 2].y) {
			const b = blocks.pop()!, a = blocks.pop()!;
			const n = a.n + b.n;
			blocks.push({ x: (a.x * a.n + b.x * b.n) / n, y: (a.y * a.n + b.y * b.n) / n, n });
		}
	}
	return blocks.map((b) => [b.x, b.y]);
}

/** A piecewise-linear map at `x`, carried past its ends by the identity's slope. */
export function at(map: [number, number][], x: number): number {
	if (!map.length) return x;
	if (x <= map[0][0]) return map[0][1] + (x - map[0][0]);
	const last = map[map.length - 1];
	if (x >= last[0]) return last[1] + (x - last[0]);
	let i = 1;
	while (map[i][0] < x) i++;
	const [x0, y0] = map[i - 1], [x1, y1] = map[i];
	return y0 + ((y1 - y0) * (x - x0)) / Math.max(x1 - x0, 1e-9);
}

/** Where the curve's points go: on the luminance the photo has (its own quantiles), plus black and white. */
export const CURVE_QUANTILES = [0.03, 0.15, 0.35, 0.6, 0.82, 0.95];

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));

/** Tone-curve points that take the render's luminance to the camera's. `previous`, when the render was made with
 *  a curve already, is corrected rather than replaced: each point's output is moved to where the camera wants it. */
export function curveFrom(s: Sample[], previous?: [number, number][]): [number, number][] {
	const map = toneMap(s);
	let pts: [number, number][];
	if (previous && previous.length > 2) {
		pts = previous.map(([x, y], i) => (i === 0 || i === previous.length - 1 ? [x, y] : [x, clamp01(at(map, y))]));
	} else {
		const xs = s.map((p) => p.xr).sort((a, b) => a - b);
		const qx = CURVE_QUANTILES.map((q) => xs[Math.min(xs.length - 1, Math.floor(q * xs.length))]);
		pts = [[0, 0], ...qx.map((x) => [x, clamp01(at(map, x))] as [number, number]), [1, 1]];
	}
	// Points at least 0.03 apart, rising: the curve editor's own rule is 0.01, and a monotone cubic needs y to rise.
	const out: [number, number][] = [];
	for (const p of pts) {
		const prev = out[out.length - 1];
		if (prev && p[0] - prev[0] < 0.03) continue;
		out.push([Math.round(p[0] * 1000) / 1000, Math.round(Math.max(prev ? prev[1] : 0, p[1]) * 1000) / 1000]);
	}
	if (out[out.length - 1][0] !== 1) out.push([1, 1]);
	return out;
}

// ---- colour ------------------------------------------------------------------------------------------------------

/** Colour grading's tonal weights at its defaults (blending 50, balance 0; `ColorGrading::uniform`): shadows fall
 *  from 1 at black to 0 at OKLab lightness 0.5, highlights rise from 0 there to 1 at white, midtones the rest. */
export const gradeWeights = (l: number): [number, number, number] => {
	const sh = Math.min(1, Math.max(0, 1 - l / 0.5));
	const hi = Math.min(1, Math.max(0, (l - 0.5) / 0.5));
	return [sh, 1 - sh - hi, hi];
};

/** How far a wheel at 100 pushes, in OKLab chroma (`GRADE_CHROMA`). */
export const GRADE_CHROMA = 0.06;

/** The camera's colour as Tonalité's scaled, plus an offset that depends on lightness, in OKLab a and b:
 *  `c ≈ k·r + Σ wᵢ(L)·gᵢ` over shadows, midtones and highlights. The scale is the Saturation slider (applied before
 *  grading), the offsets are the three grading wheels (which add exactly this, `develop/grading.wgsl`). Linear in
 *  its seven unknowns, so solved directly: least squares through the normal equations. A match is k = 1, g = 0. */
export function colourFit(s: Sample[]): { k: number; g: [number, number][]; n: number } {
	const N = 7;
	const A = Array.from({ length: N }, () => new Array(N).fill(0));
	const y = new Array(N).fill(0);
	let n = 0;
	for (const p of s) {
		if (p.clipped) continue;
		const r = oklab(...p.r), c = oklab(...p.c);
		if (r[0] < 0.12 || r[0] > 0.95) continue;
		const w = gradeWeights(r[0]);
		// Two equations per pixel, a and b: unknowns [k, gsa, gsb, gma, gmb, gha, ghb].
		for (const [axis, target] of [[1, c[1]], [2, c[2]]] as const) {
			const row = [r[axis], 0, 0, 0, 0, 0, 0];
			for (let j = 0; j < 3; j++) row[1 + 2 * j + (axis - 1)] = w[j];
			for (let i = 0; i < N; i++) {
				y[i] += row[i] * target;
				for (let j = 0; j < N; j++) A[i][j] += row[i] * row[j];
			}
		}
		n++;
	}
	if (n < 50) return { k: 1, g: [[0, 0], [0, 0], [0, 0]], n };
	// A little ridge, so a tonal range the photo hardly has gets no wheel rather than a wild one.
	for (let i = 1; i < N; i++) A[i][i] += n * 1e-3;
	const x = solveLinear(A, y) ?? [1, 0, 0, 0, 0, 0, 0];
	return { k: x[0], g: [[x[1], x[2]], [x[3], x[4]], [x[5], x[6]]], n };
}

// ---- the mixer's bands -------------------------------------------------------------------------------------------

/** The mixer's band centres on OKLab's hue circle (`develop/mixer.wgsl`'s `MIX_CENTERS`, radians), and the order of
 *  the bands in an edit. On the scene the same bands are centred on the same colours in J, M, h
 *  (`tonality_color::jmh::mix_centres`), so measuring them on the display in OKLab names the same colours. */
export const MIX_CENTRES = [0.436, 0.96, 1.745, 2.443, 3.403, 4.538, 5.149, 5.76];
export const BAND_NAMES = ['red', 'orange', 'yellow', 'green', 'aqua', 'blue', 'purple', 'magenta'] as const;
type BandName = (typeof BAND_NAMES)[number];

/** A hue's two neighbouring bands and their raised-cosine weights, as the mixer blends them. */
export function bandWeights(h: number): [number, number, number, number] {
	const TAU = 2 * Math.PI;
	h = ((h % TAU) + TAU) % TAU;
	for (let i = 0; i < 8; i++) {
		const j = (i + 1) % 8;
		const c0 = MIX_CENTRES[i];
		let c1 = MIX_CENTRES[j], hh = h;
		if (j === 0) {
			c1 += TAU;
			if (hh < c0) hh += TAU;
		}
		if (hh >= c0 && hh < c1) {
			const w0 = 0.5 + 0.5 * Math.cos((Math.PI * (hh - c0)) / (c1 - c0));
			return [i, w0, j, 1 - w0];
		}
	}
	return [0, 1, 1, 0];
}

/** Per band, what the camera did to the colours the band holds: the hue it turned them by (radians), the factor
 *  their chroma took, and the lightness it added (OKLab), each weighted by how much of the band a pixel is and by
 *  its chroma, so greys don't count. `weight` is the band's share of the coloured pixels. */
export type BandStat = { weight: number; dh: number; ratio: number; dl: number };

export function bandStats(s: Sample[]): BandStat[] {
	const acc = Array.from({ length: 8 }, () => ({ w: 0, sin: 0, cos: 0, cr: 0, cc: 0, dl: 0 }));
	let total = 0;
	for (const p of s) {
		if (p.clipped) continue;
		const r = oklab(...p.r), c = oklab(...p.c);
		if (r[0] < 0.12 || r[0] > 0.95) continue;
		const cr = Math.hypot(r[1], r[2]), cc = Math.hypot(c[1], c[2]);
		if (cr < 0.03) continue;
		const g = Math.min(1, (cr - 0.03) / 0.05);
		const [i, wi, j, wj] = bandWeights(Math.atan2(r[2], r[1]));
		const dh = Math.atan2(c[2], c[1]) - Math.atan2(r[2], r[1]);
		for (const [b, wb] of [[i, wi], [j, wj]] as const) {
			const w = wb * g;
			if (w <= 0) continue;
			const a = acc[b];
			a.w += w;
			a.sin += w * Math.sin(dh);
			a.cos += w * Math.cos(dh);
			a.cr += w * cr;
			a.cc += w * cc;
			a.dl += w * (c[0] - r[0]);
		}
		total += g;
	}
	return acc.map((a) => ({
		weight: total > 0 ? a.w / total : 0,
		dh: a.w > 0 ? Math.atan2(a.sin, a.cos) : 0,
		ratio: a.cr > 0 ? a.cc / a.cr : 1,
		dl: a.w > 0 ? a.dl / a.w : 0
	}));
}

/** A band's mixer values moved toward the camera by what `bandStats` measured: Hue by its turn (30° per 100),
 *  Saturation by its chroma factor, Luminance by its lightness (0.15 per 100) — `damp` of the way, as the mixer on the
 *  scene acts before the tones and the next round measures what is left. A band the photo hardly has is left as it
 *  was. */
export function bandUpdate(mixer: EditParams['mixer'], stats: BandStat[], damp = 0.8): EditParams['mixer'] {
	const m = structuredClone(mixer);
	const clamp = (v: number) => Math.max(-100, Math.min(100, Math.round(v)));
	BAND_NAMES.forEach((name: BandName, i) => {
		const st = stats[i];
		if (st.weight < 0.02) return;
		const b = m[name];
		b.hue = clamp(b.hue + ((damp * st.dh * 180) / Math.PI / 30) * 100);
		b.saturation = clamp(((1 + b.saturation / 100) * (1 + damp * (st.ratio - 1)) - 1) * 100);
		b.luminance = clamp(b.luminance + ((damp * st.dl) / 0.15) * 100);
	});
	m.scene = true;
	return m;
}

/** Gaussian elimination with partial pivoting. */
function solveLinear(A: number[][], y: number[]): number[] | null {
	const n = y.length;
	const M = A.map((row, i) => [...row, y[i]]);
	for (let c = 0; c < n; c++) {
		let p = c;
		for (let r = c + 1; r < n; r++) if (Math.abs(M[r][c]) > Math.abs(M[p][c])) p = r;
		if (Math.abs(M[p][c]) < 1e-12) return null;
		[M[c], M[p]] = [M[p], M[c]];
		for (let r = c + 1; r < n; r++) {
			const f = M[r][c] / M[c][c];
			for (let k = c; k <= n; k++) M[r][k] -= f * M[c][k];
		}
	}
	const x = new Array(n).fill(0);
	for (let r = n - 1; r >= 0; r--) {
		let t = M[r][n];
		for (let k = r + 1; k < n; k++) t -= M[r][k] * x[k];
		x[r] = t / M[r][r];
	}
	return x;
}

/** How far apart the two are, as a number to report: mean ΔE in OKLab ×100 over the pixels not clipped. */
export function distance(s: Sample[]): number {
	let t = 0, n = 0;
	for (const p of s) {
		if (p.clipped) continue;
		const r = oklab(...p.r), c = oklab(...p.c);
		t += Math.hypot(r[0] - c[0], r[1] - c[1], r[2] - c[2]);
		n++;
	}
	return n ? (100 * t) / n : 0;
}

// ---- the fit -----------------------------------------------------------------------------------------------------

/** The colour fitted so far: the chroma scale and the three wheels' (a, b). */
type Colour = { k: number; g: [number, number][] };

const wheel = ([a, b]: [number, number]) => {
	const c = Math.hypot(a, b);
	const hue = ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360;
	return { hue: Math.round(hue), saturation: Math.min(100, Math.round((c / GRADE_CHROMA) * 100)), luminance: 0 };
};

function withLook(e: EditParams, col: Colour, curve: [number, number][]): EditParams {
	const n = structuredClone(e);
	n.saturation = Math.max(-100, Math.min(100, Math.round((col.k - 1) * 100)));
	const [shadows, midtones, highlights] = col.g.map(wheel);
	n.colorGrading = { shadows, midtones, highlights, global: { hue: 0, saturation: 0, luminance: 0 }, blending: 50, balance: 0 };
	if (col.g.every(([a, b]) => Math.hypot(a, b) < GRADE_CHROMA / 200)) delete n.colorGrading;
	n.tone = { ...n.tone, curve };
	return n;
}

/** What the edit actually holds once rounded to its sliders: the next round of the fit starts from that. */
function heldBy(e: EditParams): Colour {
	const back = (w?: { hue: number; saturation: number }): [number, number] => {
		if (!w) return [0, 0];
		const c = (w.saturation / 100) * GRADE_CHROMA, h = (w.hue * Math.PI) / 180;
		return [c * Math.cos(h), c * Math.sin(h)];
	};
	const g = e.colorGrading;
	return { k: 1 + (e.saturation ?? 0) / 100, g: [back(g?.shadows), back(g?.midtones), back(g?.highlights)] };
}

export type MatchResult = { edit: EditParams; before: number; after: number; renders: number };

/** The parts of an edit that make its look, which matching the camera replaces; everything else (crop, lens,
 *  detail, retouch, masks, depth effects) is the photographer's and stays. */
export const LOOK = ['whiteBalance', 'exposure', 'tone', 'mixer', 'saturation', 'vibrance', 'primaries', 'colorGrading', 'presence', 'film', 'monochrome', 'grain', 'cameraProfile'] as const;

/** `edit` with its look put back to the photo's defaults: where the fit starts. */
export function withDefaultLook(edit: EditParams, defaults: EditParams): EditParams {
	const e = structuredClone(edit) as Record<string, unknown>;
	const d = defaults as unknown as Record<string, unknown>;
	for (const k of LOOK) {
		if (k in d && d[k] !== undefined) e[k] = structuredClone(d[k]);
		else delete e[k];
	}
	return e as unknown as EditParams;
}

/** What the fit renders: nothing that moves pixels about or changes them in places, so the render and the camera's
 *  JPEG can be compared pixel for pixel. */
export function forComparing(edit: EditParams): EditParams {
	const e = structuredClone(edit);
	delete e.geometry;
	e.masks = [];
	delete e.lensBlur;
	e.haze = 0;
	return e;
}

/** `edit` with the fitted look of `fitted` in it, the rest of `edit` kept. */
export function withLookOf(edit: EditParams, fitted: EditParams): EditParams {
	const e = structuredClone(edit) as Record<string, unknown>;
	const f = fitted as unknown as Record<string, unknown>;
	for (const k of LOOK) {
		if (k in f && f[k] !== undefined) e[k] = structuredClone(f[k]);
		else delete e[k];
	}
	return e as unknown as EditParams;
}

/** The fitted look written into `target` itself (the editor's live edit, which can't be cloned): only the
 *  fitted values are copied. */
export function putLook(target: EditParams, fitted: EditParams): void {
	const t = target as unknown as Record<string, unknown>;
	const f = fitted as unknown as Record<string, unknown>;
	for (const k of LOOK) {
		if (k in f && f[k] !== undefined) t[k] = structuredClone(f[k]);
		else delete t[k];
	}
}

/** How wide the images compared are: small, so noise and a pixel's misregistration don't count, and quick. */
export const COMPARE_WIDTH = 240;

/** Where the search for the tone pad looks: X and Y (`Tone::per_channel`, `Tone::to_white`), each from 0 to 100. */
export const PAD_GRID = [0, 50, 100];
/** Vibrance tried, then halved or taken half again further where one helps. */
export const VIBRANCE_STEPS = [-30, 30];

const withPad = (e: EditParams, x: number, y: number): EditParams => {
	const n = structuredClone(e);
	n.tone = { ...n.tone, perChannel: x, toWhite: y };
	return n;
};

/**
 * Fit `start`'s look so its render matches `camera`, the white balance left as the camera set it: where the curves
 * act (the tone pad's X and Y, a small search), the tone curve, Saturation and colour grading, the mixer's eight bands
 * on the scene (`Mixer::scene`), Vibrance, and whether colour beyond the display is compressed or clipped
 * (`Tone::gamut_map`). Each choice is kept only where it brings the render closer. Primaries are left to the
 * photographer: the bands already carry what a camera does colour by colour. `start` should be the look to begin
 * from (the photo's defaults, white balance as shot) with nothing that moves pixels about (no crop): the two are
 * compared pixel for pixel.
 */
export async function matchCamera(start: EditParams, camera: Img, render: Render, progress?: (step: string) => void): Promise<MatchResult> {
	let renders = 0;
	const look = async (e: EditParams) => {
		renders++;
		return samples(await render(e), camera);
	};
	let col: Colour = { k: 1, g: [[0, 0], [0, 0], [0, 0]] };
	const identity: [number, number][] = [[0, 0], [1, 1]];
	let base = structuredClone(start);

	progress?.('Comparing with the camera…');
	let s = await look(withLook(base, col, identity));
	const before = distance(s);
	// 1–2. Where the curves act, the tone curve and the colour, together: a spot of the pad is judged only once its
	// curve and colour are fitted on it, since a spot that looks closest before them can end further away (found on a
	// D5 photo: 100/0 led the curve-only comparison and finished 0.3 behind 0/0). X is tried along the bottom of the
	// pad, then Y above the best X.
	const fitAt = async (x: number, y: number, first?: Sample[]) => {
		const e = withPad(base, x, y);
		let c0: Colour = { k: 1, g: [[0, 0], [0, 0], [0, 0]] };
		const c = curveFrom(first ?? (await look(withLook(e, c0, identity))));
		let si = await look(withLook(e, c0, c));
		const f = colourFit(si);
		c0 = heldBy(withLook(e, { k: f.k, g: f.g }, c));
		si = await look(withLook(e, c0, c));
		return { d: distance(si), x, y, curve: c, col: c0, s: si };
	};
	progress?.('Finding where the curves act…');
	const plain = !base.tone.perChannel && !base.tone.toWhite;
	let best = await fitAt(0, 0, plain ? s : undefined);
	for (const x of PAD_GRID.slice(1)) {
		const r = await fitAt(x, 0);
		if (r.d < best.d) best = r;
	}
	for (const y of PAD_GRID.slice(1)) {
		const r = await fitAt(best.x, y);
		if (r.d < best.d) best = r;
	}
	base = withPad(base, best.x, best.y);
	let curve = best.curve;
	col = best.col;
	s = best.s;
	// The colour once more on the chosen spot, which takes up what rounding and clipping left.
	progress?.('Matching the colour…');
	{
		const f = colourFit(s);
		// The render is already k·r + Σw·g; the camera is k₂ times that plus Σw·g₂.
		const next = heldBy(withLook(base, { k: col.k * f.k, g: col.g.map(([a, b], i) => [f.k * a + f.g[i][0], f.k * b + f.g[i][1]]) }, curve));
		const sn = await look(withLook(base, next, curve));
		if (distance(sn) < distance(s)) {
			col = next;
			s = sn;
		}
	}
	// 3. Colour by colour: the mixer's bands on the scene, measured and moved twice.
	progress?.('Matching each colour…');
	for (let round = 0; round < 2; round++) {
		const e = structuredClone(base);
		e.mixer = bandUpdate(base.mixer, bandStats(s));
		const se = await look(withLook(e, col, curve));
		if (distance(se) < distance(s)) {
			base = e;
			s = se;
		}
	}
	// 4. Vibrance, and 5. compressed or clipped colour: each kept only where it helps.
	progress?.('Matching the colourfulness…');
	let d = distance(s);
	const keep = async (e: EditParams) => {
		const se = await look(withLook(e, col, curve));
		const de = distance(se);
		if (de < d) {
			base = e;
			s = se;
			d = de;
		}
	};
	for (const v of VIBRANCE_STEPS) await keep({ ...structuredClone(base), vibrance: v });
	if (base.vibrance) for (const v of [base.vibrance / 2, base.vibrance * 1.5]) await keep({ ...structuredClone(base), vibrance: Math.round(v) });
	// The other choice from the start's: a new photo starts compressed (100), an older edit clipped (0).
	const g = structuredClone(base);
	g.tone = { ...g.tone, gamutMap: base.tone.gamutMap ? 0 : 100 };
	await keep(g);
	// 6. Light again, on the colour as fitted: the curve's points moved to where the camera has them.
	progress?.('Matching the light…');
	curve = curveFrom(s, curve);
	const edit = withLook(base, col, curve);
	const after = distance(await look(edit));
	return { edit, before, after, renders };
}
