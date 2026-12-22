// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The model masks wait for the person (the owner, 2026-12-01): opens a photo on a phone-sized page, opens Masks and
// adds a gradient, and fails if the editor asked for the photo's masks; then presses Subject, offered from the start,
// and fails unless the masks arrive with the models credited and the Subject layer is added by itself. Then "Refine edges", the second step (the owner, 2026-12-04): offered
// exactly when the set says the subject can be refined, and when pressed, the subject is ViTMatte's and asked for
// under its new address. Saves the panel before, after and refined. Test photos only.
// Masks → Add in groups too (docs/PEER.md P-32): which groups, their order, one open at a time, closed by a second tap or
// by the layer added, the layers above and the credits below.
// Usage: node scripts/masks-on-request.mjs <base url> <photo path, absolute or folder-relative> <out dir>
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';
const [base, path, out] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist']
});
const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, hasTouch: true, isMobile: true });
await ctx.addInitScript(() => localStorage.setItem('tonality.sheetVh', '60'));
const page = await ctx.newPage();
page.on('pageerror', (e) => console.log(`[pageerror] ${e.message}`));
const masks = [];
page.on('request', (r) => {
	if (/\/api\/assets\/[^/]+\/masks/.test(new URL(r.url()).pathname)) masks.push(new URL(r.url()).pathname);
});
// An absolute path opens by path (the release check's servers allow it); otherwise it is the first folder's.
let key;
if (path.startsWith('/')) {
	await page.goto(`${base}/open?path=${encodeURIComponent(path)}`, { waitUntil: 'load' });
	key = page.url().split('/edit/')[1];
} else {
	const r = await page.request.post(`${base}/api/folders/0/open`, { data: { path } });
	if (!r.ok()) throw new Error(`open ${path}: ${r.status()} ${await r.text()}`);
	key = (await r.json()).key;
	await page.goto(`${base}/edit/${key}`, { waitUntil: 'load' });
}
await page.waitForFunction(() => document.documentElement.dataset.picture === 'shown', null, { timeout: 120_000 });
const tap = async (name, exact = false) => page.getByRole('button', { name, exact }).first().tap();
await tap('Masks', true);
await page.waitForTimeout(1000);
let failed = false;
const fail = (what) => {
	console.log(`FAIL: ${what}`);
	failed = true;
};
// Add, in groups (the owner, 2026-12-21: docs/PEER.md P-32): Tools, Gradients, People and Features, the models' groups
// offered from the start where the server names its masks; one open at a time, opened and closed by a tap.
const group = (id) => page.getByTestId(`mask.group.${id}`);
const shownGroups = await page.locator('[data-testid^="mask.group."]').evaluateAll((els) => els.map((e) => e.dataset.testid.slice('mask.group.'.length)));
if (shownGroups.slice(0, 3).join() !== 'tools,gradients,people') fail(`Add's groups are ${shownGroups.join(', ')}`);
else console.log(`ok: Add's groups: ${shownGroups.join(', ')}`);
if (await page.getByRole('button', { name: 'Linear gradient', exact: true }).count()) fail('a group is open before one is tapped');
await group('gradients').tap();
const gradients = await page.getByRole('group', { name: 'Add from Gradients' }).getByRole('button').allInnerTexts();
if (gradients.map((t) => t.trim()).join() !== 'Linear gradient,Radial gradient') fail(`Gradients holds ${gradients.join(', ')}`);
await group('tools').tap();
const tools = await page.getByRole('group', { name: 'Add from Tools' }).getByRole('button').allInnerTexts();
if (tools.map((t) => t.trim()).join() !== 'Brush,Colour range' || (await page.getByRole('button', { name: 'Linear gradient', exact: true }).count())) fail(`opening Tools didn't close Gradients (${tools.join(', ')})`);
await group('tools').tap();
if (await page.locator('[id^="mask-add-"]').count()) fail('a second tap left the group open');
await group('people').tap();
const people = (await page.getByRole('group', { name: 'Add from People' }).getByRole('button').allInnerTexts()).map((t) => t.trim().split(' ·')[0]);
const order = ['Subject', 'Skin', 'Face skin', 'Body skin', 'Hair', 'Clothes'];
if (!people.length || people.some((p, i) => i > 0 && order.indexOf(p) >= 0 && order.indexOf(p) < order.indexOf(people[i - 1]))) fail(`People holds ${people.join(', ')}`);
else console.log(`ok: People holds ${people.join(', ')}`);
await group('people').tap();
if (!failed) console.log('ok: a group opens with a tap and closes with a second, one at a time');
await group('gradients').tap();
await tap('Linear gradient', true);
await page.waitForTimeout(4000);
if (await page.locator('[id^="mask-add-"]').count()) fail('adding a layer left its group open');
const layersY = (await page.getByRole('listbox', { name: 'Mask layers' }).boundingBox())?.y ?? Infinity;
const addY = (await group('gradients').boundingBox())?.y ?? -Infinity;
if (!(layersY < addY)) fail(`the layers aren't above Add (${layersY} against ${addY})`);
else console.log('ok: the layer added closes its group, the layers above Add');
await page.screenshot({ path: `${out}/1-before.png` });
if (masks.length) {
	console.log(`FAIL: the editor asked for the masks unasked: ${masks.join(', ')}`);
	failed = true;
} else console.log('ok: no masks asked for on opening Masks and adding a gradient');
const answer = page.waitForResponse((resp) => new URL(resp.url()).pathname === `/api/assets/${key}/masks`, { timeout: 300_000 });
await group('people').tap();
await tap('Subject', true);
const set = await (await answer).json();
await page.waitForTimeout(1500);
if (set.names.includes('subject')) {
	const added = await page.getByRole('option', { name: 'Subject', exact: true }).count();
	if (!added) {
		console.log('FAIL: the Subject layer was not added when the masks arrived');
		failed = true;
	} else console.log('ok: Subject, chosen before the masks were made, was added when they arrived');
}
await page.screenshot({ path: `${out}/2-after.png` });
console.log(`masks offered: ${set.names.join(', ')}; credited: ${JSON.stringify(set.madeBy ?? {})}`);
if (!set.madeBy || !set.madeBy.subject) {
	console.log('FAIL: no credits for the masks');
	failed = true;
}
const credit = await page.getByText(/BiRefNet/).count();
console.log(credit ? 'ok: the panel credits the models' : 'FAIL: no credit on the panel');
if (credit && ((await page.getByText(/BiRefNet/).first().boundingBox())?.y ?? 0) < ((await group('people').boundingBox())?.y ?? Infinity)) fail("the models' credits aren't below Add");
const offered = (await page.getByRole('button', { name: 'Refine edges', exact: true }).count()) > 0;
if (offered !== !!set.refinable) {
	console.log(`FAIL: Refine edges ${offered ? 'offered' : 'not offered'} where the set says refinable=${!!set.refinable}`);
	failed = true;
} else if (!offered) console.log(`ok: no Refine edges (the subject by ${set.madeBy?.subject}; refinable=${!!set.refinable})`);
else {
	const refined = page.waitForResponse((resp) => new URL(resp.url()).pathname === `/api/assets/${key}/masks/refine`, { timeout: 300_000 });
	await tap('Refine edges', true);
	const after = await (await refined).json();
	await page.waitForTimeout(1500);
	await page.screenshot({ path: `${out}/3-refined.png` });
	if (!after.refined || !/ViTMatte/.test(after.madeBy?.subject ?? '')) {
		console.log(`FAIL: not refined: ${JSON.stringify({ refined: after.refined, subject: after.madeBy?.subject })}`);
		failed = true;
	} else console.log(`ok: refined, the subject by ${after.madeBy.subject}`);
	if (await page.getByRole('button', { name: 'Refine edges', exact: true }).count()) {
		console.log('FAIL: Refine edges still offered once refined');
		failed = true;
	}
}
await browser.close();
process.exit(failed || !credit ? 1 : 0);
