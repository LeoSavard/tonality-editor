// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Steadying (module `video-steady`, docs/VIDEO.md, "Steadying"): a shaken film steadied from its page (Steady, measured
// by the picture), kept in its edit, fitted again to a tighter enlargement without reading the film, rendered steadied
// and fetched by ranges; then a phone sends a take its motion
// files, as the camera writes them, has the take's film steadied by that motion, renders through it, and the
// steadying is taken off again.
//
//   node web/scripts/video-steady-smoke.mjs <base-url> <shaken film> <day> <take>
//
// Run inside the dev container with --network host, against `./dev/serve` with `video-steady` and `devices` built in,
// the shaken film in `[video] folders`, and a take filed in `[devices] videos` holding `developed.mov`, 1280 × 720 and
// four seconds at 30 fps (dev/release-check's `video` profile: shaken.mp4, day 2026-12-14, take `take-01`).
import { createHash } from 'node:crypto';
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, shakenName, day, take] = process.argv.slice(2);
if (!take) throw new Error('usage: video-steady-smoke.mjs <base-url> <shaken film> <day> <take>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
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
const exportLast = (id) => until(async () => (await (await fetch(`${base}/api/exports/${id}`)).json()).last, (l) => l?.kind === 'done' || l?.kind === 'failed');

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-steady'), 'the server reports the module');
await scanned(base, 1);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const shaken = clips.find((c) => c.name === shakenName);
check(shaken, `the shaken film is a clip (${shakenName})`);
const clipNow = async () => (await (await fetch(`${base}/api/video/clips/${shaken.key}`)).json()).edit;
// From as it was shot.
await fetch(`${base}/api/video/clips/${shaken.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ steady: null }) });

// ---------- its page: Steady, measured on the server, kept in the edit
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	await page.goto(`${base}/videos/${shaken.key}`, { waitUntil: 'networkidle' });
	await page.getByRole('heading', { name: 'Steadying' }).waitFor({ timeout: 30000 });
	check(await page.getByText('As it was shot.').isVisible(), 'its page has Steadying, as it was shot');
	check(await page.getByText('Most enlargement').isVisible(), 'and its slider, the most the picture may be enlarged');
	// Moved before anything is steadied, it is kept with the clip's settings and survives a reload (it reset to 10 %:
	// it was kept only in a steadying, and there was none yet).
	const slider = page.getByRole('slider', { name: 'Most enlargement' });
	const step = async (key, times) => {
		await slider.focus();
		for (let i = 0; i < times; i++) await slider.press(key);
	};
	await step('ArrowLeft', 3);
	const savedBudget = await until(clipNow, (e) => Math.abs((e.steadyBudget ?? 0) - 0.07) < 1e-6, 40);
	check(Math.abs((savedBudget.steadyBudget ?? 0) - 0.07) < 1e-6, `Most enlargement at 7 % is kept in the clip's edit, not steadied yet (${savedBudget.steadyBudget})`);
	await page.reload({ waitUntil: 'networkidle' });
	await page.getByRole('heading', { name: 'Steadying' }).waitFor({ timeout: 30000 });
	check((await slider.getAttribute('aria-valuenow')) === '7', `and the page opens with it at 7 % (${await slider.getAttribute('aria-valuenow')})`);
	await step('ArrowRight', 3);
	await until(clipNow, (e) => Math.abs((e.steadyBudget ?? 0) - 0.1) < 1e-6, 40);
	check((await slider.getAttribute('aria-valuenow')) === '10', 'back at 10 %');
	await page.getByRole('button', { name: 'Steady', exact: true }).click();
	await page.getByText('Steadied by the picture').waitFor({ timeout: 300000 });
	check(true, 'Steady measures the shake, and the page says it is steadied by the picture');
	check(failures.length === 0, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
} finally {
	await browser.close();
}
const kept = (await clipNow()).steady;
check(kept && !kept.homographies && kept.dx.length === kept.times.length && kept.times.length >= 60, `the steadying is kept in the edit (${kept?.times.length} frames)`);
check(kept.zoom > 1.02 && kept.zoom <= 1.2, `the picture enlarged just enough (${((kept.zoom - 1) * 100).toFixed(1)} %)`);
const swing = Math.max(...kept.dx) - Math.min(...kept.dx);
check(swing > 0.02, `the shifts follow the shake (${(swing * 100).toFixed(1)} % of the width end to end)`);
check(Math.abs(kept.budget - 0.1) < 1e-6 && kept.moved?.length === 2 * kept.times.length, 'fitted to the slider’s 10 %, what was measured kept');

// The slider let go at 4 %: fitted again from what was measured, the film not read again.
const t0 = Date.now();
const refitted = await fetch(`${base}/api/video/clips/${shaken.key}/steady`, { method: 'POST', headers: json, body: JSON.stringify({ budget: 0.04, refit: true }) });
check(refitted.status === 202, 'a tighter enlargement is asked for');
const fitted = await exportLast((await refitted.json()).jobId);
const tight = (await clipNow()).steady;
check(fitted?.kind === 'done' && Math.abs(tight.budget - 0.04) < 1e-6 && tight.zoom <= 1.04 + 1e-6 && tight.zoom < kept.zoom, `fitted within it, the picture enlarged ${((tight.zoom - 1) * 100).toFixed(1)} % (was ${((kept.zoom - 1) * 100).toFixed(1)} %), in ${Date.now() - t0} ms`);
check(tight.moved?.length === kept.moved.length && tight.times.length === kept.times.length, 'from the same measurement');

const poster = await fetch(`${base}/api/video/clips/${shaken.key}/poster?at=1`);
check(poster.ok && poster.headers.get('content-type') === 'image/jpeg', 'its poster is drawn steadied');

const rendered = await fetch(`${base}/api/video/clips/${shaken.key}/render`, { method: 'POST' });
check(rendered.status === 202, 'a render is asked for');
const done = await exportLast((await rendered.json()).jobId);
check(done?.kind === 'done', `it renders steadied (${done?.kind}${done?.data?.message ? `: ${done.data.message}` : ''})`);
check(done.data.width === shaken.width && done.data.height === shaken.height, `at the film's size, ${done.data.width} × ${done.data.height}`);
const head = await fetch(`${base}${done.data.download}`, { headers: { range: 'bytes=0-15' } });
check(head.status === 206 && Buffer.from(await head.arrayBuffer()).subarray(4, 8).toString() === 'ftyp', 'the film is served by ranges');

const off = await fetch(`${base}/api/video/clips/${shaken.key}/edit`, { method: 'PUT', headers: json, body: JSON.stringify({ ...(await clipNow()), steady: null }) });
check(off.ok && (await clipNow()).steady === null, 'As it was shot takes it off');

// ---------- the phone's: a take's motion sent, the take's film steadied by it
const proxied = { 'x-forwarded-proto': 'https' };
let token = '';
const device = (path, init = {}) => fetch(`${base}${path}`, { ...init, headers: { ...proxied, ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers } });
const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: 'POST' })).json();
const paired = await device('/api/device/pair', { method: 'POST', headers: json, body: JSON.stringify({ code, name: 'Steady smoke phone' }) });
check(paired.ok, 'a phone pairs');
token = (await paired.json()).token;
try {
	const dcaps = await (await device('/api/device/capabilities')).json();
	check(dcaps.video?.steady === true, 'its capabilities offer steadying');

	// The camera's files: Core Motion's attitude a hundred times a second (a pan about the phone's x axis, 4° a
	// second, with a 0.3° shake at 7 Hz about its y axis), each frame's times and intrinsics, and the sensor's size.
	const mul = (a, b) => [0, 1, 2].flatMap((i) => [0, 1, 2].map((j) => a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j]));
	const rot = (axis, t) => {
		const [c, s] = [Math.cos(t), Math.sin(t)];
		return axis === 'x' ? [1, 0, 0, 0, c, -s, 0, s, c] : [c, 0, s, 0, 1, 0, -s, 0, c];
	};
	const quat = (m) => {
		const w = Math.sqrt(Math.max(0, 1 + m[0] + m[4] + m[8])) / 2;
		return [w, (m[7] - m[5]) / (4 * w), (m[2] - m[6]) / (4 * w), (m[3] - m[1]) / (4 * w)];
	};
	let motion = '# Capture Motion.swift\nt,qw,qx,qy,qz,roll,pitch,yaw\n';
	for (let k = 0; k <= 420; k++) {
		const t = k / 100;
		const q = quat(mul(rot('x', ((4 * t) / 180) * Math.PI), rot('y', ((0.3 * Math.sin(2 * Math.PI * 7 * t)) / 180) * Math.PI)));
		motion += `${(5000 + t).toFixed(4)},${q.join(',')},0,0,0\n`;
	}
	let frames = 'n,t,movie,status,exposure_ms,agc,lux,lens,fx,fy,cx,cy,apple\n';
	for (let n = 0; n < 120; n++) frames += `${n},${(5000 + n / 30).toFixed(5)},${(n / 30).toFixed(5)},ok,8,1,100,wide,1000,1000,640,360,1\n`;
	const stats = JSON.stringify({ captureSize: [1280, 720], frames: 120 });
	for (const [name, text] of [['motion.csv', motion], ['frames.csv', frames], ['stats.json', stats]]) {
		const body = Buffer.from(text);
		const sha256 = createHash('sha256').update(body).digest('hex');
		const started = await device('/api/device/footage/uploads', { method: 'POST', headers: json, body: JSON.stringify({ take, name, size: body.length, sha256, day }) });
		const { id } = await started.json();
		if (started.status === 200) continue; // filed by an earlier run
		const sent = await device(`/api/device/footage/uploads/${id}`, { method: 'PATCH', headers: { 'upload-offset': '0', 'content-type': 'application/offset+octet-stream' }, body });
		check(started.status === 201 && sent.ok, `the take's ${name} is sent as the phone sends footage`);
	}

	const asked = await device('/api/device/video/clips/steady', { method: 'POST', headers: json, body: JSON.stringify({ day, take, file: 'developed.mov' }) });
	check(asked.status === 202, 'the take’s film is steadied for the phone');
	const { jobId } = await asked.json();
	const state = await until(async () => (await device(`/api/device/video/jobs/${jobId}`)).json(), (s) => s.state === 'done' || s.state === 'failed');
	check(state.state === 'done', `the job is polled to its end (${state.state}${state.error ? `: ${state.error}` : ''})`);
	const s = state.steady;
	check(s?.homographies?.length === 120 * 9 && s.size?.[0] === 1280 && s.size?.[1] === 720, 'by the phone’s motion: a homography for each of its 120 frames, in the film’s pixels');
	check(s.zoom > 1 && s.zoom <= 1.2, `the picture enlarged by ${((s.zoom - 1) * 100).toFixed(1)} %`);

	const render = await device('/api/device/video/clips/render', { method: 'POST', headers: json, body: JSON.stringify({ day, take, file: 'developed.mov', edit: { inS: 1, outS: 2, steady: s } }) });
	check(render.status === 202, 'a render through the phone’s edit, steadied, is taken');
	const { jobId: renderJob } = await render.json();
	const r = await until(async () => (await device(`/api/device/video/jobs/${renderJob}`)).json(), (v) => v.state === 'done' || v.state === 'failed');
	check(r.state === 'done' && r.width === 1280, `and it renders (${r.state}${r.error ? `: ${r.error}` : ''})`);
} finally {
	await device('/api/device/self', { method: 'DELETE' });
}
console.log(`${steps.length} checks passed`);
