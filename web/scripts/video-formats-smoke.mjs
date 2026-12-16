// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Video formats (module `video-formats`, docs/VIDEO.md, "Formats"): films in HEVC, encoded on the GPU. A clip's page
// offers the choice and renders into a QuickTime movie tagged `hvc1`; a take develops into `developed-half.mov`;
// with `video-editor`, a timeline exports into HEVC; a paired phone reads `codecs` in its capabilities and has a
// clip rendered in HEVC. A codec that isn't one is refused. Where the GPU has no HEVC encoder, HEVC is refused
// everywhere (409), never made AV1 instead, and the page offers no choice.
//
//   node web/scripts/video-formats-smoke.mjs <base-url> <clip name> <day> <take>
//
// Against `./dev/serve` with `video-formats` and `devices` (and `video-editor` for the timeline), the films and the
// synthesized take of dev/release-check's `video` profile (`take-hlg`, day 2026-12-14, `take-02`).
import { chromium } from 'playwright';
import { scanned } from './video-library.mjs';

const [base, wanted, day, take] = process.argv.slice(2);
if (!take) throw new Error('usage: video-formats-smoke.mjs <base-url> <clip name> <day> <take>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const proxied = { 'x-forwarded-proto': 'https' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** A job of the web routes followed to its end. */
async function finished(jobId, tries = 600) {
	let last;
	for (let i = 0; i < tries; i++) {
		({ last } = await (await fetch(`${base}/api/exports/${jobId}`)).json());
		if (last?.kind === 'done' || last?.kind === 'failed') break;
		await wait(500);
	}
	return last;
}

/** The start of a film: a QuickTime movie (`ftypqt`) whose video track is HEVC tagged `hvc1` (its `moov` is first). */
async function isHevcMov(url, init = {}) {
	const r = await fetch(url, { ...init, headers: { ...init.headers, range: 'bytes=0-262143' } });
	const b = Buffer.from(await r.arrayBuffer());
	return r.status === 206 && b.subarray(4, 10).toString() === 'ftypqt' && b.includes(Buffer.from('hvc1'));
}

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-formats'), 'the server reports the module');
const hevc = caps.video?.hevc ?? null;
console.log(`    the GPU's HEVC encoder: ${hevc ?? 'none'}`);

await scanned(base, 1);
const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
const clip = clips.find((c) => c.name.startsWith(wanted));
check(clip, `the clip is listed (${clip?.name})`);
const render = (body) => fetch(`${base}/api/video/clips/${clip.key}/render`, { method: 'POST', headers: json, body: JSON.stringify(body) });
check((await render({ codec: 'h266' })).status === 400, 'a codec that isn’t one is refused');

if (!hevc) {
	check((await render({ codec: 'hevc' })).status === 409, 'without a GPU encoder, an HEVC render is refused');
	const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
	try {
		const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
		await page.goto(`${base}/videos/${clip.key}`, { waitUntil: 'networkidle' });
		await page.getByRole('heading', { name: 'Render' }).waitFor({ timeout: 30000 });
		check((await page.getByRole('radiogroup', { name: 'Encoded as' }).count()) === 0, 'and the clip page offers no choice');
	} finally {
		await browser.close();
	}
	console.log(`${steps.length} checks passed (no HEVC encoder here)`);
	process.exit(0);
}

// ---------- the clip page: the choice, and a render in HEVC
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	await page.goto(`${base}/videos/${clip.key}`, { waitUntil: 'networkidle' });
	const choice = page.getByRole('radiogroup', { name: 'Encoded as' });
	await choice.waitFor({ timeout: 30000 });
	check(await choice.isVisible(), 'the clip page offers AV1 or HEVC');
	await choice.getByRole('radio', { name: 'HEVC' }).click();
	check((await choice.getByRole('radio', { name: 'HEVC' }).getAttribute('aria-checked')) === 'true', 'HEVC is chosen');
	check(await page.getByText('HLG, HEVC 10-bit').isVisible(), 'and the render says so');
	const asked = page.waitForResponse((r) => r.url().endsWith(`/api/video/clips/${clip.key}/render`));
	await page.getByRole('button', { name: 'Render', exact: true }).click();
	const started = await (await asked).json();
	check(started.file.endsWith('-edit.mov'), `the render is a QuickTime movie (${started.file})`);
	const done = await finished(started.jobId);
	check(done?.kind === 'done', `it renders (${done?.kind}${done?.data?.message ? `: ${done.data.message}` : ''})`);
	check(await isHevcMov(`${base}${done.data.download}`), 'its film is HEVC, tagged hvc1');
	await page.reload({ waitUntil: 'networkidle' });
	await choice.waitFor({ timeout: 30000 });
	check((await choice.getByRole('radio', { name: 'HEVC' }).getAttribute('aria-checked')) === 'true', 'the choice is remembered on this device');
	await choice.getByRole('radio', { name: 'AV1' }).click();
	check(failures.length === 0, `no page errors${failures.length ? `: ${failures.join('; ')}` : ''}`);
} finally {
	await browser.close();
}

// ---------- a take developed into HEVC
const { takes } = await (await fetch(`${base}/api/video/takes`)).json();
const found = (takes ?? []).find((t) => t.path.endsWith(`${day}/${take}`));
check(found, `the take is listed (${found?.path})`);
const dev = await fetch(`${base}/api/video/takes/develop`, { method: 'POST', headers: json, body: JSON.stringify({ path: found.path, size: 'half', force: true, codec: 'hevc' }) });
check(dev.status === 202, 'a half-size develop into HEVC is asked for');
const developed = await finished((await dev.json()).jobId);
check(developed?.kind === 'done' && developed.data.file === 'developed-half.mov', `it develops into ${developed?.data?.file ?? developed?.data?.message}`);
const film = (await (await fetch(`${base}/api/video/clips/${developed.data.key}`)).json()).clip;
check(film.codec === 'hevc' && film.colour === 'hlg' && film.bits === 10, `a clip: ${film.codec}, ${film.colour}, ${film.bits} bits`);

// ---------- a timeline exported into HEVC (module `video-editor`)
if (caps.modules.includes('video-editor')) {
	const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Formats smoke' }) })).json();
	const t = { ...made, width: 640, height: 360, fps_num: 30, items: [{ key: clip.key, in_s: 0, out_s: 1 }] };
	check((await fetch(`${base}/api/video/timelines/${t.id}`, { method: 'PUT', headers: json, body: JSON.stringify(t) })).ok, 'a timeline of the clip is kept');
	const exp = await fetch(`${base}/api/video/timelines/${t.id}/export`, { method: 'POST', headers: json, body: JSON.stringify({ codec: 'hevc' }) });
	const { jobId, file } = await exp.json();
	check(exp.status === 202 && file === 'Formats smoke.mov', `its export into HEVC is asked for (${file})`);
	const out = await finished(jobId);
	check(out?.kind === 'done', `it exports (${out?.kind}${out?.data?.message ? `: ${out.data.message}` : ''})`);
	check(await isHevcMov(`${base}${out.data.download}`), 'its film is HEVC, tagged hvc1');
	await fetch(`${base}/api/video/timelines/${t.id}`, { method: 'DELETE' });
}

// ---------- the phone's
let token = '';
const device = (path, init = {}) =>
	fetch(`${base}${path}`, { ...init, headers: { ...proxied, ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers } });
const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: 'POST' })).json();
const paired = await device('/api/device/pair', { method: 'POST', headers: json, body: JSON.stringify({ code, name: 'Formats smoke phone' }) });
check(paired.ok, 'a phone pairs');
token = (await paired.json()).token;
try {
	const phone = await (await device('/api/device/capabilities')).json();
	check(phone.video?.formats === true && phone.video.codecs?.includes('hevc'), `its capabilities offer the formats (${phone.video?.codecs})`);
	const asked = await device('/api/device/video/clips/render', { method: 'POST', headers: json, body: JSON.stringify({ key: clip.key, edit: { inS: 0, outS: 1 }, codec: 'hevc' }) });
	check(asked.status === 202, 'the phone asks for a render in HEVC');
	const { jobId } = await asked.json();
	let state;
	for (let i = 0; i < 600; i++) {
		state = await (await device(`/api/device/video/jobs/${jobId}`)).json();
		if (state.state === 'done' || state.state === 'failed') break;
		await wait(500);
	}
	check(state.state === 'done' && state.file.endsWith('.mov'), `it renders (${state.state}: ${state.file ?? state.error})`);
	check(await isHevcMov(`${base}/api/device/video/jobs/${jobId}/file`, { headers: { ...proxied, authorization: `Bearer ${token}` } }), 'its film is HEVC, fetched by ranges');
} finally {
	await device('/api/device/self', { method: 'DELETE' });
}
console.log(`${steps.length} checks passed`);
