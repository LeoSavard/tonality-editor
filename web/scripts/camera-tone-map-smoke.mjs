// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A browser check for the ProRAW tone map switch (DESIGN.md §5, "The camera's own tone map"): a ProRAW opens with
// its file's tone map on, its one chip lit; turned off, it fetches the proxy decoded without it, the picture changes,
// and the edit saves `cameraToneMap: false`; turned on again, the first picture comes back. The worker's previews
// agree, and an edit from before process version 13 renders as off. A photo whose file carries no tone map shows no
// switch.
//
//   node web/scripts/camera-tone-map-smoke.mjs <base-url> <ProRAW path on the server> <other RAW path> <out dir>
//
// Run inside the dev container against a `./dev/serve` whose folder holds both (copies: the photos' edits are reset
// to the original, and written there).
import { chromium } from 'playwright';
import { writeFileSync } from 'node:fs';

const [base, proraw, other, out] = process.argv.slice(2);
if (!base || !proraw || !other || !out) throw new Error('usage: camera-tone-map-smoke.mjs <base-url> <ProRAW path> <other RAW path> <out dir>');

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

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	const problems = [];
	page.on('pageerror', (e) => problems.push(`[pageerror] ${e.message}`));
	page.on('console', (m) => m.type() === 'error' && problems.push(`[console error] ${m.text()}`));
	const proxies = [];
	page.on('request', (r) => r.url().includes('/proxy?') && proxies.push(r.url()));
	const arrived = [];
	page.on('requestfinished', (r) => r.url().includes('/proxy?') && arrived.push(r.url()));

	const open = async (photo) => {
		await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
		await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 180000 });
		return page.url().split('/edit/')[1];
	};
	const key = await open(proraw);
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	await open(proraw);
	if (await page.getByText('This browser has no WebGPU').count()) throw new Error('no WebGPU adapter');
	// A switch, one chip lit while it is on (docs/UI.md, "Interaction rules").
	const toneMap = page.getByRole('button', { name: 'ProRAW tone map', exact: true }).first();
	await toneMap.waitFor({ state: 'visible', timeout: 60000 });
	check((await toneMap.getAttribute('aria-pressed')) === 'true', 'a ProRAW never edited opens with its tone map on');
	// The proxy follows the controls: the first one is asked for once the GPU passes are built.
	for (let t = 0; t < 1200 && !proxies.length; t++) await page.waitForTimeout(100);
	check(proxies.length > 0 && proxies.every((u) => !u.includes('camera_tone_map')), 'and its proxy is the one with the tone map');

	/**
	 * Where the editor's histogram sits, 0 (black) … 1 (white): the centre of its filled area across. Read from the
	 * histogram's own canvas, which the editor draws from the developed picture; a software GPU's WebGPU canvas
	 * can't be captured in a screenshot, so this, not the photo's canvas, is what is compared.
	 */
	/** The histogram's centre once it has moved from `from` by more than `by` (or held within it, `by` < 0), or
	 *  what it is after a minute and a half: a software GPU takes seconds to develop a new proxy and count it. */
	const histogram = async (from = null, by = 0) => {
		let now = null;
		for (let t = 0; t < 45; t++) {
			await page.waitForTimeout(2000);
			now = await centre();
			if (now === null || from === null) continue;
			if (by > 0 ? Math.abs(now - from) > by : Math.abs(now - from) < -by) return now;
		}
		return now;
	};
	const centre = () =>
		page.evaluate(() => {
			for (const c of document.querySelectorAll('canvas')) {
				const ctx = c.width && c.height && c.checkVisibility() ? c.getContext('2d') : null;
				if (!ctx) continue;
				const d = ctx.getImageData(0, 0, c.width, c.height).data;
				let [sum, n] = [0, 0];
				for (let i = 0; i < d.length; i += 4) {
					const a = d[i + 3];
					sum += a * ((i / 4) % c.width) / (c.width - 1);
					n += a;
				}
				if (n) return sum / n;
			}
			return null;
		});
	/** The saved edit, once it holds `has` (saving follows the last change by a moment). */
	const saved = async (has) => {
		for (let t = 0; ; t++) {
			const edit = (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;
			if (has(edit) || t >= 40) return edit;
			await new Promise((r) => setTimeout(r, 250));
		}
	};
	const preview = async (edit, name) => {
		const r = await page.request.post(`${base}/api/assets/${key}/preview`, { data: { edit, colorSpace: 'srgb', longEdge: 1200 } });
		check(r.ok(), `the worker previews ${name}`);
		const jpeg = await r.body();
		writeFileSync(`${out}/${name}.jpg`, jpeg);
		return jpeg;
	};

	// Once the first picture is drawn and counted.
	for (let t = 0; t < 600 && (await page.evaluate(() => document.documentElement.dataset.picture)) !== 'shown'; t++) await page.waitForTimeout(100);
	await page.waitForTimeout(5000);
	const on = await centre();
	check(on !== null, 'the editor draws a histogram');
	const before = proxies.length;
	await toneMap.click();
	for (let t = 0; t < 600 && !proxies.slice(before).some((u) => u.includes('camera_tone_map=false')); t++) await page.waitForTimeout(100);
	check(proxies.slice(before).some((u) => u.includes('camera_tone_map=false')), 'turned off, it fetches the proxy decoded without the tone map');
	for (let t = 0; t < 1800 && !arrived.some((u) => u.includes('camera_tone_map=false')); t++) await page.waitForTimeout(100);
	check(arrived.some((u) => u.includes('camera_tone_map=false')), 'and it arrives');
	const off = await histogram(on, 0.02);
	const offEdit = await saved((e) => e.cameraToneMap === false);
	check(offEdit.cameraToneMap === false, 'the edit saves the tone map off');
	log(`histogram's centre: on ${on.toFixed(3)}, off ${off.toFixed(3)}`);
	check(off < on - 0.02, 'the picture darkens in the browser without the tone map (a backlit ProRAW)');

	const asked = proxies.length;
	await toneMap.click();
	for (let t = 0; t < 600 && proxies.length === asked; t++) await page.waitForTimeout(100);
	check(proxies.length > asked && !proxies.at(-1).includes('camera_tone_map'), 'turned on, it fetches the proxy with the tone map again');
	await saved((e) => e.cameraToneMap === true);
	const back = await histogram(on, -0.003);
	log(`histogram's centre: on again ${back.toFixed(3)}`);
	check(Math.abs(back - on) < 0.003, 'and brings the first picture back');

	// The worker: the edit's switch picks its proxy, and an edit from before version 13 is Off.
	const onEdit = { ...offEdit, cameraToneMap: true };
	const old = { ...offEdit, processVersion: 12 };
	delete old.cameraToneMap;
	const [pOn, pOff, pOld] = [await preview(onEdit, 'worker-on'), await preview(offEdit, 'worker-off'), await preview(old, 'worker-old')];
	let d = await difference(page, pOn, 'image/jpeg', pOff, 'image/jpeg');
	log('worker, on against off', JSON.stringify(d));
	check(d.moved > 0.2, 'the worker renders the switch too');
	d = await difference(page, pOff, 'image/jpeg', pOld, 'image/jpeg');
	log('worker, off against an edit from before', JSON.stringify(d));
	check(d.moved < 0.01, 'an edit from before version 13 renders with the tone map off');
	// The loupe decodes the file at full resolution, apart from the proxy: the switch reaches it too.
	const loupe = async (edit) => {
		const r = await page.request.post(`${base}/api/assets/${key}/loupe`, { data: { edit, center: [0.5, 0.6], size: [384, 384], colorSpace: 'srgb' } });
		check(r.ok(), 'the worker draws the loupe');
		return r.body();
	};
	const [lOn, lOff] = [await loupe(onEdit), await loupe(offEdit)];
	d = await difference(page, lOn, 'image/png', lOff, 'image/png');
	log('loupe, on against off', JSON.stringify(d));
	check(d.moved > 0.2, 'the loupe follows the switch');
	d = await difference(page, lOn, 'image/png', await loupe(onEdit), 'image/png');
	check(d.moved < 0.01, 'and goes back with it');

	await open(other);
	await page.waitForTimeout(1500);
	check((await page.getByRole('button', { name: 'ProRAW tone map', exact: true }).count()) === 0, 'a RAW without a tone map shows no switch');
	check(problems.length === 0, `no page errors (${problems.join('; ')})`);
	for (const s of steps) log(`ok: ${s}`);
} finally {
	await browser.close();
}
