// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A shared timeline's clip that waits on a develop (modules `video-editor` and `devices`, docs/VIDEO.md, "Timelines"):
// the phone's timeline names its own film of a take it has sent here (the item's `from.take`) but not the film. `GET`
// names it as pending, and a clip of nowhere here as missing; the export refuses the missing one by name; without it
// the export is one job, which develops the take here (its stages `develop`, then the export's) and exports with the
// server's film in its place, the timeline kept as the phone saved it. Then the phone exports it again by id (the film
// developed now taken), and sent whole, and a cut further than the film developed here fails the job, saying so.
//
//   node web/scripts/video-pending-smoke.mjs <base-url> <day> <take>
//
// Against `./dev/serve` with `video-editor` and `devices` built in and a take with its packed mosaic filed in
// `[devices] videos` (dev/release-check's `video` profile synthesizes one: day 2026-12-14, take `take-02`, 24 frames
// at 30 a second). Run before `video-develop-smoke.mjs`, so that the take has no half-size film yet.
const [base, day, take] = process.argv.slice(2);
if (!take) throw new Error('usage: video-pending-smoke.mjs <base-url> <day> <take>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const json = { 'content-type': 'application/json' };
const proxied = { 'x-forwarded-proto': 'https' };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const hex = (n) => Array.from({ length: n }, () => Math.floor(Math.random() * 16).toString(16)).join('');

/** A job's events, read from its stream to its end: each `{ kind, data }`. */
const events = async (jobId) => {
	const text = await (await fetch(`${base}/api/exports/${jobId}/events`)).text();
	return text
		.split('\n\n')
		.map((block) => {
			const kind = block.match(/^event: ?(.*)$/m)?.[1];
			const data = block.match(/^data: ?(.*)$/m)?.[1];
			return kind && data ? { kind, data: JSON.parse(data) } : null;
		})
		.filter(Boolean);
};

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.modules?.includes('video-editor') && caps.modules?.includes('devices'), 'the server reports video-editor and devices');
const { takes } = await (await fetch(`${base}/api/video/takes`)).json();
const found = (takes ?? []).find((t) => t.path.endsWith(`${day}/${take}`));
check(found, `the take is filed here (${found?.path})`);
const developedBefore = found.films.some((f) => f.file === 'developed-half.mp4');

// ---------- the phone's timeline, saved with its own film's key
const made = await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Pending cut' }) });
check(made.status === 201, 'a timeline is made');
const t0 = await made.json();
const at = `${base}/api/video/timelines/${t0.id}`;
const save = async (items) => {
	const { head } = await (await fetch(at)).json();
	const r = await fetch(at, { method: 'PUT', headers: { ...json, 'if-match': `"${head}"` }, body: JSON.stringify({ ...t0, width: 640, height: 360, fps_num: 30, fps_den: 1, items }) });
	return r.ok;
};
const phone = hex(40);
const elsewhere = hex(40);
const from = { take: { day, take, size: 'half' } };
// The take is 24 frames at 30 a second: cut half a frame past its end, as a film's length may round.
const pendingItem = { key: phone, in_s: 0, out_s: 0.8 + 1 / 60, from };
check(await save([pendingItem, { key: elsewhere, in_s: 0, out_s: 1, from: { device: 'iPhone' } }]), 'the phone’s timeline is kept, its clips not here');
let got = await (await fetch(at)).json();
check(JSON.stringify(got.pending) === JSON.stringify([phone]), 'GET names the clip of the take filed here as pending');
check(JSON.stringify(got.missing) === JSON.stringify([elsewhere]), 'and the clip of nowhere here as missing');
const refused = await fetch(`${at}/export`, { method: 'POST' });
const why = await refused.text();
check(refused.status === 404 && why.includes(elsewhere) && !why.includes(phone), 'the export refuses the missing clip alone, by name');

// ---------- the export: the take developed, then exported, one job
check(await save([pendingItem]), 'the missing clip is taken out');
const started = await fetch(`${at}/export`, { method: 'POST' });
check(started.status === 202, 'the export is asked for');
const { jobId, file } = await started.json();
const seen = await events(jobId);
const last = seen.at(-1);
check(last?.kind === 'done', `it exports (${last?.kind}${last?.data?.message ? `: ${last.data.message}` : ''})`);
const stages = seen.filter((e) => e.kind === 'progress').map((e) => e.data);
const develops = stages.filter((s) => s.stage === 'develop');
if (!developedBefore) {
	// The develop's own progress comes every half second at most: this take develops sooner, so its stage may be the
	// job's opening one alone.
	check(develops.length > 0 && develops.every((s) => s.overall <= 0.5 && s.clip === phone), `its stages say develop first, within the first half (${develops.length} of them)`);
	const firstExport = stages.findIndex((s) => s.stage !== 'develop');
	check(firstExport > stages.lastIndexOf(develops.at(-1)) && stages.slice(firstExport).every((s) => s.overall >= 0.5), 'then the export’s own, in the second half');
} else {
	console.log('    (the take had its half-size film already: taken, not developed again)');
}
check(last.data.width === 640 && last.data.height === 360 && file === 'Pending cut.mp4', `${file}, ${last.data.width} × ${last.data.height}, ${(last.data.bytes / 1e6).toFixed(2)} MB`);
const head = await fetch(`${base}${last.data.download}`, { headers: { range: 'bytes=0-15' } });
check(head.status === 206 && Buffer.from(await head.arrayBuffer()).subarray(4, 8).toString() === 'ftyp', 'the film is served by ranges');
const listed = (await (await fetch(`${base}/api/video/takes`)).json()).takes.find((t) => t.path === found.path);
const film = listed?.films.find((f) => f.file === 'developed-half.mp4');
check(film?.key && film.key !== phone, `the take has its half-size film here (${film?.key})`);
got = await (await fetch(at)).json();
check(got.timeline.items[0].key === phone && got.timeline.items[0].from?.take?.take === take, 'the timeline kept still names the phone’s film');
check(JSON.stringify(got.pending) === JSON.stringify([phone]), 'and still lists it as pending');

// ---------- the phone's export by id, polled as its other jobs
let token = '';
const device = (path, init = {}) => fetch(`${base}${path}`, { ...init, headers: { ...proxied, ...(token ? { authorization: `Bearer ${token}` } : {}), ...init.headers } });
const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: 'POST' })).json();
const paired = await device('/api/device/pair', { method: 'POST', headers: json, body: JSON.stringify({ code, name: 'Pending smoke phone' }) });
check(paired.ok, 'a phone pairs');
const pairedAs = await paired.json();
token = pairedAs.token;
try {
	const granted = await fetch(`${base}/api/devices/${pairedAs.deviceId}/grants`, { method: 'PUT', headers: json, body: JSON.stringify({ library: true }) });
	check(granted.ok, 'it may open the library');
	const poll = async (id) => {
		let state;
		for (let i = 0; i < 600; i++) {
			state = await (await device(`/api/device/video/jobs/${id}`)).json();
			if (state.state === 'done' || state.state === 'failed') break;
			await wait(250);
		}
		return state;
	};
	const ask = () => device(`/api/device/library/video/timelines/${t0.id}/export`, { method: 'POST', headers: json, body: '{}' });
	const asked = await ask();
	check(asked.status === 202, 'the phone asks for the export by id');
	let state = await poll((await asked.json()).jobId);
	check(state.state === 'done' && state.width === 640, `polled to its end, the film developed before taken (${state.state}${state.error ? `: ${state.error}` : ''})`);

	// The same timeline sent whole (the phone's export of one not saved here yet): its pending clip is taken as well.
	const sent = await device('/api/device/video/timelines/export', { method: 'POST', headers: json, body: JSON.stringify({ project: got.timeline }) });
	check(sent.status === 202, 'the phone sends the timeline whole for its export');
	state = await poll((await sent.json()).jobId);
	check(state.state === 'done' && state.width === 640, `its pending clip is the film developed here (${state.state}${state.error ? `: ${state.error}` : ''})`);

	// A cut further than the film developed here: the job fails, saying which clip and why.
	check(await save([{ ...pendingItem, out_s: 5 }]), 'a cut past the take’s length is kept (the server can’t tell until it develops)');
	const long = await ask();
	check(long.status === 202, 'its export is asked for');
	state = await poll((await long.json()).jobId);
	check(state.state === 'failed' && /^The clip of take .+, developed here, is [\d.]+ s long: the timeline cuts it from 0\.000 s to 5\.000 s\.$/.test(state.error), `it fails, saying so (${state.error})`);
} finally {
	await device('/api/device/self', { method: 'DELETE' });
}

const gone = await fetch(at, { method: 'DELETE' });
check(gone.status === 204, 'the timeline is deleted');
console.log(`${steps.length} checks passed`);
