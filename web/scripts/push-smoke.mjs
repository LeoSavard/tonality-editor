// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Send footage (modules `devices`, `video` and `intake`; docs/VIDEO.md, "Send footage"): a folder made here — a camera's
// card with two photos (one with its .XMP), a short clip with Sony's M01.XML, the card's MEDIAPRO.XML and a THMBNL
// thumbnail, and a phone take with its ref/ folder — chosen on the Send footage page at 1440 × 900, planned, sent, and
// each file found where it belongs: the photos by their own dates through the editing folder's template, the clip in
// its day's folder of the videos folder, the take as the phone files its own. Then at 390 × 844 the same folder again:
// everything already here. Screenshots of each step go to <out>.
//
//   node web/scripts/push-smoke.mjs <base-url> <data dir> <photo> <photo> <out>
//
// Against `./dev/serve` with TONALITY_FEATURES=full and dev/release/config/video.toml (dev/release-check's `video`
// profile): `[devices] videos` is <data>/takes, the editing folder <data>/sent, filed by month.
import { chromium } from 'playwright';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { basename, join } from 'node:path';

const [base, data, photoA, photoB, out] = process.argv.slice(2);
if (!out) throw new Error('usage: push-smoke.mjs <base-url> <data dir> <photo> <photo> <out>');
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};

const caps = await (await fetch(`${base}/api/capabilities`)).json();
check(caps.push === true, 'the server takes folders sent from a computer');

// The folder: a camera's card and a phone take, side by side.
const card = join(out, 'push-card');
rmSync(card, { recursive: true, force: true });
const dcim = join(card, 'DCIM/100NIKON');
const clips = join(card, 'PRIVATE/M4ROOT/CLIP');
const take = join(card, 'Takes/run-20261212-114726-smoke/take-01');
for (const d of [dcim, clips, join(card, 'PRIVATE/M4ROOT/THMBNL'), join(take, 'ref')]) mkdirSync(d, { recursive: true });
copyFileSync(photoA, join(dcim, basename(photoA)));
copyFileSync(photoB, join(dcim, basename(photoB)));
const stemA = basename(photoA).replace(/\.[^.]+$/, '');
writeFileSync(join(dcim, `${stemA}.XMP`), '<x:xmpmeta xmlns:x="adobe:ns:meta/"/>\n');
execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=25:d=1', '-c:v', 'libsvtav1', '-pix_fmt', 'yuv420p', '-metadata', 'creation_time=2026-12-01T10:00:00Z', join(clips, 'C0001.MP4')]);
writeFileSync(join(clips, 'C0001M01.XML'), '<NonRealTimeMeta/>\n');
writeFileSync(join(card, 'PRIVATE/M4ROOT/MEDIAPRO.XML'), '<MediaProfile/>\n');
writeFileSync(join(card, 'PRIVATE/M4ROOT/THMBNL/C0001T01.JPG'), 'not a picture');
writeFileSync(join(take, '20261212-114726.mosaic'), Buffer.alloc(300_000, 7));
writeFileSync(join(take, 'mosaic.json'), JSON.stringify({ movie: '20261212-114726.mosaic' }));
writeFileSync(join(take, 'mosaic-frames.jsonl'), '{}\n');
writeFileSync(join(take, 'ref/frame00001.json'), '{}');
writeFileSync(join(card, 'notes.txt'), 'not footage');

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	// ---------- a computer: the plan, then everything sent
	const wide = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
	await wide.goto(base, { waitUntil: 'load' });
	await wide.getByRole('link', { name: /Send footage/ }).click();
	await wide.getByRole('heading', { name: 'Send footage' }).waitFor();
	await wide.screenshot({ path: join(out, 'push-choose-1440.png') });
	await wide.getByTestId('folder-input').setInputFiles(card);
	const summary = wide.getByTestId('summary');
	await summary.waitFor({ timeout: 30_000 });
	const said = await summary.textContent();
	check(/2 photos, 1 video, 1 phone take to send/.test(said), `the plan: ${said}`);
	check(/1 not readable here/.test(said) && /2 left out/.test(said), 'the notes not readable here, the index and thumbnail left out');
	await wide.getByText('Where each file goes').click();
	await wide.screenshot({ path: join(out, 'push-plan-1440.png'), fullPage: true });
	// Sent slowly (the browser's upload held to 16 MB/s), paused part way, and resumed where each file stopped.
	const cdp = await wide.context().newCDPSession(wide);
	await cdp.send('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: 16e6 });
	await wide.getByRole('button', { name: /^Send \d+ files?$/ }).click();
	await wide.getByRole('button', { name: 'Pause' }).waitFor();
	await wide.waitForTimeout(1500);
	await wide.screenshot({ path: join(out, 'push-sending-1440.png'), fullPage: true });
	await wide.getByRole('button', { name: 'Pause' }).click();
	await wide.getByText(/^Paused at .* of .*\.$/).waitFor();
	const paused = await wide.getByText(/^Paused at .* of .*\.$/).textContent();
	check(!/^Paused at 0 /.test(paused), `paused part way: ${paused}`);
	await wide.screenshot({ path: join(out, 'push-paused-1440.png'), fullPage: true });
	await cdp.send('Network.emulateNetworkConditions', { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
	await wide.getByRole('button', { name: 'Resume' }).click();
	await wide.getByTestId('result').waitFor({ timeout: 120_000 });
	const result = await wide.getByTestId('result').textContent();
	check(/^9 files sent · 0 already here, skipped · 1 refused or not readable here\.$/.test(result.trim()), `sent: ${result}`);
	await wide.screenshot({ path: join(out, 'push-done-1440.png'), fullPage: true });

	// ---------- where each landed
	const dayOf = (photo) => {
		const v = JSON.parse(execFileSync('exiftool', ['-j', '-d', '%Y-%m-%d', '-DateTimeOriginal', photo]))[0].DateTimeOriginal;
		const [y, m] = v.split('-');
		const month = new Date(Date.UTC(+y, +m - 1, 1)).toLocaleString('en', { month: 'long', timeZone: 'UTC' });
		return `${y}/${m}.${month}/${v}`;
	};
	const sentA = join(data, 'sent', dayOf(photoA), basename(photoA));
	check(existsSync(sentA) && readFileSync(sentA).equals(readFileSync(photoA)), `${basename(photoA)} filed by its date, whole after the pause: ${sentA}`);
	check(existsSync(join(data, 'sent', dayOf(photoA), `${stemA}.XMP`)), 'its .XMP beside it');
	const sentB = join(data, 'sent', dayOf(photoB), basename(photoB));
	check(existsSync(sentB) && readFileSync(sentB).equals(readFileSync(photoB)), `${basename(photoB)} filed by its date, whole`);
	const day = join(data, 'takes/2026/2026-12-01');
	check(existsSync(join(day, 'C0001.MP4')) && existsSync(join(day, 'C0001M01.XML')), 'the clip and its XML in the day of its CreateDate');
	const filedTake = join(data, 'takes/2026/2026-12-12/run-20261212-114726-smoke/take-01');
	check(['20261212-114726.mosaic', 'mosaic.json', 'mosaic-frames.jsonl', 'ref/frame00001.json'].every((f) => existsSync(join(filedTake, f))), 'the take filed whole, ref/ and all, on its run\'s day');
	const everywhere = (dir) => (existsSync(dir) ? readdirSync(dir, { recursive: true }).map(String) : []);
	const all = [...everywhere(join(data, 'takes')), ...everywhere(join(data, 'sent'))];
	check(!all.some((f) => /MEDIAPRO|THMBNL|C0001T01|notes\.txt/.test(f)), 'nothing of the index, the thumbnails or the notes sent');
	check(!all.some((f) => /\.push\.part$/.test(f)), 'nothing left half-sent');

	// The clip is a clip of the library at once.
	const library = await (await fetch(`${base}/api/video/clips?limit=500`)).json();
	const listed = JSON.stringify(library);
	check(listed.includes('C0001.MP4'), 'the clip is in the video library');

	// ---------- a phone: the same folder again, everything already here
	const narrow = await (await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true })).newPage();
	await narrow.goto(`${base}/send`, { waitUntil: 'load' });
	await narrow.getByRole('button', { name: 'Choose a folder…' }).waitFor();
	await narrow.screenshot({ path: join(out, 'push-choose-390.png') });
	await narrow.getByTestId('folder-input').setInputFiles(card);
	await narrow.getByTestId('summary').waitFor({ timeout: 30_000 });
	const again = await narrow.getByTestId('summary').textContent();
	check(/^Nothing to send · 9 already here/.test(again), `sent again: ${again}`);
	await narrow.getByText('Where each file goes').click();
	await narrow.screenshot({ path: join(out, 'push-again-390.png'), fullPage: true });
} finally {
	await browser.close();
}
console.log('push-smoke: all checks passed');
