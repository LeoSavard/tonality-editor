// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * A timeline's storyline (module `video-editor`), as the phone edits it (`Cut/Project.swift`: `add`, `move`,
 * `remove`, `trim`, `split`), as plain functions on Tonalité NLE's project (`tonality_video::timeline`). Tested by
 * `npm test` (scripts/timeline.test.mjs).
 */

/** A grade, as the photo editor keeps it (`EditParams`). */
type Grade = Record<string, unknown>;

/** Mirrors `tonality_video::timeline::Item`: its keys are the prototype's, snake case. */
/** `id`: the item's own, made when it is (a UUID) and kept through its edits, so two saves are put together item by
 *  item (docs/VIDEO.md, "A timeline's history"). `sound_apart`: its sound was separated into the timeline's `audio`,
 *  and its picture plays silent. `gain_db` and `muted`: this piece's own level on top of its clip's (`cut/gain.ts`), as
 *  a sound's and an overlay's. */
/** `wire` on an item or an overlay (docs/VIDEO.md, "The wire"): the id of the sound it was synced with and is wired to,
 *  as Final Cut Pro's connected clips are: the two keep their places against each other, moved together left and right. */
export type Item = { id?: string; kind?: 'picture'; from?: Record<string, unknown>; key: string; in_s: number; out_s: number; grade?: Grade | null; sound_apart?: boolean; transform?: Transform; speed?: number; fade_in?: number; fade_out?: number; gain_db?: number; muted?: boolean ; wire?: string };

/** Where an item's picture sits in the frame, the phone's (docs/UI.md, "Clip geometry"; `Cut/Transform.swift`): its
 *  centre moved (`x`, `y`, fractions of the frame, right and down), its size (`scale`, 1 as the timeline fits or fills
 *  it), turned clockwise (`rotation`, degrees) and cropped (`crop`, the fraction cut off each side, the rest left
 *  where it was). A missing key is its default; none moves nothing. */
export type Transform = { x?: number; y?: number; scale?: number; rotation?: number; crop?: { left?: number; top?: number; right?: number; bottom?: number } };

/** An item's transform with its defaults, each crop kept to at least a hundredth of the picture, as the phone's. */
export function placed(t: Transform | undefined) {
	const c = t?.crop ?? {};
	const side = (v: number | undefined) => Math.min(Math.max(v ?? 0, 0), 0.99);
	return { x: t?.x ?? 0, y: t?.y ?? 0, scale: t?.scale ?? 1, rotation: t?.rotation ?? 0, crop: { left: side(c.left), top: side(c.top), right: side(c.right), bottom: side(c.bottom) } };
}

/** A clip's sound laid on the timeline on its own (`tonality_video::timeline::SeparatedSound`), as the phone writes it:
 *  trimmed, moved and removed on the page's tracks (`cut/model.ts`). `id` as an item's; `from` its clip's. */
export type SeparatedSound = { id?: string; key: string; in_s: number; out_s: number; at_s: number; speed?: number; fade_in?: number; fade_out?: number; gain_db?: number; muted?: boolean; from?: Record<string, unknown>; sync?: Synced };
/** What Sync audio found for a sound and keeps with it (docs/VIDEO.md, "Sync audio"; the phone's `Sound.Synced`): the
 *  piece it was laid under (`to`, its id); where in the sound's clip that piece's clip's first moment is heard
 *  (`offset_s`, seconds) and the sound's clock against the clip's (`rate`); how it was found and how
 *  sure. */
export type Synced = { to?: string; offset_s: number; rate?: number; method: 'waveform' | 'timecode'; verdict: 'sure' | 'likely' | 'unsure' };

/** A video or a picture over the storyline (`tonality_video::overlay`, the phone's `Cut/Overlay.swift`): from `at_s`
 *  on the timeline for its length, a video cut by `in_s`/`out_s`, a picture shown for `out_s`; on `lane` (0 just above
 *  the storyline, a higher one drawn over a lower), placed by `transform`, at `opacity` (1 where left out). */
export type Overlay = { id?: string; kind?: 'video' | 'picture' | 'title'; title?: Title; fade_in?: number; fade_out?: number; speed?: number; sound_apart?: boolean; key: string; in_s?: number; out_s: number; at_s?: number; lane?: number; transform?: Transform; opacity?: number; gain_db?: number; muted?: boolean; from?: Record<string, unknown>; wire?: string };

/** A title overlay's words and look (`tonality_video::overlay::Title`, the phone's `Cut/Title.swift`): `size` a share
 *  of the frame's height, `box` black at 55 % behind the words, `align` leading, centre or trailing. */
export type Title = { text?: string; style?: string; size?: number; colour?: string; box?: boolean; bold?: boolean; align?: 'leading' | 'centre' | 'trailing' };

/** Mirrors `tonality_video::timeline::Timeline`. */
export type Timeline = { id: string; name: string; width: number; height: number; fps_num: number; fps_den: number; items: Item[]; audio?: SeparatedSound[]; overlays?: Overlay[]; updated: number; /** A clip of another shape fills the frame (cropped about its middle) rather than fitting in it: the phone's setting. */ fill?: boolean };

/** A new item's or sound's id: a random UUID (version 4), as the phone makes them; made by hand where the page isn't
 *  served securely and `randomUUID` isn't offered. */
export function newId(): string {
	if (globalThis.crypto?.randomUUID) return globalThis.crypto.randomUUID();
	const b = globalThis.crypto.getRandomValues(new Uint8Array(16));
	b[6] = (b[6] & 0x0f) | 0x40;
	b[8] = (b[8] & 0x3f) | 0x80;
	const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
	return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

/** `t` with an id on every item, sound and overlay (a timeline saved before ids were kept has none); `t` itself where
 *  all have one. */
export function withIds(t: Timeline): Timeline {
	const lacking = t.items.some((it) => !it.id) || (t.audio ?? []).some((s) => !s.id) || (t.overlays ?? []).some((o) => !o.id);
	if (!lacking) return t;
	const audio = t.audio?.map((s) => (s.id ? s : { ...s, id: newId() }));
	const overlays = t.overlays?.map((o) => (o.id ? o : { ...o, id: newId() }));
	return { ...t, items: t.items.map((it) => (it.id ? it : { ...it, id: newId() })), ...(audio ? { audio } : {}), ...(overlays ? { overlays } : {}) };
}

export const fps = (t: Timeline) => t.fps_num / Math.max(t.fps_den, 1);
/** One frame of the timeline, seconds: the shortest a cut may be. */
export const frame = (t: Timeline) => Math.max(t.fps_den, 1) / Math.max(t.fps_num, 1);
/** An item's speed, the phone's (0.1 to 16; 1 where left out): its cut plays that much faster. */
export const speedOf = (it: { speed?: number; kind?: string }) => (it.kind === 'picture' ? 1 : Math.min(Math.max(it.speed ?? 1, 0.1), 16));
/** An item's length on the timeline: its cut at its speed. */
export const length = (it: Item) => Math.max(0, it.out_s - it.in_s) / speedOf(it);
/** How much of a layer shows `t` seconds into a stretch `length` long that fades in and out (the phone's `faded`):
 *  linear in time, both fades scaled down together where they'd overlap. */
export function faded(t: number, length: number, fadeIn = 0, fadeOut = 0): number {
	let [a, b] = [Math.max(fadeIn, 0), Math.max(fadeOut, 0)];
	if (a + b > length && a + b > 0) [a, b] = [(a * length) / (a + b), (b * length) / (a + b)];
	let k = 1;
	if (a > 0) k = Math.min(k, t / a);
	if (b > 0) k = Math.min(k, (length - t) / b);
	return Math.min(Math.max(k, 0), 1);
}
/** A lane clip's length on the timeline: its cut at its speed (a video's only; pictures and titles at 1). */
export const overlayLength = (o: { kind?: string; in_s?: number; out_s: number; speed?: number }) =>
	Math.max(0, o.out_s - (o.in_s ?? 0)) / ((o.kind ?? 'video') === 'video' ? speedOf(o) : 1);
/** The frames an item takes on the storyline: its length at the timeline's rate, to the nearest frame, one at least
 *  (the server's `Timeline::frames_of`, the phone's `Project.frames(of:)`). The storyline is laid in whole frames
 *  everywhere, the tracks as the viewer and the export: laid in seconds, the tracks drifted from the picture by a
 *  frame every few clips where a clip's length was no whole number of frames (23.976 footage on a 24 fps timeline),
 *  and a sound separated or synced was laid where the tracks said (the review of 2026-12-23; the owner: "yes"). */
export const framesOf = (t: Timeline, it: Item) => Math.max(1, Math.round(length(it) * fps(t) - FRAME_HAIR));
/** How far under a half frame a length still rounds down, in frames (the server's `FRAME_HAIR`): a length that ends
 *  half way through a frame takes the frame before, so a clip cut in two keeps its frames whatever the arithmetic. */
export const FRAME_HAIR = 1e-6;
/** An item's length on the storyline, in seconds: its whole frames (`framesOf`). `length` is its cut's own. */
export const shown = (t: Timeline, it: Item) => framesOf(t, it) / fps(t);
/** The storyline's length: its items one after another, each its whole frames. */
export const storyline = (t: Timeline) => t.items.reduce((n, it) => n + framesOf(t, it), 0) / fps(t);
/** The timeline's length, from its first frame to its last, whatever holds it (the owner, 2026-12-17): the storyline,
 *  an overlay or a separated sound going on past it, over black. */
export function duration(t: Timeline): number {
	const ends = [storyline(t)];
	for (const o of t.overlays ?? []) ends.push((o.at_s ?? 0) + overlayLength(o));
	for (const s of t.audio ?? []) ends.push(s.at_s + Math.max(0, s.out_s - s.in_s) / speedOf(s));
	return Math.max(...ends);
}

/** Where each item starts on the storyline, seconds: on the frame the items before it end at (`framesOf`). */
export function starts(t: Timeline): number[] {
	const rate = fps(t);
	let at = 0;
	return t.items.map((it) => {
		const s = at / rate;
		at += framesOf(t, it);
		return s;
	});
}

/** The item at `time` on the storyline, and how far into it (from its in point); the last item's end is its own. */
export function locate(t: Timeline, time: number): { index: number; offset: number } | null {
	const rate = fps(t);
	let frames = 0;
	for (let i = 0; i < t.items.length; i++) {
		const [at, n] = [frames / rate, framesOf(t, t.items[i])];
		// How far into it, by the timeline's clock; no further than its cut is long.
		if (time < (frames + n) / rate || i === t.items.length - 1) return { index: i, offset: Math.min(Math.max(0, time - at), n / rate, length(t.items[i])) };
		frames += n;
	}
	return null;
}

/** A clip added whole at `index` (the end if absent), a new item with its own id. */
export function add(t: Timeline, key: string, clipDuration: number, index?: number): Timeline {
	const items = [...t.items];
	items.splice(Math.min(Math.max(0, index ?? items.length), items.length), 0, { id: newId(), key, in_s: 0, out_s: Math.max(clipDuration, frame(t)) });
	return { ...t, items };
}

export function move(t: Timeline, from: number, to: number): Timeline {
	if (from < 0 || from >= t.items.length) return t;
	const items = [...t.items];
	const [it] = items.splice(from, 1);
	items.splice(Math.min(Math.max(0, to), items.length), 0, it);
	return { ...t, items };
}

/** Where an item dragged from `from` lands when let go at `y`: `mids` are every row's middles, in the same units, as
 *  they lay when the drag began. The place among the others is how many of their middles lie above `y`. */
export function dropIndex(mids: number[], from: number, y: number): number {
	return mids.reduce((n, m, i) => (i !== from && y > m ? n + 1 : n), 0);
}

export function removeAt(t: Timeline, index: number): Timeline {
	if (index < 0 || index >= t.items.length) return t;
	return { ...t, items: t.items.filter((_, i) => i !== index) };
}

/** An item's in and out set, kept in the clip and at least a frame of the timeline apart (the phone's `trim`: a frame
 *  at its speed, in the clip's seconds). */
export function trim(t: Timeline, index: number, cut: { in_s?: number; out_s?: number }, clipDuration: number): Timeline {
	if (index < 0 || index >= t.items.length) return t;
	const it = { ...t.items[index] };
	const f = frame(t) * speedOf(it);
	if (cut.in_s !== undefined) it.in_s = Math.min(Math.max(0, cut.in_s), it.out_s - f);
	if (cut.out_s !== undefined) it.out_s = Math.max(Math.min(clipDuration, cut.out_s), it.in_s + f);
	it.in_s = Math.max(0, Math.min(it.in_s, clipDuration - f));
	it.out_s = Math.min(clipDuration, Math.max(it.out_s, it.in_s + f));
	const items = [...t.items];
	items[index] = it;
	return { ...t, items };
}

/** The item at `time` cut in two, on the whole frame of the timeline nearest it (so the two halves take the frames
 *  the item took, and nothing after it moves: `framesOf`): the first half keeps the item's id, the second is a new
 *  item with its own; `null` within a frame of a cut. */
export function split(t: Timeline, time: number): Timeline | null {
	const at = locate(t, time);
	if (!at) return null;
	const it = t.items[at.index];
	const k = Math.round(at.offset * fps(t));
	if (k < 1 || k > framesOf(t, it) - 1) return null;
	const items = [...t.items];
	// The playhead is in the timeline's seconds; the clip's run `speed` to one of them.
	const cut = it.in_s + (k / fps(t)) * speedOf(it);
	items.splice(at.index, 1, { ...it, out_s: cut }, { ...it, id: newId(), in_s: cut });
	return { ...t, items };
}

/** The versions Undo steps back to once a page has none of its own changes left (after a reload): `node`'s parents,
 *  nearest first, `most` at most. A merge's parent is the side it was saved from. */
export function ancestry(nodes: { id: string; parent?: string | null }[], node: string, most = 99): string[] {
	const byId = new Map(nodes.map((n) => [n.id, n]));
	const out: string[] = [];
	for (let at = byId.get(node)?.parent; at && out.length < most && !out.includes(at); at = byId.get(at)?.parent) out.push(at);
	return out;
}
