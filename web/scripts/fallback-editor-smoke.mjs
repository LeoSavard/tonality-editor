// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The editor in a browser without WebGPU, where the server renders the photo (`POST …/preview`): zooming and panning
// move its picture at once and bring a sharper render of the part on screen; a slider's change shows while it is
// being made, with one render at a time and the last one the edit as it ended; before and after, and the histogram.
// On a ProRAW, before and after with its tone map off: both sides from the one decode the server holds (its own
// count, `GET …/sessions`).
//
//   node scripts/fallback-editor-smoke.mjs <base-url> <photo path on the server> [printer profile .icc]
//
// With a printer profile (module `proof`), the soft proof too: uploaded, on, its warning, off; deleted at the end.
//
// In Firefox where Playwright has it here, else Chromium with WebGPU switched off; it says which. Run from web/ inside
// the dev container with --network host, against `./dev/serve`. The photo's edit is reset to the original first.
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { chromium, firefox } from 'playwright';

const [base, photo, icc] = process.argv.slice(2);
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
	await page.addInitScript(() => localStorage.removeItem('tonality.proof'));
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
	/** Open a section of the side panel by its header, and the groups around it. */
	const section = async (label) => {
		const summary = page.locator('summary').filter({ hasText: new RegExp(`^${label}$`) }).last();
		await summary.evaluate((s) => {
			for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
		});
		await summary.scrollIntoViewIfNeeded();
	};
	/** Until the last render asked for has come back and is the one shown. */
	const settle = async () => {
		await page.waitForTimeout(500);
		await page.waitForFunction(() => !document.querySelector('[role=status]')?.textContent?.includes('Developing'), null, { timeout: 30000 }).catch(() => {});
		await page.waitForFunction(() => document.querySelector('img[src^="blob:"]:not([data-tile])')?.complete, null, { timeout: 30000 });
		await page.waitForTimeout(1500);
	};
	/** How many pixels of the shown picture are focus peaking's colour (`overlays::PEAK_COLOUR`). */
	const peakCount = () =>
		picture.evaluate((img) => {
			const c = document.createElement('canvas');
			[c.width, c.height] = [img.naturalWidth, img.naturalHeight];
			const g = c.getContext('2d');
			g.drawImage(img, 0, 0, c.width, c.height);
			const d = g.getImageData(0, 0, c.width, c.height).data;
			let n = 0;
			// (250, 219, 38), a little off through the JPEG and the browser's colour management.
			for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] > 165 && d[i + 2] < 110 && d[i] - d[i + 2] > 120) n++;
			return n;
		});
	/** The mean saturation (max − min channel) and level of the shown picture's top and bottom quarters, 0…1. */
	const pictureStats = () =>
		picture.evaluate((img) => {
			const c = document.createElement('canvas');
			[c.width, c.height] = [96, 72];
			const g = c.getContext('2d');
			g.drawImage(img, 0, 0, 96, 72);
			const d = g.getImageData(0, 0, 96, 72).data;
			const band = (y0, y1) => {
				let [sat, lum, n] = [0, 0, 0];
				for (let y = y0; y < y1; y++)
					for (let x = 0; x < 96; x++) {
						const i = (y * 96 + x) * 4;
						sat += (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2])) / 255;
						lum += (d[i] + d[i + 1] + d[i + 2]) / 765;
						n++;
					}
				return { sat: Math.round((sat / n) * 1000) / 1000, lum: Math.round((lum / n) * 1000) / 1000 };
			};
			return { top: band(0, 18), bottom: band(54, 72) };
		});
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

	// ---------- before and after on a ProRAW whose edit has its tone map off: the compared version is developed from
	// the edit's decode, as WebGPU develops it from the proxy it holds, so the server holds one session for both sides
	// and the flip decodes nothing (before, the other side's decode was opened again at each flip).
	const toneMap = page.getByRole('button', { name: 'ProRAW tone map', exact: true }).first();
	await section('Light');
	if (await toneMap.count()) {
		const sessions = async () => (await page.request.get(`${base}/api/assets/${key}/sessions`)).json();
		/** Until the server holds the photo's session with the tone map `on` or not, and opens no other. */
		const held = async (on) => {
			for (let i = 0; i < 120; i++) {
				const s = await sessions();
				if (!s.opening && s.held.length === 1 && s.held[0].toneMap === on) return s;
				await page.waitForTimeout(250);
			}
			return sessions();
		};
		const onSrc = (await place()).src;
		await toneMap.click();
		await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, onSrc, { timeout: 60000 });
		await settle();
		check(asked.at(-1).edit.cameraToneMap === false, 'the ProRAW tone map turned off, the render asks without it');
		const offHeld = await held(false);
		check(offHeld.held.length === 1 && offHeld.held[0].toneMap === false, `the server holds the photo's decode without it, and only that (${JSON.stringify(offHeld)})`);
		await page.mouse.click(cbox.x + 5, cbox.y + 5);
		const offSrc = (await place()).src;
		const m = asked.length;
		const flipped = Date.now();
		await page.keyboard.press('\\');
		await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, offSrc, { timeout: 60000 });
		const flipMs = Date.now() - flipped;
		const comparedAsked = asked.slice(m);
		check(comparedAsked.length > 0 && comparedAsked.every((a) => a.edit.cameraToneMap === false), `the compared version is asked from the edit's decode (cameraToneMap ${JSON.stringify(comparedAsked.map((a) => a.edit.cameraToneMap))})`);
		const afterFlip = await sessions();
		check(
			!afterFlip.opening && afterFlip.held.length === 1 && afterFlip.held[0].toneMap === false && afterFlip.decodes.sessions === offHeld.decodes.sessions && afterFlip.decodes.proxies === offHeld.decodes.proxies,
			`one session for both sides: nothing decoded or opened by the flip (${JSON.stringify(offHeld.decodes)} → ${JSON.stringify(afterFlip)})`
		);
		const FLIP = 1.5;
		check(flipMs / 1000 < FLIP, `the flip to before shows in ${(flipMs / 1000).toFixed(2)} s (target: under ${FLIP} s), ${afterFlip.held[0].megabytes} MB held on the GPU`);
		await page.keyboard.press('\\');
		await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') === s, offSrc, { timeout: 5000 });
		// The tone map on again, as the photo opened, and its decode the one held before what follows.
		await toneMap.click();
		await settle();
		await held(true);
		await page.keyboard.press('Control+s');
		await page.waitForTimeout(1500);
	} else console.log('--  not a ProRAW: before and after from one decode is not checked');

	// Exposure back to 0: what follows wants the photo's own light (peaking finds nothing in a blown-out picture).
	const exposureLabel = page.locator('#exposure-label').first();
	await exposureLabel.locator('xpath=following-sibling::button').click();
	await exposureLabel.locator('xpath=following-sibling::input').fill('0');
	await exposureLabel.locator('xpath=following-sibling::input').press('Enter');

	// ---------- a mask shown over the photo: the server paints it in (`SHOW_MASK`), as the view pass would
	const summary = page.locator('summary').filter({ hasText: /^Masks$/ }).last();
	await summary.evaluate((s) => {
		for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
	});
	await summary.scrollIntoViewIfNeeded();
	const shownSrc = (await place()).src;
	await page.getByTestId('mask.group.gradients').click();
	await page.getByRole('button', { name: 'Linear gradient', exact: true }).click();
	const show = page.getByRole('button', { name: 'Show', exact: true }).first();
	await show.waitFor({ timeout: 5000 });
	check((await show.getAttribute('aria-pressed')) === 'true', 'a new layer’s Show is there, and on');
	await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, shownSrc, { timeout: 30000 });
	await settle();
	const withMask = asked.at(-1);
	check((withMask.overlays & 8) === 8 && withMask.mask === 0, `the render asks for the layer’s mask over it (overlays ${withMask.overlays}, mask ${withMask.mask})`);
	const on = await pictureStats();
	await show.click();
	await settle();
	check(!(asked.at(-1).overlays & 8) && asked.at(-1).mask === undefined, 'Show off: the render asks for no mask');
	const off = await pictureStats();
	check(on.top.sat < off.top.sat * 0.7 || on.bottom.sat < off.bottom.sat * 0.7, `what the gradient leaves out goes grey (saturation ${JSON.stringify(on)} vs ${JSON.stringify(off)})`);
	check(Math.abs(on.top.sat - off.top.sat) < 0.02 || Math.abs(on.bottom.sat - off.bottom.sat) < 0.02, 'and what it covers keeps its colour');

	// ---------- the brush: a stroke drawn over the picture as it goes, then the server's render of the mask with it
	const edit = async () => (await (await page.request.get(`${base}/api/assets/${key}/edit`)).json()).edit;
	await page.getByTestId('mask.group.tools').click();
	await page.getByTestId('mask.add.brush').click();
	// Paint and Erase are switches (docs/UI.md, "Interaction rules"): a new brush layer has Paint lit already.
	const brushTool = (name) => page.getByRole('group', { name: 'Brush' }).first().getByRole('button', { name, exact: true });
	if ((await brushTool('Paint').getAttribute('aria-pressed')) !== 'true') await brushTool('Paint').click();
	await settle();
	const p0 = await place();
	const [y, x0, x1] = [p0.y + p0.h * 0.5, p0.x + p0.w * 0.3, p0.x + p0.w * 0.7];
	await page.mouse.move(x0, y);
	await page.mouse.down();
	await page.mouse.move((x0 + x1) / 2, y, { steps: 8 });
	check((await page.locator('svg[data-stroke] polyline').count()) === 1, 'while it is painted, the stroke is drawn over the picture');
	await page.mouse.move(x1, y, { steps: 8 });
	const strokeSrc = (await place()).src;
	await page.mouse.up();
	await page.waitForFunction((s) => document.querySelector('img[src^="blob:"]:not([data-tile])')?.getAttribute('src') !== s, strokeSrc, { timeout: 30000 });
	await settle();
	check(!(await page.locator('svg[data-stroke]').count()), 'and gives way to the server’s render once it has the stroke');
	await page.keyboard.press('Control+s');
	await page.waitForTimeout(1500);
	const layers = (await edit()).masks;
	const painted = layers.at(-1);
	const stroke = painted.strokes?.[0];
	check(painted.mask === 'brush' && painted.strokes?.length === 1 && !stroke.erase, `the stroke is saved as the layer’s (${stroke?.points.length} points)`);
	check(near(stroke.radius, 0.0274, 1e-4) && stroke.feather === 0.5 && stroke.flow === 1 && near(stroke.points[0][1], stroke.points.at(-1)[1], 0.01) && stroke.points.at(-1)[0] - stroke.points[0][0] > 0.3, `as a stroke across the photo, with the brush’s size, feather and flow (${JSON.stringify({ ...stroke, points: [stroke.points[0], stroke.points.at(-1)] })})`);
	const lastAsked = asked.at(-1);
	check(lastAsked.mask === layers.length - 1 && (lastAsked.overlays & 8) === 8 && lastAsked.edit.masks.at(-1).strokes?.length === 1, 'the render asks for the mask with the stroke, shown');
	/** Mean saturation of a band of the shown picture: rows `y0`…`y1`, columns `x0`…`x1`, as fractions. */
	const band = (y0, y1, x0 = 0.35, x1 = 0.65) =>
		picture.evaluate((img, [y0, y1, x0, x1]) => {
			const c = document.createElement('canvas');
			[c.width, c.height] = [200, 150];
			const g = c.getContext('2d');
			g.drawImage(img, 0, 0, 200, 150);
			const d = g.getImageData(Math.round(x0 * 200), Math.round(y0 * 150), Math.max(1, Math.round((x1 - x0) * 200)), Math.max(1, Math.round((y1 - y0) * 150))).data;
			let sat = 0;
			for (let i = 0; i < d.length; i += 4) sat += (Math.max(d[i], d[i + 1], d[i + 2]) - Math.min(d[i], d[i + 1], d[i + 2])) / 255;
			return sat / (d.length / 4);
		}, [y0, y1, x0, x1]);
	const along = await band(0.49, 0.51);
	const away = await band(0.15, 0.25);
	check(along > 0.02 && away < along * 0.2, `the mask shown has the stroke and nothing else (saturation ${along.toFixed(3)} along it, ${away.toFixed(3)} away)`);
	// Erasing the right part of it.
	await brushTool('Erase').click();
	check((await brushTool('Paint').getAttribute('aria-pressed')) === 'false', 'Erase lit puts Paint out');
	await page.mouse.move(p0.x + p0.w * 0.55, y);
	await page.mouse.down();
	await page.mouse.move(p0.x + p0.w * 0.75, y, { steps: 10 });
	await page.mouse.up();
	await settle();
	check(asked.at(-1).edit.masks.at(-1).strokes?.[1]?.erase === true, 'an erasing stroke is saved as one');
	const kept = await band(0.49, 0.51, 0.35, 0.45);
	const erased = await band(0.49, 0.51, 0.62, 0.68);
	check(kept > 0.02 && erased < kept * 0.2, `and takes the stroke away where it went (${kept.toFixed(3)} kept, ${erased.toFixed(3)} erased)`);
	await brushTool('Erase').click();
	check((await brushTool('Erase').getAttribute('aria-pressed')) === 'false', 'Erase tapped again puts the brush down');
	await page.getByRole('button', { name: /^Remove Brush/ }).first().click();
	await settle();

	// ---------- retouch: a heal added where the photo is tapped, its source chosen by the server, moved, removed
	await section('Retouch');
	await page.getByRole('button', { name: 'Heal', exact: true }).click();
	const pr = await place();
	await page.mouse.click(pr.x + pr.w * 0.45, pr.y + pr.h * 0.4);
	const spotHandle = page.getByRole('button', { name: 'Spot 1', exact: true });
	await spotHandle.waitFor({ timeout: 30000 });
	await settle();
	const healed = asked.at(-1).edit.spots;
	check(healed?.length === 1 && healed[0].kind === 'heal' && Math.hypot(healed[0].from[0] - healed[0].at[0], healed[0].from[1] - healed[0].at[1]) > 0.02, `a tap heals there, from a source the server chose (${JSON.stringify(healed?.[0])})`);
	check(await page.getByRole('button', { name: 'Spot 1’s source' }).or(page.getByRole('button', { name: "Spot 1's source" })).count() === 1, 'and its centre and source are marked on the photo');
	const hb = await spotHandle.boundingBox();
	await page.mouse.move(hb.x + hb.width / 2, hb.y + hb.height / 2);
	await page.mouse.down();
	await page.mouse.move(hb.x + hb.width / 2 + 60, hb.y + hb.height / 2 + 30, { steps: 6 });
	await page.mouse.up();
	await settle();
	const moved = asked.at(-1).edit.spots?.[0];
	check(moved && moved.at[0] > healed[0].at[0] + 0.02 && near(moved.from[0], healed[0].from[0], 1e-9), `dragging its centre moves it, the source staying (${moved?.at.map((v) => v.toFixed(3)).join(', ')})`);
	await page.getByRole('button', { name: 'Remove Heal 1' }).click();
	await settle();
	await page.keyboard.press('Control+s');
	await page.waitForTimeout(1500);
	check(!(await edit()).spots?.length && !(await spotHandle.count()), 'and removing it takes it off the photo');
	await page.getByRole('button', { name: 'Heal', exact: true }).click();

	// ---------- focus peaking on the subject alone, and the eyes (module `masks`, when the server has the models)
	const caps = await (await page.request.get(`${base}/api/capabilities`)).json();
	if (caps.maskNames?.includes('subject') && caps.models !== false) {
		// A face where the photo has none (a synthetic one, as a family photo is not for a test): the manifest the
		// editor reads says so; the subject mask itself is the server's.
		const face = { score: 0.9, bounds: [0.4, 0.3, 0.2, 0.3], landmarks: [[0.45, 0.42], [0.55, 0.42], [0.5, 0.5], [0.46, 0.56], [0.54, 0.56]] };
		await page.route((u) => u.pathname.endsWith('/masks'), async (route) => {
			const real = await (await route.fetch()).json().catch(() => ({}));
			await route.fulfill({ json: { ...real, available: true, names: [...new Set([...(real.names ?? []), 'subject'])], faces: [face] } });
		});
		await page.getByTestId('mask.group.people').click();
		await page.getByTestId('mask.add.subject').click();
		await page.getByRole('option', { name: /Subject/ }).first().waitFor({ timeout: 120000 });
		await page.getByRole('button', { name: 'Focus peaking', exact: true }).first().click();
		const eyes = page.locator('[role=img][aria-label*="eye of face 1"]');
		await eyes.nth(1).waitFor({ timeout: 60000 });
		const at = await place();
		const marks = await eyes.evaluateAll((els) => els.map((e) => ({ x: e.getBoundingClientRect().x + e.getBoundingClientRect().width / 2, y: e.getBoundingClientRect().y + e.getBoundingClientRect().height / 2, label: e.getAttribute('aria-label') })));
		const off = marks.map((m) => Math.min(...face.landmarks.slice(0, 2).map(([u, v]) => Math.hypot(m.x - (at.x + u * at.w), m.y - (at.y + v * at.h)))));
		check(marks.length === 2 && off.every((d) => d < at.w * 0.03), `both eyes are marked where the face has them (${marks.map((m) => m.label).join('; ')})`);
		await settle();
		check((asked.at(-1).overlays & 36) === 4, `peaking asks the server to paint it (overlays ${asked.at(-1).overlays})`);
		const peakOnly = await peakCount();
		const subjectChip = page.getByRole('button', { name: 'Subject', exact: true }).and(page.locator('[aria-pressed]'));
		await subjectChip.first().click();
		await settle();
		check((asked.at(-1).overlays & 36) === 36, `Subject asks the server to peak on the subject alone (overlays ${asked.at(-1).overlays})`);
		const peakSubject = await peakCount();
		check(peakOnly > 0 && peakSubject <= peakOnly, `and it peaks on no more than peaking everywhere (${peakSubject} against ${peakOnly} marked pixels)`);
		await subjectChip.first().click();
		await page.getByRole('button', { name: 'Focus peaking', exact: true }).first().click();
		await page.unroute((u) => u.pathname.endsWith('/masks'));
		await page.getByRole('button', { name: /^Remove Subject/ }).first().click();
		await settle();
	} else console.log('--  no model masks on this server: peaking on the subject and the eyes are not checked');

	// ---------- the soft proof: the server applies the proof's table after develop, as WebGPU's develop does
	if (icc && caps.modules?.includes('proof')) {
		await settle();
		const plain = await pictureStats();
		const plainSrc = (await place()).src;
		await page.getByRole('button', { name: 'Soft proof', exact: true }).first().click();
		await page.locator('input[type=file][accept=".icc,.icm"]').first().setInputFiles({ name: basename(icc), mimeType: 'application/vnd.iccprofile', buffer: readFileSync(icc) });
		await page.getByRole('radio', { name: 'Perceptual' }).waitFor({ timeout: 20000 });
		await settle();
		const proof = asked.at(-1).proof;
		check(proof?.id?.length === 16 && proof.warn === true, `proof on: the render asks for it (${JSON.stringify(proof)})`);
		const warned = await pictureStats();
		await page.getByRole('button', { name: 'Gamut warning' }).click();
		await settle();
		check(asked.at(-1).proof?.warn === false, 'the warning off: asked without it');
		const proofed = await pictureStats();
		const chroma = (p) => p.top.sat + p.bottom.sat;
		check(chroma(proofed) < chroma(plain), `the proofed picture is duller (${JSON.stringify(plain)} → ${JSON.stringify(proofed)})`);
		check(JSON.stringify(warned) !== JSON.stringify(proofed), `and the warning showed on it (${JSON.stringify(warned)})`);
		await page.getByRole('button', { name: 'Soft proof', exact: true }).first().click();
		await settle();
		const back = await place();
		check(back.src === plainSrc, 'proof off: the picture as it was, from the render kept');
		const id = (await (await page.request.get(`${base}/api/proofs`)).json()).find((p) => p.name === basename(icc).replace(/\.ic[cm]$/, ''))?.id;
		if (id) await page.request.delete(`${base}/api/proofs/${id}`);
	} else console.log('--  no printer profile given, or no module proof: the soft proof is not checked');

	// ---------- a zoom to a size not asked for before, the photo open a while: its proxy is made from the photo's
	// session on the server rather than decoded from the file again (3–9 s on the GPU before).
	await page.keyboard.press('0');
	await settle();
	await page.mouse.move(cx, cy);
	const zoomedAt = Date.now();
	const deep = page.waitForResponse((r) => r.url().endsWith('/preview') && JSON.parse(r.request().postData() ?? '{}').longEdge === 4096, { timeout: 60000 });
	await page.mouse.wheel(0, -2000);
	await deep;
	await page.waitForFunction(() => { const t = document.querySelector('img[data-tile]'); return t?.complete && t.naturalWidth > 0; }, null, { timeout: 30000 });
	const firstZoom = (Date.now() - zoomedAt) / 1000;
	const TARGET = 3.5;
	check(firstZoom < TARGET, `the sharper part at a new size (4,096 px) shows ${firstZoom.toFixed(1)} s after the zoom (target: under ${TARGET} s)`);

	check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
	console.log(`${steps.length} checks passed in ${name}`);
} finally {
	await browser.close();
}
