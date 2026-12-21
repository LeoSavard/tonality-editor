// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The timeline's sound on its page (module `video-editor`; the owner, 2026-12-21): the level meter and a clip's Level
// slider. A timeline of one film with a tone on it. The meter sits beside the picture on the side away from the
// controls' hand (Settings, Handedness), and moves with the setting. Played, its bars move with the tone (read from
// the page's mix: `cut/mixer.ts`), its left and right alike, and the film plays to the end. The clip chosen, its
// Level slider shows; moved down by 20 dB with the keys it is heard 20 dB lower at once, the clip's own edit keeps it
// (`volumeDb`, as its page and the phone set it), Undo and Redo step it back and on, a double-click brings 0 dB back.
// Exported at 0 dB and at −20 dB, the export's sound is 20 dB lower too.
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
const length = Math.min(film.duration - 0.2, 3);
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
	/** Where the meter is against the picture: 'left' or 'right' of it. */
	const meterSide = () =>
		page.evaluate(() => {
			const m = document.querySelector('[role="group"][aria-label="Sound level"]')?.getBoundingClientRect();
			const v = document.querySelector('[data-viewer="picture"]')?.getBoundingClientRect();
			return m && v ? (m.right <= v.left + 1 ? 'left' : m.left >= v.right - 1 ? 'right' : 'over') : 'none';
		});

	// ---------- the meter's side: away from the controls' hand
	check((await hand('left')).ok, 'the controls set for the left hand');
	await open();
	check((await meterSide()) === 'right', 'the meter sits right of the picture');
	check((await hand('right')).ok, 'and for the right hand');
	await open();
	check((await meterSide()) === 'left', 'the meter sits left of the picture');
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

	// ---------- the clip chosen: its Level slider
	await page.locator(`[role="button"][aria-label*="${filmName}"]`).first().click();
	const slider = page.locator('#timeline-level');
	await slider.waitFor({ timeout: 5000 });
	check((await slider.getAttribute('aria-valuetext')) === '0 dB', 'the clip chosen, its Level slider shows 0 dB');
	await slider.focus();
	for (let i = 0; i < 4; i++) await page.keyboard.press('Shift+ArrowLeft');
	check((await slider.getAttribute('aria-valuetext')) === '−20 dB', 'moved down by 20 dB with the keys');
	const kept = async (db) => {
		for (let i = 0; i < 40; i++) {
			const e = await editOf();
			if (Math.abs(e.volumeDb - db) < 0.01 && !e.muted) return true;
			await wait(150);
		}
		return false;
	};
	check(await kept(-20), "the clip's own edit keeps it: volumeDb −20");
	const quiet = await playAndRead();
	console.log(`    at −20 dB: left ${quiet.left} right ${quiet.right} dBFS`);
	const drop = loud.left - quiet.left;
	if (drop <= 15 || drop >= 25) console.log(`    the bar as it played: ${quiet.trace}`);
	check(drop > 15 && drop < 25, `played, it is heard about 20 dB lower (${drop.toFixed(1)} dB)`);
	await page.getByRole('button', { name: 'Undo' }).click();
	check(await kept(-15), 'Undo steps it back to −15 dB, kept');
	await page.getByRole('button', { name: 'Redo' }).click();
	check(await kept(-20), 'Redo to −20 dB again');
	await page.locator(`[role="button"][aria-label*="${filmName}"]`).first().click();
	await slider.dblclick();
	check(await kept(0), 'a double-click brings 0 dB back');
	await page.keyboard.press('End');
	check((await slider.getAttribute('aria-valuetext')) === '+12 dB', 'and it goes up to +12 dB');
	await page.keyboard.press('Home');
	check((await slider.getAttribute('aria-valuetext')) === 'Off', 'and down to Off');
	for (let i = 0; i < 40 && !(await editOf()).muted; i++) await wait(150);
	check((await editOf()).muted, 'Off mutes the clip');
	await slider.dblclick();
	check(await kept(0), 'and a double-click brings it back at 0 dB');
	check(failures.length === 0, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
	writeFileSync(join(out, `video-audio-${engine}.json`), JSON.stringify({ loud, quiet }, null, 1));
} finally {
	await browser.close();
	await hand(settings.handedness ?? 'right');
}

// ---------- the export: 20 dB lower too
async function exported(label) {
	const started = await fetch(`${base}/api/video/timelines/${made.id}/export`, { method: 'POST' });
	check(started.status === 202, `the export at ${label} is asked for`);
	const { jobId } = await started.json();
	let last;
	for (let i = 0; i < 600; i++) {
		({ last } = await (await fetch(`${base}/api/exports/${jobId}`)).json());
		if (last?.kind === 'done' || last?.kind === 'failed') break;
		await wait(500);
	}
	check(last?.kind === 'done', `it exports (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ''})`);
	const file = join(out, `video-audio-${label.replace(/\W/g, '')}.mp4`);
	writeFileSync(file, Buffer.from(await (await fetch(`${base}${last.data.download}`)).arrayBuffer()));
	// (ffmpeg says its measure on stderr.)
	const said = spawnSync('ffmpeg', ['-hide_banner', '-nostats', '-i', file, '-af', 'volumedetect', '-f', 'null', '-'], { encoding: 'utf8' }).stderr;
	return Number(/mean_volume: (-?[\d.]+) dB/.exec(said)?.[1]);
}
const atZero = await exported('0 dB');
check((await keepEdit({ volumeDb: -20, muted: false })).ok, 'the level set to −20 dB');
const atMinus = await exported('−20 dB');
console.log(`    export: ${atZero} dB mean at 0 dB, ${atMinus} dB at −20 dB`);
check(Math.abs(atZero - atMinus - 20) < 1.5, `the export's sound is 20 dB lower too (${(atZero - atMinus).toFixed(1)} dB)`);
await keepEdit({ volumeDb: 0, muted: false });
await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
console.log('video-audio: all ok');
