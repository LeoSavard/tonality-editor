// SPDX-License-Identifier: Apache-2.0
// Alternative processes end to end (module `film`; DESIGN.md §7, "Alternative processes"): Black and white on,
// printed as a cyanotype and made as a tintype under Print, the canvas and the worker's preview both in the
// process's own colours; back to silver gelatin and the edit no longer names a process.
//
//   node web/scripts/process-smoke.mjs <base-url> <photo path on the server>
//
// Run inside the dev container with --network host, against `SIDECAR_FEATURES=full ./dev/serve`. The photo's edit
// is reset first.
import { chromium } from 'playwright';

/** The photo alone: the desktop shows its histogram and viewing aids over it (`lib/surfaces/desktop/OnPhoto.svelte`), which a measure of the picture must not count. */
const PHOTO_ONLY = '[aria-label="Histogram and viewing aids"] { visibility: hidden !important; }';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: process-smoke.mjs <base-url> <photo path>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

/** An image's mean red, green and blue, 0…255. */
async function mean(page, image) {
	return page.evaluate(async (b64) => {
		const bmp = await createImageBitmap(await (await fetch(`data:application/octet-stream;base64,${b64}`)).blob());
		const c = new OffscreenCanvas(bmp.width, bmp.height).getContext('2d');
		c.drawImage(bmp, 0, 0);
		const x = c.getImageData(0, 0, bmp.width, bmp.height).data;
		const s = [0, 0, 0];
		for (let i = 0; i < x.length; i += 4) for (let k = 0; k < 3; k++) s[k] += x[i + k];
		return s.map((v) => v / (x.length / 4));
	}, Buffer.from(image).toString('base64'));
}

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const caps = await (await page.request.get(`${base}/api/capabilities`)).json();
	check(caps.modules?.includes('film'), 'the server has the film module');
	const section = page.locator('summary').filter({ hasText: /^Black (and|&) white( and film)?$/ }).last();
	const open = async () => {
		await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
		await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
		await page.waitForTimeout(1500);
		await section.evaluate((s) => {
			for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
		});
		return page.url().split('/edit/')[1];
	};
	let key = await open();
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	key = await open();
	const api = (p) => `${base}/api/assets/${key}${p}`;
	const stored = async () => (await (await page.request.get(api('/edit'))).json()).edit;
	/** The edit once the editor has saved what was just done: the stored edit, settled after a change. */
	const saved = async () => {
		let last = JSON.stringify(await stored());
		for (let i = 0, same = 0; i < 40 && same < 4; i++) {
			await page.waitForTimeout(500);
			const now = JSON.stringify(await stored());
			same = now === last ? same + 1 : 0;
			last = now;
		}
		return JSON.parse(last);
	};
	const preview = async (edit) => page.request.post(api('/preview'), { data: { edit, colorSpace: 'srgb', longEdge: 600 } });
	const canvas = page.locator('canvas').first();
	const rgb = (m) => m.map((v) => v.toFixed(0)).join(', ');
	/** The canvas's and the worker's mean colours for the edit as saved. */
	const both = async () => {
		const edit = await saved();
		const r = await preview(edit);
		check(r.ok(), `the worker renders ${edit.monochrome?.process ?? 'silver gelatin'}`);
		return { edit, shown: await mean(page, await canvas.screenshot({ style: PHOTO_ONLY })), worker: await mean(page, await r.body()) };
	};

	await page.getByRole('radio', { name: 'Black & white', exact: true }).click();
	await page.waitForTimeout(3000);
	const silver = await both();
	check(silver.edit.monochrome && !silver.edit.monochrome.process, 'black and white is a silver gelatin print until asked otherwise');
	check(Math.abs(silver.worker[0] - silver.worker[2]) < 2, `which is neutral (${rgb(silver.worker)})`);

	await page.getByRole('radio', { name: 'Cyanotype', exact: true }).click();
	await page.waitForTimeout(3000);
	const cyan = await both();
	check(cyan.edit.monochrome?.process === 'cyanotype', 'Cyanotype is kept in the edit');
	check(cyan.worker[2] > cyan.worker[0] + 20, `the worker prints it blue (${rgb(cyan.worker)})`);
	check(cyan.shown[2] > cyan.shown[0] + 10, `and so does the canvas (${rgb(cyan.shown)})`);
	await page.screenshot({ path: '/src/testdata/cache/shots/phase5d-cyanotype.png' });

	await page.getByRole('radio', { name: 'Tintype', exact: true }).click();
	await page.waitForTimeout(3000);
	const tin = await both();
	check(tin.edit.monochrome?.process === 'tintype', 'Tintype is kept in the edit');
	check(tin.worker[0] > tin.worker[2] + 3, `the worker makes it warm (${rgb(tin.worker)})`);
	check(tin.shown[0] > tin.shown[2], `and so does the canvas (${rgb(tin.shown)})`);
	await page.screenshot({ path: '/src/testdata/cache/shots/phase5d-tintype.png' });

	await page.getByRole('radio', { name: 'Silver gelatin', exact: true }).click();
	await page.waitForTimeout(3000);
	const back = await both();
	check(back.edit.monochrome && !('process' in back.edit.monochrome), 'Silver gelatin takes the process out of the edit');
	check(Math.abs(back.worker[0] - back.worker[2]) < 2, 'and the print is neutral again');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
