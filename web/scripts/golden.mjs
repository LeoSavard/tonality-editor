// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Golden renders (docs/REGRESSIONS.md, "Golden renders"): a fixed set of photo exports, clip renders and a timeline
// export, each made by the server as a person would ask for it, compared with the baselines kept for this renderer,
// so that a change to the develop, an export or a video render is seen the day it happens rather than by eye later.
//
//   node web/scripts/golden.mjs <base-url> <library dir> <out dir> --baselines <dir> [--bless] [--runs N]
//                               [--only case,case] [--against <dir>] [--photos]
//
// <library dir> holds copies of IMG_3129.dng and IMG_3058.dng (dev/release/fixtures.tsv puts them in library/golden/;
// their sidecars are removed at the start, so each case starts from the edit a never-edited photo opens with), the
// server's `[video] folders` take-hlg.mov and street-sdr.mp4 (dev/release-check's video profile makes them).
// Baselines live under <dir>/<renderer>/ (renderer: `gpu`, or `software` on lavapipe), outside git: they are the
// owner's photos rendered. Each is a small 16-bit PNG (the render scaled to 768 px at most, a film's frames to 480)
// and a line in <dir>/<renderer>/baselines.json saying which commit blessed it and when.
//
// The comparison is CIEDE2000 between the render and its baseline, each pixel read as sRGB (a film's frames as
// ffmpeg converts them to RGB): a case passes when the mean ΔE and its 99th percentile are within the kind's
// tolerance (TOLERANCE below, set from the run-to-run and GPU-against-CPU spread measured in docs/REGRESSIONS.md). A
// size or a length that changed fails whatever the colours. Where it moved is the worst cell of an 8 × 8 grid, and
// how is the mean change in L*, a* and b* (lighter or darker, greener or redder, bluer or yellower); a heat map of
// the ΔE is written to <out> for every case that moved.
//
// --bless writes this run's renders as the baselines: an explicit step, for the owner, after looking at what moved
// (the commit that changes the look says so). It never runs on its own, and a missing baseline fails.
// --runs N renders every case N times and reports how far the runs differ from the first (the run-to-run spread).
// --against <dir> compares with another renderer's baselines instead (e.g. the software renderer against the GPU's).
// --photos leaves out the films: a server with no `[video] folders` (dev/release-check's software profile).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { scanned } from './video-library.mjs';

const args = process.argv.slice(2);
const flag = (name) => {
	const i = args.indexOf(name);
	if (i < 0) return undefined;
	const v = args[i + 1];
	args.splice(i, 2);
	return v;
};
const bless = args.includes('--bless');
if (bless) args.splice(args.indexOf('--bless'), 1);
const photosOnly = args.includes('--photos');
if (photosOnly) args.splice(args.indexOf('--photos'), 1);
const baselines = flag('--baselines');
const against = flag('--against');
const runs = Number(flag('--runs') ?? 1);
const only = flag('--only')?.split(',');
const [base, lib, out] = args;
if (!out || !baselines) throw new Error('usage: golden.mjs <base-url> <library dir> <out dir> --baselines <dir> [--bless] [--runs N] [--only a,b] [--against <dir>]');
mkdirSync(out, { recursive: true });

/** How far a render may move from its baseline: mean ΔE2000 and its 99th percentile (docs/REGRESSIONS.md). */
const TOLERANCE = {
	// A photo's export is a 16-bit TIFF: the GPU's develop gives the same bytes run after run.
	photo: { mean: 0.15, p99: 1.0 },
	// A film is encoded (AV1, or the GPU's HEVC) after the develop: the encoder's own choices move a few codes.
	film: { mean: 0.6, p99: 3.0 }
};

const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const get = async (path) => {
	const r = await fetch(`${base}${path}`);
	if (!r.ok) throw new Error(`GET ${path}: ${r.status} ${await r.text()}`);
	return r.json();
};

// ---------- the cases
/** The S-curve and strong exposure case's tone. */
const sCurve = [
	[0, 0],
	[0.25, 0.15],
	[0.5, 0.5],
	[0.75, 0.87],
	[1, 1]
];
/** A 9³ look LUT made here (no file is a fixture): warmer shadows, cooler highlights, a little less saturation. */
function lutText() {
	const n = 9;
	const lines = ['TITLE "golden warm-cool"', `LUT_3D_SIZE ${n}`];
	for (let b = 0; b < n; b++)
		for (let g = 0; g < n; g++)
			for (let r = 0; r < n; r++) {
				const [R, G, B] = [r, g, b].map((v) => v / (n - 1));
				const y = 0.2126 * R + 0.7152 * G + 0.0722 * B;
				const warm = 0.06 * (1 - y);
				const cool = 0.05 * y;
				const mix = (v) => y + (v - y) * 0.85;
				const c = (v) => Math.min(1, Math.max(0, v)).toFixed(6);
				lines.push(`${c(mix(R) + warm - cool)} ${c(mix(G))} ${c(mix(B) - warm + cool)}`);
			}
	return lines.join('\n') + '\n';
}

const photoEdits = {
	default: () => ({}),
	'exposure-curve': () => ({ exposure: { ev: 1.6 }, tone: { contrast: 1.35, curve: sCurve } }),
	mask: () => ({
		masks: [
			{ mask: 'gradient', amount: 100, exposure: -1.5, gradient: { kind: 'linear', from: [0.5, 0], to: [0.5, 0.55] } },
			{ mask: 'gradient', amount: 100, exposure: 0.8, saturation: 30, gradient: { kind: 'radial', centre: [0.5, 0.6], axes: [0.25, 0.18], angle: 20, feather: 60 } }
		]
	}),
	film: () => ({ film: { amount: 100, interlayer: 45 } }),
	lut: (ctx) => ({ lut: { id: ctx.lut.id, name: ctx.lut.name, amount: 100, space: 'srgb' } }),
	'crop-turn': () => ({ geometry: { rotate: 1, flip: false, angle: 4.5, vertical: 0, horizontal: 0, aspect: 0, ratio: 0, crop: { left: 0.08, top: 0.1, right: 0.9, bottom: 0.95 } } })
};
const cases = [];
for (const photo of ['IMG_3129.dng', 'IMG_3058.dng'])
	for (const [edit, change] of Object.entries(photoEdits)) cases.push({ name: `${photo.replace(/\..*/, '')}-${edit}`, kind: 'photo', photo, change });
if (!photosOnly) cases.push({ name: 'clip-hlg', kind: 'clip', clip: 'take-hlg.mov', edit: () => ({}) });
if (!photosOnly) cases.push({ name: 'clip-sdr-graded', kind: 'clip', clip: 'street-sdr.mp4', edit: (ctx) => ({ inS: 0.5, outS: 2.5, grade: { processVersion: ctx.processVersion, exposure: { ev: 0.7 }, tone: { contrast: 1.25, curve: sCurve }, saturation: -20 } }) });
if (!photosOnly) cases.push({ name: 'timeline', kind: 'timeline' });

// ---------- reading pictures: everything goes through ffmpeg to 16-bit RGB, scaled to fit `edge`
function frame(file, edge, at) {
	const seek = at === undefined ? [] : ['-ss', at.toFixed(3)];
	const probe = execFileSync('ffprobe', ['-v', 'error', '-select_streams', 'v:0', '-show_entries', 'stream=width,height', '-of', 'csv=p=0', file]).toString().trim().split('\n')[0].split(',').map(Number);
	const [w0, h0] = probe;
	const s = Math.min(1, edge / Math.max(w0, h0));
	const w = Math.max(2, Math.round((w0 * s) / 2) * 2);
	const h = Math.max(2, Math.round((h0 * s) / 2) * 2);
	const raw = execFileSync('ffmpeg', ['-v', 'error', ...seek, '-i', file, '-frames:v', '1', '-vf', `scale=${w}:${h}:flags=area`, '-f', 'rawvideo', '-pix_fmt', 'rgb48le', '-'], { maxBuffer: 1 << 28 });
	return { w, h, source: [w0, h0], px: new Uint16Array(raw.buffer, raw.byteOffset, raw.length / 2) };
}
function writePng(img, path) {
	execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb48le', '-s', `${img.w}x${img.h}`, '-i', '-', path], { input: Buffer.from(img.px.buffer, img.px.byteOffset, img.px.byteLength) });
}
function readPng(path) {
	const raw = execFileSync('ffmpeg', ['-v', 'error', '-i', path, '-f', 'rawvideo', '-pix_fmt', 'rgb48le', '-'], { maxBuffer: 1 << 28 });
	const [w, h] = execFileSync('ffprobe', ['-v', 'error', '-show_entries', 'stream=width,height', '-of', 'csv=p=0', path]).toString().trim().split(',').map(Number);
	return { w, h, px: new Uint16Array(raw.buffer, raw.byteOffset, raw.length / 2) };
}

// ---------- CIEDE2000, each pixel's code values read as sRGB
const lin = new Float64Array(65536);
for (let i = 0; i < 65536; i++) {
	const v = i / 65535;
	lin[i] = v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
}
function lab(px, i) {
	const r = lin[px[i]], g = lin[px[i + 1]], b = lin[px[i + 2]];
	const f = (t) => (t > 216 / 24389 ? Math.cbrt(t) : (24389 / 27 * t + 16) / 116);
	const x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
	const y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
	const z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
	return [116 * y - 16, 500 * (x - y), 200 * (y - z)];
}
function de2000([L1, a1, b1], [L2, a2, b2]) {
	const rad = Math.PI / 180;
	const C1 = Math.hypot(a1, b1), C2 = Math.hypot(a2, b2);
	const Cm = (C1 + C2) / 2;
	const G = 0.5 * (1 - Math.sqrt(Cm ** 7 / (Cm ** 7 + 25 ** 7)));
	const a1p = (1 + G) * a1, a2p = (1 + G) * a2;
	const C1p = Math.hypot(a1p, b1), C2p = Math.hypot(a2p, b2);
	const h = (a, b) => (a === 0 && b === 0 ? 0 : (Math.atan2(b, a) / rad + 360) % 360);
	const h1p = h(a1p, b1), h2p = h(a2p, b2);
	const dLp = L2 - L1, dCp = C2p - C1p;
	let dhp = 0;
	if (C1p * C2p !== 0) {
		dhp = h2p - h1p;
		if (dhp > 180) dhp -= 360;
		else if (dhp < -180) dhp += 360;
	}
	const dHp = 2 * Math.sqrt(C1p * C2p) * Math.sin((dhp / 2) * rad);
	const Lm = (L1 + L2) / 2, Cmp = (C1p + C2p) / 2;
	let hm = h1p + h2p;
	if (C1p * C2p !== 0) hm = Math.abs(h1p - h2p) > 180 ? (h1p + h2p + (h1p + h2p < 360 ? 360 : -360)) / 2 : (h1p + h2p) / 2;
	const T = 1 - 0.17 * Math.cos((hm - 30) * rad) + 0.24 * Math.cos(2 * hm * rad) + 0.32 * Math.cos((3 * hm + 6) * rad) - 0.2 * Math.cos((4 * hm - 63) * rad);
	const dTheta = 30 * Math.exp(-(((hm - 275) / 25) ** 2));
	const Rc = 2 * Math.sqrt(Cmp ** 7 / (Cmp ** 7 + 25 ** 7));
	const Sl = 1 + (0.015 * (Lm - 50) ** 2) / Math.sqrt(20 + (Lm - 50) ** 2);
	const Sc = 1 + 0.045 * Cmp, Sh = 1 + 0.015 * Cmp * T;
	const Rt = -Math.sin(2 * dTheta * rad) * Rc;
	return Math.sqrt((dLp / Sl) ** 2 + (dCp / Sc) ** 2 + (dHp / Sh) ** 2 + Rt * (dCp / Sc) * (dHp / Sh));
}

/** How far `b` is from `a`: mean and 99th-percentile ΔE, the worst cell of an 8 × 8 grid, the mean ΔL*, Δa*, Δb*. */
function compare(a, b) {
	if (a.w !== b.w || a.h !== b.h) return { size: `${a.w} × ${a.h} became ${b.w} × ${b.h}` };
	const n = a.w * a.h;
	const d = new Float32Array(n);
	const cells = new Float64Array(64);
	const counts = new Float64Array(64);
	let sum = 0, dl = 0, da = 0, db = 0;
	for (let p = 0; p < n; p++) {
		const A = lab(a.px, p * 3), B = lab(b.px, p * 3);
		const e = a.px[p * 3] === b.px[p * 3] && a.px[p * 3 + 1] === b.px[p * 3 + 1] && a.px[p * 3 + 2] === b.px[p * 3 + 2] ? 0 : de2000(A, B);
		d[p] = e;
		sum += e;
		dl += B[0] - A[0];
		da += B[1] - A[1];
		db += B[2] - A[2];
		const c = Math.min(7, Math.floor(((p % a.w) * 8) / a.w)) + 8 * Math.min(7, Math.floor((Math.floor(p / a.w) * 8) / a.h));
		cells[c] += e;
		counts[c]++;
	}
	const sorted = Float32Array.from(d).sort();
	let worst = 0;
	for (let c = 1; c < 64; c++) if (cells[c] / counts[c] > cells[worst] / counts[worst]) worst = c;
	const rows = ['top', 'upper', 'upper middle', 'middle', 'middle', 'lower middle', 'lower', 'bottom'];
	const cols = ['far left', 'left', 'left of centre', 'centre', 'centre', 'right of centre', 'right', 'far right'];
	return {
		mean: sum / n,
		p99: sorted[Math.min(n - 1, Math.floor(n * 0.99))],
		max: sorted[n - 1],
		worst: { cell: [worst % 8, Math.floor(worst / 8)], where: `${rows[Math.floor(worst / 8)]}, ${cols[worst % 8]}`, mean: cells[worst] / counts[worst] },
		shift: { L: dl / n, a: da / n, b: db / n },
		map: d
	};
}
function heat(cmp, img, path) {
	const px = new Uint16Array(img.w * img.h * 3);
	for (let p = 0; p < img.w * img.h; p++) {
		const v = Math.min(65535, Math.round((cmp.map[p] / 5) * 65535));
		px[p * 3] = v;
		px[p * 3 + 1] = v >> 1;
		px[p * 3 + 2] = 0;
	}
	writePng({ w: img.w, h: img.h, px }, path);
}

// ---------- rendering: a photo's export, a clip's render, a timeline's export, each as the pages ask for them
async function finished(jobId) {
	for (let i = 0; i < 1200; i++) {
		const { last } = await get(`/api/exports/${jobId}`);
		if (last?.kind === 'done') return last.data;
		if (last?.kind === 'failed') throw new Error(`the render failed: ${last.data?.message ?? JSON.stringify(last.data)}`);
		await wait(250);
	}
	throw new Error('the render took over five minutes');
}
async function download(path, to) {
	const r = await fetch(`${base}${path}`);
	if (!r.ok) throw new Error(`GET ${path}: ${r.status}`);
	writeFileSync(to, Buffer.from(await r.arrayBuffer()));
	return to;
}
const keyOf = async (path) => {
	const r = await fetch(`${base}/open?path=${encodeURIComponent(path)}`, { redirect: 'manual' });
	const at = r.headers.get('location') ?? '';
	const key = at.replace(/.*\/edit\//, '');
	if (!key || key === at) throw new Error(`no photo at ${path} (${r.status})`);
	return key;
};
/** Merged in depth: `change`'s objects into `edit`'s, its arrays and values in place of `edit`'s. */
const merged = (edit, change) => {
	const out = structuredClone(edit);
	for (const [k, v] of Object.entries(change)) out[k] = v && typeof v === 'object' && !Array.isArray(v) && out[k] && typeof out[k] === 'object' ? merged(out[k], v) : v;
	return out;
};

const ctx = {};
async function setUp() {
	ctx.caps = await get('/api/capabilities');
	ctx.renderer = ctx.caps.gpu === false || ctx.caps.adapter?.software ? 'software' : 'gpu';
	ctx.photos = {};
	ctx.opened = {};
	for (const photo of ['IMG_3129.dng', 'IMG_3058.dng']) {
		// Every case starts from the edit a never-edited photo opens with: the sidecar an earlier run (or anyone) left
		// beside the copy is taken away first. <library dir> holds copies, never the owner's photos themselves.
		rmSync(join(lib, `${photo}.xmp`), { force: true });
		const key = await keyOf(join(lib, photo));
		ctx.photos[photo] = key;
		// Kept from the first read, so a case's own change never leaks into the next.
		ctx.opened[photo] = (await get(`/api/assets/${key}/edit`)).edit;
	}
	ctx.processVersion = ctx.opened['IMG_3129.dng'].processVersion;
	if (ctx.caps.modules?.includes('luts')) {
		const r = await fetch(`${base}/api/luts?name=golden-warm-cool`, { method: 'POST', body: lutText() });
		if (!r.ok) throw new Error(`the LUT was refused: ${r.status} ${await r.text()}`);
		ctx.lut = await r.json();
	}
	if (cases.some((c) => c.kind !== 'photo' && (!only || only.includes(c.name)))) {
		await scanned(base, 2);
		const { clips } = await get('/api/video/clips');
		ctx.clips = Object.fromEntries(clips.map((c) => [c.name, c]));
		// The timeline's picture: one with its own transparency (a disc of a test pattern), made here and imported as
		// the timeline page's Import from Files does.
		const png = execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', "testsrc2=s=640x480,format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(hypot(X-320,Y-240),220),255,0)'", '-frames:v', '1', '-f', 'image2', '-c:v', 'png', '-'], { maxBuffer: 1 << 26 });
		const imported = await fetch(`${base}/api/video/imports?name=golden-${Date.now()}.png&day=2026-12-01`, { method: 'POST', headers: { 'content-type': 'image/png' }, body: png });
		if (imported.status !== 201) throw new Error(`the picture was refused: ${imported.status} ${await imported.text()}`);
		ctx.picture = (await imported.json()).key;
	}
}

async function renderPhoto(c, dir) {
	const key = ctx.photos[c.photo];
	if (c.name.endsWith('-lut') && !ctx.lut) return { skipped: 'no module luts' };
	const now = await (await fetch(`${base}/api/assets/${key}/edit`)).json();
	const edit = merged(ctx.opened[c.photo], c.change(ctx));
	const put = await fetch(`${base}/api/assets/${key}/edit`, { method: 'PUT', headers: { ...json, 'if-match': `"${now.etag}"` }, body: JSON.stringify(edit) });
	if (!put.ok) throw new Error(`the edit was refused: ${put.status} ${await put.text()}`);
	// The fields the save kept to their sliders' ranges (DESIGN.md §4, "Values kept to their range"): the render is of
	// what was kept, not of what the case sent.
	const { clamped } = await put.json();
	const { etag } = await (await fetch(`${base}/api/assets/${key}/edit`)).json();
	const r = await fetch(`${base}/api/exports`, { method: 'POST', headers: json, body: JSON.stringify({ assetKey: key, editEtag: etag, format: 'tiff', colorSpace: 'srgb', longEdge: 1024 }) });
	if (r.status !== 202 && r.status !== 200) throw new Error(`the export was refused: ${r.status} ${await r.text()}`);
	const { jobId } = await r.json();
	const done = await finished(jobId);
	const file = await download(`/api/exports/${jobId}/file`, join(dir, `${c.name}.tif`));
	return { frames: [frame(file, 768)], size: [done.width, done.height], clamped };
}

/** A film's frames at fixed times (seconds), the length it says, its size. */
function filmFrames(file, times) {
	const dur = Number(execFileSync('ffprobe', ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', file]).toString().trim());
	return { frames: times.filter((t) => t < dur - 0.05).map((t) => frame(file, 480, t)), duration: dur };
}

async function renderClip(c, dir) {
	const clip = ctx.clips?.[c.clip];
	if (!clip) throw new Error(`no clip ${c.clip}`);
	const put = await fetch(`${base}/api/video/clips/${clip.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify(c.edit(ctx)) });
	if (!put.ok) throw new Error(`the clip's edit was refused: ${put.status} ${await put.text()}`);
	const { clamped } = await put.json();
	const r = await fetch(`${base}/api/video/clips/${clip.key}/render`, { method: 'POST' });
	if (r.status !== 202) throw new Error(`the render was refused: ${r.status} ${await r.text()}`);
	const { jobId, download: at } = await r.json();
	const done = await finished(jobId);
	const file = await download(at ?? done.download ?? `/api/video/renders/${jobId}/file`, join(dir, `${c.name}.mp4`));
	const f = filmFrames(file, [0.1, 0.9, 1.7, 2.5, 3.3]);
	return { ...f, size: [done.width, done.height], clamped };
}

async function renderTimeline(c, dir) {
	const hlg = ctx.clips?.['take-hlg.mov'], sdr = ctx.clips?.['street-sdr.mp4'];
	if (!hlg || !sdr) throw new Error('the timeline needs take-hlg.mov and street-sdr.mp4');
	// Its clips' own edits are left as they came: the clip cases' grades are put back first.
	for (const k of [hlg.key, sdr.key]) await fetch(`${base}/api/video/clips/${k}/edit`, { method: 'PUT', headers: json, body: '{}' });
	const made = await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: `Golden ${Date.now()}` }) });
	const { id } = await made.json();
	const { timeline, head } = await get(`/api/video/timelines/${id}`);
	const cut = {
		...timeline,
		width: 1280,
		height: 720,
		fps_num: 30,
		fps_den: 1,
		items: [
			{ id: 'g1', key: sdr.key, in_s: 0, out_s: 3, speed: 2, fade_in: 0.4 },
			{ id: 'g2', key: hlg.key, in_s: 0.5, out_s: 3.5, fade_out: 0.8, grade: { processVersion: ctx.processVersion, exposure: { ev: -0.4 } } }
		],
		overlays: [
			{ id: 'g3', kind: 'picture', key: ctx.picture, in_s: 0, out_s: 2, at_s: 0.5, lane: 1, opacity: 0.85, transform: { x: 0.25, y: -0.2, scale: 0.35, rotation: 8 } },
			{ id: 'g4', kind: 'title', key: 'title', in_s: 0, out_s: 2.5, at_s: 1.5, lane: 2, title: { text: 'Golden render\nsecond line', style: 'lower-third', size: 0.07, colour: '#ffe08a', box: true, bold: true, align: 'leading' } },
			{ id: 'g5', kind: 'video', key: sdr.key, in_s: 1, out_s: 2.5, at_s: 2.6, lane: 1, speed: 0.5, transform: { x: -0.3, y: 0.25, scale: 0.3 }, fade_in: 0.3 }
		]
	};
	let file, done;
	try {
		const saved = await fetch(`${base}/api/video/timelines/${id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${head}"` }, body: JSON.stringify(cut) });
		if (!saved.ok) throw new Error(`the timeline was refused: ${saved.status} ${await saved.text()}`);
		const r = await fetch(`${base}/api/video/timelines/${id}/export`, { method: 'POST' });
		if (r.status !== 202) throw new Error(`the export was refused: ${r.status} ${await r.text()}`);
		const { jobId } = await r.json();
		done = await finished(jobId);
		file = await download(done.download, join(dir, `${c.name}.mp4`));
	} finally {
		await fetch(`${base}/api/video/timelines/${id}`, { method: 'DELETE' });
	}
	// Through the first clip's fade, the picture, the title, the cut to the second clip, the overlay at half speed.
	const f = filmFrames(file, [0.2, 0.9, 1.6, 2.2, 2.9, 3.6, 4.4]);
	return { ...f, size: [done.width, done.height] };
}

const render = (c, dir) => (c.kind === 'photo' ? renderPhoto(c, dir) : c.kind === 'clip' ? renderClip(c, dir) : renderTimeline(c, dir));

// ---------- the run
await setUp();
const own = join(baselines, ctx.renderer);
const from = against ?? own;
mkdirSync(own, { recursive: true });
const indexPath = join(own, 'baselines.json');
const index = existsSync(indexPath) ? JSON.parse(readFileSync(indexPath, 'utf8')) : {};
const fromIndex = existsSync(join(from, 'baselines.json')) ? JSON.parse(readFileSync(join(from, 'baselines.json'), 'utf8')) : {};
let commit = 'unknown';
try {
	commit = execFileSync('git', ['-c', 'safe.directory=*', 'rev-parse', '--short', 'HEAD'], { stdio: ['ignore', 'pipe', 'ignore'] }).toString().trim();
} catch {}

const results = [];
let failed = 0;
for (const c of cases) {
	if (only && !only.includes(c.name)) continue;
	const kind = c.kind === 'photo' ? 'photo' : 'film';
	const tol = TOLERANCE[kind];
	const started = Date.now();
	const res = { name: c.name, kind, renders: [] };
	try {
		for (let i = 0; i < runs; i++) {
			const dir = join(out, `run${i + 1}`);
			mkdirSync(dir, { recursive: true });
			const got = await render(c, dir);
			if (got.skipped) {
				res.skipped = got.skipped;
				break;
			}
			res.renders.push(got);
		}
		res.seconds = (Date.now() - started) / 1000 / Math.max(1, runs);
		if (res.skipped) {
			results.push(res);
			console.log(`skip  ${c.name}: ${res.skipped}`);
			continue;
		}
		const first = res.renders[0];
		// The run-to-run spread: every later run against the first, frame by frame.
		res.spread = { mean: 0, p99: 0 };
		for (const later of res.renders.slice(1))
			later.frames.forEach((f, j) => {
				const m = compare(first.frames[j], f);
				res.spread.mean = Math.max(res.spread.mean, m.mean ?? Infinity);
				res.spread.p99 = Math.max(res.spread.p99, m.p99 ?? Infinity);
			});
		if (bless) {
			first.frames.forEach((f, j) => writePng(f, join(own, `${c.name}.${j}.png`)));
			index[c.name] = { frames: first.frames.length, size: first.size, duration: first.duration, commit, blessed: new Date().toISOString() };
			res.status = 'blessed';
		} else if (!fromIndex[c.name]) {
			res.status = 'FAIL';
			res.why = `no baseline in ${from}: look at this run's render (${out}) and bless it (--bless)`;
		} else {
			const b = fromIndex[c.name];
			const whys = [];
			if (first.clamped?.length) whys.push(`the case's edit holds values past their sliders' ranges, kept to them when saved (${first.clamped.join(', ')}): the render is of what was kept`);
			if (JSON.stringify(b.size) !== JSON.stringify(first.size)) whys.push(`its size was ${b.size?.join(' × ')}, now ${first.size?.join(' × ')}`);
			if (b.duration !== undefined && Math.abs(b.duration - first.duration) > 0.05) whys.push(`its length was ${b.duration.toFixed(2)} s, now ${first.duration.toFixed(2)} s`);
			if (b.frames !== first.frames.length) whys.push(`it had ${b.frames} frames to compare, now ${first.frames.length}`);
			res.frames = [];
			first.frames.forEach((f, j) => {
				const p = join(from, `${c.name}.${j}.png`);
				if (!existsSync(p)) return;
				const m = compare(readPng(p), f);
				if (m.size) {
					whys.push(`frame ${j}: ${m.size}`);
					return;
				}
				const { map, ...kept } = m;
				res.frames.push({ frame: j, ...kept });
				if (m.mean > 0) heat(m, f, join(out, `${c.name}.${j}.heat.png`));
				if (m.mean > tol.mean || m.p99 > tol.p99)
					whys.push(`frame ${j} moved: mean ΔE ${m.mean.toFixed(3)} (≤ ${tol.mean}), p99 ${m.p99.toFixed(2)} (≤ ${tol.p99}), most at the ${m.worst.where} (ΔE ${m.worst.mean.toFixed(2)} there); ΔL* ${m.shift.L.toFixed(2)}, Δa* ${m.shift.a.toFixed(2)}, Δb* ${m.shift.b.toFixed(2)}`);
			});
			res.status = whys.length ? 'FAIL' : 'pass';
			res.why = whys.join('; ');
		}
	} catch (e) {
		res.status = 'FAIL';
		res.why = e.message;
	}
	if (res.status === 'FAIL') failed++;
	const worst = (res.frames ?? []).reduce((a, f) => (f.mean > (a?.mean ?? -1) ? f : a), null);
	console.log(
		`${res.status.padEnd(7)} ${c.name.padEnd(26)} ${worst ? `mean ΔE ${worst.mean.toFixed(3)} p99 ${worst.p99.toFixed(2)}` : ''}${runs > 1 && res.spread ? `  run to run: mean ${res.spread.mean.toFixed(3)} p99 ${res.spread.p99.toFixed(2)}` : ''}  ${(res.seconds ?? 0).toFixed(1)} s${res.why ? `  ${res.why}` : ''}`
	);
	results.push({ ...res, renders: undefined });
}
if (bless) writeFileSync(indexPath, JSON.stringify(index, null, 1));
// The photos and clips put back as they opened, so a run leaves the library as it found it.
for (const [photo, key] of Object.entries(ctx.photos)) {
	const now = await (await fetch(`${base}/api/assets/${key}/edit`)).json();
	await fetch(`${base}/api/assets/${key}/edit`, { method: 'PUT', headers: { ...json, 'if-match': `"${now.etag}"` }, body: JSON.stringify(ctx.opened[photo]) });
}
for (const clip of Object.values(ctx.clips ?? {})) await fetch(`${base}/api/video/clips/${clip.key}/edit`, { method: 'PUT', headers: json, body: '{}' });

const lines = [`# Golden renders (${ctx.renderer}${against ? `, against ${against}` : ''})`, '', `Commit ${commit}; ${runs} run(s) a case; tolerance: photos mean ΔE ≤ ${TOLERANCE.photo.mean}, p99 ≤ ${TOLERANCE.photo.p99}; films mean ≤ ${TOLERANCE.film.mean}, p99 ≤ ${TOLERANCE.film.p99}.`, '', '| Case | Result | Worst frame: mean ΔE | p99 | max | Where | ΔL* Δa* Δb* | Run to run (mean, p99) | Seconds | Why |', '|---|---|---|---|---|---|---|---|---|---|'];
for (const r of results) {
	const w = (r.frames ?? []).reduce((a, f) => (f.mean > (a?.mean ?? -1) ? f : a), null);
	lines.push(`| ${r.name} | ${r.skipped ? 'skipped' : r.status} | ${w ? w.mean.toFixed(3) : ''} | ${w ? w.p99.toFixed(2) : ''} | ${w ? w.max.toFixed(2) : ''} | ${w && w.mean > 0 ? w.worst.where : ''} | ${w ? `${w.shift.L.toFixed(2)} ${w.shift.a.toFixed(2)} ${w.shift.b.toFixed(2)}` : ''} | ${r.spread && runs > 1 ? `${r.spread.mean.toFixed(3)}, ${r.spread.p99.toFixed(2)}` : ''} | ${(r.seconds ?? 0).toFixed(1)} | ${r.why ?? r.skipped ?? ''} |`);
}
writeFileSync(join(out, 'golden.md'), lines.join('\n') + '\n');
writeFileSync(join(out, 'golden.json'), JSON.stringify({ renderer: ctx.renderer, commit, runs, tolerance: TOLERANCE, results }, null, 1));
console.log(`${results.length} cases, ${failed} failed; report: ${join(out, 'golden.md')}`);
process.exit(failed ? 1 : 0);
