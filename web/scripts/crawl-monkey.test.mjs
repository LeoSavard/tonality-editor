// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The crawler's monkey (crawl-monkey.mjs) under Node's own test runner: `npm test`. A seed must give the same run
// twice, or a failure can't be played again.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as monkey from './crawl-monkey.mjs';

test('a seed draws the same numbers every time, and another seed others', () => {
	const draw = (s) => Array.from({ length: 20 }, monkey.rng(s).next);
	assert.deepEqual(draw(7), draw(7));
	assert.notDeepEqual(draw(7), draw(8));
	for (const x of draw(3)) assert.ok(x >= 0 && x < 1);
});

test('actions are drawn only where they can be done', () => {
	const r = monkey.rng(1);
	const desktop = new Set(Array.from({ length: 3000 }, () => monkey.chooseAction(r, {})));
	assert.ok(!desktop.has('burst') && !desktop.has('rotate') && !desktop.has('checkundo'), [...desktop].join());
	assert.ok(desktop.has('click') && desktop.has('resize'));
	const timeline = new Set(Array.from({ length: 3000 }, () => monkey.chooseAction(r, { touch: true, timeline: true, saved: true })));
	assert.ok(timeline.has('burst') && timeline.has('rotate') && timeline.has('checkundo') && !timeline.has('resize'));
});

test('the monkey keeps off what loses work or leaves the copies, not off a timeline’s own Remove', () => {
	for (const n of ['Sign out', 'Delete this timeline', 'Remove Crawl phone', 'Send to Immich', 'Import from Files', 'Download'])
		assert.ok(monkey.DANGER.test(n), n);
	for (const n of ['Remove the clip', 'Remove the sound', 'Remove the 2 chosen', 'Undo', 'Cut the clip at the playhead', 'History']) assert.ok(!monkey.DANGER.test(n), n);
	assert.ok(monkey.HEAVY.test('Render') && monkey.HEAVY.test('Export') && !monkey.HEAVY.test('Exports'));
});

test('a target is found again by its kind and place, the first of its kind when there are fewer', () => {
	const t = (name, nth, i) => ({ tag: 'button', role: null, name, nth, i });
	const now = [t('Undo', 0, 0), t('Play', 0, 1), t('Play', 1, 2)];
	assert.equal(monkey.findTarget(now, t('Play', 1)).i, 2);
	assert.equal(monkey.findTarget(now, t('Play', 5)).i, 1);
	assert.equal(monkey.findTarget(now, t('Export', 0)), null);
});

test('saved states compare without the time they were kept, keys in any order', () => {
	assert.ok(monkey.same({ a: 1, items: [{ x: 1, y: 2 }], updated: 5 }, { items: [{ y: 2, x: 1 }], a: 1, updated: 9 }));
	assert.ok(!monkey.same({ items: [1, 2] }, { items: [2, 1] }));
});

test('4xx the app expects pass, others are breaches', () => {
	assert.ok(monkey.expected4xx('GET', '/api/assets/abc/thumb', 404));
	assert.ok(monkey.expected4xx('GET', '/api/whatever', 404, { errorPage: true }));
	assert.ok(monkey.expected4xx('PUT', '/api/video/timelines/x', 422));
	assert.ok(!monkey.expected4xx('GET', '/api/video/clips/abc/poster?at=3', 422));
	assert.ok(!monkey.expected4xx('GET', '/api/video/timelines', 400));
});

test('memory climbing is a long, steady rise, not a cache filling or a run too short to say', () => {
	const min = 60000;
	const MB = 2 ** 20;
	const rise = Array.from({ length: 40 }, (_, i) => [i * min, (800 + i * 40) * MB]);
	assert.ok(monkey.climbing(rise));
	assert.equal(monkey.climbing(rise.slice(0, 9)), null, 'nine minutes say nothing');
	const sawtooth = rise.map(([t, b], i) => [t, i % 5 === 4 ? 800 * MB : b]);
	assert.equal(monkey.climbing(sawtooth), null, 'it comes down');
	const filled = Array.from({ length: 40 }, (_, i) => [i * min, (i < 8 ? 800 + i * 150 : 2000) * MB]);
	assert.equal(monkey.climbing(filled), null, 'a cache filled, then flat');
});

test('a failure file holds what a replay needs, and the same breach is one key whatever its numbers', () => {
	const base = 'http://127.0.0.1:1';
	const f = monkey.failure({ seed: 4, device: 'phone', breach: { kind: 'HTTP 500', detail: 'GET /api/x' }, steps: [{ action: 'click', url: `${base}/videos`, target: { tag: 'a', role: null, name: 'x', nth: 0 } }], base });
	const back = monkey.readFailure(JSON.stringify(f));
	assert.equal(back.steps[0].url, '/videos');
	assert.throws(() => monkey.readFailure('{"steps":[]}'));
	const a = monkey.breachKey({ kind: 'HTTP 422', detail: 'GET /api/video/clips/b227f2b68e0649181caccf2ca2e5cb9ece69606a/poster?v=4odjel.2&at=3.000' });
	const b = monkey.breachKey({ kind: 'HTTP 422', detail: 'GET /api/video/clips/0027f2b68e0649181caccf2ca2e5cb9ece69606a/poster?v=zz&at=1.5' });
	assert.equal(a, b);
	assert.deepEqual(
		monkey.share(600, [1, 2, 3]).map((s) => s.seconds),
		[200, 200, 200]
	);
});
