// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The release check's manifests (dev/release/) against what exists, under Node's own test runner: `npm test`. A test
// script added to web/scripts/ and left out of the release check, a module with no case, a case naming a script or a
// profile that doesn't exist, or a fixture a case needs that fixtures.tsv doesn't place: each fails here, so the
// release check keeps covering every feature without anyone remembering to update it.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const scripts = dirname(fileURLToPath(import.meta.url));
const root = join(scripts, '..', '..');
const rows = (file) =>
	readFileSync(join(root, 'dev', 'release', file), 'utf8')
		.split('\n')
		.filter((l) => l.trim() && !l.startsWith('#'))
		.map((l) => l.split('\t'));
const smoke = rows('smoke.tsv').map(([name, profile, module, script, args]) => ({ name, profile, module, script, args: args ?? '' }));
const notRun = rows('not-run.tsv').map(([script, why]) => ({ script, why }));
const fixtures = rows('fixtures.tsv').map(([dest]) => dest);
const PROFILES = ['none', 'full', 'standards', 'core', 'software', 'signin', 'source', 'intake', 'rawimport', 'uploads', 'video', 'videoimmich'];
const modules = [...readFileSync(join(root, 'deploy', 'options.toml'), 'utf8').matchAll(/\[\[option\]\]\s*\nid = "([^"]+)"/g)].map((m) => m[1]);

test('every script in web/scripts/ is run by the release check, or says why not', () => {
	const listed = new Set([...smoke.map((c) => c.script), ...notRun.map((n) => n.script)]);
	const left = readdirSync(scripts).filter((f) => f.endsWith('.mjs') && !f.endsWith('.test.mjs') && !listed.has(f));
	assert.deepEqual(left, [], 'add these to dev/release/smoke.tsv, or to not-run.tsv with the reason');
	for (const n of notRun) assert.ok(n.why?.trim(), `${n.script}: not-run.tsv needs a reason`);
});

test('every case names a script that exists, a known profile and a known module, once', () => {
	const files = new Set(readdirSync(scripts));
	const names = new Set();
	for (const c of smoke) {
		assert.ok(files.has(c.script), `${c.name}: no web/scripts/${c.script}`);
		assert.ok(PROFILES.includes(c.profile), `${c.name}: unknown profile ${c.profile}`);
		assert.ok(c.module === 'core' || modules.includes(c.module), `${c.name}: unknown module ${c.module}`);
		assert.ok(!names.has(c.name), `${c.name}: two cases of that name`);
		names.add(c.name);
	}
});

test('every module of deploy/options.toml has at least one case', () => {
	assert.ok(modules.length >= 7, `read ${modules.length} modules from deploy/options.toml`);
	const covered = new Set(smoke.map((c) => c.module));
	assert.deepEqual(modules.filter((m) => !covered.has(m)), [], 'a module with no case in dev/release/smoke.tsv');
});

test('every photo a case names is placed by fixtures.tsv', () => {
	const placed = new Set(fixtures);
	for (const c of smoke) {
		for (const m of c.args.matchAll(/\$(LIB|DATA)\/(\S+?)\)?(?=\s|$)/g)) {
			const path = (m[1] === 'LIB' ? 'library/' : '') + m[2];
			if (/\.[A-Za-z0-9]{2,5}$/.test(path)) assert.ok(placed.has(path), `${c.name}: ${path} is not in fixtures.tsv`);
		}
	}
});
