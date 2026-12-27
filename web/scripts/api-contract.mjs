// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The API's contract with the phone (docs/REGRESSIONS.md, "The API contract"): the JSON the iPhone app reads
// (docs/DEVICES.md, docs/UI.md, docs/VIDEO.md) asked for as the app asks — a phone paired, its library granted, a
// timeline made, saved, exported, footage and a folder sent, a film imported — and each answer's shape compared with
// the one recorded in api-contract.json. A field the phone reads that went missing, or changed its type, fails; a new
// field is fine (the app ignores what it doesn't know). Values are never compared, only shapes.
//
//   node web/scripts/api-contract.mjs <base-url> <photo> [--record]
//
// Against `./dev/serve` with TONALITY_FEATURES=full and dev/release/config/video.toml (dev/release-check's `video`
// profile: films in `[video] folders`, a videos folder, an editing folder that takes imports). --record writes this
// server's shapes as the contract: an explicit step, for a change the phone has been told about (its commit says so).
import { readFileSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { scanned } from './video-library.mjs';

const contractPath = join(dirname(fileURLToPath(import.meta.url)), 'api-contract.json');

// ---------- shapes
/** A key that names something (a hash, an id, a date, a path) rather than a field: its object is a map. */
const named = (k) => /^[0-9a-f]{12,}(~c[0-9a-f]{6})?$/i.test(k) || /^[0-9a-f-]{32,36}$/i.test(k) || /^\d{4}-\d{2}(-\d{2})?$/.test(k) || k.includes('/') || /^\d+$/.test(k);
/** A value's shape: its type, an object's fields, an array's items, a map's values. */
export function shapeOf(v) {
	if (v === null) return { type: 'null' };
	if (Array.isArray(v)) return { type: 'array', items: v.reduce((s, x) => unite(s, shapeOf(x)), null) };
	if (typeof v === 'object') {
		const keys = Object.keys(v);
		if (keys.length && keys.every(named)) return { type: 'map', values: keys.reduce((s, k) => unite(s, shapeOf(v[k])), null) };
		return { type: 'object', fields: Object.fromEntries(keys.map((k) => [k, shapeOf(v[k])])) };
	}
	return { type: typeof v };
}
/** Two shapes seen for one place, as one: a field missing from either is optional, a type seen besides null nullable. */
export function unite(a, b) {
	if (!a) return b;
	if (!b) return a;
	if (a.type === 'null' && b.type !== 'null') return { ...b, nullable: true };
	if (b.type === 'null' && a.type !== 'null') return { ...a, nullable: true };
	if (a.type !== b.type) return { type: 'any' };
	const nullable = a.nullable || b.nullable ? { nullable: true } : {};
	if (a.type === 'array') return { type: 'array', items: unite(a.items, b.items), ...nullable };
	if (a.type === 'map') return { type: 'map', values: unite(a.values, b.values), ...nullable };
	if (a.type !== 'object') return { ...a, ...nullable };
	const fields = {};
	for (const k of new Set([...Object.keys(a.fields), ...Object.keys(b.fields)])) {
		const x = a.fields[k], y = b.fields[k];
		fields[k] = x && y ? unite(x, y) : { ...(x ?? y), optional: true };
	}
	return { type: 'object', fields, ...nullable };
}
/** Where `got` breaks `want`: the fields gone and the types changed, each with its path. A new field is no break. */
export function breaks(want, got, at = '') {
	if (!want || want.type === 'any' || want.type === 'null') return [];
	if (got.type === 'null') return want.nullable || want.optional ? [] : [`${at || '(the answer)'}: was ${want.type}, now null`];
	if (want.type === 'number' && got.type === 'number') return [];
	// An empty object is an empty map, and an object of no fields says nothing to keep.
	if (want.type === 'map' && got.type === 'object' && !Object.keys(got.fields).length) return [];
	if (want.type === 'object' && !Object.keys(want.fields).length && (got.type === 'map' || got.type === 'object')) return [];
	if (got.type !== want.type) return [`${at || '(the answer)'}: was ${want.type}, now ${got.type}`];
	if (want.type === 'array') return got.items ? breaks(want.items, got.items, `${at}[]`) : [];
	if (want.type === 'map') return got.values ? breaks(want.values, got.values, `${at}{}`) : [];
	if (want.type !== 'object') return [];
	const out = [];
	for (const [k, w] of Object.entries(want.fields)) {
		const g = got.fields[k];
		if (!g) {
			if (!w.optional) out.push(`${at}.${k}: gone`);
			continue;
		}
		out.push(...breaks(w, g, `${at}.${k}`));
	}
	return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main();

async function main() {
	const record = process.argv.includes('--record');
	const [base, photo] = process.argv.slice(2).filter((a) => !a.startsWith('--'));
	if (!photo) throw new Error('usage: api-contract.mjs <base-url> <photo> [--record]');
	const shapes = {};
	const failures = [];
	const check = (ok, what) => {
		if (!ok) {
			failures.push(what);
			console.log(`FAIL  ${what}`);
		} else console.log(`ok    ${what}`);
	};
	const json = { 'content-type': 'application/json' };
	const proxied = { 'x-forwarded-proto': 'https' };
	let token = '';
	/** One call, as the page (`as: 'web'`) or the phone asks it; its JSON answer kept under `name`. */
	async function call(name, path, init = {}, as = 'device') {
		const headers = { ...(as === 'device' ? proxied : {}), ...(as === 'device' && token ? { authorization: `Bearer ${token}` } : {}), ...init.headers };
		const r = await fetch(`${base}${path}`, { ...init, headers });
		const text = await r.text();
		let body;
		try {
			body = JSON.parse(text);
		} catch {
			body = undefined;
		}
		// A 204 answers with no body: its status is the contract.
		const ok = r.status >= 200 && r.status < 300 && (body !== undefined || r.status === 204);
		check(ok, `${name}: ${init.method ?? 'GET'} ${path.replace(/\?.*/, '')} → ${r.status}${ok ? '' : ` ${text.slice(0, 160)}`}`);
		if (ok && body !== undefined) shapes[name] = shapes[name] ? unite(shapes[name], shapeOf(body)) : shapeOf(body);
		return { status: r.status, body: body ?? {}, headers: r.headers };
	}

	// The photo as it opens never edited: the sidecar an earlier run left beside the copy is taken away, so the edit's
	// shape is always the same one. <photo> is a copy, never one of the owner's photos itself.
	rmSync(`${photo}.xmp`, { force: true });

	// ---------- the server, as the page and the phone first ask
	const caps = (await call('capabilities', '/api/capabilities', {}, 'web')).body;
	for (const m of ['devices', 'video', 'video-editor']) if (!caps.modules?.includes(m)) throw new Error(`the server needs module ${m} (TONALITY_FEATURES=full)`);
	await call('devices.list', '/api/devices', {}, 'web');
	await call('devices.footage', '/api/devices/footage', {}, 'web');
	const { code } = (await call('devices.pairing', '/api/devices/pairings', { method: 'POST' }, 'web')).body;
	const paired = (await call('device.pair', '/api/device/pair', { method: 'POST', headers: json, body: JSON.stringify({ code, name: 'Contract phone' }) })).body;
	token = paired.token;
	await call('device.capabilities', '/api/device/capabilities');
	// Where each kind goes on this server, which the phone shows before it sends (docs/DEVICES.md, "Where files go").
	await call('device.storage', '/api/device/storage');
	const listed = await (await fetch(`${base}/api/devices`)).json();
	const me = (Array.isArray(listed) ? listed : (listed.devices ?? [])).findLast((d) => d.name === 'Contract phone');
	if (!me) throw new Error('the phone paired is not listed');
	await call('devices.grants', `/api/devices/${me.id}/grants`, { method: 'PUT', headers: json, body: JSON.stringify({ library: true }) }, 'web');

	// ---------- library mode: photos
	const L = '/api/device/library';
	const opened = await fetch(`${base}/open?path=${encodeURIComponent(photo)}`, { redirect: 'manual' });
	const key = (opened.headers.get('location') ?? '').replace(/.*\/edit\//, '');
	check(/^[0-9a-f]{20,}/.test(key), `the photo has a key (${photo})`);
	const roots = (await call('library.folders', `${L}/folders`)).body;
	// A folder that is there: an editing folder may not be made yet (a 404 until its first photo).
	let root;
	for (const r of roots.roots ?? roots) {
		if ((await fetch(`${base}${L}/folders/${r.index}/list`, { headers: { ...proxied, authorization: `Bearer ${token}` } })).ok) {
			root = r;
			break;
		}
	}
	check(!!root, 'a folder of the library lists');
	if (root) await call('library.folders.list', `${L}/folders/${root.index}/list`);
	await call('library.recent', `${L}/recent`);
	const meta = (await call('library.meta', `${L}/assets/${key}/meta`)).body;
	// What the edit takes to render beyond the proxy, at the route the meta names (docs/DEVICES.md).
	check(meta.render === `${L}/assets/${key}/render`, `library.meta names its render route (${meta.render})`);
	await call('library.render', `${L}/assets/${key}/render`);
	const edit = (await call('library.edit', `${L}/assets/${key}/edit`)).body;
	await call('library.edit.save', `${L}/assets/${key}/edit`, { method: 'PUT', headers: { ...json, 'if-match': `"${edit.etag}"` }, body: JSON.stringify({ ...edit.edit, exposure: { ev: (edit.edit?.exposure?.ev ?? 0) + 0.1 } }) });
	const photoHistory = (await call('library.history', `${L}/assets/${key}/history`)).body;
	// A version opened, named and the later ones deleted, from the device (tonalite-ios PEER.md P-16).
	const latest = photoHistory?.head ?? photoHistory?.nodes?.at(-1)?.id;
	if (latest) {
		await call('library.history.label', `${L}/assets/${key}/history/${latest}/label`, { method: 'PUT', headers: json, body: JSON.stringify({ label: 'Contract' }) });
		await call('library.history.checkout', `${L}/assets/${key}/history/checkout`, { method: 'POST', headers: json, body: JSON.stringify({ node: latest }) });
		await call('library.history.after', `${L}/assets/${key}/history/${latest}/after`, { method: 'DELETE' });
	}

	// ---------- library mode: films and timelines
	await scanned(base, 2);
	await call('library.video.library', `${L}/video/library`);
	const { clips } = (await call('library.video.clips', `${L}/video/clips`)).body;
	// The longest film: the ones this script imports are a second long.
	const clip = [...(clips ?? [])].sort((a, b) => b.duration - a.duration)[0];
	check(!!clip, 'a clip is listed');
	await call('library.video.clip', `${L}/video/clips/${clip.key}`);
	const made = (await call('library.timelines.create', `${L}/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Contract' }) })).body;
	const id = made.id;
	await call('library.timelines.list', `${L}/video/timelines`);
	const one = (await call('library.timeline', `${L}/video/timelines/${id}`)).body;
	const cut = { ...one.timeline, width: 1280, height: 720, fps_num: 30, fps_den: 1, items: [{ id: 'c1', key: clip.key, in_s: 0, out_s: Math.min(1.5, clip.duration) }] };
	await call('library.timeline.save', `${L}/video/timelines/${id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${one.head}"` }, body: JSON.stringify(cut) });
	// A save from the first version, made elsewhere: merged, and answered as a merge.
	await call('library.timeline.merge', `${L}/video/timelines/${id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${one.head}"`, 'x-tonality-session': 'contract-other' }, body: JSON.stringify({ ...one.timeline, name: 'Contract renamed' }) });
	const history = (await call('library.timeline.history', `${L}/video/timelines/${id}/history`)).body;
	const node = history.nodes?.[0]?.id ?? history.versions?.[0]?.id ?? history.head;
	if (node) {
		await call('library.timeline.version', `${L}/video/timelines/${id}/history/${node}`);
		await call('library.timeline.label', `${L}/video/timelines/${id}/history/${node}/label`, { method: 'PUT', headers: json, body: JSON.stringify({ label: 'Contract version' }) });
	}
	const started = (await call('library.timeline.export', `${L}/video/timelines/${id}/export`, { method: 'POST', headers: json, body: '{}' })).body;
	for (let i = 0; i < 240; i++) {
		const list = (await (await fetch(`${base}${L}/video/timelines/${id}/exports`, { headers: { ...proxied, authorization: `Bearer ${token}` } })).json());
		const job = (list.exports ?? list).find?.((e) => e.id === (started.jobId ?? started.id));
		if (!job || /ready|done|failed/.test(job.state ?? '')) break;
		await new Promise((r) => setTimeout(r, 500));
	}
	await call('library.timeline.exports', `${L}/video/timelines/${id}/exports`);
	if (started.jobId) await call('device.video.job', `/api/device/video/jobs/${started.jobId}`);

	// ---------- the phone's own video work
	await call('video.takes', '/api/video/takes', {}, 'web');
	const project = { ...cut, id: `contract-${Date.now()}` };
	const exported = await call('device.timeline.export', '/api/device/video/timelines/export', { method: 'POST', headers: json, body: JSON.stringify({ project, edits: {} }) });
	if (exported.body.jobId) await call('device.video.job', `/api/device/video/jobs/${exported.body.jobId}`);

	// ---------- footage sent from the phone, a folder sent from a computer, a film imported in a browser
	const piece = Buffer.alloc(4096, 1);
	const sha256 = createHash('sha256').update(piece).digest('hex');
	const up = (await call('device.footage.start', '/api/device/footage/uploads', { method: 'POST', headers: json, body: JSON.stringify({ take: 'run-20261201-100000-contract/take-01', name: '20261201-100000.mosaic', size: piece.length, sha256, day: '2026-12-01' }) })).body;
	if (up.id) {
		await call('device.footage.status', `/api/device/footage/uploads/${up.id}`);
		await fetch(`${base}/api/device/footage/uploads/${up.id}`, { method: 'DELETE', headers: { ...proxied, authorization: `Bearer ${token}` } });
	}
	const plan = (await call('push.plan', '/api/push/plan', { method: 'POST', headers: json, body: JSON.stringify({ files: [{ path: 'CARD/DCIM/100TEST/DSC_0001.NEF', size: 4096, modified: Date.parse('2026-12-01T10:00:00Z') }, { path: 'CARD/PRIVATE/M4ROOT/CLIP/C0001.MP4', size: 4096, modified: Date.parse('2026-12-01T10:00:00Z') }] }) }, 'web')).body;
	if (plan.plan) {
		const p = (await call('push.start', '/api/push/uploads', { method: 'POST', headers: json, body: JSON.stringify({ plan: plan.plan, path: 'CARD/PRIVATE/M4ROOT/CLIP/C0001.MP4', sha256 }) }, 'web')).body;
		if (p.id) {
			await call('push.status', `/api/push/uploads/${p.id}`, {}, 'web');
			await fetch(`${base}/api/push/uploads/${p.id}`, { method: 'DELETE' });
		}
	}
	const film = execFileSync('ffmpeg', ['-v', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=25:d=1', '-c:v', 'libsvtav1', '-pix_fmt', 'yuv420p', '-f', 'mp4', '-movflags', 'frag_keyframe+empty_moov', '-'], { maxBuffer: 1 << 26 });
	await call('video.import', `/api/video/imports?name=contract-${Date.now()}.mp4&day=2026-12-01`, { method: 'POST', headers: { 'content-type': 'video/mp4' }, body: film }, 'web');

	// ---------- the event stream: its first event, as the phone reads it
	const ac = new AbortController();
	const t = setTimeout(() => ac.abort(), 4000);
	try {
		const r = await fetch(`${base}${L}/events`, { headers: { ...proxied, authorization: `Bearer ${token}`, accept: 'text/event-stream' }, signal: ac.signal });
		check(r.ok && (r.headers.get('content-type') ?? '').startsWith('text/event-stream'), `library.events: GET ${L}/events → ${r.status} as Server-Sent Events`);
	} catch (e) {
		if (e.name !== 'AbortError') check(false, `library.events: ${e.message}`);
	} finally {
		clearTimeout(t);
		ac.abort();
	}
	await fetch(`${base}${L}/video/timelines/${id}`, { method: 'DELETE', headers: { ...proxied, authorization: `Bearer ${token}` } });
	await fetch(`${base}/api/devices/${me.id}`, { method: 'DELETE' });

	// ---------- the contract
	if (record) {
		const sorted = Object.fromEntries(Object.entries(shapes).sort(([a], [b]) => a.localeCompare(b)));
		writeFileSync(contractPath, JSON.stringify({ note: 'The JSON shapes the phone reads, recorded by web/scripts/api-contract.mjs --record (docs/REGRESSIONS.md).', shapes: sorted }, null, 1) + '\n');
		console.log(`recorded ${Object.keys(sorted).length} answers' shapes in ${contractPath}`);
	} else {
		if (!existsSync(contractPath)) throw new Error(`no contract at ${contractPath}: record one with --record`);
		const { shapes: want } = JSON.parse(readFileSync(contractPath, 'utf8'));
		for (const [name, w] of Object.entries(want)) {
			if (!shapes[name]) {
				check(false, `${name}: not answered this run`);
				continue;
			}
			const b = breaks(w, shapes[name]);
			check(b.length === 0, `${name} keeps its shape${b.length ? `: ${b.slice(0, 8).join('; ')}` : ''}`);
		}
	}
	console.log(failures.length ? `${failures.length} failed` : 'the contract holds');
	process.exit(failures.length ? 1 : 0);
}
