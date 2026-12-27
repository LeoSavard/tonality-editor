// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor's tools that read the photo, with WebGPU and without, giving the same answers: each is used at the same
// place of the photo in Chromium with WebGPU, then in a browser without it (Firefox where Playwright has it, else
// Chromium with WebGPU off), from the original each time, and what each saved is compared. Without WebGPU the server
// reads the photo for the editor (`POST …/sample`, `…/spot-source`, `…/upright`), from the proxy WebGPU would have on
// this screen.
//
//   node scripts/fallback-tools-smoke.mjs <base-url> <photo path on the server> [tool] [--upright <photo path>]
//
// With a tool's name (or the start of it), only that one. Upright runs on the `--upright` photo when one is given (it
// needs a photo with straight lines), else on the first.
// Run from web/ inside the dev container with --network host, against `./dev/serve` with the GPU. The photo's edit is
// reset to the original between runs.
import { chromium, firefox } from 'playwright';

const args = process.argv.slice(2);
const uprightAt = args.indexOf('--upright');
const uprightPhoto = uprightAt >= 0 ? args.splice(uprightAt, 2)[1] : null;
const [base, photo, only] = args;
if (!base || !photo) throw new Error('usage: fallback-tools-smoke.mjs <base-url> <photo path> [tool] [--upright <photo path>]');

const GPU = ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const withGpu = await chromium.launch({ headless: true, args: ['--no-sandbox', ...GPU] });
/** Firefox if it starts here (the dev image ships only Chromium), else Chromium with no WebGPU. */
async function launchFallback() {
	try {
		return { browser: await firefox.launch({ headless: true }), name: 'Firefox' };
	} catch {
		return { browser: await chromium.launch({ headless: true, args: ['--no-sandbox', '--disable-features=WebGPU'] }), name: 'Chromium with WebGPU off' };
	}
}
const fallback = await launchFallback();
console.log(`without WebGPU: ${fallback.name}`);

const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

let key = '';
const edit = async (page) => (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;

/** The editor on the original of `which`, in `browser`, its picture shown; `gpu` says which editor it must be. */
async function open(browser, gpu, which = photo) {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	await page.goto(`${base}/open?path=${encodeURIComponent(which)}`, { waitUntil: 'load' });
	key = page.url().split('/edit/')[1].split('?')[0];
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	// With WebGPU the editor shows a small proxy first and then its own: the tools read that one, so it is waited for.
	const proxied = gpu && page.waitForResponse((r) => /\/proxy\?long_edge=(?!768\b)\d+/.test(r.url()), { timeout: 120000 });
	await page.reload({ waitUntil: 'load' });
	if (proxied) await (await proxied).finished();
	await page.waitForFunction(() => document.documentElement.dataset.picture === 'shown', null, { timeout: 120000 });
	await page.waitForTimeout(1500);
	const fell = (await page.getByText('No WebGPU here').count()) > 0;
	if (gpu === fell) throw new Error(gpu ? 'no WebGPU adapter here: run on the GPU host' : 'expected the editor without WebGPU');
	await place(page);
	return { page, errors };
}

/** Open a section of the side panel by its header, and the groups around it. */
async function section(page, label) {
	const summary = page.locator('summary').filter({ hasText: label }).last();
	await summary.evaluate((s) => {
		for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	await summary.scrollIntoViewIfNeeded();
}

/** The photo's proportions, and where it sits at fit in a page: centred in the canvas, as large as it allows
 *  (`placeOnCanvas`), wherever each browser's layout puts the canvas. */
let aspect = 1;
let rect = null;
async function place(page) {
	const c = await page.locator('canvas[data-view]').boundingBox();
	const k = Math.min(c.width / aspect, c.height);
	rect = { x: c.x + (c.width - k * aspect) / 2, y: c.y + (c.height - k) / 2, w: k * aspect, h: k };
}
/** A point of the photo on screen, in whole CSS pixels: Firefox rounds a pointer's position, Chromium doesn't. */
const onScreen = (u, v) => [Math.round(rect.x + u * rect.w), Math.round(rect.y + v * rect.h)];
const at = (page, u, v) => page.mouse.click(...onScreen(u, v));

/** Save now, and the edit once the server has it. */
async function saved(page) {
	await page.keyboard.press('Control+s');
	await page.waitForTimeout(1500);
	return edit(page);
}

/** Each tool, run in a page; what it returns is compared between the two editors. */
const tools = {
	async 'white balance eyedropper'(page) {
		await section(page, /^White balance$/);
		await page.getByRole('button', { name: 'Pick a neutral' }).first().click();
		await at(page, 0.3, 0.62);
		await page.waitForFunction(() => !document.querySelector('[aria-label="Pick a neutral"][aria-pressed=true]'), null, { timeout: 30000 });
		return (await saved(page)).whiteBalance;
	},
	async 'Measure'(page) {
		const summary = page.locator('summary', { hasText: 'Measure' }).first();
		await summary.click();
		await page.getByRole('button', { name: 'Probe' }).click();
		await at(page, 0.55, 0.45);
		const row = async (name) => (await page.locator(`tr:has(th:text-is("${name}")) td`).allInnerTexts()).map((t) => t.trim());
		await page.waitForFunction(() => /^\d+ \d+ \d+$/.test(document.querySelector('tr:has(th) td')?.closest('table')?.querySelector('tr:nth-child(3) td')?.textContent?.trim() ?? ''), null, { timeout: 30000 }).catch(() => {});
		await page.waitForTimeout(2500);
		return { code: (await row('probe, 0…255'))[0], linear: Number((await row('probe, linear'))[0]), highest: Number((await row('highest channel'))[0]), white: (await row('at white'))[0], black: (await row('at black'))[0] };
	},
	async 'film negative and its base'(page) {
		await section(page, /^(Black and white|Black & white and film)$/);
		await page.getByRole('button', { name: /^Medium/ }).click();
		await page.getByRole('radiogroup', { name: 'Medium' }).getByRole('radio', { name: 'Film negative' }).click();
		await page.getByRole('button', { name: 'Pick the film base' }).waitFor({ timeout: 30000 });
		const first = await saved(page);
		await page.getByRole('button', { name: 'Pick the film base' }).click();
		await at(page, 0.08, 0.08);
		await page.waitForTimeout(1500);
		const picked = await saved(page);
		return { started: { negative: first.negative, whiteBalance: first.whiteBalance }, base: picked.negative?.base };
	},
	async 'brush stroke'(page) {
		await section(page, /^Masks$/);
		await page.getByTestId('mask.group.tools').click();
		await page.getByTestId('mask.add.brush').click();
		// A switch, lit by the new brush layer: tapped only if it is not (docs/UI.md, "Interaction rules").
		const paint = page.getByRole('group', { name: 'Brush' }).first().getByRole('button', { name: 'Paint', exact: true });
		if ((await paint.getAttribute('aria-pressed')) !== 'true') await paint.click();
		const path = [[0.3, 0.45], [0.42, 0.58], [0.55, 0.62], [0.7, 0.5]];
		await page.mouse.move(...onScreen(...path[0]));
		await page.mouse.down();
		// Steps of whole pixels too: a straight run between points whose ends are whole, 8 px at a time.
		for (const [u, v] of path.slice(1)) await page.mouse.move(...onScreen(u, v), { steps: 1 });
		await page.mouse.up();
		await page.waitForTimeout(1500);
		return (await saved(page)).masks?.[0]?.strokes;
	},
	async 'retouch spots'(page) {
		await section(page, /^Retouch$/);
		await page.getByRole('button', { name: 'Heal', exact: true }).click();
		// Two heals: the second's source is looked for in the photo with the first applied.
		await at(page, 0.4, 0.35);
		await page.getByRole('button', { name: 'Remove Heal 1' }).waitFor({ timeout: 30000 });
		await at(page, 0.62, 0.55);
		await page.getByRole('button', { name: 'Remove Heal 2' }).waitFor({ timeout: 30000 });
		await page.waitForTimeout(1000);
		const spots = (await saved(page)).spots;
		return spots?.map((s) => ({ at: s.at, from: s.from, radius: s.radius }));
	},
	async 'Upright'(page) {
		await section(page, /^Crop and straighten$/);
		const group = page.getByRole('group', { name: 'Upright' }).last();
		await group.scrollIntoViewIfNeeded();
		// Without WebGPU the view is the server's: after Upright, a render of the edit with its new geometry.
		const rendered = page.waitForRequest((r) => r.url().endsWith('/preview') && !!JSON.parse(r.postData() ?? '{}').edit?.geometry?.vertical, { timeout: 60000 }).catch(() => null);
		const asked = page.waitForResponse((r) => r.url().endsWith('/upright'), { timeout: 60000 }).catch(() => null);
		await group.getByRole('button', { name: 'Vertical', exact: true }).click();
		const gpu = !(await page.getByText('No WebGPU here').count());
		if (!gpu) check((await asked)?.ok() === true, 'Upright without WebGPU asks the server (POST …/upright)');
		await page.waitForTimeout(1500);
		const g = (await saved(page)).geometry;
		if (!gpu) check(!!(await rendered), `and the view is rendered again with the geometry it set (${JSON.stringify(g && { angle: g.angle, vertical: g.vertical })})`);
		return g ? { angle: g.angle, vertical: g.vertical, horizontal: g.horizontal, aspect: g.aspect, crop: g.crop } : null;
	},
	async 'tap to focus'(page) {
		await section(page, /^Depth$/);
		const ask = page.getByRole('button', { name: 'ML-assisted depth' });
		if (await ask.count()) await ask.click();
		const label = page.locator('#blur-amount-label');
		await label.waitFor({ timeout: 180000 });
		await label.locator('xpath=following-sibling::button').click();
		const input = label.locator('xpath=following-sibling::input');
		await input.fill('40');
		await input.press('Enter');
		await page.getByRole('button', { name: 'Tap to focus' }).click();
		await at(page, 0.5, 0.4);
		await page.waitForTimeout(1500);
		return (await saved(page)).lensBlur;
	}
};

/** Two strokes agree point for point, within the rounding of where the same place on screen lands in the photo. */
const sameStroke = (a, b) => a?.length === 1 && b?.length === 1 && ['erase', 'radius', 'feather', 'flow'].every((k) => a[0][k] === b[0][k]) && a[0].points.length === b[0].points.length && a[0].points.every((p, i) => Math.abs(p[0] - b[0].points[i][0]) <= 2e-4 && Math.abs(p[1] - b[0].points[i][1]) <= 2e-4);

/** Measure's numbers agree when the code values are the same and the linear ones within the GPUs' rounding. */
/** Spots agree where the same place on screen lands within rounding, and the sources chosen are the same places. */
const sameSpots = (a, b) =>
	a?.length === 2 &&
	b?.length === 2 &&
	a.every((s, i) => {
		const t = b[i];
		// The same place on screen, within rounding; the same source chosen: the same step from it, to the last bits.
		const placed = ['at', 'from'].every((k) => Math.abs(s[k][0] - t[k][0]) <= 2e-4 && Math.abs(s[k][1] - t[k][1]) <= 2e-4);
		const step = [0, 1].every((c) => Math.abs(s.from[c] - s.at[c] - (t.from[c] - t.at[c])) <= 1e-9);
		return placed && step && s.radius === t.radius;
	});

/**
 * Upright agrees within what two GPUs' develops of one proxy leave between them (mean ΔE2000 ≤ 0.5 by the parity
 * rule): the same lines found, so the solve's sliders within a step of their rounding (0.01°, 0.1) and the crop it
 * fits within 0.002 of the picture.
 */
const sameUpright = (a, b) =>
	!!a &&
	!!b &&
	Math.abs(a.angle - b.angle) <= 0.05 &&
	Math.abs(a.vertical - b.vertical) <= 0.3 &&
	Math.abs(a.horizontal - b.horizontal) <= 0.3 &&
	Math.abs(a.aspect - b.aspect) <= 1 &&
	['left', 'top', 'right', 'bottom'].every((k) => Math.abs(a.crop[k] - b.crop[k]) <= 0.002);

const agree = {
	Upright: sameUpright,
	'retouch spots': sameSpots,
	'brush stroke': sameStroke,
	Measure: (a, b) => a.code === b.code && Math.abs(a.linear - b.linear) <= 2e-4 && Math.abs(a.highest - b.highest) <= 2e-4 && Math.abs(parseFloat(a.white) - parseFloat(b.white)) <= 0.2 && Math.abs(parseFloat(a.black) - parseFloat(b.black)) <= 0.2
};

try {
	{
		// The photo's proportions, read from the server's picture.
		const { page } = await open(fallback.browser, false);
		aspect = await page.locator('img[src^="blob:"]:not([data-tile])').first().evaluate((e) => e.naturalWidth / e.naturalHeight);
		await page.close();
	}
	const caps = await (await (await withGpu.newPage()).request.get(`${base}/api/capabilities`)).json();
	for (const [name, run] of Object.entries(tools)) {
		if (only && !name.startsWith(only)) continue;
		if ((name.startsWith('film') && !caps.modules?.includes('film')) || (name === 'tap to focus' && !(caps.modules?.includes('depth') && caps.maskNames?.includes('depth')))) {
			console.log(`--  ${name}: no film module here`);
			continue;
		}
		const results = [];
		for (const [browser, gpu] of [[withGpu, true], [fallback.browser, false]]) {
			const { page, errors } = await open(browser, gpu, name === 'Upright' ? (uprightPhoto ?? photo) : photo);
			results.push(await run(page));
			check(errors.length === 0, `${name} ${gpu ? 'with' : 'without'} WebGPU: no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
			await page.close();
		}
		const [a, b] = results;
		check(a !== undefined && a !== null && (name !== 'white balance eyedropper' || a.mode === 'custom') && (agree[name] ?? same)(a, b), `${name}: the same with WebGPU and without (${JSON.stringify(a)} | ${JSON.stringify(b)})`);
	}
	console.log(`${steps.length} checks passed`);
} finally {
	await withGpu.close();
	await fallback.browser.close();
}
