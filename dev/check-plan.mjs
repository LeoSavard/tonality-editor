#!/usr/bin/env node
// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// dev/check's planner, run inside the dev container (it asks cargo for the workspace). The changed paths come on
// stdin, one a line; out come the crates they belong to, every workspace crate that depends on those, and the steps
// that follow, as tab-separated lines dev/check reads:
//   path <p> <what it is>          crate <name> <why>         core|full|ml|gpu <crates…>      features <a/b,c/d>
//   generated-ts|web|licenses 0|1  note <what is skipped, and why>
//
//   node dev/check-plan.mjs < paths        the plan
//   node dev/check-plan.mjs --gpu-crates   the crates whose tests open a GPU (they depend on tonality-engine or on wgpu
//                                          directly; tonality-ml left out), as --package arguments: dev/release-check's
//                                          software-renderer step
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';

const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps'], { encoding: 'utf8', maxBuffer: 1 << 26 }));
const root = meta.workspace_root;
const pkgs = meta.packages;
const byName = new Map(pkgs.map((p) => [p.name, p]));
const dirOf = new Map(pkgs.map((p) => [p.name, relative(root, dirname(p.manifest_path))]));
const isMl = (n) => n.startsWith('tonality-ml');
// Path dependencies only: the workspace's own crates. Optional ones count (the full build turns them on).
const depsOf = (p) => p.dependencies.filter((d) => d.path && byName.has(d.name)).map((d) => d.name);
const dependants = new Map(pkgs.map((p) => [p.name, []]));
for (const p of pkgs) for (const d of depsOf(p)) dependants.get(d).push(p.name);
const opensGpu = (p) => p.dependencies.some((d) => d.name === 'wgpu' || d.name === 'tonality-engine');
const gpuCrates = pkgs.filter((p) => opensGpu(p) && !isMl(p.name)).map((p) => p.name).sort();

if (process.argv.includes('--gpu-crates')) {
	console.log(gpuCrates.map((n) => `--package=${n}`).join(' '));
	process.exit(0);
}

// What `--features tonality/full,tonality-devtools/full` turns on, crate by crate: `a/f` is a dependency's feature,
// `a?/f` the same when the dependency is on, `dep:a` an optional dependency, a bare name a feature of the same crate.
function activate(pkg, feat, into = new Map()) {
	if (!into.has(pkg.name)) into.set(pkg.name, new Set());
	const set = into.get(pkg.name);
	if (set.has(feat)) return into;
	set.add(feat);
	for (const e of pkg.features[feat] ?? []) {
		if (e.startsWith('dep:')) continue;
		const m = e.match(/^([^/?]+)\??\/(.+)$/);
		if (m) {
			if (byName.has(m[1])) activate(byName.get(m[1]), m[2], into);
		} else activate(pkg, e, into);
	}
	return into;
}
const fullFeatures = new Map();
for (const [n, f] of [['tonality', 'full'], ['tonality-devtools', 'full']]) if (byName.has(n)) activate(byName.get(n), f, fullFeatures);
// A crate the full build changes, or one whose dependencies it changes: its tests may differ between the two builds.
const needsFull = (n, seen = new Set()) => {
	if (seen.has(n)) return false;
	seen.add(n);
	return fullFeatures.has(n) || depsOf(byName.get(n)).some((d) => needsFull(d, seen));
};

// The crate a path under crates/ belongs to: the longest member directory that holds it.
function owner(p) {
	let best = null;
	for (const [name, dir] of dirOf) if ((p === dir || p.startsWith(dir + '/')) && (!best || dir.length > dirOf.get(best).length)) best = name;
	return best;
}
// Files outside their crate that a crate embeds (include_str!/include_bytes! with a ../ path): assets, NOTICE, the
// shaders a test reads, the web files a test compares with. A change there is a change to that crate.
const includes = new Map();
function rustFiles(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		if (n === 'target' || n === 'node_modules') return [];
		return statSync(p).isDirectory() ? rustFiles(p) : n.endsWith('.rs') ? [p] : [];
	});
}
for (const file of rustFiles(join(root, 'crates'))) {
	const crate = owner(relative(root, file));
	if (!crate) continue;
	for (const m of readFileSync(file, 'utf8').matchAll(/include_(?:str|bytes)!\(\s*"((?:\.\.\/)+[^"]+)"/g)) {
		const target = relative(root, resolve(dirname(file), m[1]));
		if (target.startsWith('..') || owner(target) === crate) continue;
		if (!includes.has(target)) includes.set(target, new Set());
		includes.get(target).add(crate);
	}
}

const paths = readFileSync(0, 'utf8').split('\n').map((s) => s.trim()).filter(Boolean);
const out = [];
const changed = new Map(); // crate → why
const flags = { 'generated-ts': false, web: false, licenses: false, fmtOnly: false };
const uncovered = [];
let docs = 0, scripts = 0;
const touch = (crate, why) => { if (!changed.has(crate)) changed.set(crate, why); };
for (const p of paths) {
	const whats = [];
	const crate = owner(p);
	if (crate) { touch(crate, 'changed'); whats.push(crate); }
	else if (p.startsWith('shaders/')) { touch('tonality-shaders', 'changed'); flags.web = true; whats.push('tonality-shaders, and the web app\'s generated WGSL'); }
	else if (p.startsWith('third_party/')) { touch('tonality-libraw-sys', 'changed'); whats.push('tonality-libraw-sys'); }
	else if (p === 'Cargo.toml' || p === 'Cargo.lock') { for (const q of pkgs) touch(q.name, `the workspace's ${p}`); flags.licenses = true; whats.push('every crate'); }
	else if (p === 'rustfmt.toml') { flags.fmtOnly = true; whats.push('fmt'); }
	else if (p === 'deny.toml') { flags.licenses = true; whats.push('the licences'); }
	else if (p.startsWith('web/')) { flags.web = true; if (p.startsWith('web/src/lib/generated/')) flags['generated-ts'] = true; whats.push('the web app'); }
	else if (p.startsWith('docs/') || /^[^/]+\.md$/.test(p)) { docs++; whats.push('documentation, not built'); }
	else if (p.startsWith('dev/') || p.startsWith('.github/') || /^\.[^/]+$/.test(p)) { scripts++; whats.push('scripts and CI, not built'); }
	for (const c of includes.get(p) ?? []) { touch(c, `embeds ${p}`); whats.push(`embedded by ${c}`); }
	if (whats.length === 0) { uncovered.push(p); whats.push('no gate covers it'); }
	out.push(`path\t${p}\t${whats.join('; ')}`);
}

// Every crate that depends on a changed one, transitively: its build and its tests take the change too.
const affected = new Map(changed);
const queue = [...changed.keys()];
while (queue.length) {
	const c = queue.shift();
	for (const d of dependants.get(c) ?? []) if (!affected.has(d)) { affected.set(d, `depends on ${c}`); queue.push(d); }
}
const order = pkgs.map((p) => p.name).filter((n) => affected.has(n));
for (const n of order) out.push(`crate\t${n}\t${affected.get(n)}`);
const core = order.filter((n) => !isMl(n));
const full = core.filter((n) => needsFull(n));
// The `--features` of the full pass: cargo takes `crate/feature` for the selected crates only, so the fewest of the
// selected crates' own features that between them turn on everything the full build turns on in those crates
// (`tonality/full` alone when tonality is selected; a leaf's own features when it is not).
const features = [];
{
	const wanted = new Set(full.flatMap((n) => [...(fullFeatures.get(n) ?? [])].map((f) => `${n}/${f}`)));
	const reach = (n, f) => [...activate(byName.get(n), f)].flatMap(([c, fs]) => [...fs].map((g) => `${c}/${g}`)).filter((k) => wanted.has(k));
	const candidates = [...wanted].map((k) => ({ k, covers: reach(...k.split('/')) })).sort((a, b) => b.covers.length - a.covers.length);
	const covered = new Set();
	for (const { k, covers } of candidates) {
		if (covers.every((c) => covered.has(c))) continue;
		features.push(k);
		for (const c of covers) covered.add(c);
	}
}
const ml = order.filter(isMl);
const gpu = core.filter((n) => gpuCrates.includes(n));
if (core.includes('tonality-color')) { flags['generated-ts'] = true; flags.web = true; }
out.push(`core\t${core.join(' ')}`, `full\t${full.join(' ')}`, `features\t${features.join(',')}`, `ml\t${ml.join(' ')}`, `gpu\t${gpu.join(' ')}`);
for (const f of ['generated-ts', 'web', 'licenses']) out.push(`${f}\t${flags[f] ? 1 : 0}`);

const notes = [];
if (paths.length === 0) notes.push('nothing changed: fmt alone');
else if (core.length === 0 && ml.length === 0 && !flags.web) notes.push(`no crate or web file changed${flags.fmtOnly ? ' (rustfmt.toml: fmt alone)' : ''}: fmt alone`);
if (docs) notes.push(`${docs} documentation file${docs > 1 ? 's' : ''} (docs/, *.md): not built`);
if (scripts) notes.push(`${scripts} script or CI file${scripts > 1 ? 's' : ''} (dev/, .github/, the root's dotfiles): not built`);
if (uncovered.length) notes.push(`no gate covers ${uncovered.join(', ')} (the release check's other stages may)`);
if (core.length && full.length === 0) notes.push('the full build: no affected crate has a module feature');
if (core.length && gpu.length === 0) notes.push('the software renderer: no affected crate opens a GPU');
if (core.length || ml.length || flags.web) {
	if (ml.length === 0) notes.push('tonality-ml: not affected');
	if (!flags['generated-ts']) notes.push('the generated TypeScript: tonality-color not affected');
	if (!flags.web) notes.push('the web app: nothing it is built from changed');
}
notes.push(`Clippy on the newest Rust${flags.licenses ? '' : ' and the licences'}: --all, or the release check`);
for (const n of notes) out.push(`note\t${n}`);
console.log(out.join('\n'));
