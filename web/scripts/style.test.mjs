// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The style guide kept true (docs/STYLE.md), under Node's own test runner: `npm test`. The colour tokens in layout.css are
// the guide's table; no component sets a touch size, a mouse override or a hex colour of its own, nor a pill on a
// control; and a scrolling row says which of its edges hides something.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join, relative } from 'node:path';
import { hiddenEdges } from '../src/lib/ui/kit/fade.ts';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(web, 'src');

function svelteFiles(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		return statSync(p).isDirectory() ? svelteFiles(p) : n.endsWith('.svelte') ? [p] : [];
	});
}
const files = svelteFiles(src).map((p) => ({ rel: relative(src, p), text: readFileSync(p, 'utf8') }));

test("layout.css's colours are the guide's", () => {
	const guide = readFileSync(join(web, '..', 'docs', 'STYLE.md'), 'utf8');
	const css = readFileSync(join(src, 'routes', 'layout.css'), 'utf8');
	const rows = [...guide.matchAll(/^\| `([a-z-]+)` \| `(#[0-9a-f]{6})` \|/gm)];
	assert.ok(rows.length >= 10, 'the guide lists its colours');
	for (const [, token, value] of rows) {
		const m = css.match(new RegExp(`--color-${token}:\\s*(#[0-9a-f]{6});`));
		assert.ok(m, `layout.css defines --color-${token}`);
		assert.equal(m[1], value, `--color-${token}`);
	}
});

test('no component sets its own touch size or a mouse override: the control and slider heights are the tokens', () => {
	const raw = /(?<![\w:-])(min-h-11|min-w-11|h-11|size-11|pointer-fine:min-h-\d+|pointer-fine:min-w-\d+)(?![\w-])/g;
	const found = files.flatMap(({ rel, text }) => [...text.matchAll(raw)].map((m) => `${rel}: ${m[1]}`));
	assert.deepEqual(found, [], 'use min-h-control / min-w-control (docs/STYLE.md, "Size")');
});

test('colours come from the tokens; only what the photo shows (clip warnings, focus marks) has its own', () => {
	const allowed = new Set(['#0000ff', '#ff0000', '#3ddc84', '#f5a524', '#fadb26']);
	const found = files.flatMap(({ rel, text }) =>
		[...text.matchAll(/-\[(#[0-9a-fA-F]{3,8})\]/g)].filter((m) => !allowed.has(m[1].toLowerCase())).map((m) => `${rel}: ${m[1]}`)
	);
	assert.deepEqual(found, [], 'a colour that is not a token: add it to docs/STYLE.md first');
});

test('a control is a squircle, never a pill', () => {
	const found = files.flatMap(({ rel, text }) =>
		[...text.matchAll(/class="([^"]*)"/g)]
			.map((m) => m[1])
			.filter((c) => /(?<![\w:-])min-h-control(?![\w-])/.test(c) && /(?<![\w:-])rounded-full(?![\w-])/.test(c))
			.map((c) => `${rel}: ${c.slice(0, 80)}`)
	);
	assert.deepEqual(found, [], 'rounded-control on controls (docs/STYLE.md, "Shape")');
});

test('what is chosen is the one blue, and white is for what is pressed to act (docs/STYLE.md, "States")', () => {
	const look = readFileSync(join(src, 'lib', 'ui', 'kit', 'look.ts'), 'utf8');
	const token = (name) => look.match(new RegExp(`export const ${name} = '([^']*)'`))?.[1] ?? '';
	assert.match(token('CHOSEN'), /(?<![\w-])border-pick(?![\w-]).*(?<![\w-])bg-pick-ground(?![\w-])/, 'chosen: a pick-ground fill and a pick border');
	assert.match(token('PRIMARY'), /(?<![\w-])bg-fg(?![\w/-]).*(?<![\w-])text-ground(?![\w/-])/, 'the main action: fg with ground words');
	assert.match(readFileSync(join(src, 'lib', 'ui', 'kit', 'Button.svelte'), 'utf8'), /primary: `\$\{PRIMARY\}/, "Button's primary is the main action's look");
	// A state drawn as `on ? '…' : '…'` whose lit branch is the main action's white: a chosen option that reads as a button.
	const white = /\?\s*'[^']*(?<![\w:/-])bg-fg(?![\w/-])[^']*(?<![\w:/-])text-ground(?![\w/-])[^']*'\s*:/g;
	const found = files.flatMap(({ rel, text }) => [...text.matchAll(white)].map((m) => `${rel}: ${m[0].slice(0, 80)}`));
	assert.deepEqual(found, [], 'what is chosen takes chipLook or CHOSEN from kit/look.ts, not white');
});

test('a scrolling row fades on the edge that hides something, and only there', () => {
	assert.equal(hiddenEdges(0, 300, 300), null);
	assert.equal(hiddenEdges(0, 600, 300), 'end');
	assert.equal(hiddenEdges(150, 600, 300), 'both');
	assert.equal(hiddenEdges(300, 600, 300), 'start');
	assert.equal(hiddenEdges(299.5, 600, 300), 'start', 'a fraction of a pixel is the end');
});
