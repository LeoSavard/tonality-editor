// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The diagnostic log (docs/ARCHITECTURE.md, "The diagnostic log"): what the page did, recorded where its person
 * turns it on, for a fault that shows only on a device that can't be looked into (a phone). Turned on by `?log=1`
 * in a page's address (and kept on, in this browser, until `?log=0`), or by the switch at the foot of Settings.
 *
 * While on, it records, each with the page's time and the clock's: every touch and pointer going down and up (what
 * it was on, by its role and its label, as the page shows it), every key (not which, in a field), what the timeline's
 * page does (its editor's actions), what each film on it does and what the player decides, page errors, and the
 * page going out of sight and back. No pictures, and no names beyond those the page shows. The entries are sent
 * every two seconds, and as the page is left, to `POST /api/client-log`; and every request the page makes names
 * the session (`X-Tonality-Log`), so the server writes its own side of each beside them.
 */

/** One thing that happened: when (the page's own time, ms, and the clock's), its kind, and what, in a few words. */
export type Entry = { t: number; wall: number; kind: string; what: string; n?: number };

export type BatcherOptions = {
	session: string;
	ua: string;
	/** A batch's body, sent; `last` as the page is left (a beacon: nothing is waited for). */
	send: (body: string, last: boolean) => void;
	/** How often a batch is sent, ms, and the most a body may be, bytes. */
	every?: number;
	cap?: number;
	/** The most entries waiting: past it, the oldest go. */
	most?: number;
	clock?: () => number;
	later?: (f: () => void, ms: number) => unknown;
};

/** The entries waiting to be sent, sent together: every `every` ms once there is one, in bodies of `cap` bytes at
 *  most. Entries that say the same thing again at once (a scrub's every step) are kept as one, counted. */
export class Batcher {
	private waiting: Entry[] = [];
	private timed = false;
	private keyOfLast = '';
	/** Entries let go because too many were waiting. */
	dropped = 0;

	private o: BatcherOptions;

	constructor(options: BatcherOptions) {
		this.o = options;
	}

	/** `again`: entries pushed one after another with the same `again` are one entry, the last, with their count. */
	push(e: Entry, again = '') {
		const last = this.waiting[this.waiting.length - 1];
		if (again && last && this.keyOfLast === again) {
			this.waiting[this.waiting.length - 1] = { ...e, n: (last.n ?? 1) + 1 };
		} else {
			this.waiting.push(e);
			if (this.waiting.length > (this.o.most ?? 5000)) {
				this.waiting.shift();
				this.dropped++;
			}
		}
		this.keyOfLast = again;
		if (this.timed) return;
		this.timed = true;
		(this.o.later ?? setTimeout)(() => {
			this.timed = false;
			this.flush();
		}, this.o.every ?? 2000);
	}

	/** Everything waiting, sent now. */
	flush(last = false) {
		const cap = this.o.cap ?? 200_000;
		this.keyOfLast = '';
		while (this.waiting.length) {
			const entries: Entry[] = [];
			let size = 200 + this.o.ua.length;
			while (this.waiting.length) {
				const more = JSON.stringify(this.waiting[0]).length + 1;
				if (entries.length && size + more > cap) break;
				size += more;
				entries.push(this.waiting.shift()!);
			}
			this.o.send(JSON.stringify({ session: this.o.session, ua: this.o.ua, sent: (this.o.clock ?? Date.now)(), dropped: this.dropped || undefined, entries }), last);
		}
	}
}

/** What a touch or a key was on, as the page shows it: its role or kind, and its label, test id or first words. */
export function describe(el: Element | null): string {
	const on = el?.closest?.('button, a, input, select, textarea, [role], [data-testid], [aria-label], [data-block], [data-ruler]') ?? el;
	if (!on) return 'page';
	const role = on.getAttribute('role') ?? on.tagName.toLowerCase();
	const said = on.getAttribute('aria-label') ?? on.getAttribute('data-testid') ?? on.getAttribute('data-block') ?? (on.hasAttribute('data-ruler') ? 'ruler' : ((on as HTMLElement).innerText ?? on.textContent ?? ''));
	return `${role} "${said.trim().replace(/\s+/g, ' ').slice(0, 30)}"`;
}

const KEPT = 'tonality.log';
const HEADER = 'X-Tonality-Log';

let batcher: Batcher | null = null;
let id = '';
/** The last entries, for the overlay (`?debug=1`), which reads them whether or not they are sent. */
const lately: Entry[] = [];
let latelyAgain = '';
let watching = false;

/** Whether this browser records. */
export function logging(): boolean {
	return batcher !== null;
}
/** This page's session, as the server's lines name it; empty while not recording. */
export function session(): string {
	return batcher ? id : '';
}
/** The last entries recorded, the oldest first. */
export function recent(n: number): Entry[] {
	return lately.slice(-n);
}
/** The overlay is up: entries are kept for it though they may not be sent. */
export function watch() {
	watching = true;
}

/** Something that happened. Nothing is done with it unless the log records (or the overlay is up). */
export function log(kind: string, what: string, again = '') {
	if (!batcher && !watching) return;
	const e: Entry = { t: Math.round(performance.now() * 10) / 10, wall: Date.now(), kind, what: what.slice(0, 300) };
	const last = lately[lately.length - 1];
	if (again && last && latelyAgain === again) lately[lately.length - 1] = e;
	else lately.push(e);
	latelyAgain = again;
	if (lately.length > 80) lately.shift();
	batcher?.push(e, again);
}
/** An object's actions recorded as they are asked: each method named, with its plain arguments. `quiet` are left
 *  out (those asked at every frame); `often` are kept as one while they are asked over and over (a scrub). */
export function recordActions<T extends object>(of: T, kind: string, quiet: string[] = [], often: string[] = []): T {
	const proto = Object.getPrototypeOf(of);
	for (const name of Object.getOwnPropertyNames(proto)) {
		const d = Object.getOwnPropertyDescriptor(proto, name);
		if (name === 'constructor' || quiet.includes(name) || typeof d?.value !== 'function') continue;
		const real = d.value as (...args: unknown[]) => unknown;
		(of as Record<string, unknown>)[name] = function (this: unknown, ...args: unknown[]) {
			if (batcher || watching) log(kind, `${name}(${args.map(brief).join(', ')})`, often.includes(name) ? `${kind}:${name}` : '');
			return real.apply(of, args);
		};
	}
	return of;
}
function brief(v: unknown): string {
	if (typeof v === 'number') return String(Math.round(v * 1000) / 1000);
	if (typeof v === 'string') return JSON.stringify(v.slice(0, 30));
	if (v === null || typeof v !== 'object') return String(v);
	if (Array.isArray(v)) return `[${v.length}]`;
	try {
		const s = JSON.stringify(v, (_, x) => (typeof x === 'number' ? Math.round(x * 1000) / 1000 : typeof x === 'string' ? x.slice(0, 30) : x));
		return s.length > 120 ? `${s.slice(0, 120)}…` : s;
	} catch {
		return '{…}';
	}
}

/** Turn the log on or off in this browser, from now and at its next visits. */
export function setLogging(on: boolean) {
	try {
		if (on) localStorage.setItem(KEPT, '1');
		else localStorage.removeItem(KEPT);
	} catch {
		/* No storage: for this page only. */
	}
	if (on) begin();
	else {
		batcher?.flush();
		batcher = null;
	}
}

/** As a page opens (the layout's): `?log=1` turns the log on and `?log=0` off, in this browser, until the other;
 *  recording begins where it is on. */
export function startLog() {
	if (typeof window === 'undefined') return;
	const asked = new URLSearchParams(location.search).get('log');
	if (asked === '1' || asked === '0') setLogging(asked === '1');
	else {
		let kept = false;
		try {
			kept = localStorage.getItem(KEPT) === '1';
		} catch {
			/* No storage. */
		}
		if (kept) begin();
	}
	listen();
}

function begin() {
	if (batcher) return;
	id = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
	const session = id;
	batcher = new Batcher({
		session,
		ua: navigator.userAgent,
		send: (body, last) => {
			if (last && navigator.sendBeacon?.('/api/client-log', new Blob([body], { type: 'application/json' }))) return;
			plain('/api/client-log', { method: 'POST', headers: { 'content-type': 'application/json' }, body, keepalive: body.length < 60_000 }).catch(() => {});
		}
	});
	log('page', `log on at ${location.pathname} ${innerWidth}×${innerHeight} dpr ${devicePixelRatio}${matchMedia('(display-mode: standalone)').matches ? ' standalone' : ''}`);
}

/** The page's own `fetch`, before the log named the session on it. */
let plain: typeof fetch = (...args) => fetch(...args);
let listening = false;

/** The page's touches, keys, errors and comings and goings, recorded; and each of its requests to this server named
 *  with the session. Set up once, whether or not the log is on: each does nothing while it is off. */
function listen() {
	if (listening) return;
	listening = true;
	const real = window.fetch.bind(window);
	plain = real;
	window.fetch = (input, init) => {
		if (!batcher) return real(input, init);
		const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
		const ours = url.startsWith('/') || url.startsWith(location.origin);
		if (!ours || !new URL(url, location.origin).pathname.startsWith('/api/')) return real(input, init);
		const headers = new Headers(init?.headers ?? (input instanceof Request ? input.headers : undefined));
		headers.set(HEADER, id);
		return real(input, { ...init, headers });
	};
	const on = () => batcher !== null || watching;
	const at = (e: Event) => describe(e.target instanceof Element ? e.target : null);
	for (const name of ['pointerdown', 'pointerup', 'pointercancel'] as const)
		window.addEventListener(
			name,
			(e) => {
				if (on()) log('pointer', `${name.slice(7)} ${e.pointerType} ${Math.round(e.clientX)},${Math.round(e.clientY)} on ${at(e)}`);
			},
			true
		);
	for (const name of ['touchstart', 'touchend', 'touchcancel'] as const)
		window.addEventListener(
			name,
			(e) => {
				if (on()) log('touch', `${name.slice(5)} ${e.touches.length} on ${at(e)}`);
			},
			{ capture: true, passive: true }
		);
	window.addEventListener(
		'click',
		(e) => {
			if (on()) log('pointer', `click on ${at(e)}`);
		},
		true
	);
	window.addEventListener(
		'keydown',
		(e) => {
			if (!on()) return;
			const typing = e.target instanceof HTMLElement && (e.target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(e.target.tagName));
			// What is typed in a field is its person's: only that a key was.
			log('key', `${typing && e.key.length === 1 ? 'a character' : `${e.shiftKey ? '⇧' : ''}${e.metaKey ? '⌘' : ''}${e.ctrlKey ? '⌃' : ''}${e.altKey ? '⌥' : ''}${e.key === ' ' ? 'Space' : e.key}`} on ${at(e)}`);
		},
		true
	);
	window.addEventListener('error', (e) => on() && log('error', `${e.message} at ${(e.filename ?? '').split('/').pop()}:${e.lineno}`));
	window.addEventListener('unhandledrejection', (e) => on() && log('error', `unhandled: ${String((e.reason as Error)?.message ?? e.reason)}`));
	document.addEventListener('visibilitychange', () => {
		if (on()) log('page', `visibility ${document.visibilityState}`);
		if (document.visibilityState === 'hidden') batcher?.flush(true);
	});
	window.addEventListener('pagehide', () => {
		if (on()) log('page', 'pagehide');
		batcher?.flush(true);
	});
}

/** The page went to another address (the layout's). */
export function logNavigation(to: string) {
	log('page', `to ${to}`);
}
