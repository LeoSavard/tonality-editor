// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// One player for a take and a timeline, and the grade in it (the owner, 2026-12-21, from the phone: docs/PEER.md
// P-34). A clip's page plays the clip in the timeline's own viewer over a strip of the clip alone: a drag across the
// strip seeks, a tap on the picture plays and a second pauses. A graded clip plays graded there and in a timeline's
// viewer, on the storyline and on a lane, from its graded preview (docs/VIDEO.md, "Graded previews"): a frame of it is
// compared, in this browser, with the same frame of the clip's render and of its ungraded preview. And on a timeline
// with two rows of sounds apart, a storyline clip's sound is drawn along its foot.
//
//   node web/scripts/video-player-smoke.mjs <base-url> <film with sound> <second film> [out dir]
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-editor` built in and the films
// in `[video] folders` (dev/release-check's `video` profile: take-hlg.mov and street-sdr.mp4). `BROWSER` names another
// of Playwright's browsers (`webkit`) where it is installed. Writes `player.json` (the measurements) to the out dir.
import * as playwright from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';
import { scanned } from './video-library.mjs';

const [base, firstName, secondName, out] = process.argv.slice(2);
if (!secondName) throw new Error('usage: video-player-smoke.mjs <base-url> <film with sound> <second film> [out dir]');
const engine = process.env.BROWSER || 'chromium';
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (get, done, tries = 600) => {
	let v;
	for (let i = 0; i < tries; i++) {
		v = await get();
		if (done(v)) break;
		await wait(500);
	}
	return v;
};
const measured = { browser: engine };

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-editor'), 'the server reports the module');
await scanned(base, 2);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const first = clips.find((c) => c.name === firstName);
const second = clips.find((c) => c.name === secondName);
check(first && second, `the two films are clips (${firstName}, ${secondName})`);
const proxyOf = async (c) => until(async () => (await fetch(`${base}/api/video/clips/${c.key}/proxy?own=1`, { method: 'POST' })).json(), (p) => p.state !== 'queued' && p.state !== 'making', 240);
for (const c of [first, second]) check((await proxyOf(c)).state === 'ready', `${c.name}'s preview is made`);

// ---------- a grade for each: the photo editor's defaults (a frame's edit to grade on), its exposure moved and its colour
// taken out
const gradeFor = async (c, ev) => {
	const still = await (await fetch(`${base}/api/video/clips/${c.key}/still`, { method: 'POST', headers: json, body: JSON.stringify({ at: 1 }) })).json();
	const { edit: grade } = still.assetKey ? await (await fetch(`${base}/api/assets/${still.assetKey}/edit`)).json() : {};
	check(!!grade && !!still.assetKey, `${c.name}: a frame's edit to start the grade from`);
	const g = { ...grade, exposure: { ...grade.exposure, ev }, saturation: -100 };
	const kept = await (await fetch(`${base}/api/video/clips/${c.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ grade: g }) })).json();
	check(kept.grade?.exposure?.ev === ev && !kept.still, `${c.name} graded, ${ev} stop${ev === 1 ? '' : 's'}`);
	return g;
};
await gradeFor(first, 1);
await gradeFor(second, -1);
const t0 = Date.now();
const gradedOf = (c) => until(async () => (await fetch(`${base}/api/video/clips/${c.key}/graded`, { method: 'POST' })).json(), (p) => p.state !== 'queued' && p.state !== 'making', 600);
const g1 = await gradedOf(first);
measured.gradedSeconds = (Date.now() - t0) / 1000;
check(g1.state === 'ready' && /^[0-9a-f]+$/.test(g1.version), `the server makes ${first.name}'s graded preview (${g1.state}, ${measured.gradedSeconds.toFixed(1)} s for ${first.duration.toFixed(1)} s of film)`);
const g2 = await gradedOf(second);
check(g2.state === 'ready', `and ${second.name}'s (${g2.state})`);
const r206 = await fetch(`${base}/api/video/clips/${first.key}/graded/${g1.version}.mp4`, { headers: { range: 'bytes=0-99' } });
check(r206.status === 206, 'a graded preview is given by ranges');
check((await (await fetch(`${base}/api/video/clips/${first.key}/graded`, { method: 'POST' })).json()).version === g1.version, 'asked again, the same one, named by the edit');
// The level is the page's to set: changing it makes no new graded preview.
await fetch(`${base}/api/video/clips/${first.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ ...(await (await fetch(`${base}/api/video/clips/${first.key}`)).json()).edit, volumeDb: -3 }) });
check((await (await fetch(`${base}/api/video/clips/${first.key}/graded`, { method: 'POST' })).json()).version === g1.version, 'nor does a change of level');
// The render to compare a played frame with.
const started = await (await fetch(`${base}/api/video/clips/${first.key}/render`, { method: 'POST' })).json();
const rendered = await until(async () => (await (await fetch(`${base}/api/exports/${started.jobId}`)).json()).last, (l) => l?.kind === 'done' || l?.kind === 'failed');
check(rendered?.kind === 'done', `the clip renders (${rendered?.kind})`);
if (out) {
	// The films themselves, for a measure of the difference outside the browser.
	mkdirSync(out, { recursive: true });
	const keep = async (url, name) => writeFileSync(`${out}/${name}`, Buffer.from(await (await fetch(`${base}${url}`)).arrayBuffer()));
	await keep(`/api/video/clips/${first.key}/graded/${g1.version}.mp4`, 'graded.mp4');
	await keep(rendered.data.download, 'render.mp4');
}

const browser = await playwright[engine].launch(engine === 'chromium' ? { headless: true, args: ['--no-sandbox', '--autoplay-policy=no-user-gesture-required'] } : { headless: true });
try {
	const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
	const page = await context.newPage();
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	// ---------- the clip's page
	await page.goto(`${base}/videos/${first.key}`, { waitUntil: 'networkidle' });
	const strip = page.getByTestId('video.strip');
	await strip.waitFor({ timeout: 30000 });
	check((await page.getByRole('button', { name: 'Play', exact: true }).count()) === 0 && (await page.getByRole('slider', { name: 'Playhead' }).count()) === 0, "the clip's page has no Play button or playhead slider: the timeline's strip");
	check((await page.getByRole('button', { name: 'Graded frame' }).count()) === 0, 'and no Graded frame: the grade plays');
	const stripBox = await strip.boundingBox();
	check(stripBox && stripBox.height < 130, `the strip is one clip tall (${Math.round(stripBox?.height ?? 0)} px)`);
	const film = page.locator('[data-player] video');
	await page.waitForFunction(() => {
		const v = document.querySelector('[data-player] video');
		return !!v && v.hasAttribute('data-graded') && v.readyState >= 2 && v.videoWidth > 0;
	}, null, { timeout: 60000 });
	check(true, "the viewer's film is the clip's graded preview");
	const at = async () => Number(await page.locator('[data-at]').getAttribute('data-at'));

	// A drag across the strip seeks (later is to the left), paused, and the film follows.
	const y = stripBox.y + stripBox.height - 30;
	await page.mouse.move(stripBox.x + stripBox.width / 2, y);
	await page.mouse.down();
	for (let i = 1; i <= 6; i++) await page.mouse.move(stripBox.x + stripBox.width / 2 - i * 10, y);
	await page.mouse.up();
	await wait(1500);
	const sought = await at();
	const shownAt = await film.evaluate((v) => v.currentTime);
	check(sought > 0.1 && sought < 1.5, `a drag across the strip seeks (to ${sought.toFixed(2)} s)`);
	check(Math.abs(shownAt - sought) < 0.1, `and the film shows that time, paused (${shownAt.toFixed(2)} s)`);

	// A tap on the picture plays; frames are counted as it does; a second tap pauses.
	const picture = page.getByRole('button', { name: "The clip's picture" });
	await film.evaluate((v) => {
		window.__frames = 0;
		const tick = () => {
			if (!v.paused) window.__frames++;
			v.requestVideoFrameCallback?.(tick);
		};
		v.requestVideoFrameCallback?.(tick);
	});
	const before = await film.evaluate((v) => v.getVideoPlaybackQuality?.() ?? null);
	await picture.click();
	const went = await page.waitForFunction((from) => Number(document.querySelector('[data-at]')?.getAttribute('data-at')) > from + 0.6, sought, { timeout: 8000 }).then(() => true, () => false);
	check(went, 'a tap on the picture plays');
	const playStart = Date.now();
	await wait(1000);
	const frames = await page.evaluate(() => window.__frames);
	const after = await film.evaluate((v) => v.getVideoPlaybackQuality?.() ?? null);
	measured.clipPage = { framesShown: frames, seconds: (Date.now() - playStart + 600) / 1000, dropped: after && before ? after.droppedVideoFrames - before.droppedVideoFrames : null, decoded: after && before ? after.totalVideoFrames - before.totalVideoFrames : null };
	await picture.click();
	await wait(400);
	const paused = await at();
	await wait(700);
	check(Math.abs((await at()) - paused) < 0.01 && (await film.evaluate((v) => v.paused)), 'a second tap pauses');
	console.log(`    played graded: ${JSON.stringify(measured.clipPage)}`);

	// A played frame of the graded preview against the same frame of the render, and of the ungraded preview, all
	// drawn by this browser at the same size: the grade is what plays.
	const compared = await page.evaluate(async ({ graded, ungraded, render, t }) => {
		const frameOf = async (src) => {
			const v = document.createElement('video');
			v.muted = true;
			v.preload = 'auto';
			v.playsInline = true;
			// On the page (a film off it may never present a frame), small, in a corner.
			v.style.cssText = 'position:fixed;left:0;top:0;width:64px;height:36px;z-index:99999';
			document.body.append(v);
			const within = (p, ms) => Promise.race([p, new Promise((ok) => setTimeout(ok, ms))]);
			v.src = src;
			await within(new Promise((ok, no) => {
				v.addEventListener('loadeddata', ok, { once: true });
				v.addEventListener('error', () => no(new Error(`${src}: ${v.error?.code}`)), { once: true });
			}), 20000);
			const shown = new Promise((ok) => (v.requestVideoFrameCallback ? v.requestVideoFrameCallback(() => ok()) : setTimeout(ok, 500)));
			v.currentTime = t;
			await within(new Promise((ok) => v.addEventListener('seeked', ok, { once: true })), 10000);
			await within(shown, 1500);
			const c = document.createElement('canvas');
			[c.width, c.height] = [320, 180];
			const g = c.getContext('2d', { willReadFrequently: true });
			g.drawImage(v, 0, 0, 320, 180);
			v.remove();
			return g.getImageData(0, 0, 320, 180).data;
		};
		const [a, b, u] = [await frameOf(graded), await frameOf(render), await frameOf(ungraded)];
		const diff = (x, y) => {
			let s = 0;
			let n = 0;
			for (let i = 0; i < x.length; i += 4) for (let k = 0; k < 3; k++, n++) s += Math.abs(x[i + k] - y[i + k]);
			return s / n;
		};
		const mean = (x) => {
			let s = 0;
			for (let i = 0; i < x.length; i += 4) s += (x[i] + x[i + 1] + x[i + 2]) / 3;
			return s / (x.length / 4);
		};
		return { toRender: diff(a, b), toUngraded: diff(a, u), graded: mean(a), ungraded: mean(u), render: mean(b) };
	}, { graded: `/api/video/clips/${first.key}/graded/${g1.version}.mp4`, ungraded: `/api/video/clips/${first.key}/proxy.mp4?own=1`, render: rendered.data.download, t: 1.5 + 1 / 60 });
	measured.frame = compared;
	console.log(`    a frame at 1.5 s: ${JSON.stringify(compared)}`);
	check(compared.toRender < 4, `a frame of the graded preview is the render's (mean difference ${compared.toRender.toFixed(2)} levels of 255)`);
	check(compared.toUngraded > 3 * Math.max(compared.toRender, 1), `and not the ungraded preview's, in colour (${compared.toUngraded.toFixed(2)} levels)`);

	// ---------- a timeline: the graded clip on the storyline, the other on a lane, and two rows of sounds apart
	const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke player' }) })).json();
	const timeline = {
		...made,
		width: 1280,
		height: 720,
		fps_num: 30,
		items: [{ id: 'main', key: first.key, in_s: 0, out_s: 3 }],
		overlays: [{ id: 'lane', kind: 'video', key: second.key, in_s: 0, out_s: 2, at_s: 0.5, lane: 0, transform: { scale: 0.5, x: 0.25, y: 0.25 } }],
		audio: [
			{ id: 's1', key: first.key, in_s: 0, out_s: 2, at_s: 0 },
			{ id: 's2', key: first.key, in_s: 0, out_s: 2, at_s: 1 }
		]
	};
	check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a timeline: the graded clip on the storyline, another graded on a lane, two sounds apart overlapping');
	await page.goto(`${base}/videos/timelines/${made.id}?clips=server`, { waitUntil: 'networkidle' });
	const both = await page
		.waitForFunction(() => {
			const of = (id) => document.querySelector(`[data-viewer="picture"] [data-layer="${id}"] video`);
			return ['main', 'lane'].every((id) => of(id)?.hasAttribute('data-graded') && of(id).readyState >= 2);
		}, null, { timeout: 60000 })
		.then(() => true, () => false);
	check(both, "the timeline's viewer plays the storyline's clip and the lane's from their graded previews");
	await page.getByRole('button', { name: 'Play', exact: true }).click();
	await wait(1500);
	const playing = await page.evaluate(() => [...document.querySelectorAll('[data-viewer="picture"] video[data-graded]')].map((v) => ({ id: v.closest('[data-layer]')?.dataset.layer, t: v.currentTime, paused: v.paused })));
	check(playing.some((p) => p.id === 'main' && !p.paused && p.t > 0.5), `and plays them (${JSON.stringify(playing)})`);
	await page.getByRole('button', { name: 'Pause', exact: true }).click().catch(() => {});

	// The storyline clip's sound along its foot: two rows of sounds apart leave no room under it.
	const wave = await page.evaluate(() => {
		const b = document.querySelector('[data-block="item:0"]');
		const w = b?.querySelector('[data-wave]');
		return { kind: w?.dataset.wave ?? null, height: b?.getBoundingClientRect().height ?? 0, wave: w?.getBoundingClientRect().height ?? 0 };
	});
	check(wave.kind === 'storyline-foot' && Math.round(wave.height) === 56 && Math.round(wave.wave) === 24, `the storyline clip's sound is drawn along its foot, the clip no taller (${JSON.stringify(wave)})`);
	await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
	check(failures.length === 0, `no page error (${failures.join('; ')})`);
} finally {
	await browser.close();
	for (const c of [first, second]) await fetch(`${base}/api/video/clips/${c.key}/edit`, { method: 'PUT', headers: json, body: '{}' });
	if (out) {
		mkdirSync(out, { recursive: true });
		writeFileSync(`${out}/player-${engine}.json`, JSON.stringify(measured, null, 2));
	}
}
