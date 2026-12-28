// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's sound on its page (module `video-editor`; the owner, 2026-12-21): the level meter and a piece's own
// Level slider ("make the level per piece"). A timeline of one film with a tone on it. The meter sits beside the
// timeline (since 2026-12-23; it sat beside the picture before) on the side away from the controls' hand (Settings, Handedness), and moves with the setting. Played, its
// bars move with the tone (read from the page's mix: `cut/mixer.ts`), its left and right alike, and the film plays
// to the end. The clip is cut in two at 1 s and the second half chosen: its Level slider shows, upright between the
// meter and the timeline (since 2026-12-28; a row under the timing row before); moved down by 20 dB with the keys, the
// timeline keeps it on that half alone (`gain_db`), the clip's own edit untouched; played, the second half is heard
// about 20 dB lower and the first as before. Undo and Redo step it back and on, a double-click brings 0 dB back. With
// the clip's own level at −6 dB (its page's), the slider's name notes it ("File −6 dB"); exported, the second half's
// sound is 20 dB lower than the first's. (Dragged by touch on an iPhone's page: video-layout-smoke.mjs.)
//
//   node web/scripts/video-audio-smoke.mjs <base-url> <film with sound> <out dir>
//
// Run inside the dev container with --network host (ffmpeg measures the exports), against `./dev/serve` with
// `video-editor` built in and the film in `[video] folders` (dev/release-check's `video` profile: take-hlg.mov, with a
// 440 Hz tone). `BROWSER` names another of Playwright's browsers (`firefox`, `webkit`) where it is installed.
import * as playwright from 'playwright';
import { spawnSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { scanned } from './video-library.mjs';

const [base, filmName, out] = process.argv.slice(2);
if (!out) throw new Error('usage: video-audio-smoke.mjs <base-url> <film with sound> <out dir>');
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
check(film?.hasAudio, `${filmName} is a clip with sound`);
const editOf = async () => (await (await fetch(`${base}/api/video/clips/${film.key}`)).json()).edit;
const keepEdit = async (patch) => fetch(`${base}/api/video/clips/${film.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ ...(await editOf()), ...patch }) });
check((await keepEdit({ volumeDb: 0, muted: false })).ok, 'its level starts at 0 dB');

// Its preview, made before the page asks.
let p;
for (let i = 0; i < 240; i++) {
	p = await (await fetch(`${base}/api/video/clips/${film.key}/proxy`, { method: 'POST' })).json();
	if (p.state !== 'queued' && p.state !== 'making') break;
	await wait(500);
}
check(p.state === 'ready', `its preview is made (${p.state})`);

const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Smoke sound' }) })).json();
const length = Math.min(film.duration - 0.2, 4);
check(length > 2.8, `the film is long enough to be cut in two and heard on each side (${length.toFixed(2)} s)`);
const timeline = { ...made, width: 1280, height: 720, fps_num: 30, items: [{ id: 'tone', key: film.key, in_s: 0.1, out_s: 0.1 + length }] };
check((await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(timeline) })).ok, 'a timeline of the film is kept');

const settings = await (await fetch(`${base}/api/settings`)).json();
const hand = (handedness) => fetch(`${base}/api/settings`, { method: 'PUT', headers: json, body: JSON.stringify({ ...settings, handedness }) });

const browser = await playwright[engine].launch(engine === 'chromium' ? { headless: true, args: ['--no-sandbox'] } : { headless: true });
try {
	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	// The frames the films show as they play.
	await page.addInitScript(() => {
		window.__frames = 0;
		const watch = (v) => {
			if (!('requestVideoFrameCallback' in v)) return;
			const shown = () => {
				if (!v.paused) window.__frames++;
				v.requestVideoFrameCallback(shown);
			};
			v.requestVideoFrameCallback(shown);
		};
		new MutationObserver(() => document.querySelectorAll('video').forEach((v) => !v.__watched && ((v.__watched = true), watch(v)))).observe(document, { childList: true, subtree: true });
	});
	const play = page.getByRole('button', { name: 'Play', exact: true });
	const open = async () => {
		await page.goto(`${base}/videos/timelines/${made.id}`);
		await play.and(page.locator(':not([disabled])')).waitFor({ timeout: 30000 });
		await page.waitForFunction(() => [...document.querySelectorAll('video')].some((v) => v.readyState >= 2), null, { timeout: 60000 });
	};
	/** Where the meter is against the timeline (the owner, 2026-12-23: "the audio meter left of the timeline"): 'left'
	 *  or 'right' of it, in its row, and below the picture; anything else says where it is instead. */
	const meterSide = () =>
		page.evaluate(() => {
			const m = document.querySelector('[role="group"][aria-label="Sound level"]')?.getBoundingClientRect();
			const t = document.querySelector('[data-testid="video.timeline"]')?.getBoundingClientRect();
			const v = document.querySelector('[data-viewer="picture"]')?.getBoundingClientRect();
			if (!m || !t || !v) return 'none';
			if (m.top < v.bottom - 1) return 'beside the picture';
			if (m.bottom < t.top + 1 || m.top > t.bottom - 1) return 'not in the timeline’s row';
			return m.right <= t.left + 1 ? 'left' : m.left >= t.right - 1 ? 'right' : 'over';
		});

	// ---------- the meter's side: away from the controls' hand
	check((await hand('left')).ok, 'the controls set for the left hand');
	await open();
	check((await meterSide()) === 'right', 'the meter sits right of the timeline, below the picture');
	check((await hand('right')).ok, 'and for the right hand');
	await open();
	check((await meterSide()) === 'left', 'the meter sits left of the timeline, below the picture');
	const box = await page.locator('[role="group"][aria-label="Sound level"]').boundingBox();
	check(box && box.width <= 32, `and is narrow (${box?.width} px)`);

	// ---------- played: the bars move with the tone
	/** The bars' highest reading while the timeline plays from the start, dBFS; and the meter's own word for itself. */
	const playAndRead = async () => {
		await page.evaluate(() => (window.__frames = 0));
		await play.click();
		const seen = await page.evaluate(
			(ms) =>
				new Promise((resolve) => {
					const most = { left: -Infinity, right: -Infinity, states: new Set(), trace: [] };
					const from = performance.now();
					const until = from + ms;
					const read = () => {
						for (const side of ['left', 'right']) {
							const v = Number(document.querySelector(`[data-meter-bar="${side}"]`)?.dataset.db ?? '-inf');
							if (Number.isFinite(v)) most[side] = Math.max(most[side], v);
							if (side === 'left' && most.trace.length < 40) most.trace.push(`${Math.round(performance.now() - from)}:${v}`);
						}
						most.states.add(document.querySelector('[data-meter]')?.dataset.meter);
						if (performance.now() < until) requestAnimationFrame(read);
						else resolve({ left: most.left, right: most.right, states: [...most.states], trace: most.trace.join(' ') });
					};
					read();
				}),
			Math.round(length * 1000 * 0.8)
		);
		await play.waitFor({ timeout: 15000 });
		return { ...seen, frames: await page.evaluate(() => window.__frames) };
	};
	const loud = await playAndRead();
	console.log(`    at 0 dB: left ${loud.left} right ${loud.right} dBFS, meter ${loud.states.join('/')}, ${loud.frames} frames`);
	check(loud.states.includes('on'), `the meter reads the page's mix (${loud.states.join('/')})`);
	check(loud.left > -40 && loud.left < 0, `the left bar moves with the tone (${loud.left} dBFS)`);
	check(Math.abs(loud.left - loud.right) < 1, 'and the right alike: the tone is the same on both');
	if (engine !== 'firefox') check(loud.frames >= 20, `the film plays to the end through the mix (${loud.frames} frames)`);
	const held = await page.locator('[data-meter] span').last().textContent();
	check(/^[−+]?\d+$/.test(held?.trim() ?? ''), `the held peak is shown in dB (${held})`);

	// ---------- the clip cut in two at 1 s, the second half chosen: its own Level slider
	const clip = page.locator(`[role="button"][aria-label*="${filmName}"]`);
	await clip.first().click();
	// The playhead was left at the end: back to the start, then on a second.
	for (let i = 0; i < 6; i++) await page.keyboard.press('Shift+ArrowLeft');
	await page.keyboard.press('Shift+ArrowRight');
	await page.getByRole('button', { name: 'Cut the clip at the playhead' }).click();
	const timelineNow = async () => (await (await fetch(`${base}/api/video/timelines/${made.id}`)).json()).timeline;
	/** The timeline as kept, once `ok` says it is as wanted (saves go a moment after each change). */
	const keptAs = async (ok) => {
		for (let i = 0; i < 40; i++) {
			const t = await timelineNow();
			if (ok(t)) return t;
			await wait(150);
		}
		return null;
	};
	const halves = await keptAs((t) => t.items.length === 2);
	check(!!halves, 'cut in two at 1 s, kept');
	const cutAt = halves.items[0].out_s - halves.items[0].in_s;
	await clip.nth(1).click();
	const slider = page.locator('#timeline-level');
	await slider.waitFor({ timeout: 5000 });
	check((await slider.getAttribute('aria-valuetext')) === '0 dB', 'the second half chosen, its Level slider shows 0 dB');
	const placed = await page.evaluate(() => {
		const box = (sel) => document.querySelector(sel)?.getBoundingClientRect();
		const m = box('[role="group"][aria-label="Sound level"]');
		const l = box('#timeline-level');
		const t = box('[data-testid="video.timeline"]');
		return !!m && !!l && !!t && m.right <= l.left + 1 && l.right <= t.left + 1 && l.height > l.width;
	});
	check(placed && (await slider.getAttribute('aria-orientation')) === 'vertical', 'upright, between the meter and the timeline');
	await slider.focus();
	for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowLeft');
	check((await slider.getAttribute('aria-valuetext')) === '−20 dB', 'moved down by 20 dB with the keys');
	/** The halves' own levels as kept: [first, second], dB (Off: null). */
	const levels = (t) => t.items.map((i) => (i.muted ? null : (i.gain_db ?? 0)));
	const same = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);
	const keptLevels = async (want) => !!(await keptAs((t) => same(levels(t), want)));
	check(await keptLevels([0, -20]), 'the timeline keeps −20 dB on the second half alone (gain_db)');
	check((await editOf()).volumeDb === 0, "the clip's own level is untouched");

	/** The highest reading on each half while the timeline plays from the start, dBFS, by the playhead's time. */
	const playHalves = async () => {
		await play.click();
		const seen = await page.evaluate(
			({ ms, at }) =>
				new Promise((resolve) => {
					const most = [-Infinity, -Infinity];
					const until = performance.now() + ms;
					const read = () => {
						const said = document.querySelector('[role="timer"]')?.textContent ?? '';
						const m = /^(\d+):(\d+(?:\.\d+)?)/.exec(said.trim());
						const t = m ? Number(m[1]) * 60 + Number(m[2]) : NaN;
						const v = Number(document.querySelector('[data-meter-bar="left"]')?.dataset.db ?? '-inf');
						// Away from the cut: the bar falls from the first half's level at 20 dB a second, so the second
						// half is read once that has fallen past it.
						const half = t > 0.15 && t < at - 0.15 ? 0 : t > at + 1.2 && t < at + 10 ? 1 : -1;
						if (half >= 0 && Number.isFinite(v)) most[half] = Math.max(most[half], v);
						if (performance.now() < until) requestAnimationFrame(read);
						else resolve(most);
					};
					read();
				}),
			{ ms: Math.round(length * 1000 * 0.95), at: cutAt }
		);
		await play.waitFor({ timeout: 15000 });
		return seen;
	};
	// From the start: the playhead was left at the cut. The first half is chosen near its start: the second half's
	// start bracket, drawn outside it, covers the first half's middle on a narrow timeline.
	await clip.first().click({ position: { x: 4, y: 12 } });
	for (let i = 0; i < 2; i++) await page.keyboard.press('Shift+ArrowLeft');
	const [first, second] = await playHalves();
	console.log(`    played: first half ${first} dBFS, second half (−20 dB) ${second} dBFS`);
	check(Math.abs(first - loud.left) < 3, `the first half is heard as before (${(first - loud.left).toFixed(1)} dB)`);
	const drop = first - second;
	check(drop > 15 && drop < 25, `the second half is heard about 20 dB lower (${drop.toFixed(1)} dB)`);
	await page.getByRole('button', { name: 'Undo' }).click();
	check(await keptLevels([0, -15]), 'Undo steps it back to −15 dB, kept in the timeline');
	await page.getByRole('button', { name: 'Redo' }).click();
	check(await keptLevels([0, -20]), 'Redo to −20 dB again');
	await clip.nth(1).click();
	await slider.dblclick();
	check(await keptLevels([0, 0]), 'a double-click brings 0 dB back');
	await page.keyboard.press('End');
	check((await slider.getAttribute('aria-valuetext')) === '+12 dB', 'and it goes up to +12 dB');
	await page.keyboard.press('Home');
	check((await slider.getAttribute('aria-valuetext')) === 'Off', 'and down to Off');
	check(await keptLevels([0, null]), 'Off mutes the second half alone');
	await slider.dblclick();
	check(await keptLevels([0, 0]), 'and a double-click brings it back at 0 dB');

	// ---------- the clip's own level noted beside the piece's
	check((await keepEdit({ volumeDb: -6, muted: false })).ok, "the clip's own level set to −6 dB (its page's)");
	await open();
	await clip.nth(1).click();
	await slider.waitFor({ timeout: 5000 });
	const note = await slider.getAttribute('aria-label');
	check(/File −6 dB/.test(note ?? ''), `the slider's name notes the clip's own level (${note?.trim()})`);
	check((await slider.getAttribute('aria-valuetext')) === '0 dB', 'and shows the piece’s own, 0 dB');
	writeFileSync(join(out, `video-audio-${engine}.json`), JSON.stringify({ loud, first, second }, null, 1));
	check(failures.length === 0, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
} finally {
	await browser.close();
	await hand(settings.handedness ?? 'right');
}

// ---------- the export: the second half 20 dB lower than the first
const t = await (await fetch(`${base}/api/video/timelines/${made.id}`)).json();
const [a, b] = t.timeline.items;
const halved = { ...t.timeline, items: [{ ...a }, { ...b, gain_db: -20 }] };
delete halved.items[0].gain_db;
delete halved.items[0].muted;
delete halved.items[1].muted;
const put = await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: json, body: JSON.stringify(halved) });
check(put.ok, `the second half kept at −20 dB of its own, the clip at −6 dB (${put.status})`);
const started = await fetch(`${base}/api/video/timelines/${made.id}/export`, { method: 'POST' });
check(started.status === 202, 'its export is asked for');
const { jobId } = await started.json();
let last;
for (let i = 0; i < 600; i++) {
	({ last } = await (await fetch(`${base}/api/exports/${jobId}`)).json());
	if (last?.kind === 'done' || last?.kind === 'failed') break;
	await wait(500);
}
check(last?.kind === 'done', `it exports (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ''})`);
const file = join(out, 'video-audio-halves.mp4');
writeFileSync(file, Buffer.from(await (await fetch(`${base}${last.data.download}`)).arrayBuffer()));
const firstLength = a.out_s - a.in_s;
/** The export's mean level from `from` for `seconds`, dB (ffmpeg says its measure on stderr). */
const meanOf = (from, seconds) => {
	const said = spawnSync('ffmpeg', ['-hide_banner', '-nostats', '-ss', String(from), '-t', String(seconds), '-i', file, '-af', 'volumedetect', '-f', 'null', '-'], { encoding: 'utf8' }).stderr;
	return Number(/mean_volume: (-?[\d.]+) dB/.exec(said)?.[1]);
};
const firstMean = meanOf(0.1, firstLength - 0.2);
const secondMean = meanOf(firstLength + 0.1, length - firstLength - 0.3);
console.log(`    export: first half ${firstMean} dB mean, second half ${secondMean} dB`);
check(Math.abs(firstMean - secondMean - 20) < 1.5, `the export's second half is 20 dB lower (${(firstMean - secondMean).toFixed(1)} dB)`);
await keepEdit({ volumeDb: 0, muted: false });
await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
console.log('video-audio: all ok');
