// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The glossary kept true (docs/UX-PLAN.md, B5), under Node's own test runner: `npm test`. Every term the interface
// links to has an entry; every entry names code that exists, so a renamed function sends someone back to the entry;
// the MathML is what the TeX makes; and no repository path is left in what a person reads.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import { ENTRIES } from '../src/lib/glossary/entries.ts';
import { FILM_TERMS, TOOLS } from '../src/lib/editor/catalog.ts';
import { render } from './glossary.mjs';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const root = join(web, '..');
const ids = new Set(ENTRIES.map((e) => e.id));
const svelteFiles = (dir) =>
	readdirSync(dir).flatMap((f) => {
		const p = join(dir, f);
		return statSync(p).isDirectory() ? svelteFiles(p) : p.endsWith('.svelte') ? [p] : [];
	});
const sources = svelteFiles(join(web, 'src')).map((p) => ({ p, s: readFileSync(p, 'utf8') }));

test('each entry is whole: a unique id, a one-line definition, what it does, and the code it comes from', () => {
	assert.equal(ids.size, ENTRIES.length, 'two entries with one id');
	for (const e of ENTRIES) {
		assert.match(e.id, /^[a-z0-9-]+$/, e.id);
		assert.ok(e.short.length > 0 && e.short.length <= 140, `${e.id}: the definition is one line (${e.short.length} characters)`);
		assert.ok(e.body.length > 0, `${e.id}: says what it does`);
		assert.ok(e.code.length > 0, `${e.id}: names the code it comes from`);
		for (const r of e.related ?? []) assert.ok(ids.has(r), `${e.id}: related entry ${r} doesn't exist`);
		for (const f of e.formulas ?? []) assert.ok(f.says.length > 10, `${e.id}: every formula says what it means`);
	}
});

test('every term a tool or a control links to has its entry', () => {
	const linked = new Set([...TOOLS.flatMap((t) => t.terms), ...FILM_TERMS]);
	for (const { s } of sources) for (const m of s.matchAll(/\bterm="([a-z0-9-]+)"/g)) linked.add(m[1]);
	const missing = [...linked].filter((t) => !ids.has(t));
	assert.deepEqual(missing, [], 'terms without an entry in src/lib/glossary/entries.ts');
});

test('every entry names code that exists: a renamed function sends someone back to the entry', () => {
	for (const e of ENTRIES)
		for (const c of e.code) {
			const p = join(root, c.file);
			assert.ok(existsSync(p), `${e.id}: no ${c.file}`);
			assert.ok(readFileSync(p, 'utf8').includes(c.symbol), `${e.id}: ${c.file} no longer has “${c.symbol}”`);
		}
});

test('the MathML is what the TeX makes (npm run glossary)', () => {
	assert.equal(readFileSync(join(web, 'src', 'lib', 'glossary', 'mathml.json'), 'utf8'), render(), 'stale: run `npm run glossary`');
});

test('no repository path in what a person reads', () => {
	for (const { p, s } of sources) {
		// The markup and its strings, without comments.
		const shown = s.replace(/<!--[\s\S]*?-->/g, '').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '').replace(/\s\/\/ .*$/gm, '');
		const hit = shown.match(/\b(docs|crates|shaders)\/[\w./-]+\.(md|rs|wgsl)\b/);
		assert.ok(!hit, `${p.slice(web.length)} shows ${hit?.[0]}`);
	}
});
