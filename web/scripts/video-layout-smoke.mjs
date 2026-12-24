// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline page's layout and its full screen (module `video-editor`; the owner, 2026-12-23: "place the audio meter
// left of the timeline, not the video player", "make the video player and timeline adapt to the available space,
// always favour the biggest player possible", "a way to watch full screen and have play controls in that mode").
// At an upright phone's size, a phone on its side and a computer's: the picture fills its area across or down; the
// timeline keeps its minimum and takes more only where the picture's width holds it back; the meter sits left of the
// timeline, below the picture. Full screen: the picture's area covers the window, its controls play and pause and move
// the playhead, they hide while playing and come back on a move, and F or Escape leaves.
//   node web/scripts/video-layout-smoke.mjs <base-url> <film> <out dir>
import * as playwright from 'playwright';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { scanned } from './video-library.mjs';

const [base, filmName, out] = process.argv.slice(2);
if (!out) throw new Error('usage: video-layout-smoke.mjs <base-url> <film> <out dir>');
const engine = process.env.BROWSER || 'chromium';
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
mkdirSync(out, { recursive: true });

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-editor'), 'the server reports the module');
await scanned(base, 1);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const film = clips.find((c) => c.name === filmName);
check(!!film, `${filmName} is a clip`);
let p;
for (let i = 0; i < 240; i++) {
	p = await (await fetch(`${base}/api/video/clips/${film.key}/proxy`, { method: 'POST' })).json();
	if (p.state !== 'queued' && p.state !== 'making') break;
	await wait(500);
}
check(p.state === 'ready', `its preview is made (${p.state})`);
const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke layout' }) })).json();
// The film three times over: long enough to play past the moment the controls hide (2.5 s and their fade).
const piece = film.duration - 0.2;
const length = 3 * piece;
check(length > 4.5, `three times the film is long enough to watch the controls hide (${length.toFixed(1)} s)`);
const items = ['one', 'two', 'three'].map((id) => ({ id, key: film.key, in_s: 0.1, out_s: 0.1 + piece }));
const timeline = { ...made, width: 1920, height: 1080, fps_num: 30, items };
check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a 16:9 timeline of the film is kept');
const settings = await (await fetch(`${base}/api/settings`)).json();
await fetch(`${base}/api/settings`, { method: 'PUT', headers: json, body: JSON.stringify({ ...settings, handedness: 'right' }) });

/** The page's boxes: the picture, its area, the timeline, the meter, the window. */
const boxes = (page) =>
	page.evaluate(() => {
		const box = (sel) => {
			const r = document.querySelector(sel)?.getBoundingClientRect();
			return r ? { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height } : null;
		};
		return {
			picture: box('[data-viewer="picture"]'),
			stage: box('[data-testid="video.stage"]'),
			tracks: box('[data-testid="video.timeline"]'),
			meter: box('[role="group"][aria-label="Sound level"]'),
			window: { width: innerWidth, height: innerHeight },
			rem: parseFloat(getComputedStyle(document.documentElement).fontSize)
		};
	});

const browser = await playwright[engine].launch(engine === 'chromium' ? { headless: true, args: ['--no-sandbox'] } : { headless: true });
try {
	// The timeline's minimum at each size, in rem: an upright phone's, one on its side, a computer's (the page's grid).
	for (const [name, viewport, least] of [
		['an upright phone', { width: 390, height: 844 }, 10],
		['a phone on its side', { width: 844, height: 390 }, 9],
		['a computer', { width: 1440, height: 900 }, 13]
	]) {
		const page = await browser.newPage({ viewport });
		const failures = [];
		page.on('pageerror', (e) => failures.push(e.message));
		await page.goto(`${base}/videos/timelines/${made.id}`);
		const play = page.getByRole('button', { name: 'Play', exact: true });
		await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await page.waitForFunction(() => [...document.querySelectorAll('video')].some((v) => v.readyState >= 2), null, { timeout: 60000 });
		await wait(300);
		const b = await boxes(page);
		await page.screenshot({ path: join(out, `${name.replaceAll(' ', '-')}.png`) });
		const across = Math.abs(b.picture.width - b.stage.width) <= 2;
		const down = Math.abs(b.picture.height - b.stage.height) <= 2;
		check(across || down, `${name}: the picture fills its area ${across ? 'across' : 'down'} (${Math.round(b.picture.width)} × ${Math.round(b.picture.height)} in ${Math.round(b.stage.width)} × ${Math.round(b.stage.height)})`);
		const min = least * b.rem;
		check(b.tracks.height >= min - 2, `${name}: the timeline keeps its minimum (${Math.round(b.tracks.height)} ≥ ${Math.round(min)} px)`);
		if (!across) {
			// The height held the picture back: the timeline took nothing beyond its minimum.
			check(b.tracks.height <= min + 4, `${name}: the picture held back by the height, the timeline is at its minimum (${Math.round(b.tracks.height)} px)`);
		}
		check(b.meter.right <= b.tracks.left + 1 && b.meter.top >= b.picture.bottom - 1, `${name}: the meter sits left of the timeline, below the picture`);

		// ---------- full screen
		await page.getByRole('button', { name: 'Full screen', exact: true }).click();
		await page.locator('[data-testid="video.stage"][data-full="true"]').waitFor({ timeout: 5000 });
		const f = await boxes(page);
		check(f.stage.width >= f.window.width - 1 && f.stage.height >= f.window.height - 1, `${name}: full screen covers the window (${Math.round(f.stage.width)} × ${Math.round(f.stage.height)})`);
		check(Math.abs(f.picture.width - f.stage.width) <= 2 || Math.abs(f.picture.height - f.stage.height) <= 2, `${name}: the picture fills it`);
		const controls = page.locator('[data-testid="video.full-controls"]');
		const shown = async () => Number(await controls.evaluate((el) => getComputedStyle(el).opacity)) > 0.5;
		check(await shown(), `${name}: its controls show`);
		await controls.getByRole('button', { name: 'Play' }).click();
		await controls.getByRole('button', { name: 'Pause' }).waitFor({ timeout: 5000 });
		check(true, `${name}: Play plays from full screen`);
		await page.screenshot({ path: join(out, `${name.replaceAll(' ', '-')}-full.png`) });
		await wait(3200);
		check(!(await shown()), `${name}: playing, the controls hide after a moment`);
		await page.mouse.move(f.window.width / 2, f.window.height / 2);
		await page.mouse.move(f.window.width / 2 + 20, f.window.height / 2 + 10);
		await wait(400);
		check(await shown(), `${name}: a move brings them back`);
		await controls.getByRole('button', { name: 'Pause' }).click();
		const at = await controls.getByRole('slider', { name: 'Playhead' }).inputValue();
		await controls.getByRole('slider', { name: 'Playhead' }).fill(String(Math.min(length - 0.5, 1.5)));
		await wait(300);
		const after = await controls.getByRole('slider', { name: 'Playhead' }).inputValue();
		check(Math.abs(Number(after) - Math.min(length - 0.5, 1.5)) < 0.1 && after !== at, `${name}: the playhead moves from full screen (${Number(at).toFixed(2)} → ${Number(after).toFixed(2)} s)`);
		await page.keyboard.press('Escape');
		await page.locator('[data-testid="video.stage"]:not([data-full])').waitFor({ timeout: 5000 });
		await wait(500);
		const back = await boxes(page);
		check(Math.abs(back.stage.height - b.stage.height) <= 2 && Math.abs(back.stage.width - b.stage.width) <= 2, `${name}: Escape leaves full screen, the page as it was (${Math.round(back.stage.width)} × ${Math.round(back.stage.height)}, was ${Math.round(b.stage.width)} × ${Math.round(b.stage.height)})`);
		await page.keyboard.press('f');
		await page.locator('[data-testid="video.stage"][data-full="true"]').waitFor({ timeout: 5000 });
		await page.keyboard.press('f');
		await page.locator('[data-testid="video.stage"]:not([data-full])').waitFor({ timeout: 5000 });
		check(true, `${name}: F enters full screen and leaves it`);
		check(!failures.length, `${name}: no page errors (${failures.join('; ') || 'none'})`);
		await page.close();
	}
} finally {
	await browser.close();
	await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
}
console.log('video-layout: all ok');
