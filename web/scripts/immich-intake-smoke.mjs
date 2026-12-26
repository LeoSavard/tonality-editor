// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Sharing, picking and importing (module `immich`), against the Immich stand-in (`immich-stub.mjs`) with two of
// Alice's photos under one name: the manifest's share target; a name two photos have, chosen on the pick page; a
// photo shared from the device that the server can't find, kept by the service worker and imported into the library
// from the pick page; and the editing folder — filed by capture date, one file for the same bytes, bounded, a full
// folder standing between the import button and the file picker, the two-tap remove, and the oldest exported
// photo making room.
//
//   node web/scripts/immich-intake-smoke.mjs <base-url> <stub-url> <dir of photos to import>
//
// Run inside the dev container with --network host, against a `./dev/serve` with the `immich` module, a fresh
// TONALITY_STATE_DIR and `testdata/cache/immich/intake.toml` (docs/HANDOFF.md, "Testing sign-in"). The photo
// directory, outside every configured folder, holds IMG_1768.CR2, d5test_3085.RAF and survey_5285.NEF.
import { chromium } from 'playwright';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import crypto from 'node:crypto';

const [base, stub, photoDir] = process.argv.slice(2);
if (!base || !stub || !photoDir) throw new Error('usage: immich-intake-smoke.mjs <base-url> <stub-url> <photo dir>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const photo = (name) => readFileSync(join(photoDir, name));
const sha1 = (b) => crypto.createHash('sha1').update(b).digest('hex');

try {
	const alice = await browser.newContext({ viewport: { width: 900, height: 1000 } });
	const page = await alice.newPage();
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const toFolder = (name) => page.request.post(`${base}/api/intake?to=folder&name=${encodeURIComponent(name)}`, { headers: { 'content-type': 'application/octet-stream' }, data: photo(name), timeout: 120000 });
	const folder = async () => (await page.request.get(`${base}/api/intake/folder`)).json();
	/** Did clicking it open the file picker? False if nothing asks for a file within the timeout. */
	const opensPicker = async (locator) => {
		let opened = false;
		const seen = page
			.waitForEvent('filechooser', { timeout: 2500 })
			.then((fc) => ((opened = true), fc.setFiles([])))
			.catch(() => {});
		await locator.click();
		await seen;
		return opened;
	};

	const manifest = await (await page.request.get(`${base}/manifest.webmanifest`)).json();
	check(manifest.share_target?.action === '/share' && manifest.share_target.params.files[0].accept.includes('.nef'), 'the manifest has a share target that takes RAW files');
	check((await page.request.post(`${base}/api/session`, { data: { apiKey: 'stub-key-a' } })).ok(), 'Alice signs in');

	// ---- a name two photos have
	const pair = (await (await fetch(`${stub}/stub/assets`)).json()).filter((a) => a.originalFileName === 'pair.NEF');
	check(pair.length === 2, "the stand-in has two of Alice's photos under one name");
	let r = await page.request.get(`${base}/open?name=pair.NEF`, { maxRedirects: 0 });
	const pickAt = r.headers()['location'] ?? '';
	check(r.status() === 303 && /^\/pick\/[0-9a-f]{32}$/.test(pickAt), `a name two photos have goes to the pick page (${r.status()} ${pickAt})`);
	const listed = await (await page.request.get(`${base}/api${pickAt.replace('/pick/', '/picks/')}`)).json();
	check(listed.candidates.length === 2 && !JSON.stringify(listed).includes('/src/'), "which is given both, and none of the server's paths");
	const bob = await browser.newContext();
	const b = await bob.newPage();
	await b.request.post(`${base}/api/session`, { data: { apiKey: 'stub-key-b' } });
	check((await b.request.get(`${base}/api${pickAt.replace('/pick/', '/picks/')}`)).status() === 404, "Bob can't read Alice's pick");
	await page.goto(`${base}${pickAt}`);
	await page.getByRole('heading', { name: 'Which photo did you mean?' }).waitFor({ timeout: 30000 });
	const tiles = page.locator('main ul button');
	check((await tiles.count()) === 2, 'the pick page shows both');
	await tiles.first().click();
	await page.waitForURL(/\/edit\//, { timeout: 60000 });
	const chosen = page.url().split('/edit/')[1];
	check(pair.some((a) => a.checksum === chosen), `the one chosen opens, under its own SHA-1 (${chosen})`);
	check((await page.request.get(`${base}/api${pickAt.replace('/pick/', '/picks/')}`)).status() === 404, 'and the pick is answered');

	// ---- shared from this device, found nowhere: kept by the service worker, imported from the pick page
	// The photo shared is one no folder holds: a JPEG exported just now, with this run's time after its end marker.
	const rendered = async (key, etag) => {
		const job = await (await page.request.post(`${base}/api/exports`, { data: { assetKey: key, editEtag: etag, format: 'jpeg', longEdge: 800, destination: 'device' } })).json();
		return page.evaluate(
			(url) =>
				new Promise((ok, fail) => {
					const s = new EventSource(url);
					s.addEventListener('done', (e) => (s.close(), ok(JSON.parse(e.data))));
					s.addEventListener('failed', (e) => (s.close(), fail(new Error(e.data))));
				}),
			`${base}/api/exports/${job.jobId}/events`
		);
	};
	const first = await (await page.request.get(`${base}/api/assets/${chosen}/edit`)).json();
	const out = await rendered(chosen, first.etag ?? first.head);
	const sharedName = `shared-${Date.now()}.jpg`;
	const jpeg = Buffer.concat([await (await page.request.get(`${base}${out.download}`)).body(), Buffer.from(sharedName)]);
	await page.goto(base);
	const landed = await page.evaluate(
		async ([b64, name]) => {
			await navigator.serviceWorker.ready;
			// The worker claims the page when it activates; wait for that, since only then does it see the share.
			if (!navigator.serviceWorker.controller) await new Promise((ok) => navigator.serviceWorker.addEventListener('controllerchange', ok, { once: true }));
			const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
			const form = new FormData();
			form.append('media', new File([bytes], name, { type: 'image/jpeg' }));
			return (await fetch('/share', { method: 'POST', body: form })).url;
		},
		[jpeg.toString('base64'), sharedName]
	);
	check(/\/pick\/[0-9a-f]{32}$/.test(landed), `a photo shared to Tonalité that it can't find goes to the pick page (${landed.replace(base, '')})`);
	await page.goto(landed);
	await page.getByRole('heading', { name: 'Import the photo you shared' }).waitFor({ timeout: 30000 });
	check(await page.getByRole('heading', { name: "Tonalité couldn't find that photo" }).isVisible(), 'which says it found nothing, and offers the file still on this device');
	await page.getByText('Into my library').click();
	await page.getByRole('button', { name: 'Import this photo' }).click();
	await page.waitForURL(/\/edit\//, { timeout: 120000 });
	check(page.url().split('/edit/')[1] === sha1(jpeg), 'importing it into the library opens it, under its own SHA-1');
	let log = await (await fetch(`${stub}/stub/log`)).json();
	check(log.some((l) => l.call === 'upload' && l.fileName === sharedName && l.user === 'Alice Stub'), 'uploaded to Immich as Alice');
	r = await page.request.get(`${base}/open?sha1=${sha1(jpeg)}&name=${sharedName}`, { maxRedirects: 0 });
	check(r.headers()['location'] === `/edit/${sha1(jpeg)}`, 'and shared again, it is found');

	// ---- the editing folder
	for (const item of (await folder()).items ?? []) await page.request.delete(`${base}/api/intake/folder/${item.assetKey}`);
	r = await toFolder('IMG_1768.CR2');
	check(r.ok() && (await r.json()).assetKey === sha1(photo('IMG_1768.CR2')), 'a photo imported into the editing folder opens under its SHA-1');
	let f = await folder();
	check(f.configured && f.library && f.items.length === 1 && /^\d{4}\/\d{4}-\d\d-\d\d\/IMG_1768\.CR2$/.test(f.items[0].at), `filed by its capture date, as the template says (${f.items[0]?.at})`);
	check(!(await (await fetch(`${stub}/stub/log`)).json()).some((l) => l.fileName === 'IMG_1768.CR2'), 'and Immich never sees it');
	check((await toFolder('IMG_1768.CR2')).ok() && (await folder()).items.length === 1, 'the same photo imported twice is one file');
	check((await toFolder('d5test_3085.RAF')).ok() && (await folder()).full, 'a second fills the folder (2 of 2)');
	r = await toFolder('survey_5285.NEF');
	check(r.status() === 422 && /nothing in it has been exported/.test(await r.text()), 'a third is refused: nothing in the folder has been exported');

	await page.goto(`${base}/photos`, { waitUntil: 'networkidle' });
	const row = page.locator('section', { has: page.getByRole('heading', { name: 'Imported' }) });
	check((await row.innerText()).includes('2 of 2, full'), 'the Photos page counts what the folder holds');
	await page.locator('fieldset').getByText('Editing', { exact: true }).click();
	const importBtn = page.getByRole('button', { name: 'Import a photo', exact: true });
	check(!(await opensPicker(importBtn)), 'a full folder stops the file picker opening');
	const dialog = page.locator('[role="alertdialog"]');
	check((await dialog.isVisible()) && /nothing in it is exported/i.test(await dialog.innerText()), 'and says why instead');
	check((await page.getByRole('button', { name: 'Remove it and import' }).count()) === 0, 'with no way to proceed: every photo is the only copy of itself');

	// The export of one makes it the one that goes.
	f = await folder();
	const victim = f.items.find((i) => i.fileName === 'IMG_1768.CR2');
	const state = await (await page.request.get(`${base}/api/assets/${victim.assetKey}/edit`)).json();
	const saved = await (await page.request.put(`${base}/api/assets/${victim.assetKey}/edit`, { data: { edit: { ...state.edit, exposure: { ...state.edit.exposure, ev: 0.3 } }, base: state.head } })).json();
	await rendered(victim.assetKey, saved.etag);
	f = await folder();
	check(f.nextOut === 'IMG_1768.CR2', 'once one is exported, it is the one that would go');
	await page.goto(`${base}/photos`, { waitUntil: 'networkidle' });
	await page.locator('fieldset').getByText('Editing', { exact: true }).click();
	check(!(await opensPicker(importBtn)), 'the full folder still stops the picker');
	check((await dialog.innerText()).includes('IMG_1768.CR2'), 'and the message names what would go');
	check(await opensPicker(page.getByRole('button', { name: 'Remove it and import' })), 'taking that way forward opens the picker');
	r = await toFolder('survey_5285.NEF');
	f = await folder();
	check(r.ok() && f.items.length === 2 && !f.items.some((i) => i.fileName === 'IMG_1768.CR2'), 'the import takes the exported photo out and goes in');
	check((await page.request.get(`${base}/api/assets/${victim.assetKey}/meta`)).status() === 404, 'and the one removed no longer opens');

	// ---- two taps to remove
	await page.goto(`${base}/photos`, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: 'More info' }).click();
	const tile = row.locator('li').first();
	const removeBtn = tile.getByRole('button');
	await removeBtn.click();
	check((await removeBtn.innerText()).trim() === 'Remove?' && (await row.locator('li').count()) === 2, 'one tap arms Remove rather than removing');
	await removeBtn.click();
	await page.getByText('1 of 2').waitFor({ timeout: 30000 });
	check((await folder()).items.length === 1, 'the second tap removes it');
	check(await opensPicker(page.getByRole('button', { name: 'Import a photo', exact: true })), 'and with room in the folder the picker opens as usual');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
