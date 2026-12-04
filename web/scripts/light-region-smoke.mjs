// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Light by region end to end (DESIGN.md §7, "Light, by region"): Highlights −100 on a photo darkens it and
// keeps the fine contrast of its bright areas (mean absolute difference between neighbouring pixels that are
// bright at rest), which toning each pixel on its own would have quartered. There is no Keep detail slider:
// Highlights carries it.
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
// Every "More" fold open (`$lib/ui/kit/More.svelte`, remembered per device), so folded controls can be reached.
await page.addInitScript(() => { for (const k of ['film', 'lens']) localStorage.setItem(`tonality.more.${k}`, '1'); });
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
	const measure = async (mask) => {
		const res = await page.request.post(`${base}/api/assets/${key}/preview`, { data: { edit: await edit(), longEdge: 1024 } });
		if (!res.ok()) throw new Error(`preview: ${res.status()} ${await res.text()}`);
		const jpeg = await res.body();
		return page.evaluate(async ([b64, mask]) => {
			const blob = await (await fetch(`data:image/jpeg;base64,${b64}`)).blob();
			const bmp = await createImageBitmap(blob);
			const c = new OffscreenCanvas(bmp.width, bmp.height);
			const g = c.getContext('2d');
			g.drawImage(bmp, 0, 0);
			const d = g.getImageData(0, 0, bmp.width, bmp.height).data;
			const y = (i) => 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
			// The bright pixels are the ones bright at rest (`mask`, one character per pixel), so the same
			// places are compared before and after.
			const own = [];
			let sum = 0, fine = 0, n = 0, bright = 0;
			for (let r = 0; r < bmp.height; r++)
				for (let x = 0; x < bmp.width - 1; x++) {
					const i = (r * bmp.width + x) * 4;
					const a = y(i);
					sum += a;
					own.push(a > 128 ? '1' : '0');
					if (mask ? mask[n] === '1' : a > 128) {
						fine += Math.abs(y(i + 4) - a);
						bright++;
					}
					n++;
				}
			return { mean: sum / n, fine: bright ? fine / bright : 0, bright: bright / n, mask: mask ?? own.join('') };
		}, [jpeg.toString('base64'), mask ?? null]);
	};

	const edit = async () => (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;
	const rest = await measure();
	check((await page.locator('#keep-detail-label').count()) === 0, 'there is no Keep detail slider');
	check(await set('highlights', -100, (e) => e.tone.highlights === -100 && e.tone.keepDetail === undefined), 'Highlights −100 is saved, and nothing else');
	const down = await measure(rest.mask);
	check(down.mean < rest.mean - 1, `Highlights darkened the photo (${rest.mean.toFixed(1)} → ${down.mean.toFixed(1)})`);
	check(down.fine > 0.6 * rest.fine, `the bright areas keep their fine contrast (${rest.fine.toFixed(2)} → ${down.fine.toFixed(2)})`);
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	console.log(JSON.stringify({ ok: true, steps, rest: { ...rest, mask: undefined }, down: { ...down, mask: undefined } }, null, 1));
} finally {
	await browser.close();
}
