// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The copy of a clip's preview a browser plays (module `video-editor`; docs/VIDEO.md, "Immich's copies"), on the
// timeline's page and the clip's, and a lane clip's sound drawn on the timeline. The owner's report, 2026-12-21: in
// Chromium on Linux, Play did nothing on a timeline of three rows (a long clip with sound on the storyline, the same
// clip again on a lane beside it, a third on another lane), where a phone and Firefox played it. Immich's encode
// was the preview, of a kind that Chromium decodes the sound of and not the picture: such a film loads, says it can
// play, its time moves, and no frame of it is ever shown; nothing is reported.
//
// Immich's encode is stood in for here: the page is told a clip's preview is Immich's (`{ state: "ready", upright:
// true }`) and given, as that encode, a film whose picture this browser doesn't decode and whose sound it does (the
// first film itself, HEVC with AAC, which Chromium plays so on Linux; `--encode <file>` gives another, for a browser
// that decodes HEVC). The page finds the film has no picture, asks for the server's own preview by name
// (`?own=1`), and plays it: frames are shown, on every row. Opened again, it asks for the server's own from the
// start. Where the server's own can't be shown either, the page says so and the sound plays on.
//
//   node web/scripts/video-copies-smoke.mjs <base-url> <first film, with sound> <second film> [--encode <file>]
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-editor` built in and the two
// films in `[video] folders` (dev/release-check's `video` profile: take-hlg.mov and street-sdr.mp4). `BROWSER`
// names another of Playwright's browsers (`firefox`, `webkit`) where it is installed.
import * as playwright from 'playwright';
import { scanned } from './video-library.mjs';

const [base, firstName, secondName, ...more] = process.argv.slice(2);
if (!secondName) throw new Error('usage: video-copies-smoke.mjs <base-url> <first film> <second film> [--encode <file>]');
const encodeFile = more[0] === '--encode' ? more[1] : null;
const engine = process.env.BROWSER || 'chromium';
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-editor'), 'the server reports the module');
await scanned(base, 2);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const first = clips.find((c) => c.name === firstName);
const second = clips.find((c) => c.name === secondName);
check(first && second, `the two films are clips (${firstName}, ${secondName})`);

// The server's own previews, made before the page asks: asked by name, as the page will.
for (const c of [first, second]) {
	let p;
	for (let i = 0; i < 240; i++) {
		p = await (await fetch(`${base}/api/video/clips/${c.key}/proxy?own=1`, { method: 'POST' })).json();
		if (p.state !== 'queued' && p.state !== 'making') break;
		await wait(500);
	}
	check(p.state === 'ready', `the server's own preview of ${c.name} is made, asked for by name (${p.state})`);
	const r = await fetch(`${base}/api/video/clips/${c.key}/proxy.mp4?own=1`, { headers: { range: 'bytes=0-99' } });
	check(r.status === 206, 'and is given by ranges');
}

// The owner's timeline, in small: the first film on the storyline, itself again on a lane under it across its
// middle, and the second on another lane from about there to past the storyline's end.
const long = Math.min(first.duration - 0.2, 3.4);
const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke copies' }) })).json();
const timeline = {
	...made,
	width: 1280,
	height: 720,
	fps_num: 30,
	items: [{ id: 'main', key: first.key, in_s: 0.2, out_s: 0.2 + long }],
	overlays: [
		{ id: 'mid', kind: 'video', key: first.key, in_s: 0, out_s: 1.5, at_s: 1, lane: -1 },
		{ id: 'tail', kind: 'video', key: second.key, in_s: 0, out_s: Math.min(second.duration, 2.6), at_s: 1.1, lane: -2 }
	]
};
const total = Math.max(long, 1.1 + Math.min(second.duration, 2.6));
check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a timeline of three rows is kept: a clip with sound, itself again on a lane, another on a second lane');

const browser = await playwright[engine].launch(engine === 'chromium' ? { headless: true, args: ['--no-sandbox'] } : { headless: true });
/** A page given Immich's encode as every clip's preview, of a kind this browser shows no picture of; `own`: and the
 *  same in place of the server's own. What it asked of the server for a film is kept. */
async function pageWith(context, { own = false } = {}) {
	const page = await context.newPage();
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	const asked = [];
	page.on('request', (r) => /\/proxy(\.mp4)?(\?|$)/.test(r.url()) && asked.push(`${r.method()} ${new URL(r.url()).pathname.split('/').pop()}${new URL(r.url()).search}`));
	const encode = (route) => (encodeFile ? route.fulfill({ path: encodeFile, contentType: 'video/mp4' }) : route.continue({ url: `${base}/api/video/clips/${first.key}/source` }));
	await page.route(/\/api\/video\/clips\/[0-9a-f]+\/proxy$/, (route) => route.fulfill({ json: { state: 'ready', upright: true } }));
	await page.route(/\/api\/video\/clips\/[0-9a-f]+\/proxy\.mp4$/, encode);
	if (own) await page.route(/\/api\/video\/clips\/[0-9a-f]+\/proxy\.mp4\?own=1$/, encode);
	// The frames each film shows while it plays, by the row it is on.
	await page.addInitScript(() => {
		const told = (window.__copies = { frames: {} });
		const watch = (v) => {
			const shown = () => {
				const row = v.closest('[data-layer]')?.dataset.layer ?? 'film';
				if (!v.paused && v.videoWidth > 0) told.frames[row] = (told.frames[row] ?? 0) + 1;
				v.requestVideoFrameCallback(shown);
			};
			v.requestVideoFrameCallback?.(shown);
		};
		new MutationObserver(() => document.querySelectorAll('video').forEach((v) => { if (!v.__watched) { v.__watched = true; watch(v); } })).observe(document, { childList: true, subtree: true });
	});
	return { page, asked, failures };
}
/** The films on the page that have been given an address: where each plays from, and its picture's width. */
const films = (page) => page.evaluate(() => [...document.querySelectorAll('[data-viewer="picture"] video')].filter((v) => v.currentSrc).map((v) => ({ row: v.closest('[data-layer]')?.dataset.layer, src: v.currentSrc, width: v.videoWidth, ready: v.readyState })));
const clockReads = (page, text, timeout = 20000) => page.waitForFunction((text) => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes(text)), text, { timeout });

try {
	const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
	// ---------- what the stand-in is, in this browser: a film that says it can play and has no picture
	{
		const { page } = await pageWith(context);
		await page.goto(`${base}/videos`, { waitUntil: 'domcontentloaded' });
		const came = await page.evaluate(async (key) => {
			const v = document.createElement('video');
			v.muted = true;
			v.preload = 'auto';
			v.src = `/api/video/clips/${key}/proxy.mp4`;
			document.body.append(v);
			await new Promise((r) => {
				v.addEventListener('loadeddata', r);
				v.addEventListener('error', r);
				setTimeout(r, 15000);
			});
			const got = { ready: v.readyState, width: v.videoWidth, error: v.error?.code ?? 0 };
			v.remove();
			return got;
		}, first.key);
		check(came.ready >= 2 && came.width === 0 && !came.error, `the encode stood in for Immich's loads in this browser with its sound and no picture, and no error (ready ${came.ready}, ${came.width} wide, error ${came.error}); a browser that shows it needs another film: --encode`);
		await page.close();
	}

	// ---------- the timeline's page: the server's own previews played in place of the encodes
	{
		const { page, asked, failures } = await pageWith(context);
		await page.goto(`${base}/videos/timelines/${made.id}`, { waitUntil: 'networkidle' });
		const play = page.getByRole('button', { name: 'Play', exact: true });
		await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		const shown = await page
			.waitForFunction(() => {
				const on = [...document.querySelectorAll('[data-viewer="picture"] video')].filter((v) => v.currentSrc);
				return on.length > 0 && on.every((v) => v.readyState >= 2 && v.videoWidth > 0);
			}, null, { timeout: 60000 })
			.then(() => true, () => false);
		check(shown, `the film under the playhead has a picture (${JSON.stringify(await films(page))})`);
		check(asked.includes('POST proxy?own=1') && asked.some((a) => a === 'GET proxy.mp4?own=1'), `the page asked for the server's own preview by name, the encode having no picture (${[...new Set(asked)].join(', ')})`);
		check(await page.evaluate(() => localStorage.getItem('tonality.previews.own')) === '1', 'and keeps that this browser is given the server’s own');
		await page.evaluate(() => (window.__copies.frames = {}));
		await play.click();
		await clockReads(page, `${`0:0${total.toFixed(2)}`} /`, total * 1000 + 20000);
		await play.waitFor({ timeout: 15000 });
		const told = await page.evaluate(() => window.__copies.frames);
		check((told.main ?? 0) >= 20, `Play plays: the storyline's clip shows its frames (${JSON.stringify(told)})`);
		check((told.mid ?? 0) > 0 && (told.tail ?? 0) > 0, 'and the clips on the two lanes under it play with it');
		check((await films(page)).every((f) => f.width > 0), `every film on the page has its picture (${JSON.stringify((await films(page)).map((f) => [f.row, f.width]))})`);
		check((await page.locator('[data-viewer="unseen"]').count()) === 0, 'nothing is said of a picture that can’t be shown');

		// ---------- a lane clip's sound on the timeline: drawn along its foot where its film has sound, the lane no taller
		const waves = await page.evaluate(() => {
			const block = (name) => document.querySelector(`[data-block="${name}"]`);
			const drawn = (el) => {
				const c = el?.querySelector('[data-wave] canvas');
				if (!c) return null;
				const { data, width, height } = c.getContext('2d').getImageData(0, 0, c.width, c.height);
				// The bars stand over the flat line (a pixel high, in the middle): what is drawn just above it. (The
				// film's tone is at an eighth of full level: its bars are a few pixels high.)
				let n = 0;
				const y = Math.floor(height / 2 - (1.6 * height) / 24);
				for (let x = 0; x < width; x++) if (data[(y * width + x) * 4 + 3] > 0) n++;
				return n;
			};
			const of = (name) => ({ height: block(name)?.getBoundingClientRect().height ?? 0, kind: block(name)?.querySelector('[data-wave]')?.dataset.wave ?? null, drawn: drawn(block(name)) });
			return { main: of('item:0'), mid: of('overlay:0'), tail: of('overlay:1') };
		});
		check(waves.main.kind === 'storyline' && waves.main.drawn > 0, `the storyline's clip shows its sound (${JSON.stringify(waves.main)})`);
		check(waves.mid.kind === 'lane' && waves.mid.drawn > 0, `a lane clip with sound shows it too (${JSON.stringify(waves.mid)})`);
		check(waves.tail.kind === null, `one without sound shows none (${JSON.stringify(waves.tail)})`);
		check(Math.round(waves.mid.height) === 56 && Math.round(waves.tail.height) === 56, `and a lane is as high with it as without (${waves.mid.height}, ${waves.tail.height})`);
		check(failures.length === 0, `no page error (${failures.join('; ')})`);
		await page.close();
	}

	// ---------- opened again: the server's own from the start, no encode asked for
	{
		const { page, asked } = await pageWith(context);
		await page.goto(`${base}/videos/timelines/${made.id}`, { waitUntil: 'networkidle' });
		await page.getByRole('button', { name: 'Play', exact: true }).and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await page.waitForFunction(() => [...document.querySelectorAll('[data-viewer="picture"] video')].some((v) => v.videoWidth > 0), null, { timeout: 60000 });
		check(asked.length > 0 && asked.every((a) => a.endsWith('?own=1')), `opened again, the page asks for the server's own from the start (${[...new Set(asked)].join(', ')})`);
		await page.close();
	}

	// ---------- the clip's own page
	{
		const fresh = await browser.newContext({ viewport: { width: 1280, height: 800 } });
		const { page, asked } = await pageWith(fresh);
		await page.goto(`${base}/videos/${first.key}`, { waitUntil: 'networkidle' });
		const shown = await page.waitForFunction(() => (document.querySelector('[data-player] video')?.videoWidth ?? 0) > 0, null, { timeout: 60000 }).then(() => true, () => false);
		check(shown && asked.includes('GET proxy.mp4?own=1'), `the clip's own page plays the server's own preview too (${[...new Set(asked)].join(', ')})`);
		await fresh.close();
	}

	// ---------- the server's own not shown either: said, and the sound plays on
	{
		const fresh = await browser.newContext({ viewport: { width: 1280, height: 800 } });
		const { page } = await pageWith(fresh, { own: true });
		await page.goto(`${base}/videos/timelines/${made.id}`, { waitUntil: 'networkidle' });
		const play = page.getByRole('button', { name: 'Play', exact: true });
		await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await page.waitForFunction(() => [...document.querySelectorAll('[data-viewer="picture"] video')].some((v) => v.currentSrc.includes('own=1') && v.readyState >= 2), null, { timeout: 60000 });
		await play.click();
		const said = await page.locator('[data-viewer="unseen"]').waitFor({ timeout: 10000 }).then(() => true, () => false);
		check(said, 'where this browser shows no picture of the server’s own preview either, the page says so');
		const still = await page.evaluate(() => [...document.querySelectorAll('[data-viewer="picture"] [data-layer="main"] img')].some((i) => i.complete && i.naturalWidth > 0 && getComputedStyle(i).opacity === '1'));
		check(still, 'the clip’s still stays over it');
		const on = await clockReads(page, '0:01.', 15000).then(() => true, () => false);
		check(on, 'and the timeline plays on, with its sound');
		await fresh.close();
	}
} finally {
	await browser.close();
	await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
}
console.log('video copies smoke passed');
