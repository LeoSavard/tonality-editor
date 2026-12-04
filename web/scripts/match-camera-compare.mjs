// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Match the camera, two versions side by side on real photos: each fits the same photo against the same camera
// JPEG through the same server renders, and the distances before and after are printed. The fit runs here in Node
// (the module imports as TypeScript); Chromium only decodes and scales the JPEGs, as the editor's canvas does.
//
//   node scripts/match-camera-compare.mjs <base-url> <old module .ts> <photo path on the server>...
//
// Run from web/ inside the dev container with --network host, against `./dev/serve`. Each photo's edit is reset to
// the original first; nothing is saved.
import { chromium } from 'playwright';
import * as current from '../src/lib/editor/match-camera.ts';

const [base, oldPath, ...photos] = process.argv.slice(2);
if (!base || !oldPath || !photos.length) throw new Error('usage: match-camera-compare.mjs <base-url> <old module .ts> <photo>...');
const previous = await import(new URL(oldPath, `file://${process.cwd()}/`).href);

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const page = await browser.newPage();
	await page.goto(base, { waitUntil: 'load' });
	/** A JPEG's bytes drawn at `w × h` (or `COMPARE_WIDTH` wide at its own aspect), as the editor reads them. */
	const read = async (bytes, size) =>
		page.evaluate(
			async ([b64, size, compareWidth]) => {
				const blob = await (await fetch(`data:image/jpeg;base64,${b64}`)).blob();
				const bmp = await createImageBitmap(blob);
				const w = size?.w ?? compareWidth;
				const h = size?.h ?? Math.round((w * bmp.height) / bmp.width);
				const c = new OffscreenCanvas(w, h);
				const g = c.getContext('2d');
				g.imageSmoothingQuality = 'high';
				g.drawImage(bmp, 0, 0, w, h);
				return { w, h, data: Array.from(g.getImageData(0, 0, w, h).data) };
			},
			[Buffer.from(bytes).toString('base64'), size, current.COMPARE_WIDTH]
		);
	console.log('photo | old: before → after (renders, s) | new: before → after (renders, s)');
	for (const photo of photos) {
		const opened = await page.request.get(`${base}/open?path=${encodeURIComponent(photo)}`, { maxRedirects: 0 });
		const key = (opened.headers().location ?? '').split('/edit/')[1];
		if (!key) {
			console.log(`${photo}: could not open (${opened.status()})`);
			continue;
		}
		await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
		const state = await (await page.request.get(`${base}/api/assets/${key}/edit`)).json();
		const cam = await page.request.get(`${base}/api/assets/${key}/camera`);
		if (!cam.ok()) {
			console.log(`${photo}: no camera rendering`);
			continue;
		}
		const camera = await read(await cam.body());
		const row = [photo.split('/').slice(-2).join('/')];
		for (const m of [previous, current]) {
			const render = async (e) => {
				const r = await page.request.post(`${base}/api/assets/${key}/preview`, {
					data: { edit: m.forComparing(e), colorSpace: 'srgb', longEdge: 720 }
				});
				if (!r.ok()) throw new Error(await r.text());
				return read(await r.body(), { w: camera.w, h: camera.h });
			};
			const t = Date.now();
			try {
				const res = await m.matchCamera(structuredClone(state.edit), camera, render);
				row.push(`${res.before.toFixed(2)} → ${res.after.toFixed(2)} (${res.renders}, ${((Date.now() - t) / 1000).toFixed(1)})`);
				if (m === current) {
					const e = res.edit;
					row.push(`pad ${e.tone.perChannel ?? 0}/${e.tone.toWhite ?? 0}, vibrance ${e.vibrance ?? 0}, gamut ${e.tone.gamutMap ?? 0}, bands ${current.BAND_NAMES.filter((n) => e.mixer[n].hue || e.mixer[n].saturation || e.mixer[n].luminance).length}`);
				}
			} catch (err) {
				row.push(`failed: ${err.message}`);
			}
		}
		console.log(row.join(' | '));
	}
} finally {
	await browser.close();
}
