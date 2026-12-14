// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A timeline's storyline (src/lib/modules/video/storyline.ts), edited as the phone edits it (`Cut/Project.swift`), under
// Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { add, duration, locate, move, removeAt, split, starts, trim } from '../src/lib/modules/video/storyline.ts';

const empty = { id: 'p1', name: 'T', width: 1920, height: 1080, fps_num: 30, fps_den: 1, items: [], updated: 0 };
const two = add(add(empty, 'a', 2), 'b', 1);

test('clips are added whole, in order, and the storyline is their lengths', () => {
	assert.deepEqual(two.items, [{ key: 'a', in_s: 0, out_s: 2 }, { key: 'b', in_s: 0, out_s: 1 }]);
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
	assert.deepEqual(t.items.slice(0, 2), [{ key: 'a', in_s: 0, out_s: 0.5 }, { key: 'a', in_s: 0.5, out_s: 2 }]);
	assert.equal(duration(t), 3);
	assert.equal(split(two, 2.01), null);
	assert.equal(split(two, 0.01), null);
});
