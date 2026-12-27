// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor's pure parts (src/lib/editor/*.ts) under Node's own test runner: `npm test`. Node strips the types.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FIT, insideQuad, placeOnCanvas, zoomAround, zoomStep, MAX_ZOOM, sharpEdge, visibleRegion, holds } from '../src/lib/editor/viewport.ts';
import { actionFor, SHORTCUTS } from '../src/lib/editor/keys.ts';
import { saveStatus, retryDelay, mayKeepAlive } from '../src/lib/editor/save-status.ts';
import { chooseSource } from '../src/lib/editor/retouch.ts';
import { cameraLine, fNumber, histogramFromHeader, middleEllipsis } from '../src/lib/editor/photo-info.ts';
import { GROUPS, TOOLS, groupOf, subtitle, toolById } from '../src/lib/editor/catalog.ts';
import { backHref, backLabel, backQuery } from '../src/lib/editor/back.ts';
import { pathIn, placeIn } from '../src/lib/editor/photo-list.ts';
import { sentence } from '../src/lib/errors.ts';
import { tiles, bandThresholds, BAND_NOISE, CHROMA_NOISE, TILE, MARGIN } from '../src/lib/gpu/denoise-plan.ts';
import { samples, colourFit, curveFrom, gradeWeights, oklab, withDefaultLook, withLookOf, forComparing, putLook, GRADE_CHROMA, bandStats, bandUpdate, bandWeights, BAND_NAMES, matchCamera } from '../src/lib/editor/match-camera.ts';

// ---------- errors as sentences

test('a server error becomes a sentence that keeps its own words', () => {
	assert.equal(sentence({ status: 422, message: 'LibRaw: Unsupported file format or not RAW file' }), "LibRaw, which reads RAW files, can't read this one: Unsupported file format or not RAW file");
	assert.match(sentence(new TypeError('Failed to fetch')), /didn't answer/);
	assert.match(sentence({ status: 503, message: 'busy' }), /^The server ran into a problem \(503\): busy$/);
	assert.equal(sentence('plain words'), 'plain words');
});

// ---------- viewport

test('at fit the picture is centred and as large as the canvas allows', () => {
	const r = placeOnCanvas([3000, 2000], [1500, 1500], FIT);
	assert.equal(r.fit, 0.5);
	assert.deepEqual([r.x, r.y, r.w, r.h], [0, 250, 1500, 1000]);
});

test('zooming keeps the point under the finger where it is', () => {
	const canvas = [1000, 800];
	const at = { x: 700, y: 300 };
	const v = zoomAround(at, 2, canvas, FIT);
	const before = placeOnCanvas([1000, 800], canvas, FIT);
	const after = placeOnCanvas([1000, 800], canvas, v);
	const u = (at.x - before.x) / before.w;
	assert.ok(Math.abs(after.x + u * after.w - at.x) < 1e-9);
});

test('zoom is clamped, and back at fit the pan goes too', () => {
	assert.equal(zoomAround({ x: 0, y: 0 }, 100, [10, 10], FIT).zoom, MAX_ZOOM);
	assert.deepEqual(zoomAround({ x: 3, y: 9 }, 0.5, [10, 10], { zoom: 4, panX: 7, panY: -2 }), FIT);
});

test('a point is inside the straightened outline or not, whichever way it winds', () => {
	const square = [[0, 0], [1, 0], [1, 1], [0, 1]];
	assert.ok(insideQuad(square, [0.5, 0.5]));
	assert.ok(insideQuad([...square].reverse(), [0.5, 0.5]));
	assert.ok(!insideQuad(square, [1.2, 0.5]));
});

// ---------- keys

test('each shortcut does what the list says', () => {
	const s = { sheetOpen: false, picking: false };
	assert.equal(actionFor({ key: 'z', metaKey: true }, s), 'undo');
	assert.equal(actionFor({ key: 'Z', ctrlKey: true, shiftKey: true }, s), 'redo');
	assert.equal(actionFor({ key: 's', ctrlKey: true }, s), 'save');
	assert.equal(actionFor({ key: 'v', metaKey: true }, s), 'paste');
	assert.equal(actionFor({ key: 'V', ctrlKey: true, shiftKey: true }, s), null, '⇧⌘V is the browser’s');
	assert.equal(actionFor({ key: '\\' }, s), 'before');
	assert.equal(actionFor({ key: 'e' }, s), 'export');
	assert.equal(actionFor({ key: 'r' }, s), 'crop');
	assert.equal(actionFor({ key: 'j' }, s), 'clipping');
	assert.equal(actionFor({ key: 'z' }, s), 'detail');
	assert.equal(actionFor({ key: 'e', metaKey: true }, s), null, '⌘E is the browser’s');
	assert.equal(actionFor({ key: 'x' }, s), null);
	assert.ok(SHORTCUTS.some(([k]) => k.includes('⌘S')));
});

test('← → and [ ] step through the photos; ⌘[, ⌥← and ⇧→ are left alone', () => {
	const s = { sheetOpen: false, picking: false };
	assert.equal(actionFor({ key: 'ArrowLeft' }, s), 'previous');
	assert.equal(actionFor({ key: 'ArrowRight' }, s), 'next');
	assert.equal(actionFor({ key: '[' }, s), 'previous');
	assert.equal(actionFor({ key: ']' }, s), 'next');
	assert.equal(actionFor({ key: '[', altKey: true, ctrlKey: true }, s), 'previous', 'typed with AltGr on a French Canadian keyboard');
	assert.equal(actionFor({ key: '[', metaKey: true }, s), null, '⌘[ is the browser’s back');
	assert.equal(actionFor({ key: 'ArrowLeft', altKey: true }, s), null, '⌥← is the browser’s back');
	assert.equal(actionFor({ key: 'ArrowRight', shiftKey: true }, s), null);
	assert.ok(SHORTCUTS.some(([k]) => k.includes('[ ]')));
});

test('+ and − zoom in and out a step, 0 goes back to fit; with ⌘ or Ctrl they are the browser’s', () => {
	const s = { sheetOpen: false, picking: false };
	assert.equal(actionFor({ key: '+', shiftKey: true }, s), 'zoom-in');
	assert.equal(actionFor({ key: '=' }, s), 'zoom-in');
	assert.equal(actionFor({ key: '-' }, s), 'zoom-out');
	assert.equal(actionFor({ key: '0' }, s), 'zoom-fit');
	assert.equal(actionFor({ key: '=', ctrlKey: true }, s), null);
	assert.equal(actionFor({ key: '0', metaKey: true }, s), null);
	assert.ok(SHORTCUTS.some(([k]) => k.includes('+')) && SHORTCUTS.some(([k]) => k === '0'), 'the sheet lists them');
});

test('a zoom step goes to the next stop past the scale shown, and − ends at fit', () => {
	// At fit the photo is shown at 25 %: + goes to a third, 50 %, 100 %, then −  back down, and fit at the bottom.
	const fit = 0.25;
	let z = 1;
	const seen = [];
	for (let i = 0; i < 3; i++) seen.push(Math.round((z = zoomStep(z, fit, 1)) * fit * 1000) / 10);
	assert.deepEqual(seen, [33.3, 50, 66.7]);
	assert.equal(zoomStep(z, fit, -1) * fit, 0.5);
	assert.equal(zoomStep(1.2, fit, -1), 1, 'below the first stop is fit');
	assert.equal(zoomStep(1, 0.62, 1) * 0.62, 1, 'a stop just past fit is skipped: each press shows');
	assert.equal(zoomStep(MAX_ZOOM, fit, 1), MAX_ZOOM, 'never past the most');
	// A photo shown larger than its pixels at fit (a small one on a big screen): the stops above fit only.
	assert.equal(zoomStep(1, 2.5, 1) * 2.5, 3);
});

test('Escape closes a sheet first, then puts a picker away, else does nothing', () => {
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: true, picking: true }), 'close');
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: false, picking: true }), 'stop-picking');
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: false, picking: false }), null);
});

// ---------- the way back, and the previous and next photo

test('the way back is the page that opened the photo, else the photos, never the chooser', () => {
	const at = (q) => new URL(`http://x/edit/abc${q}`);
	assert.equal(backHref(at('')), '/');
	assert.equal(backHref(at(''), true), '/photos', 'with module video, Home is the Photos/Videos chooser');
	assert.equal(backHref(at('?back=%2Fphotos%23folders'), true), '/photos#folders');
	assert.equal(backHref(at('?back=%2Fvideos%2Fk1')), '/videos/k1');
	assert.equal(backHref(at('?back=%2F%2Fevil.example'), true), '/photos', 'another site is refused');
	assert.equal(backLabel('/photos#folders'), 'Back to the folder');
	assert.equal(backLabel('/photos'), 'Back to the photos');
	assert.equal(backLabel('/videos/k1'), 'Back to the clip');
	assert.equal(backLabel('/videos/timelines/p1'), 'Back to the timeline');
	assert.equal(backQuery(at('?back=%2Fphotos&server')), '?back=%2Fphotos', 'only the way back goes on to the next photo');
	assert.equal(backQuery(at('')), '');
});

test('a photo is found in its list by key, a folder’s by name until its key is known', () => {
	const recent = { items: [{ key: 'a', name: 'A.dng' }, { key: 'b', name: 'B.dng' }] };
	assert.equal(placeIn(recent, ['b~copy', 'b']), 1, 'a virtual copy is its photo’s place');
	assert.equal(placeIn(recent, ['c'], 'B.dng'), -1, 'outside a folder, a name alone is not enough');
	const folder = { folder: { root: 0, dir: '2025/phone' }, items: [{ name: 'A.dng' }, { name: 'B.dng', key: 'b' }, { name: 'C.dng' }] };
	assert.equal(placeIn(folder, ['b'], 'B.dng'), 1);
	assert.equal(placeIn(folder, ['c'], 'C.dng'), 2);
	assert.equal(placeIn(folder, ['z'], 'Z.dng'), -1);
	assert.equal(pathIn(folder.folder, 'C.dng'), '2025/phone/C.dng');
	assert.equal(pathIn({ dir: '' }, 'C.dng'), 'C.dng');
});

// ---------- saving

const base = { readOnly: false, write: 'ok', dirty: false, saving: false, failed: null };

test('saved, unsaved and saving read as such, and only unsaved offers to save now', () => {
	assert.equal(saveStatus(base).text, 'Saved');
	assert.equal(saveStatus({ ...base, dirty: true }).kind, 'unsaved');
	assert.equal(saveStatus({ ...base, dirty: true }).action, 'save');
	assert.equal(saveStatus({ ...base, dirty: true, saving: true }).text, 'Saving…');
	assert.equal(saveStatus(base).action, null);
});

test('a failed save says so, keeps the edit, and offers to try again', () => {
	const s = saveStatus({ ...base, dirty: true, failed: 'HTTP 500', retryIn: 8 });
	assert.equal(s.kind, 'failed');
	assert.equal(s.action, 'retry');
	assert.match(s.detail, /kept on this device/);
	assert.match(s.detail, /again in 8 s/);
	assert.match(saveStatus({ ...base, dirty: true, failed: 'offline', offline: true }).detail, /network is back/);
});

test('a read-only mount and a refused permission are told apart, and neither blames the person', () => {
	const ro = saveStatus({ ...base, write: 'read-only', dirty: true });
	const denied = saveStatus({ ...base, write: 'denied', dirty: true });
	assert.equal(ro.text, 'Kept on this device');
	assert.match(ro.detail, /mounted read-only/);
	assert.match(denied.detail, /may not write/);
	assert.doesNotMatch(ro.detail, /permission|access to it/);
	assert.equal(saveStatus({ ...base, readOnly: true }).kind, 'read-only');
});

test('retries back off to a minute, and a large edit is not sent with keepalive', () => {
	assert.deepEqual([1, 2, 3, 4, 9].map(retryDelay), [2, 4, 8, 16, 60]);
	assert.ok(mayKeepAlive(10_000));
	assert.ok(!mayKeepAlive(70_000));
});

// ---------- retouch

test('a heal takes from the place most like the target, inside the picture', () => {
	const [w, h] = [200, 100];
	// Left half dark, right half bright; the target sits in the dark half.
	const lum = Float32Array.from({ length: w * h }, (_, i) => ((i % w) < 100 ? 0 : 5));
	const [x, y] = chooseSource(lum, [w, h], [0.25, 0.5], 0.03);
	assert.ok(x < 0.5, `took from the dark side (${x.toFixed(2)})`);
	assert.ok(x > 0 && x < 1 && y > 0 && y < 1);
});

// ---------- photo info

test('the source a heal takes from is chosen as the server chooses it (tonality_engine::retouch::choose_source)', () => {
	// The same synthetic luminance and the same answers as the Rust test `the_source_chosen_is_the_browsers`.
	const [w, h] = [96, 64];
	const lum = new Float32Array(w * h);
	for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) lum[y * w + x] = ((x * x * 31 + y * 17 + x * y * 7) % 101) / 10;
	assert.deepEqual(chooseSource(lum, [w, h], [0.5, 0.5], 0.03), [0.5, 0.33799999999999997]);
	assert.deepEqual(chooseSource(lum, [w, h], [0.25, 0.6], 0.05), [0.22152990503872272, 0.7593777613376963]);
	assert.deepEqual(chooseSource(lum, [w, h], [0.8, 0.3], 0.02), [0.8695466594928131, 0.27204754312892776]);
	assert.deepEqual(chooseSource(lum, [w, h], [0.1, 0.1], 0.04), [0.10000000000000002, 0.31600000000000006]);
});

test('the camera line skips what the file didn’t record', () => {
	assert.equal(cameraLine({ make: 'Nikon', model: 'D5', iso: 800, shutterS: 1 / 250, aperture: 2.8 }), 'Nikon D5 · ISO 800 · 1/250 · f/2.8');
	assert.equal(cameraLine({ iso: 0, shutterS: 0, aperture: 0 }), '');
	// As the file stores them (an iPhone's 2.7988281 and 1.78), written as photographers write them.
	assert.equal(cameraLine({ make: 'Apple', model: 'iPhone', iso: 125, shutterS: 1 / 121, aperture: 2.7988281 }), 'Apple iPhone · ISO 125 · 1/121 · f/2.8');
	assert.equal(fNumber(1.78), 'f/1.8');
	assert.equal(fNumber(4), 'f/4');
	assert.equal(fNumber(11.3137), 'f/11');
	assert.equal(cameraLine({ iso: 100, shutterS: 2.5, aperture: 0 }), 'ISO 100 · 2.5s');
	assert.equal(cameraLine({ iso: 100, shutterS: 1.3333333, aperture: 0 }), 'ISO 100 · 1.3s');
});

test('a long file name keeps its start and its extension', () => {
	assert.equal(middleEllipsis('_D5N3075.NEF', 20), '_D5N3075.NEF');
	const short = middleEllipsis('a-very-long-file-name-from-a-phone.HEIC', 16);
	assert.equal(short.length, 16);
	assert.ok(short.endsWith('.HEIC'));
});

test('the server’s histogram header is read, and a wrong length refused', () => {
	const v = new Uint32Array(1026);
	v[1024] = 7;
	v[800] = 3;
	const b64 = Buffer.from(v.buffer).toString('base64');
	const h = histogramFromHeader(b64);
	assert.equal(h.clippedHigh, 7);
	assert.equal(h.total, 3);
	assert.equal(histogramFromHeader(Buffer.from('xx').toString('base64')), null);
});

// ---------- the catalogue

test('every tool is in exactly one group, and a group of several has a subtitle naming them', () => {
	for (const t of TOOLS) assert.equal(GROUPS.filter((g) => g.tools.includes(t.id)).length, 1, t.id);
	assert.equal(groupOf('wb').id, 'colour');
	assert.equal(subtitle(GROUPS.find((g) => g.id === 'colour')), 'White balance, Mixer, Colour grading, LUT');
	assert.equal(subtitle(GROUPS.find((g) => g.id === 'crop')), '');
	assert.equal(toolById('detail').group, 'detail');
});

test('the groups are in the owner’s order: crop, light, colour first', () => {
	assert.deepEqual(GROUPS.map((g) => g.id), ['crop', 'rendering', 'light', 'colour', 'effects', 'detail', 'lens', 'masks', 'history']);
});

// ---- Match the camera (src/lib/editor/match-camera.ts), on images made to a known answer

/** OKLab → linear sRGB (Ottosson's inverse), for building a "camera" image from a render. */
function fromOklab([L, a, b]) {
	const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
	const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
	const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
	return [4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s];
}
const enc = (v) => Math.round(255 * Math.min(1, Math.max(0, v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055)));
/** A render of soft colours at every lightness, and the camera's version of each pixel from `f` (OKLab → OKLab). */
function pair(f, w = 96, h = 64) {
	const r = new Uint8ClampedArray(w * h * 4), c = new Uint8ClampedArray(w * h * 4);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) {
			// Soft enough that the camera's version stays inside sRGB: a clipped pixel would bias the fit, as it does a real one.
			const L = 0.2 + (0.74 * x) / w, hue = (2 * Math.PI * y) / h, C = 0.01 + 0.03 * ((x * 7 + y * 3) % 11) / 11;
			const lab = [L, C * Math.cos(hue), C * Math.sin(hue)];
			const i = (y * w + x) * 4;
			fromOklab(lab).forEach((v, k) => (r[i + k] = enc(v)));
			fromOklab(f(lab)).forEach((v, k) => (c[i + k] = enc(v)));
			r[i + 3] = c[i + 3] = 255;
		}
	return [{ w, h, data: r }, { w, h, data: c }];
}

test('match the camera: the colour fit finds a known saturation and three known wheels', () => {
	const k = 1.25, g = [[0.012, 0.02], [0.004, -0.006], [-0.015, -0.03]];
	const [render, camera] = pair(([L, a, b]) => {
		const w = gradeWeights(L);
		return [L, k * a + w[0] * g[0][0] + w[1] * g[1][0] + w[2] * g[2][0], k * b + w[0] * g[0][1] + w[1] * g[1][1] + w[2] * g[2][1]];
	});
	const f = colourFit(samples(render, camera));
	assert.ok(Math.abs(f.k - k) < 0.03, `k ${f.k}`);
	f.g.forEach((gi, i) => assert.ok(Math.hypot(gi[0] - g[i][0], gi[1] - g[i][1]) < GRADE_CHROMA * 0.05, `wheel ${i}: ${gi} for ${g[i]}`));
});

/** A render of stronger colours than `pair`'s (chroma 0.05–0.10), every hue, mid lightness: what the bands measure. */
function pairStrong(f, w = 120, h = 90) {
	const r = new Uint8ClampedArray(w * h * 4), c = new Uint8ClampedArray(w * h * 4);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) {
			const L = 0.45 + (0.3 * x) / w, hue = (2 * Math.PI * y) / h, C = 0.05 + (0.05 * ((x * 5 + y) % 9)) / 9;
			const lab = [L, C * Math.cos(hue), C * Math.sin(hue)];
			const i = (y * w + x) * 4;
			fromOklab(lab).forEach((v, k) => (r[i + k] = enc(v)));
			fromOklab(f(lab)).forEach((v, k) => (c[i + k] = enc(v)));
			r[i + 3] = c[i + 3] = 255;
		}
	return [{ w, h, data: r }, { w, h, data: c }];
}

test('match the camera: the bands find a turn and a boost given to blues alone', () => {
	// The camera turns blues by up to 0.12 rad and gives them up to 30 % more chroma, by the blue band's own weight.
	const blue = (h) => {
		const [i, wi, j, wj] = bandWeights(h);
		return (i === 5 ? wi : 0) + (j === 5 ? wj : 0);
	};
	const [render, camera] = pairStrong(([L, a, b]) => {
		const h = Math.atan2(b, a), C = Math.hypot(a, b), w = blue(h);
		const h2 = h + 0.12 * w, C2 = C * (1 + 0.3 * w);
		return [L, C2 * Math.cos(h2), C2 * Math.sin(h2)];
	});
	const st = bandStats(samples(render, camera));
	assert.ok(st[5].dh > 0.05 && st[5].ratio > 1.1, `blue ${JSON.stringify(st[5])}`);
	assert.ok(Math.abs(st[0].dh) < 0.01 && Math.abs(st[0].ratio - 1) < 0.03, `red ${JSON.stringify(st[0])}`);
	const zero = { hue: 0, saturation: 0, luminance: 0 };
	const mixer = Object.fromEntries(BAND_NAMES.map((n) => [n, { ...zero }]));
	const m = bandUpdate(mixer, st);
	assert.equal(m.scene, true);
	assert.ok(m.blue.hue > 5 && m.blue.saturation > 5, JSON.stringify(m.blue));
	assert.ok(Math.abs(m.red.hue) <= 1 && Math.abs(m.red.saturation) <= 2, JSON.stringify(m.red));
});

test('match the camera: the whole fit runs to its end in a bounded number of renders', async () => {
	// A stand-in renderer that always returns the camera's own picture: nothing can be closer, so nothing is changed
	// beyond what the fit always writes, and the search still visits every step.
	const [, camera] = pairStrong((lab) => lab, 60, 40);
	const start = { whiteBalance: { mode: 'asShot' }, exposure: { ev: 0 }, tone: { curve: [[0, 0], [1, 1]], contrast: 1 }, saturation: 0, mixer: Object.fromEntries(BAND_NAMES.map((n) => [n, { hue: 0, saturation: 0, luminance: 0 }])) };
	const res = await matchCamera(start, camera, async () => camera);
	assert.ok(res.renders <= 32, `renders ${res.renders}`);
	assert.ok(res.after <= res.before + 1e-9, `${res.before} → ${res.after}`);
	assert.ok(!res.edit.vibrance && !res.edit.tone.gamutMap, JSON.stringify(res.edit.tone));
});

test('match the camera: nothing to fit is found as nothing', () => {
	const [render, camera] = pair((lab) => lab);
	const f = colourFit(samples(render, camera));
	assert.ok(Math.abs(f.k - 1) < 0.01 && f.g.every(([a, b]) => Math.hypot(a, b) < 0.002), JSON.stringify(f));
});

test('match the camera: the tone curve takes the render’s luminance to the camera’s, rising, black and white kept', () => {
	// The camera's lightness as a power of the render's: a curve that darkens the shadows and keeps the ends.
	const [render, camera] = pair(([L, a, b]) => [L ** 1.3, a, b]);
	const s = samples(render, camera);
	const curve = curveFrom(s);
	assert.deepEqual(curve[0], [0, 0]);
	assert.deepEqual(curve[curve.length - 1], [1, 1]);
	for (let i = 1; i < curve.length; i++) assert.ok(curve[i][0] > curve[i - 1][0] && curve[i][1] >= curve[i - 1][1], JSON.stringify(curve));
	// Each inner point where the camera has it, within what 8-bit images and medians allow.
	const want = (x) => {
		const near = s.filter((p) => Math.abs(p.xr - x) < 0.01).map((p) => p.xc).sort((a, b) => a - b);
		return near[near.length >> 1];
	};
	for (const [x, y] of curve.slice(1, -1)) assert.ok(Math.abs(y - want(x)) < 0.02, `point ${x} → ${y}, camera ${want(x)}`);
});

test('match the camera: only the look changes; crop, lens, masks and the rest are kept', () => {
	const edit = { whiteBalance: { mode: 'custom', temperatureK: 4000, tint: 9 }, exposure: { ev: 1 }, tone: { curve: [[0, 0], [1, 1]], contrast: 1.4 }, saturation: 30, presence: { clarity: 40 }, geometry: { angle: 2 }, lens: { profile: 'x' }, masks: [{ name: 'm' }], detail: { sharpenAmount: 20 } };
	const defaults = { whiteBalance: { mode: 'asShot', temperatureK: 5000, tint: 0 }, exposure: { ev: 0 }, tone: { curve: [[0, 0], [1, 1]], contrast: 1.19 }, saturation: 0 };
	const start = withDefaultLook(edit, defaults);
	assert.equal(start.whiteBalance.mode, 'asShot');
	assert.equal(start.exposure.ev, 0);
	assert.equal(start.presence, undefined);
	assert.deepEqual(start.geometry, { angle: 2 });
	const probe = forComparing(start);
	assert.equal(probe.geometry, undefined);
	assert.deepEqual(probe.masks, []);
	const fitted = { ...start, saturation: 27, colorGrading: { highlights: { hue: 246, saturation: 64, luminance: 0 } } };
	const out = withLookOf(edit, fitted);
	assert.equal(out.saturation, 27);
	assert.equal(out.colorGrading.highlights.hue, 246);
	assert.deepEqual(out.geometry, { angle: 2 });
	assert.deepEqual(out.masks, [{ name: 'm' }]);
	assert.deepEqual(out.detail, { sharpenAmount: 20 });
	assert.equal(out.presence, undefined);	// Into a live edit, in place: the same result.
	const live = structuredClone(edit);
	putLook(live, fitted);
	assert.deepEqual(live, out);
});

test('match the camera: OKLab of white is (1, 0, 0)', () => {
	const [L, a, b] = oklab(1, 1, 1);
	assert.ok(Math.abs(L - 1) < 1e-4 && Math.abs(a) < 1e-4 && Math.abs(b) < 1e-4);
});

// ---- The preview's noise reduction (src/lib/gpu/denoise-plan.ts)

test('denoise tiles cover every pixel of the proxy once, each read with its margin clipped to the image', () => {
	for (const [w, h] of [[2560, 1707], [768, 768], [100, 3000], [1, 1]]) {
		const seen = new Uint8Array(w * h);
		for (const t of tiles(w, h)) {
			assert.ok(t.rx <= t.x && t.ry <= t.y && t.rx + t.rw >= t.x + t.w && t.ry + t.rh >= t.y + t.h, 'the read holds the tile');
			assert.ok(t.rx >= 0 && t.ry >= 0 && t.rx + t.rw <= w && t.ry + t.rh <= h, 'the read stays in the image');
			assert.ok(t.w <= TILE && t.h <= TILE && t.rw <= TILE + 2 * MARGIN && t.rh <= TILE + 2 * MARGIN, 'the working textures hold it');
			// Inside the image, the margin is whole on every side.
			if (t.x > 0) assert.equal(t.x - t.rx, MARGIN);
			if (t.y > 0) assert.equal(t.y - t.ry, MARGIN);
			for (let y = t.y; y < t.y + t.h; y++) for (let x = t.x; x < t.x + t.w; x++) seen[y * w + x]++;
		}
		assert.ok(seen.every((v) => v === 1), `${w}×${h}: every pixel once`);
	}
	// The margin covers the five bands' reach, 2·(1 + 2 + 4 + 8 + 16).
	assert.ok(MARGIN >= 2 * (2 ** BAND_NOISE.length - 1));
});

test('denoise thresholds are the worker’s: 3 σ·band for luminance, 4·chroma/100 σ·band·2.45 for chroma', () => {
	const [a, b] = bandThresholds(0.02, 50, 1);
	assert.ok(Math.abs(a - 3 * 0.02 * BAND_NOISE[1]) < 1e-12);
	assert.ok(Math.abs(b - 2 * 0.02 * BAND_NOISE[1] * CHROMA_NOISE) < 1e-12);
	assert.deepEqual(bandThresholds(0.02, 0, 0)[1], 0);
	assert.ok(Math.abs(bandThresholds(0.02, 400, 0)[1] - 4 * 0.02 * BAND_NOISE[0] * CHROMA_NOISE) < 1e-12, 'chroma clamped at 100');
});

test('without WebGPU, a sharper render of the part on screen is asked for only once zoomed past the screen-sized one', () => {
	assert.equal(sharpEdge(1400, 1400), 0, 'at fit, the screen-sized render is enough');
	assert.equal(sharpEdge(1600, 1400), 0, 'a little past it still is');
	assert.equal(sharpEdge(1700, 1400), 2048);
	assert.equal(sharpEdge(3000, 1400), 3072);
	assert.equal(sharpEdge(20000, 1400), 4096, 'never past the largest size');
	assert.equal(sharpEdge(5000, 4096), 0, 'nothing sharper to ask for');
	// A picture of 2000 × 1000 canvas pixels on a 1000 × 500 canvas, its middle shown.
	const { seen, wanted } = visibleRegion({ x: -500, y: -250, w: 2000, h: 1000 }, [1000, 500], 0.1);
	assert.deepEqual(seen, [0.25, 0.25, 0.75, 0.75]);
	assert.deepEqual(wanted.map((v) => +v.toFixed(3)), [0.2, 0.2, 0.8, 0.8]);
	assert.ok(holds(wanted, seen) && !holds(seen, wanted));
	const edge = visibleRegion({ x: 0, y: 0, w: 2000, h: 1000 }, [1000, 500]);
	assert.deepEqual(edge.wanted.slice(0, 2), [0, 0], 'clamped to the picture');
});
