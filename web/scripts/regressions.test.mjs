// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Regressions the pages' source shows, checked without a server under Node's own test runner (`npm test`): each a bug
// fixed once, named with its commit in docs/REGRESSIONS.md. The ones that need a page drawn are in
// regressions-smoke.mjs; the API's shapes in api-contract.mjs, checked here against what the contract says.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join, relative } from 'node:path';
import { shapeOf, unite, breaks } from './api-contract.mjs';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(web, 'src');
function svelteFiles(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		return statSync(p).isDirectory() ? svelteFiles(p) : n.endsWith('.svelte') ? [p] : [];
	});
}
const files = svelteFiles(src).map((p) => ({ rel: relative(src, p), text: readFileSync(p, 'utf8') }));

/** The ⓘ inside an element styled `uppercase`, in `text`: each as the element's opening tag. */
export function infoInUppercase(text) {
	const out = [];
	for (const m of text.matchAll(/<(p|span|div|h[1-6]|label|summary)\b([^>]*\bclass="[^"]*\buppercase\b[^"]*"[^>]*)>([\s\S]*?)<\/\1>/g))
		if (/<Info\b/.test(m[3])) out.push(`<${m[1]}${m[2]}>`);
	return out;
}

test('an ⓘ sits beside an uppercase heading, never in it: its sheet took the capitals (e6ff9ef)', () => {
	// The check finds the bug as it was.
	assert.equal(infoInUppercase('<p class="pt-1 text-xs uppercase">Print <Info term="alternative-processes" label="a print process" /></p>').length, 1);
	assert.equal(infoInUppercase('<div class="flex"><p class="text-xs uppercase">Print</p><Info term="x" label="y" /></div>').length, 0);
	const found = files.flatMap((f) => infoInUppercase(f.text).map((t) => `${f.rel}: ${t}`));
	assert.deepEqual(found, []);
});

test("the API contract: a field gone or retyped breaks it, a field added doesn't", () => {
	const was = shapeOf({ id: 'a', items: [{ key: 'k', in_s: 0 }], head: null, clips: { ['f'.repeat(40)]: { name: 'x' } } });
	assert.deepEqual(breaks(was, shapeOf({ id: 'b', items: [{ key: 'k', in_s: 1.5, speed: 2 }], head: 'h', clips: {}, more: true })), []);
	assert.deepEqual(breaks(was, shapeOf({ id: 'b', items: [{ in_s: 1 }], head: null, clips: {} })), ['.items[].key: gone']);
	assert.deepEqual(breaks(was, shapeOf({ id: 3, items: [], head: null, clips: {} })), ['.id: was string, now number']);
	// A field seen in one answer and not another is optional; one seen as null and as a string, nullable.
	const both = unite(shapeOf({ a: 1, b: null }), shapeOf({ b: 'x' }));
	assert.deepEqual(breaks(both, shapeOf({ b: null })), []);
	assert.deepEqual(breaks(both, shapeOf({ b: 2 })), ['.b: was string, now number']);
});

test('the recorded contract names what the phone reads', () => {
	const { shapes } = JSON.parse(readFileSync(join(web, 'scripts', 'api-contract.json'), 'utf8'));
	for (const name of ['capabilities', 'device.pair', 'device.capabilities', 'library.timeline', 'library.timeline.history', 'library.timeline.exports', 'push.plan', 'video.import', 'device.footage.start'])
		assert.ok(shapes[name], `api-contract.json records ${name}`);
	assert.equal(shapes['device.pair'].fields.token?.type, 'string');
});
