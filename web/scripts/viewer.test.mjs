// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's picture (src/lib/modules/video/cut/compose.ts, transform.ts): what shows at a time, a clip's own time
// there at its speed, the fades, what is heard, and where a picture sits in the frame, as the server's export has
// them (`tonality_worker::timeline`, `tonality_video::transform`) and the phone (`Cut/Transform.swift`). Under Node's
// own test runner: `npm test`.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { clipTime, covering, covers, cue, fadesWithin, follow, frameTime, itemFrames, layers, leading, level, near, showing, shows, sounds, titleLook, totalFrames, totalSeconds, veils } from '../src/lib/modules/video/cut/compose.ts';
import { boxCss, caught, fillsFrame, cornerScaled, corners, cropDragged, inverted, isIdentity, kept, keptRect, matrix, apply, moved, reading, scaled, turned, whole } from '../src/lib/modules/video/cut/transform.ts';

const close = (a, b, eps = 1e-9) => Math.abs(a - b) < eps;
const near2 = (p, q, eps = 1e-9) => close(p.x, q[0], eps) && close(p.y, q[1], eps);
const size = (width, height) => ({ width, height });

/** A timeline at 25 fps: two clips (the second at 2×, fading), a picture, a lane under and two over, a title, and a
 *  sound apart. */
const film = {
	id: 'p1', name: 'T', width: 1920, height: 1080, fps_num: 25, fps_den: 1, updated: 0,
	items: [
		{ id: 'a', key: 'ka', in_s: 1, out_s: 3 },
		{ id: 'b', key: 'kb', in_s: 2, out_s: 6, speed: 2, fade_in: 0.5, fade_out: 1, sound_apart: true },
		{ id: 'c', kind: 'picture', key: 'kp', in_s: 0, out_s: 1 }
	],
	overlays: [
		{ id: 'over-1', kind: 'video', key: 'ko', in_s: 4, out_s: 6, at_s: 1, lane: 1, speed: 0.5, opacity: 0.8, fade_in: 1 },
		{ id: 'title', kind: 'title', key: 'title', in_s: 0, out_s: 2, at_s: 0.5, lane: 0, title: { text: 'Hello', box: true } },
		{ id: 'under', kind: 'picture', key: 'ku', in_s: 0, out_s: 9, at_s: 0, lane: -1 },
		{ id: 'far-under', kind: 'video', key: 'kf', out_s: 1, at_s: 0, lane: -2, sound_apart: true },
		{ id: 'over-0', kind: 'video', key: 'ko', in_s: 0, out_s: 1, at_s: 3, lane: 0 }
	],
	audio: [{ id: 's', key: 'kb', in_s: 2, out_s: 6, at_s: 2, speed: 2, fade_out: 1 }]
};

test('fades are kept within their stretch, as the server keeps them', () => {
	assert.deepEqual(fadesWithin(1, 2, 10), { fadeIn: 1, fadeOut: 2 });
	// Each at most the whole stretch, then both scaled down alike.
	const f = fadesWithin(10, 2, 4);
	assert.ok(close(f.fadeIn, 4 * (4 / 6)) && close(f.fadeOut, 2 * (4 / 6)), JSON.stringify(f));
	assert.deepEqual(fadesWithin(-1, undefined, 4), { fadeIn: 0, fadeOut: 0 });
	assert.deepEqual(fadesWithin(3, 0, 2), { fadeIn: 2, fadeOut: 0 });
});

test('a fade is linear in the timeline’s time, in and out', () => {
	assert.equal(shows(0, 4, 1, 2), 0);
	assert.equal(shows(0.5, 4, 1, 2), 0.5);
	assert.equal(shows(1.5, 4, 1, 2), 1);
	assert.equal(shows(3, 4, 1, 2), 0.5);
	assert.equal(shows(4, 4, 1, 2), 0);
	assert.equal(shows(2, 4), 1, 'no fades: all of it');
	assert.equal(shows(-1, 4, 1, 0), 0);
	// Fades that overlap meet in the middle.
	assert.ok(close(shows(1, 2, 2, 2), 1));
	assert.ok(close(shows(0.5, 2, 2, 2), 0.5));
});

test('the storyline lies frame for frame, each item its length at its speed', () => {
	assert.deepEqual(itemFrames(film), [50, 50, 25]);
	const story = layers(film).filter((l) => l.lane === null);
	assert.deepEqual(story.map((l) => [l.start, l.end]), [[0, 2], [2, 4], [4, 5]]);
	// A length that is no whole number of frames is rounded, one frame at least; the next starts on a frame.
	const odd = { ...film, overlays: [], audio: [], items: [{ key: 'a', in_s: 0, out_s: 0.05 }, { key: 'b', in_s: 0, out_s: 0.001 }, { key: 'c', in_s: 0, out_s: 1 }] };
	assert.deepEqual(itemFrames(odd), [1, 1, 25]);
	assert.deepEqual(layers(odd).map((l) => l.start), [0, 0.04, 0.08]);
});

test('the timeline runs to its last frame, whatever holds it', () => {
	// The picture under the storyline goes on to 9 s.
	assert.equal(totalFrames(film), 225);
	assert.equal(totalSeconds(film), 9);
	assert.equal(totalSeconds({ ...film, overlays: [], audio: [] }), 5);
	// A sound apart past the storyline's end; an end written in decimals takes no frame more.
	assert.equal(totalSeconds({ ...film, overlays: [], audio: [{ key: 'kb', in_s: 0, out_s: 4, at_s: 3.2 }] }), 7.2);
	assert.equal(totalFrames({ ...film, items: [], audio: [], overlays: [{ key: 'title', kind: 'title', out_s: 0.1 + 0.2, at_s: 0 }] }), 8);
});

test('paused, the time shown is a frame’s, the last one at the end', () => {
	assert.equal(frameTime(film, 0), 0);
	assert.equal(frameTime(film, 0.039), 0);
	assert.equal(frameTime(film, 0.04), 0.04);
	assert.equal(frameTime(film, 2), 2);
	assert.equal(frameTime(film, 9), 224 / 25);
	assert.equal(frameTime(film, -1), 0);
});

test('the layers are drawn bottom first: the lanes under, the storyline, the lanes over', () => {
	assert.deepEqual(layers(film).map((l) => l.id), ['far-under', 'under', 'a', 'b', 'c', 'title', 'over-0', 'over-1']);
	const byId = Object.fromEntries(layers(film).map((l) => [l.id, l]));
	assert.deepEqual(byId['over-1'].sel, { kind: 'overlay', index: 0 });
	assert.deepEqual(byId.b.sel, { kind: 'item', index: 1 });
	// A video overlay at half speed lasts twice its cut; a picture and a title show for their length.
	assert.deepEqual([byId['over-1'].start, byId['over-1'].end], [1, 5]);
	assert.deepEqual([byId.title.start, byId.title.end, byId.title.speed], [0.5, 2.5, 1]);
	assert.equal(byId.c.kind, 'picture');
	assert.equal(byId.title.title.text, 'Hello');
});

// A video on a lane is graded by its own grade as a storyline clip is (PEER S-73): the layer carries it; a picture's
// and a title's carry none.
test('a lane video carries its own grade, as a storyline clip does', () => {
	const own = { exposure: { ev: -0.5 } };
	const graded = { ...film, items: [{ ...film.items[0], grade: { saturation: 20 } }, ...film.items.slice(1)], overlays: film.overlays.map((o) => (o.id === 'over-0' || o.id === 'under' ? { ...o, grade: own } : o)) };
	const byId = Object.fromEntries(layers(graded).map((l) => [l.id, l]));
	assert.deepEqual(byId['over-0'].grade, own);
	assert.equal(byId['over-1'].grade, undefined, 'none of its own: its clip’s');
	assert.equal(byId.under.grade, undefined, 'a picture is as it is');
	assert.deepEqual(byId.a.grade, { saturation: 20 });
});

test('what shows at a time: each layer lying there, with its clip’s time and how much it covers', () => {
	const all = layers(film);
	const at = (t) => showing(all, t, 25).map((s) => s.layer.id);
	assert.deepEqual(at(0), ['far-under', 'under', 'a']);
	assert.deepEqual(at(0.5), ['far-under', 'under', 'a', 'title']);
	assert.deepEqual(at(1), ['under', 'a', 'title', 'over-1'], 'the lane under ended at 1; an end is not included');
	assert.deepEqual(at(2), ['under', 'b', 'title', 'over-1'], 'the cut: the second clip from its first frame');
	assert.deepEqual(at(3.5), ['under', 'b', 'over-0', 'over-1']);
	assert.deepEqual(at(4.5), ['under', 'c', 'over-1']);
	assert.deepEqual(at(6), ['under'], 'past the storyline: what lies there, over black');
	assert.deepEqual(at(9), []);
	// A start written in decimals still takes its frame.
	assert.ok(covers({ start: 0.1 + 0.2, end: 1 }, 0.3, 25));
	assert.ok(!covers({ start: 0, end: 0.1 + 0.2 }, 0.3, 25));

	const shown = Object.fromEntries(showing(all, 2.25, 25).map((s) => [s.layer.id, s]));
	// The second clip, at 2×, a quarter of a second in: half a second of its clip on, half faded in.
	assert.equal(shown.b.at, 2.5);
	assert.equal(shown.b.opacity, 0.5);
	// The overlay at half speed, 1.25 s in: 0.625 s of its clip on, at its opacity (its fade in over).
	assert.equal(shown['over-1'].at, 4.625);
	assert.ok(close(shown['over-1'].opacity, 0.8));
	assert.equal(shown.under.opacity, 1);
});

test('a clip’s own time at its speed, held at its cut’s ends', () => {
	const l = { start: 10, inS: 2, outS: 6, speed: 2 };
	assert.equal(clipTime(l, 10), 2);
	assert.equal(clipTime(l, 11), 4);
	assert.equal(clipTime(l, 11.5), 5);
	assert.equal(clipTime(l, 13), 6, 'its last frame held');
	assert.equal(clipTime(l, 9), 2);
	assert.equal(clipTime({ start: 0, inS: 1, outS: 2, speed: 0.25 }, 2), 1.5);
});

test('how much a layer covers: its opacity through its fades', () => {
	const byId = Object.fromEntries(layers(film).map((l) => [l.id, l]));
	// The overlay fades in over its first second, up to its 0.8.
	assert.ok(close(covering(byId['over-1'], 1.5), 0.4));
	assert.ok(close(covering(byId['over-1'], 3), 0.8));
	// The second clip fades out over its last second: to black.
	assert.ok(close(covering(byId.b, 3.75), 0.25));
	assert.equal(covering(byId.a, 1), 1);
});

test('what is heard: each clip’s own sound unless it is apart, and each sound apart where it is laid', () => {
	const heard = sounds(film);
	assert.deepEqual(heard.map((s) => [s.id, s.of]), [['a', 'a'], ['over-0', 'over-0'], ['over-1', 'over-1'], ['s', null]]);
	const apart = heard.at(-1);
	assert.deepEqual([apart.start, apart.end, apart.inS, apart.speed], [2, 4, 2, 2]);
	const edit = { volumeDb: 0, muted: false };
	assert.equal(level(apart, 2.5, edit), 1);
	assert.ok(close(level(apart, 3.5, edit), 0.5), 'its fade out');
	assert.equal(level(apart, 1.9, edit), 0);
	assert.equal(level(apart, 4, edit), 0);
	assert.equal(level(apart, 2.5, { volumeDb: 0, muted: true }), 0);
	assert.ok(close(level(apart, 2.5, { volumeDb: -20, muted: false }), 0.1));
	assert.ok(close(level(apart, 2.5, { volumeDb: 6, muted: false }), 10 ** 0.3), 'a clip raised is louder than its own level');
	assert.equal(level(apart, 2.5, undefined), 0, 'a clip not read yet is not heard');
	// A video overlay's sound fades with its picture.
	const over = heard.find((s) => s.id === 'over-1');
	assert.ok(close(level(over, 1.5, edit), 0.5));
});

test('a player keeps ready what is near, and runs a clip up to its cut', () => {
	const all = layers(film);
	assert.deepEqual(near(all, 0, 2).map((l) => l.id), ['far-under', 'under', 'a', 'b', 'title', 'over-1']);
	assert.deepEqual(near(all, 4.5, 2, 2).map((l) => l.id), ['under', 'b', 'c', 'over-0', 'over-1']);
	const l = { start: 10, inS: 2, outS: 6, speed: 2 };
	// A quarter of a second before its cut, at 2×: half a second before its in point, running.
	assert.deepEqual(cue(l, 9.75), { at: 1.5, early: true });
	assert.deepEqual(cue(l, 10.5), { at: 3, early: false });
	// Cut at its very start: nothing to run up through.
	assert.deepEqual(cue({ start: 10, inS: 0, outS: 6, speed: 1 }, 9.75), { at: 0, early: true });
});

test('a player’s clock keeps to the picture of the clip on screen', () => {
	const [frame, far] = [1 / 30, 0.3];
	// The picture a little ahead, turning over: taken as it is within a frame, else eased to, a fifth of the way.
	assert.equal(follow(1, 1.016, 1.03, frame, true, far), 1.03);
	assert.ok(close(follow(1, 1.016, 1.116, frame, true, far), 1.036));
	// Ahead but not turning over (paused, seeking, stalled): the clock is not drawn on by where the film stands.
	assert.equal(follow(1, 1.016, 1.116, frame, false, far), 1.016);
	// The picture behind by less than a frame (a frame holds until the next): the clock runs on.
	assert.equal(follow(1, 1.016, 1.0, frame, true, far), 1.016);
	// A film that stalls: the clock stands a frame past it, however long (it is not left behind, to be sought).
	let clock = 1;
	for (let i = 1; i <= 120; i++) clock = follow(clock, clock + 1 / 60, 1.0, frame, false, far);
	assert.ok(close(clock, 1 + frame), `the clock stood at ${clock}`);
	// And goes on with it, never back.
	assert.ok(close(follow(clock, clock + 1 / 60, 1.005, frame, true, far), 1.005 + frame));
	assert.equal(follow(1.2, 1.216, 1.0, frame, true, far), 1.2, 'never back');
	// Far apart, either way: the playhead was moved, and the clip is sought instead.
	assert.equal(follow(1, 1.016, 1.4, frame, true, far), null);
	assert.equal(follow(5, 5.016, 4.7, frame, false, far), null);
});

test('the clock keeps to the clip on screen: never to one playing under another for its sound', () => {
	// The owner's timeline (2026-12-25): a storyline clip, heard, under a clip on the lane above that covers the frame
	// from 12.63 to 21.68; the storyline's next clip after it.
	const under = { id: 'under', start: 0, sound: {}, veiled: [{ from: 12.63, to: 21.68 }] };
	const over = { id: 'over', start: 12.63, sound: {}, veiled: [] };
	const next = { id: 'next', start: 25.05, sound: {} };
	// Where the clip over it covers the frame, that one leads, whichever is told first, heard or silent.
	assert.equal(leading([under, over], 13)?.id, 'over');
	assert.equal(leading([over, under], 19.14)?.id, 'over');
	assert.equal(leading([under, { ...over, sound: null }], 13)?.id, 'over');
	// Both seen (the one over fading in or out, before and after the veil): the one heard, then the earliest.
	assert.equal(leading([under, { ...over, sound: null }], 21.7)?.id, 'under');
	assert.equal(leading([over, under], 21.7)?.id, 'under');
	assert.equal(leading([next, under], 25.05)?.id, 'under');
	// The veiled one alone (the film over it has none to play yet) leads all the same; none of none.
	assert.equal(leading([under], 13)?.id, 'under');
	assert.equal(leading([], 13), null);
});

test('a title’s look is a share of the frame, as the export draws it', () => {
	const look = titleLook({ size: 0.1, box: true, bold: true, align: 'leading', colour: '#ff0000' }, size(1920, 1080));
	assert.equal(look.font, 108);
	assert.ok(close(look.pad, 48.6));
	assert.ok(close(look.radius, 0.6 * 48.6));
	assert.deepEqual([look.maxWidth, look.colour, look.weight, look.align, look.box], [1728, '#ff0000', 700, 'left', true]);
	const plain = titleLook(undefined, size(960, 540));
	assert.ok(close(plain.font, 0.06 * 540) && close(plain.pad, 0.15 * 0.06 * 540));
	assert.deepEqual([plain.colour, plain.weight, plain.align, plain.box], ['#ffffff', 400, 'center', false]);
	assert.equal(titleLook({ colour: 'red; x' }, size(100, 100)).colour, '#ffffff', 'only a colour is a colour');
});

// ---------- where a picture sits in the frame: the server's and the phone's tests

test('a portrait picture fits a portrait frame and moves, scales and turns about its centre', () => {
	const [source, frame] = [size(3016, 4216), size(2160, 3840)];
	const fitted = corners(whole(undefined), source, frame, false);
	const h = (4216 * 2160) / 3016;
	assert.ok(near2(fitted[0], [0, (3840 - h) / 2]) && near2(fitted[2], [2160, (3840 + h) / 2]), JSON.stringify(fitted));
	// Half the size, a quarter of the frame to the right: its centre at 3/4 across.
	const half = corners(whole({ x: 0.25, scale: 0.5 }), source, frame, false);
	assert.ok(close((half[0].x + half[2].x) / 2, 1620) && close((half[0].y + half[2].y) / 2, 1920));
	assert.ok(close(half[1].x - half[0].x, 1080));
	// A quarter turn clockwise: the top left corner goes to the top right.
	const quarter = corners(whole({ rotation: 90 }), source, frame, false);
	assert.ok(quarter[0].x > 1080 && quarter[0].y < 1920, JSON.stringify(quarter));
	// The matrix and its inverse meet.
	const m = matrix(whole({ x: 0.1, y: -0.2, scale: 1.3, rotation: 17 }), source, frame, true);
	assert.ok(near2(apply(inverted(m), apply(m, { x: 100, y: 200 })), [100, 200], 1e-6));
});

test('a crop keeps the rest where it was', () => {
	const [source, frame] = [size(1000, 500), size(1000, 500)];
	const t = whole({ crop: { left: 0.1, top: 0.2, right: 0.3 } });
	const k = keptRect(t, source);
	assert.ok(k.x === 100 && k.y === 100 && close(k.width, 600) && k.height === 400, JSON.stringify(k));
	const c = corners(t, source, frame, false);
	assert.ok(near2(c[0], [100, 100]) && near2(c[2], [700, 500]), JSON.stringify(c));
	// Never less than a hundredth.
	assert.ok(close(keptRect(whole({ crop: { left: 0.7, right: 0.7 } }), source).width, 10));
});

test('a moved, scaled and cropped picture lands where its corners say; filling covers the frame', () => {
	const c = corners(whole({ x: 0.25, scale: 0.5, crop: { top: 0.5 } }), size(64, 32), size(64, 64), false);
	assert.ok(near2(c[0], [32, 32]) && near2(c[2], [64, 40]), JSON.stringify(c));
	const filled = corners(whole(undefined), size(320, 180), size(144, 144), true);
	assert.ok(near2(filled[0], [-56, 0]) && near2(filled[2], [200, 144]), JSON.stringify(filled));
	const fitted = corners(whole(undefined), size(320, 180), size(144, 144), false);
	assert.ok(near2(fitted[0], [0, 31.5]) && near2(fitted[2], [144, 112.5]), JSON.stringify(fitted));
	// A title lies at its own size, never fitted: 200 × 50 in the frame's pixels, centred.
	const title = corners(whole(undefined), size(200, 50), size(1920, 1080), false, true);
	assert.ok(near2(title[0], [860, 515]) && near2(title[2], [1060, 565]), JSON.stringify(title));
});

test('a transform is kept only when it moves something, a missing key its default', () => {
	assert.equal(kept(whole(undefined)), undefined);
	assert.equal(kept(whole({})), undefined);
	assert.ok(isIdentity(whole({ crop: {} })));
	assert.deepEqual(kept(whole({ x: 0.1 })), { x: 0.1, y: 0, scale: 1, rotation: 0 });
	assert.deepEqual(kept(whole({ crop: { top: 0.2 } })), { x: 0, y: 0, scale: 1, rotation: 0, crop: { left: 0, top: 0.2, right: 0, bottom: 0 } });
	assert.deepEqual(whole({ scale: 2, rotation: 'x' }), { x: 0, y: 0, scale: 2, rotation: 0, crop: { left: 0, top: 0, right: 0, bottom: 0 } });
});

test('the frame’s middle and the square angles catch a picture', () => {
	const c = caught(whole({ x: 0.004, y: -0.2, rotation: 91.5 }));
	assert.deepEqual([c.transform.x, c.transform.y, c.transform.rotation], [0, -0.2, 90]);
	assert.deepEqual(c.by, ['across', 'angle']);
	const free = caught(whole({ x: 0.02, y: 0.011, rotation: 43 }));
	assert.deepEqual(free.by, []);
	assert.deepEqual([free.transform.x, free.transform.rotation], [0.02, 43]);
	assert.deepEqual(caught(whole({ x: 0.5, y: 0.009, rotation: -179 })).by, ['down', 'angle']);
	assert.equal(caught(whole({ rotation: -179 })).transform.rotation, -180);
});

test('a drag moves by shares of the viewer; a corner scales about the centre; the handle above turns', () => {
	const viewer = size(800, 450);
	const m = moved(whole(undefined), 80, -45, viewer);
	assert.ok(close(m.x, 0.1) && close(m.y, -0.1));
	// The pointer twice as far from the centre: twice the size, within what the tool allows.
	const base = whole({ x: 0.25 });
	const centre = { x: 600, y: 225 };
	assert.ok(close(cornerScaled(base, { x: centre.x + 100, y: centre.y + 50 }, { x: centre.x + 200, y: centre.y + 100 }, viewer).scale, 2));
	assert.equal(cornerScaled(base, { x: centre.x + 100, y: centre.y }, { x: centre.x + 100000, y: centre.y }, viewer).scale, 20);
	assert.equal(cornerScaled(base, { x: centre.x + 100, y: centre.y }, centre, viewer).scale, 0.05);
	assert.equal(scaled(whole({ scale: 10 }), 3).scale, 20);
	// From above the centre round to its right: a quarter turn clockwise; and the short way round past half a turn.
	const mid = { x: 400, y: 225 };
	assert.ok(close(turned(whole(undefined), { x: mid.x, y: mid.y - 100 }, { x: mid.x + 100, y: mid.y }, viewer).rotation, 90));
	assert.ok(close(turned(whole({ rotation: 10 }), { x: mid.x - 100, y: mid.y - 1 }, { x: mid.x - 100, y: mid.y + 1 }, viewer).rotation, 10 - 2 * (Math.atan2(1, 100) * 180) / Math.PI));
});

test('an edge’s handle crops its side along the picture’s own axes', () => {
	const [source, frame] = [size(1000, 500), size(1000, 500)];
	const base = whole(undefined);
	assert.ok(close(cropDragged(base, 'left', 100, 30, source, frame, false).crop.left, 0.1));
	assert.ok(close(cropDragged(base, 'right', -250, 0, source, frame, false).crop.right, 0.25));
	assert.ok(close(cropDragged(base, 'top', 0, 50, source, frame, false).crop.top, 0.1));
	assert.ok(close(cropDragged(base, 'bottom', 0, -50, source, frame, false).crop.bottom, 0.1));
	assert.equal(cropDragged(base, 'left', -40, 0, source, frame, false).crop.left, 0, 'no further than the edge');
	// The picture keeps a hundredth of itself.
	assert.ok(close(cropDragged(whole({ crop: { right: 0.5 } }), 'left', 900, 0, source, frame, false).crop.left, 0.49));
	// Turned a quarter and at half its size: a drag down the screen is a drag across the picture, twice as far in it.
	const turnedHalf = whole({ rotation: 90, scale: 0.5 });
	assert.ok(close(cropDragged(turnedHalf, 'left', 0, 50, source, frame, false).crop.left, 0.1));
	assert.ok(close(cropDragged(turnedHalf, 'left', 50, 0, source, frame, false).crop.left, 0));
});

test('the reading and the box the picture is laid in', () => {
	assert.equal(reading(whole(undefined)), '100 % · 0°');
	assert.equal(reading(whole({ scale: 1.2, rotation: 14.6, crop: { left: 0.1 } })), '120 % · 15° · cropped');
	assert.equal(reading(whole({ rotation: -0.2 })), '100 % · 0°');
	// A 4:3 picture in a 16:9 viewer: as high as it, centred; filling, as wide.
	const fitted = boxCss(whole({ x: 0.25, y: -0.5, scale: 2, rotation: 30 }), size(400, 300), size(1600, 900), false);
	assert.deepEqual([fitted.width, fitted.height], [1200, 900]);
	assert.equal(fitted.transform, 'translate(-50%, -50%) translate(400px, -450px) rotate(30deg) scale(2)');
	assert.equal(fitted.clip, 'none');
	const filled = boxCss(whole({ crop: { left: 0.1, bottom: 0.25 } }), size(400, 300), size(1600, 900), true);
	assert.deepEqual([filled.width, filled.height], [1600, 1200]);
	assert.equal(filled.clip, 'inset(0% 0% 25% 10%)');
	// The box, placed by its CSS, has the corners the matrix gives.
	const t = whole({ x: 0.1, y: 0.2, scale: 0.5 });
	const c = corners(t, size(400, 300), size(1600, 900), false);
	const b = boxCss(t, size(400, 300), size(1600, 900), false);
	assert.ok(near2(c[0], [800 + 160 - (b.width * 0.5) / 2, 450 + 180 - (b.height * 0.5) / 2]), JSON.stringify(c));
});

test('a picture covers the whole frame only where nothing of the frame is left bare', () => {
	const frame = size(1920, 1080);
	// The frame's own shape, fitted: all of it; a size told a pixel off still does.
	assert.ok(fillsFrame(whole(undefined), size(1280, 720), frame, false));
	assert.ok(fillsFrame(whole(undefined), size(1279, 720), frame, false));
	// Another shape, fitted, leaves bars; filling the frame, none.
	assert.ok(!fillsFrame(whole(undefined), size(720, 1280), frame, false));
	assert.ok(fillsFrame(whole(undefined), size(720, 1280), frame, true));
	// Smaller, moved, turned or cropped: not all of it. Larger and moved a little: still all.
	assert.ok(!fillsFrame(whole({ scale: 0.5 }), size(1280, 720), frame, false));
	assert.ok(!fillsFrame(whole({ x: 0.1 }), size(1280, 720), frame, false));
	assert.ok(!fillsFrame(whole({ rotation: 10 }), size(1280, 720), frame, false));
	assert.ok(!fillsFrame(whole({ crop: { left: 0.1 } }), size(1280, 720), frame, false));
	assert.ok(fillsFrame(whole({ scale: 1.5, x: 0.1, rotation: 2 }), size(1280, 720), frame, false));
	assert.ok(fillsFrame(whole({ rotation: 180 }), size(1280, 720), frame, false));
});

test('a clip is veiled while a film over it covers the frame, opaque, outside its fades', () => {
	const t = {
		id: 'p2', name: 'V', width: 1920, height: 1080, fps_num: 30, fps_den: 1, updated: 0,
		items: [{ id: 'a', key: 'ka', in_s: 0, out_s: 4 }, { id: 'b', key: 'kb', in_s: 0, out_s: 4 }],
		overlays: [
			{ id: 'under', kind: 'video', key: 'ku', in_s: 0, out_s: 6, at_s: 1, lane: -1 },
			{ id: 'over', kind: 'video', key: 'ko', in_s: 0, out_s: 3, at_s: 2, lane: 0, fade_in: 0.5, fade_out: 1 },
			{ id: 'faint', kind: 'video', key: 'ko', in_s: 0, out_s: 1, at_s: 6.5, lane: 0, opacity: 0.5 },
			{ id: 'small', kind: 'video', key: 'ko', in_s: 0, out_s: 1, at_s: 6.5, lane: 1, transform: { scale: 0.5 } },
			{ id: 'words', kind: 'title', key: 'title', in_s: 0, out_s: 8, at_s: 0, lane: 2, title: { text: 'Hi' } }
		]
	};
	const all = layers(t);
	assert.deepEqual(all.map((l) => l.id), ['under', 'a', 'b', 'over', 'faint', 'small', 'words']);
	const fills = (l) => !l.transform;
	const of = (id) => veils(all, all.findIndex((l) => l.id === id), fills);
	// The storyline's first clip (0 to 4) under the clip on lane 0 (2 to 5, opaque from 2.5 to 4): veiled from 2.5 to
	// its end; the second (4 to 8) not at all, the other fading from 4.
	assert.deepEqual(of('a'), [{ from: 2.5, to: 4 }]);
	assert.deepEqual(of('b'), []);
	// The lane under the storyline (1 to 7) lies under both storyline clips, one after the other: one stretch.
	assert.deepEqual(of('under'), [{ from: 1, to: 7 }]);
	// Nothing veils the top ones; one that is faint, small or a title veils nothing; nor does any where none fills.
	assert.deepEqual(of('over'), []);
	assert.deepEqual(of('small'), []);
	assert.deepEqual(veils(all, 0, () => false), []);
});
