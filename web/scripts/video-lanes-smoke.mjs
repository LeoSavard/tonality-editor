// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Two lanes on a phone (module `video-editor`; docs/VIDEO.md, "The pages"; the owner's recording, 2026-12-25): a
// storyline clip, heard, under a clip on the lane above that covers the frame. The clock keeps to the clip on screen,
// the one above, which plays as a film plays alone: its speed never changed and never sought; the clip under it,
// playing on for its sound, is the one kept to the clock. It was the other way round: the clip under led, being the
// one heard, and the one on screen was hurried at the most allowed, fell behind all the same and was sought as it
// played, its still put over it at each seek.
//
// Chromium is not an iPhone. What is stood in for, in the page: its name (so one film is heard at a time and the
// others play muted, `single`), and a film that plays muted falling behind (a phone decoding two films at once):
// its real speed is 85 % of what the page's time would give at most, whatever speed is asked of it, and it reports
// the speed asked. Nothing of WebKit's drawing of two films one over the other is tested here.
//
//   node web/scripts/video-lanes-smoke.mjs <base-url> <film with sound> <second film>
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-editor` built in and the films
// in `[video] folders` (dev/release-check's `video` profile: take-hlg.mov and street-sdr.mp4).
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, firstName, secondName] = process.argv.slice(2);
if (!secondName) throw new Error('usage: video-lanes-smoke.mjs <base-url> <film with sound> <second film>');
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
for (const c of [first, second]) {
	let p;
	for (let i = 0; i < 240; i++) {
		p = await (await fetch(`${base}/api/video/clips/${c.key}/proxy`, { method: 'POST' })).json();
		if (p.state !== 'queued' && p.state !== 'making') break;
		await wait(500);
	}
	check(p.state === 'ready', `${c.name}'s preview is made (${p.state})`);
}

// The storyline's clip, heard, and the other on lane 0 over its middle, the frame's own shape: it covers the frame.
const long = Math.min(first.duration - 0.1, 3.8);
const short = Math.min(second.duration - 0.1, long - 1, 2.6);
const from = 0.6;
check(short >= 2, `the clip above lies over the other long enough to fall behind (${short.toFixed(1)} s of ${long.toFixed(1)} s)`);
const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke two lanes' }) })).json();
const timeline = { ...made, width: 1280, height: 720, fps_num: 30, items: [{ id: 'under', key: first.key, in_s: 0, out_s: long }], overlays: [{ id: 'over', kind: 'video', key: second.key, in_s: 0, out_s: short, at_s: from, lane: 0 }] };
check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a timeline: a clip with sound on the storyline, another on lane 0 over its middle');

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--autoplay-policy=no-user-gesture-required'] });
try {
	const context = await browser.newContext({ viewport: { width: 402, height: 714 }, userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.2 Mobile/15E148 Safari/604.1' });
	const page = await context.newPage();
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	// The diagnostic log, as the page sends it: what the player decided and what each film was asked.
	const said = [];
	await page.route('**/api/client-log', async (route) => {
		try {
			for (const e of JSON.parse(route.request().postData() ?? '{}').entries ?? []) said.push(e);
		} catch {
			/* Not a batch. */
		}
		await route.fulfill({ status: 204, body: '' });
	});
	await page.addInitScript(() => {
		const told = (window.__lanes = { seeks: [], rates: [], frames: {}, behind: 0 });
		const proto = HTMLMediaElement.prototype;
		const own = (n) => Object.getOwnPropertyDescriptor(proto, n);
		const [time, rate, muted, paused] = [own('currentTime'), own('playbackRate'), own('muted'), own('paused')];
		const layer = (el) => el.closest?.('[data-layer]')?.dataset.layer ?? '';
		const all = new Set();
		// A film that plays muted falls behind: 85 % of the speed asked of it at most, and it says the speed asked.
		const SLOW = 0.85;
		const real = (el) => rate.set.call(el, muted.get.call(el) ? Math.min(el.__asked ?? 1, 1) * SLOW : (el.__asked ?? 1));
		Object.defineProperty(proto, 'playbackRate', {
			...rate,
			get() { return this.__asked ?? 1; },
			set(v) {
				all.add(this);
				if (!paused.get.call(this) && Math.abs(v - (this.__asked ?? 1)) > 0.0005) told.rates.push({ layer: layer(this), to: v });
				this.__asked = v;
				real(this);
			}
		});
		Object.defineProperty(proto, 'muted', { ...muted, set(v) { all.add(this); muted.set.call(this, v); real(this); } });
		// Every time a film that plays is sent to a time.
		Object.defineProperty(proto, 'currentTime', {
			...time,
			set(v) {
				all.add(this);
				if (!paused.get.call(this)) told.seeks.push({ layer: layer(this), to: v, from: time.get.call(this) });
				time.set.call(this, v);
			}
		});
		const play = proto.play;
		proto.play = function () {
			all.add(this);
			real(this);
			return play.call(this);
		};
		setInterval(() => {
			for (const el of all) if (el.isConnected) real(el);
		}, 30);
		const frames = HTMLVideoElement.prototype.requestVideoFrameCallback;
		HTMLVideoElement.prototype.requestVideoFrameCallback = function (f) {
			return frames.call(this, (now, m) => {
				if (!paused.get.call(this)) told.frames[layer(this)] = (told.frames[layer(this)] ?? 0) + 1;
				f(now, m);
			});
		};
	});
	await page.goto(`${base}/videos/timelines/${made.id}?clips=server&log=1`, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'Play', exact: true }).and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
	await page.waitForFunction(() => ['under', 'over'].every((id) => (document.querySelector(`[data-viewer="picture"] [data-layer="${id}"] video`)?.readyState ?? 0) >= 2), null, { timeout: 30000 });
	await page.waitForTimeout(800);

	// Played from the start, through the clip above and out the other side.
	const playhead = () => page.evaluate(() => Number(document.querySelector('[aria-label^="Playhead at"]')?.textContent.match(/0:(\d+\.\d+) \//)?.[1] ?? NaN));
	// What is on show of the clip above, looked at as it plays: its still must not come back over its film.
	await page.evaluate(() => {
		const told = window.__lanes;
		told.stills = 0;
		told.looks = 0;
		told.heard = new Set();
		const look = () => {
			const box = document.querySelector('[data-viewer="picture"] [data-layer="over"]');
			const film = box?.querySelector('video');
			if (film && !film.paused && told.frames.over > 2) {
				told.looks++;
				const still = box.querySelector('img');
				if (still && getComputedStyle(still).opacity !== '0') told.stills++;
			}
			for (const v of document.querySelectorAll('[data-viewer="picture"] video')) if (!v.paused && !v.muted) told.heard.add(v.closest('[data-layer]')?.dataset.layer);
			requestAnimationFrame(look);
		};
		requestAnimationFrame(look);
	});
	const pressed = Date.now();
	await page.getByRole('button', { name: 'Play', exact: true }).click();
	const ended = await page.waitForFunction(() => !!document.querySelector('button[aria-label="Play"]'), null, { timeout: long * 1000 + 12000 }).then(() => true, () => false);
	const took = (Date.now() - pressed) / 1000;
	check(ended, `the timeline plays to its end (${took.toFixed(1)} s for ${long.toFixed(1)} s; the playhead at ${(await playhead()).toFixed(2)})`);
	// (The log's last batch.)
	await page.waitForTimeout(2500);
	const told = await page.evaluate(() => ({ ...window.__lanes, heard: [...window.__lanes.heard] }));
	const lines = said.map((e) => `${e.kind} ${e.what}`);
	const scene = lines.filter((l) => l.startsWith('player scene')).at(-1) ?? '';
	check(/v:under [^;]* veiled/.test(scene) && !/v:under [^;]* silent/.test(scene), `the storyline's clip is heard, and veiled where the other covers it (${scene})`);
	check(told.heard.length === 1 && told.heard[0] === 'under', `it is the one film heard; the one above plays muted (${told.heard.join(', ')})`);

	// The clock's leader, as the log says it at each change, with the time it changed at.
	const leaders = said.map((e) => ({ wall: e.wall, m: `${e.kind} ${e.what}`.match(/^player leader (\S+) at t=([\d.]+)/) })).filter((l) => l.m).map((l) => ({ id: l.m[1], t: Number(l.m[2]), wall: l.wall }));
	const during = (t) => leaders.filter((l) => l.t <= t).at(-1)?.id ?? 'none';
	const [start, end] = [from, from + short];
	const inside = [start + 0.3, (start + end) / 2, end - 0.2].map((t) => `${t.toFixed(2)}: ${during(t)}`);
	check(inside.every((s) => s.endsWith(' v:over')), `while the clip above covers the frame, the clock keeps to it, not to the one heard under it (${leaders.map((l) => `${l.id} from ${l.t}`).join(', ')})`);
	check(during(start - 0.2) === 'v:under' && during(end + 0.3) === 'v:under', 'before and after, to the storyline’s clip');

	// The clip on screen plays as a film plays alone, though it falls behind the page's time.
	const overSeeks = told.seeks.filter((s) => s.layer === 'over');
	const overRates = told.rates.filter((s) => s.layer === 'over');
	check(overSeeks.length === 0, `the clip on screen is never sought as it plays (${overSeeks.map((s) => `to ${s.to.toFixed(2)} from ${s.from.toFixed(2)}`).join(', ') || 'none'})`);
	const strayed = lines.filter((l) => /^film v:over sought to .*\((strayed|the playhead moved)/.test(l));
	check(strayed.length === 0, `nor said to have strayed (${strayed.join('; ') || 'nothing said'})`);
	check(overRates.length === 0, `nor its speed changed (${overRates.map((r) => r.to.toFixed(3)).join(', ') || 'none'})`);
	check(told.looks > 20 && told.stills === 0, `its still never comes back over its film (${told.stills} of ${told.looks} looks; ${told.frames.over ?? 0} frames shown)`);
	// The clock went at the picture's pace, slower than the page's own time: it kept to the film on screen.
	const led = leaders.find((l) => l.id === 'v:over');
	const handed = leaders.find((l) => l.t > led.t);
	const pace = (handed.t - led.t) / ((handed.wall - led.wall) / 1000);
	check(pace > 0.75 && pace < 0.96, `the clock went at the pace of the picture on screen, which was slow (${pace.toFixed(2)} of the page's time)`);
	// The clip under it, heard and unseen, is the one kept to the clock: its speed is, and it is not sought for so little.
	const underRates = told.rates.filter((s) => s.layer === 'under');
	const underSeeks = told.seeks.filter((s) => s.layer === 'under');
	check(underRates.length > 0 && underRates.length <= 30 && underRates.every((r) => r.to >= 0.879 && r.to <= 1.121), `the clip heard under it is the one nudged to the clock, in few steps (${underRates.length} changes of speed, ${Math.min(...underRates.map((r) => r.to)).toFixed(3)} to ${Math.max(...underRates.map((r) => r.to)).toFixed(3)})`);
	check(underSeeks.length === 0, `and its sound is not sought (${underSeeks.map((s) => `to ${s.to.toFixed(2)} from ${s.from.toFixed(2)}`).join(', ') || 'no seek'})`);
	check(failures.length === 0, `no page error (${failures.join('; ')})`);
} finally {
	await browser.close();
	await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
}
