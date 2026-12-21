// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Which copy of a clip's preview a browser plays (src/lib/modules/video/copies.ts): a film that came with its sound
// and no picture is told from one that plays, and the copy to play in its place is the server's own where Immich's
// encode was tried (the owner's report, 2026-12-21: Play did nothing in Chromium, which decoded the sound of
// Immich's encodes and not their picture, and said nothing of it). Under Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { otherCopy, ownPreview, soundOnly } from '../src/lib/modules/video/copies.ts';

test('a film with its sound and no picture is told once it has data', () => {
	// What Chromium reports of a film whose picture it can't decode: ready to play, its picture's size nothing.
	assert.equal(soundOnly({ readyState: 4, videoWidth: 0, videoHeight: 0 }), true);
	assert.equal(soundOnly({ readyState: 2, videoWidth: 0, videoHeight: 0 }), true);
	// A film that plays; and one nothing has come of yet (a phone loads nothing of a film until it plays).
	assert.equal(soundOnly({ readyState: 4, videoWidth: 1280, videoHeight: 720 }), false);
	assert.equal(soundOnly({ readyState: 1, videoWidth: 0, videoHeight: 0 }), false);
	assert.equal(soundOnly({ readyState: 0, videoWidth: 0, videoHeight: 0 }), false);
	// Asked as the film says its size is known, by a page that loads no more of it than that.
	assert.equal(soundOnly({ readyState: 1, videoWidth: 0, videoHeight: 0 }, true), true);
	assert.equal(soundOnly({ readyState: 1, videoWidth: 1280, videoHeight: 720 }, true), false);
	assert.equal(soundOnly({ readyState: 0, videoWidth: 0, videoHeight: 0 }, true), false);
});

test("the server's own preview is played in place of an encode of Immich's that can't be shown", () => {
	const immich = { state: 'ready', upright: true };
	const own = { state: 'ready', own: true };
	// Immich's encode, from the server or from the device's copy of it: the server's own.
	assert.equal(otherCopy(immich, false), 'own');
	assert.equal(otherCopy(immich, true), 'own');
	// The server's own, asked for by name or where Immich has none: the server's copy where the device's was tried
	// (kept from before, it may be the encode), and no other after that.
	assert.equal(otherCopy(own, true), 'server');
	assert.equal(otherCopy(own, false), 'none');
	assert.equal(otherCopy({ state: 'ready' }, true), 'server');
	assert.equal(otherCopy({ state: 'ready' }, false), 'none');
	// The server's own where Immich has an encode too (asked for by name: the answer still says upright or not).
	assert.equal(otherCopy({ state: 'ready', upright: true, own: true }, false), 'none');
	assert.equal(otherCopy(undefined, false), 'none');
	assert.equal(otherCopy({ state: 'making', progress: 0.5 }, false), 'none');
});

test("a preview is the server's own where it was asked for by name", () => {
	assert.equal(ownPreview({ state: 'ready', own: true }), true);
	assert.equal(ownPreview({ state: 'ready', upright: true }), false);
	assert.equal(ownPreview({ state: 'queued' }), false);
	assert.equal(ownPreview(null), false);
});
