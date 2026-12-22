// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The credits (scripts/credits.mjs) can't drift: every npm package is in them as package-lock.json has it, every line
// of NOTICE is a main project, as is every model the worker lists and every add-on's recipe. The Rust crates are
// checked by the api's tests (crates/api/src/credits.rs), which can read Cargo.toml.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { addOns, GROUPS, hashModule, HASH_OUT, IN_THE_APP, npmPackages, OUT } from './credits.mjs';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const text = readFileSync(OUT, 'utf8');
const list = JSON.parse(text);

test('every npm package is credited, at the version package-lock.json holds', () => {
	assert.deepEqual(list.npm, npmPackages(), 'src/lib/credits/credits.json is stale: run `npm run credits`');
	const pkg = JSON.parse(readFileSync(join(repo, 'web', 'package.json'), 'utf8'));
	const names = new Set(list.npm.map((p) => p.name));
	for (const name of Object.keys({ ...pkg.dependencies, ...pkg.devDependencies })) assert.ok(names.has(name), `${name} is not credited`);
	for (const name of IN_THE_APP) assert.ok(list.npm.find((p) => p.name === name)?.app, `${name} is in the app`);
	assert.ok(!list.npm.find((p) => p.name === 'playwright').app, 'playwright is a tool');
});

test('every line of NOTICE is a main project', () => {
	const notice = readFileSync(join(repo, 'NOTICE'), 'utf8');
	const lines = [...notice.matchAll(/^- (.+)$/gm)].map((m) => m[1]);
	assert.ok(lines.length > 20, `read ${lines.length} lines of NOTICE`);
	const prefixes = list.projects.filter((p) => p.notice).map((p) => p.notice);
	for (const line of lines) assert.ok(prefixes.some((p) => line.startsWith(p)), `NOTICE's “${line.slice(0, 60)}…” has no project in scripts/credits.mjs`);
	for (const p of prefixes) assert.ok(lines.some((l) => l.startsWith(p)), `${p}: not in NOTICE`);
});

test('every model the worker lists, and every add-on, is a main project', () => {
	const models = readFileSync(join(repo, 'crates', 'worker', 'src', 'models.rs'), 'utf8');
	const names = [...models.matchAll(/^\s+name: "([^"]+)",$/gm)].map((m) => m[1]);
	assert.ok(names.length >= 7, `read ${names.length} models from models.rs`);
	for (const name of names) assert.ok(list.projects.some((p) => p.model === name), `the model ${name} is not credited`);
	for (const id of addOns()) assert.ok(list.projects.some((p) => p.addOn === id), `the add-on ${id} is not credited`);
});

test('the list is whole: groups, modules, links and licences', () => {
	assert.deepEqual(list.groups, GROUPS);
	for (const p of list.projects) {
		assert.ok(GROUPS.includes(p.group), `${p.name}: group ${p.group}`);
		assert.ok(p.what && p.by && p.licence && /^https?:\/\//.test(p.url), `${p.name} names what it does, who by, its licence and a link`);
		for (const m of p.modules ?? []) assert.ok(list.moduleNames[m], `${p.name}: module ${m}`);
	}
	for (const c of [...list.rust, ...list.npm]) assert.ok(c.licence && /^https?:\/\//.test(c.url), `${c.name} ${c.version}`);
	for (const c of list.rust) for (const m of c.modules ?? []) assert.ok(list.moduleNames[m], `${c.name}: module ${m}`);
	for (const name of ['LibRaw', 'wgpu and naga', 'Svelte and SvelteKit', 'FFmpeg', 'Inter']) assert.ok(list.projects.some((p) => p.name === name), name);
	assert.equal(readFileSync(HASH_OUT, 'utf8'), hashModule(text), 'src/lib/credits/hash.ts is stale: run `npm run credits`');
});

test('Tonalité itself is credited as the README names it', () => {
	const readme = readFileSync(join(repo, 'README.md'), 'utf8');
	assert.ok(readme.includes(`Tonalité is written and published by [${list.app.by}](https://github.com/${list.app.by})`));
	assert.ok(readme.includes(list.app.url));
	assert.equal(list.app.licence, 'Apache-2.0');
});
