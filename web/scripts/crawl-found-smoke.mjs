// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// What the crawler's monkey found (web/scripts/crawl.mjs), each kept fixed, on a phone:
// - a photo opened in the editor and left at once by its back link, again and again at different moments of its
//   loading, then the Photos page used: nothing may throw (the editor's next frame, already asked for, drew into a
//   canvas that was gone: "Cannot read properties of null (reading 'width')");
// - a folder with a long name (a video still's folder is named by its clip's 40-character key) listed at 390 px: the
//   page doesn't scroll sideways;
// - the error pages: an address that is no page, a timeline and a clip not there each say so in a sentence (not the
//   bare "Not Found" they said) and offer a way on.
//
//   node web/scripts/crawl-found-smoke.mjs <base-url> <photo path> <root name> <folder with a long-named folder in it>
//
// Run inside the dev container with --network host, against `./dev/serve`.
import { chromium } from 'playwright';

const [base, photo, rootName, dir] = process.argv.slice(2);
if (!dir) throw new Error('usage: crawl-found-smoke.mjs <base-url> <photo path> <root name> <folder>');
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	console.log(`ok  ${what}`);
};
const GPU = ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ headless: true, args: GPU });
try {
	const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 });
	const page = await ctx.newPage();
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));

	// ---------- the editor left before it settled
	const opened = (await fetch(`${base}/open?path=${encodeURIComponent(photo)}`, { redirect: 'manual' })).headers.get('location');
	check(opened?.includes('/edit/'), `${photo} opens`);
	const left = [0, 150, 400, 800, 1500, 2500, 0, 300];
	for (const wait of left) {
		await page.goto(new URL(opened, base).href, { waitUntil: 'load' });
		await page.waitForTimeout(wait);
		await page.getByRole('link', { name: 'Back to the photos' }).tap({ timeout: 10000 });
		await page.getByRole('button', { name: 'Select' }).tap({ timeout: 10000 }).catch(() => {});
		await page.waitForTimeout(1200);
	}
	check(errors.length === 0, `the editor left ${left.length} times before it settled, nothing thrown${errors.length ? `: ${[...new Set(errors)].join('; ')}` : ''}`);

	// ---------- a long folder name at 390 px
	const roots = await (await fetch(`${base}/api/folders`)).json();
	const root = roots.find((r) => r.name === rootName);
	const list = await (await fetch(`${base}/api/folders/${root.index}/list?dir=${encodeURIComponent(dir)}`)).json();
	const long = list.folders.find((f) => f.length >= 40);
	check(!!long, `${dir} holds a folder with a long name`);
	const caps = await (await fetch(`${base}/api/capabilities`)).json();
	await page.goto(`${base}${caps.modules?.includes('video') ? '/photos' : '/'}`, { waitUntil: 'networkidle' });
	if (roots.filter((r) => r.name !== 'Video stills').length > 1) await page.getByRole('button', { name: rootName, exact: true }).tap();
	for (const part of dir.split('/')) await page.getByRole('button', { name: `📁 ${part}` }).tap();
	await page.getByRole('button', { name: `📁 ${long}` }).waitFor({ timeout: 10000 });
	const wide = await page.evaluate(() => document.documentElement.scrollWidth);
	check(wide <= 390, `listed at 390 px, its name cut short: the page is ${wide} px wide`);

	// ---------- the error pages
	const said = async (path) => {
		await page.goto(`${base}${path}`, { waitUntil: 'load' });
		await page.waitForFunction(() => document.body.innerText.trim().length > 0 && !/Opening/.test(document.body.innerText), null, { timeout: 15000 }).catch(() => {});
		await page.waitForTimeout(800);
		return page.evaluate(() => ({ text: document.body.innerText.trim().replace(/\s+/g, ' '), links: document.querySelectorAll('main a[href], a[href]').length }));
	};
	for (const path of ['/no-such-page', ...(caps.modules?.includes('video-editor') ? ['/videos/timelines/no-such-timeline'] : []), ...(caps.modules?.includes('video') ? [`/videos/${'0'.repeat(40)}`] : [])]) {
		const { text, links } = await said(path);
		check(/\w+ \w+ \w+ \w+/.test(text.replace(/Not Found|← \w+/g, '')) && links > 0, `${path} says what happened in a sentence and offers a way on (“${text.slice(0, 80)}”)`);
	}
	check(errors.length === 0, 'no page errors');
} finally {
	await browser.close();
}
