// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A timeline's storyline (src/lib/modules/video/storyline.ts), edited as the phone edits it (`Cut/Project.swift`), under
// Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { add, ancestry, dropIndex, duration, faded, length, locate, storyline, move, removeAt, split, starts, trim, withIds } from '../src/lib/modules/video/storyline.ts';

const empty = { id: 'p1', name: 'T', width: 1920, height: 1080, fps_num: 30, fps_den: 1, items: [], updated: 0 };
const two = add(add(empty, 'a', 2), 'b', 1);
/** Items less their ids, which are random. */
const cuts = (t) => t.items.map(({ id, ...rest }) => rest);

test('clips are added whole, in order, and the storyline is their lengths', () => {
	assert.deepEqual(cuts(two), [{ key: 'a', in_s: 0, out_s: 2 }, { key: 'b', in_s: 0, out_s: 1 }]);
	assert.deepEqual(starts(two), [0, 2]);
	assert.equal(duration(two), 3);
	assert.equal(add(two, 'c', 1, 0).items[0].key, 'c');
	assert.equal(empty.items.length, 0, 'the timeline given is left as it was');
});

test('a time on the storyline is an item and how far into it', () => {
	assert.deepEqual(locate(two, 0.5), { index: 0, offset: 0.5 });
	assert.deepEqual(locate(two, 2.25), { index: 1, offset: 0.25 });
	assert.deepEqual(locate(two, 9), { index: 1, offset: 1 });
	assert.equal(locate(empty, 0), null);
});

test('items move and go', () => {
	assert.deepEqual(move(two, 1, 0).items.map((i) => i.key), ['b', 'a']);
	assert.deepEqual(move(two, 0, 9).items.map((i) => i.key), ['b', 'a']);
	assert.deepEqual(removeAt(two, 0).items.map((i) => i.key), ['b']);
	assert.equal(removeAt(two, 5), two);
});

test('a cut stays in its clip and a frame long at least', () => {
	const t = trim(two, 0, { in_s: 0.5, out_s: 1.5 }, 2);
	assert.deepEqual([t.items[0].in_s, t.items[0].out_s], [0.5, 1.5]);
	const past = trim(two, 0, { out_s: 9 }, 2);
	assert.equal(past.items[0].out_s, 2);
	const crossed = trim(t, 0, { in_s: 1.6 }, 2);
	assert.ok(Math.abs(crossed.items[0].in_s - (1.5 - 1 / 30)) < 1e-9);
});

test('an item splits at the playhead, not within a frame of a cut', () => {
	const t = split(two, 0.5);
	assert.deepEqual(cuts(t).slice(0, 2), [{ key: 'a', in_s: 0, out_s: 0.5 }, { key: 'a', in_s: 0.5, out_s: 2 }]);
	assert.equal(duration(t), 3);
	assert.equal(split(two, 2.01), null);
	assert.equal(split(two, 0.01), null);
});

test('each item has its own id, kept through its edits; the second half of a cut is a new item', () => {
	const [a, b] = two.items.map((i) => i.id);
	assert.match(a, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
	assert.notEqual(a, b);
	assert.deepEqual(move(two, 1, 0).items.map((i) => i.id), [b, a]);
	assert.equal(trim(two, 0, { in_s: 0.5 }, 2).items[0].id, a);
	const halves = split(two, 0.5).items.map((i) => i.id);
	assert.equal(halves[0], a);
	assert.ok(halves[1] && halves[1] !== a && halves[1] !== b);
	assert.equal(halves[2], b);
	const old = { ...empty, items: [{ key: 'a', in_s: 0, out_s: 1 }, { id: 'kept', key: 'b', in_s: 0, out_s: 1 }], audio: [{ key: 'a', in_s: 0, out_s: 1, at_s: 0 }] };
	const given = withIds(old);
	assert.ok(given.items[0].id && given.audio[0].id);
	assert.equal(given.items[1].id, 'kept');
	assert.equal(withIds(given), given, 'where all have one, the timeline itself');
});

test('a clip at twice its speed is half as long, and splits at its own time (the phone’s SpeedFadeTests)', () => {
	const fast = { ...two, items: [{ ...two.items[0], speed: 2 }, two.items[1]] };
	assert.equal(length(fast.items[0]), 1);
	assert.deepEqual(starts(fast), [0, 1]);
	assert.equal(duration(fast), 2);
	// Half a second into the timeline is a second into the clip.
	const cut = split(fast, 0.5);
	assert.equal(cut.items[0].out_s, 1);
	assert.equal(cut.items[1].in_s, 1);
	assert.equal(cut.items[1].speed, 2);
});

test('a fade is linear in time, both scaled down where they would overlap', () => {
	assert.equal(faded(0, 4, 1, 0), 0);
	assert.equal(faded(0.5, 4, 1, 0), 0.5);
	assert.equal(faded(2, 4, 1, 1), 1);
	assert.equal(faded(3.5, 4, 0, 1), 0.5);
	// 3 s of fades on a 2 s clip: each scaled by 2/3.
	assert.ok(Math.abs(faded(0.5, 2, 1.5, 1.5) - 0.5) < 1e-9);
	assert.equal(faded(1, 2), 1, 'no fade: whole');
});

test('the timeline runs to its last frame, whatever holds it (the owner, 2026-12-17)', () => {
	// A 2 s storyline and a picture over it from 2.5 to 3.5 s: 3.5 s long, the picture after the storyline's end.
	const t = { ...add(empty, 'a', 2), overlays: [{ kind: 'picture', key: 'p', in_s: 0, out_s: 1, at_s: 2.5, lane: -1 }] };
	assert.equal(storyline(t), 2);
	assert.equal(duration(t), 3.5);
	// A sound going on past it too, at its speed.
	assert.equal(duration({ ...t, audio: [{ key: 's', in_s: 0, out_s: 4, at_s: 1, speed: 2 }] }), 3.5);
	assert.equal(duration({ ...t, audio: [{ key: 's', in_s: 0, out_s: 6, at_s: 1, speed: 2 }] }), 4);
	// A picture in the storyline keeps speed 1 whatever it says.
	assert.equal(length({ kind: 'picture', key: 'p', in_s: 0, out_s: 3, speed: 2 }), 3);
});

test('a lane clip at its speed is as long as its cut at that speed; a picture or a title stays at 1', () => {
	const t = { ...add(empty, 'a', 2), overlays: [{ kind: 'video', key: 'v', in_s: 0, out_s: 4, at_s: 1, lane: 0, speed: 2 }] };
	assert.equal(duration(t), 3);
	assert.equal(duration({ ...t, overlays: [{ kind: 'picture', key: 'p', in_s: 0, out_s: 4, at_s: 1, lane: 0, speed: 2 }] }), 5);
});

test('a row dragged lands among the others by their middles', () => {
	const mids = [10, 30, 50, 70];
	assert.equal(dropIndex(mids, 0, 5), 0, 'above them all: first');
	assert.equal(dropIndex(mids, 0, 35), 1, 'past the second’s middle: after it');
	assert.equal(dropIndex(mids, 0, 99), 3, 'below them all: last');
	assert.equal(dropIndex(mids, 3, 20), 1, 'up, past the first’s middle');
	assert.equal(dropIndex(mids, 2, 50), 2, 'let go where it was: stays');
	assert.deepEqual(move(add(two, 'c', 1), 0, dropIndex([10, 30, 50], 0, 60)).items.map((i) => i.key), ['b', 'c', 'a']);
});

test('Undo after a reload steps back along the current version’s parents', () => {
	const nodes = [{ id: 'a' }, { id: 'b', parent: 'a' }, { id: 'c', parent: 'b' }, { id: 'x', parent: 'a' }, { id: 'm', parent: 'c', merged: 'x' }];
	assert.deepEqual(ancestry(nodes, 'm'), ['c', 'b', 'a'], 'a merge goes back by the side it was saved from');
	assert.deepEqual(ancestry(nodes, 'a'), [], 'the first version has nothing before it');
	assert.deepEqual(ancestry(nodes, 'm', 2), ['c', 'b']);
	assert.deepEqual(ancestry(nodes, 'gone'), []);
});
