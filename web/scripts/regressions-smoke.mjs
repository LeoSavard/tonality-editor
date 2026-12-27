// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Regressions: bugs of the pages that were fixed once and had no check of their own (docs/REGRESSIONS.md names each,
// its commit and the step here that pins it). Each step makes the bug happen as it happened and checks it doesn't.
//
//   node web/scripts/regressions-smoke.mjs <base-url> <iPhone DNG> <photo> <editing folder> <out dir>
//
// Against `./dev/serve` with TONALITY_FEATURES=full and dev/release/config/video.toml (dev/release-check's `video`
// profile): films in `[video] folders`, an editing folder that takes imports (<editing folder>, its files listed
// under From this device). <iPhone DNG> is a photo whose camera line is long (an iPhone's: IMG_3058.dng).
import { chromium } from 'playwright';
import { copyFileSync, rmSync, mkdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { scanned } from './video-library.mjs';

const [base, iphone, photo, editing, out] = process.argv.slice(2);
if (!out) throw new Error('usage: regressions-smoke.mjs <base-url> <iPhone DNG> <photo> <editing folder> <out dir>');
mkdirSync(out, { recursive: true });
const failures = [];
const check = (ok, what) => {
	if (!ok) failures.push(what);
	console.log(`${ok ? 'ok  ' : 'FAIL'}  ${what}`);
};
const keyOf = async (path) => {
	const r = await fetch(`${base}/open?path=${encodeURIComponent(path)}`, { redirect: 'manual' });
	return (r.headers.get('location') ?? '').replace(/.*\/edit\//, '');
};
const json = { 'content-type': 'application/json' };
const browser = await chromium.launch({
	headless: true,
	args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist']
});
const pageAt = async (viewport, phone = false) => {
	const ctx = await browser.newContext(phone ? { viewport, deviceScaleFactor: 3, isMobile: true, hasTouch: true } : { viewport });
	const page = await ctx.newPage();
	const errors = [];
	page.on('pageerror', (e) => errors.push(e.message));
	return { page, errors };
};

try {
	// ---------- A1 (UX-REVIEW-2; 803cfb6): the desktop panel's header within the panel for an iPhone's long camera line.
	// editor-smoke checks the header on a Nikon photo, whose line always fitted; the bug needs an iPhone's.
	const iKey = await keyOf(iphone);
	for (const viewport of [
		{ width: 1440, height: 900 },
		{ width: 2560, height: 1440 }
	]) {
		const { page } = await pageAt(viewport);
		await page.goto(`${base}/edit/${iKey}`, { waitUntil: 'networkidle' });
		const aside = page.locator('aside[aria-label="Editing tools"]');
		await aside.waitFor({ timeout: 60_000 });
		await page.waitForTimeout(1500);
		const m = await aside.evaluate((a) => ({ header: a.querySelector('header').scrollWidth, panel: a.clientWidth, right: Math.max(...[...a.querySelectorAll('header button')].map((b) => b.getBoundingClientRect().right)), screen: window.innerWidth }));
		check(m.header <= m.panel + 1 && m.right <= m.screen, `A1: at ${viewport.width} px the panel's header (${m.header} px) fits the panel (${m.panel} px), its buttons on screen (right edge ${Math.round(m.right)} of ${m.screen})`);
		await page.context().close();
	}

	// ---------- A5 (0244db1): on a phone, the press-and-hold hint clear of the histogram. It shows after the first
	// change on a device; the histogram needs WebGPU.
	{
		const { page } = await pageAt({ width: 393, height: 852 }, true);
		await page.goto(`${base}/edit/${await keyOf(photo)}`, { waitUntil: 'networkidle' });
		const slider = page.locator('#exposure:visible');
		await slider.waitFor({ timeout: 60_000 });
		await slider.focus();
		await page.keyboard.press('ArrowRight');
		const hint = page.getByText('Press and hold the photo to see it as shot');
		await hint.waitFor({ timeout: 10_000 });
		const histogram = page.getByRole('button', { name: /Show shadow clipping/ }).first().locator('..');
		if (await histogram.isVisible().catch(() => false)) {
			const [h, g] = [await hint.boundingBox(), await histogram.boundingBox()];
			const overlap = h && g && h.x < g.x + g.width && g.x < h.x + h.width && h.y < g.y + g.height && g.y < h.y + h.height;
			check(!overlap, `A5: the hint (${Math.round(h.x)},${Math.round(h.y)} ${Math.round(h.width)}×${Math.round(h.height)}) is clear of the histogram (${Math.round(g.x)},${Math.round(g.y)} ${Math.round(g.width)}×${Math.round(g.height)})`);
		} else console.log('skip  A5: no histogram on this browser (no WebGPU)');
		await page.screenshot({ path: join(out, 'a5-hint.png') });
		await slider.focus();
		await page.keyboard.press('ArrowLeft');
		await page.context().close();
	}

	// ---------- A2 (f017555): Settings no wider than a phone (an add-on's long licence wrapped).
	{
		const { page } = await pageAt({ width: 390, height: 844 }, true);
		await page.goto(`${base}/settings`, { waitUntil: 'networkidle' });
		await page.waitForTimeout(1500);
		// The phone's width, not innerWidth: a page wider than a phone is zoomed out, and innerWidth grows with it.
		const m = { wide: await page.evaluate(() => document.documentElement.scrollWidth), screen: 390 };
		check(m.wide <= m.screen + 1, `A2: Settings lays out ${m.wide} px wide on a ${m.screen} px phone`);
		await page.context().close();
	}

	// ---------- 338e391: the Videos page's rows of tag chips scroll sideways only, on a phone.
	{
		await scanned(base, 2);
		const { page } = await pageAt({ width: 390, height: 844 }, true);
		await page.goto(`${base}/videos`, { waitUntil: 'networkidle' });
		const all = page.getByRole('tab', { name: 'All clips' }).or(page.getByRole('button', { name: 'All clips', exact: true })).first();
		await all.click({ timeout: 30_000 });
		await page.locator('div.overflow-x-auto button').first().waitFor({ timeout: 30_000 }).catch(() => {});
		await page.waitForTimeout(500);
		const rows = await page.evaluate(() =>
			[...document.querySelectorAll('div.overflow-x-auto')].filter((d) => d.querySelector('button')).map((d) => ({ tall: d.scrollHeight - d.clientHeight, overflowY: getComputedStyle(d).overflowY }))
		);
		if (rows.length) check(rows.every((r) => r.tall <= 1 || r.overflowY === 'hidden'), `338e391: ${rows.length} rows of tag chips scroll sideways only`);
		else console.log('skip  338e391: no row of tag chips (fewer than two kinds of film)');
		await page.context().close();
	}

	// ---------- 6cada5a: the editing folder holding one photo under two names keeps From this device whole.
	{
		const a = join(editing, `regress-twice-a-${basename(photo)}`), b = join(editing, `regress-twice-b-${basename(photo)}`);
		mkdirSync(editing, { recursive: true });
		copyFileSync(photo, a);
		copyFileSync(photo, b);
		try {
			const { page, errors } = await pageAt({ width: 1440, height: 900 });
			await page.goto(`${base}/photos`, { waitUntil: 'networkidle' }).catch(() => page.goto(base, { waitUntil: 'networkidle' }));
			if (!(await page.locator('#intake-heading').isVisible().catch(() => false))) await page.goto(base, { waitUntil: 'networkidle' });
			await page.waitForTimeout(1500);
			const section = await page.locator('#intake-heading').isVisible().catch(() => false);
			const dupes = errors.filter((e) => /each_key_duplicate|duplicate key/i.test(e));
			check(section && dupes.length === 0, `6cada5a: From this device is shown with one photo under two names${dupes.length ? ` (${dupes[0]})` : section ? '' : ' (the section is gone)'}`);
			await page.screenshot({ path: join(out, '6cada5a-intake.png') });
			await page.context().close();
		} finally {
			rmSync(a, { force: true });
			rmSync(b, { force: true });
		}
	}

	// ---------- the timeline page's drag (5e3dd4a, then the tracks of c649bdd): a storyline clip dragged past the next
	// with the mouse lands after it, and the save says so. The smoke had dragged by the grip until the page was
	// rebuilt (c3286b2); since then nothing drags a clip on the page.
	{
		const { clips } = await (await fetch(`${base}/api/video/clips`)).json();
		// The two longest films: anything imported by the other scripts is shorter.
		const [one, two] = [...clips].sort((a, b) => b.duration - a.duration);
		const made = await (await fetch(`${base}/api/video/timelines`, { method: 'POST', headers: json, body: JSON.stringify({ name: 'Regression drag' }) })).json();
		const got = await (await fetch(`${base}/api/video/timelines/${made.id}`)).json();
		const cut = { ...got.timeline, items: [{ id: 'r1', key: one.key, in_s: 0, out_s: Math.min(2, one.duration) }, { id: 'r2', key: two.key, in_s: 0, out_s: Math.min(2, two.duration) }] };
		const saved = await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'PUT', headers: { ...json, 'if-match': `"${got.head}"` }, body: JSON.stringify(cut) });
		if (!saved.ok) throw new Error(`the timeline was refused: ${saved.status} ${await saved.text()}`);
		const { page, errors } = await pageAt({ width: 1440, height: 900 });
		await page.goto(`${base}/videos/timelines/${made.id}`, { waitUntil: 'networkidle' });
		const first = page.locator('[data-block="item:0"]').first();
		const second = page.locator('[data-block="item:1"]').first();
		await first.waitFor({ timeout: 30_000 });
		await page.waitForTimeout(800);
		const [f, s] = [await first.boundingBox(), await second.boundingBox()];
		await page.mouse.move(f.x + f.width / 2, f.y + f.height / 2);
		await page.mouse.down();
		for (let i = 1; i <= 12; i++) await page.mouse.move(f.x + f.width / 2 + ((s.x + s.width * 0.85 - f.x - f.width / 2) * i) / 12, f.y + f.height / 2);
		await page.mouse.up();
		let order = [];
		for (let i = 0; i < 20; i++) {
			await page.waitForTimeout(250);
			order = (await (await fetch(`${base}/api/video/timelines/${made.id}`)).json()).timeline.items.map((it) => it.id);
			if (order[0] === 'r2') break;
		}
		await page.screenshot({ path: join(out, 'drag-after.png') });
		check(order.join(',') === 'r2,r1' && errors.length === 0, `the timeline page: the first clip dragged past the second lands after it (${order.join(', ')})${errors.length ? `; ${errors[0]}` : ''}`);
		await page.context().close();
		await fetch(`${base}/api/video/timelines/${made.id}`, { method: 'DELETE' });
	}

	// ---------- a photo's proxy kept a day by its address (found with INGEST_GENERATION 9, 2026-12-26): a generation
	// moved showed only once that day was out. It is kept and asked again, and the same answer costs a 304.
	{
		const key = await keyOf(photo);
		const at = `${base}/api/assets/${key}/proxy?long_edge=768`;
		const first = await fetch(at);
		const tag = first.headers.get('etag');
		const kept = first.headers.get('cache-control') ?? '';
		await first.arrayBuffer();
		const again = await fetch(at, { headers: { 'if-none-match': tag ?? '' } });
		const body = (await again.arrayBuffer()).byteLength;
		const other = await fetch(at, { headers: { 'if-none-match': '"another-generation"' } });
		await other.arrayBuffer();
		check(
			first.ok && !!tag && /\bno-cache\b/.test(kept) && !/max-age=86400/.test(kept) && again.status === 304 && body === 0 && other.status === 200,
			`a proxy names what made it and is asked again: ${tag}, "${kept}", the same answered ${again.status} with ${body} bytes, another ${other.status}`
		);
	}
} finally {
	await browser.close();
}
console.log(failures.length ? `${failures.length} failed` : 'every regression stays fixed');
process.exit(failures.length ? 1 : 0);
