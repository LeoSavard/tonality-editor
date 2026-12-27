// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The Send footage command-line tool (modules `devices`, `video` and `intake`; docs/SEND.md): a computer set up from
// the Send footage page (From a computer's Terminal → Set up a computer…), its line run as a Terminal would run it,
// which installs `tonality-send` from the server and pairs the computer. Paired alone, it may not send: the line, status
// and a plan each say plainly to give it library access in Settings → Devices, and fail. Given it there by the route
// Settings → Devices uses (the owner, 2026-12-27: by hand, as for a phone), the tool against
// a camera's card mounted as a volume — two photos (one with its .XMP), a clip with Sony's M01.XML, the card's
// MEDIAPRO.XML and a THMBNL thumbnail, a hidden file and folder, a note, and a phone take — listed by number, planned
// with --dry-run (nothing sent), sent slowly and stopped part way, sent again (resumed where it stopped), every file
// then where the plan said, byte for byte; a third time, everything already here. Its failures exit non-zero with a
// sentence. Screenshots of the page go to <out>.
//
//   node web/scripts/send-cli-smoke.mjs <base-url> <data dir> <photo> <photo> <out>
//
// Against `./dev/serve` with TONALITY_FEATURES=full and dev/release/config/video.toml (dev/release-check's `video`
// profile): `[devices] videos` is <data>/takes, the editing folder Sent, <data>/sent, filed by month. The release
// check reaches the server through Docker's port, as a proxy would: the tool's requests say https
// (`X-Forwarded-Proto`, as a proxy in front adds it), through TONALITY_SEND_CURL_OPTS.
import { chromium } from 'playwright';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { basename, extname, join } from 'node:path';

const [base, data, photoA, photoB, out] = process.argv.slice(2);
if (!out) throw new Error('usage: send-cli-smoke.mjs <base-url> <data dir> <photo> <photo> <out>');
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.push === true, 'the server takes folders sent from a computer');

// ---------- the card, mounted as a volume
const volumes = join(out, 'volumes');
rmSync(volumes, { recursive: true, force: true });
const card = join(volumes, 'NIKON D850');
const dcim = join(card, 'DCIM/100NIKON');
const clips = join(card, 'PRIVATE/M4ROOT/CLIP');
const take = join(card, 'Takes/run-20261213-101010-cli/take-01');
for (const d of [dcim, clips, join(card, 'PRIVATE/M4ROOT/THMBNL'), join(take, 'ref'), join(card, '.Spotlight-V100/Store-V2')]) mkdirSync(d, { recursive: true });
// The fixtures under names of their own: the push smoke sends the same photos by their names into the same server.
const nameA = `DSC_7001${extname(photoA)}`;
const nameB = `DSC_7002${extname(photoB)}`;
copyFileSync(photoA, join(dcim, nameA));
copyFileSync(photoB, join(dcim, nameB));
writeFileSync(join(dcim, 'DSC_7001.XMP'), '<x:xmpmeta xmlns:x="adobe:ns:meta/"/>\n');
writeFileSync(join(dcim, `._${nameA}`), 'AppleDouble');
execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=25:d=1', '-c:v', 'libsvtav1', '-pix_fmt', 'yuv420p', '-metadata', 'creation_time=2026-12-01T10:00:00Z', join(clips, 'C0101.MP4')]);
writeFileSync(join(clips, 'C0101M01.XML'), '<NonRealTimeMeta/>\n');
writeFileSync(join(card, 'PRIVATE/M4ROOT/MEDIAPRO.XML'), '<MediaProfile/>\n');
writeFileSync(join(card, 'PRIVATE/M4ROOT/THMBNL/C0101T01.JPG'), 'not a picture');
writeFileSync(join(card, '.Spotlight-V100/Store-V2/index'), 'the Mac\'s own');
writeFileSync(join(card, 'notes.txt'), 'not footage');
const mosaic = Buffer.alloc(12_000_000);
for (let i = 0; i < mosaic.length; i++) mosaic[i] = (i * 31 + (i >> 9)) & 255;
writeFileSync(join(take, '20261213-101010.mosaic'), mosaic);
writeFileSync(join(take, 'mosaic.json'), JSON.stringify({ movie: '20261213-101010.mosaic' }));
writeFileSync(join(take, 'ref/frame00001.json'), '{}');
// Each photo and the clip last changed on the day it says it was taken, so the plan's day is the day each is filed by.
const taken = (file) => {
	const v = JSON.parse(execFileSync('exiftool', ['-j', '-d', '%Y-%m-%dT%H:%M:%S', '-DateTimeOriginal', file]))[0].DateTimeOriginal;
	return new Date(v);
};
for (const f of [nameA, 'DSC_7001.XMP']) utimesSync(join(dcim, f), taken(photoA), taken(photoA));
utimesSync(join(dcim, nameB), taken(photoB), taken(photoB));
for (const f of ['C0101.MP4', 'C0101M01.XML']) utimesSync(join(clips, f), new Date('2026-12-01T10:00:00'), new Date('2026-12-01T10:00:00'));

// ---------- the page: a computer set up, its line
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
let line;
try {
	const wide = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
	await wide.goto(`${base}/send`, { waitUntil: 'load' });
	await wide.getByText("From a computer's Terminal").click();
	await wide.getByRole('button', { name: 'Set up a computer…' }).click();
	const shown = wide.getByTestId('install-line');
	await shown.waitFor();
	line = (await shown.locator('span').first().textContent()).trim();
	check(new RegExp(`^curl -fsSL \\S+/api/device/send/install \\| sh -s -- [0-9a-f]{32}$`).test(line), `the page's line: ${line}`);
	const step = await wide.getByTestId('library-step').textContent();
	check(/Then give it library access in Settings → Devices/.test(step) && /Until then it can't send\./.test(step), 'beside it, the step that comes next: library access in Settings → Devices');
	await wide.screenshot({ path: join(out, 'send-cli-line-1440.png'), fullPage: true });
	const narrow = await (await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true })).newPage();
	await narrow.goto(`${base}/send`, { waitUntil: 'load' });
	await narrow.getByText("From a computer's Terminal").click();
	await narrow.getByText('tonality-send list').waitFor();
	await narrow.screenshot({ path: join(out, 'send-cli-terminal-390.png'), fullPage: true });
} finally {
	await browser.close();
}
const code = line.split(' ').pop();

// ---------- installed and paired, as the line does it in a Terminal: a home of its own, a login shell's PATH
const home = join(out, 'home');
rmSync(home, { recursive: true, force: true });
mkdirSync(home, { recursive: true });
const env = {
	HOME: home,
	PATH: '/usr/bin:/bin',
	SHELL: '/bin/zsh',
	LANG: 'C.UTF-8',
	// The tool's requests say https, as the proxy in front of a real server says for them.
	TONALITY_SEND_CURL_OPTS: '-H X-Forwarded-Proto:https',
	// The page's line names the address the browser used; this run reaches the same server through Docker's port.
	TONALITY_SEND_SERVER: base,
	TONALITY_SEND_VOLUMES: volumes
};
const installing = line.replace('curl -fsSL ', "curl -fsSL -H 'X-Forwarded-Proto: https' ");
const install = spawnSync('sh', ['-c', installing], { env, encoding: 'utf8' });
console.log(install.stdout + install.stderr);
const plainly = (text) =>
	new RegExp(`^This computer is paired\\. Give it library access in Settings → Devices on ${base.replace(/[.]/g, '\\.')} \\(it is listed there as ".+ \\(tonality-send\\)": tick Can open this server's photos and films\\), then run tonality-send again\\.$`, 'm').test(text);
check(install.status === 1 && plainly(install.stderr), `paired alone, the line says to give it library access, and fails (exit ${install.status})`);
const tool = join(home, '.local/bin/tonality-send');
check(existsSync(tool) && (statSync(tool).mode & 0o777) === 0o755, `installed at ~/.local/bin/tonality-send, executable`);
check(readFileSync(join(home, '.zprofile'), 'utf8').includes(`export PATH="${join(home, '.local/bin')}:$PATH"`), 'its folder added to the PATH in ~/.zprofile');
const config = join(home, '.config/tonality-send/config');
check(existsSync(config) && (statSync(config).mode & 0o777) === 0o600, 'the token kept in ~/.config/tonality-send/config, mode 600');
check(/^Paired with /m.test(install.stdout), 'paired');
const devices = await (await fetch(`${base}/api/devices`)).json();
const me = devices.find((d) => d.name.endsWith('(tonality-send)'));
check(me && !me.grants.includes('library'), `listed in Settings → Devices, without library access: ${me?.name}`);
const twice = spawnSync('sh', ['-c', installing], { env, encoding: 'utf8' });
check(twice.status !== 0 && /That pairing code doesn't work/.test(twice.stderr), 'the line works once: a second run is refused');

/** The tool, its exit status and what it wrote. */
const run = (args, more = {}) => {
	const r = spawnSync(tool, args, { env: { ...env, ...more }, encoding: 'utf8' });
	return { status: r.status, out: r.stdout, err: r.stderr, all: r.stdout + r.stderr };
};

// ---------- not allowed to send yet: said plainly, and a failure
const early = run(['status']);
check(early.status === 1 && plainly(early.err), 'status, before library access: the plain sentence, exit 1');
const refusedPlan = run(['--dry-run', '1']);
check(refusedPlan.status === 1 && plainly(refusedPlan.err), 'a plan, before library access: the plain sentence, exit 1');
// Given it, as the owner does in Settings → Devices.
const granted = await fetch(`${base}/api/devices/${me.id}/grants`, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ library: true }) });
check(granted.ok && (await granted.json()).grants.includes('library'), 'library access given in Settings → Devices');

// ---------- the volumes, by number
const listed = run(['list']);
check(listed.status === 0 && /^\s*1\s+NIKON D850\s+camera card/m.test(listed.out), `listed by number: ${listed.out.split('\n')[0]}`);
const status = run(['status']);
check(status.status === 0 && /It may send footage/.test(status.out) && /Photos: Sent ›/.test(status.out), 'status: paired, and where each kind goes');

// ---------- the dry run: the plan, nothing sent
const dry = run(['--dry-run', '1']);
console.log(dry.all);
check(dry.status === 0, 'the dry run exits 0');
for (const [re, what] of [
	[/^NIKON D850 \(.*\): 12 files$/m, 'twelve files listed (nothing of the hidden folder)'],
	[/^ {2}Photos: 2 \(/m, 'two photos'],
	[/^ {2}Videos: 1 \(/m, 'one clip'],
	[/^ {2}The phone's takes: 1, 3 files/m, 'one take of three files'],
	[/^ {2}Sidecars: 2 /m, 'the .XMP and the clip\'s XML'],
	[/^ {2}Not readable here: 1 \(notes\.txt\)$/m, 'the note not readable here'],
	[/^ {2}Left out: 3 \(a hidden file, a thumbnail the camera made, the card's own index of its clips\)$/m, 'the AppleDouble file, the thumbnail and the index left out'],
	[/^ {4}Sent › \d{4}\/\d\d\.\w+\/\d{4}-\d\d-\d\d +1$/m, 'each photo under the photo folder, by its scheme'],
	[/^ {4}Videos › 2026\/2026-12-13\/run-20261213-101010-cli\/take-01 +3$/m, "the take on its run's day"],
	[/^Dry run: nothing was sent\.$/m, 'said: nothing sent']
])
	check(re.test(dry.out), `the plan says ${what}`);
const plan = JSON.parse(run(['--dry-run', '--json', '1']).out);
const going = plan.files.filter((f) => f.state === 'send');
check(going.length === 8, `the plan sends 8 files: ${going.map((f) => f.name).join(', ')}`);
const roots = { Sent: join(data, 'sent'), Videos: join(data, 'takes') };
const landing = (f) => join(roots[f.folder] ?? `<no folder ${f.folder}>`, f.dest);
check(going.every((f) => !existsSync(landing(f))), 'nothing filed by the dry run');

// ---------- sent slowly, stopped part way
const parts = () => [join(data, 'sent'), join(data, 'takes')].flatMap((d) => (existsSync(d) ? readdirSync(d, { recursive: true }).map(String).filter((f) => f.endsWith('.push.part')).map((f) => join(d, f)) : []));
const slow = spawn(tool, ['--yes', '1'], {
	env: { ...env, TONALITY_SEND_CURL_OPTS: `${env.TONALITY_SEND_CURL_OPTS} --limit-rate 1000k`, TONALITY_SEND_PIECE: '2000000' },
	detached: true,
	stdio: ['ignore', 'pipe', 'pipe']
});
let said = '';
slow.stdout.on('data', (b) => (said += b));
slow.stderr.on('data', (b) => (said += b));
const ended = new Promise((resolve) => slow.on('exit', (c, s) => resolve(c ?? s)));
for (let i = 0; i < 200 && !parts().some((p) => statSync(p).size > 2_000_000); i++) await new Promise((r) => setTimeout(r, 100));
process.kill(-slow.pid, 'SIGINT');
const stoppedWith = await ended;
console.log(said);
check(stoppedWith === 130, `stopped with Ctrl-C: exit ${stoppedWith}`);
check(/Stopped\. What arrived is kept on the server: run the same command again/.test(said), 'said how to go on');
const partial = parts().map((p) => statSync(p).size);
check(partial.length === 1 && partial[0] > 0, `a file stopped part way waits on the server: ${partial} bytes`);

// ---------- sent again: resumed, then every file where the plan said
const again = run(['--yes', '--verbose', '1']);
console.log(again.all);
check(again.status === 0, `sent (exit ${again.status})`);
check(/^ {2}resumed NIKON D850\/\S.* at [\d.]+ MB of [\d.]+ MB$/m.test(again.out), 'the stopped file resumed where it stopped');
check(/^Done: \d files sent \(.*\)( · \d+ already here)?\.$/m.test(again.out), 'said what was sent');
for (const f of going) {
	const local = join(volumes, f.path);
	check(existsSync(landing(f)) && readFileSync(landing(f)).equals(readFileSync(local)), `${f.path} → ${f.folder} › ${f.dest}, byte for byte`);
}
const everywhere = [join(data, 'sent'), join(data, 'takes')].flatMap((d) => readdirSync(d, { recursive: true }).map(String));
check(!everywhere.some((f) => /MEDIAPRO|THMBNL|C0101T01|notes\.txt|\._DSC_7001|Spotlight/.test(f)), 'nothing of the index, the thumbnails, the note or the hidden files sent');
check(parts().length === 0, 'nothing left half-sent');

// ---------- a third time: everything already here
const third = run(['--yes', '1']);
check(third.status === 0 && /^ {2}Already here: 8$/m.test(third.out) && /^Nothing to send/m.test(third.out), 'sent again: everything already here');
const replanned = JSON.parse(run(['--dry-run', '--json', '1']).out);
check(replanned.files.filter((f) => f.state === 'send').length === 0 && replanned.counts.here === 8, 'the plan agrees: 8 here, none to send');

// ---------- failures: a non-zero exit and a sentence
const nowhere = run(['--yes', join(out, 'no-such-folder')]);
check(nowhere.status === 1 && /^No such folder: /m.test(nowhere.err), `a folder that isn't there: ${nowhere.err.trim()}`);
const wrong = run(['--frobnicate']);
check(wrong.status === 2 && /doesn't know --frobnicate/.test(wrong.err), 'an option it doesn\'t know: exit 2');
const missing = run(['9']);
check(missing.status === 1 && /There is no volume 9 here/.test(missing.err), 'a volume number with no volume');
const unpairedHome = join(out, 'home-unpaired');
mkdirSync(unpairedHome, { recursive: true });
const unpaired = run(['--dry-run', '1'], { HOME: unpairedHome });
check(unpaired.status === 1 && /isn't paired with/.test(unpaired.err), `a computer not paired: ${unpaired.err.trim()}`);
const away = run(['--dry-run', '1'], { TONALITY_SEND_SERVER: 'http://127.0.0.1:9' });
check(away.status === 1 && /^Couldn't reach http:\/\/127\.0\.0\.1:9: /m.test(away.err), 'a server that does not answer');

// ---------- unpaired: forgotten here and on the server
const gone = run(['unpair']);
check(gone.status === 0 && !existsSync(config), 'unpaired: the token is gone from this computer');
const after = await (await fetch(`${base}/api/devices`)).json();
check(!after.some((d) => d.id === me.id), 'and from Settings → Devices');
console.log(`send-cli-smoke: all checks passed (${basename(tool)})`);
