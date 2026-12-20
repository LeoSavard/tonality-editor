// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// What the timeline's clip store (`clipstore.ts`) decides, apart from the browser so it is tested as it is
// (`scripts/clipstore.test.mjs`): which clip's preview is fetched first for where the playhead is, the pieces a
// preview is fetched in and which of them comes next, how much of one is on the device, and what is let go when
// the device's room runs out.

/** A clip as the timeline uses it: its preview's key, and where it lies, seconds (`end` not included). `inS` and
 *  `outS` are its cut of the clip and `length` the clip's own length, where known: they say where in the preview's
 *  file the playhead is. */
export type Use = { key: string; start: number; end: number; inS?: number; outS?: number; length?: number };

/** A preview to fetch: its key, and how far into its file to begin (0 to 1), the rest of it after. */
export type Want = { key: string; from: number };

/** The previews to fetch for a playhead at `at`, first to last: the clips under the playhead (from the playhead's
 *  place in each forward), then the clips after it as they come, then the ones before it, the nearest first. A
 *  timeline is cut about as much as it is played through: what is about to be seen comes before what was passed.
 *  A clip used more than once is fetched once, at its first place in the order. */
export function order(uses: Use[], at: number): Want[] {
	const under = uses.filter((u) => at >= u.start && at < u.end).sort((a, b) => a.start - b.start);
	const after = uses.filter((u) => u.start > at).sort((a, b) => a.start - b.start);
	const before = uses.filter((u) => u.end <= at).sort((a, b) => b.end - a.end);
	const out: Want[] = [];
	const seen = new Set<string>();
	for (const u of [...under, ...after, ...before]) {
		if (seen.has(u.key)) continue;
		seen.add(u.key);
		out.push({ key: u.key, from: u.start <= at && at < u.end ? into(u, at) : 0 });
	}
	return out;
}

/** How far into its clip's file a use is at `at` on the timeline, 0 to 1: its clip's time there over the clip's
 *  length (a file's bytes run about as its time does); 0 where the length isn't known. */
function into(u: Use, at: number): number {
	if (!u.length || u.length <= 0 || u.inS === undefined || u.outS === undefined || u.end <= u.start) return 0;
	const t = u.inS + ((at - u.start) / (u.end - u.start)) * (u.outS - u.inS);
	return Math.min(Math.max(t / u.length, 0), 1);
}

/** The pieces a file of `size` bytes is fetched in, each `piece` bytes but the last: their first and last bytes, as
 *  a `Range` names them. */
export function pieces(size: number, piece: number): { first: number; last: number }[] {
	const out = [];
	for (let first = 0; first < size; first += piece) out.push({ first, last: Math.min(first + piece, size) - 1 });
	return out;
}

/** The piece to fetch next, given those on the device (`have`) and those being fetched (`busy`): from the one
 *  holding `from` (0 to 1 of the file) forward, then round to the ones before it; `null` when none is left. */
export function next(have: boolean[], busy: Set<number>, from: number): number | null {
	const n = have.length;
	if (n === 0) return null;
	const begin = Math.min(Math.floor(Math.min(Math.max(from, 0), 1) * n), n - 1);
	for (let k = 0; k < n; k++) {
		const i = (begin + k) % n;
		if (!have[i] && !busy.has(i)) return i;
	}
	return null;
}

/** How much of a file is on the device, 0 to 1 (1 only when every piece is). */
export function share(have: boolean[], size: number, piece: number): number {
	if (have.length === 0 || size <= 0) return 0;
	if (have.every(Boolean)) return 1;
	const bytes = pieces(size, piece).reduce((sum, p, i) => sum + (have[i] ? p.last - p.first + 1 : 0), 0);
	return Math.min(bytes / size, 0.999);
}

/** A preview's version, from its answer's headers: its `ETag`, else when it was last written, with its size. A
 *  preview made again has another, and what was kept of the old one is let go. */
export function version(etag: string | null, modified: string | null, size: number): string {
	return `${etag ?? modified ?? ''}/${size}`;
}

/** A file's whole size from a ranged answer's `Content-Range` (`bytes 0-99/1234`); `null` where it doesn't say. */
export function whole(range: string | null): number | null {
	const m = range?.match(/\/(\d+)\s*$/);
	return m ? Number(m[1]) : null;
}

/** The room the store takes at most, bytes: `most` (about 2 GB), or less where the device says how much it has: what
 *  the store holds already and four fifths of what is free (`quota` and `usage` as `navigator.storage.estimate`
 *  gives them). */
export function budget(most: number, held: number, quota?: number, usage?: number): number {
	if (quota === undefined || usage === undefined || !(quota > 0)) return most;
	return Math.max(0, Math.min(most, held + Math.max(0, quota - usage) * 0.8));
}

/** What is kept of a clip: its bytes on the device, and when it was last wanted. */
export type Held = { key: string; bytes: number; used: number };

/** The clips to let go so that what is held, with `more` bytes to come, fits `room`: the ones wanted longest ago
 *  first, never one of `keep` (those the timeline open now uses). */
export function evict(held: Held[], room: number, more: number, keep: Set<string>): string[] {
	let total = held.reduce((sum, h) => sum + h.bytes, 0) + more;
	const out: string[] = [];
	for (const h of [...held].sort((a, b) => a.used - b.used)) {
		if (total <= room) break;
		if (keep.has(h.key)) continue;
		total -= h.bytes;
		out.push(h.key);
	}
	return out;
}
