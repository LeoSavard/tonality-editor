// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
import { chromium } from 'playwright';
const [base, key, out] = process.argv.slice(2);
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const page = await (await browser.newContext({ viewport: { width: 393, height: 852 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true })).newPage();
page.on('pageerror', (e) => console.log(`pageerror: ${e.message}`));
await page.goto(`${base}/edit/${key}`, { waitUntil: 'networkidle' });
// On a phone, Sharpening and noise is a tab of the Detail group in the tool strip (`$lib/editor/catalog.ts`).
await page.locator('nav[aria-label="Tools"]').getByRole('button', { name: 'Detail', exact: true }).click();
await page.getByRole('tab', { name: 'Sharpening', exact: true }).click();
await page.getByAltText('Detail at 100 %').waitFor({ timeout: 60_000 });
await page.waitForTimeout(800);
await page.screenshot({ path: out });
console.log('detail section rendered');
await browser.close();
process.exit(0);
