// SPDX-License-Identifier: Apache-2.0
// Light by region end to end (DESIGN.md §7, "Light, by region"): Highlights −100 on a photo, then Keep detail
// 100. The edit on disk holds both, the preview's fine contrast (mean absolute difference between neighbouring
// pixels in its brighter half) rises with the detail kept, and its mean level stays where Highlights put it.
//
//   node web/scripts/light-region-smoke.mjs <base-url> <photo>
//
// Run inside the dev container with --network host, against `./dev/serve`. The photo's edit is reset first. It
// needs a photo with bright textured areas: `library/2025/08.August/2025-08-14/hilite-d5-sky-8pc.NEF` passes;
// a dark one such as `cm_5639.NEF` has too little above grey for Highlights to move.
import { chromium } from 'playwright';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: light-region-smoke.mjs <base-url> <photo>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const page = await (await browser.newContext({ viewport: { width: 1400, height: 1000 } })).newPage();
page.on('pageerror', (e) => console.error('[pageerror]', e.message));
try {
	await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	const key = page.url().split('/edit/')[1];
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	await page.reload({ waitUntil: 'load' });
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	await page.waitForTimeout(1500);

	const visible = async (locator) => {
		for (let t = 0; t < 50; t++) {
			for (const l of await locator.all()) if (await l.isVisible()) return l;
			await page.waitForTimeout(100);
		}
		throw new Error(`nothing visible: ${locator}`);
	};
	// The Light section open, with the groups around it.
	const summary = page.locator('summary').filter({ hasText: /^Light$/ }).last();
	await summary.evaluate((el) => {
		for (let d = el.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	/** Set a slider by typing its value, then wait until the saved edit holds what `saved` looks for. */
	const set = async (id, value, saved) => {
		await (await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::button'))).click();
		const input = await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::input'));
		await input.fill(String(value));
		await input.press('Enter');
		for (let t = 0; t < 100; t++) {
			if (saved(await edit())) return true;
			await page.waitForTimeout(100);
		}
		return false;
	};
	// The server's render of the saved edit: the level and the fine contrast of its brighter half.
	const measure = async () => {
		const res = await page.request.post(`${base}/api/assets/${key}/preview`, { data: { edit: await edit(), longEdge: 1024 } });
		if (!res.ok()) throw new Error(`preview: ${res.status()} ${await res.text()}`);
		const jpeg = await res.body();
		return page.evaluate(async (b64) => {
			const blob = await (await fetch(`data:image/jpeg;base64,${b64}`)).blob();
			const bmp = await createImageBitmap(blob);
			const c = new OffscreenCanvas(bmp.width, bmp.height);
			const g = c.getContext('2d');
			g.drawImage(bmp, 0, 0);
			const d = g.getImageData(0, 0, bmp.width, bmp.height).data;
			const y = (i) => 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
			let sum = 0, fine = 0, n = 0, bright = 0;
			for (let r = 0; r < bmp.height; r++)
				for (let x = 0; x < bmp.width - 1; x++) {
					const i = (r * bmp.width + x) * 4;
					const a = y(i);
					sum += a;
					n++;
					if (a > 128) {
						fine += Math.abs(y(i + 4) - a);
						bright++;
					}
				}
			return { mean: sum / n, fine: bright ? fine / bright : 0, bright: bright / n };
		}, jpeg.toString('base64'));
	};

	const edit = async () => (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;
	const rest = await measure();
	check(await set('highlights', -100, (e) => e.tone.highlights === -100), 'Highlights −100 is saved');
	const pixel = await measure();
	check(pixel.mean < rest.mean - 1, `Highlights darkened the photo (${rest.mean.toFixed(1)} → ${pixel.mean.toFixed(1)})`);
	check(await set('keep-detail', 100, (e) => e.tone.keepDetail === 100), 'Keep detail 100 is saved');
	const region = await measure();
	check(Math.abs(region.mean - pixel.mean) < 3, `the level stays where Highlights put it (${pixel.mean.toFixed(1)} → ${region.mean.toFixed(1)})`);
	check(region.fine > pixel.fine * 1.05, `fine contrast in the bright half rises (${pixel.fine.toFixed(2)} → ${region.fine.toFixed(2)})`);
	check(await set('keep-detail', 0, (e) => e.tone.keepDetail === undefined), 'back at 0 the edit holds no keepDetail');
	const back = await measure();
	check(Math.abs(back.fine - pixel.fine) < 0.02 && Math.abs(back.mean - pixel.mean) < 0.05, 'and the rendering is the per-pixel one again');
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	console.log(JSON.stringify({ ok: true, steps, rest, pixel, region }, null, 1));
} finally {
	await browser.close();
}
