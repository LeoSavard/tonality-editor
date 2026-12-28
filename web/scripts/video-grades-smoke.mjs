// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A clip's grade is its settings, not a frame (module `video-editor`; docs/VIDEO.md, "A clip's grade"; the owner,
// 2026-12-26; docs/PEER.md S-73, answering the phone's P-85). On the clip's page, Grade this frame opens the frame in
// the photo editor at the clip's grade and the way back keeps its edit as the clip's `grade`, no still; graded again on
// another frame, the editor starts from the first grade. Put on a timeline, the clip's piece takes a copy of it. The
// library's grade changed, the timeline keeps its look: the piece keeps its copy, and the pieces with no grade of their
// own (a storyline clip, a video on a lane, as a phone's older timeline has them) are given the old one by the server;
// the viewer's frames are drawn with the pieces' grades. Graded on the timeline page, the piece's own grade changes
// and the library's doesn't. An identity grade has no graded preview.
//
//   node web/scripts/video-grades-smoke.mjs <base-url> <film>
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-editor` built in and the film
// in `[video] folders` (dev/release-check's `video` profile: street-sdr.mp4).
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, filmName] = process.argv.slice(2);
if (!filmName) throw new Error('usage: video-grades-smoke.mjs <base-url> <film>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const get = async (path) => (await fetch(`${base}${path}`)).json();
const until = async (what, ok, seconds = 20) => {
	for (let i = 0; i < seconds * 4; i++) {
		const v = await what();
		if (ok(v)) return v;
		await wait(250);
	}
	return null;
};
const ev = (g) => g?.exposure?.ev;
/** A frame graded in the editor, as its save sends it: its exposure moved to `to`, from the version it shows. */
const gradeFrame = async (still, to) => {
	const now = await get(`/api/assets/${still}/edit`);
	const r = await fetch(`${base}/api/assets/${still}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ edit: { ...now.edit, exposure: { ...now.edit.exposure, ev: to } }, base: now.head }) });
	return r.ok;
};

const caps = await get('/api/capabilities');
check(caps.modules?.includes('video-editor'), 'the server reports the module');
await scanned(base, 1);
const { clips } = await get('/api/video/clips');
const film = clips.find((c) => c.name === filmName);
check(!!film, `the film is a clip (${filmName})`);
const key = film.key;
await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: '{}' });
let timelineId = null;

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--autoplay-policy=no-user-gesture-required'] });
const failures = [];
try {
	const page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
	page.on('pageerror', (e) => {
		failures.push(`${new URL(page.url()).pathname}: ${e.message}`);
		console.log(`page error at ${page.url()}: ${e.stack}`);
	});
	const editorAt = async () => {
		await page.waitForURL(/\/edit\/[0-9a-f]{40}\?back=/, { timeout: 60000 });
		return new URL(page.url()).pathname.split('/').pop();
	};
	const goBack = async (label) => {
		const back = page.getByRole('link', { name: label }).first();
		await back.waitFor({ timeout: 30000 });
		await back.click();
	};

	// ---------- graded on its page: the settings kept on the clip, not the frame
	await page.goto(`${base}/videos/${key}`, { waitUntil: 'networkidle' });
	await page.getByText('As it came: no grade yet.').waitFor({ timeout: 30000 });
	await page.getByRole('button', { name: 'Grade this frame' }).click();
	const first = await editorAt();
	const named = async (still) => (await get('/api/recent')).find((r) => r.assetKey === still)?.fileName;
	const firstName = await named(first);
	check((await get(`/api/assets/${first}/edit`)).edit.exposure?.ev === 0, 'Grade this frame opens the frame as it came, the clip having no grade');
	check(await gradeFrame(first, 0.6), 'graded in the editor');
	await goBack('Back to the clip');
	await page.getByText('Every frame gets this grade').waitFor({ timeout: 15000 });
	let clip = await get(`/api/video/clips/${key}`);
	check(ev(clip.edit.grade) === 0.6 && !clip.edit.still && ev(clip.grade) === 0.6, 'the way back keeps the frame’s edit as the clip’s grade, and no still');

	// Graded again on another frame: it starts from the first grade, its history beginning there.
	const strip = page.getByTestId('video.strip');
	const playhead = async () => Number(await page.locator('[data-at]').getAttribute('data-at'));
	for (let i = 0; i < 20 && (await playhead()) < 0.5; i++) {
		await strip.focus();
		await page.keyboard.press('Shift+ArrowRight');
		await wait(200);
	}
	check((await playhead()) >= 0.5, `the playhead moved on (${await playhead()} s)`);
	await page.getByRole('button', { name: 'Grade this frame' }).click();
	const second = await editorAt();
	// A picture of its own (the test film's bars are the same in every frame, so the two may share a content key).
	const secondName = await named(second);
	check(!!secondName && secondName !== firstName, `another frame, another picture to grade on (${firstName}, then ${secondName})`);
	const opened = await get(`/api/assets/${second}/edit`);
	check(ev(opened.edit) === 0.6, `the second time starts from the first grade (${ev(opened.edit)})`);
	const history = await get(`/api/assets/${second}/history`);
	const under = history.nodes?.find((n) => n.id === 'original');
	check(history.nodes?.length >= 2 && ev(under?.edit) === 0, 'and the editor’s history goes back from it to the frame as it came');
	check(await gradeFrame(second, 0.9), 'graded again');
	await goBack('Back to the clip');
	clip = await until(() => get(`/api/video/clips/${key}`), (c) => ev(c.edit.grade) === 0.9);
	check(!!clip, 'the clip’s grade is the second one');

	// ---------- put on a timeline: the piece takes a copy of the library's grade
	const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke grades' }) })).json();
	timelineId = made.id;
	await page.goto(`${base}/videos/timelines/${timelineId}`, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'Import', exact: true }).click();
	await page.getByRole('menuitem', { name: 'Import from your server' }).click();
	const add = page.getByRole('dialog', { name: 'Import from your server' });
	const tile = add.locator('li button').filter({ hasText: filmName });
	await add.getByRole('tablist').waitFor({ timeout: 15000 });
	for (let depth = 0; depth < 5 && !(await tile.isVisible()); depth++) {
		await wait(500);
		if (await tile.isVisible()) break;
		const pressed = add.locator('button[aria-pressed="true"]');
		if (!(await pressed.count())) await add.locator('button[aria-pressed]').first().click();
		else {
			const sub = add.locator('ul button').filter({ hasText: '📁' }).first();
			if (await sub.isVisible()) await sub.click();
		}
	}
	await tile.click();
	await page.getByRole('region', { name: 'Waiting to go on the timeline' }).waitFor({ timeout: 15000 });
	await page.getByRole('button', { name: /, waiting$/ }).first().click();
	await page.getByRole('menuitem', { name: 'Put in the storyline' }).click();
	let t = await until(() => get(`/api/video/timelines/${timelineId}`), (r) => r.timeline.items.length === 1, 30);
	check(!!t && ev(t.timeline.items[0].grade) === 0.9, `the piece put on the timeline has a copy of the clip’s grade (${ev(t?.timeline.items[0].grade)})`);

	// A storyline clip and a video on a lane with no grade of their own (a phone's older timeline), saved elsewhere.
	const seconds = Math.min(film.duration - 0.1, 2);
	const mine = t.timeline.items[0];
	const withOthers = { ...t.timeline, items: [mine, { id: 'follows', key, in_s: 0, out_s: seconds }], overlays: [{ id: 'lane', kind: 'video', key, in_s: 0, out_s: 1, at_s: 0.2, lane: 0 }] };
	const saved = await fetch(`${base}/api/video/timelines/${timelineId}`, { method: 'PUT', headers: { ...json, 'if-match': `"${t.head}"` }, body: JSON.stringify(withOthers) });
	check(saved.ok, 'pieces with none of their own added');
	const graded = async (grade) => (await (await fetch(`${base}/api/video/clips/${key}/graded`, { method: 'POST', headers: json, body: JSON.stringify(grade ? { grade } : {}) })).json()).version;
	const look = await graded(mine.grade);

	// ---------- the library's grade changed: the timeline keeps its look
	clip = await get(`/api/video/clips/${key}`);
	const changed = await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ ...clip.edit, grade: { ...clip.edit.grade, exposure: { ev: -0.5 } } }) });
	check(changed.ok, 'the library’s grade changed');
	t = await get(`/api/video/timelines/${timelineId}`);
	const lane = t.timeline.overlays[0];
	check(ev(t.timeline.items[0].grade) === 0.9, 'the piece keeps its copy');
	check(ev(t.timeline.items[1].grade) === 0.9 && ev(lane.grade) === 0.9, 'the pieces with none of their own were given the grade they played with');
	check((await graded(t.timeline.items[1].grade)) === look && (await graded(lane.grade)) === look, 'each plays the graded preview it played before');
	const versions = await get(`/api/video/timelines/${timelineId}/history`);
	check(versions.head === t.head && versions.nodes.length >= 3, 'kept as a version of the timeline');
	// The page shows them so: each frame of the clip it draws is asked with the piece's own grade, none with the library's.
	await page.reload({ waitUntil: 'networkidle' });
	const drawn = await until(
		() => page.evaluate(() => [...document.querySelectorAll('img')].map((i) => i.getAttribute('src') ?? '').filter((s) => s.includes('/poster?'))),
		(srcs) => srcs.length > 0,
		30
	);
	const grades = (drawn ?? []).map((s) => new URL(s, base).searchParams.get('grade')).map((g) => (g ? ev(JSON.parse(g)) : null));
	check(grades.length > 0 && grades.every((g) => g === 0.9), `the viewer and the strip draw every piece with its own grade (${[...new Set(grades)].join(', ')})`);

	// ---------- graded on the timeline: the piece's own grade, the library's left alone
	await page.locator('[data-block="item:0"]').first().click();
	await page.getByRole('button', { name: 'Grade the clip on the frame under the playhead' }).click();
	const third = await editorAt();
	check(ev((await get(`/api/assets/${third}/edit`)).edit) === 0.9, 'Grade on the timeline opens the frame at the piece’s grade');
	check(await gradeFrame(third, 0.2), 'graded in the editor');
	await goBack('Back to the timeline');
	t = await until(() => get(`/api/video/timelines/${timelineId}`), (r) => ev(r.timeline.items[0].grade) === 0.2, 30);
	check(!!t, 'the way back keeps it as the piece’s own grade, in the timeline');
	check(ev(t.timeline.items[1].grade) === 0.9 && ev((await get(`/api/video/clips/${key}`)).grade) === -0.5, 'the other pieces and the library’s grade are as they were');

	// ---------- a grade's values outside their sliders' ranges are kept to them, and the save names each (DESIGN.md §4,
	// "Values kept to their range"): the clip's in the library, and a piece's in a timeline
	const wild = await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ ...(await get(`/api/video/clips/${key}`)).edit, grade: { saturation: 1e308, exposure: { ev: -0.5 } } }) });
	const keptClip = await wild.json();
	check(wild.ok && keptClip.clamped?.join() === 'grade.saturation' && keptClip.grade.saturation === 100 && ev(keptClip.grade) === -0.5, `a clip's grade is kept to its ranges, and named (${keptClip.clamped})`);
	t = await get(`/api/video/timelines/${timelineId}`);
	const piece = { ...t.timeline.items[1], grade: { ...t.timeline.items[1].grade, vibrance: -250 } };
	const kept = await fetch(`${base}/api/video/timelines/${timelineId}`, { method: 'PUT', headers: { ...json, 'if-match': `"${t.head}"` }, body: JSON.stringify({ ...t.timeline, items: [t.timeline.items[0], piece] }) });
	const keptTimeline = await kept.json();
	check(kept.ok && keptTimeline.clamped?.join() === 'items[1].grade.vibrance' && keptTimeline.items[1].grade.vibrance === -100 && ev(keptTimeline.items[1].grade) === 0.9, `a piece's grade is kept to its ranges, and named (${keptTimeline.clamped})`);

	// ---------- an identity grade is none
	const none = await (await fetch(`${base}/api/video/clips/${key}/graded`, { method: 'POST', headers: json, body: JSON.stringify({ grade: { processVersion: 12 } }) })).json();
	check(none.state === 'none', `an identity grade has no graded preview (${none.state})`);
	check(!failures.length, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
	console.log(`${steps.length} checks passed`);
} finally {
	if (timelineId) await fetch(`${base}/api/video/timelines/${timelineId}`, { method: 'DELETE' });
	await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: '{}' });
	await browser.close();
}
