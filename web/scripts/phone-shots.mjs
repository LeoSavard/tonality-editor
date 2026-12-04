// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// The editor as a phone shows it, for checking the style guide by eye (docs/STYLE.md): opens one photo at 390 × 844
// (or the size given) with touch emulated, and saves the light tools, the loupe on the photo, the photo alone and the
// tone pad. Test photos only: the screenshots are for sharing.
// Usage: node scripts/phone-shots.mjs <base url> <folder-relative photo path> <out dir> [width] [height]
import { chromium } from 'playwright';
import { mkdirSync } from 'node:fs';

const [base, path, out, width = '390', height = '844'] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist']
});
const ctx = await browser.newContext({ viewport: { width: Number(width), height: Number(height) }, deviceScaleFactor: 3, hasTouch: true, isMobile: true });
// SHEET=50 opens with the tool sheet at that height, as a phone that remembered one does.
if (process.env.SHEET) await ctx.addInitScript((v) => localStorage.setItem('tonality.sheetVh', v), process.env.SHEET);
const page = await ctx.newPage();
page.on('pageerror', (e) => console.log(`[pageerror] ${e.message}`));
const r = await page.request.post(`${base}/api/folders/0/open`, { data: { path } });
if (!r.ok()) throw new Error(`open ${path}: ${r.status()} ${await r.text()}`);
const { key } = await r.json();
await page.goto(`${base}/edit/${key}`, { waitUntil: 'load' });
await page.waitForFunction(() => document.documentElement.dataset.picture === 'shown', null, { timeout: 120_000 });
await page.waitForTimeout(1500);
const tap = async (name, exact = false) => page.getByRole('button', { name, exact }).first().tap();
const shot = async (name) => {
	await page.waitForTimeout(1200);
	await page.screenshot({ path: `${out}/${name}.png` });
	console.log(`${out}/${name}.png`);
};
await tap('Light');
await shot('1-light');
await tap('Loupe', true);
await page.waitForTimeout(4000);
await shot('2-loupe');
await tap('Loupe', true);
await tap('The photo alone');
await shot('3-photo-alone');
await tap('Show the tools');
await tap('Render');
await shot('4-rendering');
await browser.close();
