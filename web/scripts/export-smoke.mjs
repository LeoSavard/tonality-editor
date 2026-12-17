// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Export sheet smoke test: change exposure, export at 1024 px, wait for the result; on a phone the file waits for
// "Save to this device" (the share sheet needs a tap). Then on a desktop: Export, Export, and the file downloads by
// itself once made, the size chosen on the phone kept for the next export.
// Usage: node scripts/export-smoke.mjs <base> <assetKey> <outDir>
import { chromium } from 'playwright';

const [base, key, outDir] = process.argv.slice(2);
const browser = await chromium.launch({
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist']
});
const page = await (await browser.newContext({ viewport: { width: 393, height: 852 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true })).newPage();
page.on('pageerror', (e) => console.log(`pageerror: ${e.message}`));
await page.goto(`${base}/edit/${key}`, { waitUntil: 'networkidle' });
const slider = page.locator('#exposure:visible');
await slider.waitFor({ timeout: 60_000 });
await slider.focus();
for (let i = 0; i < 5; i++) await page.keyboard.press('Shift+ArrowLeft');
console.log(`exposure now ${await slider.getAttribute('aria-valuetext')}`);
await page.getByRole('button', { name: 'Export', exact: true }).click();
await page.getByRole('button', { name: '1024 px' }).click();
await page.getByRole('dialog').getByRole('button', { name: 'Export', exact: true }).click();
await page.waitForTimeout(1500);
await page.screenshot({ path: `${outDir}/export-running.png` });
await page.getByText(/Exported|Already exported/).waitFor({ timeout: 120_000 });
console.log(`result: ${(await page.getByRole('dialog').innerText()).replace(/\s+/g, ' ')}`);
await page.screenshot({ path: `${outDir}/export-done.png` });
if (!(await page.getByRole('button', { name: 'Save to this device' }).isVisible())) throw new Error('failed: on a phone, Save to this device waits for a tap');
const kept = JSON.parse((await page.evaluate(() => localStorage.getItem('tonality.export'))) ?? '{}');

// A desktop: two clicks, and the file downloads when it is made.
const desk = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true })).newPage();
desk.on('pageerror', (e) => console.log(`pageerror: ${e.message}`));
await desk.addInitScript((k) => localStorage.setItem('tonality.export', k), JSON.stringify(kept));
await desk.goto(`${base}/edit/${key}`, { waitUntil: 'networkidle' });
await desk.getByRole('button', { name: 'Export', exact: true }).first().click();
const sized = await desk.getByRole('button', { name: '1024 px' }).getAttribute('aria-pressed');
const download = desk.waitForEvent('download', { timeout: 120_000 });
await desk.getByRole('dialog').getByRole('button', { name: 'Export', exact: true }).click();
const file = await download;
console.log(`desktop: downloaded ${file.suggestedFilename()} with no third click; 1024 px kept: ${sized}`);
if (sized !== 'true') throw new Error('failed: the size chosen is kept for the next export');
await browser.close();
process.exit(0);
