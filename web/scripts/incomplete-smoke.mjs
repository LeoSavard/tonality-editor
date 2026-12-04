// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// An edit needing what this install lacks is not rendered (DESIGN.md §4, "What an edit needs"). On the core build:
// an edit with a film negative (module `film`). On a build with `luts`: an edit naming a LUT the server never had.
// Either way: the viewport is covered by the incomplete-edit panel naming what is missing, nothing is drawn, the
// worker's preview refuses it (409) and its thumbnail is the grey tile; then *Edit without it* takes it out as a new
// version and the photo is drawn again.
//
//   node web/scripts/incomplete-smoke.mjs <base-url> <photo path on the server>
//
// Run inside the dev container with --network host, against `./dev/serve` (either build). The photo's edit is reset.
import { chromium } from 'playwright';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: incomplete-smoke.mjs <base-url> <photo path>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 } });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const modules = (await (await page.request.get(`${base}/api/capabilities`)).json()).modules ?? [];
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
	const state = await (await page.request.get(api('/edit'))).json();
	const film = !modules.includes('film');
	if (!film && !modules.includes('luts')) throw new Error('this build has film and no luts: nothing to test');
	const edit = film
		? { ...state.edit, negative: { base: [0.9, 0.55, 0.3], gamma: 0.6 } }
		: { ...state.edit, lut: { id: '00000000deadbeef', name: 'Never uploaded', amount: 100, space: 'srgb' } };
	console.log('testing', film ? 'a negative without the film module' : 'a LUT the server never had');
	await page.request.put(api('/edit'), { data: { edit, base: state.head } });
	const preview = await page.request.post(api('/preview'), { data: { edit, colorSpace: 'srgb', longEdge: 400 } });
	const body = await preview.json().catch(() => ({}));
	check(preview.status() === 409 && body.missing?.length > 0, `the worker refuses to render it (${preview.status()}, missing ${JSON.stringify(body.missing)})`);
	const thumb = await page.request.get(api('/thumb'));
	check((thumb.headers()['content-type'] ?? '').includes('svg'), 'its thumbnail is the incomplete tile');

	await open();
	const panel = page.getByRole('alertdialog', { name: 'Incomplete edit' });
	await panel.waitFor({ timeout: 15000 });
	const said = (await panel.innerText()).replace(/\s+/g, ' ');
	console.log('panel:', said);
	check(film ? said.includes('Film') : said.includes('Never uploaded'), 'the panel names what is missing');
	if (!film) check(await panel.getByRole('button', { name: 'Upload its .cube file…' }).isVisible(), "the LUT module's own control to load it is offered");
	await page.screenshot({ path: `/src/testdata/cache/shots/incomplete-${film ? 'core-negative' : 'full-lut'}.png` });

	await panel.getByRole('button', { name: /^Edit without/ }).click();
	await panel.waitFor({ state: 'detached', timeout: 15000 });
	await page.waitForTimeout(2000);
	const after = await (await page.request.get(api('/edit'))).json();
	check(film ? !after.edit.negative : !after.edit.lut, 'Edit without it takes it out of the saved edit');
	const history = await (await page.request.get(api('/history'))).json();
	check(history.nodes.some((n) => (film ? n.edit.negative : n.edit.lut)), 'the version with it stays in History');
	check((await page.request.post(api('/preview'), { data: { edit: after.edit, colorSpace: 'srgb', longEdge: 400 } })).ok(), 'the worker renders what is left');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
