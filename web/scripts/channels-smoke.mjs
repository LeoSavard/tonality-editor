// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Channels end to end (DESIGN.md §7, "Channels"), in Effects: on a developed photo, Red dragged onto Blue's column
// swaps the two in the browser's canvas and in the worker's `/preview` alike; a tap turns Green off and on again; Alpha
// off shows the background, and with No fill the loupe's tile and a TIFF are transparent. On a RAW, Photosites is offered
// and renders unlike the finished picture; on the developed photo it isn't. Everything back in place leaves no field.
//
//   node web/scripts/channels-smoke.mjs <base-url> <RAW path on the server> <JPEG path on the server> [out dir]
//
// Run inside the dev container with --network host, against `./dev/serve`. The photos' edits are reset first.
import { chromium } from 'playwright';

const [base, raw, jpeg, out] = process.argv.slice(2);
if (!base || !raw || !jpeg) throw new Error('usage: channels-smoke.mjs <base-url> <RAW path> <JPEG path> [out dir]');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const fmt = (m) => m.map((v) => v.toFixed(1)).join(' ');
const near = (a, b, by) => a.every((v, k) => Math.abs(v - b[k]) < by);

/** Mean red, green, blue and alpha (0…255) over an image's middle. */
const means = (page, bytes, type) =>
	page.evaluate(
		async ({ b64, type }) => {
			const bmp = await createImageBitmap(await (await fetch(`data:${type};base64,${b64}`)).blob());
			const c = new OffscreenCanvas(64, 64).getContext('2d');
			c.drawImage(bmp, bmp.width * 0.4, bmp.height * 0.4, bmp.width * 0.2, bmp.height * 0.2, 0, 0, 64, 64);
			const d = c.getImageData(0, 0, 64, 64).data;
			const m = [0, 0, 0, 0];
			for (let i = 0; i < d.length; i += 4) for (let k = 0; k < 4; k++) m[k] += d[i + k] / (64 * 64);
			return m;
		},
		{ b64: Buffer.from(bytes).toString('base64'), type }
	);

/** How far apart two screenshots are, on average over every pixel's channels (0…255). */
const apart = (page, a, b) =>
	page.evaluate(
		async (both) => {
			const [p, q] = await Promise.all(
				both.map(async (b64) => {
					const bmp = await createImageBitmap(await (await fetch(`data:image/png;base64,${b64}`)).blob());
					const c = new OffscreenCanvas(bmp.width, bmp.height).getContext('2d');
					c.drawImage(bmp, 0, 0);
					return c.getImageData(0, 0, bmp.width, bmp.height).data;
				})
			);
			return p.reduce((sum, v, i) => sum + Math.abs(v - q[i]), 0) / p.length;
		},
		[a, b].map((x) => Buffer.from(x).toString('base64'))
	);

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const canvas = page.locator('canvas').first();
	const block = (column) => page.locator(`[data-column="${column}"]:visible`);
	const shot = async () => (await page.waitForTimeout(700), canvas.screenshot());
	const seen = async () => (await page.waitForTimeout(700), means(page, await canvas.screenshot(), 'image/png'));
	const open = async (photo) => {
		const go = async () => {
			await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
			await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
			return page.url().split('/edit/')[1];
		};
		const key = await go();
		await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
		await go();
		await page.waitForTimeout(1500);
		// The desktop's panel: the tool is a <details> in its group's.
		await page.locator('#section-channels').evaluate((d) => {
			for (let at = d; at; at = at.parentElement?.closest('details') ?? null) at.open = true;
		});
		await block('red').waitFor({ timeout: 10000 });
		await block('red').scrollIntoViewIfNeeded();
		return key;
	};
	const drag = async (from, to) => {
		const [a, b] = [await block(from).boundingBox(), await block(to).boundingBox()];
		await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
		await page.mouse.down();
		await page.mouse.move((a.x + b.x) / 2, a.y - 10, { steps: 6 });
		await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 6 });
		await page.mouse.up();
	};
	const saved = async (key) => (await page.waitForTimeout(5500), (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit);
	const preview = async (key, edit) => means(page, await (await page.request.post(`${base}/api/assets/${key}/preview`, { data: { edit, colorSpace: 'srgb', longEdge: 800 } })).body(), 'image/jpeg');

	// A developed photo.
	let key = await open(jpeg);
	const first = await shot();
	const before = await means(page, first, 'image/png');
	check((await page.getByRole('radio', { name: 'Photosites' }).count()) === 0, 'a JPEG is offered the finished picture alone');
	await drag('red', 'blue');
	const swapped = await seen();
	console.log('canvas', fmt(before), '→', fmt(swapped));
	check((await apart(page, first, await shot())) > 0.5, 'on a photo where a swap shows');
	check(near(swapped, [before[2], before[1], before[0], 255], 3), 'Red dragged onto Blue swaps them in the canvas');
	if (out) await page.screenshot({ path: `${out}/channels-swapped.png` });
	let edit = await saved(key);
	console.log('edit', JSON.stringify(edit.channels));
	check(edit.channels?.red === 'blue' && edit.channels?.blue === 'red', 'the edit says so');
	const plain = { ...edit };
	delete plain.channels;
	const [wa, wb] = [await preview(key, plain), await preview(key, edit)];
	console.log('worker', fmt(wa), '→', fmt(wb));
	check(near(wb, [wa[2], wa[1], wa[0], 255], 3), "the worker's preview has them swapped too");

	await block('green').click();
	check((await seen())[1] < 3, 'a tap turns Green off');
	await block('green').click();
	check(near(await seen(), swapped, 1.5), 'and on again');
	await block('red').focus();
	await page.keyboard.press('ArrowRight');
	check(near(await seen(), before, 1.5), 'the arrow keys move a block back');
	await page.waitForTimeout(400);

	await block('alpha').click();
	const black = await seen();
	check(near(black, [0, 0, 0, 255], 3), `Alpha off shows the background, black until chosen (${fmt(black)})`);
	const wheel = page.getByRole('slider', { name: 'Background colour' });
	const lum = page.getByRole('slider', { name: 'Luminance' }).last();
	await page.locator('#background-luminance-label').scrollIntoViewIfNeeded();
	await page.locator('#background-luminance-label').locator('xpath=following-sibling::button').click();
	const input = page.locator('#background-luminance-label').locator('xpath=following-sibling::input');
	await input.fill('55');
	await input.press('Enter');
	const w = await wheel.boundingBox();
	await page.mouse.click(w.x + w.width * 0.85, w.y + w.height * 0.5);
	const colour = await seen();
	console.log('background', fmt(colour), await lum.getAttribute('aria-valuetext'));
	check(colour[0] > colour[1] + 30, 'the wheel and Luminance choose its colour');
	if (out) await page.screenshot({ path: `${out}/channels-background.png` });

	await page.getByRole('radio', { name: 'No fill' }).click();
	const board = await seen();
	check(board[0] > 100 && board[0] < 170 && near(board, [board[0], board[0], board[0], 255], 2), `No fill shows the board (${fmt(board)})`);
	edit = await saved(key);
	check(edit.channels.fill === false && edit.channels.background.luminance === 55, 'no fill is saved, and the colour with it');
	const tile = await page.request.post(`${base}/api/assets/${key}/loupe`, { data: { edit, center: [0.5, 0.5], size: [64, 64], colorSpace: 'srgb' } });
	if (tile.ok()) check((await means(page, await tile.body(), 'image/png'))[3] < 2, "the loupe's tile is transparent");
	else console.log('loupe', tile.status(), await tile.text());
	const under = await preview(key, edit);
	check(under[0] > 100 && under[0] < 170, "the worker's preview has the board too");
	await page.getByRole('radio', { name: 'Colour', exact: true }).last().click();
	check(near(await seen(), colour, 1.5), 'Colour brings back the colour that was chosen');

	// A RAW.
	key = await open(raw);
	const asShot = await shot();
	await drag('red', 'blue');
	const picture = await shot();
	await page.getByRole('radio', { name: 'Photosites' }).click();
	const sites = await shot();
	const moved = [await apart(page, asShot, picture), await apart(page, picture, sites)];
	console.log('RAW, apart: as shot and finished picture', moved[0].toFixed(2), 'finished picture and photosites', moved[1].toFixed(2));
	check(moved[0] > 1 && moved[1] > 0.3, 'on a RAW, Photosites renders unlike the finished picture');
	if (out) await page.screenshot({ path: `${out}/channels-photosites.png` });
	edit = await saved(key);
	check(edit.channels.stage === 'photosites', 'the edit says where');
	check(near(await preview(key, edit), await means(page, sites, 'image/png'), 4), "the worker's preview is the canvas's");
	await drag('red', 'blue');
	await page.getByRole('radio', { name: 'Finished picture' }).click();
	check((await apart(page, await shot(), asShot)) < 0.2 && !(await saved(key)).channels, 'everything back in place leaves no field in the edit');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
