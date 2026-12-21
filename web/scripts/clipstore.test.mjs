// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's clip store (src/lib/modules/video/cut/clipplan.ts, clipstore.ts): the order the previews are fetched
// in for a playhead, the pieces and which comes next, what is let go for room, and the store itself against a
// server of its own: every piece fetched once, a clip put together as it was, a clip made again fetched again.
// Under Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { budget, evict, next, order, pieces, share, version, whole } from '../src/lib/modules/video/cut/clipplan.ts';
import { ClipStore, memoryShelf } from '../src/lib/modules/video/cut/clipstore.ts';

const uses = [
	{ key: 'a', start: 0, end: 4, inS: 0, outS: 4, length: 8 },
	{ key: 'b', start: 4, end: 10, inS: 2, outS: 8, length: 12 },
	{ key: 'c', start: 10, end: 12 },
	{ key: 'd', start: 12, end: 20 },
	// A lane over the second clip, and the first clip used again at the end.
	{ key: 'e', start: 5, end: 7 },
	{ key: 'a', start: 20, end: 22 }
];
const keys = (at) => order(uses, at).map((w) => w.key);

test('the clip under the playhead is fetched first, then those after it, then those before', () => {
	assert.deepEqual(keys(0), ['a', 'b', 'e', 'c', 'd']);
	// In the second clip, under its lane: both, then on to the end (the first clip is used again there), nothing before.
	assert.deepEqual(keys(6), ['b', 'e', 'c', 'd', 'a']);
	// Skipped ahead: what is after the playhead comes before what was passed, the nearest of those first.
	assert.deepEqual(keys(11), ['c', 'd', 'a', 'b', 'e']);
	assert.deepEqual(keys(13), ['d', 'a', 'c', 'b', 'e']);
	// Past the end: back from there.
	assert.deepEqual(keys(30), ['a', 'd', 'c', 'b', 'e']);
	assert.deepEqual(order([], 3), []);
});

test("a clip under the playhead is fetched from the playhead's place in it forward", () => {
	// 7 s is half way through the second clip's cut (2 to 8 s of 12): 5 s of 12.
	const [first, second] = order(uses, 7);
	assert.equal(first.key, 'b');
	assert.ok(Math.abs(first.from - 5 / 12) < 1e-9);
	assert.equal(second.from, 0, 'a clip not under the playhead from its start');
	assert.equal(order(uses, 11)[0].from, 0, 'one whose length is not known from its start');
});

test('a file is fetched in pieces, the last one short', () => {
	assert.deepEqual(pieces(10, 4), [
		{ first: 0, last: 3 },
		{ first: 4, last: 7 },
		{ first: 8, last: 9 }
	]);
	assert.deepEqual(pieces(8, 4).at(-1), { first: 4, last: 7 });
	assert.deepEqual(pieces(0, 4), []);
});

test("the next piece is the playhead's, then forward, then round to the ones before", () => {
	const none = new Set();
	assert.equal(next([false, false, false, false], none, 0), 0);
	assert.equal(next([false, false, false, false], none, 0.6), 2);
	assert.equal(next([false, false, true, true], none, 0.6), 0, 'round to the start');
	assert.equal(next([false, false, false, false], new Set([2]), 0.6), 3, 'not one being fetched');
	assert.equal(next([true, true, true, true], none, 0.3), null);
	assert.equal(next([false], none, 1), 0);
	assert.equal(next([], none, 0), null);
});

test('how much of a clip is on the device', () => {
	assert.equal(share([true, false, false], 10, 4), 0.4);
	assert.equal(share([false, false, true], 10, 4), 0.2);
	assert.equal(share([true, true, true], 10, 4), 1);
	assert.equal(share([], 0, 4), 0);
});

test('a preview has a version, and a ranged answer says the whole size', () => {
	assert.equal(version('"1a-2b"', 'Mon', 9), '"1a-2b"/9');
	assert.equal(version(null, 'Mon', 9), 'Mon/9');
	assert.notEqual(version(null, null, 9), version(null, null, 10));
	assert.equal(whole('bytes 0-0/1234'), 1234);
	assert.equal(whole('bytes 0-0/*'), null);
	assert.equal(whole(null), null);
});

test('the room is 2 GB at most, less where the device has less', () => {
	const GB = 1024 ** 3;
	assert.equal(budget(2 * GB, 0), 2 * GB);
	assert.equal(budget(2 * GB, 0, 100 * GB, 10 * GB), 2 * GB);
	assert.equal(budget(2 * GB, 0.5 * GB, 3 * GB, 2 * GB), 0.5 * GB + 0.8 * GB);
	assert.equal(budget(2 * GB, 0, GB, GB), 0);
});

test('for room, the clips wanted longest ago are let go, never one the timeline uses', () => {
	const held = [
		{ key: 'old', bytes: 40, used: 1 },
		{ key: 'mine', bytes: 40, used: 2 },
		{ key: 'newer', bytes: 40, used: 3 }
	];
	const keep = new Set(['mine']);
	assert.deepEqual(evict(held, 200, 50, keep), []);
	assert.deepEqual(evict(held, 150, 50, keep), ['old']);
	assert.deepEqual(evict(held, 100, 50, keep), ['old', 'newer']);
	assert.deepEqual(evict(held, 10, 50, keep), ['old', 'newer'], 'what is left is the timeline’s own');
});

// ---------- the store, against a server of its own

/** A server of previews: each a run of bytes that says where it is, answered in ranges with an `ETag`. */
function server(films) {
	const asked = [];
	const film = (key) => films[key];
	const fetch = async (url, init) => {
		const key = String(url).split('/').at(-1);
		const f = film(key);
		const range = init?.headers?.range;
		asked.push(`${key} ${range}`);
		if (server.down) throw new TypeError('offline');
		if (!f) return new Response('', { status: 404 });
		const [, a, b] = range.match(/bytes=(\d+)-(\d+)/);
		const last = Math.min(Number(b), f.bytes.length - 1);
		return new Response(f.bytes.slice(Number(a), last + 1), { status: 206, headers: { 'content-type': 'video/mp4', 'content-range': `bytes ${a}-${last}/${f.bytes.length}`, etag: f.tag } });
	};
	return { fetch, asked };
}
const bytes = (n, seed) => Uint8Array.from({ length: n }, (_, i) => (i * 7 + seed) % 251);
const settled = async (check, what) => {
	for (let i = 0; i < 400; i++) {
		if (await check()) return;
		await new Promise((r) => setTimeout(r, 5));
	}
	assert.fail(`never: ${what}`);
};
/** The films handed out, read back through their `blob:` addresses. */
async function read(url) {
	return new Uint8Array(await (await fetch(url)).arrayBuffer());
}

test('the store fetches each clip once, in the order wanted, and hands a whole one out as it was', async () => {
	server.down = false;
	const films = { a: { bytes: bytes(1000, 1), tag: '"a1"' }, b: { bytes: bytes(2500, 2), tag: '"b1"' }, c: { bytes: bytes(300, 3), tag: '"c1"' } };
	const { fetch, asked } = server(films);
	const shelf = memoryShelf();
	const state = {};
	const store = new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch, piece: 1000, lanes: 1, onchange: (key, part, film) => (state[key] = { part, film }) });
	const timeline = [
		{ key: 'a', start: 0, end: 4 },
		{ key: 'b', start: 4, end: 8, inS: 0, outS: 4, length: 4 },
		{ key: 'c', start: 8, end: 9 }
	];
	// The playhead three quarters through the second clip: its last piece, then round, then the third, then the first.
	store.want(timeline, 7, ['b']);
	await settled(() => ['a', 'b', 'c'].every((k) => state[k]?.part === 1) && state.b.film, 'all three whole');
	assert.deepEqual(asked, ['b bytes=0-0', 'b bytes=2000-2499', 'b bytes=0-999', 'b bytes=1000-1999', 'c bytes=0-0', 'c bytes=0-299', 'a bytes=0-0', 'a bytes=0-999']);
	assert.equal(store.fetched, 3800, 'every byte once');
	assert.deepEqual(await read(state.b.film), films.b.bytes, 'put together in the file’s order');
	assert.equal(state.a.film, undefined, 'a clip not to be played has no address yet');
	assert.deepEqual((await shelf.names()).sort(), ['a/meta', 'a/whole', 'b/meta', 'b/whole', 'c/meta', 'c/whole'], 'each whole clip is kept as one file, its pieces dropped');
	// The playhead goes back: nothing is fetched again, and the first clip gets its address.
	const before = asked.length;
	store.want(timeline, 1, ['a']);
	await settled(() => state.a.film, 'the first clip handed out');
	assert.equal(asked.length, before);
	assert.deepEqual(await read(state.a.film), films.a.bytes);
	const film = state.b.film;
	store.close();
	assert.equal(state.b.film, undefined, 'the addresses are taken back when the page is left');
	await assert.rejects(globalThis.fetch(film));

	// The next visit: what is kept is found, and only each clip's version is asked.
	const again = server(films);
	const state2 = {};
	const store2 = new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch: again.fetch, piece: 500, lanes: 1, onchange: (key, part, film) => (state2[key] = { part, film }) });
	assert.deepEqual(await store2.all(), { a: 1, b: 1, c: 1 });
	store2.want(timeline, 0, ['a']);
	await settled(() => state2.a?.film && again.asked.length === 3, 'handed out from the shelf');
	assert.deepEqual(again.asked, ['a bytes=0-0', 'b bytes=0-0', 'c bytes=0-0']);
	assert.equal(store2.fetched, 0);

	// The second clip is made again: its version changes, and it alone is fetched again, whole.
	films.b = { bytes: bytes(1200, 9), tag: '"b2"' };
	store2.close();
	const third = server(films);
	const state3 = {};
	const store3 = new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch: third.fetch, piece: 1000, lanes: 1, onchange: (key, part, film) => (state3[key] = { part, film }) });
	store3.want(timeline, 5, ['b']);
	await settled(() => state3.b?.part === 1 && state3.b.film && third.asked.length === 5, 'the new one whole');
	assert.deepEqual(third.asked, ['b bytes=0-0', 'b bytes=0-999', 'b bytes=1000-1199', 'c bytes=0-0', 'a bytes=0-0']);
	assert.deepEqual(await read(state3.b.film), films.b.bytes);
	store3.close();
});

test('with the server out of reach, what is kept plays, and the rest is asked for again later', async () => {
	server.down = false;
	const films = { a: { bytes: bytes(900, 4), tag: '"a"' }, b: { bytes: bytes(900, 5), tag: '"b"' } };
	const { fetch, asked } = server(films);
	const shelf = memoryShelf();
	const timeline = [
		{ key: 'a', start: 0, end: 4 },
		{ key: 'b', start: 4, end: 8 }
	];
	const first = new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch, piece: 400, lanes: 2 });
	first.want([timeline[0]], 0);
	await settled(async () => (await first.all()).a === 1, 'the first clip kept');
	first.close();

	server.down = true;
	const state = {};
	const store = new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch, piece: 400, lanes: 2, retry: 10, onchange: (key, part, film) => (state[key] = { part, film }) });
	store.want(timeline, 0, ['a']);
	await settled(() => state.a?.film, 'the kept clip handed out offline');
	assert.deepEqual(await read(state.a.film), films.a.bytes);
	assert.equal(state.b, undefined);
	server.down = false;
	await settled(() => state.b?.part === 1, 'the other fetched once the server answers');
	assert.equal(asked.filter((a) => a.startsWith('a bytes=') && !a.endsWith('=0-0')).length, 3, 'the kept clip’s pieces were fetched once');
	store.close();
});

test('held, the store asks for nothing new; and past its room it lets go what the timeline does not use', async () => {
	server.down = false;
	const films = { old: { bytes: bytes(600, 1), tag: '"o"' }, a: { bytes: bytes(600, 2), tag: '"a"' }, b: { bytes: bytes(600, 3), tag: '"b"' } };
	const { fetch, asked } = server(films);
	const shelf = memoryShelf();
	let clock = 0;
	const make = (state) => new ClipStore({ url: (k) => `/films/${k}`, shelf, fetch, piece: 200, lanes: 1, most: 1300, now: () => ++clock, onchange: (key, part) => (state[key] = part) });
	const earlier = make({});
	earlier.want([{ key: 'old', start: 0, end: 1 }], 0);
	await settled(async () => (await earlier.all()).old === 1, 'another timeline’s clip kept');
	earlier.close();

	const state = {};
	const store = make(state);
	store.hold(true);
	const before = asked.length;
	store.want(
		[
			{ key: 'a', start: 0, end: 1 },
			{ key: 'b', start: 1, end: 2 }
		],
		0
	);
	await new Promise((r) => setTimeout(r, 30));
	assert.equal(asked.length, before, 'nothing asked while held');
	store.hold(false);
	await settled(() => state.a === 1 && state.b === 1, 'both kept');
	assert.equal(state.old, 0, 'the other timeline’s clip was let go for the second');
	assert.deepEqual(Object.keys(await store.all()).sort(), ['a', 'b']);
	assert.ok(!(await shelf.names()).some((n) => n.startsWith('old/')));
	store.close();
});
