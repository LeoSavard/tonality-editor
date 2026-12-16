// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Timelines (module `video-editor`, docs/VIDEO.md, "Timelines"): a timeline of two films made, refused where a cut
// leaves its clip, its storyline reordered on its page, trimmed from one version by two devices at once (different
// clips put together, the same cut a clash), exported at its frame and rate and fetched by ranges; then the
// phone exports the same project with its own edits (a steadied one refused without `video-steady`), and the timeline
// is deleted.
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

// ---------- the page: the storyline shown, its order changed and kept
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
	const failures = [];
	page.on('pageerror', (e) => failures.push(e.message));
	await page.goto(`${base}/videos`, { waitUntil: 'networkidle' });
	check(await page.getByRole('heading', { name: 'Timelines' }).isVisible(), 'Videos shows Timelines');
	await page.locator(`a[href="/videos/timelines/${t.id}"]`).click();
	await page.getByRole('heading', { name: 'Storyline' }).waitFor({ timeout: 30000 });
	const items = page.locator('ol > li');
	check((await items.count()) === 2, 'its page lists the two clips');
	await page.getByRole('button', { name: 'Later' }).click();
	let order = [];
	for (let i = 0; i < 20; i++) {
		await wait(250);
		order = (await (await fetch(`${base}/api/video/timelines/${t.id}`)).json()).timeline.items.map((it) => it.key);
		if (order[0] === second.key) break;
	}
	check(order[0] === second.key && order[1] === first.key, 'Later moves the first clip after the second, and it is kept');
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
} finally {
	await device('/api/device/self', { method: 'DELETE' });
}

const gone = await fetch(`${base}/api/video/timelines/${t.id}`, { method: 'DELETE' });
check(gone.status === 204 && (await fetch(`${base}/api/video/timelines/${t.id}`)).status === 404, 'the timeline is deleted');
console.log(`${steps.length} checks passed`);
