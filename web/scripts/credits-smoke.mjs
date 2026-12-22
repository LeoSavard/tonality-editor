// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The credits ($lib/credits): a fresh browser on a phone sees them before the page it opened, with LibRaw, wgpu and
// Svelte and their licences, and a search; Continue shows the page it asked for; a reload doesn't show them again;
// Settings leads to them; a list changed by an update shows them again at Home but not over a deep link;
// `?credits=skip` and automation skip them; the api serves the list and the notices without a session. With
// `--signin <key>` (the `signin` profile), signed out they wait for the sign-in, then show on the page it leads back
// to. Screenshots of the page, on a phone and a desktop, go to <out>.
//
//   node web/scripts/credits-smoke.mjs <base-url> <out> [--signin <key>]
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';

const [base, out, ...rest] = process.argv.slice(2);
if (!base || !out) throw new Error('usage: credits-smoke.mjs <base-url> <out> [--signin <key>]');
const signinKey = rest.includes('--signin') ? rest[rest.indexOf('--signin') + 1] : null;
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const phone = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true };

/** A browser that has never run Tonalité; the credits show under automation only because it asks. */
async function fresh(options = phone, show = true) {
	const ctx = await browser.newContext(options);
	if (show) await ctx.addInitScript(() => localStorage.setItem('tonality.credits.automated', '1'));
	const page = await ctx.newPage();
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	return { ctx, page };
}
const credits = (page) => page.getByTestId('credits');
const continueButton = (page) => page.getByTestId('credits.continue');
/** Whether the credits are on the page after it has had `ms` to show them. */
async function shown(page, ms = 1500) {
	await page.waitForTimeout(ms);
	return credits(page).isVisible();
}

try {
	if (signinKey) {
		const { ctx, page } = await fresh();
		await page.goto(`${base}/settings`, { waitUntil: 'load' });
		check(!(await shown(page)), 'signed out, the credits wait: sign-in comes first');
		await page.goto(`${base}/signin?next=${encodeURIComponent('/settings')}`, { waitUntil: 'load' });
		check(!(await shown(page, 500)), 'never over the sign-in page');
		await page.locator('#api-key').fill(signinKey);
		await page.getByRole('button', { name: 'Sign in' }).click();
		await credits(page).waitFor({ timeout: 30000 });
		check(new URL(page.url()).pathname === '/settings', 'signed in, they show on the page the sign-in leads back to');
		await continueButton(page).click();
		await page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(true, 'and Continue goes on to it');
		const api = await page.request.get(`${base}/api/credits`, { headers: { cookie: '' } });
		check(api.ok(), 'the list answers without a session');
		await ctx.close();
	} else {
		// A first start on a phone, at a deep link: the credits, then the page.
		const { ctx, page } = await fresh();
		await page.goto(`${base}/settings`, { waitUntil: 'load' });
		await credits(page).waitFor({ timeout: 30000 });
		check(new URL(page.url()).pathname === '/settings', 'a fresh browser sees the credits, at the address it opened');
		check(await continueButton(page).isVisible(), 'with a Continue button in view');
		check((await page.getByTestId('credits.app').innerText()).includes('LeoSavard'), 'Tonalité is credited first, to LeoSavard');
		const project = async (id) => {
			const card = page.locator(`[data-testid="credits.project"][data-id="${id}"]`);
			return { text: await card.innerText(), licence: await card.getByTestId('credits.licence').innerText() };
		};
		const libraw = await project('libraw');
		check(libraw.text.includes('LibRaw') && libraw.licence === 'CDDL-1.0', `LibRaw, CDDL-1.0 (${libraw.licence})`);
		const wgpu = await project('wgpu');
		check(/wgpu/.test(wgpu.text) && wgpu.licence === 'MIT OR Apache-2.0', `wgpu and naga, MIT OR Apache-2.0 (${wgpu.licence})`);
		const svelte = await project('svelte');
		check(/Svelte/.test(svelte.text) && svelte.licence === 'MIT', `Svelte, MIT (${svelte.licence})`);
		const da3 = await project('depth-da3');
		check(da3.text.includes('Add-on: depth-da3'), 'an add-on is marked as one');
		const ffmpeg = await project('ffmpeg');
		check(ffmpeg.text.includes('Module: Video'), 'a module’s project is marked with its module');
		await page.screenshot({ path: `${out}/credits-phone.png` });
		await page.locator('[data-testid="credits.libraries"][data-kind="rust"] summary').click();
		const crate = page.locator('[data-testid="credits.library"][data-name="wgpu"]').first();
		check(/MIT OR Apache-2\.0/.test(await crate.innerText()), 'every library: the wgpu crate with its licence');
		await page.getByTestId('credits.search').fill('littlecms');
		await page.locator('[data-testid="credits.project"][data-id="lcms"]').waitFor();
		check((await page.locator('[data-testid="credits.project"]').count()) === 1, 'the search finds LittleCMS alone among the projects');
		await page.getByTestId('credits.search').fill('svelte');
		const npm = page.locator('[data-testid="credits.libraries"][data-kind="npm-app"] [data-testid="credits.library"][data-name="svelte"]');
		await npm.waitFor();
		check((await npm.innerText()).includes('MIT'), 'and the svelte package, MIT, in the web app’s');
		await continueButton(page).click();
		await page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(!(await credits(page).isVisible()), 'Continue goes on to the page asked for');
		await page.reload({ waitUntil: 'load' });
		await page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(!(await shown(page)), 'a reload doesn’t show them again');
		await page.getByTestId('settings.credits').click();
		await credits(page).waitFor({ timeout: 15000 });
		check(new URL(page.url()).pathname === '/credits' && !(await continueButton(page).isVisible()), 'Settings leads to them, as a page');

		// An update that changes the list: again at Home, never over a deep link.
		await page.evaluate(() => localStorage.setItem('tonality.credits.seen', 'an-older-list'));
		await page.goto(`${base}/settings`, { waitUntil: 'load' });
		await page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(!(await shown(page)), 'a changed list doesn’t hold up a deep link');
		await page.goto(`${base}/`, { waitUntil: 'load' });
		await credits(page).waitFor({ timeout: 15000 });
		check(true, 'but shows at Home');
		await continueButton(page).click();
		check(!(await shown(page, 500)) && new URL(page.url()).pathname === '/', 'and Continue goes on to Home');
		await ctx.close();

		const skip = await fresh();
		await skip.page.goto(`${base}/settings?credits=skip`, { waitUntil: 'load' });
		await skip.page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(!(await shown(skip.page)), '?credits=skip skips them');
		await skip.ctx.close();
		const automated = await fresh(phone, false);
		await automated.page.goto(`${base}/settings`, { waitUntil: 'load' });
		await automated.page.getByRole('heading', { name: 'Settings', level: 1 }).waitFor({ timeout: 15000 });
		check(!(await shown(automated.page)), 'automation, unless it asks, never sees them: the other smokes open pages directly');
		await automated.ctx.close();

		// The api: the list and the notices, as the page links them.
		const request = (await browser.newContext()).request;
		const answer = await request.get(`${base}/api/credits`);
		check(answer.ok() && answer.headers()['content-type'].startsWith('application/json'), 'GET /api/credits answers JSON');
		const json = await answer.json();
		check(json.rust.some((c) => c.name === 'wgpu') && json.npm.some((c) => c.name === 'svelte') && /^[0-9a-f]{16}$/.test(json.hash), 'with the crates, the npm packages and its hash');
		for (const [path, text] of [['/api/credits/notice', 'LibRaw'], ['/api/credits/third-party-notices', '## LibRaw'], ['/api/credits/licence', 'Apache License']]) {
			const r = await request.get(`${base}${path}`);
			check(r.ok() && (await r.text()).includes(text), `${path} serves its text`);
		}

		// The page on a desktop.
		const desk = await fresh({ viewport: { width: 1400, height: 1000 } }, false);
		await desk.page.goto(`${base}/credits`, { waitUntil: 'load' });
		await credits(desk.page).waitFor({ timeout: 15000 });
		await desk.page.screenshot({ path: `${out}/credits-desktop.png` });
		check(true, 'the page on a desktop');
		await desk.ctx.close();
	}
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
	console.log(`credits smoke: ${steps.length} checks passed`);
} catch (e) {
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
	console.error(e);
	process.exitCode = 1;
} finally {
	await browser.close();
}
