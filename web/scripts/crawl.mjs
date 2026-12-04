// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// A crawler that stress-tests a running Tonalité and audits what a person meets on the way.
//
//   node scripts/crawl.mjs <base-url> <out-dir> [--under FOLDER] [--photos N] [--workers N] [--seconds N] [--seed N]
//
// Run from web/ inside the dev container with --network host, against `./dev/serve` over copies (it saves edits:
// sidecars are written beside the photos it opens). Nothing is deleted, exported to Immich or signed out.
//
// 1. Pages: every same-origin page reachable from `/`, on a desktop and on a phone (touch; upright and on its side).
// 2. Photos: the folders walked through the file browser's own API, up to --photos editable files.
// 3. The editor, per photo: time to the first picture, every section opened, every slider moved by keyboard,
//    every choice tried, undo and redo in bursts, the next photo opened before the last one settled.
// 4. Load: --workers browsers at once opening photos and moving sliders for --seconds, the server's answers
//    timed (p50, p95, max) and every 4xx/5xx counted.
// On every page and editor state: accessible names, target sizes (WCAG 2.2 2.5.8: 24 px; 44 px recommended),
// text contrast (WCAG 1.4.3), text under 12 px, keyboard reach and visible focus, sideways scrolling at 390 px,
// jargon, and help paragraphs over 40 words. Writes report.json, report.md and screenshots to <out-dir>.
import { chromium } from 'playwright';
import { mkdirSync, writeFileSync } from 'node:fs';

const args = process.argv.slice(2);
const [base, out] = args.filter((a, i) => !a.startsWith('--') && !args[i - 1]?.startsWith('--'));
if (!base || !out) throw new Error('usage: crawl.mjs <base-url> <out-dir> [--photos N] [--workers N] [--seconds N] [--seed N]');
const opt = (name, d) => {
	const i = args.indexOf(`--${name}`);
	return i >= 0 ? Number(args[i + 1]) : d;
};
const PHOTOS = opt('photos', 6);
/** Only photos under this folder of each root (a folder of copies: the crawl saves edits). */
const UNDER = (() => {
	const i = args.indexOf('--under');
	return i >= 0 ? args[i + 1] : '';
})();
const WORKERS = opt('workers', 4);
const SECONDS = opt('seconds', 120);
let seed = opt('seed', 1);
const rand = () => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);
const pick = (a) => a[Math.floor(rand() * a.length)];
mkdirSync(`${out}/shots`, { recursive: true });

const GPU = ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ headless: true, args: GPU });
const WIDE = { width: 1440, height: 900 };
/** A phone, as a phone is: touch, a coarse pointer, 3× pixels; upright and on its side. */
const PHONE = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 };
const LANDSCAPE = { viewport: { width: 844, height: 390 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 };
/** Never clicked: they lose work, leave, or write outside the copies. */
const DANGER = /remove|delete|sign out|reset all|discard|forget|import|upload|send to immich|to immich|choose file|export/i;

const report = { base, started: new Date().toISOString(), pages: [], photos: [], editor: [], load: null, problems: [], audits: [] };
const problem = (where, kind, detail) => report.problems.push({ where, kind, detail: String(detail).slice(0, 400) });

/** Errors a page throws or logs, and requests that fail, while `where` is current. */
function watch(page, where) {
	const w = { where: () => where };
	page.on('pageerror', (e) => problem(w.where(), 'page error', e.message));
	page.on('console', (m) => {
		if (m.type() === 'error' && !/WebGPU unavailable|401 \(Unauthorized\)/.test(m.text())) problem(w.where(), 'console error', m.text());
	});
	page.on('response', (r) => {
		if (r.status() >= 500) problem(w.where(), `HTTP ${r.status()}`, `${r.request().method()} ${r.url().replace(base, '')}`);
	});
	page.on('requestfailed', (r) => {
		const f = r.failure()?.errorText ?? '';
		if (!/ERR_ABORTED|NS_BINDING_ABORTED/.test(f)) problem(w.where(), 'request failed', `${r.url().replace(base, '')}: ${f}`);
	});
	return (now) => (where = now);
}

// ------------------------------------------------------------------------------------------------- the audit

/** Runs in the page: what a person meets on this screen. */
function auditInPage() {
	const JARGON = ['γ', 'µm', 'interlayer', 'halation', 'acutance', 'orthochromatic', 'panchromatic', 'densitometer', 'LUT', 'ICC', 'demosaic', ' EV', 'ΔE', 'sRGB', 'P3', 'WebGPU', 'worker', 'API', 'docs/', '.md', 'datasheet', 'luminance', 'chroma', 'gamut', 'XMP', 'sidecar file', 'SHA-1', 'checksum', 'rebate', 'Status A', 'spectral', 'stops'];
	const visible = (el) => {
		const r = el.getBoundingClientRect();
		const s = getComputedStyle(el);
		return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none' && Number(s.opacity) > 0.05 && !el.closest('[aria-hidden=true],[inert]');
	};
	const name = (el) =>
		(el.getAttribute('aria-label') || (el.getAttribute('aria-labelledby') && el.getAttribute('aria-labelledby').split(' ').map((id) => document.getElementById(id)?.textContent ?? '').join(' ')) || el.textContent || el.getAttribute('title') || el.getAttribute('alt') || (el.id && document.querySelector(`label[for="${el.id}"]`)?.textContent) || el.closest('label')?.textContent || el.getAttribute('placeholder') || '').trim();
	const describe = (el) => `${el.tagName.toLowerCase()}${el.getAttribute('role') ? `[role=${el.getAttribute('role')}]` : ''} “${name(el).slice(0, 40)}”`;
	const controls = [...document.querySelectorAll('button, a[href], input:not([type=hidden]), select, textarea, summary, [role=button], [role=radio], [role=tab], [role=slider], [role=checkbox], [role=switch], [tabindex]:not([tabindex="-1"])')].filter(visible);

	const unnamed = controls.filter((el) => !name(el)).map(describe);
	const small = [];
	const under44 = [];
	for (const el of controls) {
		if (el.tagName === 'A' && getComputedStyle(el).display === 'inline') continue; // a link in a sentence is exempt
		if (el.type === 'range' || el.getAttribute('role') === 'slider') continue;
		// The target is what answers to a touch: the drawn box and the hit extension its ::after adds past it
		// (docs/STYLE.md, "Size": controls are drawn at 36 px and answer to 44).
		const box = el.getBoundingClientRect();
		const after = getComputedStyle(el, '::after');
		const grow = (side) => (after.content !== 'none' && after.position === 'absolute' ? Math.max(0, -parseFloat(after[side]) || 0) : 0);
		const r = { width: box.width + grow('left') + grow('right'), height: box.height + grow('top') + grow('bottom') };
		if (r.width < 24 || r.height < 24) small.push(`${describe(el)} ${Math.round(r.width)}×${Math.round(r.height)}`);
		else if (r.width < 44 || r.height < 44) under44.push(describe(el));
	}

	// Contrast: each text node's colour against the first opaque background behind it.
	// Any CSS colour (the app's are oklch()) to sRGB, through a canvas, which converts them.
	const probe = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
	const colours = new Map();
	const parse = (c) => {
		if (!c || c === 'transparent') return { r: 0, g: 0, b: 0, a: 0 };
		if (colours.has(c)) return colours.get(c);
		probe.clearRect(0, 0, 1, 1);
		probe.fillStyle = '#000';
		probe.fillStyle = c;
		probe.fillRect(0, 0, 1, 1);
		const [r, g, b, a] = probe.getImageData(0, 0, 1, 1).data;
		const out = { r, g, b, a: a / 255 };
		colours.set(c, out);
		return out;
	};
	const lum = ({ r, g, b }) => {
		const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
		return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
	};
	const bgOf = (el) => {
		for (let e = el; e; e = e.parentElement) {
			const c = parse(getComputedStyle(e).backgroundColor);
			if (c && c.a > 0.5) return c;
		}
		return parse(getComputedStyle(document.body).backgroundColor) ?? { r: 255, g: 255, b: 255, a: 1 };
	};
	const lowContrast = [];
	const tiny = [];
	const seen = new Set();
	const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
	let words = 0;
	const text = [];
	for (let n = walker.nextNode(); n; n = walker.nextNode()) {
		const t = n.textContent.trim();
		const el = n.parentElement;
		if (!t || !el || !visible(el) || seen.has(el)) continue;
		seen.add(el);
		text.push(t);
		words += t.split(/\s+/).length;
		const s = getComputedStyle(el);
		const size = parseFloat(s.fontSize);
		const fg = parse(s.color);
		if (size < 12) tiny.push(`“${t.slice(0, 40)}” ${size}px`);
		if (fg) {
			const bg = bgOf(el);
			const [a, b] = [lum(fg) + 0.05, lum(bg) + 0.05];
			const ratio = Math.max(a, b) / Math.min(a, b);
			const large = size >= 24 || (size >= 18.66 && Number(s.fontWeight) >= 700);
			const need = large ? 3 : 4.5;
			if (fg.a > 0.5 && ratio < need && !el.closest('button:disabled,[aria-disabled=true]')) lowContrast.push(`“${t.slice(0, 40)}” ${ratio.toFixed(2)}:1 (needs ${need})`);
		}
	}
	const all = text.join('\n');
	const jargon = JARGON.filter((j) => all.toLowerCase().includes(j.toLowerCase()));
	const longHelp = [...document.querySelectorAll('p')].filter(visible).map((p) => p.textContent.trim()).filter((t) => t.split(/\s+/).length > 40).map((t) => `${t.split(/\s+/).length} words: “${t.slice(0, 80)}…”`);
	// The photo's share of the screen (the editor's canvas), and the controls drawn over it; and text inputs
	// under 16 px, which iOS Safari zooms the page to when one is focused.
	const photo = [...document.querySelectorAll('canvas')].find(visible);
	let photoShare = null;
	let overPhoto = 0;
	if (photo) {
		const p = photo.getBoundingClientRect();
		const w = Math.max(0, Math.min(p.right, innerWidth) - Math.max(p.left, 0));
		const h = Math.max(0, Math.min(p.bottom, innerHeight) - Math.max(p.top, 0));
		photoShare = Math.round(((w * h) / (innerWidth * innerHeight)) * 100);
		for (const el of controls) {
			if (el === photo || el.contains(photo)) continue;
			const r = el.getBoundingClientRect();
			const ix = Math.min(r.right, p.right) - Math.max(r.left, p.left);
			const iy = Math.min(r.bottom, p.bottom) - Math.max(r.top, p.top);
			if (ix > 4 && iy > 4) overPhoto++;
		}
	}
	const smallInputs = [...document.querySelectorAll('input:not([type=range]):not([type=checkbox]):not([type=radio]):not([type=file]):not([type=hidden]), textarea, select')]
		.filter(visible)
		.filter((el) => parseFloat(getComputedStyle(el).fontSize) < 16)
		.map((el) => `${describe(el)} ${parseFloat(getComputedStyle(el).fontSize)}px`);
	const imgs = [...document.querySelectorAll('img')].filter(visible).filter((i) => !i.hasAttribute('alt')).length;
	return {
		title: document.title,
		lang: document.documentElement.lang,
		main: !!document.querySelector('main,[role=main]'),
		h1: document.querySelectorAll('h1').length,
		controls: controls.length,
		words,
		sideways: document.documentElement.scrollWidth > window.innerWidth + 1,
		unnamed,
		small,
		under44: under44.length,
		lowContrast,
		tiny,
		jargon,
		longHelp,
		imagesWithoutAlt: imgs,
		photoShare,
		overPhoto,
		smallInputs,
		alerts: [...document.querySelectorAll('[role=alert],[role=status],.text-warning,.text-danger')].filter(visible).map((e) => e.textContent.trim()).filter(Boolean)
	};
}

/** Tab through the page: how many controls the keyboard reaches, and how many show where focus is. */
async function keyboard(page, presses = 60) {
	await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
	const reached = new Set();
	let unmarked = 0;
	const unmarkedNames = [];
	for (let i = 0; i < presses; i++) {
		await page.keyboard.press('Tab');
		const f = await page.evaluate(() => {
			const el = document.activeElement;
			if (!el || el === document.body) return null;
			const s = getComputedStyle(el);
			const ring = (s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0) || (s.boxShadow && s.boxShadow !== 'none');
			const label = (el.getAttribute('aria-label') || el.textContent || el.tagName).trim().slice(0, 30);
			return { key: `${el.tagName}#${el.id}|${label}`, ring, label };
		});
		if (!f) continue;
		if (!reached.has(f.key) && !f.ring) {
			unmarked++;
			unmarkedNames.push(f.label);
		}
		reached.add(f.key);
	}
	return { reached: reached.size, withoutVisibleFocus: unmarked, examples: unmarkedNames.slice(0, 8) };
}

async function audit(page, where, shot) {
	try {
		const a = await page.evaluate(auditInPage);
		a.keyboard = await keyboard(page);
		a.where = where;
		a.viewport = page.viewportSize();
		if (shot) {
			a.shot = `shots/${shot}.png`;
			await page.screenshot({ path: `${out}/${a.shot}` });
		}
		report.audits.push(a);
		return a;
	} catch (e) {
		problem(where, 'audit failed', e.message);
	}
}

// ------------------------------------------------------------------------------------------------- 1. pages

async function crawlPages(viewport, tag) {
	const ctx = await browser.newContext(viewport.viewport ? viewport : { viewport });
	const page = await ctx.newPage();
	const at = watch(page, '/');
	const queue = ['/', '/settings', '/setup', '/help/stocks'];
	const done = new Set();
	while (queue.length) {
		const path = queue.shift();
		if (done.has(path) || done.size > 30) continue;
		done.add(path);
		at(`${path} (${tag})`);
		const t0 = Date.now();
		const resp = await page.goto(base + path, { waitUntil: 'load' }).catch((e) => problem(path, 'navigation', e.message));
		await page.waitForTimeout(1500);
		report.pages.push({ path, viewport: tag, status: resp?.status(), landed: page.url().replace(base, ''), ms: Date.now() - t0 });
		await audit(page, `${path} (${tag})`, `page${path.replace(/\W+/g, '_')}-${tag}`);
		for (const href of await page.$$eval('a[href]', (as) => as.map((a) => a.getAttribute('href')))) {
			if (href && href.startsWith('/') && !href.startsWith('/edit/') && !href.startsWith('/api/') && !done.has(href)) queue.push(href.split('#')[0]);
		}
	}
	await ctx.close();
}

// ------------------------------------------------------------------------------------------------ 2. photos

async function findPhotos(request) {
	const found = [];
	const roots = await (await request.get(`${base}/api/folders`)).json();
	for (const root of roots) {
		const dirs = [UNDER];
		while (dirs.length && found.length < PHOTOS * 3) {
			const dir = dirs.shift();
			const r = await request.get(`${base}/api/folders/${root.index}/list?dir=${encodeURIComponent(dir)}`);
			if (!r.ok()) {
				problem(`folder ${root.name}/${dir}`, `HTTP ${r.status()}`, 'listing failed');
				continue;
			}
			const l = await r.json();
			for (const f of l.folders) dirs.push(dir ? `${dir}/${f}` : f);
			for (const f of l.files) found.push({ root: root.index, rootName: root.name, path: dir ? `${dir}/${f.name}` : f.name, size: f.size });
		}
	}
	// A spread of kinds: one of each extension first.
	const byExt = new Map();
	for (const f of found) {
		const ext = f.path.split('.').pop().toLowerCase();
		if (!byExt.has(ext)) byExt.set(ext, f);
	}
	const chosen = [...byExt.values()];
	for (const f of found) if (chosen.length < PHOTOS && !chosen.includes(f)) chosen.push(f);
	return chosen.slice(0, PHOTOS);
}

async function openPhoto(page, f) {
	const r = await page.request.post(`${base}/api/folders/${f.root}/open`, { data: { path: f.path } });
	if (!r.ok()) throw new Error(`open ${f.path}: ${r.status()} ${await r.text()}`);
	const { key } = await r.json();
	const t0 = Date.now();
	await page.goto(`${base}/edit/${key}`, { waitUntil: 'load' });
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 120000 });
	const controlsMs = Date.now() - t0;
	// The first picture: a screenshot of the canvas that is not one flat colour (the page itself can't read a
	// WebGPU canvas back). A flat frame compresses to a few kilobytes; a photo to far more.
	let pictureMs = null;
	// The editor marks its first frame (`data-picture="shown"`); before it did, a screenshot of the canvas that
	// isn't one flat colour stood in, which a small phone canvas never passed.
	const marked = await page
		.waitForSelector('[data-picture=shown]', { state: 'attached', timeout: 30000 })
		.then(() => Date.now() - t0)
		.catch(() => null);
	if (marked !== null) return { key, controlsMs, pictureMs: marked };
	const canvas = page.locator('canvas').first();
	for (let i = 0; i < 120; i++) {
		const png = await canvas.screenshot({ timeout: 2000 }).catch(() => null);
		if (png && png.length > 40000) {
			pictureMs = Date.now() - t0;
			break;
		}
		await page.waitForTimeout(250);
	}
	return { key, controlsMs, pictureMs };
}

// ------------------------------------------------------------------------------------------------ 3. editor

async function exerciseSections(page, where) {
	const tried = { sections: 0, sliders: 0, choices: 0 };
	const names = await page.$$eval('aside summary, summary', (ss) => [...new Set(ss.map((s) => s.textContent.trim()).filter(Boolean))]);
	for (const name of names) {
		const summary = page.locator('summary').filter({ hasText: new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`) }).last();
		if (!(await summary.count())) continue;
		await summary.evaluate((s) => {
			for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
		});
		tried.sections++;
		const details = summary.locator('xpath=..');
		// Sliders: focused and moved by keys, as a keyboard user would.
		for (const slider of (await details.getByRole('slider').all()).slice(0, 12)) {
			if (!(await slider.isVisible())) continue;
			await slider.focus().catch(() => {});
			for (const k of [pick(['ArrowRight', 'ArrowLeft', 'PageUp', 'PageDown']), pick(['ArrowRight', 'ArrowLeft']), 'Home', 'End', pick(['ArrowLeft', 'ArrowRight'])]) await page.keyboard.press(k);
			tried.sliders++;
		}
		// Choices: radios and plain toggles, never the dangerous ones.
		for (const c of (await details.locator('[role=radio], button[aria-pressed]').all()).slice(0, 10)) {
			const label = ((await c.getAttribute('aria-label')) || (await c.textContent()) || '').trim();
			if (!label || DANGER.test(label) || !(await c.isVisible()) || (await c.isDisabled())) continue;
			await c.click({ timeout: 3000 }).catch((e) => problem(where, 'click failed', `${name} → ${label}: ${e.message.split('\n')[0]}`));
			tried.choices++;
		}
		await page.waitForTimeout(150);
	}
	return tried;
}

/**
 * On a phone, every tool as its own screen: each entry of the tool strip (`nav[aria-label=Tools]`), and each tab
 * it opens, audited where it stands, a slider moved in each.
 */
async function phoneTools(page, where, tag) {
	const tried = { sections: 0, sliders: 0, choices: 0 };
	const strip = page.locator('nav[aria-label="Tools"]').first();
	const count = await strip.locator('button').count();
	for (let i = 0; i < count; i++) {
		const tool = strip.locator('button').nth(i);
		const toolName = ((await tool.getAttribute('aria-label')) || (await tool.textContent()) || `tool ${i}`).trim();
		await tool.click({ timeout: 3000 }).catch(() => {});
		await page.waitForTimeout(300);
		const tabNames = [];
		for (const t of await page.locator('[role=tablist] [role=tab]').all()) if (await t.isVisible().catch(() => false)) tabNames.push(((await t.getAttribute('aria-label')) || (await t.textContent()) || '').trim());
		for (const name of tabNames.length ? tabNames : [null]) {
			if (name) await page.locator('[role=tablist] [role=tab]').filter({ hasText: name }).first().click({ timeout: 3000 }).catch(() => page.getByRole('tab', { name, exact: true }).first().click({ timeout: 3000 }).catch(() => {}));
			await page.waitForTimeout(250);
			tried.sections++;
			const s = page.getByRole('slider').first();
			if (await s.isVisible().catch(() => false)) {
				await s.focus().catch(() => {});
				await page.keyboard.press(pick(['ArrowRight', 'ArrowLeft']));
				tried.sliders++;
			}
			await audit(page, `editor ${toolName}${name && name !== toolName ? ` › ${name}` : ''}: ${where}`, `editor-${report.editor.length}-${tag}-${i}${name ? `-${name.replace(/\W+/g, '_')}` : ''}`);
		}
	}
	return tried;
}

async function editorRound(viewport, tag, photos) {
	const ctx = await browser.newContext(viewport.viewport ? viewport : { viewport });
	const page = await ctx.newPage();
	const at = watch(page, 'editor');
	for (const f of photos) {
		const where = `${f.rootName}/${f.path} (${tag})`;
		at(where);
		const row = { photo: `${f.rootName}/${f.path}`, viewport: tag };
		try {
			Object.assign(row, await openPhoto(page, f));
			if (tag === 'wide') await audit(page, `editor: ${where}`, `editor-${report.editor.length}-${tag}`);
			const t0 = Date.now();
			if (tag === 'wide') row.tried = await exerciseSections(page, where);
			else {
				await audit(page, `editor: ${where}`, `editor-${report.editor.length}-${tag}`);
				row.tried = await phoneTools(page, where, tag);
			}
			// Undo and redo in bursts.
			for (let i = 0; i < 15; i++) await page.keyboard.press(i < 10 ? 'Control+z' : 'Control+Shift+z');
			row.exerciseMs = Date.now() - t0;
			// Leave before it settles.
			await page.goBack({ waitUntil: 'load' }).catch(() => {});
		} catch (e) {
			row.error = e.message.split('\n')[0];
			problem(where, 'editor', e.message.split('\n')[0]);
		}
		report.editor.push(row);
	}
	await ctx.close();
}

// -------------------------------------------------------------------------------------------------- 4. load

async function load(photos) {
	const timings = [];
	let errors = 0;
	let opened = 0;
	const until = Date.now() + SECONDS * 1000;
	async function worker(n) {
		const ctx = await browser.newContext({ viewport: WIDE });
		const page = await ctx.newPage();
		watch(page, `load worker ${n}`);
		page.on('requestfinished', async (r) => {
			if (!r.url().includes('/api/')) return;
			const t = r.timing();
			const resp = await r.response();
			if (resp && resp.status() >= 400 && resp.status() !== 401 && resp.status() !== 404) errors++;
			if (t.responseEnd > 0) timings.push({ path: new URL(r.url()).pathname.replace(/[0-9a-f]{40}(~c[0-9a-f]+)?/g, '{key}'), ms: t.responseEnd - t.requestStart });
		});
		while (Date.now() < until) {
			try {
				await openPhoto(page, pick(photos));
				opened++;
				const sliders = await page.getByRole('slider').all();
				for (let i = 0; i < 25 && Date.now() < until; i++) {
					const s = pick(sliders.slice(0, 10));
					if (!(await s.isVisible().catch(() => false))) continue;
					await s.focus();
					await page.keyboard.press(pick(['ArrowRight', 'ArrowLeft', 'PageUp', 'PageDown']));
					await page.waitForTimeout(40 + rand() * 120);
				}
			} catch (e) {
				problem(`load worker ${n}`, 'load', e.message.split('\n')[0]);
			}
		}
		await ctx.close();
	}
	await Promise.all(Array.from({ length: WORKERS }, (_, n) => worker(n)));
	const byPath = {};
	for (const t of timings) (byPath[t.path] ??= []).push(t.ms);
	const stats = Object.fromEntries(
		Object.entries(byPath)
			.map(([p, ms]) => {
				ms.sort((a, b) => a - b);
				const q = (x) => Math.round(ms[Math.min(ms.length - 1, Math.floor(x * ms.length))]);
				return [p, { n: ms.length, p50: q(0.5), p95: q(0.95), max: Math.round(ms[ms.length - 1]) }];
			})
			.sort((a, b) => b[1].p95 - a[1].p95)
	);
	return { workers: WORKERS, seconds: SECONDS, opened, requests: timings.length, errors, byPath: stats };
}

// ---------------------------------------------------------------------------------------------------- run

try {
	console.error('pages…');
	await crawlPages(WIDE, 'wide');
	await crawlPages(PHONE, 'phone');
	await crawlPages(LANDSCAPE, 'landscape');
	const ctx = await browser.newContext();
	const photos = await findPhotos(ctx.request);
	await ctx.close();
	report.photos = photos.map((f) => `${f.rootName}/${f.path}`);
	console.error(`${photos.length} photos; the editor, wide…`);
	await editorRound(WIDE, 'wide', photos);
	console.error('the editor, on a phone…');
	await editorRound(PHONE, 'phone', photos.slice(0, 3));
	console.error('the editor, on a phone on its side…');
	await editorRound(LANDSCAPE, 'landscape', photos.slice(0, 2));
	if (SECONDS > 0 && photos.length) {
		console.error(`load: ${WORKERS} browsers for ${SECONDS} s…`);
		report.load = await load(photos);
	}
} finally {
	await browser.close();
	report.finished = new Date().toISOString();
	writeFileSync(`${out}/report.json`, JSON.stringify(report, null, 2));
	writeFileSync(`${out}/report.md`, summary(report));
	console.log(summary(report));
}

function summary(r) {
	const lines = [`# Crawl of ${r.base}`, '', `${r.started} → ${r.finished}`, ''];
	const kinds = {};
	for (const p of r.problems) (kinds[p.kind] ??= []).push(p);
	lines.push(`## Problems: ${r.problems.length}`, '');
	for (const [k, ps] of Object.entries(kinds)) {
		lines.push(`- **${k}** ×${ps.length}`);
		for (const d of [...new Set(ps.map((p) => `${p.detail} — ${p.where}`))].slice(0, 6)) lines.push(`  - ${d}`);
	}
	lines.push('', '## Pages', '', '| Page | Width | Status | Landed | ms |', '|---|---|---|---|---|');
	for (const p of r.pages) lines.push(`| ${p.path} | ${p.viewport} | ${p.status ?? '–'} | ${p.landed} | ${p.ms} |`);
	lines.push('', '## Editor', '', '| Photo | Width | Controls ms | Picture ms | Sections | Sliders | Choices | Error |', '|---|---|---|---|---|---|---|---|');
	for (const e of r.editor) lines.push(`| ${e.photo} | ${e.viewport} | ${e.controlsMs ?? '–'} | ${e.pictureMs ?? '–'} | ${e.tried?.sections ?? ''} | ${e.tried?.sliders ?? ''} | ${e.tried?.choices ?? ''} | ${e.error ?? ''} |`);
	if (r.load) {
		lines.push('', `## Load: ${r.load.workers} browsers, ${r.load.seconds} s, ${r.load.opened} photos opened, ${r.load.requests} API requests, ${r.load.errors} errors`, '', '| Path | n | p50 ms | p95 ms | max ms |', '|---|---|---|---|---|');
		for (const [p, s] of Object.entries(r.load.byPath).slice(0, 15)) lines.push(`| ${p} | ${s.n} | ${s.p50} | ${s.p95} | ${s.max} |`);
	}
	lines.push('', '## Audit, per screen', '', '| Screen | Controls | Words | Unnamed | <24 px | <44 px | Low contrast | <12 px text | Inputs <16 px | Photo % | Over photo | Keyboard reach | No focus ring | Sideways | Jargon |', '|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|');
	for (const a of r.audits) lines.push(`| ${a.where} | ${a.controls} | ${a.words} | ${a.unnamed.length} | ${a.small.length} | ${a.under44} | ${a.lowContrast.length} | ${a.tiny.length} | ${a.smallInputs?.length ?? ''} | ${a.photoShare ?? ''} | ${a.photoShare === null || a.photoShare === undefined ? '' : a.overPhoto} | ${a.keyboard?.reached} | ${a.keyboard?.withoutVisibleFocus} | ${a.sideways ? 'yes' : ''} | ${a.jargon.join(', ')} |`);
	lines.push('', '## Examples', '');
	for (const a of r.audits) {
		const ex = [
			a.unnamed.length && `unnamed: ${a.unnamed.slice(0, 4).join('; ')}`,
			a.small.length && `small: ${a.small.slice(0, 4).join('; ')}`,
			a.lowContrast.length && `contrast: ${a.lowContrast.slice(0, 3).join('; ')}`,
			a.tiny.length && `tiny: ${a.tiny.slice(0, 3).join('; ')}`,
			a.smallInputs?.length && `inputs under 16 px: ${a.smallInputs.slice(0, 3).join('; ')}`,
			a.longHelp.length && `long help: ${a.longHelp.slice(0, 2).join('; ')}`,
			a.keyboard?.examples?.length && `focus not shown on: ${a.keyboard.examples.join(', ')}`,
			a.alerts.length && `messages: ${a.alerts.slice(0, 3).join(' | ')}`
		].filter(Boolean);
		if (ex.length) lines.push(`- **${a.where}**`, ...ex.map((e) => `  - ${e}`));
	}
	return lines.join('\n') + '\n';
}
