#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// dev/check's planner, run inside the dev container (it asks cargo for the workspace): which of dev/ci-checks' steps
// a change needs, and for which crates. The changed paths come on stdin, one a line; out come tab-separated lines
// dev/check reads:
//   path <p> <what it is>      crate <name> <why>      steps <step…>      all <why everything runs>
//   packages <-p a -p b…>      full-packages <-p …>    full-features <a/f,b/g>      note <what is left out, and why>
//
//   node dev/check-plan.mjs < paths        the plan
//   node dev/check-plan.mjs --default-base what dev/check compares with: the branch's upstream, else origin/main
//   node dev/check-plan.mjs --gpu-crates   the crates whose tests open a GPU (they depend on tonality-engine or on wgpu
//                                          directly; tonality-ml left out), as --package arguments: dev/release-check's
//                                          software-renderer step
//
// A path belongs to the crate whose directory holds it, and to every crate that embeds it (include_str!,
// include_bytes!, or a build script's CARGO_MANIFEST_DIR path); the crates that depend on those take the change too.
// A crate whose tests read the path at run time (`Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract")`,
// `concat!(env!("CARGO_MANIFEST_DIR"), "/../x")`) runs its own tests, and its dependants do not: nothing of theirs is
// built from it. What the planner can't tell runs everything (see `everything` below), and says why.
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// dev/ci-checks' steps, in its order.
export const STEPS = ['fmt', 'licences', 'clippy-core', 'test-core', 'clippy-full', 'test-full', 'generated-ts', 'web', 'install', 'ml', 'parity'];

// Paths that change how everything builds, or the steps themselves: all of dev/ci-checks runs.
const everything = [
	[(p) => p === 'Cargo.toml' || p === 'Cargo.lock', "the workspace's manifest or lock file: which crates' builds change can't be told"],
	[(p) => /^rust-toolchain(\.toml)?$/.test(p), 'the Rust toolchain'],
	[(p) => p.startsWith('.cargo/'), "cargo's configuration"],
	[(p) => p === 'deny.toml', "cargo-deny's rules"],
	[(p) => p === 'dev/Dockerfile', 'the dev image (the toolchain every step runs in)'],
	[(p) => p === 'dev/ci-checks', 'the steps themselves'],
	[(p) => p === '.gitmodules', 'the submodules (LibRaw)'],
];
// The web step runs always: the attribution check in `npm test` covers every file in the tree.
const installPaths = (p) => p === 'install' || p === 'Dockerfile' || p === '.dockerignore' || p === 'dev/test-install' || p.startsWith('deploy/') || p.startsWith('addons/');
// What the parity step builds and renders from, outside the crates: the browser's renderer and the scripts it runs.
const parityWeb = (p) => /^web\/(src\/lib\/(gpu|color)\/|static\/parity\/|scripts\/(parity-browser|levels-check)\.mjs$|package(-lock)?\.json$)/.test(p);
// Files no step builds or reads, unless a crate embeds or reads them (checked first).
const notBuilt = (p) =>
	p.startsWith('docs/') || p.endsWith('.md') || p.startsWith('.github/') || p.startsWith('tools/') ||
	['LICENSE', 'NOTICE', '.gitignore', '.git-blame-ignore-revs', 'about.hbs', 'about.toml', 'rustfmt.toml'].includes(p) ||
	(p.startsWith('dev/') && !installPaths(p));

export function workspace(root = process.cwd()) {
	const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps', '--offline'], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 26 }));
	root = meta.workspace_root;
	const pkgs = meta.packages;
	const byName = new Map(pkgs.map((p) => [p.name, p]));
	const dirOf = new Map(pkgs.map((p) => [p.name, relative(root, dirname(p.manifest_path))]));
	// Path dependencies only: the workspace's own crates. Optional ones count (the full build turns them on).
	const depsOf = (p) => p.dependencies.filter((d) => d.path && byName.has(d.name)).map((d) => d.name);
	const dependants = new Map(pkgs.map((p) => [p.name, []]));
	for (const p of pkgs) for (const d of depsOf(p)) dependants.get(d).push(p.name);
	const opensGpu = (p) => p.dependencies.some((d) => d.name === 'wgpu' || d.name === 'tonality-engine');
	const gpuCrates = pkgs.filter((p) => opensGpu(p) && !isMl(p.name)).map((p) => p.name).sort();

	// The crate a path belongs to: the longest member directory that holds it.
	const owner = (p) => {
		let best = null;
		for (const [name, dir] of dirOf) if ((p === dir || p.startsWith(dir + '/')) && (!best || dir.length > dirOf.get(best).length)) best = name;
		return best;
	};
	const embeds = new Map(); // repo path → crates built from it
	const reads = new Map(); // repo path (a file, or a directory: everything under it) → crates whose tests read it
	const add = (m, k, c) => { if (!m.has(k)) m.set(k, new Set()); m.get(k).add(c); };
	for (const file of rustFiles(join(root, 'crates'))) {
		const rel = relative(root, file);
		const crate = owner(rel);
		if (!crate) continue;
		const text = readFileSync(file, 'utf8');
		const outside = (target) => !target.startsWith('..') && owner(target) !== crate;
		for (const m of text.matchAll(/include_(?:str|bytes)!\(\s*"((?:\.\.\/)+[^"]+)"/g)) {
			const target = relative(root, resolve(dirname(file), m[1]));
			if (outside(target)) add(embeds, target, crate);
		}
		// A build script's paths are compiled into the crate; a test's are read when it runs.
		const into = /(^|\/)build\.rs$/.test(rel) ? embeds : reads;
		const dir = join(root, dirOf.get(crate));
		for (const base of manifestPaths(text)) {
			const target = relative(root, resolve(dir, ...base));
			if (target.startsWith('..') || !outside(target)) continue;
			// A directory (the repository's root, `web`, `contract`): the files the same source names under it, when it
			// names some (`web.join("src/lib/formats.ts")`); else all of it. The root alone is never all of it.
			const named = target === '' || isDir(join(root, target)) ? literals(text).map((s) => join(target, s)).filter((t) => t !== target && !t.startsWith('..') && existsSync(join(root, t)) && outside(t)) : [];
			if (named.length) for (const t of named) add(into, t, crate);
			else if (target !== '') add(into, target, crate);
		}
	}
	return { root, pkgs, byName, dirOf, depsOf, dependants, gpuCrates, owner, embeds, reads };
}

const isMl = (n) => n.startsWith('tonality-ml');
const isDir = (p) => { try { return statSync(p).isDirectory(); } catch { return false; } };
function rustFiles(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		if (n === 'target' || n === 'node_modules') return [];
		return statSync(p).isDirectory() ? rustFiles(p) : n.endsWith('.rs') ? [p] : [];
	});
}
// The relative paths a source joins to its crate's directory, each as the list of its parts.
export function manifestPaths(text) {
	const out = [];
	for (const m of text.matchAll(/concat!\(\s*env!\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,\s*"([^"]*)"/g)) out.push([m[1].replace(/^\//, '')]);
	for (const m of text.matchAll(/env!\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*\)?((?:\s*\.join\(\s*"[^"]*"\s*\))+)/g)) out.push([...m[1].matchAll(/"([^"]*)"/g)].map((j) => j[1]));
	return out;
}
const literals = (text) => [...new Set([...text.matchAll(/"([^"\n{}\\]+)"/g)].map((m) => m[1]).filter((s) => !s.startsWith('/') && !s.includes(' ')))];

// What `--features tonality/full,tonality-devtools/full` turns on, crate by crate: `a/f` is a dependency's feature,
// `a?/f` the same when the dependency is on, `dep:a` an optional dependency, a bare name a feature of the same crate.
function activate(ws, pkg, feat, into = new Map()) {
	if (!into.has(pkg.name)) into.set(pkg.name, new Set());
	const set = into.get(pkg.name);
	if (set.has(feat)) return into;
	set.add(feat);
	for (const e of pkg.features[feat] ?? []) {
		if (e.startsWith('dep:')) continue;
		const m = e.match(/^([^/?]+)\??\/(.+)$/);
		if (m) {
			if (ws.byName.has(m[1])) activate(ws, ws.byName.get(m[1]), m[2], into);
		} else activate(ws, pkg, e, into);
	}
	return into;
}

export function plan(ws, paths) {
	const out = [];
	const changed = new Map(); // crate → why: built from the change, so its dependants take it too
	const tested = new Map(); // crate → why: only its tests read the change
	const why = []; // why everything runs, when it does
	const want = new Set(['fmt', 'web']);
	let docs = 0;
	const touch = (m, c, w) => { if (!m.has(c)) m.set(c, w); };
	for (const p of paths) {
		const whats = [];
		const crate = ws.owner(p);
		if (crate) {
			touch(changed, crate, 'changed');
			whats.push(crate);
			if (p === `${ws.dirOf.get(crate)}/Cargo.toml`) { want.add('licences'); whats.push('its dependencies: the licences'); }
		}
		for (const c of ws.embeds.get(p) ?? []) { touch(changed, c, `embeds ${p}`); whats.push(`embedded by ${c}`); }
		for (const [target, cs] of ws.reads) if (p === target || p.startsWith(target + '/')) for (const c of cs) { touch(tested, c, `its tests read ${p}`); whats.push(`read by ${c}'s tests`); }
		const all = everything.find(([test]) => test(p));
		if (all) { why.push(`${p}: ${all[1]}`); whats.push('everything'); }
		else if (crate) { /* above */ }
		else if (p.startsWith('shaders/')) { touch(changed, 'tonality-shaders', 'changed'); whats.push('tonality-shaders, and the web app\'s generated WGSL'); }
		else if (p.startsWith('third_party/')) { touch(changed, 'tonality-libraw-sys', 'changed'); whats.push('tonality-libraw-sys'); }
		else if (p.startsWith('web/')) {
			whats.push('the web app');
			if (p.startsWith('web/src/lib/generated/')) { want.add('generated-ts'); whats.push('the generated TypeScript'); }
			if (parityWeb(p)) { want.add('parity'); whats.push('parity'); }
		} else if (installPaths(p)) { want.add('install'); whats.push('the installer'); }
		else if (p === 'dev/check' || p.startsWith('dev/check-plan')) whats.push("this planner: its tests run in the web step");
		else if (notBuilt(p)) { if (whats.length === 0) { docs++; whats.push('not built, read by no step but the attribution check'); } }
		else if (whats.length === 0) { why.push(`${p}: no rule covers it`); whats.push('no rule covers it: everything'); }
		out.push(`path\t${p}\t${whats.join('; ')}`);
	}
	if (why.length) {
		out.push(`steps\t${STEPS.join(' ')}`);
		for (const w of why) out.push(`all\t${w}`);
		return out;
	}

	// Every crate that depends on a changed one, transitively: its build and its tests take the change too.
	const affected = new Map(changed);
	const queue = [...changed.keys()];
	while (queue.length) {
		const c = queue.shift();
		for (const d of ws.dependants.get(c) ?? []) if (!affected.has(d)) { affected.set(d, `depends on ${c}`); queue.push(d); }
	}
	const built = new Set(affected.keys());
	for (const [c, w] of tested) touch(affected, c, w);
	const order = ws.pkgs.map((p) => p.name).filter((n) => affected.has(n));
	for (const n of order) out.push(`crate\t${n}\t${affected.get(n)}`);

	const fullFeatures = new Map();
	for (const [n, f] of [['tonality', 'full'], ['tonality-devtools', 'full']]) if (ws.byName.has(n)) activate(ws, ws.byName.get(n), f, fullFeatures);
	// A crate the full build changes, or one whose dependencies it changes: its tests may differ between the two builds.
	const needsFull = (n, seen = new Set()) => {
		if (seen.has(n)) return false;
		seen.add(n);
		return fullFeatures.has(n) || ws.depsOf(ws.byName.get(n)).some((d) => needsFull(d, seen));
	};
	const core = order.filter((n) => !isMl(n));
	const full = core.filter((n) => needsFull(n));
	// The full pass's `--features`: cargo takes `crate/feature` for the selected crates only, so the fewest of the
	// selected crates' own features that between them turn on everything the full build turns on in those crates
	// (`tonality/full` alone when tonality is selected; a leaf's own features when it is not).
	const features = [];
	{
		const wanted = new Set(full.flatMap((n) => [...(fullFeatures.get(n) ?? [])].map((f) => `${n}/${f}`)));
		const reach = (n, f) => [...activate(ws, ws.byName.get(n), f)].flatMap(([c, fs]) => [...fs].map((g) => `${c}/${g}`)).filter((k) => wanted.has(k));
		const candidates = [...wanted].map((k) => ({ k, covers: reach(...k.split('/')) })).sort((a, b) => b.covers.length - a.covers.length);
		const covered = new Set();
		for (const { k, covers } of candidates) {
			if (covers.every((c) => covered.has(c))) continue;
			features.push(k);
			for (const c of covers) covered.add(c);
		}
	}
	if (core.length) want.add('clippy-core').add('test-core');
	if (full.length) want.add('clippy-full').add('test-full');
	if (order.some(isMl)) want.add('ml');
	if (built.has('tonality-color')) want.add('generated-ts');
	// What the parity step builds: the shaders, the colour wasm and the devtools (which hold the engine and the colour).
	if (['tonality-shaders', 'tonality-color-wasm', 'tonality-devtools'].some((c) => built.has(c))) want.add('parity');
	const steps = STEPS.filter((s) => want.has(s));
	const pkgArgs = (ns) => ns.map((n) => `-p ${n}`).join(' ');
	out.push(`steps\t${steps.join(' ')}`, `packages\t${pkgArgs(core)}`, `full-packages\t${pkgArgs(full)}`, `full-features\t${features.join(',')}`);

	const notes = [];
	if (paths.length === 0) notes.push('nothing changed');
	if (docs) notes.push(`${docs} file${docs > 1 ? 's' : ''} no step builds (docs, scripts, the workflow)`);
	if (!core.length) notes.push('clippy and the tests: no crate affected');
	else if (!full.length) notes.push('the full build: no affected crate has a module feature');
	for (const [s, w] of [['licences', 'no Cargo.toml changed'], ['generated-ts', 'tonality-color not built from the change'], ['install', 'the installer not touched'], ['ml', 'tonality-ml not affected'], ['parity', 'nothing the renderers are built from changed']]) if (!want.has(s)) notes.push(`${s}: ${w}`);
	for (const n of notes) out.push(`note\t${n}`);
	return out;
}

// What dev/check compares with by default: the branch's upstream (what is already pushed), else origin/main.
export function defaultBase(cwd = process.cwd()) {
	try {
		return execFileSync('git', ['-c', 'safe.directory=*', 'rev-parse', '--abbrev-ref', '--symbolic-full-name', '@{upstream}'], { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() || 'origin/main';
	} catch {
		return 'origin/main';
	}
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	if (process.argv.includes('--default-base')) {
		console.log(defaultBase());
	} else if (process.argv.includes('--gpu-crates')) {
		console.log(workspace().gpuCrates.map((n) => `--package=${n}`).join(' '));
	} else {
		const paths = readFileSync(0, 'utf8').split('\n').map((s) => s.trim()).filter(Boolean);
		console.log(plan(workspace(), paths).join('\n'));
	}
}
