// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Every develop slider ends where the server keeps the field it sets (DESIGN.md §4, "Values kept to their range"):
// each takes its `min` and `max` from the server's table (`$lib/state/ranges.ts`, over the generated
// `$lib/generated/edit/ranges.ts`), or is listed below with why it doesn't. `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EDIT_RANGES, light, span, spanThrough, spotSize, DEVELOPED_EV } from '../src/lib/state/ranges.ts';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const src = join(web, 'src');

/** Sliders that set no field of a photo's edit, or set one their handles reach past, and why. */
const NOT_EDIT_FIELDS = {
	'gradient-size': "a radial gradient's axes, which its handles set beyond the slider",
	'gradient-roundness': "a radial gradient's axes, which its handles set beyond the slider",
	'gradient-angle': "a radial gradient's angle, which its handles turn all the way round",
	'brush-size': "the brush's, not the edit's: a stroke keeps the radius it was painted with",
	'brush-feather': "the brush's, not the edit's",
	'brush-flow': "the brush's, not the edit's",
	'mask-highlights': "a point of the layer's curve, not a field",
	'mask-shadows': "a point of the layer's curve, not a field",
	'title-size': "a timeline title's, not a photo's edit",
	'timeline-level': "a timeline piece's sound level (`VOLUME_DB`), kept by the timeline's save",
	'clip-level': "a clip's sound level (`VOLUME_DB`), kept by the clip's save",
	'clip-steady-budget': "a clip's Most enlargement (`STEADY_BUDGET`), kept by the clip's save"
};

function svelteFiles(dir) {
	return readdirSync(dir).flatMap((n) => {
		const p = join(dir, n);
		return statSync(p).isDirectory() ? svelteFiles(p) : n.endsWith('.svelte') ? [p] : [];
	});
}

/** Every `<Slider …/>` in the web app: where it is, its id, and the tag's text. */
function sliders() {
	const out = [];
	for (const file of svelteFiles(src)) {
		const text = readFileSync(file, 'utf8');
		for (const m of text.matchAll(/<Slider\b([\s\S]*?)\/>/g)) {
			const id = /\bid="([^"]+)"/.exec(m[1])?.[1];
			out.push({ file: relative(web, file), id, tag: m[1] });
		}
	}
	return out;
}

test('every slider of an edit takes its ends from the server’s table', () => {
	const all = sliders();
	assert.ok(all.length > 80, `found ${all.length} sliders`);
	const seen = new Set();
	for (const s of all) {
		assert.ok(s.id, `${s.file}: a slider without an id`);
		seen.add(s.id);
		const paths = [...s.tag.matchAll(/\bspan(?:Through)?\('([^']+)'/g)].map((m) => m[1]);
		// ColorWheel's luminance: the channels' background, or a grading wheel's.
		const either = [...s.tag.matchAll(/'([^']+)' : '([^']+)'/g)].flatMap((m) => [m[1], m[2]]);
		const named = [...paths, ...either];
		if (s.id in NOT_EDIT_FIELDS) {
			assert.equal(named.length, 0, `${s.file}: ${s.id} is listed as setting no field, yet reads the table`);
			continue;
		}
		assert.ok(named.length > 0, `${s.file}: slider ${s.id} has ends of its own; take them from $lib/state/ranges (span or spanThrough), or list it here with why`);
		assert.doesNotMatch(s.tag, /\b(min|max)=\{/, `${s.file}: slider ${s.id} sets min or max beside the table's`);
		for (const p of named) assert.ok(p in EDIT_RANGES, `${s.file}: slider ${s.id} names ${p}, which isn't in the table`);
	}
	for (const id of Object.keys(NOT_EDIT_FIELDS)) assert.ok(seen.has(id), `${id} is listed but no longer a slider`);
});

test('the sliders that show a position end on their field’s ends', () => {
	const inside = (path, v) => {
		const r = EDIT_RANGES[path];
		assert.ok(v >= r.min && v <= r.max, `${path}: ${v} is outside ${r.min}…${r.max}`);
		assert.ok(Math.min(Math.abs(v - r.min), Math.abs(v - r.max)) < 1e-9, `${path}: ${v} is not an end`);
	};
	for (const [path, s] of [['tone.contrast', light.contrast], ['tone.whiteEv', light.whites], ['tone.blackEv', light.blacks], ['spots[].radius', spotSize]]) {
		const { min, max } = spanThrough(path, s.position);
		inside(path, s.field(min));
		inside(path, s.field(max));
	}
	assert.deepEqual(spanThrough('tone.contrast', light.contrast.position), { min: -70, max: 100 });
	assert.deepEqual(spanThrough('tone.whiteEv', light.whites.position), { min: -100, max: 100 });
	assert.deepEqual(spanThrough('tone.blackEv', light.blacks.position), { min: -100, max: 100 });
	assert.deepEqual(spanThrough('spots[].radius', spotSize.position), { min: 0, max: 100 });
	// Whites and Blacks at 0 are the default points; the ends are the server's to the bit.
	assert.equal(light.whites.field(100), EDIT_RANGES['tone.whiteEv'].min);
	assert.equal(light.whites.field(-100), EDIT_RANGES['tone.whiteEv'].max);
	assert.equal(light.blacks.field(100), EDIT_RANGES['tone.blackEv'].min);
	assert.equal(light.blacks.field(-100), EDIT_RANGES['tone.blackEv'].max);
	// A developed file's Exposure shows part of a RAW's.
	assert.ok(DEVELOPED_EV <= EDIT_RANGES['exposure.ev'].max && -DEVELOPED_EV >= EDIT_RANGES['exposure.ev'].min);
	assert.deepEqual(span('saturation'), { min: -100, max: 100 });
});

test('the tone pad’s square is the table’s', () => {
	const pad = readFileSync(join(src, 'lib/ui/TonePad.svelte'), 'utf8');
	assert.match(pad, /Math\.min\(100, Math\.max\(0, /);
	for (const p of ['tone.perChannel', 'tone.toWhite']) assert.deepEqual(span(p), { min: 0, max: 100 });
});

test('the phone’s copy of the table is the same table', () => {
	const file = join(web, '..', 'contract', 'server', 'edit-ranges.json');
	if (!existsSync(file)) return;
	const phone = JSON.parse(readFileSync(file, 'utf8')).ranges;
	assert.deepEqual(Object.keys(phone).sort(), Object.keys(EDIT_RANGES).sort());
	for (const [path, r] of Object.entries(EDIT_RANGES)) assert.deepEqual(phone[path], { ...r }, path);
});
