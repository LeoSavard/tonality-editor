// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Where a clip's picture sits in the timeline's frame (module `video-editor`; docs/VIDEO.md, "Transform"): the
 * phone's `Cut/Transform.swift` and the server's `tonality_video::transform`, as plain functions, so the web's viewer
 * and its Transform tool place a picture and draw its outline with the matrix the export places it with. Tested by
 * `npm test` (scripts/viewer.test.mjs).
 */
import type { Transform } from '../storyline';

export type Size = { width: number; height: number };
export type Point = { x: number; y: number };
export type Crop = { left: number; top: number; right: number; bottom: number };
/** A transform with every key, as `whole` gives it. */
export type Whole = { x: number; y: number; scale: number; rotation: number; crop: Crop };

/** The least a picture keeps across and down: a hundredth of itself (the phone's `Crop.least`). */
export const LEAST = 0.01;
/** The smallest and largest scale the tool allows (the phone's `Transform.scales`). */
export const SCALES = { min: 0.05, max: 20 };

/** A transform with its defaults: a missing key moves nothing. */
export function whole(t: Transform | undefined | null): Whole {
	const c = t?.crop ?? {};
	const n = (v: number | undefined, d: number) => (typeof v === 'number' && Number.isFinite(v) ? v : d);
	return { x: n(t?.x, 0), y: n(t?.y, 0), scale: n(t?.scale, 1), rotation: n(t?.rotation, 0), crop: { left: n(c.left, 0), top: n(c.top, 0), right: n(c.right, 0), bottom: n(c.bottom, 0) } };
}

export const cropped = (t: Whole) => t.crop.left !== 0 || t.crop.top !== 0 || t.crop.right !== 0 || t.crop.bottom !== 0;
export const isIdentity = (t: Whole) => t.x === 0 && t.y === 0 && t.scale === 1 && t.rotation === 0 && !cropped(t);

/** A transform as the timeline keeps it: `undefined` where it moves nothing (the phone leaves the field out). */
export function kept(t: Whole): Transform | undefined {
	if (isIdentity(t)) return undefined;
	return { x: t.x, y: t.y, scale: t.scale, rotation: t.rotation, ...(cropped(t) ? { crop: { ...t.crop } } : {}) };
}

/** An affine map of the plane, `x' = a·x + c·y + tx`, `y' = b·x + d·y + ty`, as CSS's `matrix(a, b, c, d, tx, ty)`. */
export type Affine = { a: number; b: number; c: number; d: number; tx: number; ty: number };

const translate = (x: number, y: number): Affine => ({ a: 1, b: 0, c: 0, d: 1, tx: x, ty: y });
const scaleBy = (s: number): Affine => ({ a: s, b: 0, c: 0, d: s, tx: 0, ty: 0 });
/** Clockwise on a page whose y runs down. */
function turn(degrees: number): Affine {
	const r = (degrees * Math.PI) / 180;
	return { a: Math.cos(r), b: Math.sin(r), c: -Math.sin(r), d: Math.cos(r), tx: 0, ty: 0 };
}
/** `m`, then `next`. */
export function then(m: Affine, next: Affine): Affine {
	return {
		a: m.a * next.a + m.b * next.c,
		b: m.a * next.b + m.b * next.d,
		c: m.c * next.a + m.d * next.c,
		d: m.c * next.b + m.d * next.d,
		tx: m.tx * next.a + m.ty * next.c + next.tx,
		ty: m.tx * next.b + m.ty * next.d + next.ty
	};
}
export const apply = (m: Affine, p: Point): Point => ({ x: m.a * p.x + m.c * p.y + m.tx, y: m.b * p.x + m.d * p.y + m.ty });
export function inverted(m: Affine): Affine | null {
	const det = m.a * m.d - m.b * m.c;
	if (Math.abs(det) <= 1e-12) return null;
	const [a, b, c, d] = [m.d / det, -m.b / det, -m.c / det, m.a / det];
	return { a, b, c, d, tx: -(a * m.tx + c * m.ty), ty: -(b * m.tx + d * m.ty) };
}

/** How much a picture `source` is scaled into `frame`: fitted inside it, or filling it; 1 where `natural` (a title,
 *  drawn at its own size in the frame's pixels). */
export function fit(source: Size, frame: Size, fill: boolean, natural = false): number {
	if (natural) return 1;
	const [across, down] = [frame.width / Math.max(source.width, 1), frame.height / Math.max(source.height, 1)];
	return fill ? Math.max(across, down) : Math.min(across, down);
}

/** From the picture's pixels (`source`, from its top left, y down) to the frame's: fitted into the frame or filling
 *  it (at its own size where `natural`), centred, then scaled and turned about the frame's centre and moved. */
export function matrix(t: Whole, source: Size, frame: Size, fill: boolean, natural = false): Affine {
	const [sw, sh] = [Math.max(source.width, 1), Math.max(source.height, 1)];
	let m = translate(-sw / 2, -sh / 2);
	m = then(m, scaleBy(fit(source, frame, fill, natural) * t.scale));
	m = then(m, turn(t.rotation));
	return then(m, translate(frame.width / 2 + t.x * frame.width, frame.height / 2 + t.y * frame.height));
}

/** The part of the picture kept, in its pixels from its top left. */
export function keptRect(t: Whole, source: Size): { x: number; y: number; width: number; height: number } {
	const unit = (v: number) => Math.min(Math.max(v, 0), 1);
	const [l, r, top, b] = [unit(t.crop.left), unit(t.crop.right), unit(t.crop.top), unit(t.crop.bottom)];
	return {
		x: Math.min(l, 1 - LEAST) * source.width,
		y: Math.min(top, 1 - LEAST) * source.height,
		width: Math.max(1 - l - r, LEAST) * source.width,
		height: Math.max(1 - top - b, LEAST) * source.height
	};
}

/** The kept picture's corners in the frame, from its top left, clockwise: the outline the viewer draws. */
export function corners(t: Whole, source: Size, frame: Size, fill: boolean, natural = false): Point[] {
	const m = matrix(t, source, frame, fill, natural);
	const k = keptRect(t, source);
	return [
		{ x: k.x, y: k.y },
		{ x: k.x + k.width, y: k.y },
		{ x: k.x + k.width, y: k.y + k.height },
		{ x: k.x, y: k.y + k.height }
	].map((p) => apply(m, p));
}

/** Whether the kept picture covers the whole frame: opaque, nothing of what lies under it is seen (the viewer rests
 *  a silent clip there, `compose.veils`). Within a thousandth of the picture, a size being told in whole pixels. */
export function fillsFrame(t: Whole, source: Size, frame: Size, fill: boolean): boolean {
	const back = inverted(matrix(t, source, frame, fill));
	if (!back) return false;
	const k = keptRect(t, source);
	const slack = Math.max(source.width, source.height) * 0.001;
	return [
		{ x: 0, y: 0 },
		{ x: frame.width, y: 0 },
		{ x: frame.width, y: frame.height },
		{ x: 0, y: frame.height }
	].every((corner) => {
		const p = apply(back, corner);
		return p.x >= k.x - slack && p.x <= k.x + k.width + slack && p.y >= k.y - slack && p.y <= k.y + k.height + slack;
	});
}

export type Catch = 'across' | 'down' | 'angle';

/** The centre caught within a hundredth of the frame of its middle, the angle within two degrees of a square one
 *  (the phone's `caught`): the transform as it is kept, and what caught it, for the guides. */
export function caught(t: Whole): { transform: Whole; by: Catch[] } {
	const n = { ...t, crop: { ...t.crop } };
	const by: Catch[] = [];
	if (Math.abs(n.x) < 0.01) {
		n.x = 0;
		by.push('across');
	}
	if (Math.abs(n.y) < 0.01) {
		n.y = 0;
		by.push('down');
	}
	const square = Math.round(n.rotation / 90) * 90;
	if (Math.abs(n.rotation - square) < 2) {
		n.rotation = square;
		by.push('angle');
	}
	return { transform: n, by };
}

const clampScale = (s: number) => Math.min(Math.max(s, SCALES.min), SCALES.max);

/** Moved by a drag of (`dx`, `dy`) pixels on a viewer `viewer` large. */
export const moved = (t: Whole, dx: number, dy: number, viewer: Size): Whole => ({ ...t, x: t.x + dx / viewer.width, y: t.y + dy / viewer.height });

/** Scaled by `by`, within what the tool allows. */
export const scaled = (t: Whole, by: number): Whole => ({ ...t, scale: clampScale(t.scale * by) });

/** A corner's handle dragged from `start` to `now` (viewer pixels): the picture scaled about its centre, by how far
 *  the pointer is from it. */
export function cornerScaled(base: Whole, start: Point, now: Point, viewer: Size): Whole {
	const centre = { x: (0.5 + base.x) * viewer.width, y: (0.5 + base.y) * viewer.height };
	const was = Math.hypot(start.x - centre.x, start.y - centre.y);
	if (was <= 1) return base;
	return { ...base, scale: clampScale((base.scale * Math.hypot(now.x - centre.x, now.y - centre.y)) / was) };
}

/** The turn handle dragged from `start` to `now` (viewer pixels): the picture turned about its centre by the angle
 *  the pointer went round it, clockwise, in degrees. */
export function turned(base: Whole, start: Point, now: Point, viewer: Size): Whole {
	const centre = { x: (0.5 + base.x) * viewer.width, y: (0.5 + base.y) * viewer.height };
	const angle = (p: Point) => (Math.atan2(p.y - centre.y, p.x - centre.x) * 180) / Math.PI;
	let by = angle(now) - angle(start);
	// The short way round.
	by = ((((by + 180) % 360) + 360) % 360) - 180;
	return { ...base, rotation: base.rotation + by };
}

export type Side = 'left' | 'top' | 'right' | 'bottom';
/** The two corners of the kept picture each edge runs between (top left, top right, bottom right, bottom left). */
export const SIDE_CORNERS: Record<Side, [number, number]> = { left: [3, 0], top: [0, 1], right: [1, 2], bottom: [2, 3] };

/** An edge's handle dragged by (`dx`, `dy`) frame pixels: the movement in the picture's own axes (the matrix
 *  undone) crops that side, the picture keeping a hundredth of itself at least. */
export function cropDragged(base: Whole, side: Side, dx: number, dy: number, source: Size, frame: Size, fill: boolean, natural = false): Whole {
	const m = matrix(base, source, frame, fill, natural);
	const undo = inverted({ ...m, tx: 0, ty: 0 });
	if (!undo) return base;
	const d = apply(undo, { x: dx, y: dy });
	const c = { ...base.crop };
	const within = (v: number, most: number) => Math.min(Math.max(v, 0), Math.max(most, 0));
	if (side === 'left') c.left = within(base.crop.left + d.x / source.width, 1 - c.right - LEAST);
	else if (side === 'right') c.right = within(base.crop.right - d.x / source.width, 1 - c.left - LEAST);
	else if (side === 'top') c.top = within(base.crop.top + d.y / source.height, 1 - c.bottom - LEAST);
	else c.bottom = within(base.crop.bottom - d.y / source.height, 1 - c.top - LEAST);
	return { ...base, crop: c };
}

/** "120 % · 15° · cropped": the Transform row's reading (the phone's `TransformRow.reading`). */
export function reading(t: Whole): string {
	// −0 reads as 0.
	const parts = [`${Math.round(t.scale * 100)} %`, `${Math.round(t.rotation) + 0}°`];
	if (cropped(t)) parts.push('cropped');
	return parts.join(' · ');
}

/** A picture's box in a viewer, as CSS: its size before its transform (fitted or filling, at its own size where
 *  `natural`), and the transform that places it about the viewer's centre, for an element laid with its centre on
 *  the viewer's (`left: 50%; top: 50%`). The crop is a `clip-path`, the rest staying where it was. */
export function boxCss(t: Whole, source: Size, viewer: Size, fill: boolean, natural = false): { width: number; height: number; transform: string; clip: string } {
	const k = fit(source, viewer, fill, natural);
	const pc = (v: number) => Math.round(Math.min(Math.max(v, 0), 1 - LEAST) * 100000) / 1000;
	const px = (v: number) => Math.round(v * 1000) / 1000;
	return {
		width: source.width * k,
		height: source.height * k,
		transform: `translate(-50%, -50%) translate(${px(t.x * viewer.width)}px, ${px(t.y * viewer.height)}px) rotate(${px(t.rotation)}deg) scale(${px(t.scale)})`,
		clip: cropped(t) ? `inset(${pc(t.crop.top)}% ${pc(t.crop.right)}% ${pc(t.crop.bottom)}% ${pc(t.crop.left)}%)` : 'none'
	};
}
