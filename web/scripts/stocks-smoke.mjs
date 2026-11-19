// SPDX-License-Identifier: Apache-2.0
// Stocks as data end to end (module `film`; DESIGN.md §7, "Stocks"; docs/STOCKS.md), with the synthetic test stock
// (crates/color/testdata/synthetic-stock.json, made for the purpose, no product): Black and white on, the stock
// imported through the editor and chosen, the canvas and the worker's preview both rendering it; the file exported
// exactly as imported; a file that doesn't cover what the model needs refused, naming the quantity and the range;
// the stock removed, the edit still naming it, the photo not shown and the incomplete-edit panel offering its file,
// and importing it there bringing the photo back.
//
//   node web/scripts/stocks-smoke.mjs <base-url> <photo path on the server>
//
// Run inside the dev container with --network host, against `SIDECAR_FEATURES=full ./dev/serve`. The photo's edit
// is reset first.
import { chromium } from 'playwright';
import { readFileSync } from 'node:fs';

/** The photo alone: the desktop shows its histogram and viewing aids over it (`lib/surfaces/desktop/OnPhoto.svelte`), which a measure of the picture must not count. */
const PHOTO_ONLY = '[aria-label="Histogram and viewing aids"] { visibility: hidden !important; }';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: stocks-smoke.mjs <base-url> <photo path>');
const STOCK = new URL('../../crates/color/testdata/synthetic-stock.json', import.meta.url).pathname;
const ID = 'sidecar-synthetic';
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

/** Mean absolute difference of two same-size images, 0…255. */
async function distance(page, a, b) {
	return page.evaluate(
		async ({ a, b }) => {
			const load = async (b64) => {
				const bmp = await createImageBitmap(await (await fetch(`data:image/png;base64,${b64}`)).blob());
				const c = new OffscreenCanvas(bmp.width, bmp.height).getContext('2d');
				c.drawImage(bmp, 0, 0);
				return c.getImageData(0, 0, bmp.width, bmp.height).data;
			};
			const [x, y] = [await load(a), await load(b)];
			let s = 0;
			for (let i = 0; i < x.length; i += 4) s += Math.abs(x[i] - y[i]);
			return s / (x.length / 4);
		},
		{ a: Buffer.from(a).toString('base64'), b: Buffer.from(b).toString('base64') }
	);
}

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const caps = await (await page.request.get(`${base}/api/capabilities`)).json();
	check(caps.modules?.includes('film'), 'the server has the film module');
	await page.request.delete(`${base}/api/stocks/${ID}`);
	const open = async () => {
		await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
		await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
		await page.waitForTimeout(1500);
		return page.url().split('/edit/')[1];
	};
	let key = await open();
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	key = await open();
	const api = (p) => `${base}/api/assets/${key}${p}`;
	const section = page.locator('summary').filter({ hasText: /^Black (and|&) white( and film)?$/ }).last();
	await section.evaluate((s) => {
		for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	await page.getByRole('radio', { name: 'Black & white' }).click();
	await page.waitForTimeout(2000);
	const canvas = page.locator('canvas').first();
	const generic = await canvas.screenshot({ style: PHOTO_ONLY });

	await page.locator('input[aria-label="Stock file"]').setInputFiles(STOCK);
	await page.getByRole('radio', { name: 'Synthetic test stock (not a product)' }).waitFor({ timeout: 15000 });
	await page.waitForTimeout(6000);
	const saved = (await (await page.request.get(api('/edit'))).json()).edit;
	check(saved.monochrome?.film === ID, 'importing the stock chooses it, and the edit names it');
	const withStock = await canvas.screenshot({ style: PHOTO_ONLY });
	const d = await distance(page, generic, withStock);
	console.log('canvas, panchromatic class against the stock:', d.toFixed(2));
	check(d > 1, `the canvas renders the stock (mean difference ${d.toFixed(2)} levels)`);
	await page.screenshot({ path: '/src/testdata/cache/shots/phase5b-stock-full.png' });

	const preview = async (edit) => (await page.request.post(api('/preview'), { data: { edit, colorSpace: 'srgb', longEdge: 600 } })).body();
	const classEdit = { ...saved, monochrome: { ...saved.monochrome, film: 'panchromatic' } };
	const w = await distance(page, await preview(classEdit), await preview(saved));
	console.log('worker preview, class against stock:', w.toFixed(2));
	check(w > 1, `the worker renders the stock too (mean difference ${w.toFixed(2)})`);

	const exported = await (await page.request.get(`${base}/api/stocks/${ID}/file`)).body();
	check(Buffer.compare(exported, readFileSync(STOCK)) === 0, 'the file is exported exactly as imported');
	const short = JSON.parse(readFileSync(STOCK, 'utf8'));
	short.id = 'sidecar-synthetic-short';
	short.blackAndWhite.sensitivity.covers = [400, 700];
	const refused = await page.request.post(`${base}/api/stocks`, { data: JSON.stringify(short), headers: { 'content-type': 'application/json' } });
	const why = await refused.text();
	console.log('refusal:', refused.status(), why);
	check(refused.status() === 422 && why.includes('spectral sensitivity') && why.includes('380–730 nm'), 'a file not covering 380–730 nm is refused, naming the quantity and the range');

	await page.getByRole('button', { name: 'Remove from this install' }).click();
	await page.waitForTimeout(500);
	check((await page.request.get(`${base}/api/stocks/${ID}`)).status() === 404, 'the stock is removed');
	await open();
	await section.evaluate((s) => {
		for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	const panel = page.getByRole('alertdialog', { name: 'Incomplete edit' });
	await panel.waitFor({ timeout: 15000 });
	check((await (await page.request.get(api('/edit'))).json()).edit.monochrome?.film === ID, "the edit keeps naming the stock it doesn't have");
	check((await panel.innerText()).includes(`“${ID}”`), 'the photo is not shown, and the panel names the missing stock');
	check((await page.request.post(api('/preview'), { data: { edit: saved, colorSpace: 'srgb', longEdge: 400 } })).status() === 409, 'the worker refuses to render it');
	await page.screenshot({ path: '/src/testdata/cache/shots/phase5b-stock-missing.png' });
	await panel.locator('input[aria-label="Stock file for this edit"]').setInputFiles(STOCK);
	await panel.waitFor({ state: 'detached', timeout: 15000 });
	check((await page.request.post(api('/preview'), { data: { edit: saved, colorSpace: 'srgb', longEdge: 400 } })).ok(), "importing its file from the panel brings the photo back");
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
