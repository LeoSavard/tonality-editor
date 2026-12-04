// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// A browser check for the depth effects (module `depth`; DESIGN.md §15): put a strong lens blur on a photo and
// capture the canvas, so the edge between the sharp subject and the blurred background can be looked at; then
// haze by distance. The canvas and the worker's `/preview` must both change with each. The refinement runs in
// the browser's own WebGPU here, from the same WGSL the worker runs, so this is what catches a pipeline or
// uniform mistake that the engine's test cannot.
//
//   node web/scripts/depth-edges.mjs <base-url> <photo path on the server> <out dir>
//
// Run inside the dev container with --network host, against a `./dev/serve` with the `depth` module and
// `tonality-ml` with its weights (the depth map comes from it; without it the photo has no depth and this says
// so). The photo's edit is reset to the original first.
import { chromium } from 'playwright';
import { writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

const [base, photo, out] = process.argv.slice(2);
if (!base || !photo || !out) throw new Error('usage: depth-edges.mjs <base-url> <photo path> <out dir>');

const gpuArgs = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', ...gpuArgs] });
const log = (...a) => console.log(...a);
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
/** How two images of one size differ: the share of pixels that moved by more than 4/255, and the mean move. */
async function difference(page, a, ta, b, tb) {
	return page.evaluate(
		async ({ a, ta, b, tb }) => {
			const load = async (b64, type) => {
				const bmp = await createImageBitmap(await (await fetch(`data:${type};base64,${b64}`)).blob());
				const c = new OffscreenCanvas(bmp.width, bmp.height).getContext('2d');
				c.drawImage(bmp, 0, 0);
				return c.getImageData(0, 0, bmp.width, bmp.height).data;
			};
			const [x, y] = [await load(a, ta), await load(b, tb)];
			let [moved, sum] = [0, 0];
			for (let i = 0; i < x.length; i += 4) {
				const d = Math.max(Math.abs(x[i] - y[i]), Math.abs(x[i + 1] - y[i + 1]), Math.abs(x[i + 2] - y[i + 2]));
				if (d > 4) moved++;
				sum += d;
			}
			return { moved: moved / (x.length / 4), mean: sum / (x.length / 4) };
		},
		{ a: Buffer.from(a).toString('base64'), ta, b: Buffer.from(b).toString('base64'), tb }
	);
}
const visible = async (locator) => {
	for (let t = 0; t < 60; t++) {
		for (const l of await locator.all()) if (await l.isVisible()) return l;
		await new Promise((r) => setTimeout(r, 100));
	}
	return null;
};

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	// Every "More" fold open (`$lib/ui/kit/More.svelte`, remembered per device), so folded controls can be reached.
	await page.addInitScript(() => { for (const k of ['film', 'lens']) localStorage.setItem(`tonality.more.${k}`, '1'); });
	const problems = [];
	page.on('pageerror', (e) => problems.push(`[pageerror] ${e.message}`));
	page.on('console', (m) => ['error', 'warning'].includes(m.type()) && !m.text().includes('WebGPU unavailable') && problems.push(`[console ${m.type()}] ${m.text()}`));

	const open = async () => {
		await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
		await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 120000 });
		return page.url().split('/edit/')[1];
	};
	const key = await open();
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	await open();
	if (await page.getByText('This browser has no WebGPU').count()) throw new Error('no WebGPU adapter');

	const masks = await (await page.request.get(`${base}/api/assets/${key}/masks`)).json();
	log('masks:', JSON.stringify(masks).slice(0, 200));
	if (!masks?.available) throw new Error('this server has no model masks, so no depth map: it needs tonality-ml and its weights');
	check(masks.names.includes('depth') && Array.isArray(masks.airlight), "the photo has a depth map and its airlight");

	// Open Depth (in Processing) and put a strong blur on, focused on the nearest subject.
	const summary = page.locator('summary').filter({ hasText: /^Depth$/ }).last();
	if (!(await summary.count())) throw new Error('no Depth section');
	await summary.evaluate((s) => {
		for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	// Depth's controls come once its depth map is asked for (the owner, 2026-12-01: nothing runs the models unasked).
	await page.getByRole('button', { name: 'ML-assisted depth', exact: true }).click();
	await page.locator('#blur-amount-label').first().waitFor({ state: 'attached', timeout: 120000 });
	const set = async (id, value) => {
		const button = await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::button'));
		if (!button) throw new Error(`no slider ${id}`);
		await button.click();
		const input = await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::input'));
		await input.fill(String(value));
		await input.press('Enter');
	};
	const shot = async (name) => {
		const png = await page.locator('canvas').first().screenshot();
		writeFileSync(`${out}/${name}.png`, png);
		log(`${name}: ${png.length} bytes, sha1 ${createHash('sha1').update(png).digest('hex').slice(0, 12)}`);
		return png;
	};
	/** The saved edit, once it holds `has` (saving follows the last change by a moment). */
	const saved = async (has = () => true) => {
		for (let t = 0; ; t++) {
			const edit = (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;
			if (has(edit) || t >= 40) return edit;
			await new Promise((r) => setTimeout(r, 250));
		}
	};
	/** The worker's preview of `edit`, kept beside the canvas's captures for looking at. */
	const preview = async (edit, name) => {
		const jpeg = await (await page.request.post(`${base}/api/assets/${key}/preview`, { data: { edit, colorSpace: 'srgb', longEdge: 1600 } })).body();
		writeFileSync(`${out}/${name}.jpg`, jpeg);
		return jpeg;
	};

	await page.waitForTimeout(2000);
	const plainShot = await shot('depth-edges-plain');
	// Focused on the nearest thing with a real depth of field, so the near subject stays sharp against a
	// blurred background: that transition is what the refinement is for.
	await set('blur-amount', 100);
	await set('blur-focus', 100);
	await set('blur-range', 20);
	await page.waitForTimeout(3000);
	const blurShot = await shot('depth-edges-blurred');
	const blurred = await saved((e) => e.lensBlur?.range === 20);
	// The same edit without the depth effects: what the worker's previews are compared against.
	const plain = { ...blurred };
	delete plain.lensBlur;
	delete plain.haze;
	log('saved edit:', JSON.stringify(blurred.lensBlur ?? null));
	check(blurred.lensBlur?.amount === 100 && blurred.lensBlur?.range === 20, 'the edit saves the lens blur');
	let d = await difference(page, plainShot, 'image/png', blurShot, 'image/png');
	log('canvas, blur', JSON.stringify(d));
	check(d.moved > 0.01, `the blur shows in the browser (${(d.moved * 100).toFixed(1)} % of pixels moved)`);
	d = await difference(page, await preview(plain, 'depth-edges-worker-plain'), 'image/jpeg', await preview(blurred, 'depth-edges-worker-blurred'), 'image/jpeg');
	log('worker, blur', JSON.stringify(d));
	check(d.moved > 0.01, `and in the worker's preview (${(d.moved * 100).toFixed(1)} %)`);

	// Haze by distance, alone: the far part of the photo changes.
	await set('blur-amount', 0);
	await set('haze', -60);
	await page.waitForTimeout(3000);
	const hazeShot = await shot('depth-edges-dehazed');
	const hazed = await saved((e) => e.haze === -60 && !e.lensBlur?.amount);
	check(hazed.haze === -60, 'the edit saves the haze');
	d = await difference(page, plainShot, 'image/png', hazeShot, 'image/png');
	log('canvas, haze', JSON.stringify(d));
	check(d.moved > 0.01, `removing haze shows in the browser (${(d.moved * 100).toFixed(1)} %)`);
	d = await difference(page, await preview(plain, 'depth-edges-worker-plain'), 'image/jpeg', await preview(hazed, 'depth-edges-worker-dehazed'), 'image/jpeg');
	log('worker, haze', JSON.stringify(d));
	check(d.moved > 0.01, `and in the worker's preview (${(d.moved * 100).toFixed(1)} %)`);
	if (problems.length) {
		for (const p of problems) log(p);
		throw new Error(`${problems.length} console or page errors`);
	}
	log(steps.map((s) => `ok  ${s}`).join('\n'));
	log("Look at the PNGs: the blur's edge should follow the subject, not drift into a halo around it.");
} finally {
	await browser.close();
}
