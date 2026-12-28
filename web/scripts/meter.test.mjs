// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's level meter and Level slider in numbers (src/lib/modules/video/cut/meter.ts, gain.ts), under Node's
// own test runner: `npm test`. dB and back, a stretch's peak, the bar's place, the held peak (held, then falling, and
// taken over by a louder one), the clip mark; the slider's Off, its words and its upright figure, a clip's gain, and
// several clips moved together.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { CLIP, Channel, FALL_DB_S, FLOOR, HOLD_MS, dbWords, fromDb, peakOf, share, toDb } from '../src/lib/modules/video/cut/meter.ts';
import { LEVEL_DB, OFF, gainOf, levelFigure, levelOf, levelWords, moved, sliderOf } from '../src/lib/modules/video/cut/gain.ts';

const near = (a, b, eps = 1e-6) => assert.ok(Math.abs(a - b) <= eps, `${a} ≈ ${b}`);

test('dB below full scale, and back', () => {
	near(toDb(1), 0);
	near(toDb(0.5), -6.0206, 1e-4);
	near(toDb(-0.1), -20);
	assert.equal(toDb(0), -Infinity);
	near(fromDb(-6.0206), 0.5, 1e-4);
	near(fromDb(12), 3.98107, 1e-4);
	assert.equal(fromDb(-Infinity), 0);
	for (const a of [0.001, 0.3, 0.99, 2]) near(fromDb(toDb(a)), a, 1e-9);
});

test("a stretch's peak is its largest sample, either side of zero", () => {
	assert.equal(peakOf([]), 0);
	assert.equal(peakOf(new Float32Array([0.1, -0.7, 0.4])), Math.fround(0.7));
	assert.equal(peakOf([0, 0, 0]), 0);
});

test("a level's place up its bar, and in words", () => {
	assert.equal(share(0), 1);
	assert.equal(share(3), 1, 'over full scale: the top');
	assert.equal(share(FLOOR), 0);
	assert.equal(share(-Infinity), 0);
	near(share(-30), 0.5);
	assert.equal(dbWords(-Infinity), '−∞');
	assert.equal(dbWords(-70), '−∞');
	assert.equal(dbWords(-6.4), '−6');
	assert.equal(dbWords(-0.2), '0');
	assert.equal(dbWords(1.6), '+2');
});

test('a peak is held, then falls, and a louder one takes over', () => {
	const c = new Channel();
	c.take(0.5, 1000);
	near(c.held, toDb(0.5));
	near(c.level, toDb(0.5));
	// Quieter after: the bar falls, the held peak stays for HOLD_MS.
	c.take(0.01, 1100);
	near(c.held, toDb(0.5));
	assert.ok(c.level < toDb(0.5) && c.level >= toDb(0.01), 'the bar comes down, not at once');
	c.take(0.01, 1000 + HOLD_MS);
	near(c.held, toDb(0.5));
	// A second past the hold: down by FALL_DB_S.
	c.take(0.01, 1000 + HOLD_MS + 1000);
	near(c.held, toDb(0.5) - FALL_DB_S, 1e-9);
	// It never falls under what is heard now.
	c.take(0.01, 1000 + HOLD_MS + 5000);
	near(c.held, toDb(0.01));
	// A louder one takes over at once, and is held from then.
	c.take(0.9, 9000);
	near(c.held, toDb(0.9));
	c.take(0, 9000 + HOLD_MS - 1);
	near(c.held, toDb(0.9));
	assert.equal(c.clipped, false);
});

test('the clip mark lights at full scale and stays until cleared', () => {
	const c = new Channel();
	c.take(fromDb(CLIP - 0.5), 0);
	assert.equal(c.clipped, false);
	c.take(1, 10);
	assert.equal(c.clipped, true);
	c.take(0, 5000);
	assert.equal(c.clipped, true, 'still lit when the sound is quiet again');
	c.quiet();
	assert.equal(c.clipped, true, 'quiet keeps it: only a tap clears it');
	assert.equal(c.held, -Infinity);
	assert.equal(c.level, -Infinity);
});

test("the Level slider: a clip's level and Off, both ways", () => {
	assert.equal(sliderOf(undefined), 0);
	assert.equal(sliderOf({ volumeDb: -6, muted: false }), -6);
	assert.equal(sliderOf({ volumeDb: -6, muted: true }), OFF);
	assert.equal(sliderOf({ volumeDb: 99, muted: false }), LEVEL_DB.max, 'out of range: its end');
	assert.deepEqual(levelOf(-6), { volumeDb: -6, muted: false });
	assert.deepEqual(levelOf(3.26), { volumeDb: 3.5, muted: false }, 'to the half dB');
	assert.deepEqual(levelOf(OFF, { volumeDb: -9, muted: false }), { volumeDb: -9, muted: true }, 'Off mutes, keeping the level');
	assert.deepEqual(levelOf(OFF), { volumeDb: LEVEL_DB.min, muted: true });
	assert.deepEqual(levelOf(LEVEL_DB.min), { volumeDb: LEVEL_DB.min, muted: false }, 'the least is still heard');
	assert.equal(levelWords(OFF), 'Off');
	assert.equal(levelWords(0), '0 dB');
	assert.equal(levelWords(-6), '−6 dB');
	assert.equal(levelWords(-0.5), '−0.5 dB');
	assert.equal(levelWords(12), '+12 dB');
	assert.equal(levelFigure(OFF), 'Off', 'the upright figure: Off');
	assert.equal(levelFigure(0), '0');
	assert.equal(levelFigure(-12.5), '−12.5', 'the number alone, narrow enough for its column');
	assert.equal(levelFigure(12), '+12');
});

test("a clip's gain as it plays", () => {
	assert.equal(gainOf(undefined), 1);
	assert.equal(gainOf({ volumeDb: 0, muted: false }), 1);
	near(gainOf({ volumeDb: -6, muted: false }), 0.501187, 1e-6);
	near(gainOf({ volumeDb: 12, muted: false }), 3.981072, 1e-6);
	assert.equal(gainOf({ volumeDb: 6, muted: true }), 0);
});

test('several clips move together, each from its own level', () => {
	const base = { a: { volumeDb: -6, muted: false }, b: { volumeDb: 0, muted: false }, c: { volumeDb: 10, muted: true } };
	const up = moved(base, 'a', -3);
	assert.deepEqual(up.a, { volumeDb: -3, muted: false });
	assert.deepEqual(up.b, { volumeDb: 3, muted: false }, 'by as much as the first');
	assert.deepEqual(up.c, { volumeDb: 12, muted: true }, 'kept in range, and its own mute');
	const down = moved(base, 'a', -40);
	assert.equal(down.b.volumeDb, -34);
	assert.equal(down.c.volumeDb, -24);
	const off = moved(base, 'a', OFF);
	assert.ok(Object.values(off).every((e) => e.muted), 'Off mutes them all');
	assert.deepEqual(off.b, { volumeDb: 0, muted: true }, 'keeping each level');
	// The first muted: leaving Off brings all back.
	const fromOff = moved({ a: { volumeDb: -6, muted: true }, b: { volumeDb: 0, muted: true } }, 'a', -10);
	assert.deepEqual(fromOff, { a: { volumeDb: -10, muted: false }, b: { volumeDb: -4, muted: false } });
	assert.deepEqual(moved(base, 'nobody', 0), {});
});
