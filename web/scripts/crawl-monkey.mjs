// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The crawler's monkey (web/scripts/crawl.mjs, --monkey): the parts that decide rather than drive a browser, so they
// can be tested without one (crawl-monkey.test.mjs). A seed gives the same choices in the same order; a breach is
// written as a failure file whose steps `crawl.mjs --replay` plays again.

/** A small, fast generator (mulberry32): the same seed, the same numbers, on every machine. */
export function rng(seed) {
	let s = seed >>> 0 || 1;
	const next = () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = s;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
	return {
		next,
		int: (n) => Math.floor(next() * n),
		between: (a, b) => a + next() * (b - a),
		pick: (a) => a[Math.floor(next() * a.length)],
		chance: (p) => next() < p
	};
}

/** What a person types into a field: nothing, a lot, emoji, right-to-left, and names a file system dislikes. */
export const TEXTS = [
	'',
	' ',
	'Crawl',
	'a'.repeat(300),
	'Été à Montréal — “quotes” & <b>tags</b>',
	'🎞️👨‍👩‍👧‍👦🏳️‍🌈 film',
	'שלום עולם مرحبا',
	'‮evil.mov',
	'../../etc/passwd',
	'CON',
	'name/with/slashes',
	'tab\there',
	'zero​width',
	'%00%2e%2e',
	"'; DROP TABLE timelines; --",
	'1e309',
	'-1',
	'NaN'
];

/** Keys a person presses, on their own and with the platform's modifier. */
export const KEYS = ['Escape', 'Tab', 'Shift+Tab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Shift+ArrowRight', 'Delete', 'Backspace', 'Enter', ' ', 'Home', 'End', 'PageUp', 'Control+z', 'Control+Shift+z', 'Meta+z'];

/** The monkey's actions and how often each is tried. `timeline` ones only on a timeline's page; `touch` ones only on a
 *  phone. Weights are relative. */
export const ACTIONS = [
	{ kind: 'click', weight: 30 },
	{ kind: 'longpress', weight: 4 },
	{ kind: 'drag', weight: 6 },
	{ kind: 'type', weight: 8 },
	{ kind: 'key', weight: 12 },
	{ kind: 'scroll', weight: 5 },
	{ kind: 'resize', weight: 2, desktop: true },
	{ kind: 'rotate', weight: 2, touch: true },
	{ kind: 'back', weight: 2 },
	{ kind: 'forward', weight: 1 },
	{ kind: 'reload', weight: 2 },
	{ kind: 'goto', weight: 4 },
	{ kind: 'twotabs', weight: 1 },
	{ kind: 'burst', weight: 6, timeline: true },
	{ kind: 'checkundo', weight: 1.5, saved: true },
	{ kind: 'checkreload', weight: 1.5, saved: true }
];

/** The action for this step: drawn by weight among those this page and this device allow. */
export function chooseAction(r, { touch = false, timeline = false, saved = false } = {}) {
	const open = ACTIONS.filter((a) => (!a.touch || touch) && (!a.desktop || !touch) && (!a.timeline || timeline) && (!a.saved || saved));
	let x = r.next() * open.reduce((s, a) => s + a.weight, 0);
	for (const a of open) if ((x -= a.weight) < 0) return a.kind;
	return open.at(-1).kind;
}

/** Never touched by the monkey: they sign out, reach outside the copies, or end the run's subject. A timeline's own
 *  Remove (a clip, a sound, an overlay) is fair game: it is undone like any change. */
export const DANGER = /sign out|reset all|forget|immich|choose file|import from files|upload|choose a folder|delete this timeline|delete the timeline|delete (it|this|the photo|the file)|remove (?!the (clip|sound|overlay|\d+ chosen))|move to|trash|download/i;

/** Jobs that keep the server's GPU or ffmpeg busy for a while: tried, but a few times a seed at most. */
export const HEAVY = /^(render|export|develop|steady|measure again|make the proxy|new timeline|grade this frame)\b/i;

/** `total` seconds of monkey shared between `seeds`, none under a minute. */
export function share(total, seeds) {
	const each = Math.max(60, Math.floor(total / Math.max(1, seeds.length)));
	return seeds.map((seed) => ({ seed, seconds: each }));
}

/** A target as written into a failure file: found again by what it is and its place among its kind, not by where it
 *  was drawn, so a replay finds it when the page has moved a little. */
export const targetKey = (t) => `${t.tag}|${t.role ?? ''}|${t.name}`;
/** The `nth` target of `want`'s kind in `targets`, or null. */
export function findTarget(targets, want) {
	const same = targets.filter((t) => targetKey(t) === targetKey(want));
	return same[want.nth] ?? same[0] ?? null;
}

/** A saved state compared: what the server keeps, without the time it was kept. */
export function normalise(state) {
	if (state === null || typeof state !== 'object') return state;
	if (Array.isArray(state)) return state.map(normalise);
	const out = {};
	for (const k of Object.keys(state).sort()) if (!['updated', 'updated_at', 'modified', 'head', 'saved_at'].includes(k)) out[k] = normalise(state[k]);
	return out;
}
export const same = (a, b) => JSON.stringify(normalise(a)) === JSON.stringify(normalise(b));

/** Requests the app makes and expects a 4xx from: a thumbnail not made yet, a session asked for while signed out, a
 *  page asked for an id that isn't there (the error pages), a timeline's export with nothing in it. */
export function expected4xx(method, path, status, { errorPage = false } = {}) {
	if (errorPage) return true;
	if (status === 401 && /^\/api\/(session|capabilities|immich)/.test(path)) return true;
	if (status === 404 && /\/(thumb|thumbnail|poster|still|preview|peaks|proxy|steady|masks?)(\/|$|\?)/.test(path)) return true;
	if (status === 404 && /^\/api\/(intake|push|devices\/footage|immich|picks|luts|proofs|stocks|models)/.test(path)) return true;
	if (status === 409 || status === 412) return true; // a save meeting another's: merged or forked, said on the page
	if (status === 422 && method !== 'GET') return true; // a value refused with a sentence the page shows
	return false;
}

/** Memory said to climb without bound: over ten minutes or more, through the later half it never comes down, and it
 *  ends well above (by half again and 512 MB) where the second quarter settled (the first is the caches filling).
 *  `samples` are `[ms, bytes]`, in order. */
export function climbing(samples) {
	if (samples.length < 12 || samples.at(-1)[0] - samples[0][0] < 10 * 60000) return null;
	const q = Math.floor(samples.length / 4);
	const early = samples.slice(q, 2 * q).map((s) => s[1]).sort((a, b) => a - b)[Math.floor(q / 2)];
	const late = samples.slice(-q).map((s) => s[1]);
	const end = late.at(-1);
	const second = samples.slice(Math.floor(samples.length / 2)).map((s) => s[1]);
	let falls = 0;
	for (let i = 1; i < second.length; i++) if (second[i] < second[i - 1] * 0.97) falls++;
	if (end > early * 1.5 && end - early > 512 * 2 ** 20 && falls === 0) return { early, end };
	return null;
}

/** A failure file: what broke, the seed and device it broke on, and the steps that led there. */
export function failure({ seed, device, breach, steps, base }) {
	return { version: 1, seed, device, breach, start: steps[0]?.url ?? '/', steps: steps.map((s) => ({ ...s, url: s.url?.replace(base, '') })) };
}
export function readFailure(json) {
	const f = typeof json === 'string' ? JSON.parse(json) : json;
	if (f.version !== 1 || !Array.isArray(f.steps) || !f.device) throw new Error('not a crawl failure file (version 1)');
	return f;
}
/** The same breach seen again: its kind, and the first line of what it said with the numbers taken out. */
export const breachKey = (b) => `${b.kind}: ${String(b.detail).split('\n')[0].replace(/\?\S*/g, '?…').replace(/[0-9a-f]{16,}/g, '#').replace(/\d+/g, 'N').slice(0, 160)}`;
