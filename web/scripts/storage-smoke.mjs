// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Settings → Storage (modules `devices`, `video` and `intake`; docs/UI.md, "Storage"; docs/VIDEO.md, "Storage
// settings"): at 390 × 844, as on the owner's iPhone, a camera's clips set to By year on the Settings page, the example
// following as it is chosen, and saved; then one clip sent through Send footage, whose plan names the new place
// (`Videos · <year>`) and which lands there, everything filed before left where it was; then Use the configuration's,
// and the settings are as they started. The phone's route (`/api/device/storage`) says the same, and `304` once read.
// Screenshots of each step go to <out>.
//
//   node web/scripts/storage-smoke.mjs <base-url> <data dir> <out>
//
// Against `./dev/serve` with TONALITY_FEATURES=full and dev/release/config/video.toml (dev/release-check's `video`
// profile): `[devices] videos` is <data>/takes.
import { chromium } from 'playwright';
import { existsSync, mkdirSync, readdirSync, rmSync, utimesSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

const [base, data, out] = process.argv.slice(2);
if (!out) throw new Error('usage: storage-smoke.mjs <base-url> <data dir> <out>');
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};
const settings = async () => (await fetch(`${base}/api/settings/storage`)).json();
const clipsOf = (s) => s.kinds.find((k) => k.kind === 'clips');

const start = await settings();
const before = clipsOf(start);
check(before && before.folder === 'Videos' && !before.setHere, `clips go to the videos folder by the configuration's scheme: ${before?.example}`);
check(start.mayChange === true, 'with no sign-in, the one person here may change them');

// What is filed already, to see that nothing moves.
const takes = join(data, 'takes');
const listing = (dir) => (existsSync(dir) ? readdirSync(dir, { recursive: true }).map(String).filter((f) => !f.startsWith('.')) : []);
const filedBefore = listing(takes).filter((f) => /\.[A-Za-z0-9]+$/.test(f));

// A card holding one clip, made on a day of its own.
const card = join(out, 'storage-card');
rmSync(card, { recursive: true, force: true });
const clips = join(card, 'PRIVATE/M4ROOT/CLIP');
mkdirSync(clips, { recursive: true });
const clip = join(clips, 'S0001.MP4');
execFileSync('ffmpeg', ['-v', 'error', '-y', '-f', 'lavfi', '-i', 'testsrc2=s=320x180:r=25:d=1', '-c:v', 'libsvtav1', '-pix_fmt', 'yuv420p', '-metadata', 'creation_time=2026-11-02T10:00:00Z', clip]);
const made = new Date('2026-11-02T10:00:00Z');
utimesSync(clip, made, made);

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await (await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true })).newPage();
	await page.goto(`${base}/settings`, { waitUntil: 'load' });
	const section = page.getByTestId('storage');
	await section.waitFor({ timeout: 30_000 });
	check(await section.getByRole('heading', { name: /Storage/ }).isVisible(), 'Settings has a Storage section');
	await page.getByTestId('storage').scrollIntoViewIfNeeded();
	await page.screenshot({ path: join(out, 'storage-390.png'), fullPage: true });

	// ---------- a camera's clips by year
	const row = page.getByTestId('storage.clips');
	await row.locator('summary').click();
	await row.getByRole('radio', { name: /^By year/ }).click();
	const shown = row.getByTestId('storage.clips.example');
	await page.waitForFunction((el) => /^Videos › \d{4}\/C0001\.MP4$/.test(el.textContent ?? ''), await shown.elementHandle(), { timeout: 10_000 });
	check(true, `the example follows the choice: ${await shown.textContent()}`);
	await page.screenshot({ path: join(out, 'storage-by-year-390.png'), fullPage: true });
	await section.getByRole('button', { name: 'Save' }).click();
	await section.getByRole('status').filter({ hasText: 'Saved' }).waitFor({ timeout: 10_000 });
	const saved = clipsOf(await settings());
	check(saved.template === '{{y}}/{{filename}}' && saved.setHere, `saved: ${saved.template}`);

	// The phone reads the same, and is answered 304 when nothing changed.
	const proxied = { 'x-forwarded-proto': 'https', 'content-type': 'application/json' };
	const { code } = await (await fetch(`${base}/api/devices/pairings`, { method: 'POST' })).json();
	const { token, deviceId } = await (await fetch(`${base}/api/device/pair`, { method: 'POST', headers: proxied, body: JSON.stringify({ code, name: 'Storage phone' }) })).json();
	const asPhone = { 'x-forwarded-proto': 'https', authorization: `Bearer ${token}` };
	const read = await fetch(`${base}/api/device/storage`, { headers: asPhone });
	const told = await read.json();
	const phoneClips = told.kinds.find((k) => k.kind === 'clips');
	check(read.ok && /^Videos › \d{4}\/C0001\.MP4$/.test(phoneClips.example) && told.revision >= 1, `the phone is told: ${phoneClips.example}`);
	const again = await fetch(`${base}/api/device/storage`, { headers: { ...asPhone, 'if-none-match': read.headers.get('etag') } });
	check(again.status === 304, 'asked again unchanged: 304');
	await fetch(`${base}/api/devices/${deviceId}`, { method: 'DELETE' });

	// ---------- one clip sent: the plan names the new place, and it lands there
	await page.goto(`${base}/send`, { waitUntil: 'load' });
	await page.getByRole('button', { name: 'Choose a folder…' }).waitFor();
	await page.getByTestId('folder-input').setInputFiles(card);
	const summary = page.getByTestId('summary');
	await summary.waitFor({ timeout: 30_000 });
	check(/^1 video to send/.test(await summary.textContent()), `the plan: ${await summary.textContent()}`);
	await page.getByText('Where each file goes').click();
	const place = page.getByRole('heading', { name: 'Videos · 2026', exact: true });
	await place.waitFor({ timeout: 10_000 });
	check(true, 'the plan names the new place: Videos · 2026');
	await page.screenshot({ path: join(out, 'storage-plan-390.png'), fullPage: true });
	await page.getByRole('button', { name: 'Send 1 file' }).click();
	await page.getByTestId('result').waitFor({ timeout: 60_000 });
	const result = (await page.getByTestId('result').textContent()).trim();
	check(/^1 file sent/.test(result), `sent: ${result}`);
	check(existsSync(join(takes, '2026/S0001.MP4')), 'the clip filed in the year’s folder');
	const moved = filedBefore.filter((f) => !existsSync(join(takes, f)));
	check(moved.length === 0, `nothing filed before moved (${filedBefore.length} files)${moved.length ? `: ${moved.join(', ')}` : ''}`);

	// ---------- back to the configuration's
	await page.goto(`${base}/settings`, { waitUntil: 'load' });
	const back = page.getByTestId('storage.clips');
	await back.waitFor({ timeout: 30_000 });
	await back.locator('summary').click();
	await back.getByRole('button', { name: /^Use the configuration's/ }).click();
	await page.getByTestId('storage').getByRole('status').filter({ hasText: 'Saved' }).waitFor({ timeout: 10_000 });
	const reset = clipsOf(await settings());
	check(!reset.setHere && reset.template === before.template && reset.example === before.example, `reset: ${reset.example}`);
	await page.screenshot({ path: join(out, 'storage-reset-390.png'), fullPage: true });
} finally {
	await browser.close();
}
console.log('storage-smoke: all checks passed');
