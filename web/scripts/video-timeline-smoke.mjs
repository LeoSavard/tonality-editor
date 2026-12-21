// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): a timeline of two films made, refused where a cut
// leaves its clip, played through its cut on its page (no film sought as it plays, the first clip's speed left alone;
// from its first frame when played again at once after a scrub; with the playhead put in the second clip, by a page
// whose films load only once played, as a phone's; and with no line at all, from the previews kept on the device,
// which came over a slow one), a clip cut at the playhead on its page (the keys
// moving the playhead), Undo and Redo, History, Undo
// after a reload stepping back along the versions, clips imported from the server through the waiting area (opening
// where it was last left), trimmed from one version by two devices at once (different
// clips put together, the same cut a clash), exported at its frame and rate and fetched by ranges; then the
// phone exports the same project with its own edits (a steadied one refused without `video-steady`), then with a
// video overlay over it (and a picture refused, none being here), and the timeline is deleted. Changes made elsewhere arrive as events (docs/DEVICES.md, "The event stream"): the open page shows a
// save made outside it, and the phone, in library mode, hears a save, then a `reset` for an id it can't follow on from.
//
//   node web/scripts/video-timeline-smoke.mjs <base-url> <first film> <second film>
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-editor` and `devices` built in
// and the two films in `[video] folders` (dev/release-check's `video` profile: take-hlg.mov and street-sdr.mp4).
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, firstName, secondName] = process.argv.slice(2);
if (!secondName) throw new Error('usage: video-timeline-smoke.mjs <base-url> <first film> <second film>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const put = (t) => fetch(`${base}/api/video/timelines/${t.id}`, { method: 'PUT', headers: json, body: JSON.stringify(t) });
/** A save from elsewhere: the timeline as it stands, with `change`, named as made from its head. */
const saveElsewhere = async (id, change) => {
	const { timeline, head } = await (await fetch(`${base}/api/video/timelines/${id}`)).json();
	const r = await fetch(`${base}/api/video/timelines/${id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${head}"` }, body: JSON.stringify({ ...timeline, ...change }) });
	return r.json();
};
/** A Server-Sent Events stream read event by event: `next(ms)` is the next `{ id, event, data }`, or null. */
const sse = (response) => {
	const reader = response.body.getReader();
	const decoder = new TextDecoder();
	let buf = '';
	let pending = null;
	return {
		async next(ms) {
			const until = Date.now() + ms;
			for (;;) {
				let end;
				while ((end = buf.indexOf('\n\n')) >= 0) {
					const block = buf.slice(0, end);
					buf = buf.slice(end + 2);
					const f = {};
					for (const line of block.split('\n')) {
						const at = line.indexOf(': ');
						if (at > 0) f[line.slice(0, at)] = line.slice(at + 2);
					}
					if (f.event) return { id: f.id, event: f.event, data: JSON.parse(f.data ?? 'null') };
				}
				const left = until - Date.now();
				if (left <= 0) return null;
				pending ??= reader.read();
				const got = await Promise.race([pending, wait(left).then(() => null)]);
				if (!got) return null;
				pending = null;
				if (got.done) return null;
				buf += decoder.decode(got.value, { stream: true });
			}
		},
		close: () => reader.cancel()
	};
};

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-editor'), 'the server reports the module');
await scanned(base, 2);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const first = clips.find((c) => c.name === firstName);
const second = clips.find((c) => c.name === secondName);
check(first && second, `the two films are clips (${firstName}, ${secondName})`);

const made = await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke cut' }) });
check(made.status === 201, 'a timeline is made');
let t = await made.json();
check(t.width === 3840 && t.fps_num === 60 && t.items.length === 0, 'empty, at 4K and 60 fps as the phone makes one');
t = { ...t, width: 1280, height: 720, fps_num: 30, items: [{ key: first.key, in_s: 0.5, out_s: 1.5 }, { key: second.key, in_s: 0, out_s: 1 }] };
const beyond = await put({ ...t, items: [{ key: second.key, in_s: 0, out_s: second.duration + 1 }] });
check(beyond.status === 422, 'a cut past its clip’s end is refused');
const saved = await put(t);
check(saved.ok, 'the storyline is kept');
const listed = (await (await fetch(`${base}/api/video/timelines`)).json()).timelines;
check(listed.some((s) => s.id === t.id && s.items === 2 && Math.abs(s.duration - 2) < 0.01), 'the list has it, two seconds long');

// ---------- the page (the phone's, in the web's kit): a clip cut at the playhead and kept, undone and redone, History,
// clips brought from the server through the waiting area, a save made elsewhere shown. The tracks and the picture are
// their own components (cut/Tracks.svelte, cut/Viewer.svelte): the page is driven here by its own controls and keys.
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	// What the player does to its films as they play: each one sought while it plays, the speed of the first one on
	// screen set, and the frames shown (a film sought or its speed changed as it plays stutters: the owner's report of
	// choppy playing).
	await page.addInitScript(() => {
		const told = (window.__films = { sought: [], speeds: 0, frames: 0, first: null, times: [] });
		const proto = HTMLMediaElement.prototype;
		const time = Object.getOwnPropertyDescriptor(proto, 'currentTime');
		Object.defineProperty(proto, 'currentTime', { get() { return time.get.call(this); }, set(v) { if (!this.paused) told.sought.push([+time.get.call(this).toFixed(3), +v.toFixed(3)]); time.set.call(this, v); } });
		const rate = Object.getOwnPropertyDescriptor(proto, 'playbackRate');
		Object.defineProperty(proto, 'playbackRate', { get() { return rate.get.call(this); }, set(v) { if (!this.paused && this === told.first) told.speeds++; rate.set.call(this, v); } });
		const watch = (v) => {
			const shown = (_, frame) => {
				if (!v.paused) {
					told.frames++;
					told.first ??= v;
					if (told.times.length < 4) told.times.push(+frame.mediaTime.toFixed(3));
				}
				v.requestVideoFrameCallback(shown);
			};
			v.requestVideoFrameCallback(shown);
		};
		new MutationObserver(() => document.querySelectorAll('video').forEach((v) => { if (!v.__watched) { v.__watched = true; watch(v); } })).observe(document, { childList: true, subtree: true });
	});
	await page.goto(`${base}/videos`, { waitUntil: 'networkidle' });
	check(await page.getByRole('heading', { name: 'Timelines' }).isVisible(), 'Videos shows Timelines');
	await page.locator(`a[href="/videos/timelines/${t.id}"]`).click();
	const play = page.getByRole('button', { name: 'Play', exact: true });
	await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
	/** The transport's time, "0:01.10 / 0:02.00". */
	const clockReads = (text) => page.waitForFunction((text) => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes(text)), text, { timeout: 15000 });
	await clockReads('/ 0:02.00');
	check(await page.getByRole('heading', { name: 'Smoke cut' }).isVisible(), 'its page opens on the timeline, two seconds long');
	// Played through its cut, once both previews are made: no film is sought as it plays (the one on screen leads the
	// clock, and the clock keeps to it), and the first clip's speed is left alone. Then back to the start, by the keys.
	await page.waitForFunction(() => document.querySelectorAll('video').length >= 2 && [...document.querySelectorAll('video')].every((v) => v.readyState >= 2), null, { timeout: 120000 });
	const watchFilms = () => page.evaluate(() => Object.assign(window.__films, { sought: [], speeds: 0, frames: 0, first: null, times: [] }));
	const filmsTold = () => page.evaluate(() => ({ sought: window.__films.sought, speeds: window.__films.speeds, frames: window.__films.frames, times: window.__films.times }));
	await watchFilms();
	await play.click();
	await clockReads('0:02.00 /');
	await play.waitFor({ timeout: 15000 });
	const films = await filmsTold();
	check(films.frames >= 20, `the timeline plays to its end (${films.frames} frames shown)`);
	check(films.sought.length === 0, `no film is sought as it plays${films.sought.length ? `: ${JSON.stringify(films.sought)}` : ''}`);
	check(films.speeds === 0, `and the first clip's speed is left alone as it plays (set ${films.speeds} times)`);
	for (let i = 0; i < 3; i++) await page.keyboard.press('Shift+ArrowLeft');
	await clockReads('0:00.00 /');
	// Play, back to the start by the keys as it plays, and Play again at once, the scrub's seek still under way: it
	// plays from the first clip's first frame (its cut starts half a second in), not from where the film was.
	await play.click();
	await wait(800);
	await page.keyboard.press('Shift+ArrowLeft');
	await watchFilms();
	await page.keyboard.press(' ');
	await wait(700);
	await page.keyboard.press(' ');
	const again = await filmsTold();
	// (The frame on screen as Play was pressed may be told once more, first; the film must not play on from there.)
	check(again.times.length > 2 && again.times.slice(1).every((m) => m >= 0.45 && m < 0.75), `played again at once after a scrub, it starts from the first frame (films' times ${JSON.stringify(again.times)})`);
	check(again.sought.length === 0, `with no film sought as it plays${again.sought.length ? `: ${JSON.stringify(again.sought)}` : ''}`);
	for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowLeft');
	await clockReads('0:00.00 /');
	// A phone's browser loads nothing of a film until it plays (iOS), and never ends a paused film's seek: stood in
	// for here by a page whose films say so until they are asked to play and left to. The playhead put in the second
	// clip, then Play: the clip plays (waited for paused, it never came, and the viewer stayed black to the end: the
	// owner's report), its still over it until its first frame shows.
	{
		const phone = await browser.newPage({ viewport: { width: 390, height: 844 } });
		await phone.addInitScript(() => {
			const proto = HTMLMediaElement.prototype;
			const told = (window.__phone = { frames: 0, bare: 0 });
			const [play, pause] = [proto.play, proto.pause];
			proto.play = function () {
				if (!this.__played) this.__soon ??= setTimeout(() => (this.__played = true), 0);
				return play.call(this);
			};
			proto.pause = function () {
				if (!this.__played) {
					clearTimeout(this.__soon);
					this.__soon = undefined;
				}
				return pause.call(this);
			};
			const own = (name, get) => {
				const real = Object.getOwnPropertyDescriptor(proto, name);
				Object.defineProperty(proto, name, { ...real, get() { return get(this, real.get.call(this)); } });
			};
			const time = Object.getOwnPropertyDescriptor(proto, 'currentTime');
			Object.defineProperty(proto, 'currentTime', { get() { return time.get.call(this); }, set(v) { this.__sought = true; time.set.call(this, v); } });
			own('readyState', (el, real) => (el.__played ? real : Math.min(real, 1)));
			own('seeking', (el, real) => (el.__played ? real : !!el.__sought));
			own('buffered', (el, real) => (el.__played ? real : { length: 0 }));
			for (const e of ['seeked', 'canplay', 'canplaythrough', 'loadeddata']) document.addEventListener(e, (ev) => !ev.target.__played && ev.stopImmediatePropagation(), true);
			const frames = HTMLVideoElement.prototype.requestVideoFrameCallback;
			HTMLVideoElement.prototype.requestVideoFrameCallback = function (f) {
				return frames.call(this, (now, m) => {
					if (!this.__played) return void this.requestVideoFrameCallback(f);
					if (!this.paused) told.frames++;
					f(now, m);
				});
			};
			// Each page frame while it plays: the clip under the playhead with neither a frame of its film nor its still.
			const look = () => {
				if (document.querySelector('button[aria-label="Pause"]')) {
					const on = [...document.querySelectorAll('[data-viewer="picture"] [data-layer]')].filter((d) => +getComputedStyle(d).zIndex >= 2 && d.querySelector('video'));
					const shows = (d) => d.querySelector('video').readyState >= 2 || [...d.querySelectorAll('img')].some((i) => i.complete && i.naturalWidth > 0 && getComputedStyle(i).opacity === '1');
					if (on.length && !on.some(shows)) told.bare++;
				}
				requestAnimationFrame(look);
			};
			requestAnimationFrame(look);
		});
		await phone.goto(`${base}/videos/timelines/${t.id}`, { waitUntil: 'networkidle' });
		const go = phone.getByRole('button', { name: 'Play', exact: true });
		await go.and(phone.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await phone.waitForFunction(() => document.querySelectorAll('video').length >= 2, null, { timeout: 30000 });
		await phone.keyboard.press('Shift+ArrowRight');
		for (let i = 0; i < 6; i++) await phone.keyboard.press('ArrowRight');
		// Its still has come, as it would for a person looking at where they put the playhead.
		await phone.waitForFunction(() => [...document.querySelectorAll('[data-viewer="picture"] img')].some((i) => i.complete && i.naturalWidth > 0 && getComputedStyle(i).opacity === '1'), null, { timeout: 30000 });
		await go.click();
		const ended = await phone.waitForFunction(() => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes('0:02.00 /')), null, { timeout: 3500 }).then(() => true, () => false);
		const seen = await phone.evaluate(() => window.__phone);
		check(ended && seen.frames >= 10, `Play with the playhead put in the second clip, its film loading only once played: it plays to the end (${seen.frames} frames shown)`);
		check(seen.bare <= 2, `and the viewer is not left black as it starts (${seen.bare} page frames with neither film nor still)`);
		await phone.close();
	}
	// A phone's browser wedges a film sent to a time while it is still going to another (iOS; the owner's recording:
	// seeking for good, its time creeping, its sound alone playing): stood in for by a page whose seeks take 150 ms,
	// say they hold nothing meanwhile, and wedge so until the film is loaded afresh. The playhead dragged, then Play:
	// no film is sent anywhere while it is going somewhere, and it plays; and one wedged all the same is loaded
	// afresh, and plays.
	{
		const phone = await browser.newPage({ viewport: { width: 390, height: 844 } });
		await phone.addInitScript(() => {
			const told = (window.__wedge = { seeks: 0, over: 0, wedges: 0, reloads: 0, frames: 0, next: false });
			const proto = HTMLMediaElement.prototype;
			const [play, pause, load] = [proto.play, proto.pause, proto.load];
			const time = Object.getOwnPropertyDescriptor(proto, 'currentTime');
			const real = (name) => Object.getOwnPropertyDescriptor(proto, name).get;
			const [seekingReal, pausedReal] = [real('seeking'), real('paused')];
			const busy = (el) => seekingReal.call(el) || performance.now() < (el.__until ?? 0);
			Object.defineProperty(proto, 'currentTime', {
				get() { return this.__wedged ? this.__base + (performance.now() - this.__wedged) * 0.00001 : time.get.call(this); },
				set(v) {
					told.seeks++;
					const over = !!this.__wedged || (busy(this) && this.readyState >= 1);
					if (over) told.over++;
					if (over || (told.next && this.readyState >= 1)) {
						if (!this.__wedged) {
							told.wedges++;
							this.__fake = !pausedReal.call(this);
							pause.call(this);
						}
						told.next = false;
						this.__base = v;
						this.__wedged = performance.now();
						return;
					}
					const mine = (this.__seek = (this.__seek ?? 0) + 1);
					this.__until = performance.now() + 150;
					time.set.call(this, v);
					setTimeout(() => {
						if (this.__seek !== mine || this.__wedged) return;
						const e = new Event('seeked');
						e.__ours = true;
						this.dispatchEvent(e);
					}, 150);
				}
			});
			document.addEventListener('seeked', (e) => !e.__ours && e.stopImmediatePropagation(), true);
			proto.play = function () {
				if (!this.__wedged) return play.call(this);
				this.__fake = true;
				return Promise.resolve();
			};
			proto.pause = function () {
				this.__fake = false;
				return pause.call(this);
			};
			proto.load = function () {
				if (this.__wedged) told.reloads++;
				this.__wedged = this.__until = 0;
				this.__fake = false;
				return load.call(this);
			};
			const own = (name, get) => {
				const d = Object.getOwnPropertyDescriptor(proto, name);
				Object.defineProperty(proto, name, { ...d, get() { return get(this, d.get.call(this)); } });
			};
			const none = document.createElement('video').buffered;
			own('seeking', (el, r) => !!el.__wedged || r || performance.now() < (el.__until ?? 0));
			own('paused', (el, r) => (el.__wedged ? !el.__fake : r));
			own('buffered', (el, r) => (!el.__wedged && performance.now() < (el.__until ?? 0) ? none : r));
			const frames = HTMLVideoElement.prototype.requestVideoFrameCallback;
			HTMLVideoElement.prototype.requestVideoFrameCallback = function (f) {
				return frames.call(this, (now, m) => {
					if (this.__wedged) return void this.requestVideoFrameCallback(f);
					if (!pausedReal.call(this)) told.frames++;
					f(now, m);
				});
			};
		});
		await phone.goto(`${base}/videos/timelines/${t.id}`, { waitUntil: 'networkidle' });
		const go = phone.getByRole('button', { name: 'Play', exact: true });
		await go.and(phone.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await phone.waitForFunction(() => document.querySelectorAll('video').length >= 2, null, { timeout: 30000 });
		await phone.waitForTimeout(500);
		const drag = async () => {
			for (let i = 0; i < 3; i++) for (const k of ['Shift+ArrowRight', 'ArrowRight', 'ArrowRight', 'ArrowLeft', 'Shift+ArrowLeft', 'ArrowRight', 'ArrowRight', 'ArrowLeft']) {
				await phone.keyboard.press(k);
				await phone.waitForTimeout(8);
			}
		};
		const plays = (within) => phone.waitForFunction(() => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes('0:02.00 /')), null, { timeout: within }).then(() => true, () => false);
		await drag();
		await phone.keyboard.press(' ');
		let ended = await plays(4000);
		let seen = await phone.evaluate(() => ({ ...window.__wedge }));
		check(seen.seeks > 0 && seen.over === 0 && seen.wedges === 0, `the playhead dragged on a phone that wedges a film sought over: no film is sent anywhere while it is going somewhere (${seen.seeks} seeks, ${seen.over} over one under way)`);
		check(ended && seen.frames >= 10, `and Play at once after the drag plays to the end (${seen.frames} frames shown)`);
		// Wedged all the same (the next seek, whatever the page does): once it plays and stays at its seek, it is
		// loaded afresh, and played.
		for (let i = 0; i < 3; i++) await phone.keyboard.press('Shift+ArrowLeft');
		await phone.waitForTimeout(600);
		await phone.evaluate(() => Object.assign(window.__wedge, { next: true, frames: 0 }));
		await drag();
		await phone.keyboard.press(' ');
		ended = await plays(8000);
		seen = await phone.evaluate(() => ({ ...window.__wedge }));
		check(seen.wedges === 1 && seen.reloads >= 1 && seen.over === 0, `a film wedged all the same is loaded afresh (${seen.wedges} wedged, ${seen.reloads} loaded afresh, ${seen.over} sought over)`);
		check(ended && seen.frames >= 10, `and plays to the end (${seen.frames} frames shown)`);
		await phone.close();
	}
	// Clips one over the other (the owner's second recording, and their rule: a clip on a higher lane covers what
	// lies under it). A timeline of its own: the first film on the storyline, the second on lane 0 over it for a
	// while, and once more past the storyline's end, over nothing.
	{
		const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke lanes' }) })).json();
		const long = Math.min(first.duration, 3);
		const short = Math.min(second.duration, 1);
		const over = (transform) => [
			{ id: 'over', kind: 'video', key: second.key, in_s: 0, out_s: short, at_s: 0.5, lane: 0, ...(transform ? { transform } : {}) },
			{ id: 'alone', kind: 'video', key: second.key, in_s: 0, out_s: short, at_s: long + 0.5, lane: 0, ...(transform ? { transform } : {}) }
		];
		const lanes = { ...made, width: 1280, height: 720, fps_num: 30, items: [{ id: 'under', key: first.key, in_s: 0, out_s: long }], overlays: over() };
		check((await put(lanes)).ok, 'a timeline with a clip on lane 0 over the storyline is kept');
		const far = (a, b) => Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]), Math.abs(a[2] - b[2]));
		/** The colour seen at a point of the picture, as shares of its width and height. */
		const seenAt = async (page, [fx, fy]) => {
			const box = await page.locator('[data-viewer="picture"]').boundingBox();
			const shot = await page.screenshot({ clip: { x: Math.round(box.x + fx * box.width) - 2, y: Math.round(box.y + fy * box.height) - 2, width: 4, height: 4 } });
			return page.evaluate(async (b64) => {
				const bmp = await createImageBitmap(await (await fetch(`data:image/png;base64,${b64}`)).blob());
				const c = new OffscreenCanvas(4, 4).getContext('2d');
				c.drawImage(bmp, 0, 0);
				const d = c.getImageData(1, 1, 2, 2).data;
				return [d[0], d[1], d[2]];
			}, shot.toString('base64'));
		};
		const reads = (page, text) => page.waitForFunction((text) => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes(text)), text, { timeout: 15000 });
		/** The playhead put `frames` frames from the start, and left to rest until the stills have come. */
		const putAt = async (page, frames) => {
			for (let i = 0; i < 12; i++) await page.keyboard.press('Shift+ArrowLeft');
			for (let i = 0; i < Math.floor(frames / 30); i++) await page.keyboard.press('Shift+ArrowRight');
			for (let i = 0; i < frames % 30; i++) await page.keyboard.press('ArrowRight');
			await reads(page, `0:${(frames / 30).toFixed(2).padStart(5, '0')} /`);
			await page.waitForTimeout(1200);
		};
		const open = async (page, query = '') => {
			await page.goto(`${base}/videos/timelines/${made.id}${query}`, { waitUntil: 'networkidle' });
			await page.getByRole('button', { name: 'Play', exact: true }).and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
			await page.waitForFunction(() => document.querySelectorAll('video').length >= 1, null, { timeout: 30000 });
		};
		const mid = Math.round((0.5 + short / 2) * 30);
		const aloneMid = Math.round((long + 0.5 + short / 2) * 30);
		const look = await browser.newPage({ viewport: { width: 900, height: 800 } });
		await open(look);
		// What each shows by itself at a few points: the storyline's clip a moment before the other comes over it, and
		// the other over nothing. The point where they differ most is the one looked at.
		const points = [[0.5, 0.5], [0.4, 0.45], [0.6, 0.55], [0.3, 0.3], [0.07, 0.3]];
		await putAt(look, 13);
		const below = [];
		for (const p of points) below.push(await seenAt(look, p));
		await putAt(look, aloneMid);
		const above = [];
		for (const p of points) above.push(await seenAt(look, p));
		const best = points.map((_, i) => i).sort((i, j) => far(below[j], above[j]) - far(below[i], above[i]))[0];
		check(far(below[best], above[best]) > 60, `the two films differ where they are looked at (${below[best]} under, ${above[best]} over)`);
		await putAt(look, mid);
		let seen = await seenAt(look, points[best]);
		check(far(seen, above[best]) < 40 && far(seen, below[best]) > 40, `paused where the clip on lane 0 lies over the storyline, it is what is seen (${seen}; its own ${above[best]}, the storyline’s ${below[best]})`);
		// Played through it: still the one over.
		await putAt(look, 6);
		await look.keyboard.press(' ');
		await look.waitForFunction((at) => { const m = document.querySelector('[aria-label^="Playhead at"]')?.textContent.match(/0:(\d+\.\d+) \//); return m && Number(m[1]) >= at; }, mid / 30, { timeout: 15000, polling: 'raf' });
		seen = await seenAt(look, points[best]);
		await look.keyboard.press(' ');
		check(far(seen, above[best]) < far(seen, below[best]), `and as it plays (${seen})`);
		// Made smaller and moved aside: it is seen in its place, and the storyline's clip around it.
		const { head } = await (await fetch(`${base}/api/video/timelines/${made.id}`)).json();
		const moved = await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${head}"` }, body: JSON.stringify({ ...lanes, overlays: over({ x: 0.2, scale: 0.5 }) }) });
		check(moved.ok, 'the clip on lane 0 is made half its size and moved aside');
		await open(look);
		const [inside, outside] = [[0.7, 0.5], [0.15, 0.5]];
		await putAt(look, 13);
		const [underIn, underOut] = [await seenAt(look, inside), await seenAt(look, outside)];
		await putAt(look, aloneMid);
		const overIn = await seenAt(look, inside);
		await putAt(look, mid);
		const [seenIn, seenOut] = [await seenAt(look, inside), await seenAt(look, outside)];
		check(far(overIn, underIn) < 60 || (far(seenIn, overIn) < 40 && far(seenIn, underIn) > 40), `in its place it is what is seen (${seenIn}; its own ${overIn}, the storyline’s ${underIn})`);
		check(far(seenOut, underOut) < 60, `and beside it the storyline’s clip (${seenOut}; ${underOut} a moment before)`);
		await look.close();

		// Its film slow to come (held back, played from the server): where it lies, the storyline's clip is
		// never let through; its box is black, then its still, then its film.
		if (far(below[best], [0, 0, 0]) > 60) {
			const { head: h2 } = await (await fetch(`${base}/api/video/timelines/${made.id}`)).json();
			await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${h2}"` }, body: JSON.stringify(lanes) });
			const apart = await browser.newContext({ viewport: { width: 900, height: 800 } });
			const slow = await apart.newPage();
			let release;
			const held = new Promise((r) => (release = r));
			await slow.route(`**/api/video/clips/${second.key}/proxy.mp4*`, async (route) => {
				await held;
				await route.continue().catch(() => {});
			});
			await slow.goto(`${base}/videos/timelines/${made.id}?clips=server`);
			await slow.getByRole('button', { name: 'Play', exact: true }).and(slow.locator(':not([disabled])')).waitFor({ timeout: 30000 });
			await slow.waitForTimeout(800);
			await slow.getByRole('button', { name: 'Play', exact: true }).click();
			await slow.waitForFunction(() => (document.querySelector('[data-viewer="picture"] [role="status"]')?.textContent ?? '').includes('Loading'), null, { timeout: 15000, polling: 'raf' });
			const while_ = [];
			let waited = 0;
			for (let i = 0; i < 6; i++) {
				if (await slow.evaluate(() => (document.querySelector('[data-viewer="picture"] [role="status"]')?.textContent ?? '').includes('Loading'))) waited++;
				while_.push(await seenAt(slow, points[best]));
				await slow.waitForTimeout(150);
			}
			await slow.keyboard.press(' ');
			release();
			check(waited >= 4, `a clip on lane 0 whose film is slow to come is waited for (${waited} of 6 looks)`);
			check(while_.every((c) => far(c, below[best]) > 40), `and meanwhile the storyline’s clip is never seen through it (${while_.map((c) => c.join(' ')).join(', ')})`);
			await apart.close();
		}

		// On a phone's browser, where one film is heard at a time and a paused film's seek ends only once it plays or
		// nothing else does (stood in for): the two play one over the other with neither stopping the other, the one
		// heard alone unmuted, and no film loaded afresh.
		{
			const context = await browser.newContext({ viewport: { width: 390, height: 844 }, userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1' });
			const phone = await context.newPage();
			await phone.addInitScript(() => {
				const told = (window.__lanes = { stops: 0, loads: 0, frames: 0, heard: 0, held: 0 });
				const proto = HTMLMediaElement.prototype;
				const [play, pause, load] = [proto.play, proto.pause, proto.load];
				const own = (n) => Object.getOwnPropertyDescriptor(proto, n);
				const [time, muted, paused, seeking] = [own('currentTime'), own('muted'), own('paused'), own('seeking')];
				const all = new Set();
				const plays = (el) => el.isConnected && !paused.get.call(el);
				const others = (el) => [...all].filter((o) => o !== el && plays(o));
				// One heard at a time: the others that play heard are paused, and the page held up a quarter of a second.
				const crowd = (el) => {
					const stopped = others(el).filter((o) => !muted.get.call(o));
					for (const o of stopped) pause.call(o);
					told.stops += stopped.length;
					const until = performance.now() + (stopped.length ? 250 : 0);
					while (performance.now() < until);
				};
				const land = (el) => {
					if (el.__held === undefined) return;
					const to = el.__held;
					el.__held = undefined;
					time.set.call(el, to);
				};
				proto.play = function () {
					all.add(this);
					if (this.__held !== undefined) setTimeout(() => plays(this) && land(this), 300);
					if (!muted.get.call(this)) crowd(this);
					return play.call(this);
				};
				proto.load = function () {
					told.loads++;
					this.__held = undefined;
					return load.call(this);
				};
				Object.defineProperty(proto, 'muted', { ...muted, set(v) { muted.set.call(this, v); if (!v && plays(this)) crowd(this); } });
				Object.defineProperty(proto, 'currentTime', {
					get() { return this.__held ?? time.get.call(this); },
					set(v) {
						all.add(this);
						if (paused.get.call(this) && this.readyState >= 1 && others(this).length) {
							if (this.__held === undefined) told.held++;
							this.__held = v;
							this.dispatchEvent(new Event('seeking'));
						} else {
							this.__held = undefined;
							time.set.call(this, v);
						}
					}
				});
				Object.defineProperty(proto, 'seeking', { ...seeking, get() { return this.__held !== undefined || seeking.get.call(this); } });
				setInterval(() => {
					for (const el of all) if (el.__held !== undefined && !others(el).length) land(el);
					told.heard = Math.max(told.heard, [...all].filter((o) => plays(o) && !muted.get.call(o)).length);
				}, 30);
				const frames = HTMLVideoElement.prototype.requestVideoFrameCallback;
				HTMLVideoElement.prototype.requestVideoFrameCallback = function (f) {
					return frames.call(this, (now, m) => {
						if (plays(this)) told.frames++;
						f(now, m);
					});
				};
			});
			await open(phone);
			await phone.waitForTimeout(800);
			const total = long + 0.5 + short;
			const pressed = Date.now();
			await phone.keyboard.press(' ');
			const ended = await phone.waitForFunction(() => !!document.querySelector('button[aria-label="Play"]'), null, { timeout: total * 1000 + 6000 }).then(() => true, () => false);
			const took = (Date.now() - pressed) / 1000;
			const said = await phone.evaluate(() => ({ ...window.__lanes }));
			check(ended && took < total + 1.2, `on a phone that hears one film at a time, a clip over the storyline plays through (${took.toFixed(1)} s for ${total.toFixed(1)} s, ${said.frames} frames shown)`);
			check(said.stops === 0 && said.heard <= 1, `no film stops another: one is heard, the others play muted (${said.stops} stopped, ${said.heard} heard at once)`);
			check(said.loads === 0, `and none is loaded afresh for a seek that waits until it plays (${said.held} such seeks, ${said.loads} loaded afresh)`);
			await context.close();
		}
		await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
	}
	// The clip store (cut/clipstore.ts): on a slow line the previews come to the device, the line on each clip filling;
	// then, with no line at all, the playhead is moved about and the timeline played: every film plays from the
	// device, at once, and nothing is asked of the server for it.
	{
		const context = await browser.newContext({ viewport: { width: 390, height: 844 } });
		const kept = await context.newPage();
		await kept.addInitScript(() => {
			const told = (window.__kept = { frames: 0, bare: 0, waited: 0 });
			const watch = (v) => {
				const shown = () => {
					if (!v.paused) told.frames++;
					v.requestVideoFrameCallback(shown);
				};
				v.requestVideoFrameCallback(shown);
			};
			new MutationObserver(() => document.querySelectorAll('video').forEach((v) => { if (!v.__watched) { v.__watched = true; watch(v); } })).observe(document, { childList: true, subtree: true });
			const look = () => {
				if (document.querySelector('button[aria-label="Pause"]')) {
					const on = [...document.querySelectorAll('[data-viewer="picture"] [data-layer]')].filter((d) => +getComputedStyle(d).zIndex >= 2 && d.querySelector('video'));
					if (on.length && !on.some((d) => d.querySelector('video').readyState >= 2)) told.bare++;
					if ([...document.querySelectorAll('[role="status"]')].some((e) => e.textContent.includes('Loading the clip'))) told.waited++;
				}
				requestAnimationFrame(look);
			};
			requestAnimationFrame(look);
		});
		const line = await context.newCDPSession(kept);
		await line.send('Network.enable');
		await line.send('Network.emulateNetworkConditions', { offline: false, latency: 40, downloadThroughput: 250_000, uploadThroughput: 250_000 });
		await kept.goto(`${base}/videos/timelines/${t.id}`);
		await kept.getByRole('button', { name: 'Play', exact: true }).and(kept.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		const lines = () => kept.evaluate(() => [...document.querySelectorAll('[data-stored]')].map((e) => +e.dataset.stored));
		const filled = await kept.waitForFunction(() => { const all = [...document.querySelectorAll('[data-stored]')]; return all.length >= 2 && all.every((e) => e.dataset.stored === '1'); }, null, { timeout: 120000 }).then(() => true, () => false);
		check(filled, `on a slow line, each clip’s preview comes to the device, its line filling (${(await lines()).join(', ')})`);
		const local = await kept.waitForFunction(() => { const all = [...document.querySelectorAll('video')]; return all.length >= 2 && all.every((v) => v.currentSrc.startsWith('blob:') && v.readyState >= 2); }, null, { timeout: 15000 }).then(() => true, () => false);
		check(local, 'and the films on the page, paused, change to the device’s copies');
		const asked = [];
		kept.on('request', (r) => r.url().includes('/proxy.mp4') && asked.push(r.url()));
		await line.send('Network.emulateNetworkConditions', { offline: true, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
		const reads = (text, timeout) => kept.waitForFunction((text) => [...document.querySelectorAll('[aria-label^="Playhead at"]')].some((e) => e.textContent.includes(text)), text, { timeout }).then(() => true, () => false);
		// Into the second clip, then Play at once; back to the start, and through the cut.
		await kept.keyboard.press('Shift+ArrowRight');
		for (let i = 0; i < 6; i++) await kept.keyboard.press('ArrowRight');
		await kept.keyboard.press(' ');
		const late = await reads('0:02.00 /', 3000);
		const second = await kept.evaluate(() => ({ ...window.__kept }));
		check(late && second.frames >= 16, `with no line, Play with the playhead put in the second clip plays it to the end from the device (${second.frames} frames shown)`);
		for (let i = 0; i < 3; i++) await kept.keyboard.press('Shift+ArrowLeft');
		await kept.evaluate(() => (window.__kept.frames = 0));
		await kept.keyboard.press(' ');
		const through = await reads('0:02.00 /', 4500);
		const whole = await kept.evaluate(() => ({ ...window.__kept }));
		check(through && whole.frames >= 45, `and back at the start, the whole timeline through its cut (${whole.frames} frames shown)`);
		check(whole.bare <= 3 && whole.waited <= 12, `the viewer is never black and the clock doesn’t wait (${whole.bare} page frames with no film, ${whole.waited} waiting)`);
		check(asked.length === 0, `nothing is asked of the server for a film${asked.length ? `: ${asked.length} requests` : ''}`);
		await context.close();
	}
	const items = async () => (await (await fetch(`${base}/api/video/timelines/${t.id}`)).json()).timeline.items;
	/** Waits for the kept storyline to have `n` items. */
	const keptCount = async (n) => {
		let got = -1;
		for (let i = 0; i < 40 && got !== n; i++) {
			await wait(250);
			got = (await items()).length;
		}
		return got === n;
	};
	// The keys of a desktop: ⇧→ a second on, → a frame. At 1.1 s, a tenth of a second into the second clip.
	await page.keyboard.press('Shift+ArrowRight');
	for (let i = 0; i < 3; i++) await page.keyboard.press('ArrowRight');
	await clockReads('0:01.10 /');
	check(true, 'the keys move the playhead: ⇧→ a second, → a frame');
	await page.getByRole('button', { name: 'Cut the clip at the playhead' }).click();
	check(await keptCount(3), 'Cut at the playhead cuts the clip under it in two, and it is kept');
	const cut = await items();
	check(cut[0].key === first.key && cut[1].key === second.key && cut[2].key === second.key && Math.abs(cut[1].out_s - 0.1) < 0.01, 'the second clip, a tenth of a second in');
	// Undo and redo, at the start of the transport row; History beside them, as the phone's page has them.
	await page.getByRole('button', { name: 'Undo' }).click();
	check(await keptCount(2), 'Undo takes the cut back, and it is kept');
	await page.getByRole('button', { name: 'Redo' }).click();
	check(await keptCount(3), 'Redo puts it back');
	await page.getByRole('button', { name: 'History' }).click();
	const sheet = page.getByRole('dialog', { name: 'History' });
	await sheet.getByText('Clip 2 cut in two').first().waitFor({ timeout: 15000 });
	check(await sheet.getByText('Current', { exact: true }).isVisible(), 'History names each version by what changed, the current one marked');
	// On a phone a version's menu is its ⋯ (or a long press on its row), as in the phone app.
	await sheet.getByRole('button', { name: 'What to do with Clip 2 cut in two' }).first().click();
	check(await sheet.getByRole('menuitem', { name: 'Name…' }).isVisible(), 'a version chosen offers its menu');
	// Named, then renamed: the field opens with the old name selected, so typing replaces it (UX-REVIEW-2, A4).
	const labels = async () => (await (await fetch(`${base}/api/video/timelines/${t.id}/history`)).json()).nodes.map((n) => n.label).filter(Boolean);
	await sheet.getByRole('menuitem', { name: 'Name…' }).click();
	await page.keyboard.type('Smoke A');
	await sheet.getByRole('button', { name: 'Save', exact: true }).click();
	await sheet.getByRole('button', { name: 'What to do with Smoke A' }).waitFor({ timeout: 15000 });
	await sheet.getByRole('button', { name: 'What to do with Smoke A' }).click();
	await sheet.getByRole('menuitem', { name: 'Rename…' }).click();
	await page.keyboard.type('Smoke B');
	await sheet.getByRole('button', { name: 'Save', exact: true }).click();
	await sheet.getByText('Smoke B').first().waitFor({ timeout: 15000 });
	check((await labels()).includes('Smoke B') && !(await labels()).some((l) => l.includes('Smoke ASmoke')), 'renaming a version replaces its name');
	await page.keyboard.press('Escape');
	// After a reload Undo steps back along the versions, each step kept as a change of its own; Redo goes forward.
	const versionsBefore = (await (await fetch(`${base}/api/video/timelines/${t.id}/history`)).json()).nodes.length;
	await page.reload();
	await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
	await page.waitForFunction(() => !document.querySelector('button[aria-label="Undo"]')?.disabled, null, { timeout: 15000 });
	await page.getByRole('button', { name: 'Undo' }).click();
	check(await keptCount(2), 'after a reload, Undo takes the last change back');
	await wait(500);
	const versionsAfter = (await (await fetch(`${base}/api/video/timelines/${t.id}/history`)).json()).nodes.length;
	check(versionsAfter === versionsBefore + 1, `as a version of its own, nothing lost (${versionsBefore} → ${versionsAfter})`);
	await page.getByRole('button', { name: 'Redo' }).click();
	check(await keptCount(3), 'and Redo puts it back');
	// The + menu's Import from your server: the first time down the folders, the next where it was left. What is chosen
	// waits above the timeline; a piece clicked goes into the storyline at the playhead.
	const importFrom = async () => {
		await page.getByRole('button', { name: 'Import', exact: true }).click();
		await page.getByRole('menuitem', { name: 'Import from your server' }).click();
		const add = page.getByRole('dialog', { name: 'Import from your server' });
		const tile = add.locator('li button').filter({ hasText: secondName });
		await add.getByRole('tablist').waitFor({ timeout: 15000 });
		return { add, tile };
	};
	const putIn = async () => {
		await page.getByRole('button', { name: /, waiting$/ }).first().click();
		await page.getByRole('menuitem', { name: 'Put in the storyline' }).click();
	};
	let { add, tile } = await importFrom();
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
	check(true, 'a clip chosen from the server waits above the timeline');
	await putIn();
	check(await keptCount(4), 'put in the storyline at the playhead, it is kept');
	({ add, tile } = await importFrom());
	await tile.waitFor({ timeout: 10000 });
	await tile.click();
	await putIn();
	check(await keptCount(5), 'Import from your server opens where it was last left: the next clip is 3 taps');
	for (let i = 0; i < 3; i++) await page.getByRole('button', { name: 'Undo' }).click();
	check(await keptCount(2), 'and Undo takes them back, and the cut');
	// Saved elsewhere (another tab, the phone): the page hears it and shows it, then the name goes back.
	await wait(500);
	await saveElsewhere(t.id, { name: 'Smoke cut, elsewhere' });
	await page.waitForFunction(() => document.title.startsWith('Smoke cut, elsewhere'), null, { timeout: 15000 });
	check(true, 'the open page shows a save made elsewhere');
	await saveElsewhere(t.id, { name: 'Smoke cut' });
	await page.waitForFunction(() => document.title.startsWith('Smoke cut ·'), null, { timeout: 15000 });
	// Where a clip sits in the frame (the phone's `transform`): kept by the server, placed so by the picture, named so.
	const placedNow = (await (await fetch(`${base}/api/video/timelines/${t.id}`)).json()).timeline;
	// Both clips, so the one the picture shows is placed whichever it is.
	const moved = placedNow.items.map((it) => ({ ...it, transform: { x: 0.25, scale: 0.5, crop: { left: 0.1 } } }));
	await saveElsewhere(t.id, { items: moved });
	const keptTransform = (await (await fetch(`${base}/api/video/timelines/${t.id}`)).json()).timeline.items[0].transform;
	check(keptTransform?.x === 0.25 && keptTransform?.scale === 0.5 && keptTransform?.crop?.left === 0.1, 'the server keeps an item’s transform');
	await page.waitForFunction(() => [...document.querySelectorAll('[style*="clip-path"]')].some((e) => e.getAttribute('style').includes('scale(0.5)') && e.getAttribute('style').includes('inset(0% 0% 0% 10%)')), null, { timeout: 15000 });
	check(true, 'the page places the picture by it: moved, half the size, cropped');
	const placedHistory = await (await fetch(`${base}/api/video/timelines/${t.id}/history`)).json();
	check(placedHistory.nodes.some((n) => n.summary === 'Clips placed'), 'History names it “Clips placed”');
	// An overlay (the phone's): kept by the server, shown by the page (the timeline now runs to its end), named in
	// History.
	await saveElsewhere(t.id, { overlays: [{ id: 'smoke-overlay', kind: 'video', key: first.key, in_s: 0, out_s: 1, at_s: 1.5, lane: 0, opacity: 0.5, from: { device: 'Smoke' } }] });
	const keptOverlay = (await (await fetch(`${base}/api/video/timelines/${t.id}`)).json()).timeline.overlays?.[0];
	check(keptOverlay?.id === 'smoke-overlay' && keptOverlay.opacity === 0.5 && keptOverlay.from?.device === 'Smoke', 'the server keeps an overlay as it is written');
	await clockReads('/ 0:02.50');
	check(true, 'the page shows it: the timeline runs on to the overlay’s end');
	const overlayHistory = await (await fetch(`${base}/api/video/timelines/${t.id}/history`)).json();
	check(overlayHistory.nodes.some((n) => n.summary === 'Overlay added'), 'History names it “Overlay added”');
	await saveElsewhere(t.id, { overlays: [] });

	// Export, then Cancel beside its progress: the server stops it and keeps it as cancelled; the page offers Export
	// again. A film this short may finish first: then it is ready, and the server refuses to cancel it.
	await page.getByRole('button', { name: 'Export', exact: true }).click();
	const cancel = page.getByRole('button', { name: 'Cancel the export' });
	const caught = await cancel.waitFor({ timeout: 5000 }).then(() => true, () => false);
	if (caught) await cancel.click().catch(() => {});
	await page.getByRole('button', { name: 'Export', exact: true }).waitFor({ timeout: 120000 });
	const kept = (await (await fetch(`${base}/api/video/timelines/${t.id}/exports`)).json()).exports[0];
	check(kept && (kept.state === 'cancelled' || kept.state === 'ready'), `an export cancelled from the page is kept as cancelled (or was done first): ${kept?.state}`);
	if (kept.state === 'cancelled') check(!kept.download, 'and offers no film');
	check(failures.length === 0, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
} finally {
	await browser.close();
}

// ---------- two devices at once: trims of different clips put together, item by item
const now = await (await fetch(`${base}/api/video/timelines/${t.id}`)).json();
const ids = now.timeline.items.map((it) => it.id);
check(ids.length === 2 && ids.every((id) => typeof id === 'string' && id) && ids[0] !== ids[1], 'each item has its own id');
const from = now.head;
const saveAs = async (session, cut) => {
	const items = now.timeline.items.map((it, i) => (cut[i] ? { ...it, ...cut[i] } : it));
	const r = await fetch(`${base}/api/video/timelines/${t.id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${from}"`, 'x-tonality-session': session }, body: JSON.stringify({ ...now.timeline, items }) });
	return r.json();
};
await saveAs('smoke-phone', { 0: { out_s: 0.75 } });
const both = await saveAs('smoke-tab', { 1: { in_s: 0.75 } });
check(!both.conflict && both.merged && both.items[0].out_s === 0.75 && both.items[1].in_s === 0.75 && both.items[1].id === ids[1], 'two devices trimming different clips from one version are put together');
const clash = await saveAs('smoke-laptop', { 1: { in_s: 0.6 } });
const said = clash.conflict?.settings ?? [];
check(clash.forked && said.length === 1 && said[0].path === `items/${ids[1]}/in_s` && said[0].theirs === 0.75 && said[0].yours === 0.6, 'the same cut changed on both is a clash named by the item');

// ---------- the export
const started = await fetch(`${base}/api/video/timelines/${t.id}/export`, { method: 'POST' });
check(started.status === 202, 'the export is asked for');
const { jobId, file } = await started.json();
let last;
for (let i = 0; i < 600; i++) {
	({ last } = await (await fetch(`${base}/api/exports/${jobId}`)).json());
	if (last?.kind === 'done' || last?.kind === 'failed') break;
	await wait(500);
}
check(last?.kind === 'done', `it exports (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ''})`);
check(last.data.width === 1280 && last.data.height === 720 && file === 'Smoke cut.mp4', `${file}, ${last.data.width} × ${last.data.height}, ${(last.data.bytes / 1e6).toFixed(2)} MB`);
const head = await fetch(`${base}${last.data.download}`, { headers: { range: 'bytes=0-15' } });
const bytes = Buffer.from(await head.arrayBuffer());
check(head.status === 206 && bytes.subarray(4, 8).toString() === 'ftyp', 'the film is served by ranges');

// ---------- the phone's
const proxied = { 'x-forwarded-proto': 'https' };
let token = '';
const device = (path, init = {}) => fetch(`${base}${path}`, { ...init, headers: { ...proxied, ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers } });
const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: 'POST' })).json();
const paired = await device('/api/device/pair', { method: 'POST', headers: json, body: JSON.stringify({ code, name: 'Timeline smoke phone' }) });
check(paired.ok, 'a phone pairs');
token = (await paired.json()).token;
try {
	const dcaps = await (await device('/api/device/capabilities')).json();
	check(dcaps.video?.timelines === true, 'its capabilities offer timelines');
	check(dcaps.video?.overlays === true, 'and say the export lays overlays over the storyline');
	// The event stream, in library mode: a save heard with its head; an id it can't follow on from is a reset.
	check(dcaps.events?.path === '/api/device/library/events' && dcaps.events.kinds.includes('timeline'), 'its capabilities name the event stream');
	const grants = await fetch(`${base}/api/devices/${dcaps.device.id}/grants`, { method: 'PUT', headers: json, body: JSON.stringify({ library: true }) });
	check(grants.ok, 'the library is opened to it');
	const stream = await device('/api/device/library/events');
	check(stream.ok && stream.headers.get('content-type') === 'text/event-stream', 'it listens for events');
	const events = sse(stream);
	try {
		const ready = await events.next(5000);
		check(ready?.event === 'ready' && /^[0-9a-f]+-\d+$/.test(ready.id), `it is told where it starts (${ready?.id})`);
		const saved = await saveElsewhere(t.id, { fps_num: 25 });
		const heard = await events.next(5000);
		check(heard?.event === 'timeline' && heard.data.id === t.id && heard.data.head === saved.head && heard.data.deleted === false, `it hears the save, at its head (${heard?.data?.head})`);
		const stale = await device(`/api/device/library/events?since=00000000-${ready.id.split('-')[1]}`);
		const reset = sse(stale);
		const said = await reset.next(5000);
		reset.close();
		check(said?.event === 'reset' && said.data.reason === 'restarted', 'an id from another start is a reset');
	} finally {
		events.close();
	}
	const project = { id: 'p1765700000000', name: 'From the phone', width: 1080, height: 1920, fps_num: 30, fps_den: 1, items: [{ key: second.key, in_s: 0, out_s: 1, grade_from: 'shared:abc' }], updated: 0 };
	const exportOn = (edits) => device('/api/device/video/timelines/export', { method: 'POST', headers: json, body: JSON.stringify({ project, edits }) });
	const steadied = await exportOn({ [second.key]: { muted: true, steady: { times: [0], dx: [0], dy: [0], zoom: 1 } } });
	// Taken where this server steadies (module `video-steady`), refused, naming it, where not.
	if (dcaps.video?.steady) check(steadied.status === 202, 'a steadied clip is taken (video-steady)');
	else check(steadied.status === 422 && /steady/.test(await steadied.text()), 'a steadied clip is refused without video-steady');
	const asked = await exportOn({ [second.key]: { muted: true, turns: 1 } });
	check(asked.status === 202, 'the phone’s project is exported with its edits');
	const { jobId: phoneJob } = await asked.json();
	let state;
	for (let i = 0; i < 600; i++) {
		state = await (await device(`/api/device/video/jobs/${phoneJob}`)).json();
		if (state.state === 'done' || state.state === 'failed') break;
		await wait(500);
	}
	check(state.state === 'done' && state.width === 1080 && state.height === 1920, `the job is polled to its end, upright (${state.state}${state.error ? `: ${state.error}` : ''})`);
	const got = await device(`/api/device/video/jobs/${phoneJob}/file`, { headers: { range: 'bytes=0-15' } });
	check(got.status === 206, 'and the film is fetched by ranges');
	// Overlays (docs/VIDEO.md, "Overlays"): the first film at half its size over the storyline for half a second.
	const overlaid = {
		...project,
		overlays: [{ id: 'o1', key: first.key, in_s: 0.25, out_s: 0.75, at_s: 0.25, lane: 0, opacity: 0.75, transform: { x: 0.2, scale: 0.5 } }],
	};
	const over = await device('/api/device/video/timelines/export', { method: 'POST', headers: json, body: JSON.stringify({ project: overlaid, edits: {} }) });
	check(over.status === 202, 'a project with an overlay is exported');
	const { jobId: overJob } = await over.json();
	for (let i = 0; i < 600; i++) {
		state = await (await device(`/api/device/video/jobs/${overJob}`)).json();
		if (state.state === 'done' || state.state === 'failed') break;
		await wait(500);
	}
	check(state.state === 'done', `its overlay laid over the storyline (${state.state}${state.error ? `: ${state.error}` : ''})`);
	const picture = 'c'.repeat(40);
	const withPicture = { ...overlaid, overlays: [...overlaid.overlays, { id: 'o2', kind: 'picture', key: picture, out_s: 1, lane: 1 }] };
	const refused = await device('/api/device/video/timelines/export', { method: 'POST', headers: json, body: JSON.stringify({ project: withPicture, edits: {} }) });
	check(refused.status === 404 && (await refused.text()).includes(picture), 'a picture not here is refused, named');
} finally {
	await device('/api/device/self', { method: 'DELETE' });
}

const gone = await fetch(`${base}/api/video/timelines/${t.id}`, { method: 'DELETE' });
check(gone.status === 204 && (await fetch(`${base}/api/video/timelines/${t.id}`)).status === 404, 'the timeline is deleted');
console.log(`${steps.length} checks passed`);
