// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's edits (src/lib/modules/video/cut/model.ts), as the phone makes them: its CutTests (ProjectTests,
// OverlayTests, SpeedFadeTests), ported to the web's model, and the page's own (several moved or removed at once, a
// title restyled, a transform and an opacity kept only where they change something), under Node's own test runner:
// `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { add, duration, framesOf, length, locate, move, removeAt, shown, split, starts, storyline, trim } from '../src/lib/modules/video/storyline.ts';
import { LEVEL_DB, OFF, heard, moved, pieceLevel } from '../src/lib/modules/video/cut/gain.ts';
import { itemFrames, layers, sounds, totalSeconds } from '../src/lib/modules/video/cut/compose.ts';
import { before, blocks, layout, wires } from '../src/lib/modules/video/cut/tracks/layout.ts';
import {
	addOverlay,
	addPicture,
	addSound,
	addTitle,
	compactLanes,
	endOf,
	frameFor,
	freeLane,
	itemToLane,
	laneToStoryline,
	lanesBelow,
	moveChosen,
	moveOverlay,
	moveSound,
	overlayLanes,
	placeInStoryline,
	ratioLabel,
	placeOver,
	rejoinSound,
	remove,
	removeChosen,
	removeOverlay,
	removeSound,
	restyle,
	selKey,
	separateSound,
	setLevels,
	shapeOf,
	soundPiece,
	syncPair,
	syncSound,
	cutAt,
	follow,
	unwire,
	wireOf,
	wiredTo,
	DRIFT_PLAYED,
	setChosenFades,
	setFades,
	setOpacity,
	setOverlaySpeed,
	setSpeed,
	setTitle,
	setTransform,
	soundEnd,
	soundLanes,
	soundLength,
	span,
	storylinePlace,
	time,
	timing,
	titleName,
	titlePreset,
	trimOverlay,
	trimSound,
	speedWords,
} from '../src/lib/modules/video/cut/model.ts';

/** The phone's `Project(id:name:)`: 4K at 60 frames a second, nothing in it. */
const project = () => ({ id: 'p', name: 'P', width: 3840, height: 2160, fps_num: 60, fps_den: 1, items: [], updated: 0 });
const f = 1 / 60;
const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1e-9, `${what ?? ''} ${a} ≈ ${b}`);
const keys = (t) => t.items.map((i) => i.key);
const lanes = (t) => (t.overlays ?? []).map((o) => o.lane);

// ---------- ProjectTests

test('the storyline keeps each cut in its clip', () => {
	let p = add(add(project(), 'a', 10), 'b', 4);
	assert.equal(duration(p), 14);
	assert.deepEqual(starts(p), [0, 10]);
	p = trim(p, 0, { in_s: 2, out_s: 20 }, 10);
	assert.deepEqual([p.items[0].in_s, p.items[0].out_s], [2, 10]);
	p = trim(p, 0, { in_s: 11 }, 10);
	near(length(p.items[0]), f, 'at least a frame');
	p = trim(p, 0, { in_s: 0, out_s: 6 }, 10);
	assert.deepEqual(locate(p, 7), { index: 1, offset: 1 });
	p = split(p, 3);
	assert.deepEqual(keys(p), ['a', 'a', 'b']);
	assert.deepEqual([p.items[0].out_s, p.items[1].in_s], [3, 3]);
	assert.equal(split(p, 3), null, 'on a cut already');
	p = move(p, 2, 0);
	assert.deepEqual(keys(p), ['b', 'a', 'a']);
	p = removeAt(p, 1);
	assert.equal(duration(p), 4 + 3);
});

test('a sound separated goes under its picture, a new entry with its own id', () => {
	let p = add(add(project(), 'a', 4), 'b', 6);
	const made = separateSound(p, 1);
	assert.equal(made.index, 0);
	p = made.timeline;
	assert.equal(separateSound(p, 1), null, 'a sound separated twice');
	assert.ok(p.items[1].sound_apart && !p.items[0].sound_apart);
	const { id, ...sound } = p.audio[0];
	assert.deepEqual(sound, { key: 'b', in_s: 0, out_s: 6, at_s: 4 });
	assert.ok(id && id !== p.items[1].id);
	assert.equal(separateSound(addPicture(project(), 'pic'), 0), null, 'a picture has no sound to separate');
});

test('a sound trims by its edges and stacks where it overlaps', () => {
	let p = separateSound(add(project(), 'a', 10), 0).timeline;
	// Its start dragged later by 2 s: the in point follows, the end stays.
	p = trimSound(p, 0, { start: 2 }, 10);
	assert.deepEqual([p.audio[0].at_s, p.audio[0].in_s, soundEnd(p.audio[0])], [2, 2, 10]);
	// Not before the clip's start, nor the timeline's.
	p = trimSound(p, 0, { start: -5 }, 10);
	assert.deepEqual([p.audio[0].at_s, p.audio[0].in_s], [0, 0]);
	// Its end: kept in the clip.
	p = trimSound(p, 0, { end: 30 }, 10);
	assert.equal(p.audio[0].out_s, 10);
	p = trimSound(p, 0, { end: 5 }, 10);
	assert.equal(soundEnd(p.audio[0]), 5);
	// A second sound overlapping it goes in the next row, one after it back in the first.
	p = { ...p, audio: [...p.audio, { key: 'a', in_s: 0, out_s: 3, at_s: 4 }, { key: 'a', in_s: 0, out_s: 3, at_s: 5 }] };
	assert.deepEqual(soundLanes(p), [0, 1, 0]);
	p = moveSound(p, 1, -3);
	assert.equal(p.audio[1].at_s, 0);
	assert.equal(duration(p), 10);
	p = moveSound(p, 2, 20);
	assert.equal(duration(p), 23);
	p = removeSound(p, 0);
	assert.equal(p.audio.length, 2);
});

test('a sound brought back leaves no copy apart', () => {
	let p = add(add(project(), 'a', 4), 'b', 6);
	p = separateSound(separateSound(p, 0).timeline, 1).timeline;
	p = rejoinSound(p, 0);
	assert.ok(!p.items[0].sound_apart && !('sound_apart' in p.items[0]));
	assert.deepEqual(p.audio.map((s) => s.key), ['b']);
	// Its sound removed first: brought back all the same, and no `audio` left to write.
	p = rejoinSound(removeSound(p, 0), 1);
	assert.ok(!p.items[1].sound_apart && !('audio' in p));
	assert.equal(rejoinSound(p, 0), p, 'its sound its own: nothing to do');
});

test('where a clip came from travels with its sound', () => {
	let p = add(project(), 'a', 4);
	p = { ...p, items: [{ ...p.items[0], from: { device: 'A phone', name: 'take-01' } }] };
	p = separateSound(p, 0).timeline;
	assert.deepEqual(p.audio[0].from, p.items[0].from);
});

test('a trim and a move keep each item’s id; a cut in two keeps it on the first half', () => {
	let p = add(add(project(), 'a', 4), 'a', 4);
	assert.notEqual(p.items[0].id, p.items[1].id, 'a clip added twice is two items, two ids');
	const ids = p.items.map((i) => i.id);
	p = move(trim(p, 0, { in_s: 1 }, 4), 0, 1);
	assert.deepEqual(p.items.map((i) => i.id), [ids[1], ids[0]]);
	p = split(p, 1);
	assert.equal(p.items[0].id, ids[1]);
	assert.ok(p.items[1].id !== ids[1] && p.items[1].id !== p.items[2].id);
	const sound = separateSound(p, 0);
	assert.equal(new Set(sound.timeline.items.map((i) => i.id)).size, 3, 'the sound apart is a new entry, the item keeps its id');
});

// ---------- SpeedFadeTests

test('a clip’s speed sets its length, and cuts stay in its own seconds', () => {
	let p = add(add(project(), 'a', 10), 'b', 4);
	p = setSpeed(p, 0, 2);
	assert.equal(length(p.items[0]), 5);
	assert.equal(duration(p), 9);
	assert.equal(starts(p)[1], 5);
	// Cut at 2 s of the timeline: 4 s into the clip.
	p = split(p, 2);
	assert.deepEqual([p.items[0].out_s, p.items[1].in_s, p.items[1].speed], [4, 4, 2]);
	// Its sound separated keeps the speed, so it lasts as long as its picture.
	const made = separateSound(p, 1);
	p = made.timeline;
	const j = made.index;
	assert.equal(p.audio[j].speed, 2);
	assert.equal(soundLength(p.audio[j]), length(p.items[1]));
	// A sound's end dragged a second earlier: two seconds less of its clip.
	const out = p.audio[j].out_s;
	p = trimSound(p, j, { end: soundEnd(p.audio[j]) - 1 }, 10);
	near(p.audio[j].out_s, out - 2);
	// Slowed, then fades longer than it, kept within it.
	p = setSpeed(p, 2, 0.5);
	assert.equal(length(p.items[2]), 8);
	p = setFades(p, 2, { in: 6, out: 6 });
	near(p.items[2].fade_in + p.items[2].fade_out, 8);
	// Back at 1, and no fades: nothing written.
	p = setFades(setSpeed(p, 2, 1), 2, { in: 0, out: 0 });
	assert.ok(!('speed' in p.items[2]) && !('fade_in' in p.items[2]) && !('fade_out' in p.items[2]));
	// A tenth to sixteen times.
	assert.equal(setSpeed(p, 0, 40).items[0].speed, 16);
	assert.equal(setSpeed(p, 0, 0.01).items[0].speed, 0.1);
});

test('a trim at a speed keeps a frame of the timeline, in the clip’s seconds', () => {
	let p = setSpeed(add(project(), 'a', 10), 0, 2);
	p = trim(p, 0, { in_s: 20 }, 10);
	near(length(p.items[0]), f, 'a frame of the timeline long');
});

// ---------- OverlayTests

test('overlays take the lowest free lane and never overlap on one', () => {
	let p = add(project(), 'a', 20);
	let m = addOverlay(p, 'video', 'b', { in_s: 2, out_s: 6, at: 1 });
	const first = m.index;
	m = addOverlay(m.timeline, 'picture', 'pic', { out_s: 4, at: 3 });
	const second = m.index;
	m = addOverlay(m.timeline, 'video', 'c', { out_s: 2, at: 8 });
	const third = m.index;
	p = m.timeline;
	assert.deepEqual([p.overlays[first].lane, p.overlays[second].lane, p.overlays[third].lane], [0, 1, 0]);
	assert.equal(overlayLanes(p), 2);
	// Moved onto the first's lane where it is: the nearest free lane above.
	p = moveOverlay(p, third, 2, 0);
	assert.ok(p.overlays[third].lane === 2 || (p.overlays[third].lane === 1 && endOf(p.overlays[second]) <= 2));
	// Moved clear of everything onto lane 0: the empty lane above closes up.
	p = moveOverlay(p, third, 15, 0);
	assert.equal(p.overlays[third].lane, 0);
	assert.equal(overlayLanes(p), 2);
	// The picture keeps its lane while the one under it is used; emptied, it closes up.
	p = removeOverlay(p, first);
	assert.deepEqual(lanes(p), [1, 0]);
	p = removeOverlay(p, 1);
	assert.deepEqual(lanes(p), [0], 'the picture moved down to the empty lane');
	assert.ok(!('overlays' in removeOverlay(p, 0)), 'none left: none written');
});

test('an overlay’s trim stops at its clip and its neighbours', () => {
	let p = add(project(), 'a', 20);
	let m = addOverlay(p, 'video', 'b', { in_s: 2, out_s: 6, at: 4 });
	const v = m.index;
	m = addOverlay(m.timeline, 'video', 'c', { in_s: 0, out_s: 3, at: 10 });
	p = m.timeline;
	assert.equal(p.overlays[m.index].lane, 0);
	// The start earlier: the clip's in follows, down to the clip's start (2 s before), the end where it was.
	p = trimOverlay(p, v, { start: 0 }, 30);
	assert.deepEqual([p.overlays[v].at_s, p.overlays[v].in_s, endOf(p.overlays[v])], [2, 0, 8]);
	// The end later: stopped by the next overlay on the lane.
	p = trimOverlay(p, v, { end: 20 }, 30);
	assert.equal(endOf(p.overlays[v]), 10);
	// A picture has no clip to run out of; its start moves its length, not an in point.
	m = addOverlay(p, 'picture', 'pic', { out_s: 4, at: 14 });
	p = trimOverlay(m.timeline, m.index, { start: 13 });
	const pic = p.overlays[m.index];
	assert.deepEqual([pic.in_s, pic.out_s, pic.at_s, endOf(pic)], [0, 5, 13, 18]);
	assert.equal(duration(p), 20);
});

test('a title comes as its style, its start moving its length', () => {
	let p = add(project(), 'a', 10);
	const m = addTitle(p, 'lower-third', 2);
	p = m.timeline;
	const o = p.overlays[m.index];
	assert.deepEqual([o.kind, o.key, endOf(o) - o.at_s], ['title', 'title', 4]);
	assert.ok(o.title.box && o.title.align === 'leading' && o.title.bold);
	assert.deepEqual(o.transform, { x: -0.22, y: 0.3 });
	assert.equal(titleName(o.title), 'Name');
	assert.equal(titleName({ text: '', style: 'caption' }), 'Caption', 'no words: its style’s name');
	p = setTitle(p, m.index, { ...o.title, text: 'Léo\nDirector', colour: '#ff8800' });
	assert.equal(p.overlays[m.index].title.text, 'Léo\nDirector');
	p = trimOverlay(p, m.index, { start: 1 });
	assert.deepEqual([p.overlays[m.index].in_s, endOf(p.overlays[m.index]) - p.overlays[m.index].at_s], [0, 5]);
	// Centred and plain text sit in the middle: no transform written.
	assert.ok(!('transform' in addTitle(project(), 'centred', 0).timeline.overlays[0]));
});

test('clips move between the storyline and lanes over and under it', () => {
	let p = add(add(project(), 'a', 6), 'b', 4);
	p = addPicture(p, 'pic', 4, 1);
	assert.equal(p.items[1].kind, 'picture');
	assert.equal(duration(p), 14);
	// The second clip under the first, on lane -1; then another under it goes to -2.
	const moved = itemToLane(p, 2, 0, -1);
	p = moved.timeline;
	assert.equal(p.overlays[moved.index].lane, -1);
	assert.equal(p.items.length, 2);
	assert.equal(lanesBelow(p), 1);
	p = addOverlay(p, 'video', 'c', { out_s: 3, at: 1, lane: -1 }).timeline;
	assert.deepEqual(lanes(p).sort(), [-1, -2]);
	assert.equal(lanesBelow(p), 2);
	assert.equal(overlayLanes(p), 0);
	// Back into the storyline, first: the lane under it closes up.
	const put = laneToStoryline(p, moved.index, 0);
	p = put.timeline;
	assert.equal(put.index, 0);
	assert.equal(p.items[0].key, 'b');
	assert.deepEqual(lanes(p), [-1]);
	assert.deepEqual(p.items.map((i) => i.kind ?? 'video'), ['video', 'video', 'picture']);
	// A title has no place in the storyline.
	assert.equal(laneToStoryline(addTitle(p, 'plain', 0).timeline, 1, 0), null);
});

test('a sped clip with its sound apart moves onto a lane and back', () => {
	let p = setSpeed(add(project(), 'a', 8), 0, 2);
	p = separateSound(p, 0).timeline;
	const moved = itemToLane(p, 0, 1, 0);
	p = moved.timeline;
	const k = moved.index;
	assert.ok(p.overlays[k].speed === 2 && p.overlays[k].sound_apart);
	assert.equal(endOf(p.overlays[k]) - p.overlays[k].at_s, 4);
	// Its end a second earlier on the timeline: two seconds less of its clip.
	p = trimOverlay(p, k, { end: endOf(p.overlays[k]) - 1 }, 8);
	near(p.overlays[k].out_s, 6);
	p = setOverlaySpeed(p, k, 0.5);
	near(endOf(p.overlays[k]) - p.overlays[k].at_s, 12);
	const put = laneToStoryline(p, k, 0);
	assert.ok(put.timeline.items[put.index].speed === 0.5 && put.timeline.items[put.index].sound_apart);
	assert.equal(setOverlaySpeed(addOverlay(project(), 'picture', 'pic', { out_s: 4, at: 0 }).timeline, 0, 2).overlays[0].speed, undefined, 'a picture keeps its speed');
});

test('a lane clip sped up is moved off a neighbour it would now overlap', () => {
	let m = addOverlay(project(), 'video', 'a', { out_s: 2, at: 0 });
	m = addOverlay(m.timeline, 'video', 'b', { out_s: 2, at: 3 });
	assert.deepEqual(lanes(m.timeline), [0, 0]);
	const p = setOverlaySpeed(m.timeline, 0, 0.5);
	assert.deepEqual(lanes(p), [1, 0], 'four seconds long now, over the next one: a lane up');
});

test('the empty lanes close up toward the storyline on both sides', () => {
	const p = { ...project(), overlays: [{ key: 'a', out_s: 1, lane: 3 }, { key: 'b', out_s: 1, lane: -4 }, { key: 'c', out_s: 1, lane: 1 }] };
	assert.deepEqual(lanes(compactLanes(p)), [1, -1, 0]);
	const tight = compactLanes(p);
	assert.equal(compactLanes(tight), tight, 'nothing to close: the same timeline');
	assert.equal(freeLane(tight, -1, 0, 1), -2, 'under the storyline, the next free lane is further down');
});

// ---------- the page's own: what is chosen, the timing row, titles restyled, the transform and the opacity

test('several chosen move together, the earliest kept at the timeline’s start, and go together', () => {
	let p = add(project(), 'a', 10);
	p = separateSound(p, 0).timeline;
	p = addOverlay(p, 'video', 'b', { out_s: 2, at: 1 }).timeline;
	p = addOverlay(p, 'picture', 'pic', { out_s: 4, at: 5 }).timeline;
	const chosen = [{ kind: 'overlay', index: 0 }, { kind: 'overlay', index: 1 }, { kind: 'sound', index: 0 }];
	// Back 3 s: only as far as the sound at 0 s allows, which is not at all.
	let moved = moveChosen(p, chosen, -3, 0);
	assert.deepEqual(moved.timeline.overlays.map((o) => o.at_s), [1, 5]);
	// On 2 s and up a lane.
	moved = moveChosen(p, chosen, 2, 1);
	assert.deepEqual(moved.timeline.overlays.map((o) => o.at_s), [3, 7]);
	assert.equal(moved.timeline.audio[0].at_s, 2);
	assert.deepEqual(moved.timeline.overlays.map((o) => o.lane), [0, 0], 'up a lane, then closed up again: the lane under them is empty');
	assert.equal(moved.chosen.length, 3);
	const gone = removeChosen(p, [...chosen, { kind: 'item', index: 0 }]);
	assert.ok(gone.items.length === 0 && !('audio' in gone) && !('overlays' in gone));
	assert.equal(remove(p, { kind: 'sound', index: 0 }).audio, undefined);
});

test('the timing row reads what is chosen, and sets it', () => {
	let p = add(project(), 'a', 10);
	p = addPicture(p, 'pic');
	p = addTitle(p, 'plain', 0).timeline;
	assert.deepEqual(timing(p, { kind: 'item', index: 0 }), { speed: 1, fadeIn: 0, fadeOut: 0 });
	assert.equal(timing(p, { kind: 'item', index: 1 }).speed, null, 'a picture has no speed');
	assert.equal(timing(p, { kind: 'overlay', index: 0 }).speed, null, 'nor a title');
	p = setChosenFades(p, { kind: 'overlay', index: 0 }, { in: 0.5 });
	assert.equal(timing(p, { kind: 'overlay', index: 0 }).fadeIn, 0.5);
	assert.deepEqual(span(p, { kind: 'item', index: 1 }), { start: 10, end: 14 });
});

test('a title restyled keeps its words and colour, and takes the style’s place where it wasn’t moved', () => {
	const plain = { ...titlePreset('plain').title };
	let r = restyle(plain, 'lower-third', undefined);
	assert.equal(r.title.text, 'Name\nWhat they do', 'a placeholder gives way to the new style’s');
	assert.deepEqual(r.place, { x: -0.22, y: 0.3 });
	r = restyle({ ...plain, text: 'Hello', colour: '#ff0000' }, 'caption', { x: 0.1 });
	assert.deepEqual([r.title.text, r.title.colour, r.title.box, r.place], ['Hello', '#ff0000', true, undefined]);
	r = restyle(titlePreset('lower-third').title, 'centred', { x: -0.22, y: 0.3 });
	assert.equal(r.place, null, 'back to the middle');
});

test('a transform and an opacity are written only where they change something', () => {
	let p = addOverlay(add(project(), 'a', 4), 'picture', 'pic', { out_s: 4, at: 0 }).timeline;
	p = setTransform(p, { kind: 'item', index: 0 }, { x: 0.25, scale: 0.5 });
	assert.deepEqual(p.items[0].transform, { x: 0.25, scale: 0.5 });
	p = setTransform(p, { kind: 'item', index: 0 }, { x: 0, scale: 1, crop: { left: 0 } });
	assert.ok(!('transform' in p.items[0]));
	p = setOpacity(p, 0, 0.5);
	assert.equal(p.overlays[0].opacity, 0.5);
	assert.ok(!('opacity' in setOpacity(p, 0, 2).overlays[0]));
});

test('a waiting piece goes into the storyline or over it', () => {
	let p = add(add(project(), 'a', 4), 'b', 4);
	const clip = { id: 'w1', kind: 'video', key: 'c', seconds: 3, name: 'c' };
	let r = placeInStoryline(p, clip, 1);
	assert.deepEqual(keys(r.timeline), ['a', 'c', 'b']);
	assert.deepEqual(r.sel, { kind: 'item', index: 1 });
	r = placeInStoryline(p, { ...clip, kind: 'picture', key: 'pic' }, 9);
	assert.equal(r.timeline.items[2].kind, 'picture');
	r = placeInStoryline(p, { id: 'w2', kind: 'title', key: 'title', seconds: 4, name: 'Text' }, 1);
	assert.deepEqual([r.sel.kind, r.timeline.overlays[0].at_s], ['overlay', 4], 'a title lies over the storyline there');
	r = placeOver(p, clip, 2, 0);
	assert.deepEqual([r.timeline.overlays[0].at_s, endOf(r.timeline.overlays[0])], [2, 5]);
	assert.equal(storylinePlace(p, 1), 0);
	assert.equal(storylinePlace(p, 3), 1, 'past the middle of the first: after it');
	assert.equal(storylinePlace(p, 9), 2);
	assert.equal(storyline(p), 8);
});

test('times read as the phone writes them', () => {
	assert.equal(time(6.5), '0:06.50');
	assert.equal(time(26.37), '0:26.37');
	assert.equal(time(75), '1:15.00');
});

test('the frame takes a shape (the phone’s TimelineSettings)', () => {
	assert.equal(shapeOf(3840, 2160), 'landscape');
	assert.equal(ratioLabel(3840, 2160), '16:9');
	let f = frameFor('open-gate', 4216, { width: 3840, height: 2160 });
	assert.deepEqual(f, { width: 4216, height: 3016 });
	assert.deepEqual([shapeOf(f.width, f.height), ratioLabel(f.width, f.height)], ['open-gate', '1.40:1']);
	f = frameFor('open-gate-portrait', 4216, f);
	assert.deepEqual([f.width, f.height, shapeOf(f.width, f.height)], [3016, 4216, 'open-gate-portrait']);
	assert.deepEqual(frameFor('portrait', 3840, f), { width: 2160, height: 3840 });
	assert.deepEqual(frameFor('square', 1081, f), { width: 1080, height: 1080 });
	f = frameFor('custom', 0, { width: 2001, height: 1000 });
	assert.deepEqual([f.width, f.height, shapeOf(f.width, f.height), ratioLabel(f.width, f.height)], [2000, 1000, 'custom', '2:1']);
});

test('a speed reads as a fraction where it is slow (the owner, 2026-12-17)', () => {
	assert.deepEqual([0.25, 0.5, 0.75, 1, 1.5, 2, 4].map(speedWords), ['¼×', '½×', '¾×', '1×', '1.5×', '2×', '4×']);
});

// ---------- a piece's own level (the owner, 2026-12-21: "make the level per piece")

test("a piece's own level: none left out, kept to its range, added to its clip's", () => {
	assert.deepEqual(pieceLevel({}), { volumeDb: 0, muted: false }, 'absent: 0 dB, heard');
	assert.deepEqual(pieceLevel(undefined), { volumeDb: 0, muted: false });
	assert.deepEqual(pieceLevel({ gain_db: -99, muted: 'yes' }), { volumeDb: LEVEL_DB.min, muted: false }, 'kept to −40 dB; muted only where true');
	assert.deepEqual(pieceLevel({ gain_db: 30, muted: true }), { volumeDb: LEVEL_DB.max, muted: true });
	assert.deepEqual(pieceLevel({ gain_db: Number.NaN }), { volumeDb: 0, muted: false });
	// What is heard: the clip's own with the piece's added; muted where either is; nothing before the clip is known.
	assert.deepEqual(heard({ volumeDb: -6, muted: false }, { volumeDb: -20, muted: false }), { volumeDb: -26, muted: false });
	assert.deepEqual(heard({ volumeDb: -6, muted: true }, { volumeDb: 3, muted: false }).muted, true);
	assert.deepEqual(heard({ volumeDb: 0, muted: false }, { volumeDb: 0, muted: true }).muted, true);
	assert.equal(heard(undefined, { volumeDb: 0, muted: false }), undefined);
	// A timeline without the fields plays every sound at its clip's level, as before.
	const p = separateSound(add(add(project(), 'a', 4), 'b', 6), 1).timeline;
	assert.ok(sounds(p).every((s) => s.level.volumeDb === 0 && !s.level.muted));
});

test("a piece's level is its own: a split keeps it on both halves, the halves then apart", () => {
	let p = add(project(), 'a', 10);
	p = setLevels(p, [{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -6, muted: false } }]);
	assert.equal(p.items[0].gain_db, -6);
	assert.equal('muted' in p.items[0], false, 'not muted: left out');
	p = split(p, 4);
	assert.deepEqual(p.items.map((i) => i.gain_db), [-6, -6], 'both halves keep it');
	p = setLevels(p, [{ sel: { kind: 'item', index: 1 }, level: { volumeDb: -20, muted: false } }]);
	assert.deepEqual(p.items.map((i) => i.gain_db), [-6, -20], 'one half set alone');
	const heardOf = sounds(p).map((s) => heard({ volumeDb: -3, muted: false }, s.level).volumeDb);
	assert.deepEqual(heardOf, [-9, -23], 'each half heard at its clip’s level with its own');
	// Back to 0 dB and heard: the fields go, as the phone leaves them out.
	p = setLevels(p, [{ sel: { kind: 'item', index: 1 }, level: { volumeDb: 0, muted: false } }]);
	assert.equal('gain_db' in p.items[1], false);
	// Nothing changed: the same timeline.
	assert.equal(setLevels(p, [{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -6, muted: false } }]), p);
});

test("a sound separated starts with its clip's level and keeps its own; a clip moved keeps it", () => {
	let p = add(project(), 'a', 4);
	p = setLevels(p, [{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -6, muted: true } }]);
	p = separateSound(p, 0).timeline;
	assert.deepEqual(pieceLevel(p.audio[0]), { volumeDb: -6, muted: true }, 'the sound starts with the clip’s');
	assert.equal(soundPiece(p, { kind: 'item', index: 0 }), null, 'a clip whose sound is apart has none to set');
	p = setLevels(p, [{ sel: { kind: 'sound', index: 0 }, level: { volumeDb: 3, muted: false } }]);
	assert.deepEqual(pieceLevel(p.items[0]), { volumeDb: -6, muted: true }, 'the sound set alone');
	// Brought back: the clip takes the level its sound was last heard at.
	const back = rejoinSound(p, 0);
	assert.deepEqual(pieceLevel(back.items[0]), { volumeDb: 3, muted: false });
	// Onto a lane and back, its level goes with it.
	const lane = itemToLane(setLevels(add(project(), 'b', 4), [{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -12, muted: false } }]), 0, 1, 0);
	assert.equal(lane.timeline.overlays[0].gain_db, -12);
	const story = laneToStoryline(lane.timeline, 0, 0);
	assert.equal(story.timeline.items[0].gain_db, -12);
	// A picture or a title has no sound to set.
	const pic = addPicture(project(), 'pic');
	assert.equal(soundPiece(pic, { kind: 'item', index: 0 }), null);
	assert.equal(setLevels(pic, [{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -6, muted: false } }]), pic);
});

test('several pieces chosen move together, each from its own level', () => {
	let p = add(add(add(project(), 'a', 4), 'a', 4), 'b', 4);
	p = setLevels(p, [
		{ sel: { kind: 'item', index: 0 }, level: { volumeDb: -6, muted: false } },
		{ sel: { kind: 'item', index: 2 }, level: { volumeDb: 10, muted: false } }
	]);
	const sels = [0, 1, 2].map((index) => ({ kind: 'item', index }));
	const base = Object.fromEntries(sels.map((s) => [selKey(s), pieceLevel(soundPiece(p, s))]));
	const next = moved(base, selKey(sels[0]), -3);
	const q = setLevels(p, sels.map((sel) => ({ sel, level: next[selKey(sel)] })));
	assert.deepEqual(q.items.map((i) => i.gain_db ?? 0), [-3, 3, 12], 'by as much as the first, each kept in range');
	const off = moved(base, selKey(sels[0]), OFF);
	const r = setLevels(p, sels.map((sel) => ({ sel, level: off[selKey(sel)] })));
	assert.ok(r.items.every((i) => i.muted), 'Off mutes them all');
	assert.deepEqual(r.items.map((i) => i.gain_db ?? 0), [-6, 0, 10], 'keeping each level');
});

// ---------- sync audio (docs/VIDEO.md, "Sync audio"; the phone's SyncSoundTests)

const shoot = () => ({
	id: 't', name: 'n', width: 1920, height: 1080, fps_num: 30, fps_den: 1, updated: 0,
	items: [
		{ id: 'a', key: 'cam1', in_s: 2, out_s: 6 },
		{ id: 'b', key: 'cam2', in_s: 0, out_s: 10, speed: 2 }
	],
	audio: [{ id: 's', key: 'rec', in_s: 0, out_s: 600, at_s: 0, gain_db: 3 }],
	overlays: [{ id: 'o', key: 'cam3', in_s: 1, out_s: 3, at_s: 5, lane: 0 }, { id: 'p', kind: 'picture', key: 'pic', out_s: 4, at_s: 0 }]
});
const found = (offset_s, rate = 1) => ({ offset_s, rate, method: 'waveform', verdict: 'sure' });

test('sync audio takes one sound and the clips to lay it under, and nothing else', () => {
	const t = shoot();
	const [a, b, s, o, p] = [{ kind: 'item', index: 0 }, { kind: 'item', index: 1 }, { kind: 'sound', index: 0 }, { kind: 'overlay', index: 0 }, { kind: 'overlay', index: 1 }];
	assert.deepEqual(syncPair(t, [a, s]), { videos: [a], sound: s });
	assert.deepEqual(syncPair(t, [s, a, o, b]), { videos: [a, o, b], sound: s });
	assert.equal(syncPair(t, [a, b]), null);
	assert.equal(syncPair(t, [s]), null);
	assert.equal(syncPair(t, [s, p]), null);
	assert.equal(syncPair(t, [a, s, p]), null);
});

test('a synced sound is moved whole to line up with its clip, and the clip muted', () => {
	const t = shoot();
	// cam1 begins 100 s into the recording: its 2 s, the storyline's start, is the recording's 102 s. The sound
	// begins 102 s before the timeline does, whole: nothing of it is left out (shown there, not exported).
	const r = syncSound(t, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100), 600);
	assert.equal(r.index, 0);
	const s = r.timeline.audio[0];
	assert.deepEqual([s.id, s.in_s, s.out_s, s.at_s, s.speed, s.gain_db], ['s', 0, 600, -102, undefined, 3]);
	assert.deepEqual(s.sync, { to: 'a', offset_s: 100, method: 'waveform', verdict: 'sure' });
	assert.equal(r.timeline.items[0].muted, true);
	assert.equal(r.timeline.items[0].wire, 's', 'the clip is wired to its sound');
	assert.equal(t.items[0].muted, undefined, 'the timeline given is left as it was');
	// A recorder started 3 s after cam1: the whole sound, from where the clip's 3 s is seen.
	const late = syncSound(t, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(-3), 600).timeline.audio[0];
	assert.deepEqual([late.in_s, late.out_s, late.at_s], [0, 600, 1]);
});

test('a sound lined up with one clip stays: a lane video moves to it, a storyline clip goes onto a lane', () => {
	const first = syncSound(shoot(), { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100), 600).timeline;
	// cam3's 1 s is the recording's 151 s, which the sound (begun 102 s before 0) plays at 49 s: the video goes there.
	const lane = syncSound(first, { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(150), 600);
	assert.equal(lane.index, 0);
	assert.deepEqual(lane.timeline.audio, first.audio);
	assert.deepEqual([lane.timeline.overlays[0].at_s, lane.timeline.overlays[0].muted, lane.timeline.overlays[0].wire], [49, true, 's']);
	// cam2 in the storyline: its 0 s is the recording's 200 s, which the sound plays at 98 s. It leaves the storyline
	// for a lane there, with its speed, muted; the sound stays as it is.
	const r = syncSound(first, { kind: 'item', index: 1 }, { kind: 'sound', index: 0 }, found(200), 600);
	assert.equal(r.index, 0);
	assert.deepEqual(r.timeline.audio, first.audio);
	assert.deepEqual(r.timeline.items.map((i) => i.id), ['a']);
	const o = r.timeline.overlays.at(-1);
	assert.deepEqual([o.key, o.in_s, o.out_s, o.at_s, o.speed, o.muted, (o.kind ?? 'video'), o.wire], ['cam2', 0, 10, 98, 2, true, 'video', 's']);
	// A lane video whose first moment the sound doesn't hold (before its in) gets a second sound too.
	const cut = { ...first, audio: [{ ...first.audio[0], in_s: 102, at_s: 0 }] };
	const early = syncSound(cut, { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(50), 600);
	assert.equal(early.index, 1);
	assert.deepEqual([early.timeline.overlays[0].at_s, early.timeline.overlays[0].wire], [5, early.timeline.audio[1].id]);
	// One the whole sound holds before the timeline's start goes there, whole: it is not cut at 0:00.
	const before = syncSound(first, { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(50), 600).timeline.overlays[0];
	assert.deepEqual([before.in_s, before.out_s, before.at_s], [1, 3, -51]);
	// Synced again to the same clip, the sound itself moves, and what is wired to it with it.
	const again = syncSound(lane.timeline, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(101), 600);
	assert.equal(again.timeline.audio.length, 1);
	assert.deepEqual([again.timeline.audio[0].in_s, again.timeline.audio[0].at_s, again.timeline.overlays[0].at_s], [0, -103, 48]);
});

test('a recording with nothing of a clip is not laid', () => {
	const t = shoot();
	// It ended before the clip's cut begins.
	assert.equal(syncSound(t, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100), 101), null);
	// A picture has no sound to match.
	assert.equal(syncSound(t, { kind: 'overlay', index: 1 }, { kind: 'sound', index: 0 }, found(0), 600), null);
});

test('a video on a lane is synced where it lies', () => {
	// cam3's 1 s, at 5 s of the timeline, is the recording's 51 s: the sound begins 46 s before the timeline.
	const r = syncSound(shoot(), { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(50), 600);
	const s = r.timeline.audio[0];
	assert.deepEqual([s.in_s, s.out_s, s.at_s, s.sync.to, r.timeline.overlays[0].wire], [0, 600, -46, 'o', 's']);
	assert.equal(r.timeline.overlays[0].muted, true);
	// A sound cut before is moved as it is cut.
	const short = { ...shoot(), audio: [{ id: 's', key: 'rec', in_s: 50, out_s: 60, at_s: 30 }] };
	const m = syncSound(short, { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(50), 600).timeline.audio[0];
	assert.deepEqual([m.in_s, m.out_s, m.at_s], [50, 60, 4]);
});

test('a small drift is split about the middle, a large one played out', () => {
	const t = { ...shoot(), audio: [{ id: 's', key: 'rec', in_s: 110, out_s: 600, at_s: 0 }] };
	// 100 parts in a million over cam1's 4 s is 0.4 ms: the sound keeps its pace, right at the clip's middle (4 s).
	const small = syncSound(t, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100, 1.0001), 600).timeline.audio[0];
	assert.equal(small.speed, undefined);
	assert.ok(Math.abs(small.at_s - (110 - 102.0004)) < 1e-9 && small.in_s === 110 && small.out_s === 600);
	assert.equal(small.sync.rate, 1.0001);
	// The same drift over half an hour is 180 ms: the sound plays at the recorder's pace.
	const long = { ...t, items: [{ id: 'a', key: 'cam1', in_s: 0, out_s: 1800 }], audio: [{ id: 's', key: 'rec', in_s: 10, out_s: 1810.18, at_s: 7 }] };
	assert.ok(0.0001 * 1800 > DRIFT_PLAYED);
	const s = syncSound(long, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(10, 1.0001), 4000).timeline.audio[0];
	assert.ok(Math.abs(s.speed - 1.0001) < 1e-12 && s.at_s === 0);
	assert.ok(Math.abs((s.out_s - s.in_s) / s.speed - 1800) < 1e-9, 'as long as its picture');
});

test('a clip of sound alone is laid whole as a sound, and synced like any other', () => {
	// A recorder's file from the library, ten minutes long, laid at the playhead.
	const r = addSound({ ...shoot(), audio: [] }, 'zoom', 600, 2.5);
	assert.equal(r.index, 0);
	const s = r.timeline.audio[0];
	assert.deepEqual([s.key, s.in_s, s.out_s, s.at_s], ['zoom', 0, 600, 2.5]);
	assert.ok(s.id);
	assert.deepEqual(r.timeline.items, shoot().items, 'nothing of the storyline moves');
	// Beside the sounds there, in its own row where they overlap.
	const two = addSound(shoot(), 'zoom', 600, 0);
	assert.deepEqual(soundLanes(two.timeline), [0, 1]);
	// Synced to cam1 as a separated sound is.
	const synced = syncSound(r.timeline, { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100), 600).timeline;
	assert.deepEqual([synced.audio[0].at_s, synced.items[0].wire], [-102, s.id]);
});

// ---------- the storyline in whole frames (docs/VIDEO.md, "Whole frames"; the phone's WholeFramesTests)

test('the storyline is laid in whole frames, the tracks as the viewer and the export', () => {
	// A hundred cuts of ten frames of 23.976 footage (10 × 1001/24000 s) on a 24 fps timeline: each is ten frames
	// there, where its seconds added up would run a whole frame late by the hundredth.
	const cut = (10 * 1001) / 24000;
	const t = { id: 't', name: 'n', width: 1920, height: 1080, fps_num: 24, fps_den: 1, updated: 0, items: Array.from({ length: 100 }, (_, i) => ({ id: `i${i}`, key: 'k', in_s: 0, out_s: cut })) };
	assert.equal(framesOf(t, t.items[0]), 10);
	assert.equal(shown(t, t.items[0]), 10 / 24);
	const at = starts(t);
	assert.equal(at[99], 990 / 24);
	assert.ok(99 * cut - at[99] > 0.04, 'a frame earlier than the seconds added up');
	assert.equal(storyline(t), 1000 / 24);
	assert.equal(duration(t), totalSeconds(t));
	// Where the tracks draw each clip is where the viewer shows it and the export has it.
	assert.deepEqual(at, layers(t).map((l) => l.start));
	assert.deepEqual(itemFrames(t), t.items.map((it) => framesOf(t, it)));
	// The playhead on a cut is in the clip that starts there, at its first moment.
	assert.deepEqual(locate(t, at[50]), { index: 50, offset: 0 });
	assert.equal(locate(t, at[50] - 0.001).index, 49);
	// A sound separated there is laid on the frame its clip starts on.
	assert.equal(separateSound(t, 50).timeline.audio[0].at_s, 500 / 24);
	// Cut in two, a clip keeps its frames, and nothing after it moves: the cut is on a whole frame, and a length that
	// ends half way through a frame (813.55 s at 30: frame 24406 and a half) takes the frame before, cut or not.
	const tie = { ...t, fps_num: 30, items: [{ id: 'a', key: 'k', in_s: 0, out_s: 813.55 }, { id: 'b', key: 'k', in_s: 0, out_s: 1 }] };
	assert.equal(framesOf(tie, tie.items[0]), 24406);
	for (const at of [80.63333333333333, 0.05, 400.0166, 813.5]) {
		const halves = split(tie, at);
		assert.equal(halves.items.length, 3);
		assert.equal(storyline(halves), storyline(tie), `cut at ${at}`);
		assert.equal(starts(halves)[2], starts(tie)[1]);
		assert.equal(Math.round(starts(halves)[1] * 30), Math.round(at * 30), 'on the frame nearest the playhead');
	}
	assert.equal(split(tie, 0.01), null, 'within a frame of a cut');
	// A cut shorter than a frame still takes one, as in an export.
	const short = { ...t, items: [{ id: 'a', key: 'k', in_s: 0, out_s: 0.001 }, { id: 'b', key: 'k', in_s: 0, out_s: 1 }] };
	assert.deepEqual(starts(short), [0, 1 / 24]);
});

// ---------- the wire (docs/VIDEO.md, "The wire"; the phone's WireTests)

/** cam1 in the storyline wired to the recording, cam3 on a lane wired to it too. */
const wiredShoot = () => {
	const a = syncSound(shoot(), { kind: 'item', index: 0 }, { kind: 'sound', index: 0 }, found(100), 600).timeline;
	return syncSound(a, { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(150), 600).timeline;
};

test('a wired sound and its lane videos move together, and are not cut at the timeline’s start', () => {
	// No storyline clip on the wire: cam3 (at 5 s) and the sound (at -46 s).
	const t = syncSound(shoot(), { kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }, found(50), 600).timeline;
	const later = moveOverlay(t, 0, 8, 0);
	assert.deepEqual([later.overlays[0].at_s, later.audio[0].at_s], [8, -43]);
	// It changes lane alone: up and down is its own.
	const up = moveOverlay(t, 0, 5, 1);
	assert.deepEqual([up.overlays.find((o) => o.id === 'o').at_s, up.audio[0].at_s], [5, -46]);
	// The sound moved takes the video along, before 0:00 too, whole.
	const s = moveSound(t, 0, -40);
	assert.deepEqual([s.audio[0].at_s, s.overlays[0].at_s, s.overlays[0].in_s, s.overlays[0].out_s], [-40, 11, 1, 3]);
	// Held, it goes no further before the start than it lies.
	assert.equal(moveSound(t, 0, -60), t);
	const back = moveSound({ ...t, audio: [{ ...t.audio[0], at_s: 3 }], overlays: [{ ...t.overlays[0], at_s: 1 }, t.overlays[1]] }, 0, 0);
	assert.deepEqual([back.audio[0].at_s, back.overlays[0].at_s, back.overlays[0].in_s, back.overlays[0].out_s], [0, -2, 1, 3]);
	// Several chosen on one wire move once.
	const both = moveChosen(t, [{ kind: 'overlay', index: 0 }, { kind: 'sound', index: 0 }], 2, 0).timeline;
	assert.deepEqual([both.overlays.find((o) => o.id === 'o').at_s, both.audio[0].at_s], [7, -44]);
});

test('what a storyline clip holds on its wire stays with it', () => {
	const t = wiredShoot();
	assert.deepEqual([t.audio[0].at_s, t.overlays[0].at_s], [-102, 49]);
	// The sound can't be moved from under its storyline clip, nor the lane video along it; its lane is its own.
	assert.equal(moveSound(t, 0, 5), t);
	const o = moveOverlay(t, 0, 60, 2);
	assert.deepEqual([o.overlays.find((x) => x.id === 'o').at_s, o.audio[0].at_s], [49, -102]);
	// A clip put in before cam1: the storyline moves it 3 s on, and the sound and cam3 with it.
	const put = follow(t, { ...t, items: [{ id: 'n', key: 'cam4', in_s: 0, out_s: 3 }, ...t.items] });
	assert.deepEqual([put.audio[0].at_s, put.overlays[0].at_s], [-99, 52]);
	// cam1's start trimmed 1 s in: what it shows then is 1 s earlier on the timeline, and so is its sound.
	const trimmed = follow(t, trim(t, 0, { in_s: 3 }, 100));
	assert.deepEqual([trimmed.audio[0].at_s, trimmed.overlays[0].at_s], [-103, 48]);
	// Its end trimmed, or a clip after it changed: nothing moves.
	assert.equal(follow(t, trim(t, 0, { out_s: 5 }, 100)).audio[0].at_s, -102);
	// Cut in two at 1 s, its sound is cut there too: the new sound is the second half's, wired to it, and says so;
	// cam3, which starts after the cut, goes with the second sound. Nothing moves.
	const halves = follow(t, cutAt(t, 1));
	const [a1, a2] = halves.audio;
	assert.deepEqual([a1.id, a1.in_s, a1.out_s, a1.at_s], ['s', 0, 103, -102]);
	assert.deepEqual([a2.in_s, a2.out_s, a2.at_s, a2.gain_db, a2.sync.offset_s], [103, 600, 1, 3, 100]);
	assert.deepEqual(halves.items.slice(0, 2).map((i) => i.wire), ['s', a2.id]);
	assert.deepEqual([a1.sync.to, a2.sync.to], ['a', halves.items[1].id]);
	assert.deepEqual([halves.overlays[0].wire, halves.overlays[0].at_s], [a2.id, 49]);
	// Each half holds its own sound from then on: a clip put in between moves the second half's, not the first's.
	const apart = follow(halves, { ...halves, items: [halves.items[0], { id: 'n', key: 'cam4', in_s: 0, out_s: 2 }, ...halves.items.slice(1)] });
	assert.deepEqual([apart.audio[0].at_s, apart.audio[1].at_s, apart.overlays[0].at_s], [-102, 3, 51]);
	// A sound that doesn't reach the cut stays whole with the first half; the second has no wire.
	const short = { ...t, audio: [{ ...t.audio[0], out_s: 102.5 }] };
	const kept = cutAt(short, 1);
	assert.deepEqual([kept.audio.length, kept.items[0].wire, kept.items[1].wire], [1, 's', undefined]);
	// A clip with no wire is cut as it always was.
	const plain = cutAt(shoot(), 1);
	assert.deepEqual([plain.items.length, plain.audio, plain.items[1].wire], [3, shoot().audio, undefined]);
	// Taken onto a lane, the clip takes its wire along; put back in the storyline, the wire comes to where it is.
	const lane = itemToLane(t, 0, 20, 0).timeline;
	assert.deepEqual([lane.overlays.at(-1).at_s, lane.overlays.at(-1).wire, lane.audio[0].at_s, lane.overlays.find((x) => x.id === 'o').at_s], [20, 's', -82, 69]);
	const home = laneToStoryline(lane, lane.overlays.length - 1, 0).timeline;
	assert.deepEqual([home.items[0].wire, home.audio[0].at_s, home.overlays.find((x) => x.id === 'o').at_s], ['s', -102, 49]);
});

test('a wire is taken off a piece, or off a sound with the sound', () => {
	const t = wiredShoot();
	assert.deepEqual(wiredTo(t, 's'), { items: [0], overlays: [0] });
	assert.equal(wireOf(t, { kind: 'overlay', index: 0 }), 0);
	const one = unwire(t, { kind: 'overlay', index: 0 });
	assert.deepEqual([one.overlays[0].wire, one.items[0].wire], [undefined, 's']);
	const all = unwire(t, { kind: 'sound', index: 0 });
	assert.deepEqual(wiredTo(all, 's'), { items: [], overlays: [] });
	const gone = removeSound(t, 0);
	assert.deepEqual([gone.items[0].wire, gone.overlays[0].wire], [undefined, undefined]);
	// Off its wire, a piece moves alone.
	assert.deepEqual([moveOverlay(one, 0, 60, 0).overlays[0].at_s, moveOverlay(one, 0, 60, 0).audio[0].at_s], [60, -102]);
});

test('the tracks draw a wire from each synced piece to its sound, and say what lies before 0:00', () => {
	const t = wiredShoot();
	const r = layout(t, 400);
	const all = blocks(t, r);
	const w = wires(t, all);
	assert.deepEqual(w.map((x) => [x.from.kind, x.to.index, x.at]), [['item', 0, 0], ['overlay', 0, 49]]);
	assert.ok(w.every((x) => x.height >= 0));
	assert.equal(before(all), 102);
	assert.equal(before(blocks(shoot(), layout(shoot(), 400))), 0);
});

test('a sound laid before the timeline’s start is heard from 0:00 on, at its own time', () => {
	const t = wiredShoot();
	const s = sounds(t).find((x) => x.id === 's');
	assert.deepEqual([s.start, s.inS, s.end], [-102, 0, 498]);
});
