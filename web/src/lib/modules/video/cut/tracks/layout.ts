// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline's layout and time maths (module `video-editor`), as the phone's `TimelineTracks.swift` has them: its
 * measurements, the zoom (fitted until a pinch, fine while held still), the rows (the lanes over the storyline, the
 * storyline, the lanes under it, the sounds apart), the ruler, where a block or a waiting piece would land, the box,
 * and the snap to the playhead. Plain functions with no page behind them, tested by `npm test`
 * (scripts/tracks.test.mjs); `Tracks.svelte` draws with them.
 */
import { speedWords } from '../model.ts';
import { duration, frame, length as itemLength, overlayLength, speedOf, starts, type Timeline } from '../../storyline.ts';

/** A lane's height, the sound drawn under a storyline clip's picture, the space between rows, the ruler's height and
 *  a bracket's width: the phone's, in CSS pixels. */
export const LANE = 56;
export const STRIP = 24;
export const GAP = 6;
export const RULER = 18;
export const BRACKET = 16;
/** A block is never narrower than this, so a very short one can still be seen and taken. */
export const NARROWEST = 6;
/** A thumbnail's width along a block: a lane's height at 16:9. */
export const TILE = Math.round((LANE * 16) / 9);

/** Whether a lane clip's sound is drawn along its foot, as a storyline clip's is under its picture: a video heard
 *  from its lane (not a picture or a title, nor a clip whose sound was separated), once its peaks are read, and only
 *  where its film has sound (`peaks`: how many were read; none yet, or none at all, and nothing is drawn). */
export const laneWave = (o: { kind?: string; sound_apart?: boolean }, peaks: number | null): boolean => (o.kind ?? 'video') === 'video' && !o.sound_apart && !!peaks;
/** A lane clip's picture where its sound is drawn along its foot (`laneWave`): the lane is no taller for it, as the
 *  phone's lanes are (`LANE`), so the picture gives the room. */
export const LANE_PICTURE = LANE - STRIP;
/** Where a storyline clip's sound is drawn: under its picture where the rows leave room (`Rows.stripped`), else along
 *  its foot as a lane clip's (`laneWave`; the owner, 2026-12-21, P-34), else not at all. */
export const storylineWave = (it: { kind?: string; sound_apart?: boolean }, stripped: boolean, peaks: number | null): 'under' | 'foot' | null => (stripped ? 'under' : laneWave(it, peaks) ? 'foot' : null);

/** The timeline's own height with `rows` rows in view: the phone shows two and a part of a third (2.3). */
export const heightFor = (rows: number) => RULER + GAP + rows * (LANE + GAP);

/** What is chosen: by kind and index into `timeline.items`, `timeline.audio` or `timeline.overlays` (the phone's
 *  `VideoModel.Selection`). */
export type Sel = { kind: 'item' | 'sound' | 'overlay'; index: number };
/** A piece waiting above the timeline, being dragged onto it. */
export type Piece = { id: string; kind: 'video' | 'picture' | 'title'; key: string; seconds: number; name: string };
/** Where a piece or a moved block lands: among the storyline's items, or on a lane from a time. Lane 0 is just over
 *  the storyline, -1 just under it; one past the highest (or lowest) is a new lane. */
export type Place = { storyline: number } | { lane: number; at_s: number };

export const same = (a: Sel | null | undefined, b: Sel | null | undefined) => !!a && !!b && a.kind === b.kind && a.index === b.index;
export const among = (all: Sel[], s: Sel) => all.some((o) => same(o, s));

// ---------- zoom

const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

/** Pixels a second until a pinch: the whole timeline in the half of the width right of the playhead at its start, so
 *  a timeline opens whole and stays whole as clips are added. */
export function fitScale(width: number, length: number): number {
	return clamp((width / 2 - 24) / Math.max(length, 1), 4, 120);
}
/** A pinched zoom, kept within what the timeline draws. */
export const pinched = (pps: number) => clamp(pps, 4, 400);
/** The fine zoom, while a bracket or a scrub is held still: a few pixels a frame, and never less than six times the
 *  zoom it came from. */
export function fineScale(pps: number, fps: number): number {
	return Math.min(Math.max(pps * 6, Math.max(fps, 1) * 4), 1200);
}
/** The time under the playhead's line after zooming to `to` about the time `t`, which stays where it is on the
 *  screen. */
export function zoomAbout(t: number, view: number, pps: number, to: number): number {
	return Math.max(0, t - ((t - view) * pps) / to);
}

// ---------- points and seconds

/** The timeline's time at `x` pixels from the timeline's left edge: `view` is the time under the playhead's line, in
 *  the middle of `width`. */
export const timeAt = (x: number, view: number, pps: number, width: number) => view + (x - width / 2) / pps;
/** Where the time `t` is, pixels from the timeline's left edge. */
export const xOf = (t: number, view: number, pps: number, width: number) => width / 2 + (t - view) * pps;
/** A time kept on the timeline. */
export const within = (t: number, length: number) => clamp(t, 0, Math.max(length, 0));
/** `at` moved to the playhead when within `near` pixels of it (the phone's ten points), else as it is. */
export function snap(at: number, playhead: number, pps: number, near = 10): number {
	return Math.abs(at - playhead) * pps < near ? playhead : at;
}
/** The playhead a step of `frames` frames on, on a frame of the timeline and kept on it. */
export function step(t: Timeline, at: number, frames: number): number {
	const f = frame(t);
	return within((Math.round(at / f) + frames) * f, duration(t));
}

// ---------- the rows

const lane = (o: { lane?: number }) => o.lane ?? 0;
/** A sound apart's length on the timeline. */
export const soundLength = (s: { in_s: number; out_s: number; speed?: number }) => Math.max(0, s.out_s - s.in_s) / speedOf(s);
/** How many lanes over the storyline hold something. */
export function lanesOver(t: Timeline): number {
	return Math.max(-1, ...(t.overlays ?? []).map(lane).filter((l) => l >= 0)) + 1;
}
/** How many lanes under the storyline hold something. */
export function lanesUnder(t: Timeline): number {
	return Math.max(0, ...(t.overlays ?? []).map((o) => -lane(o)));
}
/** Each sound's row under the storyline, from 0: a sound goes in the first row whose sounds it doesn't overlap, taken
 *  in the order they start (the phone's `Project.soundLanes`). */
export function soundLanes(t: Timeline): number[] {
	const sounds = t.audio ?? [];
	const ends: number[] = [];
	const rows = sounds.map(() => 0);
	const order = sounds.map((_, i) => i).sort((a, b) => sounds[a].at_s - sounds[b].at_s || a - b);
	for (const i of order) {
		const s = sounds[i];
		const free = ends.findIndex((e) => e <= s.at_s + 1e-9);
		const row = free >= 0 ? free : ends.length;
		rows[i] = row;
		ends[row] = s.at_s + soundLength(s);
	}
	return rows;
}

/** The rows as they are laid out, in the rows' own pixels (from the top of what scrolls, under the ruler). */
export type Rows = {
	over: number;
	under: number;
	/** Each sound's row, and how many rows they take. */
	soundRow: number[];
	sounds: number;
	/** The storyline has room for each clip's sound under its picture: at most one row of sounds apart. */
	stripped: boolean;
	/** The storyline's height: a lane, and the sound strip where there is room. */
	storyline: number;
	/** Room above the rows where they don't fill the timeline. */
	topPad: number;
	/** Each row's top: the lanes by their number, the storyline, the sounds' rows. */
	lanes: Map<number, number>;
	storylineTop: number;
	soundTops: number[];
	/** The rows' whole height, the room above included, and how far they can scroll. */
	content: number;
	maxScroll: number;
};

/** The rows of `t` in a timeline whose rows have `seen` pixels of height. Where they don't fill it, the storyline
 *  sits in the middle, with a space above it and below it to drop a clip on a new lane (the owner, 2026-12-17). */
export function layout(t: Timeline, seen: number): Rows {
	const over = lanesOver(t);
	const under = lanesUnder(t);
	const soundRow = soundLanes(t);
	const sounds = Math.max(-1, ...soundRow) + 1;
	const stripped = sounds <= 1;
	const storyline = LANE + (stripped ? STRIP : 0);
	const only = 8 + (over + under + sounds) * (LANE + GAP) + storyline;
	const topPad = Math.max(0, Math.round((seen - only) / 2));
	let y = 4 + topPad;
	const lanes = new Map<number, number>();
	for (let l = over - 1; l >= 0; l--) {
		lanes.set(l, y);
		y += LANE + GAP;
	}
	const storylineTop = y;
	y += storyline + GAP;
	for (let n = 0; n < under; n++) {
		lanes.set(-(n + 1), y);
		y += LANE + GAP;
	}
	const soundTops: number[] = [];
	for (let n = 0; n < sounds; n++) {
		soundTops.push(y);
		y += LANE + GAP;
	}
	const content = only + topPad;
	return { over, under, soundRow, sounds, stripped, storyline, topPad, lanes, storylineTop, soundTops, content, maxScroll: Math.max(0, content - seen) };
}

/** How far the rows scroll for the storyline to be in view, in the middle where there are rows above and below it. */
export function showStoryline(r: Rows, seen: number): number {
	return clamp(r.storylineTop - (seen - r.storyline) / 2, 0, r.maxScroll);
}

/** Lanes up for a drag of `dy` pixels down the screen. */
export const lanesFor = (dy: number) => {
	const n = -Math.round(dy / (LANE + GAP));
	return n === 0 ? 0 : n;
};

// ---------- the blocks

/** A block on its row: what it is, when it starts and how long it is on the timeline, its row's top and height. */
export type Block = { sel: Sel; start: number; length: number; top: number; height: number };

/** Every block of the timeline, where the rows put it. An overlay on a lane the rows don't hold has none. */
export function blocks(t: Timeline, r: Rows): Block[] {
	const out: Block[] = [];
	const at = starts(t);
	t.items.forEach((it, index) => out.push({ sel: { kind: 'item', index }, start: at[index], length: itemLength(it), top: r.storylineTop, height: r.storyline }));
	(t.overlays ?? []).forEach((o, index) => {
		const top = r.lanes.get(lane(o));
		if (top !== undefined) out.push({ sel: { kind: 'overlay', index }, start: o.at_s ?? 0, length: overlayLength(o), top, height: LANE });
	});
	(t.audio ?? []).forEach((s, index) => {
		const top = r.soundTops[r.soundRow[index]];
		if (top !== undefined) out.push({ sel: { kind: 'sound', index }, start: s.at_s, length: soundLength(s), top, height: LANE });
	});
	return out;
}

/** A wire as the tracks draw it (docs/VIDEO.md, "The wire"): from the piece wired down (or up) to its sound, at the
 *  time `at` where the two first lie over each other (the later of their starts), between the rows' pixels `top`
 *  and `top + height`. */
export type Wire = { from: Sel; to: Sel; at: number; top: number; height: number };

/** The wires between the blocks: one for each storyline clip and lane video wired to a sound that is still there. */
export function wires(t: Timeline, all: Block[]): Wire[] {
	const of = (kind: Sel['kind'], index: number) => all.find((b) => b.sel.kind === kind && b.sel.index === index);
	const out: Wire[] = [];
	const one = (wire: string | undefined, kind: 'item' | 'overlay', index: number) => {
		const j = wire ? (t.audio ?? []).findIndex((s) => s.id === wire) : -1;
		const [a, b] = [of(kind, index), j < 0 ? undefined : of('sound', j)];
		if (!a || !b) return;
		const [top, bottom] = a.top < b.top ? [a.top + a.height, b.top] : [b.top + b.height, a.top];
		out.push({ from: a.sel, to: b.sel, at: Math.max(a.start, b.start), top, height: Math.max(0, bottom - top) });
	};
	t.items.forEach((it, i) => one(it.wire, 'item', i));
	(t.overlays ?? []).forEach((o, k) => one(o.wire, 'overlay', k));
	return out;
}

/** How far before the timeline's start the earliest block begins, in seconds: 0 where none does. What lies there
 *  is shown and never exported (the owner, 2026-12-23). */
export const before = (all: Block[]) => Math.max(0, ...all.map((b) => -b.start));

/** A block's width at `pps` pixels a second. */
export const widthOf = (length: number, pps: number) => Math.max(length * pps, NARROWEST);

/** What a bracket sets: a storyline clip's in or out (the clip's seconds), a sound's or an overlay's start or end on
 *  the timeline. `null` where there is no such block. */
export function edgeValue(t: Timeline, s: Sel, edge: 'start' | 'end'): number | null {
	if (s.kind === 'item') {
		const it = t.items[s.index];
		return it ? (edge === 'start' ? it.in_s : it.out_s) : null;
	}
	if (s.kind === 'sound') {
		const a = t.audio?.[s.index];
		return a ? (edge === 'start' ? a.at_s : a.at_s + soundLength(a)) : null;
	}
	const o = t.overlays?.[s.index];
	return o ? (edge === 'start' ? (o.at_s ?? 0) : (o.at_s ?? 0) + overlayLength(o)) : null;
}

/** Where on the timeline a block's edge is. */
export function edgeTime(t: Timeline, s: Sel, edge: 'start' | 'end'): number {
	if (s.kind !== 'item') return edgeValue(t, s, edge) ?? 0;
	const it = t.items[s.index];
	if (!it) return 0;
	return starts(t)[s.index] + (edge === 'start' ? 0 : itemLength(it));
}

/** The time the picture shows while an edge is trimmed: the block's first frame for its start, its last for its end. */
export function edgeShown(t: Timeline, s: Sel, edge: 'start' | 'end'): number {
	const at = edgeTime(t, s, edge);
	return edge === 'start' ? at : Math.max(edgeTime(t, s, 'start'), at - frame(t));
}

/** Seconds of what a bracket sets to a second of the timeline: a storyline clip's in and out are in its own seconds,
 *  so its speed; a sound's and an overlay's edges are the timeline's. */
export function edgeRate(t: Timeline, s: Sel): number {
	return s.kind === 'item' && t.items[s.index] ? speedOf(t.items[s.index]) : 1;
}

/** A bracket's value after a drag of `dx` pixels from `base`, at `pps`; once fine, from where fine began. */
export function dragged(base: number, dx: number, pps: number, rate: number, fine?: { dx: number; value: number } | null): number {
	return fine ? fine.value + ((dx - fine.dx) / pps) * rate : base + (dx / pps) * rate;
}

// ---------- where things land

/** Where the pointer is over the timeline: pixels from the timeline's own left and top (the ruler included). */
export type Point = { x: number; y: number };
/** The timeline as it is seen: its size, the time under the playhead, the zoom, and how far the rows are scrolled. */
export type Seen = { width: number; height: number; view: number; pps: number; scroll: number };

/** How many of the storyline's clips have their middle before `time`: the place among them of what is put there. */
export function placeAt(t: Timeline, time: number, but = -1): number {
	const at = starts(t);
	return t.items.reduce((n, it, i) => (i !== but && at[i] + itemLength(it) / 2 < time ? n + 1 : n), 0);
}

/** Where what is let go at `p` would go (the phone's `spot`): into the storyline among its clips, or on a lane from
 *  the pointer's time; above the highest lane or under the lowest, a new one. A title lies over the storyline rather
 *  than in it. `null` off the timeline. */
export function spot(t: Timeline, r: Rows, seen: Seen, p: Point, kind: 'video' | 'picture' | 'title' = 'video'): Place | null {
	if (p.x < 0 || p.y < 0 || p.x >= seen.width || p.y >= seen.height) return null;
	const at_s = within(timeAt(p.x, seen.view, seen.pps, seen.width), duration(t));
	const y = p.y - RULER + seen.scroll;
	const on = (top: number, height: number) => y >= top - GAP / 2 && y < top + height + GAP / 2;
	for (let l = 0; l < r.over; l++) if (on(r.lanes.get(l)!, LANE)) return { lane: l, at_s };
	const highest = r.over > 0 ? r.lanes.get(r.over - 1)! : r.storylineTop;
	if (p.y < RULER || y < highest - GAP / 2) return { lane: r.over, at_s };
	if (on(r.storylineTop, r.storyline)) return kind === 'title' ? { lane: 0, at_s } : { storyline: placeAt(t, at_s) };
	for (let n = 0; n < r.under; n++) if (on(r.lanes.get(-(n + 1))!, LANE)) return { lane: -(n + 1), at_s };
	return { lane: -(r.under + 1), at_s };
}

/** How a place is drawn while something is held over it, in the rows' own pixels and the timeline's seconds: a line
 *  between the storyline's clips, or the length of what is held on its lane (a thin bar where a new lane would
 *  open). */
export type Mark = { line: true; at: number; top: number; height: number } | { line: false; at: number; length: number; top: number; height: number };

export function markOf(t: Timeline, r: Rows, place: Place, seconds: number): Mark {
	if ('storyline' in place) {
		const at = place.storyline < t.items.length ? starts(t)[place.storyline] : t.items.reduce((s, it) => s + itemLength(it), 0);
		return { line: true, at, top: r.storylineTop - 4, height: r.storyline + 8 };
	}
	const l = place.lane;
	const known = r.lanes.get(l);
	if (known !== undefined) return { line: false, at: place.at_s, length: seconds, top: known, height: LANE };
	// A new lane: a bar where it would open, above the highest or under the lowest.
	const top =
		l >= 0
			? Math.max(0, (l > 0 ? (r.lanes.get(l - 1) ?? r.storylineTop) : r.storylineTop) - GAP - 4)
			: (r.lanes.get(l + 1) ?? r.storylineTop) + (l + 1 < 0 ? LANE : r.storyline) + 2;
	return { line: false, at: place.at_s, length: seconds, top, height: 6 };
}

/** Where a held block lands when let go `dx` pixels across and `dy` down from where it was, the pointer then at `p`
 *  (the phone's `drop`). `null` where it stays as it is.
 *  - A storyline clip: on a lane where it is let go over or under the storyline, from where it was in time; else the
 *    place its middle reached among the other clips (the index it ends at, as `storyline.ts`'s `move` takes it).
 *  - A sound: anywhere in time, to the playhead when near it (its lane is nothing).
 *  - An overlay: along its lane, onto another, or into the storyline; to the playhead when near it. Let go off the
 *    timeline, it moves by the lanes the drag crossed. */
export function landing(t: Timeline, r: Rows, seen: Seen, s: Sel, dx: number, dy: number, p: Point | null, playhead: number): Place | null {
	const dt = dx / seen.pps;
	if (s.kind === 'item') {
		const it = t.items[s.index];
		if (!it) return null;
		const at = starts(t)[s.index];
		const where = p && spot(t, r, seen, p, it.kind ?? 'video');
		if (where && 'lane' in where) return { lane: where.lane, at_s: Math.max(0, at + dt) };
		const place = placeAt(t, at + itemLength(it) / 2 + dt, s.index);
		return place === s.index ? null : { storyline: place };
	}
	if (s.kind === 'sound') {
		const a = t.audio?.[s.index];
		return a ? { lane: 0, at_s: Math.max(Math.min(0, a.at_s), snap(a.at_s + dt, playhead, seen.pps)) } : null;
	}
	const o = t.overlays?.[s.index];
	if (!o) return null;
	// One that lies before the timeline's start (moved there on its wire) goes no further before it.
	const at_s = Math.max(Math.min(0, o.at_s ?? 0), snap((o.at_s ?? 0) + dt, playhead, seen.pps));
	const where = p && spot(t, r, seen, p, o.kind ?? 'video');
	if (where && 'storyline' in where) return where;
	return { lane: where ? where.lane : lane(o) + lanesFor(dy), at_s };
}

// ---------- the box

/** Every block a box covers, in the rows' own pixels (`x` from the timeline's start, less nothing for the playhead:
 *  time 0 is at 0). */
export function boxed(all: Block[], pps: number, box: { x0: number; y0: number; x1: number; y1: number }): Sel[] {
	const [l, rgt] = [Math.min(box.x0, box.x1), Math.max(box.x0, box.x1)];
	const [top, bottom] = [Math.min(box.y0, box.y1), Math.max(box.y0, box.y1)];
	return all
		.filter((b) => {
			const x = b.start * pps;
			return x < rgt && x + widthOf(b.length, pps) > l && b.top < bottom && b.top + b.height > top;
		})
		.map((b) => b.sel);
}

// ---------- the ruler

const STEPS = [1 / 30, 0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600];
/** The seconds between the ruler's marks: the first step that keeps them 56 pixels apart. */
export const rulerStep = (pps: number) => STEPS.find((s) => s * pps >= 56) ?? 600;
/** A mark's words: "0:15", or "0.25 s" for a part of a second. */
export function mark(t: number): string {
	if (t < 60 && Math.abs(t - Math.round(t)) > 1e-6) return `${t.toFixed(t < 10 ? 2 : 1)} s`;
	const s = Math.round(t);
	return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}
/** The marks in view (and one before), as times: from the timeline's start to its end. */
export function marks(seen: Pick<Seen, 'width' | 'view' | 'pps'>, length: number): number[] {
	const by = rulerStep(seen.pps);
	const first = Math.max(0, Math.floor(timeAt(0, seen.view, seen.pps, seen.width) / by) - 1);
	const last = Math.min(Math.floor(Math.max(length, 1) / by + 1e-9), Math.ceil(timeAt(seen.width, seen.view, seen.pps, seen.width) / by));
	const out: number[] = [];
	for (let n = first; n <= last && out.length < 400; n++) out.push(n * by);
	return out;
}

/** A time as the page writes it: "0:06.50". */
export function clock(s: number): string {
	const t = Math.max(0, s);
	const whole = Math.floor(t / 60);
	return `${whole}:${(t - whole * 60).toFixed(2).padStart(5, '0')}`;
}

/** A speed as the page writes it, the slow ones as fractions (the owner's choice): "2×", "1.5×", "½×". */
/** A speed's words, the page's own (`speedWords`: ¼×, ½×, ¾× where slow; the owner, 2026-12-17). */
export const speedLabel = speedWords;

// ---------- thumbnails and sound

const TILES = [0.5, 1, 2, 5, 10, 30, 60, 120, 300, 600, 1800];
/** The seconds of a clip between a block's thumbnails: the first step that makes each a thumbnail wide at least, at
 *  the clip's `speed`. */
export const tileStep = (pps: number, speed = 1) => TILES.find((s) => (s / speed) * pps >= TILE) ?? 3600;

/** A block's thumbnails in view: each the clip's frame at `t` (a multiple of the step, so the same pictures serve as
 *  the block is trimmed or moved), drawn from `x` pixels of the block for `width`. `from` and `to` are the pixels of
 *  the block in view. */
export function tiles(in_s: number, out_s: number, speed: number, pps: number, by: number, from: number, to: number): { n: number; t: number; x: number; width: number }[] {
	const out: { n: number; t: number; x: number; width: number }[] = [];
	const width = (by / speed) * pps;
	if (!(width > 0) || out_s <= in_s) return out;
	const first = Math.max(Math.floor(in_s / by), Math.floor((in_s + (from / pps) * speed) / by));
	for (let n = first; n * by < out_s && out.length < 200; n++) {
		const x = ((n * by - in_s) / speed) * pps;
		if (x > to) break;
		out.push({ n, t: n * by, x, width });
	}
	return out;
}

/** The loudest of `peaks` (at `rate` a second) in each `step` pixels of a strip `width` wide showing the clip from
 *  `start` to `end` seconds, for the pixels `from` to `to` of it: one height (0 to 1) per bar. */
export function bars(peaks: ArrayLike<number>, rate: number, start: number, end: number, width: number, from: number, to: number, step = 2): number[] {
	const out: number[] = [];
	if (!(width > 0) || end <= start) return out;
	for (let x = from; x < to; x += step) {
		const a = Math.max(0, Math.floor((start + (x / width) * (end - start)) * rate));
		const b = Math.min(peaks.length, Math.max(a + 1, Math.floor((start + ((x + step) / width) * (end - start)) * rate)));
		let peak = 0;
		for (let i = a; i < b; i++) if (peaks[i] > peak) peak = peaks[i];
		out.push(peak);
	}
	return out;
}
