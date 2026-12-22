// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The timeline's clip store (module `video-editor`; docs/VIDEO.md, "The pages"): the previews of a timeline's clips
 * kept on the device, so that the playhead moved anywhere plays at once, with nothing to wait for from the line. A
 * timeline is cut by going back and forth over it; a film played from the server is fetched again at each place the
 * playhead is put, and a phone fetches nothing of a paused film at all.
 *
 * Each preview (`GET /api/video/clips/{key}/proxy.mp4`) is fetched whole, in pieces (`Range`), the clip under the
 * playhead first, then those after it, then those before (`clipplan.ts`); a move of the playhead re-orders what is
 * left, and a piece once kept is never fetched again. The pieces are kept in the browser's Cache Storage, so they
 * are there at the next visit too (where the page has none, as on a plain `http` address, in memory while the page
 * is open, and 256 MB of them at most). A preview is kept under its version (its `ETag`): one made again is fetched again. A clip whole is put
 * together into one file on the shelf (a browser's player, WebKit's, takes a file of one run of bytes and refuses
 * one made of pieces), and when it is about to be played that file is handed to the player as a `blob:` address;
 * the addresses are taken back when the page is left. Past its room (about 2 GB, less where the device has less) the clips wanted longest ago
 * are let go.
 */
import { budget, evict, next, order, pieces, share, version, whole, type Use, type Want } from './clipplan.ts';

/** Where the pieces are kept, by name. What `get` gives back is one run of bytes, whatever was put. */
export interface Shelf {
	names(): Promise<string[]>;
	get(name: string): Promise<Blob | null>;
	put(name: string, what: Blob): Promise<void>;
	drop(name: string): Promise<void>;
	/** Kept in the page's own memory, gone with it: the store then takes far less room (`BRIEF`). */
	brief?: boolean;
}

/** A shelf in memory: gone with the page. */
export function memoryShelf(): Shelf {
	const kept = new Map<string, Blob>();
	return {
		brief: true,
		names: async () => [...kept.keys()],
		get: async (name) => kept.get(name) ?? null,
		put: async (name, what) => void kept.set(name, new Blob([await what.arrayBuffer()], { type: what.type })),
		drop: async (name) => void kept.delete(name)
	};
}

const CACHE = 'tonality-clips-1';
const UNDER = '/_clips/';

/** The browser's Cache Storage as a shelf; in memory where the page has none. */
export async function deviceShelf(): Promise<Shelf> {
	if (typeof caches === 'undefined') return memoryShelf();
	try {
		const cache = await caches.open(CACHE);
		return {
			names: async () => (await cache.keys()).map((r) => new URL(r.url).pathname).filter((p) => p.startsWith(UNDER)).map((p) => p.slice(UNDER.length)),
			get: async (name) => (await cache.match(UNDER + name))?.blob() ?? null,
			put: (name, what) => cache.put(UNDER + name, new Response(what, { headers: { 'content-type': what.type || 'application/octet-stream', 'content-length': String(what.size) } })),
			drop: async (name) => void (await cache.delete(UNDER + name))
		};
	} catch {
		return memoryShelf();
	}
}

/** A piece's size, bytes: small enough that a slow line's piece is kept before Play is next tapped (one being
 *  fetched is dropped then, `hold`), large enough that a film is a few requests. */
export const PIECE = 1024 * 1024;
/** The store's room at most, bytes. */
export const MOST = 2 * 1024 * 1024 * 1024;
/** A line fast enough, bytes a second, that fetching beside a film playing from the server takes nothing from it
 *  that it needs (a preview is a few hundred kB a second). */
const FAST = 1_000_000;
/** The store's room where it is kept in the page's memory, bytes: a phone's page has little. */
export const BRIEF = 256 * 1024 * 1024;
/** The `blob:` addresses kept for clips no longer near the playhead, so going back to one finds it made. */
const SPARE = 4;

type Meta = { version: string; size: number; piece: number; type: string; used: number };
type Entry = Meta & { key: string; have: boolean[]; busy: Set<number>; /** Whole, and put together into one file (`…/whole`); and while that is done. */ joined: boolean; joining?: Promise<void>; /** Its version asked of the server on this visit (or the server not reached). */ checked: boolean };

export type Options = {
	/** A clip's preview address. */
	url: (key: string) => string;
	shelf?: Shelf | Promise<Shelf>;
	fetch?: typeof fetch;
	piece?: number;
	/** How many pieces are fetched at once. */
	lanes?: number;
	most?: number;
	/** The device's room, as `navigator.storage.estimate` gives it. */
	estimate?: () => Promise<{ quota?: number; usage?: number }>;
	/** A clip's share on the device changed (0 to 1), or its `blob:` address was made or taken back. */
	onchange?: (key: string, share: number, film: string | undefined) => void;
	/** The clock, ms (the tests' own). */
	now?: () => number;
	/** How long to wait after a piece failed, ms, doubled at each failure in a row up to fifteen times as long. */
	retry?: number;
};

export class ClipStore {
	private o: Required<Pick<Options, 'url' | 'piece' | 'lanes' | 'most' | 'retry'>> & Options;
	private shelf!: Shelf;
	private entries = new Map<string, Entry>();
	private opened: Promise<void>;
	private queue: Want[] = [];
	private uses = new Set<string>();
	private active = 0;
	private opening = new Set<string>();
	/** Clips there is no room for, or whose preview the server doesn't give in ranges: left to play from the server. */
	private skipped = new Set<string>();
	private films = new Map<string, { url: string; used: number }>();
	private making = new Set<string>();
	private playing: string[] = [];
	private held = false;
	private closed = false;
	private failures = 0;
	private again: ReturnType<typeof setTimeout> | undefined;
	/** The pieces being fetched, to drop them. */
	private stops = new Set<AbortController>();
	/** How fast the last pieces came, bytes a second; 0 until one has. */
	private rate = 0;
	/** Bytes fetched from the server since the store was opened (what a test and a measure read). */
	fetched = 0;

	constructor(options: Options) {
		this.o = { piece: PIECE, lanes: 2, most: MOST, retry: 2000, ...options };
		this.opened = this.open();
	}

	private get fetch() {
		return this.o.fetch ?? globalThis.fetch.bind(globalThis);
	}
	private now() {
		return this.o.now ? this.o.now() : Date.now();
	}

	/** What the shelf holds from earlier visits. */
	private async open() {
		this.shelf = await (this.o.shelf ?? deviceShelf());
		if (this.shelf.brief) this.o.most = Math.min(this.o.most, BRIEF);
		const names = await this.shelf.names().catch(() => [] as string[]);
		const byKey = new Map<string, string[]>();
		for (const name of names) {
			const [key, part] = name.split('/');
			byKey.set(key, [...(byKey.get(key) ?? []), part]);
		}
		for (const [key, parts] of byKey) {
			let meta: Meta | null = null;
			try {
				if (parts.includes('meta')) meta = JSON.parse(await (await this.shelf.get(`${key}/meta`))!.text());
			} catch {
				meta = null;
			}
			if (!meta || !(meta.size > 0) || !(meta.piece > 0)) {
				for (const part of parts) await this.shelf.drop(`${key}/${part}`).catch(() => {});
				continue;
			}
			// Put together already (its pieces, if it was left before they were dropped, are dropped now).
			const joined = parts.includes('whole');
			if (joined) for (const part of parts) if (part !== 'meta' && part !== 'whole') void this.shelf.drop(`${key}/${part}`).catch(() => {});
			const have = pieces(meta.size, meta.piece).map((_, i) => joined || parts.includes(String(i)));
			const e: Entry = { ...meta, key, have, busy: new Set(), checked: false, joined };
			this.entries.set(key, e);
			if (!joined && this.whole(e)) this.join(e);
		}
	}

	/** Every clip the store holds something of, and how much (0 to 1). */
	async all(): Promise<Record<string, number>> {
		await this.opened;
		await Promise.all([...this.entries.values()].map((e) => e.joining));
		return Object.fromEntries([...this.entries.values()].map((e) => [e.key, this.part(e)]));
	}

	/** The clips the timeline uses and where the playhead is: what is left to fetch is fetched in their order
	 *  (`order`). `playing` are the clips on the page now, to be played: each one that is whole gets its `blob:`
	 *  address. */
	want(uses: Use[], at: number, playing: string[] = []) {
		if (this.closed) return;
		this.queue = order(uses, at);
		this.uses = new Set(uses.map((u) => u.key));
		this.playing = playing;
		void this.opened.then(() => {
			for (const key of this.uses) {
				const e = this.entries.get(key);
				if (e) this.tell(e);
			}
			this.hand();
			this.pump();
		});
	}

	/** A clip's preview is another film from now on (`url` gives another address for it: the server's own, in place
	 *  of an encode this browser shows no picture of): what is held of it is let go, and it is fetched anew. */
	renew(key: string) {
		if (this.closed) return;
		void this.opened.then(async () => {
			this.skipped.delete(key);
			await this.forget(key);
			this.pump();
		});
	}

	/** While held, no piece is asked for, and those being fetched are dropped, unless the line has shown itself fast:
	 *  a film playing from the server has a slow line to itself. */
	hold(on: boolean) {
		if (this.held === on) return;
		this.held = on;
		if (on && this.rate < FAST) for (const stop of this.stops) stop.abort();
		if (!on) void this.opened.then(() => this.pump());
	}

	/** The page is left: nothing more is fetched, and the `blob:` addresses are taken back. What is on the shelf
	 *  stays. */
	close() {
		this.closed = true;
		clearTimeout(this.again);
		for (const stop of this.stops) stop.abort();
		for (const [key, film] of this.films) {
			URL.revokeObjectURL(film.url);
			this.o.onchange?.(key, this.shareOf(key), undefined);
		}
		this.films.clear();
	}

	private shareOf(key: string): number {
		const e = this.entries.get(key);
		return e ? this.part(e) : 0;
	}
	private whole(e: Entry) {
		return e.have.length > 0 && e.have.every(Boolean);
	}
	/** How much of a clip is here: whole only once it is put together, and can be played. */
	private part(e: Entry) {
		return Math.min(share(e.have, e.size, e.piece), e.joined ? 1 : 0.999);
	}
	private tell(e: Entry) {
		this.o.onchange?.(e.key, this.part(e), this.films.get(e.key)?.url);
	}

	// ---------- fetching

	private pump() {
		if (this.closed) return;
		while (this.active < this.o.lanes && !(this.held && this.rate < FAST)) {
			const job = this.job();
			if (!job) return;
			this.active++;
			void job()
				.then(
					() => (this.failures = 0),
					() => this.failures++
				)
				.finally(() => {
					this.active--;
					if (this.closed) return;
					if (this.failures === 0) return this.pump();
					clearTimeout(this.again);
					this.again = setTimeout(() => this.pump(), this.o.retry * Math.min(2 ** (this.failures - 1), 15));
				});
		}
	}

	/** The next thing to fetch, by the order wanted: a clip's version and size, or its next piece. */
	private job(): (() => Promise<void>) | null {
		for (const w of this.queue) {
			if (this.skipped.has(w.key) || this.opening.has(w.key)) continue;
			const e = this.entries.get(w.key);
			if (!e || !e.checked) {
				// One whole on the shelf is played as it is while its version is asked: it doesn't wait for the line.
				this.opening.add(w.key);
				return () => this.check(w.key).finally(() => this.opening.delete(w.key));
			}
			const i = next(e.have, e.busy, w.from);
			if (i !== null) return () => this.piece(e, i);
		}
		return null;
	}

	/** A clip's version and size, asked with its first byte: what the shelf holds of another version is let go. */
	private async check(key: string) {
		const had = this.entries.get(key);
		let r: Response;
		try {
			r = await this.fetch(this.o.url(key), { headers: { range: 'bytes=0-0' } });
		} catch (e) {
			// The server isn't reached: what is kept is used as it is, and asked again at the next visit.
			if (had && this.whole(had)) {
				had.checked = true;
				return;
			}
			throw e;
		}
		const size = r.status === 206 ? whole(r.headers.get('content-range')) : null;
		await r.body?.cancel().catch(() => {});
		if (!r.ok || size === null || size <= 0) {
			// Not there, or not given in ranges: played from the server.
			this.skipped.add(key);
			return;
		}
		const v = version(r.headers.get('etag'), r.headers.get('last-modified'), size);
		if (had && had.version === v) {
			had.checked = true;
			had.used = this.now();
			void this.shelf.put(`${key}/meta`, this.metaOf(had)).catch(() => {});
			return;
		}
		if (had) await this.forget(key);
		if (!(await this.room(key, size))) {
			this.skipped.add(key);
			return;
		}
		const e: Entry = { key, version: v, size, piece: this.o.piece, type: r.headers.get('content-type') ?? 'video/mp4', used: this.now(), have: pieces(size, this.o.piece).map(() => false), busy: new Set(), checked: true, joined: false };
		await this.shelf.put(`${key}/meta`, this.metaOf(e));
		this.entries.set(key, e);
		this.tell(e);
	}

	private metaOf(e: Entry): Blob {
		const meta: Meta = { version: e.version, size: e.size, piece: e.piece, type: e.type, used: e.used };
		return new Blob([JSON.stringify(meta)], { type: 'application/json' });
	}

	/** One piece fetched and kept. An answer of another version than the clip's lets the clip go: it is begun again. */
	private async piece(e: Entry, i: number) {
		const { first, last } = pieces(e.size, e.piece)[i];
		e.busy.add(i);
		const stop = new AbortController();
		this.stops.add(stop);
		try {
			const began = performance.now();
			const r = await this.fetch(this.o.url(e.key), { headers: { range: `bytes=${first}-${last}` }, signal: stop.signal });
			if (r.status !== 206) throw new Error(`the preview answered ${r.status}`);
			const size = whole(r.headers.get('content-range'));
			if (size === null || version(r.headers.get('etag'), r.headers.get('last-modified'), size) !== e.version) {
				await r.body?.cancel().catch(() => {});
				await this.forget(e.key);
				return;
			}
			const got = await r.blob();
			if (got.size !== last - first + 1) throw new Error('a piece came short');
			this.fetched += got.size;
			const took = Math.max(performance.now() - began, 1) / 1000;
			this.rate = this.rate ? 0.5 * this.rate + (0.5 * got.size) / took : got.size / took;
			if (this.closed || this.entries.get(e.key) !== e) return;
			await this.keep(e, i, got);
		} catch (err) {
			// Dropped for a film playing from the server: fetched again once it is let.
			if (!stop.signal.aborted) throw err;
		} finally {
			this.stops.delete(stop);
			e.busy.delete(i);
		}
	}

	private async keep(e: Entry, i: number, got: Blob) {
		const what = got.type === e.type ? got : got.slice(0, got.size, e.type);
		try {
			await this.shelf.put(`${e.key}/${i}`, what);
		} catch {
			// The device's room ran out before it said so: the clip wanted longest ago is let go, once.
			const [old] = evict(this.heldNow(), 0, 0, this.uses);
			if (!old) {
				this.skipped.add(e.key);
				return;
			}
			await this.forget(old);
			await this.shelf.put(`${e.key}/${i}`, what);
		}
		if (this.entries.get(e.key) !== e) return;
		e.have[i] = true;
		if (this.whole(e)) this.join(e);
		else this.tell(e);
	}

	private heldNow() {
		return [...this.entries.values()].map((e) => ({ key: e.key, bytes: share(e.have, e.size, e.piece) * e.size, used: e.used }));
	}

	/** Room made for `size` more bytes of clip `key`, by letting go the clips wanted longest ago that the timeline
	 *  doesn't use; whether there is. */
	private async room(key: string, size: number): Promise<boolean> {
		const stored = this.heldNow()
			.filter((h) => h.key !== key)
			.reduce((sum, h) => sum + h.bytes, 0);
		const says = (await this.o.estimate?.().catch(() => ({}) as { quota?: number; usage?: number })) ?? {};
		const room = budget(this.o.most, stored, says.quota, says.usage);
		// A clip begun counts whole: the rest of it is to come.
		const held = [...this.entries.values()].filter((e) => e.key !== key).map((e) => ({ key: e.key, bytes: e.size, used: e.used }));
		const gone = evict(held, room, size, this.uses);
		for (const old of gone) await this.forget(old);
		return held.filter((h) => !gone.includes(h.key)).reduce((sum, h) => sum + h.bytes, 0) + size <= room;
	}

	/** A clip let go: its pieces, and its address. */
	private async forget(key: string) {
		const e = this.entries.get(key);
		this.entries.delete(key);
		const film = this.films.get(key);
		if (film) {
			URL.revokeObjectURL(film.url);
			this.films.delete(key);
		}
		this.o.onchange?.(key, 0, undefined);
		if (!e) return;
		await this.shelf.drop(`${key}/meta`).catch(() => {});
		await e.joining;
		await this.shelf.drop(`${key}/whole`).catch(() => {});
		for (let i = 0; i < e.have.length; i++) if (e.have[i]) await this.shelf.drop(`${key}/${i}`).catch(() => {});
	}

	// ---------- handing out

	/** Each clip to be played that is whole gets its address; those no longer to be played keep theirs while there
	 *  are few, then the ones played longest ago give theirs back. */
	private hand() {
		if (this.closed) return;
		const now = this.now();
		for (const key of this.playing) {
			const film = this.films.get(key);
			if (film) {
				film.used = now;
				continue;
			}
			const e = this.entries.get(key);
			if (!e || !e.joined || this.making.has(key)) continue;
			this.making.add(key);
			void this.assemble(e)
				.then((blob) => {
					if (this.closed || !blob || this.entries.get(key) !== e || this.films.has(key)) return;
					this.films.set(key, { url: URL.createObjectURL(blob), used: this.now() });
					this.tell(e);
				})
				.finally(() => this.making.delete(key));
		}
		const spare = [...this.films].filter(([key]) => !this.playing.includes(key)).sort((a, b) => b[1].used - a[1].used);
		for (const [key, film] of spare.slice(SPARE)) {
			URL.revokeObjectURL(film.url);
			this.films.delete(key);
			this.o.onchange?.(key, this.shareOf(key), undefined);
		}
	}

	/** A whole clip's pieces put together into one file on the shelf, and the pieces dropped. A piece gone from the
	 *  shelf (the browser let it go) is fetched again. */
	private join(e: Entry) {
		if (e.joined || e.joining) return;
		e.joining = (async () => {
			const sizes = pieces(e.size, e.piece);
			const parts = await Promise.all(sizes.map((_, i) => this.shelf.get(`${e.key}/${i}`).catch(() => null)));
			let lost = false;
			parts.forEach((p, i) => {
				if (p && p.size === sizes[i].last - sizes[i].first + 1) return;
				e.have[i] = false;
				lost = true;
			});
			if (!lost) {
				await this.shelf.put(`${e.key}/whole`, new Blob(parts as Blob[], { type: e.type }));
				e.joined = true;
				for (let i = 0; i < sizes.length; i++) await this.shelf.drop(`${e.key}/${i}`).catch(() => {});
			}
		})()
			.catch(() => {})
			.finally(() => {
				e.joining = undefined;
				if (this.closed || this.entries.get(e.key) !== e) return;
				this.tell(e);
				if (e.joined) this.hand();
				else this.pump();
			});
	}

	/** A whole clip's file. Gone from the shelf (the browser let it go), the clip is fetched again. */
	private async assemble(e: Entry): Promise<Blob | null> {
		const file = await this.shelf.get(`${e.key}/whole`).catch(() => null);
		if (file && file.size === e.size) return file;
		e.joined = false;
		e.have.fill(false);
		this.tell(e);
		this.pump();
		return null;
	}
}
