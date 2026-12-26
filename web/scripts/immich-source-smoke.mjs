// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Immich as a source of photos (module `immich`), against the Immich stand-in (`immich-stub.mjs`) with Alice's photo
// in its library: opened from a pasted link on the Photos page, by a share's checksum and by its name, all to the same
// photo under the same key; Bob can't open it; Immich's thumbnail relayed; an export into Immich uploaded and stacked
// with the original, recorded in the sidecar; Immich asked to discover the new sidecar; and the photo followed when
// Immich moves it.
//
//   node web/scripts/immich-source-smoke.mjs <base-url> <stub-url>
//
// Run inside the dev container with --network host, against a `./dev/serve` with the `immich` module, a fresh
// TONALITY_STATE_DIR and `testdata/cache/immich/source.toml` (docs/HANDOFF.md, "Testing sign-in").
import { chromium } from 'playwright';

const [base, stub] = process.argv.slice(2);
if (!base || !stub) throw new Error('usage: immich-source-smoke.mjs <base-url> <stub-url>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

try {
	const [asset] = await (await fetch(`${stub}/stub/assets`)).json();
	check(!!asset, `the stand-in has Alice's photo (${asset?.originalPath})`);
	const alice = await browser.newContext({ viewport: { width: 1400, height: 1000 } });
	const page = await alice.newPage();
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	check((await page.request.post(`${base}/api/session`, { data: { apiKey: 'stub-key-a' } })).ok(), 'Alice signs in');

	await page.goto(`${base}/photos`); // the Photos page: Home is the zones where the build has videos
	await page.locator('#immich-link').fill(`https://immich.example/people/11111111-1111-4111-8111-111111111111/photos/${asset.id}`);
	await page.getByRole('button', { name: 'Open', exact: true }).click();
	await page.waitForURL(/\/edit\//, { timeout: 60000 });
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	const key = page.url().split('/edit/')[1];
	check(key === asset.checksum, `a pasted link opens the photo, under its own SHA-1 (${key})`);

	const opened = async (ctx, query) => {
		const r = await ctx.request.get(`${base}/open?${query}`, { maxRedirects: 0 });
		return { status: r.status(), to: r.headers()['location'] ?? '', text: r.status() >= 400 ? await r.text() : '' };
	};
	let o = await opened(page, `sha1=${asset.checksum}&name=${asset.originalFileName}`);
	check(o.to === `/edit/${key}`, `a share's checksum opens the same photo (${o.status} ${o.to})`);
	o = await opened(page, `name=${asset.originalFileName.toLowerCase()}`);
	check(o.to === `/edit/${key}`, `and its name alone, through Immich's filename search (${o.to})`);

	const bob = await browser.newContext();
	const b = await bob.newPage();
	await b.request.post(`${base}/api/session`, { data: { apiKey: 'stub-key-b' } });
	o = await opened(b, `immich=${asset.id}`);
	check(o.status === 404, `Bob can't open it: Immich won't show it to him (${o.status} ${o.text.slice(0, 60)})`);
	check((await b.request.get(`${base}/api/assets/${key}/meta`)).status() === 404, 'nor by its key');

	const thumb = await page.request.get(`${base}/api/immich/assets/${asset.id}/thumbnail`);
	check(thumb.ok() && thumb.headers()['content-type'] === 'image/jpeg', "Immich's thumbnail is relayed");

	// An edit saved: the photo's first sidecar, which Immich is asked to discover.
	const state = await (await page.request.get(`${base}/api/assets/${key}/edit`)).json();
	const edit = { ...state.edit, exposure: { ...state.edit.exposure, ev: 0.5 } };
	const saved = await (await page.request.put(`${base}/api/assets/${key}/edit`, { data: { edit, base: state.head } })).json();
	await page.waitForTimeout(1000);
	let log = await (await fetch(`${stub}/stub/log`)).json();
	check(log.some((l) => l.call === 'tonality-discovery'), 'a new sidecar has Immich asked to discover it (with the admin key)');

	const job = await (await page.request.post(`${base}/api/exports`, { data: { assetKey: key, editEtag: saved.etag, format: 'jpeg', longEdge: 800, destination: 'immich' } })).json();
	const done = await page.evaluate(
		(url) =>
			new Promise((ok, fail) => {
				const s = new EventSource(url);
				s.addEventListener('done', (e) => (s.close(), ok(JSON.parse(e.data))));
				s.addEventListener('failed', (e) => (s.close(), fail(new Error(e.data))));
			}),
		`${base}/api/exports/${job.jobId}/events`
	);
	console.log('export:', JSON.stringify(done));
	log = await (await fetch(`${stub}/stub/log`)).json();
	const upload = log.find((l) => l.call === 'upload');
	const stack = log.find((l) => l.call === 'stack');
	check(!!done.immichAssetId && upload?.id === done.immichAssetId && !done.download, 'the export went into Immich, not to this device');
	check(stack?.assetIds?.[0] === done.immichAssetId && stack.assetIds.includes(asset.id), 'stacked with its original, the JPEG on top');
	const history = await (await page.request.get(`${base}/api/assets/${key}/history`)).json();
	check(JSON.stringify(history).includes(done.immichAssetId), "the sidecar's export record names the Immich asset");

	await fetch(`${stub}/stub/move?id=${asset.id}&to=alice/2026/moved/${asset.originalFileName}`, { method: 'POST' });
	const meta = await page.request.get(`${base}/api/assets/${key}/meta`);
	check(meta.ok(), 'when Immich moves the original, the photo is followed to where it went');
	const again = await (await page.request.get(`${base}/api/assets/${key}/edit`)).json();
	check(again.edit.exposure.ev === 0.5, 'its sidecar with it');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
