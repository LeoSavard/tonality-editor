// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The stress test: what breaks in the server (the api and its worker) under load, over time and at the limits. It runs
// the server itself, so it can watch its memory, open files and threads, kill it mid-job and start it again, and give
// a second one a small disk that fills. Each scenario has a time budget; the report says, per request, how many, p50,
// p95 and the slowest, the errors, and the server's memory over time, and lists every check that failed.
//
//   node web/scripts/stress.mjs --bin <tonality> --data <dir> --out <dir> [options]
//
//   --bin PATH         the server (`tonality`), built with every module (`--features full`)
//   --capture PATH     tonality-capture, to synthesize a phone take's mosaic for a develop (left out without it)
//   --data DIR         the photos to load are in DIR/library (copies of fixtures); films, takes, the state and the
//                      render cache are made here
//   --out DIR          report.md, samples.tsv, the server's logs
//   --port N           the server's port (default 18750); the small-disk one is N + 2
//   --seconds N        each scenario's time budget (default 45)
//   --soak MIN         the soak's length in minutes (default 0: no soak)
//   --only a,b         only those scenarios (sessions, same-photo, same-timeline, events, video, uploads, imports,
//                      device, limits, media, disk, failure, soak)
//   --big MB           the large upload's size (default 1024); written to the data folder's disk, then removed
//   --small-disk DIR   a small file system for the disk that fills (dev/stress mounts a tmpfs); left out without it
//
// Run by dev/stress, which builds the server, gives the container its limits (6 cores, 16 GB) and the small disk, and
// copies the fixtures. It stops at once if the machine's available memory falls under 12 GB, or the data folder's
// disk or /src's has less than 15 GB free. Exit status: 0 when every check passed, 1 when one failed, 3 when stopped
// by those limits.
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawn, execFileSync } from 'node:child_process';

// ---------------------------------------------------------------- arguments
const argv = process.argv.slice(2);
const opt = (name, fallback) => {
	const i = argv.indexOf(`--${name}`);
	return i >= 0 ? argv[i + 1] : fallback;
};
const BIN = opt('bin');
const CAPTURE = opt('capture');
const DATA = opt('data');
const OUT = opt('out');
if (!BIN || !DATA || !OUT) throw new Error('usage: stress.mjs --bin <tonality> --data <dir> --out <dir> [--seconds N] [--soak MIN] [--only a,b]');
const PORT = Number(opt('port', 18750));
const SECONDS = Number(opt('seconds', 45));
const SOAK_MIN = Number(opt('soak', 0));
const BIG_MB = Number(opt('big', 1024));
const SMALL = opt('small-disk');
const ONLY = opt('only', '').split(',').filter(Boolean);
const wanted = (s) => (ONLY.length ? ONLY.includes(s) : s !== 'soak' || SOAK_MIN > 0);
fs.mkdirSync(OUT, { recursive: true });
const started = Date.now();
const log = (s) => console.log(`${new Date().toISOString().slice(11, 19)}  ${s}`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------------------------------------------------------------- limits of the shared machine
const MIN_AVAILABLE_GB = 12;
const MIN_DISK_GB = 15;
let stopped = '';
const memAvailableGb = () => {
	const m = /MemAvailable:\s+(\d+)/.exec(fs.readFileSync('/proc/meminfo', 'utf8'));
	return m ? Number(m[1]) / 1048576 : Infinity;
};
const diskFreeGb = (p) => {
	try {
		const s = fs.statfsSync(p);
		return (s.bavail * s.bsize) / 2 ** 30;
	} catch {
		return Infinity;
	}
};
const guard = () => {
	if (stopped) return;
	const mem = memAvailableGb();
	if (mem < MIN_AVAILABLE_GB) stopped = `available memory fell to ${mem.toFixed(1)} GB (under ${MIN_AVAILABLE_GB} GB)`;
	for (const p of [DATA, '/src', '/tmp']) {
		const free = diskFreeGb(p);
		if (free < MIN_DISK_GB) stopped = `${p} has ${free.toFixed(1)} GB free (under ${MIN_DISK_GB} GB)`;
	}
	if (stopped) {
		log(`STOPPING: ${stopped}`);
		for (const s of servers) s.kill('SIGKILL');
	}
};

// ---------------------------------------------------------------- requests, timed
/** Per label: the times of the requests and their outcomes. */
const stats = new Map();
const record = (label, ms, status) => {
	let s = stats.get(label);
	if (!s) stats.set(label, (s = { times: [], statuses: {}, errors: 0 }));
	s.times.push(ms);
	s.statuses[status] = (s.statuses[status] ?? 0) + 1;
	if (status === 'error' || status === 'timeout' || status >= 500) s.errors++;
};
const agent = new http.Agent({ keepAlive: true, maxSockets: 64 });

/**
 * One request. `body`: a string, a Buffer, an object (sent as JSON) or an async iterable of Buffers (streamed).
 * `abortAfter`: bytes of the body after which the connection is dropped, as a client that vanishes. Answers
 * `{ status, headers, body, ms }`; status is 'error' or 'timeout' where there was no answer.
 */
function req(label, method, url, { body, headers = {}, timeout = 120_000, base, abortAfter, keep = true, expectContinue = false } = {}) {
	const u = new URL(url, base ?? `http://127.0.0.1:${PORT}`);
	const t0 = performance.now();
	return new Promise((resolve) => {
		let done = false;
		const finish = (r) => {
			if (done) return;
			done = true;
			r.ms = performance.now() - t0;
			if (label) record(label, r.ms, r.status);
			resolve(r);
		};
		const h = { ...headers, ...(expectContinue ? { expect: '100-continue' } : {}) };
		let payload = null;
		if (body !== undefined && body !== null && !(Symbol.asyncIterator in Object(body))) {
			payload = Buffer.isBuffer(body) ? body : typeof body === 'string' ? Buffer.from(body) : Buffer.from(JSON.stringify(body));
			if (typeof body === 'object' && !Buffer.isBuffer(body)) h['content-type'] ??= 'application/json';
			h['content-length'] = payload.length;
		}
		// A server may answer before it has read the body (a refusal) and close the connection: the answer counts.
		let answered = null;
		const r = http.request(u, { method, headers: h, agent: keep ? agent : undefined }, (res) => {
			answered = res;
			const chunks = [];
			res.on('data', (c) => chunks.push(c));
			res.on('end', () => finish({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }));
			res.on('error', () => finish({ status: 'error', headers: {}, body: Buffer.alloc(0) }));
		});
		r.setTimeout(timeout, () => {
			r.destroy();
			finish({ status: 'timeout', headers: {}, body: Buffer.alloc(0) });
		});
		r.on('error', (e) => finish(answered ? { status: answered.statusCode, headers: answered.headers, body: Buffer.alloc(0) } : { status: 'error', headers: {}, body: Buffer.from(String(e.message)) }));
		// `Expect: 100-continue`, as a careful client sends a large body: a refusal arrives before the body is sent.
		if (payload && expectContinue) r.on('continue', () => r.end(payload));
		else if (payload) r.end(payload);
		else if (body && Symbol.asyncIterator in Object(body)) {
			(async () => {
				let sent = 0;
				for await (const chunk of body) {
					if (abortAfter !== undefined && sent + chunk.length >= abortAfter) {
						r.write(chunk.subarray(0, Math.max(0, abortAfter - sent)));
						await sleep(300);
						r.destroy();
						finish({ status: 'aborted', headers: {}, body: Buffer.alloc(0) });
						return;
					}
					sent += chunk.length;
					if (!r.write(chunk)) await new Promise((ok) => r.once('drain', ok));
				}
				r.end();
			})().catch(() => finish(answered ? { status: answered.statusCode, headers: answered.headers, body: Buffer.alloc(0) } : { status: 'error', headers: {}, body: Buffer.alloc(0) }));
		} else r.end();
	});
}
const json = (r) => {
	try {
		return JSON.parse(r.body.toString());
	} catch {
		return null;
	}
};
const text = (r) => r.body.toString().slice(0, 300);

// ---------------------------------------------------------------- checks
const problems = [];
let checks = 0;
let scenario = 'setup';
const check = (ok, what, detail = '') => {
	checks++;
	if (ok) return true;
	problems.push({ scenario, what, detail: String(detail).slice(0, 400) });
	log(`FAIL [${scenario}] ${what}${detail ? `: ${String(detail).slice(0, 200)}` : ''}`);
	return false;
};
/** A refusal a person can read: not a 5xx, and a sentence (or JSON with one) rather than nothing. */
const plainRefusal = (r) => typeof r.status === 'number' && (r.status < 500 || r.status === 507) && r.body.length > 0 && !/panicked|stack backtrace|RUST_BACKTRACE/.test(r.body.toString());

// ---------------------------------------------------------------- the servers
const servers = [];
class Server {
	constructor(name, port, args, env = {}) {
		Object.assign(this, { name, port, args, env, child: null, starts: 0 });
		this.base = `http://127.0.0.1:${port}`;
		servers.push(this);
	}
	async start() {
		this.starts++;
		const out = fs.openSync(path.join(OUT, `server-${this.name}.log`), 'a');
		this.child = spawn(BIN, ['serve', ...this.args, '--listen', `127.0.0.1:${this.port}`], {
			stdio: ['ignore', out, out],
			env: { ...process.env, RUST_LOG: process.env.RUST_LOG ?? 'info', ...this.env }
		});
		this.exited = null;
		this.child.on('exit', (code, signal) => (this.exited = { code, signal, at: Date.now() }));
		const t0 = Date.now();
		while (Date.now() - t0 < 180_000) {
			if (this.exited) throw new Error(`${this.name} exited while starting (${JSON.stringify(this.exited)})`);
			const r = await req(null, 'GET', '/api/health', { base: this.base, timeout: 2000, keep: false });
			if (r.status === 200) return Date.now() - t0;
			await sleep(250);
		}
		throw new Error(`${this.name} did not answer in 3 minutes`);
	}
	get pid() {
		return this.child && !this.exited ? this.child.pid : null;
	}
	kill(signal = 'SIGTERM') {
		if (this.pid) this.child.kill(signal);
	}
	async stop(signal = 'SIGTERM') {
		if (!this.pid) return;
		this.kill(signal);
		const t0 = Date.now();
		while (!this.exited && Date.now() - t0 < 20_000) await sleep(100);
		if (!this.exited) this.kill('SIGKILL');
		while (!this.exited) await sleep(100);
	}
	alive() {
		return !!this.pid;
	}
}

// ---------------------------------------------------------------- what the server uses, sampled
const samples = [];
const procOf = (pid) => {
	try {
		const status = fs.readFileSync(`/proc/${pid}/status`, 'utf8');
		const rss = Number(/VmRSS:\s+(\d+)/.exec(status)?.[1] ?? 0) / 1024;
		const threads = Number(/Threads:\s+(\d+)/.exec(status)?.[1] ?? 0);
		const fds = fs.readdirSync(`/proc/${pid}/fd`).length;
		return { rss, threads, fds };
	} catch {
		return null;
	}
};
/** The server's descendants (ffmpeg, the models program, ExifTool), with their memory. */
const children = (pid) => {
	const parent = new Map();
	for (const p of fs.readdirSync('/proc')) {
		if (!/^\d+$/.test(p)) continue;
		try {
			const stat = fs.readFileSync(`/proc/${p}/stat`, 'utf8');
			parent.set(Number(p), Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1]));
		} catch {}
	}
	const out = [];
	for (const [p, pp] of parent) {
		let q = pp;
		while (q && q !== pid && parent.has(q)) q = parent.get(q);
		if (q === pid) out.push(p);
	}
	return out;
};
const dirBytes = (dir) => {
	let total = 0;
	const walk = (d) => {
		let entries;
		try {
			entries = fs.readdirSync(d, { withFileTypes: true });
		} catch {
			return;
		}
		for (const e of entries) {
			const p = path.join(d, e.name);
			if (e.isDirectory()) walk(p);
			else
				try {
					total += fs.statSync(p).size;
				} catch {}
		}
	};
	walk(dir);
	return total;
};
let gpuQuery = true;
const gpuMb = () => {
	if (!gpuQuery) return null;
	try {
		const out = execFileSync('nvidia-smi', ['--query-compute-apps=pid,process_name,used_memory', '--format=csv,noheader,nounits'], { timeout: 5000 }).toString();
		// Only this run's server: its binary's path names this checkout's target folder.
		let mb = 0;
		for (const line of out.split('\n')) {
			const [, name, used] = line.split(',').map((s) => s.trim());
			if (name && (name === BIN || name.endsWith(path.basename(path.dirname(BIN)) + '/tonality'))) mb += Number(used) || 0;
		}
		return mb;
	} catch {
		gpuQuery = false;
		return null;
	}
};
let lastSizes = { cache: 0, outbox: 0, at: 0 };
const sample = () => {
	const main = servers[0];
	const now = (Date.now() - started) / 1000;
	const p = main?.pid ? procOf(main.pid) : null;
	const kids = main?.pid ? children(main.pid) : [];
	const kidRss = kids.reduce((a, k) => a + (procOf(k)?.rss ?? 0), 0);
	if (Date.now() - lastSizes.at > 15_000) {
		lastSizes = { cache: dirBytes(path.join(DATA, 'render')) / 2 ** 20, outbox: dirBytes(path.join(DATA, 'render', 'outbox')) / 2 ** 20, at: Date.now() };
	}
	samples.push({
		t: now,
		scenario,
		rss: p?.rss ?? null,
		threads: p?.threads ?? null,
		fds: p?.fds ?? null,
		children: kids.length,
		childRss: kidRss,
		gpu: gpuMb(),
		cache: lastSizes.cache,
		outbox: lastSizes.outbox,
		available: memAvailableGb()
	});
};
const sampler = setInterval(() => {
	guard();
	sample();
}, 2000);

// ---------------------------------------------------------------- the data
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { stdio: ['ignore', 'pipe', 'pipe'], ...opts });
const ff = (...a) => run('ffmpeg', ['-v', 'error', '-y', ...a]);
const films = path.join(DATA, 'films');
const takes = path.join(DATA, 'takes');
const library = path.join(DATA, 'library');
const sent = path.join(DATA, 'sent');

function prepare() {
	scenario = 'setup';
	const day = path.join(films, 'day');
	const broken = path.join(films, 'broken');
	for (const d of [day, broken, takes, sent, path.join(library, 'broken')]) fs.mkdirSync(d, { recursive: true });
	const av1 = ['-c:v', 'libsvtav1', '-preset', '12', '-pix_fmt', 'yuv420p', '-color_primaries', 'bt709', '-color_trc', 'bt709', '-colorspace', 'bt709'];
	const made = (f) => fs.existsSync(f) && fs.statSync(f).size > 0;
	const hlg = path.join(day, 'take-hlg.mov');
	if (!made(hlg))
		ff('-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=30:d=4', '-f', 'lavfi', '-i', 'sine=f=440:d=4', '-c:v', 'libx265', '-pix_fmt', 'yuv420p10le',
			'-x265-params', 'log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc', '-color_primaries', 'bt2020', '-color_trc', 'arib-std-b67',
			'-colorspace', 'bt2020nc', '-tag:v', 'hvc1', '-c:a', 'aac', '-shortest', hlg);
	// A film without sound.
	if (!made(path.join(day, 'street-sdr.mp4'))) ff('-f', 'lavfi', '-i', 'smptebars=s=960x540:r=25:d=3', ...av1, path.join(day, 'street-sdr.mp4'));
	// Many short clips with sound, for the burst of proxies, posters and peaks.
	for (let i = 1; i <= 8; i++) {
		const f = path.join(day, `clip-${String(i).padStart(2, '0')}.mp4`);
		if (!made(f)) ff('-f', 'lavfi', '-i', `testsrc2=s=640x360:r=25:d=3`, '-f', 'lavfi', '-i', `sine=f=${200 + 60 * i}:d=3`, ...av1, '-c:a', 'aac', '-shortest', f);
	}
	// A longer one, so an export runs long enough to be interrupted.
	const long = path.join(day, 'long.mp4');
	if (!made(long)) ff('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=30', '-f', 'lavfi', '-i', 'sine=f=330:d=30', ...av1, '-c:a', 'aac', '-shortest', long);
	// Broken films: no frames (sound alone), nothing at all, random bytes, cut in half.
	if (!made(path.join(broken, 'sound-only.mp4'))) ff('-f', 'lavfi', '-i', 'sine=f=500:d=3', '-c:a', 'aac', path.join(broken, 'sound-only.mp4'));
	fs.writeFileSync(path.join(broken, 'empty.mp4'), '');
	fs.writeFileSync(path.join(broken, 'noise.mov'), crypto.randomBytes(2 << 20));
	const half = fs.readFileSync(path.join(day, 'clip-01.mp4'));
	fs.writeFileSync(path.join(broken, 'cut-short.mp4'), half.subarray(0, half.length >> 1));
	// Broken photos: nothing, noise under a RAW's name, a RAW cut short.
	const raws = fs.readdirSync(library, { recursive: true }).map(String).filter((f) => /\.(NEF|CR2|RAF|dng|ARW)$/i.test(f) && !f.startsWith('broken'));
	fs.writeFileSync(path.join(library, 'broken', 'empty.NEF'), '');
	fs.writeFileSync(path.join(library, 'broken', 'noise.CR2'), crypto.randomBytes(3 << 20));
	if (raws[0]) fs.writeFileSync(path.join(library, 'broken', 'cut-short.NEF'), fs.readFileSync(path.join(library, raws[0])).subarray(0, 2 << 20));
	// The phone's takes: one developed, one with its mosaic to develop.
	const t1 = path.join(takes, '2026/2026-12-14/take-01');
	fs.mkdirSync(t1, { recursive: true });
	if (!made(path.join(t1, 'developed.mov'))) fs.copyFileSync(hlg, path.join(t1, 'developed.mov'));
	const t2 = path.join(takes, '2026/2026-12-14/take-02');
	if (CAPTURE && !fs.existsSync(path.join(t2, '20261214-120000.mosaic'))) {
		fs.mkdirSync(t2, { recursive: true });
		run(CAPTURE, ['synth', t2, '--sensor', '512x384', '--frames', '48', '--mbit', '20']);
		fs.renameSync(path.join(t2, 'mosaic.mov'), path.join(t2, '20261214-120000.mosaic'));
		const l = JSON.parse(fs.readFileSync(path.join(t2, 'mosaic.json')));
		l.movie = '20261214-120000.mosaic';
		fs.writeFileSync(path.join(t2, 'mosaic.json'), JSON.stringify(l));
	}
	fs.writeFileSync(
		path.join(DATA, 'config.toml'),
		`[video]\nfolders = ["${films}"]\n\n[devices]\nvideos = "${takes}"\nvideos_reserve = 0\n\n` +
			`[[roots]]\nname = "Sent"\nmount = "${sent}"\ntemplate = "{{y}}/{{MM}}.{{MMMM}}/{{y}}-{{MM}}-{{dd}}/{{filename}}"\nintake = true\nintake_limit = 0\n`
	);
	return raws;
}

// ---------------------------------------------------------------- helpers over the api
const main = new Server('main', PORT, []);
const enc = encodeURIComponent;
const keyOf = async (abs, base = main.base) => {
	const r = await req('open', 'GET', `/open?path=${enc(abs)}`, { base });
	const loc = r.headers.location ?? '';
	return loc.includes('/edit/') ? decodeURIComponent(loc.split('/edit/')[1]) : null;
};
const until = (budgetS) => {
	const end = Date.now() + budgetS * 1000;
	return () => Date.now() < end && !stopped;
};
const jitter = (n) => Math.round((Math.random() - 0.5) * n * 100) / 100;

async function exportPhoto(key, etag, longEdge = 1600) {
	const r = await req('export start', 'POST', '/api/exports', { body: { assetKey: key, editEtag: etag, format: 'jpeg', longEdge } });
	const v = json(r);
	if (!v?.jobId) return { ok: false, why: `${r.status} ${text(r)}` };
	for (let i = 0; i < 240 && !stopped; i++) {
		const s = json(await req('export status', 'GET', `/api/exports/${v.jobId}`));
		if (s?.finished) return { ok: s.last?.kind === 'done', why: JSON.stringify(s.last), job: v.jobId };
		await sleep(500);
	}
	return { ok: false, why: 'not finished in 2 minutes', job: v.jobId };
}

/** One person editing: opens photos, moves sliders (saved as the editor saves), previews, loupe tiles, exports. */
async function session(n, keys, alive, { exportEvery = 4 } = {}) {
	const sid = `stress-${n}-${crypto.randomBytes(3).toString('hex')}`;
	let loops = 0;
	while (alive()) {
		const key = keys[(n + loops) % keys.length];
		loops++;
		await req('meta', 'GET', `/api/assets/${enc(key)}/meta`);
		const proxy = await req('proxy', 'GET', `/api/assets/${enc(key)}/proxy`);
		check(proxy.status === 200, 'a photo\'s proxy', `${key}: ${proxy.status} ${proxy.status !== 200 ? text(proxy) : ''}`);
		await req('thumb', 'GET', `/api/assets/${enc(key)}/thumb`);
		const got = json(await req('edit get', 'GET', `/api/assets/${enc(key)}/edit`));
		if (!got) continue;
		let { edit, head, etag } = got;
		for (let i = 0; i < 6 && alive(); i++) {
			edit = { ...edit, saturation: jitter(40), vibrance: jitter(40) };
			const s = await req('edit save', 'PUT', `/api/assets/${enc(key)}/edit`, { body: { edit, base: head, session: sid, checkpoint: i > 0 } });
			const v = json(s);
			check(s.status === 200 && v?.head, 'a save from the editor', `${s.status} ${text(s)}`);
			if (v?.head) ({ head, etag } = v);
			const p = await req('preview', 'POST', `/api/assets/${enc(key)}/preview`, { body: { edit, longEdge: 1024 } });
			check(p.status === 200, 'a preview', `${p.status} ${text(p)}`);
		}
		const tile = await req('loupe', 'POST', `/api/assets/${enc(key)}/loupe`, { body: { center: [Math.random(), Math.random()], size: [512, 512], edit } });
		check(tile.status === 200, 'a loupe tile', `${tile.status} ${text(tile)}`);
		if (exportEvery && loops % exportEvery === 0) {
			let e = await exportPhoto(key, etag);
			// Another session saved this photo since: the export of a version no longer current is refused (409), and
			// the editor exports the current one, as here.
			if (!e.ok && /^409/.test(e.why)) e = await exportPhoto(key, json(await req('edit get', 'GET', `/api/assets/${enc(key)}/edit`))?.etag);
			check(e.ok, 'an export under load ends done', e.why);
		}
	}
	return loops;
}

// ---------------------------------------------------------------- scenarios
async function sessions(keys) {
	const alive = until(SECONDS);
	const loops = await Promise.all([0, 1, 2, 3].map((n) => session(n, keys, alive)));
	return `4 sessions, ${loops.reduce((a, b) => a + b, 0)} photos opened and edited`;
}

/** Two sessions saving the same photo at once: every save answered, kept in the history, merged or kept apart. */
async function samePhoto(key) {
	const start = json(await req('edit get', 'GET', `/api/assets/${enc(key)}/edit`));
	const heads = [];
	let statuses = {};
	const tally = (r) => (statuses[r.status] = (statuses[r.status] ?? 0) + 1);
	// Both from one version, at the same moment, each changing its own setting: merged.
	// Then both changing the same setting: a conflict, kept as a branch.
	const alive = until(SECONDS);
	let rounds = 0;
	let conflicts = 0;
	let merged = 0;
	let base = start.head;
	while (alive() && rounds < 40) {
		rounds++;
		const same = rounds % 3 === 0;
		const saves = await Promise.all(
			['a', 'b', 'c', 'd'].map((who, i) =>
				req('edit save (race)', 'PUT', `/api/assets/${enc(key)}/edit`, {
					body: { edit: { ...start.edit, saturation: same ? 10 + i + rounds : start.edit.saturation, vibrance: same ? start.edit.vibrance : i * 7 + rounds }, base, session: `race-${who}` }
				})
			)
		);
		for (const s of saves) {
			tally(s);
			const v = json(s);
			if (v?.head) heads.push(v.head);
			if (v?.conflict) conflicts++;
			if (v?.merged) merged++;
		}
		base = json(saves[0])?.head ?? base;
	}
	const history = json(await req('history', 'GET', `/api/assets/${enc(key)}/history`));
	const ids = new Set((history?.nodes ?? []).map((n) => n.id));
	const lost = heads.filter((h) => !ids.has(h));
	check((statuses[200] ?? 0) === rounds * 4, 'every save of a photo made at the same moment is answered 200', JSON.stringify(statuses));
	check(lost.length === 0, 'every save answered is kept in the history (none lost to another written at the same time)', `${lost.length} of ${heads.length} answered versions are missing from the history`);
	check(conflicts > 0, 'the same setting changed by two at once is a conflict, kept apart', `${conflicts} conflicts`);
	return `${rounds} rounds of 4 saves at once: ${JSON.stringify(statuses)}, ${merged} merged, ${conflicts} conflicts, ${lost.length} lost`;
}

async function clipKeys() {
	const v = json(await req('clips', 'GET', '/api/video/clips?limit=500'));
	return v?.clips ?? [];
}

async function sameTimeline(clips) {
	const good = clips.filter((c) => /clip-0[1-4]/.test(c.file ?? c.name ?? c.path ?? '') && c.duration > 1);
	const pick = good.length >= 2 ? good : clips.filter((c) => c.duration > 1);
	const made = json(await req('timeline create', 'POST', '/api/video/timelines', { body: { name: 'Stress race' } }));
	let t = { ...made, width: 640, height: 360, fps_num: 25, items: [{ key: pick[0].key, in_s: 0, out_s: 1.5 }, { key: pick[1].key, in_s: 0, out_s: 1.5 }] };
	const first = await req('timeline save', 'PUT', `/api/video/timelines/${t.id}`, { body: t });
	check(first.status === 200, 'a timeline is kept', `${first.status} ${text(first)}`);
	const now = json(await req('timeline get', 'GET', `/api/video/timelines/${t.id}`));
	const ids = now.timeline.items.map((it) => it.id);
	const heads = [];
	const statuses = {};
	let conflicts = 0;
	let merged = 0;
	const alive = until(SECONDS);
	let rounds = 0;
	let base = now.head;
	while (alive() && rounds < 40) {
		rounds++;
		const same = rounds % 3 === 0;
		const saves = await Promise.all(
			[0, 1, 2].map((who) => {
				const items = now.timeline.items.map((it, i) => ({ ...it, id: ids[i], out_s: (same ? i === 0 : i === who % 2) ? 1 + 0.01 * (rounds + who * 7) : it.out_s }));
				return req('timeline save (race)', 'PUT', `/api/video/timelines/${t.id}`, {
					body: { ...now.timeline, items },
					headers: { 'if-match': `"${base}"`, 'x-tonality-session': `race-${who}` }
				});
			})
		);
		for (const s of saves) {
			statuses[s.status] = (statuses[s.status] ?? 0) + 1;
			const v = json(s);
			if (v?.head) heads.push(v.head);
			if (v?.conflict) conflicts++;
			if (v?.merged) merged++;
		}
		base = json(saves[0])?.head ?? base;
	}
	const history = json(await req('timeline history', 'GET', `/api/video/timelines/${t.id}/history`));
	const known = new Set((history?.nodes ?? []).map((n) => n.id));
	const lost = heads.filter((h) => !known.has(h));
	check((statuses[200] ?? 0) === rounds * 3, 'every save of a timeline made at the same moment is answered 200', JSON.stringify(statuses));
	check(lost.length === 0, 'every timeline save answered is kept in its history', `${lost.length} of ${heads.length} missing`);
	check(conflicts > 0, 'the same cut changed by two at once is a conflict', `${conflicts}`);
	return { summary: `${rounds} rounds of 3 saves at once: ${JSON.stringify(statuses)}, ${merged} merged, ${conflicts} conflicts, ${lost.length} lost`, timeline: t.id };
}

/** Many listeners on the event stream; each hears every change; closing them gives their sockets back. */
async function events(timelineId) {
	const before = procOf(main.pid)?.fds ?? 0;
	const N = 60;
	const heard = new Array(N).fill(0);
	const listeners = [];
	for (let i = 0; i < N; i++) {
		listeners.push(
			new Promise((resolve) => {
				const r = http.get(`${main.base}/api/events`, (res) => {
					res.on('data', (c) => (heard[i] += (c.toString().match(/event: ?timeline/g) ?? []).length));
					res.on('end', resolve);
					res.on('error', resolve);
				});
				r.on('error', resolve);
				listeners[i + N] = r;
			})
		);
	}
	await sleep(1500);
	const during = procOf(main.pid)?.fds ?? 0;
	const now = json(await req('timeline get', 'GET', `/api/video/timelines/${timelineId}`));
	let head = now.head;
	const saves = 10;
	for (let k = 0; k < saves; k++) {
		const items = now.timeline.items.map((it, i) => (i === 0 ? { ...it, out_s: 1 + k * 0.01 } : it));
		const v = json(await req('timeline save', 'PUT', `/api/video/timelines/${timelineId}`, { body: { ...now.timeline, items }, headers: { 'if-match': `"${head}"` } }));
		head = v?.head ?? head;
	}
	await sleep(2000);
	const short = heard.filter((h) => h < saves).length;
	check(short === 0, `each of ${N} listeners hears every change`, `${short} heard fewer than ${saves}: ${heard.join(',')}`);
	for (let i = 0; i < N; i++) listeners[i + N].destroy();
	await sleep(3000);
	const after = procOf(main.pid)?.fds ?? 0;
	check(after <= before + 8, 'closed listeners give their sockets back', `open files: ${before} before, ${during} with ${N} listening, ${after} after`);
	return `${N} listeners, ${saves} changes; open files ${before} → ${during} → ${after}`;
}

/** Many proxies, posters and peaks asked for at once. */
async function videoBurst(clips) {
	const good = clips.filter((c) => !/broken/.test(JSON.stringify(c)));
	const t0 = Date.now();
	const all = [];
	for (const c of good) {
		for (let k = 0; k < 3; k++) {
			all.push(req('poster', 'GET', `/api/video/clips/${enc(c.key)}/poster`).then((r) => check(r.status === 200, 'a poster', `${c.key} ${r.status} ${text(r)}`)));
			all.push(req('peaks', 'GET', `/api/video/clips/${enc(c.key)}/peaks`).then((r) => check(r.status === 200 || r.status === 204 || r.status === 202, 'peaks', `${c.key} ${r.status} ${text(r)}`)));
			all.push(req('proxy start', 'POST', `/api/video/clips/${enc(c.key)}/proxy`).then((r) => check(r.status < 300, 'a preview started', `${c.key} ${r.status} ${text(r)}`)));
		}
	}
	await Promise.all(all);
	// Every preview ends ready.
	const pending = new Set(good.map((c) => c.key));
	const deadline = Date.now() + Math.max(SECONDS, 120) * 1000;
	let last = {};
	while (pending.size && Date.now() < deadline && !stopped) {
		for (const k of [...pending]) {
			const r = await req('proxy status', 'POST', `/api/video/clips/${enc(k)}/proxy`);
			const v = json(r) ?? {};
			last[k] = v;
			if (v.state === 'ready' || v.ready || r.status === 200 && v.url) pending.delete(k);
			if (v.state === 'failed') {
				check(false, 'a preview of a good film is made', `${k}: ${JSON.stringify(v)}`);
				pending.delete(k);
			}
		}
		await sleep(1000);
	}
	check(pending.size === 0, 'every preview asked for at once is made', [...pending].map((k) => JSON.stringify(last[k])).join('; '));
	return `${good.length} films × 3 of each at once (${all.length} requests); every preview ready in ${((Date.now() - t0) / 1000).toFixed(0)} s`;
}

async function pollJob(path, seconds = 300) {
	const end = Date.now() + seconds * 1000;
	let s;
	while (Date.now() < end && !stopped) {
		const r = await req('job status', 'GET', path);
		s = json(r);
		if (r.status === 404) return { state: 'gone', status: 404 };
		if (s?.finished || s?.state === 'done' || s?.state === 'failed') return s;
		await sleep(1000);
	}
	return { state: 'stuck', last: s };
}

/** Several timeline exports queued, one given up midway (its timeline deleted), a take developed meanwhile. */
async function videoExports(clips) {
	const long = clips.find((c) => /long/.test(JSON.stringify(c)));
	const short = clips.filter((c) => /clip-0/.test(JSON.stringify(c)));
	const made = [];
	for (let i = 0; i < 4; i++) {
		const t = json(await req('timeline create', 'POST', '/api/video/timelines', { body: { name: `Stress export ${i}` } }));
		const items = i === 0 ? [{ key: long.key, in_s: 0, out_s: 20 }] : short.slice(0, 3).map((c) => ({ key: c.key, in_s: 0, out_s: 2 }));
		const s = await req('timeline save', 'PUT', `/api/video/timelines/${t.id}`, { body: { ...t, width: 1280, height: 720, fps_num: 30, items } });
		check(s.status === 200, 'a timeline to export is kept', `${s.status} ${text(s)}`);
		made.push(t.id);
	}
	const jobs = [];
	for (const id of made) {
		const r = await req('timeline export', 'POST', `/api/video/timelines/${id}/export`);
		check(r.status === 202, 'a timeline export is queued', `${r.status} ${text(r)}`);
		jobs.push(json(r)?.jobId);
	}
	// A take developed while they export.
	let develop = null;
	const takeList = json(await req('takes', 'GET', '/api/video/takes'));
	const take = (takeList?.takes ?? []).find((t) => JSON.stringify(t).includes('mosaic'));
	if (take) {
		const mosaic = JSON.stringify(take).match(/"path":"([^"]*\.mosaic)"/)?.[1] ?? take.path;
		const r = await req('take develop', 'POST', '/api/video/takes/develop', { body: { path: mosaic ?? take.path, force: true } });
		check(r.status === 202 || r.status === 200, 'a take developed while timelines export', `${r.status} ${text(r)}`);
		develop = json(r)?.jobId;
	}
	// The long one given up midway: its timeline deleted while it renders.
	await sleep(4000);
	const gone = await req('timeline delete', 'DELETE', `/api/video/timelines/${made[0]}`);
	check(gone.status === 204, 'a timeline is deleted while it exports', `${gone.status}`);
	const results = await Promise.all(jobs.map((j) => (j ? pollJob(`/api/exports/${j}`, 600) : { state: 'none' })));
	results.forEach((s, i) => {
		const kind = s.last?.kind ?? s.state;
		if (i === 0) check(kind === 'done' || kind === 'failed', 'the export given up still ends (done or failed), not stuck', JSON.stringify(s).slice(0, 300));
		else check(kind === 'done', `timeline export ${i} ends done`, JSON.stringify(s).slice(0, 300));
		if (kind === 'failed') check(typeof s.last?.data?.message === 'string' && s.last.data.message.length > 5, 'a failed export says why in a sentence', JSON.stringify(s.last));
	});
	if (develop) {
		const d = await pollJob(`/api/exports/${develop}`, 600);
		check((d.last?.kind ?? d.state) === 'done', 'the take developed during the exports ends done', JSON.stringify(d).slice(0, 300));
	}
	for (const id of made.slice(1)) await req('timeline delete', 'DELETE', `/api/video/timelines/${id}`);
	return `${jobs.length} timeline exports at once (${results.map((s) => s.last?.kind ?? s.state).join(', ')}), one deleted midway${develop ? ', a take developed meanwhile' : ''}`;
}

/** A source of `size` bytes, made as it is sent (never held), the same for the same seed. */
function* pattern(size, seed, chunk = 1 << 20) {
	const block = crypto.createHash('sha256').update(String(seed)).digest();
	const unit = Buffer.alloc(chunk);
	for (let i = 0; i < chunk; i += 32) block.copy(unit, i);
	let left = size;
	let n = 0;
	while (left > 0) {
		const b = Buffer.from(unit.subarray(0, Math.min(chunk, left)));
		b.writeUInt32LE(n++ >>> 0, 0);
		left -= b.length;
		yield b;
	}
}
const sourceAt = async function* (size, seed, from, to) {
	let at = 0;
	for (const b of pattern(size, seed)) {
		const end = at + b.length;
		if (end > from && at < to) yield b.subarray(Math.max(0, from - at), Math.min(b.length, to - at));
		at = end;
		if (at >= to) return;
	}
};
const shaOf = (size, seed) => {
	const h = crypto.createHash('sha256');
	for (const b of pattern(size, seed)) h.update(b);
	return h.digest('hex');
};
const fileSha = (f) => {
	const h = crypto.createHash('sha256');
	const fd = fs.openSync(f, 'r');
	const buf = Buffer.alloc(8 << 20);
	let n;
	while ((n = fs.readSync(fd, buf, 0, buf.length)) > 0) h.update(buf.subarray(0, n));
	fs.closeSync(fd);
	return h.digest('hex');
};

/** Send footage: one plan with many files and a large one, sent in pieces, interrupted and resumed. */
async function uploads() {
	const N = 120;
	const files = [];
	for (let i = 0; i < N; i++) files.push({ path: `STRESS/PRIVATE/M4ROOT/CLIP/S${String(i).padStart(4, '0')}.MP4`, size: 200_000 + i, modified: Date.UTC(2026, 11, 2, 10, 0, i) });
	const bigSize = BIG_MB * 2 ** 20;
	files.push({ path: 'STRESS/PRIVATE/M4ROOT/CLIP/BIG0001.MP4', size: bigSize, modified: Date.UTC(2026, 11, 3, 9) });
	const planR = await req('push plan', 'POST', '/api/push/plan', { body: { files } });
	const plan = json(planR);
	check(planR.status === 200 && plan?.plan, 'a plan of many files', `${planR.status} ${text(planR)}`);
	if (!plan?.plan) return 'no plan';
	const piece = plan.piece;
	const sendOne = async (f, seed, { abortAt } = {}) => {
		const s = await req('push start', 'POST', '/api/push/uploads', { body: { plan: plan.plan, path: f.path } });
		const u = json(s);
		if (!check(s.status === 201 || s.status === 200, 'an upload starts', `${f.path}: ${s.status} ${text(s)}`)) return null;
		let offset = u.offset;
		while (offset < f.size && !stopped) {
			const to = Math.min(f.size, offset + piece);
			const r = await req('push piece', 'PATCH', `/api/push/uploads/${u.id}`, {
				body: sourceAt(f.size, seed, offset, to),
				headers: { 'upload-offset': String(offset), 'content-type': 'application/offset+octet-stream', 'content-length': String(to - offset) },
				abortAfter: abortAt !== undefined && abortAt > offset && abortAt < to ? abortAt - offset : undefined,
				timeout: 300_000
			});
			if (r.status === 'aborted') {
				await sleep(500);
				const st = json(await req('push status', 'GET', `/api/push/uploads/${u.id}`));
				check(st && st.offset >= offset && st.offset <= abortAt, 'a piece cut short keeps what arrived', JSON.stringify(st));
				offset = st?.offset ?? offset;
				abortAt = undefined;
				continue;
			}
			const v = json(r);
			if (!check(r.status === 200, 'a piece is taken', `${f.path} at ${offset}: ${r.status} ${text(r)}`)) return null;
			offset = v.offset;
			if (v.done) return { ...v, id: u.id };
		}
		return { id: u.id, offset };
	};
	// The small ones, eight at a time.
	const t0 = Date.now();
	let ok = 0;
	const queue = files.slice(0, N);
	await Promise.all(
		Array.from({ length: 8 }, async () => {
			while (queue.length && !stopped) {
				const f = queue.shift();
				const r = await sendOne(f, f.path);
				if (r?.done) ok++;
			}
		})
	);
	const small = (Date.now() - t0) / 1000;
	check(ok === N, 'every small file is filed', `${ok} of ${N}`);
	// Wrong offsets, and the same file twice at once.
	const big = files[N];
	const s = json(await req('push start', 'POST', '/api/push/uploads', { body: { plan: plan.plan, path: big.path } }));
	const wrong = await req('push piece (wrong offset)', 'PATCH', `/api/push/uploads/${s.id}`, { body: Buffer.alloc(1000), headers: { 'upload-offset': '12345' } });
	check(wrong.status === 409 && wrong.headers['upload-offset'] === '0', 'a piece at the wrong offset is refused with where the file stands', `${wrong.status} ${wrong.headers['upload-offset']}`);
	const negative = await req('push piece (bad offset)', 'PATCH', `/api/push/uploads/${s.id}`, { body: Buffer.alloc(10), headers: { 'upload-offset': '-5' } });
	check(negative.status === 409, 'a nonsense offset is refused', `${negative.status}`);
	const twice = await Promise.all([0, 1].map(() =>
		req('push piece (twice at once)', 'PATCH', `/api/push/uploads/${s.id}`, {
			body: sourceAt(big.size, 'big', 0, Math.min(big.size, piece)),
			headers: { 'upload-offset': '0', 'content-length': String(Math.min(big.size, piece)) },
			timeout: 300_000
		})
	));
	// The refused one is answered 409 before its body is read, and the connection closed under the rest of it: a
	// client may see the connection reset rather than the answer (hyper's way; it then asks where the file stands).
	const codes = twice.map((r) => String(r.status)).sort();
	check(codes[0] === '200' && (codes[1] === '409' || codes[1] === 'error'), 'the same file sent twice at once: one taken, the other refused', codes.join(','));
	// Two files of one name from two cards, of different sizes, filed into one day's folder at the same moment: both
	// kept, apart (the second numbered), neither replacing the other.
	const twins = [];
	for (let r = 0; r < 8; r++)
		for (const [card, extra] of [['A', 0], ['B', 1]]) twins.push({ path: `TWIN${r}${card}/PRIVATE/M4ROOT/CLIP/T${r}.MP4`, size: 150_000 + extra, modified: Date.UTC(2026, 11, 4, 10) });
	const twinPlan = json(await req('push plan', 'POST', '/api/push/plan', { body: { files: twins } }));
	let twinLost = 0;
	for (let r = 0; r < 8 && twinPlan?.plan; r++) {
		const pair = twins.slice(2 * r, 2 * r + 2);
		const ids = await Promise.all(pair.map(async (f) => json(await req('push start', 'POST', '/api/push/uploads', { body: { plan: twinPlan.plan, path: f.path } }))?.id));
		const answers = await Promise.all(
			pair.map((f, i) => req('push piece', 'PATCH', `/api/push/uploads/${ids[i]}`, { body: [...pattern(f.size, f.path)][0], headers: { 'upload-offset': '0' } }))
		);
		const paths = answers.map((a) => json(a)?.path);
		const kept = paths.map((p, i) => p && fs.existsSync(path.join(takes, p)) && fs.statSync(path.join(takes, p)).size === pair[i].size);
		if (!(answers.every((a) => a.status === 200) && paths[0] !== paths[1] && kept.every(Boolean))) twinLost++;
	}
	check(twinLost === 0, 'two files of one name filed into one folder at once are both kept, apart', `${twinLost} of 8 pairs lost one`);
	// Then the large one, a client vanishing partway through a piece, resumed.
	const t1 = Date.now();
	const done = await sendOne(big, 'big', { abortAt: Math.min(big.size - 1, piece + (piece >> 1) + 12345) });
	const bigS = (Date.now() - t1) / 1000;
	check(done?.done, 'the large file is filed after being cut short and resumed', JSON.stringify(done));
	if (done?.done && done.path) {
		const where = [path.join(takes, done.path), done.path].find((p) => fs.existsSync(p));
		if (check(!!where, 'the large file is where the answer says', done.path)) {
			check(fileSha(where) === shaOf(big.size, 'big'), 'the large file arrived whole, byte for byte', where);
			fs.rmSync(where, { force: true });
		}
	}
	return `${N} small files 8 at a time in ${small.toFixed(1)} s; ${BIG_MB} MB in ${bigS.toFixed(1)} s (${(BIG_MB / bigS).toFixed(0)} MB/s), cut short and resumed`;
}

/** The browser's import: many at once, the same name twice at once, cut short, odd names. */
async function imports() {
	const clip = fs.readFileSync(path.join(films, 'day', 'clip-02.mp4'));
	const t0 = Date.now();
	const many = await Promise.all(
		Array.from({ length: 16 }, (_, i) => req('import', 'POST', `/api/video/imports?name=${enc(`many-${i}.mp4`)}&day=2026-12-05`, { body: clip, headers: { 'content-type': 'application/octet-stream' } }))
	);
	check(many.every((r) => r.status === 201), '16 imports at once are filed', many.map((r) => r.status).join(','));
	const dt = (Date.now() - t0) / 1000;
	// The same name twice at once: one filed, the other told so; never one over the other.
	let overwritten = 0;
	let both = 0;
	for (let round = 0; round < 10; round++) {
		const a = Buffer.concat([clip, Buffer.from(`a${round}`)]);
		const b = Buffer.concat([clip, Buffer.from(`b${round}`)]);
		const name = `twice-${round}.mp4`;
		const [ra, rb] = await Promise.all([a, b].map((body) => req('import (same name at once)', 'POST', `/api/video/imports?name=${name}&day=2026-12-06`, { body })));
		const codes = [ra.status, rb.status].sort().join(',');
		if (codes === '201,201') both++;
		check(codes === '201,409' || codes === '201,201', 'the same name imported twice at once: one filed, one refused', codes);
		const where = json(ra.status === 201 ? ra : rb)?.path;
		const filed = where && [path.join(takes, where), where].find((p) => fs.existsSync(p));
		if (filed) {
			const kept = fs.readFileSync(filed);
			const winner = ra.status === 201 && rb.status !== 201 ? a : rb.status === 201 && ra.status !== 201 ? b : null;
			if (winner && !kept.equals(winner)) overwritten++;
		}
	}
	check(both === 0, 'two imports of one name at once never both answer filed (one would be lost)', `${both} of 10 rounds answered 201 twice`);
	check(overwritten === 0, 'the file filed is the one answered filed', `${overwritten} of 10 rounds kept the other`);
	// Cut short: a body shorter than its Content-Length, then the client gone.
	const cut = await req('import (cut short)', 'POST', `/api/video/imports?name=cut.mp4&day=2026-12-07`, {
		body: (async function* () {
			yield clip.subarray(0, 50_000);
		})(),
		headers: { 'content-length': String(clip.length) },
		abortAfter: 40_000
	});
	await sleep(1500);
	const incoming = path.join(takes, '.incoming');
	const left = fs.existsSync(incoming) ? fs.readdirSync(incoming).filter((f) => f.endsWith('.import')) : [];
	check(left.length === 0, 'an import cut short leaves nothing behind', left.join(', '));
	const again = await req('import', 'POST', `/api/video/imports?name=cut.mp4&day=2026-12-07`, { body: clip });
	check(again.status === 201, 'the import cut short can be sent again', `${again.status} ${text(again)}`);
	return `16 imports at once in ${dt.toFixed(1)} s; 10 rounds of one name twice at once (${both} filed twice); a cut-short import (${cut.status}) left nothing`;
}

/** The phone's take upload, by its own routes, as a paired stand-in device. */
async function device() {
	const { code } = json(await req('pairing', 'POST', '/api/devices/pairings'));
	const p = json(await req('pair', 'POST', '/api/device/pair', { body: { code, name: 'Stress phone' } }));
	if (!check(!!p?.token, 'a stand-in phone pairs', JSON.stringify(p))) return 'no pairing';
	const auth = { authorization: `Bearer ${p.token}` };
	const size = 96 << 20;
	const sha = shaOf(size, 'take');
	const body = { take: 'run-20261210-101010-stress/take-01', name: 'mosaic.mov', size, sha256: sha, day: '2026-12-10' };
	const start = async () => req('device upload start', 'POST', '/api/device/footage/uploads', { body, headers: auth });
	let s = await start();
	let u = json(s);
	check(s.status === 201 || s.status === 200, 'the phone starts a take\'s upload', `${s.status} ${text(s)}`);
	// Two phones' worth of the same start at once: the same upload.
	const [x, y] = await Promise.all([start(), start()]);
	check(json(x)?.id === u.id && json(y)?.id === u.id, 'the same file started twice is one upload', `${x.status} ${y.status}`);
	let offset = u.offset;
	const piece = 32 << 20;
	let cut = false;
	while (offset < size && !stopped) {
		const to = Math.min(size, offset + piece);
		const r = await req('device upload piece', 'PATCH', `/api/device/footage/uploads/${u.id}`, {
			body: sourceAt(size, 'take', offset, to),
			headers: { ...auth, 'upload-offset': String(offset), 'content-length': String(to - offset) },
			abortAfter: !cut && offset > 0 ? 5_000_000 : undefined,
			timeout: 300_000
		});
		if (r.status === 'aborted') {
			cut = true;
			await sleep(500);
			const st = json(await req('device upload status', 'GET', `/api/device/footage/uploads/${u.id}`, { headers: auth }));
			check(st?.offset >= offset, 'the phone\'s piece cut short keeps what arrived', JSON.stringify(st));
			offset = st?.offset ?? offset;
			continue;
		}
		const v = json(r);
		if (!check(r.status === 200, 'a piece of the take is taken', `${r.status} ${text(r)}`)) break;
		offset = v.offset;
		if (v.done) {
			check(true, 'the take is filed');
			break;
		}
	}
	const filed = path.join(takes, '2026/2026-12-10/run-20261210-101010-stress/take-01/mosaic.mov');
	const found = fs.existsSync(filed) ? filed : fs.readdirSync(takes, { recursive: true }).map(String).find((f) => f.endsWith('take-01/mosaic.mov') && f.includes('stress'));
	const at = found && (path.isAbsolute(found) ? found : path.join(takes, found));
	if (check(!!at, 'the take\'s file is filed', filed)) {
		check(fileSha(at) === sha, 'the take\'s file arrived whole', at);
		fs.rmSync(path.dirname(at), { recursive: true, force: true });
	}
	const bad = await req('device upload start (bad)', 'POST', '/api/device/footage/uploads', { body: { ...body, take: '../../etc', name: 'passwd' }, headers: auth });
	check(bad.status === 400, 'a take named outside the folder is refused', `${bad.status}`);
	await req('device forget', 'DELETE', '/api/device/self', { headers: auth });
	return `a stand-in phone sent a ${size >> 20} MB take in ${piece >> 20} MB pieces, one cut short and resumed`;
}

/** Huge or malformed requests and odd names: refused with a sentence, never a 5xx or a file outside. */
async function limits(key) {
	const cases = [
		['edit: 40 MB of JSON', 'PUT', `/api/assets/${enc(key)}/edit`, { body: `{"edit":{"saturation":1},"base":"${'x'.repeat(40 << 20)}"}`, headers: { 'content-type': 'application/json' } }],
		['edit: not JSON', 'PUT', `/api/assets/${enc(key)}/edit`, { body: '{"edit": [1,2', headers: { 'content-type': 'application/json' } }],
		['edit: deep nesting', 'PUT', `/api/assets/${enc(key)}/edit`, { body: '['.repeat(100000) + ']'.repeat(100000), headers: { 'content-type': 'application/json' } }],
		['edit: wrong types', 'PUT', `/api/assets/${enc(key)}/edit`, { body: { edit: { saturation: 'lots', exposure: [] }, base: 1 } }],
		['edit: absurd values', 'PUT', `/api/assets/${enc(key)}/edit`, { body: '{"edit":{"saturation":1e308,"vibrance":-1e308},"base":"original"}', headers: { 'content-type': 'application/json' } }],
		['preview: huge long edge', 'POST', `/api/assets/${enc(key)}/preview`, { body: { edit: {}, longEdge: 4000000000 } }],
		['loupe: huge tile', 'POST', `/api/assets/${enc(key)}/loupe`, { body: { center: [0.5, 0.5], size: [100000, 100000], edit: {} } }],
		['loupe: NaN centre', 'POST', `/api/assets/${enc(key)}/loupe`, { body: '{"center":[1e999,-1e999],"size":[64,64],"edit":{}}', headers: { 'content-type': 'application/json' } }],
		['export: unknown format', 'POST', '/api/exports', { body: { assetKey: key, editEtag: 'nope', format: '../../x' } }],
		['open: path with ..', 'GET', `/open?path=${enc(library + '/../../../../etc/passwd')}`, {}],
		['open: NUL in path', 'GET', `/open?path=${enc(library + '/a\u0000b.NEF')}`, {}],
		['folders: dir with ..', 'GET', '/api/folders/0/list?dir=../../..', {}],
		['folders: very long dir', 'GET', `/api/folders/0/list?dir=${'a/'.repeat(4000)}`, {}],
		['assets: key with ..', 'GET', `/api/assets/${enc('../../etc/passwd')}/meta`, {}],
		['clips: key with ..', 'GET', `/api/video/clips/${enc('../../etc/passwd')}/poster`, {}],
		['timeline: id with ..', 'GET', `/api/video/timelines/${enc('../x')}`, {}],
		['timeline: 30 MB of items', 'POST', '/api/video/timelines', { body: { name: 'x'.repeat(30 << 20) } }],
		['push plan: 60 000 files', 'POST', '/api/push/plan', { body: { files: Array.from({ length: 60000 }, (_, i) => ({ path: `X/${i}.MP4`, size: 1, modified: 0 })) } }],
		['push plan: paths with ..', 'POST', '/api/push/plan', { body: { files: [{ path: '../../../../etc/cron.d/x.MP4', size: 10, modified: 0 }, { path: 'X/../../y.NEF', size: 10, modified: 0 }, { path: '/abs/z.MP4', size: 10, modified: 0 }] } }],
		['push plan: odd names', 'POST', '/api/push/plan', { body: { files: [{ path: `X/${'é'.repeat(300)}.MP4`, size: 10, modified: 0 }, { path: 'X/a\u0000b.MP4', size: 10, modified: 0 }, { path: 'X/con.MP4', size: -5, modified: -1 }, { path: '', size: 0, modified: 0 }] } }],
		['import: name with ..', 'POST', `/api/video/imports?name=${enc('../../../escape.mp4')}&day=2026-12-08`, { body: Buffer.alloc(1000, 1) }],
		['import: very long name', 'POST', `/api/video/imports?name=${enc('l'.repeat(5000) + '.mp4')}&day=2026-12-08`, { body: Buffer.alloc(1000, 1) }],
		['import: odd day', 'POST', `/api/video/imports?name=a.mp4&day=${enc('../../2026')}`, { body: Buffer.alloc(1000, 1) }],
		['import: no length', 'POST', '/api/video/imports?name=nolen.mp4&day=2026-12-08', { body: (async function* () { yield Buffer.alloc(1000, 1); })() }],
		['import: longer than said', 'POST', '/api/video/imports?name=liar.mp4&day=2026-12-08', { body: (async function* () { yield Buffer.alloc(5000, 1); })(), headers: { 'content-length': '1000' } }],
		['import: 2^64 bytes said', 'POST', '/api/video/imports?name=huge.mp4&day=2026-12-08', { body: Buffer.alloc(10), headers: { 'content-length': '18446744073709551615' } }],
		['device: no token', 'POST', '/api/device/footage/uploads', { body: { take: 'a', name: 'b', size: 1, sha256: 'x', day: '2026-12-01' } }],
		['device: forged token', 'GET', '/api/device/capabilities', { headers: { authorization: `Bearer ${'A'.repeat(10000)}` } }],
		['header: 60 KB cookie', 'GET', '/api/capabilities', { headers: { cookie: 'a='.padEnd(60000, 'b') } }]
	];
	const results = [];
	for (const [what, method, url, o] of cases) {
		if (stopped) break;
		const r = await req(`limits`, method, url, { ...o, timeout: 60_000 });
		results.push(`${what}: ${r.status}`);
		// A body too large is refused (413) before it is read, and the connection closed under the rest of it: a client
		// still sending may see the reset instead of the answer.
		const early = /MB|60 000/.test(what) && r.status === 'error';
		check(early || (typeof r.status === 'number' && r.status < 500), `${what}: refused, not a server error`, `${r.status} ${text(r)}`);
		check(main.alive(), `${what}: the server is still running`);
	}
	const escaped = ['/escape.mp4', path.join(DATA, 'escape.mp4'), path.join(takes, '..', 'escape.mp4'), '/etc/cron.d/x.MP4'].filter((p) => fs.existsSync(p));
	check(escaped.length === 0, 'no file is written outside the folders', escaped.join(', '));
	return results.join('; ');
}

/** Broken photos and films: answered with a sentence, quickly; the server goes on. */
async function media(clips) {
	const out = [];
	for (const f of fs.readdirSync(path.join(library, 'broken'))) {
		const key = await keyOf(path.join(library, 'broken', f));
		if (!key) {
			out.push(`${f}: not opened`);
			continue;
		}
		for (const [label, method, url, body] of [
			['broken photo meta', 'GET', `/api/assets/${enc(key)}/meta`],
			['broken photo proxy', 'GET', `/api/assets/${enc(key)}/proxy`],
			['broken photo thumb', 'GET', `/api/assets/${enc(key)}/thumb`],
			['broken photo preview', 'POST', `/api/assets/${enc(key)}/preview`, { edit: {}, longEdge: 512 }]
		]) {
			const r = await req(label, method, url, { body, timeout: 60_000 });
			out.push(`${f} ${label.split(' ').pop()}: ${r.status}`);
			check(plainRefusal(r) || r.status === 200, `${f}: ${label} refused with a sentence, quickly`, `${r.status} ${text(r)}`);
		}
	}
	const broken = clips.filter((c) => /broken/.test(JSON.stringify(c)));
	const listedNames = broken.map((c) => c.file ?? c.name).join(', ');
	for (const c of broken) {
		for (const [label, method, url] of [
			['broken film poster', 'GET', `/api/video/clips/${enc(c.key)}/poster`],
			['broken film peaks', 'GET', `/api/video/clips/${enc(c.key)}/peaks`],
			['broken film proxy', 'POST', `/api/video/clips/${enc(c.key)}/proxy`]
		]) {
			const r = await req(label, method, url, { timeout: 60_000 });
			out.push(`${c.file ?? c.key} ${label.split(' ').pop()}: ${r.status}`);
			check(plainRefusal(r) || r.status < 300, `${c.file ?? c.key}: ${label} answered with a sentence`, `${r.status} ${text(r)}`);
		}
		// Its preview asked for ends, one way or the other.
		let v;
		for (let i = 0; i < 60; i++) {
			v = json(await req('broken film proxy', 'POST', `/api/video/clips/${enc(c.key)}/proxy`));
			if (!v || v.state === 'ready' || v.state === 'failed' || v.ready) break;
			await sleep(1000);
		}
		check(!v || v.state !== 'running', `${c.file ?? c.key}: its preview doesn't stay running`, JSON.stringify(v));
		if (v?.state === 'failed') check(typeof (v.error ?? v.message) === 'string', `${c.file ?? c.key}: its failed preview says why`, JSON.stringify(v));
	}
	check(main.alive(), 'the server is running after the broken files');
	return `broken films listed: ${listedNames || 'none'}; ${out.join('; ')}`;
}

/** A disk that fills: a second server whose videos folder, state and photos are on a small file system. */
async function disk() {
	if (!SMALL) return 'skipped: no --small-disk';
	for (const d of ['videos', 'state', 'render', 'library']) fs.mkdirSync(path.join(SMALL, d), { recursive: true });
	const photo = fs.readdirSync(library, { recursive: true }).map(String).find((f) => /\.(NEF|CR2)$/i.test(f) && !f.startsWith('broken'));
	fs.copyFileSync(path.join(library, photo), path.join(SMALL, 'library', path.basename(photo)));
	fs.writeFileSync(path.join(SMALL, 'config.toml'), `[devices]\nvideos = "${SMALL}/videos"\nvideos_reserve = 0\n`);
	const small = new Server('small', PORT + 2, ['--config', path.join(SMALL, 'config.toml'), '--state', path.join(SMALL, 'state'), '--cache', path.join(SMALL, 'render'), path.join(SMALL, 'library')]);
	await small.start();
	const base = small.base;
	const free = () => diskFreeGb(SMALL) * 1024;
	const out = [];
	// Imports until it is full.
	const clip = fs.readFileSync(path.join(films, 'day', 'clip-03.mp4'));
	const big = Buffer.concat(Array.from({ length: Math.ceil((8 << 20) / clip.length) }, () => clip));
	let i = 0;
	let last;
	for (; i < 200 && !stopped; i++) {
		last = await req('small: import', 'POST', `/api/video/imports?name=fill-${i}.mp4&day=2026-12-09`, { body: big, base, expectContinue: true });
		if (last.status !== 201) break;
	}
	out.push(`${i} imports of 8 MB, then ${last.status} with ${free().toFixed(0)} MB free`);
	check(last.status === 507, 'an import with no room left is refused with 507', `${last.status} ${text(last)}`);
	check(plainRefusal(last), 'and says so in a sentence', text(last));
	// Filled to the last few kilobytes by something else: what the server writes now fails, and says so.
	const filler = path.join(SMALL, 'filler');
	try {
		run('fallocate', ['-l', `${Math.max(0, Math.floor(free() * 2 ** 20) - 16384)}`, filler]);
	} catch {
		run('dd', ['if=/dev/zero', `of=${filler}`, 'bs=1M', `count=${Math.floor(free())}`]);
	}
	const key = await keyOf(path.join(SMALL, 'library', path.basename(photo)), base);
	const edit = json(await req('small: edit get', 'GET', `/api/assets/${enc(key)}/edit`, { base }));
	const save = await req('small: edit save (full)', 'PUT', `/api/assets/${enc(key)}/edit`, { base, body: { edit: { ...(edit?.edit ?? {}), saturation: 12 }, base: edit?.head ?? 'original' } });
	out.push(`a save on a full disk: ${save.status}`);
	check(save.status === 507 && /disk is full/.test(text(save)), 'a save on a full disk is refused with 507, saying the disk is full', `${save.status} ${text(save)}`);
	out.push(`(${text(save)})`);
	const tl = await req('small: timeline (full)', 'POST', '/api/video/timelines', { base, body: { name: 'full' } });
	out.push(`a timeline on a full disk: ${tl.status}`);
	check(tl.status !== 'error' && small.alive(), 'a timeline made on a full disk is answered, the server alive', `${tl.status} ${text(tl)}`);
	const pair = await req('small: pairing (full)', 'POST', '/api/devices/pairings', { base });
	out.push(`a pairing on a full disk: ${pair.status}`);
	check(pair.status === 200 || pair.status === 507, 'a pairing code on a full disk: made, or 507', `${pair.status} ${text(pair)}`);
	const imp = await req('small: import (full)', 'POST', `/api/video/imports?name=last.mp4&day=2026-12-09`, { body: clip, base, expectContinue: true });
	check(imp.status === 507, 'an import on a full disk: 507', `${imp.status} ${text(imp)}`);
	// A push upload whose piece meets the full disk mid-way.
	const plan = json(await req('small: plan', 'POST', '/api/push/plan', { base, body: { files: [{ path: 'C/PRIVATE/M4ROOT/CLIP/F0001.MP4', size: 4 << 20, modified: Date.UTC(2026, 11, 9) }] } }));
	const st = await req('small: push start (full)', 'POST', '/api/push/uploads', { base, body: { plan: plan?.plan, path: 'C/PRIVATE/M4ROOT/CLIP/F0001.MP4' } });
	// The plan already found no room: the upload is refused with the plan's reason (422), or 507 where room ran out since.
	check((st.status === 507 || st.status === 422) && /room/.test(text(st)), 'an upload with no room is refused at its start, saying so', `${st.status} ${text(st)}`);
	check(small.alive(), 'the small server is alive on a full disk');
	const health = await req('small: health (full)', 'GET', '/api/health', { base });
	check(health.status === 200, 'it answers on a full disk', `${health.status}`);
	// Room again: everything works.
	fs.rmSync(filler, { force: true });
	for (const f of fs.readdirSync(path.join(SMALL, 'videos'), { recursive: true }).map(String).filter((f) => f.includes('fill-'))) fs.rmSync(path.join(SMALL, 'videos', f), { force: true });
	const after = await req('small: edit save (room again)', 'PUT', `/api/assets/${enc(key)}/edit`, { base, body: { edit: { ...(edit?.edit ?? {}), saturation: 13 }, base: edit?.head ?? 'original' } });
	check(after.status === 200, 'with room again, a save works', `${after.status} ${text(after)}`);
	const imp2 = await req('small: import (room again)', 'POST', `/api/video/imports?name=again.mp4&day=2026-12-09`, { body: clip, base });
	check(imp2.status === 201, 'with room again, an import works', `${imp2.status} ${text(imp2)}`);
	const tl2 = await req('small: timeline (room again)', 'POST', '/api/video/timelines', { base, body: { name: 'again' } });
	check(tl2.status === 200 || tl2.status === 201, 'with room again, a timeline is made', `${tl2.status} ${text(tl2)}`);
	const listed = json(await req('small: timelines', 'GET', '/api/video/timelines', { base }));
	check(Array.isArray(listed?.timelines), 'the timelines kept before the disk filled are still read', JSON.stringify(listed).slice(0, 200));
	out.push(`room again: save ${after.status}, import ${imp2.status}, timeline ${tl2.status}`);
	await small.stop();
	servers.splice(servers.indexOf(small), 1);
	fs.rmSync(path.join(SMALL, 'videos'), { recursive: true, force: true });
	return out.join('; ');
}

/** The server killed mid-job and mid-upload, and started again. */
async function failure(keys, clips) {
	const out = [];
	// 1. ffmpeg killed under a running export, the decoder once, the encoder once: the job fails with a sentence,
	// never ends done with what was read before (a decoder killed closed its frames as at the end of the clip).
	const long = clips.find((c) => /long/.test(JSON.stringify(c)));
	const t = json(await req('timeline create', 'POST', '/api/video/timelines', { body: { name: 'Stress failure' } }));
	await req('timeline save', 'PUT', `/api/video/timelines/${t.id}`, { body: { ...t, width: 1920, height: 1080, fps_num: 30, items: [{ key: long.key, in_s: 0, out_s: 25 }] } });
	let job;
	for (const [role, pipe] of [['decoder', 'pipe:1'], ['encoder', 'pipe:0']]) {
		job = json(await req('timeline export', 'POST', `/api/video/timelines/${t.id}/export`))?.jobId;
		await sleep(3000);
		const killed = children(main.pid).filter((p) => {
			try {
				const cmd = fs.readFileSync(`/proc/${p}/cmdline`, 'utf8');
				return /ffmpeg/.test(cmd) && cmd.split('\0').includes(pipe);
			} catch {
				return false;
			}
		});
		for (const p of killed) process.kill(p, 'SIGKILL');
		const s1 = await pollJob(`/api/exports/${job}`, 180);
		out.push(`its ${role} killed mid-export (${killed.length}): ${s1.last?.kind ?? s1.state} (${JSON.stringify(s1.last?.data?.message ?? '').slice(0, 140)})`);
		if (!killed.length) continue;
		check(s1.last?.kind === 'failed', `an export whose ${role} was killed fails, not done nor stuck`, JSON.stringify(s1).slice(0, 300));
		if (s1.last?.kind === 'failed') check(/^The /.test(s1.last.data?.message ?? '') && !/os error/i.test(s1.last.data.message), 'and says why in a plain sentence', s1.last.data?.message);
	}
	// 2. The server killed mid-export: after it starts again, the export reads as failed, not exporting for ever.
	job = json(await req('timeline export', 'POST', `/api/video/timelines/${t.id}/export`))?.jobId;
	const photoExport = await (async () => {
		const e = json(await req('edit get', 'GET', `/api/assets/${enc(keys[0])}/edit`));
		return json(await req('export start', 'POST', '/api/exports', { body: { assetKey: keys[0], editEtag: e.etag, format: 'tiff' } }))?.jobId;
	})();
	await sleep(2500);
	await main.stop('SIGKILL');
	const up = await main.start();
	out.push(`killed mid-export, answering again in ${(up / 1000).toFixed(1)} s`);
	const list = json(await req('timeline exports', 'GET', `/api/video/timelines/${t.id}/exports`));
	const ex = (list?.exports ?? []).find((e) => e.id === job);
	out.push(`the interrupted export now reads ${JSON.stringify(ex && { state: ex.state, message: ex.message })}`);
	check(ex && ex.state === 'failed' && typeof ex.message === 'string', 'an export interrupted by a restart reads as failed, with a sentence, not "gone" or "exporting"', JSON.stringify(ex));
	const ph = await req('export status (after restart)', 'GET', `/api/exports/${photoExport}`);
	out.push(`the photo export's job after the restart: ${ph.status}`);
	check(ph.status === 404 || json(ph)?.finished, 'a photo export interrupted by a restart is not left running', `${ph.status} ${text(ph)}`);
	const outbox = path.join(DATA, 'render', 'outbox');
	const half = fs.existsSync(outbox) ? fs.readdirSync(outbox, { recursive: true }).map(String).filter((f) => f.includes(job)) : [];
	out.push(`its half-made files in the outbox: ${half.length}`);
	// It can be exported again.
	const again = json(await req('timeline export', 'POST', `/api/video/timelines/${t.id}/export`))?.jobId;
	const s2 = await pollJob(`/api/exports/${again}`, 300);
	check(s2.last?.kind === 'done', 'after the restart, the export is made again', JSON.stringify(s2).slice(0, 300));
	// 3. The server killed mid-upload: the upload resumes where it stopped, and the file is whole.
	const size = 200 << 20;
	const files = [{ path: 'RESTART/PRIVATE/M4ROOT/CLIP/R0001.MP4', size, modified: Date.UTC(2026, 11, 11) }];
	const plan = json(await req('push plan', 'POST', '/api/push/plan', { body: { files } }));
	const u = json(await req('push start', 'POST', '/api/push/uploads', { body: { plan: plan.plan, path: files[0].path } }));
	const first = await req('push piece', 'PATCH', `/api/push/uploads/${u.id}`, { body: sourceAt(size, 'restart', 0, 64 << 20), headers: { 'upload-offset': '0', 'content-length': String(64 << 20) } });
	check(first.status === 200, 'the first piece is taken', `${first.status}`);
	// The second piece arriving when the server dies.
	const dying = req('push piece (server killed)', 'PATCH', `/api/push/uploads/${u.id}`, {
		body: (async function* () {
			for await (const b of sourceAt(size, 'restart', 64 << 20, 128 << 20)) {
				yield b;
				await sleep(20);
			}
		})(),
		headers: { 'upload-offset': String(64 << 20), 'content-length': String(64 << 20) },
		timeout: 60_000
	});
	await sleep(600);
	await main.stop('SIGKILL');
	await dying;
	await main.start();
	// The plan was in memory: made again, and the same file resumes.
	const plan2 = json(await req('push plan', 'POST', '/api/push/plan', { body: { files } }));
	const u2r = await req('push start (after restart)', 'POST', '/api/push/uploads', { body: { plan: plan2.plan, path: files[0].path } });
	const u2 = json(u2r);
	out.push(`after the restart the upload resumes at ${((u2?.offset ?? 0) / 2 ** 20).toFixed(1)} MB (${u2r.status})`);
	check(u2r.status === 200 && u2?.id === u.id && u2.offset >= 64 << 20, 'after a restart, the upload resumes where it stopped', `${u2r.status} ${JSON.stringify(u2)}`);
	let offset = u2?.offset ?? 0;
	let done;
	while (offset < size && !stopped) {
		const to = Math.min(size, offset + (64 << 20));
		const r = await req('push piece', 'PATCH', `/api/push/uploads/${u2.id}`, { body: sourceAt(size, 'restart', offset, to), headers: { 'upload-offset': String(offset), 'content-length': String(to - offset) } });
		done = json(r);
		if (!check(r.status === 200, 'a piece after the restart is taken', `${r.status} ${text(r)}`)) break;
		offset = done.offset;
	}
	const where = done?.path && [path.join(takes, done.path), done.path].find((p) => fs.existsSync(p));
	if (check(!!where, 'the file resumed after the restart is filed', JSON.stringify(done))) {
		check(fileSha(where) === shaOf(size, 'restart'), 'and whole, byte for byte', where);
		fs.rmSync(where, { force: true });
	}
	await req('timeline delete', 'DELETE', `/api/video/timelines/${t.id}`);
	return out.join('; ');
}

/** A moderate load for a long while, watching for leaks. */
async function soak(keys, clips) {
	const alive = until(SOAK_MIN * 60);
	const good = clips.filter((c) => /clip-0/.test(JSON.stringify(c)));
	const t = json(await req('timeline create', 'POST', '/api/video/timelines', { body: { name: 'Stress soak' } }));
	await req('timeline save', 'PUT', `/api/video/timelines/${t.id}`, { body: { ...t, width: 640, height: 360, fps_num: 25, items: good.slice(0, 2).map((c) => ({ key: c.key, in_s: 0, out_s: 2 })) } });
	const listener = http.get(`${main.base}/api/events`, (res) => res.resume());
	listener.on('error', () => {});
	const loops = await Promise.all([
		session(0, keys, alive, { exportEvery: 6 }),
		session(1, keys, alive, { exportEvery: 6 }),
		(async () => {
			let n = 0;
			while (alive()) {
				n++;
				const c = good[n % good.length];
				await req('poster', 'GET', `/api/video/clips/${enc(c.key)}/poster`);
				await req('peaks', 'GET', `/api/video/clips/${enc(c.key)}/peaks`);
				const now = json(await req('timeline get', 'GET', `/api/video/timelines/${t.id}`));
				if (now) await req('timeline save', 'PUT', `/api/video/timelines/${t.id}`, { body: { ...now.timeline, name: `Soak ${n}` }, headers: { 'if-match': `"${now.head}"` } });
				if (n % 30 === 0) {
					const j = json(await req('timeline export', 'POST', `/api/video/timelines/${t.id}/export`))?.jobId;
					if (j) {
						const s = await pollJob(`/api/exports/${j}`, 300);
						check(s.last?.kind === 'done', 'a timeline export during the soak', JSON.stringify(s).slice(0, 200));
					}
				}
				await sleep(1000);
			}
			return n;
		})()
	]);
	listener.destroy();
	await req('timeline delete', 'DELETE', `/api/video/timelines/${t.id}`);
	// Judged by the floor of the server's memory, each five minutes' lowest: its peaks swing by gigabytes with the
	// renders under way. With glibc's default arenas the floor creeps up early and slows (1.0 → 1.26 GB in 30 min,
	// measured); with MALLOC_ARENA_MAX=2 it was flat at 0.9 GB from the tenth minute, so that creep is the allocator's
	// arenas, not a leak. A leak keeps rising: half as much again after the first five minutes fails.
	const floors = [];
	for (const s of samples.filter((x) => x.scenario === 'soak' && x.rss !== null)) {
		const w = Math.floor((s.t - samples.find((x) => x.scenario === 'soak').t) / 300);
		floors[w] = Math.min(floors[w] ?? Infinity, s.rss);
	}
	const settled = floors.filter((f) => f !== undefined);
	if (settled.length >= 4) {
		const [from, to] = [settled[1], settled[settled.length - 1]];
		check(to <= from * 1.5, 'the server\'s memory floor levels off (no leak)', `each 5 minutes' lowest RSS: ${settled.map((f) => f.toFixed(0)).join(', ')} MB`);
	}
	const th = samples.filter((x) => x.scenario === 'soak' && x.threads !== null).map((x) => x.threads);
	if (th.length) check(th[th.length - 1] <= th[0] + 64, 'its threads do not pile up', `${th[0]} → ${th[th.length - 1]}`);
	return `${SOAK_MIN} min: ${loops[0] + loops[1]} photo loops, ${loops[2]} video loops; each 5 minutes' lowest RSS ${settled.map((f) => f.toFixed(0)).join(', ')} MB`;
}

// ---------------------------------------------------------------- the report
const pct = (xs, p) => {
	if (!xs.length) return 0;
	const s = [...xs].sort((a, b) => a - b);
	return s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))];
};
/** Least-squares slope of y over t, per hour. */
const slope = (pts) => {
	const n = pts.length;
	if (n < 3) return 0;
	const mt = pts.reduce((a, p) => a + p.t, 0) / n;
	const my = pts.reduce((a, p) => a + p.y, 0) / n;
	const num = pts.reduce((a, p) => a + (p.t - mt) * (p.y - my), 0);
	const den = pts.reduce((a, p) => a + (p.t - mt) ** 2, 0);
	return den ? (num / den) * 3600 : 0;
};
const durations = [];
function report() {
	const ms = (x) => (x >= 10_000 ? `${(x / 1000).toFixed(1)} s` : `${x.toFixed(0)} ms`);
	const lines = [];
	lines.push(`# Stress test, ${new Date(started).toISOString().slice(0, 16).replace('T', ' ')}`);
	lines.push('');
	lines.push(stopped ? `**STOPPED:** ${stopped}.` : `**${problems.length ? 'FAILED' : 'PASSED'}:** ${checks} checks, ${problems.length} failed. ${((Date.now() - started) / 60000).toFixed(1)} minutes; each scenario's budget ${SECONDS} s${SOAK_MIN ? `, the soak ${SOAK_MIN} min` : ''}.`);
	lines.push('');
	lines.push('## Scenarios');
	lines.push('');
	lines.push('| Scenario | Time | What happened |');
	lines.push('|---|---|---|');
	for (const d of durations) lines.push(`| ${d.name} | ${d.s.toFixed(0)} s | ${String(d.summary).replace(/\|/g, '/').replace(/\n/g, ' ')} |`);
	if (problems.length) {
		lines.push('');
		lines.push('## Failed checks');
		lines.push('');
		for (const p of problems) lines.push(`- **${p.scenario}:** ${p.what}${p.detail ? ` — \`${p.detail.replace(/`/g, "'")}\`` : ''}`);
	}
	lines.push('');
	lines.push('## Requests');
	lines.push('');
	lines.push('| Request | n | p50 | p95 | max | errors | statuses |');
	lines.push('|---|---:|---:|---:|---:|---:|---|');
	for (const [label, s] of [...stats].sort()) {
		lines.push(`| ${label} | ${s.times.length} | ${ms(pct(s.times, 50))} | ${ms(pct(s.times, 95))} | ${ms(Math.max(...s.times))} | ${s.errors} | ${Object.entries(s.statuses).map(([k, v]) => `${k}×${v}`).join(' ')} |`);
	}
	// The server's use over time, per scenario: its start and end and highest.
	lines.push('');
	lines.push('## The server over time');
	lines.push('');
	lines.push('| Scenario | RSS MB (start → end, max) | threads (max) | open files (start → end, max) | children (max) | children\'s RSS MB (max) | GPU MB (max) | render cache MB (end) | outbox MB (end) | machine\'s available GB (min) |');
	lines.push('|---|---|---|---|---|---|---|---|---|---|');
	const by = new Map();
	for (const s of samples) {
		if (!by.has(s.scenario)) by.set(s.scenario, []);
		by.get(s.scenario).push(s);
	}
	const mx = (xs, k) => Math.max(...xs.map((s) => s[k] ?? 0));
	for (const [name, xs] of by) {
		const ok = xs.filter((s) => s.rss !== null);
		if (!ok.length) continue;
		const [a, b] = [ok[0], ok[ok.length - 1]];
		lines.push(`| ${name} | ${a.rss.toFixed(0)} → ${b.rss.toFixed(0)}, ${mx(ok, 'rss').toFixed(0)} | ${mx(ok, 'threads')} | ${a.fds} → ${b.fds}, ${mx(ok, 'fds')} | ${mx(ok, 'children')} | ${mx(ok, 'childRss').toFixed(0)} | ${xs[0].gpu === null ? 'n/a' : mx(xs, 'gpu')} | ${b.cache.toFixed(0)} | ${b.outbox.toFixed(0)} | ${Math.min(...xs.map((s) => s.available)).toFixed(1)} |`);
	}
	const soakS = samples.filter((s) => s.scenario === 'soak' && s.rss !== null);
	if (soakS.length > 10) {
		const second = soakS.slice(Math.floor(soakS.length / 2));
		const g = (k) => slope(second.map((s) => ({ t: s.t, y: s[k] })));
		lines.push('');
		lines.push(`**Soak, its second half:** RSS ${g('rss').toFixed(1)} MB/h, open files ${g('fds').toFixed(1)}/h, threads ${g('threads').toFixed(1)}/h, render cache ${g('cache').toFixed(1)} MB/h, outbox ${g('outbox').toFixed(1)} MB/h${second[0].gpu === null ? '' : `, GPU ${g('gpu').toFixed(1)} MB/h`}.`);
	}
	lines.push('');
	lines.push(`Samples every 2 s: \`samples.tsv\`. The server's log: \`server-main.log\`.`);
	fs.writeFileSync(path.join(OUT, 'report.md'), lines.join('\n') + '\n');
	const cols = ['t', 'scenario', 'rss', 'threads', 'fds', 'children', 'childRss', 'gpu', 'cache', 'outbox', 'available'];
	fs.writeFileSync(path.join(OUT, 'samples.tsv'), [cols.join('\t'), ...samples.map((s) => cols.map((c) => (typeof s[c] === 'number' ? Math.round(s[c] * 10) / 10 : s[c])).join('\t'))].join('\n') + '\n');
}

// ---------------------------------------------------------------- the run
async function step(name, fn) {
	if (!wanted(name) || stopped) return;
	scenario = name;
	log(`scenario ${name}`);
	const t0 = Date.now();
	let summary;
	try {
		summary = await fn();
	} catch (e) {
		summary = `threw: ${e.stack ?? e}`;
		check(false, 'the scenario ran to its end', String(e.message ?? e));
	}
	if (!stopped && !main.alive()) {
		check(false, 'the server is still running after the scenario', JSON.stringify(main.exited));
		await main.start().catch(() => {});
	}
	durations.push({ name, s: (Date.now() - t0) / 1000, summary });
	log(`  ${summary}`);
	report();
}

let code = 0;
try {
	guard();
	if (stopped) throw new Error(stopped);
	const raws = prepare();
	main.args = ['--config', path.join(DATA, 'config.toml'), '--state', path.join(DATA, 'state'), '--cache', path.join(DATA, 'render'), library];
	const up = await main.start();
	log(`server up in ${(up / 1000).toFixed(1)} s`);
	const keys = [];
	for (const r of raws) {
		const k = await keyOf(path.join(library, r));
		if (k) keys.push(k);
	}
	check(keys.length >= 2, 'the photos open', `${keys.length} of ${raws.length}`);
	// The library of films read once.
	await req('library scan', 'PUT', '/api/video/library', { body: { scan: true } });
	let clips = [];
	for (let i = 0; i < 60 && clips.filter((c) => !/broken/.test(JSON.stringify(c))).length < 10; i++) {
		clips = await clipKeys();
		await sleep(1000);
	}
	log(`${keys.length} photos, ${clips.length} films`);
	let timeline;
	await step('sessions', () => sessions(keys));
	await step('same-photo', () => samePhoto(keys[1]));
	await step('same-timeline', async () => {
		const r = await sameTimeline(clips);
		timeline = r.timeline;
		return r.summary;
	});
	await step('events', async () => {
		if (!timeline) timeline = (await sameTimeline(clips)).timeline;
		return events(timeline);
	});
	await step('video', () => videoBurst(clips));
	await step('exports', () => videoExports(clips));
	await step('pictures', async () => {
		// A RAW and a JPEG imported as pictures, their previews asked for at once.
		const out = [];
		for (const f of [raws.find((r) => /NEF$/i.test(r)), fs.readdirSync(library, { recursive: true }).map(String).find((f) => /JPE?G$/i.test(f))].filter(Boolean)) {
			const r = await req('import picture', 'POST', `/api/video/imports?name=${enc(path.basename(f))}&day=2026-12-12`, { body: fs.readFileSync(path.join(library, f)) });
			const v = json(r);
			check(r.status === 201 && v?.kind === 'picture', `${path.basename(f)} is imported as a picture`, `${r.status} ${text(r)}`);
			if (!v?.key) continue;
			const all = await Promise.all(Array.from({ length: 6 }, () => req('picture preview', 'GET', `/api/video/pictures/${enc(v.key)}/preview`, { timeout: 120_000 })));
			check(all.every((p) => p.status === 200), `${path.basename(f)}: its previews, six at once`, all.map((p) => p.status).join(','));
			out.push(`${path.basename(f)}: ${all.map((p) => p.status).join(',')}`);
		}
		return out.join('; ');
	});
	await step('uploads', uploads);
	await step('imports', imports);
	await step('device', device);
	await step('limits', () => limits(keys[0]));
	await step('media', () => media(clips));
	await step('disk', disk);
	await step('failure', () => failure(keys, clips));
	await step('soak', () => soak(keys, clips));
} catch (e) {
	check(false, 'the run', e.stack ?? String(e));
} finally {
	clearInterval(sampler);
	for (const s of [...servers]) await s.stop();
	report();
	code = stopped ? 3 : problems.length ? 1 : 0;
	log(`report: ${path.join(OUT, 'report.md')} — ${checks} checks, ${problems.length} failed${stopped ? `; stopped: ${stopped}` : ''}`);
}
process.exit(code);
