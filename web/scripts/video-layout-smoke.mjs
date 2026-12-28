// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline page's layout and its full screen (module `video-editor`; the owner, 2026-12-23: "place the audio meter
// left of the timeline, not the video player", "make the video player and timeline adapt to the available space,
// always favour the biggest player possible", "a way to watch full screen and have play controls in that mode").
// At an upright phone's size, a phone on its side and a computer's: the picture fills its area across or down; the
// timeline keeps its minimum and takes more only where the picture's width holds it back; the meter sits left of the
// timeline, below the picture. Full screen: the picture's area covers the window, its controls play and pause and move
// the playhead, they hide while playing and come back on a move, and F or Escape leaves.
// The Level beside the meter (the owner, 2026-12-28: "place the volume slider next to the audio meter"), on an
// iPhone's page (402 × 714 at 3×, touch) and a computer's, with a silent film and one with sound side by side: a piece
// with sound chosen shows the Level upright, between the meter and the timeline, about the meter's height and 44 px
// wide to a finger; the timeline doesn't move as it comes (the silent piece chosen first: the same timing row, no
// Level), and choosing moves it at most by the timing row. Dragged, the piece's level changes, the page doesn't scroll
// and the playhead stays; let go, one step of Undo; a double tap brings 0 dB back. For the left hand, meter and Level
// go right of the timeline, mirrored.
//   node web/scripts/video-layout-smoke.mjs <base-url> <film> <film with sound> <out dir>
import * as playwright from 'playwright';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { scanned } from './video-library.mjs';

const [base, filmName, soundName, out] = process.argv.slice(2);
if (!out) throw new Error('usage: video-layout-smoke.mjs <base-url> <film> <film with sound> <out dir>');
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
const toned = clips.find((c) => c.name === soundName);
check(!!toned?.hasAudio && film.hasAudio === false, `${soundName} is a clip with sound, ${filmName} one without`);
/** A clip's preview, made before the page asks. */
const preview = async (clip) => {
	let p;
	for (let i = 0; i < 240; i++) {
		p = await (await fetch(`${base}/api/video/clips/${clip.key}/proxy`, { method: 'POST' })).json();
		if (p.state !== 'queued' && p.state !== 'making') break;
		await wait(500);
	}
	check(p.state === 'ready', `${clip.name}: its preview is made (${p.state})`);
};
await preview(film);
await preview(toned);
const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke layout' }) })).json();
// The film three times over: long enough to play past the moment the controls hide (2.5 s and their fade).
const piece = film.duration - 0.2;
const length = 3 * piece;
check(length > 4.5, `three times the film is long enough to watch the controls hide (${length.toFixed(1)} s)`);
const items = ['one', 'two', 'three'].map((id) => ({ id, key: film.key, in_s: 0.1, out_s: 0.1 + piece }));
const timeline = { ...made, width: 1920, height: 1080, fps_num: 30, items };
check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a 16:9 timeline of the film is kept');
// A timeline of the silent film and the toned one, for the Level.
const sounded = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke level' }) })).json();
const quiet = { id: 'quiet', key: film.key, in_s: 0.1, out_s: Math.min(film.duration - 0.1, 2.1) };
const tone = { id: 'tone', key: toned.key, in_s: 0.1, out_s: Math.min(toned.duration - 0.1, 3.1) };
check((await fetch(`${base}/api/video/timelines/${sounded.id}`, { method: 'PUT', headers: json, body: JSON.stringify({ ...sounded, width: 1920, height: 1080, fps_num: 30, items: [quiet, tone] }) })).ok, 'a timeline of the silent film and the toned one is kept');
const settings = await (await fetch(`${base}/api/settings`)).json();
const hand = (handedness) => fetch(`${base}/api/settings`, { method: 'PUT', headers: json, body: JSON.stringify({ ...settings, handedness }) });
await hand('right');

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

	// ---------- the Level, upright beside the meter
	/** The toned piece's own level as kept, dB (Off: null), once `ok` says it is as wanted (saves go a moment after). */
	const keptLevel = async (ok) => {
		let level;
		for (let i = 0; i < 40; i++) {
			const t = (await (await fetch(`${base}/api/video/timelines/${sounded.id}`)).json()).timeline;
			const i1 = t.items.find((i) => i.id === 'tone');
			level = i1.muted ? null : (i1.gain_db ?? 0);
			if (ok(level)) return level;
			await wait(150);
		}
		return level;
	};
	/** The meter, the Level's column and its slider, the timeline, the timing row, the time said, the page's scroll. */
	const parts = (page) =>
		page.evaluate(() => {
			const box = (sel) => {
				const r = document.querySelector(sel)?.getBoundingClientRect();
				return r ? { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height } : null;
			};
			return {
				meter: box('[role="group"][aria-label="Sound level"]'),
				slot: box('[data-level-slot]'),
				slider: box('#timeline-level'),
				tracks: box('[data-testid="video.timeline"]'),
				timing: box('[role="group"][aria-label="Timing"]'),
				time: document.querySelector('[role="timer"]')?.textContent?.trim(),
				scrolled: scrollY + (document.scrollingElement?.scrollTop ?? 0) + (document.querySelector('main')?.scrollTop ?? 0)
			};
		});
	const same = (a, b) => !!a && !!b && ['left', 'top', 'width', 'height'].every((k) => Math.abs(a[k] - b[k]) <= 1);
	const at = (b) => `${Math.round(b.left)},${Math.round(b.top)} ${Math.round(b.width)} × ${Math.round(b.height)}`;
	for (const [name, options] of [
		['an iPhone', { viewport: { width: 402, height: 714 }, deviceScaleFactor: 3, hasTouch: true, ...(engine === 'firefox' ? {} : { isMobile: true }) }],
		['a computer', { viewport: { width: 1440, height: 900 } }]
	]) {
		const touch = !!options.hasTouch;
		const page = await browser.newPage(options);
		const failures = [];
		page.on('pageerror', (e) => failures.push(e.message));
		const open = async () => {
			await page.goto(`${base}/videos/timelines/${sounded.id}`);
			await page.getByRole('button', { name: 'Play', exact: true }).and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
			await page.waitForFunction(() => [...document.querySelectorAll('video')].some((v) => v.readyState >= 2), null, { timeout: 60000 });
			await wait(300);
		};
		const choose = async (testid) => {
			const block = page.locator(`[data-testid="${testid}"]`);
			if (touch) await block.tap();
			else await block.click();
		};
		const slider = page.locator('#timeline-level');
		await open();
		const none = await parts(page);
		check(!none.slider && !!none.slot, `${name}: nothing chosen, no Level, its place kept (${Math.round(none.slot.width)} px)`);
		await choose('video.item.0');
		await page.locator('[role="group"][aria-label="Timing"]').waitFor({ timeout: 5000 });
		await wait(200);
		const silent = await parts(page);
		check(!silent.slider, `${name}: the silent piece chosen, no Level`);
		check(silent.tracks.top - none.tracks.top <= silent.timing.height + 8 + 1, `${name}: choosing moves the timeline at most by the timing row (${Math.round(silent.tracks.top - none.tracks.top)} px, the row ${Math.round(silent.timing.height)} and its gap)`);
		await choose('video.item.1');
		await slider.waitFor({ timeout: 5000 });
		await wait(200);
		const b = await parts(page);
		await page.screenshot({ path: join(out, `level-${name.replaceAll(' ', '-')}.png`) });
		check(same(b.tracks, silent.tracks), `${name}: the Level comes and the timeline doesn't move (${at(b.tracks)}, was ${at(silent.tracks)})`);
		check(Math.abs(b.tracks.left - none.tracks.left) <= 1 && Math.abs(b.tracks.width - none.tracks.width) <= 1, `${name}: nor sideways, its place kept while nothing was chosen`);
		check((await slider.getAttribute('aria-orientation')) === 'vertical' && (await slider.getAttribute('aria-valuetext')) === '0 dB', `${name}: the Level is upright, at 0 dB`);
		check(b.meter.right <= b.slider.left + 1 && b.slider.right <= b.tracks.left + 1, `${name}: between the meter and the timeline (meter to ${Math.round(b.meter.right)}, Level ${Math.round(b.slider.left)}–${Math.round(b.slider.right)}, timeline from ${Math.round(b.tracks.left)})`);
		check(Math.abs(b.slot.height - b.meter.height) <= 2 && b.slider.height >= 0.6 * b.meter.height, `${name}: about the meter's height (${Math.round(b.slot.height)} px, its track ${Math.round(b.slider.height)}; the meter ${Math.round(b.meter.height)})`);
		if (touch) check(b.slider.width >= 44 - 0.5, `${name}: 44 px wide to a finger (${b.slider.width} px)`);
		const figure = (await page.locator('[data-level-slot] [data-orientation="vertical"] > div:last-child').textContent())?.trim();
		check(figure === '0', `${name}: its figure under it (${figure})`);

		// Dragged down: by touch on the iPhone's page (Chromium's own touch events), by the mouse on the computer's.
		const x = b.slider.left + b.slider.width / 2;
		const y = b.slider.top + b.slider.height / 2;
		const steps = 10;
		const by = 6;
		let during = null;
		if (touch && engine === 'chromium') {
			const cdp = await page.context().newCDPSession(page);
			const point = (dy) => [{ x, y: y + dy, radiusX: 4, radiusY: 4, force: 1, id: 1 }];
			await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: point(0) });
			for (let i = 1; i <= steps; i++) {
				await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: point(i * by) });
				await wait(16);
			}
			during = await parts(page);
			await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
		} else {
			await page.mouse.move(x, y);
			await page.mouse.down();
			for (let i = 1; i <= steps; i++) {
				await page.mouse.move(x, y + i * by);
				await wait(16);
			}
			during = await parts(page);
			await page.mouse.up();
		}
		const after = await parts(page);
		const words = await slider.getAttribute('aria-valuetext');
		const value = Number(words?.replace('−', '-').replace(' dB', ''));
		check(Number.isFinite(value) && value < -3, `${name}: dragged down ${steps * by} px, the level falls (${words})`);
		check(during.scrolled === 0 && after.scrolled === 0 && same(during.tracks, b.tracks), `${name}: the page didn't scroll, nor the timeline move`);
		check(after.time === b.time, `${name}: the playhead stayed (${after.time})`);
		const kept = await keptLevel((v) => v === value);
		check(kept === value, `${name}: the piece keeps it (gain_db ${kept})`);
		const undo = page.getByRole('button', { name: 'Undo' });
		if (touch) await undo.tap();
		else await undo.click();
		check((await keptLevel((v) => v === 0)) === 0, `${name}: one Undo takes the whole drag back to 0 dB`);
		const redo = page.getByRole('button', { name: 'Redo' });
		if (touch) await redo.tap();
		else await redo.click();
		check((await keptLevel((v) => v === value)) === value, `${name}: and Redo brings it back`);
		// A double tap (a double click) brings 0 dB back; Undo and Redo let go of the piece, so it is chosen again.
		await choose('video.item.1');
		await slider.waitFor({ timeout: 5000 });
		check((await slider.getAttribute('aria-valuetext')) === words && same(await slider.boundingBox().then((r) => ({ ...r, top: r.y, left: r.x })), { ...b.slider }), `${name}: chosen again, the Level at ${words} in the same place`);
		if (touch && engine === 'chromium') {
			const cdp = await page.context().newCDPSession(page);
			for (let i = 0; i < 2; i++) {
				await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y, radiusX: 4, radiusY: 4, force: 1, id: 1 }] });
				await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
				await wait(60);
			}
		} else await slider.dblclick();
		check((await slider.getAttribute('aria-valuetext')) === '0 dB' && (await keptLevel((v) => v === 0)) === 0, `${name}: a double ${touch ? 'tap' : 'click'} brings 0 dB back, kept`);

		if (touch) {
			// The left hand: meter and Level right of the timeline, the Level still between them.
			check((await hand('left')).ok, `${name}: the controls set for the left hand`);
			await open();
			await choose('video.item.1');
			await slider.waitFor({ timeout: 5000 });
			await wait(200);
			const l = await parts(page);
			await page.screenshot({ path: join(out, `level-${name.replaceAll(' ', '-')}-left-hand.png`) });
			check(l.tracks.right <= l.slider.left + 1 && l.slider.right <= l.meter.left + 1, `${name}: for the left hand, mirrored (timeline to ${Math.round(l.tracks.right)}, Level ${Math.round(l.slider.left)}–${Math.round(l.slider.right)}, meter from ${Math.round(l.meter.left)})`);
			check(Math.abs(l.tracks.width - b.tracks.width) <= 1, `${name}: the timeline as wide as for the right hand`);
			check((await hand('right')).ok, `${name}: back to the right hand`);
		}
		check(!failures.length, `${name}: no page errors (${failures.join('; ') || 'none'})`);
		await page.close();
	}
} finally {
	await browser.close();
	await hand(settings.handedness ?? 'right');
	await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
	await fetch(`${base}/api/video/timelines/${sounded.id}`, { method: 'DELETE' });
}
console.log('video-layout: all ok');
