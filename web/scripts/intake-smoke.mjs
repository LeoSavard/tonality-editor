// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Uploads alone (module `intake`, without `immich`; the owner, 2026-12-02): a server built with the module and no
// Immich code reports it; its editing folder takes photos uploaded from the device, files them, keeps one file for
// the same bytes, and with `intake_limit = 0` never fills; there is no library to upload into and no share target;
// and the home page lists the folder by count, with no limit shown.
//
//   node web/scripts/intake-smoke.mjs <base-url> <dir of photos to upload>
//
// Run inside the dev container with --network host, against a `./dev/serve` built with TONALITY_FEATURES=intake and
// dev/release/config/uploads.toml (dev/release-check, profile `uploads`). The photo directory, outside every
// configured folder, holds IMG_1768.CR2, d5test_3085.RAF and survey_5285.NEF.
import { chromium } from 'playwright';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
const [base, photoDir] = process.argv.slice(2);
if (!base || !photoDir) throw new Error('usage: intake-smoke.mjs <base-url> <photo dir>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const json = async (path, init) => {
	const r = await fetch(`${base}${path}`, init);
	return { status: r.status, body: r.headers.get('content-type')?.includes('json') ? await r.json() : await r.text() };
};
const upload = (name, to = 'folder') =>
	json(`/api/intake?to=${to}&name=${encodeURIComponent(name)}`, { method: 'POST', body: readFileSync(join(photoDir, name)) });

const caps = (await json('/api/capabilities')).body;
check(caps.modules?.includes('intake') && !caps.modules.includes('immich'), 'the module intake, and no immich');

let folder = (await json('/api/intake/folder')).body;
check(folder.configured && folder.library === false, 'an editing folder, and no library');
check(folder.limit === 0 && folder.full === false && folder.items.length === 0, 'no limit, empty');

const keys = [];
for (const name of ['IMG_1768.CR2', 'd5test_3085.RAF', 'survey_5285.NEF']) {
	const r = await upload(name);
	check(r.status === 200 && /^[0-9a-f]{40}$/.test(r.body.assetKey), `${name} uploaded`);
	keys.push(r.body.assetKey);
}
const again = await upload('IMG_1768.CR2');
check(again.status === 200 && again.body.assetKey === keys[0], 'the same bytes again: the same photo');
folder = (await json('/api/intake/folder')).body;
check(folder.items.length === 3 && folder.full === false, 'three photos, one file each, never full');
check(folder.items.every((i) => i.at.includes('/')), 'filed by the template, in dated folders');

const library = await upload('IMG_1768.CR2', 'immich');
check(library.status === 501, 'no library to upload into without Immich');
const manifest = await fetch(`${base}/manifest.webmanifest`).then((r) => r.text());
check(!manifest.includes('share_target'), 'no share target without Immich');

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await (await browser.newContext({ viewport: { width: 900, height: 1000 } })).newPage();
	await page.goto(base, { waitUntil: 'load' });
	await page.getByText('3 photos', { exact: true }).waitFor({ timeout: 30_000 });
	check(true, 'the home page lists the folder by count');
	check((await page.getByText(/ of 0\b/).count()) === 0, 'no "of 0" for a folder with no limit');
} finally {
	await browser.close();
}
for (const s of steps) console.log(`ok   ${s}`);
console.log('intake-smoke: passed');
