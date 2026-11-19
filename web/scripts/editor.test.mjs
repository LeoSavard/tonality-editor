// SPDX-License-Identifier: Apache-2.0
// The editor's pure parts (src/lib/editor/*.ts) under Node's own test runner: `npm test`. Node strips the types.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { FIT, insideQuad, placeOnCanvas, zoomAround, MAX_ZOOM } from '../src/lib/editor/viewport.ts';
import { actionFor, SHORTCUTS } from '../src/lib/editor/keys.ts';
import { saveStatus, retryDelay, mayKeepAlive } from '../src/lib/editor/save-status.ts';
import { chooseSource } from '../src/lib/editor/retouch.ts';
import { cameraLine, histogramFromHeader, middleEllipsis } from '../src/lib/editor/photo-info.ts';
import { GROUPS, TOOLS, groupOf, subtitle, toolById } from '../src/lib/editor/catalog.ts';
import { sentence } from '../src/lib/errors.ts';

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
	assert.equal(actionFor({ key: '\\' }, s), 'before');
	assert.equal(actionFor({ key: 'e' }, s), 'export');
	assert.equal(actionFor({ key: 'r' }, s), 'crop');
	assert.equal(actionFor({ key: 'j' }, s), 'clipping');
	assert.equal(actionFor({ key: 'z' }, s), 'detail');
	assert.equal(actionFor({ key: 'e', metaKey: true }, s), null, '⌘E is the browser’s');
	assert.equal(actionFor({ key: 'x' }, s), null);
	assert.ok(SHORTCUTS.some(([k]) => k.includes('⌘S')));
});

test('Escape closes a sheet first, then puts a picker away, else does nothing', () => {
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: true, picking: true }), 'close');
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: false, picking: true }), 'stop-picking');
	assert.equal(actionFor({ key: 'Escape' }, { sheetOpen: false, picking: false }), null);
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

test('the camera line skips what the file didn’t record', () => {
	assert.equal(cameraLine({ make: 'Nikon', model: 'D5', iso: 800, shutterS: 1 / 250, aperture: 2.8 }), 'Nikon D5 · ISO 800 · 1/250 · f/2.8');
	assert.equal(cameraLine({ iso: 0, shutterS: 0, aperture: 0 }), '');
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
	assert.deepEqual(GROUPS.map((g) => g.id), ['crop', 'light', 'colour', 'effects', 'detail', 'lens', 'masks', 'history']);
});
