// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// dev/check's planner, on this workspace: the files tests read at run time reach the crates that read them, what it
// can't tell runs everything, and the base is the branch's upstream. Run by the web's `npm test` (in the dev image:
// it asks cargo for the workspace).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { STEPS, defaultBase, manifestPaths, plan, workspace } from './check-plan.mjs';

const ws = workspace(join(dirname(fileURLToPath(import.meta.url)), '..'));
const planOf = (...paths) => {
	const out = { crates: new Map(), steps: [], all: [], packages: '', fullPackages: '', paths: new Map() };
	for (const line of plan(ws, paths)) {
		const [kind, a, b] = line.split('\t');
		if (kind === 'crate') out.crates.set(a, b);
		else if (kind === 'steps') out.steps = a.split(' ').filter(Boolean);
		else if (kind === 'all') out.all.push(a);
		else if (kind === 'packages') out.packages = a;
		else if (kind === 'full-packages') out.fullPackages = a;
		else if (kind === 'path') out.paths.set(a, b);
	}
	return out;
};

test('the paths a source joins to CARGO_MANIFEST_DIR, on one line or several, and in concat!', () => {
	assert.deepEqual(manifestPaths('Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")'), [['../../contract']]);
	assert.deepEqual(manifestPaths('std::path::Path::new(env!("CARGO_MANIFEST_DIR"))\n        .join("../../contract/phone")\n        .join(name)'), [['../../contract/phone']]);
	assert.deepEqual(manifestPaths('include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../NOTICE"))'), [['../../NOTICE']]);
	assert.deepEqual(manifestPaths('include!(concat!(env!("OUT_DIR"), "/files.rs"))'), []);
});

test('a contract file alone runs the tests of the crates that read it, not their dependants', () => {
	const p = planOf('contract/server/capabilities.json');
	assert.deepEqual(p.all, []);
	assert.ok(p.crates.has('tonality-api'), [...p.crates.keys()].join(' '));
	assert.ok(!p.crates.has('tonality'), 'tonality depends on tonality-api but builds nothing from the file');
	assert.ok(p.steps.includes('test-core') && p.packages.includes('-p tonality-api'));
	const panorama = planOf('contract/phone/panorama.json');
	for (const c of ['tonality-api', 'tonality-merge', 'tonality-worker']) assert.ok(panorama.crates.has(c), c);
});

test('the generated uniforms reach tonality-color, whose tests read shaders/', () => {
	const p = planOf('shaders/uniforms/develop_params.wgsl');
	assert.deepEqual(p.all, []);
	assert.match(p.crates.get('tonality-color') ?? '', /read/);
	assert.ok(p.crates.has('tonality-shaders') && p.crates.has('tonality-engine'));
	assert.ok(p.steps.includes('parity'));
});

test("the web app's formats.ts reaches tonality-raw's the_web_app_offers_every_extension", () => {
	const p = planOf('web/src/lib/formats.ts');
	assert.ok(p.crates.has('tonality-raw'));
	assert.equal(p.packages, '-p tonality-raw');
	assert.ok(p.steps.includes('web'));
});

test('the synthetic colour stock reaches tonality-color and the crates that embed it', () => {
	const p = planOf('crates/color/testdata/synthetic-colour-stock.json');
	for (const c of ['tonality-color', 'tonality-engine', 'tonality-devtools', 'tonality-worker']) assert.ok(p.crates.has(c), c);
	assert.ok(p.steps.includes('generated-ts'));
});

test('the toolchain, the lock file, the dev image and what no rule covers run everything, and say why', () => {
	for (const f of ['rust-toolchain.toml', 'Cargo.lock', 'Cargo.toml', 'dev/Dockerfile', '.cargo/config.toml', 'deny.toml', 'dev/ci-checks', 'somewhere/new.bin']) {
		const p = planOf(f);
		assert.deepEqual(p.steps, STEPS, f);
		assert.equal(p.all.length, 1, f);
		assert.ok(p.all[0].startsWith(`${f}: `), p.all[0]);
	}
	assert.match(planOf('rust-toolchain.toml').all[0], /toolchain/);
});

test('documentation alone runs fmt and the web step (its attribution check), nothing built', () => {
	const p = planOf('docs/CI.md', 'README.md');
	assert.deepEqual(p.steps, ['fmt', 'web']);
	assert.equal(p.crates.size, 0);
	// A document a test reads is that test's.
	assert.ok(planOf('docs/MODULES.md').crates.has('tonality-api'));
});

test('the base is the branch upstream, else origin/main', () => {
	const dir = mkdtempSync(join(tmpdir(), 'check-plan-'));
	try {
		const env = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.invalid', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.invalid' };
		const git = (cwd, ...a) => execFileSync('git', ['-c', 'safe.directory=*', '-c', 'init.defaultBranch=main', ...a], { cwd, env, stdio: 'pipe' });
		git(dir, 'init', '-q', '--bare', 'remote.git');
		git(dir, 'init', '-q', 'work');
		const work = join(dir, 'work');
		writeFileSync(join(work, 'a'), 'a');
		git(work, 'add', 'a');
		git(work, 'commit', '-q', '-m', 'a');
		git(work, 'remote', 'add', 'origin', join(dir, 'remote.git'));
		assert.equal(defaultBase(work), 'origin/main', 'no upstream yet');
		git(work, 'checkout', '-q', '-b', 'topic');
		git(work, 'push', '-q', '-u', 'origin', 'topic');
		assert.equal(defaultBase(work), 'origin/topic');
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
