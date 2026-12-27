// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * What a timeline shows and sounds at a time (module `video-editor`; docs/VIDEO.md, "Timelines"), as the server's
 * export composes it (`tonality_worker::timeline`): the lanes under the storyline, the storyline, the lanes over it,
 * low to high; each layer at its own time, speed, fades and opacity. Plain functions for the web's viewer
 * (`Viewer.svelte`, `player.svelte.ts`), tested by `npm test` (scripts/viewer.test.mjs).
 */
import { speedOf } from '../storyline.ts';
import { pieceLevel, type Level } from './gain.ts';
import type { Timeline, Title, Transform } from '../storyline';

/** What is chosen on the timeline, by kind and place (the phone's `VideoModel.Selection`). */
export type Sel = { kind: 'item' | 'sound' | 'overlay'; index: number };

const rate = (t: Timeline) => Math.max(t.fps_num, 1) / Math.max(t.fps_den, 1);
const number = (v: number | undefined, otherwise: number) => (typeof v === 'number' && Number.isFinite(v) ? v : otherwise);
/** A hair's leeway for a time written in decimals, in frames (the export's). */
const HAIR = 1e-6;

/** Fades kept within a stretch `length` long (the server's `Fades::within`, the phone's `keepFades`): none below
 *  0, each at most all of it, and both scaled down alike where they add up to more. */
export function fadesWithin(fadeIn: number | undefined, fadeOut: number | undefined, length: number): { fadeIn: number; fadeOut: number } {
	const all = Math.max(length, 0);
	let a = Math.min(Math.max(number(fadeIn, 0), 0), all);
	let b = Math.min(Math.max(number(fadeOut, 0), 0), all);
	if (a + b > all) {
		const k = all / (a + b);
		[a, b] = [a * k, b * k];
	}
	return { fadeIn: a, fadeOut: b };
}

/** How much shows `t` seconds into a stretch `length` long that fades over `fadeIn` and `fadeOut`, 0 to 1: linear
 *  in the timeline's time (the server's `Fades::at`). */
export function shows(t: number, length: number, fadeIn = 0, fadeOut = 0): number {
	const f = fadesWithin(fadeIn, fadeOut, length);
	let k = 1;
	if (f.fadeIn > 0) k = Math.min(k, t / f.fadeIn);
	if (f.fadeOut > 0) k = Math.min(k, (length - t) / f.fadeOut);
	return Math.min(Math.max(k, 0), 1);
}

/** The frames each item takes on the storyline: its length at its speed at the timeline's rate, one at least (the
 *  server's `Timeline::frames_of`). */
export function itemFrames(t: Timeline): number[] {
	const fps = rate(t);
	return t.items.map((it) => Math.max(1, Math.round((Math.max(0, it.out_s - it.in_s) / speedOf(it)) * fps)));
}

/** The timeline's length in frames, as an export has it (`Timeline::length_frames`): the storyline's frames, or to
 *  the last frame within an overlay or a separated sound that goes on past it. */
export function totalFrames(t: Timeline): number {
	const fps = rate(t);
	let frames = itemFrames(t).reduce((a, b) => a + b, 0);
	const ends: number[] = [];
	for (const s of t.audio ?? []) ends.push(Math.max(s.at_s, 0) + Math.max(0, s.out_s - s.in_s) / speedOf(s));
	for (const o of t.overlays ?? []) ends.push(number(o.at_s, 0) + overlaySeconds(o));
	for (const end of ends) if (Number.isFinite(end)) frames = Math.max(frames, Math.max(0, Math.ceil(end * fps - HAIR)));
	return frames;
}

/** The timeline's length, in seconds, frame for frame as an export has it. */
export const totalSeconds = (t: Timeline) => totalFrames(t) / rate(t);

/** The time of the frame an export shows at `time`: the frame it falls in, the last one at the timeline's end. */
export function frameTime(t: Timeline, time: number): number {
	const fps = rate(t);
	const last = Math.max(totalFrames(t) - 1, 0);
	return Math.min(Math.max(Math.floor(time * fps + HAIR), 0), last) / fps;
}

const overlaySeconds = (o: { kind?: string; in_s?: number; out_s: number; speed?: number }) => Math.max(0, o.out_s - number(o.in_s, 0)) / ((o.kind ?? 'video') === 'video' ? speedOf(o) : 1);

/** One layer of the picture: a storyline item or an overlay, where it lies on the timeline and how it plays. */
export type Layer = {
	/** Its own id, kept through its edits (its place where a timeline saved long ago gave it none). */
	id: string;
	sel: Sel;
	kind: 'video' | 'picture' | 'title';
	key: string;
	/** Its lane; `null` for the storyline's. */
	lane: number | null;
	/** Where it lies on the timeline, seconds: from `start` to `end` (not included). */
	start: number;
	end: number;
	/** A video's cut of its clip, and how fast it plays; a picture's and a title's speed is 1. */
	inS: number;
	outS: number;
	speed: number;
	/** How much it covers what is under it, before its fades. */
	opacity: number;
	fadeIn: number;
	fadeOut: number;
	transform: Transform | undefined;
	title?: Title;
	/** A storyline clip's or a lane video's own grade, where it has one in place of its clip's. */
	grade?: Record<string, unknown> | null;
	/** Its sound plays apart (from the timeline's `audio`), or it has none: its picture is silent. */
	silent: boolean;
	/** Its own level on top of its clip's (`gain.ts`). */
	level: Level;
};

/** Every layer of the timeline in the order the export draws them, bottom first (`overlay::drawn`): the lanes under
 *  the storyline, the farthest first; the storyline's items; the lanes over it, low to high; on a lane, in the order
 *  they start. The storyline's items lie frame for frame as an export lays them. */
export function layers(t: Timeline): Layer[] {
	const fps = rate(t);
	const frames = itemFrames(t);
	let at = 0;
	const story: Layer[] = t.items.map((it, index) => {
		const start = at / fps;
		at += frames[index];
		const picture = it.kind === 'picture';
		return {
			id: it.id ?? `item-${index}`,
			sel: { kind: 'item', index },
			kind: picture ? 'picture' : 'video',
			key: it.key,
			lane: null,
			start,
			end: at / fps,
			inS: it.in_s,
			outS: it.out_s,
			speed: speedOf(it),
			opacity: 1,
			fadeIn: number(it.fade_in, 0),
			fadeOut: number(it.fade_out, 0),
			transform: it.transform,
			grade: it.grade,
			silent: picture || !!it.sound_apart,
			level: pieceLevel(it)
		};
	});
	const over: Layer[] = (t.overlays ?? []).map((o, index) => {
		const kind = o.kind ?? 'video';
		const start = number(o.at_s, 0);
		const opacity = number(o.opacity, 1);
		return {
			id: o.id ?? `overlay-${index}`,
			sel: { kind: 'overlay', index },
			kind,
			key: o.key,
			lane: Math.round(number(o.lane, 0)),
			start,
			end: start + overlaySeconds(o),
			inS: number(o.in_s, 0),
			outS: o.out_s,
			speed: kind === 'video' ? speedOf(o) : 1,
			opacity: Math.min(Math.max(opacity, 0), 1),
			fadeIn: number(o.fade_in, 0),
			fadeOut: number(o.fade_out, 0),
			transform: o.transform,
			title: kind === 'title' ? (o.title ?? {}) : undefined,
			grade: kind === 'video' ? o.grade : undefined,
			silent: kind !== 'video' || !!o.sound_apart,
			level: pieceLevel(o)
		};
	});
	over.sort((a, b) => a.lane! - b.lane! || a.start - b.start);
	return [...over.filter((o) => o.lane! < 0), ...story, ...over.filter((o) => o.lane! >= 0)];
}

/** Whether a layer (or a sound) lies over `time`: from the first frame at or after its start to the last before its
 *  end, as the export counts them. */
export const covers = (l: { start: number; end: number }, time: number, fps = 30) => time >= l.start - HAIR / fps && time < l.end - HAIR / fps;

/** A layer's clip's own time at `time` on the timeline, at its speed: `in + (time − start) × speed`, held at its
 *  cut's ends. */
export function clipTime(l: { start: number; inS: number; outS: number; speed: number }, time: number): number {
	return Math.min(Math.max(l.inS + (time - l.start) * l.speed, l.inS), Math.max(l.outS, l.inS));
}

/** How much a layer covers what is under it at `time`: its opacity through its fades (`Layer::covering`). */
export function covering(l: Layer, time: number): number {
	return l.opacity * shows(time - l.start, l.end - l.start, l.fadeIn, l.fadeOut);
}

/** When nothing of layer `index` is seen, seconds of the timeline: while a film over it (later in the export's
 *  order) covers the whole frame (`fills`, by its place: `transform.fillsFrame`) at its full opacity, outside its
 *  fades. The viewer rests a silent clip there rather than play it unseen (a phone decodes few films at once); the
 *  export draws it all the same, under the other. */
export function veils(all: Layer[], index: number, fills: (over: Layer) => boolean): { from: number; to: number }[] {
	const under = all[index];
	const out: { from: number; to: number }[] = [];
	for (const over of all.slice(index + 1)) {
		if (over.kind !== 'video' || over.opacity < 1 || over.end <= under.start || over.start >= under.end || !fills(over)) continue;
		const f = fadesWithin(over.fadeIn, over.fadeOut, over.end - over.start);
		const [from, to] = [Math.max(over.start + f.fadeIn, under.start), Math.min(over.end - f.fadeOut, under.end)];
		if (to > from) out.push({ from, to });
	}
	// Stretches that touch are one.
	const joined: { from: number; to: number }[] = [];
	for (const v of out.sort((a, b) => a.from - b.from)) {
		const last = joined.at(-1);
		if (last && v.from <= last.to + HAIR) last.to = Math.max(last.to, v.to);
		else joined.push({ ...v });
	}
	return joined;
}

/** The clip a player's clock keeps to at `time`, of those lying there with a film to follow: one of which something
 *  is seen before one of which nothing is (veiled there: `veils`), so the clock keeps to the picture on screen and
 *  never to a film playing under another for its sound alone; then one with a sound before a silent one; then the
 *  earliest. A veiled one where no other is (the film over it has no preview to play yet); none of none. */
export function leading<T extends { start: number; sound: unknown; veiled?: { from: number; to: number }[] }>(among: T[], time: number): T | null {
	const hidden = (c: T) => !!c.veiled?.some((v) => time >= v.from && time < v.to);
	let best: T | null = null;
	for (const c of among) {
		if (!best) best = c;
		else if (hidden(c) !== hidden(best)) best = hidden(c) ? best : c;
		else if (!!c.sound !== !!best.sound) best = c.sound ? c : best;
		else if (c.start < best.start) best = c;
	}
	return best;
}

/** The layers showing at `time`, bottom first, each with its clip's time and how much it covers. */
export function showing(all: Layer[], time: number, fps = 30): { layer: Layer; at: number; opacity: number }[] {
	return all.filter((l) => covers(l, time, fps)).map((layer) => ({ layer, at: clipTime(layer, time), opacity: covering(layer, time) }));
}

/** A sound of the timeline: a clip's cut heard from `start` to `end`, at its speed (its pitch kept), fading in and
 *  out, at its own level on top of its clip's (`level`). `of`: the layer whose picture it comes with (a storyline
 *  clip's or a video overlay's own sound), or none for a sound apart. */
export type Sound = { id: string; key: string; of: string | null; start: number; end: number; inS: number; outS: number; speed: number; fadeIn: number; fadeOut: number; level: Level };

/** Everything heard: each storyline clip's and each video overlay's own sound, unless it is apart (then silent
 *  there), and each sound apart where it is laid, each with its own level (heard on top of its clip's: `level`). */
export function sounds(t: Timeline, all: Layer[] = layers(t)): Sound[] {
	const own: Sound[] = all
		.filter((l) => l.kind === 'video' && !l.silent)
		.map((l) => ({ id: l.id, key: l.key, of: l.id, start: l.start, end: l.end, inS: l.inS, outS: l.outS, speed: l.speed, fadeIn: l.fadeIn, fadeOut: l.fadeOut, level: l.level }));
	const apart: Sound[] = (t.audio ?? []).map((s, index) => {
		const speed = speedOf(s);
		const start = Math.max(s.at_s, 0);
		return { id: s.id ?? `sound-${index}`, key: s.key, of: null, start, end: start + Math.max(0, s.out_s - s.in_s) / speed, inS: s.in_s, outS: s.out_s, speed, fadeIn: number(s.fade_in, 0), fadeOut: number(s.fade_out, 0), level: pieceLevel(s) };
	});
	return [...own, ...apart];
}

/** A sound's level at `time`: `edit`, what it is heard at (its clip's own with its own added: `gain.ts`'s `heard`;
 *  silent where muted), through its fades; 0 outside it. */
export function level(s: Sound, time: number, edit: { volumeDb: number; muted: boolean } | undefined): number {
	if (!edit || edit.muted || time < s.start || time >= s.end) return 0;
	return 10 ** (edit.volumeDb / 20) * shows(time - s.start, s.end - s.start, s.fadeIn, s.fadeOut);
}

/** What a player must have ready at `time`: the layers and sounds lying over it, starting within `ahead` seconds
 *  (so each is loaded and at its first frame before its time) or ended within `behind` (so a scrub back finds it). */
export function near<T extends { start: number; end: number }>(all: T[], time: number, ahead: number, behind = 0.05): T[] {
	return all.filter((l) => time >= l.start - ahead && time < l.end + behind);
}

/** Where a player's element should be `time` into the timeline, for a cut that starts `preroll` seconds from now or
 *  is under way: its clip's time, and whether it is its turn yet. Before its start it runs up to its in point
 *  (never before the clip's start), so it is already moving when the cut comes. */
export function cue(l: { start: number; inS: number; outS: number; speed: number }, time: number): { at: number; early: boolean } {
	const early = time < l.start;
	return { at: early ? Math.max(l.inS + (time - l.start) * l.speed, 0) : clipTime(l, time), early };
}

/** Where a player's clock goes in a page frame, given the picture of the clip on screen: `was` is the clock a frame
 *  ago, `free` the clock run on since by the page's own time, `picture` where the clip's picture is on the timeline.
 *  The clock keeps to the picture and never goes back. Behind a picture that is `live` (turning over, its frames
 *  told as they are shown) it eases forward, a fifth of the way each frame (within `frame`, taken as it is). Ahead of
 *  the picture it runs no further than a `frame` past it: it stands while a film stalls or is still starting, and
 *  goes on with it. Null where they are `far` apart or more: the playhead was moved (a scrub, a cut changed), and
 *  the clip is sought to the clock instead. (A clock that ran on past a stalled film left the film to be sought
 *  forward once it was far enough behind, again at each stall: choppy playing; the owner, 2026-12-19.) */
export function follow(was: number, free: number, picture: number, frame: number, live: boolean, far: number): number | null {
	if (Math.abs(picture - free) >= far) return null;
	if (picture <= free) return Math.min(free, Math.max(was, picture + frame));
	if (!live) return free;
	return picture - free < frame ? picture : free + (picture - free) * 0.2;
}

/** A title's look as CSS for a viewer `viewer` large, as the server draws it (`tonality_worker::title`, the phone's
 *  `TitleRenderer`): its font a share of the frame's height, wrapped at nine tenths of the frame's width less its
 *  padding, padded by 0.45 × the font with a box (black at 55 %, its corners 0.6 × the padding) and 0.15 × without. */
export function titleLook(title: Title | undefined, viewer: { width: number; height: number }) {
	const t = title ?? {};
	const font = Math.min(Math.max(number(t.size, 0.06), 0.01), 0.5) * viewer.height;
	const pad = font * (t.box ? 0.45 : 0.15);
	return {
		font,
		pad,
		maxWidth: 0.9 * viewer.width,
		colour: /^#[0-9a-f]{6}$/i.test(t.colour ?? '') ? (t.colour as string) : '#ffffff',
		weight: t.bold ? 700 : 400,
		align: t.align === 'leading' ? 'left' : t.align === 'trailing' ? 'right' : 'center',
		box: !!t.box,
		radius: 0.6 * pad
	};
}
