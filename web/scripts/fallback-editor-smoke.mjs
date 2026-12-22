// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor in a browser without WebGPU, where the server renders the photo (`POST …/preview`): zooming and panning
// move its picture at once and bring a sharper render of the part on screen; a slider's change shows while it is
// being made, with one render at a time and the last one the edit as it ended; before and after, and the histogram.
//
//   node scripts/fallback-editor-smoke.mjs <base-url> <photo path on the server>
//
// In Firefox where Playwright has it here, else Chromium with WebGPU switched off; it says which. Run from web/ inside
// the dev container with --network host, against `./dev/serve`. The photo's edit is reset to the original first.
import { chromium, firefox } from 'playwright';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: fallback-editor-smoke.mjs <base-url> <photo path>');

/** Firefox if it starts here (the dev image ships only Chromium), else Chromium with no WebGPU. */
async function launch() {
	try {
		return { browser: await firefox.launch({ headless: true }), name: 'Firefox' };
	} catch {
		return { browser: await chromium.launch({ headless: true, args: ['--no-sandbox', '--disable-features=WebGPU'] }), name: 'Chromium with WebGPU off' };
	}
}
const { browser, name } = await launch();
console.log(`browser: ${name}`);
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
	console.log(`ok  ${what}`);
};
const near = (a, b, eps) => Math.abs(a - b) <= eps;

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	/** Every preview asked of the server, with what it asked. */
	const asked = [];
	page.on('request', (r) => {
		if (r.method() === 'POST' && r.url().endsWith('/preview')) asked.push(JSON.parse(r.postData() ?? '{}'));
	});
	await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
	const key = page.url().split('/edit/')[1].split('?')[0];
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	await page.reload({ waitUntil: 'load' });
	await page.getByText('No WebGPU here').waitFor({ timeout: 60000 });
	await page.waitForFunction(() => document.documentElement.dataset.picture === 'shown', null, { timeout: 120000 });
	check(true, 'the editor opens without WebGPU and shows the server’s picture');

	const picture = page.locator('img[src^="blob:"]:not([data-tile])').first();
	const canvas = page.locator('canvas[data-view]');
	const cbox = await canvas.boundingBox();
	const place = () => picture.evaluate((e) => { const r = e.getBoundingClientRect(); return { x: r.left, y: r.top, w: r.width, h: r.height, src: e.getAttribute('src') }; });
	const fit = await place();
	check(fit.w > cbox.width * 0.6 || fit.h > cbox.height * 0.6, `at fit the picture fills the view (${Math.round(fit.w)} × ${Math.round(fit.h)})`);

	// The histogram comes with the server's render.
	const clip = await page.locator('[aria-label^="Show highlight clipping"]').first().getAttribute('aria-label');
	check(/\(\d/.test(clip ?? ''), `the histogram shows (${clip})`);

	// ---------- zoom: the wheel, at once, then a sharper render of what is on screen
	const [cx, cy] = [cbox.x + cbox.width / 2, cbox.y + cbox.height / 2];
	await page.mouse.move(cx, cy);
	await page.mouse.wheel(0, -500);
	await page.waitForTimeout(300);
	const zoomed = await place();
	check(zoomed.w > fit.w * 2, `the wheel zooms in at once (${Math.round(fit.w)} → ${Math.round(zoomed.w)} px wide)`);
	check(near(zoomed.x + zoomed.w / 2 - cx, (fit.x + fit.w / 2 - cx) * (zoomed.w / fit.w), 3), 'about the pointer');
	const readout = page.getByRole('button', { name: /^Fit · \d+ %$/ });
	check(await readout.isVisible(), `and says how far in (${await readout.textContent()})`);
	const tile = page.locator('img[data-tile]');
	await tile.waitFor({ timeout: 30000 });
	const sharp = await tile.evaluate((e) => new Promise((ok) => (e.complete ? ok() : (e.onload = ok))).then(() => ({ natural: e.naturalWidth, shown: e.getBoundingClientRect().width })));
	check(sharp.natural >= sharp.shown * 0.9, `then a render of the part on screen at the size it is shown (${sharp.natural} px for ${Math.round(sharp.shown)})`);
	const last = asked.at(-1);
	check(Array.isArray(last.region) && last.longEdge > fit.w, `asked as a region at a larger size (${last.longEdge} px, ${last.region.map((v) => v.toFixed(2)).join(', ')})`);

	// ---------- pan: a drag moves the picture by as much
	await page.mouse.move(cx, cy);
	await page.mouse.down();
	await page.mouse.move(cx - 200, cy - 100, { steps: 10 });
	await page.mouse.up();
	await page.waitForTimeout(200);
	const panned = await place();
	check(near(panned.x - zoomed.x, -200, 3) && near(panned.y - zoomed.y, -100, 3), `a drag pans (${Math.round(panned.x - zoomed.x)}, ${Math.round(panned.y - zoomed.y)})`);

	// ---------- back to fit
	await readout.click();
	await page.waitForTimeout(300);
	const back = await place();
	check(near(back.x, fit.x, 1) && near(back.w, fit.w, 1), 'the readout puts the photo back at fit');
	check(!(await tile.count()), 'and the sharper part goes with the zoom');

	// ---------- the keys: + and − step the zoom about the middle, 0 goes back to fit
	await page.mouse.click(cbox.x + 5, cbox.y + 5);
	await page.keyboard.press('+');
	await page.waitForTimeout(300);
	const keyed = await place();
	check(keyed.w > fit.w * 1.2 && near(keyed.x + keyed.w / 2, fit.x + fit.w / 2, 3), `+ zooms in about the middle (${Math.round(fit.w)} → ${Math.round(keyed.w)} px wide)`);
	await page.keyboard.press('+');
	await page.waitForTimeout(300);
	const twice = await place();
	check(twice.w > keyed.w * 1.2, `+ again, further (${Math.round(twice.w)} px wide)`);
	await page.keyboard.press('-');
	await page.waitForTimeout(300);
	check(near((await place()).w, keyed.w, 2), '− steps back');
	await page.keyboard.press('0');
	await page.waitForTimeout(300);
	check(near((await place()).w, fit.w, 1), '0 goes back to fit');

	// ---------- a slider: the picture changes while it is moved, with one render at a time
	const exposure = page.getByRole('slider', { name: 'Exposure', exact: true }).first();
	const sbox = await exposure.boundingBox();
	const before = asked.length;
	const srcBefore = (await place()).src;
	await page.mouse.move(sbox.x + sbox.width / 2, sbox.y + sbox.height / 2);
	await page.mouse.down();
	await page.mouse.move(sbox.x + sbox.width * 0.62, sbox.y + sbox.height / 2, { steps: 4 });
	await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, srcBefore, { timeout: 15000 });
	check(true, 'dragging Exposure updates the picture before the slider is let go');
	let inFlight = 0;
	let most = 0;
	page.on('request', (r) => r.url().endsWith('/preview') && (most = Math.max(most, ++inFlight)));
	page.on('requestfinished', (r) => r.url().endsWith('/preview') && inFlight--);
	page.on('requestfailed', (r) => r.url().endsWith('/preview') && inFlight--);
	for (let i = 0; i < 20; i++) await page.mouse.move(sbox.x + sbox.width * (0.62 + i * 0.008), sbox.y + sbox.height / 2);
	await page.mouse.up();
	await page.waitForTimeout(3000);
	await page.waitForFunction(() => !document.querySelector('[role=status]')?.textContent?.includes('Developing'), null, { timeout: 30000 }).catch(() => {});
	const renders = asked.length - before;
	check(most <= 1, `one render at a time (${most} at most in flight)`);
	check(renders < 24, `moves are not each a render (${renders} renders for 24 moves)`);
	// Saved now, so the server's edit is the one on screen to compare the last render with.
	await page.keyboard.press('Control+s');
	await page.waitForTimeout(1500);
	const saved = (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit.exposure.ev;
	check(saved !== 0 && Math.abs(asked.at(-1).edit.exposure.ev - saved) < 1e-6, `the last render is of the edit as it ended (Exposure ${saved} EV)`);

	// ---------- before and after: the compared version, and back from the renders kept
	await page.mouse.click(cbox.x + 5, cbox.y + 5);
	const edited = (await place()).src;
	await page.keyboard.press('\\');
	await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, edited, { timeout: 15000 });
	check(await page.getByText(/^As (shot|saved)$/).first().isVisible(), '\\ shows the photo as shot');
	const n = asked.length;
	await page.keyboard.press('\\');
	await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') === s, edited, { timeout: 5000 });
	check(asked.length === n, 'and back to the edit at once, from the render kept');

	check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
	console.log(`${steps.length} checks passed in ${name}`);
} finally {
	await browser.close();
}
