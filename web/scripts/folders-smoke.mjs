// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Browsing folders end to end (DESIGN.md §3, "Browsing folders"): on the photos page (Home, or /photos with module
// `video`), the lone library opening itself, folders walked down to a day, a photo opened by choosing it — and the
// editor opening it; then the folder's other photo by → and back by [, the edit saved on the way; the editor's Back
// returning to the folder, which a later visit opens again (docs/UX-REVIEW-2.md). The API refuses a path out of the
// root. Looking writes nothing: the folder holds the same files before and after listing it.
//
//   node web/scripts/folders-smoke.mjs <base-url> <root name> <folder path in it> <file name>
//
// The folder should hold another photo after the file, for previous and next. Run inside the dev container with
// --network host, against `./dev/serve`, on a root that is a test copy: opening ingests the photo, and the editor may
// save beside it.
import { readdirSync } from 'node:fs';
import { chromium } from 'playwright';

const [base, rootName, dir, file] = process.argv.slice(2);
if (!file) throw new Error('usage: folders-smoke.mjs <base-url> <root name> <folder> <file>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const named = (name) => new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`);
const keyOf = (url) => url.split('/edit/')[1]?.split('?')[0];

try {
	const page = await browser.newPage({ viewport: { width: 1400, height: 1000 } });
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	const roots = await (await page.request.get(`${base}/api/folders`)).json();
	const root = roots.find((r) => r.name === rootName);
	check(!!root, `the root "${rootName}" is browsable`);
	const list = await (await page.request.get(`${base}/api/folders/${root.index}/list?dir=${encodeURIComponent(dir)}`)).json();
	const mountDir = process.env.ROOT_MOUNT ? `${process.env.ROOT_MOUNT}/${dir}` : null;
	const before = mountDir ? readdirSync(mountDir).sort().join() : null;
	check(list.files.some((f) => f.name === file), `listing ${dir} shows ${file}`);
	const next = list.files[list.files.findIndex((f) => f.name === file) + 1]?.name;
	check(!!next, `${dir} holds another photo after ${file}, for previous and next`);
	check((await page.request.get(`${base}/api/folders/${root.index}/list?dir=..`)).status() === 404, 'a path out of the root is refused');
	check((await page.request.post(`${base}/api/folders/${root.index}/open`, { data: { path: '../../etc/passwd' } })).status() === 404, 'and cannot be opened');

	// With module `video`, Home is the Photos/Videos chooser and the photos are a page of their own.
	const caps = await (await page.request.get(`${base}/api/capabilities`)).json();
	const photos = caps.modules?.includes('video') ? '/photos' : '/';
	await page.goto(`${base}${photos}`, { waitUntil: 'networkidle' });
	const libraries = roots.filter((r) => r.name !== 'Video stills');
	if (libraries.length === 1) {
		const top = dir.split('/')[0];
		await page.getByRole('button', { name: `📁 ${top}` }).waitFor({ timeout: 10000 });
		check(true, `the lone library opens itself: ${top} is listed without choosing ${rootName}`);
	} else await page.getByRole('button', { name: rootName, exact: true }).click();
	for (const part of dir.split('/')) await page.getByRole('button', { name: `📁 ${part}` }).click();
	await page.getByRole('button', { name: named(file) }).waitFor({ timeout: 10000 });
	if (mountDir) check(readdirSync(mountDir).sort().join() === before, 'looking wrote nothing into the folder');
	await Promise.all([page.waitForURL(/\/edit\/[0-9a-f]{40}\?back=/, { timeout: 60000 }), page.getByRole('button', { name: named(file) }).click()]);
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	check(await page.getByText(file).first().isVisible(), `choosing ${file} opens it in the editor`);
	const back = page.getByRole('link', { name: 'Back to the folder' });
	check((await back.getAttribute('href')) === `${photos}#folders`, `its Back returns to the folder (${photos}#folders), not to Home`);

	// The folder's next photo, by the key; the previous by [ — each 1 action, and an edit saved on the way.
	const first = keyOf(page.url());
	if (list.files[0].name === file) check(!(await page.getByRole('button', { name: 'Previous photo' }).isEnabled()), 'the first photo has no previous');
	const ev = (await (await page.request.get(`${base}/api/assets/${first}/edit`)).json()).edit.exposure.ev;
	const want = ev === 0.25 ? 0.35 : 0.25;
	await page.locator('#exposure-label').locator('xpath=following-sibling::button').first().click();
	const input = page.locator('#exposure-label').locator('xpath=following-sibling::input').first();
	await input.fill(String(want));
	await input.press('Enter');
	// The keys are the editor's once nothing that takes typing has the focus.
	await page.evaluate(() => document.activeElement?.blur?.());
	await Promise.all([page.waitForURL((u) => keyOf(u.href) && keyOf(u.href) !== first, { timeout: 60000 }), page.keyboard.press('ArrowRight')]);
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	check(await page.getByText(next).first().isVisible(), `→ opens ${next}, the folder's next photo`);
	const saved = (await (await page.request.get(`${base}/api/assets/${first}/edit`)).json()).edit.exposure.ev;
	check(Math.abs(saved - want) < 1e-6, `${file}'s change was saved before leaving it (exposure ${saved})`);
	check(page.url().includes('?back='), 'the next photo keeps the way back');
	await Promise.all([page.waitForURL((u) => keyOf(u.href) === first, { timeout: 60000 }), page.keyboard.press('[')]);
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	check(await page.getByText(file).first().isVisible(), `[ opens ${file} again`);

	// Back to the folder, and a later visit opens it again.
	await Promise.all([page.waitForURL((u) => !u.pathname.startsWith('/edit/'), { timeout: 30000 }), page.getByRole('link', { name: 'Back to the folder' }).click()]);
	await page.getByRole('button', { name: named(next) }).waitFor({ timeout: 10000 });
	check(true, 'Back shows the folder the photo was chosen in');
	await page.goto(`${base}${photos}`, { waitUntil: 'networkidle' });
	await page.getByRole('button', { name: named(file) }).waitFor({ timeout: 10000 });
	check(true, 'a later visit opens the folder last looked in');
	// The photo is the same file as other cases' (one asset key): its edit goes back to the original for them.
	await page.request.post(`${base}/api/assets/${first}/history/checkout`, { data: { node: 'original' } });
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
