// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The diagnostic log's batching (src/lib/debuglog.ts; docs/ARCHITECTURE.md, "The diagnostic log"): entries sent
// together every two seconds, in bodies the server takes, the same thing said over and over kept as one; and an
// object's actions recorded without changing what they do. Under Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Batcher, recordActions } from '../src/lib/debuglog.ts';

/** A batcher whose timer is the test's, and what it sent. */
function batcher(more = {}) {
	const sent = [];
	const timers = [];
	const b = new Batcher({ session: 's-1', ua: 'Probe/1', send: (body, last) => sent.push({ ...JSON.parse(body), last, bytes: body.length }), clock: () => 5000, later: (f, ms) => timers.push({ f, ms }), ...more });
	return { b, sent, timers, tick: () => timers.shift().f() };
}
const entry = (what, t = 0) => ({ t, wall: 1000 + t, kind: 'touch', what });

test('entries wait two seconds and go together, with the session, the browser and the clock', () => {
	const { b, sent, timers, tick } = batcher();
	b.push(entry('down', 1));
	b.push(entry('up', 2));
	assert.equal(sent.length, 0, 'nothing is sent at once');
	assert.deepEqual(timers.map((t) => t.ms), [2000], 'one timer, however many entries');
	tick();
	assert.equal(sent.length, 1);
	assert.deepEqual({ ...sent[0], bytes: 0 }, { session: 's-1', ua: 'Probe/1', sent: 5000, entries: [entry('down', 1), entry('up', 2)], last: false, bytes: 0 });
	// Nothing waiting: nothing sent, and no timer until the next entry.
	b.flush();
	assert.equal(sent.length, 1);
	assert.equal(timers.length, 0);
	b.push(entry('again', 3));
	assert.equal(timers.length, 1);
});

test('as the page is left, what waits is sent at once, marked so', () => {
	const { b, sent } = batcher();
	b.push(entry('down'));
	b.flush(true);
	assert.equal(sent.length, 1);
	assert.equal(sent[0].last, true);
});

test('the same thing said over and over is one entry, the last, counted', () => {
	const { b, sent } = batcher();
	b.push(entry('scrub(1)', 1), 'scrub');
	b.push(entry('scrub(2)', 2), 'scrub');
	b.push(entry('scrub(3)', 3), 'scrub');
	b.push(entry('toggle()', 4));
	b.push(entry('scrub(4)', 5), 'scrub');
	b.flush();
	assert.deepEqual(
		sent[0].entries.map((e) => [e.what, e.n]),
		[['scrub(3)', 3], ['toggle()', undefined], ['scrub(4)', undefined]]
	);
	// Across a batch, a new entry: the one sent is not changed.
	b.push(entry('scrub(5)', 6), 'scrub');
	b.flush();
	assert.deepEqual(sent[1].entries.map((e) => e.what), ['scrub(5)']);
});

test('a batch is cut into bodies the server takes, and too many waiting lets the oldest go', () => {
	const { b, sent } = batcher({ cap: 1000 });
	for (let i = 0; i < 10; i++) b.push(entry('x'.repeat(200), i));
	b.flush();
	assert.ok(sent.length >= 3, `${sent.length} bodies`);
	assert.ok(sent.every((s) => s.bytes <= 1000));
	assert.deepEqual(sent.flatMap((s) => s.entries.map((e) => e.t)), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], 'every entry once, in order');
	// One entry larger than a body goes alone rather than never.
	const big = batcher({ cap: 300 });
	big.b.push(entry('y'.repeat(500)));
	big.b.flush();
	assert.equal(big.sent.length, 1);

	const few = batcher({ most: 3 });
	for (let i = 0; i < 5; i++) few.b.push(entry('e', i));
	few.b.flush();
	assert.deepEqual(few.sent[0].entries.map((e) => e.t), [2, 3, 4]);
	assert.equal(few.sent[0].dropped, 2);
});

test("an object's actions are recorded without changing what they do", () => {
	class Thing {
		n = 1;
		add(by) {
			this.n += by;
			return this.n;
		}
		twice() {
			return this.add(this.n);
		}
		get double() {
			return this.n * 2;
		}
	}
	const thing = recordActions(new Thing(), 'action', ['twice']);
	assert.equal(thing.add(2), 3);
	assert.equal(thing.twice(), 6, 'a method left out works as it did, and calls the others');
	assert.equal(thing.double, 12);
});
