// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline's edits (module `video-editor`), as the phone makes them (`Cut/Project.swift`, `Cut/Overlay.swift`,
 * `Cut/Title.swift`, and the page's model in `VideoEditor.swift`): the sounds apart, the lanes over and under the
 * storyline, pictures in it, clips moved between the two, speeds, fades, titles, where a picture sits in the frame,
 * and several chosen at once. Plain functions on the timeline as the server keeps it (`storyline.ts`'s types), each
 * answering a new timeline and leaving the one given as it was. The storyline's own (`add`, `move`, `trim`, `split`,
 * `removeAt`) are `storyline.ts`'s. Tested by `npm test` (scripts/cut.test.mjs, the phone's CutTests).
 */
import { pieceLevel, withLevel, type Level } from './gain.ts';
import { add, frame, length, locate, newId, overlayLength, removeAt, shown, split, speedOf, starts, storyline, withIds, type Item, type Overlay, type SeparatedSound, type Synced, type Timeline, type Title, type Transform } from '../storyline.ts';

/** What is chosen on the timeline: a storyline item, a sound apart or an overlay, by its index in its list (the phone's
 *  `VideoModel.Selection`). */
export type Sel = { kind: 'item' | 'sound' | 'overlay'; index: number };
/** A piece waiting above the timeline (the phone's `Waiting`): a clip, a picture or a title, `seconds` long. */
export type Piece = { id: string; kind: 'video' | 'picture' | 'title'; key: string; seconds: number; name: string };
/** Where a piece or a moved block lands: among the storyline's items (before item `storyline`), or on a lane from a
 *  time. */
export type Place = { storyline: number } | { lane: number; at_s: number };
/** A timeline changed, and where what was made or moved now is. */
export type Placed = { timeline: Timeline; index: number };

/** The speeds a clip may play at, and those offered first; the fades offered, seconds; how long a picture shows when
 *  it is added (the phone's `Project.speeds`, `speedChoices`, `fadeChoices`, `pictureSeconds`). */
export const SPEED = { min: 0.1, max: 16 };
export const SPEED_CHOICES = [0.25, 0.5, 0.75, 1, 1.5, 2, 4];
export const FADE_CHOICES = [0, 0.25, 0.5, 1, 2];
export const PICTURE_SECONDS = 4;

const clampSpeed = (s: number) => Math.min(Math.max(Number.isFinite(s) ? s : 1, SPEED.min), SPEED.max);
const soundsOf = (t: Timeline) => t.audio ?? [];
const overlaysOf = (t: Timeline) => t.overlays ?? [];
const isVideo = (o: Overlay) => (o.kind ?? 'video') === 'video';

/** `o` without `key` (a field left out where it is its default, as the phone writes it). */
function without<T extends object, K extends keyof T>(o: T, ...keys: K[]): T {
	const out = { ...o };
	for (const k of keys) delete out[k];
	return out;
}
/** `t` with its sounds or overlays; the list left out where it is empty, as the phone writes it. */
function withList(t: Timeline, list: 'audio' | 'overlays', value: SeparatedSound[] | Overlay[]): Timeline {
	return value.length ? { ...t, [list]: value } : without(t, list);
}
/** A speed or a fade set on `o`, left out at its default. */
function setNumber<T extends object>(o: T, key: string, value: number, dflt: number): T {
	return value === dflt ? without(o, key as keyof T) : { ...o, [key]: value };
}

// ---------- lengths and places

/** A sound's length on the timeline (its cut at its speed), and where it ends. */
export const soundLength = (s: SeparatedSound) => Math.max(0, s.out_s - s.in_s) / speedOf(s);
export const soundEnd = (s: SeparatedSound) => s.at_s + soundLength(s);
/** An overlay's start, lane and end on the timeline (what is left out is its default). */
export const startOf = (o: Overlay) => o.at_s ?? 0;
export const laneOf = (o: Overlay) => o.lane ?? 0;
export const endOf = (o: Overlay) => startOf(o) + overlayLength(o);

/** Where something chosen is on the timeline, from its start to its end. */
export function span(t: Timeline, s: Sel): { start: number; end: number } | null {
	if (s.kind === 'item') {
		const it = t.items[s.index];
		if (!it) return null;
		const start = starts(t)[s.index];
		return { start, end: start + shown(t, it) };
	}
	if (s.kind === 'sound') {
		const x = soundsOf(t)[s.index];
		return x ? { start: x.at_s, end: soundEnd(x) } : null;
	}
	const o = overlaysOf(t)[s.index];
	return o ? { start: startOf(o), end: endOf(o) } : null;
}

/** Whether `s` still names something of `t`. */
export function exists(t: Timeline, s: Sel): boolean {
	return !!(s.kind === 'item' ? t.items : s.kind === 'sound' ? soundsOf(t) : overlaysOf(t))[s.index];
}

/** The id of what `s` names. */
export function idOf(t: Timeline, s: Sel): string | undefined {
	return (s.kind === 'item' ? t.items : s.kind === 'sound' ? soundsOf(t) : overlaysOf(t))[s.index]?.id;
}

/** What has id `id` in `kind`'s list, found again after a change moved it. */
export function find(t: Timeline, kind: Sel['kind'], id: string | undefined): Sel | null {
	if (!id) return null;
	const list: { id?: string }[] = kind === 'item' ? t.items : kind === 'sound' ? soundsOf(t) : overlaysOf(t);
	const index = list.findIndex((e) => e.id === id);
	return index < 0 ? null : { kind, index };
}

// ---------- a clip's sound apart (the owner, 2026-12-16)

/** Item `i`'s sound separated: it goes under the storyline where the picture is, with the clip's speed, fades and
 *  own level (from then on the sound's own), and the picture plays silent. Null where it was separated already, or is a picture's. The sound's index. */
export function separateSound(t: Timeline, i: number): Placed | null {
	const it = t.items[i];
	if (!it || it.sound_apart || it.kind === 'picture') return null;
	let s: SeparatedSound = { id: newId(), key: it.key, in_s: it.in_s, out_s: it.out_s, at_s: starts(t)[i] };
	if (it.from) s.from = it.from;
	s = setNumber(s, 'speed', speedOf(it), 1);
	s = setNumber(s, 'fade_in', it.fade_in ?? 0, 0);
	s = setNumber(s, 'fade_out', it.fade_out ?? 0, 0);
	s = withLevel(s, pieceLevel(it));
	const items = [...t.items];
	items[i] = { ...it, sound_apart: true };
	const audio = [...soundsOf(t), s];
	return { timeline: { ...t, items, audio }, index: audio.length - 1 };
}

/** Item `i`'s sound back under its picture: the sounds apart cut from the same clip over the same part of it go (one
 *  removed or trimmed away before leaves nothing to remove). Where exactly one goes, the clip takes its level, as the
 *  sound was last heard; else it keeps its own. `t` itself where its sound is its own. */
export function rejoinSound(t: Timeline, i: number): Timeline {
	const it = t.items[i];
	if (!it?.sound_apart) return t;
	const items = [...t.items];
	const of = (s: SeparatedSound) => s.key === it.key && s.in_s < it.out_s && s.out_s > it.in_s;
	const gone = soundsOf(t).filter(of);
	items[i] = without(gone.length === 1 ? withLevel(it, pieceLevel(gone[0])) : it, 'sound_apart');
	const audio = soundsOf(t).filter((s) => !of(s));
	return withList({ ...t, items }, 'audio', audio);
}

/** Sound `j` trimmed as its edges are dragged: its start (its in with it, so its end stays put) or its end, kept in
 *  its clip (`clipDuration`), at least a frame long, and not before the timeline's start. */
export function trimSound(t: Timeline, j: number, edge: { start?: number; end?: number }, clipDuration: number): Timeline {
	const sounds = [...soundsOf(t)];
	if (!sounds[j]) return t;
	const s = { ...sounds[j] };
	const f = frame(t);
	// Its clip's seconds go `speed` to a second of the timeline.
	const sp = speedOf(s);
	if (edge.start !== undefined) {
		const lowest = Math.max(s.at_s - s.in_s / sp, 0);
		const at = Math.min(Math.max(edge.start, lowest), soundEnd(s) - f);
		s.in_s += (at - s.at_s) * sp;
		s.at_s = at;
	}
	if (edge.end !== undefined) {
		const at = Math.max(Math.min(edge.end, s.at_s + (clipDuration - s.in_s) / sp), s.at_s + f);
		s.out_s = s.in_s + (at - s.at_s) * sp;
	}
	sounds[j] = s;
	return { ...t, audio: sounds };
}

/** Sound `j` moved to start at `at` on the timeline (not before its start, or no further before it than it lies), and with it every video on a lane wired
 *  to it, by as much (those may come to lie before the timeline's start: they are kept whole, and what lies there
 *  is shown and not exported). A sound a storyline clip is wired to stays where that clip holds it. */
export function moveSound(t: Timeline, j: number, at: number): Timeline {
	const s = soundsOf(t)[j];
	if (!s) return t;
	if (s.id && wiredTo(t, s.id).items.length) return t;
	const dt = Math.max(Math.min(0, s.at_s), at) - s.at_s;
	return s.id && wiredTo(t, s.id).overlays.length ? shiftGroup(t, s.id, dt) : { ...t, audio: soundsOf(t).map((x, n) => (n === j ? { ...x, at_s: x.at_s + dt } : x)) };
}

// ---------- the wire (the owner, 2026-12-23: "a wire attaches the clip to the sound like in final cut pro, so they
// always move together left and right. They can change lanes by being moved up and down")

/** The pieces wired to sound `id`: storyline items and overlays, by index. */
export function wiredTo(t: Timeline, id: string): { items: number[]; overlays: number[] } {
	const at = (list: { wire?: string }[]) => list.flatMap((p, n) => (p.wire === id ? [n] : []));
	return { items: at(t.items), overlays: at(overlaysOf(t)) };
}

/** The sound a piece is wired to, where that sound is still there: its index. */
export function wireOf(t: Timeline, s: Sel): number | null {
	const p = s.kind === 'item' ? t.items[s.index] : s.kind === 'overlay' ? overlaysOf(t)[s.index] : undefined;
	const j = p?.wire ? soundsOf(t).findIndex((x) => x.id === p.wire) : -1;
	return j < 0 ? null : j;
}

/** Sound `id` and every overlay wired to it moved by `dt` seconds, their places against each other kept. Nothing
 *  stops at the timeline's start: a piece moved before it by another's movement is not cut (the owner, 2026-12-23).
 *  Overlay `but` is left where it is. */
export function shiftGroup(t: Timeline, id: string, dt: number, but = -1): Timeline {
	if (!dt) return t;
	const audio = soundsOf(t).map((s) => (s.id === id ? { ...s, at_s: s.at_s + dt } : s));
	const overlays = overlaysOf(t).map((o, k) => (o.wire === id && k !== but ? { ...o, at_s: startOf(o) + dt } : o));
	return { ...t, ...(t.audio ? { audio } : {}), ...(t.overlays ? { overlays } : {}) };
}

/** Where a storyline item holds what is wired to it: the timeline time of its clip's first moment. */
const anchor = (t: Timeline, i: number) => starts(t)[i] - t.items[i].in_s / speedOf(t.items[i]);

/** `after`, with each sound a storyline clip is wired to, and every overlay wired to that sound, moved as that clip
 *  moved from `before` (trimmed at its start, or a clip before it trimmed, removed, moved or put in): the wire
 *  follows the storyline. The first such clip that is in both decides. `after` itself where none moved. */
export function follow(before: Timeline, after: Timeline): Timeline {
	let next = after;
	for (const s of soundsOf(after)) {
		if (!s.id) continue;
		for (const i of wiredTo(after, s.id).items) {
			const id = after.items[i].id;
			const was = id ? before.items.findIndex((it) => it.id === id && it.wire === s.id) : -1;
			if (was < 0) continue;
			const dt = anchor(after, i) - anchor(before, was);
			if (Math.abs(dt) > 1e-9) next = shiftGroup(next, s.id, dt);
			break;
		}
	}
	return next;
}

/** The storyline clip at `time` cut in two (`storyline.ts`'s `split`), and the sound it is wired to cut with it, at
 *  the same moment of the timeline: the second half is wired to the new sound, which says it was lined up with it
 *  (the owner, 2026-12-23: "If a clip gets split, the sound also gets split and the new sound and clip are wired
 *  together"). The lane videos on the wire that start at the cut or after it go with the second sound. A sound that
 *  doesn't cross the cut by a frame each side stays whole, with the half on its side, the other half unwired. Null
 *  where the clip can't be cut there. */
export function cutAt(t: Timeline, time: number): Timeline | null {
	const at = locate(t, time);
	const next = split(t, time);
	if (!at || !next) return null;
	const i = at.index;
	const wire = next.items[i].wire;
	const j = wire ? soundsOf(next).findIndex((s) => s.id === wire) : -1;
	if (j < 0) return next;
	const [s, f, cut] = [soundsOf(next)[j], frame(next), starts(next)[i + 1]];
	const items = [...next.items];
	if (cut - s.at_s < f || soundEnd(s) - cut < f) {
		// Whole, with the half on its side.
		const k = s.at_s >= cut - f ? i : i + 1;
		items[k] = without(items[k], 'wire');
		return { ...next, items };
	}
	const mid = s.in_s + (cut - s.at_s) * speedOf(s);
	let first: SeparatedSound = without({ ...s, out_s: mid }, 'fade_out');
	let rest: SeparatedSound = without({ ...s, id: newId(), in_s: mid, at_s: cut }, 'fade_in');
	if (s.sync) rest.sync = { ...s.sync, to: items[i + 1].id };
	first = setNumber(first, 'fade_in', keepFades(s.fade_in ?? 0, 0, soundLength(first))[0], 0);
	rest = setNumber(rest, 'fade_out', keepFades(0, s.fade_out ?? 0, soundLength(rest))[1], 0);
	const audio = [...soundsOf(next)];
	audio.splice(j, 1, first, rest);
	items[i + 1] = { ...items[i + 1], wire: rest.id };
	const overlays = overlaysOf(next).map((o) => (o.wire === wire && startOf(o) >= cut - 1e-9 ? { ...o, wire: rest.id } : o));
	return { ...next, items, audio, ...(next.overlays ? { overlays } : {}) };
}

/** The wire of what `s` names taken off: a piece's own, or, for a sound, that of every piece wired to it. */
export function unwire(t: Timeline, s: Sel): Timeline {
	const id = s.kind === 'sound' ? soundsOf(t)[s.index]?.id : undefined;
	const off = <T extends { wire?: string }>(p: T, n: number, kind: Sel['kind']): T => ((id ? p.wire === id : kind === s.kind && n === s.index) && p.wire ? without(p, 'wire') : p);
	return { ...t, items: t.items.map((p, n) => off(p, n, 'item')), ...(t.overlays ? { overlays: t.overlays.map((p, n) => off(p, n, 'overlay')) } : {}) };
}

/** A clip of sound alone (a recorder's file, the library's `soundOnly`) laid whole as a sound from `at`, on the
 *  first row under the storyline that is free there (`soundLanes`). The sound's index. */
export function addSound(t: Timeline, key: string, seconds: number, at: number): Placed {
	const s: SeparatedSound = { id: newId(), key, in_s: 0, out_s: Math.max(seconds, frame(t)), at_s: Math.max(0, at) };
	const audio = [...soundsOf(t), s];
	return { timeline: { ...t, audio }, index: audio.length - 1 };
}

export function removeSound(t: Timeline, j: number): Timeline {
	if (!soundsOf(t)[j]) return t;
	// What was wired to it is wired to nothing.
	return withList(unwire(t, { kind: 'sound', index: j }), 'audio', soundsOf(t).filter((_, n) => n !== j));
}

/** Each sound's row under the storyline, from 0: the first whose sounds it doesn't overlap, taken as they start. */
export function soundLanes(t: Timeline): number[] {
	const sounds = soundsOf(t);
	const ends: number[] = [];
	const lane = sounds.map(() => 0);
	const order = sounds.map((_, i) => i).sort((a, b) => sounds[a].at_s - sounds[b].at_s || a - b);
	for (const i of order) {
		const s = sounds[i];
		const free = ends.findIndex((e) => e <= s.at_s + 1e-9);
		if (free >= 0) {
			lane[i] = free;
			ends[free] = soundEnd(s);
		} else {
			lane[i] = ends.length;
			ends.push(soundEnd(s));
		}
	}
	return lane;
}

// ---------- the lanes over and under the storyline (the owner, 2026-12-16 and 17)

/** How many lanes there are over the storyline (one above the highest used), and under it. */
export function overlayLanes(t: Timeline): number {
	return Math.max(-1, ...overlaysOf(t).map(laneOf).filter((l) => l >= 0)) + 1;
}
export function lanesBelow(t: Timeline): number {
	return -Math.min(0, ...overlaysOf(t).map(laneOf).filter((l) => l < 0));
}

/** The nearest free lane to `lane`, away from the storyline (up over it, down under it), where `from`…`to` meets no
 *  overlay but `except`. */
export function freeLane(t: Timeline, lane: number, from: number, to: number, except?: number): number {
	const os = overlaysOf(t);
	const step = lane < 0 ? -1 : 1;
	let l = lane;
	while (os.some((o, k) => k !== except && laneOf(o) === l && startOf(o) < to - 1e-9 && endOf(o) > from + 1e-9)) l += step;
	return l;
}

/** No empty lane between a used one and the storyline: each moved toward it past the empty ones, the order kept,
 *  over it and under it alike. `t` itself where none moves. */
export function compactLanes(t: Timeline): Timeline {
	const os = overlaysOf(t);
	const above = [...new Set(os.map(laneOf).filter((l) => l >= 0))].sort((a, b) => a - b);
	const below = [...new Set(os.map(laneOf).filter((l) => l < 0))].sort((a, b) => b - a);
	const to = new Map<number, number>();
	above.forEach((l, n) => to.set(l, n));
	below.forEach((l, n) => to.set(l, -(n + 1)));
	if (os.every((o) => to.get(laneOf(o)) === laneOf(o))) return t;
	return { ...t, overlays: os.map((o) => (to.get(laneOf(o)) === laneOf(o) ? o : { ...o, lane: to.get(laneOf(o)) })) };
}

/** An overlay laid from `at`, on the nearest free lane from `lane` (the lanes closed up after): a clip's cut, or a
 *  picture's or a title's length (`out_s`). Its index. */
export function addOverlay(t: Timeline, kind: 'video' | 'picture' | 'title', key: string, place: { in_s?: number; out_s: number; at: number; lane?: number }): Placed {
	const in_s = place.in_s ?? 0;
	const at_s = Math.max(0, place.at);
	const o: Overlay = { id: newId(), kind, key, in_s, out_s: Math.max(place.out_s, in_s + frame(t)), at_s, lane: 0 };
	o.lane = freeLane(t, place.lane ?? 0, at_s, at_s + overlayLength(o));
	const next = compactLanes({ ...t, overlays: [...overlaysOf(t), o] });
	return { timeline: next, index: overlaysOf(next).length - 1 };
}

/** Overlay `k` moved to start at `at` (not before the timeline's start) on `lane`, or the nearest free lane away from
 *  the storyline. One wired to a sound takes the sound and the other overlays wired to it along, left and right, by
 *  as much (the lane is its own); where a storyline clip is wired to that sound too, it changes lane only. */
export function moveOverlay(t: Timeline, k: number, at: number, lane: number): Timeline {
	const o = overlaysOf(t)[k];
	if (!o) return t;
	const j = wireOf(t, { kind: 'overlay', index: k });
	const held = j !== null && wiredTo(t, o.wire!).items.length > 0;
	const at_s = held ? startOf(o) : Math.max(Math.min(0, startOf(o)), at);
	const moved = j !== null && !held ? shiftGroup(t, o.wire!, at_s - startOf(o)) : t;
	return placeOverlay(moved, k, at_s, lane);
}

/** Overlay `k` put at `at_s`, wherever that is, on the nearest free lane from `lane`; the lanes closed up after. */
function placeOverlay(t: Timeline, k: number, at_s: number, lane: number): Timeline {
	const os = [...overlaysOf(t)];
	const o = os[k];
	if (!o) return t;
	os[k] = { ...o, at_s, lane: freeLane(t, lane, at_s, at_s + overlayLength(o), k) };
	return compactLanes({ ...t, overlays: os });
}

/** Overlay `k` trimmed as its edges are dragged: its start (a clip's in with it, its end staying put) or its end; a
 *  clip kept in its clip (`clipDuration`), each at least a frame long, not over its lane's neighbours. A picture's or
 *  a title's start changes its length. */
export function trimOverlay(t: Timeline, k: number, edge: { start?: number; end?: number }, clipDuration?: number): Timeline {
	const os = [...overlaysOf(t)];
	const o = os[k];
	if (!o) return t;
	const f = frame(t);
	const video = isVideo(o);
	const sp = video ? speedOf(o) : 1;
	const others = os.filter((x, n) => n !== k && laneOf(x) === laneOf(o));
	const before = Math.max(0, ...others.map(endOf).filter((e) => e <= startOf(o) + 1e-9));
	const after = Math.min(Infinity, ...others.map(startOf).filter((s) => s >= endOf(o) - 1e-9));
	let in_s = o.in_s ?? 0;
	let out_s = o.out_s;
	let at_s = startOf(o);
	if (edge.start !== undefined) {
		const end = at_s + (out_s - in_s) / sp;
		const lowest = video ? Math.max(at_s - in_s / sp, before) : before;
		const at = Math.min(Math.max(edge.start, lowest), end - f);
		if (video) in_s += (at - at_s) * sp;
		else out_s -= at - at_s;
		at_s = at;
	}
	if (edge.end !== undefined) {
		const longest = video ? at_s + ((clipDuration ?? Infinity) - in_s) / sp : Infinity;
		const at = Math.max(Math.min(edge.end, longest, after), at_s + f);
		out_s = in_s + (at - at_s) * sp;
	}
	os[k] = { ...o, in_s, out_s, at_s };
	return { ...t, overlays: os };
}

export function removeOverlay(t: Timeline, k: number): Timeline {
	if (!overlaysOf(t)[k]) return t;
	return compactLanes(withList(t, 'overlays', overlaysOf(t).filter((_, n) => n !== k)));
}

// ---------- between the storyline and the lanes (the owner, 2026-12-17)

/** A picture put into the storyline at `index` (the end where absent), shown for `seconds`. */
export function addPicture(t: Timeline, key: string, seconds = PICTURE_SECONDS, index?: number): Timeline {
	const items = [...t.items];
	items.splice(Math.min(Math.max(0, index ?? items.length), items.length), 0, { id: newId(), kind: 'picture', key, in_s: 0, out_s: Math.max(seconds, frame(t)) });
	return { ...t, items };
}

/** What an item and an overlay share, carried from one to the other: its place in the frame, where it came from, its
 *  speed, its sound apart, its fades and its own level. */
function carried(from: Item | Overlay): Partial<Item & Overlay> {
	const out: Partial<Item & Overlay> = {};
	if (from.transform) out.transform = from.transform;
	if (from.from) out.from = from.from;
	if (from.kind !== 'picture' && speedOf(from) !== 1) out.speed = speedOf(from);
	if (from.sound_apart) out.sound_apart = true;
	if (from.fade_in) out.fade_in = from.fade_in;
	if (from.fade_out) out.fade_out = from.fade_out;
	if (from.wire) out.wire = from.wire;
	return withLevel(out, pieceLevel(from));
}

/** Storyline item `i` taken out and laid on `lane` from `at`, its cut, speed, place in the frame and fades kept; a
 *  clip whose sound is apart stays silent there, its sound playing from its row. The overlay's index. */
export function itemToLane(t: Timeline, i: number, at: number, lane: number, anywhere = false): Placed | null {
	const it = t.items[i];
	if (!it) return null;
	const at_s = anywhere ? at : Math.max(0, at);
	// What is wired to it goes where it goes (the sound and the lane videos on the same wire), unless another
	// storyline clip holds them.
	const held = it.wire && soundsOf(t).some((x) => x.id === it.wire) && wiredTo(t, it.wire).items.length === 1;
	if (held) t = shiftGroup(t, it.wire!, at_s - starts(t)[i]);
	const base = { ...t, items: t.items.filter((_, n) => n !== i) };
	const o: Overlay = { id: newId(), kind: it.kind === 'picture' ? 'picture' : 'video', key: it.key, in_s: it.in_s, out_s: it.out_s, at_s, lane: 0, ...carried(it) };
	o.lane = freeLane(base, lane, at_s, at_s + overlayLength(o));
	const next = compactLanes({ ...base, overlays: [...overlaysOf(base), o] });
	return { timeline: next, index: overlaysOf(next).length - 1 };
}

/** Overlay `k` (a clip or a picture) put into the storyline before item `place`, its cut, speed, sound apart, place
 *  in the frame and fades kept. Null for a title. The item's index. */
export function laneToStoryline(t: Timeline, k: number, place: number): Placed | null {
	const o = overlaysOf(t)[k];
	if (!o || o.kind === 'title') return null;
	const rest = compactLanes(withList(t, 'overlays', overlaysOf(t).filter((_, n) => n !== k)));
	const item: Item = { id: newId(), ...(o.kind === 'picture' ? { kind: 'picture' as const } : {}), key: o.key, in_s: o.in_s ?? 0, out_s: o.out_s, ...carried(o) };
	const index = Math.min(Math.max(0, place), rest.items.length);
	const items = [...rest.items];
	items.splice(index, 0, item);
	const next = { ...rest, items };
	// The first storyline clip on its wire holds the sound from now on: the rest of the wire comes to where it is.
	const holds = o.wire && soundsOf(next).some((x) => x.id === o.wire) && wiredTo(next, o.wire).items.length === 1;
	return { timeline: holds ? shiftGroup(next, o.wire!, anchor(next, index) - (startOf(o) - (o.in_s ?? 0) / speedOf(o))) : next, index };
}

// ---------- speed and fades (the owner, 2026-12-17)

/** Fades kept within `length`: each at most all of it, both together too, scaled down alike. */
export function keepFades(fadeIn: number, fadeOut: number, length: number): [number, number] {
	let [a, b] = [Math.min(Math.max(fadeIn, 0), length), Math.min(Math.max(fadeOut, 0), length)];
	if (a + b > length && a + b > 0) [a, b] = [(a * length) / (a + b), (b * length) / (a + b)];
	return [a, b];
}

/** `e`'s fades set (each where given), kept within `length`. */
function faded<T extends { fade_in?: number; fade_out?: number }>(e: T, fades: { in?: number; out?: number }, length: number): T {
	const [a, b] = keepFades(fades.in ?? e.fade_in ?? 0, fades.out ?? e.fade_out ?? 0, length);
	return setNumber(setNumber(e, 'fade_in', a, 0), 'fade_out', b, 0);
}

/** Item `i` played at `speed` (a tenth to sixteen times), its cut kept (its length on the timeline changes), its fades
 *  kept within it. A picture keeps 1. */
export function setSpeed(t: Timeline, i: number, speed: number): Timeline {
	const it = t.items[i];
	if (!it || it.kind === 'picture') return t;
	const sped = setNumber(it, 'speed', clampSpeed(speed), 1);
	const items = [...t.items];
	items[i] = faded(sped, {}, length(sped));
	return { ...t, items };
}

/** Overlay `k`'s speed (a clip's): its cut kept, its length changed, moved off a neighbour it would now overlap. */
export function setOverlaySpeed(t: Timeline, k: number, speed: number): Timeline {
	const o = overlaysOf(t)[k];
	if (!o || !isVideo(o)) return t;
	const sped = setNumber(o, 'speed', clampSpeed(speed), 1);
	const os = [...overlaysOf(t)];
	os[k] = faded(sped, {}, overlayLength(sped));
	return moveOverlay({ ...t, overlays: os }, k, startOf(o), laneOf(o));
}

/** Item `i`'s fades, seconds of the timeline, kept within its length. */
export function setFades(t: Timeline, i: number, fades: { in?: number; out?: number }): Timeline {
	const it = t.items[i];
	if (!it) return t;
	const items = [...t.items];
	items[i] = faded(it, fades, length(it));
	return { ...t, items };
}

export function setSoundFades(t: Timeline, j: number, fades: { in?: number; out?: number }): Timeline {
	const s = soundsOf(t)[j];
	if (!s) return t;
	const audio = [...soundsOf(t)];
	audio[j] = faded(s, fades, soundLength(s));
	return { ...t, audio };
}

export function setOverlayFades(t: Timeline, k: number, fades: { in?: number; out?: number }): Timeline {
	const o = overlaysOf(t)[k];
	if (!o) return t;
	const overlays = [...overlaysOf(t)];
	overlays[k] = faded(o, fades, overlayLength(o));
	return { ...t, overlays };
}

/** The chosen one's speed (a storyline clip's or a lane clip's; null for a picture, a title or a sound) and fades: what
 *  the timing row shows. */
export function timing(t: Timeline, s: Sel): { speed: number | null; fadeIn: number; fadeOut: number } | null {
	if (s.kind === 'item') {
		const it = t.items[s.index];
		return it ? { speed: it.kind === 'picture' ? null : speedOf(it), fadeIn: it.fade_in ?? 0, fadeOut: it.fade_out ?? 0 } : null;
	}
	if (s.kind === 'sound') {
		const x = soundsOf(t)[s.index];
		return x ? { speed: null, fadeIn: x.fade_in ?? 0, fadeOut: x.fade_out ?? 0 } : null;
	}
	const o = overlaysOf(t)[s.index];
	return o ? { speed: isVideo(o) ? speedOf(o) : null, fadeIn: o.fade_in ?? 0, fadeOut: o.fade_out ?? 0 } : null;
}

/** The chosen one's speed set: a storyline clip's or a lane clip's. */
export function setChosenSpeed(t: Timeline, s: Sel, speed: number): Timeline {
	return s.kind === 'item' ? setSpeed(t, s.index, speed) : s.kind === 'overlay' ? setOverlaySpeed(t, s.index, speed) : t;
}

/** The chosen one's fades set. */
export function setChosenFades(t: Timeline, s: Sel, fades: { in?: number; out?: number }): Timeline {
	return s.kind === 'item' ? setFades(t, s.index, fades) : s.kind === 'sound' ? setSoundFades(t, s.index, fades) : setOverlayFades(t, s.index, fades);
}

// ---------- a piece's own level (the owner, 2026-12-21: `gain.ts`)

/** The piece `s` names where it has a sound of its own to set the level of: a storyline clip or a video on a lane
 *  whose sound isn't apart, or a sound apart. None for a picture, a title, or a clip whose sound plays from its row. */
export function soundPiece(t: Timeline, s: Sel): Item | SeparatedSound | Overlay | null {
	if (s.kind === 'item') {
		const it = t.items[s.index];
		return it && it.kind !== 'picture' && !it.sound_apart ? it : null;
	}
	if (s.kind === 'sound') return soundsOf(t)[s.index] ?? null;
	const o = overlaysOf(t)[s.index];
	return o && isVideo(o) && !o.sound_apart ? o : null;
}

/** The pieces' own levels set, each where `sel` names it; those with no sound of their own are left as they were.
 *  `t` itself where none changes. */
export function setLevels(t: Timeline, levels: { sel: Sel; level: Level }[]): Timeline {
	const items = [...t.items];
	const audio = [...soundsOf(t)];
	const overlays = [...overlaysOf(t)];
	let changed = false;
	for (const { sel, level } of levels) {
		const p = soundPiece(t, sel);
		const was = pieceLevel(p ?? undefined);
		if (!p || !level || (was.volumeDb === level.volumeDb && was.muted === level.muted)) continue;
		changed = true;
		if (sel.kind === 'item') items[sel.index] = withLevel(items[sel.index], level);
		else if (sel.kind === 'sound') audio[sel.index] = withLevel(audio[sel.index], level);
		else overlays[sel.index] = withLevel(overlays[sel.index], level);
	}
	return changed ? { ...t, items, ...(t.audio ? { audio } : {}), ...(t.overlays ? { overlays } : {}) } : t;
}

// ---------- sync audio (docs/AUDIO-SYNC.md; docs/VIDEO.md, "Sync audio"; the phone's `Project.syncSound`)

/** A drift that moves the sound less than this over the piece, in seconds, isn't played out: the sound keeps its
 *  own pace and is laid right at the piece's middle, half the drift early at one end and late at the other. Over
 *  it, the sound plays at the pace that keeps it under the picture to the end. Half a frame at 24 a second. */
export const DRIFT_PLAYED = 0.02;

/** What Sync audio works on among what is chosen: the pieces with a picture and a clip of their own (storyline
 *  clips, videos on a lane) and the one sound to lay under them. Null unless there is exactly one sound and at least
 *  one such piece, and nothing else. */
export function syncPair(t: Timeline, chosen: Sel[]): { videos: Sel[]; sound: Sel } | null {
	const sounds = chosen.filter((s) => s.kind === 'sound' && soundsOf(t)[s.index]);
	const videos = chosen.filter((s) => (s.kind === 'item' ? t.items[s.index] && t.items[s.index].kind !== 'picture' : s.kind === 'overlay' && overlaysOf(t)[s.index] && isVideo(overlaysOf(t)[s.index])));
	return sounds.length === 1 && videos.length >= 1 && sounds.length + videos.length === chosen.length ? { videos, sound: sounds[0] } : null;
}

/** Sound `sound` lined up with the piece `video` where the two were recorded together: `found.offset_s` is where in
 *  the sound's clip the piece's clip begins, `found.rate` the sound's clock against it (the server's
 *  `tonality_video::sync::Report`). **The sound is never cut** (the owner, 2026-12-23: one sound stays whole for
 *  every clip matched to it): it keeps its in and out, and is moved so that what the piece shows is heard under it,
 *  at the piece's speed (and at the drift's, where that matters: `DRIFT_PLAYED`), before the timeline's start where
 *  that is where it falls (shown there, not exported). It says what it was lined up with (`sync`), the piece is
 *  wired to it (`wire`: they move together from then on), and the piece's own sound is muted, kept under it.
 *
 *  A sound already lined up with another piece that is still there is the one the others are matched to, and stays
 *  where it is: the clip is moved to it instead, to where the sound holds its first moment. A video on a lane moves
 *  along its lane (or the nearest free one); a storyline clip goes onto a lane there, the first over the storyline
 *  that is free (the owner, 2026-12-23: "The second clip simply goes into another lane"), the storyline closing up
 *  behind it. Only a clip whose first moment the sound's cut doesn't hold has nowhere to go: for it a second sound
 *  is laid, whole too, lined up with the piece.
 *
 *  Null where the recording has nothing of what the piece shows (`soundSeconds` its clip's length), or `video`
 *  isn't a clip. The index of the sound the piece now goes with. */
export function syncSound(t: Timeline, video: Sel, sound: Sel, found: Omit<Synced, 'to'>, soundSeconds = Infinity): Placed | null {
	const was = soundsOf(t)[sound.index];
	const piece = video.kind === 'item' ? t.items[video.index] : video.kind === 'overlay' ? overlaysOf(t)[video.index] : undefined;
	const where = span(t, video);
	if (!was || !piece || !where || piece.kind === 'picture' || piece.kind === 'title') return null;
	const [pin, pout, speed] = [piece.in_s ?? 0, piece.out_s, speedOf(piece)];
	const drift = (found.rate ?? 1) - 1;
	// The drift played out, or the sound right at the piece's middle.
	const played = Math.abs(drift) * (pout - pin) > DRIFT_PLAYED;
	const rate = played ? 1 + drift : 1;
	const offset = played ? found.offset_s : found.offset_s + (drift * (pin + pout)) / 2;
	// The piece's first and last moments, in the sound's clip.
	const [from, to] = [offset + rate * pin, offset + rate * pout];
	if (Math.min(to, soundSeconds) - Math.max(from, 0) < frame(t) * speed) return null;
	// The piece's own sound stays under it, muted (one step of undo with the rest).
	const quiet = <T extends Item | Overlay>(p: T): T => (p.sound_apart ? p : withLevel(p, { ...pieceLevel(p), muted: true }));
	const muted = (u: Timeline): Timeline => {
		if (video.kind === 'item') return { ...u, items: u.items.map((it, i) => (i === video.index ? quiet(it) : it)) };
		return { ...u, overlays: overlaysOf(u).map((o, k) => (k === video.index ? quiet(o) : o)) };
	};
	// Taken: another piece that is still there was lined up with it (the one it names, or any wired to it).
	const taken = was.sync?.to !== piece.id && [...t.items, ...overlaysOf(t)].some((p) => p.id !== piece.id && (p.id === was.sync?.to || (!!was.id && p.wire === was.id)));
	if (taken && from >= was.in_s - 1e-9 && from < was.out_s) {
		// The sound is where the others were matched to it: this clip goes to where it holds its first moment, a
		// lane's video along its lane, a storyline clip onto a lane (the owner, 2026-12-23).
		const at = was.at_s + (from - was.in_s) / speedOf(was);
		const id = was.id ?? newId();
		const named = was.id ? t : { ...t, audio: soundsOf(t).map((x, n) => (n === sound.index ? { ...x, id } : x)) };
		// Off its old wire first, so that it alone moves; then wired to this sound, wherever that puts it.
		const free = unwire(named, video);
		const moved = video.kind === 'overlay' ? { timeline: placeOverlay(free, video.index, at, laneOf(piece as Overlay)), index: video.index } : itemToLane(free, video.index, at, 0, true);
		if (!moved) return null;
		const overlays = overlaysOf(moved.timeline).map((o, k) => (k === moved.index ? { ...quiet(o), at_s: at, wire: id } : o));
		return { timeline: { ...moved.timeline, overlays }, index: sound.index };
	}
	// The sound moved, whole: its in at the timeline time the piece's lining up gives it.
	let s: SeparatedSound = { ...was, id: was.id ?? newId(), at_s: where.start + (was.in_s - from) / (rate * speed) };
	s = setNumber(s, 'speed', clampSpeed(speed * rate), 1);
	const [fadeIn, fadeOut] = keepFades(was.fade_in ?? 0, was.fade_out ?? 0, soundLength(s));
	s = setNumber(setNumber(s, 'fade_in', fadeIn, 0), 'fade_out', fadeOut, 0);
	const sync: Synced = { to: piece.id, offset_s: found.offset_s, method: found.method, verdict: found.verdict };
	if (found.rate !== undefined && found.rate !== 1) sync.rate = found.rate;
	s.sync = sync;
	const audio = [...soundsOf(t)];
	let index = sound.index;
	if (taken) {
		s.id = newId();
		index = audio.push(s) - 1;
	} else audio[index] = s;
	// The wire: the piece to this sound. The lane videos already on a sound that moves (lined up again with the clip
	// it was first matched to) move with it, as they were against it.
	const mine = <T extends Item | Overlay>(p: T, is: boolean): T => (is ? { ...p, wire: s.id } : p);
	const u = muted({ ...t, audio });
	const along = !taken && was.id ? s.at_s - was.at_s : 0;
	const wired = { ...u, items: u.items.map((p, n) => mine(p, video.kind === 'item' && n === video.index)), ...(u.overlays ? { overlays: u.overlays.map((p, n) => mine(along && p.wire === s.id && !(video.kind === 'overlay' && n === video.index) ? { ...p, at_s: startOf(p) + along } : p, video.kind === 'overlay' && n === video.index)) } : {}) };
	return { timeline: wired, index };
}

/** A chosen piece's name among others (for `gain.ts`'s `moved`). */
export const selKey = (s: Sel) => `${s.kind}:${s.index}`;

// ---------- titles (the owner, 2026-12-16)

export type TitleStyle = 'lower-third' | 'centred' | 'caption' | 'plain';
/** A title with every field read: what the editor shows. */
export type FullTitle = Required<Title> & { style: TitleStyle };
/** The styles, as the phone names them. */
export const TITLE_STYLES: { id: TitleStyle; label: string }[] = [
	{ id: 'lower-third', label: 'Lower third' },
	{ id: 'centred', label: 'Centred title' },
	{ id: 'caption', label: 'Caption' },
	{ id: 'plain', label: 'Plain text' }
];

/** A title as its style comes: its words, size, box and place in the frame (none: the middle). */
export function titlePreset(style: TitleStyle): { title: FullTitle; place: Transform | undefined } {
	const t = (text: string, size: number, more: Partial<Title> = {}): FullTitle => ({ text, style, size, colour: '#ffffff', box: false, bold: false, align: 'centre', ...more }) as FullTitle;
	switch (style) {
		case 'lower-third':
			return { title: t('Name\nWhat they do', 0.045, { box: true, bold: true, align: 'leading' }), place: { x: -0.22, y: 0.3 } };
		case 'centred':
			return { title: t('Title', 0.1, { bold: true }), place: undefined };
		case 'caption':
			return { title: t('Caption', 0.04, { box: true }), place: { y: 0.38 } };
		default:
			return { title: t('Text', 0.06), place: undefined };
	}
}

/** A title's words and look as read: what is left out is its default (plain, 0.06 of the frame's height, white). */
export function titleOf(title: Title | undefined): FullTitle {
	const style = (TITLE_STYLES.some((s) => s.id === title?.style) ? title!.style : 'plain') as TitleStyle;
	return {
		text: title?.text ?? '',
		style,
		size: Math.min(Math.max(title?.size ?? 0.06, 0.01), 0.5),
		colour: /^#[0-9a-f]{6}$/i.test(title?.colour ?? '') ? title!.colour! : '#ffffff',
		box: !!title?.box,
		bold: !!title?.bold,
		align: title?.align === 'leading' || title?.align === 'trailing' ? title.align : 'centre'
	};
}

/** A title's name on the timeline: its first line, else its style's. */
export function titleName(title: Title | undefined): string {
	const t = titleOf(title);
	return t.text.split('\n')[0] || TITLE_STYLES.find((s) => s.id === t.style)!.label;
}

/** A title of `style` laid from `at`, as its style comes, on the nearest free lane from `lane`. Its index. */
export function addTitle(t: Timeline, style: TitleStyle, at: number, lane = 0, title?: Title): Placed {
	const preset = titlePreset(style);
	const made = addOverlay(t, 'title', 'title', { out_s: PICTURE_SECONDS, at, lane });
	const os = [...overlaysOf(made.timeline)];
	os[made.index] = { ...os[made.index], title: title ?? preset.title, ...(preset.place ? { transform: preset.place } : {}) };
	return { timeline: { ...made.timeline, overlays: os }, index: made.index };
}

/** Overlay `k`'s title set. */
export function setTitle(t: Timeline, k: number, title: Title): Timeline {
	const o = overlaysOf(t)[k];
	if (!o || o.kind !== 'title') return t;
	const os = [...overlaysOf(t)];
	os[k] = { ...o, title };
	return { ...t, overlays: os };
}

/** Another style for a title: its size, box, weight and alignment, the words kept (a preset's own words replace only
 *  another preset's placeholder) and the colour; and the style's place, where the title wasn't moved since its last
 *  style placed it (`place`: undefined, leave it where it is). */
export function restyle(title: Title, style: TitleStyle, transform: Transform | undefined): { title: FullTitle; place: Transform | undefined | null } {
	const now = titleOf(title);
	const unmoved = sameTransform(transform, titlePreset(now.style).place);
	const next = { ...titlePreset(style).title };
	const placeholder = TITLE_STYLES.some((s) => titlePreset(s.id).title.text === now.text);
	if (!placeholder) next.text = now.text;
	next.colour = now.colour;
	return { title: next, place: unmoved ? (titlePreset(style).place ?? null) : undefined };
}

// ---------- where a picture sits in the frame, and how much it covers

/** Whether a transform moves nothing. */
export function isIdentity(tr: Transform | undefined): boolean {
	return sameTransform(tr, undefined);
}
/** Whether two transforms place a picture alike (what is left out is its default). */
export function sameTransform(a: Transform | undefined, b: Transform | undefined): boolean {
	const n = (t: Transform | undefined) => [t?.x ?? 0, t?.y ?? 0, t?.scale ?? 1, t?.rotation ?? 0, t?.crop?.left ?? 0, t?.crop?.top ?? 0, t?.crop?.right ?? 0, t?.crop?.bottom ?? 0];
	const [x, y] = [n(a), n(b)];
	return x.every((v, i) => v === y[i]);
}

/** The transform of a storyline clip or an overlay set; left out where it moves nothing. */
export function setTransform(t: Timeline, s: Sel, tr: Transform | undefined): Timeline {
	const put = <T extends { transform?: Transform }>(e: T): T => (isIdentity(tr) ? without(e, 'transform') : { ...e, transform: tr });
	if (s.kind === 'item' && t.items[s.index]) {
		const items = [...t.items];
		items[s.index] = put(items[s.index]);
		return { ...t, items };
	}
	if (s.kind === 'overlay' && overlaysOf(t)[s.index]) {
		const os = [...overlaysOf(t)];
		os[s.index] = put(os[s.index]);
		return { ...t, overlays: os };
	}
	return t;
}

/** The transform of a storyline clip or an overlay. */
export function transformOf(t: Timeline, s: Sel): Transform | undefined {
	return s.kind === 'item' ? t.items[s.index]?.transform : s.kind === 'overlay' ? overlaysOf(t)[s.index]?.transform : undefined;
}

/** Overlay `k`'s opacity, 0 to 1; left out at 1. */
export function setOpacity(t: Timeline, k: number, value: number): Timeline {
	const o = overlaysOf(t)[k];
	if (!o) return t;
	const os = [...overlaysOf(t)];
	os[k] = setNumber(o, 'opacity', Math.min(Math.max(value, 0), 1), 1);
	return { ...t, overlays: os };
}

// ---------- removing and moving

/** What `s` names removed. */
export function remove(t: Timeline, s: Sel): Timeline {
	return s.kind === 'item' ? removeAt(t, s.index) : s.kind === 'sound' ? removeSound(t, s.index) : removeOverlay(t, s.index);
}

/** All those chosen removed together, the lanes closed up after. */
export function removeChosen(t: Timeline, chosen: Sel[]): Timeline {
	const of = (kind: Sel['kind']) => new Set(chosen.filter((s) => s.kind === kind).map((s) => s.index));
	const [items, sounds, overlays] = [of('item'), of('sound'), of('overlay')];
	let next = { ...t, items: t.items.filter((_, i) => !items.has(i)) };
	next = withList(next, 'audio', soundsOf(t).filter((_, j) => !sounds.has(j)));
	next = withList(next, 'overlays', overlaysOf(t).filter((_, k) => !overlays.has(k)));
	return compactLanes(next);
}

/** Those chosen moved together: the overlays and sounds by `seconds` (as far as the earliest can go), the overlays up
 *  or down `lanes` too; the storyline's clips keep their order. What is chosen, found again. */
export function moveChosen(t: Timeline, chosen: Sel[], seconds: number, lanes: number): { timeline: Timeline; chosen: Sel[] } {
	let next = withIds(t);
	const os = overlaysOf(next);
	const sounds = soundsOf(next);
	const starting = chosen.flatMap((s) => (s.kind === 'overlay' && os[s.index] ? [startOf(os[s.index])] : s.kind === 'sound' && sounds[s.index] ? [sounds[s.index].at_s] : []));
	const earliest = starting.length ? Math.min(...starting) : 0;
	// One that lies before the timeline's start goes no further before it; the others stop at it.
	const dt = Math.max(seconds, Math.min(0, -earliest));
	// The highest first going up and the lowest first going down, so each finds its own lane free.
	const ks = chosen.filter((s) => s.kind === 'overlay' && os[s.index]).map((s) => s.index);
	ks.sort((a, b) => (lanes > 0 ? laneOf(os[b]) - laneOf(os[a]) : laneOf(os[a]) - laneOf(os[b])));
	const ids = ks.map((k) => os[k].id);
	// A wired group among them moves once, whole, however many of it are chosen; one a storyline clip holds stays.
	const groups = new Set<string>();
	for (const s of chosen) {
		const id = s.kind === 'sound' ? sounds[s.index]?.id : s.kind === 'overlay' && wireOf(next, s) !== null ? os[s.index]?.wire : undefined;
		if (id && (s.kind === 'overlay' || wiredTo(next, id).overlays.length || wiredTo(next, id).items.length)) groups.add(id);
	}
	const grouped = (p: { id?: string; wire?: string }, kind: 'sound' | 'overlay') => (kind === 'sound' ? !!p.id && groups.has(p.id) : !!p.wire && groups.has(p.wire));
	for (const id of ids) {
		const k = overlaysOf(next).findIndex((o) => o.id === id);
		const o = overlaysOf(next)[k];
		next = placeOverlay(next, k, grouped(o, 'overlay') ? startOf(o) : startOf(o) + dt, laneOf(o) + lanes);
	}
	for (const s of chosen) if (s.kind === 'sound' && sounds[s.index] && !grouped(sounds[s.index], 'sound')) next = { ...next, audio: soundsOf(next).map((x, n) => (n === s.index ? { ...x, at_s: x.at_s + dt } : x)) };
	for (const id of groups) if (!wiredTo(next, id).items.length) next = shiftGroup(next, id, dt);
	const found = ids.flatMap((id) => find(next, 'overlay', id) ?? []);
	return { timeline: next, chosen: [...found, ...chosen.filter((s) => s.kind !== 'overlay')] };
}

// ---------- what waits above the timeline, put on it

/** A waiting piece put into the storyline before item `index`, whole: a clip, or a picture shown for its length; a
 *  title lies over the storyline there instead. What it became. */
export function placeInStoryline(t: Timeline, piece: Piece, index: number): { timeline: Timeline; sel: Sel } {
	const i = Math.min(Math.max(index, 0), t.items.length);
	if (piece.kind === 'title') return placeOver(t, piece, i < t.items.length ? starts(t)[i] : storyline(t), 0);
	const next = piece.kind === 'picture' ? addPicture(t, piece.key, PICTURE_SECONDS, i) : add(t, piece.key, piece.seconds, i);
	return { timeline: next, sel: { kind: 'item', index: i } };
}

/** A waiting piece laid over the storyline from `at`, on `lane` (or the nearest free lane away from the storyline): a
 *  clip whole, a picture for its length, plain text as a title. What it became. */
export function placeOver(t: Timeline, piece: Piece, at: number, lane: number): { timeline: Timeline; sel: Sel } {
	const made =
		piece.kind === 'title'
			? addTitle(t, 'plain', at, lane)
			: addOverlay(t, piece.kind, piece.key, { out_s: piece.kind === 'picture' ? PICTURE_SECONDS : piece.seconds, at, lane });
	return { timeline: made.timeline, sel: { kind: 'overlay', index: made.index } };
}

/** Where the playhead at `at` puts a piece in the storyline: before the item under it, or after it past its middle. */
export function storylinePlace(t: Timeline, at: number): number {
	const s = starts(t);
	for (let i = 0; i < t.items.length; i++) if (at < s[i] + shown(t, t.items[i])) return at - s[i] > shown(t, t.items[i]) / 2 ? i + 1 : i;
	return t.items.length;
}

// ---------- the frame (the phone's `Project.Shape`, TimelineSettingsView)

/** The frame of Tonalité's camera at its open gate, for a timeline with no clip yet to take the shape from. */
export const CAMERA_FRAME = { width: 4216, height: 3016 };
export type Shape = 'open-gate' | 'open-gate-portrait' | 'landscape' | 'portrait' | 'square' | 'custom';
export const SHAPES: { id: Shape; label: string }[] = [
	{ id: 'open-gate', label: 'Open gate' },
	{ id: 'open-gate-portrait', label: 'Open gate, portrait' },
	{ id: 'landscape', label: 'Landscape 16:9' },
	{ id: 'portrait', label: 'Portrait 9:16' },
	{ id: 'square', label: 'Square 1:1' },
	{ id: 'custom', label: 'Custom' }
];
/** The long edges offered, and the frame rates. */
export const LONG_EDGES: { edge: number; label: string }[] = [
	{ edge: CAMERA_FRAME.width, label: `Camera's (${CAMERA_FRAME.width})` },
	{ edge: 3840, label: '4K (3840)' },
	{ edge: 2560, label: '2560' },
	{ edge: 1920, label: 'HD (1920)' },
	{ edge: 1280, label: '1280' }
];
export const FRAME_RATES = [24, 25, 30, 48, 50, 60, 120];

/** The shape `width` × `height` is, against the open gate's frame. */
export function shapeOf(width: number, height: number): Shape {
	if (!(width > 0 && height > 0)) return 'custom';
	const r = width / height;
	const near = (x: number) => Math.abs(r - x) < 0.005;
	if (near(CAMERA_FRAME.width / CAMERA_FRAME.height)) return 'open-gate';
	if (near(CAMERA_FRAME.height / CAMERA_FRAME.width)) return 'open-gate-portrait';
	if (near(16 / 9)) return 'landscape';
	if (near(9 / 16)) return 'portrait';
	if (near(1)) return 'square';
	return 'custom';
}

/** A frame of `shape` with its long edge `longEdge` pixels, both sides even and 16 to 8192 (the server's bounds); a
 *  custom shape keeps `current`, made even. */
export function frameFor(shape: Shape, longEdge: number, current: { width: number; height: number }): { width: number; height: number } {
	// Rounded half to even, as the phone's Swift does.
	const even = (x: number) => {
		const h = x / 2;
		const r = Math.abs(h - Math.trunc(h)) === 0.5 ? 2 * Math.round(h / 2) : Math.round(h);
		return Math.min(Math.max(16, r * 2), 8192);
	};
	const long = even(longEdge);
	const gate = CAMERA_FRAME.height / CAMERA_FRAME.width;
	switch (shape) {
		case 'open-gate':
			return { width: long, height: even(long * gate) };
		case 'open-gate-portrait':
			return { width: even(long * gate), height: long };
		case 'landscape':
			return { width: long, height: even((long * 9) / 16) };
		case 'portrait':
			return { width: even((long * 9) / 16), height: long };
		case 'square':
			return { width: long, height: long };
		default:
			return { width: even(current.width), height: even(current.height) };
	}
}

/** The frame's ratio as words: "16:9", "4:3", "1.40:1". */
export function ratioLabel(width: number, height: number): string {
	const gcd = (a: number, b: number): number => (b === 0 ? a : gcd(b, a % b));
	const g = Math.max(1, gcd(width, height));
	const [a, b] = [width / g, height / g];
	return a <= 32 && b <= 32 ? `${a}:${b}` : `${(width / height).toFixed(2)}:1`;
}

// ---------- words

/** Seconds as the phone's page writes them: `m:ss.ss`. */
export function time(s: number): string {
	const t = Math.max(0, Number.isFinite(s) ? s : 0);
	const m = Math.floor(t / 60);
	const r = t - m * 60;
	return `${m}:${r.toFixed(2).padStart(5, '0')}`;
}
/** A speed in words: the slow ones as fractions, "¼×", "½×", "¾×" (the owner, 2026-12-17), others "1.5×", "2×". */
export function speedWords(s: number): string {
	const fraction = ({ 0.25: '¼', 0.5: '½', 0.75: '¾' } as Record<number, string>)[Math.round(s * 100) / 100];
	return `${fraction ?? Math.round(s * 100) / 100}×`;
}
/** A fade's length: "0.25 s", "1 s". */
export function secondsWords(s: number): string {
	return `${Math.round(s * 100) / 100} s`;
}
