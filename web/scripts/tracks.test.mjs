// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's layout and time maths (src/lib/modules/video/cut/tracks/layout.ts), as the phone's TimelineTracks.swift
// has them, under Node's own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as L from '../src/lib/modules/video/cut/tracks/layout.ts';
import { decode } from '../src/lib/modules/video/cut/tracks/waves.ts';

const base = { id: 't', name: 'T', width: 1920, height: 1080, fps_num: 30, fps_den: 1, updated: 0 };
/** Three clips of 4, 2 (4 s at 2×) and 6 s: starts 0, 4, 6; 12 s in all. */
const story = { ...base, items: [{ key: 'a', in_s: 1, out_s: 5 }, { key: 'b', in_s: 0, out_s: 4, speed: 2 }, { key: 'c', in_s: 0, out_s: 6 }] };
const full = {
	...story,
	overlays: [
		{ kind: 'picture', key: 'p', in_s: 0, out_s: 4, at_s: 2, lane: 0 },
		{ kind: 'video', key: 'b', in_s: 1, out_s: 4, at_s: 5, lane: 1 },
		{ kind: 'title', key: 'title', out_s: 3, at_s: 9, lane: -1 }
	],
	audio: [{ key: 'c', in_s: 0, out_s: 6, at_s: 6 }, { key: 'a', in_s: 0, out_s: 4, at_s: 10 }, { key: 'a', in_s: 0, out_s: 2, at_s: 12 }]
};
const near = (a, b, what) => assert.ok(Math.abs(a - b) < 1e-6, `${what ?? ''} ${a} is not ${b}`);

test("the measurements are the phone's", () => {
	assert.deepEqual([L.LANE, L.STRIP, L.GAP, L.RULER, L.BRACKET], [56, 24, 6, 18, 16]);
	near(L.heightFor(2.3), 18 + 6 + 2.3 * 62, 'two rows and a part of a third');
});

test('the timeline fits until a pinch: whole in the half right of the playhead', () => {
	near(L.fitScale(390, 12), (195 - 24) / 12);
	assert.equal(L.fitScale(390, 0.2), 120, 'a short one is not blown up past 120 a second');
	assert.equal(L.fitScale(390, 4000), 4, 'a long one keeps 4 a second');
	near(L.fitScale(390, 0), 120, 'an empty timeline is taken as a second long');
	assert.equal(L.pinched(1000), 400);
	assert.equal(L.pinched(1), 4);
});

test('the fine zoom is a few pixels a frame, six times the zoom at least, and holds its time still', () => {
	assert.equal(L.fineScale(10, 30), 120, 'four pixels a frame');
	assert.equal(L.fineScale(50, 30), 300, 'six times');
	assert.equal(L.fineScale(400, 30), 1200, 'no further than 1200');
	// The edge at 8 s, 20 px right of the playhead (view 6 s at 10 px/s), stays 20 px right of it at 120 px/s.
	const view = L.zoomAbout(8, 6, 10, 120);
	near((8 - view) * 120, 20);
	near(L.zoomAbout(6, 6, 10, 120), 6, 'about the playhead, the playhead stays');
});

test('pixels and seconds', () => {
	const [view, pps, width] = [5, 20, 400];
	assert.equal(L.timeAt(200, view, pps, width), 5, 'the middle is the playhead');
	assert.equal(L.timeAt(0, view, pps, width), -5);
	assert.equal(L.timeAt(300, view, pps, width), 10);
	assert.equal(L.xOf(10, view, pps, width), 300);
	for (const t of [0, 3.25, 11]) near(L.timeAt(L.xOf(t, view, pps, width), view, pps, width), t);
	assert.equal(L.within(-1, 12), 0);
	assert.equal(L.within(13, 12), 12);
});

test('a frame or a second on, on the frames and kept on the timeline', () => {
	near(L.step(story, 1.01, 1), 31 / 30);
	near(L.step(story, 1, -1), 29 / 30);
	near(L.step(story, 1, 30), 2);
	assert.equal(L.step(story, 0, -1), 0);
	assert.equal(L.step(story, 11.99, 30), 12);
});

test('near the playhead, a moved block goes to it', () => {
	assert.equal(L.snap(5.4, 5, 20), 5, '8 px away');
	assert.equal(L.snap(5.6, 5, 20), 5.6, '12 px away');
	assert.equal(L.snap(4.6, 5, 20), 5);
	assert.equal(L.snap(5.4, 5, 100), 5.4, 'zoomed in, the same seconds are farther');
});

test('lanes over and under, and the sounds stacked where they overlap', () => {
	assert.equal(L.lanesOver(story), 0);
	assert.equal(L.lanesUnder(story), 0);
	assert.equal(L.lanesOver(full), 2);
	assert.equal(L.lanesUnder(full), 1);
	assert.deepEqual(L.soundLanes(full), [0, 1, 0], 'the second overlaps the first; the third follows it on the first row');
	assert.deepEqual(L.soundLanes({ ...base, items: [], audio: [{ key: 'a', in_s: 0, out_s: 2, at_s: 3 }, { key: 'b', in_s: 0, out_s: 2, at_s: 0 }, { key: 'c', in_s: 0, out_s: 2, at_s: 1 }] }), [0, 0, 1], 'taken in the order they start');
	assert.deepEqual(L.soundLanes({ ...base, items: [], audio: [{ key: 'a', in_s: 0, out_s: 4, at_s: 0, speed: 2 }, { key: 'b', in_s: 0, out_s: 2, at_s: 2 }] }), [0, 0], 'a sound at 2× ends in half the time');
	assert.deepEqual(L.soundLanes(story), []);
});

test('the rows: the lanes over (highest on top), the storyline, the lanes under, the sounds', () => {
	const r = L.layout(full, 100);
	assert.equal(r.stripped, false, 'two rows of sounds: no room for the sound under the picture');
	assert.equal(r.storyline, 56);
	assert.equal(r.topPad, 0);
	assert.deepEqual([r.lanes.get(1), r.lanes.get(0), r.storylineTop, r.lanes.get(-1), r.soundTops], [4, 66, 128, 190, [252, 314]]);
	assert.equal(r.content, 8 + 5 * 62 + 56);
	assert.equal(r.maxScroll, r.content - 100);
});

test("a storyline alone: its sound under its picture, in the middle with room to drop above and below", () => {
	const seen = L.heightFor(2.3) - L.RULER;
	const r = L.layout(story, seen);
	assert.equal(r.stripped, true);
	assert.equal(r.storyline, 80);
	assert.equal(r.topPad, Math.round((seen - 88) / 2));
	assert.equal(r.storylineTop, 4 + r.topPad);
	assert.equal(r.maxScroll, 0, 'nothing to scroll');
	assert.ok(r.storylineTop > 20 && seen - (r.storylineTop + r.storyline) > 20, 'room on both sides');
	assert.equal(L.layout({ ...story, audio: [full.audio[0]] }, 400).stripped, true, 'one row of sounds apart leaves the strip');
});

test('the storyline is brought into view, in the middle', () => {
	const seen = 124;
	const r = L.layout(full, seen);
	assert.equal(L.showStoryline(r, seen), r.storylineTop - (seen - 56) / 2);
	assert.equal(L.showStoryline(L.layout(story, seen), seen), 0);
	const tall = { ...story, overlays: [{ key: 'b', out_s: 1, at_s: 0, lane: 5 }] };
	const rt = L.layout(tall, seen);
	assert.equal(L.showStoryline(rt, seen), rt.maxScroll, 'no further than the rows go');
});

test('blocks are where their rows and times put them', () => {
	const r = L.layout(full, 100);
	const b = L.blocks(full, r);
	assert.equal(b.length, 9);
	assert.deepEqual(b[1], { sel: { kind: 'item', index: 1 }, start: 4, length: 2, top: 128, height: 56 });
	assert.deepEqual(b[4], { sel: { kind: 'overlay', index: 1 }, start: 5, length: 3, top: 4, height: 56 });
	assert.deepEqual(b[5], { sel: { kind: 'overlay', index: 2 }, start: 9, length: 3, top: 190, height: 56 });
	assert.deepEqual(b[7], { sel: { kind: 'sound', index: 1 }, start: 10, length: 4, top: 314, height: 56 });
	assert.equal(L.widthOf(0.01, 20), 6, 'a block is never too narrow to take');
	assert.equal(L.widthOf(3, 20), 60);
});

test("a bracket's value, where its edge is, and what the picture shows", () => {
	const item = { kind: 'item', index: 1 };
	assert.equal(L.edgeValue(full, item, 'start'), 0);
	assert.equal(L.edgeValue(full, item, 'end'), 4, "a clip's out, in its own seconds");
	assert.equal(L.edgeTime(full, item, 'start'), 4);
	assert.equal(L.edgeTime(full, item, 'end'), 6, 'on the timeline, at its speed');
	near(L.edgeShown(full, item, 'end'), 6 - 1 / 30, 'its last frame');
	assert.equal(L.edgeShown(full, item, 'start'), 4);
	assert.equal(L.edgeRate(full, item), 2);
	assert.equal(L.edgeValue(full, { kind: 'sound', index: 0 }, 'end'), 12);
	assert.equal(L.edgeValue(full, { kind: 'overlay', index: 0 }, 'start'), 2);
	assert.equal(L.edgeValue(full, { kind: 'overlay', index: 1 }, 'end'), 8);
	assert.equal(L.edgeRate(full, { kind: 'overlay', index: 1 }), 1);
	assert.equal(L.edgeValue(full, { kind: 'item', index: 9 }, 'start'), null);
});

test('a bracket dragged: by the zoom and the speed, and fine from where fine began', () => {
	assert.equal(L.dragged(4, 40, 20, 1), 6);
	assert.equal(L.dragged(4, 40, 20, 2), 8, 'a clip at 2× gives up two of its seconds for one of the timeline');
	assert.equal(L.dragged(4, -40, 20, 1), 2);
	// Fine began 40 px into the drag, the value then 6; 12 px more at 120 px/s is a tenth of a second.
	near(L.dragged(4, 52, 120, 1, { dx: 40, value: 6 }), 6.1);
});

test('where a piece is let go: among the clips, on a lane, or on a new one', () => {
	const seenH = 18 + 400;
	const r = L.layout(full, 400);
	const seen = { width: 400, height: seenH, view: 6, pps: 20, scroll: 0 };
	const y = (top) => top + L.RULER + 10;
	assert.equal(r.topPad, 13);
	// The storyline: the place is how many clips have their middle before the time (middles at 2, 5, 9).
	assert.deepEqual(L.spot(full, r, seen, { x: 200, y: y(r.storylineTop) }), { storyline: 2 }, '6 s: after the first two');
	assert.deepEqual(L.spot(full, r, seen, { x: 90, y: y(r.storylineTop) }), { storyline: 0 }, '0.5 s');
	assert.deepEqual(L.spot(full, r, seen, { x: 399, y: y(r.storylineTop) }), { storyline: 3 }, 'past the last');
	assert.deepEqual(L.spot(full, r, seen, { x: 200, y: y(r.storylineTop) }, 'picture'), { storyline: 2 });
	assert.deepEqual(L.spot(full, r, seen, { x: 200, y: y(r.storylineTop) }, 'title'), { lane: 0, at_s: 6 }, 'a title lies over the storyline');
	// The lanes there are.
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: y(r.lanes.get(0)) }), { lane: 0, at_s: 8 });
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: y(r.lanes.get(1)) }), { lane: 1, at_s: 8 });
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: y(r.lanes.get(-1)) }), { lane: -1, at_s: 8 });
	// The room above and below: a new lane.
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: L.RULER + 5 }), { lane: 2, at_s: 8 }, 'above the highest');
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: 5 }), { lane: 2, at_s: 8 }, 'on the ruler');
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: seenH - 2 }), { lane: -2, at_s: 8 }, 'under everything');
	assert.deepEqual(L.spot(full, r, seen, { x: 240, y: y(r.soundTops[0]) }), { lane: -2, at_s: 8 }, "over the sounds' rows");
	// The time is kept on the timeline; off the timeline is nowhere.
	assert.deepEqual(L.spot(full, r, seen, { x: 10, y: y(r.lanes.get(0)) }), { lane: 0, at_s: 0 });
	assert.equal(L.spot(full, r, seen, { x: -1, y: 50 }), null);
	assert.equal(L.spot(full, r, seen, { x: 50, y: seenH }), null);
	// Scrolled, the rows under the pointer are others.
	assert.deepEqual(L.spot(full, r, { ...seen, scroll: 62 }, { x: 240, y: y(r.lanes.get(1)) }), { lane: 0, at_s: 8 });
});

test('a storyline alone has room for a new lane on each side', () => {
	const seenRows = L.heightFor(2.3) - L.RULER;
	const r = L.layout(story, seenRows);
	const seen = { width: 390, height: L.heightFor(2.3), view: 0, pps: 14.25, scroll: 0 };
	assert.deepEqual(L.spot(story, r, seen, { x: 195, y: L.RULER + 10 }), { lane: 0, at_s: 0 });
	assert.deepEqual(L.spot(story, r, seen, { x: 195, y: L.RULER + r.storylineTop + 40 }), { storyline: 0 });
	assert.deepEqual(L.spot(story, r, seen, { x: 195, y: L.heightFor(2.3) - 10 }), { lane: -1, at_s: 0 });
});

test('how a place is drawn: a line between clips, a length on a lane, a bar for a new lane', () => {
	const r = L.layout(full, 400);
	assert.deepEqual(L.markOf(full, r, { storyline: 1 }, 3), { line: true, at: 4, top: r.storylineTop - 4, height: r.storyline + 8 });
	assert.equal(L.markOf(full, r, { storyline: 3 }, 3).at, 12, "after the last, at the storyline's end");
	assert.deepEqual(L.markOf(full, r, { lane: 1, at_s: 7 }, 3), { line: false, at: 7, length: 3, top: r.lanes.get(1), height: 56 });
	const above = L.markOf(full, r, { lane: 2, at_s: 7 }, 3);
	assert.deepEqual([above.height, above.top], [6, r.lanes.get(1) - 10]);
	const below = L.markOf(full, r, { lane: -2, at_s: 7 }, 3);
	assert.deepEqual([below.height, below.top], [6, r.lanes.get(-1) + 56 + 2]);
	const rs = L.layout(story, 400);
	assert.equal(L.markOf(story, rs, { lane: -1, at_s: 0 }, 3).top, rs.storylineTop + rs.storyline + 2);
	assert.equal(L.markOf(story, rs, { lane: 0, at_s: 0 }, 3).top, rs.storylineTop - 10);
});

test('a storyline clip held and let go: among the others, or onto a lane', () => {
	const r = L.layout(full, 400);
	const seen = { width: 400, height: 418, view: 6, pps: 20, scroll: 0 };
	const on = (top) => top + L.RULER + 10;
	const first = { kind: 'item', index: 0 };
	// Clip 0 (0 to 4, middle 2) dragged 80 px right: its middle at 6, past clip 1's (5) but not clip 2's (9).
	assert.deepEqual(L.landing(full, r, seen, first, 80, 0, { x: 200, y: on(r.storylineTop) }, 6), { storyline: 1 });
	assert.deepEqual(L.landing(full, r, seen, first, 200, 0, { x: 300, y: on(r.storylineTop) }, 6), { storyline: 2 });
	assert.equal(L.landing(full, r, seen, first, 20, 0, { x: 120, y: on(r.storylineTop) }, 6), null, 'not far enough: it stays');
	assert.deepEqual(L.landing(full, r, seen, { kind: 'item', index: 2 }, -200, 0, { x: 100, y: on(r.storylineTop) }, 6), { storyline: 0 });
	// Let go over a lane: onto it, from where it was in time (not where the pointer is).
	assert.deepEqual(L.landing(full, r, seen, { kind: 'item', index: 1 }, 40, -70, { x: 250, y: on(r.lanes.get(0)) }, 0), { lane: 0, at_s: 6 });
	assert.deepEqual(L.landing(full, r, seen, { kind: 'item', index: 1 }, -400, 70, { x: 20, y: on(r.lanes.get(-1)) }, 0), { lane: -1, at_s: 0 });
	// Let go off the timeline: by its middle, as within the storyline.
	assert.deepEqual(L.landing(full, r, seen, first, 80, -300, null, 6), { storyline: 1 });
});

test('a sound and an overlay held and let go: in time, to the playhead when near, from lane to lane', () => {
	const r = L.layout(full, 400);
	const seen = { width: 400, height: 418, view: 6, pps: 20, scroll: 0 };
	const on = (top) => top + L.RULER + 10;
	const sound = { kind: 'sound', index: 0 };
	assert.deepEqual(L.landing(full, r, seen, sound, 40, 30, null, 0), { lane: 0, at_s: 8 });
	assert.deepEqual(L.landing(full, r, seen, sound, 46, 0, null, 8.5), { lane: 0, at_s: 8.5 }, '4 px from the playhead: to it');
	assert.deepEqual(L.landing(full, r, seen, sound, -400, 0, null, 3), { lane: 0, at_s: 0 }, 'not before the start');
	const picture = { kind: 'overlay', index: 0 };
	assert.deepEqual(L.landing(full, r, seen, picture, 20, 0, { x: 150, y: on(r.lanes.get(0)) }, 9), { lane: 0, at_s: 3 }, 'along its lane');
	assert.deepEqual(L.landing(full, r, seen, picture, 20, -62, { x: 150, y: on(r.lanes.get(1)) }, 9), { lane: 1, at_s: 3 }, 'onto another');
	assert.deepEqual(L.landing(full, r, seen, picture, 76, 0, { x: 150, y: on(r.lanes.get(0)) }, 6), { lane: 0, at_s: 6 }, 'to the playhead');
	assert.deepEqual(L.landing(full, r, seen, picture, 20, 62, { x: 200, y: on(r.storylineTop) }, 9), { storyline: 2 }, 'into the storyline, where the pointer is');
	assert.deepEqual(L.landing(full, r, seen, { kind: 'overlay', index: 2 }, 0, -62, { x: 200, y: on(r.storylineTop) }, 0), { lane: 0, at_s: 9 }, 'a title stays over it');
	assert.deepEqual(L.landing(full, r, seen, picture, 20, -500, { x: 150, y: 2 }, 9), { lane: 2, at_s: 3 }, 'a new lane above');
	assert.deepEqual(L.landing(full, r, seen, picture, 20, -124, null, 9), { lane: 2, at_s: 3 }, 'off the timeline: by the lanes crossed');
	assert.equal(L.lanesFor(-62), 1);
	assert.equal(L.lanesFor(100), -2);
	assert.equal(L.lanesFor(20), 0);
});

test('the box chooses every block it covers', () => {
	const r = L.layout(full, 100);
	const all = L.blocks(full, r);
	const names = (box) => L.boxed(all, 20, box).map((s) => `${s.kind}${s.index}`);
	assert.deepEqual(names({ x0: 0, y0: 130, x1: 90, y1: 140 }), ['item0', 'item1']);
	assert.deepEqual(names({ x0: 90, y0: 140, x1: 0, y1: 130 }), ['item0', 'item1'], 'drawn the other way');
	assert.deepEqual(names({ x0: 30, y0: 0, x1: 110, y1: 400 }), ['item0', 'item1', 'overlay0', 'overlay1']);
	assert.deepEqual(names({ x0: 230, y0: 250, x1: 260, y1: 330 }), ['sound0', 'sound1', 'sound2']);
	assert.deepEqual(names({ x0: 0, y0: 122, x1: 400, y1: 126 }), [], 'between the rows');
	assert.deepEqual(names({ x0: 85, y0: 130, x1: 85, y1: 130 }), ['item1'], 'a point on a block');
});

test("the ruler's marks keep apart, and say their time", () => {
	assert.equal(L.rulerStep(14), 5);
	assert.equal(L.rulerStep(4), 15);
	assert.equal(L.rulerStep(56), 1);
	assert.equal(L.rulerStep(400), 0.25);
	near(L.rulerStep(1200), 0.1);
	assert.equal(L.rulerStep(0.01), 600);
	assert.equal(L.mark(0), '0:00');
	assert.equal(L.mark(15), '0:15');
	assert.equal(L.mark(75), '1:15');
	assert.equal(L.mark(0.25), '0.25 s');
	assert.equal(L.mark(12.5), '12.5 s');
	assert.equal(L.mark(3 * 0.1), '0.30 s');
	assert.equal(L.mark(30 * (1 / 30)), '0:01', 'a step that adds up to a second');
	assert.deepEqual(L.marks({ width: 400, view: 0, pps: 14 }, 26), [0, 5, 10, 15], 'not before the start');
	assert.deepEqual(L.marks({ width: 400, view: 20, pps: 14 }, 26), [0, 5, 10, 15, 20, 25], "nor past the timeline's end");
	assert.deepEqual(L.marks({ width: 400, view: 100, pps: 14 }, 600), [80, 85, 90, 95, 100, 105, 110, 115], 'only those in view, and one before');
});

test('times and speeds as the page writes them', () => {
	assert.equal(L.clock(6.5), '0:06.50');
	assert.equal(L.clock(86.371), '1:26.37');
	assert.equal(L.clock(-1), '0:00.00');
	assert.equal(L.speedLabel(2), '2×');
	assert.equal(L.speedLabel(0.25), '¼×');
	assert.equal(L.speedLabel(0.5), '½×');
	assert.equal(L.speedLabel(0.75), '¾×');
	assert.equal(L.speedLabel(0.3), '0.3×');
	assert.equal(L.speedLabel(1.5), '1.5×');
});

test("a block's thumbnails: a thumbnail wide at least, at times that stay as it is trimmed", () => {
	assert.equal(L.TILE, 100);
	assert.equal(L.tileStep(14), 10);
	assert.equal(L.tileStep(100), 1);
	assert.equal(L.tileStep(100, 2), 2, 'at 2×, two seconds of the clip are a thumbnail wide');
	assert.equal(L.tileStep(1000), 0.5);
	// A clip cut from 3 to 27 s at 10 px/s, a picture every 10 s: at 0 (from before the cut), 10 and 20.
	const t = L.tiles(3, 27, 1, 10, 10, 0, 240);
	assert.deepEqual(t.map((x) => [x.t, x.x, x.width]), [[0, -30, 100], [10, 70, 100], [20, 170, 100]]);
	assert.deepEqual(L.tiles(5, 27, 1, 10, 10, 0, 220).map((x) => x.t), [0, 10, 20], 'trimmed, the same pictures');
	assert.deepEqual(L.tiles(0, 600, 1, 10, 10, 2000, 2400).map((x) => x.t), [200, 210, 220, 230, 240], 'only those in view');
	assert.deepEqual(L.tiles(0, 4, 2, 100, 2, 0, 200).map((x) => [x.t, x.x, x.width]), [[0, 0, 100], [2, 100, 100]], 'at 2×');
	assert.deepEqual(L.tiles(4, 4, 1, 10, 10, 0, 100), []);
});

test("a clip's sound: the loudest peak in each bar, for the part in view", () => {
	// 4 s at 50 a second, loud in its third second.
	const peaks = Float32Array.from({ length: 200 }, (_, i) => (i >= 100 && i < 150 ? 0.8 : 0.1));
	const whole = L.bars(peaks, 50, 0, 4, 80, 0, 80);
	assert.equal(whole.length, 40);
	near(whole[0], 0.1);
	near(whole[25], 0.8);
	near(whole[39], 0.1);
	// The clip cut from 2 to 3 s fills the strip with the loud second.
	assert.ok(L.bars(peaks, 50, 2, 3, 80, 0, 80).every((p) => Math.abs(p - 0.8) < 1e-6));
	// Only what is in view; and nothing past the clip's end.
	assert.equal(L.bars(peaks, 50, 0, 4, 80, 40, 60).length, 10);
	assert.deepEqual(L.bars(peaks, 50, 0, 8, 80, 60, 64), [0, 0]);
	assert.deepEqual(L.bars(peaks, 50, 0, 0, 80, 0, 80), []);
	// One peak spans several bars when zoomed in: each bar still has it.
	assert.ok(L.bars(peaks, 50, 2, 2.1, 400, 0, 400).every((p) => Math.abs(p - 0.8) < 1e-6));
});

test("a lane clip's sound is drawn along its foot where it is heard from its lane, the lane no taller", () => {
	// (The owner, 2026-12-21: only the storyline's clips showed their sound.)
	assert.equal(L.laneWave({ kind: 'video' }, 200), true);
	assert.equal(L.laneWave({}, 200), true, 'a lane clip is a video where nothing says otherwise');
	assert.equal(L.laneWave({ kind: 'video' }, null), false, 'not until its peaks are read');
	assert.equal(L.laneWave({ kind: 'video' }, 0), false, 'nor for a film without sound');
	assert.equal(L.laneWave({ kind: 'video', sound_apart: true }, 200), false, 'nor where its sound was separated');
	assert.equal(L.laneWave({ kind: 'picture' }, 200), false);
	assert.equal(L.laneWave({ kind: 'title' }, 200), false);
	assert.equal(L.LANE_PICTURE + L.STRIP, L.LANE, 'its picture gives the room');
	// A storyline clip's, under its picture where there is room, else along its foot (the owner, P-34).
	assert.equal(L.storylineWave({ kind: 'video' }, true, null), 'under', 'under its picture, flat until its peaks come');
	assert.equal(L.storylineWave({ kind: 'video' }, false, 200), 'foot', 'two rows of sounds apart: along its foot');
	assert.equal(L.storylineWave({ kind: 'video' }, false, null), null);
	assert.equal(L.storylineWave({ kind: 'video', sound_apart: true }, false, 200), null, 'its sound separated: drawn apart');
	assert.equal(L.storylineWave({ kind: 'picture' }, false, 200), null);
	const rows = L.layout(full, 400);
	assert.ok(L.blocks(full, rows).filter((b) => b.sel.kind === 'overlay').every((b) => b.height === L.LANE), "a lane clip is the phone's lane high");
});

test("the server's bytes are peaks from 0 to 1", () => {
	const p = decode(new Uint8Array([0, 255, 51]), 50);
	assert.equal(p.rate, 50);
	assert.deepEqual([...p.peaks].map((v) => Math.round(v * 100) / 100), [0, 1, 0.2]);
	assert.equal(decode(new Uint8Array(0), NaN).rate, 50);
});

test('what is chosen is told apart by kind and index', () => {
	assert.equal(L.same({ kind: 'item', index: 1 }, { kind: 'item', index: 1 }), true);
	assert.equal(L.same({ kind: 'item', index: 1 }, { kind: 'sound', index: 1 }), false);
	assert.equal(L.same(null, { kind: 'item', index: 1 }), false);
	assert.equal(L.among([{ kind: 'overlay', index: 0 }], { kind: 'overlay', index: 0 }), true);
});
