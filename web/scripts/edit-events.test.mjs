// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// What the photo editor does on an `edit` event from the server's stream (src/lib/state/edit-events.ts): read the
// edit again where another device saved and nothing here would be lost, wait for its own save's merge otherwise,
// nothing for another photo or its own save. Under Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { reaction } from '../src/lib/state/edit-events.ts';

const key = 'a'.repeat(40);
const clean = { key, head: 'n1', dirty: false, saving: false };
const event = (head, k = key) => ({ key: k, head, etag: 'e-' + head, at: 1 });

test("another device's save of the open photo is read again when nothing here is unsaved", () => {
	assert.equal(reaction(event('n2'), clean), 'reload');
	// A virtual copy is its own entry: its key is the one compared.
	const copy = { ...clean, key: `${key}~c000001` };
	assert.equal(reaction(event('n2', `${key}~c000001`), copy), 'reload');
	assert.equal(reaction(event('n2', key), copy), 'none', "the photo's own save is not the copy's");
});

test('with changes unsaved, or a save out, nothing is read: the save merges', () => {
	assert.equal(reaction(event('n2'), { ...clean, dirty: true }), 'behind');
	assert.equal(reaction(event('n2'), { ...clean, saving: true }), 'none');
	assert.equal(reaction(event('n2'), { ...clean, dirty: true, saving: true }), 'none');
});

test("this editor's own save, another photo, and what is already shown change nothing", () => {
	assert.equal(reaction(event('n1'), clean), 'none', 'the head already shown');
	assert.equal(reaction(event('n1'), { ...clean, dirty: true }), 'none');
	assert.equal(reaction(event('n2', 'b'.repeat(40)), clean), 'none', 'another photo');
});

test('a reset (what was missed is unknown) reads again only where nothing would be lost', () => {
	assert.equal(reaction(null, clean), 'reload');
	assert.equal(reaction(null, { ...clean, dirty: true }), 'none');
	assert.equal(reaction(null, { ...clean, saving: true }), 'none');
});
