// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Video (module `video`, docs/VIDEO.md): Home in two zones, the Videos page, and a clip's page: its preview played,
// its length set at the playhead, a quarter turn, its sound muted, then rendered, the movie played from the page and
// served by ranges; graded on a frame, then, with no grade, a look pasted and a preset applied as it is chosen. The
// Videos page opens its clips where they were left (the tab, the folder). The edit is put back as it came at the end.
//
//   node web/scripts/video-smoke.mjs <base-url> [clip name]
//
// Run inside the dev container with --network host, against `./dev/serve` with the module built in and a folder of
// films in `[video] folders` (TONALITY_CONFIG). The clip is the first listed, or the one named.
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, wanted] = process.argv.slice(2);
if (!base) throw new Error('usage: video-smoke.mjs <base-url> [clip name]');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
const json = { 'content-type': 'application/json' };
let key;
let presetId;
try {
	const caps = await (await fetch(`${base}/api/capabilities`)).json();
	check(caps.modules?.includes('video'), 'the server reports the module');
	check(caps.video?.ffmpeg === true, 'and its worker has ffmpeg with SVT-AV1');

	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	await page.goto(base, { waitUntil: 'networkidle' });
	check(await page.getByRole('link', { name: /^Photos/ }).isVisible(), 'Home shows Photos');
	await scanned(base, 1);
	await page.getByRole('link', { name: /^Videos/ }).click();
	await page.waitForURL(/\/videos$/);
	await page.getByRole('heading', { name: 'Clips' }).waitFor({ timeout: 60000 });
	// Every clip the scan found, under All clips (Folders lists the folders first).
	await page.getByRole('tab', { name: 'All clips' }).click();
	const tiles = page.locator('a[href^="/videos/"]:not([href^="/videos/timelines"])');
	await tiles.first().waitFor({ timeout: 30000 });
	const tile = wanted ? tiles.filter({ hasText: wanted }) : tiles.first();
	check((await tiles.count()) > 0, `Videos lists the clips (${await tiles.count()})`);
	await tile.click();
	await page.waitForURL(/\/videos\/[0-9a-f]{40}$/);
	key = page.url().split('/').pop();
	// Back on Videos, the clips open on the tab last used; and in the folder last opened.
	await page.goBack();
	await page.getByRole('heading', { name: 'Clips' }).waitFor({ timeout: 60000 });
	check(await page.getByRole('tab', { name: 'All clips' }).getAttribute('aria-selected') === 'true', 'Videos opens its clips on the tab last used');
	await page.getByRole('tab', { name: 'Folders' }).click();
	const { folders } = await (await fetch(`${base}/api/video/library`)).json();
	const folder = folders.find((f) => f.name === 'films') ?? folders[0];
	const rootTile = page.getByRole('button', { name: folder.name, exact: true }).first();
	if ((await rootTile.getAttribute('aria-pressed')) !== 'true') await rootTile.click();
	// Down the first folder each time until a folder holds films.
	const path = [];
	for (let depth = 0; depth < 4; depth++) {
		await page.getByRole('navigation', { name: 'Folder' }).waitFor({ timeout: 30000 });
		await page.waitForTimeout(500);
		if (await tiles.first().isVisible()) break;
		const sub = page.locator('ul button').filter({ hasText: '📁' }).first();
		const name = (await sub.innerText()).replace('📁', '').trim();
		path.push(name);
		await sub.click();
		await page.getByRole('navigation', { name: 'Folder' }).getByRole('button', { name, exact: true }).waitFor({ timeout: 30000 });
	}
	await tiles.first().waitFor({ timeout: 30000 });
	const subName = path.at(-1);
	await page.reload();
	await page.getByRole('heading', { name: 'Clips' }).waitFor({ timeout: 60000 });
	await tiles.first().waitFor({ timeout: 30000 });
	check(!subName || (await page.getByRole('navigation', { name: 'Folder' }).getByRole('button', { name: subName, exact: true }).isVisible()), `and reopens the folder last opened (${[folder.name, ...path].join(' / ')})`);
	await page.goto(`${base}/videos/${key}`);
	const { clip } = await (await fetch(`${base}/api/video/clips/${key}`)).json();
	check(clip.duration > 1, `the clip's page: ${clip.name}, ${clip.duration.toFixed(1)} s`);

	// The player is the timeline's viewer and strip over the clip alone (docs/PEER.md P-34): its film is in the viewer
	// once the preview is made; the strip seeks (video-player-smoke.mjs tries its gestures).
	const video = page.locator('[data-player] video').first();
	await video.waitFor({ state: 'attached', timeout: 120000 });
	check(true, 'its preview is made, and is in the player');
	const ready = await video.evaluate((v) => new Promise((ok) => {
		if (v.readyState >= 1) return ok(true);
		v.addEventListener('loadedmetadata', () => ok(true), { once: true });
		v.addEventListener('error', () => ok(false), { once: true });
		setTimeout(() => ok(false), 30000);
	}));
	check(ready, 'the browser reads the preview');
	const proxy = await fetch(`${base}/api/video/clips/${key}/proxy.mp4`, { headers: { range: 'bytes=0-99' } });
	check(proxy.status === 206 && proxy.headers.get('content-range')?.startsWith('bytes 0-99/'), 'the preview is served by ranges');

	const strip = page.getByTestId('video.strip');
	const at = async () => Number(await page.locator('[data-at]').getAttribute('data-at'));
	/** The playhead put at `t` by the strip's keys: a second, then a frame, at a time. */
	const seek = async (t) => {
		await strip.focus();
		for (let i = 0; i < 300; i++) {
			const d = t - (await at());
			if (Math.abs(d) <= 0.02) return;
			await page.keyboard.press(`${Math.abs(d) > 1 ? 'Shift+' : ''}${d > 0 ? 'ArrowRight' : 'ArrowLeft'}`);
		}
	};
	await seek(0.5);
	await page.getByRole('button', { name: 'Set in' }).click();
	await seek(Math.min(clip.duration - 0.2, 2));
	await page.getByRole('button', { name: 'Set out' }).click();
	await page.getByRole('button', { name: 'Rotate ↻' }).click();
	if (clip.hasAudio) await page.getByRole('button', { name: 'Mute' }).click();
	await page.waitForTimeout(1200);
	const kept = (await (await fetch(`${base}/api/video/clips/${key}`)).json()).edit;
	check(Math.abs(kept.inS - 0.5) < 0.05 && kept.outS > 1.5 && kept.turns === 1 && kept.muted === clip.hasAudio, 'Set in, Set out, Rotate and Mute are kept');
	const box = await page.locator('main [data-player]').first().boundingBox();
	check(box && box.height > box.width, 'the player is turned upright');

	await page.getByRole('button', { name: 'Render', exact: true }).click();
	await page.getByRole('progressbar').waitFor({ timeout: 10000 });
	check(true, 'Render shows its progress');
	const done = page.getByRole('link', { name: 'Download' });
	await done.waitFor({ timeout: 300000 });
	const href = await done.getAttribute('href');
	const movie = await fetch(`${base}${href}`, { headers: { range: 'bytes=0-15' } });
	const head = Buffer.from(await movie.arrayBuffer());
	check(movie.status === 206 && head.subarray(4, 8).toString() === 'ftyp', 'the movie is an MP4, served by ranges');
	check(/attachment/.test(movie.headers.get('content-disposition') ?? ''), 'Download offers it as a file');
	const played = page.locator('section video');
	const size = await played.evaluate((v) => new Promise((ok) => {
		const say = () => ok([v.videoWidth, v.videoHeight, v.duration]);
		v.readyState >= 1 ? say() : v.addEventListener('loadedmetadata', say, { once: true });
		v.addEventListener('error', () => ok(null), { once: true });
		setTimeout(() => ok(null), 30000);
	}));
	check(size && size[1] > size[0], `it plays on the page, turned (${size?.[0]} × ${size?.[1]}, ${size?.[2]?.toFixed(2)} s)`);
	check(size && Math.abs(size[2] - (kept.outS - kept.inS)) < 0.2, 'for the clip\'s length');

	// The grade made on a frame in the photo editor, which comes back to the clip as its grade: the settings, not the
	// frame (docs/VIDEO.md, "A clip's grade").
	await seek(1);
	await page.getByRole('button', { name: 'Grade this frame' }).click();
	await page.waitForURL(/\/edit\/[0-9a-f]{40}\?back=/, { timeout: 60000 });
	const still = new URL(page.url()).pathname.split('/').pop();
	const meta = await fetch(`${base}/api/assets/${still}/meta`);
	const opened = (await (await fetch(`${base}/api/recent`)).json()).find((r) => r.assetKey === still);
	check(meta.ok && opened?.fileName.endsWith('ms.png'), `Grade this frame opens the frame in the photo editor (${opened?.fileName})`);
	// A change made in the editor, as its save sends it.
	const frame = await (await fetch(`${base}/api/assets/${still}/edit`)).json();
	const saved = await fetch(`${base}/api/assets/${still}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ edit: { ...frame.edit, exposure: { ...frame.edit.exposure, ev: 0.4 } }, base: frame.head }) });
	check(saved.ok, 'the frame is graded in the editor');
	const back = page.getByRole('link', { name: 'Back to the clip' }).first();
	await back.waitFor({ timeout: 30000 });
	await back.click();
	await page.waitForURL(new RegExp(`/videos/${key}$`));
	await page.getByText('Every frame gets this grade').waitFor({ timeout: 15000 });
	const graded = await (await fetch(`${base}/api/video/clips/${key}`)).json();
	check(graded.edit.grade?.exposure?.ev === 0.4 && !graded.edit.still && graded.grade?.exposure?.ev === 0.4, 'the way back is the clip, its grade the frame’s edit');

	// With no grade, a look pasted (it threw on a clip with none: UX-REVIEW-2 A3), then a preset applied as it is chosen.
	const until = async (want) => {
		for (let i = 0; i < 40; i++) {
			await page.waitForTimeout(250);
			const ev = (await (await fetch(`${base}/api/video/clips/${key}`)).json()).edit.grade?.exposure?.ev;
			if (ev === want) return true;
		}
		return false;
	};
	const ungraded = async () => {
		await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: '{}' });
		await page.reload();
		await page.getByText('As it came: no grade yet.').waitFor({ timeout: 30000 });
	};
	const look = { ...graded.grade, exposure: { ...graded.grade.exposure, ev: 0.7 } };
	await page.evaluate((edit) => localStorage.setItem('sidecar:look-clipboard', JSON.stringify({ edit, from: 'smoke.dng', copiedAt: Date.now(), sections: ['light'] })), look);
	await ungraded();
	await page.getByRole('button', { name: 'Paste look from smoke.dng' }).click();
	check(await until(0.7), 'a look pasted onto a clip with no grade is its grade');
	await page.getByText('Every frame gets this grade').waitFor({ timeout: 10000 });
	const made = await fetch(`${base}/api/presets`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke clip preset', sections: ['light'], edit: { ...graded.grade, exposure: { ...graded.grade.exposure, ev: -0.4 } } }) });
	presetId = (await made.json()).id;
	await ungraded();
	await page.getByRole('combobox', { name: 'Apply a preset' }).selectOption({ label: 'Smoke clip preset' });
	check(await until(-0.4), 'a preset is applied as it is chosen, onto a clip with no grade');
	check(!failures.length, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
	console.log(`${steps.length} checks passed`);
} finally {
	if (key) {
		await fetch(`${base}/api/video/clips/${key}/edit`, { method: 'PUT', headers: json, body: '{}' });
	}
	if (presetId) await fetch(`${base}/api/presets/${presetId}`, { method: 'DELETE' });
	await browser.close();
}
