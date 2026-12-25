// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Colour film end to end (module `film`; DESIGN.md §7, "Film" and "Colour film, spectrally"; docs/STOCKS.md): the
// film rendering turned on under Colour, the canvas and the worker's preview both rendering it; halation; grain per
// dye layer; then the synthetic colour stock (crates/color/testdata/synthetic-colour-stock.json, made for the
// purpose, no product) imported through the editor and chosen. With the two standards configured the stock
// renders, on the canvas and in the worker, and follows the scene's light; without them the photo is not shown,
// the editor says why, and going on without the stock brings back the per-channel rendering.
//
//   node web/scripts/film-smoke.mjs <base-url> <photo path on the server> [standards|none]
//
// Run inside the dev container with --network host, against `TONALITY_FEATURES=full ./dev/serve` — for
// `standards`, one started with TONALITY_STATUS_A and TONALITY_ISO_DAYLIGHT naming two stand-in tables (any
// densitometer and light: this checks the plumbing, not a film). The photo's edit is reset first.
import { chromium } from 'playwright';

const [base, photo, mode = 'none'] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: film-smoke.mjs <base-url> <photo path> [standards|none]');
const STOCK = new URL('../../crates/color/testdata/synthetic-colour-stock.json', import.meta.url).pathname;
const ID = 'tonality-synthetic-colour';
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

/** Mean absolute difference of two same-size images over all three channels, 0…255. */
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
			for (let i = 0; i < x.length; i += 4) s += Math.abs(x[i] - y[i]) + Math.abs(x[i + 1] - y[i + 1]) + Math.abs(x[i + 2] - y[i + 2]);
			return s / ((x.length / 4) * 3);
		},
		{ a: Buffer.from(a).toString('base64'), b: Buffer.from(b).toString('base64') }
	);
}

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	// Every "More" fold open (`$lib/ui/kit/More.svelte`, remembered per device), so folded controls can be reached.
	await page.addInitScript(() => { for (const k of ['film', 'lens']) localStorage.setItem(`tonality.more.${k}`, '1'); });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const caps = await (await page.request.get(`${base}/api/capabilities`)).json();
	check(caps.modules?.includes('film'), 'the server has the film module');
	await page.request.delete(`${base}/api/stocks/${ID}`);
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
		// Saved now (⌘S / Ctrl+S), rather than racing the few seconds an edit otherwise waits before it saves.
		await page.keyboard.press('ControlOrMeta+s');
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
	/** A slider to its far end, by keyboard. */
	const toEnd = async (name) => {
		const s = page.getByRole('slider', { name, exact: true }).last();
		await s.scrollIntoViewIfNeeded();
		await s.focus();
		await page.keyboard.press('End');
		await page.waitForTimeout(4000);
	};

	const neutral = await canvas.screenshot();
	const neutralEdit = await saved();
	// B&W and film's Medium menu (the owner, 2026-12-21: docs/PEER.md P-32).
	await page.getByRole('button', { name: /^Medium/ }).last().click();
	await page.getByRole('radiogroup', { name: 'Medium' }).getByRole('radio', { name: 'Colour film', exact: true }).click();
	await page.waitForTimeout(4000);
	let edit = await saved();
	check(edit.film?.amount === 100 && edit.film?.interlayer === 45 && !edit.film.stock, 'Colour film turns the film rendering on, with no stock');
	const film = await canvas.screenshot();
	let d = await distance(page, neutral, film);
	check(d > 0.5, `the canvas renders it (mean difference from neutral ${d.toFixed(2)} levels)`);
	d = await distance(page, await (await preview(neutralEdit)).body(), await (await preview(edit)).body());
	check(d > 0.5, `and the worker (${d.toFixed(2)})`);

	await toEnd('Halation');
	edit = await saved();
	check(edit.film?.halation === 100, 'Halation is kept in the edit');
	d = await distance(page, film, await canvas.screenshot());
	check(d > 0.05, `and glows on the canvas (${d.toFixed(2)})`);

	await toEnd('Amount');
	// Grain's Amount is the last slider of that name in the section; film's own is already at 100.
	const grained = await saved();
	check(grained.grain?.amount === 100 && !grained.grain.layered, 'grain is one grain until asked otherwise');
	await page.getByRole('button', { name: 'Dye layers', exact: true }).click();
	await page.waitForTimeout(4000);
	edit = await saved();
	check(edit.grain?.layered === true, 'Dye layers grains each layer on its own');
	d = await distance(page, await (await preview(grained)).body(), await (await preview(edit)).body());
	check(d > 0.05, `which the worker renders differently (${d.toFixed(2)})`);
	await page.screenshot({ path: '/src/testdata/cache/shots/phase5c-film.png' });

	const generic = await canvas.screenshot();
	const genericEdit = edit;
	await page.locator('input[aria-label="Colour stock file"]').setInputFiles(STOCK);
	await page.getByRole('radio', { name: 'Synthetic colour test stock (not a product)' }).waitFor({ timeout: 15000 });
	await page.waitForTimeout(3000);
	edit = await saved();
	check(edit.film?.stock === ID, 'importing a colour stock chooses it, and the edit names it');
	const panel = page.getByRole('alertdialog', { name: 'Incomplete edit' });
	if (mode === 'standards') {
		// The first request measures the profile: seconds to a minute.
		await page.waitForFunction(async (u) => !!(await (await fetch(u)).json()).slide, `${base}/api/stocks/${ID}`, { timeout: 300000 });
		await page.waitForTimeout(8000);
		check((await panel.count()) === 0, 'with the standards configured, the photo is shown');
		const stock = await canvas.screenshot();
		d = await distance(page, generic, stock);
		check(d > 1, `the canvas renders the stock, not the per-channel curves (${d.toFixed(2)})`);
		const r = await preview(edit);
		check(r.ok(), 'the worker renders it');
		d = await distance(page, await (await preview(genericEdit)).body(), await r.body());
		check(d > 1, `differently from the per-channel curves too (${d.toFixed(2)})`);
		check((await page.getByRole('slider', { name: 'Halation', exact: true }).count()) === 0, "halation and interlayer effects are not offered: the stock's chain is its sheet's");
		await page.getByRole('radio', { name: 'Tungsten', exact: true }).click();
		await page.waitForTimeout(3000);
		check((await saved()).film?.light === 'tungsten', "the scene's light is kept in the edit");
		d = await distance(page, stock, await canvas.screenshot());
		check(d > 1, `and the stock sees it (${d.toFixed(2)})`);
		await page.screenshot({ path: '/src/testdata/cache/shots/phase5c-stock.png' });
		// The tone controls reach a stock: they once moved and did nothing, reaching the picture only through the
		// neutral rendering the stock had replaced.
		for (const name of ['Contrast', 'Blacks']) {
			const before = await canvas.screenshot();
			const s = page.getByRole('slider', { name, exact: true }).first();
			await s.evaluate((el) => {
				for (let d = el.closest('details'); d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
			});
			await s.scrollIntoViewIfNeeded();
			await s.focus();
			await page.keyboard.press('End');
			await page.waitForTimeout(4000);
			d = await distance(page, before, await canvas.screenshot());
			check(d > 1, `${name} grades what the stock gives (${d.toFixed(2)})`);
		}
	} else {
		await panel.waitFor({ timeout: 30000 });
		check((await panel.innerText()).includes(`“${ID}”`), 'without the standards the photo is not shown, and the panel names the stock');
		check((await section.locator('..').innerText()).includes('needs two standards files'), 'the section says why: no standards to measure it through');
		check((await preview(edit)).status() === 409, 'the worker refuses to render it');
		await page.screenshot({ path: '/src/testdata/cache/shots/phase5c-stock-unmeasured.png' });
		await panel.getByRole('button', { name: 'Edit without it' }).click();
		await panel.waitFor({ state: 'detached', timeout: 15000 });
		await page.waitForTimeout(3000);
		edit = await saved();
		check(edit.film && !edit.film.stock && edit.film.halation === 100, 'going on without it keeps the film rendering, on its per-channel curves');
		check((await preview(edit)).ok(), 'which renders');
	}
	// None first among the stocks, and the lit one tapped again stays (the owner, 2026-12-25; docs/UI.md, "Interaction
	// rules"; without None from 2026-12-21, P-32).
	const stocks = page.getByRole('radiogroup', { name: 'Colour stock' });
	const none = stocks.getByRole('radio', { name: 'None', exact: true });
	check((await stocks.getByRole('radio').first().innerText()).trim() === 'None', 'the colour stocks list None first');
	const chip = stocks.getByRole('radio', { name: 'Synthetic colour test stock (not a product)' });
	if ((await chip.getAttribute('aria-checked')) !== 'true') {
		await chip.click();
		await page.waitForTimeout(3000);
		const back = page.getByRole('alertdialog', { name: 'Incomplete edit' });
		if (await back.count()) await back.getByRole('button', { name: 'Edit without it' }).waitFor({ timeout: 15000 }).catch(() => {});
	}
	check((await saved()).film?.stock === ID, 'the stock chosen');
	await chip.click();
	await page.waitForTimeout(3000);
	check((await saved()).film?.stock === ID && (await chip.getAttribute('aria-checked')) === 'true', 'tapped again, it stays chosen');
	await none.click();
	await page.waitForTimeout(4000);
	edit = await saved();
	check(edit.film && !edit.film.stock, `None: the film rendering on its per-channel curves (${JSON.stringify(edit.film)})`);
	check((await chip.getAttribute('aria-checked')) === 'false' && (await none.getAttribute('aria-checked')) === 'true', 'and None is the one lit');
	await page.request.delete(`${base}/api/stocks/${ID}`);
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
